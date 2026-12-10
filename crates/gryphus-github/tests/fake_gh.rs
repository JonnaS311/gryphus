//! `GhCli` contra un `gh` falso (un script que registra sus argumentos y responde
//! como el real). Solo Unix: en Windows un script no se ejecuta sin intérprete.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use gryphus_core::ports::{HostingPort, NewPullRequest, PortErrorKind, PullRequestState};
use gryphus_core::BranchName;
use gryphus_github::GhCli;

struct FakeGh {
    dir: tempfile::TempDir,
}

impl FakeGh {
    /// `body`: shell que se ejecuta tras registrar los argumentos.
    fn new(body: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let script = format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> \"{log}\"; done\n\
             printf -- '--\\n' >> \"{log}\"\n\
             [ \"$GH_PROMPT_DISABLED\" = 1 ] || {{ echo 'pregunta' >&2; exit 9; }}\n{body}\n",
            log = dir.path().join("args.log").display(),
        );
        let path = dir.path().join("gh");
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir }
    }

    fn gh(&self) -> GhCli {
        GhCli::new(self.dir.path().join("gh"))
    }

    fn cwd(&self) -> &Path {
        self.dir.path()
    }

    /// Argumentos de cada llamada.
    fn calls(&self) -> Vec<Vec<String>> {
        let log = fs::read_to_string(self.dir.path().join("args.log")).unwrap_or_default();
        log.split("--\n")
            .filter(|c| !c.is_empty())
            .map(|c| c.lines().map(str::to_owned).collect())
            .collect()
    }
}

fn branch(name: &str) -> BranchName {
    BranchName::parse(name).unwrap()
}

#[test]
fn finds_the_latest_pull_request_of_the_branch() {
    let fake = FakeGh::new(
        r#"echo '[{"baseRefName":"main","isDraft":false,"number":7,"state":"MERGED","title":"Login","url":"https://github.com/a/b/pull/7"}]'"#,
    );
    let pr = fake
        .gh()
        .find_pull_request(fake.cwd(), &branch("feat/login"))
        .unwrap()
        .unwrap();
    assert_eq!(pr.number, 7);
    assert_eq!(pr.state, PullRequestState::Merged);
    let call = &fake.calls()[0];
    assert_eq!(&call[..4], ["pr", "list", "--head", "feat/login"]);
    assert!(
        call.contains(&"all".to_owned()),
        "también fusionadas y cerradas"
    );
}

#[test]
fn no_pull_request_is_none() {
    let fake = FakeGh::new("echo '[]'");
    assert_eq!(
        fake.gh()
            .find_pull_request(fake.cwd(), &branch("feat/x"))
            .unwrap(),
        None
    );
}

#[test]
fn creates_with_title_body_base_and_draft() {
    let fake = FakeGh::new(
        "echo 'Warning: 1 uncommitted change' >&2\necho 'https://github.com/a/b/pull/15'",
    );
    let req = NewPullRequest {
        head: branch("feat/login"),
        base: branch("main"),
        title: "feat: login; con \"comillas\"".into(),
        body: "- uno\n- dos\n".into(),
        draft: true,
    };
    let pr = fake.gh().create_pull_request(fake.cwd(), &req).unwrap();
    assert_eq!(pr.number, 15);
    assert_eq!(pr.url, "https://github.com/a/b/pull/15");
    assert_eq!(pr.state, PullRequestState::Draft);
    let call = &fake.calls()[0];
    let after = |flag: &str| {
        let i = call.iter().position(|a| a == flag).unwrap();
        call[i + 1].clone()
    };
    assert_eq!(after("--head"), "feat/login");
    assert_eq!(after("--base"), "main");
    assert_eq!(after("--title"), "feat: login; con \"comillas\"");
    assert_eq!(after("--body"), "- uno");
    assert!(call.contains(&"--draft".to_owned()));
}

#[test]
fn errors_from_gh_are_classified() {
    let fake = FakeGh::new(
        "echo 'To get started with GitHub CLI, please run:  gh auth login' >&2\nexit 4",
    );
    let err = fake
        .gh()
        .find_pull_request(fake.cwd(), &branch("feat/x"))
        .unwrap_err();
    assert_eq!(err.kind, PortErrorKind::PermissionDenied);
    assert!(err.message.contains("gh auth login"));
}

#[test]
fn a_missing_gh_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let gh = GhCli::new(PathBuf::from("/no/existe/gh"));
    let err = gh
        .find_pull_request(dir.path(), &branch("feat/x"))
        .unwrap_err();
    assert_eq!(err.kind, PortErrorKind::Unavailable);
    assert!(err.message.contains("gh auth login"));
}
