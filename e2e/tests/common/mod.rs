//! Arnés e2e: compila la app con el frontend embebido, arranca `tauri-driver`
//! (que lanza la app real dentro de su WebView) y ofrece ayudas de espera.

#![allow(dead_code)]

use std::future::Future;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use fantoccini::{Client, ClientBuilder, Locator};
use gryphus_testkit::{fake_agent_bin, TempRepo};
use serde_json::{json, Value};

pub const TIMEOUT: Duration = Duration::from_secs(30);

/// Secuencias de teclas WebDriver (W3C).
pub const ENTER: &str = "\u{E007}";
pub const CTRL: &str = "\u{E009}";
pub const END: &str = "\u{E010}";
pub const TAB: &str = "\u{E004}";
pub const SHIFT: &str = "\u{E008}";
pub const RELEASE: &str = "\u{E000}";
pub const ESCAPE: &str = "\u{E00C}";

/// Modificadores de WebDriver: Shift, Control, Alt, Meta.
const MODIFIERS: [char; 4] = ['\u{E008}', '\u{E009}', '\u{E00A}', '\u{E03D}'];

/// Traduce cada [`RELEASE`] a volver a enviar los modificadores pulsados.
///
/// En "Element Send Keys" un modificador se alterna: el primer CTRL lo pulsa y
/// el segundo lo suelta. Los dos drivers lo cumplen, pero WebKitWebDriver
/// (Linux) no entiende `RELEASE`: lo manda como una tecla "Unidentified" y Ctrl
/// sigue pulsado, así que `{CTRL}a{RELEASE}xy` hacía Ctrl+X y
/// `{CTRL}{END}{RELEASE}z` hacía Ctrl+Z (medido en CI, issue #6). Al final de
/// cada llamada ambos sueltan lo que quede pulsado.
pub fn release_by_toggling(keys: &str) -> String {
    let mut held: Vec<char> = Vec::new();
    let mut out = String::with_capacity(keys.len());
    for c in keys.chars() {
        if c == '\u{E000}' {
            out.extend(held.drain(..).rev());
            continue;
        }
        if MODIFIERS.contains(&c) {
            match held.iter().position(|h| *h == c) {
                Some(i) => {
                    held.remove(i);
                }
                None => held.push(c),
            }
        }
        out.push(c);
    }
    out
}

pub fn enabled() -> bool {
    std::env::var("GRYPHUS_E2E").is_ok_and(|v| v == "1")
}

/// Las pruebas e2e comparten puertos y ventanas: se ejecutan de una en una.
pub static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("e2e está en la raíz del workspace")
        .to_path_buf()
}

fn run(cmd: &mut Command) {
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("no se pudo ejecutar {cmd:?}: {e}"));
    assert!(status.success(), "falló {cmd:?}");
}

/// Compila la UI y la app con el frontend embebido (una vez por proceso).
/// `release` se usa para medir rendimiento.
pub fn app_binary(release: bool) -> PathBuf {
    static DEBUG: OnceLock<PathBuf> = OnceLock::new();
    static RELEASE: OnceLock<PathBuf> = OnceLock::new();
    let cell = if release { &RELEASE } else { &DEBUG };
    cell.get_or_init(|| {
        let ws = workspace();
        let target_dir = if release {
            "target/e2e-release"
        } else {
            "target/e2e"
        };
        let mut trunk = vec!["--config", "ui/Trunk.toml", "build"];
        let mut cargo_args = vec![
            "build",
            "-p",
            "gryphus-desktop",
            "--features",
            "custom-protocol",
            "--target-dir",
            target_dir,
        ];
        if release {
            trunk.push("--release");
            cargo_args.push("--release");
        }
        run(Command::new("trunk").args(&trunk).current_dir(&ws));
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        run(Command::new(cargo).args(&cargo_args).current_dir(&ws));
        let exe = if cfg!(windows) {
            "gryphus.exe"
        } else {
            "gryphus"
        };
        let profile = if release { "release" } else { "debug" };
        ws.join(target_dir).join(profile).join(exe)
    })
    .clone()
}

