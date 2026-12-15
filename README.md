<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-inline-white.png">
  <img src=".github/assets/logo-inline-blue.png" alt="KmerHosting" height="56">
</picture>

# VPS Hosting (LXC)

**Order, run and manage LXC virtual servers: the portal behind lxc.kmerhosting.com, in Rust and SolidJS.**

[![CI](https://github.com/KmerHosting/lxc-hosting-rust/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/KmerHosting/lxc-hosting-rust/actions/workflows/ci.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](LICENSE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg?logo=rust)](https://www.rust-lang.org)
[![SolidJS 1.9](https://img.shields.io/badge/SolidJS-1.9-2c4f7c.svg?logo=solid&logoColor=white)](https://www.solidjs.com)
[![Ubuntu 24.04](https://img.shields.io/badge/CI-Ubuntu%2024.04-e95420.svg?logo=ubuntu&logoColor=white)](.github/workflows/ci.yml)

[Live](https://lxc.kmerhosting.com) · [Development](docs/DEVELOPMENT.md) · [Porting notes](PORTING.md) · [Test deployment](DEPLOY-TEST.md)

</div>

---

Customers pick a plan and an image; the portal creates the container on LXD, wires its network
and SSH, and runs its whole life: power, reinstall, snapshots, metrics, users and keys, a web
terminal, domains with HTTPS, one-click apps, managed databases, renewals and upgrades. Billing
uses the central KmerHosting credit, and sign-in the central account.

## Highlights

- **One binary, three commands:** `serve` (API, pages, workers), `terminal-gateway` (WebSocket terminal) and `guest-bootstrap` (guest scripts for tests).
- **Same contract** as the TypeScript portal: URLs, JSON API, cookies, tables, RPCs and host commands.
- **Read-only test mode:** `serve --test-mode` refuses every change, so a copy can run on the production database.
- **Tested on real LXD:** guest images and smoke checks run in CI on Ubuntu 24.04.

```
Browser → nginx ─┬─ lxc-hosting serve             (:3050)  API, pages, workers
                 └─ lxc-hosting terminal-gateway  (:3051)  web terminal
                          │
          PostgreSQL (Supabase) · LXD · central credit and sign-in
```

## Quick start

```sh
cd web && bun install --frozen-lockfile && bun run i18n:build && bun run build
cd ../server && cargo build --release      # embeds web/dist
cp ../.env.example .env                    # then fill it in
./target/release/lxc-hosting serve
```

The Supabase schema stays in `KmerHosting/lxc-hosting`; this repository has no migrations.

## Deploy

`install.sh` sets up a new host and `ops/deploy.sh` ships updates (details in
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)). [DEPLOY-TEST.md](DEPLOY-TEST.md) runs a read-only
copy on `lxc-test.kmerhosting.com`.
[DEPLOY-PROD.md](DEPLOY-PROD.md) is the step-by-step switch of production to this version, with rollback.

## License

[GNU Affero General Public License v3.0](LICENSE). Vanilla Framework is bundled under LGPL-3.0;
see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
