//! Everything a person set, in one file to keep or to take to another PC: an ordinary zip, so that it can be looked
//! into. Only what is named here goes in and comes out again. The same way of doing it as in Dockt.
//!
//! What is brought back or thrown away is only written down first (`later`). The next start does it before anything is
//! read, so that no part of a running Kept can write its old state over it.
use crate::base::*;
use crate::settings::known_folder;
use std::io::{Read, Write};
use windows::Win32::UI::Shell::{FOLDERID_Documents, FOLDERID_Downloads};

/// The files that go along, and the folder with links to tools of one's own.
const FILES: [&str; 3] = ["settings.txt", "keys.txt", "spots.txt"];
const FOLDERS: [&str; 1] = ["tools"];
/// The styles someone made, which all programs of the kit share.
const STYLES: &str = "Kashkool Kit/own.txt";
const LARGEST: usize = 16 << 20;
const MOST: usize = 64 << 20;
/// How many of the backups made by itself are kept, and how many are offered.
const KEPT: usize = 5;
/// What a reset leaves alone: which files carry a colour or a tag is somebody's work and no setting.
const WORK: [&str; 6] = ["color=", "tag=", "order=", "tests=", "early=", "language="];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reset {
    Settings,
    All,
}

fn wanted(name: &str) -> bool {
    if name == STYLES || FILES.contains(&name) {
        return true;
    }
    let Some((folder, file)) = name.split_once('/') else { return false };
    // Nothing that could lead out of its folder.
    FOLDERS.contains(&folder) && !file.is_empty() && !file.contains("..") && file.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
}

// ---------------------------------------------------------------- the zip

struct Entry {
    name: String,
    bytes: Vec<u8>,
}

