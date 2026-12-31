//! Reading folders, searching below them and watching them. Nothing here changes a file.
use crate::base::*;
use std::cmp::Ordering as Order;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows::Win32::System::Com::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

pub const FOLDER: u32 = FILE_ATTRIBUTE_DIRECTORY.0;
pub const HIDDEN: u32 = FILE_ATTRIBUTE_HIDDEN.0;
pub const SYSTEM: u32 = FILE_ATTRIBUTE_SYSTEM.0;
pub const LINK: u32 = FILE_ATTRIBUTE_REPARSE_POINT.0;

#[derive(Clone, Default, Debug)]
pub struct Item {
    /// What is shown, with the extension.
    pub name: String,
    /// Search results: the folder below the searched one. Drives: the root, such as C:\.
    pub place: String,
    pub attributes: u32,
    pub size: u64,
    /// A FILETIME as one number.
    pub modified: u64,
    /// "PNG File", as Windows calls it.
    pub kind: &'static str,
    /// Drives only: all of it, and what is free.
    pub total: u64,
    pub free: u64,
    pub selected: bool,
}

impl Item {
    pub fn folder(&self) -> bool {
        self.attributes & FOLDER != 0
    }
    pub fn hidden(&self) -> bool {
        self.attributes & HIDDEN != 0
    }
    /// The contents live in the cloud: reading them would start a download.
    pub fn in_cloud(&self) -> bool {
        self.attributes & (FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0) != 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Sort {
    #[default]
    Name,
    Modified,
    Type,
    Size,
}

impl Sort {
    pub fn from(n: i32) -> Sort {
        [Sort::Name, Sort::Modified, Sort::Type, Sort::Size][n.clamp(0, 3) as usize]
    }
}

/// The answer of a background thread, sent as WM_LISTED.
#[derive(Default)]
pub struct Listing {
    pub tab: usize,
    /// Answers to an older question are thrown away.
    pub serial: u32,
    pub error: u32,
    pub search: bool,
    /// Everything has arrived.
    pub done: bool,
    /// These come after the ones that arrived before.
    pub more: bool,
    /// The folder is inside a ZIP.
    pub packed: bool,
    pub items: Vec<Item>,
}

pub type Cancel = Arc<AtomicBool>;

/// Starts COM on this thread and ends it again.
pub struct Com;
impl Com {
    pub fn start() -> Com {
        unsafe { _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        Com
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

// ---------------------------------------------------------------- types

/// "PNG File", as Windows calls it. Asked once for each extension.
pub fn type_name(name: &str, folder: bool) -> &'static str {
    static KNOWN: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
    let key = if folder { "\\".to_string() } else { extension(name) };
    if let Some(found) = KNOWN.lock().unwrap().get_or_insert_default().get(&key) {
        return found;
    }
    let mut info = SHFILEINFOW::default();
    let (sample, attributes) = if folder { ("folder".to_string(), FILE_ATTRIBUTE_DIRECTORY) } else { (format!("file{key}"), FILE_ATTRIBUTE_NORMAL) };
    unsafe {
        SHGetFileInfoW(&h(&sample), attributes, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES);
    }
    let name: &'static str = Box::leak(text(&info.szTypeName).into_boxed_str());
    KNOWN.lock().unwrap().get_or_insert_default().entry(key).or_insert(name)
}

/// The same, remembering the last answers without a lock. For long lists.
#[derive(Default)]
pub struct Types {
    known: HashMap<String, &'static str>,
    folder: Option<&'static str>,
}
impl Types {
    pub fn of(&mut self, name: &str, folder: bool) -> &'static str {
        if folder {
            return self.folder.get_or_insert_with(|| type_name(name, true));
        }
        let e = extension_of(name);
        if let Some(found) = self.known.get(e) {
            return found;
        }
        let kind = type_name(name, false);
        self.known.insert(e.to_string(), kind);
        kind
    }
}

// ---------------------------------------------------------------- one folder

/// One entry as the disk gives it.
pub struct Entry<'a> {
    pub name: &'a [u16],
    pub attributes: u32,
    pub size: u64,
    pub modified: u64,
}

struct Held(HANDLE);
impl Drop for Held {
    fn drop(&mut self) {
        unsafe { _ = CloseHandle(self.0) }
    }
}

/// Calls `each` for everything in the folder, until it answers false. The error is one of Windows, 0 for none.
/// Many entries come with one question, which is what makes large folders open fast.
pub fn each_entry(path: &str, buffer: &mut Vec<u64>, mut each: impl FnMut(Entry) -> bool) -> u32 {
    if buffer.is_empty() {
        buffer.resize(32 * 1024, 0); // 256 KB
    }
    let handle = unsafe { CreateFileW(&long(path), FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) };
    let handle = match handle {
        Ok(h) => Held(h),
        Err(e) => return code_of(&e),
    };
    let mut first = true;
    loop {
        let got = unsafe { GetFileInformationByHandleEx(handle.0, FileFullDirectoryInfo, buffer.as_mut_ptr() as *mut _, (buffer.len() * 8) as u32) };
        if let Err(e) = got {
            return match code_of(&e) {
                c if c == ERROR_NO_MORE_FILES.0 || c == ERROR_FILE_NOT_FOUND.0 => 0,
                c if first && (c == ERROR_INVALID_PARAMETER.0 || c == ERROR_NOT_SUPPORTED.0 || c == ERROR_INVALID_FUNCTION.0) => {
                    drop(handle);
                    each_entry_slowly(path, each)
                }
                c => c,
            };
        }
        first = false;
        let mut at = buffer.as_ptr() as *const u8;
        loop {
            let (next, ok) = unsafe {
                let info = &*(at as *const FILE_FULL_DIR_INFO);
                let name = std::slice::from_raw_parts(info.FileName.as_ptr(), info.FileNameLength as usize / 2);
                let dots = name == [46] || name == [46, 46];
                let entry = Entry { name, attributes: info.FileAttributes, size: if info.FileAttributes & FOLDER != 0 { 0 } else { info.EndOfFile as u64 }, modified: info.LastWriteTime as u64 };
                (info.NextEntryOffset as usize, dots || each(entry))
            };
            if !ok {
                return 0;
            }
            if next == 0 {
                break;
            }
            at = unsafe { at.add(next) };
        }
    }
}

/// For the few disks and servers that do not know the fast question.
fn each_entry_slowly(path: &str, mut each: impl FnMut(Entry) -> bool) -> u32 {
    let mut found = WIN32_FIND_DATAW::default();
    unsafe {
        let handle = match FindFirstFileExW(&long(&join(path, "*")), FindExInfoBasic, &mut found as *mut _ as *mut _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) {
            Ok(h) => h,
            Err(e) => return if code_of(&e) == ERROR_FILE_NOT_FOUND.0 { 0 } else { code_of(&e) },
        };
        loop {
            let end = found.cFileName.iter().position(|&c| c == 0).unwrap_or(0);
            let name = &found.cFileName[..end];
            let a = found.dwFileAttributes;
            let size = if a & FOLDER != 0 { 0 } else { (found.nFileSizeHigh as u64) << 32 | found.nFileSizeLow as u64 };
            let modified = (found.ftLastWriteTime.dwHighDateTime as u64) << 32 | found.ftLastWriteTime.dwLowDateTime as u64;
            if name != [46] && name != [46, 46] && !each(Entry { name, attributes: a, size, modified }) {
                break;
            }
            if FindNextFileW(handle, &mut found).is_err() {
                break;
            }
        }
        _ = FindClose(handle);
    }
    0
}

/// Windows' own files stay out of sight, also when hidden files are shown.
fn seen(attributes: u32, hidden: bool) -> bool {
    attributes & HIDDEN == 0 || (hidden && attributes & SYSTEM == 0)
}

pub fn read_folder(path: &str, hidden: bool, items: &mut Vec<Item>) -> u32 {
    let mut types = Types::default();
    let error = each_entry(path, &mut Vec::new(), |e| {
        if seen(e.attributes, hidden) {
            let name = String::from_utf16_lossy(e.name);
            let kind = types.of(&name, e.attributes & FOLDER != 0);
            items.push(Item { name, attributes: e.attributes, size: e.size, modified: e.modified, kind, ..Default::default() });
        }
        true
    });
    match WIN32_ERROR(error) {
        ERROR_INVALID_PARAMETER => ERROR_DIRECTORY.0,
        ERROR_FILE_NOT_FOUND => ERROR_PATH_NOT_FOUND.0,
        _ => error,
    }
}

/// A single file, as it is now.
pub fn read_item(path: &str) -> Option<Item> {
    let mut a = WIN32_FILE_ATTRIBUTE_DATA::default();
    unsafe { GetFileAttributesExW(&long(path), GetFileExInfoStandard, &mut a as *mut _ as *mut _).ok()? };
    let name = leaf(path).to_string();
    let folder = a.dwFileAttributes & FOLDER != 0;
    Some(Item {
        kind: type_name(&name, folder),
        name,
        attributes: a.dwFileAttributes,
        size: if folder { 0 } else { (a.nFileSizeHigh as u64) << 32 | a.nFileSizeLow as u64 },
        modified: (a.ftLastWriteTime.dwHighDateTime as u64) << 32 | a.ftLastWriteTime.dwLowDateTime as u64,
        ..Default::default()
    })
}

// ---------------------------------------------------------------- the order

/// Bytes that sort the way File Explorer sorts names: "Invoice 2" before "Invoice 10". Made once for each name, so that
/// sorting only compares bytes.
fn sort_key(name: &str, units: &mut Vec<u16>, out: &mut Vec<u8>) {
    units.clear();
    units.extend(name.encode_utf16());
    if units.is_empty() {
        return;
    }
    let start = out.len();
    let flags = LCMAP_SORTKEY | NORM_IGNORECASE.0 | SORT_DIGITSASNUMBERS.0;
    let mut room = units.len() * 4 + 32;
    for _ in 0..2 {
        out.resize(start + room, 0);
        // The answer is bytes, although the parameter says letters.
        let got = unsafe { LCMapStringEx(PCWSTR::null(), flags, units, Some(std::slice::from_raw_parts_mut(out.as_mut_ptr().add(start) as *mut u16, room)), None, None, LPARAM(0)) };
        if got > 0 {
            out.truncate(start + got as usize);
            return;
        }
        room = units.len() * 24 + 256;
    }
    out.truncate(start);
    out.extend(name.to_lowercase().bytes());
}

struct Keys {
    bytes: Vec<u8>,
    ends: Vec<usize>,
}
impl Keys {
    fn of(names: &[&str]) -> Keys {
        let mut keys = Keys { bytes: Vec::with_capacity(names.len() * 48), ends: Vec::with_capacity(names.len()) };
        let mut units = Vec::new();
        for name in names {
            sort_key(name, &mut units, &mut keys.bytes);
            keys.ends.push(keys.bytes.len());
        }
        keys
    }
    fn at(&self, i: usize) -> &[u8] {
        &self.bytes[if i == 0 { 0 } else { self.ends[i - 1] }..self.ends[i]]
    }
}

pub fn compare_names(a: &str, b: &str) -> Order {
    let k = Keys::of(&[a, b]);
    k.at(0).cmp(k.at(1))
}

/// How much is in these folders, with everything below them: bytes, files and folders. `go` hears of it after each
/// folder and can end it.
pub fn weigh(mut left: Vec<String>, mut go: impl FnMut(u64, usize, usize) -> bool) -> Option<(u64, usize, usize)> {
    let (mut bytes, mut files, mut folders, mut buffer) = (0, 0, 0, Vec::new());
    while let Some(folder) = left.pop() {
        each_entry(&folder, &mut buffer, |e| {
            if e.attributes & FOLDER != 0 {
                folders += 1;
                if e.attributes & LINK == 0 {
                    left.push(join(&folder, &String::from_utf16_lossy(e.name)));
                }
            } else {
                files += 1;
                bytes += e.size;
            }
            true
        });
        if !go(bytes, files, folders) {
            return None;
        }
    }
    Some((bytes, files, folders))
}

/// The folder in the large look, and what is known of what is in it.
pub struct Weighed {
    pub path: String,
    pub all: (u64, usize, usize),
    pub stop: Cancel,
}
impl Drop for Weighed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Tells how much is in a folder, now and then while it counts.
pub fn weigh_in_background(window: Win, message: u32, path: String, stop: Cancel) {
    std::thread::spawn(move || {
        let mut said = ticks();
        let all = weigh(vec![path.clone()], |b, f, d| {
            if ticks() - said > 120 {
                said = ticks();
                window.send(message, 0, (path.clone(), (b, f, d)));
            }
            !stop.load(Ordering::Relaxed)
        });
        if let Some(all) = all {
            window.send(message, 0, (path, all));
        }
    });
}

/// The places of these names in the order a folder counts them, those with a smaller number first.
pub fn in_order(names: &[&str], first: impl Fn(usize) -> u32) -> Vec<usize> {
    let keys = Keys::of(names);
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by(|&a, &b| first(a).cmp(&first(b)).then_with(|| keys.at(a).cmp(keys.at(b))));
    order
}

pub fn sort_items(items: &mut Vec<Item>, by: Sort, down: bool) {
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    let part = (names.len() / cores() + 1).max(2000);
    let keys: Vec<Keys> = if names.len() <= part {
        vec![Keys::of(&names)]
    } else {
        std::thread::scope(|s| names.chunks(part).map(|c| s.spawn(move || Keys::of(c))).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).collect())
    };
    // Kinds sort by their name too, so give each its place in the order.
    let mut kinds: Vec<&'static str> = Vec::new();
    if by == Sort::Type {
        kinds = items.iter().map(|i| i.kind).collect::<std::collections::HashSet<_>>().into_iter().collect();
        kinds.sort_by(|a, b| compare_names(a, b));
    }
    struct Row<'a> {
        file: bool,
        first: u64,
        start: u64,
        key: &'a [u8],
        index: usize,
    }
    let mut rows: Vec<Row> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let key = keys[index / part].at(index % part);
        let mut start = [0u8; 8];
        let n = key.len().min(8);
        start[..n].copy_from_slice(&key[..n]);
        let first = match by {
            Sort::Name => 0,
            Sort::Modified => item.modified,
            Sort::Size => item.size,
            Sort::Type => kinds.iter().position(|k| *k == item.kind).unwrap_or(0) as u64,
        };
        rows.push(Row { file: !item.folder(), first: if down { !first } else { first }, start: u64::from_be_bytes(start), key, index });
    }
    let reverse = by == Sort::Name && down;
    rows.sort_unstable_by(|a, b| {
        let name = || {
            let o = a.start.cmp(&b.start).then_with(|| a.key.cmp(b.key));
            if reverse { o.reverse() } else { o }
        };
        a.file.cmp(&b.file).then(a.first.cmp(&b.first)).then_with(name).then(a.index.cmp(&b.index))
    });
    let order: Vec<usize> = rows.into_iter().map(|r| r.index).collect();
    let mut old: Vec<Option<Item>> = std::mem::take(items).into_iter().map(Some).collect();
    items.extend(order.into_iter().filter_map(|i| old[i].take()));
}

