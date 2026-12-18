import { describe, expect, it } from "bun:test";
import { SHARE_NETWORKS, shareNetworks, shareRegion } from "../src/lib/share-networks";

describe("share networks", () => {
  it("follows the time zone first", () => {
    expect(shareRegion("Asia/Shanghai", "en")).toBe("cn");
    expect(shareRegion("Europe/Moscow", "en")).toBe("ru");
    expect(shareRegion("Asia/Tehran", "fr")).toBe("ir");
    expect(shareRegion("Africa/Douala", "zh-Hans")).toBe("global");
    expect(shareRegion("Europe/Paris", "fr")).toBe("west");
    expect(shareRegion("America/New_York", "en")).toBe("west");
    expect(shareRegion("Asia/Kolkata", "hi")).toBe("global");
  });

  it("falls back to the language", () => {
    expect(shareRegion(undefined, "zh-Hans")).toBe("cn");
    expect(shareRegion("", "ja")).toBe("jp");
    expect(shareRegion(undefined, "fr")).toBe("global");
  });

  it("never offers blocked networks in China", () => {
    const names = shareNetworks("en", "Asia/Shanghai").map((n) => n.name);
    expect(names).toEqual(["WeChat", "QQ", "Weibo"]);
  });

  it("builds share links with the url encoded", () => {
    for (const list of Object.values(SHARE_NETWORKS)) {
      expect(list.length).toBeGreaterThan(1);
      for (const network of list) {
        const href = network.href?.("https://kmerhosting.com/services/free-vps", "Free VPS & more");
        if (href) expect(href).toContain(encodeURIComponent("https://kmerhosting.com/services/free-vps"));
      }
    }
  });
});
