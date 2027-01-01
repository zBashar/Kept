//! Everything that changes files. Windows itself does the work (IFileOperation), so its progress window, its questions about
//! files with the same name and its permission prompt are the familiar ones, and deleted files land in the Recycle Bin.
//! While it works, this notes what happened to each file, so that Ctrl+Z can take it back.
use crate::base::*;
use crate::words::{tr, trf};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::core::*;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Kind {
    #[default]
    Copy,
    Move,
    Recycle,
    /// For good.
    Destroy,
    Rename,
    NewFolder,
    Undo,
    /// Pictures into the kind named in `names`. Done in convert.rs.
    Convert,
    /// Into one ZIP or 7z file, the kind named in `names`. Done in archive.rs.
    Pack,
    /// The sound of every video into an M4A file next to it. Done in sound.rs.
    Sound,
    /// Every archive into a new folder next to it.
    Unpack,
    /// The link in `names` into `folder`. Done in download.rs.
    Download,
    /// Files out of a ZIP that is open like a folder, into `folder`. `names` says what follows: "open" or "copy".
    Take,
}

/// Why a file cannot have this name (one that `good_name` turned down).
pub fn why_not(name: &str) -> &'static str {
    if device_name(name) { "Windows keeps this name for itself. Choose another one." } else { "A name can't contain  \\ / : * ? \" < > |" }
}

/// The place of a file in the Recycle Bin.
#[derive(Debug)]
pub struct Bin(usize);
unsafe impl Send for Bin {}
unsafe impl Sync for Bin {}
impl Bin {
    pub fn of(place: usize) -> Bin {
        Bin(place)
    }
    pub fn place(&self) -> *const ITEMIDLIST {
        self.0 as *const ITEMIDLIST
    }
}
impl Drop for Bin {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
    }
}

/// How to take one step back.
#[derive(Clone, Debug)]
pub enum Step {
    /// It is called `path` now, and `name` before.
    Rename { path: String, name: String },
    MoveBack { path: String, folder: String, name: String },
    /// It was made by the job: into the Recycle Bin with it.
    Remove { path: String },
    Restore { bin: std::sync::Arc<Bin>, folder: String, name: String },
}

#[derive(Clone, Default, Debug)]
pub struct Job {
    pub kind: Kind,
    pub window: Win,
    pub paths: Vec<String>,
    /// Copy, move and new folder: into here.
    pub folder: String,
    /// Rename: one for each path. New folder: the one name.
    pub names: Vec<String>,
    pub undo: Vec<Step>,
    /// Tests only: no windows, and yes to every question.
    pub quiet: bool,
    /// An undo: the job that is being taken back, so that it can be done again (Ctrl+Y).
    pub was: Option<Box<Job>>,
    /// Done again after an undo: what else could be done again stays.
    pub again: bool,
    /// Which one it is of all that were started, 0 for one that leaves nothing to take back.
    pub turn: u64,
}

#[derive(Default, Debug)]
pub struct Done {
    pub job: Job,
    pub result: HRESULT,
    /// The person pressed cancel, or something was skipped.
    pub stopped: bool,
    /// New full paths, to select them.
    pub made: Vec<String>,
    pub undo: Vec<Step>,
    /// This archive is locked: nothing was done, the password comes first.
    pub locked: Option<String>,
    /// Something to tell the person, when the result alone does not say it.
    pub note: String,
}

#[derive(Default)]
struct Notes {
    stopped: bool,
    made: Vec<String>,
    undo: Vec<Step>,
    /// What was asked for, and what already stood at the destination.
    asked: HashSet<String>,
    there: HashSet<String>,
}

pub fn path_of(item: Ref<IShellItem>) -> String {
    item.as_ref().map_or(String::new(), |i| unsafe { i.GetDisplayName(SIGDN_FILESYSPATH) }.map_or(String::new(), owned))
}

/// Windows tells this about every file, also those inside the folders. Only the ones that were asked for are kept.
#[implement(IFileOperationProgressSink)]
struct Sink {
    kind: Kind,
    notes: Arc<Mutex<Notes>>,
}

