//! Estado global de la ventana (señales). Es caché de lo que devuelve el backend
//! más estado puro de UI; la fuente de verdad está en Rust.

use std::collections::{HashMap, HashSet};

use futures_channel::oneshot;

use gryphus_ipc::{FeatureDto, FileStatusDto, GitOverviewDto, IpcError, ProjectDto, TerminalDto};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::bridge::{dom, prefs};
use crate::ipc;
use crate::layout::{
    CenterLayout, CenterView, DropTarget, Pane, Panes, CENTER_STORAGE_KEY, PANES_STORAGE_KEY,
};
use crate::logic;
use crate::settings::{Settings, STORAGE_KEY};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OpenFile {
    pub worktree: u64,
    pub path: String,
}

impl OpenFile {
    /// Clave del documento en el editor JS.
    pub fn key(&self) -> String {
        format!("{}:{}", self.worktree, self.path)
    }

    pub fn name(&self) -> &str {
        self.path.rsplit_once('/').map_or(&self.path, |(_, n)| n)
    }
}

/// Respuesta de [`Store::ask_save`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveAnswer {
    Save,
    Discard,
    Cancel,
}

/// Sobre qué se abrió el menú contextual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuTarget {
    Agent(u64),
    /// Cabecera de una feature (elegir su color).
    Feature(u64),
    /// Archivo o directorio del explorador.
    Entry {
        worktree: u64,
        path: String,
        is_dir: bool,
    },
    /// Zona vacía del explorador (pegar en la raíz).
    ExplorerRoot {
        worktree: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextMenu {
    pub x: i32,
    pub y: i32,
    pub target: MenuTarget,
}

/// Elemento que se está renombrando en línea.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameTarget {
    Agent(u64),
    Entry { worktree: u64, path: String },
}

/// Archivo o directorio copiado (worktree, ruta).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clipboard {
    pub worktree: u64,
    pub path: String,
    /// También quedó en el portapapeles del sistema (que entonces manda al pegar).
    pub in_system: bool,
}

/// Dónde caerían los archivos que se arrastran desde fuera o desde el explorador
/// (resaltado).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDrop {
    Terminal,
    /// La terminal del sistema de la vista Terminal.
    Shell,
    /// Abrir el archivo en el editor (solo arrastrando un archivo del explorador).
    Editor,
    /// Directorio del explorador (`""` = raíz).
    Explorer {
        worktree: u64,
        dir: String,
    },
}

/// Fila del explorador que se está arrastrando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryDrag {
    pub worktree: u64,
    pub path: String,
    pub is_dir: bool,
}

/// Confirmación pendiente (modal `app::ConfirmDialog`): "Cancelar" más una o
/// varias opciones; la primera es la principal (Enter).
pub struct ConfirmRequest {
    pub message: String,
    pub choices: Vec<String>,
    tx: oneshot::Sender<Option<usize>>,
}

