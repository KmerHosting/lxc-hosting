import { describe, expect, it } from "bun:test";
import { SHARE_NETWORKS, SHARE_TEXT, SHARE_URL, shareNetworks, shareRegion } from "../src/lib/share-networks";

describe("share networks", () => {
  it("shares one text with everyone", () => {
    expect(SHARE_TEXT).toBe("1$ VPS for small personal projects such as testing sandboxes, learning Linux, and more.");
    expect(SHARE_URL).toBe("https://kmerhosting.com/vps-hosting");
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
      for (const network of list) if (network.href) expect(network.href(SHARE_URL, SHARE_TEXT)).toContain(encodeURIComponent(SHARE_URL));
    }
  });
});
