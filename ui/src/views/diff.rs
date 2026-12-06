//! Diff del worktree activo: cambios sin commit o todo lo hecho desde el
//! merge-base con la branch principal. Un agente se revisa por su worktree.
//!
//! - A la izquierda, los archivos en un árbol de carpetas como el de GitHub
//!   (`diff_tree`); el diff se muestra en ese mismo orden.
//! - Ctrl+F (⌘F) abre una barra para buscar texto en el diff (`find`): Enter y
//!   Mayús+Enter recorren los aciertos, Esc la cierra.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gryphus_ipc::{DiffDto, FileDiffDto, HunkDto, LineKindDto};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::dom;
use crate::bridge::highlight as bridge_highlight;
use crate::bridge::icons as bridge_icons;
use crate::diff_tree::{self, TreeRow};
use crate::find;
use crate::icons;
use crate::ipc;
use crate::layout::{CenterView, SearchKey};
use crate::logic;
use crate::store::{OpenFile, Store};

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
    let (from_main, set_from_main) = signal(false);
    let (selected, set_selected) = signal(None::<String>);
    let main_branch = move || {
        store.project.with(|p| {
            p.as_ref()
                .and_then(logic::main_worktree)
                .and_then(|w| w.branch.clone())
        })
    };

    // Solo se aplica la respuesta de la petición más reciente: si no, un diff lento
    // de otro worktree (o de la otra base) podía quedarse en pantalla.
    let req = StoredValue::new(0u64);
    // Memo: reorganizar las columnas sin mostrar u ocultar el diff no lo recarga.
    let shown = Memo::new(move |_| store.center.with(|c| c.is_visible(CenterView::Diff)));
    Effect::new(move |_| {
        store.git_tick.track();
        let visible = shown.get();
        let worktree = store.active_worktree.get();
        let base = if from_main.get() { main_branch() } else { None };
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
            match res {
                Ok(d) => {
                    let _ = set_diff.try_set(Some(d));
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
    let _keys = window_event_listener(leptos::ev::keydown, move |ev| {
        if store.view.get_untracked() != CenterView::Diff
            || store.confirm.with_untracked(Option::is_some)
            || store.finder_open.get_untracked()
            || dom::search_key(&ev) != Some(SearchKey::InView)
        {
            return;
        }
        ev.prevent_default();
        open_find();
    });
    let count = move || match (total.get(), current_hit.get()) {
        (0, _) if query.with(String::is_empty) => String::new(),
        (0, _) => "Sin resultados".to_owned(),
        (n, Some(i)) => format!("{} de {n}", i + 1),
        (n, None) => n.to_string(),
    };
    let mac = dom::is_mac();

    view! {
        <div class="view-header">
            <button
                class="toggle"
                class:on=move || !from_main.get()
                on:click=move |_| set_from_main.set(false)
            >
                "Sin commit"
            </button>
            <button
                id="diff-from-main"
                class="toggle"
                class:on=move || from_main.get()
                on:click=move |_| set_from_main.set(true)
            >
                {move || format!("Desde {}", main_branch().unwrap_or_else(|| "main".into()))}
            </button>
            <span class="spacer"></span>
            <span class="muted">
                {move || {
                    diff.with(|d| d.as_ref().map(|d| format!("{} archivos", d.files.len())))
                }}
            </span>
            <button
                id="diff-find"
                class="toggle"
                class:on=move || find_open.get()
                title=format!("Buscar en el diff ({})", SearchKey::InView.label(mac))
                on:click=move |_| if find_open.get_untracked() { close_find() } else { open_find() }
            >
                "Buscar"
            </button>
        </div>
        <div class="diff-body">
            <nav class="diff-files" aria-label="Archivos modificados">
                {move || {
                    let rows = tree.get();
                    let shown: Vec<TreeRow> = collapsed
                        .with(|c| diff_tree::visible(&rows, c).into_iter().cloned().collect());
                    shown
                        .into_iter()
                        .map(|row| match row {
                            TreeRow::Dir { path, label, depth } => {
                                view! { <TreeDirRow path label depth collapsed/> }.into_any()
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
                                            <TreeFileRow path counts name depth selected set_selected/>
                                        }
                                    })
                                    .into_any()
                            }
                        })
                        .collect_view()
                }}
            </nav>
            <div class="diff">
                {move || {
                    let files = files_in_order();
                    if files.is_empty() {
                        view! { <p class="hint">"Sin cambios."</p> }.into_any()
                    } else {
                        files
                            .into_iter()
                            .map(|file| view! { <DiffFile file/> })
                            .collect_view()
                            .into_any()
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
    }
}

/// Carpeta del árbol: clic para contraerla o expandirla.
#[component]
fn TreeDirRow(
    path: String,
    label: String,
    depth: usize,
    collapsed: RwSignal<HashSet<String>>,
) -> impl IntoView {
    let store = expect_context::<Store>();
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
    view! {
        <button
            class="diff-tree-dir"
            title=title
            data-dir=data_dir
            style=format!("--depth: {depth}")
            aria-expanded=move || is_open().to_string()
            on:click=toggle
        >
            <span class="chev">{move || if is_open() { "▾" } else { "▸" }}</span>
            <img
                class="ficon"
                alt=""
                src=move || {
                    store.icons_ready.track();
                    icons::url(&icons::folder_icon(&last, is_open(), bridge_icons::get))
                }
            />
            <span class="diff-files-name ellipsis">{label}</span>
        </button>
    }
}

/// Archivo del árbol: clic para saltar a su diff.
#[component]
fn TreeFileRow(
    path: String,
    /// Líneas añadidas y eliminadas.
    counts: (usize, usize),
    name: String,
    depth: usize,
    selected: ReadSignal<Option<String>>,
    set_selected: WriteSignal<Option<String>>,
) -> impl IntoView {
    let store = expect_context::<Store>();
    let (added, removed) = counts;
    let is_selected = {
        let path = path.clone();
        move || selected.with(|s| s.as_deref() == Some(path.as_str()))
    };
    let target = path.clone();
    view! {
        <button
            class="diff-files-item"
            class:selected=is_selected
            title=path.clone()
            data-path=path
            style=format!("--depth: {depth}")
            on:click=move |_| {
                set_selected.set(Some(target.clone()));
                dom::reveal(&file_anchor(&target));
            }
        >
            <span class="chev"></span>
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
        </button>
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

#[component]
fn DiffFile(file: FileDiffDto) -> impl IntoView {
    let store = expect_context::<Store>();
    let (added, removed) = logic::diff_counts(&file);
    let path = StoredValue::new(file.path.clone());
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
            {if file.binary {
                view! { <p class="hint">"Archivo binario"</p> }.into_any()
            } else {
                let name = file.path.clone();
                file.hunks
                    .into_iter()
                    .enumerate()
                    .map(|(index, hunk)| view! { <DiffHunk path=name.clone() index hunk/> })
                    .collect_view()
                    .into_any()
            }}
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
