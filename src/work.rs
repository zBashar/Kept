//! Changing files with Kept's own window. Windows' engine (IFileOperation) still does every copy, move and delete; it
//! only no longer talks to the person itself. What it would ask is asked before (same names, no room, no Recycle Bin)
//! or after (what did not work, and why), in Kept's window (`panel.rs`).
//! A file is replaced only once the new one is complete: it arrives under a name of its own and then takes the place.
use crate::base::*;
use crate::files::{FOLDER, LINK, each_entry};
use crate::jobs::{Bin, Done, Job, Kind, Step, item_at, path_of};
use crate::panel::{Question, Ticket};
use crate::words::{tr, trf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Copy,
    Move,
    Delete,
    Rename,
    /// A folder, or an empty file.
    New(bool),
}

/// One thing to do with one file or folder.
#[derive(Clone, Debug)]
struct Op {
    what: What,
    from: String,
    /// It lies in the Recycle Bin, here.
    bin: Option<Arc<Bin>>,
    folder: String,
    /// "": it keeps its name.
    name: String,
    /// One of those that were asked for, not something inside of one.
    top: bool,
    /// Nothing of that name was there.
    new: bool,
    /// The person wants it in the place of the one that is there.
    over: bool,
    /// For good, not into the Recycle Bin.
    hard: bool,
    admin: bool,
    /// The name under which it arrives before it takes the place of the older one.
    alias: String,
}

impl Op {
    fn new(what: What, from: &str, folder: &str, name: &str) -> Op {
        Op { what, from: from.into(), bin: None, folder: folder.into(), name: name.into(), top: true, new: false, over: false, hard: false, admin: false, alias: String::new() }
    }
    fn target(&self) -> String {
        join(&self.folder, if self.name.is_empty() { leaf(&self.from) } else { &self.name })
    }
    /// Those that can go to Windows together.
    fn mode(&self) -> (bool, bool, bool, bool) {
        (self.what == What::Delete, self.hard, self.admin, self.over && self.alias.is_empty())
    }
}

#[derive(Default)]
struct Notes {
    batch: Vec<Op>,
    made: Vec<String>,
    undo: Vec<Step>,
    failed: Vec<(Op, HRESULT)>,
    /// No Recycle Bin takes these.
    binless: Vec<String>,
}

/// What was to be moved lies at its new place and no longer at the old one: it is done, whatever Windows said about it.
/// Happens when another program reads the file in the very moment it arrives, or moves the same files too.
fn arrived(op: &Op, before: &std::collections::HashMap<String, (u64, u64)>) -> bool {
    if op.what != What::Move || op.bin.is_some() || op.over || op.from.is_empty() || exists(&op.from) {
        return false;
    }
    let target = op.target();
    exists(&target) && (is_folder(&target) || before.get(&key(&op.from)).is_some_and(|b| *b == about(&target)))
}

fn free<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn given_up(hr: HRESULT) -> bool {
    hr == COPYENGINE_E_USER_CANCELLED || hr == COPYENGINE_E_CANCELLED || hr == E_ABORT || hr == ERROR_CANCELLED.to_hresult() || hr == ERROR_REQUEST_ABORTED.to_hresult()
}

/// Windows tells this about every file, also those inside the folders.
#[implement(IFileOperationProgressSink)]
struct Sink {
    ticket: Arc<Ticket>,
    notes: Arc<Mutex<Notes>>,
}

impl Sink_Impl {
    /// Before each file: the place to wait while paused, and to stop.
    fn go(&self) -> Result<()> {
        if self.ticket.rest(true) { Ok(()) } else { Err(COPYENGINE_E_USER_CANCELLED.into()) }
    }

    fn ended(&self, what: What, source: String, folder: String, name: String, hr: HRESULT, made: Ref<IShellItem>) {
        let made = made.as_ref();
        let path = made.map_or(String::new(), place_of);
        let mut n = free(&self.notes);
        let op = n.batch.iter().find(|o| same_path(&o.from, &source) || matches!(o.what, What::New(_))).cloned();
        let known = op.is_some();
        let op = op.unwrap_or_else(|| Op { top: false, ..Op::new(what, &source, &folder, if name == leaf(&source) { "" } else { &name }) });
        if hr.is_err() || hr == COPYENGINE_S_USER_IGNORED {
            if !given_up(hr) {
                n.failed.push((op, hr));
            }
            return;
        }
        if !known {
            return;
        }
        if !op.alias.is_empty() {
            drop(n);
            let swapped = take_place(&op);
            let mut n = free(&self.notes);
            match swapped {
                Ok(()) if op.top => n.made.push(op.target()),
                Ok(()) => {}
                Err(e) => n.failed.push((op, e.code())),
            }
            return;
        }
        note(&mut n, &op, path, made);
    }
}

fn place_of(item: &IShellItem) -> String {
    unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.map_or(String::new(), owned)
}

/// What was made, and how to take it back.
fn note(n: &mut Notes, op: &Op, path: String, made: Option<&IShellItem>) {
    if op.what == What::Delete {
        if !op.hard
            && let Some(item) = made
            && let Ok(place) = unsafe { SHGetIDListFromObject(item) }
        {
            n.undo.push(Step::Restore { bin: Arc::new(Bin::of(place as usize)), folder: parent(&op.from).into(), name: leaf(&op.from).into() });
        }
        return;
    }
    if path.is_empty() {
        return;
    }
    if op.top {
        n.made.push(path.clone());
    }
    // It took the place of something. Taking that back would not bring the older one back.
    if op.over {
        return;
    }
    n.undo.push(match op.what {
        What::Move => Step::MoveBack { path, folder: parent(&op.from).into(), name: leaf(&op.from).into() },
        What::Rename => Step::Rename { path, name: leaf(&op.from).into() },
        _ => Step::Remove { path },
    });
}

