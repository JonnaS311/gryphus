//! Reglas de presentación puras (sin Leptos ni JS): se prueban con `cargo test`.

use std::collections::HashMap;

use gryphus_ipc::{
    AgentDto, AgentStatusDto, BranchDto, FeatureDto, FileDiffDto, FileStateDto, FileStatusDto,
    LineKindDto, ProjectDto, WorktreeDto,
};

pub fn main_worktree(p: &ProjectDto) -> Option<&WorktreeDto> {
    p.worktrees.iter().find(|w| w.is_main)
}

pub fn worktree(p: &ProjectDto, id: u64) -> Option<&WorktreeDto> {
    p.worktrees.iter().find(|w| w.id == id)
}

/// `feat/login`, `main (principal)`, `HEAD desacoplado`, `… (falta)`.
pub fn worktree_label(w: &WorktreeDto) -> String {
    let mut label = w
        .branch
        .clone()
        .unwrap_or_else(|| "HEAD desacoplado".to_owned());
    if w.is_main {
        label.push_str(" (principal)");
    }
    if w.missing {
        label.push_str(" (falta)");
    }
    label
}

pub fn agents_of(p: &ProjectDto, feature: u64) -> Vec<&AgentDto> {
    p.agents.iter().filter(|a| a.feature == feature).collect()
}

/// Agentes en marcha (consolas abiertas) de una feature.
pub fn active_agents_of(p: &ProjectDto, feature: u64) -> usize {
    p.agents
        .iter()
        .filter(|a| a.feature == feature && a.status.is_active())
        .count()
}

/// Pregunta al eliminar una feature; avisa de las consolas que se cerrarán con ella.
pub fn delete_feature_question(active_agents: usize) -> String {
    let consoles = match active_agents {
        0 => String::new(),
        1 => " Se cerrará su consola abierta.".to_owned(),
        n => format!(" Se cerrarán sus {n} consolas abiertas."),
    };
    format!("¿Eliminar esta feature?{consoles} Las branches se conservan en git.")
}

pub fn feature(p: &ProjectDto, id: u64) -> Option<&FeatureDto> {
    p.features.iter().find(|f| f.id == id)
}

/// Worktrees presentes que ninguna feature usa (para "usar existente").
pub fn unassigned_worktrees(p: &ProjectDto) -> Vec<&WorktreeDto> {
    p.worktrees
        .iter()
        .filter(|w| !w.missing && !p.features.iter().any(|f| f.worktrees.contains(&w.id)))
        .collect()
}

/// Clase CSS y texto del indicador de estado de un agente.
pub fn status_badge(s: &AgentStatusDto) -> (&'static str, String) {
    match s {
        AgentStatusDto::Starting => ("starting", "iniciando".into()),
        AgentStatusDto::Running => ("running", "activo".into()),
        AgentStatusDto::Exited { code: Some(0) } => ("exited", "terminado".into()),
        AgentStatusDto::Exited { code: Some(c) } => ("exited-error", format!("terminado ({c})")),
        AgentStatusDto::Exited { code: None } => ("exited", "detenido".into()),
        AgentStatusDto::Failed { reason } => ("failed", format!("error: {reason}")),
    }
}

