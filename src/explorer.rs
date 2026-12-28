//! Kept in place of File Explorer. The switch itself is in switch.rs. This also looks after what does not go through it:
//! programs that say "show in folder" open a window of File Explorer directly, so its folder is taken over and it is closed.
use crate::app::{Request, WM_OPEN, app};
use crate::base::*;
use crate::settings::folder;
pub use crate::switch;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// The small program that Windows starts for a folder. It passes the folder on, or opens File Explorer when Kept can't.
static OPENER: &[u8] = include_bytes!(env!("KEPT_OPENER"));

pub fn is_on() -> bool {
    switch::program().is_some()
}

pub fn turn_on() -> bool {
    if !write_down() {
        return false;
    }
    watch();
    true
}

/// What Windows is told, without the watching that only a running Kept can do.
fn write_down() -> bool {
    let opener = join(&folder(), "opener.exe");
    if OPENER.is_empty() {
        return false;
    }
    _ = std::fs::create_dir_all(folder());
    if std::fs::read(&opener).ok().as_deref() != Some(OPENER) && std::fs::write(&opener, OPENER).is_err() && !exists(&opener) {
        return false;
    }
    switch::on(own_path(), &opener)
}

/// `Kept.exe --default on|off`, as an installer runs it for its box: the switch for this person, without a window,
/// done within a moment and the same however often it is asked. A Kept that is running does it itself, so that what
/// it has in mind and what is written down stay one thing.
pub fn by_installer(on: bool) {
    unsafe {
        if let Ok(home) = FindWindowW(crate::app::HOME, None) {
            let mut answer = 0usize;
            let sent = SendMessageTimeoutW(home, crate::app::WM_DEFAULT, WPARAM(on as usize), LPARAM(0), SMTO_ABORTIFHUNG, 8000, Some(&mut answer));
            if sent.0 != 0 && answer == 1 {
                return;
            }
        }
    }
    let mut settings = crate::settings::Settings::load();
    if on { write_down() } else { turn_off() };
    decided(&mut settings, on);
    settings.save();
    let dialogs = if settings.dialogs_chosen { settings.dialogs } else { is_on() };
    switch::start_with_windows("KeptReady", dialogs.then(|| format!("\"{}\" --wait", own_path())).as_deref());
    crate::start::sync(&settings);
}

/// The settings after someone has said yes or no to Kept in place of File Explorer: the first start asks no more.
pub fn decided(settings: &mut crate::settings::Settings, on: bool) {
    settings.win_e = on;
    if on {
        settings.dialogs_chosen = false;
    }
    settings.offered = true;
    settings.chosen = true;
}

pub fn turn_off() -> bool {
    ACTIVE.store(false, Ordering::Relaxed);
    let done = switch::off();
    crate::veil::off_everywhere();
    done
}

/// When the program starts. It may have been moved or updated since.
pub fn start() {
    if is_on() {
        turn_on();
    }
}

/// Kept is in the place of File Explorer, as far as this running Kept knows: quicker to ask than `is_on`.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static LET_THROUGH: AtomicU64 = AtomicU64::new(0);

/// Someone asked for File Explorer itself.
pub fn let_one_through() {
    LET_THROUGH.store(ticks() + 5000, Ordering::Relaxed);
}

struct Taken {
    since: u64,
    /// When its folder was passed on. After that only the selection is still awaited.
    passed: u64,
    places: Vec<String>,
}

thread_local! {
    /// Windows of File Explorer that have been seen, with those being taken over.
    static SEEN: RefCell<HashMap<isize, Option<Taken>>> = RefCell::default();
}

fn is_explorer(h: HWND) -> bool {
    let mut name = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut name) } as usize;
    String::from_utf16_lossy(&name[..n]) == "CabinetWClass"
}

extern "system" fn shown(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || h.is_invalid() {
        return;
    }
    let id = h.0 as isize;
    if event == EVENT_OBJECT_DESTROY {
        SEEN.with_borrow_mut(|s| s.remove(&id));
        return;
    }
    if event != EVENT_OBJECT_SHOW || SEEN.with_borrow(|s| s.contains_key(&id)) || !is_explorer(h) {
        return;
    }
    if !is_on() || LET_THROUGH.swap(0, Ordering::Relaxed) > ticks() {
        SEEN.with_borrow_mut(|s| s.insert(id, None));
        crate::veil::off(h);
        return;
    }
    let veiled = crate::veil::is_on(h);
    unsafe { _ = ShowWindowAsync(h, SW_HIDE) }
    crate::dialogs::trace(&format!("a window of File Explorer shows: {:?}, veiled: {veiled}", h.0));
    SEEN.with_borrow_mut(|s| s.insert(id, Some(Taken { since: ticks(), passed: 0, places: Vec::new() })));
}

