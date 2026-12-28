//! The build and run pipeline of one deployment:
//!
//! 1. a throwaway build container `khb-<id>` (tools image, 2 vCPU, 2 GiB) receives the source:
//!    the archive (streamed on stdin, listed for 7z/rar, extracted with a per-file size cap) or a
//!    depth-1 clone; the tree is checked again and scanned by clamd on the host (fd passing on
//!    the container's rootfs, so nothing is copied out);
//! 2. detection, runtime packages, install and build as the unprivileged `app` user (15 min);
//! 3. the build container is copied to the run container `khi-<slug>-<id>` (512 MiB, 1 vCPU
//!    share), the build container is deleted, the app starts under OpenRC's supervise-daemon;
//! 4. once the port answers and the size fits the quota, nginx switches the project's domain, if it
//!    is verified (domains.rs), to the new container and the previous one is deleted (zero downtime).
//!
//! Every failure ends with a code, a message and a fix hint on the deployment, and every
//! container made on the way is deleted.

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::error::{Error, Result};
use crate::hosts::{self, HostRef};
use crate::params;
use crate::state::AppState;
use crate::util::{opt_str, shell_quote, str_of};

use super::detect::{Plan, Serve, Tree};
use super::{InstantError, LXD_PROJECT, TOOLS_IMAGE, archive, codes, crypto, domains, git, limits};

/// Folder of the portal where uploaded archives wait for their build (deleted after it).
pub fn upload_dir() -> String {
    crate::config::env("INSTANT_UPLOAD_DIR").unwrap_or_else(|| "/var/lib/lxc-hosting/instant-uploads".into())
}

fn short(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>().to_lowercase()
}

pub fn build_container(deployment_id: &str) -> String {
    format!("khb-{}", short(deployment_id))
}

pub fn run_container(slug: &str, deployment_id: &str) -> String {
    format!("khi-{slug}-{}", &short(deployment_id)[..6])
}

// ---- lxc helpers (argument vectors only) ----

fn with_project(mut args: Vec<String>) -> Vec<String> {
    args.push("--project".into());
    args.push(LXD_PROJECT.into());
    args
}

pub async fn lxc(host: &HostRef, args: Vec<String>, timeout_ms: u64) -> Result<String> {
    Ok(host.lxc(&with_project(args), timeout_ms).await?.stdout)
}

/// `lxc exec <c> -- sh -c <script> sh <values...>`: values are positional parameters.
pub async fn sh(host: &HostRef, container: &str, script: &str, values: &[&str], timeout_ms: u64) -> Result<String> {
    let mut args = crate::args!["exec", container, "--project", LXD_PROJECT, "--", "sh", "-c", script, "sh"];
    args.extend(values.iter().map(|v| v.to_string()));
    Ok(host.lxc(&args, timeout_ms).await?.stdout)
}

/// Like `sh`, feeding `input` on stdin (secrets and generated files never go on a command line).
pub async fn sh_input(host: &HostRef, container: &str, script: &str, values: &[&str], input: &[u8], timeout_ms: u64) -> Result<String> {
    let mut args = crate::args!["exec", container, "--project", LXD_PROJECT, "--", "sh", "-c", script, "sh"];
    args.extend(values.iter().map(|v| v.to_string()));
    Ok(host.lxc_input(&args, input, timeout_ms).await?.stdout)
}

pub async fn write_file(host: &HostRef, container: &str, path: &str, content: &[u8], mode: &str, owner: &str) -> Result<()> {
    sh_input(host, container, r#"umask 077; cat > "$1" && chmod "$2" "$1" && chown "$3" "$1""#, &[path, mode, owner], content, 60_000).await?;
    Ok(())
}

/// Streams a file of the portal's disk into a container (never loaded in memory).
pub async fn push_file(host: &HostRef, container: &str, local: &str, dest: &str, timeout_ms: u64) -> Result<()> {
    if crate::config::test_mode() {
        return Err(Error::msg("test mode"));
    }
    let args = crate::args!["exec", container, "--project", LXD_PROJECT, "--", "sh", "-c", r#"cat > "$1""#, "sh", dest];
    let line = hosts::remote_command_line("lxc", &args);
    let (program, argv) = match &host.ssh_target {
        None => ("bash".to_string(), vec!["-lc".to_string(), line]),
        Some(target) => ("ssh".to_string(), hosts::ssh_args(target, &hosts::remote_bash_line(&line), false)?),
    };
    let file = std::fs::File::open(local).map_err(|e| Error::msg(format!("open upload: {e}")))?;
    let mut child = tokio::process::Command::new(program)
        .args(&argv)
        .stdin(std::process::Stdio::from(file))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Error::msg(format!("spawn: {e}")))?;
    let status =
        tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait()).await.map_err(|_| Error::msg("upload to the build container timed out"))?;
    match status {
        Ok(s) if s.success() => Ok(()),
        _ => Err(Error::msg("upload to the build container failed")),
    }
}

