import { describe, expect, it } from "bun:test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { APP_CATALOG, FREE_VPS_RESOURCES, appFit } from "../src/data/apps";
import { FREE_VPS_PROBLEMS, freeVpsProblem, validSshKey } from "../src/lib/free-vps-form";
import { hostsFor, pickHost, type HostInfo } from "../src/lib/hosts";
import { flagUrl } from "../src/lib/region";
import { MAX_SCREENSHOT_BYTES, drawingScale, fitImage, imageType, isSameScreenshot } from "../src/lib/screenshots";
import { FREE_VPS_SIGN_IN_URL } from "../src/lib/waitlist-intent";
import { FREE_VPS_EN } from "../src/lxc-free-vps-i18n";
import { HOSTS_EN } from "../src/lxc-hosts-i18n";
import { MISC_EN } from "../src/lxc-misc-i18n";

const placeholders = (text: string) => (text.match(/\{\{\w+\}\}/g) ?? []).sort().join();

describe("texts of the steps", () => {
  const dir = new URL("../src/lxc-overlay/", import.meta.url);
  const files = readdirSync(dir).filter((f) => f.endsWith(".json"));
  it("exist in 25 languages besides English", () => expect(files.length).toBe(25));
  for (const file of files) {
    it(`${file} translates every text`, () => {
      const data = JSON.parse(readFileSync(new URL(file, dir), "utf8"));
      for (const [key, english] of Object.entries(FREE_VPS_EN)) {
        expect(typeof data.freeVps?.[key]).toBe("string");
        expect(placeholders(data.freeVps[key])).toBe(placeholders(english));
        // Short words such as "Server" are the same in some languages.
        if (english.length > 25) expect(data.freeVps[key]).not.toBe(english);
      }
      for (const key of ["freeVpsAlready", "freeVpsAlreadyText", "freeVpsSshKeyHelp"] as const) {
        expect(typeof data.misc[key]).toBe("string");
        expect(placeholders(data.misc[key])).toBe(placeholders(MISC_EN[key]));
      }
    });
  }
  it("keeps the names used in the documentation", () => {
    expect([FREE_VPS_EN.stepServer, FREE_VPS_EN.stepShare, FREE_VPS_EN.send]).toEqual(["Server", "Share and send", "Send for activation"]);
  });
});

describe("refusals", () => {
  it("has its own text for every code of the server", () => {
    const codes = [
      "free_vps_already_used", "free_vps_request_pending", "free_vps_rate_limited", "free_vps_closed", "free_vps_sold_out", "host_unavailable", "acceptable_use_required",
      "invitation_required", "invitation_expired", "screenshots_required", "screenshot_invalid", "screenshots_identical", "screenshot_upload_failed",
      "app_not_available", "app_domain_required", "app_domain_not_ready", "invalid_request",
    ];
    for (const code of codes) {
      expect(FREE_VPS_PROBLEMS[code]).toBeDefined();
      expect(freeVpsProblem(code, 400).text(FREE_VPS_EN, HOSTS_EN)).not.toBe(HOSTS_EN.errGeneric);
    }
  });
  it("explains an upload that got no answer, and anything unknown", () => {
    expect(freeVpsProblem("", 0).text(FREE_VPS_EN, HOSTS_EN)).toBe(FREE_VPS_EN.errUpload);
    expect(freeVpsProblem("", 413).text(FREE_VPS_EN, HOSTS_EN)).toBe(FREE_VPS_EN.errUpload);
    expect(freeVpsProblem("constructor", 500).text(FREE_VPS_EN, HOSTS_EN)).toBe(HOSTS_EN.errGeneric);
  });
});

describe("SSH key", () => {
  it("is optional, and one line", () => {
    for (const key of ["", "ssh-ed25519 AAAA me\n"]) expect(validSshKey(key)).toBe(true);
    for (const key of ["ssh-ed25519 AAAA\nssh-ed25519 BBBB", "x".repeat(2001)]) expect(validSshKey(key)).toBe(false);
  });
});

