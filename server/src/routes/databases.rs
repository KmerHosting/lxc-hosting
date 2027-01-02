//! Database Hosting routes: /api/databases (api.databases.ts), /api/databases/:id
//! (api.databases.$id.ts) and /api/databases/:id/backups/:backupId
//! (api.databases.$id.backups.$backupId.ts).

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use serde_json::{Map, Value, json};

use crate::billing::{DocumentsInput, LedgerInput, add_ledger_entry, create_billing_documents};
use crate::billing_profile::{parse_billing_profile, save_billing_profile};
use crate::capacity::{DEFAULT_HOST_ID, reserve_allocation};
use crate::catalog::{billing_total, engine_fits_plan, engine_versions, find_engine, is_database_name};
use crate::central_credit::with_shortfall;
use crate::database_engines::backup_extension;
use crate::databases::{
    DB_PORT_OFFSET, DatabaseRow, backup_file, database_busy, get_owned_database, list_database_backups, list_user_databases, parse_allowlist, public_database,
    random_database_password, read_backup, rebuild_database_firewall, reset_database_password, restore_database_backup, run_database_backup,
    update_database_access,
};
use crate::db::{Db, P};
use crate::error::{Error, Result};
use crate::http::{ApiResult, Req, error, json as respond, ok};
use crate::instance_access::{get_owned_instance, record_instance_event};
use crate::jobs::queue_provision_job;
use crate::lxd;
use crate::reconcile::allocate_short_instance_name;
use crate::state::AppState;
use crate::util::{num_of, str_of};
use crate::zod::{self, Check};
use crate::{auth, params, same_origin};

const ENGINES: [&str; 5] = ["postgresql", "mariadb", "mongodb", "redis", "sqlite"];
const PLANS: [&str; 3] = ["db-starter", "db-standard", "db-pro"];
const NAME_MESSAGE: &str = "Use 3 to 31 lowercase letters, digits or underscores, starting with a letter";
const ACCESS_REQUIRED: &str = "Add at least one IP address, or allow connections from anywhere.";

#[derive(Debug)]
pub struct DatabaseOrder {
    pub engine: String,
    pub version: Option<String>,
    pub plan: String,
    pub name: String,
    pub billing_months: i64,
    pub allow_any: bool,
    pub allowlist: Vec<String>,
    pub idempotency_key: String,
    pub billing: Value,
}

/// `z.array(z.string().max(64)).max(50)`: zod 4 reports the length first, then the first item.
fn allowlist_items(value: Option<&Value>) -> Check<Vec<String>> {
    let Some(Value::Array(items)) = value else { return Err(format!("Invalid input: expected array, received {}", zod::received(value))) };
    if items.len() > 50 {
        return Err("Too big: expected array to have <=50 items".into());
    }
    items
        .iter()
        .map(|item| {
            let s = zod::string(Some(item))?;
            zod::max_len(s, 64)?;
            Ok(s.to_string())
        })
        .collect()
}

/// `orderSchema.safeParse(body)`, answering the first issue's message.
pub fn parse_database_order(body: &Value) -> Check<DatabaseOrder> {
    let obj = zod::object(body)?;
    let engine = zod::one_of(obj.get("engine"), &ENGINES)?.to_string();
    let version = zod::opt_string(obj.get("version"))?;
    if let Some(v) = version {
        zod::max_len(v, 16)?;
    }
    let plan = zod::one_of(obj.get("plan"), &PLANS)?.to_string();
    // .trim().toLowerCase() run before the pattern.
    let name = zod::string(obj.get("name"))?.trim().to_lowercase();
    if !is_database_name(&name) {
        return Err(NAME_MESSAGE.into());
    }
    let billing_months = match obj.get("billingMonths") {
        None => 1,
        Some(v) => match v.as_f64() {
            Some(n) if [1.0, 3.0, 6.0, 12.0].contains(&n) => n as i64,
            _ => return Err("Invalid input".into()),
        },
    };
    let allow_any = match obj.get("allowAny") {
        None => true,
        v => zod::boolean(v)?,
    };
    let allowlist = match obj.get("allowlist") {
        None => Vec::new(),
        v => allowlist_items(v)?,
    };
    let key = zod::string(obj.get("idempotencyKey"))?;
    zod::uuid(key)?;
    let billing = match obj.get("billing") {
        None => return Err("Invalid input: expected object, received undefined".into()),
        Some(v) => parse_billing_profile(v)?,
    };
    Ok(DatabaseOrder {
        engine,
        version: version.map(str::to_string),
        plan,
        name,
        billing_months,
        allow_any,
        allowlist,
        idempotency_key: key.to_string(),
        billing,
    })
}

