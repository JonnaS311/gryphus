//! Panel de publicación de la vista Diff: la tarjeta de la rama (estado respecto
//! al remoto y una única acción principal: publicar → push → crear PR → ver PR →
//! archivar), la caja de commit y el diálogo para crear la pull request. La lógica
//! de qué mostrar está en `crate::publish` (pura, con pruebas).

use std::collections::HashSet;

use gryphus_ipc::{BranchStatusDto, CreatePullRequestReq};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::dom;
use crate::ipc;
use crate::publish::{self, BranchAction, PrLookup};
use crate::store::Store;

/// Qué compara la vista Diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffMode {
    /// Cambios sin commit (lo que entra en el próximo commit).
    Changes,
    /// Todo lo de la rama desde su base.
    Branch,
}

/// Resultado de la última operación, bajo la tarjeta de la rama.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub ok: bool,
    pub text: String,
    /// Enlace que acompaña al aviso (la PR recién creada).
    pub link: Option<String>,
}

/// Estado compartido por la vista Diff y su panel de publicación.
#[derive(Clone, Copy)]
pub struct PublishCtx {
    /// Base elegida a mano; `None`: la por defecto del repo.
    pub base_choice: RwSignal<Option<String>>,
    pub branch: RwSignal<Option<BranchStatusDto>>,
    pub pr: RwSignal<PrLookup>,
    /// Sube para volver a preguntar por la PR (tras un push o al crearla).
    pub pr_tick: RwSignal<u64>,
    /// Archivos con cambios desmarcados para el próximo commit.
    pub excluded: RwSignal<HashSet<String>>,
    /// Archivos con cambios sin commit (los del diff en modo `Changes`).
    pub paths: Memo<Vec<String>>,
    pub notice: RwSignal<Option<Notice>>,
    /// Hay un commit, push o archivado en curso.
    pub busy: RwSignal<bool>,
    pub dialog: RwSignal<bool>,
}

impl PublishCtx {
    fn ok(&self, text: impl Into<String>) {
        self.notice.set(Some(Notice {
            ok: true,
            text: text.into(),
            link: None,
        }));
    }

    fn fail(&self, e: &gryphus_ipc::IpcError) {
        self.notice.set(Some(Notice {
            ok: false,
            text: publish::friendly_error(&e.code, &e.message),
            link: None,
        }));
    }

    fn after_change(&self, store: Store) {
        store.bump_git();
        self.pr_tick.update(|t| *t += 1);
    }
}

/// Sube (o publica) la rama del worktree activo.
fn push(store: Store, ctx: PublishCtx) {
    let Some(wt) = store.active_worktree.get_untracked() else {
        return;
    };
    ctx.busy.set(true);
    ctx.notice.set(None);
    spawn_local(async move {
        match ipc::git_push(wt).await {
            Ok(p) if p.set_upstream => {
                ctx.ok(format!("Rama {} publicada en {}", p.branch, p.remote))
            }
            Ok(p) => ctx.ok(format!("Cambios subidos a {}/{}", p.remote, p.branch)),
            Err(e) => ctx.fail(&e),
        }
        let _ = ctx.busy.try_set(false);
        ctx.after_change(store);
    });
}

/// Archiva la feature del worktree activo (PR fusionada): borra su worktree.
fn archive(store: Store, ctx: PublishCtx) {
    let Some(wt) = store.active_worktree.get_untracked() else {
        return;
    };
    let feature = store.project.with_untracked(|p| {
        let p = p.as_ref()?;
        let is_main = crate::logic::worktree(p, wt).is_some_and(|w| w.is_main);
        let f = p.features.iter().find(|f| f.worktrees.contains(&wt))?;
        (!is_main).then(|| (f.id, f.name.clone()))
    });
    let Some((id, name)) = feature else {
        ctx.notice.set(Some(Notice {
            ok: false,
            text: "Este worktree no pertenece a una feature que se pueda archivar.".into(),
            link: None,
        }));
        return;
    };
    let branch = ctx
        .branch
        .with_untracked(|b| b.as_ref().and_then(|b| b.branch.clone()))
        .unwrap_or_default();
    spawn_local(async move {
        let question = format!(
            "¿Archivar la feature «{name}»?\nSe borra su worktree; la rama {branch} se conserva."
        );
        if !store.ask(question).await {
            return;
        }
        ctx.busy.set(true);
        let mut result = ipc::delete_feature(id, true, false).await;
        if matches!(&result, Err(e) if e.code == "CONFLICT")
            && store
                .ask("El worktree tiene cambios sin commit. ¿Archivar de todas formas?")
                .await
        {
            result = ipc::delete_feature(id, true, true).await;
        }
        let _ = ctx.busy.try_set(false);
        match result {
            Ok(()) => store.refresh_project(),
            Err(e) => ctx.fail(&e),
        }
    });
}

