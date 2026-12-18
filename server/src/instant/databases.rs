//! Databases attached to a project: PostgreSQL, MySQL (MariaDB), MongoDB or Redis, each in its own
//! unprivileged container `khd-<slug>-<engine>` next to the project. App and build containers use
//! port isolation (they cannot reach each other); database containers do not, so apps reach them,
//! protected by a random 36-character password. ACL allow rules (app IP → database IP:port) are
//! kept too for routed traffic. Credentials are random, stored encrypted, and injected into the
//! project's environment at its next deploy (DATABASE_URL, MONGODB_URI, REDIS_URL...).

use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::hosts::{self, HostRef};
use crate::params;
use crate::state::AppState;
use crate::util::{opt_str, str_of};

use super::engine::{delete_container, disk_bytes, lxc, sh, write_file};
use super::{BASE_IMAGE, crypto};

pub const ENGINES: [&str; 4] = ["postgres", "mysql", "mongodb", "redis"];
const ACL: &str = "kh-instant";

pub fn port(engine: &str) -> u16 {
    match engine {
        "postgres" => 5432,
        "mysql" => 3306,
        "mongodb" => 27017,
        _ => 6379,
    }
}

pub fn container_name(slug: &str, engine: &str) -> String {
    let short = match engine {
        "postgres" => "pg",
        "mysql" => "my",
        "mongodb" => "mg",
        _ => "rd",
    };
    format!("khd-{slug}-{short}")
}

/// The environment variables a database gives to its project.
pub fn env_for(engine: &str, ip: &str, password: &str) -> Vec<(String, String)> {
    let p = port(engine);
    let v = |k: &str, val: String| (k.to_string(), val);
    match engine {
        "postgres" => vec![
            v("DATABASE_URL", format!("postgresql://app:{password}@{ip}:{p}/app")),
            v("POSTGRES_URL", format!("postgresql://app:{password}@{ip}:{p}/app")),
            v("PGHOST", ip.into()),
            v("PGPORT", p.to_string()),
            v("PGUSER", "app".into()),
            v("PGPASSWORD", password.into()),
            v("PGDATABASE", "app".into()),
        ],
        "mysql" => vec![
            v("DATABASE_URL", format!("mysql://app:{password}@{ip}:{p}/app")),
            v("MYSQL_URL", format!("mysql://app:{password}@{ip}:{p}/app")),
            v("DB_CONNECTION", "mysql".into()),
            v("DB_HOST", ip.into()),
            v("DB_PORT", p.to_string()),
            v("DB_DATABASE", "app".into()),
            v("DB_USERNAME", "app".into()),
            v("DB_PASSWORD", password.into()),
        ],
        "mongodb" => vec![
            v("MONGODB_URI", format!("mongodb://app:{password}@{ip}:{p}/app?authSource=app")),
            v("MONGO_URL", format!("mongodb://app:{password}@{ip}:{p}/app?authSource=app")),
        ],
        _ => vec![
            v("REDIS_URL", format!("redis://:{password}@{ip}:{p}")),
            v("REDIS_HOST", ip.into()),
            v("REDIS_PORT", p.to_string()),
            v("REDIS_PASSWORD", password.into()),
        ],
    }
}

fn rule_description(db_id: &str, app_ip: &str) -> String {
    format!("khi-{}-{}", db_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>(), app_ip.replace('.', "-"))
}

async fn add_rules(host: &HostRef, db_id: &str, db_ip: &str, engine: &str, app_ip: &str) -> Result<()> {
    let d = rule_description(db_id, app_ip);
    let p = port(engine).to_string();
    for dir in ["egress", "ingress"] {
        let _ = lxc(host, crate::args!["network", "acl", "rule", "remove", ACL, dir, format!("description={d}")], 30_000).await;
        lxc(
            host,
            crate::args![
                "network",
                "acl",
                "rule",
                "add",
                ACL,
                dir,
                "action=allow",
                format!("source={app_ip}"),
                format!("destination={db_ip}"),
                "protocol=tcp",
                format!("destination_port={p}"),
                format!("description={d}")
            ],
            30_000,
        )
        .await?;
    }
    Ok(())
}

