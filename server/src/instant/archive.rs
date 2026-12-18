//! Safe archive intake. Before anything is extracted, the archive's own index is read and checked:
//! zip (central directory) and tar / tar.gz / tar.xz (headers, read while decompressing with a
//! byte cap) here in the portal; 7z and rar through `7z l -slt` run inside the throwaway build
//! container, parsed here. Every limit of the spec applies: size, file count, depth, compression
//! ratio per entry and overall, absolute paths, "..", links leaving the root, devices. After the
//! extraction (inside the container, with a per-file size cap) the real tree is checked again by
//! `check_tree_report`, so an index that lies is caught too.

use std::io::{Read, Seek, SeekFrom};

use super::limits::*;
use super::{InstantError, codes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Zip,
    Tar,
    TarGz,
    TarXz,
    SevenZip,
    Rar,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Zip => "zip",
            Kind::Tar => "tar",
            Kind::TarGz => "tar.gz",
            Kind::TarXz => "tar.xz",
            Kind::SevenZip => "7z",
            Kind::Rar => "rar",
        }
    }
    pub fn from_extension(ext: &str) -> Option<Kind> {
        [Kind::Zip, Kind::Tar, Kind::TarGz, Kind::TarXz, Kind::SevenZip, Kind::Rar].into_iter().find(|k| k.extension() == ext)
    }
    /// Listed inside the build container (7z CLI) rather than in the portal.
    pub fn listed_in_sandbox(self) -> bool {
        matches!(self, Kind::SevenZip | Kind::Rar)
    }
}

/// The kind of an archive from its first bytes (the file name is never trusted).
pub fn sniff(head: &[u8]) -> Option<Kind> {
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        Some(Kind::Zip)
    } else if head.starts_with(&[0x1f, 0x8b]) {
        Some(Kind::TarGz)
    } else if head.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
        Some(Kind::TarXz)
    } else if head.starts_with(&[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c]) {
        Some(Kind::SevenZip)
    } else if head.starts_with(b"Rar!\x1a\x07") {
        Some(Kind::Rar)
    } else if head.len() >= 262 && &head[257..262] == b"ustar" {
        Some(Kind::Tar)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EntryKind {
    File,
    Dir,
    Symlink(Option<String>),
    Hardlink(String),
    Special,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    /// Compressed size when the format records it per entry (zip).
    pub compressed: Option<u64>,
    pub kind: EntryKind,
}

impl Entry {
    pub fn file(path: &str, size: u64, compressed: Option<u64>) -> Entry {
        Entry { path: path.into(), size, compressed, kind: EntryKind::File }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub files: usize,
    pub total_bytes: u64,
    pub max_depth: usize,
}

/// The components of a relative archive path, or PATH_TRAVERSAL. Backslashes count as separators
/// (archives made on Windows).
pub fn components(path: &str) -> Result<Vec<String>, InstantError> {
    let p = path.replace('\\', "/");
    if p.starts_with('/') || p.as_bytes().get(1) == Some(&b':') || p.contains('\0') {
        return Err(codes::path_traversal(path));
    }
    let mut out = Vec::new();
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(codes::path_traversal(path)),
            other => out.push(other.to_string()),
        }
    }
    Ok(out)
}

/// Whether a link at `link_path` pointing to `target` stays inside the root.
pub fn link_stays_inside(link_path: &[String], target: &str) -> bool {
    let t = target.replace('\\', "/");
    if t.starts_with('/') || t.as_bytes().get(1) == Some(&b':') || t.is_empty() {
        return false;
    }
    let mut stack: Vec<&str> = link_path[..link_path.len().saturating_sub(1)].iter().map(String::as_str).collect();
    for part in t.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if stack.pop().is_none() {
                    return false;
                }
            }
            other => stack.push(other),
        }
    }
    true
}

