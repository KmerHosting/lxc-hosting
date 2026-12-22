import { describe, expect, test } from "bun:test";
import { SHARE_LOCALES, SHARE_TEXTS, isShareUrl, pickShareLocale, shareUrl } from "../src/lib/share-locale";

describe("share locale", () => {
  test("every website locale has a share text that keeps $1 and KmerHosting", () => {
    expect(SHARE_LOCALES.length).toBe(25);
    for (const text of Object.values(SHARE_TEXTS)) {
      expect(text).toContain("$1");
      expect(text).toContain("KmerHosting");
    }
  });
  test("links follow the website locale prefix", () => {
    expect(shareUrl("en")).toBe("https://kmerhosting.com/services/lxc-vps-hosting");
    expect(shareUrl("zh-Hans")).toBe("https://kmerhosting.com/zh-Hans/services/lxc-vps-hosting");
    for (const l of SHARE_LOCALES) expect(isShareUrl(shareUrl(l))).toBe(true);
    expect(isShareUrl("https://example.com/services/lxc-vps-hosting")).toBe(false);
  });
  test("the language chosen on the site wins, then the browser's", () => {
    expect(pickShareLocale({ siteLocale: "fr", serverCountry: "CN", languages: ["en-US"] }).locale).toBe("fr");
    expect(pickShareLocale({ siteLocale: "en", serverCountry: "CM", languages: ["fr-FR"] }).locale).toBe("en");
    expect(pickShareLocale({ siteLocale: "zh-Hant", languages: ["en-US"] }).locale).toBe("zh-Hans");
    expect(pickShareLocale({ serverCountry: "CM", languages: ["de-DE"] }).locale).toBe("de");
    expect(pickShareLocale({ serverCountry: "CN", languages: ["en-US"] }).locale).toBe("en");
    expect(pickShareLocale({ languages: ["sv-SE", "pt-BR"] }).locale).toBe("pt");
  });
  test("then the country, then English", () => {
    expect(pickShareLocale({ serverCountry: "CN", formCountry: "FR" }).locale).toBe("zh-Hans");
    expect(pickShareLocale({ formCountry: "BR", languages: ["sv-SE"] }).locale).toBe("pt");
    expect(pickShareLocale({ timeZone: "Asia/Dhaka" }).locale).toBe("bn");
    expect(pickShareLocale({ serverCountry: "NG" }).locale).toBe("en");
    expect(pickShareLocale({}).locale).toBe("en");
  });
});
