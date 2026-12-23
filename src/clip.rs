//! Kept's clipboard history. It is a small run of the same program (`Kept.exe --clip`) that remembers what is copied and
//! shows it in a window of its own when Windows + V is pressed, instead of the one of Windows. Choosing an entry pastes it
//! where the person was typing. When this program is not running, Windows + V is Windows' own again.
//!
//! What it keeps stays on this PC, in files only this Windows account can read. It leaves out what programs mark as
//! private, what a password manager copies, and text that looks like a password, a key or a card number.
use crate::base::*;
use crate::convert::Pixels;
use crate::field::{Field, down};
use crate::files::Com;
use crate::look::*;
use crate::pictures::{self, Picture, Wanted};
use crate::settings::{Settings, folder};
use crate::words::{arabic, tr, trf};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{DEFAULT_CHARSET, LOGFONTW, ClientToScreen, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ValidateRect};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS: PCWSTR = w!("KeptClip");
const WM_TOGGLE: u32 = WM_APP + 1;
/// A picture was read and saved: its entry.
const WM_ADDED: u32 = WM_APP + 2;
/// The picture of a copied file was fetched.
const WM_THUMB: u32 = WM_APP + 3;
/// The settings changed: read them again.
const WM_READ: u32 = WM_APP + 4;
/// Kept's settings ask for the page where the look of this window is chosen.
const WM_SETUP: u32 = WM_APP + 5;
/// The person asked for the list of fonts.
const WM_FONT: u32 = WM_APP + 6;
const T_SAVE: usize = 1;
const T_PASTE: usize = 2;
const T_AGAIN: usize = 3;
/// Marks the keys this program presses itself, so that it does not answer to them.
const MINE: usize = 0x4B43_6C70;
const GAP: f32 = 6.;
const THUMB: f32 = 96.;

const CF_TEXT16: u32 = 13; // CF_UNICODETEXT
const CF_PICTURE: u32 = 8; // CF_DIB
const CF_FILES: u32 = 15; // CF_HDROP

// ---------------------------------------------------------------- what is kept, without Windows

pub const MOST: usize = 300;
pub const MOST_PICTURES: usize = 60;
/// The longest text that is kept, in the units Windows counts in.
pub const LONGEST: usize = 50_000;
const MOST_LETTERS: usize = 4_000_000;
const DAYS: u64 = 30 * 86_400_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Text,
    Files,
    Picture,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Clip {
    pub kind: Kind,
    /// The text. For files: one path a line. For a picture: its size, such as "1920 × 1080".
    pub text: String,
    /// When it was copied last, in milliseconds since 1970.
    pub time: u64,
    /// For a picture: the name of its files.
    pub mark: String,
    /// Stays until the person removes it.
    pub pinned: bool,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A guess, on purpose a wide one: one word that mixes kinds of characters the way passwords and keys do, a private key,
/// or a payment card number. The same rule as in Typt.
pub fn looks_secret(text: &str) -> bool {
    let s = text.trim();
    if s.contains("PRIVATE KEY-----") {
        return true;
    }
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    if (13..=23).contains(&n) && chars.iter().all(|c| c.is_ascii_digit() || *c == ' ' || *c == '-') {
        let digits: Vec<u32> = chars.iter().rev().filter_map(|c| c.to_digit(10)).collect();
        let sum: u32 = digits.iter().enumerate().map(|(i, &d)| if i % 2 == 1 { if d * 2 > 9 { d * 2 - 9 } else { d * 2 } } else { d }).sum();
        if (13..=19).contains(&digits.len()) && sum.is_multiple_of(10) {
            return true;
        }
    }
    if !(8..=200).contains(&n) {
        return false;
    }
    let (mut up, mut low, mut digit, mut sign, mut turns, mut last) = (0, 0, 0, 0, 0, 9);
    for &c in &chars {
        if c.is_whitespace() || c as u32 > 126 {
            return false;
        }
        let kind = if c.is_ascii_uppercase() {
            up += 1;
            0
        } else if c.is_ascii_lowercase() {
            low += 1;
            1
        } else if c.is_ascii_digit() {
            digit += 1;
            2
        } else {
            sign += 1;
            3
        };
        turns += (kind != last) as i32;
        last = kind;
    }
    // Links, paths and colours.
    if s.contains("://") || s.starts_with("www.") || s.starts_with("\\\\") || (chars[1] == ':' && chars[2] == '\\') || chars[0] == '/' || chars[0] == '#' {
        return false;
    }
    let (at, dot) = (s.find('@'), s.rfind('.'));
    // An address.
    if let (Some(at), Some(dot)) = (at, dot)
        && at > 0
        && dot > at + 1
        && (3..=7).contains(&(n - dot))
        && !s[at + 1..].contains('@')
    {
        return false;
    }
    // A file name.
    if let Some(dot) = dot
        && dot > 0
        && (3..=6).contains(&(n - dot))
        && s[dot + 1..].chars().all(|c| c.is_ascii_alphanumeric())
        && sign <= 4
    {
        return false;
    }
    if digit == 0 && sign == 0 {
        return false;
    }
    let kinds = (up > 0) as i32 + (low > 0) as i32 + (digit > 0) as i32 + (sign > 0) as i32;
    if kinds >= 3 { turns >= 3 } else { n >= 20 && digit > 0 && (low > 0 || up > 0) && turns >= 6 } // the second: long keys and tokens
}

/// The list as it is written to disk, before it is locked.
pub fn write_list(list: &[Clip]) -> Vec<u8> {
    let mut out = b"1\n".to_vec();
    for c in list {
        let kind = match c.kind {
            Kind::Text => 't',
            Kind::Files => 'f',
            Kind::Picture => 'i',
        };
        out.extend(format!("{kind} {} {} {} {}\n", c.time, c.pinned as u8, if c.mark.is_empty() { "-" } else { &c.mark }, c.text.len()).bytes());
        out.extend(c.text.bytes());
        out.push(b'\n');
    }
    out
}

/// Reads as far as the file makes sense.
pub fn read_list(data: &[u8]) -> Vec<Clip> {
    let mut list = Vec::new();
    let Some(mut at) = data.iter().position(|&b| b == b'\n').map(|p| p + 1) else { return list };
    while at < data.len() && list.len() < MOST * 2 {
        let Some(end) = data[at..].iter().position(|&b| b == b'\n').map(|p| p + at) else { break };
        let head = String::from_utf8_lossy(&data[at..end]).into_owned();
        let parts: Vec<&str> = head.split(' ').collect();
        let [kind, time, pinned, mark, length] = parts[..] else { break };
        let (Ok(time), Ok(length)) = (time.parse::<u64>(), length.parse::<usize>()) else { break };
        let kind = match kind {
            "t" => Kind::Text,
            "f" => Kind::Files,
            "i" => Kind::Picture,
            _ => break,
        };
        let Some(text) = data.get(end + 1..end + 1 + length).and_then(|t| std::str::from_utf8(t).ok()) else { break };
        list.push(Clip { kind, text: text.into(), time, mark: if mark == "-" { String::new() } else { mark.into() }, pinned: pinned == "1" });
        at = end + 1 + length + 1;
    }
    list
}

/// Lets go of what is too old or too much. Pinned entries always stay. Answers the pictures whose files can go.
pub fn trim(list: &mut Vec<Clip>, now: u64) -> Vec<String> {
    let (mut count, mut pictures, mut letters) = (0, 0, 0);
    let mut gone = Vec::new();
    list.retain(|c| {
        if c.pinned {
            return true;
        }
        count += 1;
        letters += c.text.len();
        let picture = c.kind == Kind::Picture;
        pictures += picture as usize;
        let stays = count <= MOST && letters <= MOST_LETTERS && c.time + DAYS >= now && (!picture || pictures <= MOST_PICTURES);
        if !stays && picture {
            gone.push(c.mark.clone());
        }
        stays
    });
    gone
}

/// Puts it first. The same thing copied again moves up and keeps its pin.
pub fn add(list: &mut Vec<Clip>, mut clip: Clip, now: u64) -> Vec<String> {
    if let Some(i) = list.iter().position(|c| c.kind == clip.kind && c.text == clip.text && c.mark == clip.mark) {
        clip.pinned |= list.remove(i).pinned;
    }
    clip.time = now;
    list.insert(0, clip);
    trim(list, now)
}

pub const TABS: [&str; 6] = ["All", "Pinned", "Text", "Pictures", "Files", "Emoji"];
/// The tab that holds no history but every emoji.
pub const EMOJI: usize = 5;
/// How many emoji stand in a row.
const ACROSS: usize = 8;

/// Files that Windows can show as a picture: a copied one is shown, not only named.
pub fn shows_picture(path: &str) -> bool {
    let kind = extension(path);
    // Only what Windows has a picture for by itself. For the rest it would hand over a big blank page.
    crate::convert::KINDS.contains(&kind.as_str()) || [".mp4", ".mov", ".mkv", ".webm", ".avi", ".wmv"].contains(&kind.as_str())
}

/// Every emoji whose name holds each word that was typed, those that start with it first. The flags of countries are left
/// out, as Windows draws them as two letters, and so are emoji newer than its font knows.
pub fn emoji_fitting(typed: &str) -> Vec<&'static emojis::Emoji> {
    let wanted: Vec<String> = typed.to_lowercase().split_whitespace().map(String::from).collect();
    let mut first = Vec::new();
    let mut rest = Vec::new();
    for e in emojis::iter().filter(|e| e.emoji_version().major() <= 15 && !e.as_str().chars().any(|c| matches!(c, '\u{1F1E6}'..='\u{1F1FF}' | '\u{E0020}'..='\u{E007F}'))) {
        if wanted.is_empty() {
            first.push(e);
            continue;
        }
        let name = e.name().to_lowercase();
        let has = |w: &String| name.contains(w.as_str()) || e.shortcodes().any(|c| c.contains(w.as_str()));
        if wanted.iter().all(has) {
            if name.starts_with(wanted[0].as_str()) || e.shortcodes().any(|c| c.starts_with(wanted[0].as_str())) { first.push(e) } else { rest.push(e) }
        }
    }
    // The one that is called exactly that comes before all others: "fire" before "fire engine".
    first.sort_by_key(|e| e.name() != wanted.join(" "));
    first.extend(rest);
    first
}