pub async fn delete_container(host: &HostRef, name: &str) {
    if let Err(e) = lxc(host, crate::args!["delete", "--force", name], 120_000).await
        && !e.detail().contains("not found")
        && !e.detail().contains("Not Found")
    {
        tracing::warn!("instant: delete {name} on {}: {}", host.id, e.detail());
    }
}

pub async fn container_ipv4(host: &HostRef, name: &str) -> Option<String> {
    for _ in 0..30 {
        if let Ok(out) = lxc(host, crate::args!["list", format!("^{name}$"), "--format", "json"], 30_000).await
            && let Ok(list) = serde_json::from_str::<Value>(&out)
            && let Some(ip) = list.get(0).and_then(|c| crate::lxd::eth0_ipv4_addresses(Some(c)).into_iter().next())
        {
            return Some(ip);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    None
}

/// Root filesystem of a container on its host (dir storage pool).
pub async fn rootfs(host: &HostRef, name: &str) -> Result<String> {
    let source = host.lxc(&crate::args!["storage", "get", "default", "source"], 30_000).await?.stdout.trim().to_string();
    let source = if source.is_empty() { "/var/snap/lxd/common/lxd/storage-pools/default".to_string() } else { source };
    Ok(format!("{source}/containers/{LXD_PROJECT}_{name}/rootfs"))
}

/// Disk used by a container (bytes of its rootfs).
pub async fn disk_bytes(host: &HostRef, name: &str) -> Result<u64> {
    let path = rootfs(host, name).await?;
    let out = host.exec("du", &crate::args!["-sb", "--", path], 300_000).await?;
    Ok(out.stdout.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0))
}

/// The tools image (base + archive and Git tools), made once per host.
pub async fn ensure_tools_image(host: &HostRef) -> Result<()> {
    if lxc(host, crate::args!["image", "info", TOOLS_IMAGE], 30_000).await.is_ok() {
        return Ok(());
    }
    let name = format!("khb-tools-{}", short(&uuid::Uuid::new_v4().to_string()));
    lxc(host, crate::args!["launch", super::BASE_IMAGE, &name, "-q"], 180_000).await?;
    let result = async {
        wait_network(host, &name).await;
        sh(host, &name, "apk add --no-cache libarchive-tools 7zip git ca-certificates findutils coreutils tar gzip xz bash curl", &[], 600_000).await?;
        lxc(host, crate::args!["stop", &name], 120_000).await?;
        lxc(host, crate::args!["publish", &name, "--alias", TOOLS_IMAGE], 600_000).await?;
        Ok::<(), Error>(())
    }
    .await;
    delete_container(host, &name).await;
    result
}

async fn wait_network(host: &HostRef, name: &str) {
    for _ in 0..30 {
        if sh(host, name, "ip -4 route | grep -q default && nslookup dl-cdn.alpinelinux.org >/dev/null 2>&1", &[], 15_000).await.is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

// ---- deployment log ----

pub struct Log {
    pub text: String,
    secret: Option<String>,
}

impl Log {
    pub fn new(secret: Option<String>) -> Log {
        Log { text: String::new(), secret }
    }
    pub fn line(&mut self, s: &str) {
        let clean = git::redact(s, self.secret.as_deref());
        self.text.push_str(&clean);
        if !clean.ends_with('\n') {
            self.text.push('\n');
        }
        if self.text.len() > limits::LOG_MAX_BYTES {
            let cut = self.text.len() - limits::LOG_MAX_BYTES * 3 / 4;
            let cut = (cut..self.text.len()).find(|i| self.text.is_char_boundary(*i)).unwrap_or(0);
            self.text = format!("[... earlier lines cut ...]\n{}", &self.text[cut..]);
        }
    }
    pub fn tail(&self, lines: usize) -> String {
        let all: Vec<&str> = self.text.lines().collect();
        all[all.len().saturating_sub(lines)..].join("\n")
    }
}

async fn flush(state: &AppState, deployment_id: &str, log: &Log) {
    let _ = state.db.query("update public.instant_deployments set log_text=$2 where id=$1", params![deployment_id, &log.text]).await;
}

/// Runs a customer step inside the build container as `app`; the output goes to the log. Returns
/// the exit code (the step itself never fails the lxc call: its code is printed last).
async fn step(host: &HostRef, container: &str, log: &mut Log, title: &str, command: &str, as_root: bool, timeout_ms: u64) -> Result<i32> {
    log.line(&format!("\n$ {title}"));
    let runner = r#"cd /app 2>/dev/null || cd /
if [ "$2" = root ]; then sh -c "set -a; [ -f /app/.kh/env ] && . /app/.kh/env; set +a; $1" > /tmp/kh-step.log 2>&1; rc=$?
else su -s /bin/sh app -c "set -a; . /app/.kh/env; set +a; cd /app; $1" > /tmp/kh-step.log 2>&1; rc=$?; fi
tail -c 60000 /tmp/kh-step.log; echo; echo "__KH_RC=$rc""#;
    let who = if as_root { "root" } else { "app" };
    let out = match sh(host, container, runner, &[command, who], timeout_ms).await {
        Ok(out) => out,
        Err(e) if e.message.contains("Command failed") && e.stderr.is_empty() => {
            log.line("Step timed out.");
            return Ok(124);
        }
        Err(e) => return Err(e),
    };
    let rc = out.lines().rev().find_map(|l| l.strip_prefix("__KH_RC=")).and_then(|v| v.trim().parse().ok()).unwrap_or(1);
    for line in out.lines().filter(|l| !l.starts_with("__KH_RC=")) {
        log.line(line);
    }
    Ok(rc)
}

// ---- environment ----

pub fn valid_env_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `KEY='value'` lines for `set -a; . file` (values single-quoted, so never expanded).
pub fn render_env(vars: &[(String, String)]) -> String {
    vars.iter().filter(|(k, _)| valid_env_key(k)).map(|(k, v)| format!("{k}={}\n", shell_quote(v))).collect()
}

/// The project's own variables (decrypted) followed by those of its ready databases.
pub async fn project_env(state: &AppState, project: &Value) -> Result<Vec<(String, String)>> {
    let mut vars: Vec<(String, String)> = Vec::new();
    if let Some(obj) = project.get("env").and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(plain) = v.as_str().and_then(crypto::decrypt) {
                vars.push((k.clone(), plain));
            }
        }
    }
    let dbs = state
        .db
        .query("select secret_enc as \"secretEnc\" from public.instant_databases where project_id=$1 and status='ready'", params![str_of(project, "id")])
        .await?;
    for db in &dbs.rows {
        if let Some(plain) = db.get("secretEnc").and_then(Value::as_str).and_then(crypto::decrypt)
            && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&plain)
        {
            for (k, v) in map {
                if !vars.iter().any(|(existing, _)| existing == &k) {
                    vars.push((k, v.as_str().unwrap_or_default().to_string()));
                }
            }
        }
    }
    Ok(vars)
}

