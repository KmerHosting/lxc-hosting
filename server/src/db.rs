//! PostgreSQL (Supabase) access, with the same behaviour as the `pg` driver the TypeScript app used
//! (src/lib/server/db.ts):
//!
//! - parameters are sent as text with no declared type, so PostgreSQL infers them from the query,
//!   exactly as node-postgres does (`P::from(...)`);
//! - rows come back as JSON objects with node-postgres' conversions: int2/int4/float as numbers,
//!   int8 and numeric as strings, timestamps as ISO strings with milliseconds (`Date#toJSON`),
//!   json/jsonb as values, arrays as arrays;
//! - statements are unnamed (no prepared statement left on the server), which also works behind
//!   Supabase's transaction pooler.
//!
//! A pooled connection is a [`Db`]; [`Db::begin`]/[`Db::commit`]/[`Db::rollback`] run the same
//! `begin`/`commit`/`rollback` statements the TypeScript code ran on its `PoolClient`.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::BytesMut;
use deadpool_postgres::{ConfigConnectImpl, Connect, Hook, HookError, Manager, ManagerConfig, Object, Pool, QueueMode, RecyclingMethod};
use postgres_types::{Format, IsNull, Kind, ToSql, Type};
use serde_json::{Map, Value};
use tokio_postgres::Row;
use tokio_postgres::types::FromSql;

use crate::config::Config;

/// A query parameter, sent in text format with an unspecified type (node-postgres semantics).
#[derive(Debug, Clone, PartialEq)]
pub enum P {
    Null,
    Text(String),
}

impl P {
    /// A JavaScript-style array literal: `{"a","b"}` (what node-postgres sends for a JS array).
    pub fn array<S: AsRef<str>>(items: &[S]) -> P {
        let inner: Vec<String> = items.iter().map(|s| format!("\"{}\"", s.as_ref().replace('\\', "\\\\").replace('"', "\\\""))).collect();
        P::Text(format!("{{{}}}", inner.join(",")))
    }
    /// A JSON value (objects and arrays are stringified, like node-postgres does for objects).
    pub fn json(value: &Value) -> P {
        P::Text(value.to_string())
    }
}

impl From<&str> for P {
    fn from(v: &str) -> P {
        P::Text(v.to_string())
    }
}
impl From<String> for P {
    fn from(v: String) -> P {
        P::Text(v)
    }
}
impl From<&String> for P {
    fn from(v: &String) -> P {
        P::Text(v.clone())
    }
}
impl From<bool> for P {
    fn from(v: bool) -> P {
        P::Text(if v { "true" } else { "false" }.into())
    }
}
macro_rules! num_param {
    ($($t:ty),*) => {$(
        impl From<$t> for P {
            fn from(v: $t) -> P {
                P::Text(v.to_string())
            }
        }
    )*};
}
num_param!(i16, i32, i64, u16, u32, u64, usize);
impl From<f64> for P {
    fn from(v: f64) -> P {
        P::Text(crate::util::js_number_string(v))
    }
}
impl From<&Value> for P {
    fn from(v: &Value) -> P {
        match v {
            Value::Null => P::Null,
            Value::String(s) => P::Text(s.clone()),
            Value::Bool(b) => P::from(*b),
            Value::Number(n) => P::Text(match n.as_f64() {
                Some(f) if !n.is_i64() && !n.is_u64() => crate::util::js_number_string(f),
                _ => n.to_string(),
            }),
            Value::Array(items) => P::Text(pg_array_literal(items)),
            other => P::json(other),
        }
    }
}

/// node-postgres `arrayString`: a JavaScript array becomes a PostgreSQL array literal.
fn pg_array_literal(items: &[Value]) -> String {
    let parts: Vec<String> = items
        .iter()
        .map(|item| match item {
            Value::Null => "NULL".to_string(),
            Value::Array(inner) => pg_array_literal(inner),
            other => {
                let text = match P::from(other) {
                    P::Text(t) => t,
                    P::Null => String::new(),
                };
                format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
            }
        })
        .collect();
    format!("{{{}}}", parts.join(","))
}
impl From<Value> for P {
    fn from(v: Value) -> P {
        P::from(&v)
    }
}
impl<T: Into<P>> From<Option<T>> for P {
    fn from(v: Option<T>) -> P {
        match v {
            Some(v) => v.into(),
            None => P::Null,
        }
    }
}

