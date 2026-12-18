//! Web domains and free subdomains of a server (src/lib/server/instance-domains.ts). Shared by
//! the portal route and the internal (API key) route, so both enforce the same validation.

use serde_json::{Value, json};

use crate::db::Db;
use crate::domain_proxy::{
    ProxyInput, assert_domain_dns_ready_live, check_domain_dns_live, is_app_zone_domain, normalize_domain, provision_domain_proxy, remove_domain_proxy,
    update_domain_proxy,
};
use crate::error::{Error, Result};
use crate::instance_access::{Owned, record_instance_event};
use crate::params;
use crate::state::AppState;
use crate::subdomains::reserve_subdomain;
use crate::util::{js_slice, num_of, str_of};
use crate::zod;

/// Free KmerHosting subdomains per server (Domains tab; catalog apps have their own limit).
pub const MAX_FREE_SUBDOMAINS: f64 = 3.0;
const APP_ROUTE_ERROR: &str = "This address belongs to an app from the catalog. Manage it from the Apps tab.";
const ROUTE_COLUMNS: &str = r#"id,instance_id as "instanceId",user_id as "userId",domain,target_port as "targetPort",
  status,certificate_name as "certificateName",error_message as "errorMessage",
  created_at as "createdAt",activated_at as "activatedAt",generated"#;
const ROUTE_COLUMNS_PLAIN: &str = r#"id,instance_id as "instanceId",user_id as "userId",domain,target_port as "targetPort",
                status,certificate_name as "certificateName",error_message as "errorMessage",
                created_at as "createdAt",activated_at as "activatedAt""#;

pub type DomainResult = (u16, Value);

fn err(status: u16, text: impl Into<String>) -> DomainResult {
    (status, json!({ "error": text.into() }))
}

fn error_message(e: &Error) -> String {
    if e.message.is_empty() { "Domain routing failed".into() } else { e.message.clone() }
}

async fn belongs_to_app(state: &AppState, domain_id: &str) -> Result<bool> {
    // pending_domain_id: the new route of an app whose address is being changed.
    match state
        .db
        .query(
            "select 1 from public.yts_instance_apps a
     where a.domain_id=$1 or (to_jsonb(a)->>'pending_domain_id')=$1::text limit 1",
            params![domain_id],
        )
        .await
    {
        Ok(r) => Ok(r.first().is_some()),
        Err(e) if e.code() == "42P01" => Ok(false),
        Err(e) => Err(e.into()),
    }
}

async fn domain_used_by_app(client: &Db, domain: &str) -> Result<bool> {
    // Savepoint: a missing table (migration not applied) must not abort the surrounding transaction.
    client.query("savepoint yts_app_domain_check", params![]).await?;
    match client
        .query(
            "select 1 from public.yts_instance_apps a
       where lower(a.domain)=lower($1) or lower(coalesce(to_jsonb(a)->>'pending_domain',''))=lower($1) limit 1",
            params![domain],
        )
        .await
    {
        Ok(r) => {
            client.query("release savepoint yts_app_domain_check", params![]).await?;
            Ok(r.first().is_some())
        }
        Err(e) => {
            client.query("rollback to savepoint yts_app_domain_check", params![]).await?;
            if e.code() == "42P01" { Ok(false) } else { Err(e.into()) }
        }
    }
}

pub async fn list_domains(state: &AppState, user_id: &str, instance_id: &str) -> Result<Vec<Value>> {
    Ok(state
        .db
        .query(
            &format!(
                "select {ROUTE_COLUMNS}
     from public.yts_instance_domains
     where instance_id=$1 and user_id=$2 order by created_at asc"
            ),
            params![instance_id, user_id],
        )
        .await?
        .rows)
}

fn suspended(instance: &Owned) -> bool {
    matches!(instance.billing_status(), "suspended" | "cancelled")
}

fn networking(instance: &Owned) -> Option<(&str, &str)> {
    Some((instance.opt("ipv4").filter(|s| !s.is_empty())?, instance.opt("sshHost").filter(|s| !s.is_empty())?))
}

