#!/usr/bin/env bash
set -Eeuo pipefail

# One-command replacement migration. Run this on the NEW VPS as root.
# The old host remains the source of truth for .env, Supabase and LXD disks.

: "${YTS_SOURCE_HOST:?Set YTS_SOURCE_HOST to the old production VPS IP}"
: "${YTS_SOURCE_PASSWORD:?Set YTS_SOURCE_PASSWORD to the old VPS root password}"

SOURCE_USER="${YTS_SOURCE_USER:-root}"
SOURCE_PORT="${YTS_SOURCE_PORT:-22}"
SOURCE_APP_DIR="${YTS_SOURCE_APP_DIR:-/var/www/lxc.kmerhosting.com}"
SOURCE_HOST_ID="${YTS_RESTORE_SOURCE_HOST_ID:-kmerhosting-server-1}"
TARGET_HOST_ID="${YTS_HOST_ID:-$SOURCE_HOST_ID}"
SOURCE_PROJECT="${YTS_RESTORE_SOURCE_PROJECT:-}"
INSTALLER_URL="${YTS_INSTALLER_URL:-https://raw.githubusercontent.com/KmerHosting/lxc-hosting-rust/main/install.sh}"
LXD_PROJECT="lxc-vps-hosting"
KEY_FILE="$(mktemp /run/yts-migration-key.XXXXXX)"
chmod 600 "$KEY_FILE"
rm -f "$KEY_FILE"
ssh-keygen -q -t ed25519 -N '' -f "$KEY_FILE"

cleanup() {
  rm -f "$KEY_FILE" "$KEY_FILE.pub" /run/yts-source-known-hosts
}
source_key_args=(-i "$KEY_FILE" -p "$SOURCE_PORT" -o BatchMode=yes -o StrictHostKeyChecking=accept-new)
password_ssh_args=(-p "$SOURCE_PORT" -o BatchMode=no -o PreferredAuthentications=password -o PubkeyAuthentication=no -o StrictHostKeyChecking=accept-new)

source_password_ssh() {
  SSHPASS="$YTS_SOURCE_PASSWORD" sshpass -e ssh "${password_ssh_args[@]}" "$SOURCE_USER@$YTS_SOURCE_HOST" "$@"
}

source_key_ssh() {
  ssh "${source_key_args[@]}" "$SOURCE_USER@$YTS_SOURCE_HOST" "$@"
}

validate_lxd_runtime() {
  local test_instance
  test_instance="yts-migration-profile-test-$(date +%s)"

  if ! lxc profile show default --project "$LXD_PROJECT" </dev/null >/dev/null 2>&1; then
    lxc profile create default --project "$LXD_PROJECT" </dev/null
  fi

  for profile in default "LXC 512" "LXC 1G" "LXC 2G" "LXC 4G" "LXC 8G" "LXC 12G" "LXC 16G"; do
    lxc profile show "$profile" --project "$LXD_PROJECT" </dev/null >/dev/null
  done

  lxc delete "$test_instance" --project "$LXD_PROJECT" --force </dev/null >/dev/null 2>&1 || true
  lxc init ubuntu:24.04 "$test_instance" --project "$LXD_PROJECT" --profile "LXC 4G" </dev/null
  lxc config show "$test_instance" --project "$LXD_PROJECT" --expanded </dev/null >/dev/null
  lxc delete "$test_instance" --project "$LXD_PROJECT" --force </dev/null
}

# The source runs either this Rust version (systemd) or the TypeScript one (PM2).
SOURCE_STOP="systemctl stop lxc-hosting lxc-hosting-terminal >/dev/null 2>&1 || true; pm2 stop lxc.kmerhosting.com lxc.kmerhosting.com-terminal >/dev/null 2>&1 || true"
SOURCE_START="if systemctl cat lxc-hosting.service >/dev/null 2>&1; then systemctl start lxc-hosting lxc-hosting-terminal; else pm2 start lxc.kmerhosting.com lxc.kmerhosting.com-terminal >/dev/null 2>&1; fi || true"

