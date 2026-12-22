//! Web terminal gateway (server/terminal-gateway.mjs): a WebSocket on 127.0.0.1:3051 that runs
//! `lxc exec` in a pseudo-terminal for one signed, single-use ticket.
//!
//! Checks, in the order the Node gateway made them: path exactly `/terminal-ws`, Origin equal to
//! YTS_PUBLIC_ORIGIN, a valid HMAC ticket in Sec-WebSocket-Protocol, the ticket consumed once in
//! yts_terminal_tickets. Anything else gets a plain 403.
//!
//! One customer session per instance (and one administrator session beside it): a new one closes the
//! previous one and takes its place. The browser is pinged, so a connection that died without a
//! goodbye ends within a minute, and the `lxc exec` client is killed on its host when a session ends.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};

use crate::db::{Database, P};
use crate::lxd::LXD_PROJECT;
use crate::params;
use crate::terminal_ticket::{TerminalTicketPayload, verify_terminal_ticket};

const MAX_PAYLOAD: usize = 16 * 1024;
const IDLE_TIMEOUT: Duration = Duration::from_secs(20 * 60);
const SESSION_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);
const PING_INTERVAL: Duration = Duration::from_secs(15);
/// Nothing received (not even a pong) for this long: the browser is gone.
const PEER_TIMEOUT: Duration = Duration::from_secs(50);
/// A send that does not finish in this time means the connection is dead.
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Marks the `lxc exec` client of a session on its host, so it can be found and killed.
const SESSION_MARK: &str = "KMH_TERMINAL_SESSION";
const INPUT_BYTES_PER_SECOND: usize = 64 * 1024;
const DEFAULT_ORIGIN: &str = "https://yourtinyserver.kmerhosting.com";
const DEFAULT_ADMIN_ORIGIN: &str = "https://admin.dash.kmerhosting.com";

/// The portal origin takes customer tickets; the admin console origin takes only admin tickets.
pub fn origin_accepts(portal_origin: &str, admin_origin: &str, origin: Option<&str>, admin_ticket: bool) -> bool {
    match origin {
        Some(o) if o == portal_origin => true,
        Some(o) if o == admin_origin => admin_ticket,
        _ => false,
    }
}

/// A session's number and the signal that it was replaced.
pub type OpenSession = (u64, Arc<Notify>);

/// The open sessions, by key. Opening a key again tells its previous session to stop.
#[derive(Clone, Default)]
pub struct Sessions {
    open: Arc<Mutex<HashMap<String, OpenSession>>>,
    next: Arc<AtomicU64>,
}

impl Sessions {
    /// Takes the key and returns the session number and the signal that it was replaced.
    pub fn open(&self, key: &str) -> OpenSession {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let replaced = Arc::new(Notify::new());
        let previous = self.open.lock().unwrap_or_else(|p| p.into_inner()).insert(key.to_string(), (number, replaced.clone()));
        if let Some((_, previous)) = previous {
            // Keeps a permit when that session is not waiting yet.
            previous.notify_one();
        }
        (number, replaced)
    }

    /// Frees the key, unless a newer session holds it.
    pub fn close(&self, key: &str, number: u64) {
        let mut open = self.open.lock().unwrap_or_else(|p| p.into_inner());
        if open.get(key).is_some_and(|(current, _)| *current == number) {
            open.remove(key);
        }
    }
}

/// An administrator helping a customer does not close the customer's own terminal.
fn session_key(payload: &TerminalTicketPayload) -> String {
    match payload.admin {
        Some(_) => format!("admin:{}", payload.instance_id),
        None => payload.instance_id.clone(),
    }
}

#[derive(Clone)]
pub struct Gateway {
    db: Database,
    secret: Option<String>,
    allowed_origin: String,
    admin_origin: String,
    sessions: Sessions,
}

impl Gateway {
    pub fn new(config: &crate::config::Config) -> Gateway {
        Gateway {
            db: Database::connect(config),
            secret: config.terminal_secret.clone().filter(|s| !s.is_empty()),
            allowed_origin: config.public_origin.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_ORIGIN.to_string()),
            admin_origin: config.admin_origin.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_ADMIN_ORIGIN.to_string()),
            sessions: Sessions::default(),
        }
    }
}

pub fn router(gateway: Gateway) -> Router {
    Router::new().fallback(handle).with_state(gateway)
}

fn forbidden() -> Response {
    (StatusCode::FORBIDDEN, [(header::CONNECTION, "close")], "").into_response()
}

