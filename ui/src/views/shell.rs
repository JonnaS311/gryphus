//! Vista Terminal: consolas del sistema (zsh, PowerShell, Git Bash…) abiertas en
//! el worktree activo. Pestañas como las del editor; el "+" lista las consolas
//! instaladas (las detecta el backend en cada apertura del menú, así una recién
//! instalada aparece sin reiniciar).
//!
//! Una sola instancia de xterm: al cambiar de pestaña se reinicia y se vuelve a
//! conectar a esa terminal; el scrollback lo envía el backend (como los agentes).

use gryphus_ipc::{ShellDto, TerminalDto, TerminalStatusDto};
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::xterm::{Terminal, TerminalKind};
use crate::ipc;
use crate::logic;
use crate::publish;
use crate::store::{FileDrop, Store};

/// Ancho del menú del "+" (ver `.term-menu` en style.css).
const MENU_WIDTH: i32 = 240;

/// Consolas detectadas, pedidas al abrir el menú o el estado vacío.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Shells {
    Loading,
    Ready(Vec<ShellDto>),
    Failed(String),
}

fn load_shells(shells: RwSignal<Shells>) {
    spawn_local(async move {
        let next = match ipc::list_shells().await {
            Ok(list) => Shells::Ready(list),
            Err(e) => Shells::Failed(e.message),
        };
        let _ = shells.try_set(next);
    });
}

