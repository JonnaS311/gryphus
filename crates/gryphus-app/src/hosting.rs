//! Lógica pura para publicar una branch: base por defecto, título y descripción de
//! la pull request y la página web para abrirla cuando no hay CLI del servicio.

use gryphus_core::ports::{Branch, CommitSummary};
use gryphus_core::BranchName;

/// Contra qué se compara la base para ver "toda la branch": lo que tendrá la pull
/// request, es decir, la base del remoto. Primero la branch remota que sigue la
/// local (`develop` → `origin/develop`), luego `origin/<base>` y, sin remoto, la
/// local. Una copia local atrasada (sin `git pull`) hacía que el diff de una
/// branch al día arrastrara todo lo publicado desde entonces: cientos de miles de
/// líneas que no eran suyas. `None` si la base no existe.
pub fn compare_ref(base: &BranchName, branches: &[Branch]) -> Option<BranchName> {
    let remote_exists = |name: &str| {
        branches
            .iter()
            .any(|b| b.is_remote && b.name.as_str() == name)
    };
    let local = branches.iter().find(|b| !b.is_remote && &b.name == base);
    if let Some(upstream) = local.and_then(|b| b.upstream.as_deref()) {
        if remote_exists(upstream) {
            return BranchName::parse(upstream).ok();
        }
    }
    let origin = format!("origin/{}", base.as_str());
    if remote_exists(&origin) {
        return BranchName::parse(&origin).ok();
    }
    if local.is_some() || branches.iter().any(|b| b.is_remote && &b.name == base) {
        return Some(base.clone());
    }
    None
}

/// Base con la que comparar y a la que fusionar: la branch por defecto del remoto
/// (`origin/HEAD`) y, si no se conoce, `main` o `master` si existen.
pub fn pick_base(remote_default: Option<BranchName>, branches: &[String]) -> Option<BranchName> {
    if remote_default.is_some() {
        return remote_default;
    }
    ["main", "master"]
        .into_iter()
        .find(|name| {
            branches
                .iter()
                .any(|b| b == name || b.strip_prefix("origin/") == Some(*name))
        })
        .and_then(|name| BranchName::parse(name).ok())
}

/// Título por defecto: el asunto del commit si solo hay uno; si no, el nombre de la
/// branch legible (`feat/login-oauth` → `Login oauth`).
pub fn default_title(commits_newest_first: &[CommitSummary], head: &BranchName) -> String {
    if let [only] = commits_newest_first {
        return only.subject.clone();
    }
    let last = head.as_str().rsplit('/').next().unwrap_or(head.as_str());
    let words = last.replace(['-', '_'], " ");
    let mut chars = words.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => head.as_str().to_owned(),
    }
}

/// Descripción por defecto: con varios commits, la lista de sus asuntos (del más
/// antiguo al más reciente); con uno solo, nada (el título ya lo dice).
pub fn default_body(commits_newest_first: &[CommitSummary]) -> String {
    if commits_newest_first.len() < 2 {
        return String::new();
    }
    commits_newest_first
        .iter()
        .rev()
        .map(|c| format!("- {}\n", c.subject))
        .collect()
}

/// Página web para abrir una pull request (merge request) de `head` contra `base`,
/// a partir de la URL del remoto (https o ssh). GitHub, GitLab y Bitbucket; `None`
/// para otros servidores. Nunca incluye credenciales de la URL.
pub fn compare_url(remote: &str, base: &str, head: &str) -> Option<String> {
    let (host, repo) = split_remote(remote)?;
    let (b, h) = (encode(base), encode(head));
    let lower = host.to_ascii_lowercase();
    if lower.contains("github") {
        Some(format!("https://{host}/{repo}/compare/{b}...{h}?expand=1"))
    } else if lower.contains("gitlab") {
        Some(format!(
            "https://{host}/{repo}/-/merge_requests/new?merge_request%5Bsource_branch%5D={h}&merge_request%5Btarget_branch%5D={b}"
        ))
    } else if lower == "bitbucket.org" {
        Some(format!(
            "https://{host}/{repo}/pull-requests/new?source={h}&dest={b}"
        ))
    } else {
        None
    }
}

/// `(host, owner/repo)` de una URL de remoto, sin usuario, puerto ni `.git`.
fn split_remote(remote: &str) -> Option<(String, String)> {
    let remote = remote.trim();
    let (authority, path) = if let Some((scheme, rest)) = remote.split_once("://") {
        if !matches!(scheme, "https" | "http" | "ssh" | "git") {
            return None;
        }
        rest.split_once('/')?
    } else {
        // Sintaxis scp de ssh: `git@github.com:owner/repo.git`.
        let (authority, path) = remote.split_once(':')?;
        if authority.contains('/') || authority.len() == 1 {
            return None; // ruta local o unidad de Windows (`C:`)
        }
        (authority, path)
    };
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?.trim();
    let repo = path.trim_matches('/');
    let repo = repo.strip_suffix(".git").unwrap_or(repo).trim_matches('/');
    if host.is_empty() || !repo.contains('/') {
        return None;
    }
    Some((host.to_owned(), repo.to_owned()))
}