/// Certificate and nginx route for a generated subdomain. No DNS check: the zone has a wildcard.
async fn activate_generated_route(state: &AppState, instance: &Owned, route: &Value, target_port: i64) -> Result<DomainResult> {
    let (ipv4, host) = networking(instance).unwrap_or(("", ""));
    let id = str_of(route, "id");
    let domain = str_of(route, "domain");
    let server_host = instance.host(&state.db).await?;
    match provision_domain_proxy(ProxyInput { host: &server_host, id, domain, private_ipv4: ipv4, public_host: host, target_port, aliases: false }).await {
        Ok(cert) => {
            let result = state
                .db
                .query(
                    &format!(
                        "update public.yts_instance_domains
       set status='active',certificate_name=$1,error_message=null,activated_at=now(),updated_at=now()
       where id=$2 returning {ROUTE_COLUMNS}"
                    ),
                    params![cert, id],
                )
                .await?;
            record_instance_event(
                &state.db,
                instance,
                "info",
                &format!("Free subdomain {domain} activated"),
                json!({ "domain": domain, "targetPort": target_port }),
            )
            .await?;
            Ok((201, json!({ "domain": result.first() })))
        }
        Err(e) => {
            let message = js_slice(&error_message(&e), 2000);
            state
                .db
                .query("update public.yts_instance_domains set status='failed',error_message=$1,updated_at=now() where id=$2", params![&message, id])
                .await?;
            let _ = record_instance_event(
                &state.db,
                instance,
                "error",
                &format!("Free subdomain {domain} setup failed"),
                json!({ "domain": domain, "error": message }),
            )
            .await;
            Ok(err(502, message))
        }
    }
}

/// "Use a free KmerHosting subdomain": a generated name with HTTPS to any port.
pub async fn create_free_subdomain(state: &AppState, user_id: &str, instance: &Owned, raw: &Value) -> Result<DomainResult> {
    // freeSubdomainSchema: { free: true, targetPort: coerce int 1..65535 default 80 }
    let parsed = raw.as_object().and_then(|o| {
        if o.get("free") != Some(&Value::Bool(true)) {
            return None;
        }
        zod::coerce_int_range(o.get("targetPort"), Some(80), 1, 65535)
    });
    let Some(target_port) = parsed else { return Ok(err(400, "Enter a valid HTTP port")) };
    if networking(instance).is_none() {
        return Ok(err(409, "Instance networking is not ready"));
    }
    if suspended(instance) {
        return Ok(err(409, "Domain routing is unavailable while this server is suspended"));
    }
    let client = state.db.connect_client().await?;
    client.begin().await?;
    let inner: Result<std::result::Result<Value, DomainResult>> = async {
        client.query("select pg_advisory_xact_lock(hashtext('yts_free_subdomains:' || $1))", params![instance.id()]).await?;
        let counts = client
            .query(
                "select count(*)::text as total,
              count(*) filter (
                where d.generated and not exists (select 1 from public.yts_instance_apps a where a.domain_id=d.id)
              )::text as free
       from public.yts_instance_domains d where d.instance_id=$1",
                params![instance.id()],
            )
            .await?;
        let row = counts.first().cloned().unwrap_or(Value::Null);
        if num_of(&row, "free") >= MAX_FREE_SUBDOMAINS {
            return Ok(Err(err(409, format!("A server can have at most {MAX_FREE_SUBDOMAINS} free KmerHosting subdomains"))));
        }
        if num_of(&row, "total") >= 10.0 {
            return Ok(Err(err(409, "An instance can have at most 10 domains")));
        }
        let domain = reserve_subdomain(state, "domain", Some(instance.id()), Some(&client)).await?;
        let route = client
            .query(
                &format!(
                    "insert into public.yts_instance_domains (instance_id,user_id,domain,target_port,status,generated)
         values ($1,$2,$3,$4,'provisioning',true) returning {ROUTE_COLUMNS}"
                ),
                params![instance.id(), user_id, domain, target_port],
            )
            .await?
            .into_first()
            .unwrap_or(Value::Null);
        Ok(Ok(route))
    }
    .await;
    let route = match inner {
        Ok(Ok(route)) => {
            client.commit().await?;
            route
        }
        Ok(Err(response)) => {
            client.rollback().await;
            return Ok(response);
        }
        Err(e) => {
            client.rollback().await;
            return Err(e);
        }
    };
    drop(client);
    activate_generated_route(state, instance, &route, target_port).await
}

