//! A JavaScript-style error: a message plus the optional properties the TypeScript code attached
//! (`code`, `status`, `stderr`) and checked with `error.code === ...` or `instanceof`.

use crate::db::DbError;
use crate::lxd::CommandError;

#[derive(Debug, Clone, Default)]
pub struct Error {
    pub message: String,
    pub code: Option<String>,
    /// The class name for `instanceof` checks (CapacityError, CentralCreditError, ...).
    pub kind: &'static str,
    pub status: Option<u16>,
    pub stderr: String,
    /// INSUFFICIENT_CREDIT: what the refused charge costs in USD (set by billing::add_ledger_entry).
    pub required_usd: Option<f64>,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn msg(message: impl Into<String>) -> Error {
        Error { message: message.into(), kind: "Error", ..Default::default() }
    }
    pub fn coded(kind: &'static str, code: impl Into<String>, message: impl Into<String>) -> Error {
        Error { message: message.into(), code: Some(code.into()), kind, ..Default::default() }
    }
    pub fn is(&self, kind: &str) -> bool {
        self.kind == kind
    }
    pub fn code(&self) -> &str {
        self.code.as_deref().unwrap_or("")
    }
    /// `String(error?.stderr || error?.message || "")`.
    pub fn detail(&self) -> &str {
        if self.stderr.is_empty() { &self.message } else { &self.stderr }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<DbError> for Error {
    fn from(e: DbError) -> Self {
        let code = e.code().to_string();
        Error { message: e.message, code: if code.is_empty() { None } else { Some(code) }, kind: "DatabaseError", ..Default::default() }
    }
}

impl From<CommandError> for Error {
    fn from(e: CommandError) -> Self {
        Error { message: e.message, code: e.code.map(|c| c.to_string()), stderr: e.stderr, kind: "CommandError", ..Default::default() }
    }
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Error::msg(message)
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Self {
        Error::msg(message)
    }
}

/// `throw new Error(...)` as an early return.
#[macro_export]
macro_rules! throw {
    ($($arg:tt)*) => { return Err($crate::error::Error::msg(format!($($arg)*)).into()) };
}