/// A window of File Explorer was only just made: not to be seen from here on, until it is clear whose it is. It may be
/// shown much later, or never: `shown` gives the look back when it is shown and not Kept's.
extern "system" fn made(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || h.is_invalid() || !is_explorer(h) {
        return;
    }
    // Of its first window File Explorer tells only after it was shown that it was made. But it takes the keyboard for it
    // a third of a second before it shows. A window in sight that comes forward is an open one and not meant.
    if event == EVENT_SYSTEM_FOREGROUND && unsafe { IsWindowVisible(h) }.as_bool() {
        return;
    }
    if !ACTIVE.load(Ordering::Relaxed) || LET_THROUGH.load(Ordering::Relaxed) > ticks() {
        return;
    }
    // First the veil, then the questions: asking the registry or writing a line can take longer than the window does.
    let (id, begun) = (h.0 as isize, ticks());
    std::thread::spawn(move || {
        crate::veil::on(HWND(id as *mut _));
        let done = ticks();
        if !is_on() {
            crate::veil::off(HWND(id as *mut _));
        }
        crate::dialogs::trace(&format!("a window of File Explorer was made at {begun} and veiled at {done}: {id:#x}"));
    });
}

/// The folder a tab of File Explorer shows, and what is selected there.
fn look_into(browser: &IDispatch) -> Result<(String, Vec<String>)> {
    unsafe {
        let shell: IShellBrowser = browser.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let view: IFolderView = shell.QueryActiveShellView()?.cast()?;
        let id = view.GetFolder::<IPersistFolder2>()?.GetCurFolder()?;
        let name = SHGetNameFromIDList(id, SIGDN_FILESYSPATH).or_else(|_| SHGetNameFromIDList(id, SIGDN_DESKTOPABSOLUTEPARSING));
        CoTaskMemFree(Some(id as *const _));
        let mut selected = Vec::new();
        if let Ok(items) = view.Items::<IShellItemArray>(SVGIO_SELECTION) {
            for i in 0..items.GetCount().unwrap_or(0).min(500) {
                selected.extend(items.GetItemAt(i).and_then(|i| i.GetDisplayName(SIGDN_FILESYSPATH)).map(owned));
            }
        }
        Ok((owned(name?), selected))
    }
}

/// Home, This PC and Quick access become This PC. Anything else that is not a real folder stays with File Explorer.
fn ours(place: &str) -> Option<String> {
    let home = ["::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}", "::{679F85CB-0220-4080-B29B-5540CC05AAB6}"];
    if home.iter().any(|h| place.eq_ignore_ascii_case(h)) {
        return Some(String::new());
    }
    if crate::bin::is(place) {
        return Some(crate::bin::BIN.to_string());
    }
    if crate::net::is(place) || crate::device::is(place) {
        return Some(place.to_string());
    }
    // Gallery shows the pictures: so does the Pictures folder. The list of libraries is nearest to This PC, and one
    // library opens as the folder it saves into.
    if place.to_ascii_uppercase().ends_with("::{E88865EA-0E1C-4E20-9AA6-EDCD0212C87C}") {
        return crate::shell::resolve("shell:My Pictures", "");
    }
    if place.to_ascii_uppercase().ends_with("::{031E4825-7B94-4DC3-B131-E946B44C8DD5}") {
        return Some(String::new());
    }
    if place.to_ascii_lowercase().ends_with(".library-ms") {
        return library_folder(place);
    }
    // A ZIP that File Explorer would show as a folder: Kept shows it as one too.
    if crate::archive::inside(place).is_some_and(|(zip, within)| within.is_empty() && same_path(&zip, place)) {
        return Some(place.to_string());
    }
    (!place.starts_with("::") && is_folder(place)).then(|| place.to_string())
}

/// The folder a library saves into, such as Documents for the Documents library.
fn library_folder(library: &str) -> Option<String> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&h(library), None).ok()?;
        let library: IShellLibrary = CoCreateInstance(&ShellLibrary, None, CLSCTX_INPROC_SERVER).ok()?;
        library.LoadLibraryFromItem(&item, STGM_READ.0).ok()?;
        let folder: IShellItem = library.GetDefaultSaveFolder(DSFT_DETECT).ok()?;
        Some(owned(folder.GetDisplayName(SIGDN_FILESYSPATH).ok()?)).filter(|f| is_folder(f))
    }
}

