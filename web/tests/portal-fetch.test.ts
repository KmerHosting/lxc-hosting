import { describe, expect, test } from "bun:test";
import { repeatOf } from "../src/lib/portal-fetch";

const ID = "00000000-0000-4000-8000-000000000001";
const post = (url: string, body: unknown, method = "POST") => repeatOf(url, { method, body: JSON.stringify(body) });

describe("what the portal may send twice", () => {
  test("reads", () => expect(repeatOf(`/api/instances/${ID}/metrics?range=24h`)).toBe("read"));
  test("orders only with their key", () => {
    expect(post("/api/orders", { idempotencyKey: ID })).toBe("write");
    expect(post("/api/orders", {})).toBe("never");
    expect(post("/api/databases", { idempotencyKey: ID })).toBe("write");
  });
  test("start and stop, never a restart", () => {
    expect(post(`/api/instances/${ID}/actions`, { action: "start" })).toBe("write");
    expect(post(`/api/instances/${ID}/actions`, { action: "restart" })).toBe("never");
  });
  test("joining and leaving the waitlist", () => {
    expect(post("/api/free-vps/waitlist", { locale: "fr" })).toBe("write");
    expect(repeatOf("/api/free-vps/waitlist", { method: "DELETE" })).toBe("write");
  });
  test("never what the server would do again", () => {
    for (const path of ["storage-addon", "upgrade", "reinstall", "snapshots", "retry-provisioning", "apps", "ssh-keys", "domains"]) {
      expect(post(`/api/instances/${ID}/${path}`, { idempotencyKey: ID })).toBe("never");
    }
    expect(repeatOf("/api/free-vps/requests", { method: "POST", body: new FormData() })).toBe("never");
  });
});
