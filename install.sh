#!/usr/bin/env bash
set -Eeuo pipefail

APP_DIR="${YTS_APP_DIR:-/var/www/lxc.kmerhosting.com}"
REPOSITORY="${YTS_REPOSITORY:-https://github.com/KmerHosting/lxc-hosting.git}"
# The Supabase schema (bootstrap.sql and migrations) is in lxc/supabase of the private
# KmerHosting/kmerhosting-supabase. Only that folder is checked out, into $APP_DIR/.schema. The host
# needs read access to it: a deploy key, or a read-only token in the URL given as YTS_SCHEMA_REPOSITORY.
SCHEMA_REPOSITORY="${YTS_SCHEMA_REPOSITORY:-https://github.com/KmerHosting/kmerhosting-supabase.git}"
SCHEMA_REF="${YTS_SCHEMA_REF:-main}"
LXD_PROJECT="${LXD_PROJECT:-lxc-vps-hosting}"
LXD_PORT="9443"
HOST_ID="kmerhosting-server-1"
HOST_ID="${YTS_HOST_ID:-$HOST_ID}"
SSH_PORT_START="2202"
# The first places use the ports up to 2354, the added ones for paid servers (yts_hosts.paid_slots) the next 100.
PAID_PORT_END="2454"
SCRIPT_PATH="$(readlink -f "$0" 2>/dev/null || printf '%s' "$0")"
ENV_FILE=""
YTS_NONINTERACTIVE="${YTS_NONINTERACTIVE:-false}"
YTS_SOURCE_ENV_FILE="${YTS_SOURCE_ENV_FILE:-}"
BASELINE_MIGRATIONS=(
  20260720070000_subscription_lifecycle.sql
  20260720070100_backfill_payment_processing.sql
  20260720070300_email_outbox.sql
  20260720070400_account_security.sql
  20260720070500_password_reset_otp.sql
  20260720100000_platform_reliability.sql
  20260720170000_contact_message_outbox.sql
  20260720180000_multi_month_billing.sql
  20260720230000_remove_contact_form.sql
  20260722000100_managed_lxc.sql
  20260722220000_instance_domain_routing.sql
)

log() { printf '\n\033[1;32m==> %s\033[0m\n' "$*"; }
warn() { printf '\n\033[1;33mWarning: %s\033[0m\n' "$*" >&2; }
retry_hint() { printf "Retry with: bash '%s'\n" "$SCRIPT_PATH" >&2; }
die() { printf '\n\033[1;31mError: %s\033[0m\n' "$*" >&2; retry_hint; exit 1; }
on_error() {
  local status=$? line="${1:-unknown}"
  printf '\n\033[1;31mError: Installation stopped unexpectedly at line %s.\033[0m\n' "$line" >&2
  retry_hint
  exit "$status"
}
trap 'on_error "$LINENO"' ERR

read_value() {
  local prompt="$1" variable="$2" default_value="${3:-}" value
  if [[ "$YTS_NONINTERACTIVE" == "true" ]]; then
    [[ -n "$default_value" ]] || die "$variable is required in non-interactive mode"
    printf -v "$variable" '%s' "$default_value"
    return
  fi
  if [[ -n "$default_value" ]]; then
    read -r -p "$prompt [$default_value]: " value </dev/tty
    value="${value:-$default_value}"
  else
    read -r -p "$prompt: " value </dev/tty
  fi
  printf -v "$variable" '%s' "$value"
}

read_secret() {
  local prompt="$1" variable="$2" value
  if [[ "$YTS_NONINTERACTIVE" == "true" ]]; then
    value="$(existing_env "$variable")"
    printf -v "$variable" '%s' "$value"
    return
  fi
  read -r -s -p "$prompt: " value </dev/tty
  printf '\n' >/dev/tty
  printf -v "$variable" '%s' "$value"
}

