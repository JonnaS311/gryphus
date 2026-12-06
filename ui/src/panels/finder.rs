//! Buscador de archivos del worktree activo (Ctrl+G, ⌘G en macOS): se escribe
//! parte del nombre o de la ruta (búsqueda difusa, ver `fuzzy`), ↑↓ eligen y Enter
//! abre el archivo en el editor. Sin texto muestra primero las pestañas abiertas.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::dom;
use crate::bridge::icons as bridge_icons;
use crate::fuzzy;
use crate::icons;
use crate::ipc;
use crate::layout::CenterView;
use crate::logic;
use crate::store::{OpenFile, Store};

/// Resultados que se muestran como mucho.
const MAX_RESULTS: usize = 80;

#[component]
pub fn FileFinder() -> impl IntoView {
    let store = expect_context::<Store>();
    let worktree = store.active_worktree.get_untracked();
    let query = RwSignal::new(String::new());
    let selected = RwSignal::new(0usize);
    // `None` mientras se carga la lista.
    let files = RwSignal::new(None::<Vec<String>>);
    let close = move || store.finder_open.set(false);

    if let Some(wt) = worktree {
        spawn_local(async move {
            let list = match ipc::list_files(wt).await {
                Ok(list) => list,
                Err(e) => {
                    store.report(e);
                    Vec::new()
                }
            };
            let _ = files.try_set(Some(list));
        });
    }

    // (ruta, posiciones que coinciden)
    let results = Memo::new(move |_| {
        let q = query.get();
        files.with(|files| {
            let Some(files) = files else {
                return Vec::new();
            };
            if q.trim().is_empty() {
                // Las pestañas abiertas de este worktree primero.
                let mut out: Vec<String> = store.open_files.with_untracked(|tabs| {
                    tabs.iter()
                        .filter(|f| Some(f.worktree) == worktree)
                        .map(|f| f.path.clone())
                        .collect()
                });
                out.extend(
                    files
                        .iter()
                        .filter(|f| !out.contains(f))
                        .take(MAX_RESULTS)
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                out.truncate(MAX_RESULTS);
                return out.into_iter().map(|p| (p, Vec::new())).collect();
            }
            fuzzy::rank(&q, files, MAX_RESULTS)
                .into_iter()
                .map(|(i, m)| (files[i].clone(), m.positions))
                .collect::<Vec<_>>()
        })
    });
    // Escribir vuelve al primer resultado.
    Effect::new(move |_| {
        query.track();
        selected.set(0);
    });
    // El elegido siempre a la vista.
    Effect::new(move |_| {
        selected.track();
        request_animation_frame(|| dom::scroll_selected(".finder-item.selected"));
    });

    let open = move |path: String| {
        let Some(worktree) = worktree else { return };
        close();
        store.open_file.set(Some(OpenFile { worktree, path }));
        store.show_view(CenterView::Editor);
    };
    let open_selected = move || {
        let path = results.with_untracked(|r| r.get(selected.get_untracked()).map(|r| r.0.clone()));
        if let Some(path) = path {
            open(path);
        }
    };
    let on_key = move |ev: leptos::ev::KeyboardEvent| {
        let total = results.with_untracked(Vec::len);
        match ev.key().as_str() {
            "ArrowDown" if total > 0 => selected.update(|s| *s = (*s + 1) % total),
            "ArrowUp" if total > 0 => selected.update(|s| *s = (*s + total - 1) % total),
            "PageDown" if total > 0 => selected.update(|s| *s = (*s + 10).min(total - 1)),
            "PageUp" => selected.update(|s| *s = s.saturating_sub(10)),
            "Enter" => open_selected(),
            "Escape" => close(),
            _ => return,
        }
        ev.prevent_default();
        ev.stop_propagation();
    };

    let input = NodeRef::<leptos::html::Input>::new();
    input.on_load(move |el| {
        request_animation_frame(move || {
            let _ = el.focus();
        });
    });
    let label = move || {
        store.project.with(|p| {
            p.as_ref()
                .zip(worktree)
                .and_then(|(p, wt)| logic::worktree(p, wt))
                .map(logic::worktree_label)
                .unwrap_or_default()
        })
    };
    let footer = move || match files.with(|f| f.as_ref().map(Vec::len)) {
        None => "Cargando archivos…".to_owned(),
        Some(n) if n >= gryphus_ipc::LIST_FILES_LIMIT => {
            format!("Solo se buscan los primeros {n} archivos")
        }
        Some(n) => format!("{n} archivos"),
    };

    view! {
        <div class="backdrop" on:click=move |_| close()></div>
        <section class="finder" role="dialog" aria-label="Buscar archivo">
            <input
                id="finder-input"
                node_ref=input
                placeholder=move || format!("Buscar archivo en {}", label())
                spellcheck="false"
                autocomplete="off"
                prop:value=move || query.get()
                on:input=move |ev| query.set(event_target_value(&ev))
                on:keydown=on_key
            />
            <ul class="finder-list" role="listbox">
                {move || {
                    results
                        .get()
                        .into_iter()
                        .enumerate()
                        .map(|(i, (path, positions))| {
                            let (dir, name, offset) = fuzzy::split_path(&path);
                            let paint = |text: &str, offset: usize| {
                                fuzzy::segments(text, offset, &positions)
                                    .into_iter()
                                    .map(|(t, hit)| {
                                        if hit {
                                            view! { <span class="finder-hit">{t}</span> }.into_any()
                                        } else {
                                            t.into_any()
                                        }
                                    })
                                    .collect_view()
                            };
                            let icon = icons::url(&icons::file_icon(name, bridge_icons::get));
                            let (name_view, dir_view) = (paint(name, offset), paint(dir, 0));
                            let target = path.clone();
                            view! {
                                <li
                                    class="finder-item"
                                    class:selected=move || selected.get() == i
                                    role="option"
                                    aria-selected=move || (selected.get() == i).to_string()
                                    title=path.clone()
                                    data-path=path.clone()
                                    on:mousemove=move |_| {
                                        if selected.get_untracked() != i {
                                            selected.set(i);
                                        }
                                    }
                                    on:click=move |_| open(target.clone())
                                >
                                    <img class="ficon" alt="" src=icon/>
                                    <span class="finder-name ellipsis">{name_view}</span>
                                    <span class="finder-dir muted ellipsis">{dir_view}</span>
                                </li>
                            }
                        })
                        .collect_view()
                }}
            </ul>
            <Show when=move || {
                files.with(Option::is_some) && results.with(Vec::is_empty)
            }>
                <p class="finder-empty muted">"Ningún archivo coincide."</p>
            </Show>
            <footer class="finder-footer muted">
                <span>"↑↓ elegir · Enter abrir · Esc cerrar"</span>
                <span>{footer}</span>
            </footer>
        </section>
    }
}
