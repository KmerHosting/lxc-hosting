import { afterEach, describe, expect, test } from "bun:test";
import { may, member, noteMember, translateRefusal } from "../src/lib/member-access";
import { readSessionUser } from "../src/lib/session-user";

const technical = { email: "ada@example.com", fullName: "Ada", permissions: ["services.view", "services.manage", "services.access"] };
const refused = (code: string, status = 403) => Response.json({ error: "raw", code, permission: "x" }, { status });

afterEach(() => noteMember(null));

describe("a member of somebody else's account", () => {
  test("the owner may do everything", () => {
    noteMember({ user: { id: "1" }, impersonation: null });
    expect(member()).toBeNull();
    expect(may("billing.spend")).toBe(true);
  });
  test("a member may do what their role holds", async () => {
    await readSessionUser(async () => ({ ok: true, json: async () => ({ user: { id: "1" }, member: technical }) }), 0);
    expect(member()?.email).toBe("ada@example.com");
    expect(may("services.access")).toBe(true);
    expect(may("billing.view")).toBe(false);
  });
  test("signing out forgets the member", () => {
    noteMember({ user: { id: "1" }, member: technical });
    noteMember({ user: null });
    expect(member()).toBeNull();
  });
  test("a refusal says what to do, any other answer is left alone", async () => {
    const answer = await translateRefusal(refused("member_permission_required"));
    expect(answer.status).toBe(403);
    expect(await answer.json()).toEqual({
      error: "You do not have permission to do this on this account. Ask its owner.",
      code: "member_permission_required",
      permission: "x",
    });
    for (const other of [refused("test_mode"), refused("member_audit_failed", 503), new Response("<html>", { status: 403 }), Response.json({ ok: true })]) {
      expect(await translateRefusal(other)).toBe(other);
    }
  });
});
