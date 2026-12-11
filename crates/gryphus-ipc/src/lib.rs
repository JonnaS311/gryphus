//! Contrato IPC entre `src-tauri` y la UI (Leptos/WASM). Ver docs/architecture/ipc.md.
//!
//! - Todos los comandos reciben un único argumento `req` y devuelven
//!   `Result<T, IpcError>`.
//! - Los ids viajan como `u64`; las rutas como `String` relativas al worktree.
//! - La salida de los agentes no usa JSON: ver [`stream`].
//!
//! No depende de `gryphus-core`: `src-tauri` traduce dominio ⇄ DTO (ADR-011).
#![forbid(unsafe_code)]

pub mod stream;

use serde::{Deserialize, Serialize};

/// Nombres de comandos (`invoke`).
pub mod cmd {
    pub const PICK_FOLDER: &str = "pick_folder";
    pub const OPEN_PROJECT: &str = "open_project";
    /// Crea una carpeta con un repositorio git nuevo (commit inicial vacío) y la abre
    /// como [`OPEN_PROJECT`]. Req: [`super::CreateProjectReq`]; devuelve
    /// [`super::OpenProjectRes`].
    pub const CREATE_PROJECT: &str = "create_project";
    pub const GET_PROJECT: &str = "get_project";
    /// Cierra el proyecto de la ventana (detiene sus agentes y guarda); la ventana vuelve a la bienvenida.
    pub const CLOSE_PROJECT: &str = "close_project";
    /// Al arrancar, reabre en la ventana principal el último proyecto abierto.
    /// Devuelve `true` si lo abrió; solo actúa una vez por proceso.
    pub const RESTORE_LAST_PROJECT: &str = "restore_last_project";
    pub const CREATE_FEATURE: &str = "create_feature";
    pub const DELETE_FEATURE: &str = "delete_feature";
    pub const SPAWN_AGENT: &str = "spawn_agent";
    pub const STOP_AGENT: &str = "stop_agent";
    pub const RESTART_AGENT: &str = "restart_agent";
    pub const REMOVE_AGENT: &str = "remove_agent";
    pub const RENAME_AGENT: &str = "rename_agent";
    pub const AGENT_INPUT: &str = "agent_input";
    pub const AGENT_RESIZE: &str = "agent_resize";
    pub const ATTACH_AGENT: &str = "attach_agent";
    pub const DETACH_AGENT: &str = "detach_agent";
    pub const LIST_DIR: &str = "list_dir";
    /// Archivos del worktree en todos los niveles, sin lo ignorado por `.gitignore`
    /// (buscador de archivos). Req: [`super::WorktreeReq`]; devuelve rutas relativas
    /// ordenadas, como mucho [`super::LIST_FILES_LIMIT`].
    pub const LIST_FILES: &str = "list_files";
    pub const READ_FILE: &str = "read_file";
    pub const WRITE_FILE: &str = "write_file";
    /// Devuelve la ruta nueva.
    pub const RENAME_PATH: &str = "rename_path";
    /// Mueve un archivo o carpeta a otro directorio del mismo worktree (arrastrar en
    /// el explorador). Req: [`super::MovePathReq`]; devuelve la ruta nueva.
    pub const MOVE_PATH: &str = "move_path";
    /// Pega una copia; devuelve la ruta creada.
    pub const COPY_PATH: &str = "copy_path";
    /// Muestra la ruta en el gestor de archivos del sistema (Explorador, Finder…).
    /// Req: [`super::PathReq`]; `""` abre la raíz del worktree.
    pub const REVEAL_PATH: &str = "reveal_path";
    /// Abre un enlace web (p. ej. uno de la terminal de un agente) en el navegador
    /// del sistema. Req: [`super::OpenUrlReq`]; solo `http` y `https`.
    pub const OPEN_URL: &str = "open_url";
    /// Manda un archivo o carpeta a la papelera del sistema. Req: [`super::PathReq`];
    /// la raíz del worktree (`""`) no se puede eliminar.
    pub const DELETE_PATH: &str = "delete_path";
    /// Copia rutas absolutas de fuera (soltar o pegar desde el sistema). Req:
    /// [`super::ImportPathsReq`]; devuelve las rutas creadas.
    pub const IMPORT_PATHS: &str = "import_paths";
    /// Archivos del portapapeles del sistema (rutas absolutas; vacío si no hay).
    pub const CLIPBOARD_FILES: &str = "clipboard_files";
    /// Pone un archivo del worktree en el portapapeles del sistema. Req: [`super::PathReq`].
    pub const CLIPBOARD_COPY_PATH: &str = "clipboard_copy_path";
    pub const GIT_STATUS: &str = "git_status";
    pub const GIT_DIFF: &str = "git_diff";
    pub const GIT_OVERVIEW: &str = "git_overview";
    /// Commit en la branch de un worktree. Req: [`super::CommitReq`]; devuelve
    /// [`super::CommitDto`].
    pub const GIT_COMMIT: &str = "git_commit";
    /// Sube (o publica) la branch de un worktree. Req: [`super::WorktreeReq`];
    /// devuelve [`super::PushDto`].
    pub const GIT_PUSH: &str = "git_push";
    /// Estado de publicación de la branch de un worktree. Req:
    /// [`super::BranchStatusReq`]; devuelve [`super::BranchStatusDto`].
    pub const BRANCH_STATUS: &str = "branch_status";
    /// Pull request de la branch de un worktree. Req: [`super::WorktreeReq`];
    /// devuelve `Option<`[`super::PullRequestDto`]`>`. `UNAVAILABLE` sin `gh`.
    pub const PULL_REQUEST: &str = "pull_request";
    /// Publica la branch si hace falta y crea la pull request. Req:
    /// [`super::CreatePullRequestReq`]; devuelve [`super::PullRequestDto`].
    pub const CREATE_PULL_REQUEST: &str = "create_pull_request";
    /// Terminales instaladas en el sistema. Devuelve `Vec<`[`super::ShellDto`]`>`.
    pub const LIST_SHELLS: &str = "list_shells";
    /// Abre una terminal en un worktree. Req: [`super::OpenTerminalReq`]; devuelve
    /// [`super::TerminalDto`].
    pub const OPEN_TERMINAL: &str = "open_terminal";
    /// Devuelve `Vec<`[`super::TerminalDto`]`>`.
    pub const LIST_TERMINALS: &str = "list_terminals";
    /// Req: [`super::TerminalInputReq`].
    pub const TERMINAL_INPUT: &str = "terminal_input";
    /// Req: [`super::TerminalResizeReq`].
    pub const TERMINAL_RESIZE: &str = "terminal_resize";
    /// Conecta la vista Terminal a la salida (mismo formato que
    /// [`ATTACH_AGENT`], ver [`super::stream`]). Req: [`super::TerminalReq`].
    pub const ATTACH_TERMINAL: &str = "attach_terminal";
    pub const DETACH_TERMINAL: &str = "detach_terminal";
    /// Termina el proceso (si sigue vivo) y quita la terminal. Req: [`super::TerminalReq`].
    pub const CLOSE_TERMINAL: &str = "close_terminal";
    /// La UI lo llama al montarse; devuelve ms desde el arranque del proceso.
    pub const UI_READY: &str = "ui_ready";
    /// Con la guarda activa, cerrar la ventana no la cierra: emite
    /// [`super::event::CLOSE_REQUESTED`] para que la UI pregunte. Req: [`super::CloseGuardReq`].
    pub const SET_CLOSE_GUARD: &str = "set_close_guard";
    /// La UI confirmó el cierre: destruye la ventana (detiene agentes y guarda).
    pub const CONFIRM_CLOSE: &str = "confirm_close";
    /// Actualización ya descargada y lista para instalar, si la hay.
    /// Devuelve `Option<`[`super::UpdateDto`]`>`.
    pub const UPDATE_STATUS: &str = "update_status";
    /// Instala la actualización descargada y reinicia la app. Req:
    /// [`super::InstallUpdateReq`]. Sin `force`, falla con `UPDATE_BLOCKED` si
    /// alguna ventana tiene la guarda de cierre activa.
    pub const INSTALL_UPDATE: &str = "install_update";
}