impl Sink_Impl {
    fn arrived(&self, hr: HRESULT, from: Ref<IShellItem>, made: Ref<IShellItem>, moved: bool) {
        let (source, path) = (path_of(from), path_of(made));
        let mut n = self.notes.lock().unwrap();
        if !n.asked.contains(&key(&source)) {
            return;
        }
        if hr.is_err() || path.is_empty() {
            n.stopped = true;
            return;
        }
        n.made.push(path.clone());
        // It went into or over something that was there before. Taking that back could take the older files along, so it is left alone.
        if n.there.contains(&key(&path)) {
            return;
        }
        n.undo.push(if moved { Step::MoveBack { path, folder: parent(&source).into(), name: leaf(&source).into() } } else { Step::Remove { path } });
    }
}

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, from: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        let (source, path) = (path_of(from), path_of(made));
        let mut n = self.notes.lock().unwrap();
        if hr.is_err() || path.is_empty() {
            n.stopped = true;
            return Ok(());
        }
        n.made.push(path.clone());
        if self.kind == Kind::Rename && !n.there.contains(&key(&path)) {
            n.undo.push(Step::Rename { path, name: leaf(&source).into() });
        }
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, from: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        if self.kind != Kind::Undo {
            self.arrived(hr, from, made, true);
            return Ok(());
        }
        let path = path_of(made);
        let mut n = self.notes.lock().unwrap();
        if hr.is_ok() && !path.is_empty() { n.made.push(path) } else { n.stopped = true }
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, from: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        self.arrived(hr, from, made, false);
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, from: Ref<IShellItem>, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        let source = path_of(from);
        let mut n = self.notes.lock().unwrap();
        if !n.asked.contains(&key(&source)) {
            return Ok(());
        }
        if hr.is_err() {
            n.stopped = true;
        } else if self.kind == Kind::Recycle
            && let Some(item) = made.as_ref()
            && let Ok(place) = unsafe { SHGetIDListFromObject(item) }
        {
            n.undo.push(Step::Restore { bin: Arc::new(Bin(place as usize)), folder: parent(&source).into(), name: leaf(&source).into() });
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, hr: HRESULT, made: Ref<IShellItem>) -> Result<()> {
        let path = path_of(made);
        let mut n = self.notes.lock().unwrap();
        if hr.is_err() || path.is_empty() {
            n.stopped = true;
            return Ok(());
        }
        n.made.push(path.clone());
        n.undo.push(Step::Remove { path });
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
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
}

pub fn item_at(path: &str) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&h(path), None).ok() }
}

/// On a thread with COM started.
pub fn run(job: Job) -> Done {
    match job.kind {
        Kind::Convert => return convert(job),
        Kind::Sound => return sound(job),
        Kind::Unpack | Kind::Take => {
            let inside = |p: &String| crate::archive::inside(p).map_or_else(|| p.clone(), |(zip, _)| zip);
            let mut all: Vec<String> = job.paths.iter().filter(|p| !beyond(p)).map(inside).collect();
            all.dedup();
            if let Some(locked) = all.into_iter().find(|p| crate::archive::needs_word(p)) {
                return Done { job, locked: Some(locked), stopped: true, ..Default::default() };
            }
            return if job.kind == Kind::Take { take(job) } else { pack(job) };
        }
        Kind::Pack => return pack(job),
        Kind::Download => return download(job),
        _ if beyond(&job.folder) || job.paths.first().is_some_and(|p| beyond(p)) => return elsewhere(job),
        _ => {}
    }
    if !job.quiet && crate::panel::there() {
        return ours(job);
    }
    let Some((mut done, left)) = crate::copy::fast(&job, None) else { return run_with_windows(job) };
    // Windows tries the ones that failed. It can say why, wait for a file that is in use, or ask for an administrator.
    let mut folders: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    left.into_iter().for_each(|(path, folder)| folders.entry(folder).or_default().push(path));
    for (folder, paths) in folders {
        let more = run_with_windows(Job { kind: Kind::Copy, window: job.window, paths, folder: folder.clone(), quiet: job.quiet, ..Default::default() });
        done.stopped |= more.stopped;
        if same_path(&folder, &done.job.folder) {
            done.made.extend(more.made);
            done.undo.extend(more.undo);
        }
        if more.result.is_err() {
            done.result = more.result;
            break;
        }
    }
    done
}

/// With Kept's own window for progress and questions.
fn ours(job: Job) -> Done {
    let ticket = Arc::new(crate::panel::begin(crate::work::title(&job)));
    let Some((mut done, left)) = crate::copy::fast(&job, Some(&ticket)) else { return crate::work::run_with(job, &ticket) };
    let mut folders: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    left.into_iter().for_each(|(path, folder)| folders.entry(folder).or_default().push(path));
    for (folder, paths) in folders {
        if ticket.stopped() {
            break;
        }
        let more = crate::work::run_with(Job { kind: done.job.kind, window: job.window, paths, folder: folder.clone(), ..Default::default() }, &ticket);
        done.stopped |= more.stopped;
        if same_path(&folder, &done.job.folder) {
            done.made.extend(more.made);
            done.undo.extend(more.undo);
        }
    }
    done
}