/// GET /api/databases
pub async fn list(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let rows = match list_user_databases(&state, &user.id).await {
        Ok(rows) => rows,
        // Before the migration is applied the list is simply empty.
        Err(e) if e.message.contains("yts_databases") => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    Ok(ok(json!({ "databases": rows.iter().map(|row| public_database(row, false)).collect::<Vec<_>>() })))
}

/// POST /api/databases
pub async fn create(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let input = match parse_database_order(&req.json_or_null()) {
        Ok(input) => input,
        Err(message) => return Ok(error(400, if message.is_empty() { "Invalid order" } else { &message })),
    };
    let Some(engine) = find_engine(&input.engine) else { return Err(Error::msg("Unknown engine").into()) };
    if let Some(version) = input.version.as_deref().filter(|v| !v.is_empty())
        && !engine_versions(engine).iter().any(|v| v == version)
    {
        return Ok(error(400, &format!("{} {version} is not available.", engine.name)));
    }
    let engine_version = input.version.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| engine.version.clone());
    if !engine_fits_plan(engine, &input.plan) {
        return Ok(error(400, &format!("{} needs the Standard plan or higher.", engine.name)));
    }
    let allowlist = match parse_allowlist(&input.allowlist) {
        Ok(list) => list,
        Err(message) => return Ok(error(400, &message)),
    };
    if !input.allow_any && allowlist.is_empty() {
        return Ok(error(400, ACCESS_REQUIRED));
    }

    let client = state.db.connect_client().await?;
    client.begin().await?;
    let order =
        Order { user_id: &user.id, email: &user.email, input: &input, engine_name: &engine.name, engine_version: &engine_version, allowlist: &allowlist };
    match place_database_order(&state, &client, &order).await {
        Ok(Placed::Duplicate(order_id)) => {
            client.rollback().await;
            let existing = state.db.query("select id from public.yts_databases where order_id=$1", params![order_id.as_str()]).await?;
            let database_id = existing.first().and_then(|r| r.get("id")).and_then(Value::as_str).map(str::to_string);
            let mut body = Map::new();
            body.insert("orderId".into(), json!(order_id));
            if let Some(id) = &database_id {
                body.insert("databaseId".into(), json!(id));
            }
            body.insert("redirectUrl".into(), json!(format!("/dashboard/databases/{}", database_id.as_deref().unwrap_or(""))));
            Ok(ok(Value::Object(body)))
        }
        Ok(Placed::New { order_id, database_id }) => {
            client.commit().await?;
            Ok(respond(
                202,
                json!({ "orderId": order_id, "databaseId": database_id, "status": "paid", "redirectUrl": format!("/dashboard/databases/{database_id}") }),
            ))
        }
        Err(e) => {
            client.rollback().await;
            drop(client);
            if e.message == "INSUFFICIENT_CREDIT" {
                let body = json!({ "error": "Not enough credit. Add credit to continue.", "needsTopup": true });
                return Ok(respond(402, with_shortfall(&state, &user.id, &e, body).await));
            }
            Ok(order_error(&e))
        }
    }
}

struct Order<'a> {
    user_id: &'a str,
    email: &'a str,
    input: &'a DatabaseOrder,
    engine_name: &'a str,
    engine_version: &'a str,
    allowlist: &'a [String],
}