/// `msedgedriver` (Windows) igual a la versión de WebView2. En Linux no hace falta.
fn native_driver() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("GRYPHUS_NATIVE_DRIVER") {
        return Some(path.into());
    }
    if !cfg!(windows) {
        return None;
    }
    let tools = workspace().join("target").join("e2e-tools");
    std::fs::read_dir(tools)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path().join("msedgedriver.exe"))
        .find(|p| p.is_file())
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .expect("puerto libre")
}

/// Repo temporal + directorio de datos con todos los proveedores apuntando a fake-agent.
pub struct Fixture {
    pub repo: TempRepo,
    pub data: PathBuf,
    /// Variables de entorno extra para la app (ver [`Self::with_env`]).
    pub env: Vec<(String, String)>,
}

impl Fixture {
    pub fn new() -> Self {
        let repo = TempRepo::new();
        let data = repo.base().join("appdata");
        std::fs::create_dir_all(&data).unwrap();
        let bin = fake_agent_bin();
        let config: String = ["opencode", "claude", "codex", "antigravity"]
            .iter()
            .map(|p| format!("[agents.{p}]\ncommand = '{}'\n\n", bin.display()))
            .collect();
        std::fs::write(data.join("config.toml"), config).unwrap();
        Self {
            repo,
            data,
            env: Vec::new(),
        }
    }

    /// Lanza la app con `key=value` en su entorno.
    pub fn with_env(mut self, key: &str, value: &str) -> Self {
        self.env.push((key.to_owned(), value.to_owned()));
        self
    }

    /// La app usa la misma configuración de git que el repo de pruebas (autor de
    /// los commits incluido): sin ella, un commit desde la UI falla en CI.
    pub fn with_repo_git_config(mut self) -> Self {
        self.env.extend(self.repo.git_env());
        self
    }

    pub fn root(&self) -> String {
        self.repo.root().to_string_lossy().into_owned()
    }
}

pub struct App {
    pub client: Client,
    driver: tokio::process::Child,
    /// Log de tauri-driver y de la app (su stdout/stderr).
    driver_log: PathBuf,
}

/// Registro en la WebView de lo que sirve para entender un fallo: teclado, foco,
/// entrada de texto, errores de JS y `console.error`/`console.warn`. Guarda las
/// últimas entradas en `window.__e2eLog`. Idempotente.
const RECORDER: &str = r#"
if (window.__e2eLog) return null;
const log = (window.__e2eLog = []);
const push = (entry) => {
  log.push(`${Math.round(performance.now())}ms ${entry}`);
  if (log.length > 400) log.shift();
};
const describe = (el) => {
  if (!el || !el.tagName) return String(el);
  let s = el.tagName.toLowerCase();
  if (el.id) s += '#' + el.id;
  if (typeof el.className === 'string' && el.className.trim())
    s += '.' + el.className.trim().split(/\s+/).slice(0, 3).join('.');
  if (el.dataset && el.dataset.path) s += `[data-path="${el.dataset.path}"]`;
  return s;
};
window.__e2eDescribe = describe;
const mods = (e) => (e.ctrlKey ? 'Ctrl+' : '') + (e.metaKey ? 'Meta+' : '') + (e.altKey ? 'Alt+' : '') + (e.shiftKey ? 'Shift+' : '');
for (const type of ['keydown', 'keyup']) {
  document.addEventListener(type, (e) => push(`${type} ${mods(e)}${e.key} → ${describe(e.target)}`), true);
}
document.addEventListener('beforeinput', (e) => push(`beforeinput ${e.inputType} ${JSON.stringify(e.data)} → ${describe(e.target)}`), true);
document.addEventListener('focusin', (e) => push(`focus → ${describe(e.target)}`), true);
window.addEventListener('error', (e) => push(`ERROR ${e.message} (${e.filename}:${e.lineno})`));
window.addEventListener('unhandledrejection', (e) => push(`ERROR promesa: ${e.reason && (e.reason.stack || e.reason.message) || e.reason}`));
for (const level of ['error', 'warn']) {
  const original = console[level].bind(console);
  console[level] = (...args) => {
    push(`console.${level} ${args.map((a) => (a && a.stack) || String(a)).join(' ')}`);
    original(...args);
  };
}
return null;
"#;

