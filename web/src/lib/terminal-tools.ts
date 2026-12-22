// Helpers for the web terminal toolbar: copy the whole output and save a PNG screenshot.
// They read xterm.js buffers through a minimal structural type, so they can be tested
// without a browser.

export const terminalTheme = {
  background: "#262626",
  foreground: "#f7f7f7",
  cursor: "#f7f7f7",
  cursorAccent: "#262626",
  selectionBackground: "#666666",
  black: "#262626",
  brightBlack: "#666666",
  green: "#0e8420",
  brightGreen: "#4caf50",
  blue: "#0066cc",
  brightBlue: "#4c9aff",
};

export type TerminalTheme = typeof terminalTheme;

export const lightTerminalTheme: TerminalTheme = {
  background: "#ffffff",
  foreground: "#161616",
  cursor: "#161616",
  cursorAccent: "#ffffff",
  selectionBackground: "#c6c6c6",
  black: "#161616",
  brightBlack: "#6f6f6f",
  green: "#0e6027",
  brightGreen: "#198038",
  blue: "#0043ce",
  brightBlue: "#0f62fe",
};

// The same monospace font as the rest of the portal (the stylesheet applies it to xterm).
export const terminalFont = { family: "'Roboto Mono', ui-monospace, Consolas, monospace", size: 14, lineHeight: 1.2 };

/** Splits typed or pasted input into messages small enough for the terminal gateway. */
export function inputChunks(data: string, size = 2048): string[] {
  const chunks: string[] = [];
  for (let start = 0; start < data.length; ) {
    let end = Math.min(data.length, start + size);
    // Never cut an emoji (a surrogate pair) in half.
    const last = data.charCodeAt(end - 1);
    if (end < data.length && last >= 0xd800 && last <= 0xdbff) end += 1;
    chunks.push(data.slice(start, end));
    start = end;
  }
  return chunks;
}

type Cell = {
  getChars(): string;
  getWidth(): number;
  getFgColor(): number;
  getBgColor(): number;
  isFgRGB(): boolean;
  isFgPalette(): boolean;
  isBgRGB(): boolean;
  isBgPalette(): boolean;
  isBold(): number;
  isItalic(): number;
  isDim(): number;
  isInverse(): number;
};

type Line = {
  length: number;
  isWrapped?: boolean;
  translateToString(trimRight?: boolean): string;
  getCell(x: number): Cell | undefined;
};

export type TerminalBuffer = {
  length: number;
  viewportY: number;
  getLine(y: number): Line | undefined;
};

/** Every line of the buffer (scrollback included), without trailing blank lines. */
export function bufferText(buffer: TerminalBuffer): string {
  const lines: string[] = [];
  for (let y = 0; y < buffer.length; y++) {
    const line = buffer.getLine(y);
    // A long line wrapped by the screen width is one line again when copied.
    const text = line?.translateToString(!buffer.getLine(y + 1)?.isWrapped) ?? "";
    if (line?.isWrapped && lines.length) lines[lines.length - 1] += text;
    else lines.push(text);
  }
  while (lines.length && !lines[lines.length - 1].trim()) lines.pop();
  return lines.join("\n");
}

// xterm.js default ANSI colours, with the overrides of our theme.
const ansi16 = (theme: TerminalTheme) => [
  theme.black, "#cc0000", theme.green, "#c4a000", theme.blue, "#75507b", "#06989a", "#d3d7cf",
  theme.brightBlack, "#ef2929", theme.brightGreen, "#fce94f", theme.brightBlue, "#ad7fa8", "#34e2e2", "#eeeeec",
];

/** CSS colour of a 256-colour palette index. */
export function paletteColor(index: number, theme: TerminalTheme = terminalTheme): string {
  if (index < 16) return ansi16(theme)[index];
  const hex = (value: number) => value.toString(16).padStart(2, "0");
  if (index < 232) {
    const steps = [0, 95, 135, 175, 215, 255];
    const n = index - 16;
    return `#${hex(steps[Math.floor(n / 36)])}${hex(steps[Math.floor(n / 6) % 6])}${hex(steps[n % 6])}`;
  }
  const gray = 8 + (index - 232) * 10;
  return `#${hex(gray)}${hex(gray)}${hex(gray)}`;
}

