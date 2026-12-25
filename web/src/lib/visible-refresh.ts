/** The server stores one usage sample every five minutes; a little later it can be read. */
const SAMPLE_EVERY_MS = 5 * 60_000;
const SAMPLE_READY_MS = 15_000;
const MIN_DELAY_MS = 60_000;

/** How long to wait before the next usage sample can be there; one minute when it is late or unknown. */
export function nextSampleDelay(lastSampledAt: string | null | undefined, now = Date.now()) {
  const last = lastSampledAt ? Date.parse(lastSampledAt) : Number.NaN;
  if (!Number.isFinite(last)) return MIN_DELAY_MS;
  return Math.min(SAMPLE_EVERY_MS + SAMPLE_READY_MS, Math.max(MIN_DELAY_MS, last + SAMPLE_EVERY_MS + SAMPLE_READY_MS - now));
}

type Page = Pick<Document, "visibilityState" | "addEventListener" | "removeEventListener">;

/**
 * Runs `task` again and again, `delay()` after the end of the previous run, only while the tab is
 * visible. A run missed in a hidden tab happens as soon as the tab is shown. Returns the stop function.
 */
export function repeatWhileVisible(task: () => Promise<unknown>, delay: () => number, page: Page = document) {
  let stopped = false;
  let running = false;
  let due = Date.now() + delay();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const plan = () => {
    clearTimeout(timer);
    if (stopped || running || page.visibilityState !== "visible") return;
    timer = setTimeout(() => void run(), Math.max(0, due - Date.now()));
  };
  const run = async () => {
    running = true;
    try {
      await task();
    } catch {
      // The task shows its own errors; the next run still happens.
    } finally {
      running = false;
      due = Date.now() + delay();
      plan();
    }
  };
  page.addEventListener("visibilitychange", plan);
  plan();
  return () => {
    stopped = true;
    clearTimeout(timer);
    page.removeEventListener("visibilitychange", plan);
  };
}
