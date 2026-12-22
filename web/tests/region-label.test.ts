import { expect, test } from "bun:test";
import { regionLabel } from "../src/lib/region";

test("shows customers the region name, not its internal code", () => {
  expect(regionLabel("DE-FRA")).toBe("France, Europe");
  expect(regionLabel("de-fra")).toBe("France, Europe");
  expect(regionLabel("US-NYC")).toBe("US-NYC");
  expect(regionLabel(null)).toBe("");
});

test("shows the place of the server's own host, wherever it is", () => {
  expect(regionLabel("DE-FRA", "FR", "EU")).toBe("France, Europe");
  expect(regionLabel("DE-FRA", "CA", "NA")).toBe("Canada, North America");
  expect(regionLabel("DE-FRA", "SG", "AS")).toBe("Singapore, Asia");
  expect(regionLabel("DE-FRA", "CM", "AF")).toBe("Cameroon, Africa");
  expect(regionLabel("DE-FRA", "CM")).toBe("Cameroon");
});