async fn consume_ticket(db: &Database, payload: &TerminalTicketPayload) -> bool {
    match db
        .query(
            "update public.yts_terminal_tickets set used_at=now()
     where nonce=$1 and user_id=$2 and instance_id=$3 and lxd_name=$4
       and used_at is null and expires_at > now()
     returning nonce",
            params![&payload.nonce, &payload.user_id, &payload.instance_id, &payload.lxd_name],
        )
        .await
    {
        Ok(r) => r.row_count == 1,
        Err(_) => false,
    }
}

async fn event(db: &Database, payload: &TerminalTicketPayload, message: &str, metadata: Value) {
    let _ = db
        .query(
            "insert into public.yts_events (user_id, instance_id, level, message, metadata)
     values ($1,$2,'info',$3,$4)",
            params![&payload.user_id, &payload.instance_id, message, P::json(&metadata)],
        )
        .await;
}

async fn handle(State(gateway): State<Gateway>, uri: Uri, headers: HeaderMap, request: axum::extract::Request) -> Response {
    let is_upgrade = headers.get(header::UPGRADE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    if !is_upgrade {
        return StatusCode::NOT_FOUND.into_response();
    }
    let path = uri.path_and_query().map(|p| p.as_str()).unwrap_or("");
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    let known_origin = origin == Some(gateway.allowed_origin.as_str()) || origin == Some(gateway.admin_origin.as_str());
    if path != "/terminal-ws" || !known_origin {
        return forbidden();
    }
    let protocols: Vec<String> =
        headers.get(header::SEC_WEBSOCKET_PROTOCOL).and_then(|v| v.to_str().ok()).unwrap_or("").split(',').map(|v| v.trim().to_string()).collect();
    let Some(token) = protocols.iter().find(|v| v.starts_with("yts-terminal.")).cloned() else {
        return forbidden();
    };
    let ip = crate::login_log::client_ip(&headers);
    let Some(payload) = verify_terminal_ticket(gateway.secret.as_deref(), &token, chrono::Utc::now().timestamp()) else {
        crate::login_log::record("lxc-terminal", false, &ip, "", "ticket_invalid", "lxc-terminal:/terminal-ws");
        return forbidden();
    };
    if !origin_accepts(&gateway.allowed_origin, &gateway.admin_origin, origin, payload.admin.is_some()) {
        crate::login_log::record("lxc-terminal", false, &ip, &payload.user_id, "origin_mismatch", "lxc-terminal:/terminal-ws");
        return forbidden();
    }
    if !consume_ticket(&gateway.db, &payload).await {
        crate::login_log::record("lxc-terminal", false, &ip, &payload.user_id, "ticket_used", "lxc-terminal:/terminal-ws");
        return forbidden();
    }
    crate::login_log::record("lxc-terminal", true, &ip, &payload.user_id, "ticket", "lxc-terminal:/terminal-ws");
    let (mut parts, _body) = request.into_parts();
    let Ok(upgrade) = WebSocketUpgrade::from_request_parts(&mut parts, &()).await else {
        return forbidden();
    };
    // ws answers with the first protocol the client offered.
    let first = protocols.first().cloned().unwrap_or_default();
    upgrade.protocols([first]).max_message_size(MAX_PAYLOAD).max_frame_size(MAX_PAYLOAD).on_upgrade(move |socket| async move {
        let key = session_key(&payload);
        let (number, replaced) = gateway.sessions.open(&key);
        run_session(&gateway, socket, &payload, &replaced).await;
        gateway.sessions.close(&key, number);
    })
}

// Colours like a local terminal: the server's own bashrc is read (ls/grep colour aliases, distro
// prompt), then a coloured prompt and colour aliases are added where it has none.
fn bash_rc(history_file: &str) -> String {
    format!(
        r#"[ -f /etc/bash.bashrc ] && . /etc/bash.bashrc
[ -f /etc/bashrc ] && . /etc/bashrc
[ -f "$HOME/.bashrc" ] && . "$HOME/.bashrc"
case "$PS1" in *'\e['*|*'\033['*|*'\[\e'*) ;; *) PS1='\[\e[1;32m\]\u@\h\[\e[0m\]:\[\e[1;34m\]\w\[\e[0m\]\$ ' ;; esac
ls --color=auto -d / >/dev/null 2>&1 && alias ls='ls --color=auto'
echo x | grep --color=auto x >/dev/null 2>&1 && alias grep='grep --color=auto'
ip -color=auto -V >/dev/null 2>&1 && alias ip='ip -color=auto'
export HISTFILE={history_file}"#
    )
}

