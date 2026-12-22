//! KmerHosting invoice, receipt and credit-note PDF (src/lib/server/billing-pdf.ts and
//! billing-document-layout.ts). Same A4 layout, coordinates, fonts (standard Helvetica, WinAnsi),
//! colours, texts and QR payload as the pdf-lib version; the file is written by a small PDF writer.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::LazyLock;

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::winansi::{KERN_BOLD, KERN_REGULAR, WIN_ANSI};

const PAGE: (f64, f64) = (595.28, 841.89);
const LEFT: f64 = 48.0;
const RIGHT: f64 = PAGE.0 - 48.0;
pub const KMERHOSTING_VERIFY_URL: &str = "https://kmerhosting.com/verify-invoice";
pub const KMERHOSTING_ADDRESS: [&str; 2] = ["P.O. Box 19901, Bastos", "Yaoundé, Cameroon"];
static LOGO_PNG: &[u8] = include_bytes!("../assets/logo-stacked-blue.png");

struct Metrics {
    glyphs: HashMap<char, (u8, u16, u16)>,
    kern_regular: HashMap<(char, char), i16>,
    kern_bold: HashMap<(char, char), i16>,
}

static METRICS: LazyLock<Metrics> = LazyLock::new(|| {
    let ch = |cp: u32| char::from_u32(cp).expect("code point");
    Metrics {
        glyphs: WIN_ANSI.iter().map(|(cp, byte, r, b)| (ch(*cp), (*byte, *r, *b))).collect(),
        kern_regular: KERN_REGULAR.iter().map(|(a, b, k)| ((ch(*a), ch(*b)), *k)).collect(),
        kern_bold: KERN_BOLD.iter().map(|(a, b, k)| ((ch(*a), ch(*b)), *k)).collect(),
    }
});

#[derive(Clone, Copy, PartialEq)]
enum Font {
    Regular,
    Bold,
}

type Rgb = (f64, f64, f64);
const INK: Rgb = (0.1, 0.12, 0.16);
const MUTED: Rgb = (0.42, 0.45, 0.5);
const HAIRLINE: Rgb = (0.88, 0.89, 0.91);
const BRAND: Rgb = (0.102, 0.451, 0.91);
const PAID_GREEN: Rgb = (0.07, 0.5, 0.25);
const SOFT_PANEL: Rgb = (0.973, 0.976, 0.984);

/// Standard PDF fonts only encode WinAnsi: anything else becomes "?".
fn safe(text: &str) -> String {
    text.chars().map(|c| if METRICS.glyphs.contains_key(&c) { c } else { '?' }).collect()
}

/// pdf-lib's `widthOfTextAtSize`: glyph widths plus kerning, scaled.
fn width(text: &str, size: f64, font: Font) -> f64 {
    let m = &*METRICS;
    let chars: Vec<char> = text.chars().collect();
    let mut total = 0.0;
    for (i, c) in chars.iter().enumerate() {
        let w = m.glyphs.get(c).map(|g| if font == Font::Bold { g.2 } else { g.1 }).unwrap_or(0);
        let kern =
            chars.get(i + 1).and_then(|n| if font == Font::Bold { m.kern_bold.get(&(*c, *n)) } else { m.kern_regular.get(&(*c, *n)) }).copied().unwrap_or(0);
        total += f64::from(w) + f64::from(kern);
    }
    total * size / 1000.0
}

fn wrap(value: &str, max_width: f64, size: f64, font: Font, max_lines: usize) -> Vec<String> {
    let clean = safe(value);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in clean.split_whitespace() {
        let next = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
        if width(&next, size, font) <= max_width {
            current = next;
        } else {
            if !current.is_empty() {
                lines.push(current);
            }
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        let last = &lines[max_lines - 1];
        // `.replace(/\s*\S*$/, "")`
        let without_word = last.trim_end_matches(|c: char| !c.is_whitespace());
        let trimmed = without_word.trim_end();
        lines[max_lines - 1] = format!("{trimmed}...");
    }
    lines
}

/// `toLocaleDateString("en-US", { year: "numeric", month: "long", day: "numeric", timeZone: "UTC" })`,
/// "Pending" for a missing or invalid date.
pub fn format_billing_date(value: Option<&str>) -> String {
    match value.and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok()) {
        Some(d) => d.with_timezone(&chrono::Utc).format("%B %-d, %Y").to_string(),
        None => "Pending".into(),
    }
}

