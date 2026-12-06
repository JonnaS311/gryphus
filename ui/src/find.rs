//! Buscar texto en el diff (Ctrl+F): aciertos por línea y marcado de los tramos
//! coloreados. Los rangos van en caracteres, no en bytes. Lógica pura.

fn fold(c: char, case_sensitive: bool) -> char {
    if case_sensitive {
        c
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

/// Apariciones de `query` en `text`, de izquierda a derecha y sin solaparse:
/// `(inicio, fin)` en caracteres. Vacío si `query` lo está.
pub fn find_all(text: &str, query: &str, case_sensitive: bool) -> Vec<(usize, usize)> {
    let needle: Vec<char> = query.chars().map(|c| fold(c, case_sensitive)).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let hay: Vec<char> = text.chars().map(|c| fold(c, case_sensitive)).collect();
    let mut hits = Vec::new();
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if hay[i..i + needle.len()] == needle[..] {
            hits.push((i, i + needle.len()));
            i += needle.len();
        } else {
            i += 1;
        }
    }
    hits
}

/// Aciertos de `query` en varias líneas: `(línea, inicio, fin)`.
pub fn find_in_lines<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    query: &str,
    case_sensitive: bool,
) -> Vec<(usize, usize, usize)> {
    lines
        .into_iter()
        .enumerate()
        .flat_map(|(line, text)| {
            find_all(text, query, case_sensitive)
                .into_iter()
                .map(move |(start, end)| (line, start, end))
        })
        .collect()
}

/// Clase CSS de un acierto (el actual se distingue).
pub fn hit_class(current: bool) -> &'static str {
    if current {
        "find-hit current"
    } else {
        "find-hit"
    }
}

/// Parte los tramos `(texto, clases)` de una línea para marcar los aciertos
/// `(inicio, fin, actual)` (en caracteres, ordenados y sin solaparse): los trozos
/// dentro de un acierto llevan además [`hit_class`].
pub fn mark_spans(
    spans: &[(String, String)],
    hits: &[(usize, usize, bool)],
) -> Vec<(String, String)> {
    if hits.is_empty() {
        return spans.to_vec();
    }
    let mut out = Vec::new();
    let mut offset = 0;
    for (text, class) in spans {
        let chars: Vec<char> = text.chars().collect();
        let (start, end) = (offset, offset + chars.len());
        // Cortes dentro de este tramo: sus bordes y los de los aciertos que lo tocan.
        let mut cuts = vec![start, end];
        for &(a, b, _) in hits {
            cuts.extend([a, b].into_iter().filter(|c| *c > start && *c < end));
        }
        cuts.sort_unstable();
        cuts.dedup();
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let piece: String = chars[a - start..b - start].iter().collect();
            let hit = hits.iter().find(|(s, e, _)| *s <= a && b <= *e);
            let class = match hit {
                Some(&(_, _, current)) if class.is_empty() => hit_class(current).to_owned(),
                Some(&(_, _, current)) => format!("{class} {}", hit_class(current)),
                None => class.clone(),
            };
            out.push((piece, class));
        }
        offset = end;
    }
    out
}

/// Índice del acierto siguiente (`step` = 1) o anterior (`step` = -1), en círculo.
pub fn step(current: usize, total: usize, step: isize) -> usize {
    if total == 0 {
        return 0;
    }
    (current as isize + step).rem_euclid(total as isize) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str, class: &str) -> (String, String) {
        (text.to_owned(), class.to_owned())
    }

    #[test]
    fn finds_every_occurrence_without_overlap() {
        assert_eq!(find_all("aaaa", "aa", true), [(0, 2), (2, 4)]);
        assert_eq!(
            find_all("Foo foo FOO", "foo", false),
            [(0, 3), (4, 7), (8, 11)]
        );
        assert_eq!(find_all("Foo foo FOO", "foo", true), [(4, 7)]);
        assert!(find_all("abc", "", false).is_empty());
        assert!(find_all("ab", "abc", false).is_empty());
    }

    #[test]
    fn ranges_count_characters_not_bytes() {
        assert_eq!(find_all("ñandú ÑANDÚ", "ñandú", false), [(0, 5), (6, 11)]);
    }

    #[test]
    fn finds_in_several_lines() {
        let lines = ["let x = 1;", "", "x + x"];
        assert_eq!(
            find_in_lines(lines, "x", true),
            [(0, 4, 5), (2, 0, 1), (2, 4, 5)]
        );
    }

    #[test]
    fn marks_hits_across_colored_spans() {
        let spans = [s("let ", "hl-violet"), s("value", ""), s(" = 1;", "")];
        // "t va" cruza dos tramos; "1" es el acierto actual.
        let marked = mark_spans(&spans, &[(2, 6, false), (12, 13, true)]);
        assert_eq!(
            marked,
            [
                s("le", "hl-violet"),
                s("t ", "hl-violet find-hit"),
                s("va", "find-hit"),
                s("lue", ""),
                s(" = ", ""),
                s("1", "find-hit current"),
                s(";", ""),
            ]
        );
        assert_eq!(mark_spans(&spans, &[]), spans.to_vec());
    }

    #[test]
    fn steps_wrap_around() {
        assert_eq!(step(0, 3, 1), 1);
        assert_eq!(step(2, 3, 1), 0);
        assert_eq!(step(0, 3, -1), 2);
        assert_eq!(step(5, 0, 1), 0);
    }
}
