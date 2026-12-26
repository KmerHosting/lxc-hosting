import { expect, test } from "bun:test";
import { regionLabel } from "../src/lib/region";

test("shows customers the region name, not its internal code", () => {
  expect(regionLabel("FR")).toBe("France, Europe");
  expect(regionLabel("fr")).toBe("France, Europe");
  expect(regionLabel("US-NYC")).toBe("US-NYC");
  expect(regionLabel(null)).toBe("");
});

test("shows the place of the server's own host, wherever it is", () => {
  expect(regionLabel("FR", "FR", "EU")).toBe("France, Europe");
  expect(regionLabel("FR", "CA", "NA")).toBe("Canada, North America");
  expect(regionLabel("FR", "SG", "AS")).toBe("Singapore, Asia");
  expect(regionLabel("FR", "CM", "AF")).toBe("Cameroon, Africa");
  expect(regionLabel("FR", "CM")).toBe("Cameroon");
});
