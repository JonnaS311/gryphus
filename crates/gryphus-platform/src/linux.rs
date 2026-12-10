//! Linux (y cualquier otro Unix): el comportamiento de siempre.
//!
//! inotify vigila cada directorio por separado y empieza a vigilar uno nuevo
//! después de crearse, así que el watcher sí necesita recorrerlo.

use std::ffi::OsString;
use std::sync::Arc;

use gryphus_core::ports::{DefaultThreads, ThreadTuning};

use crate::{plain_git, Host, Os, Platform};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Linux;

impl Platform for Linux {
    fn os(&self) -> Os {
        Os::Linux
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
        crate::shells::unix_shells(probe, false)
    }
}
