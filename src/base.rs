//! Small things everything else uses: paths, names, and talking to Windows in its own kind of text.
//!
//! Names are ordinary Rust text. The very rare name with broken characters in it can be seen but not opened.
use std::sync::OnceLock;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Time::*;
use windows::Win32::UI::Shell::StrFormatByteSizeW;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, PWSTR};

/// A window that another thread may send messages to.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Win(pub isize);

impl Win {
    pub fn of(h: HWND) -> Win {
        Win(h.0 as isize)
    }
    pub fn hwnd(self) -> HWND {
        HWND(self.0 as *mut _)
    }
    /// Hands `data` to the window. It belongs to whoever handles the message, see `take`.
    pub fn send<T>(self, message: u32, which: usize, data: T) {
        let raw = Box::into_raw(Box::new(data));
        unsafe {
            if PostMessageW(Some(self.hwnd()), message, WPARAM(which), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        }
    }
    pub fn tell(self, message: u32, which: usize) {
        unsafe { _ = PostMessageW(Some(self.hwnd()), message, WPARAM(which), LPARAM(0)) }
    }
}

/// # Safety
/// Only for a message that was sent with `Win::send` and the same type.
pub unsafe fn take<T>(l: LPARAM) -> Box<T> {
    unsafe { Box::from_raw(l.0 as *mut T) }
}

pub fn h(text: &str) -> HSTRING {
    HSTRING::from(text)
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Text up to the first zero.
pub fn text(units: &[u16]) -> String {
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Text that Windows allocated for us.
pub fn owned(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

pub fn ticks() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

// ---------------------------------------------------------------- paths

pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        return name.into();
    }
    if name.is_empty() {
        return folder.into();
    }
    let mut out = String::with_capacity(folder.len() + name.len() + 1);
    out.push_str(folder);
    if !folder.ends_with('\\') {
        out.push('\\');
    }
    out.push_str(name);
    out
}

pub fn trimmed(path: &str) -> &str {
    let mut p = path;
    while p.len() > 3 && p.ends_with('\\') {
        p = &p[..p.len() - 1];
    }
    p
}

/// The folder above, "" above a drive or a network share.
pub fn parent(path: &str) -> &str {
    if let Some(above) = crate::device::parent(path) {
        return above;
    }
    let p = trimmed(path);
    if p.len() <= 3 {
        return "";
    }
    let Some(cut) = p.rfind('\\') else { return "" };
    if let Some(rest) = p.strip_prefix("\\\\") {
        // Above a shared folder is its computer, and above that the network.
        match rest.split('\\').count() {
            1 => return crate::net::NETWORK,
            2 => return &p[..cut],
            _ => {}
        }
    }
    if cut == 2 { &p[..3] } else { &p[..cut] }
}

/// The last part. "C:\" stays "C:\".
pub fn leaf(path: &str) -> &str {
    if path.len() <= 3 {
        return path;
    }
    let p = trimmed(path);
    p.rfind('\\').map_or(p, |cut| &p[cut + 1..])
}

/// With the dot and in the case it is written in, "" for none.
pub fn extension_of(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot >= 2 && !name[dot..].contains(' ') => &name[dot..],
        _ => "",
    }
}

/// Lower case with the dot, "" for none.
pub fn extension(name: &str) -> String {
    extension_of(name).to_lowercase()
}

pub fn stem(name: &str) -> &str {
    &name[..name.len() - extension_of(name).len()]
}

/// The form that has no length limit.
pub fn long(path: &str) -> HSTRING {
    if path.len() < 240 && !odd(path) || path.starts_with("\\\\?\\") {
        return h(path);
    }
    match path.strip_prefix("\\\\") {
        Some(rest) => h(&format!("\\\\?\\UNC\\{rest}")),
        None => h(&format!("\\\\?\\{path}")),
    }
}

/// A name in it ends in a dot or a space, as files from a Mac or Linux may. Windows leaves those off, and would then take
/// another file: "Plan." turns into "Plan".
pub fn odd(path: &str) -> bool {
    path.contains([':', '\\']) && path.split('\\').any(|part| part.ends_with(['.', ' ']) && part != "." && part != "..")
}

/// Deletes one file for good, also one that is marked as only for reading.
pub fn erase(path: &str) -> windows::core::Result<()> {
    let (file, marks) = (long(path), attributes(path).unwrap_or(0));
    let locked = marks & FILE_ATTRIBUTE_READONLY.0 != 0;
    unsafe {
        if locked {
            _ = SetFileAttributesW(&file, FILE_FLAGS_AND_ATTRIBUTES(marks & !FILE_ATTRIBUTE_READONLY.0));
        }
        let done = DeleteFileW(&file);
        if locked && done.is_err() {
            _ = SetFileAttributesW(&file, FILE_FLAGS_AND_ATTRIBUTES(marks));
        }
        done
    }
}

/// Two texts that Windows would call the same name.
pub fn alike(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    let (x, y): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    x.len() == y.len() && unsafe { CompareStringOrdinal(&x, &y, true) == CSTR_EQUAL }
}

pub fn same_path(a: &str, b: &str) -> bool {
    alike(trimmed(a), trimmed(b))
}

/// The same, or somewhere below.
pub fn inside(path: &str, folder: &str) -> bool {
    if same_path(path, folder) {
        return true;
    }
    let f = trimmed(folder);
    if f.is_empty() {
        return false;
    }
    let bare = f.strip_suffix('\\').unwrap_or(f);
    path.len() > bare.len() + 1 && path.is_char_boundary(bare.len()) && path.as_bytes()[bare.len()] == b'\\' && alike(&path[..bare.len()], bare)
}

/// One spelling for each path, to look it up.
pub fn key(path: &str) -> String {
    trimmed(path).to_lowercase()
}

pub fn attributes(path: &str) -> Option<u32> {
    let a = unsafe { GetFileAttributesW(&long(path)) };
    (a != INVALID_FILE_ATTRIBUTES).then_some(a)
}

pub fn exists(path: &str) -> bool {
    attributes(path).is_some()
}

pub fn is_folder(path: &str) -> bool {
    attributes(path).is_some_and(|a| a & FILE_ATTRIBUTE_DIRECTORY.0 != 0)
}

/// Lives on another computer, which can take many seconds to answer, or never does.
pub fn far(path: &str) -> bool {
    let root = path.get(..2).filter(|r| r.ends_with(':'));
    path.starts_with("\\\\") && !path.starts_with("\\\\?\\") || root.is_some_and(|r| unsafe { GetDriveTypeW(&h(&format!("{r}\\"))) } == 4)
}

/// On a server or a phone, where Kept itself does what Windows does elsewhere.
pub fn beyond(path: &str) -> bool {
    crate::ftp::is(path) || crate::device::is(path)
}

pub fn same_volume(a: &str, b: &str) -> bool {
    let (mut x, mut y) = ([0u16; 512], [0u16; 512]);
    unsafe { GetVolumePathNameW(&h(a), &mut x).is_ok() && GetVolumePathNameW(&h(b), &mut y).is_ok() && alike(&text(&x), &text(&y)) }
}

/// A name Windows keeps for a device, such as NUL or COM1, with or without an ending: no file may be called so.
pub fn device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.as_bytes()[3].is_ascii_digit();
    numbered || matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
}

