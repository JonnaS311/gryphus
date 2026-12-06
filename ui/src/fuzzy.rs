//! Búsqueda difusa de rutas para el buscador de archivos (Ctrl+G): las letras de la
//! consulta deben aparecer en orden, no necesariamente juntas. Puntúa más las que
//! caen al inicio de una palabra o en el nombre del archivo, y las seguidas. Pura.

/// Coincidencia de una consulta con una ruta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    /// Índices (en caracteres de la ruta) de las letras que coinciden.
    pub positions: Vec<usize>,
}

const MATCH: i32 = 16;
const CONSECUTIVE: i32 = 12;
const GAP_OPEN: i32 = 3;
const GAP_EXTEND: i32 = 1;
const IN_NAME: i32 = 6;
const NAME_PREFIX: i32 = 25;
const NAME_EXACT: i32 = 50;
const NONE: i32 = i32::MIN / 2;

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Consulta normalizada: sin espacios, en minúsculas y con `/` como separador.
pub fn normalize(query: &str) -> Vec<char> {
    query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '\\' { '/' } else { fold(c) })
        .collect()
}

/// Premio por empezar palabra: inicio, tras `/`, tras `_-. ` o en un cambio camelCase.
fn boundary(chars: &[char], j: usize) -> i32 {
    let Some(prev) = j.checked_sub(1).map(|p| chars[p]) else {
        return 10;
    };
    match prev {
        '/' | '\\' => 10,
        '_' | '-' | '.' | ' ' => 8,
        _ if prev.is_lowercase() && chars[j].is_uppercase() => 7,
        _ if prev.is_alphabetic() && chars[j].is_numeric() => 4,
        _ => 0,
    }
}

/// Tabla de puntuaciones: `m[i * n + j]` es la mejor con la letra `i` de la consulta en `j`.
fn table(query: &[char], chars: &[char], lower: &[char], name_start: usize) -> Vec<i32> {
    let (m, n) = (query.len(), chars.len());
    let mut t = vec![NONE; m * n];
    for (i, &q) in query.iter().enumerate() {
        // Mejor `t[i-1][k] - hueco(k, j)` con k ≤ j-2 (saltando j-1-k letras).
        let mut gap_best = NONE;
        for j in 0..n {
            if i > 0 {
                if gap_best > NONE {
                    gap_best -= GAP_EXTEND;
                }
                if j >= 2 && t[(i - 1) * n + j - 2] > NONE {
                    gap_best = gap_best.max(t[(i - 1) * n + j - 2] - GAP_OPEN - GAP_EXTEND);
                }
            }
            if lower[j] != q {
                continue;
            }
            let from = if i == 0 {
                0
            } else if j >= 1 && t[(i - 1) * n + j - 1] > NONE {
                (t[(i - 1) * n + j - 1] + CONSECUTIVE).max(gap_best)
            } else {
                gap_best
            };
            if from > NONE {
                t[i * n + j] = from + gain(chars, j, name_start);
            }
        }
    }
    t
}

fn gain(chars: &[char], j: usize, name_start: usize) -> i32 {
    MATCH + boundary(chars, j) + if j >= name_start { IN_NAME } else { 0 }
}

