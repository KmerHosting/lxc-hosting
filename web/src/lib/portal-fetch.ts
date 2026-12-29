import { translateRefusal } from "@/lib/member-access";
import { retryOnce, type Failure, type Repeat } from "@/lib/retry-once";

// fetch() for the portal's own API, sent once more when nobody answered and a repeat is harmless.
// Without an answer it throws like fetch(), so the pages keep their own error message.

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;

/** What the server finds already done the second time. Everything else is never sent twice. */
function harmless(path: string, method: string, body: Record<string, unknown>) {
  const call = `${method} ${path}`;
  switch (call) {
    // The server recognises the key and answers with the first order: nothing is charged twice.
    case "POST /api/orders":
    case "POST /api/databases":
      return typeof body.idempotencyKey === "string" && body.idempotencyKey.length >= 16;
    case "PUT /api/profile/billing":
    case "POST /api/free-vps/waitlist":
    case "DELETE /api/free-vps/waitlist":
    case "PATCH /api/instances/:id/subscription":
    case "PATCH /api/instances/:id/root-password":
      return true;
    case "PATCH /api/instances/:id/domains":
      return "targetPort" in body;
    // A restart would restart the server twice.
    case "POST /api/instances/:id/actions":
      return body.action === "start" || body.action === "stop";
    default:
      return false;
  }
}

const pathOf = (url: string) => url.split(/[?#]/)[0].replace(UUID, ":id");

export function repeatOf(url: string, init: RequestInit = {}): Repeat {
  const method = (init.method || "GET").toUpperCase();
  if (method === "GET") return "read";
  let body: unknown = null;
  try {
    body = typeof init.body === "string" ? JSON.parse(init.body) : null;
  } catch {
    // Not JSON: a file, never sent twice.
  }
  return harmless(pathOf(url), method, body && typeof body === "object" ? (body as Record<string, unknown>) : {}) ? "write" : "never";
}

const reachable = async () => (await fetch("/healthz/db", { cache: "no-store" })).ok;

const report = (failure: Failure) => fetch("/api/ops-report", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(failure) });

export async function portalFetch(url: string, init: RequestInit = {}): Promise<Response> {
  const response = await retryOnce(() => fetch(url, init), {
    action: `${(init.method || "GET").toUpperCase()} ${pathOf(url)}`,
    repeat: repeatOf(url, init),
    reachable,
    report,
  });
  if (!response) throw new TypeError("No answer from the server");
  return translateRefusal(response);
}
