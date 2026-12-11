//! Adaptador `GitPort` sobre la CLI de `git`.
//!
//! - Solo salidas estables para máquinas: `--porcelain`, `-z`, `for-each-ref --format`.
//! - Lecturas con `GIT_OPTIONAL_LOCKS=0` para no competir por `index.lock` con
//!   los agentes que también ejecutan git en el mismo worktree.
//! - Mensajes en inglés (`LC_ALL=C`) para clasificar errores de forma fiable.
//! - En Windows no abre ventanas de consola.
//!
//! Ver docs/architecture/git.md (y ADR-005 sobre CLI frente a gix).
#![forbid(unsafe_code)]

mod cli;
mod parse;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use gryphus_core::ports::{
    Branch, CommitRequest, CommitSummary, Diff, DiffBase, FileDiff, FileStatus, GitPort, Hunk,
    NewWorktree, PortError, PortErrorKind, PortResult, PushOutcome, RepoInfo, WorktreeInfo,
};
use gryphus_core::{BranchName, RelPath};

pub use cli::classify_failure;

/// Tamaño máximo de un archivo sin seguimiento que se incluye como texto en el diff.
pub const UNTRACKED_DIFF_LIMIT: u64 = 1024 * 1024;

/// Implementación de [`GitPort`] que ejecuta el binario `git`.
#[derive(Debug, Clone)]
pub struct CliGit {
    program: OsString,
    env: Vec<(OsString, OsString)>,
}

impl Default for CliGit {
    fn default() -> Self {
        Self::new()
    }
}

impl CliGit {
    /// Usa `git` del `PATH`.
    pub fn new() -> Self {
        Self {
            program: "git".into(),
            env: Vec::new(),
        }
    }

    pub fn with_program(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            env: Vec::new(),
        }
    }

    /// Programa que se ejecuta como `git`.
    pub fn program(&self) -> &std::ffi::OsStr {
        &self.program
    }

    /// Variable de entorno extra para cada invocación (p. ej. aislar la config en pruebas).
    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }
}

/// Mensaje del commit vacío con el que empieza un repositorio creado por Gryphus.
pub const INITIAL_COMMIT_MESSAGE: &str = "Initial commit";

impl CliGit {
    /// Branch actual del worktree; `None` con HEAD desacoplado.
    fn current_branch(&self, worktree: &Path) -> PortResult<Option<BranchName>> {
        Ok(self
            .try_read(worktree, ["symbolic-ref", "--quiet", "--short", "HEAD"])?
            .and_then(|out| BranchName::parse(out.trim()).ok()))
    }

    /// Remoto al que publica `branch`: el de su upstream, `origin` o el único que haya.
    fn remote_for(
        &self,
        worktree: &Path,
        branch: Option<&BranchName>,
    ) -> PortResult<Option<String>> {
        if let Some(b) = branch {
            let key = format!("branch.{}.remote", b.as_str());
            if let Some(remote) = self.try_read(worktree, ["config", "--get", &key])? {
                let remote = remote.trim();
                // `.` es "este mismo repo" (upstream local): no hay remoto que usar.
                if !remote.is_empty() && remote != "." {
                    return Ok(Some(remote.to_owned()));
                }
            }
        }
        let remotes: Vec<String> = self
            .read(worktree, ["remote"])?
            .lines()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_owned)
            .collect();
        Ok(parse::choose_remote(&remotes))
    }
}

impl GitPort for CliGit {
    fn init_repo(&self, dir: &Path) -> PortResult<()> {
        let io = |e: std::io::Error| {
            let kind = match e.kind() {
                std::io::ErrorKind::NotFound => PortErrorKind::NotFound,
                std::io::ErrorKind::PermissionDenied => PortErrorKind::PermissionDenied,
                std::io::ErrorKind::AlreadyExists => PortErrorKind::AlreadyExists,
                _ => PortErrorKind::Io,
            };
            PortError::new(kind, format!("{}: {e}", dir.display()))
        };
        let existed = match std::fs::metadata(dir) {
            Ok(meta) => {
                let empty = meta.is_dir() && std::fs::read_dir(dir).map_err(io)?.next().is_none();
                if !empty {
                    return Err(PortError::new(
                        PortErrorKind::AlreadyExists,
                        format!("{} ya existe y no está vacía", dir.display()),
                    ));
                }
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(dir).map_err(io)?;
                false
            }
            Err(e) => return Err(io(e)),
        };
        // `--no-verify`: los hooks globales (`core.hooksPath`) no tienen nada que
        // revisar en un commit vacío.
        let result = self.write(dir, ["init", "--quiet"]).and_then(|_| {
            self.write(
                dir,
                [
                    "commit",
                    "--quiet",
                    "--allow-empty",
                    "--no-verify",
                    "-m",
                    INITIAL_COMMIT_MESSAGE,
                ],
            )
        });
        if let Err(e) = result {
            // La carpeta estaba vacía o no existía: no hay nada del usuario que perder.
            let _ = if existed {
                std::fs::remove_dir_all(dir.join(".git"))
            } else {
                std::fs::remove_dir_all(dir)
            };
            return Err(e);
        }
        Ok(())
    }

