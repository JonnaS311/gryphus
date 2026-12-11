//! Puerto git. Implementación real en `gryphus-git` (docs/architecture/git.md).

use std::path::{Path, PathBuf};

use crate::names::BranchName;
use crate::path::RelPath;

use super::PortResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    /// Raíz canónica del worktree principal.
    pub root: PathBuf,
    /// Branch actual del worktree principal; `None` si HEAD está desacoplado.
    pub head: Option<BranchName>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: BranchName,
    pub is_remote: bool,
    /// Rama remota a la que sigue, p. ej. `origin/main`.
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Es la branch actual de algún worktree.
    pub checked_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub path: PathBuf,
    pub branch: Option<BranchName>,
    /// Oid del commit en HEAD (hex).
    pub head: Option<String>,
    pub is_main: bool,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWorktree {
    pub path: PathBuf,
    pub branch: BranchName,
    /// Crear `branch` nueva desde `base` (si es `false`, `branch` debe existir).
    pub create_branch: bool,
    /// Referencia de partida (branch, tag u oid). `None` = HEAD actual.
    pub base: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileState {
    Added,
    Modified,
    Deleted,
    Renamed { from: RelPath },
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    pub path: RelPath,
    pub state: FileState,
    /// El cambio está en el índice (staged).
    pub staged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffBase {
    /// Cambios sin commit del worktree.
    Head,
    /// Todo lo hecho en el worktree desde el merge-base con esta branch.
    MergeBase(BranchName),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Diff {
    pub files: Vec<FileDiff>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: RelPath,
    pub old_path: Option<RelPath>,
    pub binary: bool,
    pub hunks: Vec<Hunk>,
    /// `Some` si su diff se dejó fuera por tamaño ([`Diff::limit`]): `hunks`
    /// queda vacío y aquí quedan las cifras del diff completo.
    pub omitted: Option<LineCounts>,
}

/// Líneas añadidas y eliminadas de un archivo del diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineCounts {
    pub added: u32,
    pub removed: u32,
}

/// Cuánto diff se entrega a la UI. Pintar un diff enorme (p. ej. contra una
/// branch base muy atrasada: miles de archivos, millones de líneas) dejaba la
/// vista web sin memoria y congelada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffLimits {
    /// Un archivo con más líneas de diff que estas se omite entero.
    pub max_file_lines: usize,
    /// Líneas en total; los archivos que ya no caben se omiten.
    pub max_total_lines: usize,
}

impl FileDiff {
    /// Líneas de diff (contexto incluido): lo que cuesta mostrarlo.
    pub fn line_count(&self) -> usize {
        self.hunks.iter().map(|h| h.lines.len()).sum()
    }

    /// Líneas añadidas y eliminadas, también si su diff se omitió.
    pub fn counts(&self) -> LineCounts {
        if let Some(counts) = self.omitted {
            return counts;
        }
        let mut counts = LineCounts::default();
        for line in self.hunks.iter().flat_map(|h| &h.lines) {
            match line {
                DiffLine::Added(_) => counts.added += 1,
                DiffLine::Removed(_) => counts.removed += 1,
                DiffLine::Context(_) => {}
            }
        }
        counts
    }
}

impl Diff {
    /// Deja el diff dentro de `limits`: los archivos que se pasan conservan su
    /// ruta y sus cifras, pero no sus líneas. Se recorre en orden y un archivo
    /// que no cabe no impide que quepan los siguientes, más pequeños.
    pub fn limit(mut self, limits: DiffLimits) -> Self {
        let mut used = 0usize;
        for file in &mut self.files {
            let lines = file.line_count();
            if lines == 0 {
                continue;
            }
            if lines > limits.max_file_lines || used + lines > limits.max_total_lines {
                file.omitted = Some(file.counts());
                file.hunks = Vec::new();
            } else {
                used += lines;
            }
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    Context(String),
    Added(String),
    Removed(String),
}

/// Qué entra en un commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitRequest {
    /// Mensaje completo (asunto y, tras una línea en blanco, el cuerpo). No vacío.
    pub message: String,
    /// `None`: todos los cambios del worktree, como `git add -A`. `Some`: solo esas
    /// rutas (añadidas, modificadas o borradas); el resto queda como estaba.
    pub paths: Option<Vec<RelPath>>,
}

/// Un commit, para mostrarlo en una lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitSummary {
    /// Oid abreviado.
    pub oid: String,
    /// Primera línea del mensaje.
    pub subject: String,
}

/// Rama publicada por [`GitPort::push`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushOutcome {
    /// Remoto al que se subió (p. ej. `origin`).
    pub remote: String,
    pub branch: BranchName,
    /// Se fijó el upstream en este push (la rama no estaba publicada).
    pub set_upstream: bool,
}

pub trait GitPort: Send + Sync {
    /// Crea un repositorio en `dir` (y la carpeta, si falta; su padre debe existir)
    /// con un commit inicial vacío, para poder crear worktrees desde el principio.
    /// `AlreadyExists` si `dir` existe y no está vacío. Si un paso falla (p. ej.
    /// git no tiene identidad para el commit) no deja nada a medias.
    fn init_repo(&self, dir: &Path) -> PortResult<()>;
    fn repo_info(&self, root: &Path) -> PortResult<RepoInfo>;
    /// Locales y remotas, con ahead/behind respecto a su upstream.
    fn list_branches(&self, root: &Path) -> PortResult<Vec<Branch>>;
    /// Incluye el worktree principal. Omite los registrados cuyo directorio ya no
    /// existe (borrados a mano): git los marca como `prunable`.
    fn list_worktrees(&self, root: &Path) -> PortResult<Vec<WorktreeInfo>>;
    /// `git worktree prune`: olvida los registros de worktrees cuyo directorio ya
    /// no existe, liberando sus branches para usarlas en otro worktree.
    fn prune_worktrees(&self, root: &Path) -> PortResult<()>;
    fn add_worktree(&self, root: &Path, req: &NewWorktree) -> PortResult<WorktreeInfo>;
    /// `force` permite borrar con cambios sin commit. Nunca borra la branch.
    fn remove_worktree(&self, root: &Path, worktree: &Path, force: bool) -> PortResult<()>;
    fn status(&self, worktree: &Path) -> PortResult<Vec<FileStatus>>;
    fn diff(&self, worktree: &Path, base: &DiffBase) -> PortResult<Diff>;

