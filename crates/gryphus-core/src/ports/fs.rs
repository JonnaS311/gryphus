//! Puerto de sistema de archivos. Implementación real en `gryphus-fs`.
//! Todas las rutas son [`RelPath`] relativas a la raíz de un worktree.

use std::path::Path;
use std::sync::Arc;

use crate::path::RelPath;

use super::{PortResult, Subscription};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub kind: EntryKind,
    /// Ignorado por `.gitignore` (la UI lo muestra atenuado).
    pub ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileContent {
    Text(String),
    Binary { size: u64 },
    TooLarge { size: u64, limit: u64 },
}

/// Recibe lotes de rutas cambiadas (ya con debounce).
pub trait FsChangeSink: Send + Sync {
    fn changed(&self, paths: Vec<RelPath>);

    /// Cambios solo en rutas ignoradas por `.gitignore` (p. ej. `target/` durante
    /// una compilación): cambian archivos pero no el estado git. Un adaptador puede
    /// separarlas así; por defecto se tratan como cualquier otro cambio.
    fn changed_ignored(&self, paths: Vec<RelPath>) {
        self.changed(paths);
    }
}

pub trait FsPort: Send + Sync {
    /// Un solo nivel, ordenado: directorios primero, luego por nombre.
    fn list_dir(&self, root: &Path, dir: &RelPath) -> PortResult<Vec<DirEntry>>;
    fn read_file(&self, root: &Path, file: &RelPath) -> PortResult<FileContent>;
    /// Escritura atómica (archivo temporal + rename).
    fn write_file(&self, root: &Path, file: &RelPath, content: &[u8]) -> PortResult<()>;
    /// Renombra o mueve dentro del mismo worktree. `AlreadyExists` si `to` existe.
    fn rename(&self, root: &Path, from: &RelPath, to: &RelPath) -> PortResult<()>;
    /// Copia un archivo o un directorio completo, posiblemente entre worktrees.
    /// `AlreadyExists` si `to` existe; el directorio padre de `to` debe existir.
    fn copy(
        &self,
        from_root: &Path,
        from: &RelPath,
        to_root: &Path,
        to: &RelPath,
    ) -> PortResult<()>;
    fn watch(&self, root: &Path, sink: Arc<dyn FsChangeSink>) -> PortResult<Subscription>;

    /// Archivos del worktree en todos los niveles (para el buscador de archivos),
    /// ordenados por ruta. Omite `.git`, lo ignorado por `.gitignore` y los
    /// directorios. Como mucho `limit`: si hay más, devuelve `limit` cualesquiera.
    ///
    /// Por omisión recorre el árbol con [`Self::list_dir`]; un adaptador puede
    /// hacerlo de una sola pasada.
    fn list_files(&self, root: &Path, limit: usize) -> PortResult<Vec<RelPath>> {
        let mut files = Vec::new();
        let mut pending = vec![RelPath::root()];
        'walk: while let Some(dir) = pending.pop() {
            for entry in self.list_dir(root, &dir)? {
                if entry.ignored {
                    continue;
                }
                let Ok(path) = dir.join(&entry.name) else {
                    continue;
                };
                if entry.kind == EntryKind::Dir {
                    pending.push(path);
                } else {
                    if files.len() == limit {
                        break 'walk;
                    }
                    files.push(path);
                }
            }
        }
        files.sort();
        Ok(files)
    }
}