valid_domain() {
  [[ "$1" =~ ^([A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z]{2,63}$ ]]
}

public_ipv4() {
  curl -4fsS --max-time 10 https://api.ipify.org || hostname -I | awk '{print $1}'
}

check_dns() {
  local domain="$1" expected="$2" resolved
  resolved="$(getent ahostsv4 "$domain" | awk 'NR==1 {print $1}')"
  [[ "$resolved" == "$expected" ]] || die "$domain resolves to ${resolved:-nothing}, not $expected. Create a DNS-only A record, wait for propagation, then rerun this installer."
}

write_env() {
  local key="$1" value="$2"
  [[ "$value" != *$'\n'* ]] || die "$key cannot contain a newline"
  printf '%s=%s\n' "$key" "$value" >> "$ENV_FILE"
}

existing_env() {
  local key="$1" file="${YTS_SOURCE_ENV_FILE:-$APP_DIR/.env}"
  [[ -f "$file" ]] || return 0
  awk -v key="$key" 'index($0, key "=") == 1 { print substr($0, length(key) + 2); exit }' "$file"
}

env_or_default() {
  local value
  value="$(existing_env "$1")"
  printf '%s' "${value:-$2}"
}

[[ "${EUID:-$(id -u)}" -eq 0 ]] || die "Run this installer as root (sudo bash install.sh)."
[[ -r /etc/os-release ]] || die "This installer requires Ubuntu 22.04 or 24.04."
# shellcheck disable=SC1091
source /etc/os-release
[[ "$ID" == "ubuntu" && ( "$VERSION_ID" == "22.04" || "$VERSION_ID" == "24.04" ) ]] || die "Supported systems: Ubuntu 22.04 and 24.04."

if [[ -n "$YTS_SOURCE_ENV_FILE" ]]; then
  [[ -r "$YTS_SOURCE_ENV_FILE" ]] || die "Configured source environment is not readable: $YTS_SOURCE_ENV_FILE"
elif [[ "${YTS_RESTORE_MODE:-false}" == "true" ]]; then
  : "${YTS_RESTORE_FROM_HOST:?YTS_RESTORE_FROM_HOST is required in restore mode}"
  : "${YTS_RESTORE_SSH_KEY:?YTS_RESTORE_SSH_KEY is required in restore mode}"
  RESTORE_SOURCE_USER="${YTS_RESTORE_SOURCE_USER:-root}"
  RESTORE_SOURCE_PORT="${YTS_RESTORE_SOURCE_PORT:-22}"
  RESTORE_SOURCE_APP_DIR="${YTS_RESTORE_SOURCE_APP_DIR:-/var/www/lxc.kmerhosting.com}"
  [[ -r "$YTS_RESTORE_SSH_KEY" ]] || die "Restore SSH key is not readable: $YTS_RESTORE_SSH_KEY"
  command -v ssh >/dev/null 2>&1 || die "OpenSSH client is required for restore mode"
  YTS_SOURCE_ENV_FILE="$(mktemp /tmp/yourtinyserver-source-env.XXXXXX)"
  chmod 600 "$YTS_SOURCE_ENV_FILE"
  trap 'rm -f "$YTS_SOURCE_ENV_FILE"' EXIT
  ssh -i "$YTS_RESTORE_SSH_KEY" -p "$RESTORE_SOURCE_PORT" \
    -o BatchMode=yes -o StrictHostKeyChecking=accept-new \
    "$RESTORE_SOURCE_USER@$YTS_RESTORE_FROM_HOST" \
    "test -r '$RESTORE_SOURCE_APP_DIR/.env' && cat '$RESTORE_SOURCE_APP_DIR/.env'" \
    > "$YTS_SOURCE_ENV_FILE" \
    || die "Unable to read the application configuration from the previous VPS"
fi

SERVER_IPV4="$(public_ipv4)"
EXISTING_APP_DOMAIN="${YTS_APP_DOMAIN:-$(existing_env APP_URL)}"
EXISTING_APP_DOMAIN="${EXISTING_APP_DOMAIN#https://}"
EXISTING_APP_DOMAIN="${EXISTING_APP_DOMAIN%/}"
EXISTING_LXD_DOMAIN="${YTS_LXD_DOMAIN:-$(existing_env YTS_LXD_DOMAIN)}"
EXISTING_ADMIN_EMAIL="${YTS_ACME_EMAIL:-$(existing_env YTS_ACME_EMAIL)}"
printf '\nYourTinyServer requires two DNS-only A records pointing to %s.\n' "$SERVER_IPV4"
printf 'Example: app.example.com -> %s and lxd.example.com -> %s\n' "$SERVER_IPV4" "$SERVER_IPV4"
printf 'Do not enable a CDN proxy on the LXD record because the UI/API uses port %s and mutual TLS.\n\n' "$LXD_PORT"

read_value "Application domain (without https://)" APP_DOMAIN "$EXISTING_APP_DOMAIN"
read_value "LXD UI domain (without https://)" LXD_DOMAIN "$EXISTING_LXD_DOMAIN"
read_value "Administrator email for TLS" ADMIN_EMAIL "$EXISTING_ADMIN_EMAIL"
valid_domain "$APP_DOMAIN" || die "Invalid application domain"
valid_domain "$LXD_DOMAIN" || die "Invalid LXD domain"
[[ "$APP_DOMAIN" != "$LXD_DOMAIN" ]] || die "Application and LXD UI must use different domains"
[[ "$ADMIN_EMAIL" == *@*.* ]] || die "Invalid administrator email"

log "Checking DNS"
check_dns "$APP_DOMAIN" "$SERVER_IPV4"
check_dns "$LXD_DOMAIN" "$SERVER_IPV4"

printf '\nSupabase PostgreSQL connection (Database settings -> Connection string).\n'
read_value "PG host" PGHOST "$(existing_env PGHOST)"
read_value "PG port" PGPORT "$(env_or_default PGPORT 5432)"
read_value "PG database" PGDATABASE "$(env_or_default PGDATABASE postgres)"
read_value "PG user" PGUSER "$(existing_env PGUSER)"
read_secret "PG password" PGPASSWORD
PGPASSWORD="${PGPASSWORD:-$(existing_env PGPASSWORD)}"
[[ -n "$PGHOST" && -n "$PGUSER" && -n "$PGPASSWORD" ]] || die "Supabase database credentials are required"

printf '\nMailtrap transactional email configuration.\n'
read_secret "Mailtrap API token (optional)" MAILTRAP_TOKEN
MAILTRAP_TOKEN="${MAILTRAP_TOKEN:-$(existing_env MAILTRAP_TOKEN)}"
read_value "Verified sender email" MAILTRAP_SENDER_EMAIL "$(env_or_default MAILTRAP_SENDER_EMAIL support@kmerhosting.com)"
read_value "Sender name" MAILTRAP_SENDER_NAME "$(env_or_default MAILTRAP_SENDER_NAME KmerHosting)"

DASHBOARD_SSO_EXCHANGE_URL="${DASHBOARD_SSO_EXCHANGE_URL:-$(env_or_default DASHBOARD_SSO_EXCHANGE_URL https://igihzeyfgwhnuiflamvn.supabase.co/functions/v1/dashboard-sso-exchange)}"
KH_CENTRAL_BILLING_URL="${KH_CENTRAL_BILLING_URL:-$(env_or_default KH_CENTRAL_BILLING_URL https://igihzeyfgwhnuiflamvn.supabase.co/functions/v1/dashboard-billing)}"
KH_CENTRAL_BILLING_KEY="${KH_CENTRAL_BILLING_KEY:-$(existing_env KH_CENTRAL_BILLING_KEY)}"

DASHBOARD_SSO_EXCHANGE_URL="${DASHBOARD_SSO_EXCHANGE_URL%/}"
KH_CENTRAL_BILLING_URL="${KH_CENTRAL_BILLING_URL%/}"
DASHBOARD_SSO_EXCHANGE_URL="${DASHBOARD_SSO_EXCHANGE_URL/%\/dash-sso-exchange/\/dashboard-sso-exchange}"
KH_CENTRAL_BILLING_URL="${KH_CENTRAL_BILLING_URL/%\/dash-billing/\/dashboard-billing}"

if [[ -z "$KH_CENTRAL_BILLING_KEY" && "$YTS_NONINTERACTIVE" != "true" ]]; then
  read_secret "KmerHosting central billing service key" KH_CENTRAL_BILLING_KEY
fi
[[ -n "$KH_CENTRAL_BILLING_KEY" ]] || die "KH_CENTRAL_BILLING_KEY is required for central KmerHosting credit"

log "Installing system packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y ca-certificates curl git gnupg jq nginx snapd ufw postgresql-client openssh-client sshpass \
  build-essential pkg-config cmake unzip

# Build tools: the Rust toolchain (server) and Bun (interface). PM2 and Node are no longer needed.
export PATH="/root/.cargo/bin:/root/.bun/bin:$PATH"
if ! command -v cargo >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh
  sh /tmp/rustup-init.sh -y --profile minimal --default-toolchain stable
fi
if ! command -v bun >/dev/null 2>&1; then
  curl -fsSL https://bun.sh/install -o /tmp/bun-install.sh
  bash /tmp/bun-install.sh
fi

log "Checking Supabase connection"
PGSSLMODE="${YTS_PGSSLMODE:-$(existing_env PGSSLMODE)}"
PGSSLMODE="${PGSSLMODE:-require}"
export PGPASSWORD PGSSLMODE
psql -v ON_ERROR_STOP=1 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" -Atqc "select 1" >/dev/null

log "Installing and configuring LXD"
if ! snap list lxd >/dev/null 2>&1; then
  snap install lxd --channel=5.21/stable
fi
snap wait system seed.loaded >/dev/null 2>&1 || true

if ! lxc storage list --format csv 2>/dev/null | grep -q '^default,'; then
  lxd init --preseed <<'YAML'
config: {}
networks: []
storage_pools:
- name: default
  driver: dir
profiles:
- name: default
  devices:
    root:
      path: /
      pool: default
      type: disk
YAML
fi

if ! lxc project show "$LXD_PROJECT" --project default >/dev/null 2>&1; then
  if ! timeout 45 lxc project create "$LXD_PROJECT" --project default \
      -c features.images=true \
      -c features.profiles=true \
      -c features.storage.volumes=true \
      -c features.networks=false \
      -c features.storage.buckets=true; then
    warn "LXD project API timed out; creating the empty project through the local LXD database"
    if ! lxc project show "$LXD_PROJECT" --project default >/dev/null 2>&1; then
      lxd sql global "insert into projects(name,description) select '$LXD_PROJECT','YourTinyServer project' where not exists (select 1 from projects where name='$LXD_PROJECT');
        insert into projects_config(project_id,key,value) select id,'features.images','true' from projects where name='$LXD_PROJECT' and not exists (select 1 from projects_config pc where pc.project_id=projects.id and pc.key='features.images');
        insert into projects_config(project_id,key,value) select id,'features.profiles','true' from projects where name='$LXD_PROJECT' and not exists (select 1 from projects_config pc where pc.project_id=projects.id and pc.key='features.profiles');
        insert into projects_config(project_id,key,value) select id,'features.storage.volumes','true' from projects where name='$LXD_PROJECT' and not exists (select 1 from projects_config pc where pc.project_id=projects.id and pc.key='features.storage.volumes');
        insert into projects_config(project_id,key,value) select id,'features.networks','false' from projects where name='$LXD_PROJECT' and not exists (select 1 from projects_config pc where pc.project_id=projects.id and pc.key='features.networks');
        insert into projects_config(project_id,key,value) select id,'features.storage.buckets','true' from projects where name='$LXD_PROJECT' and not exists (select 1 from projects_config pc where pc.project_id=projects.id and pc.key='features.storage.buckets');"
    fi
  fi
fi

# Keep profiles and instances isolated while inheriting the host bridge from
# the default project. This avoids project uplink restrictions on fresh LXD.
lxc project set "$LXD_PROJECT" features.networks=false --project default

if ! lxc network show lxdbr0 --project default >/dev/null 2>&1; then
  lxc network create lxdbr0 --project default \
    ipv4.address=10.241.35.1/24 ipv4.nat=true ipv6.address=auto ipv6.nat=true
else
  LXD_IPV4_ADDRESS="$(lxc network get lxdbr0 ipv4.address --project default)"
  [[ "$LXD_IPV4_ADDRESS" == "10.241.35.1/24" ]] || \
    die "Existing lxdbr0 uses $LXD_IPV4_ADDRESS; YourTinyServer requires 10.241.35.1/24."
fi

ensure_project_default_profile() {
  if lxc profile show default --project "$LXD_PROJECT" </dev/null >/dev/null 2>&1; then
    return
  fi

  if ! timeout 30 lxc profile create default --project "$LXD_PROJECT" </dev/null; then
    warn "LXD default profile API timed out; creating it through the local LXD database"
    lxd sql global "insert into profiles(name,description,project_id)
      select 'default','Default project profile required by remote images',id
      from projects where name='$LXD_PROJECT'
      and not exists (select 1 from profiles p where p.project_id=projects.id and p.name='default');"
  fi

  lxc profile show default --project "$LXD_PROJECT" </dev/null >/dev/null
}

validate_lxd_runtime() {
  local test_instance
  test_instance="yts-install-profile-test-$(date +%s)"

  lxc delete "$test_instance" --project "$LXD_PROJECT" --force </dev/null >/dev/null 2>&1 || true

  if ! lxc init ubuntu:24.04 "$test_instance" --project "$LXD_PROJECT" --profile "LXC 4G" </dev/null; then
    lxc delete "$test_instance" --project "$LXD_PROJECT" --force </dev/null >/dev/null 2>&1 || true
    die "LXD runtime validation failed. The project profiles exist but ubuntu:24.04 cannot be initialized with LXC 4G."
  fi

  lxc config show "$test_instance" --project "$LXD_PROJECT" --expanded </dev/null >/dev/null
  lxc delete "$test_instance" --project "$LXD_PROJECT" --force </dev/null
}

ensure_project_default_profile

create_profile() {
  local name="$1" cpu="$2" memory="$3" disk="$4" traffic="$5" snapshots="$6" price="$7"
  if ! lxc profile show "$name" --project "$LXD_PROJECT" >/dev/null 2>&1; then
    if ! timeout 30 lxc profile create "$name" --project "$LXD_PROJECT"; then
      lxd sql global "insert into profiles(name,description,project_id) select '$name','',id from projects where name='$LXD_PROJECT' and not exists (select 1 from profiles p where p.project_id=projects.id and p.name='$name');"
    fi
  fi
  # security.nesting is required, not only for Docker in the guest: on Ubuntu 22.04 hosts LXD's
  # AppArmor profile without it denies the mounts systemd 259+ uses for credentials, and Ubuntu
  # 26.04 guests then fail to boot (#369).
  lxc profile set "$name" limits.cpu="$cpu" limits.memory="$memory" limits.processes=4096 security.nesting=true \
    security.syscalls.intercept.mknod=true security.syscalls.intercept.setxattr=true \
    snapshots.expiry=4w user.traffic="$traffic" user.snapshots="$snapshots" user.price="\$$price/month" \
    --project "$LXD_PROJECT"
  lxc profile device remove "$name" eth0 --project "$LXD_PROJECT" >/dev/null 2>&1 || true
  # MAC filtering and port isolation (no traffic between customer servers, host still reachable)
  # hold for every server. ipv4.address and security.ipv4_filtering are per server: the app sets
  # them on each instance's eth0 override with the allocated address (ensureInstanceNetworkIsolation).
  lxc profile device add "$name" eth0 nic network=lxdbr0 name=eth0 limits.ingress=200Mbit limits.egress=200Mbit \
    security.mac_filtering=true security.port_isolation=true --project "$LXD_PROJECT" || true
  lxc profile device remove "$name" root --project "$LXD_PROJECT" >/dev/null 2>&1 || true
  lxc profile device add "$name" root disk pool=default path=/ size="$disk" --project "$LXD_PROJECT" || true
}

create_profile "LXC 512" 1 512MiB 10GiB "1 TB" 1 1.49
create_profile "LXC 1G" 1 1GiB 20GiB "2 TB" 1 1.99
create_profile "LXC 2G" 1 2GiB 30GiB "3 TB" 2 2.99
create_profile "LXC 4G" 2 4GiB 50GiB "5 TB" 3 4.99
create_profile "LXC 8G" 4 8GiB 100GiB "8 TB" 5 8.99
create_profile "LXC 12G" 6 12GiB 120GiB "12 TB" 7 12.99
create_profile "LXC 16G" 8 16GiB 150GiB "16 TB" 9 14.99

validate_lxd_runtime

lxc config set core.https_address ":$LXD_PORT"
lxc config set core.https_allowed_origin "https://$LXD_DOMAIN:$LXD_PORT"
lxc config set core.https_allowed_credentials true
lxc config set acme.email "$ADMIN_EMAIL"
lxc config set acme.agree_tos true

if lxc auth group list >/dev/null 2>&1; then
  lxc auth group show admins >/dev/null 2>&1 || lxc auth group create admins
  lxc auth group permission add admins server admin >/dev/null 2>&1 || true
fi

log "Configuring firewall and forwarding"
DEFAULT_IFACE="$(ip route show default | awk 'NR==1 {print $5}')"
ufw allow OpenSSH
ufw allow 80/tcp
ufw allow 443/tcp
ufw allow "$LXD_PORT/tcp"
ufw allow "$SSH_PORT_START:$PAID_PORT_END/tcp"
# Each server also gets its SSH port number on UDP, forwarded by LXD (NAT), so it is routed traffic.
ufw route allow proto udp to 10.241.35.0/24 port "$SSH_PORT_START:$PAID_PORT_END"
# Paid servers also get extra public ports (TCP and UDP), forwarded by LXD in NAT mode: 20000-27589.
ufw route allow proto tcp to 10.241.35.0/24 port 20000:27589 comment "LXC server extra ports"
ufw route allow proto udp to 10.241.35.0/24 port 20000:27589 comment "LXC server extra ports"
ufw allow in on lxdbr0 to any port 53 proto udp
ufw allow in on lxdbr0 to any port 53 proto tcp
ufw allow in on lxdbr0 to any port 67 proto udp
ufw allow in on lxdbr0 to any port 547 proto udp
ufw route allow in on lxdbr0 out on "$DEFAULT_IFACE"
ufw route allow in on "$DEFAULT_IFACE" out on lxdbr0
ufw --force enable

log "Downloading the application"
install -d -m 0755 "$(dirname "$APP_DIR")"
if [[ -d "$APP_DIR/.git" ]]; then
  git -C "$APP_DIR" pull --ff-only
elif [[ -e "$APP_DIR" ]]; then
  die "$APP_DIR already exists and is not a Git checkout. Move it aside or set YTS_APP_DIR."
else
  git clone --depth 1 "$REPOSITORY" "$APP_DIR"
fi
SCHEMA_DIR="$APP_DIR/.schema"
if [[ -d "$SCHEMA_DIR/.git" ]]; then
  # An older install checked out KmerHosting/lxc-hosting here: switch it to the schema repository.
  git -C "$SCHEMA_DIR" remote set-url origin "$SCHEMA_REPOSITORY"
  git -C "$SCHEMA_DIR" sparse-checkout set lxc
  git -C "$SCHEMA_DIR" fetch --depth 1 origin "$SCHEMA_REF"
  git -C "$SCHEMA_DIR" checkout -q FETCH_HEAD
else
  git clone --depth 1 --branch "$SCHEMA_REF" --filter=blob:none --sparse "$SCHEMA_REPOSITORY" "$SCHEMA_DIR"
  git -C "$SCHEMA_DIR" sparse-checkout set lxc
fi
SCHEMA_SQL="$SCHEMA_DIR/lxc/supabase"
[[ -f "$SCHEMA_SQL/bootstrap.sql" ]] || die "The schema checkout has no lxc/supabase/bootstrap.sql ($SCHEMA_REPOSITORY)"

log "Writing application configuration"
YTS_SESSION_SECRET="$(env_or_default YTS_SESSION_SECRET "$(openssl rand -hex 32)")"
YTS_OTP_SECRET="$(env_or_default YTS_OTP_SECRET "$(openssl rand -hex 32)")"
YTS_TERMINAL_SECRET="$(env_or_default YTS_TERMINAL_SECRET "$(openssl rand -hex 32)")"
YTS_TERMINAL_PORT="$(env_or_default YTS_TERMINAL_PORT 3051)"
EMAIL_SUBJECT_PREFIX="$(env_or_default EMAIL_SUBJECT_PREFIX '[KmerHosting]')"
MAILU_LOCAL_FALLBACK="$(env_or_default MAILU_LOCAL_FALLBACK false)"
MAILU_SMTP_CONTAINER="$(existing_env MAILU_SMTP_CONTAINER)"
ENV_FILE="$APP_DIR/.env.new"
umask 077
: > "$ENV_FILE"
write_env PGHOST "$PGHOST"
write_env PGPORT "$PGPORT"
write_env PGDATABASE "$PGDATABASE"
write_env PGUSER "$PGUSER"
write_env PGPASSWORD "$PGPASSWORD"
write_env PGSSLMODE "$PGSSLMODE"
write_env DASHBOARD_SSO_EXCHANGE_URL "$DASHBOARD_SSO_EXCHANGE_URL"
write_env KH_CENTRAL_BILLING_URL "$KH_CENTRAL_BILLING_URL"
write_env KH_CENTRAL_BILLING_KEY "$KH_CENTRAL_BILLING_KEY"
write_env APP_URL "https://$APP_DOMAIN"
write_env YTS_PUBLIC_ORIGIN "https://$APP_DOMAIN"
write_env YTS_SESSION_SECRET "$YTS_SESSION_SECRET"
write_env YTS_OTP_SECRET "$YTS_OTP_SECRET"
write_env YTS_TERMINAL_SECRET "$YTS_TERMINAL_SECRET"
write_env YTS_TERMINAL_PORT "$YTS_TERMINAL_PORT"
write_env MAILTRAP_TOKEN "$MAILTRAP_TOKEN"
write_env MAILTRAP_SENDER_EMAIL "$MAILTRAP_SENDER_EMAIL"
write_env MAILTRAP_SENDER_NAME "$MAILTRAP_SENDER_NAME"
write_env EMAIL_SUBJECT_PREFIX "$EMAIL_SUBJECT_PREFIX"
write_env MAILU_LOCAL_FALLBACK "$MAILU_LOCAL_FALLBACK"
write_env MAILU_SMTP_CONTAINER "$MAILU_SMTP_CONTAINER"
write_env YTS_LXD_DOMAIN "$LXD_DOMAIN"
write_env YTS_ACME_EMAIL "$ADMIN_EMAIL"
write_env YTS_RESERVED_DOMAINS "$APP_DOMAIN,$LXD_DOMAIN"
chmod 600 "$ENV_FILE"
mv -f "$ENV_FILE" "$APP_DIR/.env"
ENV_FILE=""
umask 022

log "Initializing Supabase schema"
SCHEMA_EXISTS="$(psql -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" -Atqc "select to_regclass('public.yts_users') is not null")"
SCHEMA_BOOTSTRAPPED=false
if [[ "$SCHEMA_EXISTS" != "t" ]]; then
  psql --single-transaction -v ON_ERROR_STOP=1 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" -f "$SCHEMA_SQL/bootstrap.sql"
  SCHEMA_BOOTSTRAPPED=true