/// Checks an archive index against every limit.
pub fn check_entries(entries: &[Entry], archive_bytes: u64) -> Result<Summary, InstantError> {
    let mut summary = Summary::default();
    if entries.len() > MAX_FILES {
        return Err(codes::too_many_files(entries.len()));
    }
    for e in entries {
        let parts = components(&e.path)?;
        if parts.len() > MAX_DEPTH {
            return Err(codes::too_deep(&e.path));
        }
        summary.max_depth = summary.max_depth.max(parts.len());
        match &e.kind {
            EntryKind::Special => return Err(codes::special_file(&e.path)),
            EntryKind::Symlink(Some(target)) if !link_stays_inside(&parts, target) => return Err(codes::unsafe_link(&e.path)),
            EntryKind::Hardlink(target) => {
                let t = components(target).map_err(|_| codes::unsafe_link(&e.path))?;
                if t.is_empty() {
                    return Err(codes::unsafe_link(&e.path));
                }
            }
            _ => {}
        }
        if e.kind == EntryKind::File {
            summary.files += 1;
        }
        summary.total_bytes = summary.total_bytes.saturating_add(e.size);
        if summary.total_bytes > EXTRACTED_MAX_BYTES {
            return Err(codes::too_large("The extracted project", "2 GB"));
        }
        if let Some(c) = e.compressed
            && e.size >= RATIO_MIN_ENTRY_BYTES
            && e.size / c.max(1) > MAX_RATIO
        {
            return Err(codes::zip_bomb(&format!("{} expands {}x", e.path, e.size / c.max(1))));
        }
    }
    if summary.total_bytes >= RATIO_MIN_ENTRY_BYTES && summary.total_bytes / archive_bytes.max(1) > MAX_RATIO {
        return Err(codes::zip_bomb(&format!("the archive expands {}x", summary.total_bytes / archive_bytes.max(1))));
    }
    Ok(summary)
}

// ---- zip ----

fn u16le(b: &[u8], at: usize) -> u64 {
    u16::from_le_bytes([b[at], b[at + 1]]) as u64
}
fn u32le(b: &[u8], at: usize) -> u64 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as u64
}
fn u64le(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap_or([0; 8]))
}

const S_IFMT: u64 = 0o170000;
const S_IFLNK: u64 = 0o120000;
const S_IFDIR: u64 = 0o040000;
const S_IFREG: u64 = 0o100000;

/// Reads a zip's central directory (zip64 included) and the targets of its symlinks.
pub fn zip_entries<R: Read + Seek>(r: &mut R) -> Result<Vec<Entry>, InstantError> {
    let bad = |d: &str| codes::corrupt_archive(d);
    let len = r.seek(SeekFrom::End(0)).map_err(|_| bad("unreadable"))?;
    let tail_len = len.min(65_557);
    r.seek(SeekFrom::Start(len - tail_len)).map_err(|_| bad("unreadable"))?;
    let mut tail = vec![0u8; tail_len as usize];
    r.read_exact(&mut tail).map_err(|_| bad("unreadable"))?;
    let eocd = (0..tail.len().saturating_sub(21)).rev().find(|&i| tail[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]).ok_or_else(|| bad("no central directory"))?;
    let mut count = u16le(&tail, eocd + 10);
    let mut cd_size = u32le(&tail, eocd + 12);
    let mut cd_offset = u32le(&tail, eocd + 16);
    // zip64 end of central directory locator, just before the EOCD.
    if eocd >= 20 && tail[eocd - 20..eocd - 16] == [0x50, 0x4b, 0x06, 0x07] {
        let rec = u64le(&tail, eocd - 20 + 8);
        r.seek(SeekFrom::Start(rec)).map_err(|_| bad("zip64"))?;
        let mut z = [0u8; 56];
        r.read_exact(&mut z).map_err(|_| bad("zip64"))?;
        if z[0..4] != [0x50, 0x4b, 0x06, 0x06] {
            return Err(bad("zip64 record"));
        }
        count = u64le(&z, 32);
        cd_size = u64le(&z, 40);
        cd_offset = u64le(&z, 48);
    }
    if count as usize > MAX_FILES * 2 {
        return Err(codes::too_many_files(count as usize));
    }
    if cd_size > 64 * super::MB || cd_offset.saturating_add(cd_size) > len {
        return Err(bad("central directory out of range"));
    }
    r.seek(SeekFrom::Start(cd_offset)).map_err(|_| bad("central directory"))?;
    let mut cd = vec![0u8; cd_size as usize];
    r.read_exact(&mut cd).map_err(|_| bad("central directory"))?;
    let mut entries = Vec::new();
    let mut at = 0usize;
    while at + 46 <= cd.len() && cd[at..at + 4] == [0x50, 0x4b, 0x01, 0x02] {
        let made_by_os = cd[at + 5];
        let method = u16le(&cd, at + 10);
        let mut compressed = u32le(&cd, at + 20);
        let mut size = u32le(&cd, at + 24);
        let name_len = u16le(&cd, at + 28) as usize;
        let extra_len = u16le(&cd, at + 30) as usize;
        let comment_len = u16le(&cd, at + 32) as usize;
        let external = u32le(&cd, at + 38);
        let mut local_offset = u32le(&cd, at + 42);
        let end = at + 46 + name_len + extra_len + comment_len;
        if end > cd.len() {
            return Err(bad("truncated entry"));
        }
        let name = String::from_utf8_lossy(&cd[at + 46..at + 46 + name_len]).into_owned();
        // zip64 extended information: the 0xFFFFFFFF fields, in order.
        let mut x = at + 46 + name_len;
        let extra_end = x + extra_len;
        while x + 4 <= extra_end {
            let id = u16le(&cd, x);
            let n = u16le(&cd, x + 2) as usize;
            if id == 1 {
                let mut p = x + 4;
                for field in [&mut size, &mut compressed, &mut local_offset] {
                    if *field == 0xFFFF_FFFF && p + 8 <= x + 4 + n {
                        *field = u64le(&cd, p);
                        p += 8;
                    }
                }
            }
            x += 4 + n;
        }
        let mode = if made_by_os == 3 { external >> 16 } else { 0 };
        let kind = match mode & S_IFMT {
            0 | S_IFREG => {
                if name.ends_with('/') || name.ends_with('\\') {
                    EntryKind::Dir
                } else {
                    EntryKind::File
                }
            }
            S_IFDIR => EntryKind::Dir,
            S_IFLNK => EntryKind::Symlink(zip_link_target(r, local_offset, compressed, method)),
            _ => EntryKind::Special,
        };
        entries.push(Entry { path: name, size, compressed: Some(compressed), kind });
        at = end;
        if entries.len() > MAX_FILES {
            return Err(codes::too_many_files(entries.len()));
        }
    }
    Ok(entries)
}

