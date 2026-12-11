//! Contrato de `GitPort`.
//!
//! Precondición del harness: repo con branch `main` y un commit que contiene
//! `README.md` = `"hola\n"`, sin cambios pendientes.
//!
//! Semántica acordada:
//! - `status` y `diff` comparan con el directorio de trabajo.
//! - `diff` incluye los archivos sin seguimiento como añadidos (la vista de diff
//!   debe mostrar archivos nuevos creados por un agente).
//! - Las líneas de `DiffLine` no incluyen el salto de línea final.

use std::path::{Path, PathBuf};

use gryphus_core::ports::{
    CommitRequest, DiffBase, DiffLine, FileState, GitPort, NewWorktree, PortErrorKind,
};
use gryphus_core::{BranchName, RelPath};

use super::{assert_kind, same_path};

pub trait GitHarness {
    fn port(&self) -> &dyn GitPort;
    /// Raíz del worktree principal.
    fn root(&self) -> PathBuf;
    /// Ruta aún inexistente donde crear un worktree.
    fn new_worktree_path(&self, name: &str) -> PathBuf;
    fn write_file(&self, worktree: &Path, rel: &str, content: &str);
    fn delete_file(&self, worktree: &Path, rel: &str);
    /// `git add -A && git commit`.
    fn commit_all(&self, worktree: &Path, message: &str);
    /// Crea una branch en el HEAD de `main` sin hacer checkout.
    fn create_branch(&self, name: &str);
    /// Borra el directorio de un worktree a mano, sin pasar por git.
    fn delete_worktree_dir(&self, worktree: &Path);
    /// Añade un remoto `origin` vacío y devuelve su URL.
    fn add_remote(&self) -> String;
    /// Publica `main` en `origin` y registra `origin/HEAD` → `main` (como un clon).
    fn set_remote_head(&self);
    /// Otra persona publica un commit nuevo en `origin/<branch>`.
    fn push_from_elsewhere(&self, branch: &str);
}

fn branch(name: &str) -> BranchName {
    BranchName::parse(name).unwrap()
}

fn request(path: PathBuf, name: &str, create_branch: bool, base: Option<&str>) -> NewWorktree {
    NewWorktree {
        path,
        branch: branch(name),
        create_branch,
        base: base.map(str::to_owned),
    }
}

/// Crea `feat/<name>` en un worktree nuevo y devuelve su ruta.
fn add_feature_worktree<H: GitHarness>(h: &H, name: &str) -> PathBuf {
    let path = h.new_worktree_path(name);
    let branch_name = format!("feat/{name}");
    h.port()
        .add_worktree(&h.root(), &request(path.clone(), &branch_name, true, None))
        .unwrap();
    path
}

fn diff_lines<H: GitHarness>(h: &H, worktree: &Path, file: &str) -> Vec<DiffLine> {
    let diff = h.port().diff(worktree, &DiffBase::Head).unwrap();
    let file = diff
        .files
        .iter()
        .find(|f| f.path.as_str() == file)
        .unwrap_or_else(|| panic!("{file} no aparece en el diff: {diff:?}"));
    file.hunks.iter().flat_map(|h| h.lines.clone()).collect()
}

pub fn repo_info_reports_main_branch<H: GitHarness>(h: &H) {
    let info = h.port().repo_info(&h.root()).unwrap();
    assert_eq!(info.head, Some(branch("main")));
    assert!(same_path(&info.root, &h.root()));
}

pub fn lists_only_the_main_worktree_initially<H: GitHarness>(h: &H) {
    let worktrees = h.port().list_worktrees(&h.root()).unwrap();
    assert_eq!(worktrees.len(), 1, "{worktrees:?}");
    let main = &worktrees[0];
    assert!(main.is_main);
    assert_eq!(main.branch, Some(branch("main")));
    assert!(main.head.is_some());
    assert!(same_path(&main.path, &h.root()));
}

pub fn adds_worktree_on_new_branch<H: GitHarness>(h: &H) {
    let path = h.new_worktree_path("login");
    let info = h
        .port()
        .add_worktree(&h.root(), &request(path.clone(), "feat/login", true, None))
        .unwrap();
    assert!(same_path(&info.path, &path));
    assert_eq!(info.branch, Some(branch("feat/login")));
    assert!(!info.is_main);

    let worktrees = h.port().list_worktrees(&h.root()).unwrap();
    assert_eq!(worktrees.len(), 2);
    assert!(worktrees[0].is_main, "el principal va primero");
    assert!(worktrees.iter().any(|w| same_path(&w.path, &path)));

    let branches = h.port().list_branches(&h.root()).unwrap();
    let created = branches
        .iter()
        .find(|b| b.name == branch("feat/login"))
        .expect("branch creada");
    assert!(created.checked_out);
}

