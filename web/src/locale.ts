import { createSignal } from "solid-js";
import { normalizeLocale } from "@kmerhosting/i18n";

// The page language. The source read <html lang> in every component and listened to the
// "kmerhosting:language-change" window event; here one signal does it for the whole app, so the
// copy modules' current*() readers are reactive wherever they are called.
const initial = () => (typeof document === "undefined" ? "en" : normalizeLocale(document.documentElement.lang) || "en");
const [locale, setLocale] = createSignal<string>(initial());

if (typeof window !== "undefined") {
  window.addEventListener("kmerhosting:language-change", (event: Event) =>
    setLocale(normalizeLocale(event instanceof CustomEvent ? String(event.detail) : document.documentElement.lang) || "en"),
  );
}

export { locale };
