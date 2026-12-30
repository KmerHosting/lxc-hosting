import { describe, expect, test } from "bun:test";
import { checkoutPath, parseCheckoutSearch, searchObject, type CheckoutSearch } from "../src/lib/deploy-search";
import { belongsTo, billingComplete, micros, nextStep } from "../src/lib/purchase-resume";

const topup = { resume: "topup" as const, accountId: "a", amountMicros: 1_000_000 };
const signin = { resume: "signin" as const, accountId: null, amountMicros: 1_000_000 };
const now = { accountId: "a", amountMicros: 1_000_000, consent: true };

describe("back from a top-up", () => {
  test("the confirmed order is finished", () => expect(nextStep(topup, now)).toBe("finish"));
  test("a lower price is charged, a higher or empty one never", () => {
    expect(nextStep(topup, { ...now, amountMicros: 1_200_000 })).toBe("changed");
    expect(nextStep(topup, { ...now, amountMicros: 900_000 })).toBe("finish");
    expect(nextStep(topup, { ...now, amountMicros: 0 })).toBe("changed");
  });
  test("nothing is charged without the consent, signed out, for another account or an unknown one", () => {
    expect(nextStep(topup, { ...now, consent: false })).toBe("wait");
    expect(nextStep(topup, { ...now, accountId: null })).toBe("wait");
    expect(nextStep(topup, { ...now, accountId: undefined })).toBe("wait");
    expect(nextStep(topup, { ...now, accountId: "b" })).toBe("wait");
    expect(nextStep({ ...topup, accountId: null }, now)).toBe("wait");
  });
});

describe("back from signing in", () => {
  test("nothing is ever charged", () => {
    for (const balanceMicros of [undefined, null, 0, 999_999, 1_000_000, 50_000_000])
      for (const amountMicros of [0, 500_000, 1_000_000, 2_000_000]) expect(nextStep(signin, { ...now, amountMicros, balanceMicros })).not.toBe("finish");
  });
  test("a balance known to be too low opens its pop-up", () => {
    expect(nextStep(signin, { ...now, balanceMicros: 999_999 })).toBe("topup");
    expect(nextStep(signin, { ...now, balanceMicros: 1_000_000 })).toBe("wait");
    expect(nextStep(signin, { ...now, balanceMicros: null })).toBe("wait");
    expect(nextStep(signin, { ...now, balanceMicros: 0, consent: false })).toBe("wait");
  });
  test("a higher price is announced; the promo code of the account lowers it silently", () => {
    expect(nextStep(signin, { ...now, amountMicros: 1_200_000, balanceMicros: 0 })).toBe("changed");
    expect(nextStep(signin, { ...now, amountMicros: 500_000, balanceMicros: 700_000 })).toBe("wait");
  });
});

test("a draft is for the account that confirmed it, or for whoever signs in", () => {
  expect(belongsTo({ accountId: "a" }, "a")).toBe(true);
  expect(belongsTo({ accountId: "a" }, "b")).toBe(false);
  expect(belongsTo({ accountId: null }, "b")).toBe(true);
});

test("dollar amounts become whole millionths", () => {
  expect(micros(4.8)).toBe(4_800_000);
  expect(micros(0.1 + 0.2)).toBe(300_000);
});

test("billing details need the lengths the server asks for", () => {
  const billing = { fullName: "Ada L", addressLine1: "1 Main St", city: "Douala", postalCode: "1", country: "Cameroon" };
  expect(billingComplete(billing)).toBe(true);
  for (const key of Object.keys(billing)) expect(billingComplete({ ...billing, [key]: "  " })).toBe(false);
  expect(billingComplete({ ...billing, addressLine1: "12" })).toBe(false);
});

describe("the checkout address", () => {
  const search: CheckoutSearch = {
    plan: "t1g", region: "FR", distro: "Debian 12", hostname: "123456", sshKey: "ssh-ed25519 AAAA+b/c== me@host", months: 3, managed: true, free: false,
    app: "n8n", appDomain: "n8n.example.com", hostId: "host77", promo: "HOLIDAY50",
  };
  const back = (path: string) => parseCheckoutSearch(searchObject(path.slice("/checkout".length)));
  test("keeps every choice after a reload", () => expect(back(checkoutPath(search))).toEqual(search));
  test("leaves a long SSH key out of the address to come back to", () => {
    const long = { ...search, sshKey: `ssh-rsa ${"A".repeat(700)}` };
    expect(checkoutPath(long, true).length).toBeLessThan(400);
    expect(back(checkoutPath(long, true))).toEqual({ ...long, sshKey: "" });
    expect(back(checkoutPath(long)).sshKey).toBe(long.sshKey);
  });
});
