# Production cutover: lxc.kmerhosting.com (real mode)

> **New server from zero:** follow `NEW-SERVER.md` in the private `KmerHosting/kmerhosting-supabase`
> (what runs where, ports, DNS, values to copy, final checks). This file covers the switch on the
> current server.

Moves the LXC portal from the TypeScript app under PM2 (`lxc.kmerhosting.com` on 3050 and
`lxc.kmerhosting.com-terminal` on 3051) to the Rust binary under systemd (`lxc-hosting` and
`lxc-hosting-terminal`, same ports), in **real mode**: orders, payments, provisioning, billing,
terminal and emails all run. No `--test-mode`, no `YTS_TEST_MODE`.

Unlike the other services, the two versions must **not** run in real mode at the same time: each
runs the background workers (provisioning queue, billing, email outbox, metrics, domain proxy), so
both would pick up the same jobs. The cutover is therefore:

1. build next to production, in a separate folder (the TypeScript folder is not touched);
2. a read-only dry run of the Rust binary on the production database and LXD (`--test-mode`, port 23050);
3. the switch: PM2 stops, systemd starts, same ports, nginx unchanged (about 10 seconds);
4. rollback, if needed, is the same switch in reverse (about 10 seconds).

The database schema is the same for both versions (no migration in this cutover), so rolling back
never needs a database change. Supabase is not changed. Run everything as root on the LXC host.

## What changes

| | TypeScript (now) | Rust |
| --- | --- | --- |
| Processes | PM2 `lxc.kmerhosting.com`, `lxc.kmerhosting.com-terminal` | systemd `lxc-hosting`, `lxc-hosting-terminal` |
| Ports | 3050 (web, API), 3051 (terminal) | same |
| Folder | `/var/www/lxc.kmerhosting.com` | `/opt/lxc-hosting`: `.env`, releases in `.releases/<tag>`, `.live` → the live `bin/` |
| Settings | `/var/www/lxc.kmerhosting.com/.env` | `/opt/lxc-hosting/.env`, a copy |
| nginx | `yourtinyserver` site → 3050 and 3051 | unchanged |
| Health | | `GET /healthz` → `{"ok":true,"testMode":false}` |
| Database check | | `GET /healthz/db` → `200` when the database answers, `503` when not; the uptime monitor uses it |
| Second database address | | `PGFALLBACKHOST`, `PGFALLBACKUSER` in `.env` (session pooler, IPv4), used when the direct IPv6 address can't be reached |

## Environment

Admin console control (`POST /api/admin`, src/routes/admin.rs): set `KMERHOSTING_ADMIN_API_SECRET`
(32+ characters, same value as the Supabase secret of admin-data-tools) and optionally
`YTS_ADMIN_ORIGIN` (default `https://admin.dash.kmerhosting.com`), the origin the terminal gateway
accepts for admin tickets only. Without the secret the admin routes answer 401.

Same `.env` names as the TypeScript app (`DATABASE_URL` or `PG*`, `APP_URL`, `YTS_PUBLIC_ORIGIN`,
`YTS_SESSION_SECRET`, `KMERHOSTING_GATEWAY_SECRET`, `DASHBOARD_SSO_EXCHANGE_URL`,
`DASHBOARD_LANGUAGE_*`, `KH_CENTRAL_BILLING_URL`, `KH_CENTRAL_BILLING_KEY`, `MAILTRAP_*`, `MAILU_*`,
`EMAIL_SUBJECT_PREFIX`, `YTS_LXD_DOMAIN`, `YTS_RESERVED_DOMAINS`, `YTS_APP_DOMAIN_ZONE*`,
`YTS_PROTECTED_ZONES`, `YTS_ACME_*`, `YTS_NGINX_SITES_*`, `YTS_DB_STATE_DIR`, `YTS_FREE_VPS_MAX`,
`YTS_HOST_PUBLIC_IPV6`, `YTS_TERMINAL_PORT`, `YTS_TERMINAL_SECRET`). Nothing is renamed. One name
is no longer read: `YTS_OTP_SECRET` (sign-in moved to the central account). `YTS_TEST_MODE` must be
absent or `false`.