/// A symlink's target is its (small) content.
fn zip_link_target<R: Read + Seek>(r: &mut R, local_offset: u64, compressed: u64, method: u64) -> Option<String> {
    if compressed > 4096 {
        return None;
    }
    r.seek(SeekFrom::Start(local_offset)).ok()?;
    let mut h = [0u8; 30];
    r.read_exact(&mut h).ok()?;
    if h[0..4] != [0x50, 0x4b, 0x03, 0x04] {
        return None;
    }
    let skip = u16le(&h, 26) + u16le(&h, 28);
    r.seek(SeekFrom::Current(skip as i64)).ok()?;
    let mut data = vec![0u8; compressed as usize];
    r.read_exact(&mut data).ok()?;
    let raw = match method {
        0 => data,
        8 => {
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(&data[..]).take(4096).read_to_end(&mut out).ok()?;
            out
        }
        _ => return None,
    };
    String::from_utf8(raw).ok()
}

// ---- tar ----

fn octal(field: &[u8]) -> u64 {
    if field.first().is_some_and(|b| b & 0x80 != 0) {
        // base-256 (GNU) for large sizes
        return field[1..].iter().fold(0u64, |acc, b| acc.saturating_mul(256).saturating_add(*b as u64));
    }
    let s: String = field.iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
    u64::from_str_radix(s.trim(), 8).unwrap_or(0)
}

fn cstr(field: &[u8]) -> String {
    String::from_utf8_lossy(&field[..field.iter().position(|b| *b == 0).unwrap_or(field.len())]).into_owned()
}

fn pax_value(data: &[u8], key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(data);
    text.lines().find_map(|l| {
        let (_, kv) = l.split_once(' ')?;
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| v.to_string())
    })
}