    fn repo_info(&self, root: &Path) -> PortResult<RepoInfo> {
        let top = self.read(root, ["rev-parse", "--show-toplevel"])?;
        // Falla (exit 1) si HEAD está desacoplado: eso es `None`, no un error.
        let head = self
            .try_read(root, ["symbolic-ref", "--quiet", "--short", "HEAD"])?
            .and_then(|out| BranchName::parse(out.trim()).ok());
        Ok(RepoInfo {
            root: PathBuf::from(top.trim()),
            head,
        })
    }

    fn list_branches(&self, root: &Path) -> PortResult<Vec<Branch>> {
        let out = self.read_bytes(
            root,
            [
                "for-each-ref",
                "--format=%(refname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(worktreepath)",
                "refs/heads",
                "refs/remotes",
            ],
        )?;
        Ok(parse::branches(&out))
    }

    fn list_worktrees(&self, root: &Path) -> PortResult<Vec<WorktreeInfo>> {
        let out = self.read_bytes(root, ["worktree", "list", "--porcelain", "-z"])?;
        Ok(parse::worktrees(&out))
    }

    fn prune_worktrees(&self, root: &Path) -> PortResult<()> {
        self.write(root, ["worktree", "prune"])?;
        Ok(())
    }

    fn add_worktree(&self, root: &Path, req: &NewWorktree) -> PortResult<WorktreeInfo> {
        if req
            .base
            .as_deref()
            .is_some_and(|b| b.is_empty() || b.starts_with('-'))
        {
            return Err(PortError::new(
                PortErrorKind::InvalidInput,
                "referencia base inválida",
            ));
        }
        let mut args: Vec<OsString> = vec!["worktree".into(), "add".into()];
        if req.create_branch {
            args.extend([
                "-b".into(),
                req.branch.as_str().into(),
                req.path.clone().into(),
            ]);
            args.extend(req.base.clone().map(OsString::from));
        } else {
            args.extend([req.path.clone().into(), req.branch.as_str().into()]);
        }
        self.write(root, args)?;
        self.list_worktrees(root)?
            .into_iter()
            .find(|w| cli::same_path(&w.path, &req.path))
            .ok_or_else(|| {
                PortError::new(
                    PortErrorKind::Io,
                    "git creó el worktree pero no aparece en la lista",
                )
            })
    }

    fn remove_worktree(&self, root: &Path, worktree: &Path, force: bool) -> PortResult<()> {
        let mut args: Vec<OsString> = vec!["worktree".into(), "remove".into()];
        if force {
            args.push("--force".into());
        }
        args.push(worktree.into());
        self.write(root, args)?;
        Ok(())
    }

    fn status(&self, worktree: &Path) -> PortResult<Vec<FileStatus>> {
        let out = self.read_bytes(
            worktree,
            ["status", "--porcelain=v2", "-z", "--untracked-files=all"],
        )?;
        let mut status = parse::status_v2(&out);
        status.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(status)
    }

