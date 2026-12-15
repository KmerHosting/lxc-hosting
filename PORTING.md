# Porting notes

Source: [KmerHosting/lxc-hosting](https://github.com/KmerHosting/lxc-hosting) (TanStack Start + React + Nitro on Node, pm2). Target: this repository (Rust axum server, SolidJS interface, systemd).

Status words: **ported** (same behaviour, checked by tests or by reading both sides), **partial** (ported with a known gap or a deviation listed below), **not ported**.

Supabase schema and Edge Functions are not in this repository: the schema is in `lxc/supabase` of the private KmerHosting/kmerhosting-supabase.

## JSON API

Every route keeps its URL, methods, request body checks (zod messages reproduced), status codes, JSON shapes, cookies and authorization checks. Unsupported methods answer 405; unknown `/api` paths answer 404.

| Route | Methods | Rust handler | Status |
| --- | --- | --- | --- |
| `/api/auth/kmerhosting` | POST | `routes::auth::kmerhosting` | ported |
| `/api/auth/me` | GET | `routes::auth::me` | ported |
| `/api/auth/logout` | POST | `routes::auth::logout` | ported |
| `/api/auth/login`, `/login/2fa`, `/register`, `/register/otp`, `/forgot-password` | as source | `routes::auth::*_retired` | ported (retired, 410 as in the source) |
| `/api/profile` | GET, PATCH | `routes::account::profile`, `profile_retired` | ported |
| `/api/profile/password`, `/2fa`, `/delete-account` | as source | `routes::auth::*_retired` | ported (retired) |
| `/api/profile/billing` | PUT | `routes::account::profile_billing` | ported |
| `/api/profile/language` | PATCH | `routes::account::language` | ported |
| `/api/billing` | GET | `routes::account::billing` | ported |
| `/api/billing/documents/{id}/download` | GET | `routes::account::document_download` | partial (PDF layout matches; QR code bitmap may differ) |
| `/api/history` | GET | `routes::account::history` | ported |
| `/api/promo` | GET, POST | `routes::account::promo_grants`, `promo_quote` | ported |
| `/api/custom-offers/{id}` | GET | `routes::account::custom_offer` | ported |
| `/api/orders` | POST | `routes::orders::create` | ported |
| `/api/domains/check` | GET, POST | `routes::manage::public_domain_*` | ported |
| `/api/instances` | GET | `routes::instances::list` | ported |
| `/api/instances/{id}` | GET | `routes::instances::detail` | ported |
| `/api/instances/{id}/actions` | POST | `routes::instances::action` | ported |
| `/api/instances/{id}/terminal-ticket` | POST | `routes::instances::terminal_ticket` | ported |
| `/api/instances/{id}/events` | GET | `routes::instances::events` | ported |
| `/api/instances/{id}/metrics` | GET | `routes::instances::metrics` | ported |
| `/api/instances/{id}/reinstall` | POST | `routes::instances::reinstall` | partial (lock released on error, see deviations) |
| `/api/instances/{id}/retry-provisioning` | POST | `routes::instances::retry_provisioning` | ported |
| `/api/instances/{id}/root-password` | PATCH | `routes::instances::root_password` | ported |
| `/api/instances/{id}/snapshots` | GET, POST, PUT, DELETE | `routes::instances::snapshots_*` | partial (restore releases its lock on every exit path) |
| `/api/instances/{id}/linux-users` | GET, POST | `routes::instances::linux_users_*` | ported |
| `/api/instances/{id}/ssh-keys` | GET, POST, DELETE | `routes::instances::ssh_keys_*` | ported |
| `/api/instances/{id}/subscription` | PATCH | `routes::manage::subscription` | ported |
| `/api/instances/{id}/upgrade` | GET, POST | `routes::manage::upgrade_*` | ported |
| `/api/instances/{id}/storage-addon` | GET, POST | `routes::manage::storage_*` | ported |
| `/api/instances/{id}/apps` | GET, POST, PATCH, DELETE | `routes::manage::apps_*` | ported (app move: see tests) |
| `/api/instances/{id}/domains` | GET, POST, PATCH, DELETE | `routes::manage::domains_*` | ported |
| `/api/instances/{id}/domains/check` | POST | `routes::manage::instance_domain_check` | ported |
| `/api/databases` | GET, POST | `routes::databases::list`, `create` | ported |
| `/api/databases/{id}` | GET, POST | `routes::databases::detail`, `action` | ported |
| `/api/databases/{id}/backups/{backup_id}` | GET | `routes::databases::download_backup` | ported |
| `/api/internal` | GET, POST, DELETE | `routes::internal::*` | ported (signed gateway, replay guard, scopes) |
| `/sitemap.xml` | GET | `routes::account::sitemap` | ported (still uses the source's `SITE_URL`) |

## Server internals

| Area | Source | Rust | Status |
| --- | --- | --- | --- |
| Sessions, impersonation cookie, central account checks | `session.ts` | `session.rs` | ported (a missing session secret answers 401 instead of 500) |
| Central SSO and credit, debit refunds | `central-credit.ts` | `central_credit.rs`, `billing*.rs` | ported |
| LXD client, container lifecycle, host commands | `lxd.ts` | `lxd.rs` | ported (every argument passed as a separate exec argument or shell-quoted) |
| Provisioning, reinstall, root disk | `provisioning`, `reinstall` | `lxd.rs`, `instance_reinstall.rs` | ported |
| Guest bootstrap (ssh, motd, network, cloud-init, nic, password) | `guest-bootstrap.ts`, `motd.ts` | `guest.rs`, `scripts/guest/` | ported (golden outputs) |
| Networking: SSH/UDP ports, extra ports, isolation, IPv6 | `network*.ts` | `network.rs`, `reconcile.rs` | ported |
| Domains, DNS checks, Nginx routes, ACME | `domain-proxy.ts`, `instance-domains.ts`, `subdomains.ts` | `domain_proxy.rs`, `instance_domains.rs`, `subdomains.rs` | ported (`is_ip` also rejects IPv6 zone ids) |
| One-click apps | `app-installers.ts` | `app_installers.rs`, `instance_apps.rs`, `data/apps/` | ported (golden scripts) |
| Managed databases, allowlists, backups | `database-engines.ts`, `databases.ts` | `database_engines.rs`, `databases.rs` | ported (allowlist entries are checked before they reach nftables) |
| Reseller pools | `reseller-pools.ts` | `reseller_pools.rs` | ported |
| Billing cycle, renewals, upgrades, storage add-ons, promo | `subscriptions.ts` and others | `subscriptions.rs`, `storage_addons.rs`, `billing_actions.rs` | ported |
| Invoice and receipt PDFs | pdf-lib | `billing_pdf.rs` | partial (texts and layout tested with pdftotext; the QR image may differ) |
| Email outbox and Mailtrap | `mail.ts` | `mail.rs`, `email_outbox.rs` | partial (`sendOtpEmail` not ported: no route uses it) |
| Metrics and reconciliation workers | `metrics.ts`, `reconcile.ts` | `metrics.rs`, `reconcile.rs`, `jobs.rs` | ported (database setup ticks no longer overlap) |
| Terminal gateway | `server/terminal-gateway.mjs` | `terminal.rs`, `terminal_ticket.rs` (`lxc-hosting terminal-gateway`) | ported |
| Page rendering | SSR (TanStack Start) | SPA: `index.html` for every client route, 404 status for unknown paths | partial (no server-side rendering; titles and meta set in the browser) |
| pm2 | `ecosystem.config.cjs` | `deploy/systemd/*.service` | ported (same ports and directory, runs as root as before) |

## Interface

All pages are ported to SolidJS with the same texts, Carbon look, fonts and colours: home, lxc, lxc-vs-kvm, pricing, distributions, about, contact, legal (terms, privacy, abuse), login, register, forgot-password, reset-password, deploy, checkout, and the dashboard (overview, instances, instance detail with all tabs and modals, terminal, databases list, new and detail, custom offer, free VPS, billing, history, profile). Translations are copied unchanged; `@kmerhosting/i18n` stays at v0.4.0.

Differences:

- Radix/shadcn components replaced by small Solid components (`components/ui/carbon.tsx`); Kobalte only for dialog, menu, select and popover. The overflow menu renders without a portal.
- recharts replaced by an own SVG line chart (`components/dashboard/LineChart.tsx`).
- The DNS check panel of an instance keeps the endpoint of the first instance opened (navigating between instances inside the page does not refresh it).
- The databases list polling was reworked (a small fix over the source behaviour).
- Tailwind is kept only to compile `styles.css`; Vanilla Framework is bundled as in the source.

## Tests

| Source test | Where | Status |
| --- | --- | --- |
| deploy-search, terminal-tools, region-label, i18n-catalog, lxc-billing-i18n, lxc-dashboard-i18n, lxc-provision-i18n, lxc-public-i18n | `web/tests` | ported |
| http-status | `web/tests` + `pages.rs` (error page) | ported |
| renewal-notices | `web/tests` (warning days) + source contract | ported |
| app-catalog | `app_installers.rs`, `catalog.rs` | ported |
| central-account-sync, central-debit-reversal, instance-safety, internal-api, promo-once-per-account, reseller-pools, reinstall-root-disk, lxd-addresses | `tests/source_contracts.rs` + unit tests | ported |
| default-motd, dns-check, extra-ports, linux-users, network-isolation, ssh-keys, storage-addons, subdomain-zones, udp-port | unit tests in the matching modules | ported |
| billing-history | address validation and schema tests | partial (the append-only table check is a database grant, outside this repository) |
| balance-only-checkout, central-auth-only | retired-route and checkout tests | partial |
| impersonation-write, session-revocation | `session.rs` cookie tests | partial (the database-backed write recording and revocation paths are not exercised without a database) |
| managed-pricing | `catalog.rs` pricing tests | partial |
| instance-name | `reconcile.rs` name test | partial |
| app-reconfigure | golden reconfigure scripts, POSIX shell check | partial |
| app-move | none | not ported (needs a database and LXD fakes) |
| db-pool | none | not ported (Node-specific: uncaught pool errors) |

CI also runs: actionlint, ShellCheck, gitleaks, `cargo audit`, and a check that `server/data/catalog.json` matches `web/src/data`. The migration-name check of the source stays in the source repository with the migrations.

## Deviations on purpose

- Hardening: database allowlist entries can no longer inject nftables syntax; `is_ip` rejects IPv6 zone ids; `safeInternalPath` rejects backslashes.
- The reinstall lock is released when the reinstall fails to start.
- Request bodies are limited to 4 MiB.
- A failed root password change or setup no longer carries the password: the source put the whole command, password included, in the error, and so in the reinstall failure event's metadata and in the logs. The error now names the command without its script (`lxd::set_root_password`).
- Date strings assume UTC where the source used the server's local `Date.toString`.
- Added for test copies on the production database (DEPLOY-TEST.md): `serve --test-mode` / `YTS_TEST_MODE=true` now also refuses API changes, background workers, changing `lxc` and host commands and the terminal gateway (the source only captured emails), `GET /healthz`, and `NEXT_PUBLIC_DASH_URL` for the dashboard links.

## Kept as in the source (worth a look)

- Dead one-time-code helpers remain unused, as in the source.
- The sitemap still uses the source's `SITE_URL`.
