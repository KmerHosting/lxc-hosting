import { describe, expect, it } from "bun:test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { APP_CATALOG, FREE_VPS_RESOURCES, appFit } from "../src/data/apps";
import { FREE_VPS_PROBLEMS, freeVpsProblem, validSshKey } from "../src/lib/free-vps-form";
import { pickHost, type HostInfo } from "../src/lib/hosts";
import { flagUrl } from "../src/lib/region";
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
    expect([FREE_VPS_EN.stepServer, FREE_VPS_EN.stepSend, FREE_VPS_EN.send]).toEqual(["Server", "Review and send", "Send for activation"]);
  });
});

describe("refusals", () => {
  it("has its own text for every code of the server", () => {
    const codes = [
      "free_vps_already_used", "free_vps_request_pending", "free_vps_rate_limited", "free_vps_closed", "free_vps_sold_out", "host_unavailable", "acceptable_use_required",
      "invitation_required", "invitation_expired",
      "app_not_available", "app_domain_required", "app_domain_not_ready", "invalid_request",
    ];
    for (const code of codes) {
      expect(FREE_VPS_PROBLEMS[code]).toBeDefined();
      expect(freeVpsProblem(code).text(FREE_VPS_EN, HOSTS_EN)).not.toBe(HOSTS_EN.errGeneric);
    }
  });
  it("explains anything unknown", () => {
    for (const code of ["", "constructor"]) expect(freeVpsProblem(code).text(FREE_VPS_EN, HOSTS_EN)).toBe(HOSTS_EN.errGeneric);
  });
});

describe("SSH key", () => {
  it("is optional, and one line", () => {
    for (const key of ["", "ssh-ed25519 AAAA me\n"]) expect(validSshKey(key)).toBe(true);
    for (const key of ["ssh-ed25519 AAAA\nssh-ed25519 BBBB", "x".repeat(2001)]) expect(validSshKey(key)).toBe(false);
  });
});

describe("server and apps", () => {
  it("has no server of its own: the default comes from the admin console", () => {
    const steps = readFileSync(new URL("../src/components/FreeVpsSteps.tsx", import.meta.url), "utf8");
    expect(steps).not.toMatch(/host77|kmerhosting-server-1/);
    const host = (id: string, isDefault: boolean, fits = true): HostInfo => ({ id, name: id, status: "recommended", isDefault, sortOrder: 1, plans: { free: { fits } } });
    expect(pickHost([host("a", false), host("b", true)], "free")?.id).toBe("b");
    expect(pickHost([host("a", false), host("b", true, false)], "free")?.id).toBe("a");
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