// ---- the pipeline ----

pub struct Outcome {
    pub error: Option<InstantError>,
}

fn build_failed(log: &Log, what: &str) -> InstantError {
    InstantError::new(
        422,
        "BUILD_FAILED",
        format!("The {what} step failed:\n{}", log.tail(25)),
        "Read the build log, fix the error in your project (or the build command in Settings), then redeploy.",
    )
}

/// Runs a claimed deployment to the end. Never panics; the deployment row always ends live or failed.
pub async fn run_deployment(state: &AppState, deployment_id: &str) {
    let started = Instant::now();
    let loaded = load(state, deployment_id).await;
    let (deployment, project) = match loaded {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("instant: load deployment {deployment_id}: {e}");
            let _ = finish(state, deployment_id, None, Some(&super::internal(&e)), &Log::new(None)).await;
            return;
        }
    };
    let token = project.get("gitTokenEnc").and_then(Value::as_str).and_then(crypto::decrypt);
    let mut log = Log::new(token.clone());
    let host = match hosts::get(&state.db, str_of(&project, "hostId")).await {
        Ok(h) => h,
        Err(e) => {
            let _ = finish(state, deployment_id, Some(&project), Some(&super::internal(&e)), &log).await;
            return;
        }
    };
    let build = build_container(deployment_id);
    let result = pipeline(state, &host, &deployment, &project, token.as_deref(), &build, &mut log, started).await;
    delete_container(&host, &build).await;
    if let Some(local) = opt_str(&deployment, "sourceObject").filter(|s| s.starts_with('/')) {
        let _ = tokio::fs::remove_file(&local).await;
    }
    let error = match result {
        Ok(()) => None,
        Err(Failure::Customer(e)) => Some(e),
        Err(Failure::Internal(e)) => {
            log.line(&format!("Internal error: {}", e.detail().lines().next().unwrap_or("")));
            Some(super::internal(&e))
        }
    };
    if let Err(e) = finish(state, deployment_id, Some(&project), error.as_ref(), &log).await {
        tracing::error!("instant: finish {deployment_id}: {e}");
    }
}

pub enum Failure {
    Customer(InstantError),
    Internal(Error),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Failure::Internal(e)
    }
}
impl From<InstantError> for Failure {
    fn from(e: InstantError) -> Self {
        Failure::Customer(e)
    }
}
impl From<crate::db::DbError> for Failure {
    fn from(e: crate::db::DbError) -> Self {
        Failure::Internal(e.into())
    }
}

const PROJECT_COLUMNS: &str = r#"id,user_id as "userId",name,slug,host_id as "hostId",domain,source_type as "sourceType",git_url as "gitUrl",
  git_branch as "gitBranch",git_token_enc as "gitTokenEnc",root_dir as "rootDir",framework,runtime,build_cmd as "buildCmd",start_cmd as "startCmd",
  output_dir as "outputDir",port,env,status,container,private_ipv4 as "privateIpv4",disk_bytes::text as "diskBytes",runtime_state as "runtimeState",
  suspended_by_admin as "suspendedByAdmin""#;

pub fn project_columns() -> &'static str {
    PROJECT_COLUMNS
}

