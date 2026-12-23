//! Source contracts: the checks of the TypeScript tests that read the server's own source
//! (tests/instance-safety, promo-once-per-account, central-account-sync, central-debit-reversal,
//! internal-api, reseller-pools, reinstall-root-disk, network-isolation, session-revocation,
//! renewal-notices),
//! applied to the Rust sources. Each one guards a rule that a careless edit could drop silently.

use std::fs;
use std::path::Path;

fn source(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn has(text: &str, needle: &str, file: &str) {
    assert!(text.contains(needle), "{file} must contain {needle:?}");
}

fn lacks(text: &str, needle: &str, file: &str) {
    assert!(!text.contains(needle), "{file} must not contain {needle:?}");
}

#[test]
fn metrics_inventory_gaps_never_delete_customer_instances_or_billing_state() {
    let metrics = source("src/metrics.rs");
    has(&metrics, "preserving customer record and billing state", "metrics.rs");
    for forbidden in [
        "Instance removed outside YourTinyServer",
        "remove_instance_domain_proxies",
        "set status='deleted',billing_status='cancelled'",
        "set status='released',released_at=now()",
    ] {
        lacks(&metrics, forbidden, "metrics.rs");
    }
}

#[test]
fn promo_preview_and_order_check_one_use_per_account() {
    for file in ["src/routes/account.rs", "src/routes/orders.rs"] {
        let text = source(file);
        has(&text, "promo_discount_micros_for_order($1,'lxc',$2,$3,$4)", file);
        lacks(&text, "promo_discount_micros($1,'lxc',$2)", file);
    }
    let orders = source("src/routes/orders.rs");
    has(&orders, r#"("promo_code_already_used", 409, "You have already used this promo code.")"#, "orders.rs");
    // The redemption itself is still recorded inside the order transaction.
    has(&orders, "promo_record_redemption", "orders.rs");
}

#[test]
fn central_sso_requires_the_mapped_uuid_to_equal_the_kmerhosting_uuid() {
    let auth = source("src/routes/auth.rs");
    for needle in [
        r#""identityProtocol": 2"#,
        "productIdentity",
        "insert into public.yts_users(id,email,full_name,country,email_verified_at,session_version)",
        "set email=$2,full_name=$3,country=$4",
        "existing LXC account is linked to a different central identity",
        "functions/v1/dashboard-sso-exchange",
    ] {
        has(&auth, needle, "routes/auth.rs");
    }
    lacks(&auth, "password_hash", "routes/auth.rs");
    lacks(&auth, "functions/v1/dash-sso-exchange", "routes/auth.rs");
    let credit = source("src/central_credit.rs");
    let credit = credit.split("#[cfg(test)]").next().unwrap_or("");
    has(credit, "functions/v1/dashboard-billing", "central_credit.rs");
    lacks(credit, "functions/v1/dash-billing", "central_credit.rs");
}

#[test]
fn sessions_follow_the_central_account() {
    let session = source("src/session.rs");
    for needle in ["yts_user_id_aliases", "legacy_user_id=$1", r#"user_id as "userId""#, "public.dashboard_account_is_active(id)"] {
        has(&session, needle, "session.rs");
    }
    let account = source("src/routes/account.rs");
    has(&account, "update public.yts_users set credit_balance=$1", "routes/account.rs");
}

#[test]
fn central_debits_of_a_rolled_back_transaction_are_refunded() {
    let billing = source("src/billing.rs");
    for needle in [
        "select txid_current()::text as txid",
        "select txid_status($1::bigint)",
        ":local-rollback",
        ":r:{attempt}",
        "pg_advisory_xact_lock(hashtextextended($1::text, 0))",
    ] {
        has(&billing, needle, "billing.rs");
    }
    has(&source("src/jobs.rs"), r#"retry_count as "retryCount""#, "jobs.rs");
}

#[test]
fn the_internal_api_keeps_its_contract() {
    let internal = source("src/routes/internal.rs");
    for needle in ["domains|upgrade|storage-addon|ssh-keys", "dnsTarget", "maxFreeSubdomains", "reinstall_and_wipe("] {
        has(&internal, needle, "routes/internal.rs");
    }
    // Replayed requests are refused for twice the accepted clock skew (10 minutes).
    has(&internal, "GATEWAY_CLOCK_SKEW_MS: i64 = 300_000", "routes/internal.rs");
    has(&source("src/state.rs"), "ReplayGuard::new(Duration::from_secs(10 * 60), 100_000)", "state.rs");
}

#[test]
fn reseller_pools_bill_nothing_locally_and_stop_cancelled_pools() {
    let pools = source("src/reseller_pools.rs");
    lacks(&pools, "add_ledger_entry", "reseller_pools.rs");
    lacks(&pools, "create_billing_documents", "reseller_pools.rs");
    for needle in [
        "reserve_allocation(&client, &order_id, POOL_VPS_PLAN, &host_id)",
        "queue_provision_job(",
        "on conflict (dash_order_id) do nothing",
        "POOL_VPS_MIN_RAM_MB: i64 = 512",
        r#"POOL_STATUSES: [&str; 3] = ["active", "suspended", "cancelled"]"#,
        "CANCELLED_POOL_DELETE_DAYS: i64 = 30",
        r#""pool_cancelled""#,
        "billing_status='cancelled'",
    ] {
        has(&pools, needle, "reseller_pools.rs");
    }
    let subscriptions = source("src/subscriptions.rs");
    for needle in [
        "(pool_id is not null and billing_status='cancelled' and delete_at <= now())",
        "or (pool_id is null and (",
        "and (i.pool_id is null or (i.billing_status='cancelled' and i.delete_at <= now()))",
    ] {
        has(&subscriptions, needle, "subscriptions.rs");
    }
    let capacity = source("src/capacity.rs");
    for needle in ["coalesce(o.ram_mb,p.ram_mb)", "coalesce(ao.ram_mb,ap.ram_mb)", "(p.active=true or o.pool_id is not null or o.vcpu is not null)"] {
        has(&capacity, needle, "capacity.rs");
    }
}

#[test]
fn reinstall_wipes_through_one_helper_and_one_root_override() {
    let lxd = source("src/lxd.rs");
    let code = lxd.split("#[cfg(test)]").next().unwrap_or("");
    assert_eq!(code.matches(r#""override", name, "root""#).count(), 1, "one root disk override in lxd.rs");
    has(code, "on_rebuilt", "lxd.rs");
    let helper = source("src/instance_reinstall.rs");
    has(&helper, "forget_instance_apps(", "instance_reinstall.rs");
    has(&helper, "remove_instance_domain_proxies(", "instance_reinstall.rs");
    has(&source("src/routes/instances.rs"), "reinstall_and_wipe(", "routes/instances.rs");
}

#[test]
fn private_addresses_come_from_the_allocation() {
    let network = source("src/network.rs");
    has(&network, "when a.status in ('reserved','active') then host(a.private_ipv4) end", "network.rs");
    has(&network, "a.instance_id={i}.id", "network.rs");
    for file in ["src/domain_proxy.rs", "src/instance_access.rs", "src/instance_apps.rs"] {
        let text = source(file);
        has(&text, "instance_ipv4_sql(", file);
        lacks(&text, r#"i.ipv4 as "privateIpv4""#, file);
    }
    has(&source("src/app.rs"), "start_network_isolation_sweep(state)", "app.rs");
}

#[test]
fn every_worker_of_the_typescript_server_is_started() {
    let app = source("src/app.rs");
    for worker in [
        "start_metrics_collector",
        "start_billing_collector",
        "start_email_dispatcher",
        "start_provisioning_worker",
        "start_domain_proxy_collector",
        "start_app_install_worker",
        "start_network_isolation_sweep",
        "start_udp_port_sweep",
        "start_database_worker",
    ] {
        has(&app, &format!("{worker}(state)"), "app.rs");
    }
}

#[test]
fn database_allowlists_never_reach_nftables_unchecked() {
    let databases = source("src/databases.rs");
    // Each stored entry is checked again before it is written into the nftables file.
    has(&databases, "check_entry(e) == Ok(4)", "databases.rs");
    has(&databases, "check_entry(e) == Ok(6)", "databases.rs");
    // Container scripts go on stdin, never through a host shell.
    has(&databases, r#".args(["exec", lxd_name, "--project", LXD_PROJECT, "--", "bash", "-s"])"#, "databases.rs");
}

// tests/renewal-notices: reminders come from the central dash job, not from this billing job;
// a failed renewal is emailed on attempts 1 and 3 only.
#[test]
fn renewal_notices_come_from_the_central_job_and_failures_mail_twice() {
    let subscriptions = source("src/subscriptions.rs");
    lacks(&subscriptions, "'renewal-reminder:'", "subscriptions.rs");
    lacks(&subscriptions, "Upcoming renewal - ", "subscriptions.rs");
    has(&subscriptions, "deletion-reminder:", "subscriptions.rs");
    has(&subscriptions, "let email = (attempt != 2).then(|| Email {\n            template: \"renewal-failed\"", "subscriptions.rs");
    let banner = source("../web/src/components/dashboard/RenewalCreditBanner.tsx");
    has(&banner, "renewalWarningDays(instance.billingMonths)", "RenewalCreditBanner.tsx");
    lacks(&banner, "WINDOW_MS", "RenewalCreditBanner.tsx");
    has(&banner, "raw.signature === shortfall.signature", "RenewalCreditBanner.tsx");
}

// A Free VPS order withdrawn while its server is being created must not end as a running server.
#[test]
fn withdrawn_free_orders_are_checked_before_and_after_provisioning() {
    let jobs = source("src/jobs.rs");
    let worker = &jobs[jobs.find("pub async fn process_provisioning_jobs").unwrap()..];
    let provision = worker.find("provision_order(state").unwrap();
    let complete = worker.find("complete_job(state").unwrap();
    let check = "free_order_withdrawn(state, &job.order_id).await?";
    assert!(worker[..provision].contains(check), "jobs.rs must check before creating the server");
    assert!(worker[provision..complete].contains(check), "jobs.rs must check again before activating the order");
}

// period_start is written from a date with milliseconds; billing_cycle_started_at has microseconds.
// Compared as they are they never match, and the monthly traffic quota is never applied.
#[test]
fn the_traffic_quota_reads_the_period_at_the_precision_it_was_written() {
    let metrics = source("src/metrics.rs");
    has(&metrics, "t.period_start=date_trunc('milliseconds', i.billing_cycle_started_at)", "metrics.rs");
    lacks(&metrics, "t.period_start=i.billing_cycle_started_at", "metrics.rs");
}

// The LXD list may be older than a deletion that just finished: a deleted server stays deleted.
#[test]
fn status_sync_never_revives_a_deleted_server() {
    for file in ["src/metrics.rs", "src/reconcile.rs"] {
        has(&source(file), "where i.id=$4 and i.status <> 'deleted' and (i.status is distinct from $1", file);
    }
}

// With LXD's 1 MiB burst, tc refuses a police rate under about 31 kbit/s and the limit is not applied.
#[test]
fn the_quota_rate_is_one_the_kernel_accepts() {
    let lxd = source("src/lxd.rs");
    let rate = lxd.split("const QUOTA_RATE: &str = \"").nth(1).and_then(|r| r.split("kbit").next()).and_then(|r| r.parse::<u32>().ok());
    assert!(rate.is_some_and(|r| r >= 32), "QUOTA_RATE must be at least 32kbit");
    lacks(&lxd, "=1kbit", "lxd.rs");
}

/// A host that does not answer must never read as "this server does not exist": the deletion paths
/// would mark the server deleted and give its address and ports to someone else.
#[test]
fn deletions_never_ignore_a_failed_host_lookup() {
    for (name, source, function) in [
        ("subscriptions.rs", include_str!("../src/subscriptions.rs"), "async fn execute_lifecycle_action"),
        ("reseller_pools.rs", include_str!("../src/reseller_pools.rs"), "pub async fn delete_pool_instance"),
        ("lxd.rs", include_str!("../src/lxd.rs"), "pub async fn provision_order"),
        ("lxd.rs", include_str!("../src/lxd.rs"), "async fn prepare_provisioning"),
    ] {
        let start = source.find(function).unwrap_or_else(|| panic!("{function} not found in {name}"));
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").unwrap_or(body.len())];
        let lookup = body.find("get_lxd_instance(").unwrap_or_else(|| panic!("no lookup in {function}"));
        let line = body[lookup..].lines().next().unwrap_or("");
        assert!(line.contains(".await?"), "{name} {function}: {line}");
    }
}

/// The DB trigger yts_guard_instance_billing_cancellation refuses active -> cancelled unless the
/// transaction says it is explicit; without it an expired server would run unpaid for ever.
#[test]
fn ending_a_server_tells_the_database_guard() {
    for source in [include_str!("../src/subscriptions.rs"), include_str!("../src/reseller_pools.rs")] {
        let update = source.find("set billing_status='cancelled'").expect("cancellation update");
        let before = &source[..update];
        let flag = before.rfind("set_config('yts.explicit_instance_delete','on',true)").expect("guard flag");
        assert!(update - flag < 400, "the guard flag must be set just before the cancellation");
    }
}