// ---------------------------------------------------------------- in the background

fn in_archive(path: &str) -> Option<(String, String)> {
    let lower = path.to_ascii_lowercase();
    if lower.contains(".zip") || lower.contains(".rar") || lower.contains(".7z") { crate::archive::inside(path) } else { None }
}

fn archive_error(e: &std::io::Error) -> u32 {
    match e.kind() {
        std::io::ErrorKind::NotFound => ERROR_PATH_NOT_FOUND.0,
        std::io::ErrorKind::PermissionDenied => ERROR_WRONG_PASSWORD.0,
        _ => ERROR_FILE_CORRUPT.0,
    }
}

/// What is in a place that is no folder of a disk: a phone, the network, the Recycle Bin or a server. None: it is a folder.
fn elsewhere(path: &str) -> Option<std::result::Result<Vec<Item>, u32>> {
    let mut types = Types::default();
    let mark = |folder: bool| if folder { FOLDER } else { 0x80 };
    if crate::device::is(path) {
        // A phone or camera on a cable: Windows reads it, slowly at times.
        return Some(crate::device::list(path).map(|all| all.into_iter().map(|e| Item { kind: types.of(&e.name, e.folder), attributes: if e.folder { FOLDER } else { 0 }, size: e.size, modified: e.modified, name: e.name, place: e.path, ..Default::default() }).collect()));
    }
    if crate::net::is(path) {
        return Some(crate::net::list(path).map(|names| names.into_iter().map(|name| Item { kind: types.of(&name, true), name, attributes: FOLDER, ..Default::default() }).collect()));
    }
    if crate::bin::is(path) {
        return Some(Ok(crate::bin::list().into_iter().map(|g| Item { kind: types.of(leaf(&g.from), g.folder), name: leaf(&g.from).into(), place: parent(&g.from).into(), attributes: mark(g.folder), size: g.size, modified: g.deleted, ..Default::default() }).collect()));
    }
    if crate::ftp::is(path) {
        return Some(match crate::ftp::list(path) {
            Ok(found) => Ok(found.into_iter().map(|f| Item { kind: types.of(&f.name, f.folder), name: f.name, attributes: mark(f.folder), size: f.size, modified: f.modified, ..Default::default() }).collect()),
            Err(e) => Err(match e.kind() {
                std::io::ErrorKind::NotFound => ERROR_PATH_NOT_FOUND.0,
                std::io::ErrorKind::PermissionDenied => ERROR_LOGON_FAILURE.0,
                _ => ERROR_BAD_NETPATH.0,
            }),
        });
    }
    None
}