impl ToSql for P {
    fn to_sql(&self, _ty: &Type, out: &mut BytesMut) -> Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        match self {
            P::Null => Ok(IsNull::Yes),
            P::Text(s) => {
                out.extend_from_slice(s.as_bytes());
                Ok(IsNull::No)
            }
        }
    }
    fn accepts(_ty: &Type) -> bool {
        true
    }
    fn encode_format(&self, _ty: &Type) -> Format {
        Format::Text
    }
    postgres_types::to_sql_checked!();
}

/// `params![a, b, c]` builds a `Vec<P>`.
#[macro_export]
macro_rules! params {
    () => { Vec::<$crate::db::P>::new() };
    ($($x:expr),+ $(,)?) => { vec![$($crate::db::P::from($x)),+] };
}

/// A database error, with the SQLSTATE code when PostgreSQL gave one.
#[derive(Debug, Clone)]
pub struct DbError {
    pub code: Option<String>,
    pub message: String,
}

impl DbError {
    pub fn new(message: impl Into<String>) -> DbError {
        DbError { code: None, message: message.into() }
    }
    pub fn code(&self) -> &str {
        self.code.as_deref().unwrap_or("")
    }
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for DbError {}

impl From<tokio_postgres::Error> for DbError {
    fn from(e: tokio_postgres::Error) -> Self {
        match e.as_db_error() {
            Some(db) => DbError { code: Some(db.code().code().to_string()), message: db.message().to_string() },
            None => DbError { code: None, message: e.to_string() },
        }
    }
}
impl From<deadpool_postgres::PoolError> for DbError {
    fn from(e: deadpool_postgres::PoolError) -> Self {
        DbError::new(format!("database pool: {e}"))
    }
}

/// The result of a query: rows as JSON objects and the affected row count (pg's `rowCount`).
#[derive(Debug, Clone, Default)]
pub struct QueryResult {
    pub rows: Vec<Value>,
    pub row_count: u64,
}

impl QueryResult {
    pub fn first(&self) -> Option<&Value> {
        self.rows.first()
    }
    pub fn into_first(self) -> Option<Value> {
        self.rows.into_iter().next()
    }
}

/// A connection unused for this long is closed, checked every `IDLE_SWEEP`.
const IDLE_CONNECTION: Duration = Duration::from_secs(120);
const IDLE_SWEEP: Duration = Duration::from_secs(30);

/// A connection unused for this long is asked for a sign of life before it is used again.
const QUIET_CONNECTION: Duration = Duration::from_secs(5);
const SIGN_OF_LIFE: Duration = Duration::from_millis(1500);
/// How long the usual address may take before the second one is tried at the same time.
const HEAD_START: Duration = Duration::from_secs(1);

/// When the network goes away without a word, an open connection must not wait for minutes: it is
/// closed after about 20 seconds of silence, or 10 seconds without an answer to what was sent.
fn notice_a_dead_network(pg: &mut tokio_postgres::Config) {
    pg.keepalives(true);
    pg.keepalives_idle(Duration::from_secs(10));
    pg.keepalives_interval(Duration::from_secs(3));
    pg.keepalives_retries(3);
    pg.tcp_user_timeout(Duration::from_secs(10));
}

/// The pool never hands out a connection that died while it was waiting there.
fn sign_of_life() -> Hook {
    Hook::async_fn(|client, metrics| {
        Box::pin(async move {
            if metrics.last_used() < QUIET_CONNECTION {
                return Ok(());
            }
            match tokio::time::timeout(SIGN_OF_LIFE, client.simple_query("")).await {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(error)) => Err(HookError::Backend(error)),
                Err(_) => Err(HookError::message("no answer from a connection that was waiting")),
            }
        })
    })
}

/// A connection in use for one query. When the query is abandoned (the caller gave up waiting) or
/// the connection failed, it is closed instead of going back to the pool.
struct InUse(Option<Object>);