/// Reads tar headers from a decompressed stream, counting every byte; stops with TOO_LARGE /
/// ZIP_BOMB as soon as the stream passes the limits (nothing is written anywhere).
pub fn tar_entries<R: Read>(mut r: R, archive_bytes: u64) -> Result<Vec<Entry>, InstantError> {
    let bad = |d: &str| codes::corrupt_archive(d);
    let cap = EXTRACTED_MAX_BYTES.min(archive_bytes.max(1).saturating_mul(MAX_RATIO)).max(RATIO_MIN_ENTRY_BYTES) + 64 * 1024;
    let mut read_total: u64 = 0;
    let mut entries = Vec::new();
    let mut long_name: Option<String> = None;
    let mut long_link: Option<String> = None;
    let mut pax_path: Option<String> = None;
    let mut pax_link: Option<String> = None;
    let mut pax_size: Option<u64> = None;
    let mut header = [0u8; 512];
    let mut zero_blocks = 0;
    loop {
        match r.read_exact(&mut header) {
            Ok(()) => {}
            Err(_) if !entries.is_empty() || zero_blocks > 0 => break,
            Err(_) => return Err(bad("truncated")),
        }
        read_total += 512;
        if header.iter().all(|b| *b == 0) {
            zero_blocks += 1;
            if zero_blocks >= 2 {
                break;
            }
            continue;
        }
        zero_blocks = 0;
        let declared = octal(&header[124..136]);
        let size = pax_size.take().unwrap_or(declared);
        let flag = header[156];
        let padded = size.div_ceil(512) * 512;
        if read_total.saturating_add(padded) > cap {
            return Err(if read_total.saturating_add(padded) > EXTRACTED_MAX_BYTES {
                codes::too_large("The extracted project", "2 GB")
            } else {
                codes::zip_bomb("the archive expands more than 100x")
            });
        }
        let small = |r: &mut R| -> Result<Vec<u8>, InstantError> {
            if size > 1024 * 1024 {
                return Err(bad("oversized metadata"));
            }
            let mut data = vec![0u8; padded as usize];
            r.read_exact(&mut data).map_err(|_| bad("truncated"))?;
            data.truncate(size as usize);
            Ok(data)
        };
        match flag {
            b'L' => {
                long_name = Some(cstr(&small(&mut r)?));
                read_total += padded;
                continue;
            }
            b'K' => {
                long_link = Some(cstr(&small(&mut r)?));
                read_total += padded;
                continue;
            }
            b'x' => {
                let data = small(&mut r)?;
                pax_path = pax_value(&data, "path");
                pax_link = pax_value(&data, "linkpath");
                pax_size = pax_value(&data, "size").and_then(|s| s.parse().ok());
                read_total += padded;
                continue;
            }
            b'g' => {
                small(&mut r)?;
                read_total += padded;
                continue;
            }
            _ => {}
        }
        let mut name = cstr(&header[0..100]);
        if &header[257..262] == b"ustar" {
            let prefix = cstr(&header[345..500]);
            if !prefix.is_empty() {
                name = format!("{prefix}/{name}");
            }
        }
        let path = pax_path.take().or(long_name.take()).unwrap_or(name);
        let link = pax_link.take().or(long_link.take()).unwrap_or_else(|| cstr(&header[157..257]));
        let kind = match flag {
            b'0' | 0 | b'7' => EntryKind::File,
            b'5' => EntryKind::Dir,
            b'2' => EntryKind::Symlink(Some(link)),
            b'1' => EntryKind::Hardlink(link),
            _ => EntryKind::Special,
        };
        let entry_size = if kind == EntryKind::File { size } else { 0 };
        entries.push(Entry { path, size: entry_size, compressed: None, kind });
        if entries.len() > MAX_FILES {
            return Err(codes::too_many_files(entries.len()));
        }
        let skipped = std::io::copy(&mut (&mut r).take(padded), &mut std::io::sink()).map_err(|_| bad("truncated"))?;
        if skipped < padded {
            return Err(bad("truncated"));
        }
        read_total += padded;
    }
    Ok(entries)
}

// ---- 7z / rar (listing made by `7z l -slt` inside the sandbox) ----

pub fn parse_7z_listing(text: &str) -> Result<Vec<Entry>, InstantError> {
    let body = text.split_once("----------").map(|(_, b)| b).unwrap_or(text);
    let mut entries = Vec::new();
    for block in body.split("\n\n") {
        let mut path = None;
        let mut size = 0u64;
        let mut folder = false;
        let mut attrs = String::new();
        let mut link = None;
        for line in block.lines() {
            let Some((k, v)) = line.split_once(" = ") else { continue };
            match k.trim() {
                "Path" => path = Some(v.to_string()),
                "Size" => size = v.trim().parse().unwrap_or(0),
                "Folder" => folder = v.trim() == "+",
                "Attributes" => attrs = v.to_string(),
                "Symbolic Link" | "Link" => link = Some(v.to_string()).filter(|s| !s.is_empty()),
                _ => {}
            }
        }
        let Some(path) = path else { continue };
        // Unix mode string after the Windows flags, e.g. "A -rw-r--r--" or "D drwxr-xr-x".
        let unix = attrs.split_whitespace().find(|w| w.len() == 10);
        let kind = match unix.and_then(|m| m.chars().next()) {
            Some('l') => EntryKind::Symlink(link),
            Some('c' | 'b' | 'p' | 's') => EntryKind::Special,
            Some('d') => EntryKind::Dir,
            _ if folder || attrs.starts_with('D') => EntryKind::Dir,
            _ if link.is_some() => EntryKind::Symlink(link),
            _ => EntryKind::File,
        };
        let size = if kind == EntryKind::File { size } else { 0 };
        entries.push(Entry { path, size, compressed: None, kind });
    }
    Ok(entries)
}