pub fn root_shell_command() -> String {
    format!(
        r#"rc=/tmp/.kmh-terminal-rc
cat > "$rc" <<'KMHRC'
{}
KMHRC
if command -v bash >/dev/null 2>&1; then exec bash --rcfile "$rc" -i; fi
esc=$(printf '\033')
cat > /tmp/.kmh-terminal-shrc <<KMHSH
PS1='$esc[1;32m\u@\h$esc[0m:$esc[1;34m\w$esc[0m# '
ls --color=auto -d / >/dev/null 2>&1 && alias ls='ls --color=auto'
KMHSH
ENV=/tmp/.kmh-terminal-shrc exec sh -i"#,
        bash_rc("/root/.bash_history")
    )
}

// Runs as root with the user name in $1, then replaces itself with that user's shell. The rc files
// live in a root-owned directory so no other account can plant them.
pub fn user_shell_command() -> String {
    format!(
        r#"u=$1
home=$(grep "^$u:" /etc/passwd | head -n 1 | cut -d: -f6)
if [ -z "$home" ]; then echo "The user $u does not exist on this server."; sleep 3; exit 1; fi
dir=/run/kmh-terminal
mask=$(umask)
umask 022
mkdir -p "$dir" && chmod 755 "$dir" || exit 1
cat > "$dir/bashrc" <<'KMHRC'
{}
KMHRC
esc=$(printf '\033')
cat > "$dir/shrc" <<KMHSH
PS1='$esc[1;32m\u@\h$esc[0m:$esc[1;34m\w$esc[0m\\\$ '
ls --color=auto -d / >/dev/null 2>&1 && alias ls='ls --color=auto'
HISTFILE="\$HOME/.ash_history"
KMHSH
chmod 644 "$dir/bashrc" "$dir/shrc"
umask "$mask"
chown "$u" "$(tty)" 2>/dev/null
cd "$home" 2>/dev/null || cd /
export HOME="$home" USER="$u" LOGNAME="$u"
if bash=$(command -v bash); then SHELL=$bash exec su -s "$bash" -- "$u" --rcfile "$dir/bashrc" -i; fi
SHELL=/bin/sh ENV="$dir/shrc" exec su -s /bin/sh -- "$u" -i"#,
        bash_rc(r#""$HOME/.bash_history""#)
    )
}

/// The `lxc exec` arguments for a session. The user name only ever travels as `$1`, never inside
/// the script, and was checked against `^[a-z_][a-z0-9_-]{0,31}$` by the ticket check.
pub fn exec_args(lxd_name: &str, user: &str, session: &str) -> Vec<String> {
    let mark = format!("{SESSION_MARK}={session}");
    let mut args: Vec<String> = [
        "exec",
        lxd_name,
        "--project",
        LXD_PROJECT,
        "--mode=interactive",
        "--env",
        "TERM=xterm-256color",
        "--env",
        "COLORTERM=truecolor",
        "--env",
        &mark,
        "--",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if user == "root" {
        args.extend(["sh".to_string(), "-lc".to_string(), root_shell_command()]);
    } else {
        args.extend(["sh".to_string(), "-lc".to_string(), user_shell_command(), "sh".to_string(), user.to_string()]);
    }
    args
}

/// `Math.max(20, Math.min(300, Number(cols) || 80))` and the same for rows (5..100, default 24).
pub fn clamp_size(value: Option<&Value>, default: f64, min: f64, max: f64) -> u16 {
    let n = value.map(crate::util::to_number).unwrap_or(f64::NAN);
    let n = if n.is_nan() || n == 0.0 { default } else { n };
    n.clamp(min, max) as u16
}

/// Decodes a byte stream as UTF-8, holding back an incomplete trailing sequence (StringDecoder).
#[derive(Default)]
pub struct Utf8Stream {
    pending: Vec<u8>,
}

impl Utf8Stream {
    pub fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(s) => {
                    out.push_str(s);
                    self.pending.clear();
                    return out;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    out.push_str(std::str::from_utf8(&self.pending[..valid]).unwrap_or(""));
                    match e.error_len() {
                        None => {
                            self.pending.drain(..valid);
                            return out;
                        }
                        Some(len) => {
                            out.push('\u{FFFD}');
                            self.pending.drain(..valid + len);
                        }
                    }
                }
            }
        }
    }
}