/// The way Windows does it, with its own questions and progress. For the tests, where nobody sees a window.
pub fn run_with_windows(job: Job) -> Done {
    let notes = Arc::new(Mutex::new(Notes { asked: job.paths.iter().map(|p| key(p)).collect(), ..Default::default() }));
    let result = work(&job, &notes);
    let mut n = notes.lock().unwrap();
    let (failed, code) = match result {
        Ok(aborted) => (aborted, S_OK),
        Err(e) => (true, e.code()),
    };
    Done { result: code, stopped: n.stopped || failed, made: std::mem::take(&mut n.made), undo: std::mem::take(&mut n.undo), job, ..Default::default() }
}

fn work(job: &Job, notes: &Arc<Mutex<Notes>>) -> Result<bool> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        let sink: IFileOperationProgressSink = Sink { kind: job.kind, notes: notes.clone() }.into();
        let mut flags = FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOFX_SHOWELEVATIONPROMPT;
        let duplicate = job.kind == Kind::Copy && job.paths.first().is_some_and(|p| same_path(parent(p), &job.folder));
        match job.kind {
            Kind::Recycle => flags |= FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING,
            Kind::Destroy => flags = FOFX_SHOWELEVATIONPROMPT, // Windows asks "permanently delete?"
            Kind::NewFolder => flags |= FOF_RENAMEONCOLLISION,
            Kind::Copy if duplicate => flags |= FOF_RENAMEONCOLLISION, // pasting next to the original makes "name - Copy"
            Kind::Undo => flags |= FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING, // undoing a copy never deletes for good
            _ => {}
        }
        if job.quiet {
            flags |= FOF_NO_UI;
        }
        op.SetOperationFlags(flags)?;
        if job.window != Win(0) {
            op.SetOwnerWindow(job.window.hwnd())?;
        }
        let gone = || Error::from_hresult(ERROR_PATH_NOT_FOUND.to_hresult());
        let into = if matches!(job.kind, Kind::Copy | Kind::Move | Kind::NewFolder) { Some(item_at(&job.folder).ok_or_else(gone)?) } else { None };

        let mut planned = 0;
        let mut last = Error::from_hresult(ERROR_FILE_NOT_FOUND.to_hresult());
        let mut plan = |r: Result<()>| match r {
            Ok(()) => planned += 1,
            Err(e) => {
                last = e;
                notes.lock().unwrap().stopped = true;
            }
        };
        for (i, path) in job.paths.iter().enumerate() {
            let Some(item) = item_at(path) else {
                notes.lock().unwrap().stopped = true;
                continue;
            };
            match job.kind {
                Kind::Copy | Kind::Move => {
                    let there = join(&job.folder, leaf(path));
                    if !duplicate && exists(&there) {
                        notes.lock().unwrap().there.insert(key(&there));
                    }
                    let into = into.as_ref().unwrap();
                    plan(if job.kind == Kind::Copy { op.CopyItem(&item, into, None, &sink) } else { op.MoveItem(&item, into, None, &sink) });
                }
                Kind::Recycle | Kind::Destroy => plan(op.DeleteItem(&item, &sink)),
                Kind::Rename => {
                    let there = join(parent(path), &job.names[i]);
                    if !same_path(&there, path) && exists(&there) {
                        notes.lock().unwrap().there.insert(key(&there));
                    }
                    plan(op.RenameItem(&item, &h(&job.names[i]), &sink));
                }
                _ => {}
            }
        }
        if job.kind == Kind::NewFolder {
            // A second word asks for an empty file, not a folder.
            let what = if job.names.len() > 1 { windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL } else { FILE_ATTRIBUTE_DIRECTORY };
            plan(op.NewItem(into.as_ref().unwrap(), what.0, &h(&job.names[0]), None, &sink));
        }
        for step in job.undo.iter().rev() {
            let missing = || Err(Error::from_hresult(ERROR_FILE_NOT_FOUND.to_hresult()));
            plan(match step {
                Step::Rename { path, name } => item_at(path).map_or_else(missing, |i| op.RenameItem(&i, &h(name), &sink)),
                Step::Remove { path } => item_at(path).map_or_else(missing, |i| op.DeleteItem(&i, &sink)),
                Step::MoveBack { path, folder, name } => item_at(path).zip(item_at(folder)).map_or_else(missing, |(i, f)| op.MoveItem(&i, &f, &h(name), &sink)),
                Step::Restore { bin, folder, name } => {
                    SHCreateItemFromIDList::<IShellItem>(bin.0 as *const ITEMIDLIST).ok().zip(item_at(folder)).map_or_else(missing, |(i, f)| op.MoveItem(&i, &f, &h(name), &sink))
                }
            });
        }
        if planned == 0 {
            return Err(last);
        }
        op.PerformOperations()?;
        Ok(op.GetAnyOperationsAborted().is_ok_and(|b| b.as_bool()))
    }
}

