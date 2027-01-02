//! Host capacity and network slots (src/lib/server/capacity.ts).

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::db::Db;
use crate::error::{Error, Result};
use crate::params;
use crate::state::AppState;
use crate::util::{num_of, str_of};

/// Fallback host when `yts_hosts` has no default host (see hosts::pick_default).
pub const DEFAULT_HOST_ID: &str = crate::hosts::LEGACY_HOST_ID;

/// The advisory lock that serialises allocations on one host (other hosts are not blocked).
pub fn capacity_lock_key(host_id: &str) -> String {
    format!("yts-capacity:{host_id}")
}

/// `new CapacityError(message, code)`; code HOST_FULL (default) or NO_NETWORK_SLOT.
pub fn capacity_error(message: &str, code: &str) -> Error {
    Error::coded("CapacityError", code, message)
}

const ALLOCATION_COLUMNS: &str = r#"a.id,a.host_id as "hostId",a.order_id as "orderId",a.instance_id as "instanceId",
            a.plan_code as "planCode",a.ssh_port as "sshPort",host(a.private_ipv4) as "privateIpv4",
            a.status,host(h.public_ipv4) as "publicIpv4""#;

/// Plans that can use the added places of a host (`yts_hosts.paid_slots`): paid servers only.
/// The places after `ssh_port_end` have the ports that follow it and the addresses from .2.
pub fn uses_paid_places(plan_code: &str) -> bool {
    plan_code != "free" && !plan_code.starts_with("db-")
}

/// Reserves resources and a network slot for an order on `host_id`. HOST_FULL / NO_NETWORK_SLOT
/// concern that host only: the order is never moved to another host.
pub async fn reserve_allocation(client: &Db, order_id: &str, plan_code: &str, host_id: &str) -> Result<Value> {
    client.query("select pg_advisory_xact_lock(hashtext($1))", params![capacity_lock_key(host_id)]).await?;
    let existing = client
        .query(
            &format!(
                "select {ALLOCATION_COLUMNS}
     from public.yts_allocations a join public.yts_hosts h on h.id=a.host_id
     where a.order_id=$1 and a.status in ('reserved','active') for update of a"
            ),
            params![order_id],
        )
        .await?;
    if let Some(row) = existing.into_first() {
        return Ok(row);
    }
    let released =
        client.query("select id from public.yts_allocations where order_id=$1 and status='released' for update", params![order_id]).await?.into_first();
    let host = client
        .query(
            r#"select h.id as "hostId",host(h.public_ipv4) as "publicIpv4",h.max_vcpu as "maxVcpu",
            h.max_ram_mb as "maxRamMb",h.max_disk_gb as "maxDiskGb",
            h.ssh_port_start as "portStart",h.ssh_port_end as "portEnd",
            h.ipv4_prefix as prefix,h.ipv4_host_start as "ipStart",
            coalesce((to_jsonb(h)->>'paid_slots')::int,0) as "paidSlots",
            coalesce(o.vcpu,p.vcpu) as "planVcpu",coalesce(o.ram_mb,p.ram_mb) as "planRamMb",
            -- to_jsonb: the order's storage counts once its column exists.
            coalesce(o.disk_gb,p.disk_gb) + coalesce((to_jsonb(o)->>'storage_addon_blocks')::int,0) * 30 as "planDiskGb",
            coalesce(sum(coalesce(ao.vcpu,ap.vcpu)) filter (where a.status in ('reserved','active')),0)::text as "usedVcpu",
            coalesce(sum(coalesce(ao.ram_mb,ap.ram_mb)) filter (where a.status in ('reserved','active')),0)::text as "usedRamMb",
            coalesce(sum(
              coalesce(ao.disk_gb,ap.disk_gb)
              -- Before its server row exists, the storage of an order is read on the order.
              + coalesce(ai.storage_addon_blocks,(to_jsonb(ao)->>'storage_addon_blocks')::int,0) * 30
              + coalesce(ac.gb_added,0)
            ) filter (where a.status in ('reserved','active')),0)::text as "usedDiskGb"
     from public.yts_hosts h
     join public.yts_orders o on o.id=$3
     -- Pool VPS and custom plans use an inactive plan; their order carries the size (vcpu/ram_mb/disk_gb).
     join public.yts_plans p on p.code=$2 and (p.active=true or o.pool_id is not null or o.vcpu is not null)
     left join public.yts_allocations a on a.host_id=h.id and a.status in ('reserved','active')
     left join public.yts_plans ap on ap.code=a.plan_code
     left join public.yts_orders ao on ao.id=a.order_id
     left join public.yts_instances ai on ai.id=a.instance_id
     left join public.yts_storage_addon_changes ac
       on ac.instance_id=a.instance_id and ac.status in ('paid','applying','failed')
     where h.id=$1 and h.enabled=true
     group by h.id,p.code,o.id"#,
            params![host_id, plan_code, order_id],
        )
        .await?
        .into_first()
        .ok_or_else(|| capacity_error("This plan is temporarily unavailable on the selected host", "HOST_FULL"))?;
    if !plan_fits(&host) {
        return Err(capacity_error("The selected host does not currently have enough capacity for this plan", "HOST_FULL"));
    }
    let slot = client
        .query(
            r#"select s.port as "sshPort",
            ($3 || (case when s.port <= $2 then $4 + s.port - $1 else 1 + s.port - $2 end)::text) as "privateIpv4"
     from generate_series($1::int,$2::int + $6::int) as s(port)
     where not exists (
       select 1 from public.yts_allocations a
       where a.host_id=$5 and a.status in ('reserved','active') and a.ssh_port=s.port
     )
     order by s.port
     limit 1"#,
            params![
                host.get("portStart").cloned(),
                host.get("portEnd").cloned(),
                host.get("prefix").cloned(),
                host.get("ipStart").cloned(),
                host.get("hostId").cloned(),
                if uses_paid_places(plan_code) { num_of(&host, "paidSlots") as i64 } else { 0 }
            ],
        )
        .await?
        .into_first()
        .ok_or_else(|| capacity_error("No shared IPv4 port or private address is currently available", "NO_NETWORK_SLOT"))?;
    let returning = r#"returning id,host_id as "hostId",order_id as "orderId",instance_id as "instanceId",
                   plan_code as "planCode",ssh_port as "sshPort",host(private_ipv4) as "privateIpv4",
                   status,$6::text as "publicIpv4""#;
    let result = match released {
        Some(released) => {
            client
                .query(
                    &format!(
                        "update public.yts_allocations
         set host_id=$1,plan_code=$3,ssh_port=$4,private_ipv4=$5::inet,status='reserved',
             instance_id=null,reserved_at=now(),activated_at=null,released_at=null,updated_at=now()
         where id=$2
         {returning}"
                    ),
                    params![
                        host.get("hostId").cloned(),
                        released.get("id").cloned(),
                        plan_code,
                        slot.get("sshPort").cloned(),
                        slot.get("privateIpv4").cloned(),
                        host.get("publicIpv4").cloned()
                    ],
                )
                .await?
        }
        None => {
            client
                .query(
                    &format!(
                        "insert into public.yts_allocations(host_id,order_id,plan_code,ssh_port,private_ipv4)
         values ($1,$2,$3,$4,$5::inet)
         {returning}"
                    ),
                    params![
                        host.get("hostId").cloned(),
                        order_id,
                        plan_code,
                        slot.get("sshPort").cloned(),
                        slot.get("privateIpv4").cloned(),
                        host.get("publicIpv4").cloned()
                    ],
                )
                .await?
        }
    };
    result.into_first().ok_or_else(|| Error::msg("Allocation was not saved"))
}

