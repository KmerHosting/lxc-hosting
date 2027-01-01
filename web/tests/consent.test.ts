import { afterEach, beforeEach, expect, test } from "bun:test";
import { allowed, consent, onWithdraw, readConsent, saveConsent } from "../src/lib/consent";
import { checkoutCode, menuKey, routeOfPath } from "../src/lib/usage";

const real = globalThis.fetch;
let answer: () => Response | Promise<Response>;
const choice = (categories: string[], days = 1) => () => Response.json({ decided: true, categories, expires: new Date(Date.now() + days * 86_400_000).toISOString() });
beforeEach(() => { globalThis.fetch = (async () => answer()) as unknown as typeof fetch; });
afterEach(() => { globalThis.fetch = real; });
const nothing = () => ["a", "i", "c", "m"].every((category) => !allowed(category as "a"));

test("everything optional is off without a valid choice", async () => {
  expect(nothing()).toBe(true);
  for (const next of [() => Response.json({ decided: false, categories: [] }), choice([]), choice(["a", "c"], -1), () => new Response("", { status: 500 }), () => Promise.reject(new TypeError("offline"))]) {
    answer = next;
    await readConsent();
    expect(nothing()).toBe(true);
  }
}, 20_000);

test("each category is separate, and a withdrawal stops its use at once", async () => {
  answer = choice(["c"]);
  expect(await saveConsent(["c"])).toBe(true);
  expect([allowed("c"), allowed("a")]).toEqual([true, false]);
  let stopped = 0;
  onWithdraw("c", () => { stopped += 1; });
  answer = () => Promise.reject(new TypeError("offline"));
  const saving = saveConsent([]);
  expect([stopped, allowed("c")]).toEqual([1, false]);
  expect(await saving).toBe(false);
  expect(consent().categories).toEqual([]);
});

test("screens with secrets are never counted, and no identifier becomes a key", () => {
  expect(routeOfPath("/dashboard/instances/4db174/")).toBe("dashboard.server");
  for (const path of ["/dashboard/instances/4db174/terminal", "/reset-password", "/unknown"]) expect(routeOfPath(path)).toBeNull();
  expect(menuKey("/dashboard/free-vps")).toBe("menu.dashboard_free_vps");
  expect([checkoutCode(null), checkoutCode({ code: "insufficient_credit" }), checkoutCode({ code: "host_full" }), checkoutCode({})]).toEqual(["network", "balance_short", "out_of_stock", "other"]);
});
