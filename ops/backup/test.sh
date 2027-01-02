#!/usr/bin/env bash
# Full test of the backup engine. ONLY on a throwaway machine: it installs LXD and the engine.
set -Eeuo pipefail
[[ "${KH_THROWAWAY:-}" == 1 && "$EUID" == 0 ]] || { echo "Throwaway machine only (KH_THROWAWAY=1, root)."; exit 2; }
trap 'echo "STOPPED at line $LINENO"; journalctl -t kh-backup -n 15 --no-pager || true' ERR
here="$(cd "$(dirname "$0")" && pwd)"; bad=0
check() { if [[ "$2" == "$3" ]]; then echo "ok    $1"; else echo "WRONG $1: got [$2] wanted [$3]"; bad=1; fi; }
P=t; lx() { lxc "$@" --project $P </dev/null; }
inside() { lxc exec "$1" --project $P -- sh -c "$2" </dev/null; }
seen() { find /victim -printf '%p|%y|%m|%U|%G|%s|%T@|%C@|%l\n' | sort; find /victim -type f -exec sha256sum {} +; }
err() { jq -r '.error // "none"' <<<"$1"; }

# An LXD like the production one: dir storage on ext4 with project quotas.
truncate -s 12G /pool.img; mkfs.ext4 -q -O quota,project -E quotatype=usrquota:prjquota /pool.img
mkdir -p /pool; mount -o loop,prjquota /pool.img /pool; mkdir /pool/p
lxd init --auto --storage-backend dir
lxc storage create q dir source=/pool/p
lxc project create $P -c features.images=false -c features.profiles=true
lxc profile device add default root disk path=/ pool=q size=3GiB --project $P
lx launch ubuntu:24.04 b1 -c security.nesting=true; lx launch ubuntu:24.04 b2
for s in b1 b2; do inside $s 'timeout 90 systemctl is-system-running --wait || true'; done
before="$(inside b1 'systemctl is-system-running || true')"
export KH_POOL=/pool/p LXD_PROJECT=$P KH_RESERVE_GB=5
"$here/install-backup.sh"; "$here/install-backup.sh" # twice: nothing is lost
R=/pool/p/containers/${P}_b1/rootfs

man() { (cd "$R"; find . -xdev \( -path ./var/log -o -path ./var/lib/systemd -o -path ./var/lib/snapd -o -path ./var/cache -o -path ./run -o -path ./tmp \) -prune -o -printf '%p|%y|%m|%U|%G|%l\n' | sort; find etc home srv root usr/bin -xdev -type f -exec sha256sum {} + | sort -k2; getcap -r usr etc root srv 2>/dev/null | sort); }
inside b1 'useradd -m anna; echo bonjour > /home/anna/note.txt; chown anna: /home/anna/note.txt; chmod 640 /home/anna/note.txt; echo v1 > /etc/app.conf; mkdir -p "/srv/été 1" /srv/d; echo "a b" > "/srv/été 1/x y.txt"; echo fine > /srv/d/f; cp /bin/ping /root/p2; chmod 4755 /root/p2; ln /etc/app.conf /etc/app.hard; dd if=/dev/urandom of=/srv/big bs=1M count=200 status=none'
lx stop b1; man >/m1; lx start b1; sleep 3
a="$(kh-backup run b1)"; echo "$a"; id="$(jq -r .id <<<"$a")"
check "first backup" "$(jq -r .ok <<<"$a")" true
check "backup of the other server" "$(kh-backup run b2 | jq -r .ok)" true
check "two at once" "$(kh-backup run b1 >/o1 & kh-backup run b2 >/o2 & wait; jq -s 'map(.ok)|all' /o1 /o2)" true
id="$(kh-backup list b1 | jq -r '.backups[-1].id')"

# A hostile customer: links from the server to files of the host.
mkdir -p /victim/d; echo host >/victim/d/f; echo host >/victim/note.txt; seen >/v1
inside b1 'echo v2 > /etc/app.conf; rm -rf /home/anna /srv/d "/srv/été 1" /srv/big; ln -s /victim/d /srv/d; ln -s /victim /home/anna; ln -s / /srv/hostroot; echo x > /etc/nouveau; chmod 777 /etc/shadow'
r="$(kh-backup restore b1 "$id")"; check "restore" "$r" '{"ok":true}'
seen >/v2; check "files of the host untouched" "$(cmp /v1 /v2 && echo same)" same
check "started again" "$(lx list '^b1$' -f csv -c s)" RUNNING
inside b1 'timeout 60 systemctl is-system-running --wait || true' >/dev/null
check "health as before" "$(inside b1 'systemctl is-system-running || true')" "$before"
lx stop b1; man >/m2; lx start b1; diff /m1 /m2 | head -20 || true; check "same content" "$(cmp -s /m1 /m2 && echo same)" same
check "quota still on" "$(lsattr -pd "$R" | awk '{print ($1>0)?"yes":"no"}')" yes
inside b1 'ln -s /victim /srv/v'; kh-backup run b1 >/dev/null
set -a; . /etc/kmerhosting/kh-backup.env; set +a
check "no file of the host in a backup" "$(restic ls latest --tag server=b1 2>/dev/null | grep -c '/data/srv/v/' || true)" 0

