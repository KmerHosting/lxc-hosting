// The server fallback page (renderErrorPage) is rendered by Rust: see server/src/pages.rs tests.
import { describe, expect, test } from "bun:test";
import { errorStatus, httpStatusPhrase } from "../src/lib/http-status";

describe("http status phrases", () => {
  test("official reason phrases", () => {
    expect(httpStatusPhrase(400)).toBe("Bad Request");
    expect(httpStatusPhrase(401)).toBe("Unauthorized");
    expect(httpStatusPhrase(403)).toBe("Forbidden");
    expect(httpStatusPhrase(404)).toBe("Not Found");
    expect(httpStatusPhrase(405)).toBe("Method Not Allowed");
    expect(httpStatusPhrase(408)).toBe("Request Timeout");
    expect(httpStatusPhrase(429)).toBe("Too Many Requests");
    expect(httpStatusPhrase(500)).toBe("Internal Server Error");
    expect(httpStatusPhrase(502)).toBe("Bad Gateway");
    expect(httpStatusPhrase(503)).toBe("Service Unavailable");
    expect(httpStatusPhrase(504)).toBe("Gateway Timeout");
  });

  test("unknown code falls back to Error", () => {
    expect(httpStatusPhrase(599)).toBe("Error");
  });

  test("errorStatus reads status or statusCode", () => {
    expect(errorStatus({ statusCode: 403 })).toBe(403);
    expect(errorStatus({ status: 502 })).toBe(502);
    expect(errorStatus(new Error("x"))).toBeNull();
    expect(errorStatus({ status: 200 })).toBeNull();
  });
});