pub fn new_worktree_is_clean<H: GitHarness>(h: &H) {
    let path = add_feature_worktree(h, "limpio");
    assert_eq!(h.port().status(&path).unwrap(), []);
}

pub fn adds_worktree_for_existing_branch<H: GitHarness>(h: &H) {
    h.create_branch("dev");
    let path = h.new_worktree_path("dev");
    let info = h
        .port()
        .add_worktree(&h.root(), &request(path, "dev", false, None))
        .unwrap();
    assert_eq!(info.branch, Some(branch("dev")));
}

pub fn rejects_creating_an_existing_branch<H: GitHarness>(h: &H) {
    let path = h.new_worktree_path("x");
    assert_kind(
        h.port()
            .add_worktree(&h.root(), &request(path, "main", true, None)),
        PortErrorKind::AlreadyExists,
    );
}

pub fn rejects_branch_checked_out_elsewhere<H: GitHarness>(h: &H) {
    let path = h.new_worktree_path("x");
    assert_kind(
        h.port()
            .add_worktree(&h.root(), &request(path, "main", false, None)),
        PortErrorKind::Conflict,
    );
}

pub fn rejects_unknown_base<H: GitHarness>(h: &H) {
    let path = h.new_worktree_path("x");
    assert_kind(
        h.port()
            .add_worktree(&h.root(), &request(path, "feat/x", true, Some("no-existe"))),
        PortErrorKind::NotFound,
    );
}

pub fn status_reports_untracked_modified_and_deleted<H: GitHarness>(h: &H) {
    let root = h.root();
    h.write_file(&root, "old.txt", "x\n");
    h.commit_all(&root, "old");
    h.delete_file(&root, "old.txt");
    h.write_file(&root, "README.md", "cambiado\n");
    h.write_file(&root, "new.txt", "n\n");

    let mut status = h.port().status(&root).unwrap();
    status.sort_by(|a, b| a.path.cmp(&b.path));
    let summary: Vec<_> = status
        .iter()
        .map(|s| (s.path.as_str(), s.state.clone(), s.staged))
        .collect();
    assert_eq!(
        summary,
        [
            ("README.md", FileState::Modified, false),
            ("new.txt", FileState::Untracked, false),
            ("old.txt", FileState::Deleted, false),
        ]
    );
}

pub fn status_is_clean_after_commit<H: GitHarness>(h: &H) {
    let root = h.root();
    h.write_file(&root, "a.txt", "a\n");
    h.commit_all(&root, "a");
    assert_eq!(h.port().status(&root).unwrap(), []);
}

pub fn diff_against_head_shows_line_changes<H: GitHarness>(h: &H) {
    let root = h.root();
    h.write_file(&root, "README.md", "hola\nmundo\n");
    let lines = diff_lines(h, &root, "README.md");
    assert!(
        lines.contains(&DiffLine::Added("mundo".into())),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| matches!(l, DiffLine::Removed(_))),
        "{lines:?}"
    );
    assert!(
        !lines.contains(&DiffLine::Added("hola".into())),
        "hola no cambió"
    );
}

pub fn diff_includes_untracked_files_as_added<H: GitHarness>(h: &H) {
    let root = h.root();
    h.write_file(&root, "nuevo.txt", "contenido\n");
    let lines = diff_lines(h, &root, "nuevo.txt");
    assert_eq!(lines, [DiffLine::Added("contenido".into())]);
}

pub fn diff_against_merge_base_only_includes_feature_work<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "x");
    h.write_file(&wt, "a.txt", "a\n");
    h.commit_all(&wt, "trabajo de la feature");
    let root = h.root();
    h.write_file(&root, "b.txt", "b\n");
    h.commit_all(&root, "trabajo en main");

    let diff = h
        .port()
        .diff(&wt, &DiffBase::MergeBase(branch("main")))
        .unwrap();
    let paths: Vec<_> = diff.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["a.txt"]);
}

