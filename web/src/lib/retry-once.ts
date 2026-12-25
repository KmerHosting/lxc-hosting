import { createSignal } from "solid-js";

// One automatic retry when the server or the connection was down. The same file is used by the
// Dashboard and the LXC portal; what may be repeated is listed in each of them.
//
// Retried only when nobody answered (no response, or a 502, 503 or 504 from the network in front
// of the server). An answer of the server itself (wrong password, no credit) is never retried.
// Nothing is kept after the page closes: an old action can never run by surprise.

/** read: loads data. write: may run twice without harm. never: shown as failed at once. */
export type Repeat = "read" | "write" | "never";
export type Failure = { action: string; code: string; attempts: number };

type Options = {
  action: string;
  repeat: Repeat;
  /** True when the server answers again. */
  reachable: () => Promise<boolean>;
  report: (failure: Failure) => Promise<unknown>;
  wait?: (ms: number) => Promise<void>;
};

const READ_DELAY = 2_000;
const PROBE_DELAY = 5_000;
const WAIT_FOR_WRITE = 120_000;
const WAIT_FOR_REPORT = 600_000;
const MAX_REPORTS = 10;

const sleep = (ms: number) => new Promise<void>((resolve) => window.setTimeout(resolve, ms));

const [waiting, setWaiting] = createSignal(0);
/** An action waits for the server to come back (shown in the connection pill). */
export const retryPending = () => waiting() > 0;

const reported = new Set<string>();
/** Tests only. */
export const forgetReports = () => reported.clear();

/** Nobody answered: a 502, 503 or 504 written by our own server is an answer. */
export async function unanswered(response: Response | null): Promise<boolean> {
  if (!response) return true;
  if (![502, 503, 504].includes(response.status)) return false;
  const body = await response.clone().json().catch(() => null) as { error?: unknown; code?: unknown } | null;
  return !(body && typeof body === "object" && (body.error || body.code));
}

async function untilReachable(options: Options, limit: number) {
  const wait = options.wait ?? sleep;
  for (let spent = 0; spent < limit; spent += PROBE_DELAY) {
    await wait(PROBE_DELAY);
    if (await options.reachable().catch(() => false)) return true;
  }
  return false;
}

/** Tells the administrators once per page and action, when the server answers again. */
function reportLater(options: Options, code: string, attempts: number) {
  if (reported.has(options.action) || reported.size >= MAX_REPORTS) return;
  reported.add(options.action);
  void untilReachable(options, WAIT_FOR_REPORT)
    .then((back) => (back ? options.report({ action: options.action, code, attempts }) : undefined))
    .catch(() => undefined);
}

/** Runs `send`, and once more when nobody answered. Resolves to null when there is still no answer. */
export async function retryOnce(send: () => Promise<Response>, options: Options): Promise<Response | null> {
  const attempt = () => send().catch((error: unknown) => {
    // fetch() throws a TypeError when it gets no answer. Anything else (cancelled by the page,
    // session expired) is not a lost connection.
    if (!(error instanceof TypeError)) throw error;
    return null;
  });
  let response = await attempt();
  if (!(await unanswered(response))) return response;
  let attempts = 1;
  if (options.repeat === "read") {
    await (options.wait ?? sleep)(READ_DELAY);
    response = await attempt();
    attempts = 2;
  } else if (options.repeat === "write") {
    setWaiting((count) => count + 1);
    try {
      if (await untilReachable(options, WAIT_FOR_WRITE)) {
        response = await attempt();
        attempts = 2;
      }
    } finally {
      setWaiting((count) => count - 1);
    }
  }
  if (await unanswered(response)) reportLater(options, response ? `http_${response.status}` : "network_error", attempts);
  return response;
}