/// Looks in a place that is no folder of a disk, and below it where it has folders. False: it is a folder of a disk.
fn search_elsewhere(window: Win, message: u32, path: &str, words: &[String], cancel: &Cancel, blank: impl Fn() -> Listing) -> bool {
    let fits = |name: &str| {
        let mut folded = String::new();
        fold_into(name, &mut folded);
        matches(&folded, words)
    };
    let split = |name: &str| name.rsplit_once('\\').map_or((String::new(), name.to_string()), |(a, b)| (a.to_string(), b.to_string()));
    if let Some((zip, within)) = in_archive(path) {
        let mut types = Types::default();
        let mut answer = Listing { done: true, ..blank() };
        match crate::archive::all_below(&zip, &within) {
            Ok(all) => {
                let found = all.into_iter().filter(|f| fits(&split(&f.name).1)).take(MOST);
                answer.items.extend(found.map(|f| Item { kind: types.of(&split(&f.name).1, f.folder), name: split(&f.name).1, place: split(&f.name).0, attributes: if f.folder { FOLDER } else { 0x80 }, size: f.size, modified: f.modified, ..Default::default() }));
                sort_items(&mut answer.items, Sort::Name, false);
                // What lies nearest comes first.
                answer.items.sort_by_key(|i| if i.place.is_empty() { 0 } else { 1 + i.place.matches('\\').count() });
            }
            Err(e) => answer.error = archive_error(&e),
        }
        window.send(message, 0, answer);
        return true;
    }
    if !(beyond(path) || crate::net::is(path) || crate::bin::is(path)) {
        return false;
    }
    // Phones and servers have folders to go down into. In the Recycle Bin and among computers there is one list.
    let (phone, server) = (crate::device::is(path), crate::ftp::is(path));
    let (mut now, mut any, mut found) = (vec![(path.to_string(), String::new())], false, 0);
    let mut answer = blank();
    while !now.is_empty() {
        let mut next = Vec::new();
        for (folder, below) in now {
            if cancel.load(Ordering::Relaxed) {
                return true;
            }
            let mut items = match elsewhere(&folder) {
                Some(Ok(items)) => items,
                Some(Err(code)) if folder == path => {
                    window.send(message, 0, Listing { done: true, error: code, ..blank() });
                    return true;
                }
                _ => continue,
            };
            sort_items(&mut items, Sort::Name, false);
            for item in items.iter().filter(|i| i.folder()) {
                if phone {
                    next.push((item.place.clone(), String::new()));
                } else if server {
                    next.push((join(&folder, &item.name), join(&below, &item.name)));
                }
            }
            items.retain(|i| fits(&i.name));
            if server {
                items.iter_mut().for_each(|i| i.place = below.clone());
            }
            found += items.len();
            if !items.is_empty() {
                window.send(message, 0, Listing { items, more: any, ..blank() });
                any = true;
            }
        }
        now = if found < MOST { next } else { Vec::new() };
    }
    (answer.done, answer.more) = (true, any);
    window.send(message, 0, answer);
    true
}

