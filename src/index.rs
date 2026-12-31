//! The names of everything on this PC's own disks, kept in memory, so that a search answers while someone types.
//!
//! The list is read from the disks once, saved in a file, and kept true by the change notices of Windows. A changed folder
//! is simply read again and compared, which covers every kind of change with one piece of code.
use crate::base::*;
use crate::files::{FOLDER, HIDDEN, LINK, SYSTEM, each_entry};
use memchr::memmem::Finder;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::Duration;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::*;

const NONE: u32 = u32::MAX;
const F_FOLDER: u8 = 1;
/// Belongs to Windows or to programs: found, but after someone's own files.
const F_DEEP: u8 = 2;
const F_GONE: u8 = 4;

#[derive(Default)]
struct Names {
    text: Vec<u8>,
    start: Vec<u32>,
    parent: Vec<u32>,
    flags: Vec<u8>,
    /// Folders by the hash of their path.
    folders: HashMap<u64, u32>,
}

/// Kept was started without a window: reading the drives is in no hurry.
pub static LATER: AtomicBool = AtomicBool::new(false);
static ALL: RwLock<Option<Names>> = RwLock::new(None);
static READY: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicUsize = AtomicUsize::new(0);
static ON: AtomicBool = AtomicBool::new(false);
static CHANGED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ROUND: AtomicU32 = AtomicU32::new(0);
/// The drives that Windows is about to let go, one bit for each letter. Nothing of theirs is read then.
static LEAVING: AtomicU32 = AtomicU32::new(0);
/// The list has all that is on the disks. One that was only loaded can lack what happened while Kept was closed.
static TRUE: AtomicBool = AtomicBool::new(false);

fn letter(path: &str) -> u32 {
    path.bytes().next().filter(|b| b.is_ascii_alphabetic()).map_or(0, |b| 1 << (b.to_ascii_uppercase() - b'A'))
}

fn leaving(path: &str) -> bool {
    LEAVING.load(Ordering::Relaxed) & letter(path) != 0
}

fn hash(path: &str) -> u64 {
    let mut value = 0xcbf29ce484222325u64;
    for b in key(path).bytes() {
        value = (value ^ b as u64).wrapping_mul(0x100000001b3);
    }
    value
}

fn deep(name: &str, attributes: u32, above: u8, top: bool) -> bool {
    if above & F_DEEP != 0 {
        return true;
    }
    if top {
        return ["windows", "program files", "program files (x86)", "programdata", "recovery", "perflogs", "msys64"].contains(&name.to_lowercase().as_str());
    }
    attributes & FOLDER != 0 && (name.eq_ignore_ascii_case("AppData") || name == "node_modules" || (name.starts_with('.') && name.len() > 1) || attributes & (HIDDEN | SYSTEM) == HIDDEN | SYSTEM)
}

/// Not worth a place in the list: what Windows keeps for itself.
fn skipped(attributes: u32, top: bool) -> bool {
    top && attributes & SYSTEM != 0 && attributes & HIDDEN != 0
}

