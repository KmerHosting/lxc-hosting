//! Instant Deploy: a Vercel-like free service (contract: /root/instant-deploy/SPEC.md, mirrored in
//! docs/instant-deploy.md). A customer drops an archive or gives a Git URL; the source is checked
//! (archive guards, ClamAV), the framework is detected, the project is built in a throwaway
//! unprivileged LXC container and runs in its own container (LXD project `instant-deploy`, bridge
//! `khinstbr0`, network ACL `kh-instant`) behind nginx on the customer's own domain (domains.rs).
//! Projects of before 2027 may still have a free address, `<slug>.<host free zone>`.
//!
//! Nothing a customer sends ever becomes shell syntax on a host: host commands are argument
//! vectors (hosts.rs quotes every word), customer commands only run inside their container, and
//! secrets (Git tokens, env values, database passwords) are encrypted at rest and never logged.

pub mod archive;
pub mod crypto;
pub mod databases;
pub mod detect;
pub mod domains;
pub mod engine;
pub mod git;
pub mod nginx;
pub mod placement;
pub mod quota;
pub mod routes;
pub mod slug;
pub mod worker;

use serde_json::{Value, json};

/// LXD project of every Instant Deploy container (build, run, databases).
pub const LXD_PROJECT: &str = "instant-deploy";
/// Image alias of the base image (alpine/3.22) cached on each host by ops/instant-deploy/setup-host.sh.
pub const BASE_IMAGE: &str = "kh-instant-base";
/// Image alias of the base image plus the archive and Git tools (made on first use).
pub const TOOLS_IMAGE: &str = "kh-instant-tools";

pub const GB: u64 = 1024 * 1024 * 1024;
pub const MB: u64 = 1024 * 1024;

/// Limits of the free plan and of every upload (SPEC "Limits").
pub mod limits {
    use super::{GB, MB};
    pub const FREE_QUOTA_BYTES: u64 = GB;
    pub const PRO_QUOTA_BYTES: u64 = 20 * GB;
    pub const UPLOAD_MAX_BYTES: u64 = 500 * MB;
    /// Hard cap while unpacking, whatever the quota (which is checked on the unpacked files).
    pub const EXTRACTED_MAX_BYTES: u64 = 2 * GB;
    pub const MAX_FILES: usize = 50_000;
    pub const MAX_DEPTH: usize = 30;
    pub const MAX_RATIO: u64 = 100;
    /// Entries smaller than this are not ratio-checked one by one (tiny files compress very well).
    pub const RATIO_MIN_ENTRY_BYTES: u64 = MB;
    pub const DEPLOYS_PER_HOUR: i64 = 10;
    /// Projects of one account, whatever their state. A deleted project frees its place.
    pub const PROJECTS_PER_USER: i64 = 5;
    /// Domains of one account that wait for their A record.
    pub const WAITING_DOMAINS_PER_USER: i64 = 3;
    pub const CONCURRENT_BUILDS_PER_USER: i64 = 3;
    pub const GLOBAL_CONCURRENT_BUILDS: usize = 2;
    pub const BUILD_TIMEOUT_MS: u64 = 15 * 60 * 1000;
    pub const BUILD_MEMORY: &str = "2GiB";
    pub const BUILD_CPU: &str = "2";
    pub const RUN_MEMORY: &str = "512MiB";
    pub const RUN_CPU_ALLOWANCE: &str = "100%";
    pub const RUN_PROCESSES: &str = "512";
    pub const GIT_TIMEOUT_MS: u64 = 5 * 60 * 1000;
    pub const LOG_MAX_BYTES: usize = 200 * 1024;
}

/// A customer-facing failure: `{error:{code, message, hint}}` with an HTTP status.
#[derive(Debug, Clone, PartialEq)]
pub struct InstantError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
    pub hint: String,
}