#[derive(Clone, Copy)]
pub struct Store {
    pub confirm: RwSignal<Option<ConfirmRequest>>,
    pub loaded: RwSignal<bool>,
    pub project: RwSignal<Option<ProjectDto>>,
    pub selected_feature: RwSignal<Option<u64>>,
    pub selected_agent: RwSignal<Option<u64>>,
    /// Worktree que siguen el explorador, el diff y la barra de estado.
    pub active_worktree: RwSignal<Option<u64>>,
    /// Vista central con el foco (la última elegida o tocada). Para cambiarla usar
    /// [`Store::show_view`], que además la hace visible en su columna.
    pub view: RwSignal<CenterView>,
    /// Reparto de las vistas centrales en columnas (`localStorage`). Para saber si
    /// una vista se ve, `center.with(|c| c.is_visible(v))`, no `view`.
    pub center: RwSignal<CenterLayout>,
    /// Pestaña activa del editor. Asignarla abre el archivo en una pestaña si no lo estaba.
    pub open_file: RwSignal<Option<OpenFile>>,
    /// Pestañas abiertas del editor, en orden.
    pub open_files: RwSignal<Vec<OpenFile>>,
    /// Pestañas con cambios sin guardar.
    pub dirty_files: RwSignal<HashSet<OpenFile>>,
    pub status: RwSignal<Vec<FileStatusDto>>,
    pub overview: RwSignal<Option<GitOverviewDto>>,
    /// Último lote de cambios en disco: (worktree, rutas).
    pub fs_change: RwSignal<(u64, Vec<String>)>,
    pub fs_tick: RwSignal<u64>,
    pub git_tick: RwSignal<u64>,
    pub error: RwSignal<Option<String>>,
    /// Directorios expandidos en el explorador: (worktree, ruta). Vive aquí y no en
    /// cada fila para sobrevivir a las recargas por cambios en disco.
    pub expanded: RwSignal<HashSet<(u64, String)>>,
    /// Las tablas de iconos ya se cargaron (el explorador se repinta al cambiar).
    pub icons_ready: RwSignal<bool>,
    /// El pegamento JS (xterm/CodeMirror) ya cargó: el diff se repinta con colores.
    pub glue_ready: RwSignal<bool>,
    pub settings: RwSignal<Settings>,
    pub settings_open: RwSignal<bool>,
    /// Lado y ancho de los paneles Features y Explorador (`localStorage`).
    pub panes: RwSignal<Panes>,
    /// Color elegido a mano por feature (id → tono de `logic::FEATURE_HUES`), del
    /// proyecto `colors_project`. Es preferencia de la UI: va en `localStorage`.
    pub feature_colors: RwSignal<HashMap<u64, u16>>,
    /// Orden elegido a mano de las features (ids) del proyecto `colors_project`
    /// (`localStorage`). Las que no aparecen van al final. Ver [`Store::features_in_order`].
    pub feature_order: RwSignal<Vec<u64>>,
    colors_project: StoredValue<Option<String>>,
    /// Número de la última petición de `get_project`: una respuesta más antigua que
    /// llega tarde no debe pisar el estado nuevo.
    project_req: StoredValue<u64>,
    /// Features contraídas en el panel izquierdo.
    pub collapsed: RwSignal<HashSet<u64>>,
    pub menu: RwSignal<Option<ContextMenu>>,
    pub renaming: RwSignal<Option<RenameTarget>>,
    pub clipboard: RwSignal<Option<Clipboard>>,
    /// Agentes que terminaron su tarea y aún no se han revisado (su feature parpadea).
    pub attention: RwSignal<HashSet<u64>>,
    /// Última fila del explorador pulsada: (worktree, ruta, ¿es carpeta?). Es el
    /// origen de Ctrl+C y el destino de Ctrl+V en el explorador.
    pub explorer_selected: RwSignal<Option<(u64, String, bool)>>,
    pub drop_target: RwSignal<Option<FileDrop>>,
    /// Fila del explorador que se arrastra (ya pasó el umbral de movimiento).
    pub entry_drag: RwSignal<Option<EntryDrag>>,
    /// Texto que la terminal del agente debe pegar (rutas soltadas o pegadas).
    pub terminal_paste: RwSignal<Option<String>>,
    /// Terminales del sistema abiertas en el proyecto (vista Terminal), en orden.
    pub terminals: RwSignal<Vec<TerminalDto>>,
    /// La que muestra la vista Terminal.
    pub active_terminal: RwSignal<Option<u64>>,
    /// Texto que la terminal del sistema debe pegar (rutas soltadas o pegadas).
    pub shell_paste: RwSignal<Option<String>>,
    terminals_req: StoredValue<u64>,
    /// Buscador de archivos del worktree activo (Ctrl+G) abierto.
    pub finder_open: RwSignal<bool>,
    /// Diálogo "Nuevo proyecto" abierto.
    pub new_project_open: RwSignal<bool>,
}

impl Store {
    pub fn new() -> Self {
        Self {
            confirm: RwSignal::new(None),
            loaded: RwSignal::new(false),
            project: RwSignal::new(None),
            selected_feature: RwSignal::new(None),
            selected_agent: RwSignal::new(None),
            active_worktree: RwSignal::new(None),
            view: RwSignal::new(CenterView::Agent),
            center: RwSignal::new(CenterLayout::default()),
            open_file: RwSignal::new(None),
            open_files: RwSignal::new(Vec::new()),
            dirty_files: RwSignal::new(HashSet::new()),
            status: RwSignal::new(Vec::new()),
            overview: RwSignal::new(None),
            fs_change: RwSignal::new((0, Vec::new())),
            fs_tick: RwSignal::new(0),
            git_tick: RwSignal::new(0),
            error: RwSignal::new(None),
            expanded: RwSignal::new(HashSet::new()),
            icons_ready: RwSignal::new(false),
            glue_ready: RwSignal::new(false),
            settings: RwSignal::new(Settings::default()),
            settings_open: RwSignal::new(false),
            panes: RwSignal::new(Panes::default()),
            feature_colors: RwSignal::new(HashMap::new()),
            feature_order: RwSignal::new(Vec::new()),
            colors_project: StoredValue::new(None),
            project_req: StoredValue::new(0),
            collapsed: RwSignal::new(HashSet::new()),
            menu: RwSignal::new(None),
            renaming: RwSignal::new(None),
            clipboard: RwSignal::new(None),
            attention: RwSignal::new(HashSet::new()),
            explorer_selected: RwSignal::new(None),
            drop_target: RwSignal::new(None),
            entry_drag: RwSignal::new(None),
            terminal_paste: RwSignal::new(None),
            terminals: RwSignal::new(Vec::new()),
            active_terminal: RwSignal::new(None),
            shell_paste: RwSignal::new(None),
            terminals_req: StoredValue::new(0),
            finder_open: RwSignal::new(false),
            new_project_open: RwSignal::new(false),
        }
    }

    /// Un agente terminó su tarea. Si el usuario ya lo está mirando no hace falta avisar.
    pub fn agent_idle(&self, agent: u64) {
        let watching = self.selected_agent.get_untracked() == Some(agent)
            && self
                .center
                .with_untracked(|c| c.is_visible(CenterView::Agent))
            && crate::bridge::dom::has_focus();
        if !watching {
            self.attention.update(|set| {
                set.insert(agent);
            });
        }
    }

