// Writes server/data/catalog.json from the catalog files the interface uses (src/data), so the
// Rust server and the browser read the same plans, systems, apps and database engines.
// CI runs it and fails when the committed JSON differs: edit src/data, then run `bun run catalog`.
import { writeFileSync } from "node:fs";
import { APP_ADDRESS_UPDATE, APP_CATALOG, OS_RESERVED_GB, PLAN_RESOURCES } from "../src/data/apps";
import { CUSTOM_PLAN_PORTS } from "../src/data/custom-plans";
import { DATABASE_ENGINES, DATABASE_PLANS, DATABASE_HOSTNAME, DAILY_BACKUPS_KEPT, MANUAL_BACKUPS_KEPT } from "../src/data/databases";
import { EXTRA_PORT_BASE, EXTRA_PORT_LAST, EXTRA_PORT_SLOT } from "../src/data/extra-ports";
import { FREE_VPS, MANAGED_PRICE_MULTIPLIER, distributions, plans } from "../src/data/plans";

const catalog = {
  plans: plans.map(({ code, name, price, vcpu, ports, snapshots }) => ({ code, name, price, vcpu, ports, snapshots })),
  distributions: distributions.map(({ name, alias }) => ({ name, alias })),
  freeVps: { outOfStock: FREE_VPS.outOfStock, renewWindowDays: FREE_VPS.renewWindowDays, keepStoppedDays: FREE_VPS.keepStoppedDays },
  managedPriceMultiplier: MANAGED_PRICE_MULTIPLIER,
  extraPorts: { base: EXTRA_PORT_BASE, slot: EXTRA_PORT_SLOT, last: EXTRA_PORT_LAST, customPlanPorts: CUSTOM_PLAN_PORTS },
  apps: APP_CATALOG,
  appAddressUpdate: APP_ADDRESS_UPDATE,
  planResources: PLAN_RESOURCES,
  osReservedGb: OS_RESERVED_GB,
  databaseEngines: DATABASE_ENGINES.map(({ slug, name, version, versions, minPlan }) => ({ slug, name, version, versions: versions ?? null, minPlan })),
  databasePlans: DATABASE_PLANS,
  databaseHostname: DATABASE_HOSTNAME,
  dailyBackupsKept: DAILY_BACKUPS_KEPT,
  manualBackupsKept: MANUAL_BACKUPS_KEPT,
};

writeFileSync(new URL("../../server/data/catalog.json", import.meta.url), `${JSON.stringify(catalog, null, 2)}\n`);
