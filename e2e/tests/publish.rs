//! Panel de publicación de la vista Diff (commit, push y pull request) contra la
//! app real. Ejecutar: `GRYPHUS_E2E=1 cargo test -p gryphus-e2e --test publish -- --nocapture`.

mod common;

use std::path::{Path, PathBuf};

use common::*;

macro_rules! e2e {
    () => {
        if !enabled() {
            eprintln!("omitido: define GRYPHUS_E2E=1 para ejecutar las pruebas e2e");
            return;
        }
    };
}

fn diff_item(path: &str) -> String {
    format!(r#".diff-files-item[data-path="{path}"]"#)
}

/// Crea la feature `name` desde la UI, trabaja en su worktree y devuelve su ruta.
async fn new_feature(app: &App, fx: &Fixture, name: &str) -> PathBuf {
    app.new_feature(name).await;
    let wt = fx.repo.base().join("repo.worktrees").join(name);
    assert!(wt.exists(), "worktree en disco: {}", wt.display());
    wt
}

fn last_subject(fx: &Fixture, cwd: &Path) -> String {
    fx.repo
        .git(cwd, &["log", "-1", "--format=%s"])
        .trim()
        .to_owned()
}

/// Commit desde la UI: las casillas eligen qué archivos entran; Ctrl+Enter en
/// el mensaje hace el commit; sin cambios queda un estado vacío que lleva a los
/// cambios de la rama.
#[tokio::test(flavor = "multi_thread")]
async fn commit_selected_files_from_the_diff() {
    e2e!();
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new().with_repo_git_config();
    let app = App::start(&fx).await;
    app.open_project(&fx.root()).await;
    let wt = new_feature(&app, &fx, "login").await;

    fx.repo.write_file(&wt, "src/a.txt", "a\n");
    fx.repo.write_file(&wt, "src/b.txt", "b\n");
    app.click("#tab-diff").await;
    app.wait_css(&diff_item("src/a.txt")).await;
    app.wait_css(&diff_item("src/b.txt")).await;
    app.wait_text("#diff-changes", "2").await;
    app.wait_text("#branch-name", "feat/login").await;
    app.wait_text("#branch-sync", "Sin remoto").await;
    app.wait_text("#diff-selected-count", "2 de 2").await;

    // Sin mensaje no se puede hacer commit.
    app.wait_css("#commit:disabled").await;

    // Desmarcar b.txt → el commit solo lleva a.txt.
    app.click(&format!("{} .diff-check", diff_item("src/b.txt")))
        .await;
    app.wait_text("#diff-selected-count", "1 de 2").await;
    app.wait_css(&format!("{}.excluded", diff_item("src/b.txt")))
        .await;
    app.type_into("#commit-message", "feat: a").await;
    app.wait_text("#commit", "1").await;
    app.screenshot("30-commit-seleccion").await;
    app.click("#commit").await;

    app.wait_gone(&diff_item("src/a.txt")).await;
    app.wait_css(&diff_item("src/b.txt")).await;
    app.wait_text("#publish-notice", "feat: a").await;
    assert_eq!(last_subject(&fx, &wt), "feat: a");
    let files = fx
        .repo
        .git(&wt, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.trim(), "src/a.txt", "solo el archivo marcado");
    assert_eq!(app.value("#commit-message").await, "", "mensaje limpio");
    // El archivo que quedó fuera vuelve a estar marcado para el siguiente commit.
    app.wait_text("#diff-selected-count", "1 de 1").await;

    // Ctrl+Enter en el mensaje hace el commit del resto.
    app.type_into("#commit-message", &format!("feat: b{CTRL}{ENTER}{RELEASE}"))
        .await;
    app.wait_text("#diff-empty-title", "Todo está commiteado")
        .await;
    assert_eq!(last_subject(&fx, &wt), "feat: b");
    app.screenshot("31-todo-commiteado").await;

    // Desde el estado vacío, a los cambios de la rama respecto a main.
    app.wait_text("#diff-from-main", "main").await;
    app.wait_text("#diff-from-main", "2").await;
    app.click("#diff-empty-action").await;
    app.wait_css("#diff-from-main.on").await;
    app.wait_css(&diff_item("src/a.txt")).await;
    app.wait_css(&diff_item("src/b.txt")).await;
    // Sin casillas ni caja de commit en ese modo.
    app.wait_gone("#commit-message").await;
    assert!(!app.exists(".diff-check").await);

    app.quit().await;
}

/// Elementos que cumplen `css` en el DOM.
async fn count(app: &App, css: &str) -> u64 {
    app.script(
        "return document.querySelectorAll(arguments[0]).length;",
        vec![serde_json::json!(css)],
    )
    .await
    .as_u64()
    .unwrap_or_default()
}

fn diff_file(path: &str) -> String {
    format!(r#".diff-file[data-path="{path}"]"#)
}

/// Contra una base muy atrasada, "Desde main" podía ser de millones de líneas: la
/// vista web se quedaba sin memoria intentando pintarlo entero y se congelaba.
/// Ahora se pinta un número acotado de líneas; lo demás sale plegado (con un
/// botón para verlo) u omitido si ni siquiera se envía.
#[tokio::test(flavor = "multi_thread")]
async fn a_huge_branch_diff_is_not_painted_whole() {
    e2e!();
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new().with_repo_git_config();
    let app = App::start(&fx).await;
    app.open_project(&fx.root()).await;
    let wt = new_feature(&app, &fx, "enorme").await;

    let lines = |n: usize| (0..n).map(|i| format!("linea {i}\n")).collect::<String>();
    // 8 × 600 líneas: las seis primeras caben en el presupuesto (4.000), el resto
    // sale plegado.
    for i in 0..8 {
        fx.repo.write_file(&wt, &format!("m/{i}.txt"), &lines(600));
    }
    fx.repo.write_file(&wt, "big.txt", &lines(1_500)); // > 1.000: plegado
    fx.repo.write_file(&wt, "huge.txt", &lines(10_001)); // el backend no lo envía
    fx.repo.write_file(&wt, "small.txt", &lines(5));
    fx.repo.commit_all(&wt, "mucho trabajo");

    app.click("#tab-diff").await;
    app.click("#diff-from-main").await;
    app.wait_css("#diff-from-main.on").await;
    app.wait_css(&format!("{} .diff-omitted", diff_file("huge.txt")))
        .await;
    app.wait_text("#diff-too-big", "1 archivo").await;
    app.wait_css(&format!("{} .diff-folded", diff_file("big.txt")))
        .await;
    app.wait_css(&format!("{} .diff-folded", diff_file("m/6.txt")))
        .await;
    app.wait_css(&format!("{} .diff-folded", diff_file("m/7.txt")))
        .await;
    // Todos los archivos siguen en el árbol, con sus cifras.
    assert_eq!(count(&app, ".diff-files-item").await, 11);
    app.wait_text(&format!("{} .added", diff_item("huge.txt")), "+10001")
        .await;
    assert_eq!(
        count(&app, &format!("{} .line", diff_file("small.txt"))).await,
        5,
        "lo pequeño cabe tras lo plegado"
    );
    let painted = count(&app, ".diff .line").await;
    assert_eq!(painted, 6 * 600 + 5, "solo se pinta lo que cabe");
    app.screenshot("32-diff-enorme").await;

    // "Mostrar" pinta ese archivo sin plegar ni desplegar los demás.
    app.click(&format!("{} .diff-show", diff_file("big.txt")))
        .await;
    app.wait_gone(&format!("{} .diff-folded", diff_file("big.txt")))
        .await;
    assert_eq!(
        count(&app, &format!("{} .line", diff_file("big.txt"))).await,
        1_500
    );
    assert!(
        app.exists(&format!("{} .diff-folded", diff_file("m/6.txt")))
            .await
    );
    assert_eq!(count(&app, ".diff .line").await, painted + 1_500);

    // Un cambio en un archivo solo repinta ese archivo: los demás conservan sus
    // nodos (antes, cada cambio en disco repintaba el diff entero).
    app.script(
        "document.querySelector(arguments[0]).dataset.marca = '1';",
        vec![serde_json::json!(diff_file("m/0.txt"))],
    )
    .await;
    fx.repo.write_file(&wt, "small.txt", &lines(6));
    app.wait_text("#diff-changes", "1").await;
    app.click("#diff-from-main").await;
    wait_for("small.txt con 6 líneas", || async {
        count(&app, &format!("{} .line", diff_file("small.txt"))).await == 6
    })
    .await;
    assert!(
        app.exists(&format!(r#"{}[data-marca="1"]"#, diff_file("m/0.txt")))
            .await,
        "m/0.txt no se volvió a pintar"
    );

    app.quit().await;
}

/// `gh` falso: registra sus argumentos y responde como el real. `pr list`
/// devuelve la PR creada (si la hay) con el estado de `state`.
#[cfg(unix)]
fn fake_gh(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = format!(
        r#"#!/bin/sh
dir="{dir}"
for a in "$@"; do printf '%s\n' "$a" >> "$dir/gh-args.log"; done
printf -- '--\n' >> "$dir/gh-args.log"
case "$1 $2" in
  "pr list")
    if [ -f "$dir/gh-title" ]; then
      state=$(cat "$dir/gh-state" 2>/dev/null || echo OPEN)
      printf '[{{"baseRefName":"main","isDraft":false,"number":42,"state":"%s","title":"%s","url":"https://github.com/acme/repo/pull/42"}}]\n' "$state" "$(cat "$dir/gh-title")"
    else
      echo '[]'
    fi ;;
  "pr create")
    prev=""
    for a in "$@"; do [ "$prev" = "--title" ] && printf '%s' "$a" > "$dir/gh-title"; prev="$a"; done
    echo "https://github.com/acme/repo/pull/42" ;;
  *) echo "gh falso: no soportado: $*" >&2; exit 1 ;;
esac
"#,
        dir = dir.display()
    );
    let path = dir.join("gh");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Ciclo completo de una feature: commit y push (publica la rama), crear la PR
/// desde la app (con un `gh` falso) y, ya fusionada, archivar la feature.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn commit_push_pull_request_and_archive() {
    e2e!();
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new().with_repo_git_config();
    let remote = fx.repo.add_remote();
    fx.repo.set_remote_head();
    let gh_dir = fx.repo.base().join("gh");
    std::fs::create_dir_all(&gh_dir).unwrap();
    let gh = fake_gh(&gh_dir);
    let fx = fx.with_env("GRYPHUS_GH", &gh.to_string_lossy());
    let gh_calls = || std::fs::read_to_string(gh_dir.join("gh-args.log")).unwrap_or_default();

    let app = App::start(&fx).await;
    app.open_project(&fx.root()).await;
    app.auto_confirm().await;
    let wt = new_feature(&app, &fx, "login").await;

    // Commit y push: la rama se publica en origin con su commit.
    fx.repo.write_file(&wt, "login.txt", "formulario\n");
    app.click("#tab-diff").await;
    app.wait_css(&diff_item("login.txt")).await;
    app.wait_text("#branch-sync", "Sin publicar").await;
    app.type_into("#commit-message", "feat: login").await;
    app.click("#commit-push").await;
    app.wait_text("#publish-notice", "publicada").await;
    let published = fx.repo.git(
        fx.repo.base(),
        &[
            "--git-dir",
            &remote,
            "log",
            "-1",
            "--format=%s",
            "feat/login",
        ],
    );
    assert_eq!(published.trim(), "feat: login");
    app.wait_text("#branch-sync", "Al día con origin/feat/login")
        .await;

    // Sin PR todavía: la acción principal la crea dentro de la app.
    app.wait_text("#branch-action", "Crear pull request").await;
    assert!(
        gh_calls().contains("pr\nlist\n--head\nfeat/login"),
        "{}",
        gh_calls()
    );
    app.click("#branch-action").await;
    app.wait_css(".pr-dialog").await;
    assert_eq!(
        app.value("#pr-title").await,
        "feat: login",
        "título sugerido"
    );
    assert_eq!(app.value("#pr-base").await, "main");
    app.screenshot("32-nueva-pr").await;
    app.click("#pr-create").await;
    app.wait_gone(".pr-dialog").await;
    app.wait_text("#publish-notice", "Pull request #42 creada")
        .await;
    app.wait_text("#pr-chip", "#42").await;
    app.wait_text("#branch-action", "Ver PR #42").await;
    let calls = gh_calls();
    assert!(
        calls.contains("pr\ncreate\n--head\nfeat/login\n--base\nmain\n--title\nfeat: login"),
        "{calls}"
    );
    assert!(!calls.contains("--draft"), "{calls}");
    app.screenshot("33-pr-abierta").await;

    // Fusionada en GitHub: al volver a la app se ofrece archivar la feature.
    std::fs::write(gh_dir.join("gh-state"), "MERGED").unwrap();
    app.script(
        "window.dispatchEvent(new Event('focus')); return null;",
        vec![],
    )
    .await;
    app.wait_text("#pr-chip", "fusionada").await;
    app.wait_text("#branch-action", "Archivar feature").await;
    app.click("#branch-action").await;
    app.wait_gone(r#".feature[data-feature="login"]"#).await;
    assert!(!wt.exists(), "el worktree se borró");
    let branches = fx
        .repo
        .git(fx.repo.root(), &["branch", "--list", "feat/login"]);
    assert!(branches.contains("feat/login"), "la rama se conserva");
    let confirms = app.script("return window.__confirms;", vec![]).await;
    assert!(
        confirms.to_string().contains("Archivar la feature"),
        "{confirms}"
    );

    app.quit().await;
}

/// "Desde main" se compara con la base del remoto (la de la pull request), no con
/// la `main` local: sin `git pull`, una rama al día arrastraba todo lo que otros
/// publicaron desde entonces (cientos de miles de líneas que congelaban la vista).
#[tokio::test(flavor = "multi_thread")]
async fn branch_diff_ignores_a_stale_local_base() {
    e2e!();
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new()
        .with_repo_git_config()
        .with_env("GRYPHUS_GH", "gryphus-gh-no-instalado");
    fx.repo.add_remote();
    fx.repo.set_remote_head();
    let app = App::start(&fx).await;
    app.open_project(&fx.root()).await;
    let wt = new_feature(&app, &fx, "al-dia").await;

    // Otros publican en origin/main; la rama lo trae, la `main` local no.
    fx.repo.push_from_elsewhere("main");
    fx.repo.git(&wt, &["fetch", "-q", "origin"]);
    fx.repo
        .git(&wt, &["merge", "-q", "--ff-only", "origin/main"]);
    fx.repo.write_file(&wt, "mio.txt", "mío\n");
    fx.repo.commit_all(&wt, "feat: mío");
    let behind = fx.repo.git(
        fx.repo.root(),
        &["rev-list", "--count", "main..origin/main"],
    );
    assert_eq!(behind.trim(), "1", "la main local quedó atrás");

    app.click("#tab-diff").await;
    app.click("#diff-from-main").await;
    app.wait_css("#diff-from-main.on").await;
    app.wait_css(&diff_item("mio.txt")).await;
    assert_eq!(
        count(&app, r#".diff-files-item[data-path^="de-otra-persona"]"#).await,
        0,
        "lo de otros no es de esta rama"
    );
    app.wait_text("#diff-from-main .count", "1").await;

    app.quit().await;
}

/// Errores explicados en el panel: un push rechazado porque el remoto avanzó.
#[tokio::test(flavor = "multi_thread")]
async fn rejected_push_is_explained() {
    e2e!();
    let _serial = SERIAL.lock().await;
    // Sin `gh` (no se consulta GitHub desde CI): la PR se ofrece en el navegador.
    let fx = Fixture::new()
        .with_repo_git_config()
        .with_env("GRYPHUS_GH", "gryphus-gh-no-instalado");
    fx.repo.add_remote();
    fx.repo.set_remote_head();
    let app = App::start(&fx).await;
    app.open_project(&fx.root()).await;
    let wt = new_feature(&app, &fx, "pago").await;

    // Publicar la rama; otra persona sube un commit; aquí otro commit local.
    fx.repo.write_file(&wt, "uno.txt", "1\n");
    fx.repo.commit_all(&wt, "feat: uno");
    app.click("#tab-diff").await;
    app.wait_text("#branch-action", "Publicar rama").await;
    app.click("#branch-action").await;
    app.wait_text("#publish-notice", "publicada").await;
    app.wait_text("#branch-action", "Abrir pull request en el navegador")
        .await;
    fx.repo.push_from_elsewhere("feat/pago");
    fx.repo.write_file(&wt, "dos.txt", "2\n");
    fx.repo.commit_all(&wt, "feat: dos");
    app.wait_text("#branch-action", "Push").await;
    app.click("#branch-action").await;
    app.wait_css("#publish-notice.error").await;
    let text = app.text("#publish-notice").await;
    assert!(
        text.contains("pull") || text.contains("trae"),
        "el aviso dice cómo seguir: {text}"
    );
    app.screenshot("34-push-rechazado").await;

    app.quit().await;
}
