#!/bin/bash
# Rules of an LXD host that runs customer VPS (idempotent, no VPS is restarted). Run as root on every
# host: a new one, a moved one, or after a change of these files.
#   ops/host/setup-host.sh            host that only runs VPS
#   ops/host/setup-host.sh --portal   host that also runs the VPS portal
set -Eeuo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
PORTAL=0
case "${1:-}" in
  "") ;;
  --portal) PORTAL=1 ;;
  *) echo "usage: $0 [--portal]" >&2; exit 2 ;;
esac

# 1. Kernel limits: all containers share one host user, the defaults run out at about 60 VPS.
echo "fs.inotify.max_user_instances = 8192" >/etc/sysctl.d/99-zz-lxc-inotify.conf
echo "kernel.keys.maxkeys = 20000" >/etc/sysctl.d/99-lxc-keyring.conf
sysctl -q -p /etc/sysctl.d/99-zz-lxc-inotify.conf -p /etc/sysctl.d/99-lxc-keyring.conf

# 2. Hourly scripts of the provider's image: they empty the disk cache and trim the whole disk while
#    customers work. The weekly fstrim.timer stays.
for f in free fstrim; do
  if [ -f "/etc/cron.hourly/$f" ] && grep -qE 'drop_caches|fstrim' "/etc/cron.hourly/$f"; then rm -f "/etc/cron.hourly/$f"; fi
done

# 3. Host services before the VPS (kept after a reboot). To undo: CPUWeight=100 MemoryLow=0,
#    never "systemctl revert", which also removes other drop-ins.
prio() { # unit cpu-weight memory
  systemctl cat "$1" >/dev/null 2>&1 || return 0
  systemctl set-property "$1" "CPUWeight=$2" "MemoryLow=$3"
}
prio system.slice 2000 320M
if [ "$PORTAL" = 1 ]; then
  prio init.scope 1000 180M
  prio lxc-hosting.service 1000 256M
  prio lxc-hosting-terminal.service 500 16M
  prio nginx.service 1000 48M
else
  # The portal drives this host over SSH.
  systemctl set-property user.slice CPUWeight=1000
  prio ssh.service 500 16M
  prio nginx.service 1000 64M
fi

# 4. Paid VPS before Free VPS.
install -m 0755 "$HERE/kh-vps-priority.sh" /usr/local/sbin/kh-vps-priority
install -m 0644 "$HERE/kh-vps-priority.service" "$HERE/kh-vps-priority.timer" /etc/systemd/system/

# 5. ClamAV only during an Instant Deploy scan.
clamav=0
if systemctl cat clamav-daemon.socket >/dev/null 2>&1; then
  clamav=1
  install -m 0755 "$HERE/kh-clamd-idle.sh" /usr/local/sbin/kh-clamd-idle
  install -m 0644 "$HERE/kh-clamd-idle.service" "$HERE/kh-clamd-idle.timer" /etc/systemd/system/
  # A signature update must not start it: it reads the new signatures at its next start.
  # The test of new signatures loads the whole database (600 MB): off, the files are signed anyway.
  if [ -f /etc/clamav/freshclam.conf ]; then
    sed -i -e 's/^NotifyClamd/#NotifyClamd/' -e '/^TestDatabases/d' /etc/clamav/freshclam.conf
    echo "TestDatabases no" >>/etc/clamav/freshclam.conf
    systemctl try-restart clamav-freshclam.service
  fi
fi
systemctl daemon-reload
systemctl enable --now kh-vps-priority.timer
if [ "$clamav" = 1 ]; then
  # "disable" also disables the socket (Also=), so the socket is enabled afterwards.
  systemctl disable clamav-daemon.service >/dev/null 2>&1 || true
  systemctl enable clamav-daemon.socket >/dev/null 2>&1
  systemctl is-active --quiet clamav-daemon.service || systemctl start clamav-daemon.socket
  systemctl enable --now kh-clamd-idle.timer
fi
echo "host setup done"
