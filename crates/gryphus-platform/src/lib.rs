//! Estrategias de rendimiento por sistema operativo.
//!
//! Cada SO tiene su estrategia ([`MacOs`], [`Windows`], [`Linux`]) detrás del
//! trait [`Platform`], y [`current`] devuelve la del SO para el que se compiló.
//! Las tres compilan en cualquier SO, así que su lógica (que es pura) se prueba
//! en todos; solo las llamadas al sistema que la aplican van tras `cfg`.
//!
//! Los adaptadores no conocen este crate. `src-tauri` (la composition root) le
//! pide a la estrategia valores planos (qué `git` ejecutar, si el watcher recorre
//! los directorios nuevos) y el puerto [`ThreadTuning`], y se los inyecta: cada
//! adaptador sigue dependiendo solo de `gryphus-core` y el SO se decide en un
//! único lugar. Ver docs/architecture/platform.md.
#![deny(unsafe_code)]

mod linux;
mod macos;
pub mod shells;
mod windows;

pub use linux::Linux;
pub use macos::{MacOs, MacQos, QosClass};
pub use shells::{Shell, ShellProbe, SystemProbe};
pub use windows::Windows;

use std::ffi::OsString;
use std::sync::Arc;

use gryphus_core::ports::ThreadTuning;

/// Sistemas operativos con estrategia propia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    MacOs,
    Windows,
    /// Linux y cualquier otro Unix (BSD…): sin FSEvents ni ConPTY.
    Linux,
}

impl Os {
    pub const ALL: [Os; 3] = [Os::MacOs, Os::Windows, Os::Linux];

    /// El SO para el que se compiló.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::MacOs
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

/// Entorno del proceso del que dependen las decisiones. Se lee una vez con
/// [`Host::from_process`]; las pruebas lo construyen a mano.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Host {
    /// `PATH` del proceso (en macOS, ya completado con el del shell de login).
    pub path: Option<OsString>,
    /// `DEVELOPER_DIR`: en macOS elige entre Xcode y las Command Line Tools.
    pub developer_dir: Option<OsString>,
}

impl Host {
    pub fn from_process() -> Self {
        Self {
            path: std::env::var_os("PATH"),
            developer_dir: std::env::var_os("DEVELOPER_DIR"),
        }
    }
}

/// Lo que cambia de un SO a otro para que Gryphus rinda mejor.
pub trait Platform: Send + Sync + std::fmt::Debug {
    fn os(&self) -> Os;

    /// Programa con el que el adaptador de git ejecuta `git`.
    fn git_program(&self, host: &Host) -> OsString;

    /// Si el watcher debe recorrer los directorios recién creados para reportar
    /// lo que ya tienen dentro (ver `LocalFs::with_new_dir_rescan`).
    fn rescan_new_dirs(&self) -> bool;

    /// Cómo se ajustan los hilos de los adaptadores (PTY, watcher).
    fn thread_tuning(&self) -> Arc<dyn ThreadTuning>;

    /// Terminales instaladas que se pueden abrir (la predeterminada marcada).
    fn shells(&self, probe: &dyn ShellProbe) -> Vec<Shell>;
}

/// Estrategia de un SO concreto (también para probar la de otro SO).
pub fn for_os(os: Os) -> Arc<dyn Platform> {
    match os {
        Os::MacOs => Arc::new(MacOs::new()),
        Os::Windows => Arc::new(Windows),
        Os::Linux => Arc::new(Linux),
    }
}

/// Estrategia del SO para el que se compiló.
pub fn current() -> Arc<dyn Platform> {
    for_os(Os::current())
}

/// `git` a secas: `Command` lo busca en el `PATH` en cada llamada.
fn plain_git() -> OsString {
    "git".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryphus_core::ports::ThreadRole;

    #[test]
    fn current_matches_the_compilation_target() {
        let expected = if cfg!(target_os = "macos") {
            Os::MacOs
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        };
        assert_eq!(Os::current(), expected);
        assert_eq!(current().os(), expected);
    }

    #[test]
    fn each_os_gets_its_own_strategy() {
        for os in Os::ALL {
            assert_eq!(for_os(os).os(), os);
        }
    }

    #[test]
    fn only_macos_skips_the_new_dir_rescan() {
        assert!(
            !for_os(Os::MacOs).rescan_new_dirs(),
            "FSEvents es recursivo"
        );
        assert!(for_os(Os::Linux).rescan_new_dirs(), "inotify lo necesita");
        assert!(for_os(Os::Windows).rescan_new_dirs(), "sin cambios aún");
    }

    /// Aunque el `PATH` tenga un `/usr/bin/git`, fuera de macOS no es un shim.
    #[test]
    fn windows_and_linux_keep_plain_git_and_default_threads() {
        let host = Host {
            path: Some("/usr/bin:/bin".into()),
            developer_dir: Some("/Library/Developer/CommandLineTools".into()),
        };
        for os in [Os::Windows, Os::Linux] {
            let platform = for_os(os);
            assert_eq!(platform.git_program(&host), "git", "{os:?}");
            assert_eq!(platform.git_program(&Host::default()), "git", "{os:?}");
            let threads = platform.thread_tuning();
            threads.tune_current_thread(ThreadRole::Interactive);
            assert_eq!(format!("{threads:?}"), "DefaultThreads", "{os:?}");
        }
    }

    /// La misma máquina, vista por cada estrategia: solo Windows busca `.exe` y
    /// solo macOS abre shells de login.
    #[test]
    fn each_os_detects_its_own_kind_of_shells() {
        #[derive(Default)]
        struct Probe;
        impl ShellProbe for Probe {
            fn env(&self, key: &str) -> Option<String> {
                (key == "SHELL").then(|| "/bin/zsh".to_owned())
            }
            fn is_file(&self, path: &str) -> bool {
                path == "/bin/zsh" || path == r"C:\Windows\System32\cmd.exe"
            }
            fn read_to_string(&self, _: &str) -> Option<String> {
                None
            }
            fn wsl_distros(&self) -> Vec<String> {
                Vec::new()
            }
        }
        let args = |os| {
            for_os(os)
                .shells(&Probe)
                .into_iter()
                .map(|s| (s.id, s.args))
                .collect::<Vec<_>>()
        };
        assert_eq!(args(Os::MacOs), [("zsh".to_owned(), vec!["-l".to_owned()])]);
        assert_eq!(args(Os::Linux), [("zsh".to_owned(), Vec::new())]);
        assert_eq!(args(Os::Windows), [("cmd".to_owned(), Vec::new())]);
    }

    #[test]
    fn macos_tunes_threads_with_qos() {
        assert_eq!(format!("{:?}", for_os(Os::MacOs).thread_tuning()), "MacQos");
    }

    #[test]
    fn host_reads_the_process_environment() {
        let host = Host::from_process();
        assert_eq!(host.path, std::env::var_os("PATH"));
        assert_eq!(host.developer_dir, std::env::var_os("DEVELOPER_DIR"));
    }
}
