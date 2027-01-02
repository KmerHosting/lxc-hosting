import { storageBlocks } from "./order-storage";

// Search parameters of /deploy and /checkout links. Same rules as the zod schema of the source
// (src/lib/deploy-search.ts there): values are read the way TanStack Router read them (JSON when it
// parses, else the raw string), an unknown plan or an over-long app slug is an error, and an
// unexpected `free` value is ignored instead of breaking the page.
export const DEPLOY_PLANS = ["t512", "t1g", "t2g", "t4g", "t8g", "t12g", "t16g"] as const;
export type DeployPlan = (typeof DEPLOY_PLANS)[number];
export type DeploySearch = { plan?: DeployPlan; free?: boolean; app?: string; months?: 1 | 3 | 6 | 12; promo?: string; step?: "system" };

export class SearchError extends Error {
  status = 400;
}

/** TanStack's parseSearchWith(JSON.parse) for one value. */
export function searchValue(raw: string): unknown {
  try {
    return JSON.parse(raw);
  } catch {
    return raw;
  }
}

export function searchObject(query: string | URLSearchParams): Record<string, unknown> {
  const params = typeof query === "string" ? new URLSearchParams(query.startsWith("?") ? query.slice(1) : query) : query;
  const out: Record<string, unknown> = {};
  params.forEach((value, key) => {
    out[key] = searchValue(value);
  });
  return out;
}

export function parseDeploySearch(search: Record<string, unknown>): DeploySearch {
  const out: DeploySearch = {};
  if (search.plan !== undefined) {
    if (typeof search.plan !== "string" || !(DEPLOY_PLANS as readonly string[]).includes(search.plan)) throw new SearchError("Invalid plan");
    out.plan = search.plan as DeployPlan;
  }
  if (search.free !== undefined) {
    // free=1 comes from the dashboard pop-up for a free offer; checkout applies it.
    const value = search.free;
    const known = value === true || value === false || value === 0 || value === 1 || ["1", "0", "true", "false"].includes(value as string);
    out.free = known ? value === true || value === 1 || value === "1" || value === "true" : undefined;
  }
  if (search.app !== undefined) {
    // app=<slug> preselects an app from the catalog (links from app pages).
    if (typeof search.app !== "string" || search.app.length > 40) throw new SearchError("Invalid app");
    out.app = search.app;
  }
  // months=12&promo=<code> comes from a promo banner: the period is preselected and checkout applies
  // the code. Values that cannot be used are ignored, so an old link still opens the page.
  if ([1, 3, 6, 12].includes(Number(search.months))) out.months = Number(search.months) as DeploySearch["months"];
  const promo = promoCode(search.promo);
  if (promo) out.promo = promo;
  // step=system skips the plan step: only with a plan in the link, there is nothing chosen otherwise.
  if (search.step === "system" && out.plan) out.step = "system";
  return out;
}

/** A promo code from a link, or undefined when it cannot be one (same rule as promo_codes.code). */
function promoCode(value: unknown) {
  const code = String(value ?? "").trim().toUpperCase();
  return /^[A-Z0-9-]{4,40}$/.test(code) ? code : undefined;
}

export type CheckoutSearch = {
  plan: string;
  region: string;
  distro: string;
  hostname: string;
  sshKey: string;
  months: 1 | 3 | 6 | 12;
  managed: boolean;
  free: boolean;
  app?: string;
  appDomain?: string;
  hostId?: string;
  promo?: string;
  /** Blocks of extra storage; absent for none. */
  storage?: number;
  /** Backups ordered with the server; absent for none. */
  backups?: true;
};

/** The checkout route's zod schema (validateSearch), field by field; an invalid value is a 400. */
export function parseCheckoutSearch(search: Record<string, unknown>): CheckoutSearch {
  const text = (key: string, fallback: string, max?: number) => {
    const value = search[key];
    if (value === undefined) return fallback;
    if (typeof value !== "string" || (max !== undefined && value.length > max)) throw new SearchError(`Invalid ${key}`);
    return value;
  };
  const optional = (key: string, max: number) => {
    const value = search[key];
    if (value === undefined) return undefined;
    if (typeof value !== "string" || value.length > max) throw new SearchError(`Invalid ${key}`);
    return value;
  };
  let months: CheckoutSearch["months"] = 1;
  if (search.months !== undefined) {
    const value = Number(search.months);
    if (![1, 3, 6, 12].includes(value)) throw new SearchError("Invalid months");
    months = value as CheckoutSearch["months"];
  }
  let managed = false;
  if (search.managed !== undefined) {
    const value = search.managed;
    if (typeof value === "boolean") managed = value;
    else if (value === "true" || value === "false") managed = value === "true";
    else throw new SearchError("Invalid managed");
  }
  let free = false;
  if (search.free !== undefined) {
    const value = search.free;
    if (typeof value === "boolean") free = value;
    else if (value === 0 || value === 1) free = value === 1;
    else if (value === "1" || value === "0" || value === "true" || value === "false") free = value === "1" || value === "true";
    else throw new SearchError("Invalid free");
  }
  const storage = storageBlocks(search.storage);
  if (storage === null) throw new SearchError("Invalid storage");
  const backups = search.backups === true || search.backups === "true" ? true : undefined;
  return {
    plan: text("plan", "t2g"),
    region: text("region", "FR"),
    distro: text("distro", "Ubuntu 24.04 LTS"),
    hostname: text("hostname", ""),
    sshKey: text("sshKey", ""),
    months,
    managed,
    free,
    app: optional("app", 40),
    appDomain: optional("appDomain", 253),
    hostId: optional("hostId", 64),
    promo: promoCode(search.promo),
    storage,
    backups,
  };
}

/** TanStack Router's search serializer: JSON for values that are not plain strings, strings as is
 * unless they would parse as JSON. Checkout reads them back with searchObject(). */
export function stringifySearch(search: Record<string, unknown>) {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(search)) {
    if (value === undefined) continue;
    if (typeof value === "string") {
      let parses = false;
      try {
        JSON.parse(value);
        parses = true;
      } catch {
        parses = false;
      }
      params.set(key, parses ? JSON.stringify(value) : value);
    } else params.set(key, JSON.stringify(value));
  }
  const text = params.toString();
  return text ? `?${text}` : "";
}

/** return_to of the sign-in page and continue_url of the top-up page are dropped past 500 characters. */
const MAX_RETURN_PATH = 400;

/** The checkout page with these choices. `short`: without the SSH key when it makes the address too
 * long to come back to. */
export function checkoutPath(search: CheckoutSearch, short = false) {
  const path = `/checkout${stringifySearch(search)}`;
  return short && path.length > MAX_RETURN_PATH ? `/checkout${stringifySearch({ ...search, sshKey: undefined })}` : path;
}
