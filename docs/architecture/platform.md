# Ajustes por sistema operativo (`gryphus-platform`)

Lo que cambia de un SO a otro para que Gryphus rinda mejor vive en un solo crate,
`gryphus-platform`, con una estrategia por SO detrás del trait `Platform`:

| Estrategia | Se usa en | Qué ajusta |
|---|---|---|
| `MacOs` | macOS | git sin el shim de Xcode, watcher sin recorridos extra, hilos con clase QoS |
| `Linux` | Linux y otros Unix | Nada: comportamiento de siempre (inotify necesita el recorrido) |
| `Windows` | Windows | Nada por ahora (ver [candidatos](#candidatos)) |

`gryphus_platform::current()` devuelve la estrategia del SO para el que se compiló;
`for_os(os)` devuelve la de cualquier otro (para probarla). Las tres compilan en
todos los SO, así que su lógica (pura) se prueba en los tres runners de CI; solo
las llamadas al sistema que la aplican van tras `cfg`.

## Desacoplamiento

```
gryphus-core ── define ThreadTuning (puerto) y DefaultThreads (no-op)
     ▲     ▲
     │     └── adaptadores (git, fs, agents): reciben valores planos y el puerto
     │
gryphus-platform ── MacOs | Linux | Windows: deciden e implementan ThreadTuning
     ▲
src-tauri (state.rs) ── pregunta a la estrategia e inyecta en los adaptadores
```

- Los adaptadores **no saben en qué SO corren** ni conocen `gryphus-platform`
  (`arch-guard` lo impide). Exponen opciones con un valor por defecto correcto en
  cualquier SO: `CliGit::with_program`, `LocalFs::with_new_dir_rescan` (por
  defecto `true`) y `with_thread_tuning` en `LocalFs` y `PtyRuntime` (por defecto
  `DefaultThreads`, que no hace nada).
- Solo la composition root (`tuned_adapters` en `src-tauri/src/state.rs`) combina
  la estrategia con los adaptadores. Añadir un ajuste es: un método en `Platform`,
  su valor en cada estrategia y una línea en `tuned_adapters`.
- `Host` es la foto del entorno de la que dependen las decisiones (`PATH`,
  `DEVELOPER_DIR`). Se toma después de `shell_env::import_login_path`, que en macOS
  completa el `PATH` con el del shell de login.

## macOS

### git sin el shim de Xcode

`/usr/bin/git` no es git: es un lanzador que pregunta a `xcrun` por el directorio
de desarrollador activo y ejecuta el git de allí. Gryphus llama a git tras cada
cambio en un worktree (status, worktrees, ahead/behind), y cada llamada pagaba
ese rodeo. Medido en Apple Silicon (git 2.50, Apple Git-155):

| Llamada | `/usr/bin/git` (shim) | git directo | |
|---|---|---|---|
| `git --version` | ~14 ms | ~5 ms | ~2,9× |
| `git status --porcelain=v2` (este repo) | ~21 ms | ~11 ms | ~2× |

Si el primer `git` del `PATH` es el shim, `MacOs::git_program` devuelve el git del
directorio de desarrollador, buscado en el orden de `xcrun`: `DEVELOPER_DIR` (que
puede apuntar al bundle `Xcode.app`), el enlace de `xcode-select --switch`
(`/var/db/xcode_select_link`) y, si no hay ninguno, `Xcode.app` o las Command Line
Tools. Un git de Homebrew u otro que vaya antes en el `PATH` se respeta. Ante
cualquier duda (sin `PATH`, sin directorio de desarrollador, sin git en él) se usa
`git` a secas, como antes.

### Watcher sin recorridos extra

Con inotify (Linux), un directorio nuevo solo se vigila después de crearse, así que
el watcher lo recorre (hasta 2.000 entradas) para no perder lo que se escribió
dentro. FSEvents (macOS) vigila el subárbol entero y ya reporta ese contenido; el
recorrido solo costaba lecturas de disco por cada carpeta nueva durante un
`npm install` o un `cargo build`, en el hilo que entrega los eventos. En macOS se
desactiva (`rescan_new_dirs() == false`). La prueba
`fsevents_reports_contents_of_new_directories_without_rescan` comprueba que
FSEvents sigue reportándolo: si fallara, habría que volver a activarlo.

### Hilos con clase QoS

Los adaptadores declaran el papel de sus hilos con `ThreadRole` y `MacQos` lo
traduce a la clase QoS del hilo (`pthread_set_qos_class_self_np`):

| Hilo | `ThreadRole` | Clase QoS | Efecto |
|---|---|---|---|
| Lector y flusher de la PTY de cada agente | `Interactive` | `USER_INTERACTIVE` | El eco de la terminal se atiende antes que un compilador que satura la CPU |
| Waiter de cada agente, watcher de cada worktree | `Background` | `UTILITY` | En Apple Silicon puede ir a los núcleos de eficiencia |

`BACKGROUND` no se usa: limita tanto la E/S que el watcher llegaría tarde.

## Consolas del sistema

`Platform::shells(&dyn ShellProbe)` lista las consolas que la vista Terminal ofrece en su "+" (`gryphus_platform::shells`). La detección es pura sobre un `ShellProbe` (variables de entorno, si existe un archivo, leer un archivo, distros de WSL), así que se prueba con un sondeo falso en los tres SO; `SystemProbe` es el real. Se repite en cada `list_shells`: una consola recién instalada aparece sin reiniciar.

| SO | Origen | Notas |
|---|---|---|
| macOS | `/etc/shells` + `$SHELL` | se abren como shell de login (`-l`; `pwsh -Login`), como Terminal.app |
| Linux | `/etc/shells` + `$SHELL` | sin `-l`, como los emuladores de terminal |
| Windows | rutas conocidas + `PATH` | PowerShell 7 (`pwsh`), Windows PowerShell, Símbolo del sistema, Git Bash (junto a `git.exe` o en Program Files; `--login -i`), una entrada por distro de WSL (registro `HKCU\…\Lxss`, sin `docker-desktop`) y Nushell |

En Unix solo se ofrecen consolas conocidas (zsh, bash, fish, nu, pwsh, xonsh, elvish, sh, dash, ksh, mksh, tcsh, csh): `/etc/shells` también lista `tmux`, `screen` o `rbash`. `$SHELL` va primero y es la predeterminada; las repetidas (`/bin/bash` y `/usr/bin/bash`) aparecen una vez.

## Candidatos

Pendientes de medir en su SO antes de activarlos en la estrategia:

- **Windows:** `ReadDirectoryChangesW` también vigila el subárbol, así que el
  recorrido de directorios nuevos seguramente sobra; y `cmd\git.exe` de Git for
  Windows es otro lanzador delante de `mingw64\bin\git.exe`.
- **Linux:** bajar la prioridad (`nice`) del watcher y del waiter.
