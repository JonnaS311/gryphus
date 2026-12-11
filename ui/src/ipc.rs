//! API tipada del backend. Es la única capa que llama a `bridge::tauri`.

use gryphus_ipc::*;

use crate::bridge::tauri::{invoke, invoke_with_channel};
use crate::bridge::xterm::TerminalChannel;

pub type IpcResult<T> = Result<T, IpcError>;

async fn call<Res: serde::de::DeserializeOwned>(cmd: &str) -> IpcResult<Res> {
    invoke::<(), Res>(cmd, None).await
}

pub async fn pick_folder() -> IpcResult<Option<String>> {
    call(cmd::PICK_FOLDER).await
}

pub async fn open_project(path: String) -> IpcResult<OpenProjectRes> {
    invoke(cmd::OPEN_PROJECT, Some(&OpenProjectReq { path })).await
}

pub async fn create_project(parent: String, name: String) -> IpcResult<OpenProjectRes> {
    invoke(
        cmd::CREATE_PROJECT,
        Some(&CreateProjectReq { parent, name }),
    )
    .await
}

pub async fn get_project() -> IpcResult<Option<ProjectDto>> {
    call(cmd::GET_PROJECT).await
}

pub async fn close_project() -> IpcResult<()> {
    call(cmd::CLOSE_PROJECT).await
}

pub async fn restore_last_project() -> IpcResult<bool> {
    call(cmd::RESTORE_LAST_PROJECT).await
}

pub async fn create_feature(name: String, worktree: WorktreeChoiceDto) -> IpcResult<u64> {
    invoke(
        cmd::CREATE_FEATURE,
        Some(&CreateFeatureReq { name, worktree }),
    )
    .await
}

pub async fn delete_feature(feature: u64, remove_worktrees: bool, force: bool) -> IpcResult<()> {
    invoke(
        cmd::DELETE_FEATURE,
        Some(&DeleteFeatureReq {
            feature,
            remove_worktrees,
            force,
        }),
    )
    .await
}

pub async fn spawn_agent(feature: u64, worktree: u64, provider: String) -> IpcResult<u64> {
    invoke(
        cmd::SPAWN_AGENT,
        Some(&SpawnAgentReq {
            feature,
            worktree,
            provider,
        }),
    )
    .await
}

pub async fn stop_agent(agent: u64) -> IpcResult<()> {
    invoke(cmd::STOP_AGENT, Some(&AgentReq { agent })).await
}

pub async fn restart_agent(agent: u64) -> IpcResult<()> {
    invoke(cmd::RESTART_AGENT, Some(&AgentReq { agent })).await
}

pub async fn remove_agent(agent: u64) -> IpcResult<()> {
    invoke(cmd::REMOVE_AGENT, Some(&AgentReq { agent })).await
}

pub async fn rename_agent(agent: u64, name: String) -> IpcResult<()> {
    invoke(cmd::RENAME_AGENT, Some(&RenameAgentReq { agent, name })).await
}

pub async fn agent_input(agent: u64, data: String) -> IpcResult<()> {
    invoke(cmd::AGENT_INPUT, Some(&AgentInputReq { agent, data })).await
}

pub async fn agent_resize(agent: u64, cols: u16, rows: u16) -> IpcResult<()> {
    invoke(
        cmd::AGENT_RESIZE,
        Some(&AgentResizeReq { agent, cols, rows }),
    )
    .await
}

pub async fn attach_agent(agent: u64, channel: &TerminalChannel) -> IpcResult<()> {
    invoke_with_channel(cmd::ATTACH_AGENT, &AgentReq { agent }, channel).await
}

pub async fn detach_agent() -> IpcResult<()> {
    call(cmd::DETACH_AGENT).await
}

pub async fn list_dir(worktree: u64, path: String) -> IpcResult<Vec<DirEntryDto>> {
    invoke(cmd::LIST_DIR, Some(&PathReq { worktree, path })).await
}

