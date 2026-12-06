//! Diálogo "Nuevo proyecto": nombre y ubicación de una carpeta nueva que Gryphus
//! crea con un repositorio git (commit inicial vacío) y abre como cualquier otro.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::prefs;
use crate::ipc;
use crate::logic;
use crate::store::Store;

/// Última ubicación usada (se propone la próxima vez).
const PARENT_KEY: &str = "gryphus.new-project-parent";

#[component]
pub fn NewProjectDialog() -> impl IntoView {
    let store = expect_context::<Store>();
    let name = RwSignal::new(String::new());
    // La última ubicación usada o, si no hay, la carpeta que contiene el proyecto abierto.
    let initial_parent = prefs::load(PARENT_KEY)
        .filter(|p| !p.trim().is_empty())
        .or_else(|| {
            store.project.with_untracked(|p| {
                p.as_ref()
                    .and_then(|p| logic::parent_folder(&p.root).map(str::to_owned))
            })
        })
        .unwrap_or_default();
    let parent = RwSignal::new(initial_parent);
    let error = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let close = move || store.new_project_open.set(false);
    let _esc = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" && store.confirm.with_untracked(Option::is_none) {
            close();
        }
    });

    let pick = move |_| {
        spawn_local(async move {
            match ipc::pick_folder().await {
                Ok(Some(folder)) => {
                    let _ = parent.try_set(folder);
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = error.try_set(Some(e.message));
                }
            }
        });
    };
    let ready = move || {
        !busy.get() && !name.with(|n| n.trim().is_empty()) && !parent.with(|p| p.trim().is_empty())
    };
    let preview = move || {
        let (p, n) = (parent.get(), name.get());
        if p.trim().is_empty() || n.trim().is_empty() {
            None
        } else {
            Some(logic::child_path(&p, &n))
        }
    };
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if !ready() {
            return;
        }
        let (p, n) = (
            parent.get_untracked().trim().to_owned(),
            name.get_untracked(),
        );
        busy.set(true);
        error.set(None);
        prefs::save(PARENT_KEY, &p);
        spawn_local(async move {
            match store.create_project(p, n).await {
                Ok(()) => store.new_project_open.set(false),
                Err(e) => {
                    let _ = error.try_set(Some(format!("{} — {}", e.message, e.code)));
                    let _ = busy.try_set(false);
                }
            }
        });
    };

    let input = NodeRef::<leptos::html::Input>::new();
    input.on_load(move |el| {
        request_animation_frame(move || {
            let _ = el.focus();
        });
    });

    view! {
        <div class="backdrop" on:click=move |_| close()></div>
        <section class="settings new-project" role="dialog" aria-label="Nuevo proyecto">
            <header class="settings-header">
                <h2>"Nuevo proyecto"</h2>
                <button class="icon" title="Cerrar (Esc)" on:click=move |_| close()>"✕"</button>
            </header>
            <form on:submit=submit>
                <label>
                    "Nombre de la carpeta"
                    <input
                        id="new-project-name"
                        node_ref=input
                        placeholder="p. ej. mi-app"
                        spellcheck="false"
                        autocomplete="off"
                        prop:value=move || name.get()
                        on:input=move |ev| name.set(event_target_value(&ev))
                    />
                </label>
                <label>
                    "Ubicación"
                    <div class="row">
                        <input
                            id="new-project-parent"
                            placeholder="Carpeta donde se creará"
                            spellcheck="false"
                            prop:value=move || parent.get()
                            on:input=move |ev| parent.set(event_target_value(&ev))
                        />
                        <button type="button" id="new-project-pick" on:click=pick>
                            "Elegir…"
                        </button>
                    </div>
                </label>
                <p class="new-project-preview muted">
                    {move || match preview() {
                        Some(path) => view! {
                            "Se creará "
                            <code>{path}</code>
                            " con un repositorio git (branch por defecto de tu git y un commit inicial vacío)."
                        }
                            .into_any(),
                        None => "Se creará una carpeta nueva con un repositorio git listo para crear features."
                            .into_any(),
                    }}
                </p>
                {move || error.get().map(|e| view! { <p class="new-project-error" role="alert">{e}</p> })}
                <footer class="settings-footer">
                    <button type="button" on:click=move |_| close()>"Cancelar"</button>
                    <button id="new-project-create" type="submit" class="primary" disabled=move || !ready()>
                        {move || if busy.get() { "Creando…" } else { "Crear y abrir" }}
                    </button>
                </footer>
            </form>
        </section>
    }
}
