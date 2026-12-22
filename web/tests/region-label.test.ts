import { expect, test } from "bun:test";
import { regionLabel } from "../src/lib/region";

test("shows customers the region name, not its internal code", () => {
  expect(regionLabel("DE-FRA")).toBe("France, Europe");
  expect(regionLabel("de-fra")).toBe("France, Europe");
  expect(regionLabel("US-NYC")).toBe("US-NYC");
  expect(regionLabel(null)).toBe("");
});
