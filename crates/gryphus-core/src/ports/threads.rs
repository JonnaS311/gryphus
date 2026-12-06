//! Puerto de planificación de hilos.
//!
//! Los adaptadores que crean hilos propios (lector de la PTY, watcher…) declaran
//! al arrancarlos para qué sirven; qué hace el SO con esa pista lo decide quien
//! implementa el puerto (en macOS, la clase QoS: núcleos de rendimiento o de
//! eficiencia en Apple Silicon). Sin implementación concreta, [`DefaultThreads`]
//! deja todo como está.

use std::fmt;

/// Para qué sirve un hilo de fondo de un adaptador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThreadRole {
    /// Su latencia se nota en la interfaz: el eco de la terminal de un agente.
    Interactive,
    /// Puede esperar: vigilar el disco o esperar a que termine un proceso.
    Background,
}

/// Ajusta la prioridad del hilo que lo llama según su [`ThreadRole`].
pub trait ThreadTuning: Send + Sync + fmt::Debug {
    /// Lo llama el propio hilo, nada más empezar.
    fn tune_current_thread(&self, role: ThreadRole);
}

/// Sin ajustes: el hilo conserva la prioridad por defecto del SO.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DefaultThreads;

impl ThreadTuning for DefaultThreads {
    fn tune_current_thread(&self, _role: ThreadRole) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn default_threads_is_a_no_op_usable_as_a_port() {
        let port: Arc<dyn ThreadTuning> = Arc::new(DefaultThreads);
        port.tune_current_thread(ThreadRole::Interactive);
        port.tune_current_thread(ThreadRole::Background);
        assert_eq!(format!("{port:?}"), "DefaultThreads");
    }
}
