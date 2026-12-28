# Development guide

The details behind the [README](../README.md): architecture, configuration, scripts, CI and deployment.

## What it does

The portal runs on a host with LXD. Customers pick a plan and a Linux image, and the portal creates the container, wires up networking and SSH, and then manages its whole lifecycle: power controls, reinstall, snapshots, metrics, Linux users and SSH keys, a root web terminal, domains with HTTPS, one-click apps, managed databases, renewals, upgrades and storage add-ons. Billing uses the central KmerHosting prepaid credit; sign-in goes through the central KmerHosting account.

## Architecture

```
                 Browser
                    |
              Nginx (HTTPS)
          +---------+-----------------+
          |                           |
  lxc-hosting serve (:3050)   lxc-hosting terminal-gateway (:3051)
  axum: JSON API, pages,      WebSocket bridge to the container
  background workers          (tickets signed by the web server)
          |                           |
          +-------------+-------------+
                        |
        +---------------+----------------+
        |               |                |
   PostgreSQL       LXD (project     Central KmerHosting
   (Supabase)     lxc-vps-hosting)    credit and SSO
                        |
               LXC containers (customer servers)
```

One binary, `lxc-hosting`, has three subcommands:

| Subcommand | Purpose |
| --- | --- |
| `serve` | The web server on `HOST:PORT` (127.0.0.1:3050). Serves the JSON API under `/api`, `/sitemap.xml`, and the SolidJS interface, which is built into the binary at compile time. Also runs the background workers (provisioning, billing cycle, renewal notices, metrics, reconciliation, email outbox, database setup). |
| `terminal-gateway` | The WebSocket terminal on `127.0.0.1:$YTS_TERMINAL_PORT` (3051), reached through Nginx at `/terminal-ws`. |
| `guest-bootstrap ssh\|motd\|network\|cloud-init\|nic\|password` | Prints the guest setup scripts; used by the guest image tests. |

The binary reads `.env` from its working directory.

## Members of an account

A customer can let other people work on their account (roles and permissions: `docs/ACCOUNT_MEMBERS.md` in kmerhosting-supabase). The dash opens the portal for them with a ticket of its own kind, and the session holds the account's owner and the member.

- `server/src/member_rules.rs`: the permission each API route needs. A route that is not listed is closed to members, so add a new one there (a test checks that every route of `app.rs` is decided).
- `server/src/members.rs`: on every request of a member, reads the membership in the database, checks the permission, records a change in the owner's history before it runs, and takes passwords and the balance out of the answer when the role does not include them.
- A member session lasts 8 hours and is never extended. Removing a member ends it on the next request. A terminal that is already open stays open, and SSH keys or passwords they copied keep working: change those.

## Domains of Instant Deploy projects

`server/src/instant/domains.rs`. A project is built at once and goes online when the domain its owner entered is verified; there is no free address for new projects.

All the projects and servers of a host share one IPv4, so an A record that points to it does not say whose domain it is. The proof is a change seen after the request:

| Record when the domain is entered | What the customer does |
| --- | --- |
| Not pointing here | Creates one A record |
| Already pointing here, domain known as this account's (registered with KmerHosting, or a subdomain of a name it serves on a VPS) | Nothing |
| Already pointing here, otherwise | Deletes the A record, waits until the page says it is gone, creates it again |

Refused: KmerHosting names, a name served by a VPS, an app or another project, a name whose domain belongs to another account, a name under a wildcard record that points here, a fourth waiting domain. A request ends after 48 hours. Two accounts waiting for one name both stop (`conflict`): support decides. An owner takes a name back from another project by deleting its A record for 24 hours and asking for it.

## Repository layout

```
server/                  Rust crate (edition 2024)
  src/main.rs            subcommands
  src/app.rs             router, static files, client routes
  src/routes/            API handlers (auth, account, orders, instances, manage, databases, internal)
  src/*.rs               domain modules: LXD, provisioning, billing, apps, domains, terminal, workers
  src/billing_pdf.rs     invoice and receipt PDFs
  data/catalog.json      plan and image catalog, exported from web/src/data (bun run catalog)
  data/apps/             one-click app scripts
  scripts/guest/         guest bootstrap scripts (embedded)
  tests/                 source contracts, golden outputs and fixtures
  build.rs               embeds web/dist into the binary
web/                     SolidJS + TypeScript + Vite interface
  src/pages/             public pages and dashboard
  src/components/        site shell, dashboard and Carbon-style UI components
  src/lxc-overlay*, *-i18n.ts   translations (copied unchanged from the source)
  tests/                 bun tests
deploy/systemd/          lxc-hosting.service, lxc-hosting-terminal.service
deploy/nginx/            site template rendered by install.sh
ops/                     deploy.sh, migrate.sh, restore-existing-host.sh
install.sh               fresh host installer
migrate-install.sh       moves an existing pm2 install to this edition
.github/                 CI, guest image and smoke workflows
```