fi

psql --single-transaction -v ON_ERROR_STOP=1 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" <<'SQL'
create table if not exists public.yts_schema_migrations (
  version text primary key,
  applied_at timestamptz not null default now()
);
alter table public.yts_schema_migrations enable row level security;
revoke all on table public.yts_schema_migrations from anon, authenticated;
SQL

# Installations created before migration tracking already contain the current
# schema. Baseline only the known historical files, never future migrations.
CURRENT_SCHEMA="$(psql -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" -Atqc "
  select
    to_regclass('public.yts_jobs') is not null
    and to_regclass('public.yts_instance_domains') is not null
    and exists (select 1 from information_schema.columns where table_schema='public' and table_name='yts_orders' and column_name='managed')
    and exists (select 1 from information_schema.columns where table_schema='public' and table_name='yts_instances' and column_name='billing_months')
    and exists (select 1 from information_schema.columns where table_schema='public' and table_name='yts_otp_challenges' and column_name='purpose')
    and to_regclass('public.yts_contact_messages') is null")"
if [[ "$SCHEMA_BOOTSTRAPPED" == true || "$CURRENT_SCHEMA" == "t" ]]; then
  log "Recording the existing database schema baseline"
  for migration_name in "${BASELINE_MIGRATIONS[@]}"; do
    psql -v ON_ERROR_STOP=1 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" -c \
      "insert into public.yts_schema_migrations(version) values ('$migration_name') on conflict do nothing" >/dev/null
  done
