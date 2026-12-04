//! Panel izquierdo: features → worktrees y agentes. Las features se reordenan
//! arrastrando su cabecera (o con "Mover arriba/abajo" del menú contextual); el
//! orden es preferencia de la UI y se guarda por proyecto (`Store::move_feature`).

use gryphus_ipc::{AgentDto, FeatureDto, WorktreeChoiceDto};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::dom;
use crate::ipc;
use crate::logic;
use crate::panels::InlineRename;
use crate::store::{MenuTarget, RenameTarget, Store};

/// Píxeles que hay que mover el puntero para que un clic en una cabecera pase a arrastre.
const DRAG_THRESHOLD: i32 = 6;

/// Arrastre de una feature para cambiarla de posición. Va con eventos del puntero,
/// como el del explorador (con el soltar de archivos de Tauri, WebView2 no entrega
/// los `drop` de HTML5).
#[derive(Clone, Copy)]
struct FeatureDrag {
    /// Feature pulsada y dónde, mientras no se suelte el botón.
    press: StoredValue<Option<(u64, i32, i32)>>,
    /// Feature que se arrastra (ya pasó el umbral).
    dragging: RwSignal<Option<u64>>,
    /// Dónde caería: antes de esa feature, o al final (`Some(None)`).
    target: RwSignal<Option<Option<u64>>>,
    /// Posición del puntero (para la etiqueta que lo sigue).
    pos: RwSignal<(i32, i32)>,
    /// El último `pointerup` terminó un arrastre: el `click` que le sigue no cuenta.
    swallow_click: StoredValue<bool>,
}

impl FeatureDrag {
    /// `true` si el clic viene de soltar un arrastre (y lo consume).
    fn take_click(&self) -> bool {
        let swallow = self.swallow_click.get_value();
        self.swallow_click.set_value(false);
        swallow
    }
}

#[component]
pub fn AgentsPanel() -> impl IntoView {
    let store = expect_context::<Store>();
    let (creating, set_creating) = signal(false);
    let features = move || store.features_in_order();
    let drag = FeatureDrag {
        press: StoredValue::new(None),
        dragging: RwSignal::new(None),
        target: RwSignal::new(None),
        pos: RwSignal::new((0, 0)),
        swallow_click: StoredValue::new(false),
    };
    provide_context(drag);

    let reset = move || {
        drag.press.set_value(None);
        if drag.dragging.get_untracked().is_some() {
            drag.dragging.set(None);
        }
        if drag.target.get_untracked().is_some() {
            drag.target.set(None);
        }
    };
    let on_move = window_event_listener(leptos::ev::pointermove, move |ev| {
        let Some((id, x, y)) = drag.press.try_get_value().flatten() else {
            return;
        };
        // Se soltó el botón fuera de la ventana: no llegó `pointerup`.
        if ev.buttons() & 1 == 0 {
            reset();
            return;
        }
        let (cx, cy) = (ev.client_x(), ev.client_y());
        if drag.dragging.get_untracked().is_none() {
            if (cx - x).abs() <= DRAG_THRESHOLD && (cy - y).abs() <= DRAG_THRESHOLD {
                return;
            }
            store.menu.set(None);
            drag.dragging.set(Some(id));
        }
        drag.pos.set((cx, cy));
        // Soltar donde ya está no cambia nada: sin indicador.
        let target = dom::feature_drop_at(f64::from(cx), f64::from(cy)).filter(|before| {
            let order = store.feature_ids_in_order();
            logic::move_feature_before(&order, id, *before) != order
        });
        if drag.target.get_untracked() != target {
            drag.target.set(target);
        }
    });
    let on_up = window_event_listener(leptos::ev::pointerup, move |_| {
        if drag.press.try_get_value().flatten().is_none() {
            return;
        }
        if let Some(id) = drag.dragging.get_untracked() {
            drag.swallow_click.set_value(true);
            if let Some(before) = drag.target.get_untracked() {
                store.move_feature(id, before);
            }
        }
        reset();
    });
    let on_cancel = window_event_listener(leptos::ev::pointercancel, move |_| {
        if drag.press.try_get_value().flatten().is_some() {
            reset();
        }
    });
    let on_key = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" && drag.press.try_get_value().flatten().is_some() {
            reset();
        }
    });
    on_cleanup(move || {
        on_move.remove();
        on_up.remove();
        on_cancel.remove();
        on_key.remove();
    });
    let ghost = move || {
        drag.dragging.get().map(|id| {
            let name = store
                .project
                .with(|p| {
                    p.as_ref()
                        .and_then(|p| logic::feature(p, id))
                        .map(|f| f.name.clone())
                })
                .unwrap_or_default();
            let (x, y) = drag.pos.get();
            view! {
                <div
                    class="drag-ghost"
                    style:left=format!("{}px", x + 14)
                    style:top=format!("{}px", y + 10)
                >
                    <span>{name}</span>
                    <span class="muted">"mover aquí"</span>
                </div>
            }
        })
    };

    view! {
        <aside class="pane pane-left" class:feature-dragging=move || drag.dragging.with(Option::is_some)>
            <header class="pane-header">
                <h2 class="pane-title">"Features"</h2>
                <button
                    id="new-feature"
                    class="icon"
                    title="Nueva feature"
                    on:click=move |_| set_creating.update(|c| *c = !*c)
                >
                    "+"
                </button>
            </header>
            <Show when=move || creating.get()>
                <NewFeatureForm open=set_creating/>
            </Show>
            <Show when=move || features().is_empty() && !creating.get()>
                <p class="hint">"Crea una feature con + para empezar."</p>
            </Show>
            // Con clave: cada refresco del proyecto (p. ej. un cambio de estado de un
            // agente) recreaba todas las features y reiniciaba lo elegido en
            // "Lanzar agente" (proveedor y worktree) mientras el usuario lo usaba.
            <For
                each=features
                key=|f| (f.id, f.worktrees.clone())
                children=|feature| view! { <FeatureItem feature/> }
            />
            <div
                class="feature-drop-end"
                class:active=move || drag.target.get() == Some(None)
            ></div>
            {ghost}
        </aside>
    }
}

