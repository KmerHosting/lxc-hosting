import { describe, expect, it } from "bun:test";
import { LOCALES } from "@kmerhosting/i18n";
import { lxcBillingCopy } from "../src/lxc-billing-i18n";

describe("LXC billing locale coverage", () => {
  it("provides billing labels for all supported locales", () => {
    for (const locale of LOCALES) {
      const copy = lxcBillingCopy(locale.code);
      expect(copy.title).toBeString();
      expect(copy.invoices).toBeString();
      expect(copy.download).toBeString();
    }
  });
});
