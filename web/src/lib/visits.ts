// How visitors reach this app from outside: a link with UTM parameters or another website. The
// first page of the tab is sent to kmerhosting.com (server/src/clicks.rs of the website), which the
// Admin Console shows. No cookie, and no click or later page is sent. The same file is in
// KmerHosting/dash and KmerHosting/lxc-hosting.
const KEY = "kh_visit";
const ENDPOINT = "https://kmerhosting.com/api/clicks";
const HOSTS = ["dash.kmerhosting.com", "lxc.kmerhosting.com"];
/** Sites that only send people back here: our own, sign-in and payment. */
const RETURNS = ["kmerhosting.com", "accounts.google.com", "github.com", "paypal.com", "stripe.com", "notchpay.co", "camerpay.com", "camerpay.net", "supabase.co"];

type Utm = { utm: string; medium: string; campaign: string; term: string; content: string };
export type Visit = Utm & { visit: string; referrer: string };

const NONE: Utm = { utm: "", medium: "", campaign: "", term: "", content: "" };
const NAMES = Object.keys(NONE) as (keyof Utm)[];

/** The UTM parameters of an address, or null when it has none. */
export function utmOf(search: string): Utm | null {
  const query = new URLSearchParams(search);
  const read = (name: string, max: number) => (query.get(`utm_${name}`) || "").trim().slice(0, max);
  const utm = { utm: read("source", 60), medium: read("medium", 60), campaign: read("campaign", 100), term: read("term", 100), content: read("content", 100) };
  return NAMES.some((name) => utm[name]) ? utm : null;
}

/** Whether the visitor comes from a website that is neither ours nor a sign-in or payment page. */
export function isOutside(referrer: string): boolean {
  try {
    const host = new URL(referrer).hostname.toLowerCase();
    return host !== "" && !RETURNS.some((site) => host === site || host.endsWith(`.${site}`));
  } catch {
    return false;
  }
}

/** The visit to remember for this tab, and whether it is sent. Null when the tab is already counted. */
export function nextVisit(saved: Partial<Visit> | null, search: string, referrer: string): { visit: Visit; send: boolean } | null {
  const utm = utmOf(search);
  if (saved?.visit && (!utm || NAMES.every((name) => (saved[name] || "") === utm[name]))) return null;
  return {
    // Without the query of the referring address: only the site is used.
    visit: { visit: Math.random().toString(36).slice(2, 12), referrer: referrer.split(/[?#]/)[0].slice(0, 300), ...(utm ?? NONE) },
    send: Boolean(utm) || isOutside(referrer),
  };
}

/** Call once, before the router starts: a redirect may drop the parameters. */
export function recordVisit() {
  try {
    if (!HOSTS.includes(window.location.hostname)) return;
    const saved = JSON.parse(window.sessionStorage.getItem(KEY) || "null") as Partial<Visit> | null;
    const next = nextVisit(saved, window.location.search, document.referrer);
    if (!next) return;
    window.sessionStorage.setItem(KEY, JSON.stringify(next.visit));
    if (!next.send) return;
    // A plain text body and no-cors: no preflight, and the answer is not needed.
    void fetch(ENDPOINT, {
      method: "POST", mode: "no-cors", keepalive: true, credentials: "omit",
      body: JSON.stringify({ kind: "visit", page: window.location.pathname, ...next.visit }),
    }).catch(() => undefined);
  } catch {
    // Storage blocked or unreadable: nothing is counted.
  }
}
