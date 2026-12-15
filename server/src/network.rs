//! Network identity of a customer server (src/lib/server/instance-network.ts) and the planning of
//! its UDP and extra public port forwards (src/lib/server/udp-port.ts).
//!
//! The private IPv4 of a server is the address KmerHosting allocated to it (yts_allocations), never
//! the address the server reports: a customer is root inside the server and can put any address on
//! its interfaces. Everything the host does with that address (nginx proxy_pass, the LXD NIC filter)
//! must use the allocation.

use std::net::Ipv4Addr;

use serde_json::Value;

/// `^[a-z_][a-z0-9_]*$`: the only aliases that may be spliced into SQL.
fn alias(name: &str) -> &str {
    let b = name.as_bytes();
    let ok = !b.is_empty() && (b[0].is_ascii_lowercase() || b[0] == b'_') && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_');
    assert!(ok, "Invalid SQL alias: {name}");
    name
}

/// SQL expression for the private IPv4 of the instance row `instance_alias`: the allocated
/// address while reserved or active, NULL once released, `fallback_sql` only for a server that
/// never had an allocation.
pub fn instance_ipv4_sql(instance_alias: &str, fallback_sql: Option<&str>) -> String {
    let i = alias(instance_alias);
    let fallback = fallback_sql.map(str::to_string).unwrap_or_else(|| format!("{i}.ipv4"));
    format!(
        "coalesce(
    (select case when a.status in ('reserved','active') then host(a.private_ipv4) end
       from public.yts_allocations a where a.instance_id={i}.id limit 1),
    case when not exists (select 1 from public.yts_allocations a where a.instance_id={i}.id)
      then {fallback} end)"
    )
}

/// Keys every customer NIC carries (ipv4.address, IPv4/MAC filtering, port isolation). IPv6
/// filtering stays off on purpose (the servers take a SLAAC address).
pub fn isolation_settings(ipv4: &str) -> Vec<(&'static str, String)> {
    vec![
        ("ipv4.address", ipv4.to_string()),
        ("security.ipv4_filtering", "true".into()),
        ("security.mac_filtering", "true".into()),
        ("security.port_isolation", "true".into()),
    ]
}

fn field<'a>(device: Option<&'a Value>, key: &str) -> Option<&'a str> {
    device.and_then(|d| d.get(key)).and_then(Value::as_str)
}

/// key=value pairs still missing on a NIC (empty when it is already isolated).
pub fn missing_isolation_settings(device: Option<&Value>, ipv4: &str) -> Vec<String> {
    isolation_settings(ipv4)
        .into_iter()
        .filter(|(key, value)| field(device, key) != Some(value.as_str()))
        .map(|(key, value)| format!("{key}={value}"))
        .collect()
}

pub fn is_bridged_nic(device: Option<&Value>) -> bool {
    let Some(d) = device else { return false };
    if field(Some(d), "type") != Some("nic") {
        return false;
    }
    field(Some(d), "network").is_some_and(|n| !n.is_empty()) || field(Some(d), "nictype") == Some("bridged")
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    Ok,
    Apply(Vec<String>),
    Skip(String),
}

pub struct IsolationInput<'a> {
    pub allocated_ipv4: &'a str,
    /// LXD status: Running, Stopped, Frozen...
    pub status: Option<&'a str>,
    /// eth0 as LXD sees it with profiles applied (expanded_devices.eth0).
    pub device: Option<&'a Value>,
    /// IPv4 addresses LXD reports on eth0 inside the server.
    pub eth0_ipv4: Vec<String>,
    /// The instance's user.network-config.
    pub network_config: Option<&'a str>,
}