/// Never over a file that is there: each result gets a name that is free.
fn convert(job: Job) -> Done {
    use crate::convert;
    let mut done = Done::default();
    let kind = job.names.first().cloned().unwrap_or_default();
    let mut bad = Vec::new();
    if kind == ".pdf" {
        let first = &job.paths[0];
        let to = free_name(parent(first), if job.paths.len() == 1 { stem(leaf(first)) } else { tr("Pictures") }, ".pdf");
        match convert::pdf(&job.paths, &to, || true) {
            Ok(unread) => {
                bad = unread;
                done.made.push(to);
            }
            Err(e) => done.result = e.code(),
        }
    } else {
        for path in &job.paths {
            let to = free_name(parent(path), stem(leaf(path)), &kind);
            match convert::picture(path, &to) {
                Ok(()) => done.made.push(to),
                Err(_) => bad.push(path.clone()),
            }
        }
    }
    done.made.retain(|p| exists(p));
    done.undo = done.made.iter().map(|path| Step::Remove { path: path.clone() }).collect();
    done.stopped = !bad.is_empty();
    done.note = match (&bad[..], done.made.len()) {
        ([], 1) => trf("Made {}", &[leaf(&done.made[0])]),
        ([], n) => trf("Made {} pictures", &[&n.to_string()]),
        ([one], _) => trf("{} could not be read as a picture", &[leaf(one)]),
        (many, _) => trf("{} files could not be read as pictures", &[&many.len().to_string()]),
    };
    done.job = job;
    done
}

fn sound(job: Job) -> Done {
    let mut done = Done::default();
    let mut bad = Vec::new();
    let work = crate::copy::begin(job.paths.len(), tr("Saving the sound"));
    for path in &job.paths {
        let to = free_name(parent(path), stem(leaf(path)), ".m4a");
        match crate::sound::save(path, &to, || work.going()) {
            Ok(()) => done.made.push(to),
            Err(_) if !work.going() => break, // stopped by the person: nothing is wrong with the file
            Err(_) => bad.push(path.clone()),
        }
        if !work.step() {
            break;
        }
    }
    done.undo = done.made.iter().map(|path| Step::Remove { path: path.clone() }).collect();
    done.stopped = !bad.is_empty() || !work.going();
    done.note = match (&bad[..], done.made.len()) {
        _ if !work.going() => tr("Stopped").into(),
        ([], 1) => trf("Made {}", &[leaf(&done.made[0])]),
        ([], n) => trf("Made {} sound files", &[&n.to_string()]),
        ([one], _) => trf("Windows could not read the sound of {}", &[leaf(one)]),
        (many, _) => trf("Windows could not read the sound of {} files", &[&many.len().to_string()]),
    };
    done.job = job;
    done
}

