import { createEffect, createSignal } from "solid-js";

// Dashboard colour theme, shared by every tab (localStorage + a window event), light by default.
export type DashTheme = "white" | "g100";

const STORAGE_KEY = "kmerhosting-lxc-theme";
const THEME_EVENT = "kmerhosting-lxc-theme-change";

function read(): DashTheme {
  try {
    const saved = window.localStorage.getItem(STORAGE_KEY);
    if (saved === "white" || saved === "g100") return saved;
  } catch {
    // Storage blocked: light theme.
  }
  return "white";
}

const [theme, setTheme] = createSignal<DashTheme>(typeof window === "undefined" ? "white" : read());

if (typeof window !== "undefined") {
  const sync = () => {
    try {
      const saved = window.localStorage.getItem(STORAGE_KEY);
      if (saved === "white" || saved === "g100") setTheme(saved);
    } catch {
      // Storage blocked: keep the current theme.
    }
  };
  window.addEventListener("storage", sync);
  window.addEventListener(THEME_EVENT, sync);
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", sync);
}

/** The current theme, read only: for pop-ups, which are drawn on <body> outside the themed page. */
export const currentDashTheme = theme;

/** The theme as signals; also keeps <html style="color-scheme"> in step while a reader is mounted. */
export function dashTheme() {
  createEffect(() => {
    document.documentElement.style.colorScheme = theme() === "g100" ? "dark" : "light";
  });
  const toggle = () => {
    const next: DashTheme = theme() === "g100" ? "white" : "g100";
    try {
      window.localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // Storage blocked: the change lasts for this page only.
    }
    setTheme(next);
    // Other readers in this tab re-read storage; if it is blocked they keep this page's value.
    window.dispatchEvent(new Event(THEME_EVENT));
  };
  return { theme, isDark: () => theme() === "g100", toggle };
}
