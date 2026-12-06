//! Crear un proyecto nuevo: una carpeta con un repositorio git listo para features.

use std::path::{Path, PathBuf};

use gryphus_core::ports::{GitPort, PortError, PortErrorKind};
use gryphus_core::NameError;

use crate::error::AppResult;

/// Longitud máxima del nombre de la carpeta (bytes; el límite habitual de un componente).
pub const PROJECT_NAME_MAX: usize = 255;

/// Valida el nombre de la carpeta de un proyecto nuevo y lo devuelve sin espacios
/// alrededor. Más permisivo que un nombre de feature (admite espacios y no ASCII),
/// pero válido como carpeta en Windows, macOS y Linux.
pub fn project_dir_name(raw: &str) -> Result<&str, NameError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.len() > PROJECT_NAME_MAX {
        return Err(NameError::TooLong {
            max: PROJECT_NAME_MAX,
        });
    }
    if let Some(c) = name.chars().find(|c| {
        c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
    }) {
        return Err(NameError::InvalidChar(c));
    }
    if name == "." || name == ".." {
        return Err(NameError::InvalidFormat("no puede ser '.' ni '..'"));
    }
    if name.ends_with('.') {
        return Err(NameError::InvalidFormat("no puede terminar en '.'"));
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or(&lower).trim_end();
    let reserved = matches!(stem, "con" | "prn" | "aux" | "nul")
        || ((stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.len() == 4
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if reserved {
        return Err(NameError::InvalidFormat(
            "es un nombre reservado de Windows (con, nul, com1…)",
        ));
    }
    Ok(name)
}

/// Crea la carpeta `name` dentro de `parent` como repositorio git con un commit
/// inicial y devuelve su ruta. No toca nada si la carpeta ya existe con contenido.
pub fn create_project(git: &dyn GitPort, parent: &Path, name: &str) -> AppResult<PathBuf> {
    let name = project_dir_name(name)?;
    if !parent.is_absolute() {
        return Err(PortError::new(
            PortErrorKind::InvalidInput,
            "la ubicación debe ser una ruta absoluta",
        )
        .into());
    }
    let dir = parent.join(name);
    git.init_repo(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppError;
    use gryphus_core::DomainError;
    use gryphus_testkit::fakes::FakeGit;

    #[test]
    fn accepts_spaces_unicode_and_dots_inside() {
        assert_eq!(project_dir_name("  mi app  "), Ok("mi app"));
        assert_eq!(project_dir_name("ñandú.v2"), Ok("ñandú.v2"));
        assert_eq!(project_dir_name(".dotfiles"), Ok(".dotfiles"));
        assert_eq!(project_dir_name("console"), Ok("console"));
        assert_eq!(project_dir_name("com10"), Ok("com10"));
    }

    #[test]
    fn rejects_names_that_are_not_a_single_valid_folder() {
        assert_eq!(project_dir_name("   "), Err(NameError::Empty));
        assert_eq!(
            project_dir_name(&"a".repeat(PROJECT_NAME_MAX + 1)),
            Err(NameError::TooLong {
                max: PROJECT_NAME_MAX
            })
        );
        for (raw, c) in [
            ("a/b", '/'),
            ("a\\b", '\\'),
            ("a:b", ':'),
            ("a*", '*'),
            ("a\tb", '\t'),
        ] {
            assert_eq!(
                project_dir_name(raw),
                Err(NameError::InvalidChar(c)),
                "{raw}"
            );
        }
        for raw in [".", "..", "app.", "CON", "nul.txt", "Com1", "lpt9"] {
            assert!(
                matches!(project_dir_name(raw), Err(NameError::InvalidFormat(_))),
                "{raw}"
            );
        }
    }

    fn absolute(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    #[test]
    fn creates_the_repo_inside_the_parent() {
        let git = FakeGit::new(absolute("existente"));
        let parent = absolute("proyectos");
        let dir = create_project(&git, &parent, " nuevo ").unwrap();
        assert_eq!(dir, parent.join("nuevo"));
        // La misma carpeta otra vez ya no está vacía.
        let again = create_project(&git, &parent, "nuevo").unwrap_err();
        assert_eq!(again.code(), "ALREADY_EXISTS");
    }

    #[test]
    fn validates_before_touching_git() {
        let git = FakeGit::new(absolute("existente"));
        let err = create_project(&git, &absolute("p"), "a/b").unwrap_err();
        assert_eq!(
            err,
            AppError::Domain(DomainError::InvalidName(NameError::InvalidChar('/')))
        );
        let err = create_project(&git, Path::new("relativa"), "app").unwrap_err();
        assert_eq!(err.code(), "INVALID_INPUT");
        // Nada se creó: el nombre sigue libre.
        create_project(&git, &absolute("p"), "a").unwrap();
    }
}