fi

for migration in "$SCHEMA_SQL"/migrations/*.sql; do
  migration_name="$(basename "$migration")"
  migration_applied="$(psql -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" -Atqc \
    "select exists(select 1 from public.yts_schema_migrations where version = '$migration_name')")"
  if [[ "$migration_applied" != "t" ]]; then
    log "Applying database migration $migration_name"
    psql --single-transaction -v ON_ERROR_STOP=1 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" \
      -f "$migration" \
      -c "insert into public.yts_schema_migrations(version) values ('$migration_name') on conflict do nothing"
  fi
done

MAX_VCPU="$(nproc)"
MAX_RAM_MB="$(( $(awk '/MemTotal/ {print int($2/1024)}' /proc/meminfo) - 1024 ))"
(( MAX_RAM_MB >= 512 )) || MAX_RAM_MB=512
MAX_DISK_GB="$(df -BG --output=avail /var/snap/lxd/common/lxd | tail -1 | tr -dc '0-9')"
(( MAX_DISK_GB > 20 )) && MAX_DISK_GB=$((MAX_DISK_GB - 20))
psql -v ON_ERROR_STOP=1 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" \
  -v host_id="$HOST_ID" -v public_ipv4="$SERVER_IPV4" -v max_vcpu="$MAX_VCPU" \
  -v max_ram_mb="$MAX_RAM_MB" -v max_disk_gb="$MAX_DISK_GB" <<'SQL'
insert into public.yts_hosts
  (id,name,public_ipv4,enabled,max_vcpu,max_ram_mb,max_disk_gb,ssh_port_start,ssh_port_end,ipv4_prefix,ipv4_host_start,ipv4_host_end)
values
  (:'host_id','YourTinyServer Host 1',:'public_ipv4',true,:max_vcpu,:max_ram_mb,:max_disk_gb,2202,2354,'10.241.35.',102,254)
on conflict (id) do update set public_ipv4=excluded.public_ipv4,enabled=true,max_vcpu=excluded.max_vcpu,
  max_ram_mb=excluded.max_ram_mb,max_disk_gb=excluded.max_disk_gb,updated_at=now();
alter table public.yts_instances alter column ssh_host drop default;
SQL

if [[ "${YTS_RESTORE_MODE:-false}" == "true" ]]; then
  log "Restoring existing LXD instances from the previous host"
  env \
    PGHOST="$PGHOST" PGPORT="$PGPORT" PGDATABASE="$PGDATABASE" PGUSER="$PGUSER" \
    YTS_RESTORE_FROM_HOST="${YTS_RESTORE_FROM_HOST:-}" \
    YTS_RESTORE_SSH_KEY="${YTS_RESTORE_SSH_KEY:-}" \
    YTS_RESTORE_SOURCE_USER="${YTS_RESTORE_SOURCE_USER:-root}" \
    YTS_RESTORE_SOURCE_PORT="${YTS_RESTORE_SOURCE_PORT:-22}" \
    YTS_RESTORE_SOURCE_PROJECT="${YTS_RESTORE_SOURCE_PROJECT:-$LXD_PROJECT}" \
    YTS_RESTORE_SOURCE_HOST_ID="${YTS_RESTORE_SOURCE_HOST_ID:-$HOST_ID}" \
    YTS_HOST_ID="$HOST_ID" SERVER_IPV4="$SERVER_IPV4" LXD_PROJECT="$LXD_PROJECT" \
    bash "$APP_DIR/ops/restore-existing-host.sh"
fi

log "Configuring Nginx and HTTPS"
sed -e "s#@APP_DOMAIN@#$APP_DOMAIN#g" -e "s#@LXD_DOMAIN@#$LXD_DOMAIN#g" -e "s#@LXD_PORT@#$LXD_PORT#g" \
  "$APP_DIR/deploy/nginx/yourtinyserver.conf" > /etc/nginx/sites-available/yourtinyserver
ln -sfn /etc/nginx/sites-available/yourtinyserver /etc/nginx/sites-enabled/yourtinyserver
nginx -t
systemctl enable --now nginx
systemctl reload nginx
timeout 30 lxc config unset acme.domain >/dev/null 2>&1 || true
timeout 30 lxc config set acme.domain "$LXD_DOMAIN" >/dev/null 2>&1 || warn "LXD ACME domain configuration timed out; continuing with Nginx TLS"
snap list certbot >/dev/null 2>&1 || snap install certbot --classic
certbot --nginx -d "$APP_DOMAIN" --non-interactive --agree-tos --email "$ADMIN_EMAIL" --redirect

log "Building the application and starting its services"
# Builds web/ and server/, installs the systemd units (lxc-hosting, lxc-hosting-terminal) and
# hands over from PM2 when the previous version still ran there.
YTS_APP_DIR="$APP_DIR" bash "$APP_DIR/ops/deploy.sh"

sleep 3
curl -fsS "https://$APP_DOMAIN" >/dev/null || die "Application health check failed. Run: journalctl -u lxc-hosting -n 100"

printf '\n\033[1;32mYourTinyServer installation completed.\033[0m\n'
printf 'Application: https://%s\n' "$APP_DOMAIN"
printf 'LXD UI:      https://%s:%s\n' "$LXD_DOMAIN" "$LXD_PORT"
printf '\nTo generate an LXD UI trust token, run:\n'
printf '  lxc auth identity create tls/lxd-ui --group admins\n'
printf '\nKeep %s/.env private and back up your Supabase project.\n' "$APP_DIR"