fn open_url(store: Store, url: String) {
    spawn_local(async move {
        if let Err(e) = ipc::open_url(url).await {
            store.report(e);
        }
    });
}

/// Tarjeta de la rama: `⎇ feat/x → [main ▾]`, su estado y la acción principal.
#[component]
pub fn BranchCard() -> impl IntoView {
    let store = expect_context::<Store>();
    let ctx = expect_context::<PublishCtx>();
    let action = Memo::new(move |_| {
        ctx.branch.with(|b| {
            b.as_ref()
                .map(|b| ctx.pr.with(|pr| publish::branch_action(b, pr)))
        })
    });
    let options = Memo::new(move |_| {
        ctx.branch.with(|b| {
            let b = b.as_ref()?;
            store.overview.with(|o| {
                let branches = o
                    .as_ref()
                    .map(|o| o.branches.as_slice())
                    .unwrap_or_default();
                Some(publish::base_options(
                    branches,
                    b.branch.as_deref(),
                    b.base.as_deref(),
                ))
            })
        })
    });
    let run = move |_| {
        let (Some(action), Some(status)) = (action.get_untracked(), ctx.branch.get_untracked())
        else {
            return;
        };
        match action {
            BranchAction::Publish | BranchAction::Push { .. } => push(store, ctx),
            BranchAction::CreatePr { in_app: true } => ctx.dialog.set(true),
            BranchAction::CreatePr { in_app: false } => match status.compare_url {
                Some(url) => open_url(store, url),
                None => ctx.notice.set(Some(Notice {
                    ok: false,
                    text:
                        "No se reconoce el servidor del remoto: abre la pull request desde su web."
                            .into(),
                    link: None,
                })),
            },
            BranchAction::ViewPr { .. } => {
                if let PrLookup::Found(pr) = ctx.pr.get_untracked() {
                    open_url(store, pr.url);
                }
            }
            BranchAction::Merged { .. } => archive(store, ctx),
            BranchAction::Detached
            | BranchAction::OnBase
            | BranchAction::NoRemote
            | BranchAction::UpToDate => {}
        }
    };

    view! {
        <section class="branch-card" aria-label="Rama">
            {move || {
                ctx.branch
                    .get()
                    .map(|b| {
                        let name = b.branch.clone().unwrap_or_else(|| "HEAD desacoplado".into());
                        let name_title = name.clone();
                        let current = b.base.clone().unwrap_or_default();
                        let pending = b.ahead > 0 || (b.has_remote && b.upstream.is_none());
                        view! {
                            <div class="branch-line">
                                <span class="branch-glyph" aria-hidden="true">"⎇"</span>
                                <span class="branch-name ellipsis" id="branch-name" title=name_title>
                                    {name}
                                </span>
                                <span class="branch-arrow muted" aria-hidden="true">"→"</span>
                                <select
                                    id="diff-base"
                                    class="base-select"
                                    title="Rama base: con la que se compara y a la que iría la pull request"
                                    prop:value=current
                                    on:change=move |ev| {
                                        let v = event_target_value(&ev);
                                        ctx.base_choice.set((!v.is_empty()).then_some(v));
                                    }
                                >
                                    {move || {
                                        options
                                            .get()
                                            .unwrap_or_default()
                                            .into_iter()
                                            .map(|o| view! { <option value=o.clone()>{o.clone()}</option> })
                                            .collect_view()
                                    }}
                                </select>
                            </div>
                            <div class="branch-sync" id="branch-sync">
                                <span class=if pending { "sync-dot pending" } else { "sync-dot" }></span>
                                <span class="muted">{publish::sync_text(&b)}</span>
                            </div>
                        }
                    })
            }}
            {move || match ctx.pr.get() {
                PrLookup::Found(pr) => {
                    let (class, label) = match pr.state {
                        gryphus_ipc::PullRequestStateDto::Open => ("open", "abierta"),
                        gryphus_ipc::PullRequestStateDto::Draft => ("draft", "borrador"),
                        gryphus_ipc::PullRequestStateDto::Merged => ("merged", "fusionada"),
                        gryphus_ipc::PullRequestStateDto::Closed => ("closed", "cerrada"),
                    };
                    let url = pr.url.clone();
                    Some(
                        view! {
                            <button
                                class=format!("pr-chip {class}")
                                id="pr-chip"
                                title=pr.title.clone()
                                on:click=move |_| open_url(store, url.clone())
                            >
                                <span class="pr-chip-state">{label}</span>
                                <span class="ellipsis">{format!("#{} {}", pr.number, pr.title)}</span>
                            </button>
                        },
                    )
                }
                _ => None,
            }}
            {move || {
                let action = action.get()?;
                let label = publish::action_label(&action);
                let hint = ctx.branch.with(|b| b.as_ref().and_then(|b| publish::action_hint(&action, b)));
                let kind = match action {
                    BranchAction::Merged { .. } => "primary archive",
                    _ => "primary",
                };
                Some(view! {
                    {label.map(|label| view! {
                        <button
                            id="branch-action"
                            class=kind
                            disabled=move || ctx.busy.get()
                            on:click=run
                        >
                            {move || if ctx.busy.get() { "Trabajando…".to_owned() } else { label.clone() }}
                        </button>
                    })}
                    {hint.map(|h| view! { <p class="branch-hint muted">{h}</p> })}
                })
            }}
            {move || {
                ctx.notice
                    .get()
                    .map(|n| {
                        let link = n.link.clone();
                        view! {
                            <div class="notice" class:ok=n.ok class:error=!n.ok id="publish-notice" role="status">
                                <span class="notice-text">{n.text}</span>
                                {link.map(|url| view! {
                                    <button class="link" on:click=move |_| open_url(store, url.clone())>"Abrir ↗"</button>
                                })}
                                <button class="icon notice-x" title="Cerrar" on:click=move |_| ctx.notice.set(None)>"×"</button>
                            </div>
                        }
                    })
            }}
        </section>
    }
}