async fn load(state: &AppState, deployment_id: &str) -> Result<(Value, Value)> {
    let d = state
        .db
        .query(
            r#"select id,project_id as "projectId",trigger,source_object as "sourceObject" from public.instant_deployments where id=$1"#,
            params![deployment_id],
        )
        .await?
        .into_first()
        .ok_or_else(|| Error::msg("deployment not found"))?;
    let p = state
        .db
        .query(&format!("select {PROJECT_COLUMNS} from public.instant_projects where id=$1"), params![str_of(&d, "projectId")])
        .await?
        .into_first()
        .ok_or_else(|| Error::msg("project not found"))?;
    Ok((d, p))
}

#[allow(clippy::too_many_arguments)]
async fn pipeline(
    state: &AppState,
    host: &HostRef,
    deployment: &Value,
    project: &Value,
    token: Option<&str>,
    build: &str,
    log: &mut Log,
    started: Instant,
) -> std::result::Result<(), Failure> {
    let deployment_id = str_of(deployment, "id");
    let remaining = |started: Instant| limits::BUILD_TIMEOUT_MS.saturating_sub(started.elapsed().as_millis() as u64).max(10_000);
    log.line(&format!("Building on {}", host.name));
    ensure_tools_image(host).await?;
    lxc(
        host,
        crate::args![
            "launch",
            TOOLS_IMAGE,
            build,
            "-q",
            "-c",
            format!("limits.memory={}", limits::BUILD_MEMORY),
            "-c",
            format!("limits.cpu={}", limits::BUILD_CPU),
            "-c",
            "limits.processes=2048"
        ],
        180_000,
    )
    .await?;
    wait_network(host, build).await;

    // 1. Source.
    if str_of(project, "sourceType") == "git" {
        let url = git::validate_url(str_of(project, "gitUrl"))?;
        let branch = opt_str(project, "gitBranch").filter(|b| git::valid_branch(b)).unwrap_or_default();
        log.line(&format!("Cloning {url}{}", if branch.is_empty() { String::new() } else { format!(" (branch {branch})") }));
        if let Some(t) = token {
            sh_input(host, build, "mkdir -p /run/kh && chmod 700 /run/kh && umask 077 && cat > /run/kh/token", &[], t.as_bytes(), 30_000).await?;
        }
        if let Err(e) = sh(host, build, git::CLONE_SCRIPT, &[&url, &branch, "/src"], limits::GIT_TIMEOUT_MS).await {
            let detail = git::redact(e.detail(), token);
            log.line(&detail);
            let private = detail.contains("Authentication failed") || detail.contains("could not read Username") || detail.contains("not found");
            return Err(InstantError::new(
                422,
                "GIT_CLONE_FAILED",
                format!("The repository could not be cloned: {}", detail.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("unknown error")),
                if private {
                    "Check the URL and the branch. For a private repository, add a personal access token with read access in Settings."
                } else {
                    "Check the URL and the branch name, then redeploy."
                },
            )
            .into());
        }
    } else {
        let local = opt_str(deployment, "sourceObject").ok_or_else(|| Error::msg("no uploaded archive"))?;
        let kind = local.rsplit_once('.').and_then(|(stem, ext)| {
            let ext = if stem.ends_with(".tar") { format!("tar.{ext}") } else { ext.to_string() };
            archive::Kind::from_extension(&ext)
        });
        let kind = kind.ok_or_else(codes::unsupported_archive)?;
        log.line(&format!("Receiving the archive ({})", kind.extension()));
        push_file(host, build, &local, "/tmp/src.archive", 600_000).await?;
        if kind.listed_in_sandbox() {
            let listing = sh(host, build, "7z l -slt -- /tmp/src.archive", &[], 120_000)
                .await
                .map_err(|e| codes::corrupt_archive(e.detail().lines().last().unwrap_or("unreadable")))?;
            let size = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(1);
            archive::check_entries(&archive::parse_7z_listing(&listing)?, size)?;
        }
        let extract = r#"set -e; mkdir -p /src; cd /src; ulimit -f 2097152
if [ "$1" = 7z ] || [ "$1" = rar ]; then timeout 300 7z x -y -bd -o/src -- /tmp/src.archive >/dev/null || timeout 300 bsdtar -xf /tmp/src.archive --no-same-owner --no-same-permissions --no-fflags --no-xattrs --no-acls
else timeout 300 bsdtar -xf /tmp/src.archive --no-same-owner --no-same-permissions --no-fflags --no-xattrs --no-acls; fi
rm -f /tmp/src.archive"#;
        sh(host, build, extract, &[kind.extension()], 360_000)
            .await
            .map_err(|e| codes::corrupt_archive(e.detail().lines().last().unwrap_or("extraction failed")))?;
    }
    // 2. The real tree, checked again; a single top folder is the project folder.
    let report = sh(host, build, archive::TREE_REPORT_SCRIPT, &["/src"], 300_000).await?;
    let summary = archive::check_tree_report(&report)?;
    log.line(&format!("{} files, {}", summary.files, super::quota::human(summary.total_bytes)));
    // The files alone are over the space left: no need to build.
    let old_size = crate::util::num_of(project, "diskBytes") as u64;
    super::quota::usage(&state.db, str_of(project, "userId")).await?.check_replacement(old_size, summary.total_bytes)?;
    sh(
        host,
        build,
        r#"cd /src; set -- $(ls -A); if [ $# -eq 1 ] && [ -d "$1" ] && [ ! -L "$1" ]; then mv "/src/$1" /src.inner && rmdir /src 2>/dev/null; rm -rf /src; mv /src.inner /src; fi"#,
        &[],
        60_000,
    )
    .await?;
    // 3. Malware scan by clamd on the host, straight from the container's rootfs.
    log.line("Scanning for malware");
    scan(host, build).await?;
    flush(state, deployment_id, log).await;

    // 4. Root directory and detection.
    let root_dir = str_of(project, "rootDir").trim_matches('/').to_string();
    let root_parts = archive::components(&root_dir)
        .map_err(|_| InstantError::new(400, "INVALID_ROOT_DIR", "The root directory is not valid.", "Use a folder path inside the project, like apps/web."))?;
    let project_dir = if root_parts.is_empty() { "/src".to_string() } else { format!("/src/{}", root_parts.join("/")) };
    if sh(host, build, r#"[ -d "$1" ] && [ ! -L "$1" ]"#, &[&project_dir], 30_000).await.is_err() {
        return Err(InstantError::new(
            422,
            "INVALID_ROOT_DIR",
            format!("The folder {root_dir} does not exist in the project."),
            "Fix the root directory in Settings.",
        )
        .into());
    }
    let tree = read_tree(host, build, &project_dir).await?;
    let subprojects = list_subprojects(host, build, &project_dir).await.unwrap_or_default();
    let mut plan = super::detect::detect(&tree, &subprojects)?;
    apply_overrides(&mut plan, project);
    log.line(&format!("Detected {} ({})", plan.framework, plan.runtime));
    state.db.query("update public.instant_deployments set detected=$2 where id=$1", params![deployment_id, plan.to_json()]).await?;
    state
        .db
        .query(
            "update public.instant_projects set framework=$2, runtime=$3, updated_at=now() where id=$1",
            params![str_of(project, "id"), &plan.framework, &plan.runtime],
        )
        .await?;

    // 5. Runtime, app user, environment.
    let mut packages = plan.packages.clone();
    if matches!(plan.serve, Serve::Static { .. }) {
        packages.push("nginx".into());
    }
    let setup = format!(
        "set -e; {} adduser -D -h /app -s /bin/sh app 2>/dev/null || true; mkdir -p /app/.kh; cp -a \"$1\"/. /app/; rm -rf /src; chown -R app:app /app; chmod 755 /app",
        if packages.is_empty() {
            String::new()
        } else {
            format!("apk add --no-cache {} >/tmp/apk.log 2>&1 || (tail -n 30 /tmp/apk.log; exit 1);", packages.join(" "))
        }
    );
    if let Err(e) = sh(host, build, &setup, &[&project_dir], 600_000).await {
        log.line(e.detail());
        return Err(InstantError::new(
            422,
            "RUNTIME_INSTALL_FAILED",
            format!("The {} runtime could not be installed.", plan.runtime),
            "Try again in a few minutes.",
        )
        .into());
    }
    let mut env: Vec<(String, String)> =
        vec![("PORT".into(), plan.port.to_string()), ("HOST".into(), "0.0.0.0".into()), ("HOSTNAME".into(), "0.0.0.0".into()), ("HOME".into(), "/app".into())];
    env.extend(plan.env.iter().cloned());
    for (k, v) in project_env(state, project).await? {
        if k != "PORT" {
            env.retain(|(existing, _)| existing != &k);
            env.push((k, v));
        }
    }
    write_file(host, build, "/app/.kh/env", render_env(&env).as_bytes(), "600", "app:app").await?;

    flush(state, deployment_id, log).await;
    // 6. Install and build.
    if let Some(install) = &plan.install {
        if step(host, build, log, install, install, false, remaining(started)).await? != 0 {
            flush(state, deployment_id, log).await;
            return Err(build_failed(log, "install").into());
        }
        flush(state, deployment_id, log).await;
    }
    if let Some(cmd) = &plan.build {
        if step(host, build, log, cmd, cmd, false, remaining(started)).await? != 0 {
            flush(state, deployment_id, log).await;
            return Err(build_failed(log, "build").into());
        }
        flush(state, deployment_id, log).await;
    }
    if started.elapsed().as_millis() as u64 > limits::BUILD_TIMEOUT_MS {
        return Err(InstantError::new(
            422,
            "BUILD_TIMEOUT",
            "The build took longer than 15 minutes.",
            "Make the build lighter (fewer dependencies, no heavy assets), then redeploy.",
        )
        .into());
    }

    // 7. How it runs.
    let (start, as_root) = match &plan.serve {
        Serve::Static { dir, spa } => {
            let dir = resolve_static_dir(host, build, dir).await?;
            let fallback = if *spa { "/index.html" } else { "=404" };
            let conf = format!(
                "server {{\n  listen {} default_server;\n  root {dir};\n  index index.html;\n  location / {{ try_files $uri $uri/ $uri.html {fallback}; }}\n}}\n",
                plan.port
            );
            write_file(host, build, "/etc/nginx/http.d/default.conf", conf.as_bytes(), "644", "root:root").await?;
            sh(host, build, "chmod -R o+rX /app", &[], 120_000).await?;
            ("nginx -g 'daemon off;'".to_string(), true)
        }
        Serve::Process { start } => (start.clone(), false),
    };
    let prepare = if as_root { "mkdir -p /run/nginx\n" } else { "" };
    let start_script = format!("#!/bin/sh\nset -a\n. /app/.kh/env\nset +a\n{prepare}cd /app\nexec {start}\n");
    write_file(host, build, "/app/.kh/start.sh", start_script.as_bytes(), "755", "root:root").await?;
    let service = format!(
        "#!/sbin/openrc-run\ndescription=\"Instant Deploy app\"\nsupervisor=supervise-daemon\ncommand=/bin/sh\ncommand_args=/app/.kh/start.sh\n{}respawn_delay=3\nrespawn_max=0\noutput_log=/var/log/kh-app.log\nerror_log=/var/log/kh-app.log\ndepend() {{ need net; }}\n",
        if as_root { String::new() } else { "command_user=app:app\n".into() }
    );
    write_file(host, build, "/etc/init.d/kh-app", service.as_bytes(), "755", "root:root").await?;
    sh(host, build, "touch /var/log/kh-app.log; chown app:app /var/log/kh-app.log; rc-update add kh-app default >/dev/null; rm -rf /app/.npm /app/.cache /tmp/* /var/cache/apk/*", &[], 120_000).await?;

    // 8. The run container.
    let run = run_container(str_of(project, "slug"), deployment_id);
    lxc(host, crate::args!["stop", build, "--timeout", "30"], 120_000).await.or_else(|_| Ok::<String, Error>(String::new()))?;
    let _ = lxc(host, crate::args!["stop", build, "--force"], 60_000).await;
    lxc(host, crate::args!["copy", build, &run], 900_000).await?;
    delete_container(host, build).await;
    let live = async {
        lxc(
            host,
            crate::args![
                "config",
                "set",
                &run,
                format!("limits.memory={}", limits::RUN_MEMORY),
                "limits.cpu=1",
                format!("limits.cpu.allowance={}", limits::RUN_CPU_ALLOWANCE),
                format!("limits.processes={}", limits::RUN_PROCESSES),
                "boot.autostart=true"
            ],
            60_000,
        )
        .await?;
        lxc(host, crate::args!["start", &run], 120_000).await?;
        let ip = container_ipv4(host, &run).await.ok_or_else(|| Error::msg("the run container got no address"))?;
        let _ =
            lxc(host, crate::args!["config", "device", "override", &run, "eth0", format!("ipv4.address={ip}"), "security.port_isolation=true"], 60_000).await;
        super::databases::allow_app(state, host, str_of(project, "id"), &ip).await?;
        log.line(&format!("Starting on port {}", plan.port));
        flush(state, deployment_id, log).await;
        if !wait_listening(host, &run, plan.port, if plan.runtime.starts_with("java") { 150 } else { 90 }).await {
            let app_log = sh(host, &run, "tail -n 40 /var/log/kh-app.log", &[], 30_000).await.unwrap_or_default();
            log.line(&app_log);
            return Err(Failure::Customer(InstantError::new(
                422,
                "PORT_NOT_LISTENING",
                format!(
                    "The app started but nothing answered on port {} ({}):\n{}",
                    plan.port,
                    start,
                    app_log.lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
                ),
                "Make your server listen on 0.0.0.0 and on the port in the PORT environment variable (process.env.PORT, os.environ[\"PORT\"]...).",
            )));
        }
        let size = disk_bytes(host, &run).await?;
        let used = super::quota::usage(&state.db, str_of(project, "userId")).await?;
        used.check_replacement(old_size, size)?;
        let address = domains::publish(state, host, project, &ip, plan.port, false).await?;
        Ok::<(String, u64, Option<String>), Failure>((ip, size, address))
    }
    .await;
    let (ip, size, address) = match live {
        Ok(v) => v,
        Err(e) => {
            delete_container(host, &run).await;
            return Err(e);
        }
    };
    // 9. Switch: the previous container goes away.
    let previous = opt_str(project, "container").filter(|c| c != &run);
    state
        .db
        .query(
            "update public.instant_projects set container=$2, private_ipv4=$3, port=$4, disk_bytes=$5, status=case when status='suspended' then status else 'live' end,
               runtime_state='running', status_reason=null, error_code=null, updated_at=now() where id=$1",
            params![str_of(project, "id"), &run, &ip, plan.port as i64, size],
        )
        .await?;
    // A domain verified during the build got its route to the previous container, or waits for this one.
    let address = match address {
        Some(domain) => Some(domain),
        None => domains::publish(state, host, project, &ip, plan.port, false).await?,
    };
    domains::check_now(state, str_of(project, "id")).await?;
    if let Some(old) = previous {
        if let Some(old_ip) = opt_str(project, "privateIpv4") {
            let _ = super::databases::revoke_app(host, str_of(project, "id"), &old_ip).await;
        }
        delete_container(host, &old).await;
    }
    match address {
        Some(domain) => log.line(&format!("Live at https://{domain}")),
        None => log.line("The project is running. It goes online when the A record of its domain is found."),
    }
    Ok(())
}