source_was_stopped=false
on_error() {
  local status=$?
  if [[ "$source_was_stopped" == true ]]; then
    source_key_ssh "$SOURCE_START" || true
    printf '\nMigration failed. The source application was restarted.\n' >&2
  fi
  cleanup
  exit "$status"
}
trap on_error ERR
trap cleanup EXIT

[[ "$(id -u)" -eq 0 ]] || { echo "Run this command as root." >&2; exit 1; }
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq ca-certificates curl openssh-client sshpass git >/dev/null

SOURCE_PUBKEY="$(cat "$KEY_FILE.pub")"
source_password_ssh "install -d -m 700 /root/.ssh; touch /root/.ssh/authorized_keys; chmod 600 /root/.ssh/authorized_keys; grep -qxF '$SOURCE_PUBKEY' /root/.ssh/authorized_keys || printf '%s\\n' '$SOURCE_PUBKEY' >> /root/.ssh/authorized_keys"
if [[ -z "$SOURCE_PROJECT" ]]; then
  if source_key_ssh "lxc project show lxc-vps-hosting --project default >/dev/null"; then
    SOURCE_PROJECT="lxc-vps-hosting"
  elif source_key_ssh "lxc project show yourtinyserver.com --project default >/dev/null"; then
    SOURCE_PROJECT="yourtinyserver.com"
  else
    echo "The source host has neither the current nor legacy YourTinyServer LXD project." >&2
    exit 1
  fi
fi
source_key_ssh "test -r '$SOURCE_APP_DIR/.env'; command -v lxc >/dev/null; lxc project show '$SOURCE_PROJECT' --project default >/dev/null"

SOURCE_APP_URL="$(source_key_ssh "awk -F= '\$1==\"APP_URL\" {print substr(\$0,index(\$0,\"=\")+1)}' '$SOURCE_APP_DIR/.env'")"
[[ -n "$SOURCE_APP_URL" ]] || { echo "APP_URL is missing from the source configuration." >&2; exit 1; }
TARGET_IP="$(curl -4fsS --max-time 10 https://api.ipify.org)"
printf 'Migrating production from %s to %s (%s)\n' "$YTS_SOURCE_HOST" "$TARGET_IP" "$SOURCE_APP_URL"

# Stop only the source control plane. LXD stays running so its disks can be exported.
source_key_ssh "$SOURCE_STOP"
source_was_stopped=true

export YTS_RESTORE_MODE=true
export YTS_NONINTERACTIVE=true
export YTS_RESTORE_FROM_HOST="$YTS_SOURCE_HOST"
export YTS_RESTORE_SSH_KEY="$KEY_FILE"
export YTS_RESTORE_SOURCE_APP_DIR="$SOURCE_APP_DIR"
export YTS_RESTORE_SOURCE_PROJECT="$SOURCE_PROJECT"
export YTS_RESTORE_SOURCE_HOST_ID="$SOURCE_HOST_ID"
export YTS_HOST_ID="$TARGET_HOST_ID"
curl -fsSL "$INSTALLER_URL" -o /run/yourtinyserver-install.sh
bash /run/yourtinyserver-install.sh
validate_lxd_runtime

curl -fsS "$SOURCE_APP_URL" >/dev/null
systemctl is-active --quiet lxc-hosting.service
systemctl is-active --quiet lxc-hosting-terminal.service
lxc list --project lxc-vps-hosting >/dev/null

# Keep the old application stopped; production now runs on the replacement host.
source_key_ssh "sed -i '\\#${SOURCE_PUBKEY}#d' /root/.ssh/authorized_keys" || true
source_was_stopped=false
printf '\nYourTinyServer production migration completed successfully.\n'
printf 'Application: %s\n' "$SOURCE_APP_URL"
