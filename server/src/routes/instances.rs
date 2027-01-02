//! /api/instances and /api/instances/:id/* (src/routes/api.instances*.ts).

use std::collections::HashMap;

use axum::extract::{Path, State};
use serde_json::{Value, json};

use crate::billing::{DocumentsInput, LedgerInput, add_ledger_entry, create_billing_documents};
use crate::capacity::reserve_allocation;
use crate::central_credit::with_shortfall;
use crate::error::Error;
use crate::http::{ApiResult, Req, error, json as respond, ok};
use crate::instance_access::{Owned, customer_instance_events, get_owned_instance, parse_event_paging, record_instance_event};
use crate::lxd;
use crate::network::instance_ipv4_sql;
use crate::reconcile::reconcile_lxd_inventory;
use crate::state::AppState;
use crate::util::{num_of, str_of, truthy};
use crate::{auth, customer_text, params, same_origin, snapshot_space, system_images};

const PAGING_ERROR: &str = "limit must be 1-100 and before must be an event id";

fn billing_blocked(instance: &Owned) -> bool {
    matches!(instance.billing_status(), "suspended" | "cancelled")
}

async fn owned_or_404(state: &AppState, user_id: &str, id: &str) -> Result<Result<Owned, axum::response::Response>, Error> {
    Ok(get_owned_instance(&state.db, user_id, id).await?.ok_or_else(|| error(404, "Instance not found")))
}

macro_rules! owned {
    ($state:expr, $user:expr, $id:expr) => {
        match owned_or_404(&$state, &$user.id, &$id).await? {
            Ok(instance) => {
                crate::free_usage::record_owner_use(&$state, &$user, &instance).await;
                instance
            }
            Err(response) => return Ok(response),
        }
    };
}

pub async fn list(State(state): State<AppState>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    reconcile_lxd_inventory(&state, Some(&user.id), true).await?;
    let result = state
        .db
        .query(
            &format!(
                r#"select i.id, i.hostname, i.plan_code as "planCode", p.name as "planName",
                  -- A Free VPS stopped because it was not used is a stopped server, not a suspended one.
                  case when i.billing_status='cancelled' or (i.billing_status='suspended' and i.plan_code<>'free') then 'suspended' else i.status end as status,
                  i.billing_status as "billingStatus", i.auto_renew as "autoRenew", i.cancel_at as "cancelAt",
                  i.billing_months as "billingMonths", i.managed,
                  i.storage_addon_blocks as "storageAddonBlocks", {} as "backupMonthlyPrice",
                  i.grace_ends_at as "graceEndsAt", i.delete_at as "deleteAt",
                  {} as ipv4, i.ipv6, i.ssh_host as "sshHost", i.ssh_port as "sshPort",
                  i.region, i.distribution, i.root_password as "rootPassword",
                  i.created_at as "createdAt", i.renews_at as "renewsAt",
                  round(p.price * case when i.managed then 1.20 else 1 end, 2) as price,
                  p.vcpu, p.ram_mb as "ramMb", p.disk_gb as "diskGb",
                  coalesce(p.traffic_quota_gb::numeric/1000, p.traffic_tb)::float8 as "trafficTb", p.snapshots,
                  coalesce(i.host_id, o.host_id) as "hostId",
                  (select h.name from public.yts_hosts h where h.id=coalesce(i.host_id, o.host_id)) as "hostName",
                  (select to_jsonb(h)->>'country_code' from public.yts_hosts h where h.id=coalesce(i.host_id, o.host_id)) as "hostCountry",
                  (select to_jsonb(h)->>'continent_code' from public.yts_hosts h where h.id=coalesce(i.host_id, o.host_id)) as "hostContinent"
           from public.yts_instances i
           join public.yts_plans p on p.code = i.plan_code
           left join public.yts_orders o on o.id = i.order_id
           -- Databases (db-* plans) have their own page and API.
           -- Reseller pool VPS are managed from the dash Reseller view (billed through the pool).
           where i.user_id = $1 and i.status <> 'deleted' and i.plan_code not like 'db-%' and i.pool_id is null
           order by i.created_at desc"#,
                crate::server_backups::monthly_sql("i", "p"),
                instance_ipv4_sql("i", None)
            ),
            params![&user.id],
        )
        .await?;
    // Paid orders whose server does not exist yet: without them the list looks empty right after a
    // purchase, and customers order again.
    let pending = state
        .db
        .query(
            r#"select o.id, o.hostname, o.plan_code as "planCode", p.name as "planName", 'deploying' as status,
                  o.region, o.distribution, o.created_at as "createdAt", o.managed,
                  round(p.price * case when o.managed then 1.20 else 1 end, 2) as price,
                  (select to_jsonb(h)->>'country_code' from public.yts_hosts h where h.id=o.host_id) as "hostCountry",
                  (select to_jsonb(h)->>'continent_code' from public.yts_hosts h where h.id=o.host_id) as "hostContinent"
           from public.yts_orders o
           join public.yts_plans p on p.code=o.plan_code
           where o.user_id=$1 and o.pool_id is null and o.plan_code not like 'db-%'
             and o.status in ('paid','provisioning') and o.created_at > now() - interval '24 hours'
             and not exists (select 1 from public.yts_instances i where i.order_id=o.id)
           order by o.created_at desc"#,
            params![&user.id],
        )
        .await?;
    Ok(ok(json!({ "instances": result.rows, "pending": pending.rows })))
}