    /// El usuario revisó el agente: deja de avisar.
    pub fn agent_seen(&self, agent: u64) {
        if self.attention.with_untracked(|set| set.contains(&agent)) {
            self.attention.update(|set| {
                set.remove(&agent);
            });
        }
    }

    /// La ventana recuperó el foco: el agente visible cuenta como revisado.
    pub fn window_focused(&self) {
        if self
            .center
            .with_untracked(|c| c.is_visible(CenterView::Agent))
        {
            if let Some(agent) = self.selected_agent.get_untracked() {
                self.agent_seen(agent);
            }
        }
    }

    /// Primer agente de la feature pendiente de revisar.
    pub fn pending_agent_of(&self, feature: u64) -> Option<(u64, u64)> {
        self.attention.with(|set| {
            self.project.with(|p| {
                p.as_ref().and_then(|p| {
                    logic::agents_of(p, feature)
                        .into_iter()
                        .find(|a| set.contains(&a.id))
                        .map(|a| (a.id, a.worktree))
                })
            })
        })
    }

    pub fn is_collapsed(&self, feature: u64) -> bool {
        self.collapsed.with(|set| set.contains(&feature))
    }

    pub fn toggle_collapsed(&self, feature: u64) {
        self.collapsed.update(|set| {
            if !set.remove(&feature) {
                set.insert(feature);
            }
        });
    }

    /// Abre el menú contextual en la posición del ratón (sin el menú nativo del navegador).
    pub fn open_menu(&self, ev: &leptos::ev::MouseEvent, target: MenuTarget) {
        ev.prevent_default();
        ev.stop_propagation();
        self.menu.set(Some(ContextMenu {
            x: ev.client_x(),
            y: ev.client_y(),
            target,
        }));
    }

    pub fn is_renaming(&self, target: &RenameTarget) -> bool {
        self.renaming.with(|r| r.as_ref() == Some(target))
    }

    /// Termina el renombrado de `target`. Devuelve `false` si ya había terminado
    /// (p. ej. el `blur` que llega después de pulsar Enter).
    pub fn finish_renaming(&self, target: &RenameTarget) -> bool {
        let current = self.renaming.with_untracked(|r| r.as_ref() == Some(target));
        if current {
            self.renaming.set(None);
        }
        current
    }

    /// Pestaña con cambios sin guardar en `path` o dentro de ella: renombrarla perdería
    /// esos cambios (el documento del editor va ligado a la ruta).
    pub fn dirty_under(&self, worktree: u64, path: &str) -> Option<OpenFile> {
        self.dirty_files.with_untracked(|d| {
            d.iter()
                .find(|f| f.worktree == worktree && logic::rebase_path(&f.path, path, "").is_some())
                .cloned()
        })
    }

    /// Ajusta pestañas, carpetas expandidas y portapapeles tras renombrar `old` → `new`.
    /// Las pestañas afectadas (sin cambios: ver [`Self::dirty_under`]) se recargan de la ruta nueva.
    pub fn path_renamed(&self, worktree: u64, old: &str, new: &str) {
        let rebase = |f: &OpenFile| {
            (f.worktree == worktree)
                .then(|| logic::rebase_path(&f.path, old, new))
                .flatten()
                .map(|path| OpenFile { worktree, path })
                .unwrap_or_else(|| f.clone())
        };
        // Primero las pestañas: así el editor no reabre la ruta vieja al cambiar la activa.
        self.open_files.update(|tabs| {
            for tab in tabs.iter_mut() {
                *tab = rebase(tab);
            }
        });
        if let Some(active) = self.open_file.get_untracked() {
            let moved = rebase(&active);
            if moved != active {
                self.open_file.set(Some(moved));
            }
        }
        self.expanded.update(|set| {
            *set = set
                .drain()
                .map(|(wt, p)| {
                    let rebased = (wt == worktree)
                        .then(|| logic::rebase_path(&p, old, new))
                        .flatten();
                    (wt, rebased.unwrap_or(p))
                })
                .collect();
        });
        self.clipboard.update(|c| {
            if let Some(c) = c.as_mut().filter(|c| c.worktree == worktree) {
                if let Some(p) = logic::rebase_path(&c.path, old, new) {
                    c.path = p;
                }
            }
        });
        self.fs_tick.update(|t| *t += 1);
        self.bump_git();
    }

    /// Copia un archivo o carpeta del explorador: al portapapeles de Gryphus y, si se
    /// puede, al del sistema (para pegarlo en la terminal de un agente o fuera).
    pub fn copy_entry(self, worktree: u64, path: String) {
        self.clipboard.set(Some(Clipboard {
            worktree,
            path: path.clone(),
            in_system: false,
        }));
        spawn_local(async move {
            if ipc::clipboard_copy_path(worktree, path.clone())
                .await
                .is_ok()
            {
                self.clipboard.update(|c| {
                    if let Some(c) = c
                        .as_mut()
                        .filter(|c| c.worktree == worktree && c.path == path)
                    {
                        c.in_system = true;
                    }
                });
            }
        });
    }