    fn diff(&self, worktree: &Path, base: &DiffBase) -> PortResult<Diff> {
        let commit = match base {
            // Repo recién creado (HEAD sin commits): `git diff HEAD` fallaría con
            // "unknown revision"; se compara contra el árbol vacío.
            DiffBase::Head => {
                match self.try_read(worktree, ["rev-parse", "--verify", "--quiet", "HEAD"])? {
                    Some(_) => "HEAD".to_owned(),
                    None => self
                        .read(worktree, ["hash-object", "-t", "tree", "--stdin"])?
                        .trim()
                        .to_owned(),
                }
            }
            DiffBase::MergeBase(branch) => self
                .try_read(worktree, ["merge-base", "HEAD", branch.as_str()])?
                .map(|sha| sha.trim().to_owned())
                .ok_or_else(|| {
                    PortError::new(
                        PortErrorKind::NotFound,
                        format!("sin merge-base con {branch}"),
                    )
                })?,
        };
        let text = self.read(
            worktree,
            [
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "-U3",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                &commit,
                "--",
            ],
        )?;
        let mut files = parse::unified_diff(&text);

        let untracked = self.read_bytes(
            worktree,
            ["ls-files", "--others", "--exclude-standard", "-z"],
        )?;
        for rel in parse::nul_fields(&untracked) {
            if let Ok(path) = RelPath::parse(&rel) {
                files.push(untracked_file_diff(worktree, path));
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Diff { files })
    }

    fn commit(&self, worktree: &Path, req: &CommitRequest) -> PortResult<CommitSummary> {
        if req.message.trim().is_empty() {
            return Err(PortError::new(
                PortErrorKind::InvalidInput,
                "el mensaje del commit está vacío",
            ));
        }
        match &req.paths {
            None => {
                self.write(worktree, ["add", "-A"])?;
                self.write(
                    worktree,
                    ["commit", "--quiet", "-m", req.message.trim_end()],
                )?;
            }
            Some(paths) => {
                if paths.is_empty() {
                    return Err(PortError::new(
                        PortErrorKind::InvalidInput,
                        "no hay archivos seleccionados para el commit",
                    ));
                }
                let list = parse::nul_join(paths.iter().map(RelPath::as_str));
                // `add` primero: `commit -- <rutas>` no acepta archivos sin seguimiento.
                // Con rutas, `commit` solo incluye esas (lo que hubiera en el índice
                // de otras rutas se queda en el índice, sin commitear).
                self.write_paths(
                    worktree,
                    ["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"],
                    &list,
                )?;
                self.write_paths(
                    worktree,
                    [
                        "commit",
                        "--quiet",
                        "-m",
                        req.message.trim_end(),
                        "--pathspec-from-file=-",
                        "--pathspec-file-nul",
                    ],
                    &list,
                )?;
            }
        }
        let out = self.read(worktree, ["log", "-1", "--format=%h%x00%s", "HEAD"])?;
        parse::commit_summaries(&out)
            .into_iter()
            .next()
            .ok_or_else(|| PortError::new(PortErrorKind::Io, "git no muestra el commit creado"))
    }

    fn push(&self, worktree: &Path) -> PortResult<PushOutcome> {
        let branch = self.current_branch(worktree)?.ok_or_else(|| {
            PortError::new(
                PortErrorKind::InvalidInput,
                "HEAD está desacoplado: no hay una branch que publicar",
            )
        })?;
        let has_upstream = self
            .try_read(
                worktree,
                [
                    "rev-parse",
                    "--abbrev-ref",
                    "--symbolic-full-name",
                    "@{upstream}",
                ],
            )?
            .is_some_and(|u| !u.trim().is_empty());
        let remote = self.remote_for(worktree, Some(&branch))?.ok_or_else(|| {
            PortError::new(
                PortErrorKind::NotFound,
                "no hay un remoto al que publicar: añade uno llamado origin (git remote add origin <url>)",
            )
        })?;
        if has_upstream {
            self.write(worktree, ["push", "--quiet"])?;
        } else {
            self.write(
                worktree,
                [
                    "push",
                    "--quiet",
                    "--set-upstream",
                    &remote,
                    branch.as_str(),
                ],
            )?;
        }
        Ok(PushOutcome {
            remote,
            branch,
            set_upstream: !has_upstream,
        })
    }

    fn log_since(
        &self,
        worktree: &Path,
        base: &BranchName,
        limit: usize,
    ) -> PortResult<Vec<CommitSummary>> {
        let range = format!("{}..HEAD", base.as_str());
        let max = format!("--max-count={}", limit.max(1));
        let out = self.read(worktree, ["log", "--format=%h%x00%s", &max, &range, "--"])?;
        let mut commits = parse::commit_summaries(&out);
        commits.truncate(limit);
        Ok(commits)
    }

    fn default_branch(&self, root: &Path) -> PortResult<Option<BranchName>> {
        let out = self.try_read(
            root,
            [
                "symbolic-ref",
                "--quiet",
                "--short",
                "refs/remotes/origin/HEAD",
            ],
        )?;
        Ok(out.and_then(|o| {
            let full = o.trim();
            let name = full.strip_prefix("origin/").unwrap_or(full);
            BranchName::parse(name).ok()
        }))
    }

    fn remote_url(&self, worktree: &Path) -> PortResult<Option<String>> {
        let branch = self.current_branch(worktree)?;
        let Some(remote) = self.remote_for(worktree, branch.as_ref())? else {
            return Ok(None);
        };
        Ok(self
            .try_read(worktree, ["remote", "get-url", &remote])?
            .map(|u| u.trim().to_owned())
            .filter(|u| !u.is_empty()))
    }
}

/// Un archivo sin seguimiento se muestra como añadido por completo.
fn untracked_file_diff(worktree: &Path, path: RelPath) -> FileDiff {
    let full = path.to_path(worktree);
    let text = std::fs::metadata(&full)
        .ok()
        .filter(|m| m.len() <= UNTRACKED_DIFF_LIMIT)
        .and_then(|_| std::fs::read(&full).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|t| !t.contains('\0'));
    match text {
        Some(text) => {
            let lines: Vec<_> = text
                .lines()
                .map(|l| gryphus_core::ports::DiffLine::Added(l.trim_end_matches('\r').to_owned()))
                .collect();
            FileDiff {
                path,
                old_path: None,
                binary: false,
                hunks: vec![Hunk {
                    old_start: 0,
                    old_lines: 0,
                    new_start: 1,
                    new_lines: lines.len() as u32,
                    lines,
                }],
                omitted: None,
            }
        }
        None => FileDiff {
            path,
            old_path: None,
            binary: true,
            hunks: Vec::new(),
            omitted: None,
        },
    }
}