fn grouped(value: f64) -> String {
    let fixed = format!("{value:.2}");
    let (int, frac) = fixed.split_once('.').unwrap_or((&fixed, "00"));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out}.{frac}")
}

pub fn format_billing_money(amount: f64, currency: &str) -> String {
    let upper = currency.to_uppercase();
    let usd = upper == "USD";
    format!(
        "{}{}{}{}",
        if amount < 0.0 { "-" } else { "" },
        if usd { "$" } else { "" },
        grouped(amount.abs()),
        if usd { String::new() } else { format!(" {upper}") }
    )
}

/// Documents issued from this moment name the servers' place as "France, Europe". Older invoices and
/// receipts keep the text they were issued with.
const FRANCE_LABEL_FROM: &str = "2026-12-23T00:00:00Z";

/// The customer-facing name of a region code on a document issued at `issued_at`.
pub fn region_label(code: Option<&str>, issued_at: Option<&str>) -> String {
    let value = code.unwrap_or("").trim();
    if value.is_empty() {
        return String::new();
    }
    if value.to_uppercase() != "DE-FRA" {
        return value.to_string();
    }
    let date = |v: &str| chrono::DateTime::parse_from_rfc3339(v).ok();
    let is_new = issued_at.and_then(date).zip(date(FRANCE_LABEL_FROM)).is_some_and(|(issued, from)| issued >= from);
    if is_new { "France, Europe".into() } else { "EU (Frankfurt)".into() }
}

fn compact_reference(value: &str) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() <= 20 {
        return value.to_string();
    }
    format!("{}...{}", String::from_utf16_lossy(&units[..8]), String::from_utf16_lossy(&units[units.len() - 8..]))
}

fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// The page content: text, lines and rectangles in PDF operators.
struct Canvas {
    ops: String,
}

impl Canvas {
    fn text(&mut self, value: &str, x: f64, y: f64, size: f64, font: Font, color: Rgb) {
        let clean = safe(value);
        let mut literal = String::new();
        let mut bytes = Vec::new();
        for c in clean.chars() {
            bytes.push(METRICS.glyphs.get(&c).map(|g| g.0).unwrap_or(b'?'));
        }
        for b in bytes {
            match b {
                b'(' | b')' | b'\\' => {
                    literal.push('\\');
                    literal.push(b as char);
                }
                0x20..=0x7e => literal.push(b as char),
                other => {
                    let _ = write!(literal, "\\{other:03o}");
                }
            }
        }
        let name = if font == Font::Bold { "F2" } else { "F1" };
        let _ = writeln!(
            self.ops,
            "BT\n{} {} {} rg\n/{name} {} Tf\n1 0 0 1 {} {} Tm\n({literal}) Tj\nET",
            num(color.0),
            num(color.1),
            num(color.2),
            num(size),
            num(x),
            num(y)
        );
    }
    fn text_right(&mut self, value: &str, right: f64, y: f64, size: f64, font: Font, color: Rgb) {
        let clean = safe(value);
        let w = width(&clean, size, font);
        self.text(&clean, right - w, y, size, font, color);
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: Rgb) {
        let _ = writeln!(self.ops, "{} {} {} rg\n{} {} {} {} re\nf", num(color.0), num(color.1), num(color.2), num(x), num(y), num(w), num(h));
    }
    fn rule(&mut self, y: f64, from: f64, to: f64, color: Rgb, thickness: f64) {
        let _ = writeln!(
            self.ops,
            "{} {} {} RG\n{} w\n{} {} m\n{} {} l\nS",
            num(color.0),
            num(color.1),
            num(color.2),
            num(thickness),
            num(from),
            num(y),
            num(to),
            num(y)
        );
    }
    fn image(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let _ = writeln!(self.ops, "q\n{} 0 0 {} {} {} cm\n/Im1 Do\nQ", num(w), num(h), num(x), num(y));
    }
}

pub struct BillingLine {
    pub description: String,
    pub detail: Option<String>,
    pub quantity: f64,
    pub amount: f64,
}

pub struct BillingDocument {
    pub kind: String,
    pub number: String,
    pub status: String,
    pub issued_at: Option<String>,
    pub currency: String,
    pub product: String,
    pub billed_to: Vec<Option<String>>,
    pub lines: Vec<BillingLine>,
    pub payment_method: Option<String>,
    pub sections: Vec<(String, Vec<(String, String)>)>,
    pub verify_id: String,
}