Two names are new (Free VPS requests, #6): `YTS_SUPABASE_URL` (default: the production project,
`https://igihzeyfgwhnuiflamvn.supabase.co`) and `YTS_SUPABASE_SERVICE_KEY` (the service role
key). The key is used to delete the screenshots of Free VPS
requests made before December 27, 2026; new requests carry none.

`DASHBOARD_SSO_EXCHANGE_URL` may be absent, as on production today. Both versions then use the
same built-in value, the `dashboard-sso-exchange` function of the production Supabase project
(`https://igihzeyfgwhnuiflamvn.supabase.co/functions/v1/dashboard-sso-exchange`), and both turn
an old `.../dash-sso-exchange` value into `.../dashboard-sso-exchange`. So leaving it out keeps
the sign-in from `dash.kmerhosting.com` working as before. Set it only to point at another project.

## 0. Check the ports (nothing is changed)

The Rust units listen on 3050 (web, API) and 3051 (terminal), the ports the guide expects the
TypeScript app to use. Check that on the server before anything else; if any line disagrees, stop
here and adjust `PORT` and `YTS_TERMINAL_PORT` in the two units of step 3 first.

```sh
grep -E '^(HOST|PORT|YTS_TERMINAL_PORT)=' /var/www/lxc.kmerhosting.com/.env   # if PORT is set, it must be 3050
pm2 jlist | python3 -c 'import json,sys; [print(p["name"], p["pm2_env"].get("PORT"), p["pm2_env"].get("YTS_TERMINAL_PORT")) for p in json.load(sys.stdin) if p["name"].startswith("lxc.kmerhosting.com")]'
ss -ltnp | grep -E ':(3050|3051) '                    # both held by the PM2 node processes, nothing else
site=$(readlink -f "$(grep -Rl 'server_name.*lxc.kmerhosting.com' /etc/nginx/sites-enabled/ /etc/nginx/conf.d/ | head -n1)"); echo "$site"
grep -n proxy_pass "$site"                            # 3050 and 3051 only
systemctl list-timers --all | grep -iE 'lxc|deploy'   # the old auto-deploy timer, see step 3
grep -E '^DASHBOARD_SSO_EXCHANGE_URL=' /var/www/lxc.kmerhosting.com/.env || echo "not set: the default is used, see Environment"
```

nginx is not changed by this cutover: the Rust services take over the same two ports.

## 1. Get the release

Production has no compiler and needs none: the release is a static binary (interface embedded)
with `deploy/` and `ops/`. No checkout is needed.

```sh
install -d -m 0755 /opt/lxc-hosting/.releases
install -m 600 /var/www/lxc.kmerhosting.com/.env /opt/lxc-hosting/.env
sed -i '/^YTS_TEST_MODE=/d;/^HOST=/d;/^PORT=/d' /opt/lxc-hosting/.env
cd "$(mktemp -d)"
base=https://github.com/KmerHosting/lxc-hosting/releases/latest/download   # or .../releases/download/<tag>
curl -fsSLO "$base/lxc-hosting-x86_64-linux.tar.gz" && curl -fsSLO "$base/lxc-hosting-x86_64-linux.tar.gz.sha256"
sha256sum -c lxc-hosting-x86_64-linux.tar.gz.sha256
tag=$(tar -xzOf lxc-hosting-x86_64-linux.tar.gz ./VERSION); rel=/opt/lxc-hosting/.releases/$tag
install -d "$rel" && tar -xzf lxc-hosting-x86_64-linux.tar.gz -C "$rel" && echo "$rel"
```

**Or from the build host** (host77), if no release is published yet:

```sh
# On host77:
git clone https://github.com/KmerHosting/lxc-hosting && cd lxc-hosting
(cd web && bun install --frozen-lockfile && bun run i18n:build && bun run build)
(cd server && cargo test --locked && cargo build --release --locked)
tag=host77-$(git rev-parse --short=12 HEAD); stage=$(mktemp -d)/$tag
install -D -m 0755 server/target/release/lxc-hosting "$stage/bin/lxc-hosting"
cp -a deploy ops "$stage/" && echo "$tag" > "$stage/VERSION"
scp -r "$stage" root@PRODUCTION:/opt/lxc-hosting/.releases/
# Then on production: rel=/opt/lxc-hosting/.releases/host77-<commit>
```

