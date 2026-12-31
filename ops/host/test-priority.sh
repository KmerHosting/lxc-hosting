#!/bin/bash
# Test of kh-vps-priority.sh on a fake cgroup tree: no root, no LXD.
set -Eeuo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
mk() { mkdir -p "$t/cg/$1"; echo "$2" >"$t/cg/$1/memory.max"; echo "${3:-100}" >"$t/cg/$1/cpu.weight"; echo "${4:-0}" >"$t/cg/$1/memory.low"; }
run() { echo "MemTotal: $1 kB" >"$t/mem"; KH_CGROUP_ROOT="$t/cg" KH_MEMINFO="$t/mem" bash "$here/kh-vps-priority.sh"; }
want() { local got; got="$(cat "$t/cg/$1/cpu.weight") $(cat "$t/cg/$1/memory.low")"; [ "$got" = "$2 $3" ] || { echo "$1: got $got, want $2 $3" >&2; exit 1; }; }
P=lxc.payload.lxc-vps-hosting_
mk ${P}free01 268435456
mk ${P}down01 268435456 800 536870912   # moved from a paid plan to a Free VPS
mk ${P}t512 536870912
mk ${P}t2g 2147483648
mk ${P}t16g 17179869184
mk ${P}start max
mk lxc.payload.instant-deploy_x 1073741824
run 16777216
want ${P}free01 100 0; want ${P}down01 100 0
want ${P}t512 400 100663296; want ${P}t2g 800 268435456; want ${P}t16g 800 536870912
want ${P}start 100 0; want lxc.payload.instant-deploy_x 100 0
# Small host: the protected memory of all paid VPS stays under one third.
run 1048576
sum=0; for f in "$t"/cg/*/memory.low; do sum=$((sum + $(cat "$f"))); done
[ "$sum" -gt 0 ] && [ "$sum" -le $((1048576 * 1024 / 3)) ] || { echo "protected memory: $sum" >&2; exit 1; }
echo "kh-vps-priority: ok"