    /// Pega dentro de `dir` lo copiado y deja visible la copia. Manda el portapapeles
    /// del sistema (archivos copiados en el explorador de Windows, Finder…, o con
    /// "Copiar" aquí); si no tiene archivos, el de Gryphus.
    pub fn paste(self, worktree: u64, dir: String) {
        let clip = self.clipboard.get_untracked();
        spawn_local(async move {
            // Si "Copiar" no llegó al sistema, lo que haya allí es más antiguo.
            let system = match &clip {
                Some(c) if !c.in_system => Vec::new(),
                _ => ipc::clipboard_files().await.unwrap_or_default(),
            };
            let result = if !system.is_empty() {
                ipc::import_paths(worktree, system, dir.clone())
                    .await
                    .map(|_| ())
            } else if let Some(c) = clip {
                ipc::copy_path(c.worktree, c.path, worktree, dir.clone())
                    .await
                    .map(|_| ())
            } else {
                return;
            };
            self.after_paste(worktree, dir, result);
        });
    }

    /// Copia archivos de fuera (soltados en el explorador) dentro de `dir`.
    pub fn import(self, worktree: u64, dir: String, sources: Vec<String>) {
        if sources.is_empty() {
            return;
        }
        spawn_local(async move {
            let result = ipc::import_paths(worktree, sources, dir.clone())
                .await
                .map(|_| ());
            self.after_paste(worktree, dir, result);
        });
    }

    /// Suelta una fila arrastrada desde el explorador:
    /// - terminal: escribe su ruta (relativa si el agente trabaja en ese worktree);
    /// - editor: abre el archivo;
    /// - carpeta del explorador: la mueve allí.
    pub fn drop_entry(self, drag: EntryDrag, target: FileDrop) {
        match target {
            FileDrop::Terminal => {
                let windows = dom::os() == dom::Os::Windows;
                let text = self.project.with_untracked(|p| {
                    let p = p.as_ref()?;
                    let agent_wt = self
                        .selected_agent
                        .get_untracked()
                        .and_then(|id| p.agents.iter().find(|a| a.id == id))
                        .map(|a| a.worktree)?;
                    if agent_wt == drag.worktree {
                        Some(logic::native_path(&drag.path, windows))
                    } else {
                        let root = &logic::worktree(p, drag.worktree)?.path;
                        Some(logic::absolute_path(root, &drag.path, windows))
                    }
                });
                if let Some(text) = text {
                    self.terminal_paste
                        .set(Some(logic::terminal_paths(&[text])));
                }
            }
            FileDrop::Shell => {
                let windows = dom::os() == dom::Os::Windows;
                let text = self.project.with_untracked(|p| {
                    let p = p.as_ref()?;
                    let shell_wt = self.active_terminal.get_untracked().and_then(|id| {
                        self.terminals
                            .with_untracked(|ts| ts.iter().find(|t| t.id == id).map(|t| t.worktree))
                    })?;
                    if shell_wt == drag.worktree {
                        Some(logic::native_path(&drag.path, windows))
                    } else {
                        let root = &logic::worktree(p, drag.worktree)?.path;
                        Some(logic::absolute_path(root, &drag.path, windows))
                    }
                });
                if let Some(text) = text {
                    self.shell_paste.set(Some(logic::terminal_paths(&[text])));
                }
            }
            FileDrop::Editor => {
                if drag.is_dir {
                    return;
                }
                self.explorer_selected
                    .set(Some((drag.worktree, drag.path.clone(), false)));
                self.open_file.set(Some(OpenFile {
                    worktree: drag.worktree,
                    path: drag.path,
                }));
                self.show_view(CenterView::Editor);
            }
            FileDrop::Explorer { worktree, dir } => {
                if worktree != drag.worktree || !logic::can_move_into(&drag.path, &dir) {
                    return;
                }
                if let Some(dirty) = self.dirty_under(worktree, &drag.path) {
                    self.error.set(Some(format!(
                        "Guarda o cierra «{}» antes de moverlo: tiene cambios sin guardar.",
                        dirty.name()
                    )));
                    return;
                }
                let old = drag.path;
                spawn_local(async move {
                    match ipc::move_path(worktree, old.clone(), dir.clone()).await {
                        Ok(new) => {
                            if !dir.is_empty() {
                                self.expanded.update(|set| {
                                    set.insert((worktree, dir));
                                });
                            }
                            self.explorer_selected
                                .set(Some((worktree, new.clone(), drag.is_dir)));
                            self.path_renamed(worktree, &old, &new);
                        }
                        Err(e) => self.report(e),
                    }
                });
            }
        }
    }

    fn after_paste(&self, worktree: u64, dir: String, result: Result<(), IpcError>) {
        // Aun con error puede haberse copiado algo: se refresca igual.
        if result.is_ok() && !dir.is_empty() {
            self.expanded.update(|set| {
                set.insert((worktree, dir));
            });
        }
        self.fs_tick.update(|t| *t += 1);
        self.bump_git();
        if let Err(e) = result {
            self.report(e);
        }
    }

