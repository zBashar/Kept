//! The parts of Windows that other programs plug into: the clipboard, the right-click menu, opening files.
use crate::base::*;
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_LBUTTON};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub fn items(paths: &[String]) -> Option<IShellItemArray> {
    unsafe {
        let ids: Vec<*const ITEMIDLIST> = paths
            .iter()
            .filter_map(|p| {
                let mut id = std::ptr::null_mut();
                SHParseDisplayName(&h(p), None, &mut id, 0, None).ok().map(|_| id as *const _)
            })
            .collect();
        let array = if ids.is_empty() { None } else { SHCreateShellItemArrayFromIDLists(&ids).ok() };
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
        if OpenClipboard(None).is_err() {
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
        if OpenClipboard(None).is_err() {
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

pub fn properties(window: HWND, paths: &[String]) {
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
        path = rest.replace("%20", " ");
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

fn folder_object(path: &str) -> Option<IShellFolder> {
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

// ---------------------------------------------------------------- the right-click menu

// Only while a menu is showing: its submenus are drawn and filled through messages.
thread_local!(static OPEN: RefCell<Option<IContextMenu>> = const { RefCell::new(None) });

pub fn menu_message(message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if !matches!(message, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        return None;
    }
    let menu = OPEN.with_borrow(|m| m.clone())?;
    unsafe {
        if let Ok(m) = menu.cast::<IContextMenu3>() {
            let mut result = LRESULT(0);
            return m.HandleMenuMsg2(message, w, l, Some(&mut result)).ok().map(|_| result);
        }
        if message != WM_MENUCHAR
            && let Ok(m) = menu.cast::<IContextMenu2>()
        {
            return m.HandleMenuMsg(message, w, l).ok().map(|_| LRESULT(if message == WM_INITMENUPOPUP { 0 } else { 1 }));
        }
    }
    None
}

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
    pub below: Vec<Line>,
    /// The name of one of our tools, whose logo stands in front.
    pub logo: String,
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
}

pub fn build(lines: &[Line]) -> HMENU {
    unsafe {
        let menu = CreatePopupMenu().unwrap_or_default();
        for l in lines {
            let mut flags = MF_STRING;
            if l.checked {
                flags |= MF_CHECKED;
            }
            if l.off {
                flags |= MF_GRAYED;
            }
            if l.text.is_empty() {
                _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            } else if l.below.is_empty() {
                _ = AppendMenuW(menu, flags, l.id as usize, &h(&l.text.replace('&', "&&")));
            } else {
                _ = AppendMenuW(menu, flags | MF_POPUP, build(&l.below).0 as usize, &h(&l.text));
            }
            if !l.logo.is_empty()
                && let Some(bitmap) = crate::logos::for_menu(&l.logo)
            {
                let about = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_BITMAP, hbmpItem: bitmap, ..Default::default() };
                _ = SetMenuItemInfoW(menu, GetMenuItemCount(Some(menu)) as u32 - 1, true, &about);
            }
        }
        menu
    }
}

/// The menus of Windows (ours are built from them, and the right-click menu of files is Windows' own) are dark when
/// Kept is dark and light when it is light, whatever Windows itself is set to. Windows keeps this door without a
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

pub fn popup(window: HWND, lines: &[Line], at: POINT) -> u32 {
    unsafe {
        let menu = build(lines);
        let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0 | if crate::words::arabic() { (TPM_LAYOUTRTL | TPM_RIGHTALIGN).0 } else { 0 }, at.x, at.y, window, None);
        _ = DestroyMenu(menu);
        id.0 as u32
    }
}

const FIRST: u32 = 5000;

/// The right-click menu of Windows, with everything other programs add to it, below the lines of our own.
pub fn context_menu(window: HWND, at: POINT, folder: &str, paths: &[String], extras: &[Line]) -> Choice {
    unsafe {
        let theirs: Option<IContextMenu> =
            if paths.is_empty() { folder_object(folder).and_then(|f| f.CreateViewObject(window).ok()) } else { items(paths).and_then(|i| i.BindToHandler(None, &BHID_SFUIObject).ok()) };
        let menu = build(extras);
        if let Some(theirs) = &theirs {
            if !extras.is_empty() {
                _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            let mut flags = CMF_NORMAL;
            if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                flags |= CMF_EXTENDEDVERBS;
            }
            if !paths.is_empty() {
                flags |= CMF_CANRENAME | CMF_ITEMMENU;
            }
            _ = theirs.QueryContextMenu(menu, GetMenuItemCount(Some(menu)) as u32, FIRST, 0x7FFF, flags);
        }
        OPEN.with_borrow_mut(|o| *o = theirs.clone());
        _ = SetForegroundWindow(window);
        let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0 | if crate::words::arabic() { (TPM_LAYOUTRTL | TPM_RIGHTALIGN).0 } else { 0 }, at.x, at.y, window, None).0 as u32;
        let mut choice = if id > 0 && id < FIRST { Choice::Ours(id) } else { Choice::Nothing };
        if id >= FIRST
            && let Some(theirs) = theirs
        {
            let mut name = [0u16; 128];
            let known = theirs.GetCommandString((id - FIRST) as usize, GCS_VERBW, None, PSTR(name.as_mut_ptr() as *mut u8), 128).is_ok();
            let verb = if known { text(&name).to_lowercase() } else { String::new() };
            if ["rename", "delete", "cut", "copy", "paste", "open", "properties", "undo", "redo"].contains(&verb.as_str()) {
                choice = Choice::Verb(verb);
            } else {
                let place = h(folder);
                let mut call = CMINVOKECOMMANDINFOEX {
                    cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                    fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE | SEE_MASK_ASYNCOK,
                    hwnd: window,
                    lpVerb: PCSTR((id - FIRST) as usize as *const u8),
                    lpVerbW: PCWSTR((id - FIRST) as usize as *const u16),
                    lpDirectoryW: PCWSTR(place.as_ptr()),
                    nShow: SW_SHOWNORMAL.0,
                    ptInvoke: at,
                    ..Default::default()
                };
                if GetKeyState(VK_CONTROL.0 as i32) < 0 {
                    call.fMask |= CMIC_MASK_CONTROL_DOWN;
                }
                if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                    call.fMask |= CMIC_MASK_SHIFT_DOWN;
                }
                _ = theirs.InvokeCommand(&call as *const _ as *const CMINVOKECOMMANDINFO);
            }
        }
        OPEN.with_borrow_mut(|o| *o = None);
        _ = DestroyMenu(menu);
        choice
    }
}
