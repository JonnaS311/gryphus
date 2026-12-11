//! Terminales del sistema instaladas: qué se puede abrir con el "+" de la vista
//! Terminal. Cada SO tiene las suyas; la detección es pura sobre un
//! [`ShellProbe`] (el sistema real o uno falso en las pruebas), así que la de
//! Windows se prueba también en macOS y Linux.

use std::path::Path;

/// Una terminal que se puede abrir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    /// Estable entre detecciones: `zsh`, `pwsh`, `wsl:Ubuntu`…
    pub id: String,
    /// Nombre visible.
    pub name: String,
    /// Ruta absoluta del ejecutable.
    pub program: String,
    pub args: Vec<String>,
    /// La del usuario (`$SHELL`) o la recomendada del SO. Como mucho una.
    pub is_default: bool,
}

/// Lo que la detección consulta del sistema.
pub trait ShellProbe {
    fn env(&self, key: &str) -> Option<String>;
    fn is_file(&self, path: &str) -> bool;
    fn read_to_string(&self, path: &str) -> Option<String>;
    /// Distribuciones de WSL registradas (solo Windows).
    fn wsl_distros(&self) -> Vec<String>;
}

/// El sistema real.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemProbe;

impl ShellProbe for SystemProbe {
    fn env(&self, key: &str) -> Option<String> {
        std::env::var(key).ok().filter(|v| !v.is_empty())
    }

    fn is_file(&self, path: &str) -> bool {
        Path::new(path).is_file()
    }

    fn read_to_string(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    fn wsl_distros(&self) -> Vec<String> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let out = std::process::Command::new("reg")
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss",
                    "/s",
                    "/v",
                    "DistributionName",
                ])
                .stdin(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    parse_wsl_registry(&String::from_utf8_lossy(&o.stdout))
                }
                _ => Vec::new(),
            }
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }
}

/// Shells de Unix que se ofrecen, en orden: los habituales primero. Lo que no está
/// aquí (`git-shell`, `tmux`, `screen`, `nologin`…) no es una terminal interactiva.
const UNIX_SHELLS: &[(&str, &str)] = &[
    ("zsh", "zsh"),
    ("bash", "bash"),
    ("fish", "fish"),
    ("nu", "Nushell"),
    ("pwsh", "PowerShell"),
    ("xonsh", "xonsh"),
    ("elvish", "Elvish"),
    ("sh", "sh"),
    ("dash", "dash"),
    ("ksh", "ksh"),
    ("mksh", "mksh"),
    ("tcsh", "tcsh"),
    ("csh", "csh"),
];

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Busca `name` en los directorios de `PATH`.
fn which(probe: &dyn ShellProbe, name: &str, separator: char, dir_sep: char) -> Option<String> {
    let path = probe.env("PATH")?;
    path.split(separator)
        .map(|d| d.trim().trim_end_matches(['/', '\\']))
        .filter(|d| !d.is_empty())
        .map(|d| format!("{d}{dir_sep}{name}"))
        .find(|candidate| probe.is_file(candidate))
}

/// Rutas de `/etc/shells` (sin comentarios).
pub fn parse_etc_shells(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| l.starts_with('/'))
        .map(str::to_owned)
        .collect()
}

/// Detección en Unix. `login`: se abren como shell de login (`-l`), como hace
/// Terminal.app en macOS; en Linux los emuladores abren shells normales.
pub fn unix_shells(probe: &dyn ShellProbe, login: bool) -> Vec<Shell> {
    let listed = probe
        .read_to_string("/etc/shells")
        .map(|t| parse_etc_shells(&t))
        .unwrap_or_default();
    let user = probe.env("SHELL").filter(|s| probe.is_file(s));
    let user_name = user.as_deref().map(basename);

    let mut shells: Vec<Shell> = UNIX_SHELLS
        .iter()
        .filter_map(|&(id, name)| {
            let program = match (&user, user_name) {
                (Some(path), Some(n)) if n == id => Some(path.clone()),
                _ => listed
                    .iter()
                    .find(|p| basename(p) == id && probe.is_file(p))
                    .cloned()
                    .or_else(|| which(probe, id, ':', '/')),
            }?;
            let args = if !login {
                Vec::new()
            } else if id == "pwsh" {
                vec!["-Login".to_owned(), "-NoLogo".to_owned()]
            } else {
                vec!["-l".to_owned()]
            };
            Some(Shell {
                id: id.to_owned(),
                name: name.to_owned(),
                program,
                args,
                is_default: user_name == Some(id),
            })
        })
        .collect();
    // El del usuario va primero; sin `$SHELL` (raro), el primero de la lista.
    shells.sort_by_key(|s| !s.is_default);
    if let Some(first) = shells.first_mut() {
        first.is_default = true;
    }
    shells
}