fn apply_overrides(plan: &mut Plan, project: &Value) {
    if let Some(b) = opt_str(project, "buildCmd").filter(|s| !s.trim().is_empty()) {
        plan.build = Some(b);
    }
    if let Some(dir) = opt_str(project, "outputDir").filter(|s| !s.trim().is_empty()) {
        plan.serve = Serve::Static { dir: dir.trim_matches('/').to_string(), spa: true };
    }
    if let Some(s) = opt_str(project, "startCmd").filter(|s| !s.trim().is_empty()) {
        plan.serve = Serve::Process { start: s };
    }
}

async fn resolve_static_dir(host: &HostRef, build: &str, dir: &str) -> std::result::Result<String, Failure> {
    let parts = archive::components(dir)
        .map_err(|_| InstantError::new(400, "INVALID_OUTPUT_DIR", "The output directory is not valid.", "Use a folder inside the project, like dist."))?;
    let base = if parts.is_empty() { "/app".to_string() } else { format!("/app/{}", parts.join("/")) };
    let script = r#"for d in "$1" "$1/browser"; do [ -f "$d/index.html" ] && { echo "$d"; exit 0; }; done; exit 1"#;
    match sh(host, build, script, &[&base], 30_000).await {
        Ok(out) => Ok(out.trim().to_string()),
        Err(_) => Err(InstantError::new(
            422,
            "NO_OUTPUT",
            format!("The build did not produce {dir}/index.html."),
            "Check the build output folder (Settings > Output directory) and that the build script builds the site.",
        )
        .into()),
    }
}