/// Todas las rutas de archivos del worktree (buscador de archivos).
pub async fn list_files(worktree: u64) -> IpcResult<Vec<String>> {
    invoke(cmd::LIST_FILES, Some(&WorktreeReq { worktree })).await
}

pub async fn read_file(worktree: u64, path: String) -> IpcResult<FileContentDto> {
    invoke(cmd::READ_FILE, Some(&PathReq { worktree, path })).await
}

pub async fn write_file(worktree: u64, path: String, content: String) -> IpcResult<()> {
    invoke(
        cmd::WRITE_FILE,
        Some(&WriteFileReq {
            worktree,
            path,
            content,
        }),
    )
    .await
}

/// Devuelve la ruta nueva.
pub async fn rename_path(worktree: u64, path: String, new_name: String) -> IpcResult<String> {
    invoke(
        cmd::RENAME_PATH,
        Some(&RenamePathReq {
            worktree,
            path,
            new_name,
        }),
    )
    .await
}

/// Mueve `path` dentro de `to_dir` (mismo worktree); devuelve la ruta nueva.
pub async fn move_path(worktree: u64, path: String, to_dir: String) -> IpcResult<String> {
    invoke(
        cmd::MOVE_PATH,
        Some(&MovePathReq {
            worktree,
            path,
            to_dir,
        }),
    )
    .await
}

/// Pega una copia de `from` dentro de `to_dir`; devuelve la ruta creada.
pub async fn copy_path(
    from_worktree: u64,
    from: String,
    to_worktree: u64,
    to_dir: String,
) -> IpcResult<String> {
    invoke(
        cmd::COPY_PATH,
        Some(&CopyPathReq {
            from_worktree,
            from,
            to_worktree,
            to_dir,
        }),
    )
    .await
}

/// Muestra la ruta en el gestor de archivos del sistema (`""` abre la raíz).
pub async fn reveal_path(worktree: u64, path: String) -> IpcResult<()> {
    invoke(cmd::REVEAL_PATH, Some(&PathReq { worktree, path })).await
}

/// Abre un enlace web en el navegador del sistema (solo `http` y `https`).
pub async fn open_url(url: String) -> IpcResult<()> {
    invoke(cmd::OPEN_URL, Some(&OpenUrlReq { url })).await
}

/// Manda el archivo o carpeta a la papelera del sistema.
pub async fn delete_path(worktree: u64, path: String) -> IpcResult<()> {
    invoke(cmd::DELETE_PATH, Some(&PathReq { worktree, path })).await
}

/// Copia rutas absolutas de fuera dentro de `to_dir`; devuelve las rutas creadas.
pub async fn import_paths(
    worktree: u64,
    sources: Vec<String>,
    to_dir: String,
) -> IpcResult<Vec<String>> {
    invoke(
        cmd::IMPORT_PATHS,
        Some(&ImportPathsReq {
            worktree,
            sources,
            to_dir,
        }),
    )
    .await
}

/// Archivos del portapapeles del sistema (vacío si no hay).
pub async fn clipboard_files() -> IpcResult<Vec<String>> {
    call(cmd::CLIPBOARD_FILES).await
}

pub async fn clipboard_copy_path(worktree: u64, path: String) -> IpcResult<()> {
    invoke(cmd::CLIPBOARD_COPY_PATH, Some(&PathReq { worktree, path })).await
}

pub async fn git_status(worktree: u64) -> IpcResult<Vec<FileStatusDto>> {
    invoke(cmd::GIT_STATUS, Some(&WorktreeReq { worktree })).await
}

pub async fn git_diff(worktree: u64, base: Option<String>) -> IpcResult<DiffDto> {
    invoke(cmd::GIT_DIFF, Some(&DiffReq { worktree, base })).await
}

pub async fn git_overview() -> IpcResult<GitOverviewDto> {
    call(cmd::GIT_OVERVIEW).await
}

