import { describe, expect, test } from "bun:test";
import { countdownTime, remainingWords } from "../src/lib/campaign-text";

const offer = { message: { en: "Offer", fr: "Offre" }, actionLabel: { en: null, fr: null }, translations: { ja: { message: "特典" } }, percent: 50, minTopupMicros: null, promoCode: "CODE", endsAt: "2027-01-01T00:00:00Z" };

describe("countdown of the banner", () => {
  test("it shows in the last 24 hours only", () => {
    expect(countdownTime(((7 * 60 + 52) * 60 + 23) * 1000)).toBe("07:52:23");
    expect(countdownTime(24 * 3_600_000 - 1)).toBe("23:59:59");
    expect(countdownTime(24 * 3_600_000)).toBeNull();
    expect(countdownTime(0)).toBeNull();
  });
  test("its words follow the language of the message", () => {
    expect(remainingWords(offer, "en")).toEqual({ before: "", after: "remaining" });
    expect(remainingWords(offer, "ja")).toEqual({ before: "残り", after: "" });
    // No German message: the whole banner is in English.
    expect(remainingWords(offer, "de")).toEqual({ before: "", after: "remaining" });
  });
});