    /// Pega en la terminal del agente lo que hay en el portapapeles del sistema cuando
    /// no es texto: las rutas de los archivos copiados o, si no hay archivos (p. ej.
    /// una captura de pantalla), la tecla con la que su CLI lee la imagen del
    /// portapapeles (ver `logic::image_paste_keys`).
    pub fn paste_non_text_into_agent(self) {
        let Some(agent) = self.selected_agent.get_untracked() else {
            return;
        };
        let provider = self
            .project
            .with_untracked(|p| {
                p.as_ref()?
                    .agents
                    .iter()
                    .find(|a| a.id == agent)
                    .map(|a| a.provider.clone())
            })
            .unwrap_or_default();
        let keys = logic::image_paste_keys(&provider, dom::os() == dom::Os::Windows);
        spawn_local(async move {
            let files = ipc::clipboard_files().await.unwrap_or_default();
            if files.is_empty() {
                let _ = ipc::agent_input(agent, keys.into()).await;
            } else {
                self.terminal_paste.set(Some(logic::terminal_paths(&files)));
            }
        });
    }

    /// Copia al portapapeles del sistema la ruta de `path` (relativa al worktree;
    /// `""` es la raíz): absoluta, o relativa al worktree si `relative`. Un fallo se
    /// muestra en el aviso de error.
    pub fn copy_path_text(self, worktree: u64, path: String, relative: bool) {
        spawn_local(async move {
            if let Err(message) = self.path_to_clipboard(worktree, &path, relative).await {
                self.error.set(Some(message));
            }
        });
    }

    /// Como [`Self::copy_path_text`], pero espera a que la ruta esté en el
    /// portapapeles (para confirmarlo en pantalla) y devuelve el error.
    pub async fn path_to_clipboard(
        self,
        worktree: u64,
        path: &str,
        relative: bool,
    ) -> Result<(), String> {
        let windows = dom::os() == dom::Os::Windows;
        let text = if relative {
            logic::native_path(path, windows)
        } else {
            let root = self.project.with_untracked(|p| {
                p.as_ref()
                    .and_then(|p| logic::worktree(p, worktree))
                    .map(|w| w.path.clone())
            });
            let root = root.ok_or("el worktree ya no está en el proyecto")?;
            logic::absolute_path(&root, path, windows)
        };
        dom::copy_text(&text).await
    }

    /// Pide confirmación y manda `path` (archivo o carpeta) a la papelera del sistema.
    /// Cierra sus pestañas y olvida lo que apuntaba dentro (carpetas abiertas,
    /// selección, portapapeles).
    pub fn delete_entry(self, worktree: u64, path: String, is_dir: bool) {
        if path.is_empty() {
            return;
        }
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
        let what = if is_dir { "la carpeta" } else { "el archivo" };
        let mut message =
            format!("¿Eliminar {what} «{name}»?\nSe moverá a la papelera del sistema.");
        if let Some(dirty) = self.dirty_under(worktree, &path) {
            message.push_str(&format!(
                "\n«{}» tiene cambios sin guardar que se perderán.",
                dirty.name()
            ));
        }
        spawn_local(async move {
            if !self.ask(message).await {
                return;
            }
            if let Err(e) = ipc::delete_path(worktree, path.clone()).await {
                self.report(e);
                return;
            }
            self.path_deleted(worktree, &path);
        });
    }

    fn path_deleted(&self, worktree: u64, path: &str) {
        let inside = |wt: u64, p: &str| wt == worktree && logic::rebase_path(p, path, "").is_some();
        let removed: Vec<OpenFile> = self.open_files.with_untracked(|tabs| {
            tabs.iter()
                .filter(|f| inside(f.worktree, &f.path))
                .cloned()
                .collect()
        });
        if !removed.is_empty() {
            let active = self.open_file.get_untracked();
            let active_idx = active.as_ref().and_then(|a| {
                self.open_files
                    .with_untracked(|t| t.iter().position(|f| f == a))
            });
            self.dirty_files
                .update(|d| d.retain(|f| !removed.contains(f)));
            self.open_files
                .update(|t| t.retain(|f| !removed.contains(f)));
            if active.as_ref().is_some_and(|a| removed.contains(a)) {
                // La pestaña que queda más cerca de la que se cerró.
                let next = self.open_files.with_untracked(|t| {
                    let i = active_idx.unwrap_or(0).min(t.len().saturating_sub(1));
                    t.get(i).cloned()
                });
                self.open_file.set(next);
            }
        }
        self.expanded
            .update(|set| set.retain(|(wt, p)| !inside(*wt, p)));
        if self
            .explorer_selected
            .with_untracked(|s| s.as_ref().is_some_and(|(wt, p, _)| inside(*wt, p)))
        {
            self.explorer_selected.set(None);
        }
        if self
            .clipboard
            .with_untracked(|c| c.as_ref().is_some_and(|c| inside(c.worktree, &c.path)))
        {
            self.clipboard.set(None);
        }
        self.fs_tick.update(|t| *t += 1);
        self.bump_git();
    }

    /// Muestra `path` en el gestor de archivos del sistema (`""` abre la raíz).
    pub fn reveal_in_os(self, worktree: u64, path: String) {
        spawn_local(async move {
            if let Err(e) = ipc::reveal_path(worktree, path).await {
                self.report(e);
            }
        });
    }

