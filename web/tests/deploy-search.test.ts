import { describe, expect, test } from "bun:test";
import { parseCheckoutSearch, parseDeploySearch, searchObject, stringifySearch } from "../src/lib/deploy-search";

const read = (query: string) => parseDeploySearch(searchObject(query));

describe("deploy page link", () => {
  test("accepts the free offer link from the pop-up", () => {
    expect(read("?plan=t4g&free=1")).toEqual({ plan: "t4g", free: true });
    expect(read("?plan=t4g&free=true").free).toBe(true);
    expect(read("?plan=t4g&free=0").free).toBe(false);
  });

  test("ignores an unexpected free value instead of failing", () => {
    expect(read("?plan=t4g&free=yes").free).toBeUndefined();
    expect(read("?plan=t4g&free=7").free).toBeUndefined();
  });

  test("rejects an unknown plan, like the zod enum did", () => {
    expect(() => read("?plan=t3g")).toThrow();
    expect(read("?app=wordpress")).toEqual({ app: "wordpress" });
  });
});

describe("link to one plan", () => {
  test("opens on the system step only when the plan is known", () => {
    expect(read("?plan=t512&step=system")).toEqual({ plan: "t512", step: "system" });
    expect(read("?step=system")).toEqual({});
    expect(read("?plan=t512&step=settings")).toEqual({ plan: "t512" });
  });
});

describe("promo banner link", () => {
  test("carries the period and the code to checkout", () => {
    expect(read("?months=12&promo=holiday50")).toEqual({ months: 12, promo: "HOLIDAY50" });
    expect(parseCheckoutSearch(searchObject(stringifySearch({ months: 12, promo: "HOLIDAY50" })))).toMatchObject({ months: 12, promo: "HOLIDAY50" });
  });

  test("ignores values that cannot be used", () => {
    expect(read("?months=5&promo=a%20b")).toEqual({});
    expect(parseCheckoutSearch(searchObject("?promo=x")).promo).toBeUndefined();
  });
});

describe("checkout page link", () => {
  test("reads back what the deploy page writes", () => {
    const query = stringifySearch({ plan: "t4g", region: "FR", distro: "Debian 12", hostname: "123456", sshKey: "", months: 3, managed: true, free: false, app: "wordpress" });
    expect(parseCheckoutSearch(searchObject(query))).toEqual({
      plan: "t4g",
      region: "FR",
      distro: "Debian 12",
      hostname: "123456",
      sshKey: "",
      months: 3,
      managed: true,
      free: false,
      app: "wordpress",
      appDomain: undefined,
    });
  });

  test("applies the schema defaults", () => {
    expect(parseCheckoutSearch({})).toMatchObject({ plan: "t2g", region: "FR", distro: "Ubuntu 24.04 LTS", months: 1, managed: false, free: false });
    expect(parseCheckoutSearch(searchObject("?free=1")).free).toBe(true);
  });

  test("rejects a period that is not sold and an over-long app slug", () => {
    expect(() => parseCheckoutSearch(searchObject("?months=2"))).toThrow();
    expect(() => parseCheckoutSearch({ app: "x".repeat(41) })).toThrow();
    expect(() => parseCheckoutSearch(searchObject("?hostname=123"))).toThrow();
  });
});
