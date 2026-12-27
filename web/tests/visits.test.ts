import { describe, expect, test } from "bun:test";
import { isOutside, nextVisit, utmOf } from "../src/lib/visits";

describe("visits", () => {
  test("reads the five UTM parameters", () => {
    expect(utmOf("?utm_source=chatgpt.com&utm_medium=email&utm_campaign=a&utm_term=b&utm_content=c&ref=X")).toEqual({ utm: "chatgpt.com", medium: "email", campaign: "a", term: "b", content: "c" });
    expect(utmOf("?ref=X")).toBeNull();
  });

  test("knows an outside site from a return to the app", () => {
    for (const address of ["https://www.google.com/", "https://chatgpt.com/", "https://notkmerhosting.com/", "android-app://com.whatsapp/"]) expect(isOutside(address)).toBe(true);
    for (const address of ["", "https://kmerhosting.com/pricing", "https://dash.kmerhosting.com/", "https://accounts.google.com/", "https://github.com/", "https://www.paypal.com/checkout"]) expect(isOutside(address)).toBe(false);
  });

  test("counts a tab once, and again for a link with other UTM parameters", () => {
    const first = nextVisit(null, "?utm_source=serlist", "https://serlist.com/x?y=1")!;
    expect(first).toMatchObject({ send: true, visit: { utm: "serlist", referrer: "https://serlist.com/x" } });
    expect(nextVisit(first.visit, "", "https://accounts.google.com/")).toBeNull();
    expect(nextVisit(first.visit, "?utm_source=serlist", "")).toBeNull();
    expect(nextVisit(first.visit, "?utm_source=chatgpt.com", "")?.send).toBe(true);
  });

  test("remembers a direct visit without sending it", () => {
    const direct = nextVisit(null, "?ticket=1", "https://kmerhosting.com/")!;
    expect(direct.send).toBe(false);
    expect(nextVisit(direct.visit, "", "https://www.google.com/")).toBeNull();
  });
});
