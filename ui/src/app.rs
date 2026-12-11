//! Raíz de la UI: bienvenida o espacio de trabajo, eventos y atajos globales.

use gryphus_ipc::{
    event, AgentEvent, AgentStatusEvent, FeatureEvent, FilesChangedEvent, UpdateDto, WorktreeEvent,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::prefs::viewport;
use crate::bridge::tauri::listen;
use crate::ipc;
use crate::layout::{CenterView, Pane, Panes, SearchKey, Side};
use crate::panels::{AgentsPanel, ContextMenuHost, Explorer, FileFinder, Navbar, StatusBar};
use crate::store::Store;
use crate::views::{MainView, Welcome};

#[component]
pub fn App() -> impl IntoView {
    let store = Store::new();
    provide_context(store);
    store.load_settings();
    crate::bridge::perf::mark("ui-ready");
    spawn_local(async move {
        let _ = ipc::ui_ready().await;
        // Tablas de iconos y xterm/CodeMirror, fuera del camino crítico del arranque.
        if crate::bridge::icons::load().await.is_ok() {
            store.icons_ready.set(true);
        }
        if crate::bridge::glue::ensure_loaded().await.is_ok() {
            store.glue_ready.set(true);
        }
    });
    store.restore_and_load();
    register_events(store);
    crate::dnd::register(store);

    // Guarda de cierre: con agentes activos o cambios sin guardar, la X de la
    // ventana pregunta en vez de detenerlos/descartarlos en silencio.
    Effect::new(move |prev: Option<bool>| {
        let active = store.project.with(|p| {
            p.as_ref()
                .is_some_and(|p| p.agents.iter().any(|a| a.status.is_active()))
        });
        let guard = active || store.dirty_files.with(|d| !d.is_empty());
        if prev != Some(guard) {
            spawn_local(async move {
                let _ = ipc::set_close_guard(guard).await;
            });
        }
        guard
    });
    listen(event::CLOSE_REQUESTED, move |_: ()| {
        spawn_local(async move {
            let proceed = match store.close_warning() {
                Some(warning) => store.ask(warning).await,
                None => true,
            };
            if proceed {
                if let Err(e) = ipc::confirm_close().await {
                    store.report(e);
                }
            }
        });
    });

    // Aviso de "agente terminó": se apaga en cuanto su terminal queda a la vista
    // (seleccionarlo, volver a la pestaña Agente o devolver el foco a la ventana).
    Effect::new(move |_| {
        if store.center.with(|c| c.is_visible(CenterView::Agent)) {
            if let Some(agent) = store.selected_agent.get() {
                store.agent_seen(agent);
            }
        }
    });
    let _focus = window_event_listener(leptos::ev::focus, move |_| store.window_focused());

    let _keys = window_event_listener(leptos::ev::keydown, move |ev| {
        // Buscador de archivos: ⌘G / Ctrl+G (en la terminal, Ctrl+G es del agente).
        if crate::bridge::dom::search_key(&ev) == Some(SearchKey::Files) {
            if store.confirm.with_untracked(Option::is_some)
                || (ev.ctrl_key() && crate::bridge::dom::from_terminal(&ev))
            {
                return;
            }
            ev.prevent_default();
            let ready = store.project.with_untracked(Option::is_some)
                && store.active_worktree.get_untracked().is_some()
                && !store.settings_open.get_untracked()
                && !store.new_project_open.get_untracked();
            if ready {
                store.finder_open.update(|open| *open = !*open);
            }
            return;
        }
        if !crate::bridge::dom::primary_mod(&ev) {
            return;
        }
        let Some(view) = CenterView::from_digit(ev.key().as_str()) else {
            return;
        };
        ev.prevent_default();
        store.show_view(view);
    });

    view! {
        <div class="app">
            <Navbar/>
            <main class="app-body">
                <Show
                    when=move || store.loaded.get()
                    fallback=|| view! { <div class="loading">"Cargando…"</div> }
                >
                    <Show
                        when=move || store.project.with(Option::is_some)
                        fallback=|| view! { <Welcome/> }
                    >
                        <Workspace/>
                        <Show when=move || store.finder_open.get()>
                            <FileFinder/>
                        </Show>
                    </Show>
                </Show>
            </main>
        </div>
        <ConfirmDialog/>
        <ContextMenuHost/>
        <ErrorToast/>
        <UpdateBanner/>
    }
}

fn register_events(store: Store) {
    let refresh = move |_: FeatureEvent| store.refresh_project();
    listen(event::FEATURE_CHANGED, refresh);
    listen(event::FEATURE_REMOVED, refresh);
    listen(event::WORKTREES_CHANGED, move |_: ()| {
        store.refresh_project()
    });
    listen(event::AGENT_STATUS, move |e: AgentStatusEvent| {
        store.project.update(|p| {
            if let Some(agent) = p
                .as_mut()
                .and_then(|p| p.agents.iter_mut().find(|a| a.id == e.agent))
            {
                agent.status = e.status;
            }
        });
        // El evento puede llegar antes que el agente (recién lanzado) esté en la
        // caché, o mientras un `get_project` anterior al cambio sigue en vuelo y lo
        // pisaría al volver: se pide el estado de nuevo (los cambios de estado son raros).
        store.refresh_project();
    });
    listen(event::AGENT_IDLE, move |e: AgentEvent| {
        store.agent_idle(e.agent)
    });
    listen(event::FILES_CHANGED, move |e: FilesChangedEvent| {
        store.fs_change.set((e.worktree, e.paths));
        store.fs_tick.update(|t| *t += 1);
    });
    listen(event::GIT_CHANGED, move |e: WorktreeEvent| {
        if store.active_worktree.get_untracked() == Some(e.worktree) {
            store.bump_git();
        }
    });
    listen(event::TERMINALS_CHANGED, move |_: ()| {
        store.refresh_terminals()
    });
}

#[component]
fn Workspace() -> impl IntoView {
    let store = expect_context::<Store>();
    // Las terminales viven en el backend mientras el proyecto está abierto.
    store.refresh_terminals();

    // Status y resumen git del worktree activo; se recargan con cada `git:changed`.
    // Las respuestas pueden llegar desordenadas (ráfagas de eventos, cambio de
    // worktree): solo se aplica la de la petición más reciente.
    let req = StoredValue::new(0u64);
    Effect::new(move |_| {
        store.git_tick.track();
        let worktree = store.active_worktree.get();
        req.update_value(|n| *n += 1);
        let mine = req.get_value();
        // `try_`: el espacio de trabajo pudo desmontarse (proyecto cerrado) mientras tanto.
        let current = move || req.try_get_value() == Some(mine);
        spawn_local(async move {
            if let Some(wt) = worktree {
                let res = ipc::git_status(wt).await;
                if !current() {
                    return;
                }
                match res {
                    Ok(s) => store.status.set(s),
                    Err(e) if e.code == "WORKTREE_MISSING" => store.status.set(Vec::new()),
                    Err(e) => {
                        store.status.set(Vec::new());
                        store.report(e);
                    }
                }
            }
            if let Ok(o) = ipc::git_overview().await {
                if current() {
                    store.overview.set(Some(o));
                }
            }
        });
    });

    // Redimensionar paneles: el divisor inicia el arrastre y la ventana lo sigue
    // (el puntero puede pasar por encima de xterm o CodeMirror mientras tanto).
    let drag = RwSignal::new(None::<Drag>);
    let finish = move || {
        if drag.try_get_untracked().flatten().is_some() {
            drag.set(None);
            store.save_panes();
        }
    };
    let on_move = window_event_listener(leptos::ev::pointermove, move |ev| {
        let Some(d) = drag.try_get_untracked().flatten() else {
            return;
        };
        // Se soltó el botón fuera de la ventana: no llegó `pointerup`.
        if ev.buttons() & 1 == 0 {
            finish();
            return;
        }
        let dx = ev.client_x() - d.start_x;
        let width = match store.panes.with_untracked(|p| p.get(d.pane).side) {
            Side::Left => d.start_width + dx,
            Side::Right => d.start_width - dx,
        };
        let viewport = viewport().0;
        store.panes.update(|p| p.set_width(d.pane, width, viewport));
    });
    let on_up = window_event_listener(leptos::ev::pointerup, move |_| finish());
    let on_cancel = window_event_listener(leptos::ev::pointercancel, move |_| finish());
    on_cleanup(move || {
        on_move.remove();
        on_up.remove();
        on_cancel.remove();
    });

    view! {
        <div
            class="shell"
            class:resizing=move || drag.with(Option::is_some)
            class:entry-dragging=move || store.entry_drag.with(Option::is_some)
        >
            <div class="docks">
                <DockedPane pane=Pane::Features drag>
                    <AgentsPanel/>
                </DockedPane>
                <MainView/>
                <DockedPane pane=Pane::Explorer drag>
                    <Explorer/>
                </DockedPane>
            </div>
            <StatusBar/>
        </div>
    }
}

/// Arrastre en curso de un divisor.
#[derive(Debug, Clone, Copy)]
struct Drag {
    pane: Pane,
    start_x: i32,
    start_width: i32,
}

/// Panel lateral acoplado a su lado (`order` de flexbox, sin remontarlo al moverlo)
/// con su divisor hacia la vista central.
#[component]
fn DockedPane(pane: Pane, drag: RwSignal<Option<Drag>>, children: Children) -> impl IntoView {
    let store = expect_context::<Store>();
    let order = move || store.panes.with(|p| p.order(pane));
    let width = move || store.panes.with(|p| p.get(pane).width);
    view! {
        <div
            class="dock"
            style:order=move || order().0.to_string()
            style:width=move || format!("{}px", width())
        >
            {children()}
        </div>
        <div
            class="dock-handle"
            class:active=move || drag.with(|d| d.is_some_and(|d| d.pane == pane))
            style:order=move || order().1.to_string()
            role="separator"
            aria-orientation="vertical"
            aria-label=format!("Redimensionar {}", pane.label())
            title="Arrastra para redimensionar · doble clic: ancho por defecto"
            on:pointerdown=move |ev| {
                if ev.button() != 0 {
                    return;
                }
                ev.prevent_default();
                drag.set(Some(Drag {
                    pane,
                    start_x: ev.client_x(),
                    start_width: store.panes.with_untracked(|p| p.get(pane).width),
                }));
            }
            on:dblclick=move |_| {
                let viewport = viewport().0;
                store.panes.update(|p| p.set_width(pane, Panes::default_width(pane), viewport));
                store.save_panes();
            }
        ></div>
    }
}

/// Modal de confirmación con el tema de la app (ver `Store::ask`).
#[component]
fn ConfirmDialog() -> impl IntoView {
    let store = expect_context::<Store>();
    let _keys = window_event_listener(leptos::ev::keydown, move |ev| {
        if store.confirm.with_untracked(|c| c.is_none()) {
            return;
        }
        match ev.key().as_str() {
            "Escape" => store.answer(None),
            "Enter" => store.answer(Some(0)),
            _ => return,
        }
        ev.prevent_default();
        ev.stop_propagation();
    });
    move || {
        store
            .confirm
            .with(|c| c.as_ref().map(|c| (c.message.clone(), c.choices.clone())))
            .map(|(message, choices)| {
                view! {
                    <div class="backdrop over" on:click=move |_| store.answer(None)></div>
                    <section class="confirm" role="alertdialog" aria-modal="true">
                        <p class="confirm-message">{message}</p>
                        <div class="confirm-actions">
                            <button id="confirm-cancel" on:click=move |_| store.answer(None)>
                                "Cancelar"
                            </button>
                            {choices
                                .into_iter()
                                .enumerate()
                                .rev()
                                .map(|(i, label)| {
                                    let primary = i == 0;
                                    view! {
                                        <button
                                            id=if primary {
                                                "confirm-accept".to_owned()
                                            } else {
                                                format!("confirm-choice-{i}")
                                            }
                                            class:primary=primary
                                            autofocus=primary
                                            on:click=move |_| store.answer(Some(i))
                                        >
                                            {label}
                                        </button>
                                    }
                                })
                                .collect_view()}
                        </div>
                    </section>
                }
            })
    }
}

/// Aviso de versión nueva ya descargada (ver docs/updates.md). Nunca reinicia
/// solo: si no se acepta, se instala al cerrar la app.
#[component]
fn UpdateBanner() -> impl IntoView {
    let store = expect_context::<Store>();
    let update = RwSignal::new(None::<UpdateDto>);
    let dismissed = RwSignal::new(false);
    let installing = RwSignal::new(false);
    // Primero el evento y después la consulta: la descarga pudo terminar antes de
    // montarse la UI (o esta es una ventana abierta más tarde).
    listen(event::UPDATE_READY, move |u: UpdateDto| update.set(Some(u)));
    spawn_local(async move {
        if let Ok(Some(u)) = ipc::update_status().await {
            update.set(Some(u));
        }
    });

    let install = move |_| {
        installing.set(true);
        spawn_local(async move {
            let mut res = ipc::install_update(false).await;
            if matches!(&res, Err(e) if e.code == "UPDATE_BLOCKED")
                && store
                    .ask(
                        "Hay agentes en ejecución o cambios sin guardar (en esta u otra ventana). \
                         Al reiniciar para actualizar se detendrán y se perderán los cambios \
                         sin guardar. ¿Continuar?",
                    )
                    .await
            {
                res = ipc::install_update(true).await;
            }
            // Si todo fue bien la app se reinicia y no se llega aquí.
            installing.set(false);
            match res {
                Err(e) if e.code != "UPDATE_BLOCKED" => store.report(e),
                _ => {}
            }
        });
    };

    move || {
        let u = update.get().filter(|_| !dismissed.get())?;
        Some(view! {
            <div class="update-banner" role="status" title=u.notes.clone().unwrap_or_default()>
                <span>{format!("Nueva versión {} disponible", u.version)}</span>
                <button
                    id="update-install"
                    class="primary"
                    disabled=move || installing.get()
                    on:click=install
                >
                    {move || if installing.get() { "Instalando…" } else { "Reiniciar para actualizar" }}
                </button>
                <button
                    class="icon"
                    title="Más tarde (se instalará al cerrar Gryphus)"
                    aria-label="Más tarde"
                    on:click=move |_| dismissed.set(true)
                >
                    "×"
                </button>
            </div>
        })
    }
}

#[component]
fn ErrorToast() -> impl IntoView {
    let store = expect_context::<Store>();
    move || {
        store.error.get().map(|message| {
            view! {
                <div class="toast" role="alert" on:click=move |_| store.error.set(None)>
                    {message}
                    <span class="muted">" (clic para cerrar)"</span>
                </div>
            }
        })
    }
}
