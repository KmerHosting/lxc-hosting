#!/bin/bash
# ClamAV holds about 1 GB. Instant Deploy needs it only during a scan: clamav-daemon.socket starts it
# when clamdscan connects, and this script (kh-clamd-idle.timer) stops it once it is no longer used.
set -u
IDLE_SECONDS=900
systemctl is-active --quiet clamav-daemon.service || exit 0
pgrep -x clamdscan >/dev/null && exit 0
started=$(systemctl show -P ActiveEnterTimestampMonotonic clamav-daemon.service)
read -r up _ </proc/uptime
[ $((${up%.*} - started / 1000000)) -ge "$IDLE_SECONDS" ] || exit 0
systemctl stop clamav-daemon.service
