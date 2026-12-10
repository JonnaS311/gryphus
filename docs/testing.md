# Estrategia de pruebas

Todo el desarrollo es **orientado a pruebas (TDD)**: primero la prueba que falla, luego el código mínimo, luego refactor. Objetivo: que ningún cambio rompa el sistema sin que CI lo detecte.

## Pirámide

| Nivel | Dónde | Qué prueba | Herramientas | Velocidad |
|---|---|---|---|---|
| Unitarias de dominio | `gryphus-core` | Invariantes, transiciones de estado, validaciones | `cargo test`, `proptest` | ms |
| Unitarias de casos de uso | `gryphus-app` | Orquestación con **fakes** de todos los puertos | `gryphus-testkit` | ms |
| Contrato de puertos | `gryphus-testkit` | Una suite por puerto que corren el fake **y** el adaptador real | macros de suite compartida | ms–s |
| Integración de adaptadores | `gryphus-git`, `-agents`, `-fs`, `-store` | IO real: repos git temporales, PTY con `fake-agent`, disco temporal | `tempfile`, `fake-agent` | s |
| Backend completo | `src-tauri/tests/backend.rs` | Casos de uso con **todos** los adaptadores reales, sin UI | `TempRepo`, `fake-agent` | s |
| UI lógica | `ui/src/logic.rs` | Reglas de presentación puras | `cargo test` (nativo) | ms |
| Pegamento JS | `ui/js/test` | Decodificador del formato binario de salida | `node --test` | ms |
| E2E | `e2e/` | App real (WebView) completa, flujos de usuario | Rust + `fantoccini` + `tauri-driver` | s |

