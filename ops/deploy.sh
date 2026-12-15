#!/usr/bin/env bash
set -Eeuo pipefail

# Builds the checkout in APP_DIR and switches the services to it. install.sh runs it; run it
# again after `git pull` to update. Each build is copied to .releases/<commit> and .live points
# at it, so a build in progress never replaces the binary the running services use (the layout
# the PM2 ecosystem file read).
#
# On a server without a compiler, YTS_BINARY names a prebuilt binary instead: the bin/lxc-hosting
# of a GitHub release unpacked in .releases/<tag> (see DEPLOY-PROD.md). Nothing is built; .live
# points at that bin/ folder and the units come from the release's deploy/systemd.

APP_DIR="${YTS_APP_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
KEEP_RELEASES="${YTS_KEEP_RELEASES:-5}"
export PATH="/root/.cargo/bin:/root/.bun/bin:$PATH"

log() { printf '\n\033[1;32m==> %s\033[0m\n' "$*"; }
die() { printf '\n\033[1;31mError: %s\033[0m\n' "$*" >&2; exit 1; }

PREBUILT="${YTS_BINARY:-}"

[[ "${EUID:-$(id -u)}" -eq 0 ]] || die "Run as root."
if [[ -z "$PREBUILT" ]]; then
  command -v cargo >/dev/null 2>&1 || die "cargo is missing (install.sh installs the Rust toolchain)."
  command -v bun >/dev/null 2>&1 || die "bun is missing (install.sh installs it)."
fi
[[ -f "$APP_DIR/.env" ]] || die "Missing $APP_DIR/.env (run install.sh first)."

cd "$APP_DIR"
if [[ -n "$PREBUILT" ]]; then
  [[ -x "$PREBUILT" && "$(basename "$PREBUILT")" == lxc-hosting ]] || die "YTS_BINARY must be an executable lxc-hosting: $PREBUILT"
  LIVE_TARGET="$(cd "$(dirname "$PREBUILT")" && pwd)"
  UNIT_DIR="$(dirname "$LIVE_TARGET")/deploy/systemd"
  [[ -d "$UNIT_DIR" ]] || die "No deploy/systemd next to $LIVE_TARGET."
  COMMIT="$(cat "$(dirname "$LIVE_TARGET")/VERSION" 2>/dev/null || basename "$(dirname "$LIVE_TARGET")")"
  log "Using the prebuilt $COMMIT in $LIVE_TARGET (nothing is built)"
else
  COMMIT="$(git rev-parse --short=12 HEAD)"

  log "Building the interface"
  # @kmerhosting/i18n comes from its Git tag without dist/: build it first (as the CI does).
  (cd web && bun install --frozen-lockfile && bun run i18n:build && bun run build)

  log "Building the server (the interface is embedded in the binary)"
  (cd server && cargo build --release --locked)

  LIVE_TARGET="$APP_DIR/.releases/$COMMIT"
  UNIT_DIR="$APP_DIR/deploy/systemd"
  install -d -m 0755 "$LIVE_TARGET"
  install -m 0755 server/target/release/lxc-hosting "$LIVE_TARGET/lxc-hosting.new"
  mv -f "$LIVE_TARGET/lxc-hosting.new" "$LIVE_TARGET/lxc-hosting"
fi
ln -sfn "$LIVE_TARGET" "$APP_DIR/.live.new"
mv -Tf "$APP_DIR/.live.new" "$APP_DIR/.live"

log "Installing the systemd units"
for unit in lxc-hosting.service lxc-hosting-terminal.service; do
  sed "s#@APP_DIR@#$APP_DIR#g" "$UNIT_DIR/$unit" > "/etc/systemd/system/$unit.new"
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

# Keep the newest releases (the live one always stays). Prebuilt releases are pruned by
# deploy/release-deploy.sh, which knows the previous one too.
[[ -n "$PREBUILT" ]] || find "$APP_DIR/.releases" -mindepth 1 -maxdepth 1 -type d -printf '%T@ %p\n' | sort -rn \
  | tail -n "+$((KEEP_RELEASES + 1))" | cut -d' ' -f2- | while read -r old; do
    [[ "$(readlink -f "$APP_DIR/.live")" == "$(readlink -f "$old")" ]] || rm -rf -- "$old"
  done

sleep 2
systemctl is-active --quiet lxc-hosting.service || die "lxc-hosting did not start. Run: journalctl -u lxc-hosting -n 100"
systemctl is-active --quiet lxc-hosting-terminal.service || die "lxc-hosting-terminal did not start. Run: journalctl -u lxc-hosting-terminal -n 100"
printf 'Deployed %s\n' "$COMMIT"