fn kind_title(kind: &str) -> &'static str {
    match kind {
        "receipt" => "Receipt",
        "credit_note" => "Credit note",
        _ => "Invoice",
    }
}

/// `drawBillingDocument`: the page operators and the document title/subject.
fn draw(input: &BillingDocument, logo_size: (f64, f64)) -> String {
    let mut page = Canvas { ops: String::new() };
    let title = kind_title(&input.kind);
    let currency_upper = input.currency.to_uppercase();
    let total: f64 = input.lines.iter().map(|l| l.amount).sum();
    let paid = input.kind != "invoice" || ["paid", "completed", "settled"].contains(&input.status.to_lowercase().as_str());
    let issued = format_billing_date(input.issued_at.as_deref());

    // ---- Header: title and product on the left, stacked logo on the right
    page.rect(0.0, PAGE.1 - 6.0, PAGE.0, 6.0, BRAND);
    page.text(title, LEFT, 762.0, 26.0, Font::Bold, INK);
    page.text(&input.product, LEFT, 742.0, 11.0, Font::Regular, MUTED);
    let logo_width = 64.0;
    let logo_height = logo_size.1 / logo_size.0 * logo_width;
    page.image(RIGHT - logo_width, 790.0 - logo_height + 14.0, logo_width, logo_height);

    // ---- Document facts
    let mut facts: Vec<(String, String)> = vec![
        (if input.kind == "credit_note" { "Credit note number".into() } else { format!("{title} number") }, input.number.clone()),
        ("Date of issue".into(), issued.clone()),
    ];
    if input.kind == "receipt" {
        facts.push(("Date paid".into(), issued.clone()));
    }
    if let Some(method) = input.payment_method.as_ref().filter(|m| !m.is_empty()) {
        facts.push(("Payment method".into(), method.clone()));
    }
    let mut y = 700.0;
    for (label, value) in &facts {
        page.text(label, LEFT, y, 9.0, Font::Regular, MUTED);
        page.text(value, LEFT + 110.0, y, 9.0, Font::Bold, INK);
        y -= 15.0;
    }

    // ---- From / Bill to
    y -= 16.0;
    let block_top = y;
    page.text("From", LEFT, block_top, 9.0, Font::Bold, INK);
    let from = ["KmerHosting", KMERHOSTING_ADDRESS[0], KMERHOSTING_ADDRESS[1], "billing@kmerhosting.com"];
    for (index, line) in from.iter().enumerate() {
        let (font, color) = if index == 0 { (Font::Bold, INK) } else { (Font::Regular, MUTED) };
        page.text(line, LEFT, block_top - 15.0 - index as f64 * 13.0, 9.0, font, color);
    }
    let bill_x = LEFT + 220.0;
    page.text("Billed to", bill_x, block_top, 9.0, Font::Bold, INK);
    let billed: Vec<String> = input.billed_to.iter().map(|l| l.as_deref().unwrap_or("").trim().to_string()).filter(|l| !l.is_empty()).take(6).collect();
    for (index, line) in billed.iter().enumerate() {
        let (font, color) = if index == 0 { (Font::Bold, INK) } else { (Font::Regular, MUTED) };
        let first = wrap(line, RIGHT - bill_x, 9.0, font, 1).into_iter().next().unwrap_or_default();
        page.text(&first, bill_x, block_top - 15.0 - index as f64 * 13.0, 9.0, font, color);
    }
    y = block_top - 15.0 - from.len().max(billed.len()) as f64 * 13.0 - 22.0;

    // ---- Headline amount
    let money = |v: f64| format_billing_money(v, &input.currency);
    let headline = if input.kind == "credit_note" {
        format!("{} {currency_upper} credited to your account on {issued}", money(total))
    } else if paid {
        format!("{} {currency_upper} paid on {issued}", money(total))
    } else {
        format!("{} {currency_upper} due", money(total))
    };
    page.text(&headline, LEFT, y, 16.0, Font::Bold, INK);
    if paid {
        let badge = if input.kind == "credit_note" { "Credited" } else { "Paid" };
        let badge_width = width(badge, 8.5, Font::Bold) + 14.0;
        page.rect(RIGHT - badge_width, y - 4.0, badge_width, 17.0, (0.9, 0.97, 0.92));
        page.text_right(badge, RIGHT - 7.0, y + 1.0, 8.5, Font::Bold, PAID_GREEN);
    }
    y -= 36.0;

    // ---- Line items
    let qty_right = RIGHT - 170.0;
    let unit_right = RIGHT - 80.0;
    page.text("Description", LEFT, y, 8.5, Font::Regular, MUTED);
    page.text_right("Qty", qty_right, y, 8.5, Font::Regular, MUTED);
    page.text_right("Unit price", unit_right, y, 8.5, Font::Regular, MUTED);
    page.text_right("Amount", RIGHT, y, 8.5, Font::Regular, MUTED);
    y -= 8.0;
    page.rule(y, LEFT, RIGHT, INK, 0.75);
    y -= 18.0;
    for line in &input.lines {
        let parts = wrap(&line.description, qty_right - LEFT - 40.0, 10.0, Font::Regular, 3);
        for (index, part) in parts.iter().enumerate() {
            page.text(part, LEFT, y - index as f64 * 13.0, 10.0, Font::Regular, INK);
        }
        page.text_right(&crate::util::js_number_string(line.quantity), qty_right, y, 10.0, Font::Regular, INK);
        page.text_right(&money(line.amount / line.quantity), unit_right, y, 10.0, Font::Regular, INK);
        page.text_right(&money(line.amount), RIGHT, y, 10.0, Font::Regular, INK);
        let mut row_bottom = y - (parts.len() as f64 - 1.0) * 13.0;
        if let Some(detail) = line.detail.as_ref().filter(|d| !d.is_empty()) {
            let details = wrap(detail, qty_right - LEFT - 40.0, 8.5, Font::Regular, 2);
            for (index, part) in details.iter().enumerate() {
                page.text(part, LEFT, row_bottom - 13.0 - index as f64 * 11.0, 8.5, Font::Regular, MUTED);
            }
            row_bottom -= 13.0 + (details.len() as f64 - 1.0) * 11.0;
        }
        y = row_bottom - 14.0;
        page.rule(y, LEFT, RIGHT, HAIRLINE, 0.75);
        y -= 18.0;
    }

    // ---- Totals
    let totals_left = RIGHT - 220.0;
    let mut totals = vec![("Subtotal", money(total), false), ("Total", money(total), false)];
    if input.kind == "credit_note" {
        totals.push(("Credited to account", money(total), true));
    } else if paid {
        totals.push(("Amount paid", money(total), true));
    } else {
        totals.push(("Amount due", money(total), true));
    }
    for (label, value, strong) in &totals {
        if *strong {
            page.rule(y + 11.0, totals_left, RIGHT, HAIRLINE, 0.75);
            y -= 4.0;
        }
        let (size, font, color) = if *strong { (10.0, Font::Bold, INK) } else { (9.5, Font::Regular, MUTED) };
        page.text(label, totals_left, y, size, font, color);
        page.text_right(value, RIGHT, y, if *strong { 10.5 } else { 9.5 }, if *strong { Font::Bold } else { Font::Regular }, INK);
        y -= 17.0;
    }

    // ---- Extra details (server, order references)
    for (section_title, fields) in &input.sections {
        if fields.is_empty() {
            continue;
        }
        y -= 14.0;
        page.text(section_title, LEFT, y, 9.0, Font::Bold, INK);
        y -= 10.0;
        let rows = fields.len().div_ceil(2);
        let panel_height = rows as f64 * 30.0 + 10.0;
        page.rect(LEFT, y - panel_height, RIGHT - LEFT, panel_height, SOFT_PANEL);
        for (index, (label, value)) in fields.iter().enumerate() {
            let column = (index % 2) as f64;
            let row = (index / 2) as f64;
            let x = LEFT + 14.0 + column * ((RIGHT - LEFT) / 2.0);
            let top = y - 18.0 - row * 30.0;
            page.text(label, x, top, 7.5, Font::Regular, MUTED);
            let shown = if value.is_empty() { "-" } else { value.as_str() };
            let first = wrap(shown, (RIGHT - LEFT) / 2.0 - 28.0, 9.5, Font::Regular, 1).into_iter().next().unwrap_or_else(|| "-".into());
            page.text(&first, x, top - 12.0, 9.5, Font::Regular, INK);
        }
        y -= panel_height + 6.0;
    }

    // ---- Footer
    let footer_top = 134.0;
    page.rule(footer_top, LEFT, RIGHT, HAIRLINE, 0.75);
    page.text("KmerHosting", LEFT, footer_top - 20.0, 8.5, Font::Bold, INK);
    for (index, line) in KMERHOSTING_ADDRESS.iter().enumerate() {
        page.text(line, LEFT, footer_top - 34.0 - index as f64 * 11.0, 8.0, Font::Regular, MUTED);
    }
    // QR code at the far right: the document facts and the link that proves it is authentic.
    let status = if input.kind == "credit_note" {
        "Credited"
    } else if paid {
        "Paid"
    } else {
        "Due"
    };
    let billed_first = input.billed_to.iter().flatten().find(|l| !l.is_empty()).cloned().unwrap_or_else(|| "-".into());
    let payload = [
        format!("KmerHosting {title} {}", input.number),
        format!("Date: {issued}"),
        format!("Amount: {total:.2} {currency_upper}"),
        format!("Status: {status}"),
        format!("Product: {}", input.product),
        format!("Billed to: {}", crate::util::js_slice(&billed_first, 60)),
        format!("Verify: {KMERHOSTING_VERIFY_URL}?id={}", input.verify_id),
    ]
    .iter()
    .map(|line| ascii(line))
    .collect::<Vec<_>>()
    .join("\n");
    if let Some((modules, dark)) = qr_modules(&payload) {
        let qr_size = 76.0;
        let cell = qr_size / modules as f64;
        let qr_top = footer_top - 6.0;
        for row in 0..modules {
            for column in 0..modules {
                if dark[row * modules + column] {
                    page.rect(RIGHT - qr_size + column as f64 * cell, qr_top - (row as f64 + 1.0) * cell, cell, cell, INK);
                }
            }
        }
        page.text_right("Scan to verify this document", RIGHT - qr_size - 10.0, footer_top - 20.0, 8.5, Font::Bold, INK);
        page.text_right("kmerhosting.com/verify-invoice", RIGHT - qr_size - 10.0, footer_top - 34.0, 8.0, Font::Regular, MUTED);
    }
    page.rule(48.0, LEFT, RIGHT, HAIRLINE, 0.75);
    page.text(&format!("{}   {headline}", input.number), LEFT, 34.0, 7.5, Font::Regular, MUTED);
    page.text_right("Page 1 of 1", RIGHT, 34.0, 7.5, Font::Regular, MUTED);
    page.ops
}

