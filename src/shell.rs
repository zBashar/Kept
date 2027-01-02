//! The parts of Windows that other programs plug into: the clipboard, the right-click menu, opening files.
use crate::base::*;
use crate::entries::{self, About, Entry};
use crate::words::{tr, trf};
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_LBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub fn items(paths: &[String]) -> Option<IShellItemArray> {
    unsafe {
        let ids: Vec<*const ITEMIDLIST> = paths
            .iter()
            .filter_map(|p| {
                if crate::device::is(p) {
                    return crate::device::item(p).and_then(|i| SHGetIDListFromObject(&i)).ok().map(|id| id as *const _);
                }
                let mut id = std::ptr::null_mut();
                SHParseDisplayName(&h(p), None, &mut id, 0, None).ok().map(|_| id as *const _)
            })
            .collect();
        // One that is there but that Windows cannot take is not left out silently: then none are taken.
        let all = ids.len() == paths.len() || !paths.iter().any(|p| exists(p) && SHParseDisplayName(&h(p), None, &mut std::ptr::null_mut(), 0, None).is_err());
        let array = if !all || ids.is_empty() { None } else { SHCreateShellItemArrayFromIDLists(&ids).ok() };
        ids.iter().for_each(|&id| CoTaskMemFree(Some(id as *const _)));
        array
    }
}

pub fn data_for(paths: &[String]) -> Option<IDataObject> {
    unsafe { items(paths)?.BindToHandler(None, &BHID_DataObject).ok() }
}

fn format(kind: u16) -> FORMATETC {
    FORMATETC { cfFormat: kind, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

pub fn paths_from(data: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut medium) = data.GetData(&format(CF_HDROP.0)) else { return Vec::new() };
        let drop = HDROP(medium.u.hGlobal.0);
        let paths = (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                DragQueryFileW(drop, i, Some(&mut name));
                text(&name)
            })
            .filter(|p| !p.is_empty())
            .collect();
        ReleaseStgMedium(&mut medium);
        paths
    }
}

fn effect_format() -> u16 {
    unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) as u16 }
}

thread_local!(static OURS: RefCell<Option<IDataObject>> = const { RefCell::new(None) });

/// What was cut or copied here is still what would be pasted.
pub fn clipboard_is_ours() -> bool {
    // The one of the windows crate takes "no" (S_FALSE) for a yes.
    windows_core::link!("ole32.dll" "system" fn OleIsCurrentClipboard(data: *mut core::ffi::c_void) -> HRESULT);
    OURS.with_borrow(|o| o.as_ref().is_some_and(|d| unsafe { OleIsCurrentClipboard(d.as_raw()) } == S_OK))
}

/// A new empty folder for files that are only needed for a moment. Old ones are cleared when Kept starts.
pub fn fresh_temp() -> String {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    std::env::temp_dir().join("Kept").join(format!("{stamp}-{n}")).to_string_lossy().into_owned()
}

/// Clears what `fresh_temp` left more than a day ago.
pub fn clear_temp() {
    std::thread::spawn(|| {
        let Ok(all) = std::fs::read_dir(std::env::temp_dir().join("Kept")) else { return };
        for one in all.flatten() {
            let old = one.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 7 * 86_400);
            if old {
                _ = std::fs::remove_dir_all(one.path());
            }
        }
    });
}

pub fn put_files(paths: &[String], cut: bool) -> bool {
    let Some(data) = data_for(paths) else { return false };
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, 4) else { return false };
        let p = GlobalLock(memory) as *mut u32;
        *p = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
        _ = GlobalUnlock(memory);
        let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: memory }, ..Default::default() };
        if data.SetData(&format(effect_format()), &medium, true).is_err() {
            _ = GlobalFree(Some(memory));
            if cut {
                return false; // it would be pasted as a copy, which is not what was asked
            }
        }
        if OleSetClipboard(&data).is_err() {
            return false;
        }
    }
    OURS.with_borrow_mut(|o| *o = Some(data));
    true
}

pub fn clipboard_has_files() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() }
}

/// The files on the clipboard, and whether they were cut.
pub fn clipboard_files() -> Option<(IDataObject, Vec<String>, bool)> {
    unsafe {
        let data = OleGetClipboard().ok()?;
        let paths = paths_from(&data);
        let mut cut = false;
        if let Ok(mut medium) = data.GetData(&format(effect_format())) {
            let p = GlobalLock(medium.u.hGlobal) as *const u32;
            if !p.is_null() {
                cut = *p & DROPEFFECT_MOVE.0 != 0 && *p & DROPEFFECT_COPY.0 == 0;
                _ = GlobalUnlock(medium.u.hGlobal);
            }
            ReleaseStgMedium(&mut medium);
        }
        Some((data, paths, cut))
    }
}