pub fn list_in_background(window: Win, message: u32, tab: usize, serial: u32, path: String, hidden: bool, by: Sort, down: bool) {
    std::thread::spawn(move || {
        let _com = Com::start();
        let mut answer = Listing { tab, serial, done: true, ..Default::default() };
        if let Some(found) = elsewhere(&path) {
            answer.packed = true;
            match found {
                Ok(items) => answer.items = items,
                Err(code) => answer.error = code,
            }
            sort_items(&mut answer.items, by, down);
            window.send(message, 0, answer);
            return;
        }
        match in_archive(&path) {
            Some((zip, within)) => {
                answer.packed = true;
                let mut types = Types::default();
                match crate::archive::list(&zip, &within) {
                    Ok(found) => answer.items.extend(found.into_iter().map(|f| Item { kind: types.of(&f.name, f.folder), name: f.name, attributes: if f.folder { FOLDER } else { 0x80 }, size: f.size, modified: f.modified, ..Default::default() })),
                    Err(e) => answer.error = archive_error(&e),
                }
            }
            None => answer.error = read_folder(&path, hidden, &mut answer.items),
        }
        sort_items(&mut answer.items, by, down);
        window.send(message, 0, answer);
    });
}

/// How much is in some folders of a listing, as far as it has been counted.
pub struct Sizes {
    pub tab: usize,
    pub serial: u32,
    /// The name of the folder and the bytes in it.
    pub sizes: Vec<(String, u64)>,
}