impl Names {
    fn len(&self) -> usize {
        self.start.len()
    }
    fn name(&self, i: usize) -> &str {
        let end = self.start.get(i + 1).map_or(self.text.len(), |&e| e as usize);
        // Only whole names were ever added.
        unsafe { std::str::from_utf8_unchecked(&self.text[self.start[i] as usize..end]) }
    }
    fn add(&mut self, parent: u32, name: &str, flags: u8) -> u32 {
        let id = self.len() as u32;
        self.start.push(self.text.len() as u32);
        self.text.extend_from_slice(name.as_bytes());
        self.parent.push(parent);
        self.flags.push(flags);
        id
    }
    /// None when it or something above it is gone.
    fn path(&self, i: usize) -> Option<String> {
        let mut parts = Vec::new();
        let mut at = i as u32;
        while at != NONE {
            if self.flags[at as usize] & F_GONE != 0 {
                return None;
            }
            parts.push(self.name(at as usize));
            at = self.parent[at as usize];
        }
        let mut out = String::new();
        for p in parts.into_iter().rev() {
            if !out.is_empty() && !out.ends_with('\\') {
                out.push('\\');
            }
            out.push_str(p);
        }
        Some(out)
    }
    /// The entry of a whole drive.
    fn root(&self, drive: &str) -> Option<u32> {
        self.folders.get(&hash(drive)).copied().filter(|&i| self.parent[i as usize] == NONE)
    }
    /// The same list without one drive and all that is on it.
    fn without(&self, root: u32) -> Names {
        let mut out = Names::default();
        let mut now = vec![NONE; self.len()];
        for i in 0..self.len() {
            let above = self.parent[i];
            // What is above always comes first in the list, so it has been decided already.
            if i as u32 != root && (above == NONE || now[above as usize] != NONE) {
                now[i] = out.add(if above == NONE { NONE } else { now[above as usize] }, self.name(i), self.flags[i]);
            }
        }
        out.folders = self.folders.iter().filter_map(|(&k, &v)| Some((k, now[v as usize])).filter(|n| n.1 != NONE)).collect();
        out
    }
    fn below(&self, i: usize, folder: u32) -> bool {
        let mut at = self.parent[i];
        while at != NONE {
            if at == folder {
                return true;
            }
            at = self.parent[at as usize];
        }
        false
    }
}

// ---------------------------------------------------------------- finding

struct Word<'a> {
    text: &'a str,
    wild: bool,
    find: Finder<'a>,
}

/// Lower is better.
fn score(name: &str, words: &[Word], flags: u8) -> u32 {
    let mut total = 0;
    for w in words {
        if w.wild {
            total += 30;
            continue;
        }
        let at = w.find.find(name.as_bytes()).unwrap_or(0);
        total += if name.len() == w.text.len() || (at == 0 && stem(name).len() == w.text.len()) {
            0
        } else if at == 0 {
            10
        } else if !name.as_bytes()[at - 1].is_ascii_alphanumeric() && name.as_bytes()[at - 1] < 128 {
            20
        } else {
            40
        };
    }
    total * 4 + (name.len() as u32).min(120) / 2 + if flags & F_DEEP != 0 { 2000 } else { 0 } + if flags & F_FOLDER != 0 { 0 } else { 2 }
}

/// How many equally good names are put in order before the answer is cut to its length.
const POOL: usize = 20000;

