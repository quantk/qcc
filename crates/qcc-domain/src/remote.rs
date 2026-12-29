//! Where a git remote points: the host and the project's path on it.

/// A remote URL taken apart. Credentials in it are dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    /// `https`, `http`, `ssh`, `git`; `ssh` for the scp-like `git@host:path`.
    pub scheme: String,
    /// Lowercase.
    pub host: String,
    pub port: Option<u16>,
    /// Without slashes at either end and without `.git`: `group/sub/project`.
    pub path: String,
}

impl Remote {
    /// The same repository whichever way it is reached (ssh or https, any user, any
    /// port): `github.com/owner/repo`, in lowercase, as forges treat paths.
    pub fn key(&self) -> String {
        format!("{}/{}", self.host, self.path).to_lowercase()
    }
}

/// Parse the forms git accepts for a remote on a server:
///
/// - `ssh://git@host:2222/group/project.git`, `git+ssh://…`, `ssh+git://…`
/// - `git@host:group/sub/project.git` (scp-like: no scheme, a colon before any slash)
/// - `https://host:8443/group/project.git`, `http://…`, `git://…`, with or without
///   `user:password@`
///
/// A local path (`/srv/repo.git`, `../repo`, `file://…`) is `None`.
pub fn parse(url: &str) -> Option<Remote> {
    let url = url.trim();
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => return scp_like(url),
    };
    let scheme = match scheme.as_str() {
        "git+ssh" | "ssh+git" => "ssh".to_owned(),
        "ssh" | "https" | "http" | "git" => scheme,
        _ => return None,
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let (host, port) = host_and_port(authority)?;
    Some(Remote { scheme, host, port, path: project_path(path)? })
}

const MAX_ADDRESS_CHARS: usize = 1000;

/// `url` as an address to clone from, though a stranger named it: a server over `https`
/// or `ssh`, with nothing in it that git, ssh or a shell could take for something else.
/// One that holds a password is refused too: it would stay in the clone's configuration.
///
/// Anyone on the way can change what comes over `http`, so it is for `http_server` alone
/// (`host` or `host:port`), a server the user chose to reach like that.
pub fn clone_address(url: &str, http_server: Option<&str>) -> Result<Remote, &'static str> {
    let remote = parse(url).ok_or("it is not an address of a server")?;
    let authority = match url.split_once("://") {
        // Exactly these: `parse` takes others for ssh as well.
        Some((scheme, rest)) if ["ssh", "https", "http"].contains(&scheme) => {
            rest.split('/').next().unwrap_or(rest)
        }
        Some(_) => return Err("only https and ssh are used"),
        None => url.split(':').next().unwrap_or(url),
    };
    let plain = |text: &str| {
        !text.is_empty()
            && !text.starts_with(['-', '.'])
            && text.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    match authority.rsplit_once('@') {
        Some(_) if remote.scheme != "ssh" => return Err("it holds a name or a password"),
        Some((user, _)) if !plain(user) => return Err("its user is not a plain name"),
        _ => {}
    }
    if !plain(&remote.host) {
        return Err("its host is not a plain name");
    }
    let segment = |segment: &str| {
        !segment.is_empty()
            && !segment.starts_with('-')
            && !segment.chars().all(|c| c == '.')
            && segment.chars().all(|c| c.is_ascii_alphanumeric() || "._-+~".contains(c))
    };
    if url.len() > MAX_ADDRESS_CHARS || !remote.path.split('/').all(segment) {
        return Err("its path is not a plain one");
    }
    if remote.scheme == "http" {
        let server = |remote: &Remote| (remote.host.clone(), remote.port.unwrap_or(80));
        let allowed = http_server.and_then(|allowed| parse(&format!("http://{allowed}/any")));
        if allowed.is_none_or(|allowed| server(&allowed) != server(&remote)) {
            return Err("http is used only for a server that the settings name with http://");
        }
    }
    // What `parse` lets go of (spaces around, slashes at the end) git would not.
    let plain_end = |c: char| c.is_ascii_alphanumeric() || "._-+~".contains(c);
    if !url.starts_with(|c: char| c.is_ascii_alphanumeric()) || !url.ends_with(plain_end) {
        return Err("it has something around it");
    }
    Ok(remote)
}