async fn wait_listening(host: &HostRef, container: &str, port: u16, seconds: u64) -> bool {
    let script = r#"netstat -ltn 2>/dev/null | awk '{print $4}' | grep -Eq "[:.]$1$""#;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        if sh(host, container, script, &[&port.to_string()], 15_000).await.is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    false
}

async fn read_tree(host: &HostRef, build: &str, dir: &str) -> Result<Tree> {
    let list = sh(
        host,
        build,
        r#"cd "$1" && find . \( -name node_modules -o -name .git -o -name vendor -o -name .venv -o -name __pycache__ \) -prune -o -type f -print | sed 's|^\./||' | head -n 20000"#,
        &[dir],
        120_000,
    )
    .await?;
    let files: Vec<String> = list.lines().map(str::to_string).filter(|l| !l.is_empty()).collect();
    let mut tree = Tree { files: files.clone(), ..Default::default() };
    for wanted in Tree::wanted(&files) {
        if let Ok(text) = sh(host, build, r#"cd "$1" && head -c 262144 -- "$2""#, &[dir, &wanted], 30_000).await {
            tree.contents.insert(wanted, text);
        }
    }
    Ok(tree)
}

async fn list_subprojects(host: &HostRef, build: &str, dir: &str) -> Result<Vec<String>> {
    let out = sh(
        host,
        build,
        r#"cd "$1" && for f in */package.json */*/package.json */requirements.txt */composer.json */go.mod */index.html */pyproject.toml; do [ -f "$f" ] && dirname "$f"; done | sort -u | head -n 12"#,
        &[dir],
        30_000,
    )
    .await?;
    Ok(out.lines().map(str::to_string).filter(|l| !l.is_empty() && !l.contains("node_modules")).collect())
}