pub async fn assert_storage_addon_capacity(client: &Db, instance_id: &str, additional_gb: f64) -> Result<()> {
    if additional_gb.fract() != 0.0 || additional_gb <= 0.0 {
        return Err(capacity_error("Invalid storage capacity request", "HOST_FULL"));
    }
    let allocation = client
        .query(
            r#"select host_id as "hostId"
     from public.yts_allocations
     where instance_id=$1 and status='active'
     limit 1"#,
            params![instance_id],
        )
        .await?;
    let host_id = allocation.first().map(|r| str_of(r, "hostId").to_string()).filter(|s| !s.is_empty());
    let Some(host_id) = host_id else {
        return Err(capacity_error("Storage expansion is unavailable because the server allocation is missing", "HOST_FULL"));
    };
    client.query("select pg_advisory_xact_lock(hashtext($1))", params![format!("yts-capacity:{host_id}")]).await?;
    let host = client
        .query(
            r#"select h.max_disk_gb as "maxDiskGb",
            coalesce(sum(
              p.disk_gb
              + coalesce(i.storage_addon_blocks,(to_jsonb(o)->>'storage_addon_blocks')::int,0) * 30
              + coalesce(c.gb_added,0)
            ) filter (where a.status in ('reserved','active')),0)::text as "usedDiskGb"
       from public.yts_hosts h
       left join public.yts_allocations a
         on a.host_id=h.id and a.status in ('reserved','active')
       left join public.yts_plans p on p.code=a.plan_code
       left join public.yts_instances i on i.id=a.instance_id
       left join public.yts_orders o on o.id=a.order_id
       left join public.yts_storage_addon_changes c
         on c.instance_id=a.instance_id and c.status in ('paid','applying','failed')
       where h.id=$1 and h.enabled=true
       group by h.id"#,
            params![&host_id],
        )
        .await?
        .into_first()
        .ok_or_else(|| capacity_error("Storage expansion is temporarily unavailable on this host", "HOST_FULL"))?;
    if num_of(&host, "usedDiskGb") + additional_gb > num_of(&host, "maxDiskGb") {
        return Err(capacity_error("The selected host does not currently have enough storage capacity", "HOST_FULL"));
    }
    Ok(())
}