/// Codifica lo que no es seguro en una URL (`/` se queda: las branches lo usan).
fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(subject: &str) -> CommitSummary {
        CommitSummary {
            oid: "abc1234".into(),
            subject: subject.into(),
        }
    }

    fn branch(name: &str) -> BranchName {
        BranchName::parse(name).unwrap()
    }

    fn local(name: &str, upstream: Option<&str>) -> Branch {
        Branch {
            name: branch(name),
            is_remote: false,
            upstream: upstream.map(str::to_owned),
            ahead: 0,
            behind: 0,
            checked_out: false,
        }
    }

    fn remote(name: &str) -> Branch {
        Branch {
            is_remote: true,
            ..local(name, None)
        }
    }

    #[test]
    fn the_base_is_compared_with_what_the_pull_request_will_have() {
        let develop = branch("develop");
        // La local sigue a su remota: se compara con la remota (aunque la local
        // esté atrasada miles de commits).
        let branches = [
            local("develop", Some("origin/develop")),
            remote("origin/develop"),
        ];
        assert_eq!(
            compare_ref(&develop, &branches),
            Some(branch("origin/develop"))
        );
        // Sigue a otro remoto (un fork que sigue a `upstream`): manda el que sigue.
        let branches = [
            local("develop", Some("upstream/develop")),
            remote("upstream/develop"),
            remote("origin/develop"),
        ];
        assert_eq!(
            compare_ref(&develop, &branches),
            Some(branch("upstream/develop"))
        );
        // Sin upstream configurado, `origin/<base>` si existe.
        let branches = [local("develop", None), remote("origin/develop")];
        assert_eq!(
            compare_ref(&develop, &branches),
            Some(branch("origin/develop"))
        );
        // Solo en el remoto.
        assert_eq!(
            compare_ref(&develop, &[remote("origin/develop")]),
            Some(branch("origin/develop"))
        );
    }

    #[test]
    fn without_a_remote_the_local_base_is_used() {
        let main = branch("main");
        assert_eq!(
            compare_ref(&main, &[local("main", None)]),
            Some(main.clone())
        );
        // Su upstream ya no existe (borrada en el remoto): la local.
        assert_eq!(
            compare_ref(&main, &[local("main", Some("origin/main"))]),
            Some(main.clone())
        );
        // Una base que es una branch remota tal cual.
        assert_eq!(
            compare_ref(&branch("origin/main"), &[remote("origin/main")]),
            Some(branch("origin/main"))
        );
        assert_eq!(compare_ref(&main, &[local("develop", None)]), None);
    }

    #[test]
    fn base_prefers_the_remote_default_then_main_then_master() {
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            pick_base(Some(branch("develop")), &names(&["main"])),
            Some(branch("develop"))
        );
        assert_eq!(
            pick_base(None, &names(&["feat/x", "master", "main"])),
            Some(branch("main"))
        );
        assert_eq!(pick_base(None, &names(&["master"])), Some(branch("master")));
        assert_eq!(
            pick_base(None, &names(&["origin/main"])),
            Some(branch("main")),
            "solo en el remoto también vale"
        );
        assert_eq!(pick_base(None, &names(&["feat/x", "maintenance"])), None);
    }

    #[test]
    fn title_uses_the_single_commit_or_the_branch_name() {
        assert_eq!(
            default_title(&[commit("feat: login")], &branch("feat/x")),
            "feat: login"
        );
        assert_eq!(
            default_title(&[commit("b"), commit("a")], &branch("feat/login-con_oauth")),
            "Login con oauth"
        );
        assert_eq!(default_title(&[], &branch("arreglo")), "Arreglo");
    }

    #[test]
    fn body_lists_commits_oldest_first_only_when_there_are_several() {
        assert_eq!(default_body(&[]), "");
        assert_eq!(default_body(&[commit("solo")]), "");
        assert_eq!(
            default_body(&[commit("tercero"), commit("segundo"), commit("primero")]),
            "- primero\n- segundo\n- tercero\n"
        );
    }

    #[test]
    fn compare_url_understands_https_and_ssh_remotes() {
        let expected = "https://github.com/acme/app/compare/main...feat/login?expand=1";
        for remote in [
            "https://github.com/acme/app.git",
            "https://github.com/acme/app",
            "https://user:token@github.com/acme/app.git",
            "git@github.com:acme/app.git",
            "ssh://git@github.com/acme/app.git",
            "ssh://git@github.com:22/acme/app/",
        ] {
            assert_eq!(
                compare_url(remote, "main", "feat/login").as_deref(),
                Some(expected),
                "{remote}"
            );
        }
    }

    #[test]
    fn compare_url_for_gitlab_bitbucket_and_enterprise_github() {
        assert_eq!(
            compare_url("git@gitlab.com:grupo/sub/app.git", "main", "feat/x").as_deref(),
            Some("https://gitlab.com/grupo/sub/app/-/merge_requests/new?merge_request%5Bsource_branch%5D=feat/x&merge_request%5Btarget_branch%5D=main")
        );
        assert_eq!(
            compare_url("https://bitbucket.org/team/app.git", "main", "fix").as_deref(),
            Some("https://bitbucket.org/team/app/pull-requests/new?source=fix&dest=main")
        );
        assert_eq!(
            compare_url("https://github.acme.com/team/app", "main", "fix#1").as_deref(),
            Some("https://github.acme.com/team/app/compare/main...fix%231?expand=1")
        );
    }

    #[test]
    fn compare_url_is_none_for_unknown_or_local_remotes() {
        for remote in [
            "/srv/git/app.git",
            "C:\\repos\\app.git",
            "file:///srv/git/app.git",
            "https://git.example.com/team/app.git",
            "https://github.com/solo-owner",
            "",
        ] {
            assert_eq!(compare_url(remote, "main", "x"), None, "{remote}");
        }
    }
}
