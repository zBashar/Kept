//! What all windows share: the settings, the drives, what can be undone, and the one hidden window that other copies of the
//! program and other programs talk to. There is only ever one Kept running, so a second window opens at once.
use crate::base::*;
use crate::files::{self, Item};
use crate::jobs::Step;
use crate::settings::Settings;
use crate::window::{self, Window};
use crate::{explorer, index, update};
use std::cell::{Cell, RefCell, RefMut};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

// Messages from the background threads. Those with something in them are sent with `Win::send`.
pub const WM_LISTED: u32 = WM_APP + 1; // Listing
pub const WM_CHANGED: u32 = WM_APP + 2; // which: the tab whose folder changed on disk
pub const WM_PICTURE: u32 = WM_APP + 3; // Picture
pub const WM_JOBDONE: u32 = WM_APP + 4; // jobs::Done
pub const WM_PLACES: u32 = WM_APP + 5; // Vec<Item>, the drives
pub const WM_UPDATED: u32 = WM_APP + 6; // update::Answer
pub const WM_OPEN: u32 = WM_APP + 7; // Request
pub const WM_SIZED: u32 = WM_APP + 8; // files::Sizes
pub const WM_DEFAULT: u32 = WM_APP + 11; // w: 1 Kept in place of File Explorer, 0 not; asked by `--default`
pub const WM_FOUND: u32 = WM_APP + 12; // window::Found
pub const WM_WORD: u32 = WM_APP + 13; // window::Tried
pub const WM_FONTS: u32 = WM_APP + 14; // fonts::Worked
pub const WM_PANEL: u32 = WM_APP + 15; // something new for the window of panel.rs
pub const WM_TOOLS: u32 = WM_APP + 16; // Vec<tools::Tool>: the tools that are on this PC now
pub const WM_PRESS: u32 = WM_APP + 17; // which: a part of the settings that a screen reader presses, see describe.rs
pub const WM_WEIGHED: u32 = WM_APP + 18; // (path, (bytes, files, folders)): of the folder in the large look
pub const WM_SCROLLTO: u32 = WM_APP + 10; // which: how far down a program wants the files, see describe.rs

/// Someone wants to see these. "" is This PC.
#[derive(Default, Clone, Debug)]
pub struct Request {
    pub window: bool,
    pub paths: Vec<String>,
}

pub struct App {
    pub settings: Settings,
    pub drives: Vec<Item>,
    pub undo: Vec<Vec<Step>>,
    /// The job behind each entry of `undo`, and the jobs that were taken back and can be done again.
    pub did: Vec<crate::jobs::Job>,
    pub redo: Vec<crate::jobs::Job>,
    /// A newer version that waits for a restart.
    pub update: Option<String>,
    pub home: Win,
    /// The windows, the one used last at the end.
    pub windows: Vec<Win>,
}

thread_local! {
    static APP: Cell<Option<&'static RefCell<App>>> = const { Cell::new(None) };
}

/// Only on the thread of the windows. Never hold on to it while calling something that may show a window.
pub fn app() -> RefMut<'static, App> {
    APP.get().expect("started").borrow_mut()
}

pub const HOME: PCWSTR = w!("KeptHome");
const T_UPDATE: usize = 1;
const T_QUIET: usize = 2;
const T_PANEL: usize = 3;

/// Another of our programs has files to copy, move or delete: Kept does it, with its own window. A first line with
/// "copy", "move" or "recycle", then the folder they go to, then the files, each with its full path.
fn take_over(home: Win, text: &str) -> bool {
    use crate::jobs::{Job, Kind};
    let mut lines = text.split('\n').map(String::from);
    let kind = match lines.next().as_deref() {
        Some("copy") => Kind::Copy,
        Some("move") => Kind::Move,
        Some("recycle") => Kind::Recycle,
        _ => return false,
    };
    let folder = lines.next().unwrap_or_default();
    let paths: Vec<String> = lines.filter(|p| !p.is_empty()).collect();
    let whole = |p: &String| p.starts_with("\\\\") || p.as_bytes().get(1..3) == Some(b":\\");
    if paths.is_empty() || !paths.iter().all(whole) || kind != Kind::Recycle && !whole(&folder) {
        return false;
    }
    // The same once more in the same moment is one wish, not two.
    thread_local!(static LAST: RefCell<(String, u64)> = RefCell::default());
    let twice = LAST.with_borrow_mut(|last| {
        let twice = last.0 == text && ticks() - last.1 < 1500;
        *last = (text.into(), ticks());
        twice
    });
    if twice {
        crate::peek::note("the same files were handed over twice");
        return true;
    }
    crate::jobs::start(Job { kind, window: home, paths, folder, ..Default::default() }, WM_JOBDONE);
    true
}