Estado actual: **512 pruebas** en `cargo test --workspace`, todas en verde. Incluyen las 26 e2e, que sin `GRYPHUS_E2E=1` se cuentan pero no hacen nada. Aparte hay 17 pruebas de JS. Las pruebas de componentes con `wasm-bindgen-test` previstas al inicio se sustituyeron por e2e contra la app real (ver [ui.md](architecture/ui.md#pruebas)).

## Pruebas de contrato

Cada puerto tiene una suite de comportamiento escrita una sola vez en `gryphus-testkit/src/contracts/`. La deben pasar **el fake y el adaptador real**. Así el fake que usa `gryphus-app` en sus pruebas no puede divergir del real: si divergen, falla el contrato y no una prueba de alto nivel de forma misteriosa.

Cada suite tiene dos partes:

- Un **harness**: un trait que dice cómo obtener el puerto y cómo preparar el escenario desde fuera de él (escribir un archivo, hacer un commit…).
- Una **macro** que genera un `#[test]` por caso, para que cada caso aparezca con su nombre en la salida.

```rust
// En las pruebas de un adaptador (p. ej. crates/gryphus-git/tests/contract.rs)
struct Harness { repo: TempRepo, git: GixGit }
impl gryphus_testkit::GitHarness for Harness { /* port(), root(), write_file(), commit_all()… */ }
gryphus_testkit::git_contract!(Harness::new);
```

| Suite | Macro | Casos | Semántica que fija |
|---|---|---|---|
| `GitPort` | `git_contract!` | 26 | worktrees y branches, errores `AlreadyExists`/`Conflict`/`NotFound`, status con untracked/modified/deleted, diff contra HEAD y contra merge-base, **diff incluye archivos sin seguimiento**, `DiffLine` sin salto de línea; commit de todo o de algunos archivos (incluidos borrados), commits de la branch, push que publica y sigue la branch, push rechazado si el remoto avanzó (`Conflict`), sin remoto (`NotFound`), branch por defecto desde `origin/HEAD` |
| `FsPort` | `fs_contract!` | 15 | orden (directorios primero, sin distinguir mayúsculas), `.git` oculto, `.gitignore`, `Text`/`Binary`/`TooLarge`, escritura que crea padres, renombrar y copiar sin sobrescribir, watcher con cancelación |
| `StorePort` | `store_contract!` | 6 | ida y vuelta, sobrescritura, config por defecto, `Corrupted` si el JSON es ilegible o viola invariantes |
| `AgentRuntimePort` | `agents_contract!` | 10 | Scrollback antes que Data, eco, código de salida, `on_exit` exactamente una vez, flood completo y en orden, relanzar, `Unavailable`, `NotFound` |

Estado actual: los 57 casos pasan **contra los fakes y contra los adaptadores reales** (`CliGit`, `LocalFs`, `JsonStore`, `PtyRuntime` con ConPTY).

La eficacia de los contratos está comprobada: al quitar del `FakeGit` el reporte de archivos borrados, falla exactamente `status_reports_untracked_modified_and_deleted` con un diff claro.

## Fakes (`gryphus-testkit::fakes`)

| Fake | Modelo | Ganchos para pruebas |
|---|---|---|
| `FakeGit` | commits, branches y worktrees en memoria; diff por LCS; un remoto opcional con sus branches y upstreams | `write_file`, `delete_file`, `commit_all`, `create_branch`, `add_remote`, `set_remote_head`, `push_from_elsewhere` |
| `FakeHosting` | pull requests en memoria (una abierta por branch: otra → `AlreadyExists`) | `created`, `set_state` (p. ej. fusionarla) |
| `FakeFs` | árbol en memoria; `.gitignore` simplificado (nombres exactos y `dir/`) | `write_raw` (cambio externo que avisa a los watchers), `create_dir`, `with_limit` |
| `FakeStore` | guarda **JSON** en memoria (ejercita la serialización real) | `write_raw_project`, `with_config`, `save_count` |
| `FakeAgentRuntime` | interpreta el lenguaje de `fake-agent` de forma síncrona | `emit`, `finish`, `spawned`, `written`, `size`, `allow_program` |

Todos tienen `fail_next(err)` para simular el fallo de la próxima llamada.

## Fixtures y utilidades

- `TempRepo::new()`: repo git **real** en un directorio temporal, con una configuración aislada (`GIT_CONFIG_GLOBAL`, `GIT_CONFIG_NOSYSTEM`). Arranca en `main` con un commit que contiene `README.md` = `"hola\n"`. Tiene `write_file`, `delete_file`, `commit_all`, `create_branch`, `add_worktree`, `add_remote` (un repo `--bare` como `origin`), `set_remote_head`, `push_from_elsewhere` (otro clon sube un commit) y `git(cwd, args)`. Se borra al soltarse.
- `fake-agent`: CLI de agente determinista (ver [agents.md](architecture/agents.md#agente-falso-para-pruebas)). Su lenguaje vive en `gryphus_testkit::agent_script` y lo comparten el binario y `FakeAgentRuntime`.
- `RecordingEventSink`, `CollectingChunkSink`, `CollectingFsSink`: acumulan lo recibido para hacer aserciones.
- `wait_until(timeout, cond)` para efectos asíncronos, y `strip_ansi(bytes)` para comparar salida de terminal (ConPTY añade secuencias VT).

## E2E

Las pruebas e2e están **en Rust** (`e2e/`, crate `gryphus-e2e`, cliente WebDriver `fantoccini`). Arrancan la app real a través de `tauri-driver` y la controlan como un usuario: clics, teclado en xterm y CodeMirror, lectura del DOM y capturas solo de la WebView (en `target/e2e-screens/`).

Cada prueba prepara:
- un repo git temporal (`TempRepo`);
- un `GRYPHUS_DATA_DIR` propio, para no tocar los datos reales del usuario, cuya `config.toml` apunta los tres proveedores a `fake-agent`.

Las confirmaciones nativas se aceptan sustituyendo `window.confirm` y quedan registradas para hacer aserciones. El texto de la terminal se lee con `GryphusJs.debugTerminalText()`, porque WebGL no deja texto en el DOM.

```powershell
# Requisitos (una vez)
cargo install tauri-driver --locked
# Windows: msedgedriver de la MISMA versión que WebView2, en target/e2e-tools/msedgedriver-<versión>/
#          (o su ruta en GRYPHUS_NATIVE_DRIVER). Linux: WebKitWebDriver (paquete webkit2gtk-driver).

# Ejecutar (compila la app con el frontend embebido en target/e2e)
$env:GRYPHUS_E2E = "1"; cargo test -p gryphus-e2e -- --nocapture
```

Sin `GRYPHUS_E2E=1` se omiten, así `cargo test --workspace` sigue siendo rápido.

### Cuando una e2e falla

Toda e2e que falla con la app abierta deja un informe, sin hacer nada en la prueba: `App` lo genera al destruirse durante el pánico. Va en `target/e2e-failures/<prueba>/`:

| Archivo | Contenido |
|---|---|
| `pantalla.png` | Captura de la WebView en el momento del fallo |
| `dom.html` | HTML completo |
| `eventos.txt` | Últimos ~400 eventos: teclas (con modificadores y destino), `beforeinput`, cambios de foco, errores de JS, promesas rechazadas, `console.error` / `console.warn` |
| `terminal.txt` | Texto de la terminal del agente |
| `tauri-driver.log` | Log del driver y de la app (stdout/stderr) |

Además se imprime un resumen en la salida de la prueba (URL, elemento con foco, toast o confirmación abiertos, errores, últimos eventos y final de la terminal), así el log de CI ya dice por qué falló. En CI la carpeta se sube como artefacto `e2e-<suite>`. El registro de eventos (`RECORDER` en `e2e/tests/common/mod.rs`) se instala al arrancar y antes de cada clic o tecla, porque abrir un proyecto recarga la página.

`explorer_copy_paths_and_reveal` no abre el gestor de archivos por defecto (dejaría ventanas abiertas). Con `GRYPHUS_E2E_REVEAL=1` (solo Windows) pulsa "Mostrar en el Explorador", comprueba vía `Shell.Application` que la ventana tiene el archivo seleccionado y la cierra.

### Flujos obligatorios

Corren contra el binario real con config que apunta los tres proveedores a `fake-agent`:

1. Abrir proyecto → los tres paneles cargan; el explorador muestra la raíz.
2. Abrir el mismo proyecto dos veces → se enfoca la ventana existente (no hay segunda ventana).
3. Crear feature con worktree nuevo → aparece en el panel, la branch existe en git.
4. Lanzar agente → la terminal muestra el banner; escribir texto produce eco.
5. El agente escribe un archivo → aparece en el explorador y en la vista diff.
6. Editar y guardar un archivo en el editor → el diff lo refleja.
7. Detener agente → estado `Exited`; reiniciar → vuelve a `Running`.
8. Eliminar la feature con el agente activo → avisa de que se cerrará su consola, lo detiene y la elimina.
9. Cerrar y reabrir → features y agentes persistidos (agentes en `Exited`).
10. Configuración → agente inicial: crear una feature lanza ese agente; con `Ninguno` no se lanza.
11. Clic en la cabecera de una feature la contrae y expande; cada feature tiene un color distinto.
12. Clic derecho en un agente → renombrar; los agentes nacen con un nombre (no `proveedor #id`).
13. Explorador con clic derecho: renombrar (Escape cancela; una carpeta renombrada sigue expandida y su pestaña del editor pasa a la ruta nueva; con cambios sin guardar no se renombra), copiar y pegar (`nombre copia.ext` si choca; dentro de una carpeta).
14. Archivos de fuera de la app (`e2e/tests/explorer.rs`): soltarlos en el explorador los copia (en la carpeta bajo el puntero, en la de un archivo o en la raíz, resaltando el destino); archivos copiados en el sistema se pegan con "Pegar" o Ctrl+V; "Copiar" deja la ruta en el portapapeles del sistema. En la terminal del agente, soltar o pegar archivos escribe sus rutas (con comillas si hace falta) y pegar texto sigue funcionando. El arrastre se simula emitiendo `tauri://drag-*` (WebDriver no arrastra desde fuera de la ventana) y el portapapeles del sistema se prepara con `arboard`.
15. Arrastrar filas del explorador de Gryphus (`dragging_explorer_rows_moves_opens_and_writes_paths`): a otra carpeta la mueve (a la zona vacía, a la raíz) y no deja soltar una carpeta dentro de sí misma; al editor abre el archivo (una carpeta no); a la terminal escribe la ruta relativa al worktree del agente. Se comprueban el resaltado del destino, la fila atenuada y la etiqueta junto al puntero. El arrastre se simula con `PointerEvent` sintéticos (`App::drag_over` / `release_pointer`), los mismos que usa la UI.

16. Terminal del agente (`e2e/tests/terminal.rs`): al cambiar de agente y volver, su pantalla se ve aunque el scrollback ya no la contenga (`GRYPHUS_SCROLLBACK_BYTES=256` y `::spin` lo llenan de cuadros de un indicador; la recupera el resize que manda la terminal al conectarse, porque ConPTY repinta la pantalla completa). Pegar sin texto ni archivos (una captura) manda al CLI la tecla de pegar imagen: Alt+V para Claude Code en Windows, Ctrl+V en el resto (se observa la petición IPC `agent_input` interceptando `fetch`, porque `window.__TAURI__` está congelado).
17. Sin reborde negro en la terminal (`terminal_has_no_black_border`): con scrollback, ningún elemento visible dentro de `.terminal` tiene fondo o sombra negros (en xterm 6 `.xterm-viewport` cubría el padding del contenedor con `#000`).
18. Publicar desde el diff (`e2e/tests/publish.rs`): las casillas eligen qué entra en el commit (desmarcar un archivo lo deja fuera; Ctrl+Enter hace el commit del resto); sin cambios, el estado vacío lleva a los cambios de la branch. Con un remoto `--bare`, *Commit y push* publica la branch; *Crear pull request* abre el diálogo con el título sugerido y llama a un `gh` falso (`GRYPHUS_GH`: un script que registra sus argumentos y recuerda la PR creada); al marcarla como fusionada y devolver el foco a la ventana, *Archivar feature* borra el worktree y conserva la branch. Un push rechazado (otro clon subió antes) se explica en el panel. La app recibe la configuración de git del repo de prueba (`Fixture::with_repo_git_config`): sin autor, el commit fallaría en CI.
19. Consolas del sistema (`e2e/tests/shell.rs`): la pestaña Terminal va junto a Diff; el "+" lista las consolas instaladas y abre la predeterminada en el worktree de la feature (`echo GRYPHUS_$((40+2))` y `pwd`, leídos con `debugTerminalText('shell')`); cada pestaña conserva su salida al volver a ella; `exit` la marca como terminada y "Cerrar" la quita; borrar la feature cierra sus consolas.

Los 9 flujos se cubren con 3 pruebas en `e2e/tests/flows.rs`: `open_project_once_per_window` (1-2), `feature_agent_editor_and_diff` (3-8) y `state_persists_across_restarts` (9). **Estado: pasan en Windows 11 (WebView2 158) en ~16 s.**

Las e2e ya detectaron un fallo real: el explorador colapsaba las carpetas abiertas con cada cambio en disco.

> En CI las e2e corren **solo en Linux** (WebKitGTK bajo xvfb, `ubuntu-24.04`), una suite por runner en paralelo; Windows y macOS quedan cubiertos por las pruebas unitarias y de integración. En macOS no hay driver de WKWebView. En local corren también en Windows con `GRYPHUS_E2E=1`. Seguimiento en [#6](https://github.com/JonnaS311/gryphus/issues/6).

## Guardias de arquitectura

- Un test en CI (`cargo metadata` + script) falla si se viola la [regla de dependencias](architecture/overview.md#regla-de-dependencias), p. ej. si `gryphus-app` depende de `gryphus-git`.
- `cargo clippy -D warnings` y `cargo fmt --check` (incluye la UI, `--target wasm32-unknown-unknown`).
- Otra guardia comprueba que `wasm-bindgen`/`js-sys`/`web-sys` solo se importan en `ui/src/bridge/`.
- El contrato IPC no necesita comprobación aparte: `gryphus-ipc` es compartido y cualquier cambio incompatible falla al compilar.
- Benchmarks (`criterion`) de status, diff y throughput PTY; CI falla con regresiones > 20 % respecto a la línea base.

## Cobertura

Todo PR debe pasar las pruebas unitarias y de integración (`cargo test --workspace --exclude gryphus-e2e`) en Windows, Linux y macOS. En Linux, CI las ejecuta instrumentadas con `cargo cov`, que falla si alguna prueba falla o si la cobertura de líneas baja del **85 %**.

```powershell
# Una vez
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov

cargo cov --summary-only   # resumen por archivo y gate del 85 %
cargo cov --open           # informe HTML
```

`cargo cov` es un alias definido en `.cargo/config.toml`. Mide todo el código Rust salvo lo que solo puede ejercitarse con la app real (e2e) y el código de apoyo a pruebas:

| Excluido | Motivo |
|---|---|
| `ui/src/{app,main,dnd,ipc,store}.rs`, `ui/src/{bridge,panels,views}/` | Componentes y puente WASM/DOM: los cubren los e2e. La lógica pura (`logic`, `layout`, `settings`, `icons`) sí cuenta. |
| `src-tauri/src/{commands,events,lib,main,startup}.rs` | Comandos IPC y arranque de Tauri. `dto`, `state`, `shell_env` y `reveal` sí cuentan. |
| `gryphus-testkit`, `tools/` | Fakes, contratos y binarios auxiliares de prueba. |

Si añades lógica testeable, ponla en un módulo que cuente para la cobertura (p. ej. `ui/src/logic.rs`), no en un componente.

## Definición de "hecho"

Un cambio está terminado cuando:
1. Tiene pruebas que fallaban antes del cambio.
2. Pasa toda la suite local (`cargo test --workspace` y `wasm-pack test --headless` en `ui/`) y `cargo cov` (≥ 85 % de líneas).
3. Si toca un flujo de usuario, tiene o actualiza un e2e.
4. Si cambia la arquitectura o el IPC, actualiza `docs/` (y el diagrama) en el mismo commit.
