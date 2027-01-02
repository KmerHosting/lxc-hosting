//! `lxc-hosting` — one binary for the two processes PM2 ran, plus the CI helper:
//!
//!   lxc-hosting [serve]            the web server and API (127.0.0.1:3050, HOST/PORT)
//!   lxc-hosting serve --test-mode  the same as a read-only test copy (YTS_TEST_MODE=true)
//!   lxc-hosting terminal-gateway   the websocket terminal gateway (127.0.0.1:3051, YTS_TERMINAL_PORT)
//!   lxc-hosting guest-bootstrap ssh|motd|network|cloud-init|nic|password [arg]
//!                                  prints the scripts run inside a new server (scripts/guest-bootstrap.ts)
//!
//! `.env` in the working directory is read first; its values override the environment, as the
//! PM2 ecosystem file did.

use std::io::Write as _;
use std::process::ExitCode;

use lxc_hosting::config::{Config, load_env_file};
use lxc_hosting::state::AppState;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("serve");
    if command == "guest-bootstrap" {
        return guest_bootstrap(args.get(1).map(String::as_str).unwrap_or(""), args.get(2).map(String::as_str).unwrap_or(""));
    }
    if let Ok(dir) = std::env::current_dir() {
        // Before the runtime starts any thread.
        load_env_file(&dir);
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(8 * 1024 * 1024).build() {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("Unable to start the runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut config = Config::from_env();
    // `serve --test-mode`: a test copy whatever .env says (DEPLOY-TEST.md).
    if args.iter().skip(1).any(|arg| arg == "--test-mode") {
        config.test_mode = true;
    }
    let result = match command {
        "serve" => runtime.block_on(async move { lxc_hosting::app::serve(AppState::new(config)).await }),
        "instant-worker" => runtime.block_on(async move { lxc_hosting::app::serve_instant_only(AppState::new(config)).await }),
        "terminal-gateway" => runtime.block_on(lxc_hosting::terminal::serve(config)),
        "--help" | "-h" | "help" => {
            println!(
                "Usage: lxc-hosting [serve [--test-mode] | instant-worker | terminal-gateway | guest-bootstrap ssh|motd|network|cloud-init|nic|password [arg]]"
            );
            return ExitCode::SUCCESS;
        }
        other => {
            eprintln!("Unknown command: {other}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// scripts/guest-bootstrap.ts: prints the exact scripts the portal runs inside a new customer
/// server, so CI can run them on real LXD containers.
fn guest_bootstrap(kind: &str, arg: &str) -> ExitCode {
    use lxc_hosting::guest;
    let needs_ip = || -> Result<&str, String> {
        let ok = arg.strip_prefix("10.241.35.").is_some_and(|last| (1..=3).contains(&last.len()) && last.bytes().all(|b| b.is_ascii_digit()));
        if ok { Ok(arg) } else { Err(format!("{kind} needs an address in 10.241.35.0/24")) }
    };
    let output = match kind {
        "ssh" => Ok(guest::SSH_BOOTSTRAP.to_string()),
        "motd" => Ok(guest::MOTD_BOOTSTRAP.to_string()),
        "network" => needs_ip().map(guest::network_bootstrap),
        "cloud-init" => needs_ip().map(guest::cloud_init_network_config),
        // rootPasswordScript(password) with its default unlock = true.
        "password" => Ok(guest::root_password_script(arg, true)),
        "nic" => {
            needs_ip().map(|ip| lxc_hosting::network::isolation_settings(ip).iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join("\n"))
        }
        _ => {
            eprintln!("Usage: lxc-hosting guest-bootstrap ssh|motd|network|cloud-init|nic [ipv4]");
            return ExitCode::from(2);
        }
    };
    match output {
        Ok(text) => {
            let mut stdout = std::io::stdout().lock();
            if stdout.write_all(text.as_bytes()).and_then(|()| stdout.flush()).is_err() {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("Error: {message}");
            ExitCode::FAILURE
        }
    }
}