/// clamd scan of the build container's /src (clamdscan passes file descriptors, so clamd reads
/// files it has no permission for, and nothing is copied out of the container).
async fn scan(host: &HostRef, build: &str) -> std::result::Result<(), Failure> {
    let path = format!("{}/src", rootfs(host, build).await?);
    match host.exec("clamdscan", &crate::args!["--fdpass", "--multiscan", "--infected", "--no-summary", "--", path], 900_000).await {
        Ok(_) => Ok(()),
        Err(e) if e.code == Some(1) => {
            let found =
                e.stdout.lines().find(|l| l.ends_with("FOUND")).and_then(|l| l.rsplit(": ").next()).unwrap_or("malware").trim_end_matches(" FOUND").to_string();
            Err(codes::malware(&found).into())
        }
        Err(e) => {
            tracing::error!("instant: clamdscan on {}: {}", host.id, e.stderr.trim());
            Err(InstantError::new(503, "SCAN_UNAVAILABLE", "The security scan is not available right now.", "Try again in a few minutes.").into())
        }
    }
}

async fn finish(state: &AppState, deployment_id: &str, project: Option<&Value>, error: Option<&InstantError>, log: &Log) -> Result<()> {
    match error {
        None => {
            state
                .db
                .query("update public.instant_deployments set status='live', finished_at=now(), log_text=$2 where id=$1", params![deployment_id, &log.text])
                .await?;
        }
        Some(e) => {
            let mut text = log.text.clone();
            text.push_str(&format!("\nFailed: {} - {}\n", e.code, e.message.lines().next().unwrap_or("")));
            state
                .db
                .query(
                    "update public.instant_deployments set status='failed', finished_at=now(), error_code=$2, error_message=$3, fix_hint=$4, log_text=$5 where id=$1",
                    params![deployment_id, e.code, &e.message, &e.hint, &text],
                )
                .await?;
            if let Some(p) = project {
                // A live project stays live on its previous container; a new one is failed.
                state
                    .db
                    .query(
                        "update public.instant_projects set status=case when container is null and status<>'deleting' then 'failed' else status end,
                           error_code=$2, status_reason=$3, updated_at=now() where id=$1",
                        params![str_of(p, "id"), e.code, e.message.lines().next().unwrap_or("")],
                    )
                    .await?;
            }
        }
    }
    Ok(())
}

