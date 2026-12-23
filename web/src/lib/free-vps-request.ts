// What the customer sees for a Free VPS request, from the request and its server.
export type FreeVpsRequestState = "pending" | "rejected" | "creating" | "ready" | "suspended";

const READY = new Set(["running", "stopped", "frozen"]);

export function freeVpsRequestState(request: { status: string; instanceStatus?: string | null }): FreeVpsRequestState {
  if (request.status === "pending") return "pending";
  if (request.status === "rejected") return "rejected";
  if (request.instanceStatus === "suspended") return "suspended";
  return READY.has(request.instanceStatus ?? "") ? "ready" : "creating";
}
