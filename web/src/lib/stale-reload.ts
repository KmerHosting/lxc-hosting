// After an update, a tab opened before it asks for files of the version it was loaded with. When a
// part of the application cannot be loaded, reload the page once to get the current version.
// The key is shared with the script the server answers for such files, so the two never loop.
const KEY = "kh-stale-reload";

export function installStaleReload() {
  window.addEventListener("vite:preloadError", () => {
    if (navigator.onLine === false) return;
    try {
      if (Date.now() - (Number(sessionStorage.getItem(KEY)) || 0) < 20_000) return;
      sessionStorage.setItem(KEY, String(Date.now()));
    } catch {
      return;
    }
    window.location.reload();
  });
}
