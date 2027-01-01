import { currentOrderCopy } from "@/lxc-order-i18n";
import { portalFetch } from "@/lib/portal-fetch";
import { say } from "@/portal-text";

// Price of an order with a promo code, for the order pages (POST /api/promo). The order checks the
// code again.

export type PromoQuote = { code: string; fullAmount: number; discountAmount: number; total: number };
export type PromoOrder = { plan: string; months: number; managed: boolean; code: string };
/** `later`: the code can only be checked once the visitor is signed in. */
export type PromoAnswer = { quote?: PromoQuote; later?: boolean; error?: string };

/** Why a code gives no discount, in the visitor's language. */
export function promoRefusal(reason: unknown, code: string, fallback: string) {
  if (reason === "promo_code_yearly_only" || reason === "promo_code_period_too_short") {
    return say("Code {{code}} does not apply to this period. Choose a longer one to get the discount.", { code });
  }
  if (reason === "promo_code_wrong_product") return say("Code {{code}} is not for this product.", { code });
  if (reason === "promo_code_invalid") return say("Code {{code}} does not exist, or it is not for this product.", { code });
  if (reason === "promo_code_expired") return say("Code {{code}} has ended.", { code });
  if (reason === "promo_code_not_started") return say("Code {{code}} is not active yet.", { code });
  return fallback;
}

export async function quotePromo(order: PromoOrder): Promise<PromoAnswer> {
  const response = await portalFetch("/api/promo", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ plan: order.plan, billingMonths: order.months, managed: order.managed, promoCode: order.code }),
  }).catch(() => null);
  if (response?.status === 401) return { later: true };
  const payload = response ? await response.json().catch(() => ({})) : {};
  if (!response?.ok) return { error: promoRefusal(payload.code, order.code.toUpperCase(), payload.error || currentOrderCopy().codeError) };
  return { quote: payload as PromoQuote };
}