impl InUse {
    async fn run(mut self, sql: &str, params: &[P]) -> Result<QueryResult, DbError> {
        let result = run(self.0.as_ref().expect("connection"), sql, params).await;
        // An answer from the database, even an error, shows that the connection works.
        if result.as_ref().map_or_else(|e| e.code.is_some(), |_| true) {
            drop(self.0.take());
        }
        result
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        if let Some(object) = self.0.take() {
            drop(Object::take(object));
        }
    }
}

type Connecting<'a> = Pin<Box<dyn Future<Output = Result<(tokio_postgres::Client, tokio::task::JoinHandle<()>), tokio_postgres::Error>> + Send + 'a>>;

/// Opens a connection at the usual address. The second address is tried when the usual one can't be
/// reached, or at the same time when it is slow: the first that answers wins. An answer from the
/// database itself (wrong password, too many connections) is final.
struct SecondPath<C> {
    direct: C,
    fallback: Option<tokio_postgres::Config>,
}

impl<C: Connect> Connect for SecondPath<C> {
    fn connect(&self, config: &tokio_postgres::Config) -> Connecting<'_> {
        let config = config.clone();
        Box::pin(async move {
            let Some(fallback) = self.fallback.as_ref() else {
                return self.direct.connect(&config).await;
            };
            let mut usual = self.direct.connect(&config);
            let error = match tokio::time::timeout(HEAD_START, &mut usual).await {
                Ok(Ok(connection)) => return Ok(connection),
                Ok(Err(error)) if error.as_db_error().is_some() => return Err(error),
                Ok(Err(error)) => error,
                Err(_) => {
                    let mut second = self.direct.connect(fallback);
                    return tokio::select! {
                        first = &mut usual => match first {
                            Err(error) if error.as_db_error().is_none() => second.await,
                            answer => answer,
                        },
                        first = &mut second => match first {
                            Ok(connection) => {
                                tracing::warn!("Database slow to answer at its usual address; using the second one");
                                Ok(connection)
                            }
                            Err(_) => usual.await,
                        },
                    };
                }
            };
            tracing::warn!("Database unreachable at its usual address ({error}); using the second one");
            self.direct.connect(fallback).await
        })
    }
}

/// The second address, with the same password, database and options as the first.
fn fallback_config(config: &Config, main: &tokio_postgres::Config) -> Option<tokio_postgres::Config> {
    let host = config.pg_fallback_host.as_deref().filter(|h| !h.is_empty())?;
    let user = config.pg_fallback_user.as_deref().filter(|u| !u.is_empty())?;
    let mut pg = tokio_postgres::Config::new();
    pg.host(host).port(5432).user(user);
    if let Some(password) = main.get_password() {
        pg.password(password);
    }
    if let Some(database) = main.get_dbname() {
        pg.dbname(database);
    }
    pg.ssl_mode(main.get_ssl_mode());
    notice_a_dead_network(&mut pg);
    pg.connect_timeout(Duration::from_secs(10));
    Some(pg)
}

#[derive(Clone)]
pub struct Database {
    pool: Pool,
}

fn unspecified() -> Type {
    Type::new("unknown".into(), 0, Kind::Pseudo, "pg_catalog".into())
}

async fn run(client: &tokio_postgres::Client, sql: &str, params: &[P]) -> Result<QueryResult, DbError> {
    use futures_util::TryStreamExt;
    let ty = unspecified();
    let typed: Vec<(&(dyn ToSql + Sync), Type)> = params.iter().map(|p| (p as &(dyn ToSql + Sync), ty.clone())).collect();
    let stream = client.query_typed_raw(sql, typed.iter().map(|(p, t)| (*p, t.clone()))).await?;
    futures_util::pin_mut!(stream);
    let mut rows = Vec::new();
    while let Some(row) = stream.try_next().await? {
        rows.push(row_to_json(&row));
    }
    let row_count = stream.rows_affected().unwrap_or(rows.len() as u64);
    Ok(QueryResult { rows, row_count })
}

