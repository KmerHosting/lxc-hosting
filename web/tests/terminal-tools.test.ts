import { expect, test } from "bun:test";
import { bufferText, inputChunks, paletteColor, sessionEndText } from "../src/lib/terminal-tools";

function fakeBuffer(lines: string[]) {
  return {
    length: lines.length,
    viewportY: 0,
    getLine: (y: number) => {
      const text = lines[y];
      if (text === undefined) return undefined;
      return { length: text.length, translateToString: (trim?: boolean) => (trim ? text.replace(/\s+$/, "") : text), getCell: () => undefined };
    },
  };
}

test("copies the whole buffer, scrollback included, without trailing blank lines", () => {
  const buffer = fakeBuffer(["root@vps:~# ls   ", "bin  etc  var", "root@vps:~# ", "", "   "]);
  expect(bufferText(buffer)).toBe("root@vps:~# ls\nbin  etc  var\nroot@vps:~#");
  expect(bufferText(fakeBuffer(["", " "]))).toBe("");
});

test("maps 256-colour palette indexes to CSS colours", () => {
  expect(paletteColor(1)).toBe("#cc0000");
  expect(paletteColor(2)).toBe("#0e8420");
  expect(paletteColor(196)).toBe("#ff0000");
  expect(paletteColor(16)).toBe("#000000");
  expect(paletteColor(244)).toBe("#808080");
});

test("a large paste is split without losing or cutting characters", () => {
  const text = `${"a".repeat(2047)}😀${"b".repeat(5000)}`;
  const chunks = inputChunks(text);
  expect(chunks.join("")).toBe(text);
  expect(chunks[0].endsWith("😀")).toBe(true);
  expect(chunks.every((chunk) => chunk.length <= 2049)).toBe(true);
  expect(inputChunks("ls\r")).toEqual(["ls\r"]);
});

test("a closed terminal says why", () => {
  expect(sessionEndText("replaced")).toBe("sessionReplaced");
  expect(sessionEndText("idle-timeout")).toBe("sessionTimeout");
  expect(sessionEndText("session-timeout")).toBe("sessionTimeout");
  expect(sessionEndText("shell-exited")).toBe("sessionEnded");
  expect(sessionEndText("")).toBe("sessionLost");
});
