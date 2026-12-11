//! Comandos Tauri. Cada uno: valida la entrada, resuelve la sesión de la ventana
//! que llama y ejecuta el caso de uso en un hilo bloqueante (nunca en el hilo de UI).

use std::path::PathBuf;
use std::sync::Arc;

use gryphus_app::ProjectSession;
use gryphus_core::ports::{AgentChunk, ChunkSink, TermSize};
use gryphus_core::{AgentId, FeatureId, ProjectId, TerminalId, WorktreeId};
use gryphus_ipc::*;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::dto;
use crate::events::TauriEvents;
use crate::state::AppState;

type CmdResult<T> = Result<T, IpcError>;

fn internal(e: impl std::fmt::Display) -> IpcError {
    IpcError {
        code: "INTERNAL".into(),
        message: e.to_string(),
    }
}

/// Ejecuta trabajo bloqueante (git, disco, procesos) fuera del hilo de la UI.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(internal)?
}

/// La sesión siempre se deduce de la ventana que llama (ADR-003).
fn session(state: &AppState, window: &WebviewWindow) -> CmdResult<ProjectSession> {
    state
        .registry()
        .session(window.label())
        .ok_or_else(|| IpcError {
            code: "NO_PROJECT".into(),
            message: "esta ventana no tiene un proyecto abierto".into(),
        })
}

/// Atajo: resuelve la sesión y ejecuta `f` en un hilo bloqueante.
async fn with_session<T: Send + 'static>(
    state: &AppState,
    window: &WebviewWindow,
    f: impl FnOnce(ProjectSession) -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    let s = session(state, window)?;
    blocking(move || f(s)).await
}

fn project_dto(s: &ProjectSession) -> ProjectDto {
    dto::project(&s.project(), s.config(), |cmd| {
        gryphus_agents::resolve_program(cmd, None).is_some()
    })
}

// ── Métricas ─────────────────────────────────────────────────────────────────

static UI_READY_MS: std::sync::OnceLock<u64> = std::sync::OnceLock::new();

/// Arranque en frío: ms desde el inicio del proceso hasta que la primera UI se montó.
#[tauri::command]
pub fn ui_ready(app: AppHandle) -> u64 {
    *UI_READY_MS.get_or_init(|| {
        crate::startup::trace("ui_ready");
        if crate::startup::exit_when_ready() {
            app.exit(0);
        }
        crate::startup::elapsed_ms()
    })
}

// ── Cierre de ventana ────────────────────────────────────────────────────────

#[tauri::command]
pub fn set_close_guard(window: WebviewWindow, state: State<'_, AppState>, req: CloseGuardReq) {
    state.set_close_guard(window.label(), req.guard);
}

#[tauri::command]
pub fn confirm_close(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<()> {
    state.set_close_guard(window.label(), false);
    // `destroy` no vuelve a emitir CloseRequested; `Destroyed` hace la limpieza.
    window.destroy().map_err(internal)
}

// ── Actualizaciones ──────────────────────────────────────────────────────────

#[tauri::command]
pub fn update_status(pending: State<'_, crate::updater::PendingUpdate>) -> Option<UpdateDto> {
    pending.info()
}

#[tauri::command]
pub async fn install_update(app: AppHandle, req: InstallUpdateReq) -> CmdResult<()> {
    if !req.force && app.state::<AppState>().any_close_guard() {
        return Err(IpcError {
            code: "UPDATE_BLOCKED".into(),
            message: "hay agentes activos o cambios sin guardar".into(),
        });
    }
    if app
        .state::<crate::updater::PendingUpdate>()
        .info()
        .is_none()
    {
        return Err(IpcError {
            code: "NO_UPDATE".into(),
            message: "no hay ninguna actualización descargada".into(),
        });
    }
    blocking(move || {
        // Antes de instalar: en Windows el instalador termina el proceso.
        app.state::<AppState>().close_all();
        crate::updater::install_pending(&app).map_err(internal)?;
        app.restart()
    })
    .await
}

// ── Proyecto y ventanas ──────────────────────────────────────────────────────

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> CmdResult<Option<String>> {
    blocking(move || {
        Ok(app
            .dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned()))
    })
    .await
}

