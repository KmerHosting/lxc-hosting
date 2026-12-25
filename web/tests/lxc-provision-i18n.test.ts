import { describe, expect, it } from "bun:test";
import { isRtl, LOCALES } from "../src/lib/locales";
import { provisionCopy } from "../src/lxc-provision-i18n";

describe("LXC provisioning locale coverage", () => {
  it("provides translated provisioning labels for all locales", () => {
    for (const locale of LOCALES) {
      const copy = provisionCopy(locale.code);
      expect(copy.deploy).toBeString();
      expect(copy.continueCheckout).toBeString();
      expect(copy.review).toBeString();
    }
  });
  it("keeps RTL locale metadata intact", () => {
    expect(isRtl("ar")).toBe(true);
    expect(isRtl("fa")).toBe(true);
    expect(isRtl("ur")).toBe(true);
  });
});