/// ASCII only (`normalize("NFD").replace(/[^\x20-\x7e]/g, "").trim()`), so every scanner reads it the same way.
fn ascii(value: &str) -> String {
    value.nfd().filter(|c| (' '..='~').contains(c)).collect::<String>().trim().to_string()
}

/// The QR code of qrcode-generator's `qrcode(0, "L")`: byte mode, smallest version, level L.
fn qr_modules(payload: &str) -> Option<(usize, Vec<bool>)> {
    use qrcode::bits::Bits;
    use qrcode::{Color, EcLevel, QrCode, Version};
    for v in 1..=40 {
        let mut bits = Bits::new(Version::Normal(v));
        if bits.push_byte_data(payload.as_bytes()).is_err() || bits.push_terminator(EcLevel::L).is_err() {
            continue;
        }
        let code = QrCode::with_bits(bits, EcLevel::L).ok()?;
        let width = code.width();
        return Some((width, code.to_colors().into_iter().map(|c| c == Color::Dark).collect()));
    }
    None
}

/// `{ rgb, alpha }` of the logo, zlib-compressed for the PDF.
fn logo_image() -> Option<(u32, u32, Vec<u8>, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(LOGO_PNG));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let pixels = &buf[..info.buffer_size()];
    let (mut rgb, mut alpha) = (Vec::new(), Vec::new());
    match info.color_type {
        png::ColorType::Rgba => {
            for p in pixels.as_chunks::<4>().0 {
                rgb.extend_from_slice(&p[..3]);
                alpha.push(p[3]);
            }
        }
        png::ColorType::Rgb => {
            rgb.extend_from_slice(pixels);
            alpha.resize((info.width * info.height) as usize, 255);
        }
        _ => return None,
    }
    let compress = |data: &[u8]| {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).ok()?;
        e.finish().ok()
    };
    Some((info.width, info.height, compress(&rgb)?, compress(&alpha)?))
}