async fn remove_rules(host: &HostRef, db_id: &str, app_ip: &str) {
    let d = rule_description(db_id, app_ip);
    for dir in ["egress", "ingress"] {
        let _ = lxc(host, crate::args!["network", "acl", "rule", "remove", ACL, dir, format!("description={d}")], 30_000).await;
    }
}

async fn project_dbs(state: &AppState, project_id: &str) -> Result<Vec<Value>> {
    Ok(state
        .db
        .query(
            r#"select id,engine,container,private_ipv4 as "privateIpv4",status from public.instant_databases where project_id=$1 and status in ('creating','ready')"#,
            params![project_id],
        )
        .await?
        .rows)
}

/// Lets the project's (new) app container reach its databases.
pub async fn allow_app(state: &AppState, host: &HostRef, project_id: &str, app_ip: &str) -> Result<()> {
    for db in project_dbs(state, project_id).await? {
        if let Some(db_ip) = opt_str(&db, "privateIpv4") {
            add_rules(host, str_of(&db, "id"), &db_ip, str_of(&db, "engine"), app_ip).await?;
        }
    }
    Ok(())
}

pub async fn revoke_app(host: &HostRef, project_id: &str, app_ip: &str) -> Result<()> {
    let _ = project_id;
    // Rule descriptions carry the app IP: list the ACL and remove every rule of that IP.
    let out = lxc(host, crate::args!["network", "acl", "show", ACL], 30_000).await?;
    let suffix = format!("-{}", app_ip.replace('.', "-"));
    let mut seen = std::collections::HashSet::new();
    for line in out.lines() {
        if let Some(d) = line.trim().strip_prefix("description: ")
            && d.starts_with("khi-")
            && d.ends_with(&suffix)
            && seen.insert(d.to_string())
        {
            for dir in ["egress", "ingress"] {
                let _ = lxc(host, crate::args!["network", "acl", "rule", "remove", ACL, dir, format!("description={d}")], 30_000).await;
            }
        }
    }
    Ok(())
}