A glibc build from host77 runs on production when host77's Ubuntu is not newer
(`ldd --version | head -n1` on both). The release build is static and runs anywhere.

## 2. Dry run on the production data (read only)

```sh
cd /opt/lxc-hosting
ss -ltnH "sport = :23050" | grep -q . && echo "port 23050 is taken: use another one below"
systemd-run --unit=lxc-dryrun --working-directory=/opt/lxc-hosting \
  --setenv=HOST=127.0.0.1 --setenv=PORT=23050 "$rel/bin/lxc-hosting" serve --test-mode
sleep 3
curl -fsS http://127.0.0.1:23050/healthz                                   # "testMode":true
for p in / /pricing /dashboard /sitemap.xml; do
  printf '%s %s\n' "$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:23050$p)" "$p"
done
curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:23050/api/orders   # 403
journalctl -u lxc-dryrun -n 80 --no-pager    # database reached, lxc reads work, no ERROR
systemctl stop lxc-dryrun
```

To look at the real pages, use the test copy (`lxc-test.kmerhosting.com`, see DEPLOY-TEST.md),
which is the same binary.

## 3. Switch (about 10 seconds)

Pick a quiet moment and check that nothing is in flight:

```sh
set -a; . /opt/lxc-hosting/.env; set +a
psql ${DATABASE_URL:+"$DATABASE_URL"} -tAc "select 'jobs processing', count(*) from yts_jobs where status='processing'
  union all select 'emails sending', count(*) from yts_email_outbox where status='sending'"   # both 0
```

Turn off the old auto-deploy first. `lxc.kmerhosting.com-auto-deploy.timer` runs every few
minutes and calls `/usr/local/sbin/lxc-kmerhosting-deploy`, which runs
`pm2 startOrRestart ecosystem.config.cjs`: left on, it would start the TypeScript app again next
to Rust, both in real mode (double billing and provisioning).

```sh
systemctl disable --now lxc.kmerhosting.com-auto-deploy.timer
systemctl is-active lxc.kmerhosting.com-auto-deploy.service   # "inactive": no deploy is running; if "activating", wait and check again
systemctl list-timers --all | grep -i auto-deploy             # no lxc line left
```

Then:

```sh
YTS_APP_DIR=/opt/lxc-hosting YTS_BINARY="$rel/bin/lxc-hosting" bash "$rel/ops/deploy.sh"
basename "$rel" > /opt/lxc-hosting/.releases/.deployed-tag   # the updater starts from here
```

`ops/deploy.sh` builds nothing with `YTS_BINARY`: it points `.live` at the release, installs the two units,
removes the two PM2 processes (`pm2 delete` + `pm2 save`) and starts the systemd services on the
same ports. Then:

```sh
curl -fsS http://127.0.0.1:3050/healthz                  # {"ok":true,"testMode":false}
ss -ltnp | grep -E ':(3050|3051) '                         # both held by lxc-hosting, no node
pm2 jlist | grep -c '"name":"lxc.kmerhosting.com' || true  # 0: no TypeScript process left
curl -fsS https://lxc.kmerhosting.com/healthz
journalctl -u lxc-hosting -u lxc-hosting-terminal -n 80 --no-pager
```

## 4. Real-mode checks (first hour)

- **Sign-in**: open LXC from `dash.kmerhosting.com`; the dashboard ticket is exchanged.
- **Servers**: the server list and a server page show live status, metrics and events.
- **Terminal**: open the web terminal of one of your servers and run `uptime`.
- **Billing**: the billing page and an invoice PDF download open; the logs show the billing
  collector without errors.
- **Emails**: `select status, count(*) from yts_email_outbox where created_at > now() - interval '1 hour' group by 1`
  shows `sent`, not `failed`.
- **Provisioning**: order the cheapest plan (or a Free VPS) with your own account, wait for
  "Active", open its terminal, then cancel it. This is a real order.
- **Logs**: `journalctl -u lxc-hosting --since -1h | grep -ciE 'token|secret|password='` is 0.

## Rollback (about 10 seconds)