pub fn good_name(name: &str) -> bool {
    !device_name(name) && !name.is_empty() && name != "." && name != ".." && !name.ends_with([' ', '.']) && !name.chars().any(|c| (c as u32) < 32 || "\\/:*?\"<>|".contains(c))
}

pub fn numbered(stem: &str, number: usize, extension: &str) -> String {
    format!("{stem} ({number}){extension}")
}

/// A name in this folder that nothing has yet.
/// Renaming many at once: in the typed name, `*` stands for the name the file has and a run of `#` for its number,
/// with as many digits as there are signs. None when the typed name has neither.
pub fn patterned(typed: &str, old: &str, number: usize) -> Option<String> {
    if !typed.contains(['*', '#']) {
        return None;
    }
    let mut out = String::new();
    let mut signs = 0;
    for c in typed.chars().chain(['\0']) {
        if c == '#' {
            signs += 1;
            continue;
        }
        if signs > 0 {
            out += &format!("{number:0signs$}");
            signs = 0;
        }
        match c {
            '*' => out += old,
            '\0' => {}
            c => out.push(c),
        }
    }
    Some(out)
}

pub fn free_name(folder: &str, stem: &str, extension: &str) -> String {
    let mut path = join(folder, &format!("{stem}{extension}"));
    let mut n = 2;
    while exists(&path) {
        path = join(folder, &numbered(stem, n, extension));
        n += 1;
    }
    path
}

// ---------------------------------------------------------------- searching

/// The plain letter behind each one with a sign, from U+00C0 and from U+1E00 on. A gap: it stays as it is.
const PLAIN: &[u8; 192] = b"aaaaaa ceeeeiiiidnooooo ouuuuy  aaaaaa ceeeeiiiidnooooo ouuuuy yaaaaaaccccccccddddeeeeeeeeeegggggggghhhhiiiiiiiiii  jjkkkllllllllllnnnnnnnnnoooooo  rrrrrrssssssssttttttuuuuuuuuuuuuwwyyyzzzzzzs";
const PLAIN_MORE: &[u8; 256] = b"aabbbbbbccddddddddddeeeeeeeeeeffgghhhhhhhhhhiiiikkkkkkllllllllmmmmmmnnnnnnnnoooooooopppprrrrrrrrssssssssssttttttttuuuuuuuuuuvvvvwwwwwwwwwwxxxxyyzzzzzzhtwy s    aaaaaaaaaaaaaaaaaaaaaaaaeeeeeeeeeeeeeeeeiiiioooooooooooooooooooooooouuuuuuuuuuuuuuyyyyyyyy      ";

