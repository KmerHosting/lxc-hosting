import { locale } from "../locale";
import { lxcOverlay } from "../lxc-overlay";

// Checkout text for promo codes and free offers. Other locales load from ../lxc-overlay (section "offer").
export const OFFER_EN = {
  promoCode: "Promo code",
  apply: "Apply",
  remove: "Remove",
  promoApplied: "Code {{code}} applied: -${{amount}}",
  promoHelp: "The discount applies to this order. Renewals are at the normal price.",
  discount: "Discount ({{code}})",
  freeOfferTitle: "Free offer: {{campaign}}",
  freeOfferBody: "This server is offered free for {{months}} months. Nothing is taken from your balance. Auto-renew stays off: when the free period ends, you choose whether to keep it at the normal price.",
  freeOfferAvailable: "You have a free offer for {{plan}} ({{months}} months).",
  useFreeOffer: "Use my free offer",
  claimFree: "Deploy for free",
  free: "Free",
  noFreeOffer: "No free offer is available for this server on your account. It may already be used or expired.",
};

export type OfferCopy = typeof OFFER_EN;

export function currentOfferCopy(): OfferCopy {
  return { ...OFFER_EN, ...lxcOverlay(locale(), "offer") };
}