/// domainCheckSchema / domainCreateSchema: `domain` trimmed, 1..253.
fn domain_field(raw: &Value) -> Option<String> {
    let d = raw.as_object()?.get("domain")?.as_str()?.trim();
    let n = zod::len16(d);
    (1..=253).contains(&n).then(|| d.to_string())
}

/// "Check DNS": where the domain points compared with the public IPv4 of the server.
pub async fn check_instance_domain(instance: &Owned, raw: &Value) -> DomainResult {
    let Some(domain) = domain_field(raw) else { return err(400, "Enter a domain") };
    let Some(host) = instance.opt("sshHost").filter(|s| !s.is_empty()) else { return err(409, "Instance networking is not ready") };
    match check_domain_dns_live(&domain, host).await {
        Ok(check) => (200, json!({ "check": check.to_json() })),
        Err(e) => err(400, error_message(&e)),
    }
}

pub async fn create_domain(state: &AppState, user_id: &str, instance: &Owned, raw: &Value) -> Result<DomainResult> {
    if raw.get("free") == Some(&Value::Bool(true)) {
        return create_free_subdomain(state, user_id, instance, raw).await;
    }
    let parsed = domain_field(raw).and_then(|d| Some((d, zod::coerce_int_range(raw.get("targetPort"), Some(80), 1, 65535)?)));
    let Some((raw_domain, target_port)) = parsed else { return Ok(err(400, "Enter a valid domain and HTTP port")) };
    let Some((ipv4, host)) = networking(instance) else { return Ok(err(409, "Instance networking is not ready")) };
    if suspended(instance) {
        return Ok(err(409, "Domain routing is unavailable while this server is suspended"));
    }
    let checked: Result<std::result::Result<String, DomainResult>> = async {
        let domain = normalize_domain(&raw_domain)?;
        if is_app_zone_domain(&domain) {
            // Generated names are never typed in: only a failed free subdomain of this server can be retried.
            let own = state
                .db
                .query(
                    &format!(
                        "select {ROUTE_COLUMNS} from public.yts_instance_domains
         where lower(domain)=lower($1) and instance_id=$2 and user_id=$3 and generated and status='failed'"
                    ),
                    params![&domain, instance.id(), user_id],
                )
                .await?;
            let failed = match own.into_first() {
                Some(f) if !belongs_to_app(state, str_of(&f, "id")).await? => f,
                _ => return Err(Error::msg(format!("{domain} is a generated KmerHosting subdomain. Use the free subdomain option instead."))),
            };
            state
                .db
                .query(
                    "update public.yts_instance_domains set status='provisioning',target_port=$1,error_message=null,updated_at=now() where id=$2",
                    params![target_port, str_of(&failed, "id")],
                )
                .await?;
            let mut route = failed;
            route["status"] = json!("provisioning");
            route["targetPort"] = json!(target_port);
            return Ok(Err(activate_generated_route(state, instance, &route, target_port).await?));
        }
        // Same rule as the "Check DNS" step the customer sees.
        assert_domain_dns_ready_live(&domain, host).await?;
        Ok(Ok(domain))
    }
    .await;
    let domain = match checked {
        Ok(Ok(d)) => d,
        Ok(Err(response)) => return Ok(response),
        Err(e) => return Ok(err(400, error_message(&e))),
    };

    let client = state.db.connect_client().await?;
    client.begin().await?;
    let inner: Result<std::result::Result<Value, DomainResult>> = async {
        client.query("select pg_advisory_xact_lock(hashtext(lower($1)))", params![&domain]).await?;
        let existing = client
            .query(
                &format!("select {ROUTE_COLUMNS_PLAIN}\n         from public.yts_instance_domains where lower(domain)=lower($1) for update"),
                params![&domain],
            )
            .await?;
        let current = existing.into_first();
        // A catalog app holds its domain before its route exists (queued) and while it moves to it.
        if domain_used_by_app(&client, &domain).await? {
            return Ok(Err(err(409, "This domain is already used by an app")));
        }
        if let Some(c) = &current {
            if str_of(c, "userId") != user_id || str_of(c, "instanceId") != instance.id() {
                return Ok(Err(err(409, "This domain is already assigned")));
            }
            if matches!(str_of(c, "status"), "active" | "provisioning" | "deleting") {
                return Ok(Err(err(409, "This domain is already configured")));
            }
            let route = client
                .query(
                    &format!(
                        "update public.yts_instance_domains
           set target_port=$1,status='provisioning',error_message=null,updated_at=now()
           where id=$2
           returning {ROUTE_COLUMNS_PLAIN}"
                    ),
                    params![target_port, str_of(c, "id")],
                )
                .await?;
            return Ok(Ok(route.into_first().unwrap_or(Value::Null)));
        }
        let count = client.query("select count(*)::text as count from public.yts_instance_domains where instance_id=$1", params![instance.id()]).await?;
        if count.first().map(|r| num_of(r, "count")).unwrap_or(0.0) >= 10.0 {
            return Ok(Err(err(409, "An instance can have at most 10 domains")));
        }
        let route = client
            .query(
                &format!(
                    "insert into public.yts_instance_domains (instance_id,user_id,domain,target_port,status)
           values ($1,$2,$3,$4,'provisioning')
           returning {ROUTE_COLUMNS_PLAIN}"
                ),
                params![instance.id(), user_id, &domain, target_port],
            )
            .await?;
        Ok(Ok(route.into_first().unwrap_or(Value::Null)))
    }
    .await;
    let route = match inner {
        Ok(Ok(route)) => {
            client.commit().await?;
            route
        }
        Ok(Err(response)) => {
            client.rollback().await;
            return Ok(response);
        }
        Err(e) => {
            client.rollback().await;
            if e.code() == "23505" {
                return Ok(err(409, "This domain is already assigned"));
            }
            return Err(e);
        }
    };
    drop(client);
    let route_id = str_of(&route, "id");
    let server_host = instance.host(&state.db).await?;
    match provision_domain_proxy(ProxyInput {
        host: &server_host,
        id: route_id,
        domain: &domain,
        private_ipv4: ipv4,
        public_host: host,
        target_port,
        aliases: true,
    })
    .await
    {
        Ok(cert) => {
            let result = state
                .db
                .query(
                    &format!(
                        "update public.yts_instance_domains
         set status='active',certificate_name=$1,error_message=null,activated_at=now(),updated_at=now()
         where id=$2
         returning {ROUTE_COLUMNS_PLAIN}"
                    ),
                    params![cert, route_id],
                )
                .await?;
            record_instance_event(
                &state.db,
                instance,
                "info",
                &format!("Web domain {domain} activated"),
                json!({ "domain": domain, "targetPort": target_port }),
            )
            .await?;
            Ok((201, json!({ "domain": result.first() })))
        }
        Err(e) => {
            let message = js_slice(&error_message(&e), 2000);
            state
                .db
                .query("update public.yts_instance_domains set status='failed',error_message=$1,updated_at=now() where id=$2", params![&message, route_id])
                .await?;
            let _ = record_instance_event(
                &state.db,
                instance,
                "error",
                &format!("Web domain {domain} setup failed"),
                json!({ "domain": domain, "error": message }),
            )
            .await;
            Ok(err(502, message))
        }
    }
}

