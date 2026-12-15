#!/bin/sh
SLUG='supabase'
VERSION='1.26.08'
ACTION=install
PORT=8111
MINUTES=40
APP_DIR='/opt/kmerhosting-apps/supabase'
COMPOSE_DIR='/opt/kmerhosting-apps/supabase/stack'
APP_DOMAIN='shop.example.com'
APP_URL='https://shop.example.com'

set -eu
umask 022
PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
export PATH DEBIAN_FRONTEND=noninteractive

mkdir -p "$APP_DIR" "/var/log/kmerhosting-apps"
LOG="/var/log/kmerhosting-apps/$SLUG.log"
touch "$LOG"; chmod 600 "$LOG"
exec >>"$LOG" 2>&1
echo "==> $(date -u '+%Y-%m-%dT%H:%M:%SZ') $ACTION $SLUG $VERSION"

step() { echo "==> $*"; }
fail() { echo "ERROR: $*"; exit 1; }

# Random lowercase hex, without depending on openssl.
rand() { head -c 64 /dev/urandom | od -An -tx1 | tr -d ' \n' | cut -c1-"$1"; }

# Keeps a generated secret in $APP_DIR/.env so a retry reuses it.
secret() {
  touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
  grep -q "^$1=" "$APP_DIR/.env" || printf '%s=%s\n' "$1" "$(rand "$2")" >> "$APP_DIR/.env"
}
setenv() {
  touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
  if grep -q "^$1=" "$APP_DIR/.env"; then
    sed -i "s|^$1=.*|$1=$2|" "$APP_DIR/.env"
  else
    printf '%s=%s\n' "$1" "$2" >> "$APP_DIR/.env"
  fi
}
envget() { sed -n "s/^$1=//p" "$APP_DIR/.env" | tail -n 1; }

pkg_install() {
  if command -v apt-get >/dev/null 2>&1; then
    apt-get update -q && apt-get install -y -q "$@"
  elif command -v dnf >/dev/null 2>&1; then
    dnf install -y -q "$@"
  elif command -v yum >/dev/null 2>&1; then
    yum install -y -q "$@"
  elif command -v apk >/dev/null 2>&1; then
    apk add --no-cache "$@"
  elif command -v zypper >/dev/null 2>&1; then
    zypper --non-interactive install "$@"
  elif command -v pacman >/dev/null 2>&1; then
    pacman -Sy --noconfirm --needed "$@"
  else
    fail "No supported package manager"
  fi
}

ensure_tools() {
  missing=""
  for tool in "$@"; do command -v "$tool" >/dev/null 2>&1 || missing="$missing $tool"; done
  [ -z "$missing" ] && return 0
  step "Installing$missing"
  if command -v dnf >/dev/null 2>&1 || command -v yum >/dev/null 2>&1; then
    # Many RHEL-family images ship curl-minimal, which already provides curl.
    for tool in $missing; do pkg_install "$tool" || true; done
  else
    pkg_install ca-certificates $missing
  fi
  for tool in "$@"; do command -v "$tool" >/dev/null 2>&1 || fail "$tool could not be installed"; done
}

start_service() {
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
    systemctl enable --now "$1"
  elif command -v rc-service >/dev/null 2>&1; then
    rc-update add "$1" default >/dev/null 2>&1 || true
    rc-service "$1" start || rc-service "$1" restart
  else
    fail "No service manager to start $1"
  fi
}

# Docker Engine and the Compose plugin from Docker's packages (Alpine: its own packages).
install_docker() {
  if command -v docker >/dev/null 2>&1 && docker compose version >/dev/null 2>&1; then
    start_service docker >/dev/null 2>&1 || true
  else
    step "Installing Docker Engine"
    . /etc/os-release
    case "$ID" in
      ubuntu|debian|fedora|centos)
        ensure_tools curl
        curl -fsSL https://get.docker.com -o /tmp/kmerhosting-get-docker.sh
        sh /tmp/kmerhosting-get-docker.sh
        rm -f /tmp/kmerhosting-get-docker.sh
        ;;
      rocky|almalinux|ol|rhel)
        dnf install -y -q dnf-plugins-core
        dnf config-manager --add-repo https://download.docker.com/linux/centos/docker-ce.repo
        dnf install -y -q docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
        ;;
      alpine)
        apk add --no-cache docker docker-cli-compose
        ;;
      *)
        fail "Docker is not supported on $ID by this installer"
        ;;
    esac
    start_service docker
  fi
  i=0
  until docker info >/dev/null 2>&1; do
    i=$((i + 1)); [ "$i" -gt 60 ] && fail "Docker did not start"
    sleep 2
  done
  docker compose version >/dev/null 2>&1 || fail "Docker Compose is not available"
}

