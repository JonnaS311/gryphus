# Integración git (`gryphus-git`)

Implementa `GitPort` con `CliGit`, que ejecuta el binario `git` (decisión y mediciones en [ADR-005](../decisions.md#adr-005--git-sobre-la-cli-revisada-en-el-hito-3)).

| Operación | Comando |
|---|---|
| Crear un repo (Nuevo proyecto) | `init` + `commit --allow-empty --no-verify -m "Initial commit"` en una carpeta nueva o vacía; si el commit falla (p. ej. sin `user.name`/`user.email`) se borra lo creado |
| Info del repo | `rev-parse --show-toplevel` + `symbolic-ref --short HEAD` |
| Branches, upstream, ahead/behind, checkout | `for-each-ref --format=%(refname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(worktreepath)` |
| Worktrees | `worktree list --porcelain -z` |
| Status | `status --porcelain=v2 -z --untracked-files=all` |
| Diff | `diff --no-renames -U3 <base> --` + `ls-files --others --exclude-standard -z` (los archivos sin seguimiento se añaden como "todo añadido"; binarios o > 1 MiB se marcan `binary`) |
| Merge-base | `merge-base HEAD <branch>` |
| Crear/eliminar worktree | `worktree add [-b]` / `worktree remove [--force]` |
| Olvidar worktrees borrados a mano | `worktree prune` (en `list` se omiten los `prunable`) |
| Commit | todo: `add -A` + `commit -m`; solo algunos archivos: `add -A` y `commit` con `--pathspec-from-file=- --pathspec-file-nul` (las rutas van por stdin con `GIT_LITERAL_PATHSPECS=1`: ni comodines ni límite de línea de comandos). Devuelve `log -1 --format=%h%x00%s` |
| Push | con upstream: `push`; sin él: `push --set-upstream <remoto> <branch>` (remoto: `branch.<b>.remote`, si no `origin`, si no el único que haya) |
| Commits de la branch | `log --format=%h%x00%s --max-count <n> <base>..HEAD --` |
| Branch por defecto y URL del remoto | `symbolic-ref refs/remotes/origin/HEAD` / `remote get-url <remoto>` |

Detalles del adaptador:
- Todas las invocaciones usan `-c core.quotepath=false -c color.ui=false`, `LC_ALL=C` (para clasificar los errores por su texto en inglés) y `GIT_TERMINAL_PROMPT=0`. En Windows se lanzan sin ventana de consola.
- Las lecturas usan `GIT_OPTIONAL_LOCKS=0`.
- Los errores se clasifican en `PortErrorKind` según el stderr (`classify_failure`, con pruebas sobre mensajes reales). Commit y push: push rechazado (`rejected`, `fetch first`, `non-fast-forward`) o nada que commitear → `Conflict`; credenciales → `PermissionDenied`; remoto inalcanzable → `Unavailable`; sin `user.name`/`user.email` → `InvalidInput`. La UI los traduce a un texto que dice cómo seguir (`ui/src/publish.rs::friendly_error`).
- Una `base` que empiece por `-` se rechaza (evita inyectar opciones).
- Los parsers son funciones puras con pruebas sobre salidas fijas, incluidas rutas con comillas C, espacios y no-ASCII.

`CliGit` pasa **los 26 casos del contrato** contra repos reales (ver [testing.md](../testing.md#pruebas-de-contrato)) y 10 casos propios. Benchmark: `cargo bench -p gryphus-git`.

## Worktrees y features

- **Crear feature con worktree nuevo:** `git worktree add <ruta> -b <branch> <base>`. Antes se hace `git worktree prune`; si `feat/<nombre>` ya existe y no está en ningún worktree (p. ej. se borró el suyo a mano), se reutiliza con `git worktree add <ruta> <branch>` en vez de fallar con `ALREADY_EXISTS`.
  - Ruta por defecto: `<padre-del-repo>/<nombre-repo>.worktrees/<feature>` (fuera del repo para que no aparezca en el árbol ni en `git status`). Configurable.
- **Adjuntar worktree existente:** se elige uno de `git worktree list` que no pertenezca a otra feature.
- **Eliminar feature:** detiene sus agentes activos (sus consolas se cierran con ella) y espera a que terminen; opcionalmente elimina también sus worktrees (`git worktree remove`). Si hay cambios sin commit, la UI exige confirmación antes de detener nada y se usa `--force` solo con ella. La branch nunca se borra automáticamente. Los worktrees cuyo directorio ya no existe se olvidan (`prune`) sin error.
- **Worktrees externos:** si alguien crea o borra worktrees fuera de Gryphus, el watcher sobre `.git/worktrees` publica `GitChanged` y el panel se reconcilia (los worktrees desaparecidos se marcan como "faltante" en vez de romper la feature).

## Publicar: commit, push y pull request

La vista Diff lleva un panel a la izquierda con todo lo necesario para publicar una feature sin salir de la app (casos de uso en `gryphus-app/src/session/source_control.rs`):

- **Tarjeta de la branch:** `⎇ feat/x → [base ▾]`, estado respecto al upstream ("Sin publicar", "↑2 por subir", "Al día con origin/feat/x") y **una sola acción principal** según el estado: *Publicar rama* → *Push ↑n* → *Crear pull request* → *Ver PR #n ↗* → *Archivar feature* (la PR ya se fusionó: borra el worktree y conserva la branch). La base por defecto es la branch por defecto del remoto (`origin/HEAD`), no la del worktree principal; se puede cambiar en el selector.
- **Commit:** casillas por archivo (y por carpeta, con estado intermedio) eligen qué entra; mensaje con Ctrl+Enter (⌘↵); botones *Commit (n)* y *Commit y push*. Los errores se explican en el panel.
- **Pull request:** se crea con la CLI de GitHub (`gh`, `HostingPort` en `gryphus-github`): diálogo con título y descripción sugeridos (con un commit, su asunto; con varios, el nombre de la branch y la lista de commits), base y borrador. Sin `gh` (o si falla la consulta) la acción abre la página de comparación del remoto (GitHub, GitLab o Bitbucket) en el navegador. El estado de la PR se vuelve a consultar al publicar, al cambiar de worktree y cuando la ventana recupera el foco. `GRYPHUS_GH` cambia el programa (las e2e usan un `gh` falso).

## Información git visible

- **Barra de estado:** branch del worktree activo, ahead/behind respecto al upstream, nº de archivos modificados.
- **Panel izquierdo:** cada worktree muestra su branch y un indicador de cambios.
- **Explorador:** marcas de status por archivo (M, A, D, ?).
- **Vista diff:** cambios del worktree respecto a `HEAD` (sin commit) o respecto al `merge-base` con la branch base (todo lo que hizo la feature). Ver un diff por agente = ver el diff de su worktree.

## Actualización eficiente

```
notify (fs) ──debounce 150 ms──▶ FilesChanged ──▶ GitRefresher (por worktree)
                                                   ├─ si ya hay un status en curso: marca "sucio" y sale
                                                   └─ al terminar: si está sucio, recalcula una vez más
                                                   ──▶ GitChanged ──▶ UI
```

Nunca hay más de un `status` en curso por worktree, y nunca se pierde un cambio.