```sh
systemctl disable --now lxc-hosting lxc-hosting-terminal
cd /var/www/lxc.kmerhosting.com && pm2 start ecosystem.config.cjs && pm2 save
systemctl enable --now lxc.kmerhosting.com-auto-deploy.timer   # the old auto-deploy, back on
curl -fsS https://lxc.kmerhosting.com/
```

Stop the Rust services before PM2 starts, and turn the auto-deploy timer back on only after:
never both versions at once. The TypeScript folder, its `.env` and its build were not touched, so PM2 starts it as before.

## 5. Finish (after 48 hours without problems)

Keep `/var/www/lxc.kmerhosting.com` a few more weeks for a rollback, then archive it. Leave
`lxc.kmerhosting.com-auto-deploy.timer` disabled for good (it only serves the TypeScript app);
remove it when the folder is archived. Updates come
from GitHub releases (the jobs and e-mails of the two services restart in a few seconds, as with
PM2):

Each release that Release Please publishes gets a static build attached by GitHub Actions
(`artifacts.yml`). The server only downloads it: no compiler, no checkout, no token (public
repository).

### Update from a GitHub release (how production runs now)

Production has no update timer: no `/etc/kmerhosting/`, no `kh-release-deploy`. Each release is
installed by hand from `/root/kh-release`, as for the API and the MCP server (replace `vX.Y.Z` with
the tag):

```sh
install -d -m 0700 /root/kh-release && cd /root/kh-release
raw=https://raw.githubusercontent.com/KmerHosting/lxc-hosting/vX.Y.Z/deploy
curl -fsSLo release-deploy.sh "$raw/release-deploy.sh" && chmod 0700 release-deploy.sh
curl -fsSLO "$raw/lxc.kmerhosting.com.release.env"
bash ./release-deploy.sh /root/kh-release/lxc.kmerhosting.com.release.env vX.Y.Z
```

Read `lxc.kmerhosting.com.release.env` against the server before the first run. The script checks
the SHA-256 of the download, switches `/opt/lxc-hosting/.live` to the new release, restarts both
services and checks `/healthz`; a release whose health check fails is switched back at once. To
retry a release that failed, add `KH_FORCE=1` in front of the last command.

### Automatic updates (optional, not installed in production)

The timer checks every five minutes; a release whose health check fails is switched back at once
and not retried.

```sh
cd "$(readlink -f /opt/lxc-hosting/.live)/.."    # the live release, which holds deploy/
install -d -m 0755 /etc/kmerhosting
install -m 0755 deploy/release-deploy.sh /usr/local/sbin/kh-release-deploy
install -m 0644 deploy/lxc.kmerhosting.com.release.env /etc/kmerhosting/
install -m 0644 deploy/systemd/lxc.kmerhosting.com-release-deploy.service deploy/systemd/lxc.kmerhosting.com-release-deploy.timer /etc/systemd/system/
systemctl daemon-reload && systemctl enable --now lxc.kmerhosting.com-release-deploy.timer
systemctl start lxc.kmerhosting.com-release-deploy && journalctl -u lxc.kmerhosting.com-release-deploy -n 20 --no-pager
```

Check the paths in `/etc/kmerhosting/lxc.kmerhosting.com.release.env` against the server first. To install a
given release by hand: `kh-release-deploy /etc/kmerhosting/lxc.kmerhosting.com.release.env v1.2.3`; to retry a
release that failed here: add `KH_FORCE=1` in front. To pause updates:
`systemctl disable --now lxc.kmerhosting.com-release-deploy.timer`.

## Add a host (multi-host provisioning, #5)

The portal runs on one machine and drives LXD on several. A host is a row of `public.yts_hosts`.
`ssh_target` null means the commands run on the portal's own machine, exactly as before; a value
such as `root@77.216.160.185` sends every `lxc`, nginx, certbot and file command for the servers of
that host through `ssh -o BatchMode=yes -o ControlMaster=auto -o ControlPath=/run/lxc-hosting-ssh-%C
-o ControlPersist=10m -o ConnectTimeout=15 -o ServerAliveInterval=30 -- <ssh_target> <command>`.
Customer input is always shell-quoted; test mode refuses changes before any ssh starts. The web
terminal uses `ssh -tt <ssh_target> lxc exec ...`.