impl Database {
    pub fn connect(config: &Config) -> Database {
        let mut pg = tokio_postgres::Config::new();
        if let Some(url) = config.database_url.as_deref().filter(|u| !u.is_empty()) {
            if let Ok(parsed) = url.parse::<tokio_postgres::Config>() {
                pg = parsed;
            }
        } else {
            pg.host(config.pg_host.as_deref().unwrap_or("localhost"));
            pg.port(config.pg_port);
            pg.dbname(&config.pg_database);
            pg.user(&config.pg_user);
            if let Some(password) = &config.pg_password {
                pg.password(password);
            }
        }
        // TCP keepalive stops the network from silently dropping a connection that is quiet for a while.
        notice_a_dead_network(&mut pg);
        // With a second address there is no reason to wait long for the first.
        let has_fallback = config.pg_fallback_host.is_some() && config.pg_fallback_user.is_some();
        pg.connect_timeout(Duration::from_secs(if has_fallback { 5 } else { 30 }));
        let manager_config = ManagerConfig { recycling_method: RecyclingMethod::Fast };
        let pool = if config.pg_ssl_disabled {
            pg.ssl_mode(tokio_postgres::config::SslMode::Disable);
            let connect = SecondPath { direct: ConfigConnectImpl { tls: tokio_postgres::NoTls }, fallback: fallback_config(config, &pg) };
            let manager = Manager::from_connect(pg, connect, manager_config);
            Pool::builder(manager).max_size(10).queue_mode(QueueMode::Lifo).pre_recycle(sign_of_life()).build().expect("database pool")
        } else {
            // Same as node-postgres `ssl: { rejectUnauthorized: false }`: encrypted, certificate not verified.
            pg.ssl_mode(tokio_postgres::config::SslMode::Require);
            let tls = tokio_postgres_rustls::MakeRustlsConnect::new(insecure_tls_config());
            let connect = SecondPath { direct: ConfigConnectImpl { tls }, fallback: fallback_config(config, &pg) };
            let manager = Manager::from_connect(pg, connect, manager_config);
            Pool::builder(manager).max_size(10).queue_mode(QueueMode::Lifo).pre_recycle(sign_of_life()).build().expect("database pool")
        };
        Database { pool }
    }

    /// Closes the connections nobody used for a while. Each open one costs memory on the small
    /// database server. The most recently used connection is taken first (`QueueMode::Lifo`), so
    /// the spare ones really stay idle. The limit stays at 10: some jobs hold a lock on one
    /// connection while they query on another.
    pub fn close_idle_connections(&self) {
        self.pool.retain(|_, metrics| metrics.last_used() < IDLE_CONNECTION);
    }

    pub fn start_idle_sweep(&self) {
        let database = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(IDLE_SWEEP).await;
                database.close_idle_connections();
            }
        });
    }

    /// A one-off query on any pooled connection (`query()` in db.ts).
    pub async fn query(&self, sql: &str, params: Vec<P>) -> Result<QueryResult, DbError> {
        InUse(Some(self.pool.get().await?)).run(sql, &params).await
    }

    /// A dedicated connection (`getPool().connect()`), for transactions.
    pub async fn connect_client(&self) -> Result<Db, DbError> {
        Ok(Db {
            client: Some(self.pool.get().await?),
            in_transaction: AtomicBool::new(false),
            pending_debits: Mutex::new(Vec::new()),
            on_release: Mutex::new(None),
        })
    }
}

/// A central debit applied inside a local transaction (see billing::add_ledger_entry).
#[derive(Debug, Clone)]
pub struct PendingCentralDebit {
    pub txid: String,
    pub user_id: String,
    pub order_id: Option<String>,
    pub payment_id: Option<String>,
    pub amount: f64,
    pub description: String,
    pub idempotency_key: String,
}

pub type ReleaseHook = Arc<dyn Fn(Vec<PendingCentralDebit>) + Send + Sync>;

/// A pooled connection checked out for a sequence of statements (a pg `PoolClient`).
pub struct Db {
    client: Option<Object>,
    /// A transaction was begun and not yet ended: such a connection never goes back to the pool.
    in_transaction: AtomicBool,
    pending_debits: Mutex<Vec<PendingCentralDebit>>,
    on_release: Mutex<Option<ReleaseHook>>,
}

