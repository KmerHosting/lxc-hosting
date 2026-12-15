// Regenerates src/winansi.rs: the WinAnsi code points pdf-lib 1.17.1 can encode with the standard
// Helvetica fonts, their widths and the kerning pairs, so the Rust invoice PDF lays text out like
// the TypeScript one (src/lib/server/billing-pdf.ts).
//   bun add pdf-lib@1.17.1 && bun scripts/dump-pdf-metrics.ts > src/winansi.rs && cargo fmt
import { PDFDocument, StandardFonts } from "pdf-lib";

const pdf = await PDFDocument.create();
const regular = await pdf.embedFont(StandardFonts.Helvetica);
const bold = await pdf.embedFont(StandardFonts.HelveticaBold);

const rows: [number, number, number, number][] = [];
for (let cp = 0; cp < 0x2200; cp++) {
  const ch = String.fromCodePoint(cp);
  let byte: number;
  try {
    // encodeText returns a hex string object such as <41>.
    byte = parseInt(regular.encodeText(ch).toString().replace(/[<>]/g, ""), 16);
  } catch {
    continue;
  }
  rows.push([cp, byte, Math.round(regular.widthOfTextAtSize(ch, 1000)), Math.round(bold.widthOfTextAtSize(ch, 1000))]);
}

function kerning(font: typeof regular) {
  const width = (s: string) => font.widthOfTextAtSize(s, 1000);
  const pairs: [number, number, number][] = [];
  for (const [a] of rows)
    for (const [b] of rows) {
      const A = String.fromCodePoint(a);
      const B = String.fromCodePoint(b);
      const k = Math.round(width(A + B) - width(A) - width(B));
      if (k !== 0) pairs.push([a, b, k]);
    }
  return pairs;
}

const lines: string[] = [
  "//! Helvetica metrics generated from pdf-lib 1.17.1 (scripts/dump-pdf-metrics.ts), so text widths,",
  "//! right alignment and wrapping match the TypeScript documents.",
  "",
  "/// (code point, WinAnsi byte, Helvetica width, Helvetica-Bold width) per 1000 units, as pdf-lib 1.17 measures them.",
  "pub static WIN_ANSI: &[(u32, u8, u16, u16)] = &[",
  ...rows.map(([cp, byte, w, b]) => `    (${cp}, ${byte}, ${w}, ${b}),`),
  "];",
  "",
  "/// Kerning pairs (left, right, adjustment per 1000 units) of Helvetica.",
  "pub static KERN_REGULAR: &[(u32, u32, i16)] = &[",
  ...kerning(regular).map(([a, b, k]) => `    (${a}, ${b}, ${k}),`),
  "];",
  "",
  "/// Kerning pairs (left, right, adjustment per 1000 units) of Helvetica-Bold.",
  "pub static KERN_BOLD: &[(u32, u32, i16)] = &[",
  ...kerning(bold).map(([a, b, k]) => `    (${a}, ${b}, ${k}),`),
  "];",
];
console.log(lines.join("\n"));