pub async fn update_domain(state: &AppState, user_id: &str, instance: &Owned, raw: &Value) -> Result<DomainResult> {
    let parsed = raw.as_object().and_then(|o| {
        let id = o.get("id")?.as_str().filter(|s| zod::is_uuid(s))?;
        Some((id.to_string(), zod::coerce_int_range(o.get("targetPort"), None, 1, 65535)?))
    });
    let Some((id, target_port)) = parsed else { return Ok(err(400, "Enter a valid internal port")) };
    let Some((ipv4, host)) = networking(instance) else { return Ok(err(409, "Instance networking is not ready")) };
    if suspended(instance) {
        return Ok(err(409, "Domain routing is unavailable while this server is suspended"));
    }
    let route = state
        .db
        .query(
            &format!("select {ROUTE_COLUMNS_PLAIN}\n       from public.yts_instance_domains\n       where id=$1 and instance_id=$2 and user_id=$3"),
            params![&id, instance.id(), user_id],
        )
        .await?
        .into_first();
    let Some(route) = route.filter(|r| str_of(r, "status") == "active" && r.get("certificateName").and_then(Value::as_str).is_some_and(|c| !c.is_empty()))
    else {
        return Ok(err(404, "Active domain route not found"));
    };
    let route_id = str_of(&route, "id");
    if belongs_to_app(state, route_id).await? {
        return Ok(err(409, APP_ROUTE_ERROR));
    }
    let domain = str_of(&route, "domain");
    let outcome: Result<DomainResult> = async {
        let server_host = instance.host(&state.db).await?;
        update_domain_proxy(&server_host, route_id, domain, ipv4, host, target_port, str_of(&route, "certificateName")).await?;
        let result = state
            .db
            .query(
                &format!("update public.yts_instance_domains set target_port=$1,updated_at=now()\n         where id=$2 returning {ROUTE_COLUMNS_PLAIN}"),
                params![target_port, route_id],
            )
            .await?;
        record_instance_event(
            &state.db,
            instance,
            "info",
            &format!("Web domain {domain} routing updated"),
            json!({ "domain": domain, "targetPort": target_port }),
        )
        .await?;
        Ok((200, json!({ "domain": result.first() })))
    }
    .await;
    Ok(outcome.unwrap_or_else(|e| err(502, error_message(&e))))
}

