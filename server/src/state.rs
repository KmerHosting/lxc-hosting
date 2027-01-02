//! Process-wide state: configuration, the database pool, the HTTP client and the in-memory maps
//! the TypeScript server kept in module variables (operation locks, replay guard, caches). The app
//! runs as one process, as it did under PM2 (no cluster mode), so in-memory state is enough.

use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::db::Database;
use crate::replay_guard::ReplayGuard;

#[derive(Clone)]
pub struct AppState(pub Arc<Inner>);

impl Deref for AppState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

pub struct Inner {
    pub config: Config,
    pub db: Database,
    pub http: reqwest::Client,
    /// Instance operation lock (instance-operation-lock.ts).
    locked_instances: Mutex<HashSet<String>>,
    /// Signed internal requests already seen (api.internal.ts).
    pub replay: Mutex<ReplayGuard>,
    /// Root password chosen for a pool VPS, kept until its provisioning job runs (never stored).
    pub pending_root_passwords: Mutex<HashMap<String, (String, Instant)>>,
    /// Free-form caches keyed by name (short-lived lookups).
    pub caches: Mutex<HashMap<String, (serde_json::Value, Instant)>>,
    /// Background loops already started (`globalThis.__yts...Started`).
    pub started: Mutex<HashSet<&'static str>>,
    /// Servers in rescue mode (rescue.rs). Always empty while the option is off.
    pub rescue: crate::rescue::Registry,
}

impl AppState {
    pub fn new(config: Config) -> AppState {
        let db = Database::connect(&config);
        let http = reqwest::Client::builder().user_agent("kmerhosting-lxc").build().expect("HTTP client");
        AppState(Arc::new(Inner {
            config,
            db,
            http,
            locked_instances: Mutex::new(HashSet::new()),
            replay: Mutex::new(ReplayGuard::new(Duration::from_secs(10 * 60), 100_000)),
            pending_root_passwords: Mutex::new(HashMap::new()),
            caches: Mutex::new(HashMap::new()),
            started: Mutex::new(HashSet::new()),
            rescue: crate::rescue::Registry::from_env(),
        }))
    }

    /// `acquireInstanceOperation`: false when another operation holds the instance.
    pub fn acquire_instance_operation(&self, instance_id: &str) -> bool {
        self.locked_instances.lock().unwrap_or_else(|p| p.into_inner()).insert(instance_id.to_string())
    }

    pub fn release_instance_operation(&self, instance_id: &str) {
        self.locked_instances.lock().unwrap_or_else(|p| p.into_inner()).remove(instance_id);
    }

    /// Whether the server must be left alone: an operation runs on it, or it is in rescue mode.
    pub fn is_instance_operation_active(&self, instance_id: &str) -> bool {
        self.rescue.contains(instance_id) || self.locked_instances.lock().unwrap_or_else(|p| p.into_inner()).contains(instance_id)
    }

    /// Holds the instance operation lock until the guard is dropped. None while another operation
    /// runs, and for a server in rescue mode: its disk is in use by the rescue system.
    pub fn instance_operation(&self, instance_id: &str) -> Option<OperationGuard> {
        // The lock first: a rescue that starts at the same moment holds it until the server is listed.
        let guard = self.instance_operation_in_rescue(instance_id)?;
        (!self.rescue.contains(instance_id)).then_some(guard)
    }

    /// The same lock, also given for a server in rescue mode: for billing, suspension and deletion,
    /// which end the rescue first (rescue::end_before), and for the rescue itself.
    pub fn instance_operation_in_rescue(&self, instance_id: &str) -> Option<OperationGuard> {
        self.acquire_instance_operation(instance_id).then(|| OperationGuard { state: self.clone(), id: instance_id.to_string() })
    }

    /// Why `instance_operation` answered None, as the customer reads it.
    pub fn busy_text(&self, instance_id: &str) -> &'static str {
        if self.rescue.known(instance_id) { crate::customer_text::RESCUE_ACTIVE } else { "Another action is already in progress" }
    }

    /// Marks a background loop as started; false when it already was.
    pub fn start_once(&self, name: &'static str) -> bool {
        self.started.lock().unwrap_or_else(|p| p.into_inner()).insert(name)
    }
}

/// Releases the instance operation lock when dropped (the `finally { release... }` blocks).
pub struct OperationGuard {
    state: AppState,
    id: String,
}

impl OperationGuard {
    /// Hands the lock over to a background task, which releases it when done.
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for OperationGuard {
    fn drop(&mut self) {
        self.state.release_instance_operation(&self.id);
    }
}
