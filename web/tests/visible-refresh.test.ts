import { describe, expect, test } from "bun:test";

import { nextSampleDelay, repeatWhileVisible } from "../src/lib/visible-refresh";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function fakePage(state: "visible" | "hidden") {
  const listeners = new Set<() => void>();
  return {
    visibilityState: state as DocumentVisibilityState,
    addEventListener: (_: string, listener: () => void) => void listeners.add(listener),
    removeEventListener: (_: string, listener: () => void) => void listeners.delete(listener),
    show(next: "visible" | "hidden") {
      this.visibilityState = next;
      for (const listener of listeners) listener();
    },
    listeners,
  };
}

describe("nextSampleDelay", () => {
  const now = Date.parse("2026-12-25T12:00:00.000Z");
  test("waits for the next sample", () => {
    expect(nextSampleDelay("2026-12-25T11:58:00.000Z", now)).toBe(3 * 60_000 + 15_000);
  });
  test("tries every minute when the sample is late or unknown", () => {
    expect(nextSampleDelay("2026-12-25T10:00:00.000Z", now)).toBe(60_000);
    expect(nextSampleDelay(undefined, now)).toBe(60_000);
    expect(nextSampleDelay("nope", now)).toBe(60_000);
  });
  test("never waits longer than one sample when the visitor's clock is wrong", () => {
    expect(nextSampleDelay("2026-12-25T18:00:00.000Z", now)).toBe(5 * 60_000 + 15_000);
  });
});

describe("repeatWhileVisible", () => {
  test("repeats while visible, stops when hidden, catches up when shown", async () => {
    const page = fakePage("visible");
    let runs = 0;
    const stop = repeatWhileVisible(async () => void (runs += 1), () => 20, page as unknown as Document);
    await wait(110);
    expect(runs).toBeGreaterThanOrEqual(2);
    page.show("hidden");
    const hidden = runs;
    await wait(80);
    expect(runs).toBe(hidden);
    page.show("visible");
    await wait(10);
    expect(runs).toBe(hidden + 1);
    stop();
    const stopped = runs;
    await wait(60);
    expect(runs).toBe(stopped);
    expect(page.listeners.size).toBe(0);
  });
  test("goes on after a failed run", async () => {
    const page = fakePage("visible");
    let runs = 0;
    const stop = repeatWhileVisible(async () => { runs += 1; throw new Error("offline"); }, () => 10, page as unknown as Document);
    await wait(80);
    stop();
    expect(runs).toBeGreaterThanOrEqual(2);
  });
});
