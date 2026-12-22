import { onCleanup, onMount } from "solid-js";

// "Try again" on an error screen first retries in place. When that fails too (the error screen is
// back within 15 seconds, or still there after 5), the whole tab is reloaded.
let retriedAt = 0;

/** Call it in the component of an error screen; it returns the action of its "Try again" button. */
export function createRetry(retry: () => (() => void) | undefined) {
  let timer: number | undefined;
  onMount(() => {
    const again = Date.now() - retriedAt < 15_000;
    retriedAt = 0;
    if (again) window.location.reload();
  });
  onCleanup(() => window.clearTimeout(timer));
  return () => {
    const action = retry();
    if (!action || timer !== undefined) {
      window.location.reload();
      return;
    }
    retriedAt = Date.now();
    timer = window.setTimeout(() => window.location.reload(), 5_000);
    action();
  };
}
