//! HTTP routes: the `/api/*` handlers of src/routes/api.*.ts, one module per area.

pub mod account;
pub mod admin;
pub mod auth;
pub mod backups;
pub mod databases;
pub mod free_vps;
pub mod hosts;
pub mod instances;
pub mod internal;
pub mod manage;
pub mod ops_report;
pub mod orders;

/// `const auth = await requireSession(request); if (auth.response) return auth.response;`
#[macro_export]
macro_rules! auth {
    ($state:expr, $req:expr) => {
        match $crate::session::require_session(&$state, &$req).await {
            Ok(user) => user,
            Err(response) => return Ok(response),
        }
    };
}

/// `const originError = assertSameOrigin(request); if (originError) return originError;`
#[macro_export]
macro_rules! same_origin {
    ($state:expr, $req:expr) => {
        if let Some(response) = $crate::instance_access::assert_same_origin(&$state, &$req) {
            return Ok(response);
        }
    };
}

/// `{ ...a, ...b }` for two JSON objects.
pub fn spread(mut base: serde_json::Value, extra: serde_json::Value) -> serde_json::Value {
    if let (Some(b), serde_json::Value::Object(e)) = (base.as_object_mut(), extra) {
        for (k, v) in e {
            b.insert(k, v);
        }
    }
    base
}