#[component]
fn NewFeatureForm(open: WriteSignal<bool>) -> impl IntoView {
    let store = expect_context::<Store>();
    let (name, set_name) = signal(String::new());
    let (choice, set_choice) = signal(String::from("new"));
    let (base, set_base) = signal(String::new());
    let free = move || {
        store.project.with(|p| {
            p.as_ref()
                .map(|p| {
                    logic::unassigned_worktrees(p)
                        .into_iter()
                        .map(|w| (w.id, logic::worktree_label(w)))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    };
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let name = name.get_untracked();
        let worktree = match choice.get_untracked().parse::<u64>() {
            Ok(id) => WorktreeChoiceDto::Existing { id },
            Err(_) => WorktreeChoiceDto::New {
                base: Some(base.get_untracked()),
            },
        };
        let initial = store
            .settings
            .with_untracked(|s| s.initial_agent().map(str::to_owned));
        spawn_local(async move {
            match ipc::create_feature(name, worktree).await {
                Ok(id) => {
                    open.set(false);
                    store.selected_feature.set(Some(id));
                    match initial {
                        Some(provider) => launch_initial_agent(store, id, provider).await,
                        None => store.refresh_project(),
                    }
                }
                Err(e) => store.report(e),
            }
        });
    };

    view! {
        <form class="new-feature" on:submit=submit>
            <input
                id="feature-name"
                placeholder="nombre (p. ej. login)"
                required=true
                prop:value=name
                on:input=move |ev| set_name.set(event_target_value(&ev))
            />
            <select id="feature-worktree" on:change=move |ev| set_choice.set(event_target_value(&ev))>
                <option value="new" selected=true>"Worktree nuevo (feat/nombre)"</option>
                {move || {
                    free()
                        .into_iter()
                        .map(|(id, label)| {
                            view! { <option value=id.to_string()>{format!("Usar {label}")}</option> }
                        })
                        .collect_view()
                }}
            </select>
            <Show when=move || choice.get() == "new">
                <input
                    placeholder="desde (opcional: branch base)"
                    prop:value=base
                    on:input=move |ev| set_base.set(event_target_value(&ev))
                />
            </Show>
            <div class="row">
                <button id="create-feature" type="submit" class="primary">"Crear"</button>
                <button type="button" on:click=move |_| open.set(false)>"Cancelar"</button>
            </div>
        </form>
    }
}

/// Lanza el agente inicial de Configuración en el primer worktree de la feature recién creada.
async fn launch_initial_agent(store: Store, feature: u64, provider: String) {
    let project = match ipc::get_project().await {
        Ok(Some(p)) => p,
        Ok(None) => return store.refresh_project(),
        Err(e) => {
            store.report(e);
            return store.refresh_project();
        }
    };
    let worktree = logic::feature(&project, feature).and_then(|f| f.worktrees.first().copied());
    let available = project
        .providers
        .iter()
        .any(|p| p.id == provider && p.available);
    let Some(worktree) = worktree else {
        return store.refresh_project();
    };
    if !available {
        store.error.set(Some(format!(
            "El agente inicial «{provider}» no está instalado; la feature se creó sin agente."
        )));
        return store.refresh_project();
    }
    let result = ipc::spawn_agent(feature, worktree, provider).await;
    store.refresh_project();
    match result {
        Ok(agent) => store.select_agent(agent, worktree, feature),
        Err(e) => store.report(e),
    }
}

fn delete_feature(store: Store, id: u64) {
    spawn_local(async move {
        // Una sola pregunta con tres salidas: antes, "Cancelar" en la segunda
        // pregunta (worktrees) no abortaba, sino que borraba conservando worktrees.
        // Sus consolas abiertas se cierran con ella (lo hace el backend).
        let active = store
            .project
            .with_untracked(|p| p.as_ref().map_or(0, |p| logic::active_agents_of(p, id)));
        let remove = match store
            .choose(
                logic::delete_feature_question(active),
                [
                    "Eliminar con sus worktrees",
                    "Eliminar y conservar worktrees",
                ],
            )
            .await
        {
            Some(0) => true,
            Some(_) => false,
            None => return,
        };
        let mut result = ipc::delete_feature(id, remove, false).await;
        if matches!(&result, Err(e) if e.code == "CONFLICT")
            && store
                .ask("Hay cambios sin commit en sus worktrees. ¿Eliminar de todas formas?")
                .await
        {
            result = ipc::delete_feature(id, remove, true).await;
        }
        match result {
            Ok(()) => store.refresh_project(),
            Err(e) => store.report(e),
        }
    });
}

#[component]
fn FeatureItem(feature: FeatureDto) -> impl IntoView {
    let store = expect_context::<Store>();
    let drag = expect_context::<FeatureDrag>();
    let id = feature.id;
    // El elegido en el menú contextual o, si no hay, según su orden de creación (las
    // creadas seguidas tienen colores distintos). No sigue el orden mostrado: así no
    // cambia al arrastrarla. Reactivo porque `<For>` conserva el componente.
    let hue = move || {
        if let Some(h) = store.feature_colors.with(|c| c.get(&id).copied()) {
            return h;
        }
        store.project.with(|p| {
            let index = p
                .as_ref()
                .and_then(|p| p.features.iter().position(|f| f.id == id))
                .unwrap_or(0);
            logic::feature_hue(index)
        })
    };
    let collapsed = move || store.is_collapsed(id);
    let agent_count = move || {
        store
            .project
            .with(|p| p.as_ref().map_or(0, |p| logic::agents_of(p, id).len()))
    };
    let show_count = move || collapsed() && agent_count() != 0;
    let agents = move || {
        store.project.with(|p| {
            p.as_ref()
                .map(|p| {
                    logic::agents_of(p, id)
                        .into_iter()
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    };
    let worktrees = feature.worktrees.clone();
    // Un agente de la feature terminó su tarea y espera instrucciones.
    let pending = move || store.pending_agent_of(id);
    let review = move |ev: leptos::ev::MouseEvent| {
        ev.stop_propagation();
        if let Some((agent, worktree)) = store.pending_agent_of(id) {
            if store.is_collapsed(id) {
                store.toggle_collapsed(id);
            }
            store.select_agent(agent, worktree, id);
        }
    };

    view! {
        <section
            class="feature"
            class:selected=move || store.selected_feature.get() == Some(id)
            class:attention=move || pending().is_some()
            class:collapsed=collapsed
            class:dragging=move || drag.dragging.get() == Some(id)
            class:drop-before=move || drag.target.get() == Some(Some(id))
            style=move || format!("--feature-hue: {}", hue())
            data-feature=feature.name.clone()
            data-feature-id=id.to_string()
        >
            <header
                class="feature-header"
                title="Clic para expandir o contraer · arrastra para moverla · clic derecho: color y posición"
                aria-expanded=move || (!collapsed()).to_string()
                on:contextmenu=move |ev| store.open_menu(&ev, MenuTarget::Feature(id))
                on:pointerdown=move |ev| {
                    drag.swallow_click.set_value(false);
                    if ev.button() == 0 {
                        drag.press.set_value(Some((id, ev.client_x(), ev.client_y())));
                    }
                }
                on:click=move |_| {
                    if drag.take_click() {
                        return;
                    }
                    store.selected_feature.set(Some(id));
                    store.toggle_collapsed(id);
                }
            >
                <span class="chev">{move || if collapsed() { "▸" } else { "▾" }}</span>
                <span class="feature-name">{feature.name.clone()}</span>
                <Show when=show_count>
                    <span class="feature-count" title="Agentes">{agent_count}</span>
                </Show>
                <Show when=move || pending().is_some()>
                    <button
                        class="attention-dot"
                        title="El agente terminó y espera instrucciones: clic para revisarlo"
                        aria-label="Revisar agente que terminó"
                        on:pointerdown=|ev| ev.stop_propagation()
                        on:click=review
                    ></button>
                </Show>
                <button
                    class="icon danger"
                    title="Eliminar feature"
                    on:pointerdown=|ev| ev.stop_propagation()
                    on:click=move |ev| {
                        ev.stop_propagation();
                        delete_feature(store, id);
                    }
                >
                    "×"
                </button>
            </header>
            <Show when=move || !collapsed()>
                <ul class="worktrees">
                    {worktrees.iter().map(|wt| view! { <WorktreeRow worktree=*wt/> }).collect_view()}
                </ul>
                <ul class="agents">
                    {move || agents().into_iter().map(|agent| view! { <AgentRow agent/> }).collect_view()}
                </ul>
                <NewAgent feature=id worktrees=worktrees.clone()/>
            </Show>
        </section>
    }
}

#[component]
fn WorktreeRow(worktree: u64) -> impl IntoView {
    let store = expect_context::<Store>();
    let label = move || {
        store.project.with(|p| {
            p.as_ref()
                .and_then(|p| logic::worktree(p, worktree))
                .map(logic::worktree_label)
                .unwrap_or_default()
        })
    };
    view! {
        <li
            class="worktree"
            class:active=move || store.active_worktree.get() == Some(worktree)
            title="Ver archivos y cambios de este worktree"
            on:click=move |_| store.active_worktree.set(Some(worktree))
        >
            <span class="glyph">"⎇"</span>
            {label}
        </li>
    }
}

#[component]
fn AgentRow(agent: AgentDto) -> impl IntoView {
    let store = expect_context::<Store>();
    let AgentDto {
        id,
        name,
        feature,
        worktree,
        provider,
        status,
    } = agent;
    let rename_target = RenameTarget::Agent(id);
    let renaming = {
        let t = rename_target.clone();
        move || store.is_renaming(&t)
    };
    let commit = move |new_name: String| {
        spawn_local(async move {
            match ipc::rename_agent(id, new_name).await {
                Ok(()) => store.refresh_project(),
                Err(e) => store.report(e),
            }
        });
    };
    let (class, label) = logic::status_badge(&status);
    let active = status.is_active();
    let stop = move |ev: leptos::ev::MouseEvent| {
        ev.stop_propagation();
        spawn_local(async move {
            if let Err(e) = ipc::stop_agent(id).await {
                store.report(e);
            }
        });
    };
    let restart = move |ev: leptos::ev::MouseEvent| {
        ev.stop_propagation();
        spawn_local(async move {
            match ipc::restart_agent(id).await {
                Ok(()) => store.select_agent(id, worktree, feature),
                Err(e) => store.report(e),
            }
        });
    };
    let remove = move |ev: leptos::ev::MouseEvent| {
        ev.stop_propagation();
        spawn_local(async move {
            if !store.ask("¿Quitar este agente de la lista?").await {
                return;
            }
            match ipc::remove_agent(id).await {
                Ok(()) => {
                    if store.selected_agent.get_untracked() == Some(id) {
                        store.selected_agent.set(None);
                    }
                    store.refresh_project();
                }
                Err(e) => store.report(e),
            }
        });
    };

    view! {
        <li
            class="agent"
            class:selected=move || store.selected_agent.get() == Some(id)
            class:attention=move || store.attention.with(|set| set.contains(&id))
            data-agent=id.to_string()
            title="Clic derecho para renombrar"
            on:click=move |_| store.select_agent(id, worktree, feature)
            on:contextmenu=move |ev| store.open_menu(&ev, MenuTarget::Agent(id))
        >
            <span class=format!("dot {class}") title=label.clone()></span>
            <Show
                when=renaming
                fallback={
                    let name = name.clone();
                    move || view! { <span class="agent-name ellipsis">{name.clone()}</span> }
                }
            >
                <InlineRename initial=name.clone() target=rename_target.clone() on_commit=commit/>
            </Show>
            <span class="agent-provider muted">{provider}</span>
            <span class="agent-status muted">{label}</span>
            <span class="actions">
                {if active {
                    view! { <button class="icon" title="Detener" on:click=stop>"■"</button> }.into_any()
                } else {
                    view! {
                        <button class="icon" title="Reiniciar" on:click=restart>"↻"</button>
                        <button class="icon danger" title="Quitar" on:click=remove>"×"</button>
                    }
                        .into_any()
                }}
            </span>
        </li>
    }
}

#[component]
fn NewAgent(feature: u64, worktrees: Vec<u64>) -> impl IntoView {
    let store = expect_context::<Store>();
    let first = worktrees.first().copied().unwrap_or_default();
    let (worktree, set_worktree) = signal(first);
    let providers = move || {
        store
            .project
            .with(|p| p.as_ref().map(|p| p.providers.clone()).unwrap_or_default())
    };
    let first_available = move || {
        providers()
            .into_iter()
            .find(|p| p.available)
            .map(|p| p.id)
            .unwrap_or_else(|| "claude".into())
    };
    let (provider, set_provider) = signal(first_available());
    let multiple = worktrees.len() > 1;
    let worktree_options = worktrees.clone();

    let launch = move |_| {
        let provider = provider.get_untracked();
        let wt = worktree.get_untracked();
        spawn_local(async move {
            match ipc::spawn_agent(feature, wt, provider).await {
                Ok(agent) => {
                    store.refresh_project();
                    store.select_agent(agent, wt, feature);
                }
                Err(e) => {
                    store.refresh_project();
                    store.report(e);
                }
            }
        });
    };

    view! {
        <div class="new-agent">
            <select class="provider" on:change=move |ev| set_provider.set(event_target_value(&ev))>
                {move || {
                    providers()
                        .into_iter()
                        .map(|p| {
                            let label = if p.available {
                                p.id.clone()
                            } else {
                                format!("{} (no instalado)", p.id)
                            };
                            let selected = p.id == provider.get_untracked();
                            view! {
                                <option value=p.id.clone() disabled=!p.available selected=selected>
                                    {label}
                                </option>
                            }
                        })
                        .collect_view()
                }}
            </select>
            <Show when=move || multiple>
                <select on:change=move |ev| {
                    set_worktree.set(event_target_value(&ev).parse().unwrap_or(first))
                }>
                    {worktree_options
                        .iter()
                        .map(|id| {
                            let label = store
                                .project
                                .with_untracked(|p| {
                                    p.as_ref()
                                        .and_then(|p| logic::worktree(p, *id))
                                        .map(logic::worktree_label)
                                })
                                .unwrap_or_default();
                            view! { <option value=id.to_string()>{label}</option> }
                        })
                        .collect_view()}
                </select>
            </Show>
            <button class="launch" on:click=launch>"Lanzar agente"</button>
        </div>
    }
}
