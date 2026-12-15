//! Shell scripts that install and run one database engine inside its own Debian 12 container
//! (src/lib/server/database-engines.ts). The host pushes the TLS certificate to /etc/kmh-db/tls
//! (cert.pem = full chain, key.pem) before the install script runs, and again whenever the
//! certificate is renewed. Every engine listens on 127.0.0.1 only; the host publishes it through an
//! LXD proxy device on db.kmerhosting.com:<port>.
//!
//! The scripts embed the database name, the user name and the password. Names match
//! `^[a-z][a-z0-9_]{2,30}$` and passwords are generated here (letters and digits, or a base64url
//! token for libSQL), so none of them can break out of the quoting.
//!
//! tests/fixtures/database-scripts.json holds the output of the TypeScript functions
//! (recorded once; the dump script was removed); the tests compare every script byte for byte.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::pkcs8::EncodePublicKey;
use ed25519_dalek::pkcs8::spki::der::pem::LineEnding;
use ed25519_dalek::{Signer, SigningKey};

pub const TLS_DIR: &str = "/etc/kmh-db/tls";
const SQLD_VERSION: &str = "0.24.32";

#[derive(Clone, Copy)]
pub struct EngineContext<'a> {
    pub database: &'a str,
    pub user: &'a str,
    pub password: &'a str,
    pub ram_mb: u32,
    /// Major version chosen at order (PostgreSQL); other engines use their pinned version.
    pub version: Option<&'a str>,
}

/// Port the engine listens on inside the container (TLS).
pub fn engine_port(engine: &str) -> u16 {
    match engine {
        "postgresql" => 5432,
        "mariadb" => 3306,
        "mongodb" => 27017,
        "redis" => 6379,
        _ => 8443,
    }
}

/// System user that must be able to read the TLS key.
fn tls_owner(engine: &str) -> &'static str {
    match engine {
        "postgresql" => "postgres",
        "mariadb" => "mysql",
        "mongodb" => "mongodb",
        "redis" => "redis",
        _ => "root",
    }
}

pub fn backup_extension(engine: &str) -> &'static str {
    match engine {
        "postgresql" => "dump",
        "mariadb" => "sql.gz",
        "mongodb" => "archive.gz",
        "redis" => "rdb",
        _ => "tar.gz",
    }
}

const PRELUDE: &str = "set -eu
export DEBIAN_FRONTEND=noninteractive
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
cd /tmp
";

fn mb(ram_mb: u32, share: f64, min: u32) -> u32 {
    min.max((f64::from(ram_mb) * share).floor() as u32)
}

fn fill(template: &str, values: &[(&str, &str)]) -> String {
    values.iter().fold(template.to_string(), |text, (key, value)| text.replace(key, value))
}

fn tls_permissions_body(engine: &str) -> String {
    fill(
        "
id -u @OWNER@ >/dev/null 2>&1 || exit 0
cat /etc/kmh-db/tls/key.pem /etc/kmh-db/tls/cert.pem > /etc/kmh-db/tls/combined.pem
chown -R @OWNER@:root /etc/kmh-db/tls
chmod 0750 /etc/kmh-db/tls
chmod 0600 /etc/kmh-db/tls/key.pem /etc/kmh-db/tls/combined.pem
chmod 0644 /etc/kmh-db/tls/cert.pem
",
        &[("@OWNER@", tls_owner(engine))],
    )
}

/// Gives the TLS files to the engine's user; run after each push of the certificate.
pub fn tls_permissions_script(engine: &str) -> String {
    format!("{PRELUDE}{}", tls_permissions_body(engine))
}

/// Makes the running engine load a renewed certificate.
pub fn tls_reload_script(engine: &str) -> String {
    let reload = match engine {
        "postgresql" => "systemctl reload postgresql",
        "mariadb" => "mariadb -e 'FLUSH SSL' 2>/dev/null || systemctl restart mariadb",
        "mongodb" => "systemctl restart mongod",
        "redis" => "systemctl restart redis-server",
        _ => "systemctl restart stunnel4 2>/dev/null || systemctl restart kmh-sqld-tls",
    };
    format!("{}\n{reload}\n", tls_permissions_script(engine))
}

