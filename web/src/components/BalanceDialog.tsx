import { Show } from "solid-js";
import { Modal } from "@/components/ui/carbon";
import { say } from "@/portal-text";
import { dash } from "@/lib/app-urls";
import { MIN_TOPUP_MICROS, topUpFor } from "@/lib/purchase-draft";

const usd = (micros: number) => `$${(micros / 1_000_000).toFixed(2)}`;

/** The three amounts of a payment refused for a low balance, or null for another answer. */
export function balanceShortage(payload: unknown): { amountMicros: number; balanceMicros: number } | null {
  const value = payload as { needsTopup?: unknown; requiredUsd?: unknown; balanceUsd?: unknown } | null;
  if (!value?.needsTopup || typeof value.requiredUsd !== "number" || typeof value.balanceUsd !== "number") return null;
  return { amountMicros: Math.round(value.requiredUsd * 1_000_000), balanceMicros: Math.round(value.balanceUsd * 1_000_000) };
}

/** Opens the top-up page for the missing amount; it brings the customer back to `path` once paid. */
export function openTopUp(amountMicros: number, balanceMicros: number, path: string) {
  const url = new URL(dash("/"));
  url.searchParams.set("view", "credit");
  url.searchParams.set("checkout_amount", (topUpFor(amountMicros, balanceMicros).topUp / 1_000_000).toFixed(2));
  url.searchParams.set("continue_url", new URL(path, window.location.origin).toString());
  window.location.assign(url.toString());
}

/** Shown when the balance is too low: what is there, what the purchase costs, what is missing. */
export function BalanceDialog(props: { amountMicros: number; balanceMicros: number; onTopUp: () => void; onClose: () => void }) {
  const sums = () => topUpFor(props.amountMicros, props.balanceMicros);
  return (
    <Modal data-kh-track="balance_dialog.not_enough_balance"
      heading={say("Not enough balance")}
      size="xs"
      primaryText={say("Top up {{amount}}", { amount: usd(sums().topUp) })}
      secondaryText={say("Cancel")}
      onPrimary={props.onTopUp}
      onClose={props.onClose}
    >
      <p>{say("Your KmerHosting balance is too low for this purchase. Top up first, then your order finishes by itself.")}</p>
      <dl class="kd-dl kd-dl--compact kd-balance">
        <div><dt>{say("Your balance")}</dt><dd>{usd(props.balanceMicros)}</dd></div>
        <div><dt>{say("Amount to pay")}</dt><dd>{usd(props.amountMicros)}</dd></div>
        <div class="kd-balance__missing"><dt>{say("Missing amount")}</dt><dd>{usd(sums().missing)}</dd></div>
      </dl>
      <Show when={sums().topUp === MIN_TOPUP_MICROS && sums().left > 0}>
        <p class="kd-muted">{say("The minimum top-up is {{minimum}}. The {{left}} left over stays on your balance.", { minimum: usd(MIN_TOPUP_MICROS), left: usd(sums().left) })}</p>
      </Show>
    </Modal>
  );
}

/** Sign-in or sign-up on the Dashboard, then back to `path` here with a portal session. */
export const signInUrl = (path: string, page: "login" | "register" = "login") => dash(`/${page}/?service=lxc&return_to=${encodeURIComponent(path)}`);

/** Shown at the pay button when nobody is signed in. Nothing is charged by signing in. */
export function SignInDialog(props: { path: string; onClose: () => void }) {
  return (
    <Modal data-kh-track="sign_in_dialog.sign_pay"
      heading={say("Sign in to pay")}
      size="xs"
      primaryText={say("Sign in")}
      secondaryText={say("Create an account")}
      onPrimary={() => window.location.assign(signInUrl(props.path))}
      onSecondary={() => window.location.assign(signInUrl(props.path, "register"))}
      onClose={props.onClose}
    >
      <p>{say("Your order is saved. You come back to this step right after.")}</p>
    </Modal>
  );
}
