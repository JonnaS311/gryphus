//! Windows: por ahora, el comportamiento de siempre.
//!
//! Candidatos pendientes de medir en Windows antes de activarlos aquí:
//! `ReadDirectoryChangesW` también vigila el subárbol entero (el recorrido de
//! directorios nuevos seguramente sobra) y `cmd\git.exe` de Git for Windows es
//! otro lanzador delante de `mingw64\bin\git.exe`.

use std::ffi::OsString;
use std::sync::Arc;

use gryphus_core::ports::{DefaultThreads, ThreadTuning};

use crate::{plain_git, Host, Os, Platform};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Windows;

impl Platform for Windows {
    fn os(&self) -> Os {
        Os::Windows
    }

    fn git_program(&self, _host: &Host) -> OsString {
        plain_git()
    }

    fn rescan_new_dirs(&self) -> bool {
        true
    }

    fn thread_tuning(&self) -> Arc<dyn ThreadTuning> {
        Arc::new(DefaultThreads)
    }

    fn shells(&self, probe: &dyn crate::ShellProbe) -> Vec<crate::Shell> {
        crate::shells::windows_shells(probe)
    }
}