/// Mensaje y botones de commit (solo con cambios sin commit).
#[component]
pub fn CommitBox() -> impl IntoView {
    let store = expect_context::<Store>();
    let ctx = expect_context::<PublishCtx>();
    let message = RwSignal::new(String::new());
    // El mensaje es del worktree en que se escribió.
    Effect::new(move |prev: Option<Option<u64>>| {
        let wt = store.active_worktree.get();
        if prev.is_some_and(|p| p != wt) {
            message.set(String::new());
        }
        wt
    });
    let total = Memo::new(move |_| ctx.paths.with(Vec::len));
    let selected = Memo::new(move |_| {
        ctx.paths
            .with(|all| ctx.excluded.with(|ex| publish::selected_count(all, ex)))
    });
    let can_push = Memo::new(move |_| {
        ctx.branch.with(|b| {
            b.as_ref()
                .is_some_and(|b| b.has_remote && b.branch.is_some())
        })
    });
    let disabled =
        move || ctx.busy.get() || selected.get() == 0 || message.with(|m| m.trim().is_empty());

    let commit = move |and_push: bool| {
        let Some(wt) = store.active_worktree.get_untracked() else {
            return;
        };
        let text = message.get_untracked();
        if text.trim().is_empty() {
            ctx.notice.set(Some(Notice {
                ok: false,
                text: "Escribe un mensaje para el commit.".into(),
                link: None,
            }));
            dom::focus_and_select("commit-message");
            return;
        }
        let paths = ctx.paths.with_untracked(|all| {
            ctx.excluded
                .with_untracked(|ex| publish::commit_paths(all, ex))
        });
        if paths.as_ref().is_some_and(Vec::is_empty) {
            return;
        }
        ctx.busy.set(true);
        ctx.notice.set(None);
        spawn_local(async move {
            match ipc::git_commit(wt, text, paths).await {
                Ok(c) => {
                    let _ = message.try_set(String::new());
                    ctx.excluded.set(HashSet::new());
                    let mut done = format!("Commit {} · {}", c.oid, c.subject);
                    let mut failed = None;
                    if and_push {
                        match ipc::git_push(wt).await {
                            Ok(p) if p.set_upstream => {
                                done.push_str(&format!(" · rama publicada en {}", p.remote))
                            }
                            Ok(_) => done.push_str(" · subido"),
                            Err(e) => failed = Some(e),
                        }
                    }
                    match failed {
                        Some(e) => ctx.notice.set(Some(Notice {
                            ok: false,
                            text: format!(
                                "{done}, pero el push falló: {}",
                                publish::friendly_error(&e.code, &e.message)
                            ),
                            link: None,
                        })),
                        None => ctx.ok(done),
                    }
                }
                Err(e) => ctx.fail(&e),
            }
            let _ = ctx.busy.try_set(false);
            ctx.after_change(store);
        });
    };
    let shortcut = if dom::is_mac() { "⌘↵" } else { "Ctrl+↵" };

    view! {
        <section class="commit-box" aria-label="Commit">
            <textarea
                id="commit-message"
                rows="3"
                spellcheck="true"
                placeholder="Mensaje del commit"
                prop:value=move || message.get()
                on:input=move |ev| message.set(event_target_value(&ev))
                on:keydown=move |ev| {
                    if ev.key() == "Enter" && (ev.ctrl_key() || ev.meta_key()) {
                        ev.prevent_default();
                        commit(false);
                    }
                }
            ></textarea>
            <div class="commit-actions">
                <button
                    id="commit"
                    class="primary"
                    title=format!("Commit de los archivos marcados ({shortcut})")
                    disabled=disabled
                    on:click=move |_| commit(false)
                >
                    {move || publish::commit_button_label(selected.get(), total.get())}
                </button>
                <Show when=move || can_push.get()>
                    <button
                        id="commit-push"
                        title="Commit y subir la rama al remoto"
                        disabled=disabled
                        on:click=move |_| commit(true)
                    >
                        "Commit y push"
                    </button>
                </Show>
            </div>
        </section>
    }
}