impl Db {
    pub async fn query(&self, sql: &str, params: Vec<P>) -> Result<QueryResult, DbError> {
        run(self.object(), sql, &params).await
    }
    pub async fn execute(&self, sql: &str) -> Result<(), DbError> {
        self.object().batch_execute(sql).await.map_err(DbError::from)
    }
    fn object(&self) -> &Object {
        self.client.as_ref().expect("connection")
    }
    pub async fn begin(&self) -> Result<(), DbError> {
        self.in_transaction.store(true, Ordering::SeqCst);
        self.execute("begin").await
    }
    pub async fn commit(&self) -> Result<(), DbError> {
        let result = self.execute("commit").await;
        if result.is_ok() {
            self.in_transaction.store(false, Ordering::SeqCst);
        }
        result
    }
    /// Remembers a central debit applied inside this connection's transaction; `hook` runs with the
    /// pending debits when the connection goes back to the pool.
    pub fn push_pending_debit(&self, debit: PendingCentralDebit, hook: ReleaseHook) {
        self.pending_debits.lock().unwrap_or_else(|p| p.into_inner()).push(debit);
        *self.on_release.lock().unwrap_or_else(|p| p.into_inner()) = Some(hook);
    }
    /// Rolls back, ignoring a failure (`rollback().catch(() => undefined)`).
    pub async fn rollback(&self) {
        if self.execute("rollback").await.is_ok() {
            self.in_transaction.store(false, Ordering::SeqCst);
        }
    }
}

impl Drop for Db {
    // Returning the client to the pool: debits whose transaction did not commit are refunded.
    fn drop(&mut self) {
        // Dropped inside a transaction (an early return): close the connection so PostgreSQL
        // aborts the transaction, instead of handing an open transaction to the next caller.
        if *self.in_transaction.get_mut()
            && let Some(object) = self.client.take()
        {
            drop(Object::take(object));
        }
        let pending = std::mem::take(self.pending_debits.get_mut().unwrap_or_else(|p| p.into_inner()));
        if pending.is_empty() {
            return;
        }
        if let Some(hook) = self.on_release.get_mut().unwrap_or_else(|p| p.into_inner()).take() {
            hook(pending);
        }
    }
}

fn insecure_tls_config() -> rustls::ClientConfig {
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};

    #[derive(Debug)]
    struct AcceptAny(Arc<rustls::crypto::CryptoProvider>);
    impl ServerCertVerifier for AcceptAny {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
        }
        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .expect("TLS versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAny(provider)))
        .with_no_client_auth()
}

/// Any column, as raw bytes plus its type.
struct Raw<'a> {
    ty: Type,
    bytes: &'a [u8],
}

impl<'a> FromSql<'a> for Raw<'a> {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        Ok(Raw { ty: ty.clone(), bytes: raw })
    }
    fn accepts(_ty: &Type) -> bool {
        true
    }
}

pub fn row_to_json(row: &Row) -> Value {
    let mut map = Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = match row.try_get::<_, Option<Raw>>(index) {
            Ok(Some(raw)) => decode(&raw.ty, raw.bytes),
            _ => Value::Null,
        };
        map.insert(column.name().to_string(), value);
    }
    Value::Object(map)
}

const PG_EPOCH_MS: i64 = 946_684_800_000;

/// `Date#toJSON` of a millisecond timestamp.
pub fn iso_from_ms(ms: i64) -> String {
    match chrono::DateTime::from_timestamp_millis(ms) {
        Some(d) => d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
        None => String::new(),
    }
}