pub async fn set_close_guard(guard: bool) -> IpcResult<()> {
    invoke(cmd::SET_CLOSE_GUARD, Some(&CloseGuardReq { guard })).await
}

pub async fn confirm_close() -> IpcResult<()> {
    call(cmd::CONFIRM_CLOSE).await
}

/// Actualización ya descargada, si la hay.
pub async fn update_status() -> IpcResult<Option<UpdateDto>> {
    call(cmd::UPDATE_STATUS).await
}

/// Instala la actualización y reinicia. Sin `force` falla con `UPDATE_BLOCKED`
/// si alguna ventana tiene agentes activos o cambios sin guardar.
pub async fn install_update(force: bool) -> IpcResult<()> {
    invoke(cmd::INSTALL_UPDATE, Some(&InstallUpdateReq { force })).await
}

/// Marca el arranque en frío (ms desde el inicio del proceso).
pub async fn ui_ready() -> IpcResult<u64> {
    call(cmd::UI_READY).await
}

// ── Publicar: commit, push, pull request ─────────────────────────────────────

/// `paths = None`: todos los cambios del worktree.
pub async fn git_commit(
    worktree: u64,
    message: String,
    paths: Option<Vec<String>>,
) -> IpcResult<CommitDto> {
    invoke(
        cmd::GIT_COMMIT,
        Some(&CommitReq {
            worktree,
            message,
            paths,
        }),
    )
    .await
}

pub async fn git_push(worktree: u64) -> IpcResult<PushDto> {
    invoke(cmd::GIT_PUSH, Some(&WorktreeReq { worktree })).await
}

pub async fn branch_status(worktree: u64, base: Option<String>) -> IpcResult<BranchStatusDto> {
    invoke(
        cmd::BRANCH_STATUS,
        Some(&BranchStatusReq { worktree, base }),
    )
    .await
}

pub async fn pull_request(worktree: u64) -> IpcResult<Option<PullRequestDto>> {
    invoke(cmd::PULL_REQUEST, Some(&WorktreeReq { worktree })).await
}

pub async fn create_pull_request(req: CreatePullRequestReq) -> IpcResult<PullRequestDto> {
    invoke(cmd::CREATE_PULL_REQUEST, Some(&req)).await
}

// ── Terminales ───────────────────────────────────────────────────────────────

pub async fn list_shells() -> IpcResult<Vec<ShellDto>> {
    call(cmd::LIST_SHELLS).await
}

/// `shell = None`: la predeterminada del sistema.
pub async fn open_terminal(
    worktree: u64,
    shell: Option<String>,
    cols: u16,
    rows: u16,
) -> IpcResult<TerminalDto> {
    invoke(
        cmd::OPEN_TERMINAL,
        Some(&OpenTerminalReq {
            worktree,
            shell,
            cols,
            rows,
        }),
    )
    .await
}

pub async fn list_terminals() -> IpcResult<Vec<TerminalDto>> {
    call(cmd::LIST_TERMINALS).await
}

pub async fn terminal_input(terminal: u64, data: String) -> IpcResult<()> {
    invoke(
        cmd::TERMINAL_INPUT,
        Some(&TerminalInputReq { terminal, data }),
    )
    .await
}

pub async fn terminal_resize(terminal: u64, cols: u16, rows: u16) -> IpcResult<()> {
    invoke(
        cmd::TERMINAL_RESIZE,
        Some(&TerminalResizeReq {
            terminal,
            cols,
            rows,
        }),
    )
    .await
}

pub async fn attach_terminal(terminal: u64, channel: &TerminalChannel) -> IpcResult<()> {
    invoke_with_channel(cmd::ATTACH_TERMINAL, &TerminalReq { terminal }, channel).await
}

pub async fn detach_terminal() -> IpcResult<()> {
    call(cmd::DETACH_TERMINAL).await
}

pub async fn close_terminal(terminal: u64) -> IpcResult<()> {
    invoke(cmd::CLOSE_TERMINAL, Some(&TerminalReq { terminal })).await
}