pub fn put_text(value: &str) -> bool {
    unsafe {
        if !(0..10).any(|n| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(5 * n)); false }) {
            return false;
        }
        _ = EmptyClipboard();
        let units = wide(value);
        let mut ok = false;
        if let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
            let p = GlobalLock(memory) as *mut u16;
            std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
            _ = GlobalUnlock(memory);
            ok = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0))).is_ok();
            if !ok {
                _ = GlobalFree(Some(memory));
            }
        }
        _ = CloseClipboard();
        ok
    }
}

pub fn clipboard_text() -> String {
    unsafe {
        // Another program may be looking into it for a moment, such as Windows' own history of what was copied.
        if !(0..10).any(|n| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(5 * n)); false }) {
            return String::new();
        }
        let mut out = String::new();
        if let Ok(memory) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            let memory = HGLOBAL(memory.0);
            let p = GlobalLock(memory) as *const u16;
            if !p.is_null() {
                out = text(std::slice::from_raw_parts(p, GlobalSize(memory) / 2));
                _ = GlobalUnlock(memory);
            }
        }
        _ = CloseClipboard();
        out
    }
}

// ---------------------------------------------------------------- opening

pub fn open_with(window: Option<HWND>, verb: Option<&str>, file: &str, arguments: &str, folder: &str) -> bool {
    let (verb, file, arguments, folder) = (verb.map(h), h(file), h(arguments), h(folder));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_ASYNCOK | SEE_MASK_FLAG_LOG_USAGE | SEE_MASK_FLAG_NO_UI & if window.is_some() { 0 } else { u32::MAX },
        hwnd: window.unwrap_or_default(),
        lpVerb: verb.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: if arguments.is_empty() { PCWSTR::null() } else { PCWSTR(arguments.as_ptr()) },
        lpDirectory: if folder.is_empty() { PCWSTR::null() } else { PCWSTR(folder.as_ptr()) },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info).is_ok() }
}

pub fn open_file(window: HWND, path: &str) {
    open_with(Some(window), None, path, "", parent(path));
}

/// What is known about files, in Kept's own window. Drives, and what is not on this PC, Windows knows best.
pub fn properties(window: HWND, paths: &[String]) {
    use std::os::windows::fs::MetadataExt;
    let plain = !paths.is_empty() && paths.iter().all(|p| p.len() > 3 && !beyond(p) && !p.starts_with("::") && !p.starts_with("shell:") && attributes(p).is_some());
    if !plain {
        return all_properties(window, paths);
    }
    let first = &paths[0];
    let about = std::fs::symlink_metadata(long(first).to_string_lossy()).ok();
    let day = |t: u64| if t == 0 { String::new() } else { date_text(t) };
    let mut facts = vec![(tr("Size").to_string(), tr("Counting\u{2026}").to_string())];
    let title = if paths.len() == 1 {
        facts.insert(0, (tr("Type").into(), crate::files::type_name(leaf(first), is_folder(first)).into()));
        facts.push((tr("Folder").into(), if crate::words::arabic() { format!("\u{200E}{}", parent(first)) } else { parent(first).into() }));
        if let Some(m) = about {
            facts.push((tr("Created").into(), day(m.creation_time())));
            facts.push((tr("Modified").into(), day(m.last_write_time())));
            let marks: Vec<&str> = [(1, "Read-only"), (2, "Hidden"), (4, "Part of Windows")].iter().filter(|b| m.file_attributes() & b.0 != 0).map(|b| tr(b.1)).collect();
            if !marks.is_empty() {
                facts.push((tr("Marks").into(), marks.join(if crate::words::arabic() { "\u{060C} " } else { ", " })));
            }
        }
        leaf(first).to_string()
    } else {
        facts.push((tr("Folder").into(), parent(first).into()));
        trf("{} items", &[&count_text(paths.len())])
    };
    let at = facts.iter().position(|f| f.0 == tr("Size")).unwrap_or(0);
    let question = crate::panel::Question { title, facts, buttons: vec![tr("Close").into(), tr("All details in Windows").into()], ..Default::default() };
    let (home, all) = (Win::of(window), paths.to_vec());
    let id = crate::panel::ask_then(question, move |button, _| {
        if button == 1 {
            all_properties(home.hwnd(), &all);
        }
    });
    let paths = paths.to_vec();
    std::thread::spawn(move || {
        let (mut bytes, mut files, mut folders, mut said) = (0u64, 0usize, 0usize, ticks());
        let mut left: Vec<String> = Vec::new();
        for p in &paths {
            if is_folder(p) {
                folders += 1;
                left.push(p.clone());
            } else {
                files += 1;
                bytes += std::fs::symlink_metadata(long(p).to_string_lossy()).map_or(0, |m| m.len());
            }
        }
        let whole = left.is_empty();
        let words = |bytes: u64, files: usize, folders: usize| {
            let size = if bytes < 1024 { size_text(bytes) } else { trf("{} ({} bytes)", &[&size_text(bytes), &count_text(bytes as usize)]) };
            if whole { size } else { format!("{size}\n{}", trf("Files: {}, folders: {}", &[&count_text(files), &count_text(folders)])) }
        };
        // The folder itself is not one of those in it.
        folders = folders.saturating_sub((paths.len() == 1) as usize);
        let whole = crate::files::weigh(left, |b, f, d| {
            if ticks() - said > 200 {
                said = ticks();
                return crate::panel::learn(id, at, words(bytes + b, files + f, folders + d));
            }
            true
        });
        if let Some((b, f, d)) = whole {
            crate::panel::learn(id, at, words(bytes + b, files + f, folders + d));
        }
    });
}