/// The best fits, best first. `under` empty: everywhere. The words are folded already, see `base::words`.
pub fn find(words: &[String], under: &str, most: usize) -> Vec<String> {
    let guard = ALL.read().unwrap();
    let Some(all) = guard.as_ref() else { return Vec::new() };
    if words.is_empty() || !ON.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let folder = if under.is_empty() {
        NONE
    } else {
        match all.folders.get(&hash(under)) {
            Some(&f) => f,
            None => return Vec::new(),
        }
    };
    // More are kept than asked for. Hundreds of numbered files fit equally well, and which of them are the first is not known
    // before they stand in the order of their names. The pool never depends on `most`, so that a short answer is always the
    // beginning of the long one.
    let pool = most.max(POOL);
    let threads = if all.len() < 20000 { 1 } else { cores() };
    let part = all.len() / threads + 1;
    let mut found: Vec<(u32, u32)> = std::thread::scope(|s| {
        let work: Vec<_> = (0..threads)
            .map(|t| {
                s.spawn(move || {
                    let words: Vec<Word> = words.iter().map(|w| Word { text: w, wild: w.contains(['*', '?']), find: Finder::new(w.as_str()) }).collect();
                    let mut best = BinaryHeap::with_capacity(1000);
                    let mut folded = String::with_capacity(300);
                    for i in t * part..((t + 1) * part).min(all.len()) {
                        if all.flags[i] & F_GONE != 0 || all.parent[i] == NONE {
                            continue;
                        }
                        fold_into(all.name(i), &mut folded);
                        if !words.iter().all(|w| if w.wild { wild(folded.as_bytes(), w.text.as_bytes()) } else { w.find.find(folded.as_bytes()).is_some() }) {
                            continue;
                        }
                        let rank = score(&folded, &words, all.flags[i]);
                        if best.len() >= pool && best.peek().is_some_and(|&(worst, _)| worst <= rank) {
                            continue;
                        }
                        if folder != NONE && !all.below(i, folder) {
                            continue;
                        }
                        best.push((rank, i as u32));
                        if best.len() > pool {
                            best.pop();
                        }
                    }
                    best.into_vec()
                })
            })
            .collect();
        work.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    found.sort_unstable();
    found.truncate(pool);
    // Everything that fits as well as the last one asked for takes part in the order, what fits worse does not.
    if let Some(&(last, _)) = most.checked_sub(1).and_then(|i| found.get(i)) {
        found.truncate(found.partition_point(|f| f.0 <= last));
    }
    // Those that fit equally well stand as in a folder: 1, 2, 10.
    let names: Vec<&str> = found.iter().map(|f| all.name(f.1 as usize)).collect();
    let order = crate::files::in_order(&names, |i| found[i].0);
    order.into_iter().map(|i| found[i]).filter_map(|(_, i)| all.path(i as usize)).take(most).collect()
}

/// How many names there are, and whether every disk has been read.
pub fn state() -> (usize, bool) {
    (COUNT.load(Ordering::Relaxed), READY.load(Ordering::Relaxed))
}

// ---------------------------------------------------------------- reading the disks

struct Queue {
    own: VecDeque<(String, u32, u8)>,
    deep: VecDeque<(String, u32, u8)>,
    busy: usize,
}

/// Reads everything below these folders. With `live` the list can be searched while it grows.
fn read_all(names: &RwLock<Option<Names>>, first: Vec<(String, u32, u8)>, gentle: bool, live: bool, round: u32) {
    let queue = Mutex::new(Queue { own: first.into(), deep: VecDeque::new(), busy: 0 });
    let more = Condvar::new();
    std::thread::scope(|s| {
        // Most of the time is spent waiting for the disk, so there are more of these than the processor has cores.
        for _ in 0..if gentle { 2 } else { 16 } {
            s.spawn(|| {
                unsafe { _ = SetThreadPriority(GetCurrentThread(), if gentle { THREAD_MODE_BACKGROUND_BEGIN } else { THREAD_PRIORITY_BELOW_NORMAL }) }
                let mut buffer = Vec::new();
                loop {
                    let next = {
                        let mut q = queue.lock().unwrap();
                        loop {
                            if ROUND.load(Ordering::Relaxed) != round {
                                more.notify_all();
                                return;
                            }
                            // Someone's own folders first, so they can be found soonest.
                            if let Some(n) = q.own.pop_front().or_else(|| q.deep.pop_front()) {
                                q.busy += 1;
                                break n;
                            }
                            if q.busy == 0 {
                                more.notify_all();
                                return;
                            }
                            q = more.wait(q).unwrap();
                        }
                    };
                    let (path, id, above) = next;
                    let top = path.len() <= 3;
                    let mut here: Vec<(String, u8, bool)> = Vec::new();
                    _ = !leaving(&path) && 0 == each_entry(&path, &mut buffer, |e| {
                        let name = String::from_utf16_lossy(e.name);
                        if !skipped(e.attributes, top) {
                            let folder = e.attributes & FOLDER != 0;
                            let flags = if folder { F_FOLDER } else { 0 } | if deep(&name, e.attributes, above, top) { F_DEEP } else { 0 };
                            here.push((name, flags, folder && e.attributes & LINK == 0));
                        }
                        true
                    });
                    let mut below = Vec::new();
                    if !here.is_empty() {
                        let mut guard = names.write().unwrap();
                        let Some(all) = guard.as_mut() else { return };
                        for (name, flags, enter) in here {
                            let child = all.add(id, &name, flags);
                            if enter {
                                let whole = join(&path, &name);
                                all.folders.insert(hash(&whole), child);
                                below.push((whole, child, flags));
                            }
                        }
                        if live {
                            COUNT.store(all.len(), Ordering::Relaxed);
                        }
                    }
                    let mut q = queue.lock().unwrap();
                    for b in below {
                        if b.2 & F_DEEP != 0 { q.deep.push_back(b) } else { q.own.push_back(b) }
                    }
                    q.busy -= 1;
                    drop(q);
                    more.notify_all();
                }
            });
        }
    });
}

fn own_drives() -> Vec<String> {
    if let Ok(only) = std::env::var("KEPT_DISKS") {
        return vec![only]; // the tests list one folder, not everything
    }
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char)).filter(|d| unsafe { GetDriveTypeW(&h(d)) } == 3 /* DRIVE_FIXED */).collect()
}