const POSTGRESQL: &str = r##"
apt-get update -q
apt-get install -y -q curl ca-certificates
install -d /usr/share/postgresql-common/pgdg
curl -fsSL -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc https://www.postgresql.org/media/keys/ACCC4CF8.asc
echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" > /etc/apt/sources.list.d/pgdg.list
apt-get update -q
apt-get install -y -q postgresql-@VERSION@
@TLS@
version="$(ls /etc/postgresql | sort -V | tail -n1)"
conf="/etc/postgresql/$version/main"
mkdir -p "$conf/conf.d"
cat > "$conf/conf.d/90-kmerhosting.conf" <<'EOF'
listen_addresses = '127.0.0.1'
ssl = on
ssl_cert_file = '/etc/kmh-db/tls/cert.pem'
ssl_key_file = '/etc/kmh-db/tls/key.pem'
ssl_min_protocol_version = 'TLSv1.2'
password_encryption = 'scram-sha-256'
max_connections = 40
shared_buffers = @SHARED@MB
effective_cache_size = @CACHE@MB
EOF
cat > "$conf/pg_hba.conf" <<'EOF'
local   all  postgres                peer
local   all  all                     scram-sha-256
hostssl all  all       127.0.0.1/32  scram-sha-256
hostssl all  all       ::1/128       scram-sha-256
EOF
systemctl restart postgresql
su postgres -c "psql -v ON_ERROR_STOP=1 -q" <<'EOF'
DO $$ BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '@USER@') THEN
    CREATE ROLE "@USER@" LOGIN PASSWORD '@PASSWORD@';
  ELSE
    ALTER ROLE "@USER@" LOGIN PASSWORD '@PASSWORD@';
  END IF;
END $$;
EOF
su postgres -c "psql -tAc \"SELECT 1 FROM pg_database WHERE datname='@DATABASE@'\"" | grep -q 1 || su postgres -c "createdb -O @USER@ @DATABASE@"
systemctl enable postgresql >/dev/null 2>&1 || true
"##;

const MARIADB: &str = r##"
apt-get update -q
apt-get install -y -q curl ca-certificates
install -d /etc/apt/keyrings
curl -fsSL -o /etc/apt/keyrings/mariadb-keyring.pgp https://mariadb.org/mariadb_release_signing_key.pgp
echo "deb [signed-by=/etc/apt/keyrings/mariadb-keyring.pgp] https://dlm.mariadb.com/repo/mariadb-server/11.8/repo/debian bookworm main" > /etc/apt/sources.list.d/mariadb.list
apt-get update -q
apt-get install -y -q mariadb-server
@TLS@
cat > /etc/mysql/mariadb.conf.d/90-kmerhosting.cnf <<'EOF'
[mysqld]
bind-address = 127.0.0.1
ssl_cert = /etc/kmh-db/tls/cert.pem
ssl_key = /etc/kmh-db/tls/key.pem
tls_version = TLSv1.2,TLSv1.3
require_secure_transport = ON
max_connections = 40
performance_schema = OFF
innodb_buffer_pool_size = @POOL@M
innodb_log_buffer_size = 8M
key_buffer_size = 8M
EOF
systemctl restart mariadb
mariadb <<'EOF'
CREATE DATABASE IF NOT EXISTS `@DATABASE@` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
CREATE USER IF NOT EXISTS '@USER@'@'%' IDENTIFIED BY '@PASSWORD@';
ALTER USER '@USER@'@'%' IDENTIFIED BY '@PASSWORD@' REQUIRE SSL;
GRANT ALL PRIVILEGES ON `@DATABASE@`.* TO '@USER@'@'%';
FLUSH PRIVILEGES;
EOF
systemctl enable mariadb >/dev/null 2>&1 || true
"##;

const REDIS: &str = r##"
apt-get update -q
apt-get install -y -q redis-server
@TLS@
cat > /etc/redis/kmerhosting.conf <<'EOF'
bind 127.0.0.1
port 0
tls-port 6379
tls-cert-file /etc/kmh-db/tls/cert.pem
tls-key-file /etc/kmh-db/tls/key.pem
tls-ca-cert-dir /etc/ssl/certs
tls-auth-clients no
tls-protocols "TLSv1.2 TLSv1.3"
appendonly yes
maxmemory @MAXMEMORY@mb
maxmemory-policy allkeys-lru
user default off
user @USER@ on >@PASSWORD@ ~* &* +@all
EOF
chown redis:redis /etc/redis/kmerhosting.conf
chmod 0640 /etc/redis/kmerhosting.conf
grep -q '^include /etc/redis/kmerhosting.conf' /etc/redis/redis.conf || echo 'include /etc/redis/kmerhosting.conf' >> /etc/redis/redis.conf
systemctl restart redis-server
systemctl enable redis-server >/dev/null 2>&1 || true
"##;