pub async fn get_order_allocation(client: &Db, order_id: &str, lock: bool) -> Result<Option<Value>> {
    let sql = format!(
        "select {ALLOCATION_COLUMNS}
     from public.yts_allocations a join public.yts_hosts h on h.id=a.host_id
     where a.order_id=$1 {}",
        if lock { "for update of a" } else { "" }
    );
    Ok(client.query(&sql, params![order_id]).await?.into_first())
}

pub async fn attach_allocation(client: &Db, allocation_id: &str, instance_id: &str) -> Result<()> {
    client.query("update public.yts_allocations set instance_id=$1,updated_at=now() where id=$2", params![instance_id, allocation_id]).await?;
    Ok(())
}

pub async fn activate_allocation(client: &Db, order_id: &str) -> Result<()> {
    client
        .query(
            "update public.yts_allocations set status='active',activated_at=coalesce(activated_at,now()),released_at=null,updated_at=now() where order_id=$1",
            params![order_id],
        )
        .await?;
    Ok(())
}

pub async fn release_allocation(client: &Db, order_id: &str) -> Result<()> {
    client
        .query(
            "update public.yts_allocations set status='released',released_at=now(),updated_at=now() where order_id=$1 and status <> 'released'",
            params![order_id],
        )
        .await?;
    Ok(())
}

const HOST_IPV4_SQL: &str = "select host(public_ipv4) as ip from public.yts_hosts where id=$1 and enabled=true";

/// Whether a host row with used*/plan*/max* columns has room for the plan.
pub fn plan_fits(row: &Value) -> bool {
    num_of(row, "usedVcpu") + num_of(row, "planVcpu") <= num_of(row, "maxVcpu")
        && num_of(row, "usedRamMb") + num_of(row, "planRamMb") <= num_of(row, "maxRamMb")
        && num_of(row, "usedDiskGb") + num_of(row, "planDiskGb") <= num_of(row, "maxDiskGb")
}

/// Whether a host row with the slots columns has a free port and address for the plan.
fn has_place(row: &Value) -> bool {
    if uses_paid_places(str_of(row, "planCode")) {
        return num_of(row, "usedSlots") < num_of(row, "totalSlots") + num_of(row, "paidSlots");
    }
    num_of(row, "usedBaseSlots") < num_of(row, "totalSlots")
}

/// Shared public IPv4 of a host, cached for a minute per host.
pub async fn host_public_ipv4(state: &AppState, host_id: &str) -> Result<Option<String>> {
    let key = format!("host-ipv4:{host_id}");
    if let Some((value, until)) = state.caches.lock().unwrap_or_else(|p| p.into_inner()).get(&key).cloned()
        && until > Instant::now()
    {
        return Ok(value.as_str().map(str::to_string));
    }
    let ip = state
        .db
        .query(HOST_IPV4_SQL, params![host_id])
        .await?
        .into_first()
        .and_then(|r| r.get("ip").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string));
    let value = ip.clone().map(Value::String).unwrap_or(Value::Null);
    state.caches.lock().unwrap_or_else(|p| p.into_inner()).insert(key, (value, Instant::now() + Duration::from_secs(60)));
    Ok(ip)
}

/// Shared public IPv4 of the default host (where an order without a chosen host goes).
pub async fn default_host_public_ipv4(state: &AppState) -> Result<Option<String>> {
    let host = crate::hosts::default_host(&state.db).await?;
    host_public_ipv4(state, &host.id).await
}