/// Which entries are shown: those of the tab that hold every word that was typed.
pub fn fitting(list: &[Clip], typed: &str, tab: usize) -> Vec<usize> {
    let wanted = words(typed);
    let mut folded = String::new();
    (0..list.len())
        .filter(|&i| {
            let c = &list[i];
            let in_tab = match tab {
                1 => c.pinned,
                2 => c.kind == Kind::Text,
                3 => c.kind == Kind::Picture,
                4 => c.kind == Kind::Files,
                _ => true,
            };
            in_tab
                && (wanted.is_empty() || {
                    fold_into(&c.text, &mut folded);
                    matches(&folded, &wanted)
                })
        })
        .collect()
}

/// What a row shows of a text: the start of it, on one line.
pub fn preview(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().take(400 - out.chars().count().min(400)));
        if out.len() >= 400 {
            break;
        }
    }
    out
}

/// What the clipboard holds as a picture, as a .bmp file. Empty: it makes no sense.
pub fn bmp_file(dib: &[u8]) -> Vec<u8> {
    let number = |at: usize| dib.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) as usize;
    let (head, bits, compression, used) = (number(0), number(14) & 0xFFFF, number(16), number(32));
    if dib.len() < 40 || head < 40 || head > dib.len() || bits > 32 {
        return Vec::new();
    }
    let mut palette = if used != 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
    if palette > 256 {
        palette = 0;
    }
    let offset = head + palette * 4 + if compression == 3 && head == 40 { 12 } else { 0 };
    if offset >= dib.len() {
        return Vec::new();
    }
    let mut out = b"BM".to_vec();
    out.extend(((14 + dib.len()) as u32).to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(((14 + offset) as u32).to_le_bytes());
    out.extend(dib);
    out
}

/// A picture for programs that cannot read PNG: on white, the last line first.
pub fn dib(p: &Pixels) -> Vec<u8> {
    let (w, h) = (p.width as usize, p.height as usize);
    let mut out = Vec::with_capacity(40 + w * h * 4);
    for (number, size) in [(40u32, 4), (p.width, 4), (p.height, 4), (1, 2), (32, 2), (0, 4), ((w * h * 4) as u32, 4), (0, 4), (0, 4), (0, 4), (0, 4)] {
        out.extend(&number.to_le_bytes()[..size]);
    }
    let on = |c: u8, a: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8;
    for line in p.data.chunks_exact(w * 4).rev() {
        for px in line.chunks_exact(4) {
            out.extend([on(px[0], px[3]), on(px[1], px[3]), on(px[2], px[3]), 255]);
        }
    }
    out
}

/// "now", "5 min", "3 h", "2 d".
pub fn ago(now: u64, then: u64) -> String {
    let minutes = now.saturating_sub(then) / 60_000;
    match minutes {
        0 => tr("now").to_string(),
        1..60 => trf("{} min", &[&minutes.to_string()]),
        60..1440 => trf("{} h", &[&(minutes / 60).to_string()]),
        _ => trf("{} d", &[&(minutes / 1440).to_string()]),
    }
}

/// A name for the files of a picture, from what is in it.
pub fn mark_of(data: &[u8]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for chunk in data.chunks(8) {
        let mut eight = [0u8; 8];
        eight[..chunk.len()].copy_from_slice(chunk);
        hash = (hash ^ u64::from_le_bytes(eight)).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23);
    }
    format!("{hash:016x}{:08x}", data.len() as u32)
}

/// "1920 × 1080" back into numbers.
fn dimensions(text: &str) -> (f32, f32) {
    let mut numbers = text.split(" × ").filter_map(|n| n.parse::<f32>().ok());
    (numbers.next().unwrap_or(1.).max(1.), numbers.next().unwrap_or(1.).max(1.))
}

// ---------------------------------------------------------------- a look of its own

/// The whole looks, as Kept's settings offer them: the name, the shapes, the colours, whether it is always dark, and
/// what is behind the window.
pub const WHOLE: [(&str, Style, usize, bool, usize); 8] = [
    ("Windows", Style::Windows, 0, false, 0),
    ("Mac", Style::Mac, 0, false, 0),
    ("Liquid", Style::Mac, 5, false, 3),
    ("Aero", Style::Aero, 10, false, 3),
    ("Vista", Style::Aero, 11, true, 3),
    ("Sand", Style::Windows, 2, false, 1),
    ("Midnight", Style::Mac, 7, true, 2),
    ("Kashkool", Style::Kashkool, 9, false, 1),
];
pub const TEXT_SIZES: [(f32, &str); 5] = [(0.9, "Small"), (1., "Normal"), (1.1, "Large"), (1.25, "Larger"), (1.5, "Largest")];
/// How big the window is, before the zoom of the screen.
pub const SIZES: [(&str, f32, f32); 3] = [("Small", 340., 460.), ("Normal", 400., 560.), ("Large", 480., 680.)];
pub const PLACES: [&str; 4] = ["Where I type", "At the mouse", "Middle of the screen", "Bottom corner"];

/// What the person chose for this window alone. It is kept in a file of its own, `clipboard\look.txt`, as Kept writes
/// its settings whole and would not know these lines.
#[derive(Clone, PartialEq, Debug)]
pub struct Own {
    /// Looks like Kept does, whatever that is set to. Then `theme` waits unused.
    pub same: bool,
    pub theme: Theme,
    /// A place in SIZES.
    pub size: usize,
    /// A place in PLACES.
    pub place: usize,
}
impl Default for Own {
    fn default() -> Self {
        Own { same: true, theme: Theme::default(), size: 1, place: 0 }
    }
}

pub fn read_look(text: &str) -> Own {
    let mut own = Own::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let (value, t) = (value.trim(), &mut own.theme);
        let n = value.parse::<i32>().unwrap_or(0);
        match key.trim() {
            "same" => own.same = n != 0,
            "style" => t.style = [Style::Windows, Style::Mac, Style::Kashkool, Style::Aero][n.clamp(0, 3) as usize],
            "back" => t.back = n.clamp(0, 3) as usize,
            "dark" => t.dark = Some(n != 0),
            "palette" => t.palette = n.clamp(0, PALETTES.len() as i32 - 1) as usize,
            "accent" => t.accent = u32::from_str_radix(value, 16).ok().filter(|c| *c <= 0xFFFFFF),
            "font" => t.font = value.chars().take(64).collect(),
            "text" => t.text = n.clamp(85, 150) as f32 / 100.,
            "size" => own.size = n.clamp(0, SIZES.len() as i32 - 1) as usize,
            "place" => own.place = n.clamp(0, PLACES.len() as i32 - 1) as usize,
            _ => {}
        }
    }
    own
}

pub fn write_look(own: &Own) -> String {
    let t = &own.theme;
    let mut text = format!("same={}\nstyle={}\nback={}\npalette={}\ntext={}\nsize={}\nplace={}\n", own.same as i32, t.style as i32, t.back, t.palette, (t.text * 100.).round() as i32, own.size, own.place);
    if let Some(dark) = t.dark {
        text += &format!("dark={}\n", dark as i32);
    }
    if let Some(accent) = t.accent {
        text += &format!("accent={accent:06X}\n");
    }
    if !t.font.is_empty() {
        text += &format!("font={}\n", t.font);
    }
    text
}

/// What one press on the page of looks changes: the group, and the place in it.
pub fn choose(own: &mut Own, kept: &Theme, group: usize, i: usize) {
    // Anything about the look makes it this window's own, starting from what Kept looks like now.
    if own.same && group <= FONT {
        own.theme = kept.clone();
    }
    let t = &mut own.theme;
    match group {
        SAME => return own.same = !own.same,
        LOOK if i < WHOLE.len() => {
            let (_, style, palette, dark, back) = WHOLE[i];
            (t.style, t.palette, t.accent, t.back, t.dark) = (style, palette, None, back, dark.then_some(true));
        }
        LIGHT => t.dark = [None, Some(false), Some(true)][i.min(2)],
        PALETTE => t.palette = i.min(PALETTES.len() - 1),
        ACCENT => t.accent = i.checked_sub(1).and_then(|i| crate::paint::FOLDER_COLORS.get(i)).map(|c| c.1),
        BACK => t.back = i.min(3),
        FONT => t.font.clear(),
        TEXT => t.text = TEXT_SIZES[i.min(TEXT_SIZES.len() - 1)].0,
        SIZE => own.size = i.min(SIZES.len() - 1),
        PLACE => own.place = i.min(PLACES.len() - 1),
        _ => {}
    }
    if group <= FONT {
        own.same = false;
    }
}
pub const SAME: usize = 0;
pub const LOOK: usize = 1;
pub const LIGHT: usize = 2;
pub const PALETTE: usize = 3;
pub const ACCENT: usize = 4;
pub const BACK: usize = 5;
pub const TEXT: usize = 6;
pub const FONT: usize = 7;
pub const SIZE: usize = 8;
pub const PLACE: usize = 9;

// ---------------------------------------------------------------- on disk, locked

fn place() -> String {
    let path = join(&folder(), "clipboard");
    _ = std::fs::create_dir_all(&path);
    path
}