fn decode(ty: &Type, b: &[u8]) -> Value {
    use postgres_protocol::types as t;
    match *ty {
        Type::BOOL => Value::Bool(b.first().copied().unwrap_or(0) != 0),
        Type::INT2 => t::int2_from_sql(b).map(|v| Value::from(v as i64)).unwrap_or(Value::Null),
        Type::INT4 => t::int4_from_sql(b).map(|v| Value::from(v as i64)).unwrap_or(Value::Null),
        Type::OID => t::oid_from_sql(b).map(|v| Value::from(v as i64)).unwrap_or(Value::Null),
        Type::INT8 => t::int8_from_sql(b).map(|v| Value::String(v.to_string())).unwrap_or(Value::Null),
        Type::FLOAT4 => t::float4_from_sql(b).map(|v| crate::util::num(v as f64)).unwrap_or(Value::Null),
        Type::FLOAT8 => t::float8_from_sql(b).map(crate::util::num).unwrap_or(Value::Null),
        Type::NUMERIC => Value::String(numeric_to_string(b)),
        Type::JSON => serde_json::from_slice(b).unwrap_or(Value::Null),
        Type::JSONB => serde_json::from_slice(b.get(1..).unwrap_or_default()).unwrap_or(Value::Null),
        Type::TIMESTAMPTZ | Type::TIMESTAMP => match t::timestamp_from_sql(b) {
            Ok(i64::MAX) => Value::String("infinity".into()),
            Ok(i64::MIN) => Value::String("-infinity".into()),
            Ok(us) => Value::String(iso_from_ms(PG_EPOCH_MS + us.div_euclid(1000))),
            Err(_) => Value::Null,
        },
        Type::DATE => match t::date_from_sql(b) {
            Ok(i32::MAX) => Value::String("infinity".into()),
            Ok(i32::MIN) => Value::String("-infinity".into()),
            Ok(days) => Value::String(iso_from_ms(PG_EPOCH_MS + days as i64 * 86_400_000)),
            Err(_) => Value::Null,
        },
        Type::UUID => match <[u8; 16]>::try_from(b) {
            Ok(bytes) => Value::String(uuid::Uuid::from_bytes(bytes).to_string()),
            Err(_) => Value::Null,
        },
        Type::INET | Type::CIDR => match t::inet_from_sql(b) {
            Ok(inet) => {
                let full = if inet.addr().is_ipv4() { 32 } else { 128 };
                if *ty == Type::INET && inet.netmask() == full {
                    Value::String(inet.addr().to_string())
                } else {
                    Value::String(format!("{}/{}", inet.addr(), inet.netmask()))
                }
            }
            Err(_) => Value::Null,
        },
        Type::VOID => Value::String(String::new()),
        Type::BYTEA => Value::String(format!("\\x{}", hex::encode(b))),
        _ => match ty.kind() {
            Kind::Array(member) => match t::array_from_sql(b) {
                Ok(array) => {
                    let mut out = Vec::new();
                    let mut values = array.values();
                    while let Ok(Some(item)) = fallible_next(&mut values) {
                        out.push(match item {
                            Some(bytes) => decode(member, bytes),
                            None => Value::Null,
                        });
                    }
                    Value::Array(out)
                }
                Err(_) => Value::Null,
            },
            Kind::Domain(base) => decode(base, b),
            _ => Value::String(String::from_utf8_lossy(b).into_owned()),
        },
    }
}

fn fallible_next<'a>(it: &mut postgres_protocol::types::ArrayValues<'a>) -> Result<Option<Option<&'a [u8]>>, Box<dyn std::error::Error + Sync + Send>> {
    use fallible_iterator::FallibleIterator;
    it.next()
}

