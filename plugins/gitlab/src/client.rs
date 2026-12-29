//! The GitLab REST API v4 as every feature of the plugin talks to it: the forge's
//! description, how the token is sent, the URLs of a project and what a failed
//! answer means.

use qcc_forge::Forge;
use serde::Deserialize;

pub const FORGE: Forge = Forge {
    name: "GitLab",
    plugin: "gitlab",
    secret_prefix: "GITLAB_",
    default_secret: "GITLAB_TOKEN",
    default_instances: r#"[{"url":"https://gitlab.com"}]"#,
    setting_example: "https://gitlab.com, https://gitlab.example.com GITLAB_WORK_TOKEN",
    token_kind: "with the read_api scope (api, to write review comments)",
};

/// Personal, project and group access tokens go in `PRIVATE-TOKEN`.
pub fn auth(token: &str) -> Vec<(String, String)> {
    vec![("PRIVATE-TOKEN".into(), token.into())]
}

/// `unreserved` characters stay, everything else is %-encoded: a project path
/// becomes one segment (`group%2Fproject`), and a branch a safe query value.
pub fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

pub fn project_url(base: &str, project: &str) -> String {
    format!("{base}/api/v4/projects/{}", encode(project))
}

/// What a failed answer says, for the panel.
pub fn error_message(status: u16, body: &[u8]) -> String {
    let hint = match status {
        401 => "the token was refused: it may be wrong, expired or revoked",
        403 => "the token may not read this project: it needs the read_api scope",
        404 => "no such project, or the token cannot see it",
        429 => "too many requests: GitLab asks to wait",
        500..=599 => "GitLab failed to answer",
        _ => "GitLab refused the request",
    };
    with_reason(hint, status, body)
}

/// What GitLab said to something the plugin wrote. Reading needs `read_api`,
/// writing needs `api` (and a role that may comment), so a 403 says that.
pub fn write_error_message(status: u16, body: &[u8]) -> String {
    let hint = match status {
        403 => {
            "GitLab did not accept the write: the token needs the api scope (read_api only \
             reads) and a role that may comment in the project"
        }
        400 | 422 => "GitLab did not accept the comment",
        _ => return error_message(status, body),
    };
    with_reason(hint, status, body)
}

/// What GitLab said to an approval, or to one taken back.
pub fn approval_error_message(status: u16, body: &[u8]) -> String {
    let hint = match status {
        // GitLab says so of a good token as well.
        401 => "GitLab does not let you approve this merge request",
        403 => {
            "GitLab did not accept it: the token needs the api scope (read_api only reads) \
             and a role that may approve in the project"
        }
        _ => return error_message(status, body),
    };
    with_reason(hint, status, body)
}

/// What GitLab said to a discussion being resolved or opened again.
pub fn resolve_error_message(status: u16, body: &[u8]) -> String {
    let hint = match status {
        403 => {
            "GitLab does not let you resolve this discussion: the token needs the api scope, and \
             you a role in the project"
        }
        404 => "GitLab has no such discussion any more, or does not show it to you",
        _ => return error_message(status, body),
    };
    with_reason(hint, status, body)
}

/// GitLab puts its reason in `message` or `error`.
fn with_reason(hint: &str, status: u16, body: &[u8]) -> String {
    #[derive(Deserialize)]
    struct Raw {
        message: Option<serde_json::Value>,
        error: Option<String>,
    }
    let said = serde_json::from_slice::<Raw>(body).ok().and_then(|raw| {
        raw.message
            .map(|message| match message {
                serde_json::Value::String(text) => text,
                other => other.to_string(),
            })
            .or(raw.error)
    });
    match said {
        Some(said) if !said.is_empty() => format!("{hint} ({status}: {said})"),
        _ => format!("{hint} ({status})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_says_what_gitlab_said_and_what_it_likely_means() {
        assert_eq!(
            error_message(401, br#"{"message":"401 Unauthorized"}"#),
            "the token was refused: it may be wrong, expired or revoked (401: 401 Unauthorized)"
        );
        assert_eq!(
            error_message(403, br#"{"error":"insufficient_scope"}"#),
            "the token may not read this project: it needs the read_api scope (403: insufficient_scope)"
        );
        assert_eq!(
            error_message(502, b"<html>bad gateway</html>"),
            "GitLab failed to answer (502)"
        );
    }

    #[test]
    fn a_refused_write_asks_for_the_api_scope() {
        let said = write_error_message(403, br#"{"message":"403 Forbidden"}"#);
        assert!(said.contains("needs the api scope (read_api only reads)"), "{said}");
        assert!(said.ends_with(" (403: 403 Forbidden)"), "{said}");
        assert!(
            write_error_message(400, br#"{"message":"line_code can't be blank"}"#)
                .starts_with("GitLab did not accept the comment")
        );
        for status in [401, 429] {
            assert_eq!(write_error_message(status, b""), error_message(status, b""));
        }
    }

    #[test]
    fn names_are_encoded_as_one_segment() {
        assert_eq!(encode("ünï"), "%C3%BCn%C3%AF");
        assert_eq!(
            project_url("https://example.org/gitlab", "a/b"),
            "https://example.org/gitlab/api/v4/projects/a%2Fb"
        );
    }
}