/// `text` without the user and password of each URL in it: the user's own git configuration
/// may put them there, and git repeats them.
pub fn without_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        let end = after
            .find(|c: char| c == '/' || c == '\'' || c == '"' || c.is_whitespace())
            .unwrap_or(after.len());
        rest = after[..end].rfind('@').map_or(after, |user| &after[user + 1..]);
    }
    out.push_str(rest);
    out
}

/// `[user@]host:path`, git's shorthand for ssh. A colon after the first slash
/// makes it a local path.
fn scp_like(url: &str) -> Option<Remote> {
    let (authority, path) = url.split_once(':')?;
    if authority.contains('/') || authority.is_empty() {
        return None;
    }
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() {
        return None;
    }
    Some(Remote {
        scheme: "ssh".to_owned(),
        host: host.to_ascii_lowercase(),
        port: None,
        path: project_path(path)?,
    })
}

/// `host`, `host:port`, `[::1]:port`.
fn host_and_port(authority: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        (host, after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty() {
        return None;
    }
    let port = match port {
        Some("") | None => None,
        Some(port) => Some(port.parse().ok()?),
    };
    Some((host.to_ascii_lowercase(), port))
}

fn project_path(path: &str) -> Option<String> {
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_end_matches('/');
    (!path.is_empty()).then(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(scheme: &str, host: &str, port: Option<u16>, path: &str) -> Option<Remote> {
        Some(Remote { scheme: scheme.into(), host: host.into(), port, path: path.into() })
    }

    #[test]
    fn only_a_plain_https_or_ssh_address_is_cloned() {
        for url in [
            "https://gitlab.com/shop/shop-api.git",
            "https://gitlab.example.com:8443/a/b/c.d_e-f",
            "ssh://git@gitlab.example.com:2222/a/b.git",
            "git@gitlab.com:shop/shop-api.git",
        ] {
            assert_eq!(clone_address(url, None), parse(url).ok_or(""), "{url}");
        }
        for url in [
            "",
            "--upload-pack=touch /tmp/x",
            "-oProxyCommand=x@host:a/b",
            "git@-oProxyCommand=x:a/b",
            "ssh://-oProxyCommand=x/a/b",
            "ssh://git@-oProxyCommand=x/a/b",
            "ext::sh -c touch% /tmp/x",
            "ext://sh/a",
            "file:///srv/repo.git",
            "/srv/repo.git",
            "../repo",
            "http://gitlab.com/a/b.git",
            "git://gitlab.com/a/b.git",
            "git+ssh://git@gitlab.com/a/b.git",
            "HTTPS://gitlab.com/a/b.git",
            "https://oauth2:glpat-xyz@gitlab.com/a/b.git",
            "https://glpat-xyz@gitlab.com/a/b.git",
            "ssh://git:password@gitlab.com/a/b.git",
            "https://gitlab.com/a/../b.git",
            "https://gitlab.com/a/-b.git",
            "https://gitlab.com/a//b.git",
            "https://gitlab.com/a/b.git?x=$(id)",
            "https://gitlab.com/a/b;id",
            "git@gitlab.com:a/b c",
            "git@gitlab.com:a/b\n",
            " https://gitlab.com/a/b",
            "https://gitlab.com/",
        ] {
            assert!(clone_address(url, None).is_err(), "{url:?}");
            assert!(clone_address(url, Some("elsewhere.example")).is_err(), "{url:?}");
        }
    }

    #[test]
    fn http_is_for_the_server_the_user_named_with_it() {
        let allowed = |url: &str, server: &str| clone_address(url, Some(server)).is_ok();
        assert!(allowed("http://127.0.0.1:8929/shop/api.git", "127.0.0.1:8929"));
        assert!(allowed("http://GitLab.lan/shop/api.git", "gitlab.lan:80"));
        assert!(allowed("http://gitlab.lan:80/shop/api.git", "gitlab.lan"));
        assert!(allowed("https://gitlab.com/shop/api.git", "gitlab.lan"));
        for url in [
            "http://127.0.0.1/shop/api.git",
            "http://127.0.0.1:22/shop/api.git",
            "http://127.0.0.2:8929/shop/api.git",
            "http://127.0.0.1:8929.evil.example/shop/api.git",
            "http://me:secret@127.0.0.1:8929/shop/api.git",
            "http://127.0.0.1:8929@evil.example/shop/api.git",
            "http://127.0.0.1:8929/shop/-api.git",
        ] {
            assert!(!allowed(url, "127.0.0.1:8929"), "{url}");
        }
        assert!(!allowed("http://gitlab.lan/a/b", ""));
    }

    #[test]
    fn credentials_in_what_git_says_are_not_repeated() {
        assert_eq!(
            without_credentials(
                "unable to access 'https://me:s3cr@t@host/a': no; see https://x.y/z@1 and ssh://git@h/p"
            ),
            "unable to access 'https://host/a': no; see https://x.y/z@1 and ssh://h/p"
        );
    }

    #[test]
    fn every_form_of_a_server_remote() {
        let cases = [
            (
                "git@gitlab.com:group/project.git",
                remote("ssh", "gitlab.com", None, "group/project"),
            ),
            (
                "git@gitlab.example.com:group/sub/deeper/project.git",
                remote("ssh", "gitlab.example.com", None, "group/sub/deeper/project"),
            ),
            ("gitlab.com:group/project", remote("ssh", "gitlab.com", None, "group/project")),
            (
                "ssh://git@gitlab.example.com:2222/group/sub/project.git",
                remote("ssh", "gitlab.example.com", Some(2222), "group/sub/project"),
            ),
            (
                "ssh://git@GitLab.Example.com/group/project",
                remote("ssh", "gitlab.example.com", None, "group/project"),
            ),
            (
                "git+ssh://git@gitlab.com/group/project.git",
                remote("ssh", "gitlab.com", None, "group/project"),
            ),
            (
                "https://gitlab.example.com:8443/group/sub/project.git",
                remote("https", "gitlab.example.com", Some(8443), "group/sub/project"),
            ),
            (
                "https://oauth2:glpat-xyz@gitlab.com/group/project.git/",
                remote("https", "gitlab.com", None, "group/project"),
            ),
            ("http://localhost:8929/a/b", remote("http", "localhost", Some(8929), "a/b")),
            ("ssh://git@[::1]:2222/a/b.git", remote("ssh", "::1", Some(2222), "a/b")),
            (
                "  git@gitlab.com:group/project.git\n",
                remote("ssh", "gitlab.com", None, "group/project"),
            ),
        ];
        for (url, expected) in cases {
            assert_eq!(parse(url), expected, "{url}");
        }
    }

    #[test]
    fn one_repository_has_one_key_however_it_is_reached() {
        let keys: Vec<String> = [
            "git@github.com:Owner/Repo.git",
            "https://user:token@github.com/owner/repo",
            "ssh://git@github.com:22/owner/repo.git",
        ]
        .iter()
        .map(|url| parse(url).unwrap().key())
        .collect();
        assert!(keys.iter().all(|key| key == "github.com/owner/repo"), "{keys:?}");
    }

    #[test]
    fn local_paths_and_odd_urls_are_not_remotes_on_a_server() {
        for url in [
            "/srv/git/project.git",
            "../project",
            "./a:b",
            "file:///srv/git/project.git",
            "https://gitlab.com/",
            "https://gitlab.com",
            "git@gitlab.com:",
            "ftp://gitlab.com/a/b",
            "https://gitlab.com:port/a/b",
            "",
        ] {
            assert_eq!(parse(url), None, "{url}");
        }
    }
}
