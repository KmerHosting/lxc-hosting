import { describe, expect, test } from "bun:test";
import { freeVpsRequestState } from "../src/lib/free-vps-request";

describe("Free VPS request state", () => {
  test("follows the request until it is approved", () => {
    expect(freeVpsRequestState({ status: "pending" })).toBe("pending");
    expect(freeVpsRequestState({ status: "rejected" })).toBe("rejected");
  });
  test("follows the server once approved", () => {
    expect(freeVpsRequestState({ status: "approved", instanceStatus: null })).toBe("creating");
    expect(freeVpsRequestState({ status: "approved", instanceStatus: "provisioning" })).toBe("creating");
    expect(freeVpsRequestState({ status: "approved", instanceStatus: "running" })).toBe("ready");
    expect(freeVpsRequestState({ status: "approved", instanceStatus: "stopped" })).toBe("ready");
    expect(freeVpsRequestState({ status: "approved", instanceStatus: "suspended" })).toBe("suspended");
  });
});