describe("server and apps", () => {
  const host = (id: string, isDefault: boolean, fits = true) => ({ id, name: id, status: "recommended", isDefault, sortOrder: 1, plans: { free: { fits } } }) as unknown as HostInfo;
  it("puts the preferred server first and selects it while it has room", () => {
    const list = hostsFor([host("host77", true), host("kmerhosting-server-1", false)], "kmerhosting-server-1")!;
    expect(list.map((h) => h.id)).toEqual(["kmerhosting-server-1", "host77"]);
    expect(pickHost(list, "free", "kmerhosting-server-1")?.id).toBe("kmerhosting-server-1");
    expect(pickHost([host("kmerhosting-server-1", false, false), host("host77", true)], "free", "kmerhosting-server-1")?.id).toBe("host77");
  });
  it("leaves the paid order's list alone", () => {
    const list = [host("host77", true), host("kmerhosting-server-1", false)];
    expect(hostsFor(list)).toEqual(list);
    expect(hostsFor(list, "gone")).toEqual(list);
  });
  it("offers only the apps that fit", () => {
    const fitting = APP_CATALOG.filter((app) => appFit(app, FREE_VPS_RESOURCES) !== "blocked").map((app) => app.slug);
    expect(fitting.sort()).toEqual(["balai", "classeur", "freshrss", "memos", "vaultwarden", "vikunja"]);
  });
  it("has a flag file, or none", () => {
    expect(existsSync(new URL(`../public${flagUrl("fr")}`, import.meta.url))).toBe(true);
    expect(flagUrl("ZZ")).toBeNull();
    expect(flagUrl(null)).toBeNull();
  });
  it("signs in on the Dashboard page that leads back here", () => expect(FREE_VPS_SIGN_IN_URL).toEndWith("/?view=free-vps"));
});

describe("screenshots", () => {
  it("knows an image by its bytes, not by its name", () => {
    const bytes = (text: string) => Uint8Array.from(text, (c) => c.charCodeAt(0));
    expect(imageType(bytes("\x89PNG\r\n\x1a\n"))).toBe("image/png");
    expect(imageType(bytes("\xff\xd8\xff\xe0"))).toBe("image/jpeg");
    expect(imageType(bytes("RIFF0000WEBPVP8 "))).toBe("image/webp");
    expect(imageType(bytes("GIF89a"))).toBeNull();
    expect(imageType(bytes("<svg>"))).toBeNull();
    expect(imageType(new Uint8Array())).toBeNull();
  });
  it("keeps the size of a normal screenshot and shrinks a huge one", () => {
    expect(drawingScale(1290, 2796)).toBe(1);
    expect(drawingScale(8000, 6000)).toBeLessThan(1);
  });
  const encoder = (size: (type: string, scale: number) => number) => {
    const calls: { type: string; scale: number }[] = [];
    const encode = async (type: "image/png" | "image/jpeg", scale: number) => {
      calls.push({ type, scale });
      return { size: size(type, scale), type } as unknown as Blob;
    };
    return { calls, encode };
  };
  it("prefers PNG, then JPEG, then a smaller picture", async () => {
    const small = encoder(() => 1000);
    expect((await fitImage(small.encode, 1))?.type).toBe("image/png");
    expect(small.calls).toHaveLength(1);
    const photo = encoder((type, scale) => (type === "image/png" ? 9e6 : 6e5 * scale));
    const result = await fitImage(photo.encode, 1);
    expect(result!.type).toBe("image/jpeg");
    expect(result!.size).toBeLessThanOrEqual(MAX_SCREENSHOT_BYTES);
    expect(photo.calls.findIndex((c) => c.type === "image/jpeg")).toBeLessThan(photo.calls.findIndex((c) => c.scale < 1));
  });
  it("gives up when nothing fits", async () => expect(await fitImage(encoder(() => 9e9).encode, 1)).toBeNull());
  it("refuses the same file and the same picture under another name", () => {
    expect(isSameScreenshot({ sourceHash: "a", hash: "1" }, { sourceHash: "a", hash: "2" })).toBe(true);
    expect(isSameScreenshot({ sourceHash: "a", hash: "1" }, { sourceHash: "b", hash: "1" })).toBe(true);
    expect(isSameScreenshot({ sourceHash: "a", hash: "1" }, { sourceHash: "b", hash: "2" })).toBe(false);
  });
});