/// Everything below a folder added up. Links are not followed. None: told to stop.
pub fn folder_size(path: &str, buffer: &mut Vec<u64>, cancel: &Cancel) -> Option<u64> {
    let (mut total, mut waiting) = (0u64, vec![path.to_string()]);
    while let Some(folder) = waiting.pop() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut below = Vec::new();
        each_entry(&folder, buffer, |e| {
            if e.attributes & FOLDER == 0 {
                total += e.size;
            } else if e.attributes & LINK == 0 {
                below.push(String::from_utf16_lossy(e.name));
            }
            true
        });
        waiting.extend(below.iter().map(|n| join(&folder, n)));
    }
    Some(total)
}

/// Counts the folders one after the other, the small answers arriving first as they are ready.
pub fn sizes_in_background(window: Win, message: u32, tab: usize, serial: u32, folder: String, names: Vec<String>, cancel: Cancel) {
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let (mut sizes, mut sent) = (Vec::new(), crate::base::ticks());
        for (i, name) in names.iter().enumerate() {
            let Some(size) = folder_size(&join(&folder, name), &mut buffer, &cancel) else { return };
            sizes.push((name.clone(), size));
            if i + 1 == names.len() || crate::base::ticks() - sent > 150 {
                window.send(message, 0, Sizes { tab, serial, sizes: std::mem::take(&mut sizes) });
                sent = crate::base::ticks();
            }
        }
    });
}

/// What a kind of file lets through, from the words a program has for it: "JPEG (*.JPG;*.JPEG)". Empty: every file.
/// None when the words do not say.
pub fn patterns(kind: &str) -> Option<Vec<String>> {
    let lower = kind.to_lowercase();
    if lower.contains('\u{2026}') || lower.contains("...") {
        return None; // cut short: some of them are not to be seen
    }
    let all: Vec<String> = lower
        .split([';', ',', ' ', '(', ')', '[', ']', '|'])
        .map(|p| p.trim())
        .filter(|p| p.contains(['*', '?']))
        .map(String::from)
        .collect();
    match () {
        _ if all.is_empty() => None,
        _ if all.iter().any(|p| p == "*" || p == "*.*") => Some(Vec::new()),
        _ => Some(all),
    }
}

/// Whether a name fits one of them, as Windows' own windows decide it. No patterns let every name through.
pub fn fits(name: &str, patterns: &[String]) -> bool {
    fn one(name: &[char], pattern: &[char]) -> bool {
        match pattern.split_first() {
            None => name.is_empty(),
            Some(('*', rest)) => (0..=name.len()).any(|i| one(&name[i..], rest)),
            Some((p, rest)) => name.first().is_some_and(|n| *p == '?' || n == p) && one(&name[1..], rest),
        }
    }
    let name: Vec<char> = name.to_lowercase().chars().collect();
    patterns.is_empty() || patterns.iter().any(|p| one(&name, &p.chars().collect::<Vec<_>>()))
}

const MOST: usize = 20000;