    /// Pide confirmación con el modal de la app. Una petición nueva cancela la anterior.
    pub async fn ask(self, message: impl Into<String>) -> bool {
        self.choose(message, ["Aceptar"]).await == Some(0)
    }

    /// Cancelar / No guardar / Guardar (principal), como VS Code al cerrar un archivo.
    pub async fn ask_save(self, message: impl Into<String>) -> SaveAnswer {
        match self.choose(message, ["Guardar", "No guardar"]).await {
            Some(0) => SaveAnswer::Save,
            Some(_) => SaveAnswer::Discard,
            None => SaveAnswer::Cancel,
        }
    }

    /// Pide elegir entre varias opciones. `None` = cancelado (botón, Esc o fondo).
    pub async fn choose<const N: usize>(
        self,
        message: impl Into<String>,
        choices: [&str; N],
    ) -> Option<usize> {
        let message = message.into();
        if let Some(answer) = crate::bridge::dialog::e2e_auto_confirm(&message) {
            return answer.then_some(0);
        }
        let (tx, rx) = oneshot::channel();
        self.confirm.set(Some(ConfirmRequest {
            message,
            choices: choices.iter().map(|c| (*c).to_owned()).collect(),
            tx,
        }));
        rx.await.ok().flatten()
    }

    /// Responde la confirmación pendiente y cierra el modal.
    pub fn answer(&self, choice: Option<usize>) {
        if let Some(req) = self.confirm.try_update(Option::take).flatten() {
            let _ = req.tx.send(choice);
        }
    }

    /// Carga las preferencias guardadas y las aplica.
    pub fn load_settings(&self) {
        let s = prefs::load(STORAGE_KEY)
            .map(|t| Settings::parse(&t))
            .unwrap_or_default();
        prefs::apply_css_vars(s.css_vars());
        self.settings.set(s);
        if let Some(t) = prefs::load(PANES_STORAGE_KEY) {
            self.panes.set(Panes::parse(&t));
        }
        if let Some(t) = prefs::load(CENTER_STORAGE_KEY) {
            let center = CenterLayout::parse(&t);
            self.view.set(center.columns[0].active);
            self.center.set(center);
        }
    }

    /// Da el foco a la vista y la hace visible en su columna.
    pub fn show_view(&self, view: CenterView) {
        if !self.center.with_untracked(|c| c.is_visible(view)) {
            self.center.update(|c| c.activate(view));
            self.save_center();
        }
        self.view.set(view);
    }

    /// Mueve una pestaña central (arrastrar y soltar) y le da el foco.
    pub fn move_view(&self, view: CenterView, drop: DropTarget) {
        self.center.update(|c| c.move_view(view, drop));
        self.save_center();
        self.view.set(view);
    }

    fn save_center(&self) {
        prefs::save(
            CENTER_STORAGE_KEY,
            &self.center.with_untracked(CenterLayout::serialize),
        );
    }

    /// Guarda el lado y ancho actuales de los paneles.
    pub fn save_panes(&self) {
        prefs::save(PANES_STORAGE_KEY, &self.panes.get_untracked().serialize());
    }

    fn colors_key(project: &str) -> String {
        format!("gryphus.feature-colors.{project}")
    }

    fn order_key(project: &str) -> String {
        format!("gryphus.feature-order.{project}")
    }

    /// Carga los colores y el orden elegidos del proyecto abierto (solo si cambió de proyecto).
    fn load_feature_colors(&self, project: Option<String>) {
        if self.colors_project.with_value(|p| *p == project) {
            return;
        }
        let colors = project
            .as_deref()
            .and_then(|id| prefs::load(&Self::colors_key(id)))
            .map(|t| logic::parse_feature_colors(&t))
            .unwrap_or_default();
        let order = project
            .as_deref()
            .and_then(|id| prefs::load(&Self::order_key(id)))
            .map(|t| logic::parse_feature_order(&t))
            .unwrap_or_default();
        self.colors_project.set_value(project);
        self.feature_colors.set(colors);
        self.feature_order.set(order);
    }

    /// Features en el orden en que se muestran: el elegido a mano y las nuevas al final.
    pub fn features_in_order(&self) -> Vec<FeatureDto> {
        self.project.with(|p| {
            let Some(p) = p else { return Vec::new() };
            let ids: Vec<u64> = p.features.iter().map(|f| f.id).collect();
            self.feature_order
                .with(|saved| logic::ordered_features(&ids, saved))
                .into_iter()
                .filter_map(|id| logic::feature(p, id).cloned())
                .collect()
        })
    }

    /// Ids de las features en el orden mostrado (sin suscribirse).
    pub fn feature_ids_in_order(&self) -> Vec<u64> {
        let ids: Vec<u64> = self.project.with_untracked(|p| {
            p.iter()
                .flat_map(|p| p.features.iter().map(|f| f.id))
                .collect()
        });
        self.feature_order
            .with_untracked(|saved| logic::ordered_features(&ids, saved))
    }

