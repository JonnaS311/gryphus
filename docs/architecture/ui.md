# Frontend (`ui/`)

**Leptos 0.8 en modo CSR, compilado a WASM con Trunk.** Todo en Rust salvo un pegamento JS mínimo para xterm.js y CodeMirror 6. Ver [ADR-010](../decisions.md#adr-010--leptos-csr-wasm-para-la-ui).

## Estructura

```
ui/
├─ index.html, style.css, Trunk.toml
├─ js/                 pegamento JS (npm + esbuild): src/index.js, src/stream.js, test/
├─ vendor/             gryphus-js.js + .css generados por `npm run build` (versionados:
│                      compilar la app no requiere Node)
└─ src/
   ├─ main.rs          monta <App/>
   ├─ app.rs           bienvenida o espacio de trabajo, eventos de Rust, atajos
   ├─ store.rs         estado global (señales): proyecto, selección, vista, status, ticks
   ├─ logic.rs         reglas de presentación PURAS (con pruebas nativas)
   ├─ diff_tree.rs     árbol de carpetas de la lista de archivos del diff (puro)
   ├─ find.rs          buscar texto en el diff y marcar los aciertos (puro)
   ├─ fuzzy.rs         búsqueda difusa de rutas del buscador de archivos (puro)
   ├─ publish.rs       qué muestra el panel de publicación: acción de la branch, textos,
   │                   casillas del commit, errores legibles y títulos de consolas (puro)
   ├─ layout.rs        CenterView (pestañas) y atajos
   ├─ ipc.rs           API tipada del backend (única capa que llama al bridge de Tauri)
   ├─ bridge/          ÚNICO lugar con wasm-bindgen / js-sys / web-sys
   │  ├─ tauri.rs      invoke, invoke_with_channel, listen
   │  ├─ xterm.rs      Terminal (`TerminalKind::Agent` o `Shell`) + TerminalChannel
   │  ├─ editor.rs     Editor (CodeMirror)
│  ├─ glue.rs       carga bajo demanda de ui/vendor/gryphus-js.js
│  ├─ perf.rs       performance.mark (medición del arranque)
   │  └─ dialog.rs     confirm()
   ├─ panels/          agents.rs (izquierda), explorer.rs (derecha), statusbar.rs,
   │                   navbar.rs (menú Proyecto), new_project.rs, finder.rs (Ctrl+G),
   │                   logo.rs (símbolo de Gryphus, ver docs/brand)
   └─ views/           main_view.rs, terminal.rs (agente), editor.rs, diff.rs,
                       publish.rs (panel de publicación del diff), shell.rs (vista
                       Terminal: consolas del sistema), welcome.rs
```

Reglas (verificadas por `tools/arch-guard`):
- **Solo `bridge/` toca JS.**
- **Solo `ipc.rs` llama al bridge de Tauri.** Paneles y vistas usan `store` e `ipc`.
- **El estado de negocio vive en Rust.** `store` es caché de lo que devuelve el backend más estado puro de UI (pestaña, selección, carpetas expandidas).

## Layout

| Zona | Componente | Datos |
|---|---|---|
| Izquierda | `AgentsPanel` → `FeatureItem` → `WorktreeRow`, `AgentRow`, `NewAgent`; `NewFeatureForm` | `get_project`; eventos `feature:*`, `agent:status`, `worktrees:changed` |
| Centro | `MainView` con pestañas `AgentTerminal`, `CodeEditor`, `DiffView` y `TerminalView` repartidas en columnas (las cuatro montadas; se colocan con CSS grid y se ocultan con CSS) | `attach_agent`, `read_file`/`write_file`, `git_diff`, `branch_status`, `git_commit`, `git_push`, `pull_request`, `open_terminal`, `attach_terminal` |
| Derecha | `Explorer` → `TreeDir`/`TreeEntry` recursivos y perezosos | `list_dir`, `git_status`, `fs:changed` |
| Abajo | `StatusBar` (branch, ↑↓, cambios, agentes activos, ruta) | `git_overview`, `git_status` |
| Sin proyecto | `Welcome` (diálogo nativo, ruta escrita o Nuevo proyecto) | `pick_folder`, `open_project`, `create_project` |
| Arriba | `Navbar`: menú **Proyecto** (Nuevo proyecto…, Abrir proyecto…, Buscar archivo…, Cerrar proyecto) y Configuración | `create_project`, `pick_folder`, `open_project`, `close_project` |
| Encima | `FileFinder` (Ctrl+G) | `list_files` |

**Fila de un agente:** el icono de su proveedor (Claude, OpenCode, Codex o Antigravity; `panels/agent_icon.rs`) hace de indicador de estado: verde activo, gris detenido o terminado, amarillo al arrancar y rojo si falló. El proveedor y el estado se leen en su tooltip; la fila solo muestra el nombre y las acciones.

**Worktree activo:** el del agente seleccionado o el que se elija en el panel izquierdo. El explorador, el diff y la barra de estado lo siguen.

**Paneles acoplables:** Features y Explorador se redimensionan arrastrando su divisor (doble clic lo devuelve al ancho por defecto) y se cambian de lado con los botones de la barra de estado; ambos pueden quedar del mismo lado. El ancho se limita a 180–640 px y siempre deja al menos 320 px a la vista central. Lado y ancho (`layout::Panes`, lógica pura con pruebas) se guardan en `localStorage` (`gryphus.panes`). Se reordenan con `order` de flexbox, así que moverlos no los remonta. Las clases `.pane-left`/`.pane-right` identifican el panel, no su lado.

**Columnas centrales:** arrastrar una pestaña (Agente, Editor, Diff o Terminal) muestra zonas de soltar sobre cada columna: el borde izquierdo o derecho la abre en una columna nueva a ese lado, y la barra superior o el centro la juntan como pestaña de esa columna. Así se vuelve al estado inicial. Las columnas vacías desaparecen (máximo tres). El reparto (`layout::CenterLayout`, lógica pura con pruebas) se guarda en `localStorage` (`gryphus.center`). `store.view` es la vista **con foco** (la última elegida o tocada) y se cambia con `Store::show_view`; para saber si una vista se ve se usa `center.is_visible`. Cada vista se coloca con `grid-column`, así que moverla no la remonta: la terminal y el editor conservan su estado.

**Orden de las features:** se arrastra la cabecera de una feature (más de 6 px) para cambiarla de posición; una línea marca dónde caerá y Esc cancela. También "Mover arriba" / "Mover abajo" en su menú contextual. Como el color, es preferencia de la UI: se guarda por proyecto en `localStorage` (`gryphus.feature-order.<id del proyecto>`, lógica pura en `logic::ordered_features` y `move_feature_*`); las features nuevas aparecen al final.

**Diff:** la lista de archivos es un árbol de carpetas como el de GitHub (`diff_tree`): carpetas primero y luego archivos, por nombre, y las cadenas de carpetas con una sola subcarpeta en una fila (`config/email_templates/es`). Las carpetas se contraen con un clic y el diff muestra los archivos en el mismo orden. La cabecera de cada archivo tiene, junto a los contadores +/−, un botón que copia su ruta relativa (`Store::path_to_clipboard`, la misma que "Copiar ruta relativa" del explorador, con el separador del sistema); el icono pasa a ✓ un momento y el clic no pliega el archivo. Ctrl+F abre una barra de búsqueda (aciertos marcados, "n de m", Enter / Mayús+Enter, distinguir mayúsculas, Esc cierra): los aciertos se agrupan por hunk (`Memo`), así que recorrerlos solo repinta los hunks afectados, y los colores de sintaxis de cada hunk se calculan una vez.

**Publicar (vista Diff):** un selector segmentado elige qué comparar: *Sin commit (n)* o *Desde `<base>` (n commits)*. La columna izquierda (`views/publish.rs`, con la lógica en `publish.rs`) tiene la tarjeta de la branch (base elegible, estado respecto al upstream, chip de la PR y una única acción principal: Publicar → Push → Crear PR → Ver PR → Archivar), la caja de commit (Ctrl+Enter, *Commit (n)*, *Commit y push*), casillas por archivo y por carpeta (tres estados) y el diálogo de la pull request. Sin cambios hay un estado vacío que explica la situación ("Todo está commiteado · ↑1 por subir") y lleva a los cambios de la branch. Ver [git.md](git.md#publicar-commit-push-y-pull-request).

**Terminal:** consolas del sistema (zsh, bash, PowerShell, Git Bash, WSL…) abiertas en el worktree activo, con pestañas como las del editor. El "+" lista las consolas instaladas, que el backend detecta en cada apertura (`list_shells`); sin consolas abiertas, el estado vacío las ofrece directamente. Una sola xterm (`TerminalKind::Shell`), aparte de la del agente: al cambiar de pestaña se reinicia y se reconecta (`attach_terminal` reenvía el scrollback). Al salir de la consola la pestaña queda como terminada; borrar la feature o cerrar el proyecto cierra sus consolas. Soltar archivos o pegarlos escribe sus rutas, como en la terminal del agente.

**Nuevo proyecto:** pide el nombre de la carpeta y la ubicación (propone la última usada o la carpeta que contiene el proyecto abierto). `create_project` crea la carpeta con un repositorio git y un commit inicial vacío, y la abre como `open_project`.

**Color de las features:** por defecto sale de su orden de creación (`logic::feature_hue`), no del orden mostrado: así no cambia al moverla. Clic derecho en la cabecera abre un selector limitado a esa misma paleta (`logic::FEATURE_HUES`) y "Color automático" para volver al de la posición. Es preferencia de la UI: se guarda en `localStorage` por proyecto (`gryphus.feature-colors.<id del proyecto>`), sin tocar el backend.

## Flujo de datos

- **Eventos → señales:** `feature:*` y `worktrees:changed` recargan el proyecto. `agent:status` actualiza el estado del agente en sitio. `fs:changed` incrementa `fs_tick`, con lo que los directorios visibles se vuelven a listar y el archivo abierto se recarga si no tiene cambios sin guardar. `git:changed` del worktree activo incrementa `git_tick`, que recarga status, resumen y diff.
- **Salida de agentes sin pasar por WASM:** `Terminal::channel()` crea un `Channel` de Tauri en JS cuyo `onmessage` decodifica el formato binario y escribe directo en xterm. La entrada (`onData`) y el tamaño (`onResize`) sí pasan por Rust → `agent_input` / `agent_resize`.
- **Una terminal por ventana:** al cambiar de agente se reinicia y se vuelve a conectar; el backend reenvía el scrollback.
- **Enlaces de la terminal:** un clic en un hipervínculo (OSC 8, como la URL de un PR que imprime Claude Code) lo abre en el navegador del sistema sin preguntar (`ui/js/src/links.js` → `open_url`). xterm.js, por defecto, pedía confirmación con `confirm()` y luego usaba `window.open`, que en la webview no abre el navegador. Solo `http` y `https`; el backend lo vuelve a comprobar.
- **Editor:** Ctrl+S guarda (escritura atómica en Rust). Un indicador ● marca cambios sin guardar. Cargar otro archivo reinicia el historial de deshacer.
- **Arrastrar desde el explorador:** una fila arrastrada (más de 6 px) se puede soltar en la terminal del agente (escribe su ruta: relativa si el agente trabaja en ese worktree, absoluta si no), en el editor (abre el archivo; las carpetas no) o en otra carpeta del árbol (la mueve con `move_path`; nunca sobrescribe, y no se puede soltar en su propia carpeta ni dentro de sí misma). Una etiqueta sigue al puntero con lo que pasará al soltar; Esc cancela. Va con eventos del puntero (`panels/explorer.rs`, destino en `dnd::entry_target`), no con HTML5 drag & drop: con el soltar de archivos de Tauri activo, WebView2 no entrega los `drop` internos. Mover un archivo con cambios sin guardar se bloquea, como al renombrar.
- **Explorador:** carga un nivel por expansión. El estado expandido vive en el `store`, así que sobrevive a las recargas causadas por cambios en disco (este fallo lo detectaron las pruebas e2e). Un listado solo se reemplaza si cambió.

## Eficiencia

- Una sola instancia de xterm (WebGL, con DOM como respaldo) y una de CodeMirror por ventana.
- Los bytes de salida van del backend a xterm sin copias en WASM ni JSON.
- Árbol perezoso y listas que solo se repintan si cambian.
- WASM de release con `opt-level = "z"`, LTO y `wasm-opt`.
- El pegamento JS (1,7 MB: xterm + CodeMirror con ~40 lenguajes; el mapa nombre → lenguaje está en `ui/js/src/languages.js`) **no está en el camino crítico del arranque**. `bridge/glue.rs` lo inyecta bajo demanda y `App` lo precarga en segundo plano tras montar la UI; `Terminal::create` y `Editor::create` esperan a que esté listo.

## Atajos

| Atajo (Windows/Linux) | macOS | Acción |
|---|---|---|
| `Ctrl+1/2/3/4` | `⌘1/2/3/4` | Pestaña Agente / Editor / Diff / Terminal (la muestra en su columna y le da el foco) |
| `Ctrl+S` | `⌘S` | Guardar (en el editor) |
| `Ctrl+W` | `⌘W` | Cerrar la pestaña del editor |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | igual | Siguiente / anterior pestaña del editor |
| `Ctrl+F` | `⌘F` o `Ctrl+F` | Buscar en el editor (panel de CodeMirror, en español) o en el diff, según la vista con el foco |
| `Ctrl+G` | `⌘G` o `Ctrl+G` | Buscador de archivos del worktree activo (en la terminal, Ctrl+G sigue siendo del agente) |

`bridge::dom::primary_mod` decide el modificador (⌘ si el user agent es de Mac); los de búsqueda los decide `layout::SearchKey` (lógica pura). En el editor, ⌘G/Ctrl+G no hace "siguiente coincidencia" de CodeMirror (Enter y F3 sí) para que llegue al buscador de archivos. En macOS la app define su propio menú (`src-tauri/src/menu.rs`) con el menú Edición, sin el cual el WebView no recibe ⌘C/⌘V. No incluye "Cerrar ventana" con ⌘W, para que ⌘W llegue al editor, y su "Salir" (⌘Q) cierra cada ventana pasando por la guarda de cierre.

## Pegamento JS (`ui/js`)

```
cd ui/js && npm install && npm test && npm run build   # regenera ui/vendor/
```

Expone `window.GryphusJs.createTerminal`, `createEditor` y `debugTerminalText(name)` (gancho para e2e; `name` es `agent` o `shell`, cada xterm se registra con el suyo). `src/stream.js` decodifica el mismo formato que `gryphus_ipc::stream`; `npm test` lo verifica.

## Pruebas

| Nivel | Qué |
|---|---|
| `cargo test -p gryphus-ui` | `logic.rs`, `layout.rs`, `diff_tree.rs`, `find.rs`, `fuzzy.rs` e `icons.rs` (nativo, sin navegador) |
| `npm test` en `ui/js` | decodificador del formato binario |
| e2e (`gryphus-e2e`) | la UI real dentro de la app: ver [testing.md](../testing.md#e2e) |

Desviación del plan: no hay pruebas de componentes con `wasm-bindgen-test`. Los componentes se cubren con e2e contra la app real, que además verifican la integración con xterm, CodeMirror y Tauri. Esa integración no se probaría en un navegador aislado.