pub fn removes_clean_worktree_but_keeps_branch<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "x");
    h.port().remove_worktree(&h.root(), &wt, false).unwrap();
    assert_eq!(h.port().list_worktrees(&h.root()).unwrap().len(), 1);
    let branches = h.port().list_branches(&h.root()).unwrap();
    let kept = branches
        .iter()
        .find(|b| b.name == branch("feat/x"))
        .expect("la branch se conserva");
    assert!(!kept.checked_out);
}

pub fn refuses_to_remove_dirty_worktree_without_force<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "x");
    h.write_file(&wt, "sucio.txt", "x\n");
    assert_kind(
        h.port().remove_worktree(&h.root(), &wt, false),
        PortErrorKind::Conflict,
    );
    h.port().remove_worktree(&h.root(), &wt, true).unwrap();
    assert_eq!(h.port().list_worktrees(&h.root()).unwrap().len(), 1);
}

pub fn manually_deleted_worktree_is_not_listed<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "x");
    h.delete_worktree_dir(&wt);
    let worktrees = h.port().list_worktrees(&h.root()).unwrap();
    assert_eq!(worktrees.len(), 1, "{worktrees:?}");
    assert!(worktrees[0].is_main);
}

pub fn prune_frees_the_branch_of_a_manually_deleted_worktree<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "x");
    h.delete_worktree_dir(&wt);
    h.port().prune_worktrees(&h.root()).unwrap();
    let branches = h.port().list_branches(&h.root()).unwrap();
    let kept = branches
        .iter()
        .find(|b| b.name == branch("feat/x"))
        .expect("la branch se conserva");
    assert!(!kept.checked_out);
    // La branch se puede volver a usar, incluso en la misma ruta.
    let info = h
        .port()
        .add_worktree(&h.root(), &request(wt.clone(), "feat/x", false, None))
        .unwrap();
    assert!(same_path(&info.path, &wt));
}

pub fn unknown_worktree_is_not_found<H: GitHarness>(h: &H) {
    assert_kind(
        h.port().status(&h.new_worktree_path("nada")),
        PortErrorKind::NotFound,
    );
}

fn message(text: &str) -> CommitRequest {
    CommitRequest {
        message: text.to_owned(),
        paths: None,
    }
}

fn status_paths<H: GitHarness>(h: &H, worktree: &Path) -> Vec<String> {
    h.port()
        .status(worktree)
        .unwrap()
        .into_iter()
        .map(|s| s.path.as_str().to_owned())
        .collect()
}

/// Commit de todo: nuevos, modificados y borrados, como `git add -A`.
pub fn commit_includes_new_modified_and_deleted_files<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "todo");
    h.write_file(&wt, "viejo.txt", "v\n");
    h.commit_all(&wt, "viejo");
    h.write_file(&wt, "README.md", "cambiado\n");
    h.write_file(&wt, "nuevo.txt", "n\n");
    h.delete_file(&wt, "viejo.txt");

    let made = h
        .port()
        .commit(&wt, &message("feat: todo junto\n\ncuerpo"))
        .unwrap();
    assert_eq!(made.subject, "feat: todo junto");
    assert!(!made.oid.is_empty());
    assert_eq!(h.port().status(&wt).unwrap(), []);
    let log = h.port().log_since(&wt, &branch("main"), 10).unwrap();
    assert_eq!(log.first(), Some(&made), "el último commit va primero");
}

/// Con rutas, solo esas entran en el commit; el resto sigue pendiente.
pub fn commit_of_selected_paths_leaves_the_rest_pending<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "parcial");
    h.write_file(&wt, "borrar.txt", "b\n");
    h.commit_all(&wt, "base");
    h.write_file(&wt, "README.md", "cambiado\n");
    h.write_file(&wt, "con espacio [1].txt", "n\n");
    h.write_file(&wt, "otro.txt", "o\n");
    h.delete_file(&wt, "borrar.txt");

    let paths = ["con espacio [1].txt", "borrar.txt"]
        .iter()
        .map(|p| RelPath::parse(p).unwrap())
        .collect();
    h.port()
        .commit(
            &wt,
            &CommitRequest {
                message: "solo dos".into(),
                paths: Some(paths),
            },
        )
        .unwrap();
    assert_eq!(status_paths(h, &wt), ["README.md", "otro.txt"]);
}