**Order matters: apply `db/migrations/20261218120000_multi_host_free_vps.sql` before installing a
release that contains this change.** The new release reads `yts_instances.host_id`; without the
column, instance pages fail. (The release keeps working with the old `yts_hosts` columns: it falls
back to `kmerhosting-server-1` on the local machine.) Undo: `...multi_host_free_vps.down.sql`,
with the previous release installed.

1. **The new machine.** LXD (snap) with the project `lxc-vps-hosting`, a storage pool `default`, the
   bridge `lxdbr0` with its own private IPv4 /24 and the profiles copied from the first host
   (`lxc profile copy` or export/import: `LXC 512` ... `LXC 16G`, `LXC Free`, `DB Starter`, `default`).
   nginx and certbot, with the same paths as the first host unless `nginx_sites_dir` is set
   (`/etc/nginx/sites-available`, `sites-enabled`, ACME webroot `/var/lib/yourtinyserver/acme`).
   The portal only writes `yts-*` nginx files and never touches other sites on that nginx.
   Open the SSH port range of the host (e.g. 2202-2354 TCP and UDP) in its firewall.
2. **SSH from the portal machine (root).** A dedicated key, a `Host` entry in `/root/.ssh/config`
   with its `IdentityFile`, and the host key in `known_hosts` (BatchMode never asks). Check:
   `ssh -o BatchMode=yes root@<ip> lxc list --project lxc-vps-hosting`. The service runs as root,
   so `/run` is writable for the ControlMaster sockets.
3. **DNS.** A wildcard for the free addresses of the host, e.g. `*.host77.kmerhosting.com` → its
   public IPv4 (and IPv6 if any).
4. **The row** (capacity numbers are the host's own; the IPv4 range is its bridge's):

   ```sql
   insert into public.yts_hosts (id,name,public_ipv4,public_ipv6,enabled,max_vcpu,max_ram_mb,max_disk_gb,
     ssh_port_start,ssh_port_end,ipv4_prefix,ipv4_host_start,ipv4_host_end,
     sort_order,is_default,status,ssh_target,free_domain)
   values ('host77','KmerHosting Server 2','77.216.160.185',null,true,<vcpu>,<ram_mb>,<disk_gb>,
     2202,2354,'10.241.35.',102,254,
     1,false,'recommended','root@77.216.160.185','host77.kmerhosting.com');
   update public.yts_hosts set sort_order=2,status='high_demand',free_domain='host173.kmerhosting.com'
    where id='kmerhosting-server-1';
   update public.yts_hosts set is_default=(id='host77');     -- new orders without a choice go there
   ```

   The portal reloads hosts every 30 seconds; no restart needed. `GET /api/hosts` then lists it.
   `status` is what customers see: `recommended`, `high_demand` or `maintenance` (no new orders).
   `enabled=false` hides the host and refuses new orders on it; its servers keep running.
5. **Host rules.** Copy `ops/host/` to the machine and run `ops/host/setup-host.sh` as root (with
   `--portal` on the portal machine). See "Host rules" below.
6. **Check** with a test order on the new host: the server appears in `lxc list` there, its SSH port
   answers on the host's IPv4, a free address `*.host77.kmerhosting.com` gets its certificate.

Database Hosting always runs on `kmerhosting-server-1` (its `db.kmerhosting.com` TLS endpoint,
firewall and backups live on the portal machine). Reseller pool servers go to the default host
(the dash gateway has no host choice yet). Each server keeps its host for life
(`yts_instances.host_id`); there is no move between hosts.

### Host rules (`ops/host/`)

`ops/host/setup-host.sh` puts every rule of a VPS host in place. Run it on a new host, after a move
to another machine, and after a change of these files. It can run again at any time and restarts no VPS.

| Rule | Where |
| --- | --- |
| Paid VPS before Free VPS: more CPU weight and protected memory | `kh-vps-priority`, every minute |
| Host services (portal, nginx, SSH) before the VPS | `systemctl set-property` |
| Kernel limits for more than 60 VPS (inotify, keyring) | `/etc/sysctl.d/99-zz-lxc-inotify.conf`, `99-lxc-keyring.conf` |
| No hourly cache clearing or full disk trim | removed from `/etc/cron.hourly` |
| ClamAV runs only during an Instant Deploy scan, stopped 15 minutes later | `clamav-daemon.socket`, `kh-clamd-idle` |

