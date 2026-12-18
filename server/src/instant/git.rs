//! Git sources: https only, a public host name (no IP literal, no private or local name), depth 1.
//! The clone runs inside the build container; a token travels on stdin into a file of that
//! container read by GIT_ASKPASS, so it is never on a command line or in a log.

use super::InstantError;

pub fn invalid(message: &str) -> InstantError {
    InstantError::new(
        400,
        "INVALID_GIT_URL",
        message.to_string(),
        "Use the HTTPS clone URL of the repository, e.g. https://github.com/user/repo.git. For a private repository, add a personal access token.",
    )
}

/// Validates a clone URL and returns it normalized (no credentials, no query).
pub fn validate_url(raw: &str) -> Result<String, InstantError> {
    let url = url::Url::parse(raw.trim()).map_err(|_| invalid("This is not a valid URL."))?;
    if url.scheme() != "https" {
        return Err(invalid("Only https:// Git URLs are accepted."));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("Do not put credentials in the URL: use the token field."));
    }
    let Some(url::Host::Domain(host)) = url.host() else { return Err(invalid("The URL must use a host name, not an IP address.")) };
    let host = host.to_lowercase();
    if !host.contains('.') || host.ends_with(".local") || host.ends_with(".internal") || host.ends_with(".localhost") || host.ends_with("kmerhosting.com") {
        return Err(invalid("This Git host is not reachable from Instant Deploy."));
    }
    if url.port().is_some_and(|p| p != 443) {
        return Err(invalid("Use the standard HTTPS port."));
    }
    let path = url.path().trim_end_matches('/');
    if path.matches('/').count() < 2 || path.contains("..") {
        return Err(invalid("The URL must point to a repository (https://host/owner/repo)."));
    }
    Ok(format!("https://{host}{path}"))
}

/// Branch names: git ref rules, conservatively.
pub fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 200
        && !branch.starts_with('-')
        && !branch.starts_with('/')
        && !branch.contains("..")
        && !branch.ends_with(".lock")
        && branch.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
}

pub fn valid_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= 512 && token.chars().all(|c| c.is_ascii_graphic())
}

/// Removes anything that looks like credentials from git output before it is logged.
pub fn redact(text: &str, token: Option<&str>) -> String {
    let mut out = text.to_string();
    if let Some(t) = token.filter(|t| t.len() >= 4) {
        out = out.replace(t, "***");
    }
    static CREDS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"https://[^/@\s]+@").expect("regex"));
    CREDS.replace_all(&out, "https://***@").into_owned()
}

/// `sh -c CLONE_SCRIPT sh <url> <branch or ""> <dest>` inside the build container. With a token
/// file (/run/kh/token) git asks /run/kh/askpass, which prints it.
pub const CLONE_SCRIPT: &str = r#"set -eu
url="$1"; branch="$2"; dest="$3"
export GIT_TERMINAL_PROMPT=0 GIT_CONFIG_NOSYSTEM=1 HOME=/tmp
if [ -s /run/kh/token ]; then
  printf '#!/bin/sh\ncase "$1" in Username*) echo x-access-token;; *) cat /run/kh/token;; esac\n' > /run/kh/askpass
  chmod 700 /run/kh/askpass
  export GIT_ASKPASS=/run/kh/askpass
fi
ulimit -f 2097152
if [ -n "$branch" ]; then
  git -c protocol.file.allow=never -c core.symlinks=true clone --depth 1 --single-branch --no-tags --branch "$branch" -- "$url" "$dest"
else
  git -c protocol.file.allow=never -c core.symlinks=true clone --depth 1 --single-branch --no-tags -- "$url" "$dest"
fi
rm -rf "$dest/.git" /run/kh/token /run/kh/askpass
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_repositories() {
        assert_eq!(validate_url("https://github.com/vercel/next.js.git").unwrap(), "https://github.com/vercel/next.js.git");
        assert_eq!(validate_url(" https://GitLab.com/a/b/ ").unwrap(), "https://gitlab.com/a/b");
        for bad in [
            "http://github.com/a/b",
            "git@github.com:a/b.git",
            "ssh://github.com/a/b",
            "file:///etc",
            "https://1.2.3.4/a/b",
            "https://[::1]/a/b",
            "https://localhost/a/b",
            "https://user:pw@github.com/a/b",
            "https://github.com/a",
            "https://github.com:8443/a/b",
            "https://lxc.kmerhosting.com/a/b",
        ] {
            assert!(validate_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn branches_and_tokens() {
        assert!(valid_branch("main") && valid_branch("feature/x-1"));
        for bad in ["", "-x", "a..b", "a b", "x;rm", "$(id)", "x.lock"] {
            assert!(!valid_branch(bad), "{bad}");
        }
        assert!(valid_token("ghp_abcDEF123"));
        assert!(!valid_token("a b") && !valid_token(""));
    }

    #[test]
    fn tokens_never_reach_the_log() {
        let out = redact("fatal: could not read from https://ghp_SECRET@github.com/a/b ghp_SECRET", Some("ghp_SECRET"));
        assert!(!out.contains("ghp_SECRET"));
        assert!(out.contains("https://***@github.com"));
    }
}
