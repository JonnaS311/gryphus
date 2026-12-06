//! Abrir enlaces web en el navegador del sistema (los de la terminal de un agente).
//!
//! La URL viene de la salida de un agente: solo se abren `http` y `https`, para que
//! no pueda lanzar otros esquemas (`file:`, protocolos de otras apps…). Nunca pasa
//! por un shell.
//!
//! - macOS: `open <url>`.
//! - Windows: `explorer <url>` (no `cmd /c start`, que interpretaría `&` y `^`).
//! - Linux/BSD: `xdg-open <url>`.

use std::io;
use std::process::Command;

/// Longitud máxima aceptada: ninguna URL legítima de la terminal se acerca.
const MAX_LEN: usize = 8 * 1024;

/// Por qué no se abre un enlace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejected {
    Empty,
    TooLong,
    /// Espacios, caracteres de control o comillas.
    InvalidChars,
    NotWeb,
    NoHost,
}

impl Rejected {
    pub fn message(self) -> &'static str {
        match self {
            Rejected::Empty => "el enlace está vacío",
            Rejected::TooLong => "el enlace es demasiado largo",
            Rejected::InvalidChars => "el enlace tiene espacios o caracteres no válidos",
            Rejected::NotWeb => "solo se abren enlaces http y https",
            Rejected::NoHost => "al enlace le falta el servidor",
        }
    }
}

/// La URL (sin espacios alrededor) si es un enlace web que se puede abrir.
pub fn checked(raw: &str) -> Result<&str, Rejected> {
    let url = raw.trim();
    if url.is_empty() {
        return Err(Rejected::Empty);
    }
    if url.len() > MAX_LEN {
        return Err(Rejected::TooLong);
    }
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '"')
    {
        return Err(Rejected::InvalidChars);
    }
    let rest = ["https://", "http://"]
        .iter()
        .find_map(|scheme| {
            url.get(..scheme.len())
                .filter(|s| s.eq_ignore_ascii_case(scheme))
                .map(|_| &url[scheme.len()..])
        })
        .ok_or(Rejected::NotWeb)?;
    // `usuario@servidor:puerto` hasta la ruta, la consulta o el fragmento.
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    if host.is_empty() || host.starts_with(':') {
        return Err(Rejected::NoHost);
    }
    Ok(url)
}

/// Abre `url` (ya validada con [`checked`]) en el navegador por defecto.
pub fn open(url: &str) -> io::Result<()> {
    imp::open(url)
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    pub fn open(url: &str) -> io::Result<()> {
        let status = Command::new("open").arg(url).status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("`open` terminó con {status}")))
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;

    pub fn open(url: &str) -> io::Result<()> {
        // `explorer` devuelve 1 aunque funcione: no se espera su código de salida.
        Command::new("explorer").arg(url).spawn().map(drop)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::*;

    pub fn open(url: &str) -> io::Result<()> {
        // `xdg-open` puede quedarse esperando al navegador: se recoge en otro hilo
        // para no dejar un proceso zombi.
        let mut child = Command::new("xdg-open").arg(url).spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_links_are_accepted() {
        for url in [
            "https://github.com/org/repo/pull/123",
            "http://localhost:3000/a?b=1&c=2#x",
            "HTTPS://EXAMPLE.COM",
            "https://user:pass@example.com:8443/x",
            "http://[::1]:8080/",
            "https://ejemplo.co/ñandú?q=á",
        ] {
            assert_eq!(checked(url), Ok(url), "{url}");
        }
        assert_eq!(
            checked("  https://example.com/x\n"),
            Ok("https://example.com/x"),
            "sin espacios alrededor"
        );
    }

    #[test]
    fn other_schemes_are_rejected() {
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "mailto:a@b.c",
            "vscode://file/x",
            "ftp://example.com",
            "httpx://example.com",
            "//example.com",
            "example.com",
        ] {
            assert_eq!(checked(url), Err(Rejected::NotWeb), "{url}");
        }
    }

    #[test]
    fn links_without_host_are_rejected() {
        for url in [
            "https://",
            "http:///ruta",
            "https://?q=1",
            "https://#x",
            "https://user@",
            "https://:8080/",
        ] {
            assert_eq!(checked(url), Err(Rejected::NoHost), "{url}");
        }
    }

    #[test]
    fn empty_long_and_odd_characters_are_rejected() {
        assert_eq!(checked(""), Err(Rejected::Empty));
        assert_eq!(checked("   "), Err(Rejected::Empty));
        let long = format!("https://example.com/{}", "a".repeat(MAX_LEN));
        assert_eq!(checked(&long), Err(Rejected::TooLong));
        for url in [
            "https://example.com/a b",
            "https://example.com/\u{7}",
            "https://example.com/\"x\"",
            "https://example.com/a\tb",
            "https://exa\u{0}mple.com",
        ] {
            assert_eq!(checked(url), Err(Rejected::InvalidChars), "{url:?}");
        }
    }

    #[test]
    fn every_rejection_has_a_message() {
        for r in [
            Rejected::Empty,
            Rejected::TooLong,
            Rejected::InvalidChars,
            Rejected::NotWeb,
            Rejected::NoHost,
        ] {
            assert!(!r.message().is_empty());
        }
    }
}