/// Crear la pull request: título y descripción sugeridos, base y borrador.
#[component]
pub fn PrDialog() -> impl IntoView {
    let store = expect_context::<Store>();
    let ctx = expect_context::<PublishCtx>();
    let status = ctx
        .branch
        .get_untracked()
        .unwrap_or_else(|| BranchStatusDto {
            branch: None,
            upstream: None,
            ahead: 0,
            behind: 0,
            base: None,
            commits: Vec::new(),
            has_remote: false,
            compare_url: None,
            suggested_title: String::new(),
            suggested_body: String::new(),
        });
    let title = RwSignal::new(status.suggested_title.clone());
    let body = RwSignal::new(status.suggested_body.clone());
    let base = RwSignal::new(status.base.clone().unwrap_or_default());
    let draft = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let creating = RwSignal::new(false);
    let needs_push = status.upstream.is_none() || status.ahead > 0;
    let head = status.branch.clone().unwrap_or_default();
    let options = store.overview.with_untracked(|o| {
        let branches = o
            .as_ref()
            .map(|o| o.branches.as_slice())
            .unwrap_or_default();
        publish::base_options(branches, status.branch.as_deref(), status.base.as_deref())
    });
    let commits = status.commits.len();
    request_animation_frame(|| dom::focus_and_select("pr-title"));

    let close = move || {
        if !creating.get_untracked() {
            ctx.dialog.set(false);
        }
    };
    let esc = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" {
            ev.prevent_default();
            close();
        }
    });
    // `window_event_listener` no se quita solo: cada apertura dejaba otro listener
    // (y, ya cerrado el diálogo, Esc leía sus señales desechadas).
    on_cleanup(move || esc.remove());
    let create = move || {
        let Some(worktree) = store.active_worktree.get_untracked() else {
            return;
        };
        creating.set(true);
        error.set(None);
        let req = CreatePullRequestReq {
            worktree,
            title: title.get_untracked(),
            body: body.get_untracked(),
            base: Some(base.get_untracked()).filter(|b| !b.is_empty()),
            draft: draft.get_untracked(),
        };
        spawn_local(async move {
            match ipc::create_pull_request(req).await {
                Ok(pr) => {
                    ctx.notice.set(Some(Notice {
                        ok: true,
                        text: format!("Pull request #{} creada", pr.number),
                        link: Some(pr.url.clone()),
                    }));
                    ctx.pr.set(PrLookup::Found(pr));
                    ctx.dialog.set(false);
                    store.bump_git();
                }
                Err(e) => {
                    let _ = error.try_set(Some(publish::friendly_error(&e.code, &e.message)));
                    let _ = creating.try_set(false);
                }
            }
        });
    };

    view! {
        <div class="backdrop" on:click=move |_| close()></div>
        <section class="settings pr-dialog" role="dialog" aria-modal="true" aria-labelledby="pr-dialog-title">
            <div class="settings-header">
                <h2 id="pr-dialog-title">"Nueva pull request"</h2>
                <button class="icon" title="Cerrar (Esc)" on:click=move |_| close()>"×"</button>
            </div>
            <p class="pr-route muted">
                <span class="branch-name">{head}</span>
                " → "
                <select
                    id="pr-base"
                    prop:value=move || base.get()
                    on:change=move |ev| base.set(event_target_value(&ev))
                >
                    {options
                        .into_iter()
                        .map(|o| view! { <option value=o.clone()>{o.clone()}</option> })
                        .collect_view()}
                </select>
                {format!(" · {commits} commit{}", if commits == 1 { "" } else { "s" })}
            </p>
            <label class="pr-field">
                <span>"Título"</span>
                <input
                    id="pr-title"
                    prop:value=move || title.get()
                    on:input=move |ev| title.set(event_target_value(&ev))
                    on:keydown=move |ev| {
                        if ev.key() == "Enter" {
                            ev.prevent_default();
                            create();
                        }
                    }
                />
            </label>
            <label class="pr-field">
                <span>"Descripción"</span>
                <textarea
                    id="pr-body"
                    rows="6"
                    placeholder="Qué cambia y cómo probarlo (opcional)"
                    prop:value=move || body.get()
                    on:input=move |ev| body.set(event_target_value(&ev))
                ></textarea>
            </label>
            <label class="pr-draft">
                <input
                    id="pr-draft"
                    type="checkbox"
                    prop:checked=move || draft.get()
                    on:change=move |ev| draft.set(event_target_checked(&ev))
                />
                <span>"Crear como borrador"</span>
            </label>
            {needs_push.then(|| view! {
                <p class="pr-note muted">"Antes se sube la rama al remoto con sus commits."</p>
            })}
            {move || error.get().map(|e| view! { <p class="pr-error" role="alert">{e}</p> })}
            <div class="settings-footer pr-footer">
                <button id="pr-cancel" disabled=move || creating.get() on:click=move |_| close()>
                    "Cancelar"
                </button>
                <button
                    id="pr-create"
                    class="primary"
                    disabled=move || creating.get() || title.with(|t| t.trim().is_empty())
                    on:click=move |_| create()
                >
                    {move || if creating.get() { "Creando…" } else { "Crear pull request" }}
                </button>
            </div>
        </section>
    }
}