    /// Hace commit de los cambios pedidos en la branch del worktree. Respeta los
    /// hooks del repo. `InvalidInput` si el mensaje está vacío; `Conflict` si no hay
    /// nada que commitear entre lo pedido.
    fn commit(&self, worktree: &Path, req: &CommitRequest) -> PortResult<CommitSummary>;
    /// Sube la branch del worktree. Si aún no tiene upstream la publica en su remoto
    /// (`origin` o el único que haya) y lo fija. `NotFound` sin remoto,
    /// `InvalidInput` con HEAD desacoplado, `Conflict` si el remoto la rechaza
    /// (tiene commits que aquí no están).
    fn push(&self, worktree: &Path) -> PortResult<PushOutcome>;
    /// Commits de HEAD que no están en `base` (los más recientes primero), como
    /// mucho `limit`.
    fn log_since(
        &self,
        worktree: &Path,
        base: &BranchName,
        limit: usize,
    ) -> PortResult<Vec<CommitSummary>>;
    /// Branch por defecto del remoto (`origin/HEAD`), sin el nombre del remoto.
    /// `None` si no se conoce (sin remoto, o el clon no la registró).
    fn default_branch(&self, root: &Path) -> PortResult<Option<BranchName>>;
    /// URL del remoto al que publica la branch del worktree (el de su upstream,
    /// `origin` o el único que haya). `None` sin remotos.
    fn remote_url(&self, worktree: &Path) -> PortResult<Option<String>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: DiffLimits = DiffLimits {
        max_file_lines: 10,
        max_total_lines: 20,
    };

    /// Archivo con `added` líneas añadidas y `removed` eliminadas en un hunk.
    fn file(path: &str, added: usize, removed: usize) -> FileDiff {
        let lines = (0..added)
            .map(|i| DiffLine::Added(format!("+{i}")))
            .chain((0..removed).map(|i| DiffLine::Removed(format!("-{i}"))))
            .collect();
        FileDiff {
            path: RelPath::parse(path).unwrap(),
            old_path: None,
            binary: false,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: removed as u32,
                new_start: 1,
                new_lines: added as u32,
                lines,
            }],
            omitted: None,
        }
    }

    fn shown(diff: &Diff) -> Vec<&str> {
        diff.files
            .iter()
            .filter(|f| f.omitted.is_none())
            .map(|f| f.path.as_str())
            .collect()
    }

    #[test]
    fn a_small_diff_is_left_untouched() {
        let diff = Diff {
            files: vec![file("a", 3, 1), file("b", 5, 5)],
        };
        assert_eq!(diff.clone().limit(LIMITS), diff);
    }

    #[test]
    fn a_file_over_the_per_file_limit_keeps_its_counts_but_not_its_lines() {
        let diff = Diff {
            files: vec![file("big", 8, 3), file("small", 2, 0)],
        }
        .limit(LIMITS);
        let big = &diff.files[0];
        assert!(big.hunks.is_empty());
        assert_eq!(
            big.omitted,
            Some(LineCounts {
                added: 8,
                removed: 3
            })
        );
        assert_eq!(big.counts(), big.omitted.unwrap());
        assert_eq!(shown(&diff), ["small"]);
    }

    #[test]
    fn once_the_total_is_spent_bigger_files_are_omitted_and_smaller_ones_still_fit() {
        let diff = Diff {
            files: vec![
                file("a", 9, 0),
                file("b", 9, 0),
                file("c", 9, 0), // 27 > 20: fuera
                file("d", 2, 0), // 20: cabe
                file("e", 1, 0), // 21: fuera
            ],
        }
        .limit(LIMITS);
        assert_eq!(shown(&diff), ["a", "b", "d"]);
        let kept: usize = diff.files.iter().map(FileDiff::line_count).sum();
        assert!(kept <= LIMITS.max_total_lines);
        // Todos los archivos siguen en la lista, con sus cifras.
        assert_eq!(diff.files.len(), 5);
        assert!(diff.files.iter().all(|f| f.counts().added > 0));
    }

    #[test]
    fn binary_files_are_not_counted() {
        let mut bin = file("img.png", 0, 0);
        bin.binary = true;
        bin.hunks.clear();
        let diff = Diff {
            files: vec![bin, file("a", 10, 0), file("b", 10, 0)],
        }
        .limit(LIMITS);
        assert_eq!(shown(&diff), ["img.png", "a", "b"]);
        assert!(diff.files[0].binary);
    }

    #[test]
    fn a_huge_diff_ends_up_bounded() {
        // Lo que congelaba la vista: miles de archivos contra una base muy atrasada.
        let limits = DiffLimits {
            max_file_lines: 2_000,
            max_total_lines: 10_000,
        };
        let files = (0..2_000)
            .map(|i| file(&format!("dir/f{i}.py"), 400 + i % 7, 50))
            .collect();
        let diff = Diff { files }.limit(limits);
        let kept: usize = diff.files.iter().map(FileDiff::line_count).sum();
        assert!(kept <= limits.max_total_lines, "{kept} líneas");
        assert_eq!(diff.files.len(), 2_000);
    }
}
