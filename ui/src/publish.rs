//! Lógica pura del panel de publicación (vista Diff) y de las pestañas de la vista
//! Terminal: qué acción ofrecer con la branch, cómo contarlo y cómo explicar los
//! errores. Sin Leptos, para probarla con `cargo test -p gryphus-ui`.

use std::collections::{HashMap, HashSet};

use gryphus_ipc::{BranchDto, BranchStatusDto, PullRequestDto, PullRequestStateDto, TerminalDto};

/// Qué se sabe de la pull request de la branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrLookup {
    /// Aún no se ha preguntado (o se está preguntando).
    Unknown,
    None,
    Found(PullRequestDto),
    /// Sin `gh`, sin sesión o el repo no es de GitHub: se ofrece la web.
    Unavailable(String),
}

/// La acción principal de la tarjeta de la branch: una sola, la siguiente que tiene
/// sentido (publicar → subir → crear PR → ver PR → archivar).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchAction {
    /// HEAD desacoplado: no hay branch que publicar.
    Detached,
    /// El worktree está en la propia branch base.
    OnBase,
    /// Commits por publicar pero ningún remoto.
    NoRemote,
    /// La branch aún no está en el remoto.
    Publish,
    /// Hay commits por subir.
    Push { ahead: u32 },
    /// Publicada y sin pull request: crearla (en la app o, sin `gh`, en la web).
    CreatePr { in_app: bool },
    /// Pull request abierta (o en borrador).
    ViewPr { number: u64, draft: bool },
    /// Pull request fusionada: la feature se puede archivar.
    Merged { number: u64 },
    /// Nada nuevo respecto a la base.
    UpToDate,
}

pub fn branch_action(status: &BranchStatusDto, pr: &PrLookup) -> BranchAction {
    let Some(branch) = &status.branch else {
        return BranchAction::Detached;
    };
    if status.base.as_ref() == Some(branch) {
        return BranchAction::OnBase;
    }
    let has_commits = !status.commits.is_empty();
    if !status.has_remote {
        return if has_commits {
            BranchAction::NoRemote
        } else {
            BranchAction::UpToDate
        };
    }
    if status.upstream.is_none() {
        return if has_commits {
            BranchAction::Publish
        } else {
            BranchAction::UpToDate
        };
    }
    if status.ahead > 0 {
        return BranchAction::Push {
            ahead: status.ahead,
        };
    }
    match pr {
        PrLookup::Found(pr) => match pr.state {
            PullRequestStateDto::Open => {
                return BranchAction::ViewPr {
                    number: pr.number,
                    draft: false,
                }
            }
            PullRequestStateDto::Draft => {
                return BranchAction::ViewPr {
                    number: pr.number,
                    draft: true,
                }
            }
            PullRequestStateDto::Merged => return BranchAction::Merged { number: pr.number },
            // Cerrada sin fusionar: se puede abrir otra.
            PullRequestStateDto::Closed => {}
        },
        PrLookup::Unknown | PrLookup::None | PrLookup::Unavailable(_) => {}
    }
    if has_commits {
        BranchAction::CreatePr {
            in_app: !matches!(pr, PrLookup::Unavailable(_)),
        }
    } else {
        BranchAction::UpToDate
    }
}

/// Texto del botón de la acción; `None` si no hay botón (solo una explicación).
pub fn action_label(action: &BranchAction) -> Option<String> {
    match action {
        BranchAction::Publish => Some("Publicar rama".into()),
        BranchAction::Push { ahead } => Some(format!("Push ↑{ahead}")),
        BranchAction::CreatePr { in_app: true } => Some("Crear pull request".into()),
        BranchAction::CreatePr { in_app: false } => {
            Some("Abrir pull request en el navegador".into())
        }
        BranchAction::ViewPr { number, draft } => Some(if *draft {
            format!("Ver PR #{number} (borrador) ↗")
        } else {
            format!("Ver PR #{number} ↗")
        }),
        BranchAction::Merged { .. } => Some("Archivar feature".into()),
        BranchAction::Detached
        | BranchAction::OnBase
        | BranchAction::NoRemote
        | BranchAction::UpToDate => None,
    }
}