/// Locks or unlocks with the Windows account of the person: nobody else, and no other PC, can read it back.
pub fn locked(data: &[u8], lock: bool) -> Option<Vec<u8>> {
    unsafe {
        let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut to = CRYPT_INTEGER_BLOB::default();
        if lock {
            CryptProtectData(&from, w!("Kept"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        } else {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        }
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        std::ptr::write_bytes(to.pbData, 0, to.cbData as usize);
        _ = LocalFree(Some(HLOCAL(to.pbData as *mut _)));
        Some(out)
    }
}

/// All of it or none: a power cut leaves the old file.
fn write_whole(path: &str, data: &[u8]) -> bool {
    let fresh = format!("{path}.new");
    if std::fs::write(&fresh, data).is_ok() && std::fs::rename(&fresh, path).is_ok() {
        return true;
    }
    _ = std::fs::remove_file(&fresh);
    false
}

fn read_locked(name: &str) -> Option<Vec<u8>> {
    locked(&std::fs::read(join(&place(), name)).ok()?, false)
}

fn forget_picture(mark: &str) {
    for end in ["bin", "thumb"] {
        _ = std::fs::remove_file(join(&place(), &format!("{mark}.{end}")));
    }
}

// ---------------------------------------------------------------- pictures

/// Opens the bytes of a picture file. `most`: made smaller until it fits.
fn decode(bytes: &[u8], most: Option<(u32, u32)>) -> Result<Pixels> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = f.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let frame = f.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?.GetFrame(0)?;
        let plain = f.CreateFormatConverter()?;
        plain.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let mut source: IWICBitmapSource = plain.cast()?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        if let Some((w, h)) = most {
            let k = (w as f64 / width.max(1) as f64).min(h as f64 / height.max(1) as f64);
            if k < 1. {
                let smaller = f.CreateBitmapScaler()?;
                smaller.Initialize(&source, ((width as f64 * k) as u32).max(1), ((height as f64 * k) as u32).max(1), WICBitmapInterpolationModeFant)?;
                source = smaller.cast()?;
                source.GetSize(&mut width, &mut height)?;
            }
        }
        let bytes = width as u64 * height as u64 * 4;
        if bytes == 0 || bytes > 1 << 30 {
            return Err(Error::from_hresult(E_OUTOFMEMORY));
        }
        let mut data = vec![0u8; bytes as usize];
        source.CopyPixels(std::ptr::null(), width * 4, &mut data)?;
        Ok(Pixels { width, height, data, dpi: 96. })
    }
}

/// On a thread of its own: saves the picture and a small one for the list, then tells the window.
fn keep_picture(window: Win, data: Vec<u8>, png: bool) {
    let _com = Com::start();
    let file = if png { data } else { bmp_file(&data) };
    if file.is_empty() {
        return;
    }
    let Ok(full) = decode(&file, None) else { return };
    let mark = mark_of(&full.data);
    let (bin, thumb) = (join(&place(), &format!("{mark}.bin")), join(&place(), &format!("{mark}.thumb")));
    if !exists(&bin) || !exists(&thumb) {
        let Ok(png) = (if png { Ok(file) } else { full.bytes(false) }) else { return };
        let Ok(small) = decode(&png, Some((560, THUMB as u32 * 2))) else { return };
        let mut pixels = Vec::with_capacity(8 + small.data.len());
        pixels.extend(small.width.to_le_bytes());
        pixels.extend(small.height.to_le_bytes());
        // Ready for drawing: the colours already multiplied by how solid they are.
        pixels.extend(small.data.chunks_exact(4).flat_map(|p| [(p[0] as u32 * p[3] as u32 / 255) as u8, (p[1] as u32 * p[3] as u32 / 255) as u8, (p[2] as u32 * p[3] as u32 / 255) as u8, p[3]]));
        let (Some(png), Some(pixels)) = (locked(&png, true), locked(&pixels, true)) else { return };
        if !write_whole(&bin, &png) || !write_whole(&thumb, &pixels) {
            return;
        }
    }
    window.send(WM_ADDED, 0, Clip { kind: Kind::Picture, text: format!("{} × {}", full.width, full.height), mark, ..Default::default() });
}

// ---------------------------------------------------------------- the clipboard of Windows

unsafe fn grab(format: u32, most: usize) -> Vec<u8> {
    unsafe {
        let Ok(handle) = GetClipboardData(format) else { return Vec::new() };
        let memory = HGLOBAL(handle.0);
        let size = GlobalSize(memory);
        if size == 0 || size > most {
            return Vec::new();
        }
        let p = GlobalLock(memory) as *const u8;
        if p.is_null() {
            return Vec::new();
        }
        let out = std::slice::from_raw_parts(p, size).to_vec();
        _ = GlobalUnlock(memory);
        out
    }
}

fn format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

/// The program that put something on the clipboard, such as "photoshop.exe".
fn owner() -> String {
    unsafe {
        let Ok(window) = GetClipboardOwner() else { return String::new() };
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else { return String::new() };
        let mut name = [0u16; 1024];
        let mut size = name.len() as u32;
        let got = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut size).is_ok();
        _ = CloseHandle(handle);
        if got { leaf(&text(&name)).to_lowercase() } else { String::new() }
    }
}

/// Their copies are never kept.
const KEEPERS: [&str; 12] = ["1password", "bitwarden", "keepass", "dashlane", "lastpass", "nordpass", "protonpass", "proton pass", "enpass", "roboform", "keeper", "authenticator"];
/// Design programs only draw their picture when somebody asks, which can hang them on a big artwork. Theirs are left alone.
const DESIGN: [&str; 10] = ["illustrator", "photoshop", "indesign", "afterfx", "premiere", "coreldrw", "affinity", "designer.exe", "acrobat", "blender"];

fn put(window: HWND, parts: Vec<(u32, Vec<u8>)>) -> bool {
    unsafe {
        let mut tries = 0;
        while OpenClipboard(Some(window)).is_err() {
            tries += 1;
            if tries > 8 {
                return false;
            }
            Sleep(20);
        }
        _ = EmptyClipboard();
        let mut ok = false;
        for (format, data) in parts {
            let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { continue };
            let p = GlobalLock(memory) as *mut u8;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                _ = GlobalUnlock(memory);
            }
            if SetClipboardData(format, Some(HANDLE(memory.0))).is_ok() {
                ok = true;
            } else {
                _ = GlobalFree(Some(memory));
            }
        }
        _ = CloseClipboard();
        ok
    }
}

fn wide_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(|u| u.to_le_bytes()).collect()
}

/// The clipboard as a list of files, the way File Explorer writes it.
pub fn files_block(paths: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for n in [20u32, 0, 0, 0, 1] {
        out.extend(n.to_le_bytes());
    }
    for p in paths {
        out.extend(wide_bytes(p));
    }
    out.extend([0, 0]);
    out
}

// ---------------------------------------------------------------- on and off, used by Kept

fn title() -> String {
    format!("Kept Clipboard {}", crate::VERSION)
}

pub fn is_on() -> bool {
    unsafe { FindWindowW(CLASS, None).is_ok() }
}

/// Makes the helper run when the settings ask for it, now and with every sign-in, and end when they do not. A helper of
/// an older version makes room for this one. Answers whether it now is as the settings say.
pub fn sync(settings: &Settings) -> bool {
    let wanted = settings.clipboard;
    crate::switch::start_with_windows("KeptClip", wanted.then(|| format!("\"{}\" --clip", own_path())).as_deref());
    unsafe {
        if let Ok(window) = FindWindowW(CLASS, None) {
            let mut name = [0u16; 128];
            let length = GetWindowTextW(window, &mut name) as usize;
            if !wanted || String::from_utf16_lossy(&name[..length]) != title() {
                _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
                for _ in 0..40 {
                    if !is_on() {
                        break;
                    }
                    Sleep(50);
                }
            } else {
                _ = PostMessageW(Some(window), WM_READ, WPARAM(0), LPARAM(0));
            }
        }
    }
    if wanted && !is_on() {
        crate::shell::open_with(None, None, own_path(), "--clip", "");
        for _ in 0..40 {
            if is_on() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    is_on() == wanted
}

// ---------------------------------------------------------------- Windows + V

static PANEL: AtomicIsize = AtomicIsize::new(0);
static V_HELD: AtomicBool = AtomicBool::new(false);

fn press(key: u16, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(key), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: MINE, ..Default::default() } } }
}

