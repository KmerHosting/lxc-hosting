import { describe, expect, it } from "bun:test";
import { LOCALES } from "../src/lib/locales";
import { lxcPublicCopy } from "../src/lxc-public-i18n";

describe("LXC public locale coverage", () => {
  it("returns complete public copy for every supported locale", () => {
    for (const locale of LOCALES) {
      const copy = lxcPublicCopy(locale.code);
      expect(copy.lxc.title).toBeString();
      expect(copy.lxc.chooseItems.length).toBeGreaterThan(0);
      expect(copy.comparison.plans).toBeString();
      expect(copy.distributions.deploy).toBeString();
    }
  });

  it("keeps translated RTL labels native", () => {
    expect(lxcPublicCopy("ar").lxc.title).toContain("LXC");
    expect(lxcPublicCopy("fa").comparison.title).toContain("KVM");
    expect(lxcPublicCopy("ur").distributions.deploy).toContain("سرور");
  });

  it("does not silently fall back to English marketing copy", () => {
    const english = lxcPublicCopy("en");
    for (const locale of LOCALES.filter((item) => item.code !== "en")) {
      const copy = lxcPublicCopy(locale.code);
      expect(copy.lxc.title).not.toBe(english.lxc.title);
      expect(copy.distributions.title).not.toBe(english.distributions.title);
    }
  });
});