/// The new file is complete: now it takes the place of the older one, in one step.
fn take_place(op: &Op) -> Result<()> {
    let (alias, target) = (join(&op.folder, &op.alias), op.target());
    unsafe {
        if let Some(a) = attributes(&target)
            && a & FILE_ATTRIBUTE_READONLY.0 != 0
        {
            _ = SetFileAttributesW(&long(&target), FILE_FLAGS_AND_ATTRIBUTES(a & !FILE_ATTRIBUTE_READONLY.0));
        }
        let swapped = MoveFileExW(&long(&alias), &long(&target), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH);
        if swapped.is_err() {
            _ = DeleteFileW(&long(&alias));
        } else {
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(h(&target).as_ptr() as *const _), None);
            // A move to another drive is a copy, and the older place is cleared last.
            if op.what == What::Move {
                erase(&op.from)?;
            }
        }
        swapped
    }
}

fn words_of(p: &PCWSTR) -> String {
    if p.is_null() { String::new() } else { unsafe { p.to_string() }.unwrap_or_default() }
}

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.go()
    }
    fn PostRenameItem(&self, _: u32, from: Ref<IShellItem>, name: &PCWSTR, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        self.ended(What::Rename, path_of(from), String::new(), words_of(name), hr, made);
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.go()
    }
    fn PostMoveItem(&self, _: u32, from: Ref<IShellItem>, folder: Ref<IShellItem>, name: &PCWSTR, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        self.ended(What::Move, path_of(from), path_of(folder), words_of(name), hr, made);
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.go()
    }
    fn PostCopyItem(&self, _: u32, from: Ref<IShellItem>, folder: Ref<IShellItem>, name: &PCWSTR, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        self.ended(What::Copy, path_of(from), path_of(folder), words_of(name), hr, made);
        Ok(())
    }
    /// Windows says here whether a Recycle Bin takes it. Where none does, nothing is deleted before the person was asked.
    fn PreDeleteItem(&self, flags: u32, item: Ref<IShellItem>) -> Result<()> {
        self.go()?;
        let path = path_of(item);
        let mut n = free(&self.notes);
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 && n.batch.iter().any(|o| o.what == What::Delete && !o.hard) {
            n.binless.push(path);
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, from: Ref<IShellItem>, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        // Moving to another drive deletes too: that is part of the move.
        if free(&self.notes).batch.iter().any(|o| o.what == What::Delete) {
            self.ended(What::Delete, path_of(from), String::new(), String::new(), hr, made);
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, folder: Ref<IShellItem>, name: &PCWSTR, _: &PCWSTR, _: u32, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        self.ended(What::New(true), String::new(), path_of(folder), words_of(name), hr, made);
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        self.go()
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// Takes the place of Windows' progress window.
#[implement(IOperationsProgressDialog)]
struct Meter {
    ticket: Arc<Ticket>,
}

impl IOperationsProgressDialog_Impl for Meter_Impl {
    fn StartProgressDialog(&self, _: HWND, _: u32) -> Result<()> {
        Ok(())
    }
    fn StopProgressDialog(&self) -> Result<()> {
        Ok(())
    }
    fn SetOperation(&self, _: SPACTION) -> Result<()> {
        Ok(())
    }
    fn SetMode(&self, _: u32) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, points: u64, points_all: u64, size: u64, size_all: u64, items: u64, items_all: u64) -> Result<()> {
        self.ticket.at((points, points_all), (size, size_all), (items, items_all));
        self.ticket.rest(true);
        Ok(())
    }
    fn UpdateLocations(&self, _: Ref<IShellItem>, _: Ref<IShellItem>, item: Ref<IShellItem>) -> Result<()> {
        if let Some(i) = item.as_ref()
            && let Ok(name) = unsafe { i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) }
        {
            self.ticket.now(&owned(name));
        }
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
    fn GetMilliseconds(&self, gone: *mut u64, left: *mut u64) -> Result<()> {
        unsafe {
            if !gone.is_null() {
                *gone = 0;
            }
            if !left.is_null() {
                *left = 0;
            }
        }
        Ok(())
    }
    fn GetOperationStatus(&self) -> Result<PDOPSTATUS> {
        Ok(if self.ticket.rest(true) { PDOPS_RUNNING } else { PDOPS_CANCELLED })
    }
}

// ---------------------------------------------------------------- what to say

fn count(paths: &[String]) -> String {
    if let [one] = paths { leaf(one).into() } else { trf("{} items", &[&count_text(paths.len())]) }
}

pub fn title(job: &Job) -> String {
    let what = count(&job.paths);
    let to = leaf(&job.folder);
    let to = if to.is_empty() { &job.folder } else { to };
    match job.kind {
        Kind::Copy => trf("Copying {} to {}", &[&what, to]),
        Kind::Move => trf("Moving {} to {}", &[&what, to]),
        Kind::Recycle | Kind::Destroy => trf("Deleting {}", &[&what]),
        Kind::Rename => trf("Renaming {}", &[&what]),
        Kind::Undo => tr("Undoing").into(),
        _ => job.names.first().cloned().unwrap_or_default(),
    }
}

fn about(path: &str) -> (u64, u64) {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(path).map_or((0, 0), |m| (m.file_size(), m.last_write_time()))
}

/// The program that has the file open.
fn holder(path: &str) -> Option<String> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Found {
        id: u32,
        begun: [u32; 2],
        name: [u16; 256],
        service: [u16; 64],
        rest: [u32; 4],
    }
    unsafe {
        let lib = LoadLibraryW(w!("rstrtmgr.dll")).ok()?;
        let start: unsafe extern "system" fn(*mut u32, u32, *mut u16) -> u32 = std::mem::transmute(GetProcAddress(lib, s!("RmStartSession"))?);
        let add: unsafe extern "system" fn(u32, u32, *const PCWSTR, u32, *const u8, u32, *const PCWSTR) -> u32 = std::mem::transmute(GetProcAddress(lib, s!("RmRegisterResources"))?);
        let list: unsafe extern "system" fn(u32, *mut u32, *mut u32, *mut Found, *mut u32) -> u32 = std::mem::transmute(GetProcAddress(lib, s!("RmGetList"))?);
        let end: unsafe extern "system" fn(u32) -> u32 = std::mem::transmute(GetProcAddress(lib, s!("RmEndSession"))?);
        let (mut session, mut word) = (0u32, [0u16; 64]);
        if start(&mut session, 0, word.as_mut_ptr()) != 0 {
            return None;
        }
        let file = h(path);
        let mut out = None;
        if add(session, 1, &PCWSTR(file.as_ptr()), 0, std::ptr::null(), 0, std::ptr::null()) == 0 {
            let mut found = [Found { id: 0, begun: [0; 2], name: [0; 256], service: [0; 64], rest: [0; 4] }; 4];
            let (mut need, mut got, mut why) = (0u32, 4u32, 0u32);
            let said = list(session, &mut need, &mut got, found.as_mut_ptr(), &mut why);
            if (said == 0 || said == ERROR_MORE_DATA.0) && got > 0 {
                out = Some(text(&found[0].name)).filter(|n| !n.is_empty());
            }
        }
        end(session);
        out
    }
}

fn denied(hr: HRESULT) -> bool {
    [E_ACCESSDENIED, COPYENGINE_E_REQUIRES_ELEVATION, COPYENGINE_E_ACCESS_DENIED_SRC, COPYENGINE_E_ACCESS_DENIED_DEST, COPYENGINE_E_ACCESSDENIED_READONLY].contains(&hr)
}

fn reason(op: &Op, hr: HRESULT) -> String {
    let is = |list: &[HRESULT]| list.contains(&hr);
    let win = |c: WIN32_ERROR| c.to_hresult();
    if is(&[COPYENGINE_E_SHARING_VIOLATION_SRC, COPYENGINE_E_SHARING_VIOLATION_DEST, win(ERROR_SHARING_VIOLATION), win(ERROR_LOCK_VIOLATION)]) {
        return match holder(&op.from).or_else(|| (op.over).then(|| holder(&op.target())).flatten()) {
            Some(program) => trf("It is open in {}. Close it there, then try again.", &[&program]),
            None => tr("Another program is using it. Close it there, then try again.").into(),
        };
    }
    let words = if op.bin.is_none() && odd(&op.from) {
        "Windows cannot work with a name that ends in a dot or a space. Rename it first, then it works."
    } else if op.bin.is_none() && !denied(hr) && h(&op.from).len() >= 260 && exists(&op.from) {
        "The name with all its folders is too long. A shorter name or fewer folders help."
    } else if denied(hr) {
        if op.admin { "Windows does not allow it, not even for an administrator." } else { "Windows allows this only to an administrator." }
    } else if is(&[COPYENGINE_E_DISK_FULL, COPYENGINE_E_DISK_FULL_CLEAN, COPYENGINE_E_REMOVABLE_FULL, win(ERROR_DISK_FULL), win(ERROR_HANDLE_DISK_FULL)]) {
        "The drive is full. Make room, then try again."
    } else if is(&[COPYENGINE_E_FILE_TOO_LARGE, win(ERROR_FILE_TOO_LARGE)]) {
        "The file is too large for the way this drive is set up. A FAT32 drive takes files up to 4 GB."
    } else if is(&[COPYENGINE_E_DEST_SUBTREE, COPYENGINE_E_DEST_SAME_TREE]) {
        "A folder cannot go into itself."
    } else if is(&[COPYENGINE_E_NET_DISCONNECT_SRC, COPYENGINE_E_NET_DISCONNECT_DEST, COPYENGINE_E_CANT_REACH_SOURCE, win(ERROR_BAD_NETPATH), win(ERROR_NETNAME_DELETED), win(ERROR_NETWORK_UNREACHABLE)]) {
        "The network connection is gone."
    } else if is(&[COPYENGINE_E_PATH_TOO_DEEP_SRC, COPYENGINE_E_PATH_TOO_DEEP_DEST, COPYENGINE_E_NEWFILE_NAME_TOO_LONG, COPYENGINE_E_NEWFOLDER_NAME_TOO_LONG, win(ERROR_FILENAME_EXCED_RANGE)]) {
        "The name with all its folders is too long. A shorter name or fewer folders help."
    } else if is(&[win(ERROR_NOT_READY), win(ERROR_DEVICE_NOT_CONNECTED), win(ERROR_NO_SUCH_DEVICE), win(ERROR_DEV_NOT_EXIST), win(ERROR_DEVICE_REMOVED)]) || !exists(&root(&op.from)) || !op.folder.is_empty() && !exists(&root(&op.folder)) {
        "The drive is no longer there. Connect it again, then try again."
    } else if is(&[win(ERROR_WRITE_PROTECT)]) {
        "The drive is write-protected."
    } else if is(&[COPYENGINE_E_PATH_NOT_FOUND_SRC, win(ERROR_FILE_NOT_FOUND)]) || op.bin.is_none() && !op.from.is_empty() && !exists(&op.from) {
        "It is no longer there."
    } else if is(&[COPYENGINE_E_PATH_NOT_FOUND_DEST, win(ERROR_PATH_NOT_FOUND)]) {
        "The folder it should go to is no longer there."
    } else {
        ""
    };
    if !words.is_empty() {
        return tr(words).into();
    }
    let said = error_text(code_of(&Error::from_hresult(hr)));
    if said.is_empty() { trf("Windows gives no reason (0x{}).", &[&format!("{:08X}", hr.0)]) } else { said }
}

fn root(path: &str) -> String {
    if path.starts_with("\\\\") { String::from("C:\\") } else { path.chars().take(3).collect() }
}

fn volume(path: &str) -> String {
    let mut out = [0u16; 300];
    unsafe { _ = GetVolumePathNameW(&h(path), &mut out) }
    key(&text(&out))
}

fn buttons(words: &[&'static str]) -> Vec<String> {
    words.iter().map(|w| tr(w).to_string()).collect()
}

pub fn delete_question(paths: &[String], text: &str) -> Question {
    let title = if let [one] = paths { trf("Delete \"{}\" for good?", &[leaf(one)]) } else { trf("Delete these {} for good?", &[&count_text(paths.len())]) };
    Question { title, text: text.into(), buttons: buttons(&["Delete for good", "Cancel"]), quit: 1, careful: true, ..Default::default() }
}

// ---------------------------------------------------------------- the plan

fn plan(job: &Job) -> Vec<Op> {
    let mut ops: Vec<Op> = Vec::new();
    for (i, path) in job.paths.iter().enumerate() {
        ops.push(match job.kind {
            Kind::Copy => Op::new(What::Copy, path, &job.folder, ""),
            Kind::Move => Op::new(What::Move, path, &job.folder, ""),
            Kind::Rename => Op::new(What::Rename, path, parent(path), job.names.get(i).map_or("", |n| n)),
            _ => Op { hard: job.kind == Kind::Destroy, ..Op::new(What::Delete, path, "", "") },
        });
    }
    if job.kind == Kind::NewFolder {
        ops.push(Op::new(What::New(job.names.len() == 1), "", &job.folder, job.names.first().map_or("", |n| n)));
    }
    for step in job.undo.iter().rev() {
        // The folder it came from may be gone by now: it went when it was empty.
        if let Step::MoveBack { folder, .. } | Step::Restore { folder, .. } = step
            && !exists(folder)
            && exists(&root(folder))
        {
            _ = std::fs::create_dir_all(long(folder).to_string_lossy());
        }
        ops.push(match step {
            Step::Rename { path, name } => Op::new(What::Rename, path, parent(path), name),
            Step::Remove { path } => Op::new(What::Delete, path, "", ""),
            Step::MoveBack { path, folder, name } => Op::new(What::Move, path, folder, name),
            Step::Restore { bin, folder, name } => {
                let from = unsafe { SHCreateItemFromIDList::<IShellItem>(bin.place()) }.ok().and_then(|i| unsafe { i.GetDisplayName(SIGDN_FILESYSPATH) }.ok()).map_or(String::new(), owned);
                Op { bin: Some(bin.clone()), ..Op::new(What::Move, &from, folder, name) }
            }
        });
    }
    ops
}

/// "name - نسخة", then "name - نسخة (2)", as Windows counts them. The ending stays at the end.
fn copy_name(folder: &str, name: &str, whole: bool) -> String {
    let (stem, end) = match name.rfind('.') {
        Some(at) if at > 0 && !whole => name.split_at(at),
        _ => (name, ""),
    };
    let word = tr("Copy of a file");
    (1..).map(|n| if n == 1 { format!("{stem} - {word}{end}") } else { format!("{stem} - {word} ({n}){end}") }).find(|n| !exists(&join(folder, n))).unwrap_or_default()
}

/// Two folders of the same name become one: what is inside is looked at one by one.
/// `merged`: folders that will be empty after a move, with those that took their files.
fn spread(ops: Vec<Op>, ticket: &Ticket, merged: &mut Vec<(String, String)>, skipped: &mut bool) -> Vec<Op> {
    let mut out = Vec::new();
    let mut left: Vec<Op> = ops.into_iter().rev().collect();
    let mut buffer = Vec::new();
    while let Some(mut op) = left.pop() {
        if ticket.stopped() {
            break;
        }
        if !matches!(op.what, What::Copy | What::Move | What::Rename) {
            out.push(op);
            continue;
        }
        // Windows starts on this and then ends with a reason that is none. Trying again cannot help.
        if op.what != What::Rename && op.bin.is_none() && inside(&op.folder, &op.from) && attributes(&op.from).unwrap_or(LINK) & (FOLDER | LINK) == FOLDER {
            *skipped = true;
            let said = if op.what == What::Copy { "\"{}\" could not be copied" } else { "\"{}\" could not be moved" };
            let alone = left.is_empty() && out.is_empty();
            let question = Question { title: trf(said, &[leaf(&op.from)]), text: tr("A folder cannot go into itself.").into(), buttons: buttons(&[if alone { "Close" } else { "Skip" }]), quit: 1, ..Default::default() };
            if ticket.ask(question).0 != 0 && !alone {
                ticket.stop();
            }
            continue;
        }
        let target = op.target();
        let Some(there) = attributes(&target) else {
            op.new = true;
            out.push(op);
            continue;
        };
        if same_path(&target, &op.from) {
            // Beside itself a copy gets a new name. A move to where it is: nothing. A rename may change capitals.
            match op.what {
                What::Move => continue,
                What::Copy => {
                    op.new = true;
                    // Windows names it in its own language. With Kept in Arabic the name is Arabic too.
                    if crate::words::arabic() {
                        op.name = copy_name(&op.folder, leaf(&op.from), there & FOLDER != 0);
                    }
                }
                _ => {}
            }
            out.push(op);
            continue;
        }
        let here = attributes(&op.from).unwrap_or(0);
        if op.what != What::Rename && here & there & FOLDER != 0 && (here | there) & LINK == 0 && !inside(&target, &op.from) {
            let mut inner = Vec::new();
            let error = each_entry(&op.from, &mut buffer, |e| {
                inner.push(Op { top: false, name: String::new(), bin: None, ..Op::new(op.what, &join(&op.from, &String::from_utf16_lossy(e.name)), &target, "") });
                true
            });
            if error == 0 {
                merged.push((op.from.clone(), target));
                left.extend(inner.into_iter().rev());
                continue;
            }
        }
        op.over = true; // to be asked
        out.push(op);
    }
    out
}

/// Same names: replace, keep both, or leave out. None: everything is called off.
fn settle(ops: Vec<Op>, ticket: &Ticket, skipped: &mut bool) -> Option<Vec<Op>> {
    let mut left = ops.iter().filter(|o| o.over).count();
    let mut always = None;
    let mut out = Vec::new();
    for mut op in ops {
        if !op.over {
            out.push(op);
            continue;
        }
        left -= 1;
        let target = op.target();
        let whole = (attributes(&op.from).unwrap_or(0) | attributes(&target).unwrap_or(0)) & FOLDER != 0;
        // 0 replace, 1 keep both, 2 skip
        let answer = match always {
            Some(a) if a != 0 || !whole => a,
            _ => {
                let (new, old) = (about(&op.from), about(&target));
                let line = |(size, time): (u64, u64), newer: bool| {
                    let mut s = if whole { date_text(time) } else { format!("{}  \u{00B7}  \u{200E}{}", size_text(size), date_text(time)) };
                    if newer {
                        s += &format!("  \u{00B7}  {}", tr("newer"));
                    }
                    s
                };
                let place = |p: &str| if leaf(p).is_empty() { p.to_string() } else { leaf(p).to_string() };
                let (from, to) = (parent(&op.from), &op.folder[..]);
                let place = |p: &str| if leaf(from).eq_ignore_ascii_case(leaf(to)) { p.to_string() } else { place(p) };
                let mut files = vec![(trf("The one from {}", &[&place(from)]), line(new, new.1 > old.1)), (trf("The one that is in {}", &[&place(to)]), line(old, old.1 > new.1))];
                if op.what == What::Rename || op.bin.is_some() {
                    files.remove(0);
                }
                let text = if whole {
                    tr("A folder and a file cannot take each other's place, but both can stay.")
                } else if new == old {
                    tr("Both have the same size and date.")
                } else {
                    tr("Which one do you want to keep?")
                };
                let (button, all) = ticket.ask(Question {
                    title: trf("There is already a \"{}\" here", &[leaf(&target)]),
                    text: text.into(),
                    files,
                    more: left,
                    buttons: if whole { buttons(&["Keep both", "Skip"]) } else { buttons(&["Replace", "Keep both", "Skip"]) },
                    quit: if whole { 2 } else { 3 },
                    ..Default::default()
                });
                let button = if whole { button + 1 } else { button };
                if all && button < 3 {
                    always = Some(button);
                }
                button
            }
        };
        match answer {
            0 => {
                static NEXT: AtomicU32 = AtomicU32::new(1);
                // Within one drive a move takes the place in one step by itself.
                if op.what == What::Copy || op.what == What::Move && op.bin.is_none() && volume(&op.from) != volume(&op.folder) {
                    op.alias = format!("~{:x}{:x}.kept", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
                }
                out.push(op);
            }
            1 => {
                (op.over, op.new) = (false, false);
                out.push(op);
            }
            2 => *skipped = true,
            _ => return None,
        }
    }
    Some(out)
}

fn weigh(path: &str, ticket: &Ticket) -> u64 {
    if attributes(path).unwrap_or(0) & (FOLDER | LINK) != FOLDER {
        return about(path).0;
    }
    let (mut all, mut folders, mut buffer) = (0, vec![path.to_string()], Vec::new());
    while let Some(folder) = folders.pop() {
        if ticket.stopped() {
            break;
        }
        each_entry(&folder, &mut buffer, |e| {
            if e.attributes & (FOLDER | LINK) == FOLDER {
                folders.push(join(&folder, &String::from_utf16_lossy(e.name)));
            }
            all += e.size;
            true
        });
    }
    all
}

/// Whether there is room, or the person wants to try all the same.
fn room(ops: &[Op], ticket: &Ticket) -> bool {
    let mut need: std::collections::HashMap<String, (String, u64)> = Default::default();
    for op in ops {
        if op.what == What::Copy || op.what == What::Move && volume(&op.from) != volume(&op.folder) {
            need.entry(key(&op.folder)).or_insert((op.folder.clone(), 0)).1 += weigh(&op.from, ticket);
        }
    }
    // Several folders on one drive share its room.
    let mut drives: std::collections::HashMap<String, (String, u64)> = Default::default();
    for (folder, bytes) in need.into_values() {
        drives.entry(volume(&folder)).or_insert((folder, 0)).1 += bytes;
    }
    for (folder, bytes) in drives.into_values() {
        loop {
            let mut free = 0;
            if unsafe { GetDiskFreeSpaceExW(&long(&folder), Some(&mut free), None, None) }.is_err() || bytes <= free {
                break;
            }
            let question = Question {
                title: tr("There is not enough room").into(),
                text: trf("This needs {}, and {} are free. Make room, then try again.", &[&size_text(bytes), &size_text(free)]),
                buttons: buttons(&["Try again", "Copy what fits", "Cancel"]),
                quit: 2,
                ..Default::default()
            };
            match ticket.ask(question).0 {
                0 => {}
                1 => break,
                _ => return false,
            }
        }
    }
    true
}

// ---------------------------------------------------------------- doing it

/// Hands them to Windows and waits. An error: nothing of it could even be started.
fn perform(batch: &[Op], ticket: &Arc<Ticket>, notes: &Arc<Mutex<Notes>>) -> Result<()> {
    free(notes).batch = batch.to_vec();
    let first = &batch[0];
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        let sink: IFileOperationProgressSink = Sink { ticket: ticket.clone(), notes: notes.clone() }.into();
        let meter: IOperationsProgressDialog = Meter { ticket: ticket.clone() }.into();
        let mut flags = FOF_NOCONFIRMMKDIR | FOF_NOERRORUI | FOF_NOCONFIRMATION;
        if !first.hard {
            flags |= FOF_ALLOWUNDO;
        }
        match first.what {
            What::Delete if first.hard => {}
            What::Delete => flags |= FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING,
            // Something of that name can turn up while this goes on: then both stay.
            _ if !first.mode().3 => flags |= FOF_RENAMEONCOLLISION,
            _ => {}
        }
        if first.admin {
            flags |= FOFX_SHOWELEVATIONPROMPT;
        }
        op.SetOperationFlags(flags)?;
        op.SetProgressDialog(&meter)?;
        let mut planned = 0;
        for o in batch {
            let gone = |c: WIN32_ERROR| move || Error::from_hresult(c.to_hresult());
            let into = || item_at(&o.folder).ok_or_else(gone(ERROR_PATH_NOT_FOUND));
            let item = || match &o.bin {
                Some(bin) => SHCreateItemFromIDList::<IShellItem>(bin.place()),
                None => item_at(&o.from).ok_or_else(gone(ERROR_FILE_NOT_FOUND)),
            };
            let name = h(if o.alias.is_empty() { &o.name } else { &o.alias });
            let name = if name.is_empty() { PCWSTR::null() } else { PCWSTR(name.as_ptr()) };
            let add = || -> Result<()> {
                // Windows would leave off the dot at the end, and take the file of that other name.
                if o.bin.is_none() && odd(&o.from) {
                    return Err(gone(ERROR_INVALID_NAME)());
                }
                match o.what {
                    What::Copy => op.CopyItem(&item()?, &into()?, name, &sink),
                    // To another drive over an older file: the copy first, then the place, then the source goes.
                    What::Move if !o.alias.is_empty() => op.CopyItem(&item()?, &into()?, name, &sink),
                    What::Move => op.MoveItem(&item()?, &into()?, name, &sink),
                    What::Rename => op.RenameItem(&item()?, name, &sink),
                    What::Delete => op.DeleteItem(&item()?, &sink),
                    What::New(folder) => op.NewItem(&into()?, if folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL }.0, name, None, &sink),
                }
            };
            match add() {
                Ok(()) => planned += 1,
                Err(e) => free(notes).failed.push((o.clone(), e.code())),
            }
        }
        if planned == 0 {
            return Ok(());
        }
        op.PerformOperations()
    }
}

/// New names that are the names of others that get new ones too ("1, 2, 3" turned round), and names Windows' engine cannot take
/// because they are too long or end in a dot. All of them get their name, or none. None: nothing of this kind.
fn rename_here(ops: &[Op], back: bool) -> Option<Done> {
    use std::collections::HashSet;
    if ops.is_empty() || ops.iter().any(|o| o.what != What::Rename) {
        return None;
    }
    let from: HashSet<String> = ops.iter().map(|o| key(&o.from)).collect();
    let taken: HashSet<String> = ops.iter().filter(|o| !same_path(&o.from, &o.target())).map(|o| key(&o.target())).collect();
    let knot = from.iter().any(|f| taken.contains(f));
    if !knot && !ops.iter().any(|o| odd(&o.from) || h(&o.from).len() >= 260) {
        return None;
    }
    // A folder together with something inside of it, found by a search: the inner one would no longer be where it was.
    let below = |path: &str| {
        let mut up = parent(path);
        while !up.is_empty() && !from.contains(&key(up)) {
            up = parent(up);
        }
        !up.is_empty()
    };
    if ops.iter().any(|o| below(&o.from)) {
        return None;
    }
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let shift = |a: &str, b: &str| unsafe { MoveFileExW(&long(a), &long(b), MOVE_FILE_FLAGS(0)) };
    let aside = |o: &Op| join(&o.folder, &format!("~{:x}n{:x}.kept", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    // Where each one is now.
    let mut now: Vec<String> = ops.iter().map(|o| o.from.clone()).collect();
    let mut failed = None;
    for (i, o) in ops.iter().enumerate().filter(|(_, o)| taken.contains(&key(&o.from))) {
        let to = aside(o);
        match shift(&now[i], &to) {
            Ok(()) => now[i] = to,
            Err(e) => {
                failed = Some(e.code());
                break;
            }
        }
    }
    for (i, o) in ops.iter().enumerate() {
        if failed.is_some() {
            break;
        }
        let mut to = o.target();
        if exists(&to) && !same_path(&to, &now[i]) {
            let (name, folder) = (leaf(&to).to_string(), is_folder(&now[i]));
            to = free_name(&o.folder, if folder { &name } else { stem(&name) }, if folder { "" } else { extension_of(&name) });
        }
        match shift(&now[i], &to) {
            Ok(()) => now[i] = to,
            Err(e) => failed = Some(e.code()),
        }
    }
    if let Some(code) = failed {
        // Everything gets its old name again, by way of names nothing has.
        for (at, o) in now.iter_mut().zip(ops).filter(|(at, o)| **at != o.from) {
            let to = aside(o);
            if shift(at, &to).is_ok() {
                *at = to;
            }
        }
        ops.iter().enumerate().filter(|(i, o)| now[*i] != o.from).for_each(|(i, o)| _ = shift(&now[i], &o.from));
        return Some(Done { stopped: true, result: code, ..Default::default() });
    }
    for (o, to) in ops.iter().zip(&now) {
        let what = if is_folder(to) { SHCNE_RENAMEFOLDER } else { SHCNE_RENAMEITEM };
        unsafe { SHChangeNotify(what, SHCNF_PATHW, Some(h(&o.from).as_ptr() as *const _), Some(h(to).as_ptr() as *const _)) }
    }
    let undo = ops.iter().zip(&now).map(|(o, to)| Step::Rename { path: to.clone(), name: leaf(&o.from).into() }).collect();
    Some(Done { made: now, undo: if back { Vec::new() } else { undo }, ..Default::default() })
}

/// Removes emptied folders, the inner ones first. One that still holds anything stays: Windows refuses.
fn sweep(folder: &str, ticket: &Ticket) {
    if attributes(folder).unwrap_or(LINK) & (FOLDER | LINK) != FOLDER || ticket.stopped() {
        return;
    }
    unsafe { _ = RemoveDirectoryW(&long(folder)) }
}

pub fn run(job: Job) -> Done {
    let ticket = Arc::new(crate::panel::begin(title(&job)));
    run_with(job, &ticket)
}

pub fn run_with(job: Job, ticket: &Arc<Ticket>) -> Done {
    let mut done = Done::default();
    let off = |job: Job, mut done: Done| {
        done.stopped = true;
        done.job = job;
        done
    };
    if job.kind == Kind::Destroy && ticket.ask(delete_question(&job.paths, tr("This cannot be undone."))).0 != 0 {
        return off(job, done);
    }
    let (mut merged, mut skipped) = (Vec::new(), false);
    let ops = plan(&job);
    if let Some(done) = rename_here(&ops, job.kind == Kind::Undo) {
        return Done { job, ..done };
    }
    let ops = spread(ops, ticket, &mut merged, &mut skipped);
    let Some(mut ops) = settle(ops, ticket, &mut skipped) else { return off(job, done) };
    if ticket.stopped() || !room(&ops, ticket) {
        return off(job, done);
    }
    if matches!(job.kind, Kind::Copy | Kind::Move) {
        ops.sort_by_key(|o| o.mode());
    }
    let notes = Arc::new(Mutex::new(Notes::default()));
    // Whole folders of which only a part went through at first.
    let mut parted: Vec<Op> = Vec::new();
    let mut always_skip = false;
    while !ops.is_empty() && !ticket.stopped() {
        let mut next: Vec<Op> = Vec::new();
        let mut at = 0;
        while at < ops.len() && !ticket.stopped() {
            let end = (at..ops.len()).find(|&i| ops[i].mode() != ops[at].mode()).unwrap_or(ops.len());
            let batch = &ops[at..end];
            at = end;
            let before = batch.iter().filter(|o| o.what == What::Move && o.bin.is_none()).map(|o| (key(&o.from), about(&o.from))).collect();
            let result = perform(batch, ticket, &notes);
            {
                let mut n = free(&notes);
                let (done, failed) = std::mem::take(&mut n.failed).into_iter().partition(|f: &(Op, HRESULT)| arrived(&f.0, &before));
                n.failed = failed;
                for (op, _) in done {
                    if !n.made.iter().any(|m| same_path(m, &op.target())) {
                        note(&mut n, &op, op.target(), None);
                    }
                }
            }
            // What was on its way to take the place of an older file and did not get there.
            for o in batch.iter().filter(|o| !o.alias.is_empty()) {
                let alias = join(&o.folder, &o.alias);
                if exists(&alias) {
                    unsafe { _ = DeleteFileW(&long(&alias)) }
                }
            }
            let mut n = free(&notes);
            let binless = std::mem::take(&mut n.binless);
            if !binless.is_empty() {
                let failed: Vec<String> = n.failed.iter().map(|f| key(&f.0.from)).collect();
                drop(n);
                // A drive without a Recycle Bin has none for the others on it either.
                let fixed = |p: &str| unsafe { GetDriveTypeW(&h(&root(p))) } == 3;
                let (mut hard, mut soft) = (Vec::new(), Vec::new());
                for o in batch.iter().filter(|o| exists(&o.from) && !failed.contains(&key(&o.from))) {
                    let none = binless.iter().any(|b| same_path(b, &o.from) || !fixed(b) && volume(b) == volume(&o.from));
                    if none { hard.push(o.clone()) } else { soft.push(o.clone()) }
                }
                let names: Vec<String> = hard.iter().map(|o| o.from.clone()).collect();
                next.extend(soft);
                if !names.is_empty() {
                    let (button, _) = ticket.ask(delete_question(&names, tr("There is no Recycle Bin for this, or it is too large for it. This cannot be undone.")));
                    if button == 0 {
                        next.extend(hard.into_iter().map(|o| Op { hard: true, ..o }));
                    } else {
                        skipped = true;
                    }
                }
            } else if let Err(e) = result
                && n.failed.is_empty()
            {
                // Without a failure to show somebody said no, perhaps to Windows' question for an administrator.
                if given_up(e.code()) { ticket.stop() } else { n.failed.push((batch[0].clone(), e.code())) }
            }
        }
        if ticket.stopped() {
            break;
        }
        let mut failed = std::mem::take(&mut free(&notes).failed);
        // A folder "fails" when something inside of it did. That is what is asked about.
        let all: Vec<String> = failed.iter().map(|f| f.0.from.clone()).collect();
        failed.retain(|(op, _)| {
            let whole = all.iter().any(|p| !same_path(p, &op.from) && !op.from.is_empty() && inside(p, &op.from));
            if whole {
                parted.push(op.clone());
            }
            !whole
        });
        let mut always: Option<usize> = None;
        let mut rest = failed.len();
        for (mut op, hr) in failed {
            rest -= 1;
            if always_skip {
                skipped = true;
                continue;
            }
            let admin = denied(hr) && !op.admin;
            // 0 administrator, 1 again, 2 skip
            let answer = match always {
                Some(0) if !admin => None,
                a => a,
            };
            let answer = answer.unwrap_or_else(|| {
                let name = if op.from.is_empty() || op.bin.is_some() { op.name.clone() } else { leaf(&op.from).to_string() };
                let title = match op.what {
                    What::Copy => trf("\"{}\" could not be copied", &[&name]),
                    What::Move => trf("\"{}\" could not be moved", &[&name]),
                    What::Delete => trf("\"{}\" could not be deleted", &[&name]),
                    What::Rename => trf("\"{}\" could not be renamed", &[&name]),
                    What::New(_) => trf("\"{}\" could not be made", &[&name]),
                };
                let words = if admin { buttons(&["Continue as administrator", "Try again", "Skip"]) } else { buttons(&["Try again", "Skip"]) };
                let quit = words.len();
                let (button, all) = ticket.ask(Question { title, text: reason(&op, hr), more: rest, buttons: words, quit, ..Default::default() });
                let button = if admin { button } else { button + 1 };
                if all {
                    always = Some(button);
                }
                button
            });
            match answer {
                0 => {
                    // As an administrator Windows changes the older file itself.
                    (op.admin, op.alias) = (true, String::new());
                    next.push(op);
                }
                1 => next.push(op),
                2 => {
                    skipped = true;
                    always_skip |= always == Some(2);
                }
                _ => {
                    ticket.stop();
                    break;
                }
            }
        }
        ops = next;
    }
    done.stopped = skipped || ticket.stopped();
    let mut n = free(&notes);
    // Folders whose files all went elsewhere.
    if job.kind != Kind::Copy {
        for op in parted.iter().filter(|o| o.what == What::Move && is_folder(&o.target())) {
            sweep_tree(&op.from, &op.target(), ticket);
        }
        for (from, to) in merged.iter().rev() {
            if exists(to) {
                sweep(from, ticket);
            }
        }
    }
    for op in parted.iter().filter(|o| o.top && o.new && exists(&o.target())) {
        let path = op.target();
        match op.what {
            What::Copy => n.undo.push(Step::Remove { path: path.clone() }),
            What::Move if !exists(&op.from) => n.undo.push(Step::MoveBack { path: path.clone(), folder: parent(&op.from).into(), name: leaf(&op.from).into() }),
            _ => {}
        }
        n.made.push(path);
    }
    for path in &job.paths {
        let to = join(&job.folder, leaf(path));
        if matches!(job.kind, Kind::Copy | Kind::Move) && merged.iter().any(|m| same_path(&m.0, path)) {
            n.made.push(to);
        }
    }
    (done.made, done.undo) = (std::mem::take(&mut n.made), if job.kind == Kind::Undo { Vec::new() } else { std::mem::take(&mut n.undo) });
    drop(n);
    done.job = job;
    done
}

/// The folders inside that are empty now and exist at the new place too.
fn sweep_tree(from: &str, to: &str, ticket: &Ticket) {
    let mut folders = vec![(from.to_string(), to.to_string())];
    let (mut at, mut buffer) = (0, Vec::new());
    while at < folders.len() {
        let (a, b) = folders[at].clone();
        each_entry(&a, &mut buffer, |e| {
            if e.attributes & (FOLDER | LINK) == FOLDER {
                let name = String::from_utf16_lossy(e.name);
                folders.push((join(&a, &name), join(&b, &name)));
            }
            true
        });
        at += 1;
    }
    for (a, b) in folders.iter().rev() {
        if is_folder(b) {
            sweep(a, ticket);
        }
    }
}
