import { describe, expect, it } from "bun:test";
import { readSessionUser } from "../src/lib/session-user";

const answers = (...list: Array<{ ok: boolean; body?: unknown } | "down">) => {
  let calls = 0;
  const request = async () => {
    const next = list[calls++];
    if (next === "down") throw new Error("network");
    return { ok: next.ok, json: async () => next.body };
  };
  return { request, calls: () => calls };
};

describe("session user", () => {
  it("tells signed in from signed out in one call", async () => {
    const signedIn = answers({ ok: true, body: { user: { id: "1" } } });
    expect(await readSessionUser<{ id: string }>(signedIn.request, 0)).toEqual({ id: "1" });
    expect(signedIn.calls()).toBe(1);
    expect(await readSessionUser(answers({ ok: true, body: { user: null } }).request, 0)).toBeNull();
  });
  it("tries again after an error", async () => {
    expect(await readSessionUser<{ id: string }>(answers({ ok: false }, { ok: true, body: { user: { id: "1" } } }).request, 0)).toEqual({ id: "1" });
  });
  it("does not say signed out when the server does not answer", async () => {
    expect(await readSessionUser(answers("down", { ok: false }).request, 0)).toBeUndefined();
  });
});
