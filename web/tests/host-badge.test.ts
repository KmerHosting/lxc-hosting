import { expect, test } from "bun:test";
import { hostBadge, type HostInfo } from "../src/lib/hosts";

const host = (id: string, status: HostInfo["status"], fits: boolean, isDefault = false): HostInfo => ({ id, name: id, status, isDefault, sortOrder: 1, plans: { t2g: { fits } } });
const badges = (...hosts: HostInfo[]) => hosts.map((h) => hostBadge(hosts, h, "t2g"));

test("a full host is never recommended, and the one with room is", () => {
  expect(badges(host("a", "recommended", false, true), host("b", "high_demand", true))).toEqual(["full", "recommended"]);
  expect(badges(host("a", "recommended", true, true), host("b", "high_demand", true))).toEqual(["recommended", "high_demand"]);
  expect(badges(host("a", "recommended", false, true), host("b", "high_demand", false))).toEqual(["full", "full"]);
  expect(badges(host("a", "maintenance", true, true), host("b", "high_demand", true), host("c", "high_demand", true))).toEqual(["maintenance", "recommended", "high_demand"]);
});