/// The window of Windows itself, with everything other programs add to it.
fn all_properties(window: HWND, paths: &[String]) {
    unsafe {
        match paths {
            [one] => _ = SHObjectProperties(Some(window), SHOP_FILEPATH, &h(one), None),
            _ => {
                if let Some(data) = data_for(paths) {
                    _ = SHMultiFileProperties(&data, 0);
                }
            }
        }
    }
}

/// "c:\windows" becomes "C:\Windows", the way it is really written.
fn written(path: &str) -> String {
    let mut out = String::new();
    let drive = path.len() > 2 && path.as_bytes()[1] == b':';
    if !drive {
        return path.into();
    }
    out.push_str(&path[..3].to_uppercase());
    for part in path[3..].split('\\').filter(|p| !p.is_empty()) {
        let whole = join(&out, part);
        let mut found = WIN32_FIND_DATAW::default();
        let name = unsafe {
            FindFirstFileW(&long(&whole), &mut found).map(|f| {
                _ = FindClose(f);
                text(&found.cFileName)
            })
        };
        out = join(&out, name.as_deref().unwrap_or(part));
    }
    out
}

fn full(path: &str) -> String {
    let mut out = [0u16; 4096];
    let n = unsafe { GetFullPathNameW(&h(path), Some(&mut out), None) } as usize;
    if n == 0 || n >= out.len() { path.into() } else { String::from_utf16_lossy(&out[..n]) }
}

/// What someone typed in the address bar, or another program asked for. None if nothing is there.
pub fn resolve(typed: &str, current: &str) -> Option<String> {
    let typed = typed.trim_matches([' ', '"']);
    if typed.is_empty() {
        return None;
    }
    let mut out = [0u16; 4096];
    let n = unsafe { ExpandEnvironmentStringsW(&h(typed), Some(&mut out)) } as usize;
    let mut path = if n > 0 && n <= out.len() { text(&out) } else { typed.into() };
    if let Some(rest) = path.strip_prefix("file:///") {
        path = crate::share::plain(rest);
    } else if let Some(rest) = path.strip_prefix("file://") {
        path = format!("\\\\{}", crate::share::plain(rest)); // on another computer
    }
    path = path.replace('/', "\\");
    if path.len() == 2 && path.ends_with(':') {
        path.push('\\');
    }
    let whole = path.starts_with("\\\\") || (path.len() > 2 && path.as_bytes()[1] == b':');
    if !whole && !current.is_empty() && !path.starts_with("::") {
        let below = if path.starts_with('\\') { current.get(..2)?.to_string() + &path } else { join(current, &path) };
        let below = full(&below);
        if exists(&below) {
            return Some(written(&below));
        }
    }
    if whole {
        let mut p = full(&path);
        while p.len() > 3 && p.ends_with('\\') {
            p.pop();
        }
        return exists(&p).then(|| written(&p));
    }
    // Names such as "shell:startup" or "Downloads"
    unsafe {
        let mut id = std::ptr::null_mut();
        SHParseDisplayName(&h(&path), None, &mut id, 0, None).ok()?;
        let mut found = [0u16; 260];
        let ok = SHGetPathFromIDListW(id, &mut found).as_bool();
        CoTaskMemFree(Some(id as *const _));
        (ok && found[0] != 0).then(|| text(&found))
    }
}

