//! macOS.
//!
//! - **git sin el shim de Xcode.** `/usr/bin/git` no es git: es un lanzador que
//!   le pregunta a `xcrun` dónde están las herramientas de desarrollo y ejecuta el
//!   git de allí. Cada llamada paga ese rodeo (medido en Apple Silicon: ~14 ms
//!   frente a ~5 ms por `git --version`, ~21 ms frente a ~11 ms por `git status`)
//!   y Gryphus llama a git tras cada cambio en un worktree. Si el `git` del `PATH`
//!   es el shim, se ejecuta directamente el del directorio de desarrollador
//!   activo. Un git de Homebrew u otro que vaya antes en el `PATH` se respeta, y
//!   ante cualquier duda se usa `git` a secas, como antes.
//! - **Watcher sin recorridos extra.** FSEvents reporta todo el subárbol vigilado,
//!   incluido lo que se escribe dentro de un directorio recién creado; recorrerlo
//!   (lo que necesita inotify) costaba hasta 2.000 lecturas de disco por carpeta
//!   nueva durante un `npm install` o un `cargo build`, en el hilo que entrega los
//!   eventos.
//! - **Hilos con clase QoS.** El eco de la terminal (lector y flusher de la PTY)
//!   va en `USER_INTERACTIVE`, así que el planificador lo atiende antes que a un
//!   compilador que satura la CPU. Lo que puede esperar (watcher, waiter) va en
//!   `UTILITY`, que en Apple Silicon puede ir a los núcleos de eficiencia.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gryphus_core::ports::{ThreadRole, ThreadTuning};

use crate::{plain_git, Host, Os, Platform};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacOs {
    /// El lanzador de Apple.
    shim: PathBuf,
    /// Enlace que escribe `xcode-select --switch`.
    select_link: PathBuf,
    /// Directorios de desarrollador por defecto, en el orden en que los prueba
    /// `xcode-select` cuando no se fijó ninguno.
    default_dirs: Vec<PathBuf>,
}

impl Default for MacOs {
    fn default() -> Self {
        Self::new()
    }
}

impl MacOs {
    pub fn new() -> Self {
        Self {
            shim: PathBuf::from("/usr/bin/git"),
            select_link: PathBuf::from("/var/db/xcode_select_link"),
            default_dirs: vec![
                PathBuf::from("/Applications/Xcode.app/Contents/Developer"),
                PathBuf::from("/Library/Developer/CommandLineTools"),
            ],
        }
    }

    /// El git al que salta el shim, si el `git` del `PATH` es el shim.
    /// `None`: usar `git` a secas.
    fn unshimmed_git(&self, host: &Host) -> Option<PathBuf> {
        let found = find_in_path(host.path.as_deref()?, "git")?;
        if found != self.shim {
            return None;
        }
        git_in(&self.developer_dir(host)?)
    }

    /// Directorio de desarrollador activo, en el orden de `xcrun`: `DEVELOPER_DIR`,
    /// el que se fijó con `xcode-select --switch` o el primero que exista.
    fn developer_dir(&self, host: &Host) -> Option<PathBuf> {
        if let Some(dir) = host.developer_dir.as_ref().filter(|d| !d.is_empty()) {
            return Some(PathBuf::from(dir));
        }
        if let Ok(target) = std::fs::read_link(&self.select_link) {
            return Some(target);
        }
        self.default_dirs.iter().find(|d| d.is_dir()).cloned()
    }
}

/// Primer `name` del `PATH` que sea un archivo, como lo buscaría el SO.
fn find_in_path(path: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// `git` de un directorio de desarrollador. `DEVELOPER_DIR` también puede
/// apuntar al bundle (`Xcode.app`) en vez de a su `Contents/Developer`.
fn git_in(developer_dir: &Path) -> Option<PathBuf> {
    [
        developer_dir.join("usr/bin/git"),
        developer_dir.join("Contents/Developer/usr/bin/git"),
    ]
    .into_iter()
    .find(|git| git.is_file())
}

impl Platform for MacOs {
    fn os(&self) -> Os {
        Os::MacOs
    }

    fn git_program(&self, host: &Host) -> OsString {
        self.unshimmed_git(host)
            .map_or_else(plain_git, PathBuf::into_os_string)
    }

    fn rescan_new_dirs(&self) -> bool {
        false
    }

    fn thread_tuning(&self) -> Arc<dyn ThreadTuning> {
        Arc::new(MacQos)
    }

    fn shells(&self, probe: &dyn crate::ShellProbe) -> Vec<crate::Shell> {
        crate::shells::unix_shells(probe, true)
    }
}

/// Clases QoS de macOS que usa Gryphus (valores de `qos_class_t`, `<sys/qos.h>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum QosClass {
    UserInteractive = 0x21,
    Utility = 0x11,
}