/// `reg query …\Lxss /s /v DistributionName`: una línea `DistributionName REG_SZ <nombre>`
/// por distribución. Las internas de Docker Desktop no son terminales.
pub fn parse_wsl_registry(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let (_, value) = line.split_once("REG_SZ")?;
            line.trim_start()
                .starts_with("DistributionName")
                .then(|| value.trim().to_owned())
        })
        .filter(|name| !name.is_empty() && !name.starts_with("docker-desktop"))
        .collect()
}

/// Detección en Windows: PowerShell 7, Windows PowerShell, Símbolo del sistema,
/// Git Bash, cada distribución de WSL y Nushell, si están.
pub fn windows_shells(probe: &dyn ShellProbe) -> Vec<Shell> {
    let system_root = probe
        .env("SystemRoot")
        .unwrap_or_else(|| r"C:\Windows".to_owned());
    let system32 = format!(r"{system_root}\System32");
    let program_files = probe
        .env("ProgramFiles")
        .unwrap_or_else(|| r"C:\Program Files".to_owned());
    let first_file = |candidates: Vec<Option<String>>| {
        candidates.into_iter().flatten().find(|c| probe.is_file(c))
    };
    let shell = |id: &str, name: &str, program: String, args: &[&str]| Shell {
        id: id.to_owned(),
        name: name.to_owned(),
        program,
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        is_default: false,
    };
    let mut shells = Vec::new();

    if let Some(p) = first_file(vec![
        which(probe, "pwsh.exe", ';', '\\'),
        Some(format!(r"{program_files}\PowerShell\7\pwsh.exe")),
    ]) {
        shells.push(shell("pwsh", "PowerShell", p, &["-NoLogo"]));
    }
    if let Some(p) = first_file(vec![Some(format!(
        r"{system32}\WindowsPowerShell\v1.0\powershell.exe"
    ))]) {
        shells.push(shell("powershell", "Windows PowerShell", p, &["-NoLogo"]));
    }
    if let Some(p) = first_file(vec![
        probe.env("ComSpec"),
        Some(format!(r"{system32}\cmd.exe")),
    ]) {
        shells.push(shell("cmd", "Símbolo del sistema", p, &[]));
    }
    // Git for Windows: junto al `git.exe` del PATH (`…\Git\cmd\git.exe`) o donde
    // lo deja el instalador.
    let next_to_git = which(probe, "git.exe", ';', '\\').and_then(|git| {
        let cmd_dir = git.rsplit_once('\\')?.0;
        let git_root = cmd_dir.rsplit_once('\\')?.0;
        Some(format!(r"{git_root}\bin\bash.exe"))
    });
    if let Some(p) = first_file(vec![
        next_to_git,
        Some(format!(r"{program_files}\Git\bin\bash.exe")),
        probe
            .env("ProgramFiles(x86)")
            .map(|d| format!(r"{d}\Git\bin\bash.exe")),
        probe
            .env("LOCALAPPDATA")
            .map(|d| format!(r"{d}\Programs\Git\bin\bash.exe")),
    ]) {
        shells.push(shell("git-bash", "Git Bash", p, &["--login", "-i"]));
    }
    let wsl = format!(r"{system32}\wsl.exe");
    if probe.is_file(&wsl) {
        for distro in probe.wsl_distros() {
            shells.push(Shell {
                id: format!("wsl:{distro}"),
                name: format!("WSL · {distro}"),
                program: wsl.clone(),
                args: vec!["-d".to_owned(), distro],
                is_default: false,
            });
        }
    }
    if let Some(p) = which(probe, "nu.exe", ';', '\\') {
        shells.push(shell("nu", "Nushell", p, &[]));
    }
    if let Some(first) = shells.first_mut() {
        first.is_default = true;
    }
    shells
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[derive(Default)]
    struct FakeProbe {
        env: HashMap<String, String>,
        files: HashSet<String>,
        texts: HashMap<String, String>,
        wsl: Vec<String>,
    }

    impl FakeProbe {
        fn env(mut self, k: &str, v: &str) -> Self {
            self.env.insert(k.into(), v.into());
            self
        }
        fn files(mut self, paths: &[&str]) -> Self {
            self.files.extend(paths.iter().map(|p| (*p).to_owned()));
            self
        }
        fn text(mut self, path: &str, text: &str) -> Self {
            self.texts.insert(path.into(), text.into());
            self
        }
    }

    impl ShellProbe for FakeProbe {
        fn env(&self, key: &str) -> Option<String> {
            self.env.get(key).cloned()
        }
        fn is_file(&self, path: &str) -> bool {
            self.files.contains(path)
        }
        fn read_to_string(&self, path: &str) -> Option<String> {
            self.texts.get(path).cloned()
        }
        fn wsl_distros(&self) -> Vec<String> {
            self.wsl.clone()
        }
    }

    fn ids(shells: &[Shell]) -> Vec<&str> {
        shells.iter().map(|s| s.id.as_str()).collect()
    }

    const MAC_ETC_SHELLS: &str = "# List of acceptable shells for chpass(1).\n\
        # Ftpd will not allow users to connect who are not using\n\n\
        /bin/bash\n/bin/csh\n/bin/dash\n/bin/ksh\n/bin/sh\n/bin/tcsh\n/bin/zsh\n";

    #[test]
    fn etc_shells_ignores_comments_and_blank_lines() {
        assert_eq!(
            parse_etc_shells("# x\n\n/bin/sh\n  /usr/bin/fish # comentario\nnologin\n"),
            ["/bin/sh", "/usr/bin/fish"]
        );
    }

    #[test]
    fn macos_lists_installed_shells_with_the_users_first_as_login_shells() {
        let probe = FakeProbe::default()
            .env("SHELL", "/bin/zsh")
            .env("PATH", "/opt/homebrew/bin:/usr/bin:/bin")
            .text("/etc/shells", MAC_ETC_SHELLS)
            .files(&[
                "/bin/bash",
                "/bin/csh",
                "/bin/dash",
                "/bin/ksh",
                "/bin/sh",
                "/bin/tcsh",
                "/bin/zsh",
                "/opt/homebrew/bin/fish",
            ]);
        let shells = unix_shells(&probe, true);
        assert_eq!(
            ids(&shells),
            ["zsh", "bash", "fish", "sh", "dash", "ksh", "tcsh", "csh"]
        );
        assert!(shells[0].is_default);
        assert_eq!(shells.iter().filter(|s| s.is_default).count(), 1);
        assert_eq!(shells[0].program, "/bin/zsh");
        assert_eq!(shells[0].args, ["-l"]);
        assert_eq!(shells[2].program, "/opt/homebrew/bin/fish", "desde el PATH");
    }

    #[test]
    fn linux_skips_non_interactive_entries_and_duplicates() {
        let etc = "/bin/sh\n/usr/bin/sh\n/bin/bash\n/usr/bin/bash\n/usr/bin/git-shell\n/usr/bin/tmux\n/usr/bin/screen\n/usr/bin/fish\n";
        let probe = FakeProbe::default()
            .env("SHELL", "/usr/bin/fish")
            .env("PATH", "/usr/local/bin:/usr/bin")
            .text("/etc/shells", etc)
            .files(&[
                "/bin/sh",
                "/usr/bin/sh",
                "/bin/bash",
                "/usr/bin/bash",
                "/usr/bin/git-shell",
                "/usr/bin/tmux",
                "/usr/bin/fish",
                "/usr/local/bin/pwsh",
            ]);
        let shells = unix_shells(&probe, false);
        assert_eq!(ids(&shells), ["fish", "bash", "pwsh", "sh"]);
        assert!(shells[0].is_default);
        assert!(shells.iter().all(|s| s.args.is_empty()), "sin -l en Linux");
        assert_eq!(shells[1].program, "/bin/bash", "la primera de /etc/shells");
        let pwsh = shells.iter().find(|s| s.id == "pwsh").unwrap();
        assert_eq!(pwsh.name, "PowerShell");
    }

    #[test]
    fn pwsh_uses_its_own_login_flag() {
        let probe = FakeProbe::default()
            .env("SHELL", "/usr/local/bin/pwsh")
            .files(&["/usr/local/bin/pwsh"]);
        let shells = unix_shells(&probe, true);
        assert_eq!(shells[0].args, ["-Login", "-NoLogo"]);
    }

    #[test]
    fn without_shell_variable_or_etc_shells_the_path_is_used() {
        let probe = FakeProbe::default().env("PATH", "/usr/bin:/bin/").files(&[
            "/bin/bash",
            "/usr/bin/zsh",
            "/bin/sh",
        ]);
        let shells = unix_shells(&probe, false);
        assert_eq!(ids(&shells), ["zsh", "bash", "sh"]);
        assert!(shells[0].is_default, "sin $SHELL, el primero");
        assert_eq!(shells[1].program, "/bin/bash");
        // Un $SHELL que ya no existe no cuenta.
        let gone = FakeProbe::default()
            .env("SHELL", "/bin/fish")
            .env("PATH", "/bin")
            .files(&["/bin/sh"]);
        assert_eq!(ids(&unix_shells(&gone, false)), ["sh"]);
        assert!(unix_shells(&FakeProbe::default(), false).is_empty());
    }

    const REG: &str = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\\{1}\r\n    DistributionName    REG_SZ    Ubuntu-22.04\r\n\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\\{2}\r\n    DistributionName    REG_SZ    docker-desktop\r\n\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\\{3}\r\n    DistributionName    REG_SZ    Debian\r\n\r\nEnd of search: 3 match(es) found.\r\n";

    #[test]
    fn wsl_registry_lists_real_distros() {
        assert_eq!(parse_wsl_registry(REG), ["Ubuntu-22.04", "Debian"]);
        assert!(parse_wsl_registry(
            "ERROR: The system was unable to find the specified registry key or value."
        )
        .is_empty());
    }

    #[test]
    fn windows_finds_powershell_cmd_git_bash_and_wsl() {
        let mut probe = FakeProbe::default()
            .env("SystemRoot", r"C:\WINDOWS")
            .env("ProgramFiles", r"C:\Program Files")
            .env("ComSpec", r"C:\WINDOWS\system32\cmd.exe")
            .env(
                "PATH",
                r"C:\WINDOWS\system32;D:\Tools\Git\cmd;C:\Users\a\AppData\Local\Programs\nu\bin\",
            )
            .files(&[
                r"C:\Program Files\PowerShell\7\pwsh.exe",
                r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe",
                r"C:\WINDOWS\system32\cmd.exe",
                r"D:\Tools\Git\cmd\git.exe",
                r"D:\Tools\Git\bin\bash.exe",
                r"C:\WINDOWS\System32\wsl.exe",
                r"C:\Users\a\AppData\Local\Programs\nu\bin\nu.exe",
            ]);
        probe.wsl = vec!["Ubuntu".into()];
        let shells = windows_shells(&probe);
        assert_eq!(
            ids(&shells),
            ["pwsh", "powershell", "cmd", "git-bash", "wsl:Ubuntu", "nu"]
        );
        assert!(shells[0].is_default);
        assert_eq!(shells[0].program, r"C:\Program Files\PowerShell\7\pwsh.exe");
        assert_eq!(shells[2].program, r"C:\WINDOWS\system32\cmd.exe");
        assert_eq!(
            shells[3].program, r"D:\Tools\Git\bin\bash.exe",
            "junto a git"
        );
        assert_eq!(shells[3].args, ["--login", "-i"]);
        assert_eq!(shells[4].name, "WSL · Ubuntu");
        assert_eq!(shells[4].args, ["-d", "Ubuntu"]);
    }

    #[test]
    fn a_bare_windows_still_has_powershell_and_cmd() {
        let probe = FakeProbe::default().files(&[
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            r"C:\Windows\System32\cmd.exe",
        ]);
        let shells = windows_shells(&probe);
        assert_eq!(ids(&shells), ["powershell", "cmd"]);
        assert!(shells[0].is_default, "sin PowerShell 7, la de Windows");
        // WSL sin distribuciones no aparece.
        let probe = probe.files(&[r"C:\Windows\System32\wsl.exe"]);
        assert_eq!(ids(&windows_shells(&probe)), ["powershell", "cmd"]);
    }

    /// En el SO de la máquina que corre las pruebas hay al menos una terminal.
    #[test]
    fn the_current_system_has_some_shell() {
        let shells = crate::current().shells(&SystemProbe);
        assert!(!shells.is_empty());
        assert_eq!(shells.iter().filter(|s| s.is_default).count(), 1);
        for s in &shells {
            assert!(Path::new(&s.program).is_file(), "{s:?}");
        }
    }
}
