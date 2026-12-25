import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { COMMON_MESSAGES, LOCALES, localeCookie, normalizeLocale } from "../src/lib/locales";
import { LXC_MESSAGES, lxcCopy } from "../src/i18n";
import * as complete from "../src/complete-i18n";
import { lxcDashboardCopy } from "../src/lxc-dashboard-i18n";
import { lxcInstanceCopy } from "../src/lxc-instance-i18n";
import { lxcPublicCopy } from "../src/lxc-public-i18n";
import { monthsLabel, provisionCopy } from "../src/lxc-provision-i18n";
import { siteShellCopy } from "../src/site-shell-copy";
import { statusCopy } from "../src/lib/status-copy";
import { bannerWords } from "../src/lib/campaign-text";
import { extraPortsLabel } from "../src/extra-ports-i18n";

const overlay = (code: string) => JSON.parse(readFileSync(new URL(`../src/lxc-overlay/${code}.json`, import.meta.url), "utf8")) as Record<string, Record<string, string>>;

/** "a.b[0]" -> text for every text of a copy object. */
function texts(value: unknown, path = "", out: Record<string, string> = {}) {
  if (typeof value === "string") out[path] = value;
  else if (value && typeof value === "object") for (const [key, item] of Object.entries(value)) texts(item, `${path}.${key}`, out);
  return out;
}
const placeholders = (text: string) => (text.match(/\{+\w+\}+/g) ?? []).sort().join();

describe("Traditional Chinese", () => {
  test("follows Simplified Chinese in the language menu", () => {
    const codes = LOCALES.map((item) => item.code);
    expect(codes.indexOf("zh-Hant")).toBe(codes.indexOf("zh-Hans") + 1);
    expect(LOCALES.find((item) => item.code === "zh-Hant")?.nativeLabel).toBe("繁體中文");
    expect(LOCALES.length).toBe(26);
  });

  test("Chinese regions get the right script", () => {
    for (const tag of ["zh-Hant", "zh-TW", "zh-HK", "zh-MO", "zh-Hant-TW", "zh-hant-hk", "ZH-tw"]) expect(normalizeLocale(tag)).toBe("zh-Hant");
    for (const tag of ["zh-Hans", "zh", "zh-CN", "zh-SG", "zh-Hans-CN", "zh-hans-sg"]) expect(normalizeLocale(tag)).toBe("zh-Hans");
    expect(normalizeLocale("pt-BR")).toBe("pt");
    expect(normalizeLocale("xx")).toBeNull();
    expect(localeCookie("zh-Hant", ".kmerhosting.com")).toStartWith("kh_locale=zh-Hant; Path=/;");
  });

  test("every table that has Simplified Chinese has the same texts in Traditional", () => {
    const tables: Record<string, [unknown, unknown]> = {
      messages: [LXC_MESSAGES["zh-Hans"], LXC_MESSAGES["zh-Hant"]],
      common: [COMMON_MESSAGES["zh-Hans"], COMMON_MESSAGES["zh-Hant"]],
      base: [lxcCopy("zh-Hans"), lxcCopy("zh-Hant")],
      dashboard: [lxcDashboardCopy("zh-Hans"), lxcDashboardCopy("zh-Hant")],
      instance: [lxcInstanceCopy("zh-Hans"), lxcInstanceCopy("zh-Hant")],
      public: [lxcPublicCopy("zh-Hans"), lxcPublicCopy("zh-Hant")],
      shell: [siteShellCopy("zh-Hans"), siteShellCopy("zh-Hant")],
      status: [statusCopy("zh-Hans"), statusCopy("zh-Hant")],
      banner: [bannerWords("zh-Hans"), bannerWords("zh-Hant")],
      overlay: [overlay("zh-Hans"), overlay("zh-Hant")],
    };
    for (const [name, table] of Object.entries(complete)) tables[name] = [(table as any)["zh-Hans"], (table as any)["zh-Hant"]];
    for (const [name, [simplified, traditional]] of Object.entries(tables)) {
      const hans = texts(simplified);
      const hant = texts(traditional);
      expect({ name, keys: Object.keys(hant) }).toEqual({ name, keys: Object.keys(hans) });
      for (const [key, text] of Object.entries(hans)) {
        expect({ name, key, has: placeholders(hant[key]) }).toEqual({ name, key, has: placeholders(text) });
        // Chinese in one script means Chinese in the other, never a silent English text.
        expect({ name, key, chinese: /\p{Script=Han}/u.test(hant[key]) }).toEqual({ name, key, chinese: /\p{Script=Han}/u.test(text) });
      }
    }
    expect(extraPortsLabel("zh-Hant", 5)).toBe("5 個額外連接埠（TCP/UDP）");
  });

  test("one month is not January", () => {
    expect([1, 3].map((n) => monthsLabel(provisionCopy("zh-Hant"), n))).toEqual(["1 個月", "3 個月"]);
    expect(monthsLabel(provisionCopy("zh-Hans"), 1)).toBe("1 个月");
    expect([1, 3].map((n) => monthsLabel(provisionCopy("en"), n))).toEqual(["1 month", "3 months"]);
  });

  test("the Traditional texts hold no Simplified characters", () => {
    const all = JSON.stringify([lxcCopy("zh-Hant"), siteShellCopy("zh-Hant"), statusCopy("zh-Hant"), overlay("zh-Hant")]);
    expect(all.match(/[务为这请个们开关选择删页级备应户账单额续费录验证码购买价录队载传]/g)).toBeNull();
  });

  test("the visible texts of the home and price pages are Chinese in both scripts", () => {
    const english = lxcCopy("en") as Record<string, string>;
    const same = ["vcpu", "ram", "ssd", "lxc", "kvm"];
    for (const code of ["zh-Hans", "zh-Hant"]) {
      const copy = lxcCopy(code) as Record<string, string>;
      expect(Object.keys(english).filter((key) => !same.includes(key) && copy[key] === english[key])).toEqual([]);
    }
  });
});
