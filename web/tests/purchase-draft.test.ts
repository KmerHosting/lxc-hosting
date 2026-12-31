import { beforeEach, expect, test } from "bun:test";
import { DRAFT_LIFETIME_MS, mayFinish, saveDraft, takeDraft, topUpFor } from "../src/lib/purchase-draft";

const store = new Map<string, string>();
let href = "https://lxc.kmerhosting.com/checkout";
beforeEach(() => {
  store.clear();
  const localStorage = new Proxy({} as Record<string, unknown>, {
    get: (_t, key) => ({ getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k) } as Record<string, unknown>)[String(key)],
    ownKeys: () => [...store.keys()],
    getOwnPropertyDescriptor: () => ({ enumerable: true, configurable: true }),
  });
  (globalThis as Record<string, unknown>).window = { addEventListener() {}, removeEventListener() {}, localStorage, location: { get href() { return href; } }, history: { state: null, replaceState: (_s: unknown, _t: string, path: string) => { href = new URL(path, href).toString(); } } };
});

const base = { kind: "vps", data: { plan: "t512" }, amountMicros: 1_000_000, idempotencyKey: "k".repeat(36), resume: "topup" as const, accountId: "a" };

test("a draft is used once, even when the page is reloaded", () => {
  const id = saveDraft(base)!;
  const address = `https://lxc.kmerhosting.com/checkout?x=1&draft=${id}`;
  href = address;
  expect(takeDraft("vps")?.data).toEqual({ plan: "t512" });
  expect(href).toBe("https://lxc.kmerhosting.com/checkout?x=1");
  href = address;
  expect(takeDraft("vps")).toBeNull();
});

test("a draft of another page or older than a day is not used", () => {
  const id = saveDraft(base)!;
  href = `https://lxc.kmerhosting.com/checkout?draft=${id}`;
  expect(takeDraft("database")).toBeNull();
  const key = [...store.keys()][0];
  store.set(key, JSON.stringify({ ...JSON.parse(store.get(key)!), savedAt: Date.now() - DRAFT_LIFETIME_MS - 1 }));
  expect(takeDraft("vps")).toBeNull();
});

test("only the same account, for the same amount, after a top-up, is charged without a click", () => {
  expect(mayFinish(base, { accountId: "a", amountMicros: 1_000_000 })).toBe(true);
  expect(mayFinish(base, { accountId: "b", amountMicros: 1_000_000 })).toBe(false);
  expect(mayFinish(base, { accountId: "a", amountMicros: 1_200_000 })).toBe(false);
  expect(mayFinish(base, { accountId: "a", amountMicros: 990_000 })).toBe(true);
  expect(mayFinish(base, { accountId: "a", amountMicros: 0 })).toBe(false);
  expect(mayFinish({ ...base, resume: "signin" }, { accountId: "a", amountMicros: 1_000_000 })).toBe(false);
  expect(mayFinish({ ...base, accountId: null }, { accountId: null, amountMicros: 1_000_000 })).toBe(false);
});

test("the top-up covers the missing amount, never less than $5", () => {
  expect(topUpFor(1_000_000, 0)).toEqual({ missing: 1_000_000, topUp: 5_000_000, left: 4_000_000 });
  expect(topUpFor(20_000_000, 3_004_000)).toEqual({ missing: 16_996_000, topUp: 17_000_000, left: 4_000 });
});