/// `pkill` arguments for the `lxc exec` client of one session, or of every session (empty `session`).
/// The brackets keep the pattern from matching the shell that carries this command line.
pub fn kill_args(session: &str) -> Vec<String> {
    let (first, rest) = SESSION_MARK.split_at(1);
    ["-KILL".to_string(), "-f".to_string(), "--".to_string(), format!("[{first}]{rest}={session}")].to_vec()
}

/// `lxc exec` outlives its terminal (it forwards the hangup to the shell and keeps waiting). Killing
/// the client makes LXD end the shell. Finding nothing to kill is the normal case (exit code 1).
async fn kill_exec_client(host: &crate::hosts::Host, session: &str) {
    if let Err(e) = host.exec("pkill", &kill_args(session), 20_000).await
        && e.code != Some(1)
    {
        tracing::warn!("Could not stop the terminal client on {}: {}", host.id, e.message);
    }
}

/// Sends within SEND_TIMEOUT; false when the connection is dead.
async fn send(sink: &mut futures_util::stream::SplitSink<WebSocket, Message>, message: Message) -> bool {
    matches!(tokio::time::timeout(SEND_TIMEOUT, sink.send(message)).await, Ok(Ok(())))
}

enum Event {
    Output(String),
    Exited,
}

async fn run_session(gateway: &Gateway, socket: WebSocket, payload: &TerminalTicketPayload, replaced: &Notify) {
    let user = payload.user.clone().unwrap_or_else(|| "root".to_string());
    let pty_system = native_pty_system();
    let Ok(pair) = pty_system.openpty(PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 }) else {
        return;
    };
    // The server's host: `lxc exec` here, or `ssh -tt <host> lxc exec ...` for a remote host.
    let Ok(host) = crate::hosts::for_instance_id(&gateway.db, &payload.instance_id).await else {
        return;
    };
    let session = hex::encode(rand::random::<[u8; 12]>());
    let Ok((program, args)) = host.interactive_lxc(&exec_args(&payload.lxd_name, &user, &session)) else {
        return;
    };
    let mut command = CommandBuilder::new(program);
    command.args(args);
    command.cwd("/");
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    let Ok(mut child) = pair.slave.spawn_command(command) else {
        return;
    };
    drop(pair.slave);
    let master = pair.master;
    let mut killer = child.clone_killer();
    let (events_tx, mut events_rx) = mpsc::unbounded_channel::<Event>();
    if let Ok(mut reader) = master.try_clone_reader() {
        let tx = events_tx.clone();
        std::thread::spawn(move || {
            let mut decoder = Utf8Stream::default();
            let mut buffer = [0u8; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let text = decoder.push(&buffer[..n]);
                        if !text.is_empty() && tx.send(Event::Output(text)).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }
    {
        let tx = events_tx.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            let _ = tx.send(Event::Exited);
        });
    }
    let (input_tx, input_rx) = std::sync::mpsc::channel::<String>();
    if let Ok(mut writer) = master.take_writer() {
        std::thread::spawn(move || {
            while let Ok(data) = input_rx.recv() {
                if writer.write_all(data.as_bytes()).is_err() {
                    break;
                }
                let _ = writer.flush();
            }
        });
    }

    let mut opened = if user == "root" { json!({}) } else { json!({ "linuxUser": user }) };
    if let Some(admin) = &payload.admin {
        opened["adminId"] = json!(admin);
    }
    let message = if payload.admin.is_some() { "Web terminal opened by a KmerHosting administrator" } else { "Web terminal opened" };
    event(&gateway.db, payload, message, opened).await;

    let (mut sink, mut stream) = socket.split();
    let hard_deadline = tokio::time::Instant::now() + SESSION_TIMEOUT;
    let mut idle_deadline = tokio::time::Instant::now() + IDLE_TIMEOUT;
    let mut window_started = Instant::now();
    let mut input_bytes = 0usize;
    let mut client_gone = false;
    let mut ping = tokio::time::interval(PING_INTERVAL);
    let mut last_seen = tokio::time::Instant::now();
    let reason: &str = loop {
        tokio::select! {
            _ = tokio::time::sleep_until(hard_deadline) => break "session-timeout",
            _ = tokio::time::sleep_until(idle_deadline) => break "idle-timeout",
            _ = replaced.notified() => break "replaced",
            _ = ping.tick() => {
                if last_seen.elapsed() >= PEER_TIMEOUT || !send(&mut sink, Message::Ping(Default::default())).await {
                    client_gone = true;
                    break "connection-lost";
                }
            },
            ev = events_rx.recv() => match ev {
                Some(Event::Output(data)) => {
                    let text = json!({ "type": "output", "data": data }).to_string();
                    if !send(&mut sink, Message::Text(text.into())).await {
                        client_gone = true;
                        break "connection-lost";
                    }
                }
                Some(Event::Exited) | None => break "shell-exited",
            },
            msg = stream.next() => {
                last_seen = tokio::time::Instant::now();
                let raw: Vec<u8> = match msg {
                    None => { client_gone = true; break "client-closed" }
                    Some(Err(_)) => { client_gone = true; break "socket-error" }
                    Some(Ok(Message::Close(_))) => { client_gone = true; break "client-closed" }
                    Some(Ok(Message::Text(t))) => t.as_bytes().to_vec(),
                    Some(Ok(Message::Binary(b))) => b.to_vec(),
                    Some(Ok(_)) => continue,
                };
                idle_deadline = tokio::time::Instant::now() + IDLE_TIMEOUT;
                if window_started.elapsed() >= Duration::from_secs(1) {
                    window_started = Instant::now();
                    input_bytes = 0;
                }
                input_bytes += raw.len();
                if input_bytes > INPUT_BYTES_PER_SECOND {
                    break "rate-limit";
                }
                let Ok(message) = serde_json::from_slice::<Value>(&raw) else { continue };
                match message.get("type").and_then(Value::as_str) {
                    Some("input") => {
                        if let Some(data) = message.get("data").and_then(Value::as_str)
                            && data.encode_utf16().count() <= 16384
                        {
                            let _ = input_tx.send(data.to_string());
                        }
                    }
                    Some("resize") => {
                        let cols = clamp_size(message.get("cols"), 80.0, 20.0, 300.0);
                        let rows = clamp_size(message.get("rows"), 24.0, 5.0, 100.0);
                        let _ = master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
                    }
                    _ => {}
                }
            }
        }
    };
    let _ = killer.kill();
    if !client_gone {
        send(&mut sink, Message::Close(Some(CloseFrame { code: 1000, reason: reason.into() }))).await;
    }
    kill_exec_client(&host, &session).await;
    event(&gateway.db, payload, "Web terminal closed", json!({ "reason": reason })).await;
}

