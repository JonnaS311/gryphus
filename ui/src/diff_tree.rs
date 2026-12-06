//! Árbol de carpetas de la lista de archivos del diff, como el de GitHub: carpetas
//! primero y luego archivos, por nombre, y las cadenas de carpetas con una sola
//! subcarpeta se juntan en una fila (`config/email_templates/es`). Lógica pura.

use std::collections::{BTreeMap, HashSet};

/// Fila del árbol ya aplanado (recorrido en profundidad).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeRow {
    Dir {
        /// Ruta completa de la carpeta (clave para contraerla).
        path: String,
        /// Lo que se muestra: uno o varios segmentos juntos (`a/b/c`).
        label: String,
        depth: usize,
    },
    File {
        /// Índice del archivo en la lista original.
        index: usize,
        name: String,
        depth: usize,
    },
}

impl TreeRow {
    pub fn depth(&self) -> usize {
        match self {
            TreeRow::Dir { depth, .. } | TreeRow::File { depth, .. } => *depth,
        }
    }
}

#[derive(Default)]
struct Node {
    dirs: BTreeMap<SortKey, (String, Node)>,
    files: BTreeMap<SortKey, usize>,
}

/// Orden por nombre sin distinguir mayúsculas (y, a igualdad, exacto).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SortKey(String, String);

impl SortKey {
    fn new(name: &str) -> Self {
        Self(name.to_lowercase(), name.to_owned())
    }
}

/// Filas del árbol de `paths` (rutas con `/`). Cada archivo aparece una vez.
pub fn build(paths: &[&str]) -> Vec<TreeRow> {
    let mut root = Node::default();
    for (index, path) in paths.iter().enumerate() {
        let mut node = &mut root;
        let mut parts = path.split('/').filter(|p| !p.is_empty()).peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                node.files.insert(SortKey::new(part), index);
            } else {
                node = &mut node
                    .dirs
                    .entry(SortKey::new(part))
                    .or_insert_with(|| (part.to_owned(), Node::default()))
                    .1;
            }
        }
    }
    let mut rows = Vec::new();
    flatten(&root, "", 0, &mut rows);
    rows
}

fn flatten(node: &Node, prefix: &str, depth: usize, rows: &mut Vec<TreeRow>) {
    for (name, child) in node.dirs.values() {
        // Junta la cadena de carpetas que solo contienen otra carpeta.
        let mut label = name.clone();
        let mut child = child;
        while child.files.is_empty() && child.dirs.len() == 1 {
            let Some((next_name, next)) = child.dirs.values().next() else {
                break;
            };
            label = format!("{label}/{next_name}");
            child = next;
        }
        let path = if prefix.is_empty() {
            label.clone()
        } else {
            format!("{prefix}/{label}")
        };
        rows.push(TreeRow::Dir {
            path: path.clone(),
            label,
            depth,
        });
        flatten(child, &path, depth + 1, rows);
    }
    for (key, &index) in &node.files {
        rows.push(TreeRow::File {
            index,
            name: key.1.clone(),
            depth,
        });
    }
}

/// Índices de los archivos en el orden del árbol (el diff se muestra en ese orden).
pub fn file_order(rows: &[TreeRow]) -> Vec<usize> {
    rows.iter()
        .filter_map(|r| match r {
            TreeRow::File { index, .. } => Some(*index),
            TreeRow::Dir { .. } => None,
        })
        .collect()
}

/// Filas visibles: sin lo que hay dentro de las carpetas contraídas.
pub fn visible<'a>(rows: &'a [TreeRow], collapsed: &HashSet<String>) -> Vec<&'a TreeRow> {
    let mut out = Vec::with_capacity(rows.len());
    let mut hidden_below: Option<usize> = None;
    for row in rows {
        if let Some(depth) = hidden_below {
            if row.depth() > depth {
                continue;
            }
            hidden_below = None;
        }
        if let TreeRow::Dir { path, depth, .. } = row {
            if collapsed.contains(path) {
                hidden_below = Some(*depth);
            }
        }
        out.push(row);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(path: &str, label: &str, depth: usize) -> TreeRow {
        TreeRow::Dir {
            path: path.into(),
            label: label.into(),
            depth,
        }
    }

    fn file(index: usize, name: &str, depth: usize) -> TreeRow {
        TreeRow::File {
            index,
            name: name.into(),
            depth,
        }
    }

    #[test]
    fn single_chains_of_folders_are_joined_like_github() {
        let rows = build(&[
            "config/email_templates/es/body_builder.py",
            "config/email_templates/es/body_builder_test.py",
        ]);
        assert_eq!(
            rows,
            [
                dir("config/email_templates/es", "config/email_templates/es", 0),
                file(0, "body_builder.py", 1),
                file(1, "body_builder_test.py", 1),
            ]
        );
    }

    #[test]
    fn folders_first_then_files_by_name_ignoring_case() {
        let paths = [
            "README.md",
            "src/main.rs",
            "Cargo.toml",
            "src/ui/app.rs",
            "src/ui/Button.rs",
            "docs/a.md",
            "src/lib.rs",
        ];
        let rows = build(&paths);
        assert_eq!(
            rows,
            [
                dir("docs", "docs", 0),
                file(5, "a.md", 1),
                dir("src", "src", 0),
                dir("src/ui", "ui", 1),
                file(3, "app.rs", 2),
                file(4, "Button.rs", 2),
                file(6, "lib.rs", 1),
                file(1, "main.rs", 1),
                file(2, "Cargo.toml", 0),
                file(0, "README.md", 0),
            ]
        );
        assert_eq!(file_order(&rows), [5, 3, 4, 6, 1, 2, 0]);
    }

    #[test]
    fn a_folder_with_files_stops_the_chain() {
        let rows = build(&["a/x.rs", "a/b/c/y.rs"]);
        assert_eq!(
            rows,
            [
                dir("a", "a", 0),
                dir("a/b/c", "b/c", 1),
                file(1, "y.rs", 2),
                file(0, "x.rs", 1),
            ]
        );
    }

    #[test]
    fn collapsed_folders_hide_their_contents() {
        let rows = build(&["a/x.rs", "a/b/y.rs", "c/z.rs", "top.rs"]);
        let collapsed: HashSet<String> = ["a".to_owned()].into();
        let shown: Vec<_> = visible(&rows, &collapsed).into_iter().cloned().collect();
        assert_eq!(
            shown,
            [
                dir("a", "a", 0),
                dir("c", "c", 0),
                file(2, "z.rs", 1),
                file(3, "top.rs", 0),
            ]
        );
        let collapsed: HashSet<String> = ["a/b".to_owned()].into();
        assert_eq!(visible(&rows, &collapsed).len(), rows.len() - 1);
        assert_eq!(visible(&rows, &HashSet::new()).len(), rows.len());
    }

    #[test]
    fn empty_and_root_only() {
        assert!(build(&[]).is_empty());
        assert_eq!(build(&["a.txt"]), [file(0, "a.txt", 0)]);
        assert_eq!(build(&["a.txt"])[0].depth(), 0);
    }
}