/// The status of the container, or the stored one when there is no container to read.
fn runtime_status<'a>(runtime: Option<&Value>, stored: &'a str) -> &'a str {
    match runtime {
        Some(runtime) => lxd::status_of(runtime),
        None => stored,
    }
}

pub async fn detail(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let Some((limit, before)) = parse_event_paging(&req.query()) else {
        return Ok(error(400, PAGING_ERROR));
    };
    reconcile_lxd_inventory(&state, Some(&user.id), true).await?;
    let mut instance = owned!(state, user, id);
    let host = instance.host(&state.db).await?;
    // No container yet while the server is being created, none when its creation failed, and none
    // known when the host does not answer. The server is still the customer's: the page shows it
    // with its stored status, never "Not Found".
    let runtime = match lxd::shared_lxd_instances(&host).await {
        Ok(list) => list.iter().find(|i| i.get("name").and_then(Value::as_str) == Some(instance.lxd_name())).cloned(),
        Err(e) => {
            tracing::warn!("Unable to read {} on its host: {e}", instance.lxd_name());
            None
        }
    };
    if let Some(runtime) = runtime.as_ref().filter(|_| !state.is_instance_operation_active(instance.id())) {
        let status = lxd::status_of(runtime);
        let (ipv4, ipv6) = lxd::get_lxd_addresses(Some(runtime));
        let obj = instance.0.as_object_mut().expect("row");
        obj.insert("status".into(), json!(status));
        obj.insert("ipv6".into(), json!(ipv6));
        // ipv4 stays the allocated address: the server can put any address on its interfaces.
        let ipv4_sql = instance_ipv4_sql("i", Some("$2"));
        let updated = state
            .db
            .query(
                &format!(
                    "update public.yts_instances i set status=$1, ipv4={ipv4_sql}, ipv6=$3, updated_at=now()
             where i.id=$4 and (i.status is distinct from $1 or i.ipv4 is distinct from {ipv4_sql} or i.ipv6 is distinct from $3)
             returning i.ipv4"
                ),
                params![status, ipv4, ipv6.clone(), instance.id()],
            )
            .await?;
        if let Some(row) = updated.first() {
            let v = row.get("ipv4").cloned().unwrap_or(Value::Null);
            if !v.is_null() {
                instance.0.as_object_mut().expect("row").insert("ipv4".into(), v);
            }
        }
    }
    let lxd_name = instance.lxd_name().to_string();
    let snapshots = async { lxd::list_instance_snapshots(&host, &lxd_name).await.unwrap_or_default() };
    let events = customer_instance_events(&state.db, instance.id(), limit, before.as_deref());
    let traffic = state.db.query(
        r#"select period_start as "periodStart",period_end as "periodEnd",rx_bytes as "rxBytes",
                    tx_bytes as "txBytes",quota_bytes as "quotaBytes",blocked_at as "blockedAt"
             from public.yts_instance_traffic_monthly
             where instance_id=$1 and period_start=$2
             limit 1"#,
        params![instance.id(), &instance.v("billingCycleStartedAt")],
    );
    let domains = state.db.query(
        r#"select id,domain,target_port as "targetPort",status,certificate_name as "certificateName",
                    error_message as "errorMessage",created_at as "createdAt",activated_at as "activatedAt"
             from public.yts_instance_domains where instance_id=$1 and user_id=$2 order by created_at asc"#,
        params![instance.id(), &user.id],
    );
    let apps = async { crate::instance_apps::list_instance_apps(&state, instance.id()).await.unwrap_or_default() };
    // Separate so the page keeps working before the app catalog migration is applied.
    let kinds = async {
        state
            .db
            .query(
                r#"select d.id,d.generated,exists(select 1 from public.yts_instance_apps a
                     where a.domain_id=d.id or (to_jsonb(a)->>'pending_domain_id')=d.id::text) as "appOwned"
             from public.yts_instance_domains d where d.instance_id=$1"#,
                params![instance.id()],
            )
            .await
            .map(|r| r.rows)
            .unwrap_or_default()
    };
    let (snapshots, events, traffic, domains, apps, kinds) = tokio::join!(snapshots, events, traffic, domains, apps, kinds);
    let (events, traffic, domains) = (events?, traffic?, domains?);
    let flags: HashMap<String, Value> = kinds.into_iter().map(|r| (crate::util::js_string(r.get("id")), r)).collect();
    let extra_ports = crate::catalog::extra_port_range(Some(instance.plan_code()), instance.i("sshPort"), instance.i("sshPortStart"));
    let ram_mb = instance.n("ramMb");
    let runtime_status = runtime_status(runtime.as_ref(), str_of(&instance.0, "status")).to_string();
    let state_of = |path: &str| runtime.as_ref().and_then(|r| r.pointer(path)).map(crate::util::number_or_zero).filter(|n| *n != 0.0);
    let domains: Vec<Value> = domains
        .rows
        .into_iter()
        .map(|d| {
            let flag = flags.get(&crate::util::js_string(d.get("id")));
            let generated = flag.and_then(|f| f.get("generated")).is_some_and(truthy);
            let app_owned = flag.and_then(|f| f.get("appOwned")).is_some_and(truthy);
            let mut d = super::spread(d, json!({ "generated": generated, "appOwned": app_owned }));
            customer_text::hide_internal_error(&mut d, customer_text::DOMAIN_FAILED);
            d
        })
        .collect();
    let traffic = traffic.into_first().unwrap_or_else(|| {
        json!({
            "periodStart": instance.v("billingCycleStartedAt"),
            "periodEnd": instance.v("renewsAt"),
            "rxBytes": 0,
            "txBytes": 0,
            "quotaBytes": crate::util::num(instance.n("trafficTb") * 1_000_000_000_000.0),
            "blockedAt": null,
        })
    });
    let rescue = crate::rescue::page_info(&state, &instance).await;
    let mut page = json!({
        "instance": super::spread(instance.0.clone(), json!({ "extraPorts": extra_ports })),
        "runtime": {
            "status": runtime_status,
            "cpuUsageNs": crate::util::num(state_of("/state/cpu/usage").unwrap_or(0.0)),
            "memoryUsed": crate::util::num(state_of("/state/memory/usage").unwrap_or(0.0)),
            "memoryTotal": crate::util::num(state_of("/state/memory/total").unwrap_or(ram_mb * 1024.0 * 1024.0)),
            "processes": crate::util::num(state_of("/state/processes").unwrap_or(0.0)),
        },
        "snapshots": snapshots.into_iter().collect::<Vec<_>>(),
        "events": events["events"],
        "eventsHasMore": events["hasMore"],
        "eventsNextBefore": events["nextBefore"],
        "domains": domains,
        "apps": apps,
        "traffic": traffic,
    });
    if let Some(rescue) = rescue {
        page["rescue"] = rescue;
    }
    Ok(ok(page))
}