/// Explicación bajo la acción (o en lugar del botón).
pub fn action_hint(action: &BranchAction, status: &BranchStatusDto) -> Option<String> {
    let base = status.base.as_deref().unwrap_or("la base");
    match action {
        BranchAction::Detached => Some("HEAD desacoplado: crea una rama para publicar.".into()),
        BranchAction::OnBase => Some(format!("Estás en {base}: los cambios se publican desde una feature.")),
        BranchAction::NoRemote => Some("El repositorio no tiene remoto: añade uno (git remote add origin <url>) para publicar.".into()),
        BranchAction::Publish => Some("Sube la rama al remoto para poder abrir una pull request.".into()),
        BranchAction::Push { .. } => None,
        BranchAction::CreatePr { in_app: true } => None,
        BranchAction::CreatePr { in_app: false } => {
            Some("Instala la CLI de GitHub (gh) e inicia sesión para crearla desde aquí.".into())
        }
        BranchAction::ViewPr { .. } => None,
        BranchAction::Merged { number } => Some(format!(
            "PR #{number} fusionada. Archivar borra el worktree; la rama se conserva."
        )),
        BranchAction::UpToDate => Some(format!("Sin commits nuevos respecto a {base}.")),
    }
}

/// Estado respecto al remoto: `Sin publicar`, `↑2 por subir`, `Al día con origin/x`…
pub fn sync_text(status: &BranchStatusDto) -> String {
    if status.branch.is_none() {
        return "HEAD desacoplado".into();
    }
    let Some(upstream) = &status.upstream else {
        return if status.has_remote {
            "Sin publicar".into()
        } else {
            "Sin remoto".into()
        };
    };
    match (status.ahead, status.behind) {
        (0, 0) => format!("Al día con {upstream}"),
        (a, 0) => format!("↑{a} por subir"),
        (0, b) => format!("↓{b} por traer de {upstream}"),
        (a, b) => format!("↑{a} por subir · ↓{b} por traer"),
    }
}

/// Número de commits de la branch (el backend manda como mucho `limit`).
pub fn commit_count_label(count: usize, limit: usize) -> String {
    if count >= limit {
        format!("{limit}+")
    } else {
        count.to_string()
    }
}

/// Rutas para el commit: `None` si van todas (más simple y sin límite de longitud),
/// o las marcadas. Vacío si no hay ninguna marcada.
pub fn commit_paths(all: &[String], excluded: &HashSet<String>) -> Option<Vec<String>> {
    if all.iter().all(|p| !excluded.contains(p)) {
        return None;
    }
    Some(
        all.iter()
            .filter(|p| !excluded.contains(*p))
            .cloned()
            .collect(),
    )
}

/// Cuántas de `all` están marcadas.
pub fn selected_count(all: &[String], excluded: &HashSet<String>) -> usize {
    all.iter().filter(|p| !excluded.contains(*p)).count()
}

/// `Commit (3)` o `Commit` si van todas.
pub fn commit_button_label(selected: usize, total: usize) -> String {
    if selected == total {
        "Commit".into()
    } else {
        format!("Commit ({selected})")
    }
}

/// Mensaje claro para un fallo de commit, push o pull request (con el detalle de
/// git o `gh` cuando ayuda a resolverlo).
pub fn friendly_error(code: &str, message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("please tell me who you are") || lower.contains("empty ident") {
        return "Git no sabe quién eres. Configura tu nombre y correo:\n\
                git config --global user.name \"Tu nombre\"\n\
                git config --global user.email tu@correo"
            .into();
    }
    match code {
        "CONFLICT" if lower.contains("rejected") || lower.contains("fetch first") || lower.contains("non-fast-forward") => {
            "El remoto tiene commits que aquí no están. Trae los cambios (git pull) y vuelve a intentarlo.".into()
        }
        "CONFLICT" if lower.contains("no commits between") => {
            "La rama no tiene commits respecto a la base: no hay nada que fusionar.".into()
        }
        "CONFLICT" => "No hay cambios que commitear entre los archivos marcados.".into(),
        "PERMISSION_DENIED" if lower.contains("gh auth login") || lower.contains("github cli") => {
            "Inicia sesión en la CLI de GitHub: ejecuta gh auth login en una terminal.".into()
        }
        "PERMISSION_DENIED" => format!("El remoto rechazó las credenciales.\n{}", message.trim()),
        "ALREADY_EXISTS" => "Ya existe una pull request abierta para esta rama.".into(),
        "UNAVAILABLE" => format!("No se pudo contactar con el remoto.\n{}", message.trim()),
        // Hooks (pre-commit, commit-msg…) y demás: su salida explica el motivo.
        _ => message.trim().to_owned(),
    }
}

