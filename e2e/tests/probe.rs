//! TEMPORAL (issue #6): qué eventos de teclado genera el driver de WebDriver con
//! cada secuencia de `send_keys`. Imprime un informe; no afirma nada.

mod common;

use common::*;
use serde_json::json;

const SETUP: &str = r#"
window.__ev = [];
const log = (e) => {
  const m = (e.ctrlKey ? 'C' : '') + (e.shiftKey ? 'S' : '') + (e.altKey ? 'A' : '');
  window.__ev.push(`${e.type}:${e.key}${m ? '+' + m : ''}`);
};
for (const t of ['keydown', 'keyup']) document.addEventListener(t, log, true);
document.addEventListener('beforeinput', (e) => window.__ev.push(`beforeinput:${e.inputType}:${e.data}`), true);
let box = document.getElementById('probe-input');
if (!box) {
  box = document.createElement('input');
  box.id = 'probe-input';
  document.body.prepend(box);
  const ed = document.createElement('div');
  ed.id = 'probe-edit';
  ed.contentEditable = 'true';
  ed.style.minHeight = '20px';
  document.body.prepend(ed);
}
return null;
"#;

async fn probe(app: &App, target: &str, label: &str, calls: &[&str]) {
    app.script(
        "window.__ev = [];
         const el = document.getElementById(arguments[0]);
         if (el.tagName === 'INPUT') el.value = 'base'; else el.textContent = 'base';
         el.focus();
         return null;",
        vec![json!(target)],
    )
    .await;
    for keys in calls {
        app.type_active(keys).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let res = app
        .script(
            "const el = document.getElementById(arguments[0]);
             return { value: el.tagName === 'INPUT' ? el.value : el.textContent, ev: window.__ev };",
            vec![json!(target)],
        )
        .await;
    eprintln!("PROBE [{target}] {label}: {res}");
}

#[tokio::test(flavor = "multi_thread")]
async fn keyboard_probe() {
    if !enabled() {
        return;
    }
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new();
    let app = App::start(&fx).await;
    app.wait_css("#project-path").await;
    app.script(SETUP, vec![]).await;

    for target in ["probe-input", "probe-edit"] {
        probe(&app, target, "texto 'ab'", &["ab"]).await;
        probe(&app, target, "mayúsculas 'AB-c'", &["AB-c"]).await;
        probe(
            &app,
            target,
            "CTRL a RELEASE xy",
            &[&format!("{CTRL}a{RELEASE}xy")],
        )
        .await;
        probe(
            &app,
            target,
            "CTRL a CTRL xy",
            &[&format!("{CTRL}a{CTRL}xy")],
        )
        .await;
        probe(
            &app,
            target,
            "[CTRL a RELEASE] [xy]",
            &[&format!("{CTRL}a{RELEASE}"), "xy"],
        )
        .await;
        probe(&app, target, "[CTRL a] [xy]", &[&format!("{CTRL}a"), "xy"]).await;
        probe(
            &app,
            target,
            "SHIFT x RELEASE y",
            &[&format!("{SHIFT}x{RELEASE}y")],
        )
        .await;
        probe(
            &app,
            target,
            "CTRL END RELEASE z",
            &[&format!("{CTRL}{END}{RELEASE}z")],
        )
        .await;
        probe(&app, target, "ENTER", &[ENTER]).await;
        probe(
            &app,
            target,
            "CTRL SHIFT TAB RELEASE",
            &[&format!("{CTRL}{SHIFT}{TAB}{RELEASE}")],
        )
        .await;
        // Restaurar el foco (Tab lo mueve).
        app.script(SETUP, vec![]).await;
    }
    app.quit().await;
}
