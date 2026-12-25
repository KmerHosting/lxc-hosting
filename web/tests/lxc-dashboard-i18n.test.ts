import { describe, expect, it } from "bun:test";
import { isRtl, LOCALES } from "../src/lib/locales";
import { lxcDashboardCopy } from "../src/lxc-dashboard-i18n";
import { DEPLOY_INSTANCE_LABELS, deployInstanceLabel } from "../src/lxc-deploy-i18n";

describe("LXC dashboard locale coverage", () => {
  it("keeps dashboard labels available for every supported locale", () => {
    for (const locale of LOCALES) {
      const copy = lxcDashboardCopy(locale.code) as Record<string, string>;
      expect(copy.overview).toBeString();
      expect(copy.creditBalance).toBeString();
      expect(copy.instances).toBeString();
    }
  });

  it("keeps the deploy action neutral in every supported locale", () => {
    for (const locale of LOCALES) {
      expect(DEPLOY_INSTANCE_LABELS[locale.code]).toBeString();
      expect(deployInstanceLabel(locale.code)).toBe(DEPLOY_INSTANCE_LABELS[locale.code]);
    }
    expect(deployInstanceLabel("en")).toBe("Deploy an instance");
    expect(deployInstanceLabel("fr")).toBe("Déployer une instance");
  });

  it("marks the three RTL locales correctly", () => {
    expect(isRtl("ar")).toBe(true);
    expect(isRtl("fa")).toBe(true);
    expect(isRtl("ur")).toBe(true);
  });
});
