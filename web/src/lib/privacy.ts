import { createSignal } from "solid-js";
import { consent, onConsentChange, type Consent } from "@/lib/consent";

// State of the privacy card and of its settings. The choice itself is in lib/consent.ts.
const [choice, setChoice] = createSignal<Consent>(consent());
onConsentChange(() => setChoice(consent()));
export { choice };

const [preferencesOpen, setPreferencesOpen] = createSignal(false);
export { preferencesOpen };
export const openPreferences = () => setPreferencesOpen(true);
export const closePreferences = () => setPreferencesOpen(false);

// The close button of the card turns nothing on: the card stays away in this tab only.
const CLOSED = "kh_privacy_card_closed";
const wasClosed = () => { try { return window.sessionStorage.getItem(CLOSED) === "1"; } catch { return false; } };
const [cardClosed, setCardClosed] = createSignal(wasClosed());
export { cardClosed };
export function closeCard() {
  setCardClosed(true);
  try { window.sessionStorage.setItem(CLOSED, "1"); } catch { /* it comes back at the next page */ }
}