impl QosClass {
    pub fn for_role(role: ThreadRole) -> Self {
        match role {
            ThreadRole::Interactive => QosClass::UserInteractive,
            // No `BACKGROUND`: limita tanto la E/S que el watcher llegaría tarde.
            ThreadRole::Background => QosClass::Utility,
        }
    }
}

/// Aplica a cada hilo la [`QosClass`] de su [`ThreadRole`]. Fuera de macOS no
/// hace nada (solo existe ahí para probar la lógica en cualquier SO).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MacQos;

impl ThreadTuning for MacQos {
    fn tune_current_thread(&self, role: ThreadRole) {
        qos::set_current(QosClass::for_role(role));
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod qos {
    use super::QosClass;

    extern "C" {
        /// `<pthread/qos.h>`; solo falla con una clase inválida.
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }

    pub(super) fn set_current(class: QosClass) {
        // SAFETY: función de libSystem que no toca memoria del llamante; recibe un
        // valor válido de `qos_class_t` y prioridad relativa 0. Si fallara, el hilo
        // conserva su clase anterior, que es lo que pasaría sin este ajuste.
        unsafe {
            pthread_set_qos_class_self_np(class as u32, 0);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod qos {
    pub(super) fn set_current(_class: super::QosClass) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Disposición de un Mac en miniatura dentro de un directorio temporal.
    struct FakeMac {
        dir: tempfile::TempDir,
        mac: MacOs,
    }

    impl FakeMac {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let mac = MacOs {
                shim: root.join("usr/bin/git"),
                select_link: root.join("xcode_select_link"),
                default_dirs: vec![
                    root.join("Applications/Xcode.app/Contents/Developer"),
                    root.join("Library/Developer/CommandLineTools"),
                ],
            };
            touch(&mac.shim);
            Self { dir, mac }
        }

        fn path(&self, rel: &str) -> PathBuf {
            self.dir.path().join(rel)
        }

        fn xcode_git(&self) -> PathBuf {
            self.path("Applications/Xcode.app/Contents/Developer/usr/bin/git")
        }

        fn clt_git(&self) -> PathBuf {
            self.path("Library/Developer/CommandLineTools/usr/bin/git")
        }

        /// `PATH` con estos directorios (relativos a la raíz del Mac falso).
        fn host(&self, path: &[&str], developer_dir: Option<&Path>) -> Host {
            Host {
                path: Some(std::env::join_paths(path.iter().map(|d| self.path(d))).unwrap()),
                developer_dir: developer_dir.map(|d| d.as_os_str().to_owned()),
            }
        }

        fn git_program(&self, host: &Host) -> OsString {
            self.mac.git_program(host)
        }
    }

    fn touch(file: &Path) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
    }

    #[test]
    fn the_shim_is_bypassed_with_the_command_line_tools() {
        let mac = FakeMac::new();
        touch(&mac.clt_git());
        let host = mac.host(&["sbin", "usr/bin"], None);
        assert_eq!(mac.git_program(&host), mac.clt_git());
    }

    #[test]
    fn xcode_comes_before_the_command_line_tools_by_default() {
        let mac = FakeMac::new();
        touch(&mac.clt_git());
        touch(&mac.xcode_git());
        let host = mac.host(&["usr/bin"], None);
        assert_eq!(mac.git_program(&host), mac.xcode_git());
    }

    #[cfg(unix)]
    #[test]
    fn xcode_select_switch_is_respected() {
        let mac = FakeMac::new();
        touch(&mac.clt_git());
        touch(&mac.xcode_git());
        let clt = mac.path("Library/Developer/CommandLineTools");
        std::os::unix::fs::symlink(&clt, &mac.mac.select_link).unwrap();
        let host = mac.host(&["usr/bin"], None);
        assert_eq!(mac.git_program(&host), mac.clt_git());
    }

    #[test]
    fn developer_dir_wins_and_may_point_to_the_app_bundle() {
        let mac = FakeMac::new();
        touch(&mac.xcode_git());
        let beta = mac.path("Applications/Xcode-beta.app");
        let beta_git = beta.join("Contents/Developer/usr/bin/git");
        touch(&beta_git);
        assert_eq!(
            mac.git_program(&mac.host(&["usr/bin"], Some(&beta))),
            beta_git,
            "el bundle de Xcode"
        );
        let developer = beta.join("Contents/Developer");
        assert_eq!(
            mac.git_program(&mac.host(&["usr/bin"], Some(&developer))),
            beta_git,
            "su Contents/Developer"
        );
        // Vacío equivale a no definido.
        let empty = mac.host(&["usr/bin"], Some(Path::new("")));
        assert_eq!(mac.git_program(&empty), mac.xcode_git());
    }

    #[test]
    fn another_git_earlier_in_the_path_is_respected() {
        let mac = FakeMac::new();
        touch(&mac.clt_git());
        touch(&mac.path("opt/homebrew/bin/git"));
        let host = mac.host(&["opt/homebrew/bin", "usr/bin"], None);
        assert_eq!(mac.git_program(&host), "git");
    }

    #[test]
    fn a_directory_named_git_is_not_a_git() {
        let mac = FakeMac::new();
        touch(&mac.clt_git());
        std::fs::create_dir_all(mac.path("tools/git")).unwrap();
        let host = mac.host(&["tools", "usr/bin"], None);
        assert_eq!(mac.git_program(&host), mac.clt_git());
    }

    /// Ante la duda, `git` a secas: el mismo comportamiento que antes del ajuste.
    #[test]
    fn falls_back_to_plain_git_when_unsure() {
        let mac = FakeMac::new();
        assert_eq!(mac.git_program(&Host::default()), "git", "sin PATH");
        assert_eq!(
            mac.git_program(&mac.host(&["bin"], None)),
            "git",
            "sin git en el PATH"
        );
        assert_eq!(
            mac.git_program(&mac.host(&["usr/bin"], None)),
            "git",
            "ningún directorio de desarrollador"
        );
        std::fs::create_dir_all(mac.path("Library/Developer/CommandLineTools")).unwrap();
        assert_eq!(
            mac.git_program(&mac.host(&["usr/bin"], None)),
            "git",
            "directorio de desarrollador sin git"
        );
        touch(&mac.clt_git());
        let nowhere = mac.path("no-existe");
        assert_eq!(
            mac.git_program(&mac.host(&["usr/bin"], Some(&nowhere))),
            "git",
            "DEVELOPER_DIR sin git: el shim fallaría igual, no se elige otro"
        );
    }

    #[test]
    fn real_layout_points_to_apple_paths() {
        let mac = MacOs::default();
        assert_eq!(mac.shim, Path::new("/usr/bin/git"));
        assert_eq!(mac.select_link, Path::new("/var/db/xcode_select_link"));
        assert_eq!(mac.default_dirs.len(), 2);
        assert!(!mac.rescan_new_dirs());
        assert_eq!(mac.os(), Os::MacOs);
    }

    #[test]
    fn roles_map_to_qos_classes() {
        assert_eq!(
            QosClass::for_role(ThreadRole::Interactive),
            QosClass::UserInteractive
        );
        assert_eq!(
            QosClass::for_role(ThreadRole::Background),
            QosClass::Utility
        );
        assert_eq!(QosClass::UserInteractive as u32, 0x21);
        assert_eq!(QosClass::Utility as u32, 0x11);
    }

    /// En cualquier SO, ajustar un hilo no debe fallar ni tocar a los demás.
    #[test]
    fn mac_qos_can_be_called_from_any_thread() {
        std::thread::spawn(|| {
            MacQos.tune_current_thread(ThreadRole::Interactive);
            MacQos.tune_current_thread(ThreadRole::Background);
        })
        .join()
        .unwrap();
    }

    #[cfg(target_os = "macos")]
    #[allow(unsafe_code)]
    mod on_macos {
        use super::*;

        extern "C" {
            fn qos_class_self() -> u32;
        }

        fn current_qos() -> u32 {
            // SAFETY: solo lee la clase QoS del hilo actual.
            unsafe { qos_class_self() }
        }

        #[test]
        fn qos_is_applied_to_the_calling_thread_only() {
            let before = current_qos();
            let seen = std::thread::spawn(|| {
                MacQos.tune_current_thread(ThreadRole::Interactive);
                let interactive = current_qos();
                MacQos.tune_current_thread(ThreadRole::Background);
                (interactive, current_qos())
            })
            .join()
            .unwrap();
            assert_eq!(seen, (0x21, 0x11));
            assert_eq!(current_qos(), before, "el hilo de la prueba no cambia");
        }

        /// En este Mac, el git elegido funciona: o `git` a secas o una ruta real.
        #[test]
        fn resolved_git_runs_on_this_mac() {
            let program = MacOs::new().git_program(&Host::from_process());
            if program != "git" {
                assert!(Path::new(&program).is_file(), "{program:?}");
            }
            let out = std::process::Command::new(&program)
                .arg("--version")
                .output();
            if let Ok(out) = out {
                assert!(out.status.success(), "{program:?} --version falló");
            } else {
                assert_eq!(program, "git", "una ruta resuelta debe ejecutarse");
            }
        }
    }
}