const ACTIONS: [&str; 4] = ["start", "restart", "freeze", "stop"];

fn allowed_states(action: &str) -> &'static [&'static str] {
    match action {
        "start" => &["stopped", "frozen"],
        "restart" | "freeze" => &["running"],
        _ => &["running", "frozen"],
    }
}

pub async fn action(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let body = req.json_or_empty();
    let Some(action) = body.get("action").and_then(Value::as_str).filter(|a| ACTIONS.contains(a)) else {
        return Ok(error(400, "Unsupported instance action"));
    };
    let instance = owned!(state, user, id);
    let host = instance.host(&state.db).await?;
    // Start also works on a Free VPS stopped because it was not used.
    let free_start = action == "start" && instance.plan_code() == "free";
    if billing_blocked(&instance) && !free_start {
        return Ok(error(409, "Renew or reactivate billing before controlling this instance"));
    }
    let Some(_guard) = state.instance_operation(instance.id()) else {
        return Ok(error(409, state.busy_text(instance.id())));
    };
    if free_start && crate::free_usage::renew_use(&state.db, instance.id()).await?.is_none() {
        return Ok(error(409, crate::free_usage::TOO_LATE));
    }
    let result: Result<axum::response::Response, Error> = async {
        let Some(runtime) = lxd::reachable_instance(&host, instance.lxd_name()).await else {
            return Ok(error(503, customer_text::NOT_RESPONDING));
        };
        let current = lxd::status_of(&runtime);
        if !allowed_states(action).contains(&current) {
            return Ok(error(409, &format!("Cannot {action} an instance that is {current}")));
        }
        lxd::perform_instance_action(&host, instance.lxd_name(), action).await?;
        // The action is done: a slow answer here is not a failure.
        let next = lxd::reachable_instance(&host, instance.lxd_name()).await;
        let status = next.as_ref().map(lxd::status_of).unwrap_or(current);
        state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![status, instance.id()]).await?;
        record_instance_event(&state.db, &instance, "info", &format!("Instance {action} completed"), json!({ "action": action, "status": status })).await?;
        Ok(ok(json!({ "ok": true, "status": status })))
    }
    .await;
    match result {
        Ok(r) => Ok(r),
        Err(e) => {
            record_instance_event(&state.db, &instance, "error", &format!("Instance {action} failed"), json!({ "action": action, "error": e.message })).await?;
            Ok(error(502, &format!("Unable to {action} instance")))
        }
    }
}

