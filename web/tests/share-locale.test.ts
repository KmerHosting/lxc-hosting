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
  test("server country wins, then form, then browser, then English", () => {
    expect(pickShareLocale({ serverCountry: "CN", formCountry: "FR", languages: ["en-US"] }).locale).toBe("zh-Hans");
    expect(pickShareLocale({ formCountry: "BR", languages: ["en-US"] }).locale).toBe("pt");
    expect(pickShareLocale({ languages: ["ru-RU"] }).locale).toBe("ru");
    expect(pickShareLocale({ timeZone: "Asia/Dhaka" }).locale).toBe("bn");
    expect(pickShareLocale({}).locale).toBe("en");
  });
  test("a fitting browser language is preferred", () => {
    expect(pickShareLocale({ serverCountry: "IN", languages: ["ta-IN"] }).locale).toBe("ta");
    expect(pickShareLocale({ serverCountry: "CM", languages: ["en-GB"] }).locale).toBe("en");
    expect(pickShareLocale({ serverCountry: "CM", languages: ["de-DE"] }).locale).toBe("fr");
    expect(pickShareLocale({ serverCountry: "NG" }).locale).toBe("en");
  });
});
