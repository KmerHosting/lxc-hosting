//! Ownership checks and instance events (src/lib/server/instance-access.ts).

use serde_json::{Value, json};

use crate::db::Database;
use crate::error::Result;
use crate::http::Req;
use crate::network::instance_ipv4_sql;
use crate::params;
use crate::state::AppState;

/// SQL condition: nothing has been paid for this server yet (a Free VPS, or a free promo offer
/// that has not been billed).
pub fn free_server_sql(i: &str) -> String {
    format!(
        "({i}.plan_code='free' or (
     coalesce((select fo.free_grant from public.yts_orders fo where fo.id={i}.order_id),false)
     and not exists (select 1 from public.yts_billing_documents fd where fd.order_id={i}.order_id and fd.amount>0)))"
    )
}

/// A server row as getOwnedInstance returns it (the JSON object, keys as in the TypeScript type).
#[derive(Debug, Clone)]
pub struct Owned(pub Value);

impl Owned {
    pub fn s(&self, key: &str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or("")
    }
    pub fn opt(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }
    pub fn n(&self, key: &str) -> f64 {
        crate::util::num_of(&self.0, key)
    }
    pub fn i(&self, key: &str) -> Option<i64> {
        self.0.get(key).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
    }
    pub fn b(&self, key: &str) -> bool {
        self.0.get(key).is_some_and(crate::util::truthy)
    }
    pub fn v(&self, key: &str) -> Value {
        self.0.get(key).cloned().unwrap_or(Value::Null)
    }
    pub fn id(&self) -> &str {
        self.s("id")
    }
    pub fn user_id(&self) -> &str {
        self.s("userId")
    }
    pub fn order_id(&self) -> Option<&str> {
        self.opt("orderId")
    }
    pub fn lxd_name(&self) -> &str {
        self.s("lxdName")
    }
    pub fn status(&self) -> &str {
        self.s("status")
    }
    pub fn billing_status(&self) -> &str {
        self.s("billingStatus")
    }
    pub fn plan_code(&self) -> &str {
        self.s("planCode")
    }
    pub fn pool_id(&self) -> Option<&str> {
        self.opt("poolId")
    }
    /// The LXD host of the server (rows written before multi-host: the first host).
    pub fn host_id(&self) -> &str {
        self.opt("hostId").filter(|s| !s.is_empty()).unwrap_or(crate::hosts::LEGACY_HOST_ID)
    }
    /// The host the server's commands run on. A row read without `hostId` (another query) is
    /// looked up by its id, never guessed.
    pub async fn host(&self, db: &Database) -> Result<crate::hosts::HostRef> {
        match self.opt("hostId").filter(|s| !s.is_empty()) {
            Some(id) => crate::hosts::get(db, id).await,
            None => crate::hosts::for_instance_id(db, self.id()).await,
        }
    }
}

pub fn owned_instance_sql() -> String {
    format!(
        r#"select i.id, i.user_id as "userId", i.order_id as "orderId", i.lxd_name as "lxdName",
            i.hostname, i.status, i.plan_code as "planCode", p.name as "planName",
            p.snapshots, coalesce(o.vcpu, p.vcpu) as vcpu, coalesce(o.ram_mb, p.ram_mb) as "ramMb", coalesce(o.disk_gb, p.disk_gb) as "diskGb",
            i.storage_addon_blocks as "storageAddonBlocks", {} as "backupMonthlyPrice", coalesce(p.traffic_quota_gb::numeric/1000, p.traffic_tb)::float8 as "trafficTb", 200 as "bandwidthMbit", p.price::float8 as "planPrice",
            i.ssh_host as "sshHost", i.ssh_port as "sshPort",
            (select min(h.ssh_port_start) from public.yts_hosts h where host(h.public_ipv4) = i.ssh_host) as "sshPortStart", {} as ipv4, i.ipv6,
            i.region, i.distribution,
            -- A suspended or cancelled pool blocks its VPS like a suspended or cancelled server.
            case when rp.status in ('suspended','cancelled') then rp.status else i.billing_status end as "billingStatus",
            i.billing_cycle_started_at as "billingCycleStartedAt",
            i.billing_months as "billingMonths", i.managed,
            i.auto_renew as "autoRenew", {} as "freeUpgrade",
            i.cancellation_requested_at as "cancellationRequestedAt",
            i.cancel_at as "cancelAt", i.grace_ends_at as "graceEndsAt",
            i.suspended_at as "suspendedAt", i.delete_at as "deleteAt",
            i.renewal_attempts as "renewalAttempts",
            i.created_at as "createdAt", i.renews_at as "renewsAt", i.last_used_at as "lastUsedAt",
            o.status as "orderStatus",case when o.provisioning_error is not null then 'The server could not be created.' end as "provisioningError",
            o.compensated_at as "compensatedAt",i.traffic_status as "trafficStatus",i.pool_id as "poolId",
            coalesce(i.host_id, o.host_id) as "hostId",
            (select h.name from public.yts_hosts h where h.id=coalesce(i.host_id, o.host_id)) as "hostName",
            (select to_jsonb(h)->>'country_code' from public.yts_hosts h where h.id=coalesce(i.host_id, o.host_id)) as "hostCountry",
            (select to_jsonb(h)->>'continent_code' from public.yts_hosts h where h.id=coalesce(i.host_id, o.host_id)) as "hostContinent"
     from public.yts_instances i
     join public.yts_plans p on p.code = i.plan_code
     left join public.yts_orders o on o.id=i.order_id
     left join public.reseller_pools rp on rp.id=i.pool_id
     where i.id = $1 and i.user_id = $2 and i.status <> 'deleted'
     limit 1"#,
        crate::server_backups::monthly_sql("i", "p"),
        instance_ipv4_sql("i", None),
        free_server_sql("i")
    )
}