/// Ramas que se pueden elegir como base: la actual (`base`) primero y luego las
/// locales en orden alfabético, sin la del worktree.
pub fn base_options(
    branches: &[BranchDto],
    current: Option<&str>,
    base: Option<&str>,
) -> Vec<String> {
    let mut names: Vec<String> = branches
        .iter()
        .filter(|b| {
            !b.is_remote && Some(b.name.as_str()) != current && Some(b.name.as_str()) != base
        })
        .map(|b| b.name.clone())
        .collect();
    names.sort();
    names.dedup();
    if let Some(base) = base.filter(|b| Some(*b) != current) {
        names.insert(0, base.to_owned());
    }
    names
}

/// Casilla de una carpeta del árbol del diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    All,
    Some,
    None,
}

/// Archivos de `all` dentro de `dir` (a cualquier profundidad).
pub fn paths_under<'a>(all: &'a [String], dir: &str) -> Vec<&'a String> {
    let prefix = format!("{}/", dir.trim_end_matches('/'));
    all.iter().filter(|p| p.starts_with(&prefix)).collect()
}

/// Estado de la casilla de una carpeta según sus archivos marcados.
pub fn dir_check(all: &[String], excluded: &HashSet<String>, dir: &str) -> Check {
    let under = paths_under(all, dir);
    let out = under.iter().filter(|p| excluded.contains(**p)).count();
    match out {
        0 => Check::All,
        n if n == under.len() => Check::None,
        _ => Check::Some,
    }
}

/// Marca o desmarca todos los archivos de la carpeta.
pub fn toggle_dir(all: &[String], excluded: &mut HashSet<String>, dir: &str) {
    let include = dir_check(all, excluded, dir) != Check::All;
    for p in paths_under(all, dir) {
        if include {
            excluded.remove(p);
        } else {
            excluded.insert(p.clone());
        }
    }
}

/// Títulos de las pestañas de terminal: el nombre de la consola y, si hay varias
/// iguales en el mismo worktree, su número (`zsh`, `zsh 2`…).
pub fn terminal_titles(terminals: &[TerminalDto]) -> Vec<String> {
    let mut seen: HashMap<(&str, u64), usize> = HashMap::new();
    terminals
        .iter()
        .map(|t| {
            let n = seen.entry((t.name.as_str(), t.worktree)).or_insert(0);
            *n += 1;
            if *n == 1 {
                t.name.clone()
            } else {
                format!("{} {n}", t.name)
            }
        })
        .collect()
}