extern "system" fn home(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_COPYDATA => {
                let data = &*(l.0 as *const COPYDATASTRUCT);
                if data.dwData == 2 && data.cbData <= 16 << 20 {
                    let text = String::from_utf16_lossy(std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2));
                    return LRESULT(if take_over(Win::of(window), &text) { 2 } else { 0 });
                }
                if data.dwData != 1 || data.cbData > 1 << 20 {
                    return LRESULT(0);
                }
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2));
                let mut lines = text.split('\n');
                let request = Request { window: lines.next() == Some("window"), paths: lines.map(String::from).collect() };
                Win::of(window).send(WM_OPEN, 0, request); // the one who asks does not have to wait
                LRESULT(1)
            }
            // Asked to leave, by an installer or a tool: the windows remember where they were, then everything ends.
            // The helper for the keys is a program of its own and is asked the same way (window class "KeptStart").
            WM_CLOSE => {
                window::each(|w| w.remember());
                index::finish();
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_DEFAULT => {
                let on = w.0 != 0;
                let done = if on { explorer::is_on() || explorer::turn_on() } else { !explorer::is_on() || explorer::turn_off() };
                let settings = {
                    let mut a = app();
                    explorer::decided(&mut a.settings, on);
                    a.settings.save();
                    a.settings.clone()
                };
                crate::dialogs::sync(crate::dialogs::wanted());
                std::thread::spawn(move || crate::start::sync(&settings));
                window::each(|w| w.redraw());
                LRESULT(done as isize)
            }
            crate::dialogs::WM_PICK => {
                crate::dialogs::offer(HWND(w.0 as *mut _));
                LRESULT(0)
            }
            WM_OPEN => {
                open(*take::<Request>(l));
                LRESULT(0)
            }
            WM_PLACES => {
                app().drives = *take::<Vec<Item>>(l);
                window::each(|w| w.drives_changed());
                LRESULT(0)
            }
            WM_UPDATED => {
                let answer = take::<update::Answer>(l);
                if answer.what == update::What::Ready {
                    app().update = Some(answer.version.clone());
                    let none = app().windows.is_empty();
                    if none && crate::jobs::running() == 0 {
                        restart(true);
                        return LRESULT(0);
                    }
                    // With windows open it waits until nobody is at the PC, and looks for that twice a minute.
                    SetTimer(Some(window), T_QUIET, 30 * 1000, None);
                }
                window::each(|w| w.updated(&answer));
                LRESULT(0)
            }
            WM_JOBDONE => {
                let done = take::<crate::jobs::Done>(l);
                let (_, count) = window::keep_track(&done);
                let wishes = crate::jobs::ended(done.job.turn);
                let first = app().windows.first().copied();
                if let Some(first) = first.filter(|_| count > 0) {
                    window::with(first.hwnd(), |w| wishes.into_iter().for_each(|back| if back { w.undo() } else { w.redo() }));
                }
                LRESULT(0)
            }
            WM_PANEL => {
                if crate::panel::beat() {
                    SetTimer(Some(window), T_PANEL, 50, None);
                }
                LRESULT(0)
            }
            WM_TIMER if w.0 == T_PANEL => {
                if !crate::panel::beat() {
                    _ = KillTimer(Some(window), T_PANEL);
                }
                LRESULT(0)
            }
            WM_TIMER if w.0 == T_QUIET => {
                // The new version starts by itself, with the same windows and tabs, once nothing is being copied
                // and neither mouse nor keyboard was touched for three minutes.
                let mut last = windows::Win32::UI::Input::KeyboardAndMouse::LASTINPUTINFO { cbSize: 8, dwTime: 0 };
                let asked = windows::Win32::UI::Input::KeyboardAndMouse::GetLastInputInfo(&mut last).as_bool();
                let still = windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(last.dwTime);
                let mut busy = crate::jobs::running() > 0;
                window::each(|w| busy |= w.pick.is_some() || w.player.borrow().as_ref().is_some_and(|p| p.playing()) || w.sharing.is_some());
                if std::env::var_os("KEPT_TRACE").is_some() {
                    _ = std::fs::write(std::env::temp_dir().join("kept-quiet.txt"), format!("asked {asked}, untouched for {still} ms, busy {busy}, jobs {}", crate::jobs::running()));
                }
                let none = app().windows.is_empty();
                if (none || asked && still > 3 * 60 * 1000) && !busy {
                    _ = KillTimer(Some(window), T_QUIET);
                    restart(none);
                }
                LRESULT(0)
            }
            WM_TIMER if w.0 == T_UPDATE => {
                // Every half hour. KEPT_CHECK_SECONDS makes it sooner, for the tests.
                let seconds = std::env::var("KEPT_CHECK_SECONDS").ok().and_then(|s| s.parse::<u32>().ok()).filter(|s| *s > 0).unwrap_or(30 * 60);
                SetTimer(Some(window), T_UPDATE, seconds * 1000, None);
                update::look(Win::of(window), WM_UPDATED, app().settings.tests, false);
                LRESULT(0)
            }
            WM_ENDSESSION if w.0 != 0 => {
                window::each(|w| w.remember());
                index::finish();
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

fn split(path: &str) -> (String, Option<String>) {
    let packed = crate::archive::inside(path).is_some_and(|(zip, within)| within.is_empty() && same_path(&zip, path) && crate::archive::opens(&zip));
    if path.is_empty() || is_folder(path) || crate::bin::is(path) || crate::net::is(path) || crate::device::is(path) || packed { (path.into(), None) } else { (parent(path).into(), Some(path.into())) }
}

pub(crate) fn open(request: Request) {
    let paths = if request.paths.is_empty() { vec![String::new()] } else { request.paths };
    let last = app().windows.last().copied();
    let mut wanted: Vec<(String, Option<String>)> = Vec::new();
    for (folder, file) in paths.iter().map(|p| split(p)) {
        wanted.push((folder, file));
    }
    match last {
        Some(window) if !request.window => {
            crate::front::front(window.hwnd());
            window::with(window.hwnd(), |w| w.open_tabs(wanted));
        }
        _ => _ = Window::create(wanted),
    }
}

/// The last window is gone.
pub fn nobody_left() {
    if explorer::is_on() || crate::dialogs::is_on() {
        // Folders open in Kept, so it stays and the next one is there at once. It gives back the memory it does not need.
        unsafe { _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) }
        let ready = app().update.is_some();
        if ready && crate::jobs::running() == 0 {
            restart(true);
        }
        return;
    }
    unsafe { PostQuitMessage(0) }
}

/// Another copy is there or was a moment ago. True: it is gone, and this copy is the one now. While the other lives it
/// answers at once; one that neither answers nor goes within five seconds counts as living.
fn taken_over(one: HANDLE) -> bool {
    let begun = ticks();
    while ticks() - begun < 5000 {
        unsafe {
            let there = FindWindowW(HOME, None).is_ok_and(|home| SendMessageTimeoutW(home, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None).0 != 0);
            if there {
                return false;
            }
            if matches!(WaitForSingleObject(one, 50), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                return true;
            }
        }
    }
    false
}

/// Starts the program again, which is how an update comes into use.
/// For the checks: a line about starting and starting again, in the temporary folder.
fn note(what: &str) {
    if std::env::var_os("KEPT_TRACE").is_some() {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("kept-starts.txt")) {
            _ = writeln!(file, "{} {what}", std::process::id());
        }
    }
}

