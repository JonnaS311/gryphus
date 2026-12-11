//! Adaptador [`HostingPort`] sobre la CLI oficial de GitHub, `gh`.
//!
//! `gh` ya resuelve el repo a partir de los remotos del worktree y guarda la sesión
//! del usuario (`gh auth login`): Gryphus no maneja tokens. Sin `gh`, o con un repo
//! que no es de GitHub, las operaciones fallan con `Unavailable` y la UI ofrece
//! abrir la página de la pull request en el navegador.
#![forbid(unsafe_code)]

mod parse;

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use gryphus_core::ports::{
    HostingPort, NewPullRequest, PortError, PortErrorKind, PortResult, PullRequest,
    PullRequestState,
};
use gryphus_core::BranchName;

pub use parse::classify_failure;

/// Campos que se piden a `gh pr list --json`.
const PR_FIELDS: &str = "number,url,title,state,isDraft,baseRefName";

#[derive(Debug, Clone)]
pub struct GhCli {
    program: OsString,
}

impl Default for GhCli {
    fn default() -> Self {
        Self::new("gh")
    }
}

impl GhCli {
    /// `program`: `gh` (se busca en el `PATH`) o una ruta.
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
        }
    }

    fn run(&self, cwd: &Path, args: &[&str]) -> PortResult<String> {
        if !cwd.is_dir() {
            return Err(PortError::new(
                PortErrorKind::NotFound,
                format!("no existe el directorio {}", cwd.display()),
            ));
        }
        let mut cmd = Command::new(&self.program);
        cmd.args(args)
            .current_dir(cwd)
            // Nunca pregunta ni pagina: no hay terminal a la que hablarle.
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_PAGER", "cat")
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .stdin(Stdio::null());
        // `gh` es un programa de consola y Gryphus no tiene consola: sin esta
        // bandera Windows abre una ventana por cada llamada (se ve parpadear).
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => PortError::new(
                PortErrorKind::Unavailable,
                "no se encontró la CLI de GitHub (gh): instálala desde https://cli.github.com \
                     e inicia sesión con `gh auth login`",
            ),
            _ => PortError::new(PortErrorKind::Io, e.to_string()),
        })?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        if out.status.success() {
            return Ok(stdout);
        }
        let mut message = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        if message.is_empty() {
            message = stdout.trim().to_owned();
        }
        Err(PortError::new(classify_failure(&message), message))
    }
}

impl HostingPort for GhCli {
    fn find_pull_request(
        &self,
        worktree: &Path,
        head: &BranchName,
    ) -> PortResult<Option<PullRequest>> {
        let out = self.run(
            worktree,
            &[
                "pr",
                "list",
                "--head",
                head.as_str(),
                "--state",
                "all",
                "--limit",
                "1",
                "--json",
                PR_FIELDS,
            ],
        )?;
        let mut prs = parse::pull_requests(&out)?;
        Ok((!prs.is_empty()).then(|| prs.remove(0)))
    }

    fn create_pull_request(
        &self,
        worktree: &Path,
        req: &NewPullRequest,
    ) -> PortResult<PullRequest> {
        if req.title.trim().is_empty() {
            return Err(PortError::new(
                PortErrorKind::InvalidInput,
                "la pull request necesita un título",
            ));
        }
        let mut args = vec![
            "pr",
            "create",
            "--head",
            req.head.as_str(),
            "--base",
            req.base.as_str(),
            "--title",
            req.title.as_str(),
            "--body",
            req.body.as_str(),
        ];
        if req.draft {
            args.push("--draft");
        }
        let out = self.run(worktree, &args)?;
        let url = parse::created_url(&out).ok_or_else(|| {
            PortError::new(
                PortErrorKind::Io,
                format!("gh no devolvió la URL de la pull request: {}", out.trim()),
            )
        })?;
        let number = parse::number_from_url(&url).unwrap_or_default();
        Ok(PullRequest {
            number,
            url,
            title: req.title.clone(),
            state: if req.draft {
                PullRequestState::Draft
            } else {
                PullRequestState::Open
            },
            base: req.base.as_str().to_owned(),
        })
    }
}