/// POST starts rescue mode, DELETE leaves it. 404 while the option is off.
pub async fn rescue_start(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    rescue(state, id, req, true).await
}

pub async fn rescue_leave(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    rescue(state, id, req, false).await
}

async fn rescue(state: AppState, id: String, req: Req, start: bool) -> ApiResult {
    if !state.rescue.enabled() {
        return Ok(error(404, "Not found"));
    }
    let user = auth!(state, req);
    same_origin!(state, req);
    let instance = owned!(state, user, id);
    let result = if start { crate::rescue::start(&state, instance).await? } else { crate::rescue::leave(&state, instance).await? };
    Ok(match result {
        Ok(rescue) => respond(202, json!({ "ok": true, "rescue": rescue })),
        Err((status, text)) => error(status, text),
    })
}

pub async fn terminal_ticket(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let instance = owned!(state, user, id);
    if billing_blocked(&instance) {
        return Ok(error(409, "Renew or reactivate billing before opening the terminal"));
    }
    // In rescue mode the terminal opens the temporary system.
    let container = match crate::rescue::terminal_target(&state, &instance).await? {
        Ok(name) => name,
        Err(text) => return Ok(error(409, text)),
    };
    // No body (or no user) opens the terminal as root.
    let text = req.text();
    let Ok(body) = serde_json::from_str::<Value>(if text.is_empty() { "{}" } else { &text }) else {
        return Ok(error(400, "Invalid request body"));
    };
    let user_value = body.get("user").filter(|u| truthy(u)).cloned().unwrap_or_else(|| json!("root"));
    let Some(linux_user) = user_value.as_str().filter(|u| crate::terminal_ticket::is_linux_user_name(u)) else {
        return Ok(error(400, "Invalid user name"));
    };
    if linux_user != "root" {
        let host = instance.host(&state.db).await?;
        match crate::linux_users::list_linux_users(&host, &container).await {
            Ok(users) if users.iter().any(|u| u == linux_user) => {}
            Ok(_) => return Ok(error(404, "This user does not exist on the server")),
            Err(e) => {
                tracing::error!("Linux user lookup failed: {e}");
                return Ok(error(502, "Unable to read the users of this server"));
            }
        }
    }
    let as_user = (linux_user != "root").then_some(linux_user);
    let issued: Result<String, Error> = async {
        let secret = state.config.terminal_secret.as_deref().filter(|s| !s.is_empty());
        let (token, payload) = crate::terminal_ticket::create_terminal_ticket(secret, &user.id, instance.id(), &container, as_user).map_err(Error::msg)?;
        state
            .db
            .query(
                "insert into public.yts_terminal_tickets (nonce, user_id, instance_id, lxd_name, expires_at)
             values ($1,$2,$3,$4,to_timestamp($5))",
                params![&payload.nonce, &payload.user_id, &payload.instance_id, &payload.lxd_name, payload.exp],
            )
            .await?;
        let metadata = if linux_user == "root" { json!({}) } else { json!({ "linuxUser": linux_user }) };
        record_instance_event(&state.db, &instance, "info", "Web terminal ticket issued", metadata).await?;
        Ok(token)
    }
    .await;
    match issued {
        Ok(token) => Ok(ok(json!({ "ticket": token, "expiresIn": 60 }))),
        Err(e) => {
            tracing::error!("Terminal ticket creation failed: {e}");
            Ok(error(503, "Terminal service is not configured"))
        }
    }
}

pub async fn events(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let Some((limit, before)) = parse_event_paging(&req.query()) else {
        return Ok(error(400, PAGING_ERROR));
    };
    let instance = owned!(state, user, id);
    Ok(ok(customer_instance_events(&state.db, instance.id(), limit, before.as_deref()).await?))
}

pub async fn metrics(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let instance = owned!(state, user, id);
    let requested = req.param("range").filter(|r| !r.is_empty()).unwrap_or_else(|| "24h".into());
    // Samples are only retained for 24 hours, so every range is a window inside that.
    let minutes = match requested.as_str() {
        "1h" => 60,
        "6h" => 360,
        "24h" => 1440,
        _ => return Ok(error(400, "Range must be 1h, 6h or 24h")),
    };
    let metrics = crate::page_cache::metrics(&state.db, instance.id(), minutes).await?;
    Ok(ok(json!({ "range": requested, "metrics": metrics })))
}

