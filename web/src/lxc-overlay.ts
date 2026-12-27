import { createSignal } from "solid-js";

// Translations for the LXC portal, one JSON file per locale in ./lxc-overlay.
// A file only holds the keys that differ from English; each section matches one copy module.
export type LxcOverlaySection = "instance" | "ui" | "home" | "misc" | "apps" | "hosts" | "order" | "offer" | "freeVps" | "text" | "lxc" | "dashc";
type Overlay = Partial<Record<LxcOverlaySection, Record<string, string>>>;

// Vite rewrites import.meta.glob at build time; the Bun test runner has no such function.
let loaders: Record<string, () => Promise<Overlay>> = {};
try {
  loaders = import.meta.glob<Overlay>("./lxc-overlay/*.json", { import: "default" });
} catch {
  // Tests run on English, which needs no overlay.
}
const cache = new Map<string, Overlay>();
const pending = new Set<string>();
// Bumped when a locale file finishes loading, so readers recompute.
const [loadedVersion, setLoadedVersion] = createSignal(0);
const EMPTY: Record<string, string> = {};

export async function loadLxcOverlay(locale: string): Promise<Overlay> {
  const cached = cache.get(locale);
  if (cached) return cached;
  const load = loaders[`./lxc-overlay/${locale}.json`];
  const data = load ? await load() : {};
  cache.set(locale, data);
  setLoadedVersion((v) => v + 1);
  return data;
}

/** Strings for one section of a locale. Empty until the locale file has loaded; reading it
 * inside a reactive scope recomputes once the file arrives. */
export function lxcOverlay(locale: string, section: LxcOverlaySection): Record<string, string> {
  if (locale === "en") return EMPTY;
  loadedVersion();
  const data = cache.get(locale);
  if (!data) {
    if (!pending.has(locale)) {
      pending.add(locale);
      void loadLxcOverlay(locale).finally(() => pending.delete(locale));
    }
    return EMPTY;
  }
  return data[section] ?? EMPTY;
}