/// Deletes used and expired tickets every hour.
pub fn start_ticket_cleanup(gateway: &Gateway) {
    let db = gateway.db.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60 * 60));
        interval.tick().await;
        loop {
            interval.tick().await;
            let _ = db.query("delete from public.yts_terminal_tickets where expires_at < now() - interval '1 hour'", params![]).await;
        }
    });
}

/// Sessions end with the gateway: clients left on the hosts by a previous run are killed.
async fn kill_leftover_clients(db: &Database) {
    match crate::hosts::all(db).await {
        Ok(hosts) => {
            for host in hosts.iter().filter(|h| h.enabled) {
                kill_exec_client(host, "").await;
            }
        }
        Err(e) => tracing::warn!("Could not list the hosts to clean old terminals: {}", e.message),
    }
}

pub async fn serve(config: crate::config::Config) -> std::io::Result<()> {
    if config.test_mode {
        // A terminal is a root shell in a customer's server: a test copy never opens one.
        return Err(std::io::Error::other("YTS_TEST_MODE=true: the terminal gateway does not run on a test copy"));
    }
    let gateway = Gateway::new(&config);
    start_ticket_cleanup(&gateway);
    // Before listening: afterwards it would also kill new sessions.
    kill_leftover_clients(&gateway.db).await;
    let address = format!("127.0.0.1:{}", config.terminal_port);
    let listener = tokio::net::TcpListener::bind(&address).await?;
    tracing::info!("Terminal gateway listening on {address}");
    axum::serve(listener, router(gateway)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_origin_takes_only_admin_tickets() {
        let (portal, admin) = ("https://lxc.example.com", "https://admin.example.com");
        assert!(origin_accepts(portal, admin, Some(portal), false));
        assert!(origin_accepts(portal, admin, Some(portal), true));
        assert!(origin_accepts(portal, admin, Some(admin), true));
        assert!(!origin_accepts(portal, admin, Some(admin), false));
        assert!(!origin_accepts(portal, admin, Some("https://evil.example"), true));
        assert!(!origin_accepts(portal, admin, None, true));
    }

    #[test]
    fn exec_arguments_keep_the_user_out_of_the_script() {
        let args = exec_args("abc123", "deploy", "s1");
        assert_eq!(
            &args[..9],
            &["exec", "abc123", "--project", LXD_PROJECT, "--mode=interactive", "--env", "TERM=xterm-256color", "--env", "COLORTERM=truecolor"]
        );
        assert_eq!(args[9..12], ["--env", "KMH_TERMINAL_SESSION=s1", "--"]);
        assert_eq!(args[12..14], ["sh", "-lc"]);
        assert!(!args[14].contains("deploy"));
        assert_eq!(args[15..], ["sh", "deploy"]);
        let root = exec_args("abc123", "root", "s1");
        assert_eq!(root.len(), 15);
        assert!(root[14].starts_with("rc=/tmp/.kmh-terminal-rc\ncat > \"$rc\" <<'KMHRC'\n[ -f /etc/bash.bashrc ]"));
        assert!(root[14].contains("export HISTFILE=/root/.bash_history\nKMHRC"));
        assert!(user_shell_command().contains("export HISTFILE=\"$HOME/.bash_history\"\nKMHRC"));
        assert!(user_shell_command().contains("PS1='$esc[1;32m\\u@\\h$esc[0m:$esc[1;34m\\w$esc[0m\\\\\\$ '"));
    }

    #[test]
    fn a_new_session_replaces_the_previous_one() {
        use futures_util::FutureExt;
        let sessions = Sessions::default();
        let (first, first_replaced) = sessions.open("a");
        let (_, other_replaced) = sessions.open("b");
        assert!(first_replaced.notified().now_or_never().is_none());
        let (second, second_replaced) = sessions.open("a");
        assert!(first_replaced.notified().now_or_never().is_some());
        assert!(other_replaced.notified().now_or_never().is_none());
        // The old session ends after the new one started: the new one keeps the key.
        sessions.close("a", first);
        let (third, _) = sessions.open("a");
        assert!(second_replaced.notified().now_or_never().is_some());
        sessions.close("a", second);
        sessions.close("a", third);
        assert!(!sessions.open.lock().unwrap().contains_key("a"));
    }

    #[test]
    fn the_kill_pattern_finds_the_client_and_not_itself() {
        let args = kill_args("abc");
        let pattern = regex::Regex::new(args.last().unwrap()).unwrap();
        assert!(pattern.is_match(&exec_args("x", "root", "abc").join(" ")));
        assert!(!pattern.is_match(&exec_args("x", "root", "def").join(" ")));
        assert!(!pattern.is_match(&format!("pkill {}", args.join(" "))));
        let every = kill_args("");
        assert!(regex::Regex::new(every.last().unwrap()).unwrap().is_match(&exec_args("x", "root", "def").join(" ")));
    }

    #[test]
    fn resize_is_clamped_like_the_gateway() {
        assert_eq!(clamp_size(Some(&json!(500)), 80.0, 20.0, 300.0), 300);
        assert_eq!(clamp_size(Some(&json!(1)), 80.0, 20.0, 300.0), 20);
        assert_eq!(clamp_size(Some(&json!("abc")), 80.0, 20.0, 300.0), 80);
        assert_eq!(clamp_size(None, 24.0, 5.0, 100.0), 24);
        assert_eq!(clamp_size(Some(&json!("40")), 24.0, 5.0, 100.0), 40);
    }

    #[test]
    fn utf8_stream_holds_split_characters() {
        let mut d = Utf8Stream::default();
        let bytes = "é€".as_bytes();
        assert_eq!(d.push(&bytes[..1]), "");
        assert_eq!(d.push(&bytes[1..3]), "é");
        assert_eq!(d.push(&bytes[3..]), "€");
        assert_eq!(d.push(&[0xff, b'a']), "\u{FFFD}a");
    }
}

#[cfg(test)]
mod golden {
    // Byte-for-byte copies of the Node gateway's scripts (dumped with node from
    // server/terminal-gateway.mjs into tests/golden/).
    #[test]
    fn scripts_match_the_node_gateway() {
        assert_eq!(super::root_shell_command(), include_str!("../tests/golden/terminal-root.sh"));
        assert_eq!(super::user_shell_command(), include_str!("../tests/golden/terminal-user.sh"));
    }
}