pub async fn reinstall(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let body = req.json_or_empty();
    let distribution = body.get("distribution").and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
    if distribution.is_empty() || !crate::catalog::is_supported_distribution(&distribution) {
        return Ok(error(400, "Unsupported Linux distribution"));
    }
    let instance = owned!(state, user, id);
    let host = instance.host(&state.db).await?;
    if !matches!(instance.billing_status(), "active" | "cancellation_scheduled") {
        return Ok(error(409, "Renew the instance before reinstalling its operating system"));
    }
    let Some(guard) = state.instance_operation(instance.id()) else {
        return Ok(error(409, state.busy_text(instance.id())));
    };
    if system_images::is_unavailable(&distribution) {
        return Ok(error(409, customer_text::SYSTEM_UNAVAILABLE));
    }
    if lxd::reachable_instance(&host, instance.lxd_name()).await.is_none() {
        return Ok(error(503, customer_text::NOT_RESPONDING));
    }
    let started: Result<Option<String>, Error> = async {
        let key = match instance.order_id() {
            Some(order_id) => state
                .db
                .query(
                    r#"select ssh_public_key as "sshPublicKey"
                 from public.yts_orders where id=$1 and user_id=$2 limit 1"#,
                    params![order_id, instance.user_id()],
                )
                .await?
                .into_first()
                .and_then(|r| r.get("sshPublicKey").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)),
            None => None,
        };
        state.db.query("update public.yts_instances set status='deploying', updated_at=now() where id=$1", params![instance.id()]).await?;
        record_instance_event(
            &state.db,
            &instance,
            "warning",
            "Operating system reinstall started",
            json!({ "from": instance.v("distribution"), "to": distribution, "reinstall": "started" }),
        )
        .await?;
        Ok(key)
    }
    .await;
    let Ok(ssh_public_key) = started else {
        return Ok(error(502, "Unable to start operating system reinstall"));
    };
    let task_state = state.clone();
    let task_distribution = distribution.clone();
    tokio::spawn(async move {
        let _guard = guard;
        crate::instance_reinstall::reinstall_and_wipe(&task_state, &instance, &task_distribution, ssh_public_key.as_deref(), "dashboard").await;
    });
    Ok(respond(202, json!({ "ok": true, "status": "deploying", "distribution": distribution })))
}

pub async fn retry_provisioning(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let instance = get_owned_instance(&state.db, &user.id, &id).await?;
    let Some((instance, order_id)) = instance.and_then(|i| i.order_id().map(str::to_string).map(|o| (i, o))) else {
        return Ok(error(404, "Failed provisioning order not found"));
    };
    let client = state.db.connect_client().await?;
    let result: Result<(), Error> = async {
        client.begin().await?;
        let row = client
            .query(
                r#"select o.status,o.amount,o.plan_code as "planCode",p.name as "planName",o.hostname,
              o.billing_snapshot as "billingSnapshot",o.retry_count as "retryCount",o.compensated_at as "compensatedAt",
              coalesce(o.host_id,$3) as "hostId",
              coalesce((to_jsonb(o)->>'storage_addon_blocks')::int,0) as "storageBlocks",
              coalesce((to_jsonb(o)->>'backups')::boolean,false) as "backups"
       from public.yts_orders o join public.yts_plans p on p.code=o.plan_code
       where o.id=$1 and o.user_id=$2 and o.pool_id is null for update of o"#,
                params![&order_id, &user.id, crate::hosts::LEGACY_HOST_ID],
            )
            .await?
            .into_first();
        let Some(row) = row.filter(|r| matches!(str_of(r, "status"), "failed" | "refunded")) else {
            return Err(Error::msg("NOT_RETRYABLE"));
        };
        // A refunded custom order frees its offer; retrying too could make two servers from one offer.
        if crate::catalog::is_custom_plan(Some(str_of(&row, "planCode"))) {
            return Err(Error::msg("CUSTOM_REORDER"));
        }
        // Same host as the first attempt: an order never moves.
        reserve_allocation(&client, &order_id, str_of(&row, "planCode"), str_of(&row, "hostId")).await?;
        let attempt = num_of(&row, "retryCount") as i64 + 1;
        // The amount of the order holds its storage, and the new server gets that storage again.
        let amount = num_of(&row, "amount");
        let storage = format!(
            "{}{}",
            crate::storage_addons::storage_suffix(num_of(&row, "storageBlocks") as i64),
            crate::server_backups::order_suffix(row.get("backups").is_some_and(truthy))
        );
        if row.get("compensatedAt").is_some_and(truthy) && amount > 0.0 {
            add_ledger_entry(
                &state,
                Some(&client),
                &LedgerInput {
                    user_id: user.id.clone(),
                    order_id: Some(order_id.clone()),
                    kind: "server_purchase".into(),
                    description: format!("{} provisioning retry{storage}", str_of(&row, "planName")),
                    amount: -amount,
                    idempotency_key: Some(format!("retry-charge:{order_id}:{attempt}")),
                    ..Default::default()
                },
            )
            .await?;
            create_billing_documents(
                &state,
                Some(&client),
                &DocumentsInput {
                    user_id: user.id.clone(),
                    order_id: Some(order_id.clone()),
                    amount,
                    description: format!("{} provisioning retry - {}{storage}", str_of(&row, "planName"), str_of(&row, "hostname")),
                    billing_snapshot: row.get("billingSnapshot").cloned(),
                    metadata: Some(json!({ "retry": attempt })),
                    idempotency_key: Some(format!("retry-documents:{order_id}:{attempt}")),
                    ..Default::default()
                },
            )
            .await?;
        }
        client
            .query(
                "update public.yts_orders set status='paid',compensated_at=null,provisioning_error=null,retry_count=$1,updated_at=now() where id=$2",
                params![attempt, &order_id],
            )
            .await?;
        client.query("update public.yts_instances set status='deploying',updated_at=now() where id=$1", params![instance.id()]).await?;
        crate::jobs::queue_provision_job(&client, &order_id, true).await?;
        client.commit().await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => Ok(respond(202, json!({ "ok": true, "status": "deploying" }))),
        Err(e) => {
            client.rollback().await;
            drop(client);
            if e.message == "INSUFFICIENT_CREDIT" {
                let body = json!({ "error": "Not enough credit. Add credit to continue.", "needsTopup": true });
                return Ok(respond(402, with_shortfall(&state, &user.id, &e, body).await));
            }
            if e.is("CapacityError") {
                return Ok(error(409, &e.message));
            }
            Ok(match e.message.as_str() {
                "CUSTOM_REORDER" => error(409, "Order your custom plan again from the KmerHosting dashboard."),
                "NOT_RETRYABLE" => error(409, "Automatic provisioning is still running or the order is not retryable"),
                _ => {
                    tracing::error!("Provisioning retry failed: {e}");
                    error(500, "Unable to retry provisioning")
                }
            })
        }
    }
}