## Requirements

- Ubuntu 24.04 host with LXD, Nginx and Certbot (installed by `install.sh`).
- Rust stable (edition 2024) and bun 1.4 to build.
- PostgreSQL: the Supabase database; schema in `lxc/supabase` of the private KmerHosting/kmerhosting-supabase.

## Build and run locally

```sh
cd web
bun install --frozen-lockfile
bun run i18n:build      # @kmerhosting/i18n ships without dist/
bun run build           # writes web/dist
cd ../server
cargo build --release   # embeds web/dist
cp ../.env.example .env # then fill it in
./target/release/lxc-hosting serve
```

For interface work, `bun run dev` in `web/` starts Vite. Set `LXC_WEB_DIR` to serve a `dist` folder from disk instead of the copy built into the binary.

## Configuration

`.env.example` lists every variable, with placeholders only. Never commit real values. The main ones:

| Variable | Purpose |
| --- | --- |
| `PGHOST`, `PGPORT`, `PGDATABASE`, `PGUSER`, `PGPASSWORD`, `PGSSLMODE` (or `DATABASE_URL`) | PostgreSQL (Supabase) connection |
| `DASHBOARD_SSO_EXCHANGE_URL` | Exchanges a central KmerHosting sign-in for a portal session |
| `KH_CENTRAL_BILLING_URL`, `KH_CENTRAL_BILLING_KEY` | Central KmerHosting credit service |
| `KMERHOSTING_GATEWAY_SECRET` | Shared with the dash's signed API gateway (internal API) |
| `APP_URL`, `YTS_PUBLIC_ORIGIN` | Public URL and origin of the portal |
| `YTS_SESSION_SECRET` | Signs session cookies |
| `YTS_TERMINAL_SECRET`, `YTS_TERMINAL_PORT` | Terminal tickets and the gateway port |
| `YTS_LXD_DOMAIN`, `YTS_ACME_EMAIL`, `YTS_RESERVED_DOMAINS` | Host domains and certificates |
| `YTS_TEST_MODE` | When `true`, a read-only test copy (see [DEPLOY-TEST.md](../DEPLOY-TEST.md)); emails are logged instead of sent |
| `MAILTRAP_TOKEN`, `MAILTRAP_SENDER_EMAIL`, `MAILTRAP_SENDER_NAME` | Transactional email |
| `MAILTRAP_API_URL` | Optional. Another address that accepts the same send requests |

## Testing and CI

```sh
cd server && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd web && bun run typecheck && bun run test
```

The invoice PDF test reads the PDF back with `pdftotext` when it is installed (poppler-utils). `.github/workflows/ci.yml` runs on every push and pull request: web install, i18n build, type-check, tests, build and catalog check; cargo fmt, clippy, tests and a release build; `cargo audit`; actionlint, ShellCheck and gitleaks. `guest-images.yml` and `smoke.yml` run on the self-hosted `kh-ubuntu` runners as in the source.

## Deployment

Nothing here deploys by itself.

- **New host**: `install.sh` installs the system packages, Rust and bun, LXD and Nginx, writes `.env`, applies the schema from `lxc/supabase` of KmerHosting/kmerhosting-supabase (the host needs read access to it), renders `deploy/nginx`, and runs `ops/deploy.sh`.
- **Update**: `ops/deploy.sh` builds the interface and the binary, copies the binary to `.releases/<commit>/`, switches the `.live` link, installs the systemd units and restarts `lxc-hosting` and `lxc-hosting-terminal`. It removes the old pm2 apps if they are still there. It keeps the last five releases.
- **Existing pm2 install**: `migrate-install.sh` stops the old processes, installs this edition in the same directory and checks both units.
- **Test copy**: [DEPLOY-TEST.md](../DEPLOY-TEST.md) runs a read-only copy on `lxc-test.kmerhosting.com` next to production.
- **Schema**: `ops/migrate.sh` applies the migrations from `$APP_DIR/.schema/lxc/supabase/migrations` (refresh with `git -C .schema pull`).

Paths and ports are unchanged: `/var/www/lxc.kmerhosting.com`, 3050 and 3051. Logs: `journalctl -u lxc-hosting -u lxc-hosting-terminal`.
