//! Cuánto diff se pinta sin pedirlo. Cada línea son varios nodos del DOM (más
//! los tramos de color): pintar un diff de cientos de miles de líneas dejaba la
//! vista web sin memoria y congelada. Lo que no cabe se muestra plegado, con un
//! botón para verlo. Lógica pura.

use std::collections::HashSet;

/// Un archivo con más líneas que estas empieza plegado.
pub const FILE_LINES: usize = 1_000;

/// Líneas que se pintan sin pedirlo, en el orden en que se ven los archivos.
/// Cada línea son unos 20 nodos con sus colores: con 10.000 la vista se quedaba
/// congelada varios segundos al abrir el diff.
pub const TOTAL_LINES: usize = 4_000;

/// Cómo se muestra un archivo del diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// Con todas sus líneas.
    Full,
    /// Plegado: `lines` líneas que se pintan al pedirlo.
    Folded { lines: usize },
    /// El backend no envió sus líneas (demasiado grande para la app).
    Omitted,
}

/// Un archivo del diff, en el orden en que se ve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'a> {
    pub path: &'a str,
    /// Líneas de diff (contexto incluido).
    pub lines: usize,
    /// El backend no envió sus líneas.
    pub omitted: bool,
}

/// Cómo se muestra cada archivo de `files`. Los que el usuario pidió ver
/// (`expanded`) se muestran enteros y no gastan presupuesto: abrir uno no pliega
/// los que ya se veían. Un archivo que no cabe no impide que quepan los
/// siguientes, más pequeños.
pub fn plan(files: &[Entry<'_>], expanded: &HashSet<String>) -> Vec<Shown> {
    let mut used = 0usize;
    files
        .iter()
        .map(|f| {
            if f.omitted {
                Shown::Omitted
            } else if expanded.contains(f.path) {
                Shown::Full
            } else if f.lines > FILE_LINES || used + f.lines > TOTAL_LINES {
                Shown::Folded { lines: f.lines }
            } else {
                used += f.lines;
                Shown::Full
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, lines: usize) -> Entry<'_> {
        Entry {
            path,
            lines,
            omitted: false,
        }
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    #[test]
    fn an_ordinary_diff_is_shown_whole() {
        let files = [entry("a", 10), entry("b", 300), entry("c", 0)];
        assert_eq!(plan(&files, &none()), [Shown::Full; 3]);
    }

    #[test]
    fn a_big_file_starts_folded_without_spending_budget() {
        let files = [entry("big", FILE_LINES + 1), entry("a", 5)];
        assert_eq!(
            plan(&files, &none()),
            [
                Shown::Folded {
                    lines: FILE_LINES + 1
                },
                Shown::Full
            ]
        );
    }

    #[test]
    fn once_the_budget_is_spent_the_rest_is_folded_but_small_files_still_fit() {
        let chunk = FILE_LINES;
        let n = TOTAL_LINES / chunk; // caben justas
        let mut files: Vec<Entry> = (0..n).map(|_| entry("x", chunk)).collect();
        files.push(entry("over", 1));
        files.insert(0, entry("first", 0));
        let shown = plan(&files, &none());
        assert!(shown[..=n].iter().all(|s| *s == Shown::Full));
        assert_eq!(shown[n + 1], Shown::Folded { lines: 1 });

        let mut files = almost_full();
        files.push(entry("b", 50)); // no cabe
        files.push(entry("c", 10)); // cabe justo
        let shown = plan(&files, &none());
        assert_eq!(
            shown[shown.len() - 2..],
            [Shown::Folded { lines: 50 }, Shown::Full]
        );
    }

    /// Archivos que dejan 10 líneas de presupuesto, ninguno sobre `FILE_LINES`.
    fn almost_full() -> Vec<Entry<'static>> {
        let mut files: Vec<Entry> = (0..TOTAL_LINES / FILE_LINES - 1)
            .map(|_| entry("x", FILE_LINES))
            .collect();
        files.push(entry("y", FILE_LINES - 10));
        assert!(plan(&files, &none()).iter().all(|s| *s == Shown::Full));
        files
    }

    #[test]
    fn expanding_a_file_shows_it_without_folding_the_others() {
        let mut files = almost_full();
        files.push(entry("b", 50));
        files.push(entry("c", 10));
        let expanded: HashSet<String> = ["b".to_owned()].into();
        assert!(plan(&files, &expanded).iter().all(|s| *s == Shown::Full));
    }

    #[test]
    fn files_the_backend_left_out_are_omitted_even_if_expanded() {
        let files = [Entry {
            path: "huge",
            lines: 0,
            omitted: true,
        }];
        let expanded: HashSet<String> = ["huge".to_owned()].into();
        assert_eq!(plan(&files, &expanded), [Shown::Omitted]);
    }

    #[test]
    fn a_huge_diff_paints_a_bounded_number_of_lines() {
        // Lo que congelaba la vista: miles de archivos contra una base atrasada.
        let paths: Vec<String> = (0..5_000).map(|i| format!("f{i}")).collect();
        let files: Vec<Entry> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| entry(p, 50 + i % 900))
            .collect();
        let shown = plan(&files, &none());
        let painted: usize = files
            .iter()
            .zip(&shown)
            .filter(|(_, s)| **s == Shown::Full)
            .map(|(f, _)| f.lines)
            .sum();
        assert!(painted <= TOTAL_LINES, "{painted} líneas");
        assert!(shown.iter().any(|s| matches!(s, Shown::Folded { .. })));
    }
}
