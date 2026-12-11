//! Diff del worktree activo: cambios sin commit o todo lo hecho desde el
//! merge-base con la rama base. Un agente se revisa por su worktree.
//!
//! - A la izquierda, el panel de publicación (`views::publish`: rama, commit,
//!   push y pull request) y los archivos en un árbol de carpetas como el de
//!   GitHub (`diff_tree`), con casillas para elegir qué entra en el commit; el
//!   diff se muestra en ese mismo orden.
//! - Ctrl+F (⌘F) abre una barra para buscar texto en el diff (`find`): Enter y
//!   Mayús+Enter recorren los aciertos, Esc la cierra.
//! - Un diff grande no se pinta entero (`diff_budget`): los archivos que no caben
//!   salen plegados, con un botón para verlos.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gryphus_ipc::{BranchStatusDto, DiffDto, FileDiffDto, HunkDto, LineKindDto};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::dom;
use crate::bridge::highlight as bridge_highlight;
use crate::bridge::icons as bridge_icons;
use crate::diff_budget::{self, Shown};
use crate::diff_tree::{self, TreeRow};
use crate::find;
use crate::icons;
use crate::ipc;
use crate::layout::{CenterView, SearchKey};
use crate::logic;
use crate::publish::{self, Check, PrLookup};
use crate::store::{OpenFile, Store};

use super::publish::{BranchCard, CommitBox, DiffMode, PrDialog, PublishCtx};

/// Commits de la rama que envía el backend como mucho (`BRANCH_COMMITS_SHOWN`).
const BRANCH_COMMITS_LIMIT: usize = 20;

/// `id` del campo de búsqueda (para darle el foco con Ctrl+F).
const FIND_INPUT: &str = "diff-find-input";

/// Cuánto se muestra la marca de "copiada" en el botón de copiar la ruta.
const COPIED_FOR: Duration = Duration::from_millis(1500);

/// Aciertos de un hunk: (línea, inicio, fin, índice global del acierto).
type HunkHits = Vec<(usize, usize, usize, usize)>;

/// Búsqueda en el diff, compartida con cada hunk.
#[derive(Clone, Copy)]
struct DiffFind {
    /// Aciertos agrupados por (archivo, hunk).
    by_hunk: Memo<HashMap<(String, usize), HunkHits>>,
    /// Índice global del acierto actual (ya acotado al total).
    current: Memo<Option<usize>>,
}