#[component]
pub fn TerminalView() -> impl IntoView {
    let store = expect_context::<Store>();
    let el = NodeRef::<html::Div>::new();
    let term = StoredValue::new_local(None::<Terminal>);
    let creating = StoredValue::new(false);
    let ready = RwSignal::new(false);
    let menu_open = RwSignal::new(false);
    // Posición (px CSS) del menú del "+": fijo, para que no lo recorte la columna.
    let menu_pos = RwSignal::new((0, 0));
    let shells = RwSignal::new(Shells::Loading);

    let active = Memo::new(move |_| store.active_terminal.get());
    let active_info = Memo::new(move |_| {
        let id = active.get()?;
        store
            .terminals
            .with(|ts| ts.iter().find(|t| t.id == id).cloned())
    });
    let has_terminals = Memo::new(move |_| store.terminals.with(|t| !t.is_empty()));

    // Crea la xterm en cuanto el contenedor existe.
    Effect::new(move |_| {
        let Some(div) = el.get() else { return };
        if creating.get_value() {
            return;
        }
        creating.set_value(true);
        spawn_local(async move {
            let created = Terminal::create(
                TerminalKind::Shell,
                &div,
                move |data: String| {
                    if let Some(id) = store.active_terminal.get_untracked() {
                        spawn_local(async move {
                            let _ = ipc::terminal_input(id, data).await;
                        });
                    }
                },
                move |cols, rows| {
                    if let Some(id) = store.active_terminal.get_untracked() {
                        spawn_local(async move {
                            let _ = ipc::terminal_resize(id, cols, rows).await;
                        });
                    }
                },
                // Archivos copiados en el sistema: se escriben sus rutas.
                move || {
                    spawn_local(async move {
                        let files = ipc::clipboard_files().await.unwrap_or_default();
                        if !files.is_empty() {
                            store.shell_paste.set(Some(logic::terminal_paths(&files)));
                        }
                    });
                },
                move |url: String| {
                    spawn_local(async move {
                        if let Err(e) = ipc::open_url(url).await {
                            store.report(e);
                        }
                    });
                },
            )
            .await;
            match created {
                Ok(t) => {
                    term.set_value(Some(t));
                    let _ = ready.try_set(true);
                }
                Err(e) => store.error.set(Some(e)),
            }
        });
    });

    // Conecta la xterm a la terminal activa.
    Effect::new(move |_| {
        let id = active.get();
        if !ready.get() {
            return;
        }
        term.with_value(|t| {
            let Some(t) = t else { return };
            t.reset();
            match id {
                Some(id) => {
                    let channel = t.channel();
                    spawn_local(async move {
                        if let Err(e) = ipc::attach_terminal(id, &channel).await {
                            store.report(e);
                        }
                    });
                    t.fit();
                    t.focus();
                }
                None => {
                    spawn_local(async {
                        let _ = ipc::detach_terminal().await;
                    });
                }
            }
        });
    });

    // Rutas soltadas o pegadas.
    Effect::new(move |_| {
        let Some(text) = store.shell_paste.get() else {
            return;
        };
        if !ready.get() {
            return;
        }
        store.shell_paste.set(None);
        term.with_value(|t| {
            if let Some(t) = t {
                t.paste(&text);
                t.focus();
            }
        });
    });

    on_cleanup(move || {
        term.update_value(|t| {
            if let Some(t) = t.take() {
                t.dispose();
            }
        })
    });

    // Sin terminales se ofrecen las consolas directamente: hace falta la lista.
    Effect::new(move |_| {
        if !has_terminals.get() {
            load_shells(shells);
        }
    });

    let toggle_menu = move |ev: leptos::ev::MouseEvent| {
        if menu_open.get_untracked() {
            menu_open.set(false);
        } else {
            let (x, y) =
                crate::bridge::dom::anchor_below(&ev).unwrap_or((ev.client_x(), ev.client_y()));
            let (width, _) = crate::bridge::prefs::viewport();
            menu_pos.set((x.min(width - MENU_WIDTH - 8).max(8), y + 2));
            shells.set(Shells::Loading);
            load_shells(shells);
            menu_open.set(true);
        }
    };
    let open = move |shell: Option<String>| {
        menu_open.set(false);
        store.open_terminal(shell);
    };
    let _esc = window_event_listener(leptos::ev::keydown, move |ev| {
        if menu_open.get_untracked() && ev.key() == "Escape" {
            menu_open.set(false);
        }
    });

    let worktree_label = move |worktree: u64| {
        store.project.with(|p| {
            p.as_ref()
                .and_then(|p| logic::worktree(p, worktree))
                .map(logic::worktree_label)
        })
    };
    let active_wt_label = move || {
        store
            .active_worktree
            .get()
            .and_then(worktree_label)
            .unwrap_or_else(|| "el worktree activo".into())
    };

    view! {
        <div class="term-bar">
        <div class="editor-tabs term-tabs" role="tablist" aria-label="Terminales abiertas">
            <For
                each=move || {
                    store
                        .terminals
                        .with(|ts| {
                            let titles = publish::terminal_titles(ts);
                            ts.iter().cloned().zip(titles).collect::<Vec<_>>()
                        })
                }
                key=|(t, title)| (t.id, title.clone(), t.status == TerminalStatusDto::Running)
                children=move |(t, title)| {
                    view! { <TerminalTab terminal=t title/> }
                }
            />
        </div>
            <div class="term-new">
                <button
                    id="terminal-new"
                    class="icon term-new-btn"
                    title="Nueva terminal"
                    aria-haspopup="menu"
                    aria-expanded=move || menu_open.get().to_string()
                    on:click=toggle_menu
                >
                    "+"
                </button>
                <Show when=move || menu_open.get()>
                    <div class="backdrop clear" on:click=move |_| menu_open.set(false)></div>
                    <div
                        class="context-menu term-menu"
                        role="menu"
                        style:left=move || format!("{}px", menu_pos.get().0)
                        style:top=move || format!("{}px", menu_pos.get().1)
                    >
                        <div class="term-menu-title muted">
                            {move || format!("Abrir en {}", active_wt_label())}
                        </div>
                        <ShellList shells open/>
                    </div>
                </Show>
            </div>
        </div>
        <Show when=move || active_info.get().is_some()>
            <div class="view-header term-header">
                {move || {
                    active_info
                        .get()
                        .map(|t| {
                            let (class, label) = status_badge(&t.status);
                            let place = worktree_label(t.worktree).unwrap_or_default();
                            view! {
                                <span class=format!("dot {class}")></span>
                                <span>{t.name.clone()}</span>
                                <span class="muted ellipsis">{place}</span>
                                <span class="muted">{label}</span>
                            }
                        })
                }}
                <span class="spacer"></span>
                {move || {
                    active_info
                        .get()
                        .filter(|t| t.status != TerminalStatusDto::Running)
                        .map(|t| {
                            let id = t.id;
                            view! {
                                <button
                                    class="term-close-exited"
                                    on:click=move |_| store.close_terminal(id)
                                >
                                    "Cerrar"
                                </button>
                            }
                        })
                }}
            </div>
        </Show>
        <Show when=move || !has_terminals.get()>
            <div class="term-empty">
                <div class="empty-card">
                    <div class="empty-icon" aria-hidden="true">">_"</div>
                    <h3>"Sin terminales abiertas"</h3>
                    <p class="muted">
                        {move || format!("Abre una consola en {}.", active_wt_label())}
                    </p>
                    <div class="term-empty-shells">
                        <ShellList shells open/>
                    </div>
                </div>
            </div>
        </Show>
        <div
            class="terminal sys-terminal"
            class:drop-target=move || {
                store.drop_target.with(|t| matches!(t, Some(FileDrop::Shell)))
            }
            style:display=move || if active.get().is_some() { "block" } else { "none" }
            node_ref=el
        ></div>
    }
}

