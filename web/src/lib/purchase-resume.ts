import { mayFinish, type PurchaseDraft } from "./purchase-draft";

// What a purchase page does when the customer comes back from signing in or from a top-up.

export const micros = (usd: number) => Math.round(usd * 1_000_000);

/** False for a draft of somebody else who used this browser: nothing of it is shown or paid. */
export const belongsTo = (draft: Pick<PurchaseDraft, "accountId">, accountId: string | null | undefined) =>
  !draft.accountId || !accountId || draft.accountId === accountId;

/**
 * finish:  send the order the customer confirmed before the top-up.
 * changed: the price is higher than the one the customer saw, or gone. Say so, charge nothing.
 * topup:   signed in, but the balance is too low: open the balance pop-up.
 * wait:    the form is filled in; the customer presses Pay.
 */
export function nextStep(
  draft: Pick<PurchaseDraft, "resume" | "accountId" | "amountMicros">,
  now: { accountId: string | null | undefined; amountMicros: number; consent: boolean; balanceMicros?: number | null },
): "finish" | "changed" | "topup" | "wait" {
  if (!now.accountId) return "wait";
  if (draft.resume === "topup") {
    if (draft.accountId !== now.accountId) return "wait";
    if (!mayFinish(draft, { accountId: now.accountId, amountMicros: now.amountMicros })) return "changed";
    return now.consent ? "finish" : "wait";
  }
  // Signing in can only lower the price by itself (a promo code or a free offer of the account).
  if (now.amountMicros > draft.amountMicros) return "changed";
  return now.consent && typeof now.balanceMicros === "number" && now.balanceMicros < now.amountMicros ? "topup" : "wait";
}

export type Billing = { fullName: string; addressLine1: string; city: string; postalCode: string; country: string };

/** The minimum lengths of the server (billing_profile.rs). */
export const billingComplete = (billing: Billing) =>
  billing.fullName.trim().length >= 2 &&
  billing.addressLine1.trim().length >= 3 &&
  billing.city.trim().length >= 2 &&
  billing.postalCode.trim().length >= 1 &&
  billing.country.trim().length >= 2;
