/** A server of GET /api/instances. `pending`: paid, but its server does not exist yet, so it has no page. */
export type ListedServer = Record<string, any> & { id: string; pending?: boolean };

/** Every server the customer has, the ones still being created first. */
export function serverList(payload: { instances?: ListedServer[]; pending?: ListedServer[] } | null | undefined): ListedServer[] {
  return [...(payload?.pending ?? []).map((server) => ({ ...server, pending: true })), ...(payload?.instances ?? [])];
}

export const isDeploying = (servers: ListedServer[]) => servers.some((server) => String(server.status).toLowerCase() === "deploying");

export const DEPLOYING_REFRESH_MS = 10_000;