/// Deletes everything of a project: containers (run, databases, leftover builds), nginx route,
/// ACL rules. The row keeps `deleted_at` (its slug stays reserved forever, like VPS labels).
pub async fn delete_project(state: &AppState, project: &Value) -> Result<()> {
    let host = hosts::get(&state.db, str_of(project, "hostId")).await?;
    let id = str_of(project, "id");
    domains::unpublish_all(state, &host, project).await?;
    super::databases::delete_all(state, &host, id).await?;
    if let Some(c) = opt_str(project, "container") {
        delete_container(&host, &c).await;
    }
    // Any other container of this slug (an interrupted redeploy).
    if let Ok(out) = lxc(&host, crate::args!["list", format!("^khi-{}-", str_of(project, "slug")), "--format", "csv", "-c", "n"], 60_000).await {
        for name in out.lines().filter(|n| !n.is_empty()) {
            delete_container(&host, name).await;
        }
    }
    state
        .db
        .query(
            "update public.instant_projects set deleted_at=now(), container=null, runtime_state='none', disk_bytes=0, git_token_enc=null, env='{}'::jsonb, updated_at=now() where id=$1",
            params![id],
        )
        .await?;
    state
        .db
        .query(
            "update public.instant_deployments set status='canceled', finished_at=now() where project_id=$1 and status in ('queued','building')",
            params![id],
        )
        .await?;
    Ok(())
}

/// Stops (suspend) or starts (unsuspend) a project's container and switches its route.
pub async fn set_running(state: &AppState, project: &Value, running: bool) -> Result<()> {
    let host = hosts::get(&state.db, str_of(project, "hostId")).await?;
    let Some(container) = opt_str(project, "container") else {
        state.db.query("update public.instant_projects set runtime_state='none' where id=$1", params![str_of(project, "id")]).await?;
        return Ok(());
    };
    let ip = opt_str(project, "privateIpv4").unwrap_or_default();
    let port = crate::util::num_of(project, "port") as u16;
    if running {
        let _ = lxc(&host, crate::args!["start", &container], 120_000).await;
        domains::publish(state, &host, project, &ip, port.max(1), false).await?;
    } else {
        domains::publish(state, &host, project, &ip, port.max(1), true).await?;
        let _ = lxc(&host, crate::args!["stop", &container, "--force"], 120_000).await;
    }
    state
        .db
        .query(
            "update public.instant_projects set runtime_state=$2, updated_at=now() where id=$1",
            params![str_of(project, "id"), if running { "running" } else { "stopped" }],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_files_never_expand_values() {
        let env = render_env(&[("A".into(), "x'; rm -rf / #".into()), ("B".into(), "$(id)".into()), ("bad key".into(), "v".into())]);
        assert!(!env.contains("bad key"));
        let out = std::process::Command::new("sh").arg("-c").arg(format!("set -a; {env} set +a; printf '%s|%s' \"$A\" \"$B\"")).output().unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), "x'; rm -rf / #|$(id)");
        assert!(valid_env_key("DATABASE_URL") && valid_env_key("_X1"));
        assert!(!valid_env_key("1A") && !valid_env_key("A-B") && !valid_env_key(""));
    }

    #[test]
    fn container_names_are_short_and_safe() {
        assert_eq!(build_container("0f8fad5b-d9cb-469f-a165-70867728950e"), "khb-0f8fad5b");
        assert_eq!(run_container("ab12", "0f8fad5b-d9cb-469f-a165-70867728950e"), "khi-ab12-0f8fad");
    }

    #[test]
    fn logs_are_capped_and_redacted() {
        let mut log = Log::new(Some("ghp_TOKEN".into()));
        log.line("cloning https://ghp_TOKEN@github.com/x/y");
        assert!(!log.text.contains("ghp_TOKEN"));
        for i in 0..20_000 {
            log.line(&format!("line {i} with some padding to fill the log quickly"));
        }
        assert!(log.text.len() <= limits::LOG_MAX_BYTES + 64);
        assert!(log.tail(1).contains("19999"));
    }
}