/// Looks below a folder. What the list of all names knows comes at once. Then the disk itself is asked, level by level, so
/// that nothing is missed.
pub fn search_in_background(window: Win, message: u32, tab: usize, serial: u32, path: String, query: String, hidden: bool, cancel: Cancel) {
    std::thread::spawn(move || {
        let _com = Com::start();
        let words = words(&query);
        let mut types = Types::default();
        let mut sent = std::collections::HashSet::new();
        let answer = |items, done, more| Listing { tab, serial, search: true, done, more, items, ..Default::default() };
        let stopped = || cancel.load(Ordering::Relaxed);

        let whole = path.is_empty();
        if !whole && search_elsewhere(window, message, &path, &words, &cancel, || Listing { packed: true, ..answer(Vec::new(), false, false) }) {
            return;
        }
        for part in [60, MOST] {
            let before = !sent.is_empty();
            let mut items = Vec::new();
            for found in crate::index::find(&words, &path, if whole { part.min(3000) } else { part }) {
                if stopped() {
                    return;
                }
                if sent.contains(&found) {
                    continue;
                }
                let Some(mut item) = read_item(&found).filter(|i| seen(i.attributes, hidden)) else { continue };
                let above = parent(&found);
                item.place = if whole { above.into() } else { above.get(path.len()..).unwrap_or("").trim_start_matches('\\').into() };
                items.push(item);
                sent.insert(found);
            }
            if !items.is_empty() {
                window.send(message, 0, answer(items, false, before));
            }
        }
        if whole {
            window.send(message, 0, answer(Vec::new(), true, !sent.is_empty()));
            return;
        }

        let mut any = !sent.is_empty();
        let mut now = vec![String::new()]; // folders below the searched one, level by level: the nearest results come first
        let (mut batch, mut buffer, mut folded, mut last) = (Vec::new(), Vec::new(), String::new(), ticks());
        while !now.is_empty() && !stopped() && sent.len() < MOST {
            let mut next = Vec::new();
            for below in &now {
                if stopped() || sent.len() >= MOST {
                    break;
                }
                let folder = join(&path, below);
                let (mut here, mut inner) = (Vec::new(), Vec::new());
                each_entry(&folder, &mut buffer, |e| {
                    if !seen(e.attributes, hidden) {
                        return true;
                    }
                    let name = String::from_utf16_lossy(e.name);
                    let is_folder = e.attributes & FOLDER != 0;
                    // A link to another folder could lead round in circles.
                    if is_folder && e.attributes & LINK == 0 {
                        inner.push(name.clone());
                    }
                    fold_into(&name, &mut folded);
                    if matches(&folded, &words) {
                        let whole = join(&folder, &name);
                        if sent.insert(whole) {
                            let kind = types.of(&name, is_folder);
                            here.push(Item { name, place: below.clone(), attributes: e.attributes, size: e.size, modified: e.modified, kind, ..Default::default() });
                        }
                    }
                    !stopped()
                });
                // What one folder holds stands in the order it has there.
                sort_items(&mut here, Sort::Name, false);
                batch.append(&mut here);
                let names: Vec<&str> = inner.iter().map(String::as_str).collect();
                next.extend(in_order(&names, |_| 0).into_iter().map(|i| join(below, names[i])));
                if !batch.is_empty() && ticks() - last > 80 {
                    window.send(message, 0, answer(std::mem::take(&mut batch), false, any));
                    any = true;
                    last = ticks();
                }
            }
            now = next;
        }
        window.send(message, 0, answer(batch, true, any));
    });
}

/// A number that is the same for the same bytes. `most`: only so many from the start. None: unreadable or told to stop.
fn content_mark(path: &str, most: u64, cancel: &Cancel) -> Option<u64> {
    use std::hash::Hasher;
    use std::io::Read;
    let mut file = std::fs::File::open(long(path).to_string_lossy()).ok()?.take(most);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let n = file.read(&mut buffer).ok()?;
        if n == 0 {
            return Some(hasher.finish());
        }
        hasher.write(&buffer[..n]);
    }
}

/// Files below `root` that hold exactly the same bytes, each group together, the largest first. Empty files and links are left out.
pub fn duplicates(root: &str, hidden: bool, cancel: &Cancel) -> Vec<Vec<String>> {
    let mut by_size: std::collections::HashMap<u64, Vec<String>> = Default::default();
    let (mut buffer, mut waiting) = (Vec::new(), vec![root.to_string()]);
    while let Some(folder) = waiting.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let mut below = Vec::new();
        each_entry(&folder, &mut buffer, |e| {
            if e.attributes & LINK != 0 || !seen(e.attributes, hidden) {
                return true;
            }
            let path = join(&folder, &String::from_utf16_lossy(e.name));
            // What lies only in the cloud stays there: comparing it would fetch all of it.
            let away = Item { attributes: e.attributes, ..Default::default() }.in_cloud();
            if e.attributes & FOLDER != 0 {
                below.push(path);
            } else if e.size > 0 && !away {
                by_size.entry(e.size).or_default().push(path);
            }
            true
        });
        waiting.append(&mut below);
    }
    let mut sizes: Vec<(u64, Vec<String>)> = by_size.into_iter().filter(|(_, paths)| paths.len() > 1).collect();
    sizes.sort_by(|a, b| b.0.cmp(&a.0));
    let mut groups = Vec::new();
    for (size, paths) in sizes {
        // The same size is only a hint: the start is compared first, and the whole file only when the start is the same.
        let mut same = vec![paths];
        for most in [1 << 16, u64::MAX] {
            if most == u64::MAX && size <= 1 << 16 {
                break;
            }
            let mut next = Vec::new();
            for group in same {
                let mut by_mark: std::collections::BTreeMap<u64, Vec<String>> = Default::default();
                for path in group {
                    if let Some(mark) = content_mark(&path, most, cancel) {
                        by_mark.entry(mark).or_default().push(path);
                    }
                }
                next.extend(by_mark.into_values().filter(|g| g.len() > 1));
            }
            same = next;
        }
        for mut group in same {
            group.sort_by(|a, b| compare_names(a, b));
            groups.push(group);
        }
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
    }
    groups
}