fn utf16_hex(text: &str) -> String {
    let mut out = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out.push('>');
    out
}

/// Renders the document to PDF bytes.
pub fn render_document(input: &BillingDocument) -> Vec<u8> {
    let logo = logo_image();
    let logo_size = logo.as_ref().map(|(w, h, _, _)| (f64::from(*w), f64::from(*h))).unwrap_or((600.0, 490.0));
    let content = draw(input, logo_size);
    let title = kind_title(&input.kind);
    let mut objects: Vec<Vec<u8>> = Vec::new();
    // 1 catalog, 2 pages, 3 page, 4 F1, 5 F2, 6 content, 7 image, 8 smask, 9 info
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec());
    let image_ref = if logo.is_some() { " /XObject << /Im1 7 0 R >>" } else { "" };
    objects.push(
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents 6 0 R /Resources << /Font << /F1 4 0 R /F2 5 0 R >>{image_ref} >> >>",
            num(PAGE.0),
            num(PAGE.1)
        )
        .into_bytes(),
    );
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    let stream = |dict: String, data: &[u8]| {
        let mut o = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        o.extend_from_slice(data);
        o.extend_from_slice(b"\nendstream");
        o
    };
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = z.write_all(content.as_bytes());
    let compressed = z.finish().unwrap_or_default();
    objects.push(stream("/Filter /FlateDecode".into(), &compressed));
    match &logo {
        Some((w, h, rgb, alpha)) => {
            objects.push(stream(
                format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /SMask 8 0 R"),
                rgb,
            ));
            objects.push(stream(
                format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode"),
                alpha,
            ));
        }
        None => {
            objects.push(b"null".to_vec());
            objects.push(b"null".to_vec());
        }
    }
    objects.push(
        format!(
            "<< /Title {} /Author {} /Subject {} /Creator {} /Producer {} >>",
            utf16_hex(&format!("{title} {} - KmerHosting", input.number)),
            utf16_hex("KmerHosting"),
            utf16_hex(&format!("KmerHosting {} {}", title.to_lowercase(), input.number)),
            utf16_hex("KmerHosting"),
            utf16_hex("KmerHosting")
        )
        .into_bytes(),
    );
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in offsets {
        let _ = writeln!(table, "{o:010} 00000 n ");
    }
    let _ = write!(table, "trailer\n<< /Size {} /Root 1 0 R /Info 9 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    out.extend_from_slice(table.as_bytes());
    out
}