/// Where a shortcut leads, and whether that is a folder. Only what is written in it: nothing is looked for.
pub fn link_words(path: &str) -> Option<(String, bool)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&h(path), STGM_READ).ok()?;
        let (mut target, mut about) = ([0u16; 1024], windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW::default());
        link.GetPath(&mut target, &mut about, 0).ok()?;
        Some((text(&target), about.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0)).filter(|t| !t.0.is_empty())
    }
}

/// The folder a shortcut points to.
pub fn link_target(path: &str) -> Option<String> {
    if extension(path) != ".lnk" {
        return None;
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&h(path), STGM_READ).ok()?;
        let mut target = [0u16; 1024];
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        Some(text(&target)).filter(|t| is_folder(t))
    }
}

pub(crate) fn folder_object(path: &str) -> Option<IShellFolder> {
    unsafe { crate::jobs::item_at(path)?.BindToHandler(None, &BHID_SFObject).ok() }
}

/// For things that are not plain files, such as an attachment out of a mail.
pub fn drop_with_windows(window: HWND, data: &IDataObject, folder: &str) -> bool {
    unsafe {
        let Some(target) = folder_object(folder).and_then(|f| f.CreateViewObject::<IDropTarget>(window).ok()) else { return false };
        let mut effect = DROPEFFECT_COPY;
        let at = POINTL::default();
        if target.DragEnter(data, MK_LBUTTON, at, &mut effect).is_err() || effect == DROPEFFECT_NONE {
            _ = target.DragLeave();
            return false;
        }
        effect = DROPEFFECT_COPY;
        target.Drop(data, MK_LBUTTON, at, &mut effect).is_ok() && effect != DROPEFFECT_NONE
    }
}

// ---------------------------------------------------------------- the menus

pub enum Choice {
    Nothing,
    /// One of the lines that were added.
    Ours(u32),
    /// Something that is done here, so that it can be undone here.
    Verb(String),
}

/// A line of a menu. No text: a dividing line.
#[derive(Clone, Default)]
pub struct Line {
    pub id: u32,
    pub text: String,
    pub checked: bool,
    pub off: bool,
    /// What a double click does.
    pub strong: bool,
    pub below: Vec<Line>,
    /// The name of one of our tools, whose logo stands in front.
    pub logo: String,
    /// A colour the line stands for.
    pub dot: Option<u32>,
}
pub fn line(id: u32, text: &str) -> Line {
    Line { id, text: text.into(), ..Default::default() }
}
pub fn check(id: u32, text: &str, checked: bool) -> Line {
    Line { id, text: text.into(), checked, ..Default::default() }
}
pub fn gap() -> Line {
    Line::default()
}
impl Line {
    pub fn when(mut self, on: bool) -> Line {
        self.off = !on;
        self
    }
    pub fn dot(mut self, color: u32) -> Line {
        self.dot = Some(color);
        self
    }
}

/// The menus that Windows itself shows over Kept, such as the one of a text field, are dark when Kept is dark and
/// light when it is light, whatever Windows itself is set to. Windows keeps this door without a
/// name: numbers 135 and 136 of uxtheme.dll, there since Windows 10 of 2019. Where they are missing, nothing happens.
pub fn menus_dark(dark: bool) {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let Ok(theme) = LoadLibraryW(windows::core::w!("uxtheme.dll")) else { return };
        let (Some(mode), Some(flush)) = (GetProcAddress(theme, windows::core::PCSTR(135 as *const u8)), GetProcAddress(theme, windows::core::PCSTR(136 as *const u8))) else { return };
        let mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        mode(if dark { 2 } else { 3 });
        flush();
    }
}

/// Shows a menu and answers with the line that was chosen, 0 for none.
pub fn popup(window: HWND, lines: &[Line], at: POINT) -> u32 {
    crate::menu::track(window, lines.iter().map(Entry::of).collect(), at, None)
}

/// The right-click menu of files, or of a folder: our own lines, and below them everything Windows and other programs
/// offer.
pub fn context_menu(window: HWND, at: POINT, folder: &str, paths: &[String], extras: &[Line]) -> Choice {
    let about = About { folder: folder.into(), paths: paths.to_vec() };
    let id = crate::menu::track(window, extras.iter().map(Entry::of).collect(), at, Some(about));
    if id == 0 {
        return Choice::Nothing;
    }
    if id < entries::FIRST {
        return Choice::Ours(id);
    }
    let verb = entries::verb(id);
    if ["rename", "delete", "cut", "copy", "paste", "open", "properties", "undo", "redo"].contains(&verb.as_str()) {
        return Choice::Verb(verb);
    }
    entries::carry_out(id, window, folder, at);
    Choice::Nothing
}