enum Placed {
    Duplicate(String),
    New { order_id: String, database_id: String },
}

fn order_error(e: &Error) -> Response {
    if e.is("CapacityError") {
        return respond(409, json!({ "error": e.message, "code": e.code() }));
    }
    if let Some(answer) = crate::routes::orders::account_under_review(e) {
        return answer;
    }
    if e.message == "PLAN_NOT_FOUND" {
        return error(404, "Plan not found");
    }
    if e.code() == "23505" {
        return error(409, "This order is already being processed");
    }
    tracing::error!("Database order failed {}", e.message);
    error(500, "Unable to create the database")
}

async fn place_database_order(state: &AppState, client: &Db, order: &Order<'_>) -> Result<Placed> {
    let Order { user_id, email, input, engine_name, engine_version, allowlist } = *order;
    let duplicate = client
        .query("select id from public.yts_orders where user_id=$1 and idempotency_key=$2 limit 1", params![user_id, input.idempotency_key.as_str()])
        .await?;
    if let Some(row) = duplicate.first() {
        return Ok(Placed::Duplicate(str_of(row, "id").to_string()));
    }
    let plans = client.query("select code,name,price from public.yts_plans where code=$1 and active=true", params![input.plan.as_str()]).await?;
    let Some(plan) = plans.first() else { return Err(Error::msg("PLAN_NOT_FOUND")) };
    let (plan_code, plan_name) = (str_of(plan, "code").to_string(), str_of(plan, "name").to_string());
    let monthly = num_of(plan, "price");
    let months = input.billing_months;
    let amount = billing_total(monthly, months, false);
    let hostname = allocate_short_instance_name(client, None).await?;
    let snapshot = crate::routes::spread(input.billing.clone(), json!({ "email": email }));
    let inserted = client
        .query(
            "insert into public.yts_orders
               (user_id,plan_code,region,distribution,hostname,ssh_public_key,amount,idempotency_key,payment_mode,billing_snapshot,host_id,billing_months,managed)
             values ($1,$2,'FR','Debian 12',$3,null,$4,$5,'credit',$6,$7,$8,false) returning id",
            params![user_id, plan_code.as_str(), hostname.as_str(), amount, input.idempotency_key.as_str(), P::json(&snapshot), DEFAULT_HOST_ID, months],
        )
        .await?;
    let order_id = inserted.first().map(|r| str_of(r, "id").to_string()).unwrap_or_default();
    save_billing_profile(client, user_id, &input.billing, "checkout").await?;
    // Database servers stay on the first host (kmerhosting-server-1): their TLS endpoint, firewall
    // and backups live on that machine.
    let allocation = reserve_allocation(client, &order_id, &plan_code, DEFAULT_HOST_ID).await?;
    let public_port = num_of(&allocation, "sshPort") + DB_PORT_OFFSET as f64;
    let database = client
        .query(
            "insert into public.yts_databases (order_id,user_id,engine,plan_code,name,db_user,db_password,public_port,allow_any,allowlist,engine_version)
             values ($1,$2,$3,$4,$5,$5,$6,$7,$8,$9,$10) returning id",
            params![
                order_id.as_str(),
                user_id,
                input.engine.as_str(),
                plan_code.as_str(),
                input.name.as_str(),
                random_database_password(),
                public_port,
                input.allow_any,
                P::array(allowlist),
                engine_version
            ],
        )
        .await?;
    let database_id = database.first().map(|r| str_of(r, "id").to_string()).unwrap_or_default();
    add_ledger_entry(
        state,
        Some(client),
        &LedgerInput {
            user_id: user_id.into(),
            order_id: Some(order_id.clone()),
            kind: "server_purchase".into(),
            description: format!("{plan_name} ({engine_name} {engine_version}) {months}-month database purchase"),
            amount: -amount,
            idempotency_key: Some(format!("order-charge:{order_id}")),
            ..Default::default()
        },
    )
    .await?;
    create_billing_documents(
        state,
        Some(client),
        &DocumentsInput {
            user_id: user_id.into(),
            order_id: Some(order_id.clone()),
            payment_id: None,
            amount,
            description: format!("{plan_name} - {engine_name} {engine_version} - {} - {months} month{}", input.name, if months > 1 { "s" } else { "" }),
            metadata: Some(json!({
                "plan": plan_code, "hostname": hostname, "engine": input.engine, "engineVersion": engine_version,
                "database": input.name, "paymentMode": "credit", "billingMonths": months, "monthlyBasePrice": crate::util::num(monthly),
            })),
            billing_snapshot: Some(snapshot),
            idempotency_key: Some(format!("order-documents:{order_id}")),
        },
    )
    .await?;
    client.query("update public.yts_orders set status='paid',paid_at=now(),updated_at=now() where id=$1", params![order_id.as_str()]).await?;
    queue_provision_job(client, &order_id, false).await?;
    Ok(Placed::New { order_id, database_id })
}

