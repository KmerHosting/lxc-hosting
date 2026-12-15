//! Host capacity and network slots (src/lib/server/capacity.ts).

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::db::Db;
use crate::error::{Error, Result};
use crate::params;
use crate::state::AppState;
use crate::util::{num_of, str_of};

pub const DEFAULT_HOST_ID: &str = "kmerhosting-server-1";

/// `new CapacityError(message, code)`; code HOST_FULL (default) or NO_NETWORK_SLOT.
pub fn capacity_error(message: &str, code: &str) -> Error {
    Error::coded("CapacityError", code, message)
}

const ALLOCATION_COLUMNS: &str = r#"a.id,a.host_id as "hostId",a.order_id as "orderId",a.instance_id as "instanceId",
            a.plan_code as "planCode",a.ssh_port as "sshPort",host(a.private_ipv4) as "privateIpv4",
            a.status,host(h.public_ipv4) as "publicIpv4""#;

pub async fn reserve_allocation(client: &Db, order_id: &str, plan_code: &str) -> Result<Value> {
    client.query("select pg_advisory_xact_lock(hashtext($1))", params![format!("yts-capacity:{DEFAULT_HOST_ID}")]).await?;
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
            coalesce(o.vcpu,p.vcpu) as "planVcpu",coalesce(o.ram_mb,p.ram_mb) as "planRamMb",coalesce(o.disk_gb,p.disk_gb) as "planDiskGb",
            coalesce(sum(coalesce(ao.vcpu,ap.vcpu)) filter (where a.status in ('reserved','active')),0)::text as "usedVcpu",
            coalesce(sum(coalesce(ao.ram_mb,ap.ram_mb)) filter (where a.status in ('reserved','active')),0)::text as "usedRamMb",
            coalesce(sum(
              coalesce(ao.disk_gb,ap.disk_gb)
              + coalesce(ai.storage_addon_blocks,0) * 30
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
            params![DEFAULT_HOST_ID, plan_code, order_id],
        )
        .await?
        .into_first()
        .ok_or_else(|| capacity_error("This plan is temporarily unavailable on the selected host", "HOST_FULL"))?;
    if num_of(&host, "usedVcpu") + num_of(&host, "planVcpu") > num_of(&host, "maxVcpu")
        || num_of(&host, "usedRamMb") + num_of(&host, "planRamMb") > num_of(&host, "maxRamMb")
        || num_of(&host, "usedDiskGb") + num_of(&host, "planDiskGb") > num_of(&host, "maxDiskGb")
    {
        return Err(capacity_error("The selected host does not currently have enough capacity for this plan", "HOST_FULL"));
    }
    let slot = client
        .query(
            r#"select s.port as "sshPort",($3 || ($4 + s.port - $1)::text) as "privateIpv4"
     from generate_series($1::int,$2::int) as s(port)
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
                host.get("hostId").cloned()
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
              + coalesce(i.storage_addon_blocks,0) * 30
              + coalesce(c.gb_added,0)
            ) filter (where a.status in ('reserved','active')),0)::text as "usedDiskGb"
       from public.yts_hosts h
       left join public.yts_allocations a
         on a.host_id=h.id and a.status in ('reserved','active')
       left join public.yts_plans p on p.code=a.plan_code
       left join public.yts_instances i on i.id=a.instance_id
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

/// Shared public IPv4 of the host new servers are placed on, cached for a minute.
pub async fn default_host_public_ipv4(state: &AppState) -> Result<Option<String>> {
    if let Some((ip, until)) = state.host_ipv4_cache.lock().unwrap_or_else(|p| p.into_inner()).clone()
        && until > Instant::now()
    {
        return Ok(ip);
    }
    let ip = state
        .db
        .query(HOST_IPV4_SQL, params![DEFAULT_HOST_ID])
        .await?
        .into_first()
        .and_then(|r| r.get("ip").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string));
    *state.host_ipv4_cache.lock().unwrap_or_else(|p| p.into_inner()) = Some((ip.clone(), Instant::now() + Duration::from_secs(60)));
    Ok(ip)
}

/// The same lookup inside a transaction, uncached.
pub async fn default_host_public_ipv4_in(client: &Db) -> Result<Option<String>> {
    Ok(client
        .query(HOST_IPV4_SQL, params![DEFAULT_HOST_ID])
        .await?
        .into_first()
        .and_then(|r| r.get("ip").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)))
}
