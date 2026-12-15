import { locale } from "../locale";
import { normalizeLocale } from "@kmerhosting/i18n";

// Checkout text for promo codes and free offers. English and French; every other locale uses English.
const OFFER_COPY = {
  en: {
    promoCode: "Promo code",
    apply: "Apply",
    remove: "Remove",
    promoApplied: "Code {{code}} applied: -${{amount}}",
    promoHelp: "The discount applies to this order. Renewals are at the normal price.",
    discount: "Discount ({{code}})",
    freeOfferTitle: "Free offer: {{campaign}}",
    freeOfferBody: "This server is offered free for {{months}} months. Nothing is charged to your credit. Auto-renew stays off: when the free period ends, you choose whether to keep it at the normal price.",
    freeOfferAvailable: "You have a free offer for {{plan}} ({{months}} months).",
    useFreeOffer: "Use my free offer",
    claimFree: "Deploy for free",
    free: "Free",
    noFreeOffer: "No free offer is available for this server on your account. It may already be used or expired.",
  },
  fr: {
    promoCode: "Code promo",
    apply: "Appliquer",
    remove: "Retirer",
    promoApplied: "Code {{code}} appliqué : -{{amount}} $",
    promoHelp: "La réduction s’applique à cette commande. Les renouvellements sont au prix normal.",
    discount: "Réduction ({{code}})",
    freeOfferTitle: "Offre gratuite : {{campaign}}",
    freeOfferBody: "Ce serveur vous est offert pendant {{months}} mois. Rien n’est débité de votre crédit. Le renouvellement automatique reste désactivé : à la fin de la période gratuite, vous choisissez de le garder au prix normal.",
    freeOfferAvailable: "Vous avez une offre gratuite pour {{plan}} ({{months}} mois).",
    useFreeOffer: "Utiliser mon offre gratuite",
    claimFree: "Déployer gratuitement",
    free: "Gratuit",
    noFreeOffer: "Aucune offre gratuite n’est disponible pour ce serveur sur votre compte. Elle a peut-être déjà été utilisée ou a expiré.",
  },
} as const;

export type OfferCopy = { [K in keyof typeof OFFER_COPY.en]: string };

export function currentOfferCopy(): OfferCopy {
  return locale() === "fr" ? OFFER_COPY.fr : OFFER_COPY.en;
}