    /// Coloca la feature `id` justo antes de `before` (`None`: al final) y lo recuerda.
    pub fn move_feature(&self, id: u64, before: Option<u64>) {
        let order = logic::move_feature_before(&self.feature_ids_in_order(), id, before);
        self.set_feature_order(order);
    }

    /// Sube (`delta` < 0) o baja la feature `id` y lo recuerda.
    pub fn shift_feature(&self, id: u64, delta: isize) {
        let order = logic::move_feature_by(&self.feature_ids_in_order(), id, delta);
        self.set_feature_order(order);
    }

    fn set_feature_order(&self, order: Vec<u64>) {
        if self.feature_ids_in_order() == order {
            return;
        }
        let Some(project) = self.colors_project.get_value() else {
            return;
        };
        prefs::save(
            &Self::order_key(&project),
            &logic::serialize_feature_order(&order),
        );
        self.feature_order.set(order);
    }

    /// Fija el color de una feature (`None` = el automático por posición) y lo recuerda.
    pub fn set_feature_color(&self, feature: u64, hue: Option<u16>) {
        let Some(project) = self.colors_project.get_value() else {
            return;
        };
        self.feature_colors
            .update(|c| match hue.filter(|h| logic::is_feature_hue(*h)) {
                Some(h) => {
                    c.insert(feature, h);
                }
                None => {
                    c.remove(&feature);
                }
            });
        // Sin las features que ya no existen, para no heredar el color si se reusa el id.
        let live: HashSet<u64> = self.project.with_untracked(|p| {
            p.iter()
                .flat_map(|p| p.features.iter().map(|f| f.id))
                .collect()
        });
        let text = self.feature_colors.with_untracked(|c| {
            let kept = c
                .iter()
                .filter(|(id, _)| live.contains(id))
                .map(|(id, h)| (*id, *h))
                .collect();
            logic::serialize_feature_colors(&kept)
        });
        prefs::save(&Self::colors_key(&project), &text);
    }

    /// Cambia el panel de lado (izquierda ⇄ derecha) y lo recuerda.
    pub fn toggle_pane_side(&self, pane: Pane) {
        self.panes.update(|p| p.toggle_side(pane));
        self.save_panes();
    }

    /// Aplica y guarda nuevas preferencias.
    pub fn set_settings(&self, s: Settings) {
        prefs::apply_css_vars(s.css_vars());
        prefs::save(STORAGE_KEY, &s.serialize());
        self.settings.set(s);
    }

    /// Abre un repositorio: en esta ventana si está vacía; si no, en otra (un proyecto por ventana).
    pub fn open_project(self, path: String) {
        if path.trim().is_empty() {
            return;
        }
        spawn_local(async move {
            match ipc::open_project(path).await {
                Ok(res) if !res.other_window => self.refresh_project(),
                Ok(_) => {}
                Err(e) => self.report(e),
            }
        });
    }

    /// Arranque: reabre el último proyecto (si lo hay) y luego carga el estado.
    /// La bienvenida no se muestra hasta saberlo (`loaded` sigue en `false`).
    pub fn restore_and_load(self) {
        spawn_local(async move {
            let _ = ipc::restore_last_project().await;
            self.refresh_project();
        });
    }

    /// Crea un proyecto nuevo (carpeta + repositorio git) y lo abre como
    /// [`Self::open_project`]. Devuelve el error para mostrarlo en el diálogo.
    pub async fn create_project(self, parent: String, name: String) -> Result<(), IpcError> {
        let res = ipc::create_project(parent, name).await?;
        if !res.other_window {
            self.refresh_project();
        }
        Ok(())
    }

    /// Diálogo nativo de carpeta y luego [`Self::open_project`].
    pub fn pick_and_open(self) {
        spawn_local(async move {
            match ipc::pick_folder().await {
                Ok(Some(folder)) => self.open_project(folder),
                Ok(None) => {}
                Err(e) => self.report(e),
            }
        });
    }

    /// Cierra el proyecto de la ventana y vuelve a la bienvenida.
    pub fn close_project(self) {
        spawn_local(async move {
            if let Err(e) = ipc::close_project().await {
                self.report(e);
            }
            self.selected_agent.set(None);
            self.selected_feature.set(None);
            self.active_worktree.set(None);
            self.open_file.set(None);
            self.open_files.set(Vec::new());
            self.dirty_files.set(HashSet::new());
            self.status.set(Vec::new());
            self.overview.set(None);
            self.expanded.set(HashSet::new());
            self.finder_open.set(false);
            self.show_view(CenterView::Agent);
            self.refresh_project();
        });
    }

    /// Qué se perdería al cerrar (agentes activos, cambios sin guardar), o `None`.
    pub fn close_warning(&self) -> Option<String> {
        let active = self.project.with_untracked(|p| {
            p.as_ref().map_or(0, |p| {
                p.agents.iter().filter(|a| a.status.is_active()).count()
            })
        });
        let mut parts = Vec::new();
        if active > 0 {
            parts.push(format!("se detendrán {active} agente(s) en ejecución"));
        }
        let unsaved = self.dirty_files.with_untracked(HashSet::len);
        if unsaved > 0 {
            parts.push(format!(
                "se perderán los cambios sin guardar de {unsaved} archivo(s)"
            ));
        }
        (!parts.is_empty()).then(|| format!("Al cerrar, {}. ¿Continuar?", parts.join(" y ")))
    }