#[component]
pub fn DiffView() -> impl IntoView {
    let store = expect_context::<Store>();
    let (diff, set_diff) = signal(None::<DiffDto>);
    let (selected, set_selected) = signal(None::<String>);
    let main_branch = move || {
        store.project.with(|p| {
            p.as_ref()
                .and_then(logic::main_worktree)
                .and_then(|w| w.branch.clone())
        })
    };

    let mode = RwSignal::new(DiffMode::Changes);
    let branch = RwSignal::new(None::<BranchStatusDto>);
    let changed_paths = Memo::new(move |_| {
        if mode.get() != DiffMode::Changes {
            return Vec::new();
        }
        diff.with(|d| {
            d.as_ref()
                .map(|d| d.files.iter().map(|f| f.path.clone()).collect())
                .unwrap_or_default()
        })
    });
    let ctx = PublishCtx {
        base_choice: RwSignal::new(None),
        branch,
        pr: RwSignal::new(PrLookup::Unknown),
        pr_tick: RwSignal::new(0),
        excluded: RwSignal::new(HashSet::new()),
        paths: changed_paths,
        notice: RwSignal::new(None),
        busy: RwSignal::new(false),
        dialog: RwSignal::new(false),
    };
    provide_context(ctx);

    // Memo: reorganizar las columnas sin mostrar u ocultar el diff no lo recarga.
    let shown = Memo::new(move |_| store.center.with(|c| c.is_visible(CenterView::Diff)));
    // Archivos plegados por tamaño que el usuario pidió ver.
    let expanded = RwSignal::new(HashSet::<String>::new());

    // Otro worktree: su selección, avisos y PR no son los de este.
    Effect::new(move |prev: Option<Option<u64>>| {
        let wt = store.active_worktree.get();
        if prev.is_some_and(|p| p != wt) {
            ctx.excluded.set(HashSet::new());
            expanded.set(HashSet::new());
            ctx.notice.set(None);
            ctx.pr.set(PrLookup::Unknown);
            ctx.dialog.set(false);
            ctx.base_choice.set(None);
            // Hasta que llegue el suyo, no mostrar la rama del worktree anterior.
            branch.set(None);
        }
        wt
    });

    // Estado de la rama: con cada cambio de git, de worktree o de base.
    let branch_req = StoredValue::new(0u64);
    Effect::new(move |_| {
        store.git_tick.track();
        let visible = shown.get();
        let worktree = store.active_worktree.get();
        let base = ctx.base_choice.get();
        let (true, Some(worktree)) = (visible, worktree) else {
            return;
        };
        branch_req.update_value(|n| *n += 1);
        let mine = branch_req.get_value();
        spawn_local(async move {
            let res = ipc::branch_status(worktree, base).await;
            if branch_req.try_get_value() != Some(mine) {
                return;
            }
            // Un fallo aquí no tapa el diff: la tarjeta simplemente no aparece. Solo
            // se repinta si cambió (con un agente escribiendo llega a cada momento y
            // cerraría el desplegable de la base).
            let next = res.ok();
            if branch.try_with_untracked(|b| *b != next) == Some(true) {
                branch.set(next);
            }
        });
    });

    // Pull request: solo de ramas publicadas y sin repetirlo en cada cambio de git
    // (pregunta a GitHub por la red).
    let pr_key = Memo::new(move |_| {
        if !shown.get() {
            return None;
        }
        let wt = store.active_worktree.get()?;
        branch.with(|b| {
            let b = b.as_ref()?;
            let name = b.branch.clone()?;
            Some((wt, name, b.has_remote && b.upstream.is_some()))
        })
    });
    let pr_req = StoredValue::new(0u64);
    Effect::new(move |_| {
        ctx.pr_tick.track();
        let Some((worktree, _, published)) = pr_key.get() else {
            return;
        };
        pr_req.update_value(|n| *n += 1);
        let mine = pr_req.get_value();
        if !published {
            ctx.pr.set(PrLookup::None);
            return;
        }
        spawn_local(async move {
            let res = ipc::pull_request(worktree).await;
            if pr_req.try_get_value() != Some(mine) {
                return;
            }
            let lookup = match res {
                Ok(Some(pr)) => PrLookup::Found(pr),
                Ok(None) => PrLookup::None,
                Err(e) => PrLookup::Unavailable(e.message),
            };
            if ctx.pr.try_with_untracked(|pr| *pr != lookup) == Some(true) {
                ctx.pr.set(lookup);
            }
        });
    });

    // Al volver a la app (p. ej. tras fusionar la PR en el navegador) se vuelve a
    // preguntar: así aparece "Archivar feature" sin cambiar de worktree.
    let focus = window_event_listener(leptos::ev::focus, move |_| {
        if pr_key.with_untracked(|k| k.as_ref().is_some_and(|(_, _, published)| *published)) {
            ctx.pr_tick.update(|t| *t += 1);
        }
    });

    // Base del modo "toda la rama": la elegida, la por defecto del repo o la del
    // worktree principal. `Memo`: recargar el estado de la rama no recarga el diff.
    let branch_base = Memo::new(move |_| {
        ctx.base_choice
            .get()
            .or_else(|| branch.with(|b| b.as_ref().and_then(|b| b.base.clone())))
            .or_else(main_branch)
    });

    // Solo se aplica la respuesta de la petición más reciente: si no, un diff lento
    // de otro worktree (o de la otra base) podía quedarse en pantalla.
    let req = StoredValue::new(0u64);
    let loaded = RwSignal::new(false);
    Effect::new(move |_| {
        store.git_tick.track();
        let visible = shown.get();
        let worktree = store.active_worktree.get();
        let base = match mode.get() {
            DiffMode::Changes => None,
            DiffMode::Branch => branch_base.get(),
        };
        let (true, Some(worktree)) = (visible, worktree) else {
            return;
        };
        req.update_value(|n| *n += 1);
        let mine = req.get_value();
        spawn_local(async move {
            let res = ipc::git_diff(worktree, base).await;
            if req.try_get_value() != Some(mine) {
                return;
            }
            let _ = loaded.try_set(true);
            match res {
                // El mismo diff otra vez (cualquier cambio en disco lo recarga) no se
                // vuelve a pintar: repintarlo entero cuesta y pliega lo desplegado.
                Ok(d) => {
                    if diff.try_with_untracked(|cur| cur.as_ref() != Some(&d)) == Some(true) {
                        let _ = set_diff.try_set(Some(d));
                    }
                }
                Err(e) => {
                    // No dejar a la vista el diff anterior como si fuera de este worktree.
                    let _ = set_diff.try_set(None);
                    store.report(e);
                }
            }
        });
    });

    // Árbol de carpetas y orden en que se muestran los archivos.
    let tree = Memo::new(move |_| {
        diff.with(|d| {
            d.as_ref()
                .map(|d| {
                    let paths: Vec<&str> = d.files.iter().map(|f| f.path.as_str()).collect();
                    diff_tree::build(&paths)
                })
                .unwrap_or_default()
        })
    });
    let collapsed = RwSignal::new(HashSet::<String>::new());
    let files_in_order = move || {
        let order = tree.with(|rows| diff_tree::file_order(rows));
        diff.with(|d| {
            d.as_ref()
                .map(|d| {
                    order
                        .iter()
                        .map(|&i| d.files[i].clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    };
    let file_count = Memo::new(move |_| diff.with(|d| d.as_ref().map_or(0, |d| d.files.len())));
    // Cómo se muestra cada archivo: un diff grande no se pinta entero.
    let plan = Memo::new(move |_| {
        let order = tree.with(|rows| diff_tree::file_order(rows));
        diff.with(|d| {
            let Some(d) = d else {
                return HashMap::new();
            };
            let files: Vec<diff_budget::Entry> = order
                .iter()
                .map(|&i| {
                    let f = &d.files[i];
                    diff_budget::Entry {
                        path: &f.path,
                        lines: f.hunks.iter().map(|h| h.lines.len()).sum(),
                        omitted: f.omitted.is_some(),
                    }
                })
                .collect();
            let shown = expanded.with(|ex| diff_budget::plan(&files, ex));
            files
                .iter()
                .zip(shown)
                .map(|(f, s)| (f.path.to_owned(), s))
                .collect::<HashMap<String, Shown>>()
        })
    });
    let omitted_count =
        Memo::new(move |_| plan.with(|p| p.values().filter(|s| **s == Shown::Omitted).count()));

    // ── Búsqueda ────────────────────────────────────────────────────────────
    let find_open = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    let case_sensitive = RwSignal::new(false);
    let current = RwSignal::new(0usize);
    // Aciertos en el orden en que se ven: (archivo, hunk, línea, inicio, fin).
    let hits = Memo::new(move |_| {
        if !find_open.get() {
            return Vec::new();
        }
        let (q, case) = (query.get(), case_sensitive.get());
        if q.is_empty() {
            return Vec::new();
        }
        let order = tree.with(|rows| diff_tree::file_order(rows));
        diff.with(|d| {
            let mut out = Vec::new();
            let Some(d) = d else { return out };
            for file in order.iter().map(|&i| &d.files[i]) {
                for (h, hunk) in file.hunks.iter().enumerate() {
                    let lines = hunk.lines.iter().map(|l| l.text.as_str());
                    for (line, start, end) in find::find_in_lines(lines, &q, case) {
                        out.push((file.path.clone(), h, line, start, end));
                    }
                }
            }
            out
        })
    });
    let by_hunk = Memo::new(move |_| {
        hits.with(|hits| {
            let mut map: HashMap<(String, usize), HunkHits> = HashMap::new();
            for (i, (path, hunk, line, start, end)) in hits.iter().enumerate() {
                map.entry((path.clone(), *hunk))
                    .or_default()
                    .push((*line, *start, *end, i));
            }
            map
        })
    });
    let total = Memo::new(move |_| hits.with(Vec::len));
    let current_hit = Memo::new(move |_| {
        let total = total.get();
        (total > 0).then(|| current.get().min(total - 1))
    });
    provide_context(DiffFind {
        by_hunk,
        current: current_hit,
    });
    // Una búsqueda nueva empieza por el primer acierto.
    Effect::new(move |_| {
        query.track();
        case_sensitive.track();
        current.set(0);
    });
    // Lleva el acierto actual a la vista (tras pintarse) al buscar o recorrer los
    // aciertos; no cuando el diff se recarga solo (un agente editando): no salta.
    Effect::new(move |_| {
        query.track();
        case_sensitive.track();
        if find_open.get() && current_hit.get().is_some() {
            request_animation_frame(dom::reveal_find_hit);
        }
    });
    // El acierto actual en un archivo plegado lo despliega: si no, no se vería.
    Effect::new(move |_| {
        let Some(i) = current_hit.get() else {
            return;
        };
        let Some(path) = hits.with(|h| h.get(i).map(|h| h.0.clone())) else {
            return;
        };
        if plan.with(|p| matches!(p.get(&path), Some(Shown::Folded { .. }))) {
            expanded.update(|e| {
                e.insert(path);
            });
        }
    });
    let open_find = move || {
        find_open.set(true);
        request_animation_frame(|| dom::focus_and_select(FIND_INPUT));
    };
    let close_find = move || find_open.set(false);
    let go = move |step: isize| {
        let total = total.get_untracked();
        if total > 0 {
            let at = current_hit.get_untracked().unwrap_or(0);
            current.set(find::step(at, total, step));
        }
    };
    let keys = window_event_listener(leptos::ev::keydown, move |ev| {
        if store.view.get_untracked() != CenterView::Diff
            || store.confirm.with_untracked(Option::is_some)
            || store.finder_open.get_untracked()
            || ctx.dialog.get_untracked()
            || dom::search_key(&ev) != Some(SearchKey::InView)
        {
            return;
        }
        ev.prevent_default();
        open_find();
    });
    // `window_event_listener` no se quita solo al desmontar.
    on_cleanup(move || {
        focus.remove();
        keys.remove();
    });
    let count = move || match (total.get(), current_hit.get()) {
        (0, _) if query.with(String::is_empty) => String::new(),
        (0, _) => "Sin resultados".to_owned(),
        (n, Some(i)) => format!("{} de {n}", i + 1),
        (n, None) => n.to_string(),
    };
    let mac = dom::is_mac();

    // ── Contadores del selector y casilla "todos" ──────────────────────────
    let changes_count = Memo::new(move |_| store.status.with(Vec::len));
    let commits_label = Memo::new(move |_| {
        branch.with(|b| {
            b.as_ref()
                .filter(|b| b.branch.is_some() && b.branch != b.base)
                .map(|b| publish::commit_count_label(b.commits.len(), BRANCH_COMMITS_LIMIT))
        })
    });
    let selected_count = Memo::new(move |_| {
        changed_paths.with(|all| ctx.excluded.with(|ex| publish::selected_count(all, ex)))
    });
    let has_files = Memo::new(move |_| file_count.get() > 0);
    let checkable = Memo::new(move |_| mode.get() == DiffMode::Changes && has_files.get());
    let toggle_all = move |ev: leptos::ev::Event| {
        let on = event_target_checked(&ev);
        if on {
            ctx.excluded.set(HashSet::new());
        } else {
            ctx.excluded
                .set(changed_paths.get_untracked().into_iter().collect());
        }
    };
    let base_label = move || branch_base.get().unwrap_or_else(|| "main".into());

    view! {
        <div class="view-header diff-header">
            <div class="segmented" role="tablist" aria-label="Qué comparar">
                <button
                    id="diff-changes"
                    role="tab"
                    class:on=move || mode.get() == DiffMode::Changes
                    aria-selected=move || (mode.get() == DiffMode::Changes).to_string()
                    title="Lo que aún no tiene commit: lo que entraría en el próximo commit"
                    on:click=move |_| mode.set(DiffMode::Changes)
                >
                    "Sin commit"
                    <span class="count">{move || changes_count.get()}</span>
                </button>
                <button
                    id="diff-from-main"
                    role="tab"
                    class:on=move || mode.get() == DiffMode::Branch
                    aria-selected=move || (mode.get() == DiffMode::Branch).to_string()
                    title=move || format!("Todo lo que la rama cambia respecto a {}", base_label())
                    on:click=move |_| mode.set(DiffMode::Branch)
                >
                    {move || format!("Desde {}", base_label())}
                    {move || commits_label.get().map(|c| view! { <span class="count">{c}</span> })}
                </button>
            </div>
            <span class="spacer"></span>
            <span class="muted diff-file-count">
                {move || {
                    loaded
                        .get()
                        .then(|| match file_count.get() {
                            1 => "1 archivo".to_owned(),
                            n => format!("{n} archivos"),
                        })
                }}
            </span>
            <button
                id="diff-find"
                class="icon find-toggle"
                class:on=move || find_open.get()
                title=format!("Buscar en el diff ({})", SearchKey::InView.label(mac))
                aria-label="Buscar en el diff"
                on:click=move |_| if find_open.get_untracked() { close_find() } else { open_find() }
            >
                {search_icon()}
            </button>
        </div>
        <div class="diff-body">
            <aside class="diff-side">
                <BranchCard/>
                <Show when=move || checkable.get()>
                    <CommitBox/>
                </Show>
                <Show when=move || has_files.get()>
                    <div class="diff-side-title">
                        <Show when=move || checkable.get()>
                            <input
                                id="diff-check-all"
                                type="checkbox"
                                class="diff-check"
                                title="Marcar o desmarcar todos"
                                prop:checked=move || selected_count.get() == file_count.get()
                                prop:indeterminate=move || {
                                    let n = selected_count.get();
                                    n > 0 && n < file_count.get()
                                }
                                on:change=toggle_all
                            />
                        </Show>
                        <span>"Archivos"</span>
                        <span class="spacer"></span>
                        <span class="muted" id="diff-selected-count">
                            {move || {
                                if checkable.get() {
                                    format!("{} de {}", selected_count.get(), file_count.get())
                                } else {
                                    file_count.get().to_string()
                                }
                            }}
                        </span>
                    </div>
                </Show>
                <nav class="diff-files" aria-label="Archivos modificados">
                    {move || {
                        let rows = tree.get();
                        let shown: Vec<TreeRow> = collapsed
                            .with(|c| diff_tree::visible(&rows, c).into_iter().cloned().collect());
                        shown
                            .into_iter()
                            .map(|row| match row {
                                TreeRow::Dir { path, label, depth } => {
                                    view! { <TreeDirRow path label depth collapsed checkable/> }.into_any()
                                }
                                TreeRow::File { index, name, depth } => {
                                    // Solo ruta y contadores: clonar el archivo copiaría todos sus hunks.
                                    let entry = diff
                                        .with(|d| {
                                            d.as_ref()
                                                .and_then(|d| d.files.get(index))
                                                .map(|f| (f.path.clone(), logic::diff_counts(f)))
                                        });
                                    entry
                                        .map(|(path, counts)| {
                                            view! {
                                                <TreeFileRow path counts name depth selected set_selected checkable/>
                                            }
                                        })
                                        .into_any()
                                }
                            })
                            .collect_view()
                    }}
                </nav>
            </aside>
            <div class="diff">
                <Show when=move || omitted_count.get() != 0>
                    <p class="diff-too-big" id="diff-too-big" role="status">
                        {move || {
                            let n = omitted_count.get();
                            let base = match mode.get() {
                                DiffMode::Branch => {
                                    format!(" ¿Está desactualizada la rama {}?", base_label())
                                }
                                DiffMode::Changes => String::new(),
                            };
                            format!(
                                "Diff demasiado grande: {n} {} sin sus líneas.{base}",
                                if n == 1 { "archivo se muestra" } else { "archivos se muestran" },
                            )
                        }}
                    </p>
                </Show>
                // Por archivo y con su huella como clave: al recargar (un agente
                // editando) solo se repintan los archivos que cambiaron, no el diff entero.
                <For
                    each=files_in_order
                    key=|file| (file.path.clone(), logic::diff_file_key(file))
                    children=move |file| view! { <DiffFile file plan expanded/> }
                />
                {move || {
                    if has_files.get() || !loaded.get() {
                        return ().into_any();
                    }
                    if store.active_worktree.with(Option::is_none) {
                        return empty_state(
                            "·",
                            "Nada que mostrar",
                            "Selecciona una feature o un worktree para ver sus cambios.".into(),
                            None,
                        );
                    }
                    match mode.get() {
                        DiffMode::Changes => {
                            let detail = branch
                                .with(|b| b.as_ref().map(publish::sync_text))
                                .unwrap_or_default();
                            let has_branch_commits = branch
                                .with(|b| b.as_ref().is_some_and(|b| !b.commits.is_empty()));
                            empty_state(
                                "✓",
                                "Todo está commiteado",
                                detail,
                                has_branch_commits.then(|| {
                                    (
                                        format!("Ver los cambios de la rama desde {}", base_label()),
                                        Callback::new(move |()| mode.set(DiffMode::Branch)),
                                    )
                                }),
                            )
                        }
                        DiffMode::Branch => empty_state(
                            "≡",
                            "Sin diferencias",
                            format!("La rama no cambia nada respecto a {}.", base_label()),
                            None,
                        ),
                    }
                }}
            </div>
            <Show when=move || find_open.get()>
                <div class="find-bar" role="search" aria-label="Buscar en el diff">
                    <input
                        id=FIND_INPUT
                        placeholder="Buscar en el diff"
                        spellcheck="false"
                        prop:value=move || query.get()
                        on:input=move |ev| query.set(event_target_value(&ev))
                        on:keydown=move |ev| {
                            match ev.key().as_str() {
                                "Enter" => go(if ev.shift_key() { -1 } else { 1 }),
                                "Escape" => close_find(),
                                _ => return,
                            }
                            ev.prevent_default();
                            ev.stop_propagation();
                        }
                    />
                    <span class="find-count muted">{count}</span>
                    <button
                        class="icon find-case"
                        class:on=move || case_sensitive.get()
                        title="Distinguir mayúsculas y minúsculas"
                        aria-pressed=move || case_sensitive.get().to_string()
                        on:click=move |_| case_sensitive.update(|c| *c = !*c)
                    >
                        "Aa"
                    </button>
                    <button
                        class="icon"
                        title="Anterior (Mayús+Enter)"
                        disabled=move || total.get() == 0
                        on:click=move |_| go(-1)
                    >
                        "↑"
                    </button>
                    <button
                        class="icon"
                        title="Siguiente (Enter)"
                        disabled=move || total.get() == 0
                        on:click=move |_| go(1)
                    >
                        "↓"
                    </button>
                    <button class="icon" title="Cerrar (Esc)" on:click=move |_| close_find()>
                        "×"
                    </button>
                </div>
            </Show>
        </div>
        <Show when=move || ctx.dialog.get()>
            <PrDialog/>
        </Show>
    }
}

/// Estado vacío del diff: icono, título, explicación y, si hay, una acción.
fn empty_state(
    icon: &'static str,
    title: &'static str,
    detail: String,
    action: Option<(String, Callback<()>)>,
) -> AnyView {
    view! {
        <div class="diff-empty">
            <div class="empty-card">
                <div class="empty-icon" aria-hidden="true">{icon}</div>
                <h3 id="diff-empty-title">{title}</h3>
                {(!detail.is_empty()).then(|| view! { <p class="muted">{detail}</p> })}
                {action
                    .map(|(label, run)| {
                        view! {
                            <button class="link" id="diff-empty-action" on:click=move |_| run.run(())>
                                {label}
                            </button>
                        }
                    })}
            </div>
        </div>
    }
    .into_any()
}

/// Lupa (trazo con `currentColor`, ver `.glyph`).
fn search_icon() -> impl IntoView {
    view! {
        <svg class="glyph" viewBox="0 0 16 16" aria-hidden="true">
            <circle cx="7" cy="7" r="4.5"></circle>
            <path d="M10.5 10.5L14 14"></path>
        </svg>
    }
}

/// Carpeta del árbol: clic para contraerla o expandirla; su casilla marca o
/// desmarca todos sus archivos para el commit.
#[component]
fn TreeDirRow(
    path: String,
    label: String,
    depth: usize,
    collapsed: RwSignal<HashSet<String>>,
    checkable: Memo<bool>,
) -> impl IntoView {
    let store = expect_context::<Store>();
    let ctx = expect_context::<PublishCtx>();
    let data_dir = path.clone();
    let path = StoredValue::new(path);
    let is_open = move || path.with_value(|p| collapsed.with(|c| !c.contains(p)));
    let last = label.rsplit('/').next().unwrap_or(&label).to_owned();
    let title = label.clone();
    let toggle = move |_| {
        let p = path.get_value();
        collapsed.update(|c| {
            if !c.remove(&p) {
                c.insert(p);
            }
        })
    };
    let check = Memo::new(move |_| {
        path.with_value(|dir| {
            ctx.paths
                .with(|all| ctx.excluded.with(|ex| publish::dir_check(all, ex, dir)))
        })
    });
    view! {
        <div
            class="diff-tree-dir"
            role="button"
            tabindex="0"
            title=title
            data-dir=data_dir
            style=format!("--depth: {depth}")
            aria-expanded=move || is_open().to_string()
            on:click=toggle
        >
            <span class="chev">{move || if is_open() { "▾" } else { "▸" }}</span>
            <Show when=move || checkable.get()>
                <input
                    type="checkbox"
                    class="diff-check"
                    title="Incluir la carpeta en el commit"
                    prop:checked=move || check.get() != Check::None
                    prop:indeterminate=move || check.get() == Check::Some
                    on:click=|ev| ev.stop_propagation()
                    on:change=move |_| {
                        path.with_value(|dir| {
                            ctx.paths
                                .with_untracked(|all| {
                                    ctx.excluded.update(|ex| publish::toggle_dir(all, ex, dir))
                                })
                        })
                    }
                />
            </Show>
            <img
                class="ficon"
                alt=""
                src=move || {
                    store.icons_ready.track();
                    icons::url(&icons::folder_icon(&last, is_open(), bridge_icons::get))
                }
            />
            <span class="diff-files-name ellipsis">{label}</span>
        </div>
    }
}

/// Archivo del árbol: clic para saltar a su diff; su casilla lo incluye o no en
/// el próximo commit.
#[component]
fn TreeFileRow(
    path: String,
    /// Líneas añadidas y eliminadas.
    counts: (usize, usize),
    name: String,
    depth: usize,
    selected: ReadSignal<Option<String>>,
    set_selected: WriteSignal<Option<String>>,
    checkable: Memo<bool>,
) -> impl IntoView {
    let store = expect_context::<Store>();
    let ctx = expect_context::<PublishCtx>();
    let (added, removed) = counts;
    let is_selected = {
        let path = path.clone();
        move || selected.with(|s| s.as_deref() == Some(path.as_str()))
    };
    let included = {
        let path = path.clone();
        Memo::new(move |_| ctx.excluded.with(|ex| !ex.contains(&path)))
    };
    let toggle = {
        let path = path.clone();
        move |_| {
            let path = path.clone();
            ctx.excluded.update(|ex| {
                if !ex.remove(&path) {
                    ex.insert(path);
                }
            })
        }
    };
    let target = path.clone();
    view! {
        <div
            class="diff-files-item"
            class:selected=is_selected
            class:excluded=move || checkable.get() && !included.get()
            role="button"
            tabindex="0"
            title=path.clone()
            data-path=path
            style=format!("--depth: {depth}")
            on:click=move |_| {
                set_selected.set(Some(target.clone()));
                dom::reveal(&file_anchor(&target));
            }
        >
            <span class="chev"></span>
            <Show when=move || checkable.get()>
                <input
                    type="checkbox"
                    class="diff-check"
                    title="Incluir en el commit"
                    prop:checked=move || included.get()
                    on:click=|ev| ev.stop_propagation()
                    on:change=toggle.clone()
                />
            </Show>
            <img
                class="ficon"
                alt=""
                src={
                    let name = name.clone();
                    move || {
                        store.icons_ready.track();
                        icons::url(&icons::file_icon(&name, bridge_icons::get))
                    }
                }
            />
            <span class="diff-files-name ellipsis">{name}</span>
            <span class="added">{format!("+{added}")}</span>
            <span class="removed">{format!("−{removed}")}</span>
        </div>
    }
}

/// Icono "copiar": dos hojas superpuestas (trazo con `currentColor`, ver `.glyph`).
fn copy_icon() -> impl IntoView {
    view! {
        <svg class="glyph" viewBox="0 0 16 16" aria-hidden="true">
            <rect x="5.5" y="5.5" width="8.5" height="8.5" rx="1.5"></rect>
            <path d="M10.5 5.5V3.5A1.5 1.5 0 0 0 9 2H3.5A1.5 1.5 0 0 0 2 3.5V9a1.5 1.5 0 0 0 1.5 1.5h2"></path>
        </svg>
    }
}

/// Icono "hecho" (✓) tras copiar.
fn check_icon() -> impl IntoView {
    view! {
        <svg class="glyph" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M3 8.5l3.2 3.2L13 4.8"></path>
        </svg>
    }
}

/// `id` del bloque de un archivo en el diff; la lista lateral salta a él.
fn file_anchor(path: &str) -> String {
    format!("diff-file:{path}")
}

/// Un archivo del diff. Según `plan` (`diff_budget`) se pinta entero o plegado,
/// con un botón que lo añade a `expanded`.
#[component]
fn DiffFile(
    file: FileDiffDto,
    plan: Memo<HashMap<String, Shown>>,
    expanded: RwSignal<HashSet<String>>,
) -> impl IntoView {
    let store = expect_context::<Store>();
    let (added, removed) = logic::diff_counts(&file);
    let path = StoredValue::new(file.path.clone());
    let lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
    // Solo los que cambian de estado se repintan al desplegar uno.
    let shown = Memo::new(move |_| {
        path.with_value(|p| plan.with(|plan| plan.get(p).copied()))
            .unwrap_or(Shown::Folded { lines })
    });
    let binary = file.binary;
    let hunks = StoredValue::new(file.hunks);
    let body = move || {
        if binary {
            return view! { <p class="hint">"Archivo binario"</p> }.into_any();
        }
        match shown.get() {
            Shown::Full => hunks.with_value(|hunks| {
                hunks
                    .iter()
                    .cloned()
                    .enumerate()
                    .map(|(index, hunk)| view! { <DiffHunk path=path.get_value() index hunk/> })
                    .collect_view()
                    .into_any()
            }),
            Shown::Folded { lines } => view! {
                <div class="diff-folded">
                    <span class="muted">{format!("Diff grande: {lines} líneas sin mostrar.")}</span>
                    <button
                        class="link diff-show"
                        on:click=move |_| {
                            expanded.update(|e| {
                                e.insert(path.get_value());
                            })
                        }
                    >
                        "Mostrar"
                    </button>
                </div>
            }
            .into_any(),
            Shown::Omitted => view! {
                <p class="hint diff-omitted">
                    "Diff demasiado grande para mostrarlo aquí: ábrelo en el editor."
                </p>
            }
            .into_any(),
        }
    };
    let open = move |_| {
        if let Some(worktree) = store.active_worktree.get_untracked() {
            store.open_file.set(Some(OpenFile {
                worktree,
                path: path.get_value(),
            }));
            store.show_view(CenterView::Editor);
        }
    };
    // Copiar la ruta relativa; el icono pasa a ✓ un momento al copiarla. `copies`
    // evita que el plazo de un clic anterior quite antes de tiempo la marca del último.
    let copied = RwSignal::new(false);
    let copies = StoredValue::new(0u32);
    let copy = move |ev: leptos::ev::MouseEvent| {
        // Está dentro de `<summary>`: sin esto, el clic también plegaría el archivo.
        ev.prevent_default();
        ev.stop_propagation();
        let Some(worktree) = store.active_worktree.get_untracked() else {
            return;
        };
        let path = path.get_value();
        spawn_local(async move {
            match store.path_to_clipboard(worktree, &path, true).await {
                Ok(()) => {
                    copies.update_value(|n| *n = n.wrapping_add(1));
                    let mine = copies.get_value();
                    let _ = copied.try_set(true);
                    set_timeout(
                        move || {
                            if copies.try_get_value() == Some(mine) {
                                let _ = copied.try_set(false);
                            }
                        },
                        COPIED_FOR,
                    );
                }
                Err(message) => store.error.set(Some(message)),
            }
        });
    };

    view! {
        <details class="diff-file" open=true id=file_anchor(&file.path) data-path=file.path.clone()>
            <summary>
                <span class="path" on:click=open title="Abrir en el editor">
                    {file.path.clone()}
                </span>
                <span class="added">{format!("+{added}")}</span>
                <span class="removed">{format!("−{removed}")}</span>
                <button
                    class="icon diff-copy"
                    class:copied=move || copied.get()
                    title=move || if copied.get() { "Ruta copiada" } else { "Copiar ruta relativa" }
                    aria-label="Copiar ruta relativa"
                    on:click=copy
                >
                    {move || if copied.get() { check_icon().into_any() } else { copy_icon().into_any() }}
                </button>
            </summary>
            {body}
        </details>
    }
}

#[component]
fn DiffHunk(path: String, index: usize, hunk: HunkDto) -> impl IntoView {
    let store = expect_context::<Store>();
    let find = expect_context::<DiffFind>();
    let header = format!(
        "@@ -{},{} +{},{} @@",
        hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines,
    );
    let kinds: String = hunk
        .lines
        .iter()
        .map(|l| match l.kind {
            LineKindDto::Added => '+',
            LineKindDto::Removed => '-',
            LineKindDto::Context => ' ',
        })
        .collect();
    let texts: Vec<String> = hunk.lines.into_iter().map(|l| l.text).collect();
    let len = texts.len();
    let (name, kinds, texts) = (
        StoredValue::new(path.clone()),
        StoredValue::new(kinds),
        StoredValue::new(texts),
    );
    // Colores de sintaxis: se calculan al cargar el pegamento JS, no en cada búsqueda.
    let spans = Memo::new(move |_| {
        if !store.glue_ready.get() {
            return None;
        }
        let texts = texts.get_value();
        name.with_value(|n| kinds.with_value(|k| bridge_highlight::highlight_hunk(n, k, texts)))
            .filter(|s| s.len() == len)
    });
    // Aciertos de la búsqueda en este hunk: (línea, inicio, fin, ¿actual?).
    let key = (path, index);
    let hits = Memo::new(move |_| {
        let current = find.current.get();
        find.by_hunk.with(|m| {
            m.get(&key)
                .map(|v| {
                    v.iter()
                        .map(|&(line, start, end, i)| (line, start, end, Some(i) == current))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    });

    view! {
        <div class="hunk">
            <div class="hunk-header">{header}</div>
            // Sin colores hasta que carga el pegamento JS; luego se repinta.
            {move || {
                spans.with(|spans| {
                    hits.with(|hits| {
                        kinds.with_value(|kinds| {
                            texts.with_value(|texts| {
                                kinds
                                    .chars()
                                    .zip(texts.iter())
                                    .enumerate()
                                    .map(|(i, (kind, text))| {
                                        let class = match kind {
                                            '+' => "line added",
                                            '-' => "line removed",
                                            _ => "line",
                                        };
                                        let base = match spans {
                                            Some(spans) => spans[i].clone(),
                                            None => vec![(text.clone(), String::new())],
                                        };
                                        let line_hits: Vec<(usize, usize, bool)> = hits
                                            .iter()
                                            .filter(|h| h.0 == i)
                                            .map(|h| (h.1, h.2, h.3))
                                            .collect();
                                        let body = find::mark_spans(&base, &line_hits)
                                            .into_iter()
                                            .map(|(t, c)| {
                                                if c.is_empty() {
                                                    t.into_any()
                                                } else {
                                                    view! { <span class=c>{t}</span> }.into_any()
                                                }
                                            })
                                            .collect_view();
                                        view! {
                                            <div class=class>
                                                <span class="sign">{format!("{kind} ")}</span>
                                                <span class="code">{body}</span>
                                            </div>
                                        }
                                    })
                                    .collect_view()
                            })
                        })
                    })
                })
            }}
        </div>
    }
}
