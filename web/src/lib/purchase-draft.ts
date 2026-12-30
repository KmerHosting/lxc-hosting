// An order kept in this browser while the customer signs in or tops up the balance. The address only
// carries ?draft=<id>: the choices stay here, so a long SSH key never makes the address too long, and
// the top-up can finish in another tab. The same file is in the dash and lxc-hosting repositories.
//
// Two ways back:
//   "signin": the form is filled in again and nothing is charged; the customer presses Pay.
//   "topup":  the order the customer already confirmed is finished, once, for the same account and
//             the same amount.

const PREFIX = "kmerhosting.purchase.";
export const DRAFT_LIFETIME_MS = 24 * 60 * 60 * 1000;
export const DRAFT_PARAM = "draft";

export type DraftResume = "signin" | "topup";
export type PurchaseDraft<T = Record<string, unknown>> = {
  id: string;
  kind: string;
  data: T;
  /** Amount the customer saw, in millionths of a dollar. */
  amountMicros: number;
  /** The server answers a second request with the same key with the first order. */
  idempotencyKey: string;
  resume: DraftResume;
  /** Account that confirmed the order; null while signed out. */
  accountId: string | null;
  savedAt: number;
};

function read(id: string): PurchaseDraft | null {
  try {
    const draft = JSON.parse(window.localStorage.getItem(PREFIX + id) || "null") as PurchaseDraft | null;
    if (!draft || draft.id !== id || typeof draft.kind !== "string" || !draft.data || typeof draft.data !== "object") return null;
    const age = Date.now() - Number(draft.savedAt);
    return age >= 0 && age < DRAFT_LIFETIME_MS ? draft : null;
  } catch {
    return null;
  }
}

/** Removes the drafts that are too old or unreadable. */
export function clearOldDrafts() {
  try {
    for (const key of Object.keys(window.localStorage)) {
      if (key.startsWith(PREFIX) && !read(key.slice(PREFIX.length))) window.localStorage.removeItem(key);
    }
  } catch {
    // Storage unavailable: nothing was kept.
  }
}

/** Keeps the order and returns its id, or null when the browser refuses to store anything. */
export function saveDraft<T extends object>(input: Omit<PurchaseDraft<T>, "id" | "savedAt"> & { id?: string }): string | null {
  clearOldDrafts();
  const id = input.id ?? crypto.randomUUID();
  try {
    window.localStorage.setItem(PREFIX + id, JSON.stringify({ ...input, id, savedAt: Date.now() }));
    return id;
  } catch {
    return null;
  }
}

export function removeDraft(id: string) {
  try {
    window.localStorage.removeItem(PREFIX + id);
  } catch {
    // Nothing to remove.
  }
}

/**
 * The draft named in the address, once. It leaves the browser and the address before anything else
 * runs, so a reload, a second tab or the Back button never sends the order again. Drafts of another
 * page (kind) are left alone.
 */
export function takeDraft<T = Record<string, unknown>>(kind: string): PurchaseDraft<T> | null {
  if (typeof window === "undefined") return null;
  const url = new URL(window.location.href);
  const id = url.searchParams.get(DRAFT_PARAM);
  if (!id) return null;
  const draft = read(id);
  if (draft && draft.kind !== kind) return null;
  removeDraft(id);
  url.searchParams.delete(DRAFT_PARAM);
  window.history.replaceState(window.history.state, "", `${url.pathname}${url.search}${url.hash}`);
  return draft as PurchaseDraft<T> | null;
}

/** Whether a draft may be charged without another click: same account, back from a top-up, and the
 * amount the customer confirmed or a lower one (prorated prices drop with time), never a higher one. */
export function mayFinish(draft: Pick<PurchaseDraft, "resume" | "accountId" | "amountMicros">, now: { accountId: string | null; amountMicros: number }) {
  return draft.resume === "topup" && Boolean(draft.accountId) && draft.accountId === now.accountId
    && now.amountMicros > 0 && Math.round(now.amountMicros) <= Math.round(draft.amountMicros);
}

export const MIN_TOPUP_MICROS = 5_000_000;

/** What to top up for a purchase: the missing amount in whole cents, at least the $5 minimum. */
export function topUpFor(amountMicros: number, balanceMicros: number) {
  const missing = Math.max(0, amountMicros - balanceMicros);
  const topUp = Math.max(MIN_TOPUP_MICROS, Math.ceil(missing / 10_000) * 10_000);
  return { missing, topUp, left: balanceMicros + topUp - amountMicros };
}