/// Free capacity of every enabled host for each plan (`GET /api/hosts`): planCode → fits.
pub async fn plans_fit_per_host(state: &AppState, plan_codes: &[String]) -> Result<std::collections::HashMap<String, serde_json::Map<String, Value>>> {
    let rows = state
        .db
        .query(
            r#"with used as (
         select a.host_id,
                coalesce(sum(coalesce(ao.vcpu,ap.vcpu)),0) as vcpu,
                coalesce(sum(coalesce(ao.ram_mb,ap.ram_mb)),0) as ram,
                coalesce(sum(coalesce(ao.disk_gb,ap.disk_gb) + coalesce(ai.storage_addon_blocks,(to_jsonb(ao)->>'storage_addon_blocks')::int,0) * 30
                  + coalesce((select sum(c.gb_added) from public.yts_storage_addon_changes c
                              where c.instance_id=a.instance_id and c.status in ('paid','applying','failed')),0)),0) as disk,
                count(*) as slots,
                count(*) filter (where a.ssh_port <= ah.ssh_port_end) as base_slots
           from public.yts_allocations a
           join public.yts_hosts ah on ah.id=a.host_id
           left join public.yts_plans ap on ap.code=a.plan_code
           left join public.yts_orders ao on ao.id=a.order_id
           left join public.yts_instances ai on ai.id=a.instance_id
          where a.status in ('reserved','active')
          group by a.host_id
       )
       select h.id as "hostId",p.code as "planCode",
              h.max_vcpu as "maxVcpu",h.max_ram_mb as "maxRamMb",h.max_disk_gb as "maxDiskGb",
              p.vcpu as "planVcpu",p.ram_mb as "planRamMb",p.disk_gb as "planDiskGb",
              coalesce(u.vcpu,0)::text as "usedVcpu",coalesce(u.ram,0)::text as "usedRamMb",coalesce(u.disk,0)::text as "usedDiskGb",
              coalesce(u.slots,0)::text as "usedSlots",(h.ssh_port_end-h.ssh_port_start+1) as "totalSlots",
              coalesce(u.base_slots,0)::text as "usedBaseSlots",coalesce((to_jsonb(h)->>'paid_slots')::int,0) as "paidSlots"
         from public.yts_hosts h
         cross join public.yts_plans p
         left join used u on u.host_id=h.id
        where h.enabled=true and p.code = any($1::text[])"#,
            params![crate::db::P::array(plan_codes)],
        )
        .await?;
    let mut out: std::collections::HashMap<String, serde_json::Map<String, Value>> = std::collections::HashMap::new();
    for row in &rows.rows {
        let fits = plan_fits(row) && has_place(row);
        out.entry(str_of(row, "hostId").to_string()).or_default().insert(str_of(row, "planCode").to_string(), serde_json::json!({ "fits": fits }));
    }
    Ok(out)
}

/// The IPv4 of a host inside a transaction, uncached.
pub async fn host_public_ipv4_in(client: &Db, host_id: &str) -> Result<Option<String>> {
    Ok(client
        .query(HOST_IPV4_SQL, params![host_id])
        .await?
        .into_first()
        .and_then(|r| r.get("ip").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn capacity_lock_is_per_host() {
        assert_eq!(capacity_lock_key("host77"), "yts-capacity:host77");
        assert_ne!(capacity_lock_key("host77"), capacity_lock_key(DEFAULT_HOST_ID));
        assert_eq!(capacity_lock_key(DEFAULT_HOST_ID), "yts-capacity:kmerhosting-server-1");
    }

    #[test]
    fn a_plan_fits_only_within_every_limit_of_that_host() {
        let full = json!({ "maxVcpu": 8, "maxRamMb": 16384, "maxDiskGb": 400, "usedVcpu": "8", "usedRamMb": "1024", "usedDiskGb": "40",
                           "planVcpu": 1, "planRamMb": 512, "planDiskGb": 10 });
        assert!(!plan_fits(&full));
        let empty = json!({ "maxVcpu": 8, "maxRamMb": 16384, "maxDiskGb": 400, "usedVcpu": "0", "usedRamMb": "0", "usedDiskGb": "0",
                            "planVcpu": 1, "planRamMb": 512, "planDiskGb": 10 });
        assert!(plan_fits(&empty));
        let exact = json!({ "maxVcpu": 2, "maxRamMb": 1024, "maxDiskGb": 20, "usedVcpu": "1", "usedRamMb": "512", "usedDiskGb": "10",
                            "planVcpu": 1, "planRamMb": 512, "planDiskGb": 10 });
        assert!(plan_fits(&exact));
    }

    #[test]
    fn added_places_are_for_paid_servers_only() {
        let row =
            |plan: &str, used: &str, base: &str| json!({ "planCode": plan, "totalSlots": 153, "paidSlots": 100, "usedSlots": used, "usedBaseSlots": base });
        assert!(has_place(&row("t2g", "153", "153")));
        assert!(has_place(&row("custom-0a1b2c3d", "252", "153")));
        assert!(!has_place(&row("t2g", "253", "153")));
        assert!(!has_place(&row("free", "153", "153")));
        assert!(!has_place(&row("db-pro", "153", "153")));
        assert!(has_place(&row("free", "200", "152")));
    }

    #[test]
    fn allocation_queries_are_scoped_to_the_chosen_host() {
        let src = include_str!("capacity.rs");
        let reserve = &src[src.find("pub async fn reserve_allocation").unwrap()..src.find("pub async fn assert_storage_addon_capacity").unwrap()];
        // Lock, capacity and slots use the host argument, never the legacy constant.
        assert!(reserve.contains("capacity_lock_key(host_id)"));
        assert!(reserve.contains("params![host_id, plan_code, order_id]"));
        assert!(reserve.contains("where a.host_id=$5"));
        assert!(!reserve.contains("DEFAULT_HOST_ID"));
    }
}
