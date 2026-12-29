import { dash } from "@/lib/app-urls";

// A signed-out visitor who presses "Join the waitlist" has to sign in on the Dashboard first and
// comes back in a new page. The click is kept for a short while so the page can finish it.
const KEY = "kh-free-vps-waitlist-click";
const MAX_AGE_MS = 30 * 60_000;

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;

function browserStore(): Store | null {
  try {
    return window.localStorage;
  } catch {
    return null; // storage refused by the browser
  }
}

/** The Dashboard page that signs the visitor in and leads back to the Free VPS page. */
export const FREE_VPS_SIGN_IN_URL = dash("/?view=free-vps");

export function rememberWaitlistClick(now = Date.now(), store: Store | null = browserStore()) {
  try {
    store?.setItem(KEY, String(now));
  } catch {
    // Without storage the visitor presses the button again after signing in.
  }
}

/** Whether the visitor pressed the button less than 30 minutes ago. Forgets the click. */
export function takeWaitlistClick(now = Date.now(), store: Store | null = browserStore()): boolean {
  try {
    const at = Number(store?.getItem(KEY) || 0);
    store?.removeItem(KEY);
    return at > 0 && now - at >= 0 && now - at < MAX_AGE_MS;
  } catch {
    return false;
  }
}

/** The address without ?join=waitlist, which the Dashboard button "Join the waitlist" adds, or null
 * when it is not there. The page drops it once read: a reload must not put back somebody who left. */
export function withoutJoinRequest(href: string): string | null {
  const url = new URL(href);
  if (url.searchParams.get("join") !== "waitlist") return null;
  url.searchParams.delete("join");
  return url.pathname + url.search + url.hash;
}
