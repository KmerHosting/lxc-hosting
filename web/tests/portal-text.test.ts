import { describe, expect, test } from "bun:test";
import { readFileSync, readdirSync } from "node:fs";
import { APP_CATALOG } from "../src/data/apps";
import { distributions, supportLabel } from "../src/data/plans";
import { LOCALES } from "../src/lib/locales";

const source = new URL("../src/", import.meta.url);
const codes = LOCALES.map((item) => item.code).filter((code) => code !== "en");
const overlay = (code: string) => JSON.parse(readFileSync(new URL(`lxc-overlay/${code}.json`, source), "utf8")) as Record<string, Record<string, string>>;
const placeholders = (text: string) => (text.match(/\{\{\w+\}\}/g) ?? []).sort().join();

/** Every English text passed directly to say() in the pages and components. */
const used = new Set<string>();
for (const file of readdirSync(source, { recursive: true }) as string[]) {
  if (!/\.tsx?$/.test(file)) continue;
  for (const match of readFileSync(new URL(file, source), "utf8").matchAll(/\bsay\(\s*("(?:[^"\\]|\\.)*")/g)) used.add(JSON.parse(match[1]));
}
for (const item of distributions) for (const text of [item.description, supportLabel(item.support), ...item.useCases]) used.add(text);
for (const app of APP_CATALOG) for (const text of [app.description, ...(app.notes ?? [])]) used.add(text);
const comparison = readFileSync(new URL("pages/lxc-vs-kvm.tsx", source), "utf8").split("const rows")[1].split("];")[0];
for (const match of comparison.matchAll(/"([^"]+)"/g)) used.add(match[1]);
// The full list also holds the texts that reach say() through a variable.
// StackRails holds its own French and Chinese texts, so those three files are shorter.
const all = (code: string) => [...new Set([...used, ...Object.keys(overlay(["fr", "zh-Hans", "zh-Hant"].includes(code) ? "fr" : "es").text)])];

describe("portal texts", () => {
  test("the pages use say()", () => expect(used.size).toBeGreaterThan(100));

  for (const code of codes) {
    test(`${code} has every text`, () => {
      const text = overlay(code).text;
      expect(all(code).filter((key) => !text[key])).toEqual([]);
      expect(all(code).filter((key) => placeholders(text[key]) !== placeholders(key))).toEqual([]);
    });
  }

  test("every text the server sends about a problem is translated", () => {
    const rust = readFileSync(new URL("../server/src/customer_text.rs", new URL("../", import.meta.url)), "utf8");
    const sent = [...rust.matchAll(/pub const \w+: &str =\s*"([^"]+)";/g)].map((match) => match[1]);
    expect(sent.length).toBeGreaterThan(10);
    for (const code of codes) expect({ code, missing: sent.filter((key) => !overlay(code).text[key]) }).toEqual({ code, missing: [] });
  });

  test("snapshot stays an English word", () => {
    const translated = /instantané|instantâneo|istantanea|migawk|anlık görüntü|снимок(?! экрана)|снимк|снапшот|快照|スナップショット|스냅샷/i;
    for (const code of codes) {
      const values = Object.values(overlay(code)).flatMap((section) => Object.values(section));
      expect({ code, texts: values.filter((value) => translated.test(value)) }).toEqual({ code, texts: [] });
    }
  });
});
