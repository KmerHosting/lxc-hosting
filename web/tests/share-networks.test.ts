import { describe, expect, it } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { FREE_VPS_EN } from "../src/lxc-free-vps-i18n";
import { SHARE_NETWORKS, shareNetworks, shareRegion, shareUrl } from "../src/lib/share-networks";

describe("share networks", () => {
  it("shares the message and the page in the customer's language", () => {
    const folder = new URL("../src/lxc-overlay/", import.meta.url);
    const files = readdirSync(folder).filter((name) => name.endsWith(".json"));
    const texts = files.map((name) => JSON.parse(readFileSync(new URL(name, folder), "utf8")).freeVps.shareText as string);
    expect(new Set([FREE_VPS_EN.shareText, ...texts]).size).toBe(files.length + 1);
    for (const text of texts) expect(text).toContain("1$");
    expect(shareUrl("en")).toBe("https://kmerhosting.com/vps-hosting");
    expect(shareUrl("zh-Hans")).toBe("https://kmerhosting.com/zh-Hans/vps-hosting");
  });
  it("follows the time zone first, then the language", () => {
    expect(shareRegion("Asia/Shanghai", "en")).toBe("cn");
    expect(shareRegion("Europe/Moscow", "en")).toBe("ru");
    expect(shareRegion("Asia/Tehran", "fr")).toBe("ir");
    expect(shareRegion("Africa/Douala", "zh-Hans")).toBe("global");
    expect(shareRegion("Europe/Paris", "fr")).toBe("west");
    expect(shareRegion("Asia/Kolkata", "hi")).toBe("global");
    expect(shareRegion(undefined, "zh-Hans")).toBe("cn");
    expect(shareRegion("", "ja")).toBe("jp");
    expect(shareRegion(undefined, "fr")).toBe("global");
  });
  it("never offers blocked networks in China", () => {
    expect(shareNetworks("en", "Asia/Shanghai").map((n) => n.name)).toEqual(["WeChat", "QQ", "Weibo"]);
  });
  it("puts the encoded address in every share link", () => {
    for (const list of Object.values(SHARE_NETWORKS)) {
      expect(list.length).toBeGreaterThan(1);
      for (const network of list) if (network.href) expect(network.href(shareUrl("fr"), "1$ VPS")).toContain(encodeURIComponent(shareUrl("fr")));
    }
  });
});
