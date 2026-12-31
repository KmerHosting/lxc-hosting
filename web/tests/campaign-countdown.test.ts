import { describe, expect, test } from "bun:test";
import { campaignText, countdownTime, remainingWords } from "../src/lib/campaign-text";

const offer = { message: { en: "Offer", fr: "Offre" }, actionLabel: { en: null, fr: null }, translations: { ja: { message: "特典" } }, percent: 50, minTopupMicros: null, promoCode: "CODE", endsAt: "2027-01-01T00:00:00Z" };

describe("end of the offer", () => {
  test("the text gives one end for everyone, with its time and zone", () => {
    const dated = { ...offer, message: { en: "Until {end}.", fr: "Jusqu’au {end}." }, translations: { ja: { message: "{end}まで。" } } };
    expect(campaignText(dated, "en")).toBe("Until Dec 31, 11:59 PM UTC.");
    expect(campaignText(dated, "fr")).toBe("Jusqu’au 31 décembre, 11:59 PM UTC.");
    expect(campaignText(dated, "ja")).toBe("12月31日 11:59 PM UTCまで。");
  });
});

describe("countdown of the banner", () => {
  test("it shows in the last 48 hours only", () => {
    expect(countdownTime(((7 * 60 + 52) * 60 + 23) * 1000)).toBe("07:52:23");
    expect(countdownTime(48 * 3_600_000 - 1)).toBe("47:59:59");
    expect(countdownTime(48 * 3_600_000)).toBeNull();
    expect(countdownTime(0)).toBeNull();
  });
  test("its words follow the language of the message", () => {
    expect(remainingWords(offer, "en")).toEqual({ before: "", after: "remaining" });
    expect(remainingWords(offer, "ja")).toEqual({ before: "残り", after: "" });
    // No German message: the whole banner is in English.
    expect(remainingWords(offer, "de")).toEqual({ before: "", after: "remaining" });
  });
});