/// Windows shows this every key before any program gets it. It must be quick, and it only ever holds back one thing:
/// the V that is pressed while a Windows key is down, and nothing else is.
unsafe extern "system" fn watch(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != MINE && k.vkCode == 0x56 {
                let held = |key: VIRTUAL_KEY| GetAsyncKeyState(key.0 as i32) < 0;
                if matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
                    if (held(VK_LWIN) || held(VK_RWIN)) && ![VK_CONTROL, VK_SHIFT, VK_MENU].into_iter().any(held) {
                        if !V_HELD.swap(true, Ordering::Relaxed) {
                            // Windows opens its Start when the Windows key goes up with nothing in between, and it never
                            // sees this V. So a key that means nothing goes in between.
                            let keys = [press(0xE8, false), press(0xE8, true)];
                            SendInput(&keys, size_of::<INPUT>() as i32);
                            _ = PostMessageW(Some(HWND(PANEL.load(Ordering::Relaxed) as *mut _)), WM_TOGGLE, WPARAM(0), LPARAM(0));
                        }
                        return LRESULT(1);
                    }
                } else if V_HELD.swap(false, Ordering::Relaxed) {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

// ---------------------------------------------------------------- the window

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Use(usize),
    Pin(usize),
    Drop(usize),
    Tab(usize),
    Emoji(usize),
    Clear,
    /// The page where the look of this window is chosen, and back.
    Setup,
    /// A choice on that page: the group, and the place in it.
    Set(usize, usize),
}

struct Panel {
    hwnd: HWND,
    canvas: Canvas,
    look: Look,
    /// How much bigger than usual the person wants text.
    text: f32,
    field: Field,
    list: Vec<Clip>,
    shown: Vec<usize>,
    /// Where each shown row starts, and where the last one ends.
    tops: Vec<f32>,
    chosen: usize,
    scroll: f32,
    tab: usize,
    thumbs: HashMap<String, Option<ID2D1Bitmap>>,
    zones: Vec<(Rect, Act)>,
    hot: Option<Act>,
    /// "Clear all", after the first of two presses.
    armed: bool,
    /// The window the person was in, which gets the paste.
    before: HWND,
    /// What this program put on the clipboard itself.
    own: u32,
    tries: u32,
    unsaved: bool,
    /// The emoji tab: what it shows, and the ones used lately, which come first.
    emoji: Vec<&'static str>,
    recent: Vec<String>,
    /// An emoji that is about to be typed into the window the person was in.
    typing: Option<String>,
    /// Where the window stands when it is not moving.
    home: (i32, i32),
    /// The look this window was given for itself.
    choice: Own,
    /// The page of looks is shown instead of the entries.
    setup: bool,
    /// The list of fonts of Windows is open, which must not send this window away.
    asking: bool,
    /// Where the typing was when the window was asked for, with the height of the line, and where the mouse was.
    caret: Option<(POINT, i32)>,
    mouse: POINT,
}

/// One line of the page of looks.
enum Row {
    Switch(&'static str, &'static str, bool),
    Chips(String, usize, Vec<(String, bool)>),
    /// Round spots of two colours: the ground and what stands out on it.
    Spots(&'static str, usize, Vec<(Color, Color, bool)>),
}

thread_local! {
    static THE: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Panel) -> R) -> Option<R> {
    THE.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

impl Panel {
    fn redraw(&self) {
        unsafe { _ = InvalidateRect(Some(self.hwnd), None, false) }
    }

    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    fn changed(&mut self) {
        self.unsaved = true;
        unsafe { _ = SetTimer(Some(self.hwnd), T_SAVE, 2000, None) }
        if self.visible() {
            self.filter(false);
        }
    }

    fn save(&mut self) {
        if std::mem::take(&mut self.unsaved)
            && let Some(data) = locked(&write_list(&self.list), true)
        {
            write_whole(&join(&place(), "list.bin"), &data);
        }
    }

    fn take(&mut self, clip: Clip) {
        for mark in add(&mut self.list, clip, now()) {
            forget_picture(&mark);
            self.thumbs.remove(&mark);
        }
        self.changed();
    }

    /// Something new is on the clipboard of Windows.
    fn seen(&mut self) {
        unsafe {
            if GetClipboardSequenceNumber() == self.own {
                return;
            }
            // What a program marks as not for a history, as password managers do.
            if [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")].into_iter().any(|name| IsClipboardFormatAvailable(format(name)).is_ok()) {
                return;
            }
            let who = owner();
            if KEEPERS.iter().any(|k| who.contains(k)) {
                return;
            }
            if OpenClipboard(Some(self.hwnd)).is_err() {
                // Another program is still writing. A moment later it is done.
                if self.tries < 6 {
                    self.tries += 1;
                    SetTimer(Some(self.hwnd), T_AGAIN, 80, None);
                }
                return;
            }
            self.tries = 0;
            let (may, png) = (format(w!("CanIncludeInClipboardHistory")), format(w!("PNG")));
            if IsClipboardFormatAvailable(may).is_ok() && grab(may, 64).get(..4).is_some_and(|v| v == [0; 4]) {
                _ = CloseClipboard();
                return;
            }
            let mut clip = Clip::default();
            let mut picture = None;
            if IsClipboardFormatAvailable(CF_FILES).is_ok() {
                clip.kind = Kind::Files;
                if let Ok(handle) = GetClipboardData(CF_FILES) {
                    let files = HDROP(handle.0);
                    let mut paths = Vec::new();
                    for i in 0..DragQueryFileW(files, u32::MAX, None).min(200) {
                        let mut path = [0u16; 2048];
                        let length = DragQueryFileW(files, i, Some(&mut path)) as usize;
                        paths.push(String::from_utf16_lossy(&path[..length]));
                    }
                    clip.text = paths.join("\n");
                }
            } else if IsClipboardFormatAvailable(CF_TEXT16).is_ok() {
                let bytes = grab(CF_TEXT16, LONGEST * 2 + 2);
                let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
                clip.text = text(&units);
            } else if !DESIGN.iter().any(|d| who.contains(d)) {
                if IsClipboardFormatAvailable(png).is_ok() {
                    picture = Some((grab(png, 64 << 20), true)).filter(|p| !p.0.is_empty());
                }
                if picture.is_none() && IsClipboardFormatAvailable(CF_PICTURE).is_ok() {
                    picture = Some((grab(CF_PICTURE, 140 << 20), false)).filter(|p| !p.0.is_empty());
                }
            }
            _ = CloseClipboard();
            if let Some((data, png)) = picture {
                let window = Win::of(self.hwnd);
                std::thread::spawn(move || keep_picture(window, data, png));
                return;
            }
            if clip.text.trim().is_empty() || (clip.kind == Kind::Text && looks_secret(&clip.text)) {
                return;
            }
            self.take(clip);
        }
    }

    fn filter(&mut self, fresh: bool) {
        if self.tab == EMOJI {
            let typed = self.field.text();
            // With nothing typed, the ones used lately come first.
            self.emoji = if typed.trim().is_empty() { self.recent.iter().filter_map(|r| emojis::get(r)).map(|e| e.as_str()).collect() } else { Vec::new() };
            self.emoji.extend(emoji_fitting(&typed).into_iter().map(|e| e.as_str()));
            self.shown.clear();
            self.tops.clear();
            if fresh {
                (self.chosen, self.scroll) = (0, 0.);
            }
            self.chosen = self.chosen.min(self.emoji.len().saturating_sub(1));
            self.armed = false;
            return self.redraw();
        }
        let chosen = self.shown.get(self.chosen).and_then(|&i| self.list.get(i)).cloned();
        self.shown = fitting(&self.list, &self.field.text(), self.tab);
        // The choice stays on the same entry while the list changes under it.
        self.chosen = if fresh { 0 } else { chosen.and_then(|c| self.shown.iter().position(|&i| self.list[i] == c)).unwrap_or(self.chosen.min(self.shown.len().saturating_sub(1))) };
        if fresh {
            self.scroll = 0.;
        }
        self.armed = false;
        self.arrange();
        self.redraw();
    }

    /// Reads again what may have changed since the last time: the look, the font, the language.
    fn refresh(&mut self) {
        let settings = Settings::load();
        crate::words::choose(&settings.language);
        self.choice = std::fs::read_to_string(join(&place(), "look.txt")).map_or(Own::default(), |t| read_look(&t));
        let theme = if self.choice.same { settings.theme } else { self.choice.theme.clone() };
        self.dress(&theme);
    }

    /// Puts on a look: the colours, the fonts, and what Windows shows behind the window and around it.
    fn dress(&mut self, theme: &Theme) {
        self.look = Look::read(theme);
        unsafe {
            let dark = BOOL::from(self.look.dark);
            _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
            let behind = if !self.look.glass { DWMSBT_NONE } else if self.look.near { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_MAINWINDOW };
            let got = DwmSetWindowAttribute(self.hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &behind as *const _ as *const _, 4).is_ok();
            if !(got && self.canvas.glass()) {
                self.look.solid();
            }
            let all = if self.look.glass { -1 } else { 0 };
            _ = DwmExtendFrameIntoClientArea(self.hwnd, &MARGINS { cxLeftWidth: all, cxRightWidth: all, cyTopHeight: all, cyBottomHeight: all });
            // Rounded corners on a Windows that has them, square ones for a look that is square.
            let corners = if self.look.radius == 0. { DWMWCP_DONOTROUND } else { DWMWCP_ROUND };
            _ = DwmSetWindowAttribute(self.hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const _ as *const _, 4);
        }
        self.text = theme.text;
        _ = self.canvas.set_fonts(theme);
    }

    /// A corner of this roundness, or a square one in a look that is square.
    fn round(&self, radius: f32) -> f32 {
        if self.look.radius == 0. { 0. } else { radius }
    }

    /// Puts the window where the person wants it, `far` below that while it arrives or leaves.
    fn settle(&mut self, far: i32) {
        unsafe {
            let s = self.canvas.scale();
            let (mut at, mut below) = (self.mouse, 12);
            if self.choice.place == 0 && let Some((caret, tall)) = self.caret {
                (at, below) = (caret, tall + 6);
            }
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut screen);
            let area = screen.rcWork;
            let (_, wide, tall) = SIZES[self.choice.size.min(SIZES.len() - 1)];
            let (w, h) = (((wide * s) as i32).min(area.right - area.left - 16), ((tall * s) as i32).min(area.bottom - area.top - 16));
            let (mut x, mut y) = match self.choice.place {
                2 => ((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2),
                3 => (if arabic() { area.left + 12 } else { area.right - w - 12 }, area.bottom - h - 12),
                // Beside the place where the person types, when Windows knows it, else beside the mouse.
                _ => (if arabic() { at.x - w } else { at.x }, if at.y + below + h > area.bottom - 8 { at.y - h - 8 } else { at.y + below }),
            };
            x = x.clamp(area.left + 8, (area.right - w - 8).max(area.left + 8));
            y = y.clamp(area.top + 8, (area.bottom - h - 8).max(area.top + 8));
            self.home = (x, y);
            _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y + far, w, h, SWP_NOACTIVATE);
            self.canvas.resize();
        }
    }

    /// A choice on the page of looks: it is kept, and the window changes at once.
    fn set(&mut self, group: usize, i: usize) {
        if group == FONT && i == 1 {
            // The list of fonts is a window of Windows, which is asked for once this press is done with.
            unsafe { _ = PostMessageW(Some(self.hwnd), WM_FONT, WPARAM(0), LPARAM(0)) }
            return;
        }
        choose(&mut self.choice, &Settings::load().theme, group, i);
        self.wear();
    }

    /// Keeps what was chosen, and shows it.
    fn wear(&mut self) {
        _ = std::fs::write(join(&place(), "look.txt"), write_look(&self.choice));
        let theme = if self.choice.same { Settings::load().theme } else { self.choice.theme.clone() };
        self.dress(&theme);
        self.settle(0);
        self.arrange();
        self.redraw();
    }

    /// The lines of the page of looks, as they are now.
    fn rows(&self) -> Vec<Row> {
        let kept = Settings::load().theme;
        let t = if self.choice.same { &kept } else { &self.choice.theme };
        let whole = WHOLE.iter().position(|p| p.1 == t.style && p.2 == t.palette && (p.3 == (t.dark == Some(true)) || !p.3));
        let chips = |names: &[&str], chosen: Option<usize>| names.iter().enumerate().map(|(i, n)| (n.to_string(), chosen == Some(i))).collect::<Vec<_>>();
        let dark = self.look.dark;
        let own_accent = |palette: usize| if palette == 0 { self.look_of(&Theme { dark: Some(dark), ..Default::default() }).accent } else { rgb(PALETTES[palette].1[if dark { 5 } else { 4 }], 1.) };
        let palettes = (0..PALETTES.len()).map(|i| (rgb(PALETTES[i].1[if dark { 2 } else { 0 }], 1.), own_accent(i), t.palette == i)).collect();
        let grey = rgb(0x8B94A0, 0.45);
        let mut accents = vec![(grey, grey, t.accent.is_none())];
        accents.extend(crate::paint::FOLDER_COLORS.iter().take(8).map(|c| (rgb(c.1, 1.), rgb(c.1, 1.), t.accent == Some(c.1))));
        let font = if t.font.is_empty() { tr("Font").to_string() } else { format!("{}  \u{00B7}  {}", tr("Font"), t.font) };
        vec![
            Row::Switch("Same look as Kept", "Turn it off, or change anything below, and this window gets a look of its own.", self.choice.same),
            Row::Chips(tr("Whole look").into(), LOOK, chips(&WHOLE.map(|p| p.0), whole)),
            Row::Chips(tr("Light or dark").into(), LIGHT, chips(&[tr("As Windows"), tr("Light"), tr("Dark")], Some(match t.dark {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            }))),
            Row::Spots("Colours", PALETTE, palettes),
            Row::Spots("Accent colour", ACCENT, accents),
            Row::Chips(tr("Window background").into(), BACK, chips(&[tr("Automatic"), tr("Solid"), tr("Mica"), tr("Glass")], Some(t.back))),
            Row::Chips(tr("Text size").into(), TEXT, chips(&TEXT_SIZES.map(|s| tr(s.1)), TEXT_SIZES.iter().position(|s| (s.0 - t.text).abs() < 0.02))),
            Row::Chips(font, FONT, chips(&[tr("As Windows"), tr("Choose a font\u{2026}")], Some(!t.font.is_empty() as usize))),
            Row::Chips(tr("Window size").into(), SIZE, chips(&SIZES.map(|s| tr(s.0)), Some(self.choice.size))),
            Row::Chips(tr("Where it opens").into(), PLACE, chips(&PLACES.map(tr), Some(self.choice.place))),
        ]
    }

    fn look_of(&self, theme: &Theme) -> Look {
        Look::read(theme)
    }

    /// Draws the page of looks into `area`, and notes where each choice is.
    fn paint_setup(&mut self, area: Rect) {
        let rows = self.rows();
        let look = self.look;
        let (chip, small) = (self.round(14.), self.round(11.));
        let line = (18. * self.text).round();
        let tall = (28. * self.text).round();
        let c = &self.canvas;
        c.push(area);
        let mut y = area.t - self.scroll;
        for row in rows {
            match row {
                Row::Switch(title, about, on) => {
                    let s = rect(area.r - 42., y + 2., area.r, y + 24.);
                    c.text_in(tr(title), rect(area.l, y, s.l - 12., y + 26.), Font::Strong, look.text, Align::Left, false);
                    let over = self.hot == Some(Act::Set(SAME, 0));
                    c.fill(s, if on { look.accent } else if over { look.hover } else { look.field }, small);
                    if !on {
                        c.stroke(s, look.field_line, small, 1.);
                    }
                    let knob = dot(if on { s.r - 11. } else { s.l + 11. }, s.t + 11.);
                    let ink = if on { look.on_accent } else { look.dim };
                    if look.radius == 0. {
                        c.fill(rect(knob.x - 6., knob.y - 6., knob.x + 6., knob.y + 6.), ink, 0.);
                    } else {
                        c.circle(knob, 6., ink);
                    }
                    let words = rect(area.l, y + 28., s.l - 12., y + 28. + line * 3.);
                    c.text_in(tr(about), words, Font::Small, look.dim, Align::Left, true);
                    self.zones.push((rect(area.l, y.max(area.t), area.r, (y + 28.).min(area.b)), Act::Set(SAME, 0)));
                    y += 28. + line * 2. + 14.;
                }
                Row::Chips(title, group, names) => {
                    c.text(&title, rect(area.l, y, area.r, y + line + 4.), Font::Small, look.dim);
                    y += line + 8.;
                    let mut x = area.l;
                    for (i, (name, on)) in names.iter().enumerate() {
                        let wide = c.measure(name, Font::Small) + 24.;
                        if x + wide > area.r && x > area.l {
                            (x, y) = (area.l, y + tall + 6.);
                        }
                        let r = rect(x, y, x + wide, y + tall);
                        let over = self.hot == Some(Act::Set(group, i));
                        c.fill(r, if *on { look.accent } else if over { look.hover } else { look.panel }, chip);
                        if !on {
                            c.stroke(r.inset(0.5, 0.5), look.panel_line, chip, 1.);
                        }
                        c.text_in(name, r, Font::Small, if *on { look.on_accent } else { look.text }, Align::Center, false);
                        self.zones.push((rect(r.l, r.t.max(area.t), r.r, r.b.min(area.b)), Act::Set(group, i)));
                        x += wide + 6.;
                    }
                    y += tall + 16.;
                }
                Row::Spots(title, group, spots) => {
                    c.text(tr(title), rect(area.l, y, area.r, y + line + 4.), Font::Small, look.dim);
                    y += line + 8.;
                    let mut x = area.l;
                    for (i, (ground, mark, on)) in spots.iter().enumerate() {
                        if x + 30. > area.r {
                            (x, y) = (area.l, y + 36.);
                        }
                        let (r, middle) = (rect(x, y, x + 30., y + 30.), dot(x + 15., y + 15.));
                        if look.radius == 0. {
                            if *on {
                                c.stroke(r.inset(0.5, 0.5), look.accent, 0., 2.);
                            }
                            c.fill(r.inset(4., 4.), *ground, 0.);
                            c.stroke(r.inset(4.5, 4.5), look.panel_line, 0., 1.);
                            c.fill(r.inset(10., 10.), *mark, 0.);
                        } else {
                            if *on {
                                c.circle(middle, 15., look.accent);
                                c.circle(middle, 13., look.base);
                            } else if self.hot == Some(Act::Set(group, i)) {
                                c.circle(middle, 15., look.hover);
                            }
                            c.circle(middle, 11., look.panel_line);
                            c.circle(middle, 10., *ground);
                            c.circle(middle, 5., *mark);
                        }
                        self.zones.push((rect(r.l, r.t.max(area.t), r.r, r.b.min(area.b)), Act::Set(group, i)));
                        x += 36.;
                    }
                    y += 30. + 16.;
                }
            }
        }
        c.pop();
        // How far the page can be moved is known once it was drawn.
        let most = (y + self.scroll - area.t - area.h()).max(0.);
        if self.scroll > most {
            self.scroll = most;
            self.redraw();
        }
    }

    fn line(&self) -> f32 {
        (20. * self.text).round()
    }

    fn size(&self) -> (f32, f32) {
        let mut r = RECT::default();
        unsafe { _ = GetClientRect(self.hwnd, &mut r) }
        (r.right as f32 / self.canvas.scale(), r.bottom as f32 / self.canvas.scale())
    }

    /// Where the entries are listed.
    fn area(&self) -> Rect {
        let (w, h) = self.size();
        rect(12., 104., w - 12., h - 50.)
    }

    /// How wide the text of a row may be: the card without its edges and without the two buttons.
    fn room(&self) -> f32 {
        (self.area().w() - 24. - 60.).max(40.)
    }

    fn words_of(&self, clip: &Clip) -> String {
        match clip.kind {
            Kind::Files => clip.text.lines().map(leaf).collect::<Vec<_>>().join(", "),
            _ => preview(&clip.text),
        }
    }

    /// For copied files of which the first is a picture, and was not found to be gone: the name its picture is kept by.
    fn pictured(&self, clip: &Clip) -> Option<String> {
        let first = clip.text.lines().next().filter(|p| clip.kind == Kind::Files && shows_picture(p))?;
        let key = format!("file|{first}");
        (self.thumbs.get(&key) != Some(&None)).then_some(key)
    }

    /// One square of the emoji tab.
    fn cell(&self) -> f32 {
        self.area().w() / ACROSS as f32
    }

    /// Whether Windows is set to move things at all.
    fn moves() -> bool {
        let mut on = BOOL(1);
        unsafe { _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default()) }
        on.as_bool()
    }

    /// Moves the window between its place and a little below it, one step for every frame of the screen.
    fn glide(&self, opening: bool) {
        if !Self::moves() {
            return;
        }
        let (far, time) = (24. * self.canvas.scale(), if opening { 180. } else { 110. });
        let start = std::time::Instant::now();
        loop {
            let t = (start.elapsed().as_secs_f32() * 1000. / time).min(1.);
            // Arriving it slows down, leaving it speeds up.
            let below = if opening { (1. - t).powi(3) } else { t * t };
            unsafe {
                _ = SetWindowPos(self.hwnd, None, self.home.0, self.home.1 + (far * below).round() as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                if DwmFlush().is_err() {
                    Sleep(8);
                }
            }
            if t >= 1. {
                break;
            }
        }
    }

    /// How tall the part of a row is that shows the entry itself.
    fn body(&self, clip: &Clip) -> f32 {
        if clip.kind == Kind::Picture {
            let (w, h) = dimensions(&clip.text);
            return (h * (self.room() / w).min(1.)).clamp(24., THUMB);
        }
        if self.pictured(clip).is_some() {
            return THUMB;
        }
        let lines = (self.canvas.measure(&self.words_of(clip), Font::Body) / self.room()).ceil().clamp(1., 3.);
        lines * self.line()
    }

    fn arrange(&mut self) {
        let mut tops = Vec::with_capacity(self.shown.len() + 1);
        let mut y = 0.;
        for &i in &self.shown {
            tops.push(y);
            y += 10. + self.body(&self.list[i]) + 6. + 18. + 10. + GAP;
        }
        tops.push(y);
        self.tops = tops;
    }

    fn show(&mut self) {
        unsafe {
            self.before = GetForegroundWindow();
            self.refresh();
            self.field.set("", false);
            self.tab = 0;
            self.setup = false;
            let s = self.canvas.scale();
            // Where the mouse is, and where the person types, when Windows knows it.
            _ = GetCursorPos(&mut self.mouse);
            self.caret = None;
            let mut about = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            if GetGUIThreadInfo(0, &mut about).is_ok() && !about.hwndCaret.is_invalid() && about.rcCaret.bottom > about.rcCaret.top {
                let mut caret = POINT { x: about.rcCaret.left, y: about.rcCaret.top };
                if ClientToScreen(about.hwndCaret, &mut caret).as_bool() {
                    self.caret = Some((caret, about.rcCaret.bottom - about.rcCaret.top));
                }
            }
            // Drawn before it is seen, a little below its place, so that it arrives with what it holds.
            self.settle(if Self::moves() { (24. * s) as i32 } else { 0 });
            self.filter(true);
            self.paint();
            _ = ValidateRect(Some(self.hwnd), None);
            _ = ShowWindow(self.hwnd, SW_SHOWNA);
            // Windows gives the keyboard only to the program in front. Being asked for by a key is not always enough for it,
            // so this joins the program that is in front for a moment.
            if !SetForegroundWindow(self.hwnd).as_bool() || GetForegroundWindow() != self.hwnd {
                let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
                let own = GetCurrentThreadId();
                _ = AttachThreadInput(own, front, true);
                _ = BringWindowToTop(self.hwnd);
                _ = SetForegroundWindow(self.hwnd);
                _ = AttachThreadInput(own, front, false);
            }
            _ = SetFocus(Some(self.hwnd));
        }
        self.glide(true);
        self.redraw();
    }

    fn hide(&mut self) {
        if self.visible() {
            self.glide(false);
        }
        unsafe { _ = ShowWindow(self.hwnd, SW_HIDE) }
        self.armed = false;
        self.setup = false;
        self.thumbs.clear();
        // While it waits unseen it gives back the memory it does not need.
        unsafe { _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) }
    }

    /// Steps aside, and the window the person was in is in front again.
    fn leave(&mut self) {
        unsafe {
            if !self.before.is_invalid() && IsWindow(Some(self.before)).as_bool() {
                _ = SetForegroundWindow(self.before);
            }
        }
        self.hide();
    }

    /// Puts the entry on the clipboard, and with `paste` also into the window the person was in.
    fn use_clip(&mut self, n: usize, paste: bool) {
        let Some(clip) = self.shown.get(n).and_then(|&i| self.list.get(i)).cloned() else { return };
        let done = match clip.kind {
            Kind::Text => put(self.hwnd, vec![(CF_TEXT16, wide_bytes(&clip.text))]),
            Kind::Files => {
                let paths: Vec<&str> = clip.text.lines().filter(|p| !p.is_empty()).collect();
                put(self.hwnd, vec![(CF_FILES, files_block(&paths)), (format(w!("Preferred DropEffect")), 1u32.to_le_bytes().to_vec())])
            }
            Kind::Picture => read_locked(&format!("{}.bin", clip.mark)).is_some_and(|png| match decode(&png, None) {
                Ok(pixels) => put(self.hwnd, vec![(format(w!("PNG")), png), (CF_PICTURE, dib(&pixels))]),
                Err(_) => false,
            }),
        };
        if !done {
            return;
        }
        self.own = unsafe { GetClipboardSequenceNumber() };
        self.take(clip);
        self.leave();
        if paste {
            // A moment for the other window to be ready.
            unsafe { _ = SetTimer(Some(self.hwnd), T_PASTE, 90, None) }
        }
    }

    /// Types the emoji where the person was, without touching the clipboard, and remembers it as used lately.
    fn type_emoji(&mut self, n: usize) {
        let Some(&emoji) = self.emoji.get(n) else { return };
        self.recent.retain(|r| r != emoji);
        self.recent.insert(0, emoji.to_string());
        self.recent.truncate(ACROSS * 2);
        _ = std::fs::write(join(&place(), "emoji.txt"), self.recent.join("\n"));
        self.typing = Some(emoji.to_string());
        self.leave();
        unsafe { _ = SetTimer(Some(self.hwnd), T_PASTE, 90, None) }
    }

    fn paste(&mut self) {
        unsafe {
            let front = GetForegroundWindow();
            let typing = self.typing.take();
            if front.is_invalid() || front == self.hwnd {
                return;
            }
            if let Some(emoji) = typing {
                let letter = |unit: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: unit, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: MINE, ..Default::default() } } };
                let keys: Vec<INPUT> = emoji.encode_utf16().flat_map(|u| [letter(u, false), letter(u, true)]).collect();
                SendInput(&keys, size_of::<INPUT>() as i32);
                return;
            }
            let mut keys = Vec::new();
            for key in [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN] {
                if GetAsyncKeyState(key.0 as i32) < 0 {
                    keys.push(press(key.0, true));
                }
            }
            keys.extend([press(VK_CONTROL.0, false), press(0x56, false), press(0x56, true), press(VK_CONTROL.0, true)]);
            SendInput(&keys, size_of::<INPUT>() as i32);
        }
    }

    fn pin(&mut self, n: usize) {
        if let Some(&i) = self.shown.get(n) {
            self.list[i].pinned = !self.list[i].pinned;
            self.changed();
        }
    }

    fn drop(&mut self, n: usize) {
        let Some(&i) = self.shown.get(n) else { return };
        let clip = self.list.remove(i);
        if clip.kind == Kind::Picture {
            forget_picture(&clip.mark);
        }
        self.shown.clear(); // the places no longer fit
        self.chosen = n;
        self.changed();
    }

    /// Everything that is not pinned.
    fn clear(&mut self) {
        if !std::mem::replace(&mut self.armed, true) {
            return self.redraw();
        }
        for clip in self.list.iter().filter(|c| !c.pinned && c.kind == Kind::Picture) {
            forget_picture(&clip.mark);
        }
        self.list.retain(|c| c.pinned);
        // Also what is on the clipboard now, the way Windows does it.
        unsafe {
            if OpenClipboard(Some(self.hwnd)).is_ok() {
                _ = EmptyClipboard();
                _ = CloseClipboard();
                self.own = GetClipboardSequenceNumber();
            }
        }
        self.changed();
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Use(n) => self.use_clip(n, true),
            Act::Pin(n) => self.pin(n),
            Act::Drop(n) => self.drop(n),
            Act::Tab(t) => {
                self.tab = t;
                self.filter(true);
            }
            Act::Emoji(n) => self.type_emoji(n),
            Act::Clear => self.clear(),
            Act::Setup => {
                (self.setup, self.scroll, self.hot) = (!self.setup, 0., None);
                self.redraw();
            }
            Act::Set(group, i) => self.set(group, i),
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        let count = self.shown.len();
        let last = count.saturating_sub(1);
        let (control, shift) = (down(VK_CONTROL), down(VK_SHIFT));
        if self.setup {
            // On the page of looks the keys only lead back.
            if matches!(key, VK_ESCAPE | VK_BACK | VK_RETURN) {
                self.act(Act::Setup);
            }
            return;
        }
        if self.tab == EMOJI && matches!(key, VK_RETURN | VK_DOWN | VK_UP | VK_LEFT | VK_RIGHT | VK_NEXT | VK_PRIOR | VK_DELETE) {
            let last = self.emoji.len().saturating_sub(1);
            let onward = (key == VK_RIGHT) != arabic();
            match key {
                VK_RETURN => return self.type_emoji(self.chosen),
                VK_LEFT | VK_RIGHT if onward => self.chosen = (self.chosen + 1).min(last),
                VK_LEFT | VK_RIGHT => self.chosen = self.chosen.saturating_sub(1),
                VK_DOWN => self.chosen = (self.chosen + ACROSS).min(last),
                VK_UP => self.chosen = self.chosen.saturating_sub(ACROSS),
                VK_NEXT => self.chosen = (self.chosen + ACROSS * 5).min(last),
                VK_PRIOR => self.chosen = self.chosen.saturating_sub(ACROSS * 5),
                _ => {}
            }
            let (cell, row) = (self.cell(), (self.chosen / ACROSS) as f32);
            self.scroll = self.scroll.min(row * cell).max((row + 1.) * cell - self.area().h());
            return self.redraw();
        }
        match key {
            VK_ESCAPE if !self.field.is_empty() => {
                self.field.set("", false);
                return self.filter(true);
            }
            VK_ESCAPE => return self.leave(),
            // With Ctrl it is only put on the clipboard, to be pasted later.
            VK_RETURN => return self.use_clip(self.chosen, !control),
            VK_DOWN => self.chosen = (self.chosen + 1).min(last),
            VK_UP => self.chosen = self.chosen.saturating_sub(1),
            VK_NEXT => self.chosen = (self.chosen + 5).min(last),
            VK_PRIOR => self.chosen = self.chosen.saturating_sub(5),
            VK_TAB => {
                self.tab = (self.tab + if shift { TABS.len() - 1 } else { 1 }) % TABS.len();
                return self.filter(true);
            }
            VK_DELETE => return self.drop(self.chosen),
            VK_P if control && self.tab != EMOJI => return self.pin(self.chosen),
            _ => {
                if self.field.key(key) {
                    self.filter(true);
                }
                return;
            }
        }
        self.armed = false;
        if let (Some(&top), Some(&bottom)) = (self.tops.get(self.chosen), self.tops.get(self.chosen + 1)) {
            self.scroll = self.scroll.min(top).max(bottom - GAP - self.area().h());
        }
        self.redraw();
    }

    fn at(&self, l: LPARAM) -> Dot {
        let s = self.canvas.scale();
        let (x, y) = ((l.0 & 0xFFFF) as i16 as f32 / s, (l.0 >> 16 & 0xFFFF) as i16 as f32 / s);
        dot(if arabic() { self.size().0 - x } else { x }, y)
    }

    fn zone(&self, at: Dot) -> Option<Act> {
        self.zones.iter().rev().find(|z| z.0.has(at)).map(|z| z.1)
    }

    /// The small picture of an entry, read when it is first drawn.
    fn thumb(&mut self, mark: &str) -> Option<ID2D1Bitmap> {
        if !self.thumbs.contains_key(mark) {
            let bitmap = read_locked(&format!("{mark}.thumb")).filter(|d| d.len() > 8).and_then(|d| {
                let number = |at: usize| i32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]]);
                let (width, height) = (number(0), number(4));
                if width <= 0 || height <= 0 || d.len() != 8 + width as usize * height as usize * 4 {
                    return None;
                }
                self.canvas.bitmap(&Picture { width, height, pixels: d[8..].to_vec(), ..Default::default() })
            });
            self.thumbs.insert(mark.to_string(), bitmap);
        }
        self.thumbs.get(mark).cloned().flatten()
    }

    fn paint(&mut self) {
        let (w, h) = self.size();
        if w < 1. || h < 1. {
            return;
        }
        self.canvas.mirror(arabic(), w);
        if !self.canvas.begin(self.look.clear) {
            return;
        }
        if self.canvas.lost.take() {
            self.thumbs.clear();
        }
        self.zones.clear();
        let look = self.look;
        let c = &self.canvas;
        c.stroke(rect(0.5, 0.5, w - 0.5, h - 0.5), look.line, self.round(8.), 1.);

        // At the far end: the page where the look of this window is chosen.
        let gear = rect(w - 50., 12., w - 12., 50.);
        if self.setup {
            c.fill(gear, look.accent, look.radius + 2.);
        } else if self.hot == Some(Act::Setup) {
            c.fill(gear, look.hover, look.radius + 2.);
        }
        c.icon(glyph::SETTINGS, gear, 14., if self.setup { look.on_accent } else { look.dim });
        self.zones.push((gear, Act::Setup));
        if self.setup {
            c.text_in(tr("Look of this window"), rect(16., 12., gear.l - 8., 50.), Font::Title, look.text, Align::Left, false);
            c.line(dot(12., 55.5), dot(w - 12., 55.5), look.line, 1.);
            self.paint_setup(rect(16., 68., w - 16., h - 12.));
            if !self.canvas.end() {
                self.redraw();
            }
            return;
        }

        // The search, which has the keyboard all the time.
        let search = rect(12., 12., gear.l - 6., 50.);
        c.fill(search, look.field, look.radius + 2.);
        c.stroke(search, look.field_line, look.radius + 2., 1.);
        c.fill(rect(search.l + 8., search.b - 2., search.r - 8., search.b), look.accent, self.round(1.));
        c.icon(glyph::SEARCH, rect(search.l + 8., search.t, search.l + 36., search.b), 12., look.dim);
        self.field.draw(c, &look, rect(search.l + 40., search.t + 8., search.r - 12., search.b - 8.), true, tr(if self.tab == EMOJI { "Search emoji by their English name" } else { "Search what you copied" }));

        // What kind of entries are shown.
        let mut x = 12.;
        // In a small window they stand closer, so that all of them fit.
        let words: f32 = TABS.iter().map(|n| c.measure(tr(n), Font::Small)).sum();
        let count = TABS.len() as f32;
        let (pad, gap) = if words + count * 22. + (count - 1.) * 6. > w - 24. { (((w - 24. - words - (count - 1.) * 3.) / count).max(6.), 3.) } else { (22., 6.) };
        for (i, name) in TABS.iter().enumerate() {
            let wide = c.measure(tr(name), Font::Small) + pad;
            let r = rect(x, 60., x + wide, 90.);
            let round = self.round(15.);
            let (on, over) = (self.tab == i, self.hot == Some(Act::Tab(i)));
            c.fill(r, if on { look.accent } else if over { look.hover } else { look.panel }, round);
            if !on {
                c.stroke(r, look.panel_line, round, 1.);
            }
            c.text_in(tr(name), r, Font::Small, if on { look.on_accent } else { look.text }, Align::Center, false);
            self.zones.push((r, Act::Tab(i)));
            x += wide + gap;
        }

        // The entries.
        let area = self.area();
        let all = if self.tab == EMOJI { self.emoji.len().div_ceil(ACROSS) as f32 * self.cell() } else { self.tops.last().copied().unwrap_or(0.) - GAP };
        self.scroll = self.scroll.clamp(0., (all - area.h()).max(0.));
        let (room, time) = (self.room(), now());
        let mut pictures = Vec::new();
        c.push(area);
        for n in 0..self.shown.len() {
            let (top, bottom) = (area.t + self.tops[n] - self.scroll, area.t + self.tops[n + 1] - GAP - self.scroll);
            if bottom < area.t || top > area.b {
                continue;
            }
            let clip = &self.list[self.shown[n]];
            let r = rect(area.l, top, area.r, bottom);
            let (chosen, over) = (n == self.chosen, matches!(self.hot, Some(Act::Use(m) | Act::Pin(m) | Act::Drop(m)) if m == n));
            c.fill(r, look.panel, look.panel_radius);
            if look.liquid {
                c.sheen(r, look.panel_radius, look.dark);
            }
            if chosen {
                c.fill(r, look.selected, look.panel_radius);
            } else if over {
                c.fill(r, look.hover, look.panel_radius);
            }
            c.stroke(r.inset(0.5, 0.5), if chosen { look.accent } else { look.panel_line }, look.panel_radius, 1.);
            let body = self.body(clip);
            let file = self.pictured(clip);
            let inside = rect(r.l + 12., r.t + 10., r.l + 12. + room, r.t + 10. + body);
            if clip.kind == Kind::Picture {
                let (pw, ph) = dimensions(&clip.text);
                pictures.push((clip.mark.clone(), rect(inside.l, inside.t, inside.l + (pw * body / ph).min(room), inside.b)));
            } else if let Some(key) = &file {
                pictures.push((key.clone(), inside));
            } else {
                c.text_in(&self.words_of(clip), inside, Font::Body, look.text, Align::Left, true);
            }
            // Below it: what it is and when it was copied.
            let about = match clip.kind {
                Kind::Text => tr("Text").to_string(),
                Kind::Picture => clip.text.clone(),
                // Under its picture a file is named, as the picture does not say what it is called.
                Kind::Files if file.is_some() => match (clip.text.lines().next().map_or("", leaf), clip.text.lines().count()) {
                    (name, 1) => name.to_string(),
                    (name, many) => format!("{name}  +{}", many - 1),
                },
                Kind::Files => match clip.text.lines().count() {
                    1 => tr("File").to_string(),
                    many => trf("{} files", &[&many.to_string()]),
                },
            };
            c.text(&format!("{about}  \u{00B7}  {}", ago(time, clip.time)), rect(inside.l, inside.b + 6., r.r - 12., inside.b + 24.), Font::Small, look.faint);
            // At the far end: keep it, and remove it.
            for (which, act, glyph) in [(0., Act::Drop(n), glyph::CLOSE), (1., Act::Pin(n), glyph::PIN)] {
                let button = rect(r.r - 8. - 26. * (which + 1.), r.t + 7., r.r - 8. - 26. * which, r.t + 33.);
                let pinned = act == Act::Pin(n) && clip.pinned;
                if !(chosen || over || pinned) {
                    continue;
                }
                if self.hot == Some(act) {
                    c.fill(button, look.hover, look.radius);
                }
                c.icon(glyph, button, 12., if pinned { look.accent } else { look.dim });
            }
            let seen = rect(r.l, r.t.max(area.t), r.r, r.b.min(area.b));
            self.zones.push((seen, Act::Use(n)));
            if seen.h() > 33. {
                self.zones.push((rect(r.r - 34., r.t + 7., r.r - 8., r.t + 33.), Act::Drop(n)));
                self.zones.push((rect(r.r - 60., r.t + 7., r.r - 34., r.t + 33.), Act::Pin(n)));
            }
        }
        let mut wanted = Vec::new();
        for (mark, r) in pictures {
            if let Some(path) = mark.strip_prefix("file|") {
                // The picture of a copied file is fetched by Windows, away from the window.
                match self.thumbs.get(&mark) {
                    Some(Some(bitmap)) => {
                        let size = unsafe { bitmap.GetPixelSize() };
                        let k = (r.w() / size.width.max(1) as f32).min(r.h() / size.height.max(1) as f32).min(1.);
                        self.canvas.image(bitmap, rect(r.l, r.t, r.l + size.width as f32 * k, r.t + size.height as f32 * k), 1.);
                    }
                    Some(None) => {}
                    None => wanted.push(Wanted { key: mark.clone(), path: path.to_string(), size: (320. * self.canvas.scale()) as i32, thumbnail: true, ..Default::default() }),
                }
            } else if let Some(bitmap) = self.thumb(&mark) {
                self.canvas.image(&bitmap, r, 1.);
            }
        }
        if !wanted.is_empty() {
            pictures::want(Win::of(self.hwnd), WM_THUMB, wanted);
        }
        let c = &self.canvas;
        if self.tab == EMOJI {
            let cell = self.cell();
            for n in (self.scroll / cell) as usize * ACROSS..self.emoji.len() {
                let top = area.t + (n / ACROSS) as f32 * cell - self.scroll;
                if top > area.b {
                    break;
                }
                let r = rect(area.l + (n % ACROSS) as f32 * cell, top, area.l + (n % ACROSS + 1) as f32 * cell, top + cell);
                if n == self.chosen {
                    c.fill(r.inset(2., 2.), look.selected, look.radius);
                    c.stroke(r.inset(2.5, 2.5), look.accent, look.radius, 1.);
                } else if self.hot == Some(Act::Emoji(n)) {
                    c.fill(r.inset(2., 2.), look.hover, look.radius);
                }
                c.text_in(self.emoji[n], r, Font::Title, look.text, Align::Center, false);
                self.zones.push((rect(r.l, r.t.max(area.t), r.r, r.b.min(area.b)), Act::Emoji(n)));
            }
        }
        c.pop();
        if self.tab == EMOJI {
            if self.emoji.is_empty() {
                c.text_in(tr("Nothing here fits"), rect(area.l + 24., area.t + 40., area.r - 24., area.t + 120.), Font::Body, look.dim, Align::Center, true);
            }
            // Below: what the emoji under the mouse, or the chosen one, is called.
            c.line(dot(12., h - 43.5), dot(w - 12., h - 43.5), look.line, 1.);
            let named = match self.hot {
                Some(Act::Emoji(n)) => n,
                _ => self.chosen,
            };
            if let Some(e) = self.emoji.get(named).and_then(|e| emojis::get(e)) {
                c.text(&format!("{}   {}", e.as_str(), e.name()), rect(14., h - 37., w - 14., h - 9.), Font::Small, look.dim);
            }
            if !self.canvas.end() {
                self.redraw();
            }
            return;
        }
        if self.shown.is_empty() {
            let words = if self.list.is_empty() { tr("Nothing copied yet. What you copy from now on shows here.") } else { tr("Nothing here fits") };
            c.text_in(words, rect(area.l + 24., area.t + 40., area.r - 24., area.t + 120.), Font::Body, look.dim, Align::Center, true);
        }

        // At the far end: everything away. To its side: what the keys do.
        c.line(dot(12., h - 43.5), dot(w - 12., h - 43.5), look.line, 1.);
        let words = if self.armed { tr("Press again") } else { tr("Clear all") };
        let wide = c.measure(words, Font::Small) + 42.;
        let r = rect(w - 12. - wide, h - 37., w - 12., h - 9.);
        let round = self.round(14.);
        c.fill(r, if self.armed { look.danger } else if self.hot == Some(Act::Clear) { look.hover } else { look.panel }, round);
        c.stroke(r, look.panel_line, round, 1.);
        let ink = if self.armed { look.base } else { look.text };
        c.icon(glyph::DELETE, rect(r.l + 8., r.t, r.l + 28., r.b), 11., ink);
        c.text_in(words, rect(r.l + 22., r.t, r.r, r.b), Font::Small, ink, Align::Center, false);
        self.zones.push((r, Act::Clear));
        let keys = tr("Enter pastes  \u{00B7}  Ctrl+P pins  \u{00B7}  Del removes");
        if c.measure(keys, Font::Small) <= r.l - 22. {
            c.text(keys, rect(14., h - 37., r.l - 8., h - 9.), Font::Small, look.faint);
        }
        if !self.canvas.end() {
            self.redraw();
        }
    }
}

