//! Vista Terminal (consolas del sistema en el worktree) contra la app real.
//! Ejecutar: `GRYPHUS_E2E=1 cargo test -p gryphus-e2e --test shell -- --nocapture`.

mod common;

use common::*;
use serde_json::json;

macro_rules! e2e {
    () => {
        if !enabled() {
            eprintln!("omitido: define GRYPHUS_E2E=1 para ejecutar las pruebas e2e");
            return;
        }
    };
}

/// Orden que imprime `GRYPHUS_42` sin que el eco de lo tecleado lo contenga.
const ECHO_42: &str = if cfg!(windows) {
    "echo (\"GRYPHUS_\" + (40+2))"
} else {
    "echo GRYPHUS_$((40+2))"
};

async fn tab_count(app: &App) -> usize {
    app.script(
        "return document.querySelectorAll('.term-tab').length;",
        vec![],
    )
    .await
    .as_u64()
    .unwrap_or_default() as usize
}

/// Abre con el "+" la consola predeterminada (o la primera) y devuelve su id.
async fn open_default_shell(app: &App) -> String {
    let before = tab_count(app).await;
    app.click("#terminal-new").await;
    app.wait_css(".term-menu .shell-option").await;
    let id = app
        .script(
            "const all = [...document.querySelectorAll('.term-menu .shell-option')];
             return (all.find(b => b.querySelector('.shell-default')) ?? all[0]).dataset.shell;",
            vec![],
        )
        .await;
    let id = id.as_str().expect("id de la consola").to_owned();
    app.click(&format!(r#".term-menu .shell-option[data-shell="{id}"]"#))
        .await;
    app.wait_gone(".term-menu").await;
    wait_for("pestaña nueva", || async {
        tab_count(app).await == before + 1
    })
    .await;
    id
}

/// El "+" lista las consolas instaladas; la elegida se abre en el worktree de la
/// feature, cada pestaña conserva su salida y al salir de la consola la pestaña
/// lo indica y se puede cerrar.
#[tokio::test(flavor = "multi_thread")]
async fn system_shells_open_in_the_worktree() {
    e2e!();
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new();
    let app = App::start(&fx).await;
    app.open_project(&fx.root()).await;
    app.new_feature("login").await;

    // La pestaña Terminal está junto a Diff; sin consolas, se ofrecen las instaladas.
    let tabs = app
        .script(
            "return [...document.querySelectorAll('[id^=tab-]')].map(t => t.id);",
            vec![],
        )
        .await;
    let tabs: Vec<String> = serde_json::from_value(tabs).unwrap();
    let diff = tabs.iter().position(|t| t == "tab-diff").expect("Diff");
    assert_eq!(
        tabs.get(diff + 1).map(String::as_str),
        Some("tab-terminal"),
        "{tabs:?}"
    );
    app.click("#tab-terminal").await;
    app.wait_css(".term-empty .shell-option").await;
    assert!(
        app.exists(".term-empty .shell-default").await,
        "una predeterminada"
    );
    app.screenshot("40-terminal-vacia").await;

    // Primera consola: ejecuta órdenes en el worktree de la feature.
    let shell = open_default_shell(&app).await;
    app.wait_gone(".term-empty").await;
    app.wait_css(".term-tab.active").await;
    app.wait_text(".term-header", "activa").await;
    app.click(".sys-terminal").await;
    app.type_active(&format!("{ECHO_42}{ENTER}")).await;
    app.wait_shell("GRYPHUS_42").await;
    app.type_active(&format!("pwd{ENTER}")).await;
    app.wait_shell("repo.worktrees").await;
    let cwd = app.terminal_text_of("shell").await;
    assert!(cwd.contains("login"), "en el worktree de la feature: {cwd}");
    app.screenshot("41-terminal").await;

    // Segunda consola: pestaña propia; volver a la primera recupera su salida.
    let first = app
        .script(
            "return document.querySelector('.term-tab.active').dataset.terminal;",
            vec![],
        )
        .await;
    open_default_shell(&app).await;
    wait_for("la segunda está activa", || async {
        app.script(
            "return document.querySelector('.term-tab.active')?.dataset.terminal;",
            vec![],
        )
        .await
            != first
    })
    .await;
    wait_for("consola nueva sin la salida de la otra", || async {
        !app.terminal_text_of("shell").await.contains("GRYPHUS_42")
    })
    .await;
    // `dataset` devuelve texto.
    let first = first.as_str().expect("id de la primera consola").to_owned();
    let first_tab = format!(r#".term-tab[data-terminal="{first}"]"#);
    app.click(&first_tab).await;
    app.wait_css(&format!("{first_tab}.active")).await;
    app.wait_shell("GRYPHUS_42").await;
    let listed = app.invoke("list_terminals", json!(null)).await;
    assert_eq!(listed.as_array().map(Vec::len), Some(2), "{listed}");
    assert!(listed.to_string().contains("running"), "{listed}");

    // Salir de la consola: la pestaña queda como terminada y "Cerrar" la quita.
    app.click(".sys-terminal").await;
    app.type_active(&format!("exit{ENTER}")).await;
    app.wait_css(&format!("{first_tab}.exited")).await;
    app.wait_text(".term-header", "terminada").await;
    app.click(".term-close-exited").await;
    app.wait_gone(&first_tab).await;
    assert_eq!(tab_count(&app).await, 1);

    // La × de la pestaña cierra la otra; vuelve el estado vacío.
    app.click(".term-tab .term-tab-close").await;
    app.wait_css(".term-empty").await;
    assert_eq!(tab_count(&app).await, 0);
    let listed = app.invoke("list_terminals", json!(null)).await;
    assert_eq!(listed, json!([]), "el backend también las cerró");
    assert!(!shell.is_empty());

    app.quit().await;
}

/// Borrar la feature cierra sus consolas.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_the_feature_closes_its_shells() {
    e2e!();
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new();
    let app = App::start(&fx).await;
    app.open_project(&fx.root()).await;
    app.auto_confirm().await;
    app.new_feature("pago").await;
    let feature = r#".feature[data-feature="pago"]"#;

    app.click("#tab-terminal").await;
    open_default_shell(&app).await;
    app.wait_text(".term-header", "activa").await;

    app.click(&format!("{feature} .feature-header button"))
        .await;
    app.wait_gone(feature).await;
    app.wait_gone(".term-tab").await;
    app.wait_css(".term-empty").await;

    app.quit().await;
}