/// GET /api/databases/:id
pub async fn detail(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let Some(row) = get_owned_database(&state, &user.id, &id).await? else { return Ok(error(404, "Database not found")) };
    let backups = if row.status() == "ready" { list_database_backups(&state, row.id()).await? } else { Vec::new() };
    Ok(ok(json!({ "database": public_database(&row, true), "backups": backups, "busy": database_busy(row.id()) })))
}

#[derive(Debug, PartialEq)]
pub enum DatabaseAction {
    Power(String),
    ResetPassword,
    Access { allow_any: bool, allowlist: Vec<String> },
    Backup,
    Restore { backup_id: String },
}

impl DatabaseAction {
    fn name(&self) -> &str {
        match self {
            DatabaseAction::Power(action) => action,
            DatabaseAction::ResetPassword => "reset-password",
            DatabaseAction::Access { .. } => "access",
            DatabaseAction::Backup => "backup",
            DatabaseAction::Restore { .. } => "restore",
        }
    }
}

/// `actionSchema.safeParse(body)`; the route answers "Unsupported action" for any failure.
pub fn parse_database_action(body: &Value) -> Option<DatabaseAction> {
    let obj = body.as_object()?;
    match obj.get("action")?.as_str()? {
        action @ ("start" | "stop" | "restart") => Some(DatabaseAction::Power(action.to_string())),
        "reset-password" => Some(DatabaseAction::ResetPassword),
        "access" => {
            let allow_any = obj.get("allowAny")?.as_bool()?;
            let allowlist = allowlist_items(obj.get("allowlist")).ok()?;
            Some(DatabaseAction::Access { allow_any, allowlist })
        }
        "backup" => Some(DatabaseAction::Backup),
        "restore" => {
            let backup_id = obj.get("backupId")?.as_str()?;
            zod::is_uuid(backup_id).then(|| DatabaseAction::Restore { backup_id: backup_id.to_string() })
        }
        _ => None,
    }
}

/// POST /api/databases/:id
pub async fn action(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let Some(input) = parse_database_action(&req.json_or_null()) else { return Ok(error(400, "Unsupported action")) };
    let Some(row) = get_owned_database(&state, &user.id, &id).await? else { return Ok(error(404, "Database not found")) };
    if matches!(row.billing_status(), "suspended" | "cancelled") {
        return Ok(error(409, "Renew the database before managing it"));
    }
    if let DatabaseAction::Access { allow_any, allowlist } = &input {
        let list = match parse_allowlist(allowlist) {
            Ok(list) => list,
            Err(message) => return Ok(error(400, &message)),
        };
        if !allow_any && list.is_empty() {
            return Ok(error(400, ACCESS_REQUIRED));
        }
        update_database_access(&state, &row, *allow_any, &list).await?;
        return Ok(ok(json!({ "ok": true })));
    }
    let Some(lxd_name) = row.lxd_name().filter(|_| row.status() == "ready") else {
        return Ok(error(409, "The database is still being set up"));
    };
    match run_action(&state, &user.id, &row, lxd_name, &input).await {
        Ok(response) => Ok(response),
        Err(e) => {
            tracing::error!("Database action failed {} {} {}", input.name(), row.id(), e.message);
            let message = if zod::len16(&e.message) < 120 { e.message.clone() } else { format!("Unable to {}", input.name().replacen('-', " ", 1)) };
            Ok(error(502, &message))
        }
    }
}

