#!/bin/bash
# Gives paid VPS priority over Free VPS on an LXD host. Run every minute by kh-vps-priority.timer,
# so it also covers new VPS, restarted VPS, plan changes and host reboots.
#
# The plan is read from the memory limit of the container (Free VPS: 256 MiB, paid plans: more).
# LXD and the database are not called: this must keep working when the host is overloaded.
#   Free VPS            CPU weight 100   no protected memory
#   paid, under 2 GiB   CPU weight 400
#   paid, 2 GiB and up  CPU weight 800
# Protected memory (memory.low) of a paid VPS: 1/8 of its plan, from 96 MiB to 512 MiB, and at most
# one third of the host memory for all paid VPS together.
set -u
CG="${KH_CGROUP_ROOT:-/sys/fs/cgroup}"
MEMINFO="${KH_MEMINFO:-/proc/meminfo}"
PREFIX="lxc.payload.lxc-vps-hosting_"
MIB=1048576
FREE_MAX=$((256 * MIB))

host_ram=0
while read -r key value _; do
  [ "$key" = "MemTotal:" ] && host_ram=$((value * 1024)) && break
done <"$MEMINFO"

put() { # file value: write only on a change; the container may stop at any time
  local now=""
  { read -r now <"$1"; } 2>/dev/null || return 0
  [ "$now" = "$2" ] || { echo "$2" >"$1"; } 2>/dev/null || true
}

declare -A weight low
total=0
for dir in "$CG/$PREFIX"*; do
  max=""
  { read -r max <"$dir/memory.max"; } 2>/dev/null || continue
  # No limit yet (container starting): next run.
  [[ "$max" =~ ^[0-9]+$ ]] || continue
  if [ "$max" -le "$FREE_MAX" ]; then
    weight[$dir]=100
    low[$dir]=0
    continue
  fi
  if [ "$max" -ge $((2048 * MIB)) ]; then weight[$dir]=800; else weight[$dir]=400; fi
  share=$((max / 8))
  [ "$share" -lt $((96 * MIB)) ] && share=$((96 * MIB))
  [ "$share" -gt $((512 * MIB)) ] && share=$((512 * MIB))
  low[$dir]=$share
  total=$((total + share))
done

budget=$((host_ram / 3))
for dir in "${!weight[@]}"; do
  value=${low[$dir]}
  # Whole MiB: the kernel rounds to pages, and the value must compare equal on the next run.
  [ "$total" -gt "$budget" ] && value=$((value / MIB * (budget / MIB) / (total / MIB) * MIB))
  put "$dir/cpu.weight" "${weight[$dir]}"
  put "$dir/memory.low" "$value"
done