/// Lists a zip / tar / tar.gz / tar.xz file of the portal's disk (tar.xz through `xz -dc`).
pub fn list_local(path: &std::path::Path, kind: Kind) -> Result<Vec<Entry>, InstantError> {
    let bytes = std::fs::metadata(path).map(|m| m.len()).map_err(|_| codes::corrupt_archive("unreadable"))?;
    let open = || std::fs::File::open(path).map_err(|_| codes::corrupt_archive("unreadable"));
    match kind {
        Kind::Zip => zip_entries(&mut std::io::BufReader::new(open()?)),
        Kind::Tar => tar_entries(std::io::BufReader::new(open()?), bytes),
        Kind::TarGz => tar_entries(flate2::read::MultiGzDecoder::new(std::io::BufReader::new(open()?)), bytes),
        Kind::TarXz => {
            let mut child = std::process::Command::new("xz")
                .args(["-dc", "--memlimit=256MiB", "--"])
                .arg(path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|_| codes::corrupt_archive("xz is not available"))?;
            let out = child.stdout.take().ok_or_else(|| codes::corrupt_archive("xz"))?;
            let result = tar_entries(std::io::BufReader::new(out), bytes);
            let _ = child.kill();
            let _ = child.wait();
            result
        }
        Kind::SevenZip | Kind::Rar => Err(codes::unsupported_archive()),
    }
}

/// The report printed by `TREE_REPORT_SCRIPT` inside the container after extraction:
/// `COUNT n`, `BYTES n`, `DEEP path`, `LINK path<TAB>target`, `SPECIAL path` lines (paths relative).
pub fn check_tree_report(report: &str) -> Result<Summary, InstantError> {
    let mut s = Summary::default();
    for line in report.lines() {
        let (tag, rest) = line.split_once(' ').unwrap_or((line, ""));
        match tag {
            "COUNT" => s.files = rest.trim().parse().unwrap_or(usize::MAX),
            "BYTES" => s.total_bytes = rest.trim().parse().unwrap_or(u64::MAX),
            "DEEP" => return Err(codes::too_deep(rest)),
            "SPECIAL" => return Err(codes::special_file(rest)),
            "LINK" => {
                let (path, target) = rest.split_once('\t').unwrap_or((rest, ""));
                let parts = components(path).map_err(|_| codes::unsafe_link(path))?;
                if !link_stays_inside(&parts, target) {
                    return Err(codes::unsafe_link(path));
                }
            }
            _ => {}
        }
    }
    if s.files > MAX_FILES {
        return Err(codes::too_many_files(s.files));
    }
    if s.total_bytes > EXTRACTED_MAX_BYTES {
        return Err(codes::too_large("The extracted project", "2 GB"));
    }
    Ok(s)
}