fn folded(c: char, out: &mut String) {
    let plain = match c {
        '\u{00C0}'..='\u{017F}' => PLAIN[c as usize - 0xC0],
        '\u{1E00}'..='\u{1EFF}' => PLAIN_MORE[c as usize - 0x1E00],
        _ => b' ',
    };
    if plain != b' ' {
        return out.push(plain as char);
    }
    match c {
        '\u{0300}'..='\u{036F}' => {} // a sign written after its letter, as a Mac writes them
        'æ' | 'Æ' => out.push_str("ae"),
        'œ' | 'Œ' => out.push_str("oe"),
        'ß' | 'ẞ' => out.push_str("ss"),
        '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' => {} // vowel marks and the stretching line
        '\u{0622}' | '\u{0623}' | '\u{0625}' | '\u{0671}' => out.push('\u{0627}'), // every alef is an alef
        '\u{0649}' => out.push('\u{064A}'),                     // final yeh with or without dots
        '\u{0629}' => out.push('\u{0647}'),                     // teh marbuta and heh
        _ => out.extend(c.to_lowercase()),
    }
}

/// Puts `text` into `out` without capitals and accents, without Arabic vowel marks and with one form of alef.
pub fn fold_into(text: &str, out: &mut String) {
    out.clear();
    if text.is_ascii() {
        out.push_str(text);
        out.make_ascii_lowercase();
    } else {
        for c in text.chars() {
            folded(c, out);
        }
    }
}

pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold_into(text, &mut out);
    out
}

pub fn words(query: &str) -> Vec<String> {
    fold(query).split_whitespace().map(String::from).collect()
}

/// * for anything, ? for one letter.
pub fn wild(name: &[u8], pattern: &[u8]) -> bool {
    // A letter that is not a plain one takes several bytes.
    let long = |at: usize| match name[at] {
        0xF0.. => 4,
        0xE0.. => 3,
        0xC0.. => 2,
        _ => 1,
    };
    let (mut n, mut p, mut star, mut from) = (0, 0, None, 0);
    while n < name.len() {
        if p < pattern.len() && pattern[p] == b'?' {
            n += long(n);
            p += 1;
        } else if p < pattern.len() && pattern[p] == name[n] && pattern[p] != b'*' {
            n += 1;
            p += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            from = n;
            p += 1;
        } else if let Some(s) = star {
            p = s + 1;
            from += long(from);
            n = from;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == b'*')
}

/// Every word has to be somewhere in the name. Both sides folded.
pub fn matches(name: &str, words: &[String]) -> bool {
    !words.is_empty() && words.iter().all(|w| if w.contains(['*', '?']) { wild(name.as_bytes(), w.as_bytes()) } else { name.contains(w.as_str()) })
}

// ---------------------------------------------------------------- showing sizes and dates

/// Windows writes "3 bytes" in its own language. Arabic has a form for one, for two, for three to ten and for more.
pub fn arabic_bytes(n: u64) -> String {
    match (n, n % 100) {
        (1, _) => "بايت واحد".into(),
        (2, _) => "بايتان".into(),
        (_, 3..=10) => format!("{n} بايتات"),
        (_, 11..=99) => format!("{n} بايتًا"),
        _ => format!("{n} بايت"),
    }
}

pub fn size_text(bytes: u64) -> String {
    if bytes == 1 {
        return crate::words::tr("1 byte").into(); // Windows says "1 bytes"
    }
    if bytes < 1024 && crate::words::arabic() {
        return arabic_bytes(bytes);
    }
    let mut out = [0u16; 64];
    unsafe {
        StrFormatByteSizeW(bytes as i64, &mut out);
    }
    if crate::words::arabic() {
        return format!("\u{200E}{}", text(&out)); // the mark keeps "9.68 KB" in that order inside an Arabic sentence
    }
    text(&out)
}

pub fn date_text(time: u64) -> String {
    if time == 0 {
        return String::new();
    }
    let ft = FILETIME { dwLowDateTime: time as u32, dwHighDateTime: (time >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let (mut date, mut clock) = ([0u16; 64], [0u16; 64]);
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            return String::new();
        }
        GetDateFormatEx(None, DATE_SHORTDATE, Some(&local), None, Some(&mut date), None);
        GetTimeFormatEx(None, TIME_NOSECONDS, Some(&local), None, Some(&mut clock));
    }
    format!("{}  {}", text(&date), text(&clock))
}

pub fn count_text(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What went wrong, in the language Kept speaks: Windows' own words for its own errors.
pub fn fault(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => Some(error_text(code as u32)).filter(|t| !t.is_empty()).unwrap_or_else(|| e.to_string()),
        None if e.kind() == std::io::ErrorKind::NotFound => crate::words::tr("It is no longer there.").into(),
        None => crate::words::said(&e.to_string()),
    }
}

pub fn error_text(code: u32) -> String {
    use windows::Win32::System::Diagnostics::Debug::*;
    let mut out = [0u16; 512];
    unsafe {
        FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, None, code, 0, windows::core::PWSTR(out.as_mut_ptr()), 512, None);
    }
    text(&out).replace(['\r', '\n'], " ").trim().into()
}

/// The code behind a Windows error, without the wrapping of COM.
pub fn code_of(e: &windows::core::Error) -> u32 {
    let hr = e.code().0 as u32;
    if hr & 0xFFFF0000 == 0x80070000 { hr & 0xFFFF } else { hr }
}

pub fn own_path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
}

pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 16)
}
