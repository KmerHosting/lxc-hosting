#!/usr/bin/env bash
set -Eeuo pipefail

# Builds the checkout in APP_DIR and switches the services to it. install.sh runs it; run it
# again after `git pull` to update. Each build is copied to .releases/<commit> and .live points
# at it, so a build in progress never replaces the binary the running services use (the layout
# the PM2 ecosystem file read).

APP_DIR="${YTS_APP_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
KEEP_RELEASES="${YTS_KEEP_RELEASES:-5}"
export PATH="/root/.cargo/bin:/root/.bun/bin:$PATH"

log() { printf '\n\033[1;32m==> %s\033[0m\n' "$*"; }
die() { printf '\n\033[1;31mError: %s\033[0m\n' "$*" >&2; exit 1; }

[[ "${EUID:-$(id -u)}" -eq 0 ]] || die "Run as root."
command -v cargo >/dev/null 2>&1 || die "cargo is missing (install.sh installs the Rust toolchain)."
command -v bun >/dev/null 2>&1 || die "bun is missing (install.sh installs it)."
[[ -f "$APP_DIR/.env" ]] || die "Missing $APP_DIR/.env (run install.sh first)."

cd "$APP_DIR"
COMMIT="$(git rev-parse --short=12 HEAD)"

log "Building the interface"
# @kmerhosting/i18n comes from its Git tag without dist/: build it first (as the CI does).
(cd web && bun install --frozen-lockfile && bun run i18n:build && bun run build)

log "Building the server (the interface is embedded in the binary)"
(cd server && cargo build --release --locked)

RELEASE="$APP_DIR/.releases/$COMMIT"
install -d -m 0755 "$RELEASE"
install -m 0755 server/target/release/lxc-hosting "$RELEASE/lxc-hosting.new"
mv -f "$RELEASE/lxc-hosting.new" "$RELEASE/lxc-hosting"
ln -sfn "$RELEASE" "$APP_DIR/.live.new"
mv -Tf "$APP_DIR/.live.new" "$APP_DIR/.live"

log "Installing the systemd units"
for unit in lxc-hosting.service lxc-hosting-terminal.service; do
  sed "s#@APP_DIR@#$APP_DIR#g" "deploy/systemd/$unit" > "/etc/systemd/system/$unit.new"
  mv -f "/etc/systemd/system/$unit.new" "/etc/systemd/system/$unit"
done
systemctl daemon-reload

# A host still running the TypeScript app under PM2 hands its two processes over here.
if command -v pm2 >/dev/null 2>&1 && pm2 describe lxc.kmerhosting.com >/dev/null 2>&1; then
  log "Stopping the PM2 processes of the previous version"
  pm2 delete lxc.kmerhosting.com lxc.kmerhosting.com-terminal >/dev/null 2>&1 || true
  pm2 save >/dev/null 2>&1 || true
fi

log "Restarting the services"
systemctl enable lxc-hosting.service lxc-hosting-terminal.service >/dev/null
systemctl restart lxc-hosting.service lxc-hosting-terminal.service

# Keep the newest releases (the live one always stays).
find "$APP_DIR/.releases" -mindepth 1 -maxdepth 1 -type d -printf '%T@ %p\n' | sort -rn \
  | tail -n "+$((KEEP_RELEASES + 1))" | cut -d' ' -f2- | while read -r old; do
    [[ "$(readlink -f "$APP_DIR/.live")" == "$(readlink -f "$old")" ]] || rm -rf -- "$old"
  done

sleep 2
systemctl is-active --quiet lxc-hosting.service || die "lxc-hosting did not start. Run: journalctl -u lxc-hosting -n 100"
systemctl is-active --quiet lxc-hosting-terminal.service || die "lxc-hosting-terminal did not start. Run: journalctl -u lxc-hosting-terminal -n 100"
printf 'Deployed %s\n' "$COMMIT"