fn pack(all: &[Entry]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for e in all {
        let mut small = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        _ = small.write_all(&e.bytes);
        let small = small.finish().unwrap_or_default();
        let mut crc = flate2::Crc::new();
        crc.update(&e.bytes);
        // Version 2.0, names in UTF-8, deflated, 1 January 2026.
        let mut head = Vec::new();
        for v in [20u16, 0x800, 8, 0, 0x5C21] {
            head.extend(v.to_le_bytes());
        }
        for v in [crc.sum(), small.len() as u32, e.bytes.len() as u32] {
            head.extend(v.to_le_bytes());
        }
        head.extend((e.name.len() as u16).to_le_bytes());
        head.extend(0u16.to_le_bytes());
        let at = out.len() as u32;
        out.extend(0x0403_4B50u32.to_le_bytes());
        out.extend(&head);
        out.extend(e.name.as_bytes());
        out.extend(small);
        list.extend(0x0201_4B50u32.to_le_bytes());
        list.extend(20u16.to_le_bytes());
        list.extend(&head);
        list.extend([0u8; 10]);
        list.extend(at.to_le_bytes());
        list.extend(e.name.as_bytes());
    }
    let (at, long, count) = (out.len() as u32, list.len() as u32, all.len() as u16);
    out.extend(list);
    out.extend(0x0605_4B50u32.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(long.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

/// What is in a zip and wanted here. None: it is none, or broken; then nothing of it is used.
fn unpack(zip: &[u8]) -> Option<Vec<Entry>> {
    let two = |at: usize| Some(u16::from_le_bytes(zip.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize);
    let four = |at: usize| Some(u32::from_le_bytes(zip.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize);
    let end = (0..=zip.len().checked_sub(22)?).rev().take(66_000).find(|&at| four(at) == Some(0x0605_4B50))?;
    let (count, mut at) = (two(end + 10)?, four(end + 16)?);
    let (mut out, mut whole) = (Vec::new(), 0);
    for _ in 0..count {
        if four(at)? != 0x0201_4B50 {
            return None;
        }
        let (way, sum, small, large) = (two(at + 10)?, four(at + 16)?, four(at + 20)?, four(at + 24)?);
        let (named, more, words, from) = (two(at + 28)?, two(at + 30)?, two(at + 32)?, four(at + 42)?);
        let name = String::from_utf8_lossy(zip.get(at + 46..at + 46 + named)?).replace('\\', "/");
        at += 46 + named + more + words;
        if !wanted(&name) {
            continue;
        }
        whole += large;
        if large > LARGEST || whole > MOST || four(from)? != 0x0403_4B50 {
            return None;
        }
        let begin = from + 30 + two(from + 26)? + two(from + 28)?;
        let packed = zip.get(begin..begin.checked_add(small)?)?;
        let mut bytes = Vec::new();
        match way {
            0 => bytes.extend(packed),
            8 => _ = flate2::read::DeflateDecoder::new(packed).take(large as u64 + 1).read_to_end(&mut bytes).ok()?,
            _ => return None,
        }
        let mut crc = flate2::Crc::new();
        crc.update(&bytes);
        if bytes.len() != large || crc.sum() as usize != sum {
            return None;
        }
        out.push(Entry { name, bytes });
    }
    // Every backup holds the settings: without them it is some other zip.
    out.iter().any(|e| e.name == "settings.txt").then_some(out)
}

// ---------------------------------------------------------------- to and from the folder

fn all_of(home: &str) -> Vec<Entry> {
    let mut names: Vec<String> = FILES.iter().map(|f| f.to_string()).collect();
    for folder in FOLDERS {
        let mut inside: Vec<String> = std::fs::read_dir(join(home, folder)).into_iter().flatten().flatten().map(|f| format!("{folder}/{}", f.file_name().to_string_lossy())).filter(|n| wanted(n)).collect();
        inside.sort();
        names.extend(inside);
    }
    let mut out: Vec<Entry> = names.into_iter().filter_map(|name| Some(Entry { bytes: std::fs::read(join(home, &name.replace('/', "\\"))).ok().filter(|b| b.len() <= LARGEST)?, name })).collect();
    if let Some(bytes) = crate::kit::own_file().and_then(|f| std::fs::read(f).ok()).filter(|b| !b.is_empty()) {
        out.push(Entry { name: STYLES.into(), bytes });
    }
    out
}

fn save(to: &str) -> bool {
    let all = all_of(&crate::settings::folder());
    all.iter().any(|e| e.name == "settings.txt") && std::fs::write(to, pack(&all)).is_ok()
}

fn stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

const NAMED: &str = "Kept backup ";

/// Puts a new backup among the documents. Answers where it is.
pub fn keep() -> Option<String> {
    let to = join(&known_folder(&FOLDERID_Documents), &format!("{NAMED}{}.zip", stamp()));
    save(&to).then_some(to)
}

fn own_backups() -> String {
    join(&crate::settings::folder(), "backups")
}

fn inside(folder: &str) -> Vec<(String, String)> {
    let names = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.file_name().to_string_lossy().into_owned());
    names.filter_map(|n| Some((join(folder, &n), n.strip_prefix(NAMED)?.strip_suffix(".zip")?.to_string()))).collect()
}

/// The backups there are, the newest first: among the documents, the downloads, and those made before a reset.
pub fn made() -> Vec<(String, String)> {
    let mut all: Vec<_> = [known_folder(&FOLDERID_Documents), known_folder(&FOLDERID_Downloads), own_backups()].iter().flat_map(|f| inside(f)).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1));
    all.truncate(KEPT);
    all
}

fn save_first() -> bool {
    _ = std::fs::create_dir_all(own_backups());
    let ok = save(&join(&own_backups(), &format!("{NAMED}{}.zip", stamp())));
    let mut old = inside(&own_backups());
    old.sort_by(|a, b| b.1.cmp(&a.1));
    old.into_iter().skip(KEPT).for_each(|o| _ = std::fs::remove_file(o.0));
    ok
}

fn later() -> String {
    join(&crate::settings::folder(), "bring-back.zip")
}

fn reset_later() -> String {
    join(&crate::settings::folder(), "reset.txt")
}

/// This file is to be brought back at the next start. False: it is no backup of Kept, and nothing was changed.
pub fn bring(from: &str) -> bool {
    if std::fs::metadata(from).map_or(true, |m| m.len() as usize > MOST) {
        return false;
    }
    let Ok(bytes) = std::fs::read(from) else { return false };
    unpack(&bytes).is_some() && save_first() && std::fs::write(later(), bytes).is_ok()
}

/// Back to how it was at first, at the next start. What there is now is kept as a backup before.
pub fn reset(which: Reset) -> bool {
    save_first() && std::fs::write(reset_later(), format!("{which:?}")).is_ok()
}

/// Before anything is read: does what was asked for.
pub fn begin() {
    let home = crate::settings::folder();
    if let Ok(which) = std::fs::read_to_string(reset_later()) {
        _ = std::fs::remove_file(reset_later());
        clear(&home, if which.trim() == "All" { Reset::All } else { Reset::Settings });
    }
    if let Ok(zip) = std::fs::read(later()) {
        _ = std::fs::remove_file(later());
        if let Some(all) = unpack(&zip) {
            put(&home, &all);
        }
    }
}

/// What the backup does not have was not there when it was made: it goes too, so that all is as it was then.
fn put(home: &str, all: &[Entry]) {
    clear(home, Reset::All);
    for e in all {
        if e.name == STYLES {
            styles(&String::from_utf8_lossy(&e.bytes));
            continue;
        }
        if let Some((folder, _)) = e.name.split_once('/') {
            _ = std::fs::create_dir_all(join(home, folder));
        }
        _ = std::fs::write(join(home, &e.name.replace('/', "\\")), &e.bytes);
    }
}

/// Styles that are not there yet come back; one of the same name that is there stays, since other programs wear it.
fn styles(text: &str) {
    let there = crate::kit::saved();
    for made in text.lines().filter_map(crate::kit::Made::read).filter(|m| !m.name.is_empty()) {
        if !there.iter().any(|t| t.name == made.name) {
            crate::kit::save(&made);
        }
    }
}

fn clear(home: &str, which: Reset) {
    match which {
        Reset::Settings => {
            let file = join(home, "settings.txt");
            let text = std::fs::read(&file).map_or(String::new(), |b| String::from_utf8_lossy(&b).into_owned());
            _ = std::fs::write(&file, text.lines().filter(|l| WORK.iter().any(|w| l.starts_with(w))).map(|l| format!("{l}\n")).collect::<String>());
        }
        Reset::All => {
            FILES.iter().for_each(|f| _ = std::fs::remove_file(join(home, f)));
            FOLDERS.iter().for_each(|f| _ = std::fs::remove_dir_all(join(home, f)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, bytes: &[u8]) -> Entry {
        Entry { name: name.into(), bytes: bytes.into() }
    }

    #[test]
    fn a_zip_holds_what_went_in_and_a_broken_one_changes_nothing() {
        let zip = pack(&[e("settings.txt", &[7; 900]), e("tools/my tool.txt", "قهوة".as_bytes()), e("names.bin", b"private"), e("../x.txt", b"out")]);
        assert_eq!(unpack(&zip).unwrap().iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["settings.txt", "tools/my tool.txt"]);
        for cut in 0..zip.len() {
            assert!(unpack(&zip[..cut]).is_none(), "cut at {cut}");
        }
        for at in 0..zip.len() {
            let mut bad = zip.clone();
            bad[at] ^= 0x55;
            _ = unpack(&bad); // never a panic
        }
        assert!(unpack(&pack(&[e("keys.txt", b"x")])).is_none(), "no settings, no backup");
    }

    #[test]
    fn brought_back_and_reset() {
        let home = join(&std::env::temp_dir().to_string_lossy(), &format!("kept-backup-{}", std::process::id()));
        _ = std::fs::create_dir_all(&home);
        let there = |f: &str| std::fs::read_to_string(join(&home, f)).ok();
        for (f, t) in [("settings.txt", "hidden=1\ncolor=FF0000 C:\\a\nlanguage=ar\n"), ("keys.txt", "k"), ("names.bin", "mine")] {
            _ = std::fs::write(join(&home, f), t);
        }
        clear(&home, Reset::Settings);
        assert_eq!((there("settings.txt").unwrap().as_str(), there("keys.txt").is_some()), ("color=FF0000 C:\\a\nlanguage=ar\n", true));
        put(&home, &[e("settings.txt", b"new"), e("tools/a.txt", b"q")]);
        assert_eq!((there("settings.txt").unwrap().as_str(), there("tools\\a.txt").unwrap().as_str()), ("new", "q"));
        assert!(there("keys.txt").is_none() && there("names.bin").unwrap() == "mine");
        _ = std::fs::remove_dir_all(&home);
    }
}
