
set -eu
# Some cloud images ship /etc/resolv.conf as a dangling symlink.  Prepare a
# real resolver file before restarting networking so provisioning is repeatable
# across Ubuntu/Debian image variants.
mkdir -p /etc /run/systemd/resolve
rm -f /etc/resolv.conf
printf 'nameserver 10.241.35.1
nameserver 1.1.1.1
' > /etc/resolv.conf
# Provisioning starts right after the container boots: let systemd finish first (EL8 has no
# D-Bus for a few seconds), at most 90 s.
if command -v systemctl >/dev/null 2>&1; then
  waited=0
  while [ "$waited" -lt 90 ]; do
    case "$(systemctl is-system-running 2>/dev/null || true)" in
      running|degraded) break ;;
    esac
    waited=$((waited + 1))
    sleep 1
  done
fi

# Right after boot NetworkManager may not answer yet: wait for it when it is enabled.
nm_ready() {
  nmcli -t general status >/dev/null 2>&1 && return 0
  command -v systemctl >/dev/null 2>&1 || return 1
  systemctl start NetworkManager.service || return 1
  waited=0
  while [ "$waited" -lt 60 ]; do
    nmcli -t general status >/dev/null 2>&1 && return 0
    waited=$((waited + 1))
    sleep 1
  done
  return 1
}
# systemd 239 (EL8) exits 0 even when no unit matches: look for the unit in the output.
if command -v systemctl >/dev/null 2>&1 \
  && systemctl list-unit-files systemd-networkd.service 2>/dev/null | grep -q '^systemd-networkd[.]service'; then
  mkdir -p /etc/systemd/network
  rm -f /etc/systemd/network/10-yourtinyserver-eth0.network
  cat > /etc/systemd/network/05-yourtinyserver-eth0.network <<'EOF'
[Match]
Name=eth0

[Network]
Address=__IPV4__/24
Gateway=10.241.35.1
DNS=10.241.35.1
DNS=1.1.1.1
DHCP=ipv6
IPv6AcceptRA=yes
EOF
  systemctl enable systemd-networkd >/dev/null 2>&1 || true
  systemctl restart systemd-networkd
elif command -v nmcli >/dev/null 2>&1 && nm_ready; then
  # NetworkManager (Rocky, AlmaLinux, CentOS, Oracle, openEuler, Fedora) owns eth0 and undoes
  # addresses set with ip. Give eth0 its own static profile and keep the image's profiles off it.
  nmcli -g NAME,TYPE connection show | while IFS= read -r line; do
    case "$line" in
      *:802-3-ethernet) nmcli connection modify "${line%:802-3-ethernet}" connection.autoconnect no >/dev/null 2>&1 || true ;;
    esac
  done
  nmcli connection delete yts-eth0 >/dev/null 2>&1 || true
  nmcli connection add type ethernet ifname eth0 con-name yts-eth0 autoconnect yes \
    ipv4.method manual ipv4.addresses __IPV4__/24 ipv4.gateway 10.241.35.1 \
    ipv4.dns "10.241.35.1 1.1.1.1" ipv4.ignore-auto-dns yes ipv6.method auto >/dev/null
  ip link set eth0 up 2>/dev/null || true
  nmcli connection up yts-eth0 >/dev/null
  printf 'nameserver 10.241.35.1\nnameserver 1.1.1.1\n' > /etc/resolv.conf
else
  ip link set eth0 up || true
  ip -4 address flush dev eth0 || true
  # A DHCP client may add the same address back at any moment: an existing address is fine.
  ip address add __IPV4__/24 dev eth0 2>/dev/null || true
  ip route replace default via 10.241.35.1 dev eth0
fi
# networkd and NetworkManager apply the address asynchronously.
if command -v ip >/dev/null 2>&1; then
  tries=0
  until ip -4 address show dev eth0 2>/dev/null | grep -q "inet __IPV4__/"; do
    tries=$((tries + 1))
    [ "$tries" -le 30 ] || { echo "eth0 did not get __IPV4__" >&2; exit 1; }
    sleep 1
  done
fi