/// What is different between two folders, with everything below them: files that are only in one of them, and files
/// that are in both under the same name but with another size or another time of change. Both of such a pair.
pub fn differences(one: &str, other: &str, hidden: bool, cancel: &Cancel) -> Vec<String> {
    let all = |root: &str| {
        let mut found: std::collections::BTreeMap<String, (String, u64, u64)> = Default::default();
        let (mut buffer, mut waiting) = (Vec::new(), vec![root.to_string()]);
        while let Some(folder) = waiting.pop() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let mut below = Vec::new();
            each_entry(&folder, &mut buffer, |e| {
                if e.attributes & LINK != 0 || !seen(e.attributes, hidden) {
                    return true;
                }
                let path = join(&folder, &String::from_utf16_lossy(e.name));
                if e.attributes & FOLDER != 0 {
                    below.push(path);
                } else {
                    let below = path[root.len()..].trim_start_matches('\\');
                    found.insert(below.to_lowercase(), (below.to_string(), e.size, e.modified));
                }
                true
            });
            waiting.append(&mut below);
        }
        found
    };
    let (a, b) = (all(one), all(other));
    let mut paths = Vec::new();
    for (key, (name, size, modified)) in &a {
        match b.get(key) {
            None => paths.push(join(one, name)),
            // Two seconds apart is the same time: some disks keep the time no finer than that.
            Some((there, s, m)) if s != size || m.abs_diff(*modified) > 20_000_000 => paths.extend([join(one, name), join(other, there)]),
            _ => {}
        }
    }
    paths.extend(b.iter().filter(|(key, _)| !a.contains_key(*key)).map(|(_, (name, ..))| join(other, name)));
    paths
}

pub fn differences_in_background(window: Win, message: u32, tab: usize, serial: u32, one: String, other: String, hidden: bool, cancel: Cancel) {
    std::thread::spawn(move || {
        let paths = differences(&one, &other, hidden, &cancel);
        if !cancel.load(Ordering::Relaxed) {
            // With no folder given, each result says in full where it is: that tells the two sides apart.
            paths_in_background(window, message, tab, serial, String::new(), paths, hidden);
        }
    });
}

pub fn duplicates_in_background(window: Win, message: u32, tab: usize, serial: u32, root: String, hidden: bool, cancel: Cancel) {
    std::thread::spawn(move || {
        let paths: Vec<String> = duplicates(&root, hidden, &cancel).into_iter().flatten().collect();
        if !cancel.load(Ordering::Relaxed) {
            paths_in_background(window, message, tab, serial, root, paths, hidden);
        }
    });
}

/// The given files and folders as one answer, the way search results look.
pub fn paths_in_background(window: Win, message: u32, tab: usize, serial: u32, root: String, paths: Vec<String>, hidden: bool) {
    std::thread::spawn(move || {
        let _com = Com::start();
        let mut items = Vec::new();
        for path in paths {
            let Some(mut item) = read_item(&path).filter(|i| seen(i.attributes, hidden)) else { continue };
            let above = parent(&path);
            item.place = if root.is_empty() { above.into() } else { above.get(root.len()..).unwrap_or("").trim_start_matches('\\').into() };
            items.push(item);
        }
        window.send(message, 0, Listing { tab, serial, search: true, done: true, items, ..Default::default() });
    });
}

/// One drive with its name and its room. The drive of a computer that is switched off lets this wait for half a minute.
fn drive(root: &str) -> Item {
    unsafe { _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None) } // no "insert a disk" box for an empty card reader
    let mut info = SHFILEINFOW::default();
    let mut item = Item { attributes: FOLDER, ..Default::default() };
    unsafe {
        SHGetFileInfoW(&h(root), Default::default(), Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_DISPLAYNAME);
        _ = GetDiskFreeSpaceExW(&h(root), Some(&mut item.free), Some(&mut item.total), None);
    }
    item.name = text(&info.szDisplayName);
    if item.name.is_empty() {
        item.name = root.into();
    }
    item.place = root.into();
    item
}

