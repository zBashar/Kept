//! Copying many files faster than Windows does. Windows copies one small file after the other. Here several go at once, which is
//! what makes the difference with thousands of them. It only does the plain case: nothing with the same name is there, and
//! there are no links or files in the cloud. Everything else, and every file that could not be copied, goes to Windows.
use crate::base::*;
use crate::words::tr;
use crate::files::{FOLDER, LINK, each_entry};
use crate::panel::Ticket;
use crate::jobs::{Done, Job, Kind, Step};
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};
use windows::core::{BOOL, Result};
use windows::Win32::Storage::FileSystem::*;

/// Fewer than this and Windows is just as good.
const LEAST: usize = 20;

/// From this size on a file goes past Windows' memory, straight to the drive. With the usual way Windows says it is done
/// while gigabytes still wait in memory: then the last percent takes as long as the drive needs for all of them, and so
/// does stopping. The file arrives as "name.part" and gets its name once it is complete, so a drive that is pulled out
/// never holds a broken film that looks whole.
const LARGE: u64 = 256 << 20;
const PART: &str = ".part";

static COPIED: AtomicUsize = AtomicUsize::new(0);
static ALL: AtomicUsize = AtomicUsize::new(0);
/// Windows looks at it too, in the middle of a large file.
static STOP: AtomicI32 = AtomicI32::new(0);
/// One at a time, so that two large copies do not fight over the disk.
static ONE: Mutex<()> = Mutex::new(());

/// How many files are done, and how many there are. None while nothing is copied here.
pub fn progress() -> Option<(usize, usize)> {
    let all = ALL.load(Ordering::Relaxed);
    (all > 0).then(|| (COPIED.load(Ordering::Relaxed), all))
}

static WORD: Mutex<&'static str> = Mutex::new("Copying");

/// What the bar calls the work.
pub fn word() -> &'static str {
    *WORD.lock().unwrap()
}

pub fn stop() {
    STOP.store(1, Ordering::Relaxed);
}

#[derive(Default)]
struct Plan {
    /// From and to, the outer ones first.
    folders: Vec<(String, String)>,
    files: Vec<(String, String, u64)>,
    bytes: u64,
}

const CLOUD: u32 = FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;

/// None: something in it is better left to Windows.
fn plan(job: &Job) -> Option<Plan> {
    let mut p = Plan::default();
    let mut names = HashSet::new();
    for path in &job.paths {
        let to = join(&job.folder, leaf(path));
        let a = attributes(path)?;
        if path.len() <= 3 || a & LINK != 0 || exists(&to) || inside(&job.folder, path) || !names.insert(key(&to)) {
            return None;
        }
        if a & FOLDER == 0 {
            if a & CLOUD != 0 {
                return None;
            }
            let size = std::fs::metadata(path).ok()?.len();
            p.bytes += size;
            p.files.push((path.clone(), to, size));
        } else {
            p.folders.push((path.clone(), to));
        }
    }
    let (mut at, mut buffer, mut plain) = (0, Vec::new(), true);
    while at < p.folders.len() && plain {
        let (from, to) = p.folders[at].clone();
        let error = each_entry(&from, &mut buffer, |e| {
            let name = String::from_utf16_lossy(e.name);
            plain &= e.attributes & (LINK | CLOUD) == 0;
            let pair = (join(&from, &name), join(&to, &name));
            if e.attributes & FOLDER != 0 {
                p.folders.push(pair);
            } else {
                p.bytes += e.size;
                p.files.push((pair.0, pair.1, e.size));
            }
            plain
        });
        plain &= error == 0;
        at += 1;
    }
    let large = p.files.iter().any(|f| f.2 >= LARGE);
    let some = if job.kind == Kind::Move { large && p.folders.is_empty() } else { large || p.files.len() >= LEAST };
    (plain && some).then_some(p)
}

/// Bytes written so far, and whether everybody waits. Only one copy runs at a time.
static BYTES: AtomicU64 = AtomicU64::new(0);
static WAIT: AtomicBool = AtomicBool::new(false);

