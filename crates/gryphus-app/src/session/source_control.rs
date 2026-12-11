//! Publicar el trabajo de un worktree: commit, push y pull request.

use gryphus_core::ports::{
    CommitRequest, CommitSummary, NewPullRequest, PortError, PortErrorKind, PullRequest,
    PushOutcome,
};
use gryphus_core::{BranchName, DomainEvent, RelPath, WorktreeId};

use super::{lock, ProjectSession};
use crate::error::AppResult;
use crate::hosting;

/// Commits de la branch que se muestran (y con los que se rellena la pull request).
pub const BRANCH_COMMITS_SHOWN: usize = 20;

/// Estado de publicación de la branch de un worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchStatus {
    /// `None` con HEAD desacoplado.
    pub branch: Option<BranchName>,
    /// `origin/<branch>` si ya está publicada.
    pub upstream: Option<String>,
    /// Commits por subir / por traer respecto al upstream.
    pub ahead: u32,
    pub behind: u32,
    /// Branch con la que se compara y a la que iría la pull request.
    pub base: Option<BranchName>,
    /// Commits de la branch que no están en `base`, los más recientes primero.
    pub commits: Vec<CommitSummary>,
    /// Hay un remoto al que publicar.
    pub has_remote: bool,
    /// Página web para abrir la pull request sin la CLI del servicio.
    pub compare_url: Option<String>,
    /// Título y descripción con los que se crearía la pull request si se dejan vacíos.
    pub suggested_title: String,
    pub suggested_body: String,
}

/// Lo que el usuario escribe al crear una pull request. Vacíos, el título y la
/// descripción se rellenan con los commits de la branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestDraft {
    pub title: String,
    pub body: String,
    /// `None`: la base por defecto (ver [`BranchStatus::base`]).
    pub base: Option<String>,
    pub draft: bool,
}

fn invalid(message: impl Into<String>) -> PortError {
    PortError::new(PortErrorKind::InvalidInput, message)
}