/// Run inside the container as `sh -c SCRIPT sh <dir>`: prints the tree report of <dir>.
pub const TREE_REPORT_SCRIPT: &str = r#"set -u
d="$1"; cd "$d" || exit 3
echo "COUNT $(find . -mindepth 1 | wc -l)"
echo "BYTES $(du -sb . | cut -f1)"
find . -mindepth 32 -print -quit | sed 's/^\.\///; s/^/DEEP /'
find . -mindepth 1 -type l -printf 'LINK %P\t%l\n' | head -n 2000
find . -mindepth 1 ! -type f ! -type d ! -type l -printf 'SPECIAL %P\n' | head -n 5
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// A minimal stored zip (method 0, or 8 with a fake deflated size) written by hand.
    fn zip(files: &[(&str, &[u8], u32, Option<u64>)]) -> Vec<u8> {
        // (name, data, unix mode, declared uncompressed size override)
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data, mode, declared) in files {
            let offset = out.len() as u32;
            let size = declared.unwrap_or(data.len() as u64) as u32;
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            cd.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 3, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
            cd.extend_from_slice(&(mode << 16).to_le_bytes());
            cd.extend_from_slice(&offset.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    fn tar(entries: &[(&str, u8, &[u8], &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, flag, data, link) in entries {
            let mut h = [0u8; 512];
            h[..name.len()].copy_from_slice(name.as_bytes());
            h[100..107].copy_from_slice(b"0000644");
            let size = format!("{:011o}", data.len());
            h[124..135].copy_from_slice(size.as_bytes());
            h[156] = *flag;
            h[157..157 + link.len()].copy_from_slice(link.as_bytes());
            h[257..262].copy_from_slice(b"ustar");
            h[148..156].copy_from_slice(b"        ");
            let sum: u32 = h.iter().map(|b| *b as u32).sum();
            h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
            out.extend_from_slice(&h);
            out.extend_from_slice(data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.extend_from_slice(&[0u8; 1024]);
        out
    }

    #[test]
    fn sniffs_archives_by_content() {
        assert_eq!(sniff(b"PK\x03\x04rest"), Some(Kind::Zip));
        assert_eq!(sniff(&[0x1f, 0x8b, 8]), Some(Kind::TarGz));
        assert_eq!(sniff(&[0xfd, b'7', b'z', b'X', b'Z', 0, 0]), Some(Kind::TarXz));
        assert_eq!(sniff(&[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c]), Some(Kind::SevenZip));
        assert_eq!(sniff(b"Rar!\x1a\x07\x01\x00"), Some(Kind::Rar));
        assert_eq!(sniff(&tar(&[("a", b'0', b"x", "")])), Some(Kind::Tar));
        assert_eq!(sniff(b"MZ\x90\x00 an exe"), None);
    }

    #[test]
    fn a_normal_zip_passes() {
        let z = zip(&[("site/", b"", 0o040755, None), ("site/index.html", b"<h1>hi</h1>", 0o100644, None), ("site/link", b"index.html", 0o120777, None)]);
        let entries = zip_entries(&mut Cursor::new(&z)).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[2].kind, EntryKind::Symlink(Some("index.html".into())));
        let s = check_entries(&entries, z.len() as u64).unwrap();
        assert_eq!(s.files, 1);
    }

    #[test]
    fn zip_bombs_are_refused() {
        // One entry claiming 1 GB from 100 bytes.
        let z = zip(&[("big.bin", &[0u8; 100], 0o100644, Some(1_000_000_000))]);
        let entries = zip_entries(&mut Cursor::new(&z)).unwrap();
        assert_eq!(check_entries(&entries, z.len() as u64).unwrap_err().code, "ZIP_BOMB");
        // Many small entries whose total is huge compared to the archive.
        let entries: Vec<Entry> = (0..1000).map(|i| Entry::file(&format!("f{i}"), 200_000, None)).collect();
        assert_eq!(check_entries(&entries, 1_000_000).unwrap_err().code, "ZIP_BOMB");
        // Over 2 GB extracted.
        let entries: Vec<Entry> = (0..3).map(|i| Entry::file(&format!("f{i}"), super::super::GB, Some(super::super::GB))).collect();
        assert_eq!(check_entries(&entries, 3 * super::super::GB).unwrap_err().code, "TOO_LARGE");
    }

    #[test]
    fn traversal_and_absolute_paths_are_refused() {
        for bad in ["../evil", "a/../../evil", "/etc/passwd", "..\\win", "C:\\x", "a/b/../../../c"] {
            let z = zip(&[(bad, b"x", 0o100644, None)]);
            let entries = zip_entries(&mut Cursor::new(&z)).unwrap();
            assert_eq!(check_entries(&entries, z.len() as u64).unwrap_err().code, "PATH_TRAVERSAL", "{bad}");
        }
        assert!(components("./a/./b/").is_ok());
    }

    #[test]
    fn links_leaving_the_root_are_refused() {
        for target in ["/etc/passwd", "../../outside", "../../x", ""] {
            let z = zip(&[("dir/link", target.as_bytes(), 0o120777, None)]);
            let entries = zip_entries(&mut Cursor::new(&z)).unwrap();
            assert_eq!(check_entries(&entries, 10_000).unwrap_err().code, "UNSAFE_LINK", "{target}");
        }
        let ok = zip(&[("a/b/link", b"../c", 0o120777, None)]);
        assert!(check_entries(&zip_entries(&mut Cursor::new(&ok)).unwrap(), 10_000).is_ok());
        let t = tar(&[("link", b'2', b"", "/etc/shadow")]);
        assert_eq!(check_entries(&tar_entries(&t[..], t.len() as u64).unwrap(), t.len() as u64).unwrap_err().code, "UNSAFE_LINK");
        let t = tar(&[("hard", b'1', b"", "../../etc/shadow")]);
        assert_eq!(check_entries(&tar_entries(&t[..], t.len() as u64).unwrap(), t.len() as u64).unwrap_err().code, "UNSAFE_LINK");
    }

    #[test]
    fn devices_and_depth_are_refused() {
        let t = tar(&[("dev/sda", b'4', b"", "")]);
        assert_eq!(check_entries(&tar_entries(&t[..], t.len() as u64).unwrap(), 10_000).unwrap_err().code, "SPECIAL_FILE");
        let deep = (0..31).map(|i| format!("d{i}")).collect::<Vec<_>>().join("/");
        assert_eq!(check_entries(&[Entry::file(&deep, 1, None)], 10).unwrap_err().code, "TOO_DEEP");
        let many: Vec<Entry> = (0..50_001).map(|i| Entry::file(&format!("f{i}"), 0, None)).collect();
        assert_eq!(check_entries(&many, 10_000_000).unwrap_err().code, "TOO_MANY_FILES");
    }

    #[test]
    fn tar_gz_bombs_stop_while_decompressing() {
        // 200 MB of zeros in one tar entry compresses to ~200 KB: over 100x.
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        let mut h = tar(&[("zeros", b'0', b"", "")]);
        h.truncate(512);
        let size = format!("{:011o}", 200 * super::super::MB);
        h[124..135].copy_from_slice(size.as_bytes());
        gz.write_all(&h).unwrap();
        let chunk = vec![0u8; 1024 * 1024];
        for _ in 0..200 {
            gz.write_all(&chunk).unwrap();
        }
        let gz = gz.finish().unwrap();
        let err = tar_entries(flate2::read::MultiGzDecoder::new(&gz[..]), gz.len() as u64).unwrap_err();
        assert_eq!(err.code, "ZIP_BOMB");
        // A normal tar.gz passes.
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar(&[("p/", b'5', b"", ""), ("p/index.html", b'0', b"<p>hello</p>", "")])).unwrap();
        let gz = gz.finish().unwrap();
        let entries = tar_entries(flate2::read::MultiGzDecoder::new(&gz[..]), gz.len() as u64).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(check_entries(&entries, gz.len() as u64).is_ok());
    }

    #[test]
    fn seven_zip_listings_parse() {
        let listing = "7-Zip 23.01\n--\nPath = a.7z\nType = 7z\n\n----------\nPath = site\nSize = 0\nFolder = +\nAttributes = D drwxr-xr-x\n\nPath = site/index.html\nSize = 12\nFolder = -\nAttributes = A -rw-r--r--\n\nPath = site/l\nSize = 4\nAttributes = A lrwxrwxrwx\nSymbolic Link = /etc\n\nPath = site/null\nSize = 0\nAttributes = A crw-rw-rw-\n";
        let entries = parse_7z_listing(listing).unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].kind, EntryKind::Dir);
        assert_eq!(entries[2].kind, EntryKind::Symlink(Some("/etc".into())));
        assert_eq!(check_entries(&entries[..3], 100).unwrap_err().code, "UNSAFE_LINK");
        assert_eq!(check_entries(&entries[3..], 100).unwrap_err().code, "SPECIAL_FILE");
    }

    #[test]
    fn tree_reports_are_checked_after_extraction() {
        assert_eq!(check_tree_report("COUNT 12\nBYTES 3000\nLINK a/b\t../c\n").unwrap().files, 12);
        assert_eq!(check_tree_report("COUNT 1\nBYTES 1\nLINK a\t../../x\n").unwrap_err().code, "UNSAFE_LINK");
        assert_eq!(check_tree_report("COUNT 1\nBYTES 1\nSPECIAL fifo\n").unwrap_err().code, "SPECIAL_FILE");
        assert_eq!(check_tree_report("COUNT 1\nBYTES 3000000000\n").unwrap_err().code, "TOO_LARGE");
        assert_eq!(check_tree_report("COUNT 1\nBYTES 1\nDEEP a/b\n").unwrap_err().code, "TOO_DEEP");
    }
}