impl InstantError {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>, hint: impl Into<String>) -> InstantError {
        InstantError { status, code, message: message.into(), hint: hint.into() }
    }
    pub fn body(&self) -> Value {
        json!({ "error": { "code": self.code, "message": self.message, "hint": self.hint } })
    }
    pub fn response(&self) -> axum::response::Response {
        crate::http::json(self.status, self.body())
    }
}

impl std::fmt::Display for InstantError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

/// The failure codes of the spec, with their message and fix hint.
pub mod codes {
    use super::InstantError;

    pub fn too_large(what: &str, limit: &str) -> InstantError {
        InstantError::new(
            413,
            "TOO_LARGE",
            format!("{what} is larger than the {limit} limit."),
            "Remove build output, node_modules, videos and other large files, then try again.",
        )
    }
    pub fn zip_bomb(detail: &str) -> InstantError {
        InstantError::new(
            422,
            "ZIP_BOMB",
            format!("The archive expands far more than a normal project ({detail})."),
            "Upload a normal archive of your project files.",
        )
    }
    pub fn path_traversal(path: &str) -> InstantError {
        InstantError::new(
            422,
            "PATH_TRAVERSAL",
            format!("The archive contains an unsafe path: {path}"),
            "Create the archive from inside your project folder, without absolute paths or \"..\".",
        )
    }
    pub fn unsafe_link(path: &str) -> InstantError {
        InstantError::new(
            422,
            "UNSAFE_LINK",
            format!("The archive contains a link that points outside the project: {path}"),
            "Replace links with the real files, or remove them.",
        )
    }
    pub fn special_file(path: &str) -> InstantError {
        InstantError::new(
            422,
            "SPECIAL_FILE",
            format!("The archive contains a device or special file: {path}"),
            "Only regular files and folders can be deployed.",
        )
    }
    pub fn too_many_files(count: usize) -> InstantError {
        InstantError::new(
            422,
            "TOO_MANY_FILES",
            format!("The archive has more than {} files ({count}).", super::limits::MAX_FILES),
            "Leave out node_modules, vendor, .git and build folders: they are recreated during the build.",
        )
    }
    pub fn too_deep(path: &str) -> InstantError {
        InstantError::new(
            422,
            "TOO_DEEP",
            format!("A folder is nested more than {} levels deep: {path}", super::limits::MAX_DEPTH),
            "Flatten the folder structure, or leave out generated folders.",
        )
    }
    pub fn unsupported_archive() -> InstantError {
        InstantError::new(415, "UNSUPPORTED_ARCHIVE", "This file is not a supported archive.", "Upload a .zip, .tar, .tar.gz, .tgz, .tar.xz, .7z or .rar file.")
    }
    pub fn corrupt_archive(detail: &str) -> InstantError {
        InstantError::new(422, "CORRUPT_ARCHIVE", format!("The archive could not be read ({detail})."), "Create the archive again and re-upload it.")
    }
    pub fn malware(name: &str) -> InstantError {
        InstantError::new(
            422,
            "MALWARE_FOUND",
            format!("The security scan found malware in your files ({name})."),
            "Remove the infected file. If you think this is a mistake, contact support.",
        )
    }
    pub fn project_limit() -> InstantError {
        InstantError::new(
            409,
            "PROJECT_LIMIT",
            format!("You have reached the limit of {} deployments. Delete one to deploy another project.", super::limits::PROJECTS_PER_USER),
            "",
        )
    }
    pub fn quota(used: u64, limit: u64) -> InstantError {
        InstantError::new(
            402,
            "QUOTA_EXCEEDED",
            format!("This would use more than your {} of Instant Deploy space ({} used).", super::quota::human(limit), super::quota::human(used)),
            "Make the project smaller, or delete a project or a database you no longer need. Pro (20 GB) is coming soon.",
        )
    }
}

/// `{error:{...}}` for an internal failure (the detail stays in the server log).
pub fn internal(e: impl std::fmt::Display) -> InstantError {
    tracing::error!("instant deploy: {e}");
    InstantError::new(500, "INTERNAL", "Something went wrong on our side.", "Try again in a few minutes. If it keeps happening, contact support.")
}