pub fn restart(hidden: bool) {
    // Started directly and at once: the shell may start a program a moment later, on a thread of its own, and by
    // then this copy is gone.
    let mut new = std::process::Command::new(own_path());
    new.args(["--after", &std::process::id().to_string()]);
    if hidden {
        new.arg("--wait");
    } else if unsafe {
        // Somebody is at another program: the new copy does not come in front of it.
        let mut front = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut front));
        front != std::process::id()
    } {
        new.arg("--behind");
    }
    // The settings hold one window, the one used last. The others are handed over by themselves.
    let mut lines = Vec::new();
    window::each(|w| lines.extend(w.as_line()));
    lines.pop();
    for line in &lines {
        new.args(["--also", line]);
    }
    if new.spawn().is_ok() {
        window::each(|w| w.remember());
        let a = app();
        note(&format!("starting again: {} windows, tabs remembered {:?}", a.windows.len(), a.settings.tabs));
        drop(a);
        unsafe { PostQuitMessage(0) }
    }
}

/// Hands the request to the copy that is running.
fn hand_over(request: &Request) -> bool {
    unsafe {
        for _ in 0..40 {
            if let Ok(home) = FindWindowW(HOME, None) {
                let mut process = 0;
                GetWindowThreadProcessId(home, Some(&mut process));
                _ = AllowSetForegroundWindow(process);
                let text: Vec<u16> = [if request.window { "window" } else { "tab" }].into_iter().chain(request.paths.iter().map(|p| p.as_str())).collect::<Vec<_>>().join("\n").encode_utf16().collect();
                let data = COPYDATASTRUCT { dwData: 1, cbData: text.len() as u32 * 2, lpData: text.as_ptr() as *mut _ };
                let mut answer = 0;
                SendMessageTimeoutW(home, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut answer));
                return answer == 1;
            }
            Sleep(50);
        }
    }
    false
}