/// Estado de la WebView en el momento del fallo.
const SNAPSHOT: &str = r#"
const describe = window.__e2eDescribe || ((el) => el && el.tagName);
let terminal = null;
try { terminal = window.GryphusJs && window.GryphusJs.debugTerminalText(); } catch (e) { terminal = String(e); }
return {
  url: location.href,
  active: describe(document.activeElement),
  toast: document.querySelector('.toast')?.textContent ?? null,
  confirm: document.querySelector('.confirm')?.textContent ?? null,
  log: window.__e2eLog ?? null,
  terminal: terminal ? terminal.trimEnd().split('\n').slice(-60).join('\n') : null,
  html: document.documentElement.outerHTML,
};
"#;

/// Si la prueba falla (pánico) con la app abierta, se guarda el informe del fallo
/// antes de cerrarla. Todas las e2e usan el runtime multihilo de tokio.
impl Drop for App {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if rt.runtime_flavor() != tokio::runtime::RuntimeFlavor::MultiThread {
            return;
        }
        tokio::task::block_in_place(|| {
            rt.block_on(async {
                let report = self.report_failure();
                if tokio::time::timeout(Duration::from_secs(20), report)
                    .await
                    .is_err()
                {
                    eprintln!("e2e: el informe del fallo no terminó en 20 s");
                }
            });
        });
    }
}

