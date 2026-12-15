# Production cutover: lxc.kmerhosting.com (real mode)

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
| Folder | `/var/www/lxc.kmerhosting.com` | `/opt/lxc-hosting-rust` (binary in `.live/`) |
| Settings | `/var/www/lxc.kmerhosting.com/.env` | `/opt/lxc-hosting-rust/.env`, a copy |
| nginx | `yourtinyserver` site → 3050 and 3051 | unchanged |
| Health | | `GET /healthz` → `{"ok":true,"testMode":false}` |

## Environment

Same `.env` names as the TypeScript app (`DATABASE_URL` or `PG*`, `APP_URL`, `YTS_PUBLIC_ORIGIN`,
`YTS_SESSION_SECRET`, `KMERHOSTING_GATEWAY_SECRET`, `DASHBOARD_SSO_EXCHANGE_URL`,
`DASHBOARD_LANGUAGE_*`, `KH_CENTRAL_BILLING_URL`, `KH_CENTRAL_BILLING_KEY`, `MAILTRAP_*`, `MAILU_*`,
`EMAIL_SUBJECT_PREFIX`, `YTS_LXD_DOMAIN`, `YTS_RESERVED_DOMAINS`, `YTS_APP_DOMAIN_ZONE*`,
`YTS_PROTECTED_ZONES`, `YTS_ACME_*`, `YTS_NGINX_SITES_*`, `YTS_DB_STATE_DIR`, `YTS_FREE_VPS_MAX`,
`YTS_HOST_PUBLIC_IPV6`, `YTS_TERMINAL_PORT`, `YTS_TERMINAL_SECRET`). Nothing is renamed. One name
is no longer read: `YTS_OTP_SECRET` (sign-in moved to the central account). `YTS_TEST_MODE` must be
absent or `false`.

## 1. Build next to production

```sh
git clone https://github.com/KmerHosting/lxc-hosting-rust /opt/lxc-hosting-rust
install -m 600 /var/www/lxc.kmerhosting.com/.env /opt/lxc-hosting-rust/.env
sed -i '/^YTS_TEST_MODE=/d;/^HOST=/d;/^PORT=/d' /opt/lxc-hosting-rust/.env
cd /opt/lxc-hosting-rust
(cd web && bun install --frozen-lockfile && bun run i18n:build && bun run build)
(cd server && cargo test --locked && cargo build --release --locked)
```

`install.sh` installed Rust and Bun on a new host; on this host install them if they are missing
(`curl https://sh.rustup.rs -sSf | sh -s -- -y`, `curl -fsSL https://bun.sh/install | bash`).

## 2. Dry run on the production data (read only)

```sh
cd /opt/lxc-hosting-rust
systemd-run --unit=lxc-rust-dryrun --working-directory=/opt/lxc-hosting-rust \
  --setenv=HOST=127.0.0.1 --setenv=PORT=23050 server/target/release/lxc-hosting serve --test-mode
sleep 3
curl -fsS http://127.0.0.1:23050/healthz                                   # "testMode":true
for p in / /pricing /dashboard /sitemap.xml; do
  printf '%s %s\n' "$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:23050$p)" "$p"
done
curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:23050/api/orders   # 403
journalctl -u lxc-rust-dryrun -n 80 --no-pager    # database reached, lxc reads work, no ERROR
systemctl stop lxc-rust-dryrun
```

To look at the real pages, use the test copy (`lxc-test.kmerhosting.com`, see DEPLOY-TEST.md),
which is the same binary.

## 3. Switch (about 10 seconds)

Pick a quiet moment and check that nothing is in flight:

```sh
set -a; . /opt/lxc-hosting-rust/.env; set +a
psql ${DATABASE_URL:+"$DATABASE_URL"} -tAc "select 'jobs processing', count(*) from yts_jobs where status='processing'
  union all select 'emails sending', count(*) from yts_email_outbox where status='sending'"   # both 0
```

Then:

```sh
cd /opt/lxc-hosting-rust
YTS_APP_DIR=/opt/lxc-hosting-rust bash ops/deploy.sh
```

`ops/deploy.sh` builds (already cached), points `.live` at the release, installs the two units,
removes the two PM2 processes (`pm2 delete` + `pm2 save`) and starts the systemd services on the
same ports. Then:

```sh
curl -fsS http://127.0.0.1:3050/healthz                  # {"ok":true,"testMode":false}
ss -ltn | grep -E ':(3050|3051) '                          # both listening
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
curl -fsS https://lxc.kmerhosting.com/
```

The TypeScript folder, its `.env` and its build were not touched, so PM2 starts it as before.

## 5. Finish (after 48 hours without problems)

Keep `/var/www/lxc.kmerhosting.com` a few more weeks for a rollback, then archive it. Updates:

```sh
cd /opt/lxc-hosting-rust && git pull --ff-only && bash ops/deploy.sh
```