async fn run_action(state: &AppState, user_id: &str, row: &DatabaseRow, lxd_name: &str, input: &DatabaseAction) -> Result<Response> {
    match input {
        DatabaseAction::Power(action) => {
            let Some(instance) = get_owned_instance(&state.db, user_id, row.instance_id().unwrap_or_default()).await? else {
                return Ok(error(404, "Database not found"));
            };
            let host = instance.host(&state.db).await?;
            let runtime = lxd::get_lxd_instance(&host, lxd_name).await?;
            let current = runtime.as_ref().map(lxd::status_of).unwrap_or("stopped");
            if (action == "start" && current == "running") || (action == "stop" && current == "stopped") {
                return Ok(ok(json!({ "ok": true, "status": current })));
            }
            lxd::perform_instance_action(&host, lxd_name, action).await?;
            let next = lxd::get_lxd_instance(&host, lxd_name).await?;
            let status = next.as_ref().map(lxd::status_of).unwrap_or(current);
            state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![status, instance.id()]).await?;
            record_instance_event(&state.db, &instance, "info", &format!("Database {action} completed"), json!({ "action": action, "status": status })).await?;
            rebuild_database_firewall(state).await;
            Ok(ok(json!({ "ok": true, "status": status })))
        }
        DatabaseAction::ResetPassword => {
            reset_database_password(state, row).await?;
            Ok(ok(json!({ "ok": true })))
        }
        DatabaseAction::Backup => {
            if database_busy(row.id()) {
                return Ok(error(409, "Another backup or restore is in progress"));
            }
            run_database_backup(state, row, "manual").await?;
            Ok(ok(json!({ "ok": true, "backups": list_database_backups(state, row.id()).await? })))
        }
        DatabaseAction::Restore { backup_id } => {
            if database_busy(row.id()) {
                return Ok(error(409, "Another backup or restore is in progress"));
            }
            restore_database_backup(state, row, backup_id).await?;
            Ok(ok(json!({ "ok": true })))
        }
        DatabaseAction::Access { .. } => Ok(error(400, "Unsupported action")),
    }
}

/// `new Date(createdAt).toISOString().slice(0, 16).replace(/[:T]/g, "-")`.
fn backup_day(created_at: &str) -> String {
    let iso = crate::billing_events::ms_of(created_at).map(crate::billing_events::iso_ms).unwrap_or_default();
    crate::util::js_slice(&iso, 16).replace([':', 'T'], "-")
}