/// `renderBillingPdf(row)`: the LXC document from its database row (see the download route).
pub fn render_billing_pdf(data: &Value) -> Vec<u8> {
    let s = |k: &str| data.get(k).and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_string);
    let mut sections = Vec::new();
    let locality = [s("postalCode"), s("city")].into_iter().flatten().collect::<Vec<_>>().join(" ");
    if let Some(hostname) = s("hostname") {
        let region = region_label(s("region").as_deref(), s("issuedAt").as_deref());
        sections.push((
            "Server details".to_string(),
            vec![
                ("Hostname".to_string(), hostname),
                ("Plan".into(), s("planName").unwrap_or_else(|| "-".into())),
                ("Operating system".into(), s("distribution").unwrap_or_else(|| "-".into())),
                ("Region".into(), if region.is_empty() { "-".into() } else { region }),
                ("Purchased".into(), format_billing_date(s("purchasedAt").as_deref())),
                ("Renews".into(), format_billing_date(s("renewsAt").as_deref())),
            ],
        ));
    }
    let mut references = Vec::new();
    if let Some(order) = s("orderId") {
        references.push(("Order".to_string(), compact_reference(&order)));
    }
    if let Some(payment) = s("paymentId") {
        references.push(("Payment".to_string(), compact_reference(&payment)));
    }
    if !references.is_empty() {
        sections.push(("References".to_string(), references));
    }
    let full_name = s("fullName");
    let email = s("email").unwrap_or_default();
    let detail = s("hostname").map(|h| [Some(h), s("planName")].into_iter().flatten().collect::<Vec<_>>().join(", "));
    let document = BillingDocument {
        kind: s("kind").unwrap_or_else(|| "invoice".into()),
        number: s("number").unwrap_or_default(),
        status: s("status").unwrap_or_default(),
        issued_at: s("issuedAt"),
        currency: s("currency").unwrap_or_else(|| "USD".into()),
        product: "LXC VPS Hosting".into(),
        billed_to: vec![
            Some(full_name.clone().unwrap_or_else(|| email.clone())),
            full_name.as_ref().map(|_| email.clone()),
            s("addressLine1"),
            s("addressLine2"),
            Some(locality),
            s("country"),
        ],
        lines: vec![BillingLine { description: s("description").unwrap_or_default(), detail, quantity: 1.0, amount: crate::util::num_of(data, "amount") }],
        payment_method: Some("KmerHosting account credit".into()),
        sections,
        verify_id: s("id").unwrap_or_default(),
    };
    render_document(&document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formatting_matches_the_typescript_layout() {
        assert_eq!(format_billing_date(Some("2026-12-05T10:00:00.000Z")), "December 5, 2026");
        assert_eq!(format_billing_date(None), "Pending");
        assert_eq!(format_billing_money(1234.5, "usd"), "$1,234.50");
        assert_eq!(format_billing_money(-3.0, "XAF"), "-3.00 XAF");
        // Issued documents never change; only new ones name France.
        assert_eq!(region_label(Some("de-fra"), Some("2026-12-22T23:59:59.999Z")), "EU (Frankfurt)");
        assert_eq!(region_label(Some("de-fra"), Some("2026-12-23T00:00:00.000Z")), "France, Europe");
        assert_eq!(region_label(Some("DE-FRA"), None), "EU (Frankfurt)");
        assert_eq!(region_label(Some("US-NYC"), None), "US-NYC");
        assert_eq!(compact_reference("0123456789abcdef0123456789"), "01234567...23456789");
        assert_eq!(safe("Zoë 漢"), "Zoë ?");
        assert_eq!(ascii("Yaoundé, Cameroon"), "Yaounde, Cameroon");
        // Widths measured by pdf-lib 1.17.1 (Helvetica, size 10, with kerning).
        for (text, expected) in [("Invoice", 31.23), ("one two", 34.92), ("Yaoundé AV To", 66.8)] {
            assert!((width(text, 10.0, Font::Regular) - expected).abs() < 1e-9, "{text}: {}", width(text, 10.0, Font::Regular));
        }
        assert_eq!(wrap("one two three four", 30.0, 10.0, Font::Regular, 2), vec!["one".to_string(), "...".to_string()]);
    }

    #[test]
    fn renders_a_pdf_with_every_text() {
        let pdf = render_billing_pdf(&json!({
            "id": "6f1c2b9a-8e4d-4f30-92ab-45cd00000000", "kind": "invoice", "number": "INV-2026-000123", "status": "paid",
            "amount": 12.5, "currency": "USD", "description": "Linux 2 GB - abc123 - 1 month", "issuedAt": "2026-12-05T10:00:00.000Z",
            "fullName": "Ada Lovelace", "email": "ada@example.org", "country": "CM", "city": "Douala", "postalCode": "1",
            "addressLine1": "1 Road", "orderId": "6f1c2b9a-8e4d-4f30-92ab-45cd11111111", "hostname": "abc123", "planName": "Linux 2 GB",
            "distribution": "Debian 12", "region": "DE-FRA", "purchasedAt": "2026-12-05T10:00:00.000Z", "renewsAt": "2027-01-05T10:00:00.000Z"
        }));
        assert!(pdf.starts_with(b"%PDF-1.7"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let dir = tempfile::tempdir().unwrap();
        if let Ok(keep) = std::env::var("KEEP_PDF") {
            std::fs::write(keep, &pdf).unwrap();
        }
        let path = dir.path().join("doc.pdf");
        std::fs::write(&path, &pdf).unwrap();
        // pdftotext is optional on developer machines; CI installs poppler-utils.
        if let Ok(out) = std::process::Command::new("pdftotext").arg(&path).arg("-").output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for expected in
                ["Invoice", "INV-2026-000123", "$12.50 USD paid on December 5, 2026", "EU (Frankfurt)", "Ada Lovelace", "Yaoundé, Cameroon", "Page 1 of 1"]
            {
                assert!(text.contains(expected), "missing {expected} in {text}");
            }
        }
    }
}