/// Shell run as root inside the new database container: `sh -c SETUP sh <engine>`, the password
/// is in /root/kh-db-password (written through stdin).
const SETUP: &str = r#"set -e
pw="$(cat /root/kh-db-password)"
case "$1" in
postgres)
  apk add --no-cache postgresql16 postgresql16-contrib >/dev/null
  rc-update add postgresql default >/dev/null
  /etc/init.d/postgresql setup >/dev/null 2>&1 || true
  d=$(ls -d /var/lib/postgresql/*/data | head -n1)
  echo "listen_addresses = '*'" >> "$d/postgresql.conf"
  echo "shared_buffers = 32MB" >> "$d/postgresql.conf"
  echo "host all all 0.0.0.0/0 scram-sha-256" >> "$d/pg_hba.conf"
  rc-service postgresql start >/dev/null
  printf "create user app password '%s';\ncreate database app owner app;\n" "$(printf %s "$pw" | sed "s/'/''/g")" > /tmp/init.sql
  su postgres -c "psql -q -f /tmp/init.sql" ;;
mysql)
  apk add --no-cache mariadb mariadb-client >/dev/null
  rc-update add mariadb default >/dev/null
  /etc/init.d/mariadb setup >/dev/null 2>&1
  sed -i 's/^skip-networking/#skip-networking/' /etc/my.cnf.d/mariadb-server.cnf
  printf "[mysqld]\nbind-address=0.0.0.0\ninnodb_buffer_pool_size=64M\n" > /etc/my.cnf.d/kh.cnf
  rc-service mariadb start >/dev/null
  printf "create database app;\ncreate user 'app'@'%%' identified by '%s';\ngrant all on app.* to 'app'@'%%';\nflush privileges;\n" "$(printf %s "$pw" | sed "s/'/''/g")" > /tmp/init.sql
  mysql < /tmp/init.sql ;;
redis)
  apk add --no-cache redis >/dev/null
  sed -i 's/^bind .*/bind 0.0.0.0/; s/^protected-mode .*/protected-mode no/' /etc/redis.conf
  printf "requirepass %s\nmaxmemory 128mb\nmaxmemory-policy allkeys-lru\n" "$pw" >> /etc/redis.conf
  rc-update add redis default >/dev/null
  rc-service redis start >/dev/null ;;
mongodb)
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -q >/dev/null && apt-get install -y -q curl gnupg ca-certificates >/dev/null
  curl -fsSL https://www.mongodb.org/static/pgp/server-8.0.asc | gpg --dearmor -o /usr/share/keyrings/mongodb-8.gpg
  echo "deb [signed-by=/usr/share/keyrings/mongodb-8.gpg] https://repo.mongodb.org/apt/debian bookworm/mongodb-org/8.0 main" > /etc/apt/sources.list.d/mongodb.list
  apt-get update -q >/dev/null && apt-get install -y -q mongodb-org >/dev/null
  sed -i 's/bindIp: 127.0.0.1/bindIp: 0.0.0.0/' /etc/mongod.conf
  printf "storage:\n  wiredTiger:\n    engineConfig:\n      cacheSizeGB: 0.25\n" >> /etc/mongod.conf
  systemctl enable --now mongod >/dev/null
  for i in $(seq 1 30); do mongosh --quiet --eval 'db.runCommand({ping:1})' >/dev/null 2>&1 && break; sleep 1; done
  printf 'db.getSiblingDB("app").createUser({user:"app",pwd:%s,roles:[{role:"readWrite",db:"app"}]})\n' "$(printf %s "$pw" | sed 's/["\\]/\\&/g; s/^/"/; s/$/"/')" > /tmp/init.js
  mongosh --quiet /tmp/init.js >/dev/null
  printf "security:\n  authorization: enabled\n" >> /etc/mongod.conf
  systemctl restart mongod ;;
esac
rm -f /root/kh-db-password /tmp/init.sql /tmp/init.js
"#;

async fn ensure_debian_image(host: &HostRef) -> Result<()> {
    if lxc(host, crate::args!["image", "info", "kh-instant-debian"], 30_000).await.is_ok() {
        return Ok(());
    }
    lxc(host, crate::args!["image", "copy", "images:debian/12", "local:", "--alias", "kh-instant-debian"], 600_000).await?;
    Ok(())
}