pub fn commit_needs_a_message_and_something_to_commit<H: GitHarness>(h: &H) {
    let root = h.root();
    h.write_file(&root, "a.txt", "a\n");
    assert_kind(
        h.port().commit(&root, &message("   ")),
        PortErrorKind::InvalidInput,
    );
    assert_kind(
        h.port().commit(
            &root,
            &CommitRequest {
                message: "nada".into(),
                paths: Some(Vec::new()),
            },
        ),
        PortErrorKind::InvalidInput,
    );
    h.port().commit(&root, &message("a")).unwrap();
    assert_kind(
        h.port().commit(&root, &message("otra vez")),
        PortErrorKind::Conflict,
    );
}

pub fn log_since_lists_branch_commits_newest_first<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "log");
    assert_eq!(h.port().log_since(&wt, &branch("main"), 10).unwrap(), []);
    for (i, subject) in ["uno", "dos", "tres"].iter().enumerate() {
        h.write_file(&wt, &format!("{i}.txt"), "x\n");
        h.port().commit(&wt, &message(subject)).unwrap();
    }
    let subjects: Vec<String> = h
        .port()
        .log_since(&wt, &branch("main"), 10)
        .unwrap()
        .into_iter()
        .map(|c| c.subject)
        .collect();
    assert_eq!(subjects, ["tres", "dos", "uno"]);
    assert_eq!(
        h.port().log_since(&wt, &branch("main"), 2).unwrap().len(),
        2
    );
    assert_kind(
        h.port().log_since(&wt, &branch("no-existe"), 10),
        PortErrorKind::NotFound,
    );
}

pub fn push_without_remote_is_not_found<H: GitHarness>(h: &H) {
    let wt = add_feature_worktree(h, "sin-remoto");
    assert_eq!(h.port().remote_url(&wt).unwrap(), None);
    assert_kind(h.port().push(&wt), PortErrorKind::NotFound);
}

/// El primer push publica la branch y fija su upstream; los siguientes la actualizan.
pub fn push_publishes_and_tracks_the_branch<H: GitHarness>(h: &H) {
    let url = h.add_remote();
    let wt = add_feature_worktree(h, "publicar");
    assert_eq!(
        h.port().remote_url(&wt).unwrap().as_deref(),
        Some(url.as_str())
    );
    h.write_file(&wt, "a.txt", "a\n");
    h.port().commit(&wt, &message("a")).unwrap();

    let first = h.port().push(&wt).unwrap();
    assert_eq!(first.remote, "origin");
    assert_eq!(first.branch, branch("feat/publicar"));
    assert!(first.set_upstream);
    let tracked = |h: &H| {
        h.port()
            .list_branches(&h.root())
            .unwrap()
            .into_iter()
            .find(|b| !b.is_remote && b.name == branch("feat/publicar"))
            .expect("branch local")
    };
    let local = tracked(h);
    assert_eq!(local.upstream.as_deref(), Some("origin/feat/publicar"));
    assert_eq!((local.ahead, local.behind), (0, 0));
    assert!(h
        .port()
        .list_branches(&h.root())
        .unwrap()
        .iter()
        .any(|b| b.is_remote && b.name == branch("origin/feat/publicar")));

    h.write_file(&wt, "b.txt", "b\n");
    h.port().commit(&wt, &message("b")).unwrap();
    assert_eq!(tracked(h).ahead, 1);
    let second = h.port().push(&wt).unwrap();
    assert!(!second.set_upstream);
    assert_eq!(tracked(h).ahead, 0);
}

pub fn push_is_rejected_when_the_remote_moved<H: GitHarness>(h: &H) {
    h.add_remote();
    let wt = add_feature_worktree(h, "rechazo");
    h.write_file(&wt, "a.txt", "a\n");
    h.port().commit(&wt, &message("a")).unwrap();
    h.port().push(&wt).unwrap();
    h.push_from_elsewhere("feat/rechazo");
    h.write_file(&wt, "b.txt", "b\n");
    h.port().commit(&wt, &message("b")).unwrap();
    assert_kind(h.port().push(&wt), PortErrorKind::Conflict);
}

pub fn default_branch_comes_from_the_remote_head<H: GitHarness>(h: &H) {
    assert_eq!(h.port().default_branch(&h.root()).unwrap(), None);
    h.add_remote();
    assert_eq!(h.port().default_branch(&h.root()).unwrap(), None);
    h.set_remote_head();
    assert_eq!(
        h.port().default_branch(&h.root()).unwrap(),
        Some(branch("main"))
    );
}
