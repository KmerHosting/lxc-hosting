import { describe, expect, test } from "bun:test";
import { repeatOf } from "../src/lib/portal-fetch";

const KEY = "123e4567-e89b-12d3-a456-426614174000";
const post = (url: string, body: unknown, method = "POST") => repeatOf(url, { method, body: JSON.stringify(body) });

describe("what the portal may send twice", () => {
  test("reads", () => expect(repeatOf(`/api/instances/${KEY}/metrics?range=24h`)).toBe("read"));
  test("orders only with their key", () => {
    expect(post("/api/orders", { idempotencyKey: KEY })).toBe("write");
    expect(post("/api/orders", {})).toBe("never");
    expect(post("/api/databases", { idempotencyKey: KEY })).toBe("write");
  });
  test("start and stop, never a restart", () => {
    expect(post(`/api/instances/${KEY}/actions`, { action: "start" })).toBe("write");
    expect(post(`/api/instances/${KEY}/actions`, { action: "restart" })).toBe("never");
  });
  test("never what the server would do again", () => {
    for (const path of ["storage-addon", "upgrade", "reinstall", "snapshots", "retry-provisioning", "apps", "ssh-keys", "domains"]) {
      expect(post(`/api/instances/${KEY}/${path}`, { idempotencyKey: KEY })).toBe("never");
    }
    expect(repeatOf("/api/free-vps/requests", { method: "POST", body: new FormData() })).toBe("never");
  });
});