pub async fn root_password(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    same_origin!(state, req);
    let body = req.json_or_null();
    let parsed = (|| {
        let obj = crate::zod::object(&body)?;
        let password = crate::zod::string(obj.get("password"))?;
        crate::zod::min_len(password, 10)?;
        crate::zod::max_len(password, 128)?;
        if password.contains('\n') || password.contains('\r') {
            return Err("Invalid password".to_string());
        }
        Ok(password.to_string())
    })();
    let password = match parsed {
        Ok(p) => p,
        Err(message) => return Ok(error(400, if message.is_empty() { "Use at least 10 characters" } else { &message })),
    };
    let instance = owned!(state, user, id);
    let host = instance.host(&state.db).await?;
    if billing_blocked(&instance) {
        return Ok(error(409, "Renew the server before changing its root password"));
    }
    let Some(_guard) = state.instance_operation(instance.id()) else {
        return Ok(error(409, state.busy_text(instance.id())));
    };
    let result: Result<axum::response::Response, Error> = async {
        let runtime = lxd::get_lxd_instance(&host, instance.lxd_name()).await?;
        if runtime.as_ref().map(lxd::status_of) != Some("running") {
            return Ok(error(409, "Start the instance before changing its root password"));
        }
        lxd::change_instance_root_password(&host, instance.lxd_name(), &password).await?;
        record_instance_event(&state.db, &instance, "warning", "Root password changed from customer portal", json!({})).await?;
        Ok(ok(json!({ "ok": true })))
    }
    .await;
    Ok(result.unwrap_or_else(|e| {
        tracing::error!("Root password rotation failed: {e}");
        error(502, "Unable to change the root password")
    }))
}

fn is_snapshot_name(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=48).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

pub async fn snapshots_list(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let instance = owned!(state, user, id);
    let host = instance.host(&state.db).await?;
    let snapshots = lxd::list_instance_snapshots(&host, instance.lxd_name()).await?;
    Ok(ok(json!({ "snapshots": snapshots, "limit": instance.v("snapshots") })))
}

