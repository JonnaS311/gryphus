//! Lectura de la salida de `gh` y clasificación de sus errores.

use gryphus_core::ports::{PortError, PortErrorKind, PortResult, PullRequest, PullRequestState};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPullRequest {
    number: u64,
    url: String,
    title: String,
    state: String,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    base_ref_name: String,
}

/// `gh pr list --json number,url,title,state,isDraft,baseRefName`.
pub(crate) fn pull_requests(json: &str) -> PortResult<Vec<PullRequest>> {
    let raw: Vec<GhPullRequest> = serde_json::from_str(json.trim()).map_err(|e| {
        PortError::new(
            PortErrorKind::Corrupted,
            format!("respuesta de gh inesperada: {e}"),
        )
    })?;
    Ok(raw
        .into_iter()
        .map(|pr| PullRequest {
            state: match (pr.state.to_ascii_uppercase().as_str(), pr.is_draft) {
                ("MERGED", _) => PullRequestState::Merged,
                ("CLOSED", _) => PullRequestState::Closed,
                (_, true) => PullRequestState::Draft,
                _ => PullRequestState::Open,
            },
            number: pr.number,
            url: pr.url,
            title: pr.title,
            base: pr.base_ref_name,
        })
        .collect())
}

/// `gh pr create` imprime la URL de la pull request (al final, tras posibles avisos).
pub(crate) fn created_url(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| l.starts_with("https://") || l.starts_with("http://"))
        .map(str::to_owned)
}

/// `https://github.com/o/r/pull/12` → 12.
pub(crate) fn number_from_url(url: &str) -> Option<u64> {
    let (_, tail) = url.trim_end_matches('/').rsplit_once("/pull/")?;
    tail.split(['/', '#', '?']).next()?.parse().ok()
}

/// Tipo de error a partir del mensaje de `gh`.
pub fn classify_failure(stderr: &str) -> PortErrorKind {
    let s = stderr.to_ascii_lowercase();
    let has = |needle: &str| s.contains(needle);
    if has("already exists") {
        return PortErrorKind::AlreadyExists;
    }
    if has("gh auth login")
        || has("not logged in")
        || has("authentication")
        || has("bad credentials")
        || has("http 401")
        || has("must have push access")
        || has("http 403")
    {
        return PortErrorKind::PermissionDenied;
    }
    if has("no commits between") {
        return PortErrorKind::Conflict;
    }
    if has("none of the git remotes")
        || has("no git remotes")
        || has("not a git repository")
        || has("could not determine")
        || has("multiple remotes")
        || has("set-default")
        || has("error connecting")
        || has("could not resolve")
        || has("timeout")
    {
        return PortErrorKind::Unavailable;
    }
    if has("base ref must be a branch") || has("head sha can't be blank") || has("invalid") {
        return PortErrorKind::InvalidInput;
    }
    PortErrorKind::Io
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_json_maps_states_and_drafts() {
        let json = r#"[
            {"baseRefName":"main","isDraft":false,"number":12,"state":"OPEN","title":"Login","url":"https://github.com/a/b/pull/12"},
            {"baseRefName":"main","isDraft":true,"number":13,"state":"OPEN","title":"WIP","url":"u13"},
            {"baseRefName":"develop","isDraft":false,"number":9,"state":"MERGED","title":"Hecho","url":"u9"},
            {"baseRefName":"main","isDraft":true,"number":8,"state":"CLOSED","title":"No","url":"u8"}
        ]"#;
        let prs = pull_requests(json).unwrap();
        assert_eq!(
            prs[0],
            PullRequest {
                number: 12,
                url: "https://github.com/a/b/pull/12".into(),
                title: "Login".into(),
                state: PullRequestState::Open,
                base: "main".into(),
            }
        );
        let states: Vec<_> = prs.iter().map(|p| p.state).collect();
        assert_eq!(
            states,
            [
                PullRequestState::Open,
                PullRequestState::Draft,
                PullRequestState::Merged,
                PullRequestState::Closed
            ]
        );
        assert_eq!(prs[2].base, "develop");
        assert!(pull_requests("[]\n").unwrap().is_empty());
        assert_eq!(
            pull_requests("no es json").unwrap_err().kind,
            PortErrorKind::Corrupted
        );
    }

    #[test]
    fn created_url_skips_warnings() {
        let out = "Warning: 2 uncommitted changes\n\nCreating pull request for feat/x into main in a/b\n\nhttps://github.com/a/b/pull/42\n";
        assert_eq!(
            created_url(out).as_deref(),
            Some("https://github.com/a/b/pull/42")
        );
        assert_eq!(created_url("sin url"), None);
        assert_eq!(number_from_url("https://github.com/a/b/pull/42"), Some(42));
        assert_eq!(number_from_url("https://github.com/a/b/pull/42/"), Some(42));
        assert_eq!(number_from_url("https://github.com/a/b/pull/7#x"), Some(7));
        assert_eq!(number_from_url("https://github.com/a/b"), None);
    }

    #[test]
    fn failures_are_classified() {
        use PortErrorKind::*;
        for (stderr, kind) in [
            ("a pull request for branch \"feat/x\" into branch \"main\" already exists:\nhttps://github.com/a/b/pull/3", AlreadyExists),
            ("To get started with GitHub CLI, please run:  gh auth login", PermissionDenied),
            ("HTTP 401: Bad credentials (https://api.github.com/graphql)", PermissionDenied),
            ("pull request create failed: GraphQL: No commits between main and feat/x (createPullRequest)", Conflict),
            ("none of the git remotes configured for this repository point to a known GitHub host.", Unavailable),
            ("error connecting to api.github.com", Unavailable),
            ("algo raro", Io),
        ] {
            assert_eq!(classify_failure(stderr), kind, "{stderr}");
        }
    }
}