unsafe extern "system" fn proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_CLIPBOARDUPDATE => _ = with(|p| p.seen()),
            WM_THUMB => {
                let picture = take::<Picture>(l);
                with(|p| {
                    let bitmap = p.canvas.bitmap(&picture);
                    let gone = bitmap.is_none();
                    p.thumbs.insert(picture.key.clone(), bitmap);
                    if gone && p.tab != EMOJI {
                        p.arrange(); // it is named instead, which takes less room
                    }
                    p.redraw();
                });
            }
            WM_ADDED => {
                let clip = take::<Clip>(l);
                with(|p| p.take(*clip));
            }
            WM_READ => {
                if !Settings::load().clipboard {
                    _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            WM_TOGGLE => _ = with(|p| if p.visible() { p.leave() } else { p.show() }),
            WM_SETUP => {
                with(|p| {
                    if !p.visible() {
                        p.show();
                    }
                    (p.setup, p.scroll) = (true, 0.);
                    p.redraw();
                });
            }
            WM_FONT => {
                // Asked outside of `with`, so that the window goes on drawing itself behind the list.
                let Some(now) = with(|p| {
                    p.asking = true;
                    if p.choice.same { Settings::load().theme.font } else { p.choice.theme.font.clone() }
                }) else {
                    return LRESULT(0);
                };
                let mut font = LOGFONTW { lfHeight: -18, lfCharSet: DEFAULT_CHARSET, ..Default::default() };
                for (to, from) in font.lfFaceName.iter_mut().zip(now.encode_utf16().take(31)) {
                    *to = from;
                }
                let mut ask = CHOOSEFONTW { lStructSize: size_of::<CHOOSEFONTW>() as u32, hwndOwner: h, lpLogFont: &mut font, Flags: CF_INITTOLOGFONTSTRUCT | CF_NOVERTFONTS | CF_NOSCRIPTSEL | CF_NOSIZESEL | CF_FORCEFONTEXIST, ..Default::default() };
                let chosen = ChooseFontW(&mut ask).as_bool().then(|| text(&font.lfFaceName));
                with(|p| {
                    p.asking = false;
                    if let Some(name) = chosen {
                        if p.choice.same {
                            (p.choice.theme, p.choice.same) = (Settings::load().theme, false);
                        }
                        p.choice.theme.font = name;
                        p.wear();
                    }
                    _ = SetForegroundWindow(p.hwnd);
                    _ = SetFocus(Some(p.hwnd));
                });
            }
            WM_TIMER => {
                _ = KillTimer(Some(h), w.0);
                with(|p| match w.0 {
                    T_SAVE => p.save(),
                    T_PASTE => p.paste(),
                    T_AGAIN => p.seen(),
                    _ => {}
                });
            }
            WM_PAINT => {
                with(|p| p.paint());
                _ = ValidateRect(Some(h), None);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => _ = with(|p| p.canvas.resize()),
            // Anything else in front: the window steps aside.
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => {
                with(|p| {
                    if !p.asking {
                        p.hide();
                    }
                });
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => _ = with(|p| p.key(VIRTUAL_KEY(w.0 as u16))),
            WM_CHAR => {
                with(|p| {
                    if !p.setup && p.field.char(w.0 as u16) {
                        p.filter(true);
                    }
                });
            }
            WM_MOUSEMOVE => {
                with(|p| {
                    let hot = p.zone(p.at(l));
                    if hot != p.hot {
                        p.hot = hot;
                        if hot != Some(Act::Clear) {
                            p.armed = false;
                        }
                        p.redraw();
                    }
                });
            }
            WM_LBUTTONUP => {
                with(|p| {
                    if let Some(act) = p.zone(p.at(l)) {
                        p.act(act);
                    }
                });
            }
            WM_MOUSEWHEEL => {
                with(|p| {
                    p.scroll -= (w.0 >> 16 & 0xFFFF) as i16 as f32 / 120. * 60.;
                    p.redraw();
                });
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DPICHANGED => _ = with(|p| p.redraw()),
            WM_ENDSESSION if w.0 != 0 => _ = with(|p| p.save()),
            WM_CLOSE => _ = DestroyWindow(h),
            WM_DESTROY => {
                with(|p| p.save());
                _ = RemoveClipboardFormatListener(h);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, message, w, l),
        }
        LRESULT(0)
    }
}

/// The whole life of `Kept.exe --clip`.
pub fn run() {
    unsafe {
        let _one = CreateMutexW(None, true, w!("Kept.Clip"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        if windows::Win32::System::Ole::OleInitialize(None).is_err() {
            return;
        }
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let about = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: instance, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassExW(&about);
        let settings = Settings::load();
        crate::words::choose(&settings.language);
        let mut made = None;
        // Like Kept's own window: with a surface of its own where Windows can, an ordinary one where it cannot.
        for style in [WS_EX_NOREDIRECTIONBITMAP, WINDOW_EX_STYLE(0)] {
            let Ok(hwnd) = CreateWindowExW(style | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, &h(&title()), WS_POPUP, 0, 0, 100, 100, None, None, Some(instance), None) else { continue };
            match Canvas::new(hwnd, &settings.theme) {
                Ok(canvas) => {
                    made = Some((hwnd, canvas));
                    break;
                }
                Err(_) => _ = DestroyWindow(hwnd),
            }
        }
        let Some((hwnd, canvas)) = made else { return };
        let mut list = read_locked("list.bin").map_or(Vec::new(), |d| read_list(&d));
        for mark in trim(&mut list, now()) {
            forget_picture(&mark);
        }
        let mut panel = Panel { hwnd, canvas, look: Look::default(), text: 1., field: Field::default(), list, shown: Vec::new(), tops: Vec::new(), chosen: 0, scroll: 0., tab: 0, thumbs: HashMap::new(), zones: Vec::new(), hot: None, armed: false, before: HWND::default(), own: 0, tries: 0, unsaved: false, emoji: Vec::new(), recent: std::fs::read_to_string(join(&place(), "emoji.txt")).map_or(Vec::new(), |t| t.lines().filter(|l| emojis::get(l).is_some()).take(ACROSS * 2).map(String::from).collect()), typing: None, home: (0, 0), choice: Own::default(), setup: false, asking: false, caret: None, mouse: POINT::default() };
        panel.refresh();
        THE.with(|p| *p.borrow_mut() = Some(panel));
        PANEL.store(hwnd.0 as isize, Ordering::Relaxed);
        _ = AddClipboardFormatListener(hwnd);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(watch), Some(instance), 0);

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if let Ok(hook) = hook {
            _ = UnhookWindowsHookEx(hook);
        }
        std::process::exit(0); // a thread that reads a picture must not keep it alive
    }
}
