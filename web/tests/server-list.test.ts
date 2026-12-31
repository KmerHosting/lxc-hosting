import { describe, expect, test } from "bun:test";
import { isDeploying, serverList } from "../src/lib/server-list";

describe("server list", () => {
  test("a server that was just paid is listed first and has no page yet", () => {
    const servers = serverList({ instances: [{ id: "a", status: "running" }], pending: [{ id: "b", status: "deploying" }] });
    expect(servers.map((server) => [server.id, Boolean(server.pending)])).toEqual([["b", true], ["a", false]]);
    expect(isDeploying(servers)).toBe(true);
  });
  test("nothing to wait for", () => {
    expect(serverList(null)).toEqual([]);
    expect(isDeploying(serverList({ instances: [{ id: "a", status: "running" }] }))).toBe(false);
  });
});