/// Whether the NIC of an existing server can be locked to its allocation without cutting it off.
pub fn plan_instance_isolation(input: &IsolationInput) -> Plan {
    if !is_bridged_nic(input.device) {
        return Plan::Skip("eth0 is not a bridged NIC".into());
    }
    let settings = missing_isolation_settings(input.device, input.allocated_ipv4);
    if settings.is_empty() {
        return Plan::Ok;
    }
    let status = input.status.unwrap_or("").to_lowercase();
    if status == "running" {
        if !input.eth0_ipv4.iter().any(|a| a == input.allocated_ipv4) {
            let reported = if input.eth0_ipv4.is_empty() { "no IPv4".to_string() } else { input.eth0_ipv4.join(", ") };
            return Plan::Skip(format!("eth0 reports {reported}, allocation is {}", input.allocated_ipv4));
        }
        return Plan::Apply(settings);
    }
    if status == "stopped" {
        if !input.network_config.is_some_and(|c| c.contains(&format!("{}/", input.allocated_ipv4))) {
            return Plan::Skip(format!("stopped and its network config does not use {}", input.allocated_ipv4));
        }
        return Plan::Apply(settings);
    }
    Plan::Skip(format!("status {}", input.status.filter(|s| !s.is_empty()).unwrap_or("unknown")))
}

fn is_ipv4(v: Option<&str>) -> bool {
    v.is_some_and(|s| s.parse::<Ipv4Addr>().is_ok())
}

#[derive(Debug, Clone, PartialEq)]
pub enum UdpPortPlan {
    Ok,
    Skip(String),
    Apply { device: String, replace: bool, settings: Vec<String> },
}

