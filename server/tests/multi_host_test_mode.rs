//! Test mode (DEPLOY-TEST.md) with a remote host: a test copy refuses every change before anything
//! is sent over SSH. Its own test binary, because test mode is process-wide and never turned off.

use lxc_hosting::hosts::Host;
use lxc_hosting::lxd::{self, LXD_PROJECT};

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[tokio::test]
async fn test_mode_refuses_remote_changes_before_ssh() {
    // An unreachable documentation address: an immediate refusal proves nothing was sent.
    let host = Host { ssh_target: Some("root@192.0.2.1".into()), ..Host::local("host77") };
    lxc_hosting::config::enable_test_mode();
    let e = host.lxc(&strings(&["delete", "abc123", "--project", LXD_PROJECT, "--force"]), 5_000).await.unwrap_err();
    assert!(e.message.starts_with("Test mode:"), "{}", e.message);
    let e = host.lxc(&strings(&["exec", "abc123", "--project", LXD_PROJECT, "--", "sh", "-lc", "id"]), 5_000).await.unwrap_err();
    assert!(e.message.starts_with("Test mode:"), "{}", e.message);
    let e = host.exec("nginx", &strings(&["-s", "reload"]), 5_000).await.unwrap_err();
    assert!(e.message.starts_with("Test mode:"), "{}", e.message);
    assert!(host.write_file("/etc/nginx/sites-available/x", b"x", 0o644).await.unwrap_err().message.starts_with("Test mode:"));
    assert!(host.remove_file("/etc/nginx/sites-enabled/x").await.unwrap_err().message.starts_with("Test mode:"));
    assert!(host.create_dir_all("/var/www/x").await.unwrap_err().message.starts_with("Test mode:"));
    assert!(host.symlink("/a", "/b").await.unwrap_err().message.starts_with("Test mode:"));
    // Reads stay allowed (they would reach the host).
    assert!(lxd::lxc_reads_only(&strings(&["list", "--project", LXD_PROJECT, "--format", "json"])));
    // The local host refuses the same way.
    let local = Host::local("kmerhosting-server-1");
    assert!(local.lxc(&strings(&["start", "abc123", "--project", LXD_PROJECT]), 5_000).await.unwrap_err().message.starts_with("Test mode:"));
    assert!(local.exec("ufw", &strings(&["allow", "2202/tcp"]), 5_000).await.unwrap_err().message.starts_with("Test mode:"));
}
