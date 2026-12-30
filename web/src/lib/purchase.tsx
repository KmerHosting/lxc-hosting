import { Match, Switch, createSignal } from "solid-js";
import { BalanceDialog, SignInDialog, balanceShortage, openTopUp } from "@/components/BalanceDialog";
import { portalFetch } from "@/lib/portal-fetch";
import { DRAFT_PARAM, removeDraft, saveDraft } from "@/lib/purchase-draft";
import { micros } from "@/lib/purchase-resume";
import { readSessionUser } from "@/lib/session-user";

/** An order as its page keeps it: `data` holds every choice, `path` is the page to come back to. */
export type Order = { kind: string; data: object; amountMicros: number; idempotencyKey: string; path: string };
type Shortage = { amountMicros: number; balanceMicros: number };
type Popup = { signIn: string; draftId: string | null } | { order: Order; shortage: Shortage };

/** This page with its choices, to come back to after signing in. */
export const here = () => `${window.location.pathname}${window.location.search}`;

/** The balance in millionths of a dollar, or null when it cannot be read. */
export async function readBalance(): Promise<number | null> {
  const response = await portalFetch("/api/billing").catch(() => null);
  const payload = response?.ok ? await response.json().catch(() => null) : null;
  return typeof payload?.balance === "number" ? micros(payload.balance) : null;
}

/** The sign-in and balance pop-ups of a page that sells something, and the draft they keep. */
export function createPurchase() {
  // Account id, null when signed out, undefined until the answer is in (or without an answer).
  const [account, setAccount] = createSignal<string | null | undefined>(undefined);
  const [popup, setPopup] = createSignal<Popup | null>(null);
  const ready = readSessionUser<{ id: string }>().then((user) => {
    const id = user === undefined ? undefined : (user?.id ?? null);
    setAccount(id);
    return id;
  });

  /** Keeps the order; the page itself without its draft when the browser refuses to store it. */
  const keep = (order: Order, resume: "signin" | "topup", amountMicros = order.amountMicros) => {
    const { path, ...rest } = order;
    const id = saveDraft({ ...rest, amountMicros, resume, accountId: resume === "topup" ? (account() ?? null) : null });
    return { id, path: id ? `${path.split("?")[0]}?${DRAFT_PARAM}=${id}` : path };
  };

  const askSignIn = (order: Order) => {
    setAccount(null);
    const kept = keep(order, "signin");
    setPopup({ signIn: kept.path, draftId: kept.id });
  };
  const askTopUp = (order: Order, shortage: Shortage) => setPopup({ order, shortage });

  /** Opens the balance pop-up for a refused payment. False when the refusal has another reason. */
  const refused = async (payload: { needsTopup?: unknown } | null, order: Order) => {
    if (!payload?.needsTopup) return false;
    let shortage = balanceShortage(payload);
    if (!shortage) {
      const balanceMicros = await readBalance();
      // Unknown, or enough by now: the message of the server is shown instead.
      if (balanceMicros === null || balanceMicros >= order.amountMicros) return false;
      shortage = { amountMicros: order.amountMicros, balanceMicros };
    }
    askTopUp(order, shortage);
    return true;
  };

  const signIn = () => {
    const current = popup();
    return current && "signIn" in current ? current : undefined;
  };
  const topUp = () => {
    const current = popup();
    return current && "order" in current ? current : undefined;
  };
  const Popups = () => (
    <Switch>
      <Match when={signIn()}>
        {(current) => (
          <SignInDialog
            path={current().signIn}
            onClose={() => {
              const id = current().draftId;
              if (id) removeDraft(id);
              setPopup(null);
            }}
          />
        )}
      </Match>
      <Match when={topUp()}>
        {(current) => (
          <BalanceDialog
            amountMicros={current().shortage.amountMicros}
            balanceMicros={current().shortage.balanceMicros}
            onClose={() => setPopup(null)}
            onTopUp={() => {
              const { order, shortage } = current();
              // The amount shown here is the one the customer agrees to pay after the top-up.
              openTopUp(shortage.amountMicros, shortage.balanceMicros, keep(order, "topup", shortage.amountMicros).path);
            }}
          />
        )}
      </Match>
    </Switch>
  );

  return { account, ready, keep, askSignIn, askTopUp, refused, open: () => popup() !== null, Popups };
}