pub async fn delete_domain(state: &AppState, user_id: &str, instance: &Owned, raw: &Value) -> Result<DomainResult> {
    let Some(id) = raw.as_object().and_then(|o| o.get("id")).and_then(Value::as_str).filter(|s| zod::is_uuid(s)) else {
        return Ok(err(400, "Invalid domain route"));
    };
    if belongs_to_app(state, id).await? {
        return Ok(err(409, APP_ROUTE_ERROR));
    }
    let route = state
        .db
        .query(
            &format!(
                "update public.yts_instance_domains set status='deleting',updated_at=now()
       where id=$1 and instance_id=$2 and user_id=$3
       returning {ROUTE_COLUMNS_PLAIN}"
            ),
            params![id, instance.id(), user_id],
        )
        .await?
        .into_first();
    let Some(route) = route else { return Ok(err(404, "Domain route not found")) };
    let route_id = str_of(&route, "id");
    let domain = str_of(&route, "domain");
    let outcome: Result<()> = async {
        let server_host = instance.host(&state.db).await?;
        remove_domain_proxy(&server_host, route_id, route.get("certificateName").and_then(Value::as_str)).await?;
        state.db.query("delete from public.yts_instance_domains where id=$1", params![route_id]).await?;
        record_instance_event(&state.db, instance, "info", &format!("Web domain {domain} removed"), json!({ "domain": domain })).await?;
        Ok(())
    }
    .await;
    match outcome {
        Ok(()) => Ok((200, json!({ "ok": true }))),
        Err(e) => {
            let message = js_slice(&error_message(&e), 2000);
            state
                .db
                .query("update public.yts_instance_domains set status='failed',error_message=$1,updated_at=now() where id=$2", params![&message, route_id])
                .await?;
            Ok(err(502, message))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coerce_port() {
        assert_eq!(zod::coerce_int_range(None, Some(80), 1, 65535), Some(80));
        assert_eq!(zod::coerce_int_range(Some(&json!("8080")), Some(80), 1, 65535), Some(8080));
        assert_eq!(zod::coerce_int_range(Some(&json!(" 0x50 ")), Some(80), 1, 65535), Some(80));
        assert_eq!(zod::coerce_int_range(Some(&json!(null)), Some(80), 1, 65535), None);
        assert_eq!(zod::coerce_int_range(Some(&json!("")), Some(80), 1, 65535), None);
        assert_eq!(zod::coerce_int_range(Some(&json!(80.5)), Some(80), 1, 65535), None);
        assert_eq!(zod::coerce_int_range(Some(&json!(70000)), Some(80), 1, 65535), None);
        assert_eq!(zod::coerce_int_range(Some(&json!("abc")), Some(80), 1, 65535), None);
        assert_eq!(zod::coerce_int_range(Some(&json!(true)), Some(80), 1, 65535), Some(1));
        assert_eq!(zod::coerce_int_range(None, None, 1, 65535), None);
    }
}