function rgb(value: number): string {
  return `#${value.toString(16).padStart(6, "0")}`;
}

/** Draws the visible part of the terminal, with its colours, and returns a PNG blob. */
export async function screenshotPng(
  buffer: TerminalBuffer,
  cols: number,
  rows: number,
  theme: TerminalTheme = terminalTheme,
  fontSize: number = terminalFont.size,
): Promise<Blob> {
  const scale = Math.max(2, window.devicePixelRatio || 1);
  const padding = 16;
  const canvas = document.createElement("canvas");
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Canvas is not available.");
  const font = (bold: boolean, italic: boolean) =>
    `${italic ? "italic " : ""}${bold ? "bold " : ""}${fontSize}px ${terminalFont.family}`;
  context.font = font(false, false);
  const cellWidth = context.measureText("M").width;
  const cellHeight = Math.ceil(fontSize * terminalFont.lineHeight);

  canvas.width = Math.ceil((cols * cellWidth + padding * 2) * scale);
  canvas.height = Math.ceil((rows * cellHeight + padding * 2) * scale);
  context.scale(scale, scale);
  context.fillStyle = theme.background;
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.textBaseline = "top";

  for (let row = 0; row < rows; row++) {
    const line = buffer.getLine(buffer.viewportY + row);
    if (!line) continue;
    const y = padding + row * cellHeight;
    for (let x = 0; x < Math.min(cols, line.length); x++) {
      const cell = line.getCell(x);
      if (!cell || cell.getWidth() === 0) continue;
      let fg = cell.isFgRGB() ? rgb(cell.getFgColor()) : cell.isFgPalette() ? paletteColor(cell.getFgColor(), theme) : theme.foreground;
      let bg = cell.isBgRGB() ? rgb(cell.getBgColor()) : cell.isBgPalette() ? paletteColor(cell.getBgColor(), theme) : null;
      if (cell.isInverse()) [fg, bg] = [bg ?? theme.background, fg];
      const left = padding + x * cellWidth;
      if (bg) {
        context.fillStyle = bg;
        // Whole pixels, slightly overlapping, so adjacent backgrounds leave no seam.
        context.fillRect(Math.floor(left), y, Math.ceil(cellWidth * cell.getWidth()) + 1, cellHeight);
      }
      const chars = cell.getChars();
      if (!chars || chars === " ") continue;
      context.globalAlpha = cell.isDim() ? 0.6 : 1;
      context.font = font(Boolean(cell.isBold()), Boolean(cell.isItalic()));
      context.fillStyle = fg;
      context.fillText(chars, left, y + (cellHeight - fontSize) / 2);
    }
  }
  context.globalAlpha = 1;

  return await new Promise<Blob>((resolve, reject) =>
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("Unable to create the image."))), "image/png"),
  );
}

/** Copies text, with a fallback for browsers without the async clipboard API. */
export async function copyText(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text);
    return;
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  const ok = document.execCommand("copy");
  area.remove();
  if (!ok) throw new Error("Copy failed.");
}

/** Starts a download of the blob under the given file name. */
export function downloadBlob(blob: Blob, fileName: string): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = fileName;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export type SessionEndText = "sessionEnded" | "sessionReplaced" | "sessionTimeout" | "sessionLost";

/** The message for a closed terminal, from the reason the gateway gives (none when the connection dropped). */
export function sessionEndText(reason: string): SessionEndText {
  if (reason === "replaced") return "sessionReplaced";
  if (reason === "idle-timeout" || reason === "session-timeout") return "sessionTimeout";
  return reason ? "sessionEnded" : "sessionLost";
}