/// Reads again the folders in which something changed.
fn catch_up(changed: &HashSet<String>, round: u32) {
    let mut fresh = Vec::new();
    {
        let guard = ALL.read().unwrap();
        let Some(all) = guard.as_ref() else { return };
        let mut wanted: HashMap<u32, (String, HashMap<String, u32>)> = HashMap::new();
        for path in changed {
            if let Some(&id) = all.folders.get(&hash(path)) {
                wanted.insert(id, (path.clone(), HashMap::new()));
            }
        }
        if wanted.is_empty() {
            return;
        }
        for i in 0..all.len() {
            if all.flags[i] & F_GONE == 0
                && let Some((_, children)) = wanted.get_mut(&all.parent[i])
            {
                children.insert(all.name(i).to_string(), i as u32);
            }
        }
        fresh.extend(wanted);
    }
    let mut buffer = Vec::new();
    let mut enter = Vec::new();
    for (id, (path, mut known)) in fresh {
        let mut new = Vec::new();
        let top = path.len() <= 3;
        let above = ALL.read().unwrap().as_ref().map_or(0, |a| a.flags[id as usize]);
        let error = each_entry(&path, &mut buffer, |e| {
            let name = String::from_utf16_lossy(e.name);
            if known.remove(&name).is_none() && !skipped(e.attributes, top) {
                let folder = e.attributes & FOLDER != 0;
                let flags = if folder { F_FOLDER } else { 0 } | if deep(&name, e.attributes, above, top) { F_DEEP } else { 0 };
                new.push((name, flags, folder && e.attributes & LINK == 0));
            }
            true
        });
        if error != 0 && exists(&path) {
            continue; // busy or locked: what is known stays
        }
        let mut guard = ALL.write().unwrap();
        let Some(all) = guard.as_mut() else { return };
        for gone in known.values() {
            all.flags[*gone as usize] |= F_GONE;
        }
        for (name, flags, go) in new {
            let child = all.add(id, &name, flags);
            if go {
                let whole = join(&path, &name);
                all.folders.insert(hash(&whole), child);
                enter.push((whole, child, flags));
            }
        }
        COUNT.store(all.len(), Ordering::Relaxed);
    }
    if !enter.is_empty() {
        read_all(&ALL, enter, false, true, round);
    }
}

/// When Windows last had more to tell than it could. 0: nothing was missed.
static MISSED: AtomicU64 = AtomicU64::new(0);

/// Someone who tells what changes on one drive.
struct Eye {
    drive: String,
    alive: Arc<AtomicBool>,
    since: u64,
}

/// The drive's folder is held open by its eye. When Windows wants to let the drive go, the eye has to close first, or the
/// drive could never be ejected while Kept runs.
struct Held {
    folder: Mutex<Option<isize>>,
    drive: u32,
}

