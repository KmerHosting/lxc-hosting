import { installConsent } from "./consent";
import { installUsage, track, trackPage } from "./usage-events";

// Usage statistics of the VPS portal: one fixed key per screen and per control, listed in
// docs/tracking-registry.json. Without the audience choice nothing is counted, and a screen that
// has no key here is never measured. No identifier, domain, name or typed text is ever a key.

export const WEBSITE = "https://kmerhosting.com";

/** Key of each address. Null: excluded on purpose. ":id" stands for any part. */
export const PATH_ROUTES: Record<string, string | null> = {
  "/": "home",
  "/about": "about",
  "/contact": "contact",
  "/pricing": "pricing",
  "/lxc": "lxc",
  "/lxc-vs-kvm": "lxc_vs_kvm",
  "/distributions": "distributions",
  "/deploy": "order.deploy",
  "/checkout": "order.checkout",
  "/login": "account.sign_in",
  "/register": "account.sign_up",
  "/forgot-password": "account.forgot_password",
  "/reset-password": null,
  "/legal/terms": "legal.terms",
  "/legal/privacy": "legal.privacy",
  "/legal/abuse": "legal.abuse",
  "/dashboard": "dashboard.home",
  "/dashboard/instances": "dashboard.servers",
  "/dashboard/instances/:id": "dashboard.server",
  "/dashboard/instances/:id/terminal": null,
  "/dashboard/databases": "dashboard.databases",
  "/dashboard/databases/new": "dashboard.database_new",
  "/dashboard/databases/:id": "dashboard.database",
  "/dashboard/billing": "dashboard.billing",
  "/dashboard/history": "dashboard.history",
  "/dashboard/profile": "dashboard.profile",
  "/dashboard/free-vps": "dashboard.free_vps",
  "/dashboard/custom/:id": "dashboard.custom_plan",
};

export function routeOfPath(pathname: string): string | null {
  const path = pathname.replace(/\/+$/, "") || "/";
  if (path in PATH_ROUTES) return PATH_ROUTES[path];
  const found = Object.keys(PATH_ROUTES).find((route) => route.includes(":") && new RegExp(`^${route.replace(/:id/g, "[^/]+")}$`).test(path));
  return found ? PATH_ROUTES[found] : null;
}

// A team member who opened the account of a customer is never counted. Until the session is read,
// neither are the screens that need one.
let teamView: boolean | undefined;
export function noteSession(impersonated: boolean) {
  teamView = impersonated;
  if (typeof window !== "undefined") trackPage();
}
export const isTeamView = () => teamView === true;

export function currentRoute(): string | null {
  if (teamView || (teamView === undefined && window.location.pathname.startsWith("/dashboard"))) return null;
  return routeOfPath(window.location.pathname);
}

/** Control key of an item of a fixed list in the code ("menu.dashboard_billing"). Never for customer data. */
export function menuKey(id: string, area = "menu") {
  return `${area}.${id.toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_+|_+$/g, "")}`;
}

export function installUsageStatistics() {
  installUsage({ surface: "portal", apiOrigin: WEBSITE, locale: () => document.documentElement.lang || "en", route: currentRoute });
  void installConsent(WEBSITE);
}

// --- Orders ---
type CheckoutCode = "out_of_stock" | "invalid_domain" | "dns_unverified" | "balance_short" | "promo_invalid" | "payment_failed" | "plan_unavailable" | "session_expired" | "network" | "other";
const CODES: Array<[RegExp, CheckoutCode]> = [
  [/insufficient|balance|credit/, "balance_short"],
  [/host_full|stock|capacity/, "out_of_stock"],
  [/dns|nameserver/, "dns_unverified"],
  [/domain/, "invalid_domain"],
  [/promo/, "promo_invalid"],
  [/plan|host_unavailable|closed/, "plan_unavailable"],
  [/session|unauthorized/, "session_expired"],
  [/payment|charge/, "payment_failed"],
];
/** The short word counted for a refusal. The error itself is never sent. */
export function checkoutCode(payload: { code?: unknown } | null): CheckoutCode {
  if (!payload) return "network";
  const code = String(payload.code ?? "").toLowerCase();
  return CODES.find(([pattern]) => code && pattern.test(code))?.[1] ?? "other";
}
type Step = "open" | "account" | "confirm" | "done";
export const checkoutStep = (step: Step, outcome: "started" | "ok" | "pending", plan: string) => track("checkout_step", { step, outcome, plan_code: plan });
export const checkoutError = (step: Step, payload: { code?: unknown } | null, plan: string) =>
  track("checkout_error", { step, outcome: "error", code: checkoutCode(payload), plan_code: plan });
export const planSelect = (plan: string) => track("plan_select", { plan_code: plan });