/// Creates a database queued by the API (status 'creating').
pub async fn create(state: &AppState, db: &Value) -> Result<()> {
    let id = str_of(db, "id");
    let engine = str_of(db, "engine").to_string();
    let project = state
        .db
        .query(
            r#"select id,slug,host_id as "hostId",private_ipv4 as "privateIpv4" from public.instant_projects where id=$1 and deleted_at is null"#,
            params![str_of(db, "projectId")],
        )
        .await?
        .into_first()
        .ok_or_else(|| Error::msg("project gone"))?;
    let host = hosts::get(&state.db, str_of(&project, "hostId")).await?;
    let name = container_name(str_of(&project, "slug"), &engine);
    let result = async {
        let image = if engine == "mongodb" {
            ensure_debian_image(&host).await?;
            "kh-instant-debian"
        } else {
            BASE_IMAGE
        };
        let memory = if engine == "mongodb" { "768MiB" } else { "256MiB" };
        lxc(&host, crate::args!["launch", image, &name, "-q", "-c", format!("limits.memory={memory}"), "-c", "limits.cpu.allowance=50%", "-c", "boot.autostart=true"], 300_000).await?;
        let ip = super::engine::container_ipv4(&host, &name).await.ok_or_else(|| Error::msg("database container got no address"))?;
        let _ = lxc(&host, crate::args!["config", "device", "override", &name, "eth0", format!("ipv4.address={ip}"), "security.port_isolation=false"], 60_000).await;
        for _ in 0..30 {
            if sh(&host, &name, "getent hosts deb.debian.org >/dev/null || nslookup dl-cdn.alpinelinux.org >/dev/null 2>&1", &[], 15_000).await.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        let password = crate::lxd::random_password() + &crate::lxd::random_password();
        write_file(&host, &name, "/root/kh-db-password", password.as_bytes(), "600", "root:root").await?;
        sh(&host, &name, SETUP, &[&engine], 900_000).await?;
        let env = env_for(&engine, &ip, &password);
        let keys: Vec<String> = env.iter().map(|(k, _)| k.clone()).collect();
        let secret = serde_json::to_string(&env.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<serde_json::Map<_, _>>()).unwrap_or_default();
        let secret_enc = crypto::encrypt(&secret).ok_or_else(|| Error::msg("INSTANT_SECRET_KEY is not configured"))?;
        if let Some(app_ip) = opt_str(&project, "privateIpv4") {
            add_rules(&host, id, &ip, &engine, &app_ip).await?;
        }
        let size = disk_bytes(&host, &name).await.unwrap_or(0);
        state
            .db
            .query(
                "update public.instant_databases set status='ready', container=$2, private_ipv4=$3, env_keys=$4, secret_enc=$5, size_bytes=$6, status_reason=null, updated_at=now() where id=$1",
                params![id, &name, &ip, crate::db::P::array(&keys), &secret_enc, size],
            )
            .await?;
        Ok::<(), Error>(())
    }
    .await;
    if let Err(e) = &result {
        tracing::error!("instant: database {id} ({engine}) failed: {}", e.detail().lines().last().unwrap_or(""));
        delete_container(&host, &name).await;
        state
            .db
            .query("update public.instant_databases set status='failed', status_reason='The database could not be created. Delete it and try again.', updated_at=now() where id=$1", params![id])
            .await?;
    }
    Ok(())
}

/// Removes a database (status 'deleting'): container, ACL rules, row.
pub async fn remove(state: &AppState, db: &Value) -> Result<()> {
    let project = state
        .db
        .query(r#"select host_id as "hostId",private_ipv4 as "privateIpv4" from public.instant_projects where id=$1"#, params![str_of(db, "projectId")])
        .await?
        .into_first()
        .unwrap_or_default();
    let host = hosts::get(&state.db, str_of(&project, "hostId")).await?;
    if let Some(app_ip) = opt_str(&project, "privateIpv4") {
        remove_rules(&host, str_of(db, "id"), &app_ip).await;
    }
    if let Some(c) = opt_str(db, "container").filter(|c| c.starts_with("khd-")) {
        delete_container(&host, &c).await;
    }
    state.db.query("delete from public.instant_databases where id=$1", params![str_of(db, "id")]).await?;
    Ok(())
}

pub async fn delete_all(state: &AppState, host: &HostRef, project_id: &str) -> Result<()> {
    let rows =
        state.db.query(r#"select id,project_id as "projectId",container from public.instant_databases where project_id=$1"#, params![project_id]).await?.rows;
    let _ = host;
    for db in rows {
        remove(state, &db).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_vars_per_engine() {
        let pg = env_for("postgres", "10.250.0.9", "pw");
        assert_eq!(pg[0], ("DATABASE_URL".into(), "postgresql://app:pw@10.250.0.9:5432/app".into()));
        assert!(env_for("mysql", "1.2.3.4", "p").iter().any(|(k, v)| k == "DB_CONNECTION" && v == "mysql"));
        assert!(env_for("mongodb", "1.2.3.4", "p")[0].1.starts_with("mongodb://app:p@1.2.3.4:27017/app"));
        assert_eq!(env_for("redis", "1.2.3.4", "p")[0].1, "redis://:p@1.2.3.4:6379");
        assert_eq!(container_name("ab12", "postgres"), "khd-ab12-pg");
        assert_eq!(rule_description("0f8fad5b-d9cb", "10.250.0.7"), "khi-0f8fad5b-10-250-0-7");
    }
}