unsafe extern "system" fn asked(_: HCMNOTIFICATION, held: *const core::ffi::c_void, action: CM_NOTIFY_ACTION, _: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
    if action == CM_NOTIFY_ACTION_DEVICEQUERYREMOVE {
        let held = unsafe { &*(held as *const Held) };
        LEAVING.fetch_or(held.drive, Ordering::Relaxed);
        for _ in 0..200 {
            match *held.folder.lock().unwrap() {
                Some(folder) => _ = unsafe { CancelIoEx(HANDLE(folder as *mut _), None) },
                None => break,
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    0
}

fn watch(drive: String, round: u32) -> Option<Eye> {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let folder = unsafe { CreateFileW(&h(&drive), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None) }.ok()?.0 as isize;
    let alive = Arc::new(AtomicBool::new(true));
    let eye = Eye { drive: drive.clone(), alive: alive.clone(), since: ticks() };
    std::thread::spawn(move || unsafe {
        let held = Held { folder: Mutex::new(Some(folder)), drive: letter(&drive) };
        let folder = HANDLE(folder as *mut _);
        let filter = CM_NOTIFY_FILTER { cbSize: size_of::<CM_NOTIFY_FILTER>() as u32, FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE, u: CM_NOTIFY_FILTER_0 { DeviceHandle: CM_NOTIFY_FILTER_0_1 { hTarget: folder } }, ..Default::default() };
        let mut told = HCMNOTIFICATION::default();
        let registered = CM_Register_Notification(&filter, Some(&held as *const Held as *const _), Some(asked), &mut told) == CR_SUCCESS;
        let mut buffer = vec![0u32; 64 * 1024];
        let event = CreateEventW(None, true, false, None).unwrap_or_default();
        while ROUND.load(Ordering::Relaxed) == round && !leaving(&drive) {
            let mut got = 0;
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
            let mut wait = OVERLAPPED { hEvent: event, ..Default::default() };
            if ReadDirectoryChangesW(folder, buffer.as_mut_ptr() as *mut _, (buffer.len() * 4) as u32, true, what, None, Some(&mut wait), None).is_err()
                || GetOverlappedResult(folder, &wait, &mut got, true).is_err()
            {
                break;
            }
            if got == 0 {
                // So much at once that Windows could not say what: the drives are read anew once it is quiet.
                MISSED.store(ticks().max(1), Ordering::Relaxed);
            }
            let mut folders = Vec::new();
            let mut at = buffer.as_ptr() as *const u8;
            while got != 0 {
                let info = &*(at as *const FILE_NOTIFY_INFORMATION);
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(info.FileName.as_ptr(), info.FileNameLength as usize / 2));
                let above = parent(&join(&drive, &name)).to_string();
                if folders.last() != Some(&above) {
                    folders.push(above);
                }
                if info.NextEntryOffset == 0 {
                    break;
                }
                at = at.add(info.NextEntryOffset as usize);
            }
            CHANGED.lock().unwrap().append(&mut folders);
        }
        if held.folder.lock().unwrap().take().is_some() {
            _ = CloseHandle(folder);
        }
        _ = CloseHandle(event);
        if registered {
            CM_Unregister_Notification(told); // waits until nobody is in `asked` any more
        }
        alive.store(false, Ordering::Relaxed);
    });
    Some(eye)
}

/// What is known about the drives that come and go while Kept runs.
#[derive(Default)]
struct Drives {
    eyes: Vec<Eye>,
    /// Not tried again before this time.
    later: HashMap<String, u64>,
}

impl Drives {
    /// Takes in a drive that was plugged in, and forgets one that is gone. Answers whether the list is another one now.
    fn look(&mut self, round: u32) -> bool {
        let drives = own_drives();
        let now = ticks();
        let mut other = false;
        let (alive, ended): (Vec<Eye>, Vec<Eye>) = std::mem::take(&mut self.eyes).into_iter().partition(|e| e.alive.load(Ordering::Relaxed));
        self.eyes = alive;
        for e in ended {
            // About to be ejected: it is left alone for a while. A drive that can't tell its changes is not asked again.
            let rest = if leaving(&e.drive) { 30_000 } else if now - e.since < 10_000 { u64::MAX / 2 } else { 0 };
            self.later.insert(e.drive, now + rest);
        }
        let known: Vec<(u32, String)> = ALL.read().unwrap().as_ref().map_or(Vec::new(), |a| (0..a.len()).filter(|&i| a.parent[i] == NONE).map(|i| (i as u32, a.name(i).to_string())).collect());
        for (_, gone) in known.iter().filter(|k| !drives.contains(&k.1)) {
            forget(gone);
            other = true;
        }
        self.later.retain(|d, _| drives.contains(d));
        for drive in drives {
            let watched = self.eyes.iter().any(|e| e.drive == drive);
            if watched && known.iter().any(|k| k.1 == drive) || !watched && self.later.get(&drive).is_some_and(|&t| t > now) {
                continue;
            }
            LEAVING.fetch_and(!letter(&drive), Ordering::Relaxed);
            if !watched {
                let Some(eye) = watch(drive.clone(), round) else {
                    self.later.insert(drive, now + 60_000); // locked, or empty
                    continue;
                };
                self.eyes.push(eye);
            }
            forget(&drive);
            let id = {
                let mut guard = ALL.write().unwrap();
                let Some(all) = guard.as_mut() else { return other };
                let id = all.add(NONE, &drive, F_FOLDER);
                all.folders.insert(hash(&drive), id);
                id
            };
            read_all(&ALL, vec![(drive, id, 0)], true, true, round);
            other = true;
        }
        other
    }
}

fn forget(drive: &str) {
    let mut guard = ALL.write().unwrap();
    if let Some(all) = guard.as_mut()
        && let Some(root) = all.root(drive)
    {
        *all = all.without(root);
        COUNT.store(all.len(), Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------- the file

const MARK: &[u8; 8] = b"KEPT0001";

fn saved() -> String {
    join(&crate::settings::folder(), "names.bin")
}

fn save() {
    let guard = ALL.read().unwrap();
    let Some(all) = guard.as_ref() else { return };
    let mut out = Vec::with_capacity(all.text.len() + all.len() * 9 + all.folders.len() * 12 + 64);
    out.extend_from_slice(MARK);
    for n in [all.text.len(), all.len(), all.folders.len()] {
        out.extend_from_slice(&(n as u64).to_le_bytes());
    }
    out.extend_from_slice(&all.text);
    all.start.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
    all.parent.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
    out.extend_from_slice(&all.flags);
    for (k, v) in &all.folders {
        out.extend_from_slice(&k.to_le_bytes());
        out.extend_from_slice(&v.to_le_bytes());
    }
    drop(guard);
    let fresh = saved() + ".new";
    if std::fs::write(&fresh, out).is_ok() {
        _ = std::fs::rename(&fresh, saved());
    }
}

fn load() -> Option<Names> {
    let bytes = std::fs::read(saved()).ok()?;
    let number = |at: usize| bytes.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()) as usize);
    if bytes.get(..8)? != MARK {
        return None;
    }
    let (text, count, folders) = (number(8)?, number(16)?, number(24)?);
    if text > bytes.len() || count > bytes.len() || folders > bytes.len() || bytes.len() != 32 + text + count * 9 + folders * 12 {
        return None;
    }
    let mut at = 32;
    let mut part = |n: usize| {
        at += n;
        &bytes[at - n..at]
    };
    let four = |b: &[u8]| -> Vec<u32> { b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect() };
    let names = Names {
        text: part(text).to_vec(),
        start: four(part(count * 4)),
        parent: four(part(count * 4)),
        flags: part(count).to_vec(),
        folders: part(folders * 12).as_chunks::<12>().0.iter().map(|c| (u64::from_le_bytes(c[..8].try_into().unwrap()), u32::from_le_bytes(c[8..].try_into().unwrap()))).collect(),
    };
    // A damaged file must never lead outside the lists or round in circles.
    let right = std::str::from_utf8(&names.text).is_ok_and(|t| names.start.iter().all(|&s| t.is_char_boundary(s as usize)))
        && names.start.is_sorted()
        && names.parent.iter().enumerate().all(|(i, &p)| p == NONE || (p as usize) < i)
        && names.folders.values().all(|&v| (v as usize) < count);
    right.then_some(names)
}

fn age() -> Duration {
    std::fs::metadata(saved()).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).unwrap_or(Duration::MAX)
}

// ---------------------------------------------------------------- starting and stopping

fn read_drives(gentle: bool, live: bool, round: u32) {
    let mut names = Names::default();
    let mut first = Vec::new();
    for drive in own_drives() {
        let id = names.add(NONE, &drive, F_FOLDER);
        names.folders.insert(hash(&drive), id);
        first.push((drive, id, 0));
    }
    if live {
        *ALL.write().unwrap() = Some(names);
        read_all(&ALL, first, gentle, true, round);
    } else {
        let own = RwLock::new(Some(names));
        read_all(&own, first, gentle, false, round);
        if ROUND.load(Ordering::Relaxed) == round {
            *ALL.write().unwrap() = own.into_inner().unwrap();
        }
    }
}

/// Switches the list on or off. Off also forgets it.
pub fn switch(on: bool) {
    if ON.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let round = ROUND.fetch_add(1, Ordering::Relaxed) + 1;
    READY.store(false, Ordering::Relaxed);
    TRUE.store(false, Ordering::Relaxed);
    if !on {
        std::thread::spawn(|| {
            *ALL.write().unwrap() = None;
            COUNT.store(0, Ordering::Relaxed);
            _ = std::fs::remove_file(saved());
        });
        return;
    }
    std::thread::spawn(move || {
        let mut drives = Drives { eyes: own_drives().into_iter().filter_map(|d| watch(d, round)).collect(), ..Default::default() };
        let mut old = false;
        if let Some(names) = load() {
            COUNT.store(names.len(), Ordering::Relaxed);
            *ALL.write().unwrap() = Some(names);
            READY.store(true, Ordering::Relaxed);
            old = true;
            // The window comes first; and when Kept only gets ready, all that starts with Windows does.
            std::thread::sleep(Duration::from_secs(if LATER.load(Ordering::Relaxed) { 45 } else { 4 }));
        }
        let still = || ROUND.load(Ordering::Relaxed) == round;
        // What happened while Kept was closed is not in the list. Only right after a restart there is nothing to look for.
        if !old || age() > Duration::from_secs(120) {
            read_drives(old, !old, round);
        }
        if !still() {
            return;
        }
        COUNT.store(ALL.read().unwrap().as_ref().map_or(0, |a| a.len()), Ordering::Relaxed);
        READY.store(true, Ordering::Relaxed);
        TRUE.store(true, Ordering::Relaxed);
        save();
        let (mut unsaved, mut last, mut looked, mut read) = (0, ticks(), 0, 0);
        while still() {
            std::thread::sleep(Duration::from_millis(700));
            let changed: HashSet<String> = std::mem::take(&mut *CHANGED.lock().unwrap()).into_iter().collect();
            if !changed.is_empty() {
                unsaved += changed.len();
                catch_up(&changed, round);
            }
            let missed = MISSED.load(Ordering::Relaxed);
            if missed != 0 && ticks() - missed > 20_000 && (read == 0 || ticks() - read > 10 * 60 * 1000) {
                MISSED.store(0, Ordering::Relaxed);
                read_drives(true, false, round);
                COUNT.store(ALL.read().unwrap().as_ref().map_or(0, |a| a.len()), Ordering::Relaxed);
                read = ticks();
                unsaved += 1;
            }
            if ticks() - looked > 5000 {
                unsaved += usize::from(drives.look(round));
                looked = ticks();
            }
            if unsaved > 0 && ticks() - last > 10 * 60 * 1000 {
                save();
                (unsaved, last) = (0, ticks());
            }
        }
    });
}

/// Before the program ends, so that the next start knows the last changes.
pub fn finish() {
    if ON.load(Ordering::Relaxed) && TRUE.load(Ordering::Relaxed) {
        save();
    }
}