pub fn join_path(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// Directorio que contiene `path` (`""` es la raíz).
pub fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Ruta con el separador del sistema (`\` en Windows), como al copiarla en VS Code.
/// git devuelve las rutas de los worktrees con `/` también en Windows.
pub fn native_path(path: &str, windows: bool) -> String {
    if windows {
        path.replace('/', "\\")
    } else {
        path.to_owned()
    }
}

/// Ruta absoluta de `rel` (relativa al worktree en `root`; `""` es la raíz).
pub fn absolute_path(root: &str, rel: &str, windows: bool) -> String {
    let root = native_path(root, windows);
    if rel.is_empty() {
        return root;
    }
    let sep = if windows { '\\' } else { '/' };
    let base = root.trim_end_matches(sep);
    format!("{base}{sep}{}", native_path(rel, windows))
}

/// Si `path` es `old` o está dentro de él, la ruta equivalente bajo `new`.
pub fn rebase_path(path: &str, old: &str, new: &str) -> Option<String> {
    if path == old {
        return Some(new.to_owned());
    }
    path.strip_prefix(old)
        .filter(|rest| rest.starts_with('/'))
        .map(|rest| format!("{new}{rest}"))
}

/// ¿Tiene sentido mover `path` dentro de `dir` arrastrándolo en el explorador?
/// No si ya está ahí, ni si `dir` es la propia carpeta o está dentro de ella.
pub fn can_move_into(path: &str, dir: &str) -> bool {
    !path.is_empty() && parent_dir(path) != dir && rebase_path(dir, path, "").is_none()
}

/// Al renombrar un archivo se preselecciona el nombre sin extensión (como VS Code).
/// En unidades UTF-16, que es lo que espera `setSelectionRange`.
pub fn rename_selection(name: &str, is_file: bool) -> u32 {
    let end = match name.rfind('.') {
        Some(i) if is_file && i > 0 => &name[..i],
        _ => name,
    };
    end.encode_utf16().count() as u32
}

/// Paleta de tonos (HSL) de las features: (tono, nombre). Es también la lista
/// limitada del selector de color del menú contextual.
pub const FEATURE_HUES: [(u16, &str); 8] = [
    (210, "Azul"),
    (140, "Verde"),
    (30, "Naranja"),
    (280, "Violeta"),
    (350, "Rojo"),
    (180, "Turquesa"),
    (55, "Amarillo"),
    (250, "Índigo"),
];

/// Tono (HSL) de una feature según su posición: las contiguas nunca se repiten.
pub fn feature_hue(index: usize) -> u16 {
    FEATURE_HUES[index % FEATURE_HUES.len()].0
}

pub fn is_feature_hue(hue: u16) -> bool {
    FEATURE_HUES.iter().any(|(h, _)| *h == hue)
}

/// Colores elegidos a mano (`id=tono` por línea). Ignora líneas inválidas y tonos
/// fuera de la paleta.
pub fn parse_feature_colors(text: &str) -> HashMap<u64, u16> {
    text.lines()
        .filter_map(|l| {
            let (id, hue) = l.split_once('=')?;
            let hue = hue.trim().parse().ok().filter(|h| is_feature_hue(*h))?;
            Some((id.trim().parse().ok()?, hue))
        })
        .collect()
}

pub fn serialize_feature_colors(colors: &HashMap<u64, u16>) -> String {
    let mut lines: Vec<_> = colors.iter().map(|(id, h)| format!("{id}={h}\n")).collect();
    lines.sort();
    lines.concat()
}

/// Orden elegido a mano de las features (un id por línea). Ignora líneas inválidas
/// y repetidas.
pub fn parse_feature_order(text: &str) -> Vec<u64> {
    let mut order = Vec::new();
    for id in text.lines().filter_map(|l| l.trim().parse::<u64>().ok()) {
        if !order.contains(&id) {
            order.push(id);
        }
    }
    order
}

pub fn serialize_feature_order(order: &[u64]) -> String {
    order.iter().map(|id| format!("{id}\n")).collect()
}

/// Orden en que se muestran las features (`ids`, en el orden del backend): primero
/// las del orden guardado que siguen existiendo y después las nuevas, en su orden.
pub fn ordered_features(ids: &[u64], saved: &[u64]) -> Vec<u64> {
    let mut order: Vec<u64> = saved
        .iter()
        .copied()
        .filter(|id| ids.contains(id))
        .collect();
    order.extend(ids.iter().copied().filter(|id| !saved.contains(id)));
    order
}

/// Mueve `id` justo antes de `before` (`None`: al final). Sin cambios si `id` no está.
pub fn move_feature_before(order: &[u64], id: u64, before: Option<u64>) -> Vec<u64> {
    if !order.contains(&id) || before == Some(id) {
        return order.to_vec();
    }
    let mut out: Vec<u64> = order.iter().copied().filter(|f| *f != id).collect();
    let at = before
        .and_then(|b| out.iter().position(|f| *f == b))
        .unwrap_or(out.len());
    out.insert(at, id);
    out
}

/// Sube (`delta` < 0) o baja (`delta` > 0) `id` en el orden, sin salirse de la lista.
pub fn move_feature_by(order: &[u64], id: u64, delta: isize) -> Vec<u64> {
    let Some(from) = order.iter().position(|f| *f == id) else {
        return order.to_vec();
    };
    let to = (from as isize + delta).clamp(0, order.len() as isize - 1) as usize;
    let mut out = order.to_vec();
    let item = out.remove(from);
    out.insert(to, item);
    out
}

/// Carpeta que contiene `path` (absoluta, con `/` o `\`), para proponer dónde crear
/// un proyecto nuevo junto al abierto. `None` si no tiene padre.
pub fn parent_folder(path: &str) -> Option<&str> {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let cut = trimmed.rfind(['/', '\\'])?;
    match &trimmed[..cut] {
        // `/proyecto` → `/`; `C:\proyecto` → `C:\`.
        "" => Some(&path[..1]),
        p if p.ends_with(':') => Some(&trimmed[..=cut]),
        p => Some(p),
    }
}

/// Ruta que tendrá el proyecto `name` dentro de `parent`, con el separador de `parent`.
pub fn child_path(parent: &str, name: &str) -> String {
    let parent = parent.trim();
    let sep = if parent.contains('\\') && !parent.contains('/') {
        '\\'
    } else {
        '/'
    };
    let base = parent.trim_end_matches(['/', '\\']);
    let base = if base.is_empty() || base.ends_with(':') {
        parent
    } else {
        base
    };
    if base.ends_with(['/', '\\']) {
        format!("{base}{}", name.trim())
    } else {
        format!("{base}{sep}{}", name.trim())
    }
}

pub fn file_mark(statuses: &[FileStatusDto], path: &str) -> Option<FileStateDto> {
    statuses.iter().find(|s| s.path == path).map(|s| s.state)
}

/// Un directorio "tiene cambios" si algún archivo cambiado está dentro.
pub fn dir_changed(statuses: &[FileStatusDto], dir: &str) -> bool {
    let prefix = format!("{dir}/");
    statuses.iter().any(|s| s.path.starts_with(&prefix))
}

/// Líneas añadidas y eliminadas de un archivo del diff (también si el backend
/// no envió sus líneas por tamaño).
pub fn diff_counts(file: &FileDiffDto) -> (usize, usize) {
    if let Some(c) = file.omitted {
        return (c.added as usize, c.removed as usize);
    }
    file.hunks
        .iter()
        .flat_map(|h| &h.lines)
        .fold((0, 0), |(a, r), l| match l.kind {
            LineKindDto::Added => (a + 1, r),
            LineKindDto::Removed => (a, r + 1),
            LineKindDto::Context => (a, r),
        })
}

/// Huella de un archivo del diff: la vista solo lo vuelve a pintar si cambia.
pub fn diff_file_key(file: &FileDiffDto) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    file.path.hash(&mut h);
    file.binary.hash(&mut h);
    file.omitted.map(|c| (c.added, c.removed)).hash(&mut h);
    for hunk in &file.hunks {
        (
            hunk.old_start,
            hunk.old_lines,
            hunk.new_start,
            hunk.new_lines,
        )
            .hash(&mut h);
        for line in &hunk.lines {
            (line.kind as u8).hash(&mut h);
            line.text.hash(&mut h);
        }
    }
    h.finish()
}

/// Índice de la pestaña que queda activa al cerrar la activa en `closed`, sobre la
/// lista ya sin ella (`remaining` pestañas): la de su derecha, o la última.
pub fn tab_after_close(remaining: usize, closed: usize) -> Option<usize> {
    if remaining == 0 {
        None
    } else {
        Some(closed.min(remaining - 1))
    }
}

/// Carpeta a mostrar junto al nombre de una pestaña cuando otra pestaña tiene el
/// mismo nombre de archivo (como VS Code). `None` si el nombre es único.
pub fn tab_hint<'a>(paths: impl IntoIterator<Item = &'a str>, path: &str) -> Option<String> {
    let split = |p: &'a str| p.rsplit_once('/').unwrap_or(("", p));
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let duplicated = paths.into_iter().any(|p| p != path && split(p).1 == name);
    duplicated.then(|| {
        if dir.is_empty() {
            "./".into()
        } else {
            dir.to_owned()
        }
    })
}

/// Rutas soltadas o pegadas en la terminal de un agente, listas para escribirse
/// como argumentos (como VS Code): separadas por espacios y entre comillas si
/// hace falta. Las rutas de Windows (`C:\…`, `\\servidor\…`) usan comillas dobles
/// (no pueden contener `"`); las demás, comillas simples al estilo POSIX.
/// Termina en espacio para seguir escribiendo.
pub fn terminal_paths(paths: &[String]) -> String {
    fn is_windows(p: &str) -> bool {
        let b = p.as_bytes();
        p.starts_with(r"\\") || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
    }
    fn quote(p: &str) -> String {
        let plain = |c: char| c.is_ascii_alphanumeric() || "/\\:._-+@%,=~".contains(c);
        if !p.is_empty() && p.chars().all(plain) {
            p.to_owned()
        } else if is_windows(p) {
            format!("\"{p}\"")
        } else {
            format!("'{}'", p.replace('\'', r"'\''"))
        }
    }
    let mut out = paths.iter().map(|p| quote(p)).collect::<Vec<_>>().join(" ");
    if !out.is_empty() {
        out.push(' ');
    }
    out
}

/// Teclas que piden al CLI del agente pegar la imagen del portapapeles del sistema.
/// Claude Code en Windows usa Alt+V (allí Ctrl+V lo reserva el terminal); en el
/// resto, y para los demás proveedores, Ctrl+V.
pub fn image_paste_keys(provider: &str, windows: bool) -> &'static str {
    if windows && provider == "claude" {
        "\x1bv"
    } else {
        "\u{16}"
    }
}

/// `↑2 ↓1`, o vacío si está al día o no tiene upstream.
pub fn tracking_text(b: &BranchDto) -> String {
    let mut parts = Vec::new();
    if b.ahead > 0 {
        parts.push(format!("↑{}", b.ahead));
    }
    if b.behind > 0 {
        parts.push(format!("↓{}", b.behind));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryphus_ipc::{DiffLineDto, HunkDto};

    #[test]
    fn paths_use_the_separator_of_the_os() {
        assert_eq!(
            absolute_path("C:/repo", "src/a.rs", true),
            r"C:\repo\src\a.rs"
        );
        assert_eq!(absolute_path(r"C:\", "a.rs", true), r"C:\a.rs");
        assert_eq!(absolute_path("C:/repo", "", true), r"C:\repo");
        assert_eq!(
            absolute_path("/home/r/", "src/a.rs", false),
            "/home/r/src/a.rs"
        );
        assert_eq!(absolute_path("/home/r", "", false), "/home/r");
        assert_eq!(native_path("src/a.rs", true), r"src\a.rs");
        assert_eq!(native_path("src/a.rs", false), "src/a.rs");
    }

    #[test]
    fn image_paste_uses_alt_v_for_claude_on_windows() {
        assert_eq!(image_paste_keys("claude", true), "\x1bv");
        assert_eq!(image_paste_keys("claude", false), "\u{16}");
        assert_eq!(image_paste_keys("codex", true), "\u{16}");
    }

    fn wt(id: u64, branch: Option<&str>, is_main: bool) -> WorktreeDto {
        WorktreeDto {
            id,
            path: format!("/wt/{id}"),
            branch: branch.map(str::to_owned),
            is_main,
            missing: false,
        }
    }

    fn project() -> ProjectDto {
        ProjectDto {
            id: "x".into(),
            root: "/r".into(),
            name: "r".into(),
            features: vec![FeatureDto {
                id: 10,
                name: "login".into(),
                worktrees: vec![2],
            }],
            worktrees: vec![
                wt(1, Some("main"), true),
                wt(2, Some("feat/login"), false),
                wt(3, None, false),
            ],
            agents: vec![AgentDto {
                id: 20,
                name: "Nova".into(),
                feature: 10,
                worktree: 2,
                provider: "claude".into(),
                status: AgentStatusDto::Running,
            }],
            providers: vec![],
        }
    }

    fn status(path: &str, state: FileStateDto) -> FileStatusDto {
        FileStatusDto {
            path: path.into(),
            state,
            from: None,
            staged: false,
        }
    }

    #[test]
    fn worktree_queries() {
        let p = project();
        assert_eq!(main_worktree(&p).unwrap().id, 1);
        assert_eq!(worktree_label(&p.worktrees[0]), "main (principal)");
        assert_eq!(worktree_label(&p.worktrees[2]), "HEAD desacoplado");
        let free: Vec<_> = unassigned_worktrees(&p).iter().map(|w| w.id).collect();
        assert_eq!(free, [1, 3]);
        assert_eq!(agents_of(&p, 10).len(), 1);
        assert_eq!(feature(&p, 10).unwrap().name, "login");
    }

    #[test]
    fn active_agents_count_only_running_ones_of_the_feature() {
        let mut p = project();
        assert_eq!(active_agents_of(&p, 10), 1);
        let agent = |id, feature, status| AgentDto {
            id,
            name: format!("a{id}"),
            feature,
            worktree: 2,
            provider: "codex".into(),
            status,
        };
        p.agents.extend([
            agent(21, 10, AgentStatusDto::Starting),
            agent(22, 10, AgentStatusDto::Exited { code: Some(0) }),
            agent(23, 10, AgentStatusDto::Failed { reason: "x".into() }),
            agent(24, 11, AgentStatusDto::Running),
        ]);
        assert_eq!(active_agents_of(&p, 10), 2, "Running y Starting");
        assert_eq!(active_agents_of(&p, 11), 1);
        assert_eq!(active_agents_of(&p, 99), 0);
    }

    #[test]
    fn delete_question_mentions_the_consoles_that_will_close() {
        assert_eq!(
            delete_feature_question(0),
            "¿Eliminar esta feature? Las branches se conservan en git."
        );
        assert_eq!(
            delete_feature_question(1),
            "¿Eliminar esta feature? Se cerrará su consola abierta. Las branches se conservan en git."
        );
        assert_eq!(
            delete_feature_question(3),
            "¿Eliminar esta feature? Se cerrarán sus 3 consolas abiertas. Las branches se conservan en git."
        );
    }

    #[test]
    fn badges_describe_agent_state() {
        assert_eq!(status_badge(&AgentStatusDto::Running).0, "running");
        assert_eq!(
            status_badge(&AgentStatusDto::Exited { code: Some(3) }).1,
            "terminado (3)"
        );
        assert_eq!(
            status_badge(&AgentStatusDto::Exited { code: None }).1,
            "detenido"
        );
    }

    #[test]
    fn paths_and_marks() {
        assert_eq!(join_path("", "a.rs"), "a.rs");
        assert_eq!(join_path("src", "a.rs"), "src/a.rs");
        let st = [status("src/a.rs", FileStateDto::Modified)];
        assert_eq!(file_mark(&st, "src/a.rs"), Some(FileStateDto::Modified));
        assert!(dir_changed(&st, "src"));
        assert!(!dir_changed(&st, "sr"), "no confunde prefijos");
    }

    #[test]
    fn rename_helpers() {
        assert_eq!(parent_dir("src/bin/a.rs"), "src/bin");
        assert_eq!(parent_dir("a.rs"), "");
        assert_eq!(
            rebase_path("src/a.rs", "src", "lib").as_deref(),
            Some("lib/a.rs")
        );
        assert_eq!(rebase_path("src", "src", "lib").as_deref(), Some("lib"));
        assert_eq!(rebase_path("srcx/a.rs", "src", "lib"), None);
        assert_eq!(rename_selection("main.rs", true), 4);
        assert_eq!(rename_selection(".env", true), 4);
        assert_eq!(rename_selection("ñandú.txt", true), 5);
        assert_eq!(rename_selection("v1.2", false), 4);
        assert_ne!(feature_hue(0), feature_hue(1));
        assert_eq!(feature_hue(0), feature_hue(8));
    }

    #[test]
    fn feature_colors_round_trip_and_stay_in_the_palette() {
        let colors = HashMap::from([(3, 140), (12, 350)]);
        assert_eq!(
            parse_feature_colors(&serialize_feature_colors(&colors)),
            colors
        );
        // Tono fuera de la paleta, id inválido y basura: se ignoran.
        let parsed = parse_feature_colors("1=999\nx=140\nbasura\n 7 = 55 \n");
        assert_eq!(parsed, HashMap::from([(7, 55)]));
    }

    #[test]
    fn diff_counts_added_and_removed() {
        let line = |kind| DiffLineDto {
            kind,
            text: String::new(),
        };
        let file = FileDiffDto {
            path: "a".into(),
            binary: false,
            hunks: vec![HunkDto {
                old_start: 1,
                old_lines: 2,
                new_start: 1,
                new_lines: 2,
                lines: vec![
                    line(LineKindDto::Context),
                    line(LineKindDto::Added),
                    line(LineKindDto::Added),
                    line(LineKindDto::Removed),
                ],
            }],
            omitted: None,
        };
        assert_eq!(diff_counts(&file), (2, 1));

        // Sin líneas por tamaño: las cifras vienen del backend.
        let omitted = FileDiffDto {
            path: "enorme".into(),
            binary: false,
            hunks: Vec::new(),
            omitted: Some(gryphus_ipc::LineCountsDto {
                added: 70_000,
                removed: 12,
            }),
        };
        assert_eq!(diff_counts(&omitted), (70_000, 12));
    }

    #[test]
    fn diff_file_key_changes_only_when_the_file_changes() {
        let file = |path: &str, text: &str| FileDiffDto {
            path: path.into(),
            binary: false,
            hunks: vec![HunkDto {
                old_start: 1,
                old_lines: 0,
                new_start: 1,
                new_lines: 1,
                lines: vec![DiffLineDto {
                    kind: LineKindDto::Added,
                    text: text.into(),
                }],
            }],
            omitted: None,
        };
        let a = file("a.rs", "x");
        assert_eq!(diff_file_key(&a), diff_file_key(&a.clone()));
        assert_ne!(diff_file_key(&a), diff_file_key(&file("a.rs", "y")));
        assert_ne!(diff_file_key(&a), diff_file_key(&file("b.rs", "x")));
        let mut removed = a.clone();
        removed.hunks[0].lines[0].kind = LineKindDto::Removed;
        assert_ne!(diff_file_key(&a), diff_file_key(&removed));
    }

    #[test]
    fn tracking() {
        let b = |ahead, behind| BranchDto {
            name: "x".into(),
            is_remote: false,
            upstream: None,
            ahead,
            behind,
            checked_out: true,
        };
        assert_eq!(tracking_text(&b(2, 1)), "↑2 ↓1");
        assert_eq!(tracking_text(&b(0, 0)), "");
    }

    #[test]
    fn closing_a_tab_activates_its_right_neighbour_or_the_last() {
        assert_eq!(tab_after_close(0, 0), None, "no quedan pestañas");
        assert_eq!(
            tab_after_close(2, 0),
            Some(0),
            "la de la derecha ocupa su lugar"
        );
        assert_eq!(tab_after_close(2, 1), Some(1));
        assert_eq!(tab_after_close(2, 2), Some(1), "era la última: la anterior");
    }

    #[test]
    fn tab_hint_only_for_repeated_names() {
        let tabs = ["src/main.rs", "ui/src/main.rs", "Cargo.toml", "main.rs"];
        assert_eq!(tab_hint(tabs, "src/main.rs").as_deref(), Some("src"));
        assert_eq!(tab_hint(tabs, "ui/src/main.rs").as_deref(), Some("ui/src"));
        assert_eq!(tab_hint(tabs, "main.rs").as_deref(), Some("./"));
        assert_eq!(tab_hint(tabs, "Cargo.toml"), None);
    }

    #[test]
    fn moves_only_into_other_directories() {
        assert!(can_move_into("src/a.rs", ""));
        assert!(can_move_into("a.rs", "src"));
        assert!(can_move_into("src", "docs"));
        assert!(can_move_into("src", "src2"));
        // Ya está ahí.
        assert!(!can_move_into("a.rs", ""));
        assert!(!can_move_into("src/a.rs", "src"));
        // Dentro de sí misma.
        assert!(!can_move_into("src", "src"));
        assert!(!can_move_into("src", "src/sub"));
        assert!(!can_move_into("", "src"));
    }

    #[test]
    fn terminal_paths_are_quoted_only_when_needed() {
        let v = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(terminal_paths(&[]), "");
        assert_eq!(
            terminal_paths(&v(&[r"C:\repo\img.png", "/tmp/a.txt"])),
            r"C:\repo\img.png /tmp/a.txt "
        );
        assert_eq!(
            terminal_paths(&v(&[r"C:\Mis documentos\a b.png"])),
            r#""C:\Mis documentos\a b.png" "#
        );
        assert_eq!(
            terminal_paths(&v(&[r"\\srv\share\x y"])),
            r#""\\srv\share\x y" "#
        );
        assert_eq!(
            terminal_paths(&v(&["/home/a/it's here.md"])),
            r"'/home/a/it'\''s here.md' "
        );
    }

    #[test]
    fn feature_order_round_trips_and_skips_garbage() {
        assert_eq!(parse_feature_order("3\n1\nx\n3\n 7 \n"), [3, 1, 7]);
        assert_eq!(serialize_feature_order(&[3, 1]), "3\n1\n");
        assert_eq!(
            parse_feature_order(&serialize_feature_order(&[5, 2, 9])),
            [5, 2, 9]
        );
        assert!(parse_feature_order("").is_empty());
    }

    #[test]
    fn saved_order_applies_and_new_features_go_last() {
        // 2 ya no existe; 4 es nueva.
        assert_eq!(ordered_features(&[1, 3, 4], &[3, 2, 1]), [3, 1, 4]);
        assert_eq!(ordered_features(&[1, 2], &[]), [1, 2]);
        assert!(ordered_features(&[], &[1]).is_empty());
    }

    #[test]
    fn features_move_before_another_or_to_the_end() {
        let order = [1, 2, 3, 4];
        assert_eq!(move_feature_before(&order, 4, Some(2)), [1, 4, 2, 3]);
        assert_eq!(move_feature_before(&order, 1, Some(3)), [2, 1, 3, 4]);
        assert_eq!(move_feature_before(&order, 2, None), [1, 3, 4, 2]);
        assert_eq!(move_feature_before(&order, 2, Some(2)), order);
        assert_eq!(move_feature_before(&order, 9, Some(1)), order);
        // Un destino que no existe equivale al final.
        assert_eq!(move_feature_before(&order, 1, Some(9)), [2, 3, 4, 1]);
    }

    #[test]
    fn features_move_up_and_down_within_bounds() {
        let order = [1, 2, 3];
        assert_eq!(move_feature_by(&order, 2, -1), [2, 1, 3]);
        assert_eq!(move_feature_by(&order, 2, 1), [1, 3, 2]);
        assert_eq!(move_feature_by(&order, 1, -1), order);
        assert_eq!(move_feature_by(&order, 3, 5), order);
        assert_eq!(move_feature_by(&order, 9, 1), order);
    }

    #[test]
    fn parent_folder_of_unix_and_windows_paths() {
        assert_eq!(
            parent_folder("/Users/ana/code/gryphus"),
            Some("/Users/ana/code")
        );
        assert_eq!(
            parent_folder("/Users/ana/code/gryphus/"),
            Some("/Users/ana/code")
        );
        assert_eq!(parent_folder("/gryphus"), Some("/"));
        assert_eq!(parent_folder(r"C:\code\gryphus"), Some(r"C:\code"));
        assert_eq!(parent_folder(r"C:\gryphus"), Some(r"C:\"));
        assert_eq!(parent_folder("gryphus"), None);
    }

    #[test]
    fn child_path_keeps_the_separator_of_the_parent() {
        assert_eq!(
            child_path("/Users/ana/code", " app "),
            "/Users/ana/code/app"
        );
        assert_eq!(child_path("/Users/ana/code/", "app"), "/Users/ana/code/app");
        assert_eq!(child_path("/", "app"), "/app");
        assert_eq!(child_path(r"C:\code", "app"), r"C:\code\app");
        assert_eq!(child_path(r"C:\", "app"), r"C:\app");
        assert_eq!(child_path("C:/code", "app"), "C:/code/app");
    }
}