const MONGODB: &str = r##"
apt-get update -q
apt-get install -y -q gnupg curl ca-certificates
curl -fsSL https://www.mongodb.org/static/pgp/server-8.0.asc | gpg --batch --yes --dearmor -o /usr/share/keyrings/mongodb-server-8.0.gpg
echo "deb [ signed-by=/usr/share/keyrings/mongodb-server-8.0.gpg ] http://repo.mongodb.org/apt/debian bookworm/mongodb-org/8.0 main" > /etc/apt/sources.list.d/mongodb-org-8.0.list
apt-get update -q
apt-get install -y -q mongodb-org
@TLS@
cache="$(awk 'BEGIN { v = @RAM@ * 0.35 / 1024; if (v < 0.25) v = 0.25; printf "%.2f", v }')"
write_conf() {
  cat > /etc/mongod.conf <<EOF
storage:
  dbPath: /var/lib/mongodb
  wiredTiger:
    engineConfig:
      cacheSizeGB: $cache
systemLog:
  destination: file
  logAppend: true
  path: /var/log/mongodb/mongod.log
processManagement:
  timeZoneInfo: /usr/share/zoneinfo
net:
  port: 27017
  bindIp: 127.0.0.1
$1
EOF
}
# First start without TLS or authentication, only to create the user through the localhost exception.
write_conf ""
systemctl enable mongod >/dev/null 2>&1 || true
systemctl restart mongod
for i in $(seq 1 60); do timeout 10 mongosh --quiet --eval 'db.runCommand({ ping: 1 }).ok' 2>/dev/null | grep -q 1 && break; sleep 1; done
timeout 60 mongosh --quiet admin --eval '
  const name = "@USER@";
  if (!db.getRole("kmhChangeOwnPassword")) db.createRole({ role: "kmhChangeOwnPassword", privileges: [{ resource: { db: "", collection: "" }, actions: ["changeOwnPassword", "changeOwnCustomData"] }], roles: [] });
  const roles = [{ role: "dbOwner", db: "@DATABASE@" }, { role: "kmhChangeOwnPassword", db: "admin" }];
  if (db.getUser(name)) db.updateUser(name, { pwd: "@PASSWORD@", roles });
  else db.createUser({ user: name, pwd: "@PASSWORD@", roles });
'
write_conf "  tls:
    mode: requireTLS
    certificateKeyFile: /etc/kmh-db/tls/combined.pem
    CAFile: /etc/ssl/certs/ca-certificates.crt
    allowConnectionsWithoutCertificates: true
    disabledProtocols: TLS1_0,TLS1_1
security:
  authorization: enabled"
systemctl restart mongod
for i in $(seq 1 60); do timeout 10 mongosh --quiet --tls --tlsAllowInvalidHostnames --tlsAllowInvalidCertificates -u '@USER@' -p '@PASSWORD@' --authenticationDatabase admin --eval 'db.runCommand({ ping: 1 }).ok' 2>/dev/null | grep -q 1 && exit 0; sleep 1; done
echo "MongoDB did not answer over TLS" >&2
exit 1
"##;

const SQLITE: &str = r##"
apt-get update -q
apt-get install -y -q curl xz-utils ca-certificates stunnel4
tmp="$(mktemp -d)"
curl -fsSL https://github.com/tursodatabase/libsql/releases/download/libsql-server-v@SQLD@/libsql-server-x86_64-unknown-linux-gnu.tar.xz -o "$tmp/sqld.tar.xz"
tar -xJf "$tmp/sqld.tar.xz" -C "$tmp"
install -m 0755 "$(find "$tmp" -type f -name sqld | head -n1)" /usr/local/bin/sqld
rm -rf "$tmp"
id -u sqld >/dev/null 2>&1 || useradd --system --home /var/lib/sqld --shell /usr/sbin/nologin sqld
mkdir -p /var/lib/sqld /etc/sqld
chown sqld:sqld /var/lib/sqld
@TLS@
cat > /etc/systemd/system/kmh-sqld.service <<'EOF'
[Unit]
Description=libSQL server (KmerHosting database)
After=network.target