/// Every server with an SSH port also gets that port number on UDP, forwarded in NAT mode.
pub fn plan_udp_port(devices: &Value, public_ipv4: Option<&str>) -> UdpPortPlan {
    let empty = serde_json::Map::new();
    let map = devices.as_object().unwrap_or(&empty);
    let ssh = map.iter().find(|(name, d)| {
        name.strip_prefix("ssh").is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
            && d.get("type").and_then(Value::as_str) == Some("proxy")
    });
    // Database servers have no SSH port.
    let Some((ssh, _)) = ssh else { return UdpPortPlan::Skip("no SSH port".into()) };
    let port = &ssh[3..];
    let private_ipv4 = field(map.get("eth0"), "ipv4.address");
    if !is_ipv4(public_ipv4) {
        return UdpPortPlan::Skip("no public IPv4".into());
    }
    if !is_ipv4(private_ipv4) {
        return UdpPortPlan::Skip("no fixed private IPv4".into());
    }
    let (public_ipv4, private_ipv4) = (public_ipv4.unwrap_or(""), private_ipv4.unwrap_or(""));
    let device = format!("udp{port}");
    let listen = format!("udp:{public_ipv4}:{port}");
    let connect = format!("udp:{private_ipv4}:{port}");
    let current = map.get(&device);
    if field(current, "nat") == Some("true") && field(current, "listen") == Some(&listen) && field(current, "connect") == Some(&connect) {
        return UdpPortPlan::Ok;
    }
    UdpPortPlan::Apply { device, replace: current.is_some(), settings: vec!["nat=true".into(), format!("listen={listen}"), format!("connect={connect}")] }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExtraPortsPlan {
    Ok,
    Skip(String),
    Apply { remove: Vec<String>, add: Vec<(String, Vec<String>)> },
}

pub const EXTRA_PORT_DEVICES: [(&str, &str); 2] = [("tcp", "ports-tcp"), ("udp", "ports-udp")];

/// A paid server gets a range of extra public ports on TCP and UDP; a server with no range has
/// these forwards removed.
pub fn plan_extra_ports(devices: &Value, public_ipv4: Option<&str>, range: Option<(i64, i64)>) -> ExtraPortsPlan {
    let empty = serde_json::Map::new();
    let map = devices.as_object().unwrap_or(&empty);
    let present: Vec<String> =
        EXTRA_PORT_DEVICES.iter().filter(|(_, name)| map.get(*name).is_some_and(crate::util::truthy)).map(|(_, name)| name.to_string()).collect();
    let Some((start, end)) = range else {
        return if present.is_empty() { ExtraPortsPlan::Ok } else { ExtraPortsPlan::Apply { remove: present, add: vec![] } };
    };
    let private_ipv4 = field(map.get("eth0"), "ipv4.address");
    if !is_ipv4(public_ipv4) {
        return ExtraPortsPlan::Skip("no public IPv4".into());
    }
    if !is_ipv4(private_ipv4) {
        return ExtraPortsPlan::Skip("no fixed private IPv4".into());
    }
    let (public_ipv4, private_ipv4) = (public_ipv4.unwrap_or(""), private_ipv4.unwrap_or(""));
    let ports = format!("{start}-{end}");
    let mut remove = Vec::new();
    let mut add = Vec::new();
    for (proto, device) in EXTRA_PORT_DEVICES {
        let listen = format!("{proto}:{public_ipv4}:{ports}");
        let connect = format!("{proto}:{private_ipv4}:{ports}");
        let current = map.get(device);
        if field(current, "type") == Some("proxy")
            && field(current, "nat") == Some("true")
            && field(current, "listen") == Some(&listen)
            && field(current, "connect") == Some(&connect)
        {
            continue;
        }
        if current.is_some_and(crate::util::truthy) {
            remove.push(device.to_string());
        }
        add.push((device.to_string(), vec!["nat=true".into(), format!("listen={listen}"), format!("connect={connect}")]));
    }
    if add.is_empty() && remove.is_empty() { ExtraPortsPlan::Ok } else { ExtraPortsPlan::Apply { remove, add } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bridged() -> Value {
        json!({ "type": "nic", "network": "lxdbr0", "name": "eth0" })
    }

    fn with(mut base: Value, extra: &[(&str, String)]) -> Value {
        for (k, v) in extra {
            base[*k] = Value::String(v.clone());
        }
        base
    }

    // tests/network-isolation.test.ts
    #[test]
    fn isolation_settings_pin_the_address_without_ipv6_filtering() {
        let s = isolation_settings("10.241.35.104");
        let keys: Vec<_> = s.iter().map(|(k, _)| *k).collect();
        assert_eq!(keys, ["ipv4.address", "security.ipv4_filtering", "security.mac_filtering", "security.port_isolation"]);
        assert!(!keys.contains(&"security.ipv6_filtering"));
    }

    #[test]
    fn lists_only_missing_keys() {
        let d = with(bridged(), &[("security.mac_filtering", "true".into())]);
        assert_eq!(
            missing_isolation_settings(Some(&d), "10.241.35.9"),
            ["ipv4.address=10.241.35.9", "security.ipv4_filtering=true", "security.port_isolation=true"]
        );
        let full = with(bridged(), &isolation_settings("10.241.35.9"));
        assert!(missing_isolation_settings(Some(&full), "10.241.35.9").is_empty());
        let stale = with(bridged(), &isolation_settings("10.241.35.8"));
        assert_eq!(missing_isolation_settings(Some(&stale), "10.241.35.9"), ["ipv4.address=10.241.35.9"]);
    }

    #[test]
    fn plans_isolation_by_state() {
        let d = bridged();
        let running = |eth0: Vec<&str>| IsolationInput {
            allocated_ipv4: "10.241.35.104",
            status: Some("Running"),
            device: Some(&d),
            eth0_ipv4: eth0.into_iter().map(String::from).collect(),
            network_config: None,
        };
        assert!(matches!(plan_instance_isolation(&running(vec!["10.241.35.104"])), Plan::Apply(_)));
        assert_eq!(plan_instance_isolation(&running(vec!["10.241.35.150"])), Plan::Skip("eth0 reports 10.241.35.150, allocation is 10.241.35.104".into()));
        let stopped = |cfg: Option<&'static str>, status: &'static str| IsolationInput {
            allocated_ipv4: "10.241.35.103",
            status: Some(status),
            device: Some(&d),
            eth0_ipv4: vec![],
            network_config: cfg,
        };
        assert!(matches!(plan_instance_isolation(&stopped(Some("      - 10.241.35.103/24\n"), "Stopped")), Plan::Apply(_)));
        assert!(matches!(plan_instance_isolation(&stopped(Some("      - 10.241.35.13/24\n"), "Stopped")), Plan::Skip(_)));
        assert!(matches!(plan_instance_isolation(&stopped(None, "Stopped")), Plan::Skip(_)));
        assert!(matches!(plan_instance_isolation(&stopped(None, "Frozen")), Plan::Skip(_)));
        let macvlan = json!({ "type": "nic", "nictype": "macvlan" });
        let input = IsolationInput { device: Some(&macvlan), ..stopped(None, "Stopped") };
        assert_eq!(plan_instance_isolation(&input), Plan::Skip("eth0 is not a bridged NIC".into()));
        let isolated = with(bridged(), &isolation_settings("10.241.35.102"));
        let input =
            IsolationInput { allocated_ipv4: "10.241.35.102", status: Some("Frozen"), device: Some(&isolated), eth0_ipv4: vec![], network_config: None };
        assert_eq!(plan_instance_isolation(&input), Plan::Ok);
    }

    #[test]
    fn ipv4_sql_uses_the_allocation() {
        let sql = instance_ipv4_sql("i", None);
        assert!(sql.contains("a.status in ('reserved','active') then host(a.private_ipv4)"));
        assert!(sql.contains("then i.ipv4 end"));
        assert!(instance_ipv4_sql("yts_instances", Some("$3")).contains("then $3 end"));
    }

    #[test]
    #[should_panic]
    fn ipv4_sql_rejects_unsafe_aliases() {
        instance_ipv4_sql("i; drop table x", None);
    }

    // tests/udp-port.test.ts
    #[test]
    fn udp_port_follows_the_ssh_port() {
        let devices = json!({
            "eth0": { "type": "nic", "ipv4.address": "10.241.35.104" },
            "ssh2204": { "type": "proxy", "listen": "tcp:0.0.0.0:2204", "connect": "tcp:127.0.0.1:22" },
        });
        assert_eq!(
            plan_udp_port(&devices, Some("203.0.113.5")),
            UdpPortPlan::Apply {
                device: "udp2204".into(),
                replace: false,
                settings: vec!["nat=true".into(), "listen=udp:203.0.113.5:2204".into(), "connect=udp:10.241.35.104:2204".into()],
            }
        );
        let mut done = devices.clone();
        done["udp2204"] = json!({ "type": "proxy", "nat": "true", "listen": "udp:203.0.113.5:2204", "connect": "udp:10.241.35.104:2204" });
        assert_eq!(plan_udp_port(&done, Some("203.0.113.5")), UdpPortPlan::Ok);
        assert_eq!(plan_udp_port(&json!({ "eth0": {} }), Some("203.0.113.5")), UdpPortPlan::Skip("no SSH port".into()));
        assert_eq!(plan_udp_port(&devices, None), UdpPortPlan::Skip("no public IPv4".into()));
    }

    // tests/extra-ports.test.ts
    #[test]
    fn extra_ports_forward_tcp_and_udp() {
        let devices = json!({ "eth0": { "type": "nic", "ipv4.address": "10.241.35.104" } });
        match plan_extra_ports(&devices, Some("203.0.113.5"), Some((20060, 20064))) {
            ExtraPortsPlan::Apply { remove, add } => {
                assert!(remove.is_empty());
                assert_eq!(add[0].0, "ports-tcp");
                assert_eq!(add[0].1[1], "listen=tcp:203.0.113.5:20060-20064");
                assert_eq!(add[1].1[2], "connect=udp:10.241.35.104:20060-20064");
            }
            other => panic!("{other:?}"),
        }
        let with_ports = json!({ "ports-tcp": { "type": "proxy" }, "eth0": {} });
        assert_eq!(plan_extra_ports(&with_ports, Some("203.0.113.5"), None), ExtraPortsPlan::Apply { remove: vec!["ports-tcp".into()], add: vec![] });
        assert_eq!(plan_extra_ports(&json!({}), None, None), ExtraPortsPlan::Ok);
    }
}