fn step(all: &IShellWindows, home: Win) {
    let waiting: Vec<isize> = SEEN.with_borrow(|s| s.iter().filter(|(_, t)| t.is_some()).map(|(&h, _)| h).collect());
    for id in waiting {
        let window = HWND(id as *mut _);
        let mut found = Vec::new();
        unsafe {
            for i in 0..all.Count().unwrap_or(0) {
                let Ok(browser) = all.Item(&VARIANT::from(i)) else { continue };
                let same = browser.cast::<IWebBrowserApp>().and_then(|b| b.HWND()).is_ok_and(|h| h.0 as isize as i32 == id as i32);
                if same && let Ok(view) = look_into(&browser) {
                    found.push(view);
                }
            }
        }
        // None: not decided yet. True: Kept has it. False: it belongs to File Explorer after all.
        let mut verdict = None;
        SEEN.with_borrow_mut(|s| {
            let Some(Some(t)) = s.get_mut(&id) else { return };
            let now = ticks();
            if !found.is_empty() && t.passed == 0 {
                let places: Option<Vec<String>> = found.iter().map(|(p, _)| ours(p)).collect();
                match places {
                    Some(places) => {
                        t.passed = now;
                        t.places = places.clone();
                        home.send(WM_OPEN, 0, Request { window: false, paths: places });
                    }
                    None => verdict = Some(false),
                }
            } else if t.passed == 0 && now - t.since > 4000 {
                verdict = Some(false);
            }
            if t.passed != 0 {
                let selected: Vec<String> = found.iter().flat_map(|(_, s)| s.clone()).collect();
                if !selected.is_empty() {
                    home.send(WM_OPEN, 0, Request { window: false, paths: selected });
                    verdict = Some(true);
                } else if now - t.passed > 900 {
                    verdict = Some(true);
                }
            }
            if verdict.is_some() {
                s.insert(id, None);
            }
        });
        unsafe {
            match verdict {
                Some(true) => _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)),
                Some(false) => {
                    crate::veil::off(window);
                    _ = ShowWindowAsync(window, SW_SHOW);
                    _ = SetForegroundWindow(window);
                }
                None => {}
            }
        }
    }
}

fn watch() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let home = app().home;
    ACTIVE.store(true, Ordering::Relaxed);
    ONCE.call_once(|| {
        // New windows are looked out for on a thread that does nothing else: the one below may be waiting for an
        // answer of File Explorer just then, and it is a matter of a few thousandths of a second.
        std::thread::spawn(|| unsafe {
            _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(made), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_CREATE, None, Some(made), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
        });
        std::thread::spawn(move || unsafe {
            _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            // What a Kept that was ended in the middle of it left see-through.
            crate::veil::off_everywhere();
            // The ones that are open already stay as they are.
            extern "system" fn note(h: HWND, _: LPARAM) -> BOOL {
                if is_explorer(h) {
                    let id = h.0 as isize;
                    if unsafe { IsWindowVisible(h) }.as_bool() {
                        SEEN.with_borrow_mut(|s| s.insert(id, None));
                    } else {
                        // Windows keeps one ready, hidden, to show it at once for the next folder.
                        crate::dialogs::trace(&format!("a window of File Explorer lies ready: {id:#x}"));
                        std::thread::spawn(move || crate::veil::on(HWND(id as *mut _)));
                    }
                }
                true.into()
            }
            _ = EnumWindows(Some(note), LPARAM(0));
            SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_SHOW, None, Some(shown), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            let mut all: Option<IShellWindows> = None;
            loop {
                let busy = SEEN.with_borrow(|s| s.values().any(|t| t.is_some()));
                // Sleeps until File Explorer shows a window. Only then it looks every few moments.
                MsgWaitForMultipleObjectsEx(None, if busy { 25 } else { u32::MAX }, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                if SEEN.with_borrow(|s| s.values().any(|t| t.is_some())) {
                    if all.as_ref().is_none_or(|a| a.Count().is_err()) {
                        all = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok(); // also after explorer.exe restarted
                    }
                    match &all {
                        Some(all) => step(all, home),
                        None => give_back(),
                    }
                }
            }
        });
    });
}

/// Without a way to look inside, every hidden window has to come back.
fn give_back() {
    SEEN.with_borrow_mut(|s| {
        for (&id, taken) in s.iter_mut().filter(|(_, t)| t.is_some()) {
            crate::veil::off(HWND(id as *mut _));
            unsafe { _ = ShowWindowAsync(HWND(id as *mut _), SW_SHOW) }
            *taken = None;
        }
    });
}
