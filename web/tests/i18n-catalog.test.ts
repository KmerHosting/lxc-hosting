import { describe, expect, test } from "bun:test";
import { LXC_MESSAGES, lxcCopy } from "../src/i18n";
import { lxcInstanceCopy } from "../src/lxc-instance-i18n";

const locales = ["en", "fr", "es", "pt", "de", "zh-Hans", "zh-Hant", "ar", "hi", "bn", "id", "ja", "ru", "it", "ko", "tr", "vi", "ur", "nl", "pl", "fa"] as const;

describe("LXC product catalogue", () => {
  test("covers all supported locales", () => {
    for (const locale of locales) {
      expect(LXC_MESSAGES[locale].pricing).toBeTruthy();
      expect(LXC_MESSAGES[locale].deployServer).toBeTruthy();
    }
  });

  test("keeps RTL translations native", () => {
    expect(LXC_MESSAGES.ar.pricing).toBe("الأسعار");
    expect(LXC_MESSAGES.fa.pricing).toBe("قیمت‌گذاری");
    expect(LXC_MESSAGES.ur.pricing).toBe("قیمتیں");
  });

  test("uses French copy for the confirmed public, profile and newsletter gaps", () => {
    const copy = lxcCopy("fr") as Record<string, string>;
    expect(copy.pricingLead).toBe("Auto-hébergez pour 0 $ à vie ou choisissez une offre hébergée. En USD, résiliable à tout moment.");
    expect(copy.homeTitle).toBe("Votre serveur Linux, prêt en quelques secondes.");
    expect(copy.invalidEmail).toBe("Saisissez une adresse e-mail valide.");
    expect(copy.profileSettings).toBe("Paramètres du profil");
  });

  test("uses French payment, suspension and destructive-action copy", () => {
    // The web tsconfig type-checks tests too; the copy is typed by its English literals.
    const copy = lxcInstanceCopy("fr") as Record<string, string>;
    expect(copy.pastDue).toContain("Renouvellement en retard");
    expect(copy.suspended).toContain("Serveur suspendu");
    expect(copy.chargeReturned).toBe("Le montant a été reversé au crédit du compte.");
    expect(copy.cannotUndo).toBe("Cette action est irréversible.");
    expect(copy.restoreSnapshotHelp).toContain("{{name}}");
  });
});
