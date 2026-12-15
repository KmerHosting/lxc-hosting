//! Scripts that set up a new customer server from inside the container
//! (src/lib/server/guest-bootstrap.ts and motd.ts). The script texts in scripts/guest/ are the
//! exact bytes the TypeScript functions produced; only the placeholders are filled here.
//! CI runs them on real LXD containers (.github/workflows/guest-images.yml).

use crate::util::shell_quote;

pub const SSH_BOOTSTRAP: &str = include_str!("../scripts/guest/ssh.sh");
pub const MOTD_BOOTSTRAP: &str = include_str!("../scripts/guest/motd.sh");
const NETWORK: &str = include_str!("../scripts/guest/network.sh");
const CLOUD_INIT: &str = include_str!("../scripts/guest/cloud-init.yaml");
const PASSWORD_UNLOCK: &str = include_str!("../scripts/guest/password-unlock.sh");
const PASSWORD: &str = include_str!("../scripts/guest/password.sh");

/// Replaces each token in one pass, so a value can never be read as another token.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    'outer: while !rest.is_empty() {
        for (token, value) in values {
            if let Some(tail) = rest.strip_prefix(token) {
                out.push_str(value);
                rest = tail;
                continue 'outer;
            }
        }
        let ch = rest.chars().next().expect("non-empty");
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

pub fn cloud_init_network_config(ipv4: &str) -> String {
    fill(CLOUD_INIT, &[("__IPV4__", ipv4)])
}

pub fn network_bootstrap(ipv4: &str) -> String {
    fill(NETWORK, &[("__IPV4__", ipv4)])
}

/// Sets root's password. With `unlock`, also unlocks root, removes any expiry and gives it bash.
pub fn root_password_script(password: &str, unlock: bool) -> String {
    let pair = shell_quote(&format!("root:{password}"));
    let secret = shell_quote(password);
    fill(if unlock { PASSWORD_UNLOCK } else { PASSWORD }, &[("__PAIR__", &pair), ("__SECRET__", &secret)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_is_single_quoted_once() {
        let script = root_password_script("a'b __SECRET__", false);
        assert!(script.contains("printf '%s\\n' 'root:a'\\''b __SECRET__' | chpasswd"));
        assert!(script.contains("printf '%s\\n%s\\n' 'a'\\''b __SECRET__' 'a'\\''b __SECRET__' | passwd root"));
        assert!(!root_password_script("x", false).contains("passwd -u root"));
        assert!(root_password_script("x", true).contains("passwd -u root"));
    }

    #[test]
    fn network_scripts_use_the_address() {
        assert!(cloud_init_network_config("10.241.35.20").contains("      - 10.241.35.20/24\n"));
        let script = network_bootstrap("10.241.35.20");
        assert!(script.contains("Address=10.241.35.20/24"));
        assert!(!script.contains("__IPV4__"));
        // A real newline inside the first printf, as the TypeScript template produced.
        assert!(script.contains("printf 'nameserver 10.241.35.1\nnameserver 1.1.1.1\n' > /etc/resolv.conf"));
    }

    #[test]
    fn motd_and_ssh_scripts_are_intact() {
        assert!(MOTD_BOOTSTRAP.contains("Thanks for using KmerHosting."));
        assert!(SSH_BOOTSTRAP.starts_with("\nset -eu\n"));
        assert!(SSH_BOOTSTRAP.contains("printf '%s\\n' \"$effective\" | grep -qix 'permitrootlogin yes'"));
    }
}
