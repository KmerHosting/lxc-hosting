import { createEffect, createSignal } from "solid-js";

// Dashboard colour theme, shared by every tab (localStorage + a window event), dark by default.
export type DashTheme = "white" | "g100";

const STORAGE_KEY = "kmerhosting-lxc-theme";
const THEME_EVENT = "kmerhosting-lxc-theme-change";

function read(): DashTheme {
  try {
    const saved = window.localStorage.getItem(STORAGE_KEY);
    if (saved === "white" || saved === "g100") return saved;
  } catch {
    // Storage blocked: dark theme.
  }
  return "g100";
}

const [theme, setTheme] = createSignal<DashTheme>(typeof window === "undefined" ? "g100" : read());

if (typeof window !== "undefined") {
  const sync = () => setTheme(read());
  window.addEventListener("storage", sync);
  window.addEventListener(THEME_EVENT, sync);
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", sync);
}

/** The theme as signals; also keeps <html style="color-scheme"> in step while a reader is mounted. */
export function dashTheme() {
  createEffect(() => {
    document.documentElement.style.colorScheme = theme() === "g100" ? "dark" : "light";
  });
  const toggle = () => {
    try {
      window.localStorage.setItem(STORAGE_KEY, theme() === "g100" ? "white" : "g100");
    } catch {
      // Storage blocked: the change lasts for this page only.
    }
    window.dispatchEvent(new Event(THEME_EVENT));
    setTheme(read() === theme() ? (theme() === "g100" ? "white" : "g100") : read());
  };
  return { theme, isDark: () => theme() === "g100", toggle };
}