fn pack(job: Job) -> Done {
    use crate::archive;
    let mut done = Done::default();
    let mut said = String::new();
    let stopped = |e: &std::io::Error| e.kind() == std::io::ErrorKind::Interrupted;
    if job.kind == Kind::Pack {
        let kind = job.names.first().cloned().unwrap_or_default();
        let first = &job.paths[0];
        let name = if job.paths.len() == 1 { if is_folder(first) { leaf(first) } else { stem(leaf(first)) } } else { leaf(parent(first)) };
        let to = free_name(parent(first), if name.is_empty() || name.ends_with(':') { "Archive" } else { name }, &kind);
        let work = crate::copy::begin(archive::count_files(&job.paths), tr("Packing"));
        let result = if kind == ".7z" { archive::seven(&job.paths, &to, || work.step()) } else { archive::zip(&job.paths, &to, || work.step()) };
        match result {
            Ok(()) => {
                done.note = trf("Made {}", &[leaf(&to)]);
                done.made.push(to);
            }
            Err(e) => {
                done.stopped = true;
                said = if stopped(&e) { tr("Stopped, nothing was made").into() } else { trf("Could not pack: {}", &[&fault(&e)]) };
            }
        }
    } else {
        for path in &job.paths {
            let name = stem(leaf(path));
            let to = free_name(parent(path), if extension(name) == ".tar" { stem(name) } else { name }, "");
            let work = crate::copy::begin(archive::count_in(path), tr("Unpacking"));
            let zip = matches!(extension(path).as_str(), ".zip" | ".7z");
            match archive::unpack(path, &to, || if zip { work.step() } else { work.going() }) {
                Ok(()) => done.made.push(to),
                Err(e) => {
                    done.stopped = true;
                    if stopped(&e) {
                        said = tr("Stopped, nothing was unpacked").into();
                        break;
                    }
                    // One that is damaged does not keep the others from being unpacked.
                    said = format!("{}: {}", leaf(path), fault(&e));
                }
            }
        }
        if said.is_empty() {
            done.note = if done.made.len() == 1 { trf("Unpacked into {}", &[leaf(&done.made[0])]) } else { trf("Unpacked {} files", &[&done.made.len().to_string()]) };
        }
    }
    if !said.is_empty() {
        done.note = said;
    }
    done.undo = done.made.iter().map(|path| Step::Remove { path: path.clone() }).collect();
    done.job = job;
    done
}

fn download(job: Job) -> Done {
    let mut done = Done::default();
    let work = crate::copy::begin(1000, tr("Downloading"));
    let address = job.names.first().cloned().unwrap_or_default();
    match crate::download::fetch(&address, &job.folder, |got, all| if all > 0 { work.at((got * 1000 / all) as usize) } else { work.going() }) {
        Ok(path) => {
            done.note = trf("Downloaded {}", &[leaf(&path)]);
            done.made.push(path);
        }
        Err(e) => {
            done.stopped = true;
            done.note = if e.kind() == std::io::ErrorKind::Interrupted { tr("Stopped, nothing was downloaded").into() } else { trf("Could not download: {}", &[&fault(&e)]) };
        }
    }
    done.undo = done.made.iter().map(|path| Step::Remove { path: path.clone() }).collect();
    done.job = job;
    done
}

/// Changes on a server or a phone. None of them can be taken back with Ctrl+Z.
fn elsewhere(job: Job) -> Done {
    use crate::{device, ftp};
    let mut done = Done::default();
    let server = ftp::is(if job.folder.is_empty() { job.paths.first().map_or("", |p| p) } else { &job.folder });
    let name = job.names.first().cloned().unwrap_or_default();
    let count = job.paths.len().to_string();
    let result = match job.kind {
        // Between two places that are both not on this PC there is no way: over a folder here.
        Kind::Copy | Kind::Move if job.paths.iter().any(|p| beyond(p)) => Err(std::io::Error::other(tr("copy it to this PC first"))),
        Kind::Copy | Kind::Move => {
            let work = crate::copy::begin(if server { crate::archive::count_files(&job.paths) } else { job.paths.len() }, tr("Copying"));
            if server { ftp::put(&job.paths, &job.folder, || work.step()) } else { device::take(&job.paths, &job.folder, || work.step()).map(|_| Vec::new()) }.inspect(|_| done.note = trf("Copied: {}", &[&count]))
        }
        Kind::NewFolder => if server { ftp::new_folder(&job.folder, &name).map(|p| vec![p]) } else { device::new_folder(&job.folder, &name).map(|_| Vec::new()) },
        Kind::Rename => if server { ftp::rename(&job.paths[0], &name).map(|p| vec![p]) } else { device::rename(&job.paths[0], &name).map(|_| Vec::new()) },
        Kind::Recycle | Kind::Destroy => {
            let work = crate::copy::begin(job.paths.len(), tr("Deleting"));
            if server { ftp::remove(&job.paths, || work.step()) } else { device::remove(&job.paths) }.map(|_| Vec::new()).inspect(|_| done.note = trf("Deleted: {}", &[&count]))
        }
        _ => Err(std::io::Error::from(std::io::ErrorKind::Unsupported)),
    };
    match result {
        Ok(made) => done.made = made,
        Err(e) => {
            done.stopped = true;
            done.note = match e.kind() {
                std::io::ErrorKind::Interrupted => tr("Stopped").into(),
                std::io::ErrorKind::AlreadyExists => tr("There is already something with that name").into(),
                _ => format!("{}: {}", tr("That did not work"), fault(&e)),
            };
        }
    }
    done.job = job;
    done
}