/// The sign-in is so early that Windows may not have its desktop yet. Until its taskbar shows there is nowhere to put
/// a sign or a bar, so this waits for it, and never longer than a slow PC needs.
fn await_desktop() {
    let since = std::time::Instant::now();
    loop {
        let taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) };
        let waited = since.elapsed().as_secs();
        // There but not to be seen: something else has put it away, and that is no reason to wait on.
        if taskbar.is_ok_and(|t| unsafe { IsWindowVisible(t) }.as_bool() || waited >= 3) || waited >= 30 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Kept.exe                     the tabs from last time, or another window
/// Kept.exe "C:\folder" ...     these folders. A file opens its folder and is selected there
/// Kept.exe --window [folder]   in a window of its own
/// Kept.exe --bin               the Recycle Bin
/// Kept.exe --wait              only gets ready, for folders that will be opened later
pub fn run() {
    let mut request = Request::default();
    let (mut wait, mut after, mut also) = (false, None, Vec::new());
    let mut words = std::env::args().skip(1);
    // The task at the sign-in stands for what is under "Run" and would come much later.
    let early = std::env::args().nth(1).is_some_and(|a| a == "--signin");
    if early {
        let wanted = |name| crate::switch::wanted_at_sign_in(name, own_path());
        words.next();
        wait = wanted("Kept") || wanted("KeptReady");
        if !wait {
            if wanted("KeptStart") {
                crate::start::run();
            }
            return;
        }
    }
    while let Some(word) = words.next() {
        match word.as_str() {
            "--start" => return crate::start::run(),
            // What an older version left in the list of what starts with Windows: nothing to show, only to clear away.
            "--clip" => return crate::start::clear_what_was_taken_out(),
            "--default" => return explorer::by_installer(words.next().as_deref() != Some("off")),
            "--wait" => wait = true,
            "--window" => request.window = true,
            "--behind" => window::BEHIND.set(true),
            "--also" => also.extend(words.next().as_deref().and_then(Window::from_line)),
            "--after" => after = words.next().and_then(|p| p.parse::<u32>().ok()),
            "::pc" => request.paths.push(String::new()),
            // The Recycle Bin, by the names other programs know it by. Dockt opens it this way.
            _ if word.eq_ignore_ascii_case("shell:RecycleBinFolder") || word.trim_start_matches("shell:").eq_ignore_ascii_case(crate::bin::BIN) || word == "--bin" => request.paths.push(crate::bin::BIN.to_string()),
            _ => request.paths.extend(crate::shell::resolve(&word, "")),
        }
    }
    // Should Kept ever end by a fault of its own, a line about it is left in %LOCALAPPDATA%\Kept\crash.txt.
    std::panic::set_hook(Box::new(|what| {
        if let Some(data) = std::env::var_os("LOCALAPPDATA") {
            let file = std::path::Path::new(&data).join("Kept").join("crash.txt");
            let before = std::fs::read_to_string(&file).unwrap_or_default();
            let kept: String = before.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().map(|l| format!("{l}\n")).collect();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            _ = std::fs::write(&file, format!("{kept}{now} Kept {} {what}\n", crate::VERSION).replace('\r', " "));
        }
    }));
    unsafe {
        if let Some(old) = after
            && let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, old)
        {
            WaitForSingleObject(process, 10000);
            _ = CloseHandle(process);
        }
        let one = CreateMutexW(None, true, w!("Kept.One")).ok();
        // A copy that was just ended from outside can take a moment to be gone: then this one takes its place.
        if GetLastError() == ERROR_ALREADY_EXISTS && !one.is_some_and(taken_over) {
            if wait {
                return;
            }
            if request.paths.is_empty() {
                request.window = true;
                // Starting again after an update, while another copy got there first (the helper for the keys
                // starts one as soon as Kept is gone): that copy opens the folders that were open, as tabs.
                if after.is_some() {
                    request.paths = Settings::load().tabs.into_iter().filter(|p| is_folder(p)).collect();
                }
            }
            if hand_over(&request) {
                return;
            }
        }
        if windows::Win32::System::Ole::OleInitialize(None).is_err() {
            return;
        }
        if early {
            await_desktop();
        }
        _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w!("zBashar.Kept"));

        let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(home), hInstance: instance, lpszClassName: HOME, ..Default::default() });
        let Ok(hidden) = CreateWindowExW(WS_EX_TOOLWINDOW, HOME, w!("Kept"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None) else { return };
        crate::backup::begin();
        let mut settings = Settings::load();
        // A language chosen in Dockt, Typt or Snipt meanwhile is the one here too.
        if let Some(language) = crate::tongue::news(&mut settings.language_seen) {
            settings.language = language.into();
            settings.save();
        }
        note(&format!("start: after {after:?}, hidden {wait}, asked for {:?}, tabs remembered {:?}", request.paths, settings.tabs));
        crate::words::choose(&settings.language);
        let find = settings.find;
        crate::panel::home(hidden);
        let state = App { settings, drives: Vec::new(), undo: Vec::new(), did: Vec::new(), redo: Vec::new(), update: None, home: Win::of(hidden), windows: Vec::new() };
        APP.set(Some(Box::leak(Box::new(RefCell::new(state)))));
        files::drives_in_background(Win::of(hidden), WM_PLACES);

        if !wait {
            let behind = window::BEHIND.get();
            for (place, current, paths) in also {
                let paths: Vec<_> = paths.into_iter().filter(|p| p.is_empty() || is_folder(p)).map(|p| (p, None)).collect();
                if paths.is_empty() {
                    continue;
                }
                window::BEHIND.set(behind);
                window::AT.set(Some(place));
                if let Some(window) = Window::create(paths) {
                    window::with(window.hwnd(), |w| w.show(current));
                }
            }
            window::BEHIND.set(behind);
            if !app().windows.is_empty() && !app().settings.maximized {
                let place = app().settings.place;
                window::AT.set(place); // not a step beside the others: where it was
            }
            let (tabs, current) = if request.paths.is_empty() {
                let a = app();
                (a.settings.tabs.iter().filter(|p| p.is_empty() || is_folder(p)).cloned().collect::<Vec<_>>(), a.settings.tab)
            } else {
                (Vec::new(), 0)
            };
            let mut wanted: Vec<_> = if request.paths.is_empty() { tabs.into_iter().map(|p| (p, None)).collect() } else { request.paths.iter().map(|p| split(p)).collect() };
            if wanted.is_empty() {
                wanted.push((String::new(), None));
            }
            let shown = Window::create(wanted);
            let Some(window) = shown else { std::process::exit(1) };
            if request.paths.is_empty() {
                window::with(window.hwnd(), |w| w.show(current));
            }
        }
        index::LATER.store(wait, std::sync::atomic::Ordering::Relaxed);
        index::switch(find);
        explorer::start();
        {
            // One switch means everything: "Kept in place of File Explorer" covers the Open and Save windows of
            // programs too. A copy from before, where those were off, follows along once; the line of their own
            // in the settings still turns them off afterwards.
            let mut a = app();
            if !a.settings.together {
                a.settings.together = true;
                if a.settings.dialogs_chosen && !a.settings.dialogs {
                    a.settings.dialogs_chosen = false;
                }
                a.settings.save();
            }
        }
        let dialogs = crate::dialogs::wanted();
        crate::dialogs::sync(dialogs);
        let settings = app().settings.clone();
        // The helper for the keys that open Kept, if it is wanted and not there.
        std::thread::spawn(move || {
            crate::start::clear_what_was_taken_out();
            crate::start::sync(&settings);
        });
        update::sweep_old_versions();
        crate::shell::clear_temp();
        update::begin_installed(app().settings.tests);
        SetTimer(Some(hidden), T_UPDATE, 5000, None);

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        // Writing the list of names can take a moment. Who opens Kept again meanwhile does not wait for it.
        if let Some(one) = one {
            _ = DestroyWindow(hidden);
            _ = ReleaseMutex(one);
        }
        index::finish();
        _ = TerminateProcess(GetCurrentProcess(), 0); // a thumbnail or a sleeping network drive must not keep it alive
    }
}