/// Compara `query` (ya normalizada con [`normalize`]) con `path`. `None` si no
/// aparecen todas sus letras en orden. Con `positions`, también dice cuáles.
pub fn fuzzy_match(query: &[char], path: &str, positions: bool) -> Option<FuzzyMatch> {
    let chars: Vec<char> = path.chars().collect();
    let lower: Vec<char> = chars
        .iter()
        .map(|&c| if c == '\\' { '/' } else { fold(c) })
        .collect();
    if query.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            positions: Vec::new(),
        });
    }
    // Descarte rápido: ¿están todas las letras en orden?
    let mut rest = lower.iter();
    if !query.iter().all(|q| rest.any(|c| c == q)) {
        return None;
    }
    let (m, n) = (query.len(), chars.len());
    let name_start = lower.iter().rposition(|&c| c == '/').map_or(0, |i| i + 1);
    let t = table(query, &chars, &lower, name_start);
    let last = &t[(m - 1) * n..];
    let (end, best) = last
        .iter()
        .enumerate()
        .max_by_key(|(j, s)| (**s, std::cmp::Reverse(*j)))
        .map(|(j, s)| (j, *s))?;
    if best <= NONE {
        return None;
    }
    let name: String = lower[name_start..].iter().collect();
    let query_text: String = query.iter().collect();
    let mut score = best - (n as i32) / 8;
    if name == query_text {
        score += NAME_EXACT;
    } else if name.starts_with(&query_text) {
        score += NAME_PREFIX;
    }
    let positions = if positions {
        backtrack(&t, query, &chars, name_start, end)
    } else {
        Vec::new()
    };
    Some(FuzzyMatch { score, positions })
}

/// Reconstruye las posiciones elegidas por la tabla, desde la última letra.
fn backtrack(
    t: &[i32],
    query: &[char],
    chars: &[char],
    name_start: usize,
    end: usize,
) -> Vec<usize> {
    let n = chars.len();
    let mut positions = vec![end];
    let mut j = end;
    for i in (1..query.len()).rev() {
        let from = t[i * n + j] - gain(chars, j, name_start);
        let prev = &t[(i - 1) * n..i * n];
        let k = if j >= 1 && prev[j - 1] > NONE && prev[j - 1] + CONSECUTIVE == from {
            j - 1
        } else {
            (0..j.saturating_sub(1))
                .rev()
                .find(|&k| {
                    prev[k] > NONE && prev[k] - GAP_OPEN - GAP_EXTEND * (j - 1 - k) as i32 == from
                })
                .unwrap_or(j.saturating_sub(1))
        };
        positions.push(k);
        j = k;
    }
    positions.reverse();
    positions
}

/// Las `limit` rutas que mejor coinciden con `query`, de mejor a peor: (índice en
/// `paths`, coincidencia). A igual puntuación, la ruta más corta y luego por orden
/// alfabético. Con la consulta vacía, las primeras `limit` en su orden.
pub fn rank<S: AsRef<str>>(query: &str, paths: &[S], limit: usize) -> Vec<(usize, FuzzyMatch)> {
    let query = normalize(query);
    if query.is_empty() {
        return paths
            .iter()
            .take(limit)
            .enumerate()
            .map(|(i, _)| {
                (
                    i,
                    FuzzyMatch {
                        score: 0,
                        positions: Vec::new(),
                    },
                )
            })
            .collect();
    }
    let mut scored: Vec<(usize, i32)> = paths
        .iter()
        .enumerate()
        .filter_map(|(i, p)| fuzzy_match(&query, p.as_ref(), false).map(|m| (i, m.score)))
        .collect();
    scored.sort_by(|(a, sa), (b, sb)| {
        let (pa, pb) = (paths[*a].as_ref(), paths[*b].as_ref());
        sb.cmp(sa)
            .then_with(|| pa.len().cmp(&pb.len()))
            .then_with(|| pa.cmp(pb))
    });
    scored
        .into_iter()
        .take(limit)
        .filter_map(|(i, _)| fuzzy_match(&query, paths[i].as_ref(), true).map(|m| (i, m)))
        .collect()
}

/// Trozos de `text` (que empieza en el carácter `offset` de la ruta) para pintar
/// las letras que coinciden (`positions`): (texto, ¿coincide?), juntando las seguidas.
pub fn segments(text: &str, offset: usize, positions: &[usize]) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for (i, c) in text.chars().enumerate() {
        let hit = positions.contains(&(offset + i));
        match out.last_mut() {
            Some((piece, h)) if *h == hit => piece.push(c),
            _ => out.push((c.to_string(), hit)),
        }
    }
    out
}