/// Out of a ZIP that is open like a folder. All paths are in the same ZIP.
fn take(job: Job) -> Done {
    use crate::archive;
    let mut done = Done::default();
    if job.paths.first().is_some_and(|p| crate::ftp::is(p)) {
        let work = crate::copy::begin(job.paths.len(), tr("Downloading"));
        match std::fs::create_dir_all(&job.folder).and_then(|_| crate::ftp::take(&job.paths, &job.folder, || work.step())) {
            Ok(made) => done.made = made,
            Err(e) => {
                done.stopped = true;
                done.note = if e.kind() == std::io::ErrorKind::Interrupted { tr("Stopped").into() } else { format!("{}: {}", leaf(&job.paths[0]), fault(&e)) };
            }
        }
        done.job = job;
        return done;
    }
    if job.paths.first().is_some_and(|p| crate::device::is(p)) {
        let work = crate::copy::begin(job.paths.len(), tr("Copying"));
        match std::fs::create_dir_all(&job.folder).and_then(|_| crate::device::take(&job.paths, &job.folder, || work.step())) {
            Ok(made) => done.made = made,
            Err(e) => {
                done.stopped = true;
                done.note = if e.kind() == std::io::ErrorKind::Interrupted { tr("Stopped").into() } else { format!("{}: {}", leaf(&job.paths[0]), fault(&e)) };
            }
        }
        done.job = job;
        return done;
    }
    let places: Vec<(String, String)> = job.paths.iter().filter_map(|p| archive::inside(p)).collect();
    if let Some((zip, _)) = places.first().cloned() {
        let wanted: Vec<String> = places.into_iter().filter(|(z, w)| *z == zip && !w.is_empty()).map(|(_, w)| w).collect();
        let work = crate::copy::begin(archive::count_taken(&zip, &wanted), tr("Unpacking"));
        match std::fs::create_dir_all(&job.folder).and_then(|_| archive::take(&zip, &wanted, &job.folder, || work.step())) {
            Ok(made) => done.made = made,
            Err(e) => {
                done.stopped = true;
                done.note = if e.kind() == std::io::ErrorKind::Interrupted { tr("Stopped").into() } else { format!("{}: {}", leaf(&zip), fault(&e)) };
            }
        }
    }
    done.job = job;
    done
}

static RUNNING: AtomicUsize = AtomicUsize::new(0);

pub fn running() -> usize {
    RUNNING.load(Ordering::Relaxed)
}

/// What was started and has not yet been written down as done.
static OPEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Ctrl+Z (true) and Ctrl+Y (false) that came while a job was still running, each with that job.
static WISHES: Mutex<Vec<(u64, bool)>> = Mutex::new(Vec::new());

/// The last thing that was started is still running, so there is nothing yet to take back: Ctrl+Z must wait for it and must
/// not take back an older step somewhere else. Answers whether it waits.
pub fn wish(back: bool) -> bool {
    let last = TURN.load(Ordering::Relaxed);
    let waits = OPEN.lock().unwrap().contains(&last);
    if waits {
        WISHES.lock().unwrap().push((last, back));
    }
    waits
}

/// The job is written down. Answers what was asked for while it ran.
pub fn ended(turn: u64) -> Vec<bool> {
    OPEN.lock().unwrap().retain(|&t| t != turn);
    let mut wishes = WISHES.lock().unwrap();
    let mine = wishes.iter().filter(|w| w.0 == turn).map(|w| w.1).collect();
    wishes.retain(|w| w.0 != turn);
    mine
}

/// In the background, answers with `message` and a `Done`.
pub fn start(mut job: Job, message: u32) {
    job.turn = 0;
    if !matches!(job.kind, Kind::Destroy | Kind::Take) {
        job.turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
        OPEN.lock().unwrap().push(job.turn);
    }
    RUNNING.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(move || {
        unsafe { _ = OleInitialize(None) }
        let window = job.window;
        let done = run(job);
        RUNNING.fetch_sub(1, Ordering::Relaxed);
        window.send(message, 0, done);
        unsafe { OleUninitialize() }
    });
}