/// The server, only when it belongs to `user_id` and is not deleted.
pub async fn get_owned_instance(db: &Database, user_id: &str, instance_id: &str) -> Result<Option<Owned>> {
    Ok(db.query(&owned_instance_sql(), params![instance_id, user_id]).await?.into_first().map(Owned))
}

pub async fn record_instance_event(db: &Database, instance: &Owned, level: &str, message: &str, metadata: Value) -> Result<()> {
    db.query(
        "insert into public.yts_events (user_id, order_id, instance_id, level, message, metadata)
     values ($1, $2, $3, $4, $5, $6)",
        params![instance.user_id(), instance.order_id(), instance.id(), level, message, crate::db::P::json(&metadata)],
    )
    .await?;
    Ok(())
}

/// 403 "Invalid request origin" when an Origin header names another site.
pub fn assert_same_origin(state: &AppState, req: &Req) -> Option<axum::response::Response> {
    let origin = req.header("origin")?;
    let request_origin = req.origin();
    let allowed = [Some(request_origin.as_str()), state.config.public_origin.as_deref(), state.config.app_url.as_deref()];
    if allowed.iter().flatten().any(|a| !a.is_empty() && *a == origin) {
        return None;
    }
    Some(crate::http::error(403, "Invalid request origin"))
}

pub const EVENTS_DEFAULT_LIMIT: i64 = 20;
pub const EVENTS_MAX_LIMIT: i64 = 100;

/// ?limit=&before= ; None on invalid input.
pub fn parse_event_paging(query: &[(String, String)]) -> Option<(i64, Option<String>)> {
    let get = |k: &str| query.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
    let limit = match get("limit") {
        None => EVENTS_DEFAULT_LIMIT as f64,
        Some(raw) => crate::util::to_number(&Value::String(raw)),
    };
    if limit.fract() != 0.0 || !(1.0..=EVENTS_MAX_LIMIT as f64).contains(&limit) {
        return None;
    }
    let before = get("before");
    if let Some(b) = &before
        && (!(1..=18).contains(&b.len()) || !b.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some((limit as i64, before))
}

/// The activity history as its owner reads it (`list_instance_events` without private details).
pub async fn customer_instance_events(db: &Database, instance_id: &str, limit: i64, before: Option<&str>) -> Result<Value> {
    let mut page = list_instance_events(db, instance_id, limit, before).await?;
    if let Some(events) = page.get_mut("events").and_then(Value::as_array_mut) {
        for event in events.iter_mut() {
            *event = crate::customer_text::public_event(event.take());
        }
    }
    Ok(page)
}

/// Newest-first page of events, keyed by id so equal timestamps never skip rows. With the details
/// kept for administrators: customers get `customer_instance_events`.
pub async fn list_instance_events(db: &Database, instance_id: &str, limit: i64, before: Option<&str>) -> Result<Value> {
    // The first page is what an open server page asks for at every refresh.
    let rows = match before {
        None => crate::page_cache::latest_events(db, instance_id, limit + 1).await?,
        Some(before) => {
            db.query(
                r#"select id, level, message, metadata, created_at as "createdAt"
     from public.yts_events
     where instance_id=$1 and id < $2::bigint
     order by id desc limit $3"#,
                params![instance_id, before, limit + 1],
            )
            .await?
            .rows
        }
    };
    let has_more = rows.len() as i64 > limit;
    let events: Vec<Value> = rows.into_iter().take(limit as usize).collect();
    let next_before = if has_more { events.last().map(|e| crate::util::js_string(e.get("id"))) } else { None };
    Ok(json!({ "events": events, "hasMore": has_more, "nextBefore": next_before }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn event_paging() {
        assert_eq!(parse_event_paging(&q(&[])), Some((20, None)));
        assert_eq!(parse_event_paging(&q(&[("limit", "100"), ("before", "123")])), Some((100, Some("123".into()))));
        assert_eq!(parse_event_paging(&q(&[("limit", "0")])), None);
        assert_eq!(parse_event_paging(&q(&[("limit", "101")])), None);
        assert_eq!(parse_event_paging(&q(&[("limit", "2.5")])), None);
        assert_eq!(parse_event_paging(&q(&[("limit", "abc")])), None);
        assert_eq!(parse_event_paging(&q(&[("before", "1; drop")])), None);
        assert_eq!(parse_event_paging(&q(&[("before", "1234567890123456789")])), None);
        assert_eq!(parse_event_paging(&q(&[("limit", "")])), None);
    }
}