pub async fn snapshots_create(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let instance = owned!(state, user, id);
    let host = instance.host(&state.db).await?;
    if billing_blocked(&instance) {
        return Ok(error(409, "Renew or reactivate billing before changing snapshots"));
    }
    same_origin!(state, req);
    let body = req.json_or_empty();
    let name = body.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
    if !is_snapshot_name(&name) {
        return Ok(error(400, "Use 1-48 lowercase letters, numbers, or hyphens"));
    }
    let Some(_guard) = state.instance_operation(instance.id()) else {
        return Ok(error(409, state.busy_text(instance.id())));
    };
    let snapshots = lxd::list_instance_snapshots(&host, instance.lxd_name()).await?;
    if snapshots.iter().any(|s| s.get("name").and_then(Value::as_str) == Some(name.as_str())) {
        return Ok(error(409, "A snapshot with this name already exists"));
    }
    let limit = instance.n("snapshots");
    if snapshots.len() as f64 >= limit {
        return Ok(error(409, &format!("Snapshot limit reached ({})", crate::util::js_string(Some(&instance.v("snapshots"))))));
    }
    if !snapshot_space::has_room(&state.db, &host, &instance).await? {
        return Ok(error(409, snapshot_space::NO_ROOM));
    }
    lxd::create_instance_snapshot(&host, instance.lxd_name(), &name).await?;
    record_instance_event(&state.db, &instance, "info", "Snapshot created", json!({ "snapshot": name })).await?;
    Ok(respond(201, json!({ "ok": true, "name": name })))
}

fn snapshot_name_of(body: &Value) -> Option<String> {
    body.get("name").and_then(Value::as_str).filter(|n| is_snapshot_name(n)).map(str::to_string)
}

pub async fn snapshots_restore(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let instance = owned!(state, user, id);
    let host = instance.host(&state.db).await?;
    if billing_blocked(&instance) {
        return Ok(error(409, "Renew or reactivate billing before changing snapshots"));
    }
    same_origin!(state, req);
    let Some(name) = snapshot_name_of(&req.json_or_empty()) else {
        return Ok(error(400, "Invalid snapshot name"));
    };
    let Some(guard) = state.instance_operation(instance.id()) else {
        return Ok(error(409, state.busy_text(instance.id())));
    };
    let Ok(snapshots) = lxd::list_instance_snapshots(&host, instance.lxd_name()).await else {
        return Ok(error(502, "Unable to inspect snapshots"));
    };
    if !snapshots.iter().any(|s| s.get("name").and_then(Value::as_str) == Some(name.as_str())) {
        return Ok(error(404, "Snapshot not found"));
    }
    state.db.query("update public.yts_instances set status='deploying', updated_at=now() where id=$1", params![instance.id()]).await?;
    record_instance_event(&state.db, &instance, "warning", "Snapshot restore started", json!({ "snapshot": name })).await?;
    let task_state = state.clone();
    let task_name = name.clone();
    tokio::spawn(async move {
        let _guard = guard;
        let state = task_state;
        match lxd::restore_instance_snapshot(&state, &host, instance.lxd_name(), &task_name).await {
            Ok(status) => {
                let done = async {
                    state.db.query("update public.yts_instances set status=$1, updated_at=now() where id=$2", params![status, instance.id()]).await?;
                    record_instance_event(&state.db, &instance, "warning", "Snapshot restored", json!({ "snapshot": task_name, "status": status })).await
                }
                .await;
                if let Err(e) = done {
                    fail_restore(&state, &instance, &task_name, &e.message).await;
                }
            }
            Err(e) => fail_restore(&state, &instance, &task_name, &e.message).await,
        }
    });
    Ok(respond(202, json!({ "ok": true, "name": name, "status": "deploying" })))
}

async fn fail_restore(state: &AppState, instance: &Owned, snapshot: &str, message: &str) {
    let _ = state.db.query("update public.yts_instances set status='failed', updated_at=now() where id=$1", params![instance.id()]).await;
    let _ = record_instance_event(&state.db, instance, "error", "Snapshot restore failed", json!({ "snapshot": snapshot, "error": message })).await;
}

pub async fn snapshots_delete(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let user = auth!(state, req);
    let instance = owned!(state, user, id);
    let host = instance.host(&state.db).await?;
    if billing_blocked(&instance) {
        return Ok(error(409, "Renew or reactivate billing before changing snapshots"));
    }
    same_origin!(state, req);
    let Some(name) = snapshot_name_of(&req.json_or_empty()) else {
        return Ok(error(400, "Invalid snapshot name"));
    };
    let Some(_guard) = state.instance_operation(instance.id()) else {
        return Ok(error(409, state.busy_text(instance.id())));
    };
    let snapshots = lxd::list_instance_snapshots(&host, instance.lxd_name()).await?;
    if !snapshots.iter().any(|s| s.get("name").and_then(Value::as_str) == Some(name.as_str())) {
        return Ok(error(404, "Snapshot not found"));
    }
    lxd::delete_instance_snapshot(&host, instance.lxd_name(), &name).await?;
    record_instance_event(&state.db, &instance, "info", "Snapshot deleted", json!({ "snapshot": name })).await?;
    Ok(ok(json!({ "ok": true })))
}

fn status_failure(e: Error, kind: &str, fallback: &str, log: &str) -> axum::response::Response {
    match e.status {
        Some(status) if e.is(kind) => error(status, &e.message),
        _ => {
            tracing::error!("{log}: {e}");
            error(502, fallback)
        }
    }
}

