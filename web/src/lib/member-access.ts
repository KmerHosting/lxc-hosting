import { createSignal } from "solid-js";
import { dash } from "@/lib/app-urls";
import { say } from "@/portal-text";

// Somebody who works on another person's account: /api/auth/me then names them beside the account.
// The server decides on every request (server/src/member_rules.rs); this only hides what it refuses.

export type Member = { email: string; fullName: string | null; permissions: string[] };

const [member, setMember] = createSignal<Member | null>(null);
export { member };

/** Reads the member out of an answer of /api/auth/me. */
export function noteMember(payload: unknown) {
  const found = (payload as { member?: Member | null } | null)?.member;
  setMember(found && Array.isArray(found.permissions) ? found : null);
}

/** True for the account's owner, and for a member whose role holds the permission. */
export const may = (permission: string) => {
  const current = member();
  return !current || current.permissions.includes(permission);
};

/** The refusal of a member in their language; undefined for any other answer. */
export function memberRefusal(code: unknown): string | undefined {
  if (code === "member_permission_required") return say("You do not have permission to do this on this account. Ask its owner.");
  if (code === "member_route_not_allowed") return say("Only the owner of this account can do this.");
  if (code === "member_access_ended") return say("You no longer have access to this account.");
  return undefined;
}

/** The answer with a member's refusal in their language. Back to the dash once their access ended. */
export async function translateRefusal(response: Response): Promise<Response> {
  if (response.status !== 403) return response;
  const body = (await response
    .clone()
    .json()
    .catch(() => null)) as { code?: unknown } | null;
  const error = memberRefusal(body?.code);
  if (!error) return response;
  if (body?.code === "member_access_ended" && typeof window !== "undefined") window.location.href = dash("/");
  return Response.json({ ...body, error }, { status: 403 });
}
