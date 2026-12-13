# Changelog

Cambios notables de cada versión de Gryphus. Los instaladores están en
[Releases](https://github.com/JonnaS311/gryphus/releases).

## [0.5.2] - 2026-12-12

### Correcciones

- **Un diff enorme ya no congela la vista.** Contra una base muy atrasada (miles
  de archivos, más de un millón de líneas) la app se colgaba y llegaba a usar
  varios GB de memoria. Ahora el diff se acota (50.000 líneas en total, 10.000 por
  archivo; lo que pasa de ahí aparece con su ruta y cifras, sin líneas) y solo se
  pintan las primeras líneas en el orden en que se ven: el resto sale plegado con
  *Mostrar*, y una búsqueda que acierta en un archivo plegado lo despliega.
- **"Desde \<base\>" compara con la rama del remoto** (p. ej. `origin/develop`), no
  con la local: sin `git pull`, una rama recién creada mostraba todo lo publicado
  desde entonces. La lista de commits sigue la misma base, la que tendrá la pull
  request.
- Mientras un agente edita, el diff solo repinta los archivos que cambiaron.

## [0.5.1] - 2026-12-10

### Correcciones

- Windows: abrir la vista Diff ya no hace parpadear ventanas de consola. Cada
  consulta a la CLI de GitHub (`gh`) abría una consola que se cerraba enseguida.

## [0.5.0] - 2026-12-10

### Novedades

- **Commit, push y pull request desde la vista Diff.** Un panel a la izquierda
  muestra la rama (`⎇ feat/x → main`, con la base elegible) y su estado respecto
  al remoto ("Sin publicar", "↑2 por subir", "Al día"), y ofrece una sola acción
  principal según el momento: *Publicar rama* → *Push* → *Crear pull request* →
  *Ver PR #n* → *Archivar feature* (cuando la PR ya se fusionó: borra el worktree y
  conserva la rama). La base por defecto es la rama por defecto del repositorio, no
  la del worktree principal.
  - **Commit:** casillas por archivo y por carpeta para elegir qué entra, mensaje
    con Ctrl+Enter (⌘↵ en macOS) y botones *Commit (n)* y *Commit y push*.
  - **Pull request:** se crea dentro de la app con la CLI de GitHub (`gh`): título y
    descripción sugeridos a partir de los commits, base y opción de borrador. Sin
    `gh`, el botón abre la página para crearla en GitHub, GitLab o Bitbucket.
  - Selector *Sin commit (n)* / *Desde main (n commits)* y estados vacíos que
    explican qué pasa ("Todo está commiteado · ↑1 por subir").
  - Los errores dicen cómo seguir (p. ej. un push rechazado: "Trae los cambios
    (git pull) y vuelve a intentarlo").
- **Pestaña Terminal** junto a Diff (Ctrl+4 / ⌘4): consolas del sistema abiertas en
  el worktree activo, con pestañas como las del editor. El "+" lista las consolas
  instaladas, detectadas en cada SO: zsh, bash, fish, Nushell, PowerShell… en macOS
  y Linux; PowerShell 7, Windows PowerShell, Símbolo del sistema, Git Bash y cada
  distro de WSL en Windows. Borrar la feature o cerrar el proyecto cierra sus
  consolas.
- **Nueva identidad visual.** El símbolo *ala de ramas* reemplaza a la G: tres ramas
  de git que salen de un mismo origen y forman el ala del grifo (un repositorio, varios
  worktrees). Es el ícono de la app en Windows, macOS (ahora con la retícula del Dock,
  del mismo tamaño que los demás íconos) y Linux, y aparece en la barra superior y en
  la pantalla de bienvenida. Los íconos se regeneran desde los SVG de `docs/brand/`
  con `swift docs/brand/render-icons.swift`.
- **Antigravity CLI como agente** (comando `agy`), junto a Claude Code, Codex y
  OpenCode. Sus conversaciones también se retoman al reabrir el agente.
- **El ícono del proveedor indica el estado del agente** en lugar del punto: verde
  activo, gris detenido, amarillo al arrancar y rojo si falló. El proveedor y el
  estado pasan al tooltip; la cabecera de la terminal usa el mismo ícono.

### Correcciones

- Crear varias features a la vez podía fallar con "worktree no encontrado": una
  sincronización con `git worktree list` anterior daba por desaparecido el worktree
  recién creado.
- OpenCode: los modelos gratis de Zen fallaban con "Free usage limit reached" por
  ids de sesión mal formados; ahora llevan el contador que genera OpenCode.
- Explorador: abrir o cerrar una carpeta ya no reconstruye el árbol ni devuelve el
  scroll arriba; los cambios en disco solo tocan las filas afectadas.
- En Linux y macOS, volver a la terminal de un agente redibuja su pantalla.

## [0.4.1] - 2026-12-06

### Mejoras

- **Ctrl+F en el editor se ve como en el diff:** un buscador flotante arriba a la
  derecha (sin empujar el texto) con contador "N de M", Enter / Mayús+Enter,
  distinguir mayúsculas ("Aa") y Esc para cerrar. Reemplazar sigue disponible con
  el botón ›. Los aciertos se marcan con los mismos colores que en el diff.
- Primera versión que llega por el actualizador automático desde la 0.4.0.

## [0.4.0] - 2026-12-05

### Novedades

- **Actualizaciones automáticas.** Al abrir Gryphus se busca una versión nueva en
  GitHub Releases y, si la hay, se descarga en segundo plano y se verifica su firma.
  Un aviso ofrece "Reiniciar para actualizar"; si se ignora, se instala al cerrar la
  app. Con agentes activos o cambios sin guardar se pide confirmación antes de
  reiniciar. En Linux solo se actualiza el AppImage (el `.deb` sigue siendo manual).
  Quien tenga la 0.3.0 o anterior debe instalar esta versión a mano una vez.
- **Menú Proyecto** en la barra superior con **Nuevo proyecto…**, Abrir proyecto…,
  Buscar archivo… y Cerrar proyecto. "Nuevo proyecto" pide nombre y ubicación, crea
  la carpeta con un repositorio git y un commit inicial vacío (así ya se pueden crear
  features) y la abre. También está en la pantalla de bienvenida.
- **Reordenar features:** arrastra la cabecera de una feature para subirla o bajarla
  (o usa "Mover arriba" / "Mover abajo" en su menú contextual). El orden se recuerda
  por proyecto y su color no cambia al moverla.
- **Buscar con Ctrl+F** (⌘F en macOS) en el editor y en el diff. En el diff, los
  aciertos se marcan y se recorren con Enter / Mayús+Enter, con opción de distinguir
  mayúsculas; en el editor, el panel de búsqueda de CodeMirror ahora está arriba y
  en español.
- **Buscador de archivos con Ctrl+G** (⌘G en macOS): búsqueda difusa por nombre o
  ruta en el worktree activo (sin lo ignorado por `.gitignore`); Enter lo abre en el
  editor.

### Mejoras

- **Los enlaces de la terminal se abren directamente** en el navegador del sistema
  con un clic, sin el aviso "Do you want to navigate to…? WARNING: This link could
  potentially be dangerous" (que además no llegaba a abrirlos). Solo enlaces `http` y
  `https`.
- **Eliminar una feature cierra sus consolas:** los agentes en marcha se detienen
  solos (la confirmación avisa de cuántos), sin tener que detenerlos uno a uno. Si se
  cancela por cambios sin commit, siguen abiertas.
- La lista de archivos del diff es ahora un árbol de carpetas como el de GitHub:
  carpetas contraíbles, las cadenas de una sola subcarpeta en una fila
  (`config/email_templates/es`) y el diff en el mismo orden.
- **macOS más ágil** (cada SO tiene ahora su propia estrategia de rendimiento,
  ver [docs/architecture/platform.md](docs/architecture/platform.md)):
  - git se ejecuta sin el lanzador de Xcode (`/usr/bin/git` → `xcrun`), que
    duplicaba el coste de cada llamada: `git status` pasa de ~21 ms a ~11 ms. Un
    git de Homebrew en el `PATH` se sigue usando tal cual.
  - El watcher deja de recorrer cada carpeta nueva (FSEvents ya informa de su
    contenido): menos lecturas de disco durante un `npm install` o un `cargo build`.
  - La terminal de los agentes se atiende con prioridad interactiva aunque la CPU
    esté saturada, y el trabajo de fondo puede ir a los núcleos de eficiencia.
- **Copiar la ruta desde el diff:** junto a los contadores +/− de cada archivo, un
  botón copia su ruta relativa (p. ej. `src/services/api_client.py`).

### Cambios

- Las versiones `0.x` ya no se publican como pre-release (solo las que llevan
  sufijo, como `-rc.1`), para que el updater las encuentre.

## [0.3.0] - 2026-11-22

### Novedades

- **Los agentes retoman su conversación.** Cada agente guarda la sesión de su CLI y,
  al reabrir el proyecto (o tras un cierre inesperado), los que seguían activos se
  relanzan solos continuando donde iban. Reiniciar un agente detenido también retoma
  la suya. Funciona con Claude Code (`--session-id` / `--resume`), OpenCode
  (`--session`) y Codex (`resume`, localizando la conversación de su worktree).
- **Arrastrar desde el explorador:** una fila se puede soltar en otra carpeta (la
  mueve, sin sobrescribir nunca), en el editor (abre el archivo) o en la terminal del
  agente (escribe su ruta, relativa si el agente trabaja en ese worktree). Una
  etiqueta junto al puntero indica qué pasará; Esc cancela.
- **Explorador:** "Mostrar en el Explorador / Finder", "Copiar ruta" y "Copiar ruta
  relativa" en el menú contextual (también sobre la raíz, en la zona vacía).
- **Editor:** resaltado de sintaxis para unos 40 lenguajes (Rust, JS/TS, Python, Go,
  Java, C/C++, C#, Kotlin, PHP, Ruby, SQL, YAML, TOML, Dockerfile, PowerShell, shell…),
  reconociendo variantes como `Dockerfile.dev` o `.env.local`.
- **Diff con colores de sintaxis**, con la misma paleta que el editor. La versión
  vieja y la nueva de cada hunk se analizan por separado para que mezclarlas no
  rompa el resaltado.

### Mejoras

- El diff ya no se desborda: las líneas largas se parten dentro de la caja de su
  archivo, alineadas tras el signo `+`/`-`, sin scroll horizontal.
- Terminal del agente actualizada a xterm.js 6.
- Al cambiar de agente y volver, su pantalla se recupera aunque el scrollback ya no
  la contenga (p. ej. tras un indicador de progreso largo).
- Pegar una captura de pantalla en la terminal pide al CLI que lea la imagen
  (Alt+V para Claude Code en Windows, Ctrl+V en el resto).

### Correcciones

- Reborde negro alrededor de la terminal del agente (introducido con xterm.js 6).

## [0.2.0] - 2026-11-22

### Novedades

- **Versión para macOS:** `.dmg` para Apple Silicon e Intel, menú nativo, atajos con
  ⌘ y PATH del shell de login al abrir desde Finder (agentes de Homebrew, npm,
  `~/.local/bin`).
- **Paneles acoplables:** Features y Explorador se redimensionan y cambian de lado;
  Agente / Editor / Diff se reorganizan arrastrando sus pestañas. La disposición se
  recuerda.
- **Color por feature**, elegido con clic derecho en su cabecera.
- **Aviso cuando un agente termina:** la feature parpadea y aparece un botón rojo
  cuando el agente queda esperando instrucciones (silencio tras una orden, campana u
  OSC 9 / OSC 777).
- **Reabrir el último proyecto** al arrancar.
- **Archivos del sistema:** soltarlos o pegarlos en el explorador los copia al
  worktree; en la terminal del agente escribe sus rutas.

### Correcciones

- Crear o eliminar features cuando sus worktrees se habían borrado a mano ya no
  falla (`git worktree prune` y reutilización de la branch si está libre).

## [0.1.0] - 2026-11-21

Primera versión pública.

[0.4.0]: https://github.com/JonnaS311/gryphus/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/JonnaS311/gryphus/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/JonnaS311/gryphus/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/JonnaS311/gryphus/releases/tag/v0.1.0
