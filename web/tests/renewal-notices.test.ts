import { expect, test } from "bun:test";
import { renewalWarningDays } from "../src/lib/renewal-window";

// The source-reading checks of tests/renewal-notices live in server/tests/source_contracts.rs.
test("a renewal warning never reaches further ahead than the billing period allows", () => {
  expect(renewalWarningDays(1)).toBe(7);
  expect(renewalWarningDays(2)).toBe(7);
  expect(renewalWarningDays(3)).toBe(30);
  expect(renewalWarningDays(12)).toBe(30);
  expect(renewalWarningDays(undefined)).toBe(7);
  expect(renewalWarningDays(null)).toBe(7);
});
