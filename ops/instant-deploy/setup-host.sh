#!/bin/bash
# Instant Deploy: one-time setup of an LXD host (idempotent). Run as root on host77 and host173.
#   ops/instant-deploy/setup-host.sh <subnet-cidr-gateway>   e.g. 10.250.0.1/22
# Creates: bridge khinstbr0 (own subnet, never the VPS lxdbr0), network ACL kh-instant (no private
# networks, ingress only from the host), LXD project instant-deploy (own images and profiles,
# shared networks), its default profile on khinstbr0, ClamAV (clamd + freshclam), base image.
set -Eeuo pipefail
GW="${1:-10.250.0.1/22}"
NET=khinstbr0
ACL=kh-instant
PROJECT=instant-deploy
GWIP="${GW%/*}"

if ! lxc network show "$NET" >/dev/null 2>&1; then
  lxc network create "$NET" ipv4.address="$GW" ipv4.nat=true ipv6.address=none ipv4.dhcp=true
fi
# Public IPv4 space only (complement of RFC1918, CGNAT, link-local, loopback). LXD gives drop and
# reject precedence over allow, so the policy is "default reject + allow public ranges".
PUBLIC="0.0.0.0/5,8.0.0.0/7,11.0.0.0/8,12.0.0.0/6,16.0.0.0/4,32.0.0.0/3,64.0.0.0/3,96.0.0.0/6,100.0.0.0/10,100.128.0.0/9,101.0.0.0/8,102.0.0.0/7,104.0.0.0/5,112.0.0.0/5,120.0.0.0/6,124.0.0.0/7,126.0.0.0/8,128.0.0.0/3,160.0.0.0/5,168.0.0.0/8,169.0.0.0/9,169.128.0.0/10,169.192.0.0/11,169.224.0.0/12,169.240.0.0/13,169.248.0.0/14,169.252.0.0/15,169.255.0.0/16,170.0.0.0/7,172.0.0.0/12,172.32.0.0/11,172.64.0.0/10,172.128.0.0/9,173.0.0.0/8,174.0.0.0/7,176.0.0.0/4,192.0.0.0/9,192.128.0.0/11,192.160.0.0/13,192.169.0.0/16,192.170.0.0/15,192.172.0.0/14,192.176.0.0/12,192.192.0.0/10,193.0.0.0/8,194.0.0.0/7,196.0.0.0/6,200.0.0.0/5,208.0.0.0/4"
if ! lxc network acl show "$ACL" >/dev/null 2>&1; then
  lxc network acl create "$ACL"
  lxc network acl rule add "$ACL" egress action=allow destination="$GWIP" protocol=udp destination_port=53
  lxc network acl rule add "$ACL" egress action=allow destination="$GWIP" protocol=tcp destination_port=53
  lxc network acl rule add "$ACL" egress action=allow destination="$PUBLIC"
  lxc network acl rule add "$ACL" ingress action=allow source="$GWIP"
fi
if ! lxc project show "$PROJECT" >/dev/null 2>&1; then
  lxc project create "$PROJECT" -c features.images=true -c features.profiles=true -c features.networks=false \
    -c features.storage.volumes=true -c restricted=false
fi
lxc profile device remove default eth0 --project "$PROJECT" >/dev/null 2>&1 || true
lxc profile device remove default root --project "$PROJECT" >/dev/null 2>&1 || true
lxc profile device add default root disk path=/ pool=default --project "$PROJECT"
# The ACL applies to every NIC of the dedicated bridge (nothing else uses khinstbr0).
lxc network set "$NET" security.acls="$ACL" security.acls.default.egress.action=reject security.acls.default.ingress.action=reject
# Port isolation: containers of the bridge cannot talk to each other (the bridge ACL only filters
# routed traffic). Database containers turn it off on their own NIC.
lxc profile device add default eth0 nic network="$NET" name=eth0 security.port_isolation=true --project "$PROJECT"
lxc profile set default --project "$PROJECT" security.privileged=false security.nesting=false \
  limits.cpu.allowance=100% limits.memory=512MiB limits.processes=512

# Base image cached on the host (alias kh-instant-base).
if ! lxc image info kh-instant-base --project "$PROJECT" >/dev/null 2>&1; then
  lxc image copy images:alpine/3.22 local: --alias kh-instant-base --project "$PROJECT"
fi

# ClamAV on the host: clamd scans the trees streamed out of the build containers.
if ! command -v clamdscan >/dev/null; then
  DEBIAN_FRONTEND=noninteractive apt-get install -y -q clamav-daemon clamav-freshclam
fi
systemctl enable --now clamav-freshclam >/dev/null 2>&1 || true
[ -s /var/lib/clamav/main.cvd ] || [ -s /var/lib/clamav/main.cld ] || freshclam --quiet || true
# clamd itself starts only when a scan connects to its socket (ops/host/setup-host.sh).
systemctl disable clamav-daemon.service >/dev/null 2>&1 || true
systemctl enable --now clamav-daemon.socket
mkdir -p /var/lib/kh-instant/work && chmod 700 /var/lib/kh-instant
echo "instant-deploy host setup done; now run ops/host/setup-host.sh"