/// GET /api/databases/:id/backups/:backupId
pub async fn download_backup(State(state): State<AppState>, Path((id, backup_id)): Path<(String, String)>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let Some(row) = get_owned_database(&state, &user.id, &id).await? else { return Ok(error(404, "Database not found")) };
    let Some(backup) = backup_file(&state, row.id(), &backup_id).await? else { return Ok(error(404, "Backup not found")) };
    let Ok(body) = read_backup(str_of(&backup, "path")).await else { return Ok(error(410, "Backup file is unavailable")) };
    let filename = format!("{}-{}.{}", row.name(), backup_day(str_of(&backup, "createdAt")), backup_extension(row.engine()));
    let mut response = Response::new(Body::from(body));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Value {
        json!({
            "engine": "redis", "plan": "db-starter", "name": "  MyDb ", "idempotencyKey": "123e4567-e89b-12d3-a456-426614174000",
            "billing": { "fullName": "Ada Lovelace", "addressLine1": "1 Main Street", "city": "Douala", "postalCode": "00237", "country": "Cameroon" }
        })
    }

    fn with(key: &str, value: Value) -> Value {
        let mut body = base();
        body[key] = value;
        body
    }

    fn message(body: Value) -> String {
        parse_database_order(&body).map(|_| String::new()).unwrap_or_else(|e| e)
    }

    // Messages checked against zod 4.6.7 (the same schema run with bun).
    #[test]
    fn order_schema_messages_match_zod() {
        let engines = "Invalid option: expected one of \"postgresql\"|\"mariadb\"|\"mongodb\"|\"redis\"|\"sqlite\"";
        assert_eq!(message(json!({})), engines);
        assert_eq!(message(with("engine", json!(5))), engines);
        assert_eq!(message(Value::Null), "Invalid input: expected object, received null");
        assert_eq!(message(with("allowlist", json!("x"))), "Invalid input: expected array, received string");
        assert_eq!(message(with("allowlist", json!([1]))), "Invalid input: expected string, received number");
        assert_eq!(message(with("allowlist", json!(["x".repeat(65)]))), "Too big: expected string to have <=64 characters");
        assert_eq!(message(with("allowlist", json!(vec!["1.1.1.1"; 51]))), "Too big: expected array to have <=50 items");
        let mut long_with_bad_item = vec![json!("1.1.1.1"); 51];
        long_with_bad_item.push(json!(5));
        assert_eq!(message(with("allowlist", Value::Array(long_with_bad_item))), "Too big: expected array to have <=50 items");
        assert_eq!(message(with("allowlist", Value::Null)), "Invalid input: expected array, received null");
        assert_eq!(message(with("version", Value::Null)), "Invalid input: expected string, received null");
        assert_eq!(message(with("billingMonths", Value::Null)), "Invalid input");
        assert_eq!(message(with("billingMonths", json!(2))), "Invalid input");
        assert_eq!(message(with("allowAny", Value::Null)), "Invalid input: expected boolean, received null");
        assert_eq!(message(with("name", json!("ab"))), NAME_MESSAGE);
        assert_eq!(message(with("name", Value::Null)), "Invalid input: expected string, received null");
        let mut no_billing = base();
        no_billing.as_object_mut().unwrap().remove("billing");
        assert_eq!(message(no_billing), "Invalid input: expected object, received undefined");
        let parsed = parse_database_order(&base()).unwrap();
        assert_eq!(parsed.name, "mydb");
        assert_eq!(parsed.billing_months, 1);
        assert!(parsed.allow_any);
        assert!(parsed.allowlist.is_empty());
    }

    #[test]
    fn actions_parse_like_the_discriminated_union() {
        assert_eq!(parse_database_action(&json!({ "action": "start", "x": 1 })), Some(DatabaseAction::Power("start".into())));
        assert_eq!(
            parse_database_action(&json!({ "action": "access", "allowAny": true, "allowlist": [] })),
            Some(DatabaseAction::Access { allow_any: true, allowlist: vec![] })
        );
        assert_eq!(
            parse_database_action(&json!({ "action": "restore", "backupId": "123e4567-e89b-12d3-a456-426614174000" })),
            Some(DatabaseAction::Restore { backup_id: "123e4567-e89b-12d3-a456-426614174000".into() })
        );
        assert_eq!(parse_database_action(&json!({ "action": "restore", "backupId": "x" })), None);
        assert_eq!(parse_database_action(&json!({ "action": "nope" })), None);
        assert_eq!(parse_database_action(&Value::Null), None);
        assert_eq!(parse_database_action(&json!({ "action": "access" })), None);
        assert_eq!(parse_database_action(&json!({ "action": "access", "allowAny": false, "allowlist": vec!["1.1.1.1"; 51] })), None);
    }

    #[test]
    fn backup_download_names() {
        assert_eq!(backup_day("2026-03-04T05:06:07.089Z"), "2026-03-04-05-06");
        assert_eq!(DatabaseAction::ResetPassword.name().replacen('-', " ", 1), "reset password");
    }
}