fn rest() {
    while WAIT.load(Ordering::Relaxed) && STOP.load(Ordering::Relaxed) == 0 {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// Windows calls this after every piece of a file.
unsafe extern "system" fn piece(message: *const COPYFILE2_MESSAGE, _: *const std::ffi::c_void) -> COPYFILE2_MESSAGE_ACTION {
    unsafe {
        if (*message).Type == COPYFILE2_CALLBACK_CHUNK_FINISHED {
            BYTES.fetch_add((*message).Info.ChunkFinished.uliChunkSize, Ordering::Relaxed);
        }
    }
    rest();
    if STOP.load(Ordering::Relaxed) != 0 { COPYFILE2_PROGRESS_CANCEL } else { COPYFILE2_PROGRESS_CONTINUE }
}

fn copy_as(from: &str, to: &str, how: COPYFILE_FLAGS) -> Result<()> {
    let how = COPYFILE2_EXTENDED_PARAMETERS { pProgressRoutine: Some(piece), dwSize: size_of::<COPYFILE2_EXTENDED_PARAMETERS>() as u32, dwCopyFlags: COPY_FILE_FAIL_IF_EXISTS | how, pfCancel: STOP.as_ptr() as *mut BOOL, ..Default::default() };
    unsafe { CopyFile2(&long(from), &long(to), Some(&how)) }
}

fn copy_one(from: &str, to: &str, size: u64) -> Result<()> {
    if size < LARGE {
        return copy_as(from, to, Default::default());
    }
    let part = free_name(parent(to), leaf(to), PART);
    let before = BYTES.load(Ordering::Relaxed);
    let mut done = copy_as(from, &part, COPY_FILE_NO_BUFFERING);
    if done.is_err() && STOP.load(Ordering::Relaxed) == 0 && BYTES.load(Ordering::Relaxed) == before {
        done = copy_as(from, &part, Default::default()); // some drives and networks know only the usual way
    }
    unsafe {
        // Nothing with that name is written over, should it have come up meanwhile.
        done = done.and_then(|_| MoveFileExW(&long(&part), &long(to), MOVEFILE_WRITE_THROUGH));
        if done.is_err() && exists(&part) {
            _ = DeleteFileW(&long(&part));
        }
    }
    done
}

fn volume(path: &str) -> String {
    let mut out = [0u16; 300];
    unsafe { _ = GetVolumePathNameW(&windows::core::HSTRING::from(path), &mut out) }
    key(&text(&out))
}

/// The copy is whole: now the place it came from is cleared. Else both would stay, so the copy goes again.
fn clear(from: &str, to: &str, size: u64) -> bool {
    let whole = std::fs::metadata(long(to).to_string_lossy()).is_ok_and(|m| m.len() == size);
    let gone = whole && erase(from).is_ok();
    if !gone && exists(from) {
        _ = erase(to);
    }
    gone
}

/// None: not a job for this, nothing was done. Else what was done, and the files that Windows should try, with their folders.
/// With a ticket the progress shows in Kept's small window, else in the bar at the foot.
pub fn fast(job: &Job, ticket: Option<&Ticket>) -> Option<(Done, Vec<(String, String)>)> {
    let moves = job.kind == Kind::Move && ticket.is_some() && job.paths.iter().all(|p| volume(p) != volume(&job.folder));
    if job.kind != Kind::Copy && !moves || job.paths.first().is_none_or(|p| same_path(parent(p), &job.folder)) {
        return None;
    }
    let plan = plan(job)?;
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&long(&job.folder), Some(&mut free), None, None).ok()? }
    if free < plan.bytes + (64 << 20) {
        return None; // Windows says best that there is no room
    }
    let mut done = Done { job: job.clone(), ..Default::default() };
    // While other long work is going, small files go with Windows beside it. Only large ones wait, and can be stopped meanwhile.
    let _one = loop {
        if let Ok(one) = ONE.try_lock() {
            break one;
        }
        let Some(t) = ticket else { break ONE.lock().unwrap() };
        if plan.files.iter().all(|f| f.2 < LARGE) {
            return None;
        }
        if t.stopped() {
            done.stopped = true;
            return Some((done, Vec::new()));
        }
        t.now(tr("Waiting for the work before it"));
        t.pump();
        std::thread::sleep(std::time::Duration::from_millis(30));
    };
    STOP.store(0, Ordering::Relaxed);
    for (i, (from, to)) in plan.folders.iter().enumerate() {
        let made = unsafe { CreateDirectoryExW(&long(from), &long(to), None) };
        if let Err(e) = made {
            if i == 0 {
                return None; // not allowed here: Windows can ask for an administrator
            }
            (done.stopped, done.result) = (true, e.code());
            break;
        }
    }
    COPIED.store(0, Ordering::Relaxed);
    BYTES.store(0, Ordering::Relaxed);
    WAIT.store(false, Ordering::Relaxed);
    if ticket.is_none() {
        ALL.store(plan.files.len(), Ordering::Relaxed);
    }
    // Large files fill the disk's time by themselves.
    let each = plan.bytes / plan.files.len() as u64;
    let threads = if each >= LARGE { 1 } else if each > 4 << 20 { 2 } else { 8 };
    let (next, failed, busy) = (AtomicUsize::new(0), Mutex::new(Vec::new()), AtomicUsize::new(threads));
    if !done.stopped {
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    while STOP.load(Ordering::Relaxed) == 0 {
                        let Some((from, to, size)) = plan.files.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                        if copy_one(from, to, *size).is_err() || moves && !clear(from, to, *size) {
                            failed.lock().unwrap().push((from.clone(), parent(to).to_string()));
                        }
                        COPIED.fetch_add(1, Ordering::Relaxed);
                        rest();
                    }
                    busy.fetch_sub(1, Ordering::Relaxed);
                });
            }
            while let Some(t) = ticket.filter(|_| busy.load(Ordering::Relaxed) > 0) {
                if t.stopped() {
                    stop();
                }
                WAIT.store(t.paused(), Ordering::Relaxed);
                if let Some((from, ..)) = plan.files.get(next.load(Ordering::Relaxed).saturating_sub(1)) {
                    t.now(leaf(from));
                }
                t.at((0, 0), (BYTES.load(Ordering::Relaxed).min(plan.bytes), plan.bytes), (COPIED.load(Ordering::Relaxed) as u64, plan.files.len() as u64));
                t.pump();
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        });
    }
    ALL.store(0, Ordering::Relaxed);
    let mut failed = failed.into_inner().unwrap();
    if STOP.load(Ordering::Relaxed) != 0 {
        done.stopped = true;
        failed.clear();
    }
    for path in &job.paths {
        let to = join(&job.folder, leaf(path));
        if exists(&to) && !failed.iter().any(|(f, _)| f == path) {
            done.undo.push(if moves { Step::MoveBack { path: to.clone(), folder: parent(path).into(), name: leaf(path).into() } } else { Step::Remove { path: to.clone() } });
            done.made.push(to);
        }
    }
    Some((done, failed))
}

