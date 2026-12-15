# Test deployment: lxc-test.kmerhosting.com

A **read-only** copy of the LXC portal on its own domain, next to production, to try the Rust
port before the switch. It reads the **production database** and the production LXD host, so it
runs in test mode: you can sign in and look at every page, and nothing can be ordered, paid,
created, changed or deleted.

## Rules

- Never stop, restart, edit or replace a production service (`lxc-hosting`,
  `lxc-hosting-terminal`), nginx site, certificate, `.env` or file under
  `/var/www/lxc.kmerhosting.com`. Everything here is new.
- Never change Supabase or the database schema: no `install.sh`, no `ops/migrate.sh`, no
  `ops/deploy.sh` (those are for production).
- Always start the binary with `serve --test-mode` (the unit does). Never run the terminal
  gateway for the test copy.
- Run `nginx -t` before every `systemctl reload nginx`; if it fails, remove the new site and stop.

## What test mode does

`serve --test-mode` (or `YTS_TEST_MODE=true`):

- Every API request that would change something answers `403 {"code":"test_mode"}`. Only reads,
  sign-in, sign-out, domain availability checks and promotion quotes go through.
- No background workers: no metrics collector, billing collector, email outbox, provisioning
  queue, domain proxy, app installs, network and UDP sweeps or database worker.
- Every `lxc` command except reads (`list`, `info`, `query` GET, `config show`, …) is refused, and
  so are commands inside containers and the host helpers that change anything.
- Stored server status is not rewritten from LXD (production keeps it up to date).
- Emails are written to the log instead of being sent.
- `GET /healthz` answers `{"ok":true,"testMode":true}`.

Tests: `test_mode_refuses_every_change_but_sign_in` and
`test_mode_lets_only_reading_lxc_commands_through` in `server/src/app.rs`.

## Layout

| What | Where |
| --- | --- |
| Checkout | `/opt/kmerhosting-test/lxc-hosting-rust` |
| Binary | `/opt/kmerhosting-test/bin/lxc-hosting` (interface embedded) |
| Settings | `/opt/kmerhosting-test/lxc/.env` (mode 600, read from the working directory) |
| Unit | `lxc-hosting-test.service` ([deploy/test/](deploy/test/lxc-hosting-test.service)) |
| Port | `127.0.0.1:13050`; check it is free with `ss -ltn` |
| nginx | [deploy/test/lxc-test.kmerhosting.com.conf](deploy/test/lxc-test.kmerhosting.com.conf) |
| Health | `curl -fsS https://lxc-test.kmerhosting.com/healthz` |

## Requirements

- The server where `lxc.kmerhosting.com` runs (it has the database settings and the `lxc`
  client). On another server the pages still open, but server status cannot be read.
- DNS: `lxc-test.kmerhosting.com` points to that server.
- Rust stable (1.85 or later) and Bun 1.4 or later.

## Build

The dashboard address is compiled into the interface, so the build is made for the test domain.

```sh
git clone https://github.com/KmerHosting/lxc-hosting-rust /opt/kmerhosting-test/lxc-hosting-rust
cd /opt/kmerhosting-test/lxc-hosting-rust/web
bun install --frozen-lockfile
bun run i18n:build
NEXT_PUBLIC_DASH_URL=https://dash-test.kmerhosting.com bun run build
cd ../server
cargo build --release --locked
install -D -m 0755 target/release/lxc-hosting /opt/kmerhosting-test/bin/lxc-hosting
```

`NEXT_PUBLIC_DASH_URL` sends sign-in, billing and profile links to the test dashboard. Leave it
out to send them to `https://dash.kmerhosting.com`.

## Settings

Start from a copy of the production `.env`, then change the lines below. Keep `HOST` and `PORT`
out of this file (the unit sets them, and `.env` values win).

```sh
install -d -m 700 /opt/kmerhosting-test/lxc
install -m 600 /var/www/lxc.kmerhosting.com/.env /opt/kmerhosting-test/lxc/.env
```

| Variable | Test value |
| --- | --- |
| `YTS_TEST_MODE` | `true` |
| `APP_URL`, `YTS_PUBLIC_ORIGIN` | `https://lxc-test.kmerhosting.com` |
| `YTS_SESSION_SECRET` | a new value (`openssl rand -hex 32`), so sessions stay apart |
| `HOST`, `PORT` | remove from the file |

The other variables keep their production values: `DATABASE_URL` or `PGHOST`, `PGPORT`,
`PGDATABASE`, `PGUSER`, `PGPASSWORD`, `KMERHOSTING_GATEWAY_SECRET`, `DASHBOARD_SSO_EXCHANGE_URL`,
`KH_CENTRAL_BILLING_URL`, `KH_CENTRAL_BILLING_KEY`, `YTS_LXD_DOMAIN`, `YTS_RESERVED_DOMAINS`,
`YTS_APP_DOMAIN_ZONE*`, `MAILTRAP_*`, `MAILU_*`, `EMAIL_SUBJECT_PREFIX`. `YTS_TERMINAL_*` are unused.

## Install

```sh
certbot certonly --nginx -d lxc-test.kmerhosting.com
cp deploy/test/lxc-test.kmerhosting.com.conf /etc/nginx/sites-available/
ln -s /etc/nginx/sites-available/lxc-test.kmerhosting.com.conf /etc/nginx/sites-enabled/
nginx -t && systemctl reload nginx
cp deploy/test/lxc-hosting-test.service /etc/systemd/system/
systemctl daemon-reload && systemctl enable --now lxc-hosting-test
curl -fsS http://127.0.0.1:13050/healthz     # {"ok":true,"testMode":true}
curl -fsS https://lxc-test.kmerhosting.com/healthz
curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:13050/api/orders   # 403
```

Stop and remove the unit if `/healthz` does not say `"testMode":true`.

## Signing in

Sign in on `https://dash-test.kmerhosting.com` and open LXC from there: the test dashboard sends
the one-time sign-in ticket to `lxc-test.kmerhosting.com`, which exchanges it server to server.
No Supabase setting is needed for this.

## Update

```sh
cd /opt/kmerhosting-test/lxc-hosting-rust && git pull --ff-only
# then the Build section again, and:
systemctl restart lxc-hosting-test
```

## What is still real

- Signing in updates your row in `yts_users` (name, email, credit balance mirror), as production
  does on every sign-in.
- Pages read real customer data: use your own account.
- The sign-in ticket is consumed in the central account service and logged there.

## Remove

```sh
systemctl disable --now lxc-hosting-test
rm /etc/systemd/system/lxc-hosting-test.service /etc/nginx/sites-enabled/lxc-test.kmerhosting.com.conf
nginx -t && systemctl reload nginx && systemctl daemon-reload
rm -rf /opt/kmerhosting-test/lxc
```