pub async fn wait_for<F, Fut>(what: &str, mut cond: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let start = Instant::now();
    while start.elapsed() < TIMEOUT {
        if cond().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("tiempo agotado esperando: {what}");
}

impl App {
    pub async fn start(fixture: &Fixture) -> Self {
        Self::start_with(fixture, false).await
    }

    pub async fn start_with(fixture: &Fixture, release: bool) -> Self {
        let exe = app_binary(release);
        let port = free_port();
        let native_port = free_port();
        let mut cmd = tokio::process::Command::new("tauri-driver");
        cmd.args([
            "--port",
            &port.to_string(),
            "--native-port",
            &native_port.to_string(),
        ])
        .env("GRYPHUS_DATA_DIR", &fixture.data)
        // Las e2e en release no deben buscar actualizaciones en GitHub.
        .env("GRYPHUS_NO_UPDATER", "1")
        .envs(fixture.env.iter().map(|(k, v)| (k, v)))
        .kill_on_drop(true);
        // Log de tauri-driver/msedgedriver para diagnosticar fallos de sesión.
        let logs = workspace().join("target").join("e2e-logs");
        std::fs::create_dir_all(&logs).unwrap();
        let log_path = logs.join(format!("tauri-driver-{port}.log"));
        let log = std::fs::File::create(&log_path).unwrap();
        cmd.stdout(Stdio::from(log.try_clone().unwrap()))
            .stderr(Stdio::from(log));
        if let Some(native) = native_driver() {
            cmd.arg("--native-driver").arg(native);
        }
        let driver = cmd
            .spawn()
            .expect("no se pudo lanzar tauri-driver (cargo install tauri-driver --locked)");
        let addr = format!("127.0.0.1:{port}");
        wait_for("tauri-driver", || async {
            TcpStream::connect(&addr).is_ok()
        })
        .await;

        let mut caps = serde_json::Map::new();
        caps.insert("browserName".into(), json!("wry"));
        caps.insert("tauri:options".into(), json!({ "application": exe }));
        // Sin límite, un fallo al lanzar la app deja la prueba colgada indefinidamente.
        let client = tokio::time::timeout(
            Duration::from_secs(60),
            ClientBuilder::native()
                .capabilities(caps)
                .connect(&format!("http://{addr}")),
        )
        .await
        .unwrap_or_else(|_| {
            panic!(
                "la sesión WebDriver no se abrió en 60 s; log: {}",
                log_path.display()
            )
        })
        .expect("sesión WebDriver con la app");
        let app = Self {
            client,
            driver,
            driver_log: log_path,
        };
        app.record().await;
        app
    }

    /// Activa el registro de eventos de la WebView ([`RECORDER`]). Se llama al
    /// arrancar y antes de cada clic o tecla: abrir un proyecto recarga la página.
    async fn record(&self) {
        let _ = self.client.execute(RECORDER, vec![]).await;
    }

    /// Guarda en `target/e2e-failures/<prueba>/` lo necesario para saber por qué
    /// falló: captura, HTML, foco, eventos recientes, errores de JS, terminal y log
    /// del driver; e imprime un resumen (queda en el log de CI).
    async fn report_failure(&self) {
        let test = std::thread::current()
            .name()
            .unwrap_or("sin-nombre")
            .replace([':', '/', '\\'], "_");
        let dir = workspace().join("target").join("e2e-failures").join(&test);
        let _ = std::fs::create_dir_all(&dir);
        let mut summary = format!(
            "\n━━━━ e2e: fallo en `{test}` ━━━━\ndetalles: {}\n",
            dir.display()
        );

        if let Ok(png) = self.client.screenshot().await {
            let _ = std::fs::write(dir.join("pantalla.png"), png);
        }
        match self.client.execute(SNAPSHOT, vec![]).await {
            Ok(snap) => {
                let text = |k: &str| snap[k].as_str().unwrap_or_default().to_owned();
                let _ = std::fs::write(dir.join("dom.html"), text("html"));
                if let Some(t) = snap["terminal"].as_str() {
                    let _ = std::fs::write(dir.join("terminal.txt"), t);
                }
                let log: Vec<String> =
                    serde_json::from_value(snap["log"].clone()).unwrap_or_default();
                let _ = std::fs::write(dir.join("eventos.txt"), log.join("\n"));
                summary += &format!("url: {}\nfoco: {}\n", text("url"), text("active"));
                for key in ["toast", "confirm"] {
                    if let Some(v) = snap[key].as_str() {
                        summary += &format!("{key}: {v}\n");
                    }
                }
                if snap["log"].is_null() {
                    summary += "eventos: sin registro (¿se recargó la página?)\n";
                } else {
                    let errors: Vec<&String> = log
                        .iter()
                        .filter(|l| l.contains("ERROR") || l.contains("console."))
                        .collect();
                    if !errors.is_empty() {
                        summary += "errores de JS / consola:\n";
                        for l in errors.iter().rev().take(10).rev() {
                            summary += &format!("  {l}\n");
                        }
                    }
                    summary += "últimos eventos:\n";
                    for l in log.iter().rev().take(25).rev() {
                        summary += &format!("  {l}\n");
                    }
                }
                if let Some(t) = snap["terminal"].as_str() {
                    let tail: Vec<&str> = t.lines().rev().take(8).collect();
                    summary += "terminal (final):\n";
                    for l in tail.into_iter().rev() {
                        summary += &format!("  | {l}\n");
                    }
                }
            }
            Err(e) => summary += &format!("la WebView no respondió: {e}\n"),
        }
        let _ = std::fs::copy(&self.driver_log, dir.join("tauri-driver.log"));
        eprintln!("{summary}━━━━");
    }

    /// Cierra la ventana (la app guarda y detiene sus agentes) y el driver.
    pub async fn quit(mut self) {
        // `close` consume el cliente; `Client` es un manejador clonable.
        let _ = self.client.clone().close().await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _ = self.driver.kill().await;
    }

    pub async fn exists(&self, css: &str) -> bool {
        self.client.find(Locator::Css(css)).await.is_ok()
    }

    pub async fn wait_css(&self, css: &str) {
        wait_for(css, || self.exists(css)).await;
    }

    pub async fn wait_gone(&self, css: &str) {
        wait_for(&format!("que desaparezca {css}"), || async {
            !self.exists(css).await
        })
        .await;
    }

    /// Texto del primer elemento que cumple `css` (vacío si no existe). Se lee el
    /// `textContent` del DOM, no el texto "renderizado" de WebDriver: WebKitGTK
    /// devuelve vacío en elementos recortados (`overflow: hidden`, elipsis), como
    /// el nombre de un agente.
    pub async fn text(&self, css: &str) -> String {
        self.script(
            "const e = document.querySelector(arguments[0]); return e ? e.textContent : '';",
            vec![json!(css)],
        )
        .await
        .as_str()
        .unwrap_or_default()
        .to_owned()
    }

    pub async fn wait_text(&self, css: &str, needle: &str) {
        wait_for(&format!("{needle:?} en {css}"), || async {
            self.text(css).await.contains(needle)
        })
        .await;
    }

    pub async fn click(&self, css: &str) {
        self.wait_css(css).await;
        self.record().await;
        self.client
            .find(Locator::Css(css))
            .await
            .unwrap()
            .click()
            .await
            .unwrap_or_else(|e| panic!("clic en {css}: {e}"));
    }

    /// Clic derecho (evento `contextmenu`) sobre el primer elemento que cumple `css`.
    pub async fn right_click(&self, css: &str) {
        self.wait_css(css).await;
        self.script(
            "const el = document.querySelector(arguments[0]);
             const r = el.getBoundingClientRect();
             el.dispatchEvent(new MouseEvent('contextmenu', {
                 bubbles: true, cancelable: true, button: 2,
                 clientX: r.left + 10, clientY: r.top + r.height / 2 }));",
            vec![json!(css)],
        )
        .await;
        self.wait_css(".context-menu").await;
    }

    /// Simula arrastrar archivos del sistema sobre el centro del primer elemento que
    /// cumple `css`. WebDriver no puede arrastrar desde fuera de la ventana: se emite
    /// el mismo evento que Tauri genera (`tauri://drag-over` o `tauri://drag-drop`,
    /// rutas absolutas y posición en píxeles físicos).
    pub async fn drag_files(&self, event: &str, css: &str, paths: &[PathBuf]) {
        self.wait_css(css).await;
        let paths: Vec<String> = paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        self.script(
            "const r = document.querySelector(arguments[1]).getBoundingClientRect();
             const k = window.devicePixelRatio;
             const position = { x: (r.left + r.width / 2) * k, y: (r.top + r.height / 2) * k };
             return window.__TAURI__.event.emit(arguments[0], { paths: arguments[2], position });",
            vec![json!(event), json!(css), json!(paths)],
        )
        .await;
    }

    /// Suelta archivos del sistema sobre `css` (ver [`Self::drag_files`]).
    pub async fn drop_files(&self, css: &str, paths: &[PathBuf]) {
        self.drag_files("tauri://drag-drop", css, paths).await;
    }

    /// Empieza a arrastrar el primer elemento que cumple `from` y lo lleva, sin
    /// soltar, sobre el centro de `to` (ver [`Self::release_pointer`]). Emite los
    /// eventos del puntero que generaría el ratón: `pointerdown` en el origen y
    /// `pointermove` (con el botón pulsado) sobre lo que haya debajo de cada punto.
    pub async fn drag_over(&self, from: &str, to: &str) {
        self.wait_css(from).await;
        self.wait_css(to).await;
        self.script(
            "const center = el => {
                 const r = el.getBoundingClientRect();
                 return [r.left + r.width / 2, r.top + r.height / 2];
             };
             const opts = (x, y, buttons) => ({
                 bubbles: true, cancelable: true, composed: true, pointerId: 1,
                 pointerType: 'mouse', isPrimary: true, button: 0, buttons,
                 clientX: x, clientY: y });
             const src = document.querySelector(arguments[0]);
             const [sx, sy] = center(src);
             src.dispatchEvent(new PointerEvent('pointerdown', opts(sx, sy, 1)));
             const [dx, dy] = center(document.querySelector(arguments[1]));
             for (const [x, y] of [[sx + 20, sy + 20], [dx, dy]]) {
                 const under = document.elementFromPoint(x, y) || document.body;
                 under.dispatchEvent(new PointerEvent('pointermove', opts(x, y, 1)));
             }
             window.__e2ePointer = [dx, dy];
             return null;",
            vec![json!(from), json!(to)],
        )
        .await;
    }

    /// Suelta el botón donde dejó el puntero [`Self::drag_over`].
    pub async fn release_pointer(&self) {
        self.script(
            "const [x, y] = window.__e2ePointer;
             const under = document.elementFromPoint(x, y) || document.body;
             under.dispatchEvent(new PointerEvent('pointerup', {
                 bubbles: true, cancelable: true, composed: true, pointerId: 1,
                 pointerType: 'mouse', isPrimary: true, button: 0, buttons: 0,
                 clientX: x, clientY: y }));
             return null;",
            vec![],
        )
        .await;
    }

    /// Arrastra `from` y lo suelta sobre `to`.
    pub async fn drag_and_drop(&self, from: &str, to: &str) {
        self.drag_over(from, to).await;
        self.release_pointer().await;
    }

    /// Dispara `paste` en el campo de entrada de la terminal, con `text` como
    /// contenido del portapapeles (o sin texto, como al copiar archivos).
    pub async fn paste_in_terminal(&self, text: Option<&str>) {
        self.script(
            "const dt = new DataTransfer();
             if (arguments[0] !== null) dt.setData('text/plain', arguments[0]);
             const target = document.querySelector('.terminal textarea');
             target.focus();
             target.dispatchEvent(new ClipboardEvent('paste', {
                 clipboardData: dt, bubbles: true, cancelable: true }));",
            vec![json!(text)],
        )
        .await;
    }

    /// Registra los comandos `agent_input` que la UI manda al backend (y los sigue
    /// mandando). Leerlos con [`Self::agent_inputs`].
    pub async fn record_agent_input(&self) {
        self.script(
            // `__TAURI__.core` y `__TAURI_INTERNALS__` están congelados: se observa
            // la petición IPC, que Tauri hace con `fetch` (`…/agent_input`, cuerpo JSON).
            "window.__agentInputs = [];
             const original = window.fetch;
             window.fetch = function (input, init) {
                 try {
                     const url = typeof input === 'string' ? input : input.url;
                     if (/\\/agent_input$/.test(new URL(url).pathname) && init && typeof init.body === 'string') {
                         window.__agentInputs.push(JSON.parse(init.body).req.data);
                     }
                 } catch {}
                 return original.apply(this, arguments);
             };
             return null;",
            vec![],
        )
        .await;
    }

    /// Lo que la UI escribió en los agentes desde [`Self::record_agent_input`].
    pub async fn agent_inputs(&self) -> Vec<String> {
        let value = self.script("return window.__agentInputs;", vec![]).await;
        serde_json::from_value(value).unwrap_or_default()
    }

    /// Elige `value` en un `<select>` como lo haría el usuario (dispara `change`).
    pub async fn select_value(&self, css: &str, value: &str) {
        self.wait_css(css).await;
        self.script(
            "const el = document.querySelector(arguments[0]);
             el.value = arguments[1];
             el.dispatchEvent(new Event('change', { bubbles: true }));",
            vec![json!(css), json!(value)],
        )
        .await;
    }

    /// Estilo calculado de `prop` en el primer elemento que cumple `css`.
    pub async fn computed_style(&self, css: &str, prop: &str) -> String {
        self.wait_css(css).await;
        self.script(
            "return getComputedStyle(document.querySelector(arguments[0]))
                 .getPropertyValue(arguments[1]);",
            vec![json!(css), json!(prop)],
        )
        .await
        .as_str()
        .unwrap_or_default()
        .to_owned()
    }

    /// Espera a que el campo de renombrar dentro de `scope` tenga el foco.
    pub async fn wait_rename_focus(&self, scope: &str) {
        let input = format!("{scope} .rename-input");
        self.wait_css(&input).await;
        wait_for("foco en el campo de renombrar", || async {
            self.script(
                "return document.activeElement === document.querySelector(arguments[0]);",
                vec![json!(input)],
            )
            .await
                == json!(true)
        })
        .await;
    }

    /// Escribe en el campo de renombrar con foco (reemplaza el texto) y confirma.
    pub async fn rename_to(&self, scope: &str, name: &str) {
        self.wait_rename_focus(scope).await;
        let input = format!("{scope} .rename-input");
        self.type_active(&format!("{CTRL}a{RELEASE}{name}{ENTER}"))
            .await;
        self.wait_gone(&input).await;
    }

    pub async fn click_xpath(&self, xpath: &str) {
        wait_for(xpath, || async {
            self.client.find(Locator::XPath(xpath)).await.is_ok()
        })
        .await;
        self.client
            .find(Locator::XPath(xpath))
            .await
            .unwrap()
            .click()
            .await
            .unwrap();
    }

    /// Escribe en el elemento con foco (tras hacer clic en `css`).
    pub async fn type_into(&self, css: &str, keys: &str) {
        self.click(css).await;
        self.type_active(keys).await;
    }

    pub async fn type_active(&self, keys: &str) {
        self.record().await;
        self.client
            .active_element()
            .await
            .unwrap()
            .send_keys(&release_by_toggling(keys))
            .await
            .unwrap();
    }

    /// Ctrl+Shift+Tab. WebKitWebDriver no sabe enviar Shift+Tab (llega como
    /// "Unidentified"): en Linux se emite el `keydown` que generaría el teclado
    /// sobre el elemento con foco; en el resto, la tecla real.
    pub async fn ctrl_shift_tab(&self) {
        if cfg!(target_os = "linux") {
            self.record().await;
            self.script(
                "const t = document.activeElement || document.body;
                 for (const type of ['keydown', 'keyup']) {
                     t.dispatchEvent(new KeyboardEvent(type, {
                         key: 'Tab', code: 'Tab', ctrlKey: true, shiftKey: true,
                         bubbles: true, cancelable: true, composed: true }));
                 }
                 return null;",
                vec![],
            )
            .await;
        } else {
            self.type_active(&format!("{CTRL}{SHIFT}{TAB}{RELEASE}"))
                .await;
        }
    }

    /// Escribe `text` al final del documento del editor: clic, Ctrl+Fin y el texto.
    pub async fn append_in_editor(&self, text: &str) {
        self.click(".cm-content").await;
        self.type_active(&format!("{CTRL}{END}{RELEASE}{text}"))
            .await;
    }

    /// Como `wait_text`, pero con el `textContent` del DOM. El texto "renderizado"
    /// de WebDriver varía entre motores (WebKitGTK devuelve vacío en algunos
    /// elementos con `overflow: hidden`).
    pub async fn wait_dom_text(&self, css: &str, needle: &str) {
        wait_for(&format!("{needle:?} en {css} (DOM)"), || async {
            self.script(
                "const e = document.querySelector(arguments[0]); return e ? e.textContent : '';",
                vec![json!(css)],
            )
            .await
            .as_str()
            .is_some_and(|t| t.contains(needle))
        })
        .await;
    }

    pub async fn script(&self, js: &str, args: Vec<Value>) -> Value {
        self.client.execute(js, args).await.expect("script")
    }

    pub async fn terminal_text(&self) -> String {
        self.terminal_text_of("agent").await
    }

    /// Texto visible de la xterm `name`: `agent` (vista Agente) o `shell` (vista
    /// Terminal).
    pub async fn terminal_text_of(&self, name: &str) -> String {
        self.script(
            "return window.GryphusJs.debugTerminalText(arguments[0]);",
            vec![json!(name)],
        )
        .await
        .as_str()
        .unwrap_or_default()
        .to_owned()
    }

    pub async fn wait_terminal(&self, needle: &str) {
        wait_for(&format!("{needle:?} en la terminal"), || async {
            self.terminal_text().await.contains(needle)
        })
        .await;
    }

    /// Espera `needle` en la consola de la vista Terminal.
    pub async fn wait_shell(&self, needle: &str) {
        wait_for(&format!("{needle:?} en la consola"), || async {
            self.terminal_text_of("shell").await.contains(needle)
        })
        .await;
    }

    /// Valor actual de un `<input>` o `<textarea>`.
    pub async fn value(&self, css: &str) -> String {
        self.script(
            "return document.querySelector(arguments[0])?.value ?? '';",
            vec![json!(css)],
        )
        .await
        .as_str()
        .unwrap_or_default()
        .to_owned()
    }

    /// Las confirmaciones (modal de la UI) se aceptan automáticamente y se registran.
    pub async fn auto_confirm(&self) {
        self.script(
            "window.__confirms = []; window.__gryphusAutoConfirm = true; return null;",
            vec![],
        )
        .await;
    }

    pub async fn invoke(&self, cmd: &str, req: Value) -> Value {
        self.script(
            "return window.__TAURI__.core.invoke(arguments[0], { req: arguments[1] });",
            vec![json!(cmd), req],
        )
        .await
    }

    /// Como [`Self::invoke`], pero un comando que falla devuelve su `IpcError`
    /// (`{ code, message }`) en vez de hacer fallar el script.
    pub async fn invoke_result(&self, cmd: &str, req: Value) -> Result<Value, Value> {
        let res = self
            .script(
                "return window.__TAURI__.core.invoke(arguments[0], { req: arguments[1] })
                     .then(ok => ({ ok }), err => ({ err }));",
                vec![json!(cmd), req],
            )
            .await;
        match res.get("err") {
            Some(err) => Err(err.clone()),
            None => Ok(res["ok"].clone()),
        }
    }

    /// Registra lo que la app escribe en el portapapeles (y lo sigue escribiendo
    /// en el del sistema). Leerlo con [`Self::wait_copied`].
    pub async fn record_clipboard(&self) {
        self.script(
            "window.__copied = [];
             const clip = navigator.clipboard;
             const original = clip.writeText.bind(clip);
             clip.writeText = text => { window.__copied.push(text); return original(text); };
             return null;",
            vec![],
        )
        .await;
    }

    /// Espera la siguiente escritura en el portapapeles y la devuelve.
    pub async fn wait_copied(&self) -> String {
        let start = Instant::now();
        while start.elapsed() < TIMEOUT {
            let next = self
                .script("return window.__copied.shift() ?? null;", vec![])
                .await;
            if let Some(text) = next.as_str() {
                return text.to_owned();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("tiempo agotado esperando: escritura en el portapapeles");
    }

    pub async fn open_project(&self, path: &str) {
        self.wait_css("#project-path").await;
        self.client
            .find(Locator::Css("#project-path"))
            .await
            .unwrap()
            .send_keys(path)
            .await
            .unwrap();
        self.click("#open-path").await;
        self.wait_css(".shell").await;
    }

    /// Crea la feature `name` (worktree nuevo `feat/<name>`) y trabaja en su
    /// worktree: crearla no lo activa (lanzar un agente sí).
    pub async fn new_feature(&self, name: &str) {
        self.click("#new-feature").await;
        self.type_into("#feature-name", name).await;
        self.click("#create-feature").await;
        let feature = format!(r#".feature[data-feature="{name}"]"#);
        self.wait_css(&feature).await;
        self.click(&format!("{feature} .worktree")).await;
        self.wait_css(&format!("{feature} .worktree.active")).await;
        self.wait_text(".pane-right .pane-header", &format!("feat/{name}"))
            .await;
    }

    pub async fn screenshot(&self, name: &str) {
        let dir = workspace().join("target").join("e2e-screens");
        std::fs::create_dir_all(&dir).unwrap();
        if let Ok(png) = self.client.screenshot().await {
            std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
        }
    }
}
