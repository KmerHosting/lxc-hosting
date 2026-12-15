// Database Hosting: one small LXC container per database on the LXC host, reached over TLS at
// db.kmerhosting.com:<port> with an IP allowlist. Prices are in USD per month.

export type DatabaseEngine = "postgresql" | "mariadb" | "mongodb" | "redis" | "sqlite";

export type DatabaseEngineInfo = {
  slug: DatabaseEngine;
  name: string;
  /** Version installed by default. */
  version: string;
  /** Versions the customer can choose from (default first). Absent: only `version`. */
  versions?: string[];
  logo: string;
  /** Logo drawn in one dark colour: inverted in the dark theme. */
  mono?: boolean;
  description: string;
  /** Smallest plan the engine runs on (MongoDB needs more memory than 256 MB). */
  minPlan: DatabasePlanCode;
};

export const DATABASE_ENGINES: DatabaseEngineInfo[] = [
  {
    slug: "postgresql",
    name: "PostgreSQL",
    version: "18",
    versions: ["18", "19"],
    logo: "/db-logos/postgresql.svg",
    description: "Relational database with JSON, full-text search and extensions.",
    minPlan: "db-starter",
  },
  {
    slug: "mariadb",
    name: "MariaDB (MySQL compatible)",
    version: "11.8",
    logo: "/db-logos/mariadb.svg",
    description: "Works with MySQL clients, WordPress, Laravel and most PHP apps.",
    minPlan: "db-starter",
  },
  {
    slug: "mongodb",
    name: "MongoDB",
    version: "8.0",
    logo: "/db-logos/mongodb.svg",
    description: "Document database for JSON-shaped data.",
    minPlan: "db-standard",
  },
  {
    slug: "redis",
    name: "Redis",
    version: "7",
    logo: "/db-logos/redis.svg",
    description: "In-memory store for caches, queues and sessions, saved to disk.",
    minPlan: "db-starter",
  },
  {
    slug: "sqlite",
    name: "SQLite (libSQL)",
    version: "libSQL server 0.24",
    logo: "/db-logos/sqlite.svg",
    description: "SQLite over HTTPS with the libSQL server, for edge and serverless apps.",
    minPlan: "db-starter",
  },
];

export type DatabasePlanCode = "db-starter" | "db-standard" | "db-pro";

export type DatabasePlan = {
  code: DatabasePlanCode;
  name: string;
  ramMb: number;
  diskGb: number;
  vcpu: number;
  price: number;
};

export const DATABASE_PLANS: DatabasePlan[] = [
  { code: "db-starter", name: "Starter", ramMb: 256, diskGb: 2, vcpu: 1, price: 3 },
  { code: "db-standard", name: "Standard", ramMb: 512, diskGb: 10, vcpu: 1, price: 6 },
  { code: "db-pro", name: "Pro", ramMb: 1024, diskGb: 25, vcpu: 2, price: 12 },
];

/** Versions offered for an engine (default first). */
export function engineVersions(engine: DatabaseEngineInfo) {
  return engine.versions?.length ? engine.versions : [engine.version];
}

/** Version a database runs: the one chosen at order, else the engine default. */
export function databaseVersion(engine: DatabaseEngineInfo | undefined, chosen?: string | null) {
  return chosen || engine?.version || "";
}

export const DATABASE_HOSTNAME = "db.kmerhosting.com";
/** Daily backups kept per database; manual backups kept on top of them. */
export const DAILY_BACKUPS_KEPT = 7;
export const MANUAL_BACKUPS_KEPT = 3;

export function findEngine(slug: string | null | undefined) {
  return DATABASE_ENGINES.find((engine) => engine.slug === slug);
}

export function findDatabasePlan(code: string | null | undefined) {
  return DATABASE_PLANS.find((plan) => plan.code === code);
}

export function planRank(code: DatabasePlanCode) {
  return DATABASE_PLANS.findIndex((plan) => plan.code === code);
}

export function engineFitsPlan(engine: DatabaseEngineInfo, plan: DatabasePlanCode) {
  return planRank(plan) >= planRank(engine.minPlan);
}

export function isDatabasePlan(code: string | null | undefined) {
  return Boolean(code && code.startsWith("db-"));
}

/** Database names and user names: lowercase letter first, then letters, digits or underscores. */
export const DATABASE_NAME_PATTERN = /^[a-z][a-z0-9_]{2,30}$/;