impl ProjectSession {
    /// Commit en la branch del worktree. `paths` (relativas al worktree) limita el
    /// commit a esos archivos; `None` incluye todos los cambios.
    pub fn commit(
        &self,
        worktree: WorktreeId,
        message: &str,
        paths: Option<&[String]>,
    ) -> AppResult<CommitSummary> {
        let path = self.inner.worktree_path(worktree)?;
        let paths = paths
            .map(|ps| {
                ps.iter()
                    .map(|p| RelPath::parse(p))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?;
        let req = CommitRequest {
            message: message.to_owned(),
            paths,
        };
        let made = self.inner.ports.git.commit(&path, &req)?;
        self.inner.publish(DomainEvent::GitChanged { worktree });
        Ok(made)
    }

    /// Sube la branch del worktree (la publica si aún no lo estaba).
    pub fn push(&self, worktree: WorktreeId) -> AppResult<PushOutcome> {
        let path = self.inner.worktree_path(worktree)?;
        let pushed = self.inner.ports.git.push(&path)?;
        self.inner.publish(DomainEvent::GitChanged { worktree });
        Ok(pushed)
    }

    /// Branch del worktree según git (puede haber cambiado desde una terminal).
    fn current_branch(&self, worktree: WorktreeId) -> AppResult<Option<BranchName>> {
        let path = self.inner.worktree_path(worktree)?;
        let infos = self.inner.ports.git.list_worktrees(&self.inner.root)?;
        let from_git = infos.into_iter().find(|w| w.path == path).map(|w| w.branch);
        Ok(match from_git {
            Some(branch) => branch,
            None => lock(&self.inner.project)
                .worktree(worktree)?
                .branch()
                .cloned(),
        })
    }

    /// Estado de publicación de la branch del worktree, comparada con `base` (por
    /// defecto, la branch por defecto del repo).
    pub fn branch_status(
        &self,
        worktree: WorktreeId,
        base: Option<&str>,
    ) -> AppResult<BranchStatus> {
        let git = &self.inner.ports.git;
        let path = self.inner.worktree_path(worktree)?;
        let branch = self.current_branch(worktree)?;
        let branches = git.list_branches(&self.inner.root)?;
        let names: Vec<String> = branches
            .iter()
            .map(|b| b.name.as_str().to_owned())
            .collect();
        let base = match base.map(str::trim).filter(|b| !b.is_empty()) {
            Some(b) => Some(BranchName::parse(b)?),
            None => hosting::pick_base(git.default_branch(&self.inner.root)?, &names),
        };
        let local = branch
            .as_ref()
            .and_then(|name| branches.iter().find(|b| !b.is_remote && &b.name == name));
        let (upstream, ahead, behind) =
            local.map_or((None, 0, 0), |b| (b.upstream.clone(), b.ahead, b.behind));

        let commits = match (&branch, &base) {
            (Some(head), Some(base)) if head != base => {
                // La base puede existir solo en el remoto (`origin/main`).
                let has_local = names.iter().any(|n| n == base.as_str());
                let range_base = if has_local {
                    Some(base.clone())
                } else {
                    BranchName::parse(&format!("origin/{}", base.as_str()))
                        .ok()
                        .filter(|r| names.iter().any(|n| n == r.as_str()))
                };
                match range_base {
                    Some(r) => match git.log_since(&path, &r, BRANCH_COMMITS_SHOWN) {
                        Ok(commits) => commits,
                        Err(e) if e.kind == PortErrorKind::NotFound => Vec::new(),
                        Err(e) => return Err(e.into()),
                    },
                    None => Vec::new(),
                }
            }
            _ => Vec::new(),
        };

        let remote_url = git.remote_url(&path)?;
        let compare_url = match (&remote_url, &branch, &base) {
            (Some(url), Some(head), Some(base)) if head != base => {
                hosting::compare_url(url, base.as_str(), head.as_str())
            }
            _ => None,
        };
        let suggested_title = branch
            .as_ref()
            .map(|head| hosting::default_title(&commits, head))
            .unwrap_or_default();
        let suggested_body = hosting::default_body(&commits);
        Ok(BranchStatus {
            branch,
            upstream,
            ahead,
            behind,
            base,
            commits,
            has_remote: remote_url.is_some(),
            compare_url,
            suggested_title,
            suggested_body,
        })
    }

    /// La pull request más reciente de la branch del worktree, si la hay.
    pub fn pull_request(&self, worktree: WorktreeId) -> AppResult<Option<PullRequest>> {
        let path = self.inner.worktree_path(worktree)?;
        let Some(branch) = self.current_branch(worktree)? else {
            return Ok(None);
        };
        Ok(self.inner.ports.hosting.find_pull_request(&path, &branch)?)
    }

    /// Crea la pull request de la branch del worktree. Antes la publica o sube lo
    /// que falte, para que la pull request tenga todos los commits.
    pub fn create_pull_request(
        &self,
        worktree: WorktreeId,
        draft: PullRequestDraft,
    ) -> AppResult<PullRequest> {
        let path = self.inner.worktree_path(worktree)?;
        let status = self.branch_status(worktree, draft.base.as_deref())?;
        let head = status.branch.clone().ok_or_else(|| {
            invalid("HEAD está desacoplado: no hay una branch para la pull request")
        })?;
        let base = status
            .base
            .clone()
            .ok_or_else(|| invalid("elige la branch base de la pull request"))?;
        if head == base {
            return Err(invalid(format!(
                "la branch {head} es la base: no hay nada que fusionar"
            ))
            .into());
        }
        if status.upstream.is_none() || status.ahead > 0 {
            self.push(worktree)?;
        }
        let title = match draft.title.trim() {
            "" => hosting::default_title(&status.commits, &head),
            t => t.to_owned(),
        };
        let body = match draft.body.trim() {
            "" => hosting::default_body(&status.commits),
            _ => draft.body.trim_end().to_owned(),
        };
        let req = NewPullRequest {
            head,
            base,
            title,
            body,
            draft: draft.draft,
        };
        let pr = self.inner.ports.hosting.create_pull_request(&path, &req)?;
        self.inner.publish(DomainEvent::GitChanged { worktree });
        Ok(pr)
    }
}
