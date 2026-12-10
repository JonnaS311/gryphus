//! Terminales del sistema (zsh, PowerShell…) abiertas en un worktree. Viven solo
//! mientras la sesión está abierta: no se guardan con el proyecto.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use gryphus_core::ports::{
    AgentChunk, AgentExit, ChunkSink, PortErrorKind, SpawnSpec, Subscription, TermSize,
};
use gryphus_core::{AgentId, DomainError, DomainEvent, TerminalId, WorktreeId};

use super::{lock, Inner, ProjectSession};
use crate::error::AppResult;

/// Programa que se abre como terminal (lo elige la UI entre los detectados).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLaunch {
    /// Nombre visible: `zsh`, `PowerShell`, `Git Bash`…
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalInfo {
    pub id: TerminalId,
    pub worktree: WorktreeId,
    pub name: String,
    /// `None` mientras sigue abierta.
    pub exit: Option<AgentExit>,
}

pub(crate) struct TerminalEntry {
    worktree: WorktreeId,
    name: String,
    exit: Option<AgentExit>,
}

/// El runtime de PTY se indexa por `AgentId`; las terminales usan uno propio.
fn runtime_id(id: TerminalId) -> AgentId {
    AgentId::from_raw(id.get())
}

impl ProjectSession {
    /// Abre una terminal en el directorio del worktree.
    pub fn open_terminal(
        &self,
        worktree: WorktreeId,
        launch: TerminalLaunch,
        size: TermSize,
    ) -> AppResult<TerminalId> {
        let inner = &self.inner;
        let cwd = inner.worktree_path(worktree)?;
        let id = TerminalId::from_raw(inner.next_terminal.fetch_add(1, Ordering::Relaxed) + 1);
        lock(&inner.terminals).insert(
            id,
            TerminalEntry {
                worktree,
                name: launch.name,
                exit: None,
            },
        );
        let spec = SpawnSpec {
            agent: runtime_id(id),
            program: launch.program,
            args: launch.args,
            env: Vec::new(),
            cwd,
            size,
        };
        let weak = Arc::downgrade(inner);
        let on_exit = Box::new(move |exit: AgentExit| {
            if let Some(inner) = weak.upgrade() {
                if let Some(t) = lock(&inner.terminals).get_mut(&id) {
                    t.exit = Some(exit);
                }
                inner.publish(DomainEvent::TerminalsChanged);
            }
        });
        if let Err(e) = inner.ports.terminals.spawn(spec, on_exit) {
            lock(&inner.terminals).remove(&id);
            return Err(e.into());
        }
        inner.publish(DomainEvent::TerminalsChanged);
        Ok(id)
    }

    /// Terminales de la sesión, en orden de apertura.
    pub fn terminals(&self) -> Vec<TerminalInfo> {
        lock(&self.inner.terminals)
            .iter()
            .map(|(id, t)| TerminalInfo {
                id: *id,
                worktree: t.worktree,
                name: t.name.clone(),
                exit: t.exit.clone(),
            })
            .collect()
    }

    pub fn terminal_input(&self, id: TerminalId, bytes: &[u8]) -> AppResult<()> {
        self.inner.terminal_exists(id)?;
        Ok(self.inner.ports.terminals.write(runtime_id(id), bytes)?)
    }

    pub fn terminal_resize(&self, id: TerminalId, size: TermSize) -> AppResult<()> {
        self.inner.terminal_exists(id)?;
        Ok(self.inner.ports.terminals.resize(runtime_id(id), size)?)
    }

    /// Conecta una vista a la salida de la terminal (como [`Self::attach_agent`]).
    pub fn attach_terminal(
        &self,
        id: TerminalId,
        sink: Arc<dyn ChunkSink>,
    ) -> AppResult<Subscription> {
        self.inner.terminal_exists(id)?;
        match self
            .inner
            .ports
            .terminals
            .attach(runtime_id(id), sink.clone())
        {
            Err(e) if e.kind == PortErrorKind::NotFound => {
                sink.send(AgentChunk::Scrollback(Vec::new()));
                sink.send(AgentChunk::Exited(AgentExit::Code(None)));
                Ok(Subscription::noop())
            }
            other => Ok(other?),
        }
    }

    /// Cierra la terminal: termina su proceso si sigue vivo y la olvida.
    pub fn close_terminal(&self, id: TerminalId) -> AppResult<()> {
        let removed = lock(&self.inner.terminals).remove(&id);
        let Some(entry) = removed else {
            return Err(not_found(id));
        };
        if entry.exit.is_none() {
            match self.inner.ports.terminals.kill(runtime_id(id)) {
                Ok(()) => {}
                Err(e) if e.kind == PortErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        self.inner.publish(DomainEvent::TerminalsChanged);
        Ok(())
    }
}

fn not_found(id: TerminalId) -> crate::AppError {
    DomainError::TerminalNotFound(id).into()
}

impl Inner {
    fn terminal_exists(&self, id: TerminalId) -> AppResult<()> {
        if lock(&self.terminals).contains_key(&id) {
            Ok(())
        } else {
            Err(not_found(id))
        }
    }

    /// Cierra las terminales abiertas en esos worktrees (o todas, con `None`).
    /// En Windows una terminal dentro de un worktree impide borrar su directorio.
    pub(super) fn close_terminals_in(&self, worktrees: Option<&[WorktreeId]>) {
        let closing: Vec<(TerminalId, bool)> = {
            let mut terminals = lock(&self.terminals);
            let ids: Vec<TerminalId> = terminals
                .iter()
                .filter(|(_, t)| worktrees.is_none_or(|ws| ws.contains(&t.worktree)))
                .map(|(id, _)| *id)
                .collect();
            ids.into_iter()
                .filter_map(|id| terminals.remove(&id).map(|t| (id, t.exit.is_none())))
                .collect()
        };
        if closing.is_empty() {
            return;
        }
        for (id, running) in closing {
            if running {
                let _ = self.ports.terminals.kill(runtime_id(id));
            }
        }
        self.publish(DomainEvent::TerminalsChanged);
    }
}