/// Nombres de eventos (Rust → ventana del proyecto). Son notificaciones: la UI
/// vuelve a pedir lo que necesite.
pub mod event {
    /// Payload: [`super::FeatureEvent`]
    pub const FEATURE_CHANGED: &str = "feature:changed";
    /// Payload: [`super::FeatureEvent`]
    pub const FEATURE_REMOVED: &str = "feature:removed";
    /// Payload: [`super::AgentStatusEvent`]
    pub const AGENT_STATUS: &str = "agent:status";
    /// El agente terminó su tarea y espera instrucciones. Payload: [super::AgentEvent]
    pub const AGENT_IDLE: &str = "agent:idle";
    /// Payload: [`super::FilesChangedEvent`]
    pub const FILES_CHANGED: &str = "fs:changed";
    /// Payload: [`super::WorktreeEvent`]
    pub const GIT_CHANGED: &str = "git:changed";
    /// Payload: `()`
    pub const WORKTREES_CHANGED: &str = "worktrees:changed";
    /// Se abrió, terminó o cerró una terminal. Payload: `()`
    pub const TERMINALS_CHANGED: &str = "terminals:changed";
    /// Se pidió cerrar la ventana con la guarda activa. Payload: `()`
    pub const CLOSE_REQUESTED: &str = "window:close-requested";
    /// Se descargó una versión nueva (a todas las ventanas). Payload: [`super::UpdateDto`]
    pub const UPDATE_READY: &str = "update:ready";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcError {
    /// Código estable (`FEATURE_NOT_FOUND`, `CONFLICT`, …).
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

// ── Proyecto ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDto {
    pub id: String,
    pub root: String,
    pub name: String,
    pub features: Vec<FeatureDto>,
    pub worktrees: Vec<WorktreeDto>,
    pub agents: Vec<AgentDto>,
    pub providers: Vec<ProviderDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureDto {
    pub id: u64,
    pub name: String,
    pub worktrees: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeDto {
    pub id: u64,
    pub path: String,
    pub branch: Option<String>,
    pub is_main: bool,
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDto {
    pub id: u64,
    /// Nombre visible (editable).
    pub name: String,
    pub feature: u64,
    pub worktree: u64,
    pub provider: String,
    pub status: AgentStatusDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum AgentStatusDto {
    Starting,
    Running,
    Exited { code: Option<i32> },
    Failed { reason: String },
}

impl AgentStatusDto {
    pub fn is_active(&self) -> bool {
        matches!(self, AgentStatusDto::Starting | AgentStatusDto::Running)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderDto {
    /// `opencode` | `claude` | `codex` | `antigravity`
    pub id: String,
    pub command: String,
    /// El comando existe en el PATH.
    pub available: bool,
}

// ── Peticiones ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenProjectReq {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateProjectReq {
    /// Carpeta (absoluta) donde se crea el proyecto.
    pub parent: String,
    /// Nombre de la carpeta nueva.
    pub name: String,
}

/// Máximo de rutas que devuelve [`cmd::LIST_FILES`].
pub const LIST_FILES_LIMIT: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenProjectRes {
    /// `true` si se abrió en otra ventana (o se enfocó una existente).
    pub other_window: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WorktreeChoiceDto {
    New { base: Option<String> },
    Existing { id: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateFeatureReq {
    pub name: String,
    pub worktree: WorktreeChoiceDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteFeatureReq {
    pub feature: u64,
    pub remove_worktrees: bool,
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnAgentReq {
    pub feature: u64,
    pub worktree: u64,
    pub provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentReq {
    pub agent: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInputReq {
    pub agent: u64,
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentResizeReq {
    pub agent: u64,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenUrlReq {
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathReq {
    pub worktree: u64,
    /// Relativa al worktree; `""` es la raíz.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameAgentReq {
    pub agent: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenamePathReq {
    pub worktree: u64,
    pub path: String,
    /// Solo el nombre nuevo (un componente), no una ruta.
    pub new_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovePathReq {
    pub worktree: u64,
    pub path: String,
    /// Directorio destino; "" es la raíz. Nunca sobrescribe.
    pub to_dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyPathReq {
    pub from_worktree: u64,
    pub from: String,
    pub to_worktree: u64,
    /// Directorio destino; "" es la raíz.
    pub to_dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPathsReq {
    pub worktree: u64,
    /// Rutas absolutas del sistema.
    pub sources: Vec<String>,
    /// Directorio destino; "" es la raíz.
    pub to_dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteFileReq {
    pub worktree: u64,
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseGuardReq {
    /// `true` si cerrar perdería algo (agentes activos, cambios sin guardar).
    pub guard: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallUpdateReq {
    /// Instalar aunque haya agentes activos o cambios sin guardar (ya confirmado).
    pub force: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeReq {
    pub worktree: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffReq {
    pub worktree: u64,
    /// `None` = cambios sin commit; `Some(branch)` = desde el merge-base con esa branch.
    pub base: Option<String>,
}

// ── Archivos ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKindDto {
    File,
    Dir,
    Symlink,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DirEntryDto {
    pub name: String,
    pub kind: EntryKindDto,
    pub ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileContentDto {
    Text { text: String },
    Binary { size: u64 },
    TooLarge { size: u64, limit: u64 },
}

// ── Git ──────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileStateDto {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

impl FileStateDto {
    /// Letra para el explorador (como `git status --short`).
    pub fn letter(self) -> char {
        match self {
            FileStateDto::Added => 'A',
            FileStateDto::Modified => 'M',
            FileStateDto::Deleted => 'D',
            FileStateDto::Renamed => 'R',
            FileStateDto::Untracked => 'U',
            FileStateDto::Conflicted => '!',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStatusDto {
    pub path: String,
    pub state: FileStateDto,
    pub from: Option<String>,
    pub staged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKindDto {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLineDto {
    pub kind: LineKindDto,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HunkDto {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLineDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiffDto {
    pub path: String,
    pub binary: bool,
    pub hunks: Vec<HunkDto>,
    /// `Some` si su diff no se envió por tamaño: `hunks` va vacío y aquí van
    /// sus cifras.
    #[serde(default)]
    pub omitted: Option<LineCountsDto>,
}

/// Líneas añadidas y eliminadas de un archivo del diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LineCountsDto {
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffDto {
    pub files: Vec<FileDiffDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchDto {
    pub name: String,
    pub is_remote: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub checked_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitOverviewDto {
    pub head: Option<String>,
    pub branches: Vec<BranchDto>,
}

// ── Publicar: commit, push, pull request ─────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitReq {
    pub worktree: u64,
    pub message: String,
    /// `None`: todos los cambios. `Some`: solo esas rutas (relativas al worktree).
    pub paths: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitDto {
    /// Oid abreviado.
    pub oid: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushDto {
    pub remote: String,
    pub branch: String,
    /// La branch no estaba publicada: se publicó y se fijó su upstream.
    pub set_upstream: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchStatusReq {
    pub worktree: u64,
    /// `None`: la branch por defecto del repo.
    pub base: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchStatusDto {
    /// `None` con HEAD desacoplado.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub base: Option<String>,
    /// Commits de la branch que no están en la base, los más recientes primero.
    pub commits: Vec<CommitDto>,
    pub has_remote: bool,
    /// Página web para abrir la pull request sin `gh`.
    pub compare_url: Option<String>,
    /// Título y descripción sugeridos para la pull request (de los commits).
    pub suggested_title: String,
    pub suggested_body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PullRequestStateDto {
    Open,
    Draft,
    Merged,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestDto {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub state: PullRequestStateDto,
    pub base: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatePullRequestReq {
    pub worktree: u64,
    /// Vacío: el asunto del commit (si hay uno) o el nombre de la branch.
    pub title: String,
    /// Vacío: la lista de commits (si hay varios).
    pub body: String,
    /// `None`: la branch por defecto del repo.
    pub base: Option<String>,
    pub draft: bool,
}

// ── Terminales ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellDto {
    /// Estable: `zsh`, `pwsh`, `wsl:Ubuntu`…
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalReq {
    pub terminal: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTerminalReq {
    pub worktree: u64,
    /// Id de [`ShellDto`]; `None`: la predeterminada.
    pub shell: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalInputReq {
    pub terminal: u64,
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalResizeReq {
    pub terminal: u64,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum TerminalStatusDto {
    Running,
    Exited { code: Option<i32> },
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalDto {
    pub id: u64,
    pub worktree: u64,
    pub name: String,
    pub status: TerminalStatusDto,
}

// ── Actualizaciones ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateDto {
    /// Versión nueva (p. ej. `0.4.0`).
    pub version: String,
    /// Notas del release, si las hay.
    pub notes: Option<String>,
}

// ── Payloads de eventos ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureEvent {
    pub feature: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStatusEvent {
    pub agent: u64,
    pub status: AgentStatusDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentEvent {
    pub agent: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesChangedEvent {
    pub worktree: u64,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeEvent {
    pub worktree: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tagged_enums_have_stable_json() {
        let choice = WorktreeChoiceDto::New { base: None };
        assert_eq!(
            serde_json::to_string(&choice).unwrap(),
            r#"{"kind":"new","base":null}"#
        );
        let status = AgentStatusDto::Exited { code: Some(1) };
        assert_eq!(
            serde_json::to_string(&status).unwrap(),
            r#"{"state":"exited","code":1}"#
        );
        let content = FileContentDto::TooLarge { size: 2, limit: 1 };
        assert_eq!(
            serde_json::to_string(&content).unwrap(),
            r#"{"kind":"too_large","size":2,"limit":1}"#
        );
        assert_eq!(
            serde_json::to_string(&TerminalStatusDto::Exited { code: Some(0) }).unwrap(),
            r#"{"state":"exited","code":0}"#
        );
        assert_eq!(
            serde_json::to_string(&TerminalStatusDto::Running).unwrap(),
            r#"{"state":"running"}"#
        );
        assert_eq!(
            serde_json::to_string(&PullRequestStateDto::Merged).unwrap(),
            r#""merged""#
        );
    }

    #[test]
    fn command_names_are_unique() {
        let names = [
            cmd::PICK_FOLDER,
            cmd::OPEN_PROJECT,
            cmd::CREATE_PROJECT,
            cmd::GET_PROJECT,
            cmd::CLOSE_PROJECT,
            cmd::RESTORE_LAST_PROJECT,
            cmd::CREATE_FEATURE,
            cmd::DELETE_FEATURE,
            cmd::SPAWN_AGENT,
            cmd::STOP_AGENT,
            cmd::RESTART_AGENT,
            cmd::REMOVE_AGENT,
            cmd::RENAME_AGENT,
            cmd::AGENT_INPUT,
            cmd::AGENT_RESIZE,
            cmd::ATTACH_AGENT,
            cmd::DETACH_AGENT,
            cmd::LIST_DIR,
            cmd::LIST_FILES,
            cmd::READ_FILE,
            cmd::WRITE_FILE,
            cmd::RENAME_PATH,
            cmd::MOVE_PATH,
            cmd::COPY_PATH,
            cmd::REVEAL_PATH,
            cmd::OPEN_URL,
            cmd::DELETE_PATH,
            cmd::IMPORT_PATHS,
            cmd::CLIPBOARD_FILES,
            cmd::CLIPBOARD_COPY_PATH,
            cmd::GIT_STATUS,
            cmd::GIT_DIFF,
            cmd::GIT_OVERVIEW,
            cmd::GIT_COMMIT,
            cmd::GIT_PUSH,
            cmd::BRANCH_STATUS,
            cmd::PULL_REQUEST,
            cmd::CREATE_PULL_REQUEST,
            cmd::LIST_SHELLS,
            cmd::OPEN_TERMINAL,
            cmd::LIST_TERMINALS,
            cmd::TERMINAL_INPUT,
            cmd::TERMINAL_RESIZE,
            cmd::ATTACH_TERMINAL,
            cmd::DETACH_TERMINAL,
            cmd::CLOSE_TERMINAL,
            cmd::UI_READY,
            cmd::SET_CLOSE_GUARD,
            cmd::CONFIRM_CLOSE,
            cmd::UPDATE_STATUS,
            cmd::INSTALL_UPDATE,
        ];
        let unique: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(unique.len(), names.len());
    }
}
