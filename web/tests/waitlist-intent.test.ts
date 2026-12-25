import { describe, expect, it } from "bun:test";
import { rememberWaitlistClick, takeWaitlistClick } from "../src/lib/waitlist-intent";

function store() {
  const data = new Map<string, string>();
  return {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => void data.set(key, value),
    removeItem: (key: string) => void data.delete(key),
  };
}

describe("waitlist click kept through the sign-in", () => {
  it("is used once", () => {
    const s = store();
    rememberWaitlistClick(1_000, s);
    expect(takeWaitlistClick(61_000, s)).toBe(true);
    expect(takeWaitlistClick(62_000, s)).toBe(false);
  });
  it("expires after 30 minutes and is false when there was no click", () => {
    const s = store();
    expect(takeWaitlistClick(1_000, s)).toBe(false);
    rememberWaitlistClick(1_000, s);
    expect(takeWaitlistClick(1_000 + 30 * 60_000, s)).toBe(false);
  });
  it("works without browser storage", () => {
    expect(() => rememberWaitlistClick(1, null)).not.toThrow();
    expect(takeWaitlistClick(2, null)).toBe(false);
  });
});