/// Consolas detectadas, como botones (menú del "+" y estado vacío).
#[component]
fn ShellList<F>(shells: RwSignal<Shells>, open: F) -> impl IntoView
where
    F: Fn(Option<String>) + Copy + Send + Sync + 'static,
{
    move || {
        match shells.get() {
        Shells::Loading => view! { <p class="muted term-menu-note">"Buscando consolas…"</p> }.into_any(),
        Shells::Failed(message) => {
            view! { <p class="term-menu-note error-text">{message}</p> }.into_any()
        }
        Shells::Ready(list) if list.is_empty() => view! {
            <p class="muted term-menu-note">"No se encontró ninguna consola instalada."</p>
        }
        .into_any(),
        Shells::Ready(list) => list
            .into_iter()
            .map(|s| {
                let id = s.id.clone();
                view! {
                    <button
                        class="shell-option"
                        role="menuitem"
                        data-shell=s.id.clone()
                        on:click=move |_| open(Some(id.clone()))
                    >
                        <span class="shell-name">{s.name}</span>
                        {s.is_default.then(|| view! { <span class="shell-default">"predeterminada"</span> })}
                    </button>
                }
            })
            .collect_view()
            .into_any(),
    }
    }
}

/// Punto de color y texto del estado de una terminal.
fn status_badge(status: &TerminalStatusDto) -> (&'static str, String) {
    match status {
        TerminalStatusDto::Running => ("running", "activa".into()),
        TerminalStatusDto::Exited {
            code: Some(0) | None,
        } => ("exited", "terminada".into()),
        TerminalStatusDto::Exited { code: Some(c) } => {
            ("failed", format!("terminada (código {c})"))
        }
        TerminalStatusDto::Failed { reason } => ("failed", format!("error: {reason}")),
    }
}

#[component]
fn TerminalTab(terminal: TerminalDto, title: String) -> impl IntoView {
    let store = expect_context::<Store>();
    let id = terminal.id;
    let is_active = Memo::new(move |_| store.active_terminal.get() == Some(id));
    let running = terminal.status == TerminalStatusDto::Running;
    let hint = {
        let worktree = terminal.worktree;
        move || {
            store.project.with(|p| {
                p.as_ref()
                    .and_then(|p| logic::worktree(p, worktree))
                    .and_then(|w| w.branch.clone())
            })
        }
    };
    let close = move |ev: leptos::ev::MouseEvent| {
        ev.stop_propagation();
        store.close_terminal(id);
    };
    let close_middle = move |ev: leptos::ev::MouseEvent| {
        if ev.button() == 1 {
            ev.prevent_default();
            store.close_terminal(id);
        }
    };
    let (dot, _) = status_badge(&terminal.status);
    view! {
        <div
            class="editor-tab term-tab"
            class:active=is_active
            class:exited=!running
            role="tab"
            data-terminal=id.to_string()
            aria-selected=move || is_active.get().to_string()
            on:click=move |_| store.active_terminal.set(Some(id))
            on:auxclick=close_middle
        >
            <span class=format!("dot {dot}")></span>
            <span class="editor-tab-name">{title}</span>
            {move || hint().map(|h| view! { <span class="editor-tab-hint">{h}</span> })}
            <button
                class="editor-tab-close term-tab-close"
                title="Cerrar terminal"
                aria-label="Cerrar terminal"
                on:click=close
            >
                <span class="editor-tab-x">"×"</span>
            </button>
        </div>
    }
}