/// Terminal a mostrar: la pedida si sigue abierta; si no, la última del worktree
/// activo; si no, la última abierta.
pub fn pick_terminal(
    terminals: &[TerminalDto],
    wanted: Option<u64>,
    worktree: Option<u64>,
) -> Option<u64> {
    if let Some(id) = wanted.filter(|id| terminals.iter().any(|t| t.id == *id)) {
        return Some(id);
    }
    terminals
        .iter()
        .rev()
        .find(|t| Some(t.worktree) == worktree)
        .or(terminals.last())
        .map(|t| t.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryphus_ipc::{CommitDto, TerminalStatusDto};

    fn status() -> BranchStatusDto {
        BranchStatusDto {
            branch: Some("feat/login".into()),
            upstream: Some("origin/feat/login".into()),
            ahead: 0,
            behind: 0,
            base: Some("main".into()),
            commits: vec![CommitDto {
                oid: "abc1234".into(),
                subject: "feat: login".into(),
            }],
            has_remote: true,
            compare_url: Some("https://github.com/a/b/compare/main...feat/login?expand=1".into()),
            suggested_title: "feat: login".into(),
            suggested_body: String::new(),
        }
    }

    fn pr(state: PullRequestStateDto) -> PrLookup {
        PrLookup::Found(PullRequestDto {
            number: 12,
            url: "https://github.com/a/b/pull/12".into(),
            title: "t".into(),
            state,
            base: "main".into(),
        })
    }

    #[test]
    fn the_action_follows_the_branch_lifecycle() {
        let mut s = status();
        s.upstream = None;
        assert_eq!(branch_action(&s, &PrLookup::None), BranchAction::Publish);
        s.upstream = Some("origin/feat/login".into());
        s.ahead = 2;
        assert_eq!(
            branch_action(&s, &pr(PullRequestStateDto::Open)),
            BranchAction::Push { ahead: 2 },
            "subir va antes que ver la PR"
        );
        s.ahead = 0;
        assert_eq!(
            branch_action(&s, &PrLookup::None),
            BranchAction::CreatePr { in_app: true }
        );
        assert_eq!(
            branch_action(&s, &PrLookup::Unknown),
            BranchAction::CreatePr { in_app: true }
        );
        assert_eq!(
            branch_action(&s, &PrLookup::Unavailable("sin gh".into())),
            BranchAction::CreatePr { in_app: false }
        );
        assert_eq!(
            branch_action(&s, &pr(PullRequestStateDto::Draft)),
            BranchAction::ViewPr {
                number: 12,
                draft: true
            }
        );
        assert_eq!(
            branch_action(&s, &pr(PullRequestStateDto::Merged)),
            BranchAction::Merged { number: 12 }
        );
        assert_eq!(
            branch_action(&s, &pr(PullRequestStateDto::Closed)),
            BranchAction::CreatePr { in_app: true },
            "cerrada sin fusionar: se puede abrir otra"
        );
    }

    #[test]
    fn edge_cases_explain_instead_of_offering_a_button() {
        let mut s = status();
        s.branch = None;
        assert_eq!(branch_action(&s, &PrLookup::None), BranchAction::Detached);
        let mut s = status();
        s.branch = Some("main".into());
        assert_eq!(branch_action(&s, &PrLookup::None), BranchAction::OnBase);
        let mut s = status();
        s.has_remote = false;
        s.upstream = None;
        assert_eq!(branch_action(&s, &PrLookup::None), BranchAction::NoRemote);
        s.commits.clear();
        assert_eq!(branch_action(&s, &PrLookup::None), BranchAction::UpToDate);
        let mut s = status();
        s.commits.clear();
        assert_eq!(branch_action(&s, &PrLookup::None), BranchAction::UpToDate);
        s.upstream = None;
        assert_eq!(
            branch_action(&s, &PrLookup::None),
            BranchAction::UpToDate,
            "sin commits no hay nada que publicar"
        );
        for a in [
            BranchAction::Detached,
            BranchAction::OnBase,
            BranchAction::NoRemote,
            BranchAction::UpToDate,
        ] {
            assert_eq!(action_label(&a), None);
            assert!(action_hint(&a, &status()).is_some(), "{a:?}");
        }
    }

    #[test]
    fn labels_and_hints() {
        let s = status();
        assert_eq!(
            action_label(&BranchAction::Push { ahead: 3 }).unwrap(),
            "Push ↑3"
        );
        assert_eq!(
            action_label(&BranchAction::ViewPr {
                number: 7,
                draft: false
            })
            .unwrap(),
            "Ver PR #7 ↗"
        );
        assert_eq!(
            action_hint(&BranchAction::UpToDate, &s).unwrap(),
            "Sin commits nuevos respecto a main."
        );
        assert!(action_hint(&BranchAction::Merged { number: 4 }, &s)
            .unwrap()
            .contains("la rama se conserva"));
        assert!(action_hint(&BranchAction::CreatePr { in_app: false }, &s)
            .unwrap()
            .contains("gh"));
    }

    #[test]
    fn sync_text_covers_every_state() {
        let mut s = status();
        assert_eq!(sync_text(&s), "Al día con origin/feat/login");
        s.ahead = 2;
        assert_eq!(sync_text(&s), "↑2 por subir");
        s.behind = 1;
        assert_eq!(sync_text(&s), "↑2 por subir · ↓1 por traer");
        s.ahead = 0;
        assert_eq!(sync_text(&s), "↓1 por traer de origin/feat/login");
        s.upstream = None;
        assert_eq!(sync_text(&s), "Sin publicar");
        s.has_remote = false;
        assert_eq!(sync_text(&s), "Sin remoto");
        s.branch = None;
        assert_eq!(sync_text(&s), "HEAD desacoplado");
    }

    #[test]
    fn selection_sends_all_or_only_the_checked_paths() {
        let all: Vec<String> = ["a", "b", "c"].iter().map(|s| (*s).to_owned()).collect();
        let none = HashSet::new();
        assert_eq!(commit_paths(&all, &none), None);
        assert_eq!(selected_count(&all, &none), 3);
        assert_eq!(commit_button_label(3, 3), "Commit");
        // Rutas excluidas que ya no están en el diff no cuentan.
        let gone: HashSet<String> = ["zz".to_owned()].into();
        assert_eq!(commit_paths(&all, &gone), None);
        let ex: HashSet<String> = ["b".to_owned()].into();
        assert_eq!(commit_paths(&all, &ex), Some(vec!["a".into(), "c".into()]));
        assert_eq!(selected_count(&all, &ex), 2);
        assert_eq!(commit_button_label(2, 3), "Commit (2)");
        let every: HashSet<String> = all.iter().cloned().collect();
        assert_eq!(commit_paths(&all, &every), Some(Vec::new()));
        assert_eq!(commit_count_label(3, 20), "3");
        assert_eq!(commit_count_label(20, 20), "20+");
    }

    #[test]
    fn errors_say_what_to_do() {
        assert!(friendly_error(
            "INVALID_INPUT",
            "Author identity unknown\n*** Please tell me who you are."
        )
        .contains("git config --global user.email"));
        assert!(
            friendly_error("CONFLICT", "! [rejected] feat/x -> feat/x (fetch first)")
                .contains("git pull")
        );
        assert!(friendly_error("CONFLICT", "nothing to commit").contains("No hay cambios"));
        assert!(
            friendly_error("PERMISSION_DENIED", "please run:  gh auth login")
                .contains("gh auth login")
        );
        assert!(friendly_error("ALREADY_EXISTS", "x").contains("Ya existe"));
        assert_eq!(
            friendly_error("IO", "  hook pre-commit: lint falló  \n"),
            "hook pre-commit: lint falló"
        );
    }

    fn branch(name: &str, is_remote: bool) -> BranchDto {
        BranchDto {
            name: name.into(),
            is_remote,
            upstream: None,
            ahead: 0,
            behind: 0,
            checked_out: false,
        }
    }

    #[test]
    fn base_options_put_the_base_first_and_skip_the_current_branch() {
        let branches = [
            branch("main", false),
            branch("feat/x", false),
            branch("develop", false),
            branch("origin/main", true),
        ];
        assert_eq!(
            base_options(&branches, Some("feat/x"), Some("main")),
            ["main", "develop"]
        );
        assert_eq!(
            base_options(&branches, Some("feat/x"), Some("release")),
            ["release", "develop", "main"],
            "una base solo remota también aparece"
        );
        assert_eq!(
            base_options(&branches, Some("main"), Some("main")),
            ["develop", "feat/x"]
        );
    }

    #[test]
    fn folder_checkboxes_follow_their_files() {
        let all: Vec<String> = ["src/a.rs", "src/ui/b.rs", "srcx/c.rs", "d.md"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(
            paths_under(&all, "src").len(),
            2,
            "srcx no está dentro de src"
        );
        let mut ex = HashSet::new();
        assert_eq!(dir_check(&all, &ex, "src"), Check::All);
        ex.insert("src/ui/b.rs".to_owned());
        assert_eq!(dir_check(&all, &ex, "src"), Check::Some);
        assert_eq!(dir_check(&all, &ex, "src/ui"), Check::None);
        toggle_dir(&all, &mut ex, "src");
        assert_eq!(dir_check(&all, &ex, "src"), Check::All, "parcial → todo");
        toggle_dir(&all, &mut ex, "src");
        assert_eq!(dir_check(&all, &ex, "src"), Check::None);
        assert!(!ex.contains("srcx/c.rs"));
    }

    fn term(id: u64, worktree: u64, name: &str) -> TerminalDto {
        TerminalDto {
            id,
            worktree,
            name: name.into(),
            status: TerminalStatusDto::Running,
        }
    }

    #[test]
    fn terminal_titles_number_repeated_shells_per_worktree() {
        let ts = [
            term(1, 1, "zsh"),
            term(2, 1, "bash"),
            term(3, 1, "zsh"),
            term(4, 2, "zsh"),
            term(5, 1, "zsh"),
        ];
        assert_eq!(
            terminal_titles(&ts),
            ["zsh", "bash", "zsh 2", "zsh", "zsh 3"]
        );
    }

    #[test]
    fn picks_the_wanted_terminal_or_the_last_of_the_worktree() {
        let ts = [term(1, 1, "zsh"), term(2, 2, "zsh"), term(3, 1, "bash")];
        assert_eq!(pick_terminal(&ts, Some(2), Some(1)), Some(2));
        assert_eq!(pick_terminal(&ts, Some(9), Some(1)), Some(3), "cerrada");
        assert_eq!(pick_terminal(&ts, None, Some(2)), Some(2));
        assert_eq!(
            pick_terminal(&ts, None, Some(7)),
            Some(3),
            "la última abierta"
        );
        assert_eq!(pick_terminal(&[], Some(1), Some(1)), None);
    }
}
