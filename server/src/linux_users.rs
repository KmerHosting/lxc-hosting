//! Linux accounts inside a customer server (src/lib/server/linux-users.ts).

use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::instance_access::{Owned, record_instance_event};
use crate::lxd::{LXD_PROJECT, lxc_t};
use crate::state::AppState;
use crate::terminal_ticket::is_linux_user_name;

/// `new LinuxUserError(message, status)`.
pub fn linux_user_error(message: &str, status: u16) -> Error {
    Error { message: message.into(), kind: "LinuxUserError", status: Some(status), ..Default::default() }
}

fn is_no_login_shell(shell: &str) -> bool {
    let base = shell.rsplit('/').next().unwrap_or(shell);
    matches!(base, "nologin" | "false" | "true" | "sync" | "halt" | "shutdown")
}

/// root first, then the regular accounts of an /etc/passwd file that can open a shell.
pub fn parse_linux_users(passwd: &str) -> Vec<String> {
    let mut names: Vec<String> = passwd
        .split('\n')
        .map(|line| line.trim().split(':').collect::<Vec<_>>())
        .filter(|f| {
            let uid = crate::util::to_number(&Value::String(f.get(2).unwrap_or(&"").to_string()));
            f.len() == 7 && is_linux_user_name(f[0]) && f[0] != "root" && (1000.0..65534.0).contains(&uid) && f[6].starts_with('/') && !is_no_login_shell(f[6])
        })
        .map(|f| f[0].to_string())
        .collect();
    names.sort();
    names.dedup();
    std::iter::once("root".to_string()).chain(names).collect()
}

pub fn users_json(names: &[String]) -> Value {
    Value::Array(names.iter().map(|n| json!({ "name": n })).collect())
}

pub async fn list_linux_users(host: &crate::hosts::Host, lxd_name: &str) -> Result<Vec<String>> {
    let out = lxc_t(host, crate::args!["exec", lxd_name, "--project", LXD_PROJECT, "--", "cat", "/etc/passwd"], 30_000).await?;
    Ok(parse_linux_users(&out.stdout))
}

// The name arrives as $1, never as part of the script.
const CREATE_USER: &str = r#"if id "$1" >/dev/null 2>&1 || grep -q "^$1:" /etc/group; then exit 17; fi
shell=$(command -v bash || echo /bin/sh)
if command -v useradd >/dev/null 2>&1; then useradd -m -s "$shell" "$1"
elif command -v adduser >/dev/null 2>&1; then adduser -D -s "$shell" "$1"
else exit 18; fi"#;

pub async fn create_linux_user(state: &AppState, instance: &Owned, input: Option<&Value>) -> Result<String> {
    let Some(name) = input.and_then(Value::as_str).filter(|n| is_linux_user_name(n)) else {
        return Err(linux_user_error("Use 1 to 32 lowercase letters, digits, hyphens or underscores, starting with a letter or underscore", 400));
    };
    let Some(_guard) = state.instance_operation(instance.id()) else {
        return Err(linux_user_error("Another action is already in progress", 409));
    };
    let host = instance.host(&state.db).await?;
    if let Err(e) = lxc_t(&host, crate::args!["exec", instance.lxd_name(), "--project", LXD_PROJECT, "--", "sh", "-lc", CREATE_USER, "sh", name], 60_000).await
    {
        return Err(match e.code() {
            "17" => linux_user_error("A user or group with this name already exists", 409),
            "18" => linux_user_error("This distribution has no tool to create users", 422),
            _ => e,
        });
    }
    drop(_guard);
    record_instance_event(&state.db, instance, "info", "Linux user created", json!({ "linuxUser": name })).await?;
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/linux-users.test.ts
    #[test]
    fn root_first_then_login_accounts() {
        let passwd = [
            "zoe:x:1001:1001::/home/zoe:/bin/sh",
            "root:x:0:0:root:/root:/bin/bash",
            "daemon:x:1:1::/usr/sbin:/usr/sbin/nologin",
            "alice:x:1000:1000::/home/alice:/bin/bash",
            "app:x:1002:1002::/srv/app:/usr/sbin/nologin",
            "job:x:1003:1003::/srv/job:/bin/false",
            "nobody:x:65534:65534::/nonexistent:/bin/sh",
            "",
        ]
        .join("\n");
        assert_eq!(parse_linux_users(&passwd), vec!["root", "alice", "zoe"]);
    }

    #[test]
    fn safe_user_names_only() {
        for name in ["root", "deploy", "_svc", "web-1", &"a".repeat(32)] {
            assert!(is_linux_user_name(name), "{name}");
        }
        for name in ["", "1abc", "-rf", "Admin", "a b", "a;id", "$(id)", "a\n", "a.b", &"a".repeat(33)] {
            assert!(!is_linux_user_name(name), "{name}");
        }
    }

    #[test]
    fn the_linux_user_is_signed_into_the_ticket() {
        use crate::terminal_ticket::*;
        let now = chrono::Utc::now().timestamp();
        let (token, _) = create_terminal_ticket(Some("test-secret"), "u", "i", "vps-1", Some("alice")).unwrap();
        assert_eq!(verify_terminal_ticket(Some("test-secret"), &token, now).unwrap().user.as_deref(), Some("alice"));
        let (plain, _) = create_terminal_ticket(Some("test-secret"), "u", "i", "vps-1", None).unwrap();
        assert_eq!(verify_terminal_ticket(Some("test-secret"), &plain, now).unwrap().user, None);
        assert!(create_terminal_ticket(Some("test-secret"), "u", "i", "vps-1", Some("a;id")).is_err());
        let parts: Vec<&str> = token.split('.').collect();
        use base64::Engine;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mut payload: Value = serde_json::from_slice(&b64.decode(parts[1]).unwrap()).unwrap();
        payload["user"] = json!("root");
        let forged = b64.encode(payload.to_string());
        assert!(verify_terminal_ticket(Some("test-secret"), &format!("{}.{}.{}", parts[0], forged, parts[2]), now).is_none());
    }
}
