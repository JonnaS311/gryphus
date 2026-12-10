//! [`FakeHosting`]: pull requests en memoria.

use std::path::Path;
use std::sync::Mutex;

use gryphus_core::ports::{
    HostingPort, NewPullRequest, PortError, PortErrorKind, PortResult, PullRequest,
    PullRequestState,
};
use gryphus_core::BranchName;

use super::{err, lock, FailSwitch};

/// Servicio de hosting en memoria. Guarda las pull requests creadas (con su head)
/// y deja cambiar su estado, como si se fusionaran en la web.
#[derive(Default)]
pub struct FakeHosting {
    prs: Mutex<Vec<(BranchName, NewPullRequest, PullRequest)>>,
    fail: FailSwitch,
}

impl FakeHosting {
    pub fn new() -> Self {
        Self::default()
    }

    /// La próxima llamada falla con `error`.
    pub fn fail_next(&self, error: PortError) {
        self.fail.set(error);
    }

    /// Lo que se pidió al crear cada pull request, en orden.
    pub fn created(&self) -> Vec<NewPullRequest> {
        lock(&self.prs)
            .iter()
            .map(|(_, req, _)| req.clone())
            .collect()
    }

    /// Cambia el estado de la pull request de `head` (p. ej. se fusionó).
    pub fn set_state(&self, head: &str, state: PullRequestState) {
        for (h, _, pr) in lock(&self.prs).iter_mut() {
            if h.as_str() == head {
                pr.state = state;
            }
        }
    }
}

impl HostingPort for FakeHosting {
    fn find_pull_request(
        &self,
        _worktree: &Path,
        head: &BranchName,
    ) -> PortResult<Option<PullRequest>> {
        self.fail.check()?;
        Ok(lock(&self.prs)
            .iter()
            .rev()
            .find(|(h, _, _)| h == head)
            .map(|(_, _, pr)| pr.clone()))
    }

    fn create_pull_request(
        &self,
        _worktree: &Path,
        req: &NewPullRequest,
    ) -> PortResult<PullRequest> {
        self.fail.check()?;
        let mut prs = lock(&self.prs);
        let open = prs.iter().any(|(h, _, pr)| {
            h == &req.head && matches!(pr.state, PullRequestState::Open | PullRequestState::Draft)
        });
        if open {
            return err(
                PortErrorKind::AlreadyExists,
                format!("a pull request for branch \"{}\" already exists", req.head),
            );
        }
        let number = prs.len() as u64 + 1;
        let pr = PullRequest {
            number,
            url: format!("https://example.invalid/pull/{number}"),
            title: req.title.clone(),
            state: if req.draft {
                PullRequestState::Draft
            } else {
                PullRequestState::Open
            },
            base: req.base.as_str().to_owned(),
        };
        prs.push((req.head.clone(), req.clone(), pr.clone()));
        Ok(pr)
    }
}