/// PostgreSQL's own text form of a binary NUMERIC (what node-postgres returns).
pub fn numeric_to_string(b: &[u8]) -> String {
    if b.len() < 8 {
        return String::new();
    }
    let rd = |i: usize| i16::from_be_bytes([b[i], b[i + 1]]);
    let ndigits = rd(0) as usize;
    let weight = rd(2) as i32;
    let sign = u16::from_be_bytes([b[4], b[5]]);
    let dscale = u16::from_be_bytes([b[6], b[7]]) as i32;
    match sign {
        0xC000 => return "NaN".into(),
        0xD000 => return "Infinity".into(),
        0xF000 => return "-Infinity".into(),
        _ => {}
    }
    let digits: Vec<i32> = (0..ndigits).filter(|i| 8 + i * 2 + 1 < b.len()).map(|i| rd(8 + i * 2) as i32).collect();
    let digit = |i: i32| -> i32 { if i >= 0 && (i as usize) < digits.len() { digits[i as usize] } else { 0 } };
    let mut out = String::new();
    if sign == 0x4000 {
        out.push('-');
    }
    if weight < 0 {
        out.push('0');
    } else {
        for d in 0..=weight {
            let v = digit(d);
            if d == 0 {
                out.push_str(&v.to_string());
            } else {
                out.push_str(&format!("{v:04}"));
            }
        }
    }
    if dscale > 0 {
        out.push('.');
        let mut frac = String::new();
        let mut d = weight + 1;
        while (frac.len() as i32) < dscale {
            frac.push_str(&format!("{:04}", digit(d)));
            d += 1;
        }
        frac.truncate(dscale as usize);
        out.push_str(&frac);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numeric(ndigits: i16, weight: i16, sign: u16, dscale: u16, digits: &[i16]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&ndigits.to_be_bytes());
        v.extend_from_slice(&weight.to_be_bytes());
        v.extend_from_slice(&sign.to_be_bytes());
        v.extend_from_slice(&dscale.to_be_bytes());
        for d in digits {
            v.extend_from_slice(&d.to_be_bytes());
        }
        v
    }

    #[test]
    fn numeric_text_matches_postgres() {
        assert_eq!(numeric_to_string(&numeric(2, 0, 0, 2, &[1, 9900])), "1.99");
        assert_eq!(numeric_to_string(&numeric(1, 0, 0, 2, &[12])), "12.00");
        assert_eq!(numeric_to_string(&numeric(0, 0, 0, 0, &[])), "0");
        assert_eq!(numeric_to_string(&numeric(2, 1, 0x4000, 0, &[1, 2345])), "-12345");
        assert_eq!(numeric_to_string(&numeric(1, -1, 0, 4, &[500])), "0.0500");
        assert_eq!(numeric_to_string(&numeric(0, 0, 0, 3, &[])), "0.000");
    }

    #[test]
    fn params_use_node_postgres_text_forms() {
        assert_eq!(P::from(true), P::Text("true".into()));
        assert_eq!(P::from(1.5f64), P::Text("1.5".into()));
        assert_eq!(P::from(2.0f64), P::Text("2".into()));
        assert_eq!(P::array(&["a", "b\"c"]), P::Text("{\"a\",\"b\\\"c\"}".into()));
        assert_eq!(P::from(None::<String>), P::Null);
    }

    #[test]
    fn the_second_address_needs_a_host_and_a_user_and_keeps_the_rest() {
        let mut main = tokio_postgres::Config::new();
        main.host("db.example.com").user("app").password("secret").dbname("postgres");
        main.ssl_mode(tokio_postgres::config::SslMode::Require);
        let mut config = Config::for_tests();
        assert!(fallback_config(&config, &main).is_none());
        config.pg_fallback_host = Some("pooler.example.com".into());
        assert!(fallback_config(&config, &main).is_none());
        config.pg_fallback_user = Some("app.ref".into());
        let second = fallback_config(&config, &main).unwrap();
        assert_eq!(second.get_hosts(), [tokio_postgres::config::Host::Tcp("pooler.example.com".into())]);
        assert_eq!(second.get_user(), Some("app.ref"));
        assert_eq!(second.get_password(), Some("secret".as_bytes()));
        assert_eq!(second.get_dbname(), Some("postgres"));
        assert_eq!(second.get_ssl_mode(), tokio_postgres::config::SslMode::Require);
    }

    #[tokio::test]
    async fn an_unreachable_first_address_falls_back_to_the_second() {
        use std::sync::atomic::AtomicUsize;
        // The second server only counts who knocks: reaching it is what matters here.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let knocks = Arc::new(AtomicUsize::new(0));
        let seen = knocks.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                seen.fetch_add(1, Ordering::SeqCst);
                drop(socket);
            }
        });
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_port = closed.local_addr().unwrap().port();
        drop(closed);
        let config = |port: u16| {
            let mut pg = tokio_postgres::Config::new();
            pg.host("127.0.0.1").port(port).user("app").connect_timeout(Duration::from_secs(2));
            pg.ssl_mode(tokio_postgres::config::SslMode::Disable);
            pg
        };
        let path = SecondPath { direct: ConfigConnectImpl { tls: tokio_postgres::NoTls }, fallback: Some(config(port)) };
        assert!(path.connect(&config(closed_port)).await.is_err());
        assert_eq!(knocks.load(Ordering::SeqCst), 1);
        let alone = SecondPath { direct: ConfigConnectImpl { tls: tokio_postgres::NoTls }, fallback: None };
        assert!(alone.connect(&config(closed_port)).await.is_err());
        assert_eq!(knocks.load(Ordering::SeqCst), 1);
    }

    /// A server that accepts the connection and then says nothing, as when the network drops packets.
    async fn silent_server() -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                open.push(socket);
            }
        });
        (port, server)
    }

    /// The smallest server the driver accepts. The first connection answers one message, then no
    /// more; the later ones answer everything.
    async fn server_that_goes_quiet() -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = count.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let number = seen.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut buffer = [0u8; 4096];
                    let _ = socket.read(&mut buffer).await;
                    // AuthenticationOk, ReadyForQuery
                    let _ = socket.write_all(b"R\0\0\0\x08\0\0\0\0Z\0\0\0\x05I").await;
                    let mut answers = if number == 0 { 1 } else { usize::MAX };
                    while socket.read(&mut buffer).await.is_ok_and(|n| n > 0) {
                        if answers == 0 {
                            continue;
                        }
                        answers -= 1;
                        // EmptyQueryResponse, ReadyForQuery
                        let _ = socket.write_all(b"I\0\0\0\x04Z\0\0\0\x05I").await;
                    }
                });
            }
        });
        (port, count)
    }

    fn plain(port: u16) -> tokio_postgres::Config {
        let mut pg = tokio_postgres::Config::new();
        pg.host("127.0.0.1").port(port).user("app").connect_timeout(Duration::from_secs(5));
        pg.ssl_mode(tokio_postgres::config::SslMode::Disable);
        pg
    }

    #[tokio::test]
    async fn a_silent_first_address_does_not_hold_up_the_second() {
        let (silent, _server) = silent_server().await;
        let (good, _) = server_that_goes_quiet().await;
        let path = SecondPath { direct: ConfigConnectImpl { tls: tokio_postgres::NoTls }, fallback: Some(plain(good)) };
        let start = std::time::Instant::now();
        assert!(path.connect(&plain(silent)).await.is_ok());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[tokio::test]
    async fn a_connection_that_died_is_replaced() {
        let (port, count) = server_that_goes_quiet().await;
        let connect = SecondPath { direct: ConfigConnectImpl { tls: tokio_postgres::NoTls }, fallback: None };
        let manager = Manager::from_connect(plain(port), connect, ManagerConfig { recycling_method: RecyclingMethod::Fast });
        let pool = Pool::builder(manager).max_size(1).queue_mode(QueueMode::Lifo).pre_recycle(sign_of_life()).build().unwrap();
        pool.get().await.unwrap().simple_query("").await.unwrap();
        tokio::time::sleep(QUIET_CONNECTION + Duration::from_millis(200)).await;
        // The first connection no longer answers: the pool closes it and opens another.
        let client = pool.get().await.unwrap();
        client.simple_query("").await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn an_abandoned_query_closes_its_connection() {
        let (port, count) = server_that_goes_quiet().await;
        let connect = SecondPath { direct: ConfigConnectImpl { tls: tokio_postgres::NoTls }, fallback: None };
        let manager = Manager::from_connect(plain(port), connect, ManagerConfig { recycling_method: RecyclingMethod::Fast });
        let database = Database { pool: Pool::builder(manager).max_size(1).build().unwrap() };
        database.pool.get().await.unwrap().simple_query("").await.unwrap();
        let waiting = database.query("select 1", Vec::new());
        assert!(tokio::time::timeout(Duration::from_millis(300), waiting).await.is_err());
        database.pool.get().await.unwrap().simple_query("").await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn iso_dates_have_milliseconds() {
        assert_eq!(iso_from_ms(PG_EPOCH_MS), "2000-01-01T00:00:00.000Z");
    }
}