The priority is read from the memory limit of the container: 256 MiB is a Free VPS, more is a paid
plan. A paid plan of 256 MiB (`DB Starter`) gets no priority.

Check: `systemctl list-timers 'kh-*'` and
`grep . /sys/fs/cgroup/lxc.payload.lxc-vps-hosting_*/cpu.weight | sort -t: -k2 -n | tail`.
Undo the priority: `systemctl disable --now kh-vps-priority.timer`, then write `100` to `cpu.weight`
and `0` to `memory.low` (or restart the VPS).

### Extra storage in the order form

Off by default. Apply the kmerhosting-supabase migration `20270102190000_lxc_order_storage` first (column
`yts_orders.storage_addon_blocks`), then set `YTS_CHECKOUT_STORAGE_ENABLED=1`. Without the setting the
order form shows nothing and an order that names storage is refused; other orders never touch the column.

### Free VPS requests (#6)

Customers send a request (`POST /api/free-vps/requests`); admins approve or
reject it in the admin console; the portal's worker (every 15 s, with the provisioning queue)
turns an approved request into a free order on the chosen host. Needs: the migration (table
`lxc_free_vps_requests`).
The Free VPS stays closed while `freeVps.outOfStock` is true in the catalog: requests are then
refused with `free_vps_closed` (an already approved request is still honoured). `YTS_FREE_VPS_CLOSED=1`
closes them the same way. An account the admin console invited from the waitlist
(`product_waitlist.invited_at`, 7 days) can still send one, and `YTS_FREE_VPS_MAX` does not apply to it.
**Apply the kmerhosting-supabase migrations `20261226210000` and `20261226210100` before installing the
release that uses them.**
nginx must accept 18 MB bodies (`client_max_body_size 18m`, as in `deploy/nginx/yourtinyserver.conf`).

A request can name an app and its domain. When an approved request cannot become a server (location
full, no network port, app domain no longer pointing there, ...) nothing is created and no email is
sent: it goes back to pending, `provision_error` tells the admin why, and an admin approves it again.

A Free VPS is free indefinitely (`server/src/free_usage.rs`): its traffic month rolls over by itself.
`yts_instances.last_used_at` is the last time its owner opened the server page, acted on it or signed
in over SSH (read inside the server: every 6 hours, and again just before the email and the stop).
Not used for 5 days: one email. 7 days, and never before the date given in that email: stopped, data
kept, started again with one click. 30 days after the stop: deleted. A server that is already stopped
gets no warning; its 30 days start with the email that says it is stopped. At most 5 servers are
handled every 5 minutes, the longest unused first. A sign-in that cannot be read puts the stop off,
by 7 days at most.
**Apply `db/migrations/20261223230000_free_vps_last_used.sql` before installing the release that uses it.**

## Instant Deploy: own domains and 1 GB

Every new project needs the customer's own domain, and the free space is 1 GB per account
(`server/src/instant/domains.rs`, `quota.rs`). Projects online on a free address keep it.

**Apply `db/migrations/20261229110000_instant_own_domains.sql` before installing the release that uses
it.** It only adds, so the version before keeps working on it. Then install the portal, then the dash
release that shows the domain field (a dash of before gets `DOMAIN_REQUIRED` when it creates a project).

- The portal asks `1.1.1.1`, `8.8.8.8` and `9.9.9.9` where a domain points (UDP and TCP port 53 open
  towards them; `INSTANT_DNS_RESOLVERS` names others). At least two must answer.
- Certificates and routes are those of the VPS domains: `yts-domain-instant-<id>.conf` in the nginx
  folder of the host, webroot `YTS_ACME_WEBROOT`.
- Going back: install the previous portal version. Do not undo the migration once a project uses its own
  domain (the down file refuses). While the previous version runs, a redeploy of such a project on a host
  with the wildcard certificate is served with the wrong certificate: go forward again soon.
