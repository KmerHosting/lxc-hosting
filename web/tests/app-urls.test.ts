import { describe, expect, test } from "bun:test";
import { dashOrigin } from "../src/lib/app-urls";

describe("dashOrigin", () => {
  test("is production unless a test address is configured", () => {
    expect(dashOrigin(undefined)).toBe("https://dash.kmerhosting.com");
    expect(dashOrigin("")).toBe("https://dash.kmerhosting.com");
    expect(dashOrigin("javascript:alert(1)")).toBe("https://dash.kmerhosting.com");
    expect(dashOrigin("https://dash-test.kmerhosting.com/")).toBe("https://dash-test.kmerhosting.com");
  });
});
