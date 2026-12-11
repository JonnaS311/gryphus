//! Puerto del servicio que aloja el repositorio (pull requests). Implementación
//! real en `gryphus-github` (CLI `gh`).

use std::path::Path;

use crate::names::BranchName;

use super::PortResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestState {
    Open,
    /// Abierta como borrador.
    Draft,
    Merged,
    /// Cerrada sin fusionar.
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub state: PullRequestState,
    /// Branch a la que se quiere fusionar.
    pub base: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPullRequest {
    /// Branch con los cambios (ya publicada).
    pub head: BranchName,
    pub base: BranchName,
    pub title: String,
    pub body: String,
    pub draft: bool,
}

pub trait HostingPort: Send + Sync {
    /// La pull request más reciente de `head` (abierta, fusionada o cerrada).
    /// `Unavailable` si la herramienta no está instalada o el repo no es de este
    /// servicio; `PermissionDenied` sin sesión iniciada.
    fn find_pull_request(
        &self,
        worktree: &Path,
        head: &BranchName,
    ) -> PortResult<Option<PullRequest>>;
    /// Crea la pull request (la branch ya debe estar publicada).
    fn create_pull_request(&self, worktree: &Path, req: &NewPullRequest)
        -> PortResult<PullRequest>;
}
