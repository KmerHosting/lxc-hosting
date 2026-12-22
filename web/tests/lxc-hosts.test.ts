import { describe, expect, it } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { HOSTS_EN } from "../src/lxc-hosts-i18n";
import { ORDER_EN, stripStep } from "../src/lxc-order-i18n";
import { OFFER_EN } from "../src/lib/offer-copy";
import { pickHost, type HostInfo } from "../src/lib/hosts";

const host = (id: string, order: number, fits: boolean, extra: Partial<HostInfo> = {}): HostInfo => ({
  id,
  name: id,
  status: "recommended",
  isDefault: order === 1,
  sortOrder: order,
  plans: { t2g: { fits } },
  ...extra,
});

describe("server location", () => {
  it("pre-selects the default host when it fits", () => {
    expect(pickHost([host("host77", 1, true), host("kmerhosting-server-1", 2, true)], "t2g")?.id).toBe("host77");
  });
  it("moves to the next host only when the default is full", () => {
    expect(pickHost([host("host77", 1, false), host("kmerhosting-server-1", 2, true)], "t2g")?.id).toBe("kmerhosting-server-1");
    expect(pickHost([host("host77", 1, false), host("kmerhosting-server-1", 2, false)], "t2g")).toBeNull();
  });
  it("keeps a fitting preferred host and skips hosts in maintenance", () => {
    const list = [host("host77", 1, true, { status: "maintenance" }), host("b", 2, true)];
    expect(pickHost(list, "t2g")?.id).toBe("b");
    expect(pickHost([host("host77", 1, true), host("b", 2, true)], "t2g", "b")?.id).toBe("b");
  });
});

describe("hosts overlay", () => {
  const dir = new URL("../src/lxc-overlay/", import.meta.url);
  const placeholders = (text: string) => (text.match(/\{\{\w+\}\}/g) ?? []).sort().join();
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".json"))) {
    it(`${file} translates every host string`, () => {
      const data = JSON.parse(readFileSync(new URL(file, dir), "utf8"));
      for (const [key, english] of Object.entries(HOSTS_EN)) {
        expect(typeof data.hosts?.[key]).toBe("string");
        expect(placeholders(data.hosts[key])).toBe(placeholders(english));
      }
      expect(data.instance.host).toContain("{{name}}");
    });
  }
});

describe("order and offer overlay", () => {
  const dir = new URL("../src/lxc-overlay/", import.meta.url);
  const placeholders = (text: string) => (text.match(/\{\{\w+\}\}/g) ?? []).sort().join();
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".json"))) {
    it(`${file} translates every order and offer string`, () => {
      const data = JSON.parse(readFileSync(new URL(file, dir), "utf8"));
      for (const [section, english] of [["order", ORDER_EN], ["offer", OFFER_EN]] as const)
        for (const [key, text] of Object.entries(english)) {
          expect(typeof data[section]?.[key]).toBe("string");
          expect(placeholders(data[section][key])).toBe(placeholders(text));
        }
    });
  }
  it("removes the step number in every script", () => {
    expect(stripStep("2. Billing period")).toBe("Billing period");
    expect(stripStep("٢. فترة الفوترة")).toBe("فترة الفوترة");
    expect(stripStep("২. বিলিং")).toBe("বিলিং");
  });
});