#[tauri::command]
pub async fn open_project(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: OpenProjectReq,
) -> CmdResult<OpenProjectRes> {
    let path = PathBuf::from(&req.path);
    let git = state.git.clone();
    let root = blocking(move || {
        use gryphus_core::ports::GitPort;
        git.repo_info(&path)
            .map(|i| i.root)
            .map_err(|e| dto::error(e.into()))
    })
    .await?;

    // Un proyecto vive en una sola ventana: si ya está abierto, se enfoca.
    let existing_label = state.registry().label_for_root(&root);
    if let Some(label) = existing_label {
        if let Some(existing) = app.get_webview_window(&label) {
            let _ = existing.set_focus();
        }
        state.last_project.remember(&root);
        return Ok(OpenProjectRes {
            other_window: label != window.label(),
        });
    }

    let reuse_current = state.registry().session(window.label()).is_none();
    let label = if reuse_current {
        window.label().to_owned()
    } else {
        // Una ventana de proyecto cuyo proyecto se cerró sigue viva con su etiqueta:
        // reutilizarla haría fallar `build()` ("label already exists").
        let base = format!("project-{}", ProjectId::from_canonical_root(&root));
        let mut label = base.clone();
        let mut n = 1;
        while app.get_webview_window(&label).is_some() || state.registry().session(&label).is_some()
        {
            n += 1;
            label = format!("{base}-{n}");
        }
        label
    };
    let events = Arc::new(TauriEvents {
        app: app.clone(),
        label: label.clone(),
    });
    let ports = state.ports(events);
    let open_root = root.clone();
    let session =
        blocking(move || ProjectSession::open(&open_root, ports).map_err(dto::error)).await?;
    let title = format!(
        "Gryphus — {}",
        root.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    {
        // Mientras se abría (await) otra llamada pudo abrir el mismo proyecto
        // (doble clic): dos sesiones del mismo repo se pisarían al guardar.
        let mut registry = state.registry();
        if let Some(existing) = registry.label_for_root(&root) {
            drop(registry);
            drop(session); // recién abierta: sin agentes que detener
            if let Some(w) = app.get_webview_window(&existing) {
                let _ = w.set_focus();
            }
            return Ok(OpenProjectRes {
                other_window: existing != window.label(),
            });
        }
        // Dos aperturas simultáneas de proyectos distintos en una ventana vacía:
        // la segunda sustituiría a la primera dejándola huérfana.
        if registry.session(&label).is_some() {
            return Err(IpcError {
                code: "CONFLICT".into(),
                message: "esta ventana ya está abriendo otro proyecto".into(),
            });
        }
        registry.bind(&label, session.clone());
    }

    if reuse_current {
        let _ = window.set_title(&title);
    } else if let Err(e) = crate::window_builder(&app, &label, &title).build() {
        // Sin ventana, la sesión quedaría registrada para siempre: el proyecto no
        // se podría volver a abrir y sus agentes nunca se detendrían.
        state.registry().remove(&label);
        let _ = session.close();
        return Err(internal(e));
    }
    state.last_project.remember(&root);
    Ok(OpenProjectRes {
        other_window: !reuse_current,
    })
}

/// Crea la carpeta `name` en `parent` con un repositorio git nuevo y la abre como
/// [`open_project`] (en esta ventana si está vacía; si no, en otra).
#[tauri::command]
pub async fn create_project(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: CreateProjectReq,
) -> CmdResult<OpenProjectRes> {
    let git = state.git.clone();
    let parent = PathBuf::from(&req.parent);
    let dir = blocking(move || {
        gryphus_app::create_project(git.as_ref(), &parent, &req.name).map_err(dto::error)
    })
    .await?;
    let req = OpenProjectReq {
        path: dir.to_string_lossy().into_owned(),
    };
    open_project(app, window, state, req).await
}

/// Reabre el último proyecto en la ventana principal, una sola vez por proceso.
/// Si ya no se puede abrir (repo borrado o movido) se olvida en silencio y la
/// ventana queda en la bienvenida.
#[tauri::command]
pub async fn restore_last_project(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<bool> {
    if window.label() != "main"
        || state.registry().session(window.label()).is_some()
        || !state.last_project.take_restore()
    {
        return Ok(false);
    }
    let Some(root) = state.last_project.get() else {
        return Ok(false);
    };
    let req = OpenProjectReq {
        path: root.to_string_lossy().into_owned(),
    };
    match open_project(app, window, state.clone(), req).await {
        Ok(res) => Ok(!res.other_window),
        Err(_) => {
            state.last_project.forget(&root);
            Ok(false)
        }
    }
}

/// `None` si la ventana aún no tiene proyecto (pantalla de bienvenida).
#[tauri::command]
pub async fn get_project(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<Option<ProjectDto>> {
    // El guard del registro no puede vivir a través del `await`.
    let current = state.registry().session(window.label());
    match current {
        None => Ok(None),
        Some(s) => blocking(move || Ok(Some(project_dto(&s)))).await,
    }
}

/// Cierra el proyecto de esta ventana sin cerrarla: suelta la terminal, detiene
/// los agentes y guarda. Idempotente.
#[tauri::command]
pub async fn close_project(window: WebviewWindow, state: State<'_, AppState>) -> CmdResult<()> {
    state.detach(window.label());
    let session = state.registry().remove(window.label());
    let _ = window.set_title("Gryphus");
    match session {
        None => Ok(()),
        Some(s) => {
            // Cerrarlo a mano significa no querer verlo al arrancar (cerrar la
            // ventana o la app no pasa por aquí y sí lo conserva).
            state.last_project.forget(s.root());
            blocking(move || s.close().map_err(dto::error)).await
        }
    }
}

// ── Features ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn create_feature(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: CreateFeatureReq,
) -> CmdResult<u64> {
    with_session(&state, &window, move |s| {
        s.create_feature(&req.name, dto::worktree_choice(req.worktree))
            .map(|f| f.get())
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn delete_feature(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: DeleteFeatureReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        s.delete_feature(
            FeatureId::from_raw(req.feature),
            req.remove_worktrees,
            req.force,
        )
        .map_err(dto::error)
    })
    .await
}

// ── Agentes ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn spawn_agent(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: SpawnAgentReq,
) -> CmdResult<u64> {
    let provider = dto::provider(&req.provider)?;
    with_session(&state, &window, move |s| {
        s.spawn_agent(
            FeatureId::from_raw(req.feature),
            WorktreeId::from_raw(req.worktree),
            provider,
        )
        .map(|a| a.get())
        .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn stop_agent(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: AgentReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        s.stop_agent(AgentId::from_raw(req.agent))
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn restart_agent(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: AgentReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        s.restart_agent(AgentId::from_raw(req.agent))
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn remove_agent(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: AgentReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        s.remove_agent(AgentId::from_raw(req.agent))
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn rename_agent(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: RenameAgentReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        s.rename_agent(AgentId::from_raw(req.agent), &req.name)
            .map_err(dto::error)
    })
    .await
}

/// Entrada de teclado: camino caliente, sin hilo bloqueante (escribir en la PTY es inmediato).
#[tauri::command]
pub fn agent_input(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: AgentInputReq,
) -> CmdResult<()> {
    session(&state, &window)?
        .agent_input(AgentId::from_raw(req.agent), req.data.as_bytes())
        .map_err(dto::error)
}

#[tauri::command]
pub fn agent_resize(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: AgentResizeReq,
) -> CmdResult<()> {
    session(&state, &window)?
        .agent_resize(
            AgentId::from_raw(req.agent),
            TermSize {
                cols: req.cols.max(1),
                rows: req.rows.max(1),
            },
        )
        .map_err(dto::error)
}

struct ChannelSink(Channel<InvokeResponseBody>);

impl ChunkSink for ChannelSink {
    fn send(&self, chunk: AgentChunk) -> bool {
        self.0
            .send(InvokeResponseBody::Raw(dto::chunk(chunk)))
            .is_ok()
    }
}

/// Conecta la terminal de la ventana a un agente (sustituye la conexión anterior).
#[tauri::command]
pub fn attach_agent(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: AgentReq,
    channel: Channel<InvokeResponseBody>,
) -> CmdResult<()> {
    let s = session(&state, &window)?;
    state.detach(window.label());
    let sub = s
        .attach_agent(AgentId::from_raw(req.agent), Arc::new(ChannelSink(channel)))
        .map_err(dto::error)?;
    state.attach(window.label(), sub);
    Ok(())
}

#[tauri::command]
pub fn detach_agent(window: WebviewWindow, state: State<'_, AppState>) {
    state.detach(window.label());
}

// ── Archivos ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_dir(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: PathReq,
) -> CmdResult<Vec<DirEntryDto>> {
    with_session(&state, &window, move |s| {
        s.list_dir(WorktreeId::from_raw(req.worktree), &req.path)
            .map(|v| v.into_iter().map(dto::dir_entry).collect())
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn list_files(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: WorktreeReq,
) -> CmdResult<Vec<String>> {
    with_session(&state, &window, move |s| {
        s.list_files(WorktreeId::from_raw(req.worktree), LIST_FILES_LIMIT)
            .map(|v| v.into_iter().map(String::from).collect())
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn read_file(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: PathReq,
) -> CmdResult<FileContentDto> {
    with_session(&state, &window, move |s| {
        s.read_file(WorktreeId::from_raw(req.worktree), &req.path)
            .map(dto::file_content)
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn write_file(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: WriteFileReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        s.write_file(
            WorktreeId::from_raw(req.worktree),
            &req.path,
            req.content.as_bytes(),
        )
        .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn rename_path(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: RenamePathReq,
) -> CmdResult<String> {
    with_session(&state, &window, move |s| {
        s.rename_path(WorktreeId::from_raw(req.worktree), &req.path, &req.new_name)
            .map(String::from)
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn move_path(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: MovePathReq,
) -> CmdResult<String> {
    with_session(&state, &window, move |s| {
        s.move_path(WorktreeId::from_raw(req.worktree), &req.path, &req.to_dir)
            .map(String::from)
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn copy_path(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: CopyPathReq,
) -> CmdResult<String> {
    with_session(&state, &window, move |s| {
        s.copy_path(
            WorktreeId::from_raw(req.from_worktree),
            &req.from,
            WorktreeId::from_raw(req.to_worktree),
            &req.to_dir,
        )
        .map(String::from)
        .map_err(dto::error)
    })
    .await
}

/// Muestra el archivo o carpeta en el gestor de archivos del sistema.
#[tauri::command]
pub async fn reveal_path(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: PathReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        let path = s
            .absolute_path(WorktreeId::from_raw(req.worktree), &req.path)
            .map_err(dto::error)?;
        if std::fs::symlink_metadata(&path).is_err() {
            return Err(IpcError {
                code: "NOT_FOUND".into(),
                message: format!("{} no existe", path.display()),
            });
        }
        crate::reveal::reveal(&path, !req.path.is_empty()).map_err(internal)
    })
    .await
}

/// Abre un enlace web en el navegador del sistema, sin preguntar (los de la terminal
/// de un agente). Solo `http` y `https`.
#[tauri::command]
pub async fn open_url(req: OpenUrlReq) -> CmdResult<()> {
    let url = crate::browser::checked(&req.url)
        .map_err(|reason| IpcError {
            code: "INVALID_INPUT".into(),
            message: reason.message().into(),
        })?
        .to_owned();
    blocking(move || crate::browser::open(&url).map_err(internal)).await
}

/// Manda el archivo o carpeta a la papelera del sistema (recuperable desde allí).
#[tauri::command]
pub async fn delete_path(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: PathReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        if req.path.trim_matches(['/', '\\', '.']).is_empty() {
            return Err(IpcError {
                code: "INVALID".into(),
                message: "no se puede eliminar la raíz del worktree".into(),
            });
        }
        let path = s
            .absolute_path(WorktreeId::from_raw(req.worktree), &req.path)
            .map_err(dto::error)?;
        if std::fs::symlink_metadata(&path).is_err() {
            return Err(IpcError {
                code: "NOT_FOUND".into(),
                message: format!("{} no existe", path.display()),
            });
        }
        trash::delete(&path).map_err(|e| IpcError {
            code: "TRASH".into(),
            message: format!("no se pudo mandar a la papelera {}: {e}", path.display()),
        })
    })
    .await
}

#[tauri::command]
pub async fn import_paths(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: ImportPathsReq,
) -> CmdResult<Vec<String>> {
    with_session(&state, &window, move |s| {
        let sources: Vec<PathBuf> = req.sources.iter().map(PathBuf::from).collect();
        s.import_paths(WorktreeId::from_raw(req.worktree), &sources, &req.to_dir)
            .map(|v| v.into_iter().map(String::from).collect())
            .map_err(dto::error)
    })
    .await
}

// ── Portapapeles del sistema ─────────────────────────────────────────────────

/// Archivos copiados en el sistema (p. ej. Ctrl+C en el explorador de Windows).
/// Sin archivos, o sin portapapeles disponible, devuelve una lista vacía.
#[tauri::command]
pub async fn clipboard_files(app: AppHandle) -> CmdResult<Vec<String>> {
    blocking(move || {
        let files = app
            .state::<AppState>()
            .with_clipboard(|c| c.get().file_list())
            .unwrap_or_default();
        Ok(files
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect())
    })
    .await
}

/// Pone un archivo o carpeta del worktree en el portapapeles del sistema, para
/// pegarlo en la terminal de un agente, en el explorador o fuera de Gryphus.
#[tauri::command]
pub async fn clipboard_copy_path(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: PathReq,
) -> CmdResult<()> {
    let app = window.app_handle().clone();
    with_session(&state, &window, move |s| {
        let path = s
            .absolute_path(WorktreeId::from_raw(req.worktree), &req.path)
            .map_err(dto::error)?;
        app.state::<AppState>()
            .with_clipboard(|c| c.set().file_list(&[path]))
            .map_err(|e| IpcError {
                code: "CLIPBOARD".into(),
                message: format!("no se pudo usar el portapapeles del sistema: {e}"),
            })
    })
    .await
}

// ── Git ──────────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn git_status(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: WorktreeReq,
) -> CmdResult<Vec<FileStatusDto>> {
    with_session(&state, &window, move |s| {
        s.git_status(WorktreeId::from_raw(req.worktree))
            .map(|v| v.into_iter().map(dto::file_status).collect())
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn git_diff(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: DiffReq,
) -> CmdResult<DiffDto> {
    let base = dto::diff_base(req.base)?;
    with_session(&state, &window, move |s| {
        s.git_diff(WorktreeId::from_raw(req.worktree), &base)
            .map(dto::diff)
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn git_overview(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<GitOverviewDto> {
    with_session(&state, &window, move |s| {
        s.git_overview().map(dto::overview).map_err(dto::error)
    })
    .await
}

// ── Publicar: commit, push, pull request ─────────────────────────────────────

#[tauri::command]
pub async fn git_commit(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: CommitReq,
) -> CmdResult<CommitDto> {
    with_session(&state, &window, move |s| {
        s.commit(
            WorktreeId::from_raw(req.worktree),
            &req.message,
            req.paths.as_deref(),
        )
        .map(dto::commit)
        .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn git_push(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: WorktreeReq,
) -> CmdResult<PushDto> {
    with_session(&state, &window, move |s| {
        s.push(WorktreeId::from_raw(req.worktree))
            .map(dto::push)
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn branch_status(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: BranchStatusReq,
) -> CmdResult<BranchStatusDto> {
    with_session(&state, &window, move |s| {
        s.branch_status(WorktreeId::from_raw(req.worktree), req.base.as_deref())
            .map(dto::branch_status)
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn pull_request(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: WorktreeReq,
) -> CmdResult<Option<PullRequestDto>> {
    with_session(&state, &window, move |s| {
        s.pull_request(WorktreeId::from_raw(req.worktree))
            .map(|pr| pr.map(dto::pull_request))
            .map_err(dto::error)
    })
    .await
}

#[tauri::command]
pub async fn create_pull_request(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: CreatePullRequestReq,
) -> CmdResult<PullRequestDto> {
    with_session(&state, &window, move |s| {
        let draft = gryphus_app::PullRequestDraft {
            title: req.title,
            body: req.body,
            base: req.base,
            draft: req.draft,
        };
        s.create_pull_request(WorktreeId::from_raw(req.worktree), draft)
            .map(dto::pull_request)
            .map_err(dto::error)
    })
    .await
}

// ── Terminales ───────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_shells(state: State<'_, AppState>) -> CmdResult<Vec<ShellDto>> {
    let shells = state.shells();
    Ok(shells.iter().map(dto::shell).collect())
}

#[tauri::command]
pub async fn open_terminal(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: OpenTerminalReq,
) -> CmdResult<TerminalDto> {
    let shells = state.shells();
    let shell = dto::pick_shell(&shells, req.shell.as_deref())?.clone();
    with_session(&state, &window, move |s| {
        let launch = gryphus_app::TerminalLaunch {
            name: shell.name,
            program: shell.program,
            args: shell.args,
        };
        let size = TermSize {
            cols: req.cols.max(1),
            rows: req.rows.max(1),
        };
        let id = s
            .open_terminal(WorktreeId::from_raw(req.worktree), launch, size)
            .map_err(dto::error)?;
        s.terminals()
            .into_iter()
            .find(|t| t.id == id)
            .map(dto::terminal)
            .ok_or_else(|| internal("la terminal recién abierta no aparece"))
    })
    .await
}

#[tauri::command]
pub async fn list_terminals(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<Vec<TerminalDto>> {
    let s = session(&state, &window)?;
    Ok(s.terminals().into_iter().map(dto::terminal).collect())
}

#[tauri::command]
pub fn terminal_input(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: TerminalInputReq,
) -> CmdResult<()> {
    session(&state, &window)?
        .terminal_input(TerminalId::from_raw(req.terminal), req.data.as_bytes())
        .map_err(dto::error)
}

#[tauri::command]
pub fn terminal_resize(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: TerminalResizeReq,
) -> CmdResult<()> {
    session(&state, &window)?
        .terminal_resize(
            TerminalId::from_raw(req.terminal),
            TermSize {
                cols: req.cols.max(1),
                rows: req.rows.max(1),
            },
        )
        .map_err(dto::error)
}

/// Conecta la vista Terminal de la ventana a una terminal (sustituye la anterior).
#[tauri::command]
pub fn attach_terminal(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: TerminalReq,
    channel: Channel<InvokeResponseBody>,
) -> CmdResult<()> {
    let s = session(&state, &window)?;
    state.detach_terminal(window.label());
    let sub = s
        .attach_terminal(
            TerminalId::from_raw(req.terminal),
            Arc::new(ChannelSink(channel)),
        )
        .map_err(dto::error)?;
    state.attach_terminal(window.label(), sub);
    Ok(())
}

#[tauri::command]
pub fn detach_terminal(window: WebviewWindow, state: State<'_, AppState>) {
    state.detach_terminal(window.label());
}

#[tauri::command]
pub async fn close_terminal(
    window: WebviewWindow,
    state: State<'_, AppState>,
    req: TerminalReq,
) -> CmdResult<()> {
    with_session(&state, &window, move |s| {
        s.close_terminal(TerminalId::from_raw(req.terminal))
            .map_err(dto::error)
    })
    .await
}