[Service]
User=sqld
Group=sqld
ExecStart=/usr/local/bin/sqld --db-path /var/lib/sqld/data.sqld --http-listen-addr 127.0.0.1:8080 --auth-jwt-key-file /etc/sqld/jwt.pem --no-welcome
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
EOF
cat > /etc/stunnel/kmh-sqld.conf <<'EOF'
foreground = no
pid = /run/stunnel-kmh-sqld.pid
sslVersionMin = TLSv1.2

[sqld]
accept = 127.0.0.1:8443
connect = 127.0.0.1:8080
cert = /etc/kmh-db/tls/cert.pem
key = /etc/kmh-db/tls/key.pem
EOF
sed -i 's/^ENABLED=.*/ENABLED=1/' /etc/default/stunnel4 2>/dev/null || true
systemctl daemon-reload
systemctl enable kmh-sqld stunnel4 >/dev/null 2>&1 || true
systemctl restart kmh-sqld
systemctl restart stunnel4
for i in $(seq 1 30); do curl -fsS -o /dev/null http://127.0.0.1:8080/health && exit 0; sleep 1; done
echo "libSQL server did not start" >&2
exit 1
"##;

const REDIS_RESTORE: &str = r##"@PRELUDE@
systemctl stop redis-server
dir="$(awk '$1=="dir"{print $2}' /etc/redis/redis.conf | tail -n1)"; dir="${dir:-/var/lib/redis}"
rm -rf "$dir/appendonlydir" "$dir"/appendonly*.aof
install -o redis -g redis -m 0640 @FILE@ "$dir/dump.rdb"
sed -i 's/^appendonly yes/appendonly no/' /etc/redis/kmerhosting.conf
systemctl start redis-server
sleep 1
redis-cli --tls --insecure -h 127.0.0.1 -p 6379 --user '@USER@' --pass '@PASSWORD@' --no-auth-warning CONFIG SET appendonly yes >/dev/null
sed -i 's/^appendonly no/appendonly yes/' /etc/redis/kmerhosting.conf
rm -f @FILE@
"##;

pub fn install_script(engine: &str, ctx: &EngineContext) -> String {
    let tls = tls_permissions_body(engine);
    let common = [("@TLS@", tls.as_str()), ("@USER@", ctx.user), ("@PASSWORD@", ctx.password), ("@DATABASE@", ctx.database)];
    let body = match engine {
        "postgresql" => {
            // Official PostgreSQL repository (apt.postgresql.org): Debian itself only ships 15.
            let version = ctx.version.filter(|v| v.len() == 2 && v.bytes().all(|b| b.is_ascii_digit())).unwrap_or("18");
            let shared = mb(ctx.ram_mb, 0.25, 32).to_string();
            let cache = mb(ctx.ram_mb, 0.5, 64).to_string();
            fill(&fill(POSTGRESQL, &[("@VERSION@", version), ("@SHARED@", &shared), ("@CACHE@", &cache)]), &common)
        }
        // Official MariaDB repository, 11.8 LTS (Debian 12 ships 10.11).
        "mariadb" => fill(&fill(MARIADB, &[("@POOL@", &mb(ctx.ram_mb, 0.3, 32).to_string())]), &common),
        "redis" => fill(&fill(REDIS, &[("@MAXMEMORY@", &mb(ctx.ram_mb, 0.6, 64).to_string())]), &common),
        "mongodb" => fill(&fill(MONGODB, &[("@RAM@", &ctx.ram_mb.to_string())]), &common),
        _ => fill(&fill(SQLITE, &[("@SQLD@", SQLD_VERSION)]), &common),
    };
    format!("{PRELUDE}{body}")
}

/// Writes the libSQL public key; the token signed with its private key is the "password".
pub fn sqld_key_script(public_key_pem: &str) -> String {
    format!(
        "{PRELUDE}
mkdir -p /etc/sqld
cat > /etc/sqld/jwt.pem <<'EOF'
{}
EOF
# A public key: readable by the sqld user, nothing secret in it.
chmod 0644 /etc/sqld/jwt.pem
systemctl restart kmh-sqld 2>/dev/null || true
",
        public_key_pem.trim()
    )
}