# Fails when something else already listens on the app port. Checked on the first attempt
# only: on a retry the port may already be used by this app.
assert_port_free() {
  if [ -f "$APP_DIR/.port-checked" ]; then return 0; fi
  ensure_tools curl
  rc=0
  curl -s -m 3 -o /dev/null "http://127.0.0.1:$1/" || rc=$?
  [ "$rc" -eq 7 ] || fail "Port $1 is already used on this server. Stop that service, then retry."
  touch "$APP_DIR/.port-checked"
}

# Waits until the app answers HTTP on its port (any status below 500).
wait_http() {
  step "Waiting for the app on port $1"
  deadline=$(( $(date +%s) + $2 * 60 ))
  while [ "$(date +%s)" -lt "$deadline" ]; do
    code="$(curl -s -o /dev/null -m 10 -w '%{http_code}' "http://127.0.0.1:$1/" || true)"
    case "$code" in
      2??|3??|4??) step "App answered with HTTP $code"; return 0 ;;
    esac
    sleep 5
  done
  fail "The app did not answer on port $1 in time"
}

compose() { (cd "$COMPOSE_DIR" && docker compose -p "kh-$SLUG" "$@"); }

write_credentials() {
  umask 077
  cat > "$APP_DIR/credentials.txt"
  umask 022
}

mark_installed() { date -u '+%Y-%m-%dT%H:%M:%SZ' > "$APP_DIR/.installed"; step "Installed"; }


install_docker
assert_port_free "$PORT"
ensure_tools git openssl
if [ ! -f "$COMPOSE_DIR/docker-compose.yml" ]; then
  rm -rf "$APP_DIR/repo" "$COMPOSE_DIR"
  git clone --depth 1 --filter=blob:none --sparse --branch v1.26.08 https://github.com/supabase/supabase "$APP_DIR/repo"
  git -C "$APP_DIR/repo" sparse-checkout set docker
  cp -R "$APP_DIR/repo/docker" "$COMPOSE_DIR"
  rm -rf "$APP_DIR/repo"
fi
cd "$COMPOSE_DIR"
if [ ! -f .env ]; then
  cp .env.example .env
  sh ./utils/generate-keys.sh --update-env
fi
chmod 600 .env
set_supabase() { if grep -q "^$1=" .env; then sed -i "s|^$1=.*|$1=$2|" .env; else printf '%s=%s\n' "$1" "$2" >> .env; fi; }
set_supabase SUPABASE_PUBLIC_URL "$APP_URL"
set_supabase API_EXTERNAL_URL "$APP_URL/auth/v1"
set_supabase SITE_URL "$APP_URL"
set_supabase KONG_HTTP_PORT 8111
set_supabase KONG_HTTPS_PORT 8112
set_supabase POOLER_TENANT_ID kmerhosting
set_supabase DASHBOARD_USERNAME supabase
step "Pulling Supabase images"
compose pull --quiet
step "Starting Supabase"
compose up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Supabase Studio: $APP_URL
  User: $(sed -n 's/^DASHBOARD_USERNAME=//p' "$COMPOSE_DIR/.env")
  Password: $(sed -n 's/^DASHBOARD_PASSWORD=//p' "$COMPOSE_DIR/.env")

API URL: $APP_URL
  Anon key: $(sed -n 's/^ANON_KEY=//p' "$COMPOSE_DIR/.env")
  Service role key (keep it secret): $(sed -n 's/^SERVICE_ROLE_KEY=//p' "$COMPOSE_DIR/.env")

Postgres password: $(sed -n 's/^POSTGRES_PASSWORD=//p' "$COMPOSE_DIR/.env")
Settings: $COMPOSE_DIR/.env

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
