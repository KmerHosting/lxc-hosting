import { noteMember } from "@/lib/member-access";
import { noteSession } from "@/lib/usage";

type Fetch = (url: string) => Promise<Pick<Response, "ok" | "json">>;

/**
 * The visitor of GET /api/auth/me: the user, null when signed out, or undefined when the server
 * gave no answer (tried twice). An error is not "signed out": the menus must not say so.
 */
export async function readSessionUser<T>(request: Fetch = (url) => fetch(url), retryMs = 1500): Promise<T | null | undefined> {
  for (let attempt = 0; attempt < 2; attempt += 1) {
    if (attempt) await new Promise((resolve) => setTimeout(resolve, retryMs));
    try {
      const response = await request("/api/auth/me");
      if (response.ok) {
        const payload = (await response.json()) as { user?: T | null; impersonation?: unknown };
        noteMember(payload);
        noteSession(Boolean(payload.impersonation));
        return payload.user || null;
      }
    } catch {
      // Network error or unreadable answer: one more try.
    }
  }
  return undefined;
}