    pub fn is_expanded(&self, worktree: u64, path: &str) -> bool {
        self.expanded
            .with(|set| set.contains(&(worktree, path.to_owned())))
    }

    pub fn toggle_expanded(&self, worktree: u64, path: &str) {
        self.expanded.update(|set| {
            let key = (worktree, path.to_owned());
            if !set.remove(&key) {
                set.insert(key);
            }
        });
    }

    pub fn report(&self, e: IpcError) {
        self.error.set(Some(format!("{} — {}", e.message, e.code)));
    }

    pub fn bump_git(&self) {
        self.git_tick.update(|t| *t += 1);
    }

    /// Vuelve a pedir el proyecto y corrige la selección si algo desapareció.
    pub fn refresh_project(self) {
        self.project_req.update_value(|n| *n += 1);
        let req = self.project_req.get_value();
        spawn_local(async move {
            let res = ipc::get_project().await;
            if self.project_req.get_value() != req {
                return; // ya hay una petición más reciente en curso
            }
            match res {
                Ok(project) => {
                    self.load_feature_colors(project.as_ref().map(|p| p.id.clone()));
                    self.project.set(project);
                    self.loaded.set(true);
                    self.fix_selection();
                    self.bump_git();
                }
                Err(e) => {
                    self.loaded.set(true);
                    self.report(e);
                }
            }
        });
    }

    fn fix_selection(&self) {
        self.project.with_untracked(|p| {
            let Some(p) = p else { return };
            let active_ok = self
                .active_worktree
                .get_untracked()
                .and_then(|id| logic::worktree(p, id))
                .is_some_and(|w| !w.missing);
            if !active_ok {
                self.active_worktree
                    .set(logic::main_worktree(p).map(|w| w.id));
            }
            if let Some(agent) = self.selected_agent.get_untracked() {
                if !p.agents.iter().any(|a| a.id == agent) {
                    self.selected_agent.set(None);
                }
            }
            if let Some(f) = self.selected_feature.get_untracked() {
                if logic::feature(p, f).is_none() {
                    self.selected_feature.set(None);
                }
            }
        });
    }

    /// Vuelve a pedir las terminales y mantiene una visible si queda alguna.
    pub fn refresh_terminals(self) {
        self.terminals_req.update_value(|n| *n += 1);
        let req = self.terminals_req.get_value();
        spawn_local(async move {
            let res = ipc::list_terminals().await;
            if self.terminals_req.try_get_value() != Some(req) {
                return;
            }
            match res {
                Ok(list) => {
                    let active = crate::publish::pick_terminal(
                        &list,
                        self.active_terminal.get_untracked(),
                        self.active_worktree.get_untracked(),
                    );
                    self.terminals.set(list);
                    if self.active_terminal.get_untracked() != active {
                        self.active_terminal.set(active);
                    }
                }
                // Sin proyecto (ventana recién abierta): nada que mostrar.
                Err(e) if e.code == "NO_PROJECT" => self.terminals.set(Vec::new()),
                Err(e) => self.report(e),
            }
        });
    }

    /// Abre una terminal (`shell = None`: la predeterminada) en el worktree activo y
    /// la muestra.
    pub fn open_terminal(self, shell: Option<String>) {
        let Some(worktree) = self.active_worktree.get_untracked() else {
            self.error.set(Some(
                "Selecciona una feature o un worktree para abrir una terminal.".into(),
            ));
            return;
        };
        spawn_local(async move {
            match ipc::open_terminal(worktree, shell, 120, 32).await {
                Ok(t) => {
                    let id = t.id;
                    self.terminals.update(|ts| {
                        if !ts.iter().any(|x| x.id == id) {
                            ts.push(t);
                        }
                    });
                    self.active_terminal.set(Some(id));
                    self.show_view(CenterView::Terminal);
                }
                Err(e) => self.report(e),
            }
        });
    }

    /// Cierra la terminal (termina su proceso) y muestra la vecina.
    pub fn close_terminal(self, id: u64) {
        let next = self.terminals.with_untracked(|ts| {
            let idx = ts.iter().position(|t| t.id == id)?;
            let rest: Vec<&TerminalDto> = ts.iter().filter(|t| t.id != id).collect();
            logic::tab_after_close(rest.len(), idx).map(|i| rest[i].id)
        });
        self.terminals.update(|ts| ts.retain(|t| t.id != id));
        if self.active_terminal.get_untracked() == Some(id) {
            self.active_terminal.set(next);
        }
        spawn_local(async move {
            match ipc::close_terminal(id).await {
                Ok(()) => {}
                Err(e) if e.code == "TERMINAL_NOT_FOUND" => {}
                Err(e) => self.report(e),
            }
        });
    }

    pub fn select_agent(&self, agent: u64, worktree: u64, feature: u64) {
        self.agent_seen(agent);
        self.selected_agent.set(Some(agent));
        self.selected_feature.set(Some(feature));
        self.active_worktree.set(Some(worktree));
        self.show_view(CenterView::Agent);
    }
}