pub struct SqldCredentials {
    pub public_key_pem: String,
    pub token: String,
}

/// New Ed25519 key pair and a read-write libSQL token that does not expire.
pub fn new_sqld_credentials() -> SqldCredentials {
    let seed: [u8; 32] = rand::random();
    let key = SigningKey::from_bytes(&seed);
    let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"EdDSA","typ":"JWT"}"#);
    let payload = URL_SAFE_NO_PAD.encode(format!(r#"{{"a":"rw","iat":{}}}"#, crate::util::now_ms() / 1000));
    let signature = key.sign(format!("{header}.{payload}").as_bytes());
    SqldCredentials {
        public_key_pem: key.verifying_key().to_public_key_pem(LineEnding::LF).expect("Ed25519 public key PEM"),
        token: format!("{header}.{payload}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes())),
    }
}

pub fn reset_password_script(engine: &str, ctx: &EngineContext, old_password: &str) -> String {
    let (user, password) = (ctx.user, ctx.password);
    match engine {
        "postgresql" => format!("{PRELUDE}\nsu postgres -c \"psql -v ON_ERROR_STOP=1 -q -c \\\"ALTER ROLE \\\\\\\"{user}\\\\\\\" PASSWORD '{password}'\\\"\"\n"),
        "mariadb" => format!("{PRELUDE}\nmariadb -e \"ALTER USER '{user}'@'%' IDENTIFIED BY '{password}' REQUIRE SSL; FLUSH PRIVILEGES;\"\n"),
        "redis" => format!(
            "{PRELUDE}
sed -i 's/^user {user} .*/user {user} on >{password} ~* \\&* +@all/' /etc/redis/kmerhosting.conf
systemctl restart redis-server
"
        ),
        "mongodb" => format!(
            "{PRELUDE}
timeout 60 mongosh --quiet --tls --tlsAllowInvalidHostnames --tlsAllowInvalidCertificates admin --eval 'db.changeUserPassword(\"{user}\", \"{password}\")' -u '{user}' -p '{old_password}' --authenticationDatabase admin
"
        ),
        // New key pair instead, see sqld_key_script.
        _ => String::new(),
    }
}

/// Dump written to /root/kmh-backup.<ext> inside the container.
pub fn backup_script(engine: &str, ctx: &EngineContext) -> String {
    let (database, user, password) = (ctx.database, ctx.user, ctx.password);
    let out = format!("/root/kmh-backup.{}", backup_extension(engine));
    match engine {
        "postgresql" => format!("{PRELUDE}\nsu postgres -c \"pg_dump -Fc {database}\" > {out}\n"),
        "mariadb" => format!("{PRELUDE}\nmariadb-dump --single-transaction --routines --triggers --databases {database} | gzip -6 > {out}\n"),
        "mongodb" => format!(
            "{PRELUDE}\nmongodump --quiet --host 127.0.0.1 --ssl --tlsInsecure -u '{user}' -p '{password}' --authenticationDatabase admin --db {database} --archive={out} --gzip\n"
        ),
        "redis" => {
            format!("{PRELUDE}\nredis-cli --tls --insecure -h 127.0.0.1 -p 6379 --user '{user}' --pass '{password}' --no-auth-warning --rdb {out} >/dev/null\n")
        }
        _ => format!("{PRELUDE}\nsystemctl stop kmh-sqld\ntar -czf {out} -C /var/lib/sqld .\nsystemctl start kmh-sqld\n"),
    }
}

/// Restores /root/kmh-restore.<ext>, pushed by the host, over the current data.
pub fn restore_script(engine: &str, ctx: &EngineContext) -> String {
    let (database, user, password) = (ctx.database, ctx.user, ctx.password);
    let file = format!("/root/kmh-restore.{}", backup_extension(engine));
    match engine {
        "postgresql" => format!(
            "{PRELUDE}\ninstall -o postgres -m 0600 {file} /tmp/kmh-restore.dump\nrm -f {file}\nsu postgres -c \"pg_restore --clean --if-exists --no-owner --role={user} -d {database} /tmp/kmh-restore.dump\"\nrm -f /tmp/kmh-restore.dump\n"
        ),
        "mariadb" => format!("{PRELUDE}\ngunzip -c {file} | mariadb\nrm -f {file}\n"),
        "mongodb" => format!(
            "{PRELUDE}\nmongorestore --quiet --host 127.0.0.1 --ssl --tlsInsecure -u '{user}' -p '{password}' --authenticationDatabase admin --drop --nsInclude '{database}.*' --archive={file} --gzip\nrm -f {file}\n"
        ),
        "redis" => fill(REDIS_RESTORE, &[("@PRELUDE@", PRELUDE), ("@FILE@", &file), ("@USER@", user), ("@PASSWORD@", password)]),
        _ => format!(
            "{PRELUDE}\nsystemctl stop kmh-sqld\nfind /var/lib/sqld -mindepth 1 -delete\ntar -xzf {file} -C /var/lib/sqld\nchown -R sqld:sqld /var/lib/sqld\nsystemctl start kmh-sqld\nrm -f {file}\n"
        ),
    }
}

/// `encodeURIComponent`.
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Connection string shown to the customer.
pub fn connection_string(engine: &str, database: &str, user: &str, password: &str, host: &str, port: i64) -> String {
    let pass = encode_uri_component(password);
    match engine {
        "postgresql" => format!("postgresql://{user}:{pass}@{host}:{port}/{database}?sslmode=require"),
        "mariadb" => format!("mysql://{user}:{pass}@{host}:{port}/{database}?ssl=true"),
        "mongodb" => format!("mongodb://{user}:{pass}@{host}:{port}/{database}?tls=true&authSource=admin"),
        "redis" => format!("rediss://{user}:{pass}@{host}:{port}"),
        _ => format!("libsql://{host}:{port}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::pkcs8::DecodePublicKey;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};

    const ENGINES: [&str; 5] = ["postgresql", "mariadb", "mongodb", "redis", "sqlite"];

    #[test]
    fn scripts_match_the_typescript_output() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/database-scripts.json")).unwrap();
        let expect = |key: &str| fixture[key].as_str().unwrap_or_else(|| panic!("{key}")).to_string();
        let ctx = EngineContext { database: "shop_db", user: "shop_user", password: "Pw23abcDEF", ram_mb: 512, version: Some("19") };
        let small = EngineContext { ram_mb: 100, version: None, ..ctx };
        for engine in ENGINES {
            assert_eq!(install_script(engine, &ctx), expect(&format!("install:{engine}")), "install {engine}");
            assert_eq!(install_script(engine, &small), expect(&format!("install-small:{engine}")), "install-small {engine}");
            assert_eq!(reset_password_script(engine, &ctx, "OldPw12345"), expect(&format!("reset:{engine}")), "reset {engine}");
            assert_eq!(backup_script(engine, &ctx), expect(&format!("backup:{engine}")), "backup {engine}");
            assert_eq!(restore_script(engine, &ctx), expect(&format!("restore:{engine}")), "restore {engine}");
            assert_eq!(tls_reload_script(engine), expect(&format!("tls-reload:{engine}")), "tls {engine}");
            assert_eq!(
                connection_string(engine, "shop_db", "shop_user", "p@ss w/rd", "db.kmerhosting.com", 12100),
                expect(&format!("connection:{engine}")),
                "connection {engine}"
            );
        }
        assert_eq!(sqld_key_script("-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA\n-----END PUBLIC KEY-----\n"), expect("sqld-key"));
    }

    #[test]
    fn sqld_token_is_a_valid_eddsa_jwt() {
        let credentials = new_sqld_credentials();
        assert!(credentials.public_key_pem.starts_with("-----BEGIN PUBLIC KEY-----\n"));
        let key = VerifyingKey::from_public_key_pem(&credentials.public_key_pem).unwrap();
        let parts: Vec<&str> = credentials.token.split('.').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(URL_SAFE_NO_PAD.decode(parts[0]).unwrap(), br#"{"alg":"EdDSA","typ":"JWT"}"#);
        let signature = Signature::from_slice(&URL_SAFE_NO_PAD.decode(parts[2]).unwrap()).unwrap();
        key.verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature).unwrap();
    }
}