/// Separa una ruta en (carpeta, nombre) y dice en qué carácter empieza el nombre.
pub fn split_path(path: &str) -> (&str, &str, usize) {
    match path.rsplit_once('/') {
        Some((dir, name)) => (dir, name, dir.chars().count() + 1),
        None => ("", path, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(query: &str, path: &str) -> Option<FuzzyMatch> {
        fuzzy_match(&normalize(query), path, true)
    }

    fn top(query: &str, paths: &[&str]) -> Vec<String> {
        rank(query, paths, 10)
            .into_iter()
            .map(|(i, _)| paths[i].to_owned())
            .collect()
    }

    #[test]
    fn letters_must_appear_in_order() {
        assert!(m("xyz", "src/main.rs").is_none());
        assert!(m("nam", "src/main.rs").is_none());
        assert!(m("smr", "src/main.rs").is_some());
        assert!(m("README", "docs/readme.md").is_some());
        assert!(m("ui\\src", "ui/src/app.rs").is_some());
    }

    #[test]
    fn prefers_word_starts_inside_the_file_name() {
        let found = m("bbt", "config/body_builder_test.py").unwrap();
        assert_eq!(found.positions, [7, 12, 20]);
        let found = m("main", "src/domain/main.rs").unwrap();
        assert_eq!(found.positions, [11, 12, 13, 14]);
    }

    #[test]
    fn positions_follow_consecutive_runs_and_gaps() {
        let found = m("srcapp", "ui/src/app.rs").unwrap();
        assert_eq!(found.positions, [3, 4, 5, 7, 8, 9]);
        let found = m("ars", "ui/src/app.rs").unwrap();
        assert_eq!(found.positions, [7, 11, 12]);
    }

    #[test]
    fn ranks_file_names_first_and_shorter_paths_on_ties() {
        let paths = [
            "maintainers/notes.txt",
            "src/domain/model.rs",
            "src/main.rs",
            "tests/main.rs",
        ];
        assert_eq!(
            top("main", &paths),
            [
                "src/main.rs",
                "tests/main.rs",
                "maintainers/notes.txt",
                "src/domain/model.rs"
            ]
        );
        assert_eq!(top("model", &paths), ["src/domain/model.rs"]);
        assert_eq!(top("zzz", &paths), Vec::<String>::new());
    }

    #[test]
    fn exact_and_prefix_names_win() {
        let paths = ["a/lib/x.rs", "src/lib.rs", "src/library_helpers.rs"];
        assert_eq!(top("lib.rs", &paths)[0], "src/lib.rs");
        assert_eq!(top("libr", &paths)[0], "src/library_helpers.rs");
    }

    #[test]
    fn empty_query_keeps_the_original_order_up_to_the_limit() {
        let paths = ["b", "a", "c"];
        let got: Vec<_> = rank(" ", &paths, 2).into_iter().map(|(i, _)| i).collect();
        assert_eq!(got, [0, 1]);
        assert_eq!(m("", "x").unwrap().score, 0);
    }

    #[test]
    fn segments_group_consecutive_hits() {
        let seg = |t: &str, off, pos: &[usize]| segments(t, off, pos);
        assert_eq!(
            seg("main.rs", 4, &[4, 5, 6, 9]),
            [
                ("mai".to_owned(), true),
                ("n.".to_owned(), false),
                ("r".to_owned(), true),
                ("s".to_owned(), false)
            ]
        );
        assert_eq!(seg("ab", 0, &[]), [("ab".to_owned(), false)]);
        assert!(seg("", 0, &[0]).is_empty());
    }

    #[test]
    fn split_path_gives_the_name_offset_in_chars() {
        assert_eq!(split_path("src/ñ/main.rs"), ("src/ñ", "main.rs", 6));
        assert_eq!(split_path("main.rs"), ("", "main.rs", 0));
    }

    #[test]
    fn camel_case_and_digits_count_as_word_starts() {
        let found = m("ub", "src/UserButton2.tsx").unwrap();
        assert_eq!(found.positions, [4, 8]);
        assert!(m("b2", "src/UserButton2.tsx").is_some());
    }
}