/// Other long jobs show in the same bar and stop with the same button. One at a time.
pub struct Work(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

thread_local! {
    /// This thread is the one that does the work the bar shows, so Stop is meant for it.
    static MINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Stop was pressed for what this thread does. Asked in the middle of a large file too.
pub fn halted() -> bool {
    MINE.get() && STOP.load(Ordering::Relaxed) != 0
}

/// The same error, or "stopped" where the person stopped it.
pub fn halt(e: std::io::Error) -> std::io::Error {
    if halted() { std::io::Error::new(std::io::ErrorKind::Interrupted, "stopped") } else { e }
}

/// Reads, and breaks off when Stop is pressed. Not as "interrupted": that would only be tried again by whoever reads.
pub struct Heed<R>(pub R);
impl<R: std::io::Read> std::io::Read for Heed<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if halted() { Err(std::io::Error::other("stopped")) } else { self.0.read(into) }
    }
}

pub fn begin(all: usize, word: &'static str) -> Work {
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    MINE.set(true);
    *WORD.lock().unwrap() = word;
    STOP.store(0, Ordering::Relaxed);
    COPIED.store(0, Ordering::Relaxed);
    ALL.store(all.max(1), Ordering::Relaxed);
    Work(one)
}

impl Work {
    /// One more is done. Answers whether to go on.
    pub fn step(&self) -> bool {
        COPIED.fetch_add(1, Ordering::Relaxed);
        self.going()
    }
    /// For work that is not counted in files: how far it is, out of what `begin` was told.
    pub fn at(&self, done: usize) -> bool {
        COPIED.store(done, Ordering::Relaxed);
        self.going()
    }
    pub fn going(&self) -> bool {
        STOP.load(Ordering::Relaxed) == 0
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        MINE.set(false);
        *WORD.lock().unwrap() = tr("Copying");
        ALL.store(0, Ordering::Relaxed);
    }
}