# A disk that is full when the restore starts.
inside b1 'dd if=/dev/zero of=/srv/fill bs=1M 2>/dev/null; rm -f /srv/big; dd if=/dev/zero of=/srv/fill2 bs=1M 2>/dev/null; true'
r="$(kh-backup restore b1 "$id")" || true; check "restore on a full disk" "$r" '{"ok":true}'
check "started after it" "$(lx list '^b1$' -f csv -c s)" RUNNING

# Interrupted restores.
inside b1 'rm -f /srv/big'; (kh-backup restore b1 "$id" >/dev/null 2>&1 & echo $! >/pid; wait) & sleep 2.5; kill -TERM "$(cat /pid)" 2>/dev/null || true; wait || true
for _ in $(seq 20); do [[ "$(lx list '^b1$' -f csv -c s)" == RUNNING ]] && break; sleep 1; done
check "started after an interruption" "$(lx list '^b1$' -f csv -c s)" RUNNING
inside b1 'rm -f /srv/big'; setsid kh-backup restore b1 "$id" >/dev/null 2>&1 & sleep 2.5; pkill -KILL -f 'kh-backup restore' || true; pkill -KILL restic || true; sleep 1
check "restore again after a crash" "$(kh-backup restore b1 "$id")" '{"ok":true}'
check "content after the crash" "$(inside b1 'cat /home/anna/note.txt; stat -c %s /srv/big' | tr '\n' ' ')" 'bonjour 209715200 '

# Refusals: the server must not be touched.
pid="$(lx info b1 | awk '/^PID:/{print $2}')"
check "wrong id" "$(err "$(kh-backup restore b1 0000000000000000 || true)")" not_found
check "backup of another server" "$(err "$(kh-backup restore b2 "$id" || true)")" not_found
check "bad name" "$(err "$(kh-backup run ../x || true)")" not_found
check "host almost full" "$(err "$(sed 's/^KH_RESERVE_GB=.*/KH_RESERVE_GB=99999/' /etc/kmerhosting/kh-backup.env >/e2; KH_BACKUP_CONFIG=/e2 kh-backup run b1 || true)")" no_space
check "busy" "$(exec 7>/run/lock/kh-backup.b1; flock 7; err "$(kh-backup run b1 7>&- || true)")" busy
systemctl stop kh-backup-store; t0=$SECONDS
check "store away" "$(err "$(timeout 100 kh-backup restore b1 "$id" || true)")" storage_unreachable
took=$((SECONDS - t0)); systemctl start kh-backup-store; sleep 1
check "refused quickly" "$(( took < 15 ))" 1
check "never stopped by a refusal" "$(lx info b1 | awk '/^PID:/{print $2}')" "$pid"

# Seven days are kept, and only this server is cleaned.
n2="$(kh-backup list b2 | jq '.backups|length')"
mkdir -p /old/etc; for d in 3 9 20; do restic backup /old --tag server=b1 --host $P --time "$(date -d "$d days ago" '+%F %T')" >/dev/null; done
kh-backup run b1 >/dev/null
check "older than 7 days removed" "$(kh-backup list b1 | jq '[.backups[]|select((.time[0:19]+"Z"|fromdate) < now-7*86400)]|length')" 0
check "3 days old kept" "$(kh-backup list b1 | jq '[.backups[]|select((.time[0:19]+"Z"|fromdate) < now-2*86400)]|length')" 1
check "other server kept" "$(kh-backup list b2 | jq '.backups|length')" "$n2"
check "maintain" "$(kh-backup maintain)" '{"ok":true}'

# Move the store: copy the folder, change the address (README.md).
kh-backup list b1 >/l1
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=store -addext subjectAltName=IP:127.0.0.1 -keyout /k.pem -out /c.pem 2>/dev/null
systemctl disable --now kh-backup-store 2>/dev/null; cp -a /var/lib/kh-backup/store /moved; mv /var/lib/kh-backup/store /gone
rest-server --path /moved --listen 127.0.0.1:9443 --private-repos --htpasswd-file /var/lib/kh-backup/htpasswd --tls --tls-cert /c.pem --tls-key /k.pem >/rs.log 2>&1 & sleep 1
sed -i -e 's,http://\(.*\)@127.0.0.1:8123,https://\1@127.0.0.1:9443,' -e '/^KH_STORE_DIR/d' /etc/kmerhosting/kh-backup.env; echo KH_BACKUP_CACERT=/c.pem >>/etc/kmerhosting/kh-backup.env
unset RESTIC_REPOSITORY KH_STORE_DIR
check "same list after the move" "$(kh-backup list b1 | cmp - /l1 && echo same)" same
check "backup after the move" "$(kh-backup run b1 | jq -r .ok)" true
check "restore after the move" "$(kh-backup restore b1 "$id")" '{"ok":true}'
check "maintain after the move" "$(kh-backup maintain)" '{"ok":true}'

check "purge" "$(kh-backup purge b1)" '{"ok":true}'
check "nothing left" "$(kh-backup list b1 | jq '.backups|length')" 0
check "other server still kept" "$(kh-backup list b2 | jq '.backups|length')" "$n2"
check "no mount left" "$(grep -c kh-backup.root /proc/mounts || true)" 0
check "no temporary file left" "$(find /tmp -maxdepth 1 -name 'tmp.*.said' | wc -l)" 0
exit $bad
