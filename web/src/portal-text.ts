import { locale } from "./locale";
import { lxcOverlay } from "./lxc-overlay";

/** Text written in English in a page, shown in the visitor's language (section "text" of ./lxc-overlay). */
export function say(english: string, values: Record<string, string | number> = {}) {
  const text = lxcOverlay(locale(), "text")[english] ?? english;
  return text.replace(/\{\{(\w+)\}\}/g, (match, key) => (key in values ? String(values[key]) : match));
}

/** A text sent by the server, in the visitor's language when it is known; empty when there is none. */
export const sayServer = (text: unknown) => (typeof text === "string" && text ? say(text) : "");