pub fn drives_in_background(window: Win, message: u32) {
    static NEWEST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let turn = NEWEST.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        let _com = Com::start();
        let mask = unsafe { GetLogicalDrives() };
        let roots: Vec<String> = (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char)).collect();
        // Drives of other computers are asked beside this, so that one that does not answer holds up nothing.
        let (tell, hear) = std::sync::mpsc::channel();
        let mut waits = 0;
        let mut drives: Vec<Item> = Vec::new();
        for (at, root) in roots.iter().enumerate() {
            if unsafe { GetDriveTypeW(&h(root)) } == 4 {
                let (tell, asked) = (tell.clone(), root.clone());
                std::thread::spawn(move || {
                    let _com = Com::start();
                    _ = tell.send((at, drive(&asked)));
                });
                waits += 1;
                drives.push(Item { attributes: FOLDER, name: root.clone(), place: root.clone(), ..Default::default() });
            } else {
                drives.push(drive(root));
            }
        }
        // Phones and cameras on a cable come after the disks.
        drives.extend(crate::device::plugged().into_iter().map(|e| Item { attributes: FOLDER, name: e.name, place: e.path, ..Default::default() }));
        let mut wait = std::time::Duration::from_millis(1200);
        while waits > 0 {
            match hear.recv_timeout(wait) {
                Ok((at, item)) => {
                    drives[at] = item;
                    waits -= 1;
                }
                Err(_) => {
                    // Asked again meanwhile: that answer is newer.
                    if NEWEST.load(Ordering::Relaxed) != turn {
                        return;
                    }
                    window.send(message, 0, drives.clone());
                    wait = std::time::Duration::from_secs(120);
                }
            }
        }
        if NEWEST.load(Ordering::Relaxed) == turn {
            window.send(message, 0, drives);
        }
    });
}

// ---------------------------------------------------------------- watching

/// Tells the window when something in a folder changes.
#[derive(Default)]
pub struct Watcher {
    thread: Option<std::thread::JoinHandle<()>>,
    stop: Win,
    /// So a USB drive can still be ejected while it is open here.
    pub notify: isize,
}

impl Watcher {
    pub fn start(&mut self, window: Win, message: u32, tab: usize, path: &str) {
        self.stop();
        unsafe {
            if far(path) {
                return self.start_far(window, message, tab, path);
            }
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
            let Ok(folder) = CreateFileW(&long(path), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None) else { return };
            let filter = DEV_BROADCAST_HANDLE { dbch_size: size_of::<DEV_BROADCAST_HANDLE>() as u32, dbch_devicetype: DBT_DEVTYP_HANDLE.0, dbch_handle: folder, ..Default::default() };
            self.notify = RegisterDeviceNotificationW(HANDLE(window.hwnd().0), &filter as *const _ as *const _, DEVICE_NOTIFY_WINDOW_HANDLE).map_or(0, |n| n.0 as isize);
            let Ok(stop) = CreateEventW(None, true, false, None) else {
                _ = CloseHandle(folder);
                return;
            };
            self.stop = Win(stop.0 as isize);
            let (folder, stop) = (folder.0 as isize, stop.0 as isize);
            self.thread = Some(std::thread::spawn(move || watch(Held(HANDLE(folder as *mut _)), HANDLE(stop as *mut _), window, message, tab)));
        }
    }

    /// Opening a folder of another computer can take long, so the thread does that as well, and nobody waits for it.
    fn start_far(&mut self, window: Win, message: u32, tab: usize, path: &str) {
        unsafe {
            let Ok(stop) = CreateEventW(None, true, false, None) else { return };
            let mut theirs = HANDLE::default();
            if DuplicateHandle(GetCurrentProcess(), stop, GetCurrentProcess(), &mut theirs, 0, false, DUPLICATE_SAME_ACCESS).is_err() {
                _ = CloseHandle(stop);
                return;
            }
            self.stop = Win(stop.0 as isize);
            let (path, theirs) = (path.to_string(), theirs.0 as isize);
            std::thread::spawn(move || {
                let stop = Held(HANDLE(theirs as *mut _));
                let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
                let Ok(folder) = CreateFileW(&long(&path), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None) else { return };
                watch(Held(folder), stop.0, window, message, tab);
            });
        }
    }

    pub fn stop(&mut self) {
        unsafe {
            if self.notify != 0 {
                _ = UnregisterDeviceNotification(HDEVNOTIFY(self.notify as *mut _));
                self.notify = 0;
            }
            if self.stop != Win(0) {
                let stop = HANDLE(std::mem::take(&mut self.stop).0 as *mut _);
                _ = SetEvent(stop);
                if let Some(thread) = self.thread.take() {
                    _ = thread.join();
                }
                _ = CloseHandle(stop);
            }
        }
    }
}

/// Runs until the folder is gone or `stop` is set.
fn watch(folder: Held, stop: HANDLE, window: Win, message: u32, tab: usize) {
    unsafe {
        let Ok(event) = CreateEventW(None, true, false, None).map(Held) else { return };
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let mut buffer = [0u32; 1024]; // the details do not matter, only that something changed
        loop {
            let mut wait = OVERLAPPED { hEvent: event.0, ..Default::default() };
            let mut got = 0;
            _ = ResetEvent(event.0);
            if ReadDirectoryChangesW(folder.0, buffer.as_mut_ptr() as *mut _, 4096, false, what, None, Some(&mut wait), None).is_err() {
                break;
            }
            if WaitForMultipleObjects(&[stop, event.0], false, INFINITE) == WAIT_OBJECT_0 {
                _ = CancelIoEx(folder.0, Some(&wait));
                _ = GetOverlappedResult(folder.0, &wait, &mut got, true);
                break;
            }
            let ok = GetOverlappedResult(folder.0, &wait, &mut got, false).is_ok();
            window.tell(message, tab);
            if !ok {
                break; // the folder itself is gone
            }
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop();
    }
}
