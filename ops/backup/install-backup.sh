#!/usr/bin/env bash
# Installs the backup engine and its local store on an LXD host. Safe to run again: the password,
# the settings and the backups that exist are kept. It starts no backup and touches no server.
set -Eeuo pipefail
umask 077
here="$(cd "$(dirname "$0")" && pwd)"
etc=/etc/kmerhosting; data=/var/lib/kh-backup
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT

fetch() { curl -fsSL --retry 3 -o "$tmp/$2" "$1/$2"; echo "$3  $tmp/$2" | sha256sum -c --quiet; }
if [[ "$(restic version 2>/dev/null)" != "restic 0.20.0 "* ]]; then
  fetch https://github.com/restic/restic/releases/download/v0.20.0 restic_0.20.0_linux_amd64.bz2 0ccd9fa7885074a24603b051e01bf9bd8b5e45d6a1791e9d9887e9e9372107f7
  bunzip2 "$tmp/restic_0.20.0_linux_amd64.bz2"
  install -m755 "$tmp/restic_0.20.0_linux_amd64" /usr/local/bin/restic
fi
if [[ "$(rest-server --version 2>/dev/null)" != *"0.15.0"* ]]; then
  fetch https://github.com/restic/rest-server/releases/download/v0.15.0 rest-server_0.15.0_linux_amd64.tar.gz 822e3d7211077305ec358a8c6548ef46307ae53f71bc6a4a6da72ac53e35e007
  tar -xzf "$tmp/rest-server_0.15.0_linux_amd64.tar.gz" -C "$tmp" --no-same-owner
  install -m755 "$tmp"/rest-server_0.15.0_linux_amd64/rest-server /usr/local/bin/rest-server
fi
install -m755 "$here/kh-backup" /usr/local/bin/kh-backup

id kh-backup-store >/dev/null 2>&1 || useradd --system --home-dir "$data" --shell /usr/sbin/nologin kh-backup-store
install -d -m755 "$etc"
install -d -m700 -o kh-backup-store -g kh-backup-store "$data" "$data/store"

[[ -s "$etc/kh-backup.pass" ]] || openssl rand -hex 32 >"$etc/kh-backup.pass"
if [[ ! -s "$etc/kh-backup.env" ]]; then
  login="$(openssl rand -hex 24)"
  printf 'host:{SHA}%s\n' "$(printf %s "$login" | openssl dgst -sha1 -binary | base64)" >"$data/htpasswd"
  chown kh-backup-store: "$data/htpasswd"
  cat >"$etc/kh-backup.env" <<X
RESTIC_REPOSITORY=rest:http://host:$login@127.0.0.1:8123/host/
RESTIC_PASSWORD_FILE=$etc/kh-backup.pass
KH_STORE_DIR=$data/store
KH_RESERVE_GB=${KH_RESERVE_GB:-40}
LXD_PROJECT=${LXD_PROJECT:-lxc-vps-hosting}
X
  [[ -z "${KH_POOL:-}" ]] || echo "KH_POOL=$KH_POOL" >>"$etc/kh-backup.env"
fi
# A store that was moved to another server has no KH_STORE_DIR: no local store is started.
if grep -q '^KH_STORE_DIR=' "$etc/kh-backup.env"; then
  install -m644 "$here"/kh-backup-store.service "$here"/kh-backup-maintain.service "$here"/kh-backup-maintain.timer /etc/systemd/system/
  systemctl daemon-reload
  systemctl enable --now kh-backup-store.service kh-backup-maintain.timer
  for _ in 1 2 3 4 5 6 7 8 9 10; do (: </dev/tcp/127.0.0.1/8123) 2>/dev/null && break; sleep 1; done
fi
set -a; . "$etc/kh-backup.env"; set +a
restic cat config >/dev/null 2>&1 || restic init >/dev/null
restic cat config >/dev/null
echo "Backup engine ready."
