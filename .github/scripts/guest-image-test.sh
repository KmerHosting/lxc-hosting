#!/usr/bin/env bash
# Provisions one LXD container the way the portal does (server/src/lxd.rs, provision_order)
# and checks that root can log in over SSH with a password.
# Usage: guest-image-test.sh <image alias>   (needs lxc, sshpass and the built lxc-hosting binary;
# bridge lxdbr0 = 10.241.35.1/24)
set -Eeuo pipefail

alias="$1"
ip="10.241.35.150"
name="guest-$(tr -c 'a-z0-9' '-' <<<"${alias,,}" | cut -c1-40 | sed 's/-*$//')"
password="Ci-$(openssl rand -hex 12)"
# The scripts come from the server binary itself: `lxc-hosting guest-bootstrap` prints them.
LXC_HOSTING_BIN="${LXC_HOSTING_BIN:-server/target/release/lxc-hosting}"
gen() { "$LXC_HOSTING_BIN" guest-bootstrap "$@"; }
step() { printf '\n::group::%s\n' "$*"; }
end() { printf '::endgroup::\n'; }
diagnose() {
  printf '::group::Diagnostics\n'
  uname -r
  lxc info "$name" --show-log 2>&1 | tail -30 || true
  lxc exec "$name" -- sh -c '
    head -2 /etc/os-release
    echo "--- network"; ip -4 addr 2>&1; ip route 2>&1; cat /etc/resolv.conf 2>&1
    command -v nmcli >/dev/null && { nmcli -t device 2>&1; nmcli -t -f NAME,DEVICE,TYPE connection show 2>&1; }
    getent hosts deb.debian.org 2>&1 || echo "no DNS answer"
    echo "--- processes"; ps w 2>/dev/null || ps aux
    echo "--- listening"; ss -ltn 2>/dev/null || netstat -ltn 2>/dev/null
    command -v systemctl >/dev/null && { systemctl --no-pager --failed; journalctl --no-pager -b -n 60 -u systemd-networkd -u NetworkManager -u ssh -u sshd; }' 2>&1 || true
  printf '::endgroup::\n'
}
fail() { printf '::error title=%s::%s\n' "$alias" "$*"; diagnose; exit 1; }
in_guest() { lxc exec "$name" -- sh -lc "$1"; }

# Runners on the same host share one LXD and every test uses $ip: run one test at a time, and
# remove the containers earlier runs left behind (even stopped, they keep the address).
exec 9>/tmp/guest-image-test.lock
flock 9
lxc list -f csv -c n | { grep '^guest-' || true; } | while read -r old; do
  lxc delete --force "$old" </dev/null
done
trap 'lxc delete --force "$name" >/dev/null 2>&1 || true' EXIT

step "Create $alias"
lxc init "$alias" "$name" </dev/null
# The security keys every plan profile has (install.sh create_profile; the Free VPS and database
# profiles are copies of "LXC 512"). Without security.nesting, LXD's AppArmor profile on Ubuntu
# 22.04 hosts denies systemd 259's credential mounts and Ubuntu 26.04 does not boot (#369).
lxc config set "$name" security.nesting=true \
  security.syscalls.intercept.mknod=true security.syscalls.intercept.setxattr=true
lxc config set "$name" user.network-config "$(gen cloud-init "$ip")"
mapfile -t nic < <(gen nic "$ip")
lxc config device override "$name" eth0 "${nic[@]}"
lxc start "$name"
for _ in $(seq 60); do lxc exec "$name" -- true 2>/dev/null && break; sleep 2; done
lxc exec "$name" -- true || fail "the container did not start"
end

step "Network"
# Pipe the output into the file: the LXD snap loses what it writes straight to a file in /tmp,
# and the script inside the guest then dies on its first write.
trace="$(mktemp)"
if ! lxc exec "$name" -- sh -lc "set -x
$(gen network "$ip")" </dev/null 2>&1 | cat >"$trace"; then
  tail -n 40 "$trace"
  fail "the network setup script failed"
fi
tail -n 12 "$trace"
for _ in $(seq 30); do
  in_guest 'getent hosts deb.debian.org >/dev/null 2>&1 || nslookup deb.debian.org >/dev/null 2>&1' && break
  sleep 2
done
end

step "SSH"
if ! timeout 900 lxc exec "$name" -- sh -lc "set -x
$(gen ssh)" </dev/null 2>&1 | cat >"$trace"; then
  tail -n 60 "$trace"
  fail "the SSH setup script failed"
fi
tail -n 5 "$trace"
end

step "Welcome message"
in_guest "$(gen motd)" || echo "::warning title=$alias::the welcome message script failed (not fatal in production)"
end

step "Root password"
in_guest "$(gen password "$password")" || fail "setting the root password failed"
in_guest "systemctl restart ssh >/dev/null 2>&1 || systemctl restart sshd >/dev/null 2>&1 || service ssh restart >/dev/null 2>&1 || service sshd restart >/dev/null 2>&1 || rc-service sshd restart >/dev/null 2>&1 || /usr/sbin/sshd >/dev/null 2>&1 || true"
end

step "Log in over SSH"
ok=""
for _ in $(seq 15); do
  if out="$(sshpass -p "$password" ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
      -o ConnectTimeout=5 -o LogLevel=ERROR "root@$ip" 'id -u; cat /etc/os-release 2>/dev/null | head -2')"; then
    ok=1; break
  fi
  sleep 2
done
if [[ -z "$ok" ]]; then
  # Show why sshd refuses: a debug sshd on another port answers one login attempt.
  echo "::group::sshd debug"
  in_guest "getent passwd root; ls /etc/pam.d 2>/dev/null | tr '\n' ' '; echo; /usr/sbin/sshd -T | grep -iE '^(usepam|permitrootlogin|passwordauthentication|kbdinteractive|challenge)'" || true
  in_guest 'grep "^root:" /etc/shadow | cut -c1-12; ls /etc/securetty 2>/dev/null
    for f in sshd system-remote-login system-login system-auth; do
      [ -f "/etc/pam.d/$f" ] && { echo "== $f"; grep -vE "^#|^$" "/etc/pam.d/$f"; }
    done' || true
  lxc exec "$name" -- sh -c '/usr/sbin/sshd -d -p 2222 -o PerSourcePenalties=no >/tmp/sshd-debug.log 2>&1 &' || true
  sleep 2
  sshpass -p "$password" ssh -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5 \
    -o LogLevel=ERROR "root@$ip" true 2>&1 || true
  sleep 1
  in_guest 'tail -n 40 /tmp/sshd-debug.log' || true
  echo "::endgroup::"
  fail "root could not log in over SSH with a password"
fi
printf '%s\n' "$out"
[[ "$(head -1 <<<"$out")" == 0 ]] || fail "SSH login did not give root"
end

echo "$alias: OK"
