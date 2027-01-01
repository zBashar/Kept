//! The words in Word, Excel and PowerPoint files (.docx, .xlsx, .pptx), for the preview. Such a file is a ZIP with
//! pages of XML in it. Only the words are taken: no pictures, no layout, and Office itself is not needed.
use crate::base::*;

const KINDS: [&str; 6] = [".docx", ".docm", ".xlsx", ".xlsm", ".pptx", ".pptm"];
/// More than this of one page is not read.
const MOST: u64 = 32 << 20;

pub fn is(name: &str) -> bool {
    KINDS.contains(&extension(name).as_str())
}

enum Piece<'a> {
    /// The name of a tag without what stands before the colon, all that is in it, and whether it closes at once.
    Open(&'a str, &'a str, bool),
    Close(&'a str),
    Text(&'a str),
}

/// Goes through XML from front to back. What is broken ends it, and what came before stays.
fn walk<'a>(xml: &'a str, mut each: impl FnMut(Piece<'a>)) {
    let bare = |name: &'a str| name.rsplit(':').next().unwrap_or(name);
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        if at > 0 {
            each(Piece::Text(&rest[..at]));
        }
        rest = &rest[at..];
        let Some(end) = rest.find('>') else { return };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            each(Piece::Close(bare(name.trim())));
        } else if !tag.starts_with(['?', '!']) {
            let (inner, closed) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
            let (name, more) = inner.split_once(|c: char| c.is_whitespace()).unwrap_or((inner, ""));
            each(Piece::Open(bare(name), more, closed));
        }
    }
}

fn plain(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|e| *e < 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let sign = match &rest[1..end] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => n.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| n.strip_prefix('#')?.parse().ok()).and_then(char::from_u32),
        };
        match sign {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out + rest
}

fn value<'a>(more: &'a str, name: &str) -> Option<&'a str> {
    let at = more.find(&format!("{name}=\""))? + name.len() + 2;
    more[at..].split('"').next()
}

/// The lines of a Word file or of one slide. The cells of a table stand beside each other.
pub fn paragraphs(xml: &str) -> String {
    let mut out = String::new();
    // What stands in `Fallback` is a text box once more, for old programs.
    let (mut words, mut cells, mut again) = (false, 0, 0);
    walk(xml, |piece| match piece {
        Piece::Open("Fallback", _, false) => again += 1,
        Piece::Close("Fallback") => again -= 1,
        _ if again > 0 => {}
        Piece::Open("t", _, false) => words = true,
        Piece::Close("t") => words = false,
        Piece::Text(text) if words => out.push_str(&plain(text)),
        Piece::Open("tab", more, true) if value(more, "w:pos").is_none() => out.push_str("    "),
        Piece::Open("br" | "cr", ..) => out.push('\n'),
        Piece::Open("tc", _, false) => cells += 1,
        Piece::Close("tc") => {
            cells -= 1;
            out.push_str("   ");
        }
        Piece::Close("tr") => out.push('\n'),
        Piece::Close("p") => out.push(if cells > 0 { ' ' } else { '\n' }),
        _ => {}
    });
    out
}

/// The texts that the cells of an Excel file point to by their number.
fn shared(xml: &str) -> Vec<String> {
    let mut all = Vec::new();
    // What stands in `rPh` is how Japanese is read aloud, not part of the text.
    let (mut now, mut words, mut aloud) = (String::new(), false, false);
    walk(xml, |piece| match piece {
        Piece::Close("si") | Piece::Open("si", _, true) => all.push(std::mem::take(&mut now)),
        Piece::Open("rPh", ..) => aloud = true,
        Piece::Close("rPh") => aloud = false,
        Piece::Open("t", _, false) => words = true,
        Piece::Close("t") => words = false,
        Piece::Text(text) if words && !aloud => now.push_str(&plain(text)),
        _ => {}
    });
    all
}

/// "C5" is in the third column, 2.
fn column(place: &str) -> usize {
    place.bytes().take_while(u8::is_ascii_uppercase).take(3).fold(0, |n, b| n * 26 + (b - b'A') as usize + 1).saturating_sub(1)
}

/// One sheet, a line for each row.
pub fn rows(xml: &str, strings: &str) -> String {
    let strings = shared(strings);
    let mut out = String::new();
    let (mut row, mut cell, mut points, mut words) = (Vec::<String>::new(), String::new(), false, false);
    walk(xml, |piece| match piece {
        Piece::Open("c", more, closed) => {
            points = value(more, "t") == Some("s");
            cell.clear();
            // Empty cells are left out of the file.
            let at = value(more, "r").map_or(0, column);
            while row.len() < at.min(200) {
                row.push(String::new());
            }
            if closed {
                row.push(String::new());
            }
        }
        Piece::Open("v" | "t", _, false) => words = true,
        Piece::Close("v" | "t") => words = false,
        Piece::Text(text) if words => cell.push_str(&plain(text)),
        Piece::Close("c") => row.push(if points { cell.parse::<usize>().ok().and_then(|i| strings.get(i).cloned()).unwrap_or_default() } else { std::mem::take(&mut cell) }),
        Piece::Close("row") => {
            while row.last().is_some_and(|c| c.is_empty()) {
                row.pop();
            }
            out.push_str(&row.join("  |  "));
            out.push('\n');
            row.clear();
        }
        _ => {}
    });
    out
}

/// All the words of the file, or None when it cannot be read: damaged, or behind a password.
pub fn text(path: &str) -> Option<String> {
    let kind = extension(path);
    let wanted: &[&str] = match &kind[..4] {
        ".doc" => &["word/document.xml"],
        ".xls" => &["xl/sharedStrings.xml", "xl/worksheets"],
        _ => &["ppt/slides"],
    };
    let folder = crate::shell::fresh_temp();
    std::fs::create_dir_all(&folder).ok()?;
    let wanted: Vec<String> = wanted.iter().map(|w| w.to_string()).collect();
    let taken = crate::archive::take(path, &wanted, &folder, || true);
    let read = |file: &str| {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(join(&folder, file)).ok()?.take(MOST).read_to_end(&mut bytes).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    // "slide2.xml" before "slide10.xml".
    let numbered = |within: &str, start: &str| {
        let mut all: Vec<u32> = std::fs::read_dir(join(&folder, within)).into_iter().flatten().flatten().filter_map(|f| f.file_name().to_string_lossy().strip_prefix(start)?.strip_suffix(".xml")?.parse().ok()).collect();
        all.sort_unstable();
        all
    };
    let found = taken.ok().and_then(|_| match &kind[..4] {
        ".doc" => Some(paragraphs(&read("document.xml")?)),
        ".xls" => {
            let strings = read("sharedStrings.xml").unwrap_or_default();
            let sheets = numbered("worksheets", "sheet");
            let parts: Vec<String> = sheets.iter().filter_map(|n| Some(rows(&read(&format!("worksheets\\sheet{n}.xml"))?, &strings))).collect();
            (!parts.is_empty()).then(|| parts.join("\n"))
        }
        _ => {
            let slides = numbered("slides", "slide");
            let parts: Vec<String> = slides.iter().filter_map(|n| Some(format!("{n}\n{}", paragraphs(&read(&format!("slides\\slide{n}.xml"))?)))).collect();
            (!parts.is_empty()).then(|| parts.join("\n"))
        }
    });
    _ = std::fs::remove_dir_all(&folder);
    found
}