async fn usable_for_users(state: &AppState, req: &Req, id: &str, mutating: bool) -> Result<Result<Owned, axum::response::Response>, Error> {
    let user = match crate::session::require_session(state, req).await {
        Ok(u) => u,
        Err(r) => return Ok(Err(r)),
    };
    if mutating && let Some(r) = crate::instance_access::assert_same_origin(state, req) {
        return Ok(Err(r));
    }
    let Some(instance) = get_owned_instance(&state.db, &user.id, id).await? else {
        return Ok(Err(error(404, "Instance not found")));
    };
    if billing_blocked(&instance) {
        return Ok(Err(error(409, "Renew or reactivate billing before managing users")));
    }
    if instance.status() != "running" {
        return Ok(Err(error(409, "The instance must be running to manage users")));
    }
    Ok(Ok(instance))
}

pub async fn linux_users_list(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = match usable_for_users(&state, &req, &id, false).await? {
        Ok(i) => i,
        Err(r) => return Ok(r),
    };
    let host = instance.host(&state.db).await?;
    Ok(match crate::linux_users::list_linux_users(&host, instance.lxd_name()).await {
        Ok(users) => ok(json!({ "users": crate::linux_users::users_json(&users) })),
        Err(e) => status_failure(e, "LinuxUserError", "Unable to manage the users of this server", "Linux user management failed"),
    })
}

pub async fn linux_users_create(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = match usable_for_users(&state, &req, &id, true).await? {
        Ok(i) => i,
        Err(r) => return Ok(r),
    };
    let body = req.json_or_null();
    Ok(match crate::linux_users::create_linux_user(&state, &instance, body.get("name")).await {
        Ok(name) => respond(201, json!({ "user": { "name": name } })),
        Err(e) => status_failure(e, "LinuxUserError", "Unable to manage the users of this server", "Linux user management failed"),
    })
}

async fn owned_for_keys(state: &AppState, req: &Req, id: &str, mutating: bool) -> Result<Result<Owned, axum::response::Response>, Error> {
    if mutating && let Some(r) = crate::instance_access::assert_same_origin(state, req) {
        return Ok(Err(r));
    }
    let user = match crate::session::require_session(state, req).await {
        Ok(u) => u,
        Err(r) => return Ok(Err(r)),
    };
    owned_or_404(state, &user.id, id).await
}

const SSH_FALLBACK: &str = "Unable to manage SSH keys";

pub async fn ssh_keys_list(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = match owned_for_keys(&state, &req, &id, false).await? {
        Ok(i) => i,
        Err(r) => return Ok(r),
    };
    let host = instance.host(&state.db).await?;
    Ok(match crate::ssh_keys::list_ssh_keys(&host, &instance).await {
        Ok(keys) => ok(json!({ "keys": keys, "limit": crate::ssh_keys::MAX_SSH_KEYS })),
        Err(e) => status_failure(e, "SshKeyError", SSH_FALLBACK, "SSH key management failed"),
    })
}

pub async fn ssh_keys_add(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = match owned_for_keys(&state, &req, &id, true).await? {
        Ok(i) => i,
        Err(r) => return Ok(r),
    };
    let body = req.json_or_empty();
    Ok(match crate::ssh_keys::add_ssh_key(&state, &instance, body.get("publicKey")).await {
        Ok(key) => respond(201, json!({ "key": key })),
        Err(e) => status_failure(e, "SshKeyError", SSH_FALLBACK, "SSH key management failed"),
    })
}

pub async fn ssh_keys_remove(State(state): State<AppState>, Path(id): Path<String>, req: Req) -> ApiResult {
    let instance = match owned_for_keys(&state, &req, &id, true).await? {
        Ok(i) => i,
        Err(r) => return Ok(r),
    };
    let body = req.json_or_empty();
    Ok(match crate::ssh_keys::remove_ssh_key(&state, &instance, body.get("fingerprint")).await {
        Ok(()) => ok(json!({ "ok": true })),
        Err(e) => status_failure(e, "SshKeyError", SSH_FALLBACK, "SSH key management failed"),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_server_without_a_container_keeps_its_stored_status() {
        assert_eq!(super::runtime_status(None, "deploying"), "deploying");
        assert_eq!(super::runtime_status(None, "failed"), "failed");
        assert_eq!(super::runtime_status(Some(&serde_json::json!({ "status": "Running" })), "deploying"), "running");
    }

    #[test]
    fn snapshot_names() {
        assert!(super::is_snapshot_name("daily-1"));
        assert!(super::is_snapshot_name("0"));
        assert!(!super::is_snapshot_name("-x"));
        assert!(!super::is_snapshot_name("A"));
        assert!(!super::is_snapshot_name(&"a".repeat(49)));
    }
}
