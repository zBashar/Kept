//! Kept for the Open and Save windows of other programs.
//! Nothing is put into those programs. Kept only notices that such a window opened, comes forward, and when a file is
//! chosen writes its path into the window's own name field and presses its own button. The window of Windows stays where
//! it is the whole time, so it is always there when Kept is not wanted or cannot reach it.
use crate::app::*;
use crate::base::*;
use crate::look::*;
use crate::window::*;
use crate::words::{tr, trf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

pub const WM_PICK: u32 = WM_APP + 9; // w: the window that asks for a file

/// Which window of a program waits for a file, and what the program calls itself.
pub struct Pick {
    pub dialog: isize,
    pub program: String,
    /// The program wants to save: Kept then also asks for the name, so the window of Windows is not needed at all.
    pub save: bool,
    /// What the program added to its window, and the word on its own button.
    pub extras: Vec<crate::extras::Extra>,
    /// The most marks one group of round choices had when the window came: where a program keeps two rows in one
    /// group, two are right.
    pub marks: usize,
    pub button: String,
    /// What its window is called: "Place", "Export".
    pub title: String,
    /// The kind of file that is chosen, and what of the files it lets through; empty is every file.
    pub kind: String,
    pub only: Vec<String>,
    /// It asks for a folder.
    pub folders: bool,
    /// The files whose names went into the strip last, and what was written there for them.
    pub followed: Vec<String>,
    pub named: String,
}

/// A window that asks for a folder has one plain field for it, and no kinds of file.
fn asks_for_folder(dialog: HWND) -> bool {
    let kinds = unsafe { GetDlgItem(Some(dialog), 0x470) }.is_ok_and(|k| unsafe { IsWindowVisible(k) }.as_bool());
    !kinds && name_field(dialog).is_some_and(|f| unsafe { GetDlgCtrlID(f) } == 0x480)
}

static ON: AtomicBool = AtomicBool::new(false);

/// Where the windows of Windows stood before Kept put them out of sight, to put them back.
static PLACES: std::sync::Mutex<Vec<(isize, i32, i32)>> = std::sync::Mutex::new(Vec::new());

/// Puts the window of Windows out of sight, so that only Kept shows. It stays open and keeps the keyboard of its
/// program: Esc in that program still closes it, also when Kept is gone.
fn put_away(dialog: HWND) {
    unsafe {
        let mut r = RECT::default();
        if GetWindowRect(dialog, &mut r).is_err() || r.left <= -30000 {
            return;
        }
        PLACES.lock().unwrap().push((dialog.0 as isize, r.left, r.top));
        _ = SetWindowPos(dialog, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// See-through takes effect only once the program listens, and a busy one shows its window before that. Moving a window
/// takes effect at once, so until it is see-through it is kept off the screen whenever it shows.
fn guard(dialog: HWND) {
    let since = ticks();
    unsafe {
        while ticks() - since < 5000 && crate::veil::is_on(dialog) && GetWindowLongPtrW(dialog, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize == 0 {
            let mut r = RECT::default();
            if IsWindowVisible(dialog).as_bool() && GetWindowRect(dialog, &mut r).is_ok() && r.left > -30000 {
                let mut places = PLACES.lock().unwrap();
                places.retain(|p| p.0 != dialog.0 as isize);
                places.push((dialog.0 as isize, r.left, r.top));
                drop(places);
                trace(&format!("kept off the screen {:?}", dialog.0));
                _ = SetWindowPos(dialog, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // The style is there, but `veil::on` still waits for the program to have heard of it: how much shows needs no
        // answer from the program and is set from here.
        if crate::veil::is_on(dialog) && GetWindowLongPtrW(dialog, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize != 0 {
            _ = SetLayeredWindowAttributes(dialog, COLORREF(0), 0, LWA_ALPHA);
            trace(&format!("see-through {:?}, {} ms after it was made", dialog.0, ticks() - since));
        }
    }
}

/// Puts it back where it stood, in front.
pub fn bring_back(dialog: HWND) {
    crate::veil::off(dialog);
    let mut places = PLACES.lock().unwrap();
    let Some(at) = places.iter().position(|p| p.0 == dialog.0 as isize) else { return };
    let (_, x, y) = places.remove(at);
    drop(places);
    unsafe {
        if IsWindow(Some(dialog)).as_bool() {
            _ = SetWindowPos(dialog, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            // While it asks something, such as whether to replace a file, the keyboard belongs to that question: the
            // window itself takes no key then.
            if windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(dialog).as_bool() {
                _ = SetForegroundWindow(dialog);
            } else if let Ok(question) = GetWindow(dialog, GW_ENABLEDPOPUP)
                && question != dialog
            {
                _ = SetForegroundWindow(question);
            }
            // A question it asked while out of sight, such as whether to replace a file, comes along.
            extern "system" fn each(h: HWND, about: LPARAM) -> BOOL {
                unsafe {
                    let (dialog, x, y) = *(about.0 as *const (HWND, i32, i32));
                    let mut r = RECT::default();
                    if GetWindow(h, GW_OWNER).ok() == Some(dialog) && IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && r.left <= -20000 {
                        _ = SetWindowPos(h, None, x + 60, y + 60, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
                        _ = SetForegroundWindow(h);
                    }
                }
                true.into()
            }
            let about = (dialog, x, y);
            _ = EnumWindows(Some(each), LPARAM(&about as *const _ as isize));
        }
    }
}

impl Drop for Pick {
    /// However the choosing ended: a window of Windows that is still open a moment later has something to say or
    /// to ask, and shows again.
    fn drop(&mut self) {
        let dialog = self.dialog;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(700));
            bring_back(HWND(dialog as *mut _));
        });
    }
}
static HOME: AtomicIsize = AtomicIsize::new(0);
/// The window of Windows that Kept last made a window of its own for.
static TAKEN: AtomicIsize = AtomicIsize::new(0);

/// A line about what happens here, only while someone looks for a fault (KEPT_TRACE is set).
pub fn trace(what: &str) {
    if std::env::var_os("KEPT_TRACE").is_some() {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("kept-dialogs.txt")) {
            _ = writeln!(file, "{} {what}", ticks());
        }
    }
}

fn class_of(h: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut name) };
    String::from_utf16_lossy(&name[..n.max(0) as usize])
}

/// The name field of such a window, in the old kind and in the new.
fn name_field(dialog: HWND) -> Option<HWND> {
    extern "system" fn look(h: HWND, found: LPARAM) -> BOOL {
        unsafe {
            let id = GetDlgCtrlID(h);
            let parent = GetParent(h).unwrap_or_default();
            // In a Save window the field sits in a box of its own kind, without a number.
            let in_box = class_of(parent).starts_with("ComboBox") && (GetDlgCtrlID(parent) == 0x47C || class_of(GetParent(parent).unwrap_or_default()) == "FloatNotifySink");
            if class_of(h) == "Edit" && (id == 0x47C || id == 0x480 || in_box) {
                *(found.0 as *mut isize) = h.0 as isize;
                return false.into();
            }
        }
        true.into()
    }
    let mut found = 0isize;
    unsafe { _ = EnumChildWindows(Some(dialog), Some(look), LPARAM(&mut found as *mut _ as isize)) }
    (found != 0).then_some(HWND(found as *mut _))
}

/// The folder the program's own window stands in: the one the program asked for (where the file being saved lies),
/// or the one Windows remembers for that program. It is written in the bar of places at the top of that window.
fn folder_shown(dialog: HWND) -> Option<String> {
    extern "system" fn look(h: HWND, found: LPARAM) -> BOOL {
        unsafe {
            if class_of(h) == "ToolbarWindow32" && class_of(GetParent(h).unwrap_or_default()) == "Breadcrumb Parent" {
                *(found.0 as *mut isize) = h.0 as isize;
                return false.into();
            }
        }
        true.into()
    }
    // The window is still being put together when it shows: the place is written a moment later.
    for _ in 0..14 {
        let mut found = 0isize;
        unsafe { _ = EnumChildWindows(Some(dialog), Some(look), LPARAM(&mut found as *mut _ as isize)) }
        if found != 0 {
            let mut text = [0u16; 600];
            let mut length = 0;
            unsafe { _ = SendMessageTimeoutW(HWND(found as *mut _), WM_GETTEXT, WPARAM(text.len()), LPARAM(text.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 500, Some(&mut length)) };
            let said = String::from_utf16_lossy(&text[..length.min(text.len())]);
            // "Address: C:\Work" in the language of Windows: the place follows the first colon and space.
            if let Some((_, place)) = said.split_once(": ") {
                let place = place.trim();
                if place.len() > 2 && is_folder(place) {
                    return Some(place.to_string());
                }
                // A place of the person is written by its name alone.
                for known in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"] {
                    if let Some(path) = crate::shell::resolve(&format!("shell:{}", if known == "Documents" { "Personal" } else if known == "Pictures" { "My Pictures" } else if known == "Music" { "My Music" } else if known == "Videos" { "My Video" } else { known }), "")
                        && leaf(&path).eq_ignore_ascii_case(place)
                    {
                        return Some(path);
                    }
                }
                if !place.is_empty() {
                    trace(&format!("the program's place is not a folder: [{place}]"));
                    return None;
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    None
}

/// Gives the window its look back, and its place where it had to leave it.
fn show_again(dialog: HWND) {
    bring_back(dialog);
}

/// Whether it can become a window that asks for a file: those can be made larger and smaller, messages cannot.
fn may_ask(h: HWND) -> bool {
    unsafe { GetWindowLongPtrW(h, GWL_STYLE) & WS_THICKFRAME.0 as isize != 0 }
}

/// The view of a folder is inside: a window that asks for a file, though its name field may not be there yet.
fn has_view(h: HWND) -> bool {
    extern "system" fn look(h: HWND, found: LPARAM) -> BOOL {
        if matches!(class_of(h).as_str(), "DUIViewWndClassName" | "SHELLDLL_DefView" | "FloatNotifySink") {
            unsafe { *(found.0 as *mut bool) = true };
            return false.into();
        }
        true.into()
    }
    let mut found = false;
    unsafe { _ = EnumChildWindows(Some(h), Some(look), LPARAM(&mut found as *mut _ as isize)) }
    found
}

pub fn is_file_window(h: HWND) -> bool {
    unsafe { IsWindowVisible(h).as_bool() && class_of(h) == "#32770" && GetDlgItem(Some(h), 1).is_ok() && name_field(h).is_some() }
}

extern "system" fn shown(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != 0 || h.is_invalid() || !ON.load(Ordering::Relaxed) || class_of(h) != "#32770" {
        return;
    }
    if event == EVENT_OBJECT_CREATE {
        // Only just made and not on the screen yet: from here on it is not to be seen, until it is clear whose it is.
        trace(&format!("a dialog is made: {:?}, may ask for a file: {}", h.0, may_ask(h)));
        if may_ask(h) {
            let h = h.0 as isize;
            crate::veil::mark(HWND(h as *mut _));
            std::thread::spawn(move || guard(HWND(h as *mut _)));
            std::thread::spawn(move || {
                crate::veil::on(HWND(h as *mut _));
                trace(&format!("veiled {h:#x}"));
            });
        }
        return;
    }
    if event != EVENT_OBJECT_SHOW {
        return;
    }
    trace(&format!("a dialog shows: {:?}, may ask for a file: {}, veiled: {}, has a view: {}", h.0, may_ask(h), crate::veil::is_on(h), has_view(h)));
    // Its parts are put in after it shows, and the first such window of a program takes seconds for that. A thread
    // of its own waits, so that the next window is not kept waiting.
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let h = HWND(h as *mut _);
        let since = ticks();
        while ticks() - since < 4800 {
            if is_file_window(h) {
                // What the program added (a kind of file, tick boxes, a field) Kept shows too. Only a part it does
                // not understand keeps the window with Windows.
                if !crate::extras::understood(h) {
                    trace("the program has options in it that Kept cannot show: left to Windows");
                    show_again(h);
                    return;
                }
                put_away(h);
                let home = HWND(HOME.load(Ordering::Relaxed) as *mut _);
                let posted = PostMessageW(Some(home), WM_PICK, WPARAM(h.0 as usize), LPARAM(0));
                trace(&format!("put away {:?}, told {:?}: {:?}", h.0, home.0, posted));
                // Should Kept not come, for whatever reason, the window of Windows must not stay out of sight.
                windows::Win32::System::Threading::Sleep(4000);
                if TAKEN.load(Ordering::Relaxed) != h.0 as isize {
                    trace("Kept did not come: the window of Windows is back");
                    bring_back(h);
                }
                return;
            }
            if !IsWindow(Some(h)).as_bool() {
                return;
            }
            // Another kind of window, such as the settings of a program: it is given its look back right away.
            if ticks() - since > 60 && crate::veil::is_on(h) && !has_view(h) {
                trace("not a window that asks for a file");
                show_again(h);
            }
            windows::Win32::System::Threading::Sleep(if ticks() - since < 600 { 10 } else { 80 });
        }
        show_again(h);
    });
}

/// Follows the setting. The first time it is on, a thread begins to listen for windows that show.
pub fn sync(on: bool) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ON.store(on, Ordering::Relaxed);
    crate::switch::start_with_windows("KeptReady", on.then(|| format!("\"{}\" --wait", own_path())).as_deref());
    if !on {
        return;
    }
    HOME.store(app().home.hwnd().0 as isize, Ordering::Relaxed);
    ONCE.call_once(|| {
        std::thread::spawn(|| unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST).ok();
            SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, None, Some(shown), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
        });
    });
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether Kept should take the place of these windows: as chosen in the settings, and until someone chose, whenever
/// Kept is in the place of File Explorer.
pub fn wanted() -> bool {
    let chosen = {
        let a = app();
        a.settings.dialogs_chosen.then_some(a.settings.dialogs)
    };
    chosen.unwrap_or_else(crate::explorer::is_on)
}

fn forward(window: HWND, beside: HWND) {
    unsafe {
        let (ours, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(beside, None));
        _ = AttachThreadInput(ours, theirs, true);
        if IsIconic(window).as_bool() {
            _ = ShowWindow(window, SW_RESTORE);
        }
        _ = BringWindowToTop(window);
        _ = SetForegroundWindow(window);
        _ = AttachThreadInput(ours, theirs, false);
    }
}

/// A program asks for a file: a window of Kept comes forward to choose it in.
pub fn offer(dialog: HWND) {
    trace(&format!("asked for {:?}: on {}, a file window {}", dialog.0, is_on(), is_file_window(dialog)));
    if !is_on() || !is_file_window(dialog) {
        return bring_back(dialog);
    }
    let mut title = [0u16; 200];
    let owner = unsafe { GetWindow(dialog, GW_OWNER) }.unwrap_or(dialog);
    let n = unsafe { GetWindowTextW(owner, &mut title) };
    let program = String::from_utf16_lossy(&title[..n.max(0) as usize]);
    // A Save window of the newer kind has its name in a box of its own; what is written there is the name to begin with.
    let (mut save, mut name) = (false, String::new());
    let folders = asks_for_folder(dialog);
    let mut caption = [0u16; 200];
    let n = unsafe { GetWindowTextW(dialog, &mut caption) };
    let title = String::from_utf16_lossy(&caption[..n.max(0) as usize]);
    if let Some(field) = name_field(dialog) {
        unsafe {
            save = class_of(GetParent(GetParent(field).unwrap_or_default()).unwrap_or_default()) == "FloatNotifySink";
            let mut text = [0u16; 520];
            let mut length = 0;
            _ = SendMessageTimeoutW(field, WM_GETTEXT, WPARAM(text.len()), LPARAM(text.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut length));
            name = String::from_utf16_lossy(&text[..length.min(text.len())]);
        }
    }
    // A small window of its own. The windows that are open stay as they are. It begins where the program's own
    // window stands: beside the file being saved, or where that program saved or opened last (Windows remembers
    // that for every program). Only when that cannot be read: where Kept last saved or opened, then Downloads.
    let downloads = crate::shell::resolve("shell:Downloads", "");
    let last = if save { app().settings.save_folder.clone() } else { app().settings.pick_folder.clone() };
    let folder = folder_shown(dialog).or(Some(last).filter(|f| is_folder(f))).or(downloads).unwrap_or_default();
    trace(&format!("begins in [{folder}]"));
    crate::window::SMALL.set(true);
    crate::window::OVER.set(owner.0 as isize);
    let made = Window::create(vec![(folder, None)]);
    crate::window::SMALL.set(false);
    trace(&format!("a window of Kept: {}", made.is_some()));
    let Some(window) = made else { return bring_back(dialog) };
    TAKEN.store(dialog.0 as isize, Ordering::Relaxed);
    with(window.hwnd(), |w| {
        let read = crate::extras::read(dialog);
        let marks = read.extras.iter().map(|e| crate::extras::marked(&read.extras, e.group)).max().unwrap_or(0);
        w.pick = Some(Pick { dialog: dialog.0 as isize, program, save, marks, extras: read.extras, button: read.button, title, only: crate::files::patterns(&read.kind).unwrap_or_default(), kind: read.kind, folders, followed: Vec::new(), named: leaf(&name).to_string() });
        w.extras_told();
        w.load(w.current, true); // once more, now with only what the program wants
        (w.quiet, w.wrong) = (0, 0);
        w.save_window = save;
        if save {
            // As in the window of Windows: the name is ready to be typed over, up to its ending.
            let name = leaf(&name);
            w.save_name.set(name, false);
            w.save_name.select(0, stem(name).encode_utf16().count());
            w.focus(Some(Which::Save));
        } else {
            w.save_name.set(if folders || name.contains(['*', '?']) { "" } else { leaf(&name) }, false);
            if let Some(p) = w.pick.as_mut() {
                p.named = w.save_name.text();
            }
            // A name can be typed or a path pasted at once. The arrows go to the files from there.
            w.save_name.select_all();
            w.focus(Some(Which::Save));
        }
        w.redraw();
        // The program's window is still being put together when it shows, and when it is done it takes the keyboard
        // back, which would leave Kept's window lying behind the program. So Kept's stays above all others, and for
        // a few seconds it looks whether it still is the one being typed in.
        (w.front_tries, w.unseen) = (0, 0);
        w.timer(T_FRONT, 350);
    });
    unsafe { _ = SetWindowPos(window.hwnd(), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }
    forward(window.hwnd(), dialog);
}

/// Writes the path into the window's name field and presses its button. Answers whether the window took it.
pub fn give(dialog: HWND, path: &str) -> bool {
    unsafe {
        let Some(field) = name_field(dialog).filter(|_| IsWindow(Some(dialog)).as_bool()) else { return false };
        let text = wide(path);
        let mut answer = 0;
        let sent = SendMessageTimeoutW(field, WM_SETTEXT, WPARAM(0), LPARAM(text.as_ptr() as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut answer));
        if sent.0 == 0 || answer == 0 {
            return false;
        }
        // In a Save window the field lies in a box that keeps its own copy of the name, and only takes the new one
        // when it is told that somebody typed.
        if let Ok(the_box) = GetParent(field)
            && class_of(the_box).starts_with("ComboBox")
            && let Ok(above) = GetParent(the_box)
        {
            let told = WPARAM((GetDlgCtrlID(the_box) as usize & 0xFFFF) | (5 << 16)); // CBN_EDITCHANGE
            _ = SendMessageTimeoutW(above, WM_COMMAND, told, LPARAM(the_box.0 as isize), SMTO_ABORTIFHUNG, 2000, None);
        }
        _ = SetForegroundWindow(dialog);
        let button = GetDlgItem(Some(dialog), 1).unwrap_or_default();
        PostMessageW(Some(dialog), WM_COMMAND, WPARAM(1), LPARAM(button.0 as isize)).is_ok()
    }
}

/// A window that asks for a folder first goes there when it is given one, and takes it at the second press.
fn press_again(dialog: HWND, folder: &str) {
    let (h, sent) = (dialog.0 as isize, folder.to_string());
    std::thread::spawn(move || unsafe {
        let dialog = HWND(h as *mut _);
        for _ in 0..80 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if !IsWindowVisible(dialog).as_bool() {
                return;
            }
            let Some(field) = name_field(dialog) else { return };
            let mut now = [0u16; 520];
            let mut length = 0;
            _ = SendMessageTimeoutW(field, WM_GETTEXT, WPARAM(now.len()), LPARAM(now.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 1000, Some(&mut length));
            let now = String::from_utf16_lossy(&now[..length.min(now.len())]);
            // Only once it is there: the field then has the folder's own name.
            if now != sent && !now.is_empty() && sent.trim_end_matches('\\').ends_with(&now) && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(dialog).as_bool() {
                let button = GetDlgItem(Some(dialog), 1).unwrap_or_default();
                _ = PostMessageW(Some(dialog), WM_COMMAND, WPARAM(1), LPARAM(button.0 as isize));
                return;
            }
        }
    });
}

/// Takes the window to a folder. A name that was already typed there, as in a Save window, is put back afterwards,
/// so the one who saves only has to press Save.
pub fn give_folder(dialog: HWND, folder: &str) -> bool {
    unsafe {
        let Some(field) = name_field(dialog) else { return false };
        let mut name = [0u16; 520];
        let mut length = 0;
        _ = SendMessageTimeoutW(field, WM_GETTEXT, WPARAM(name.len()), LPARAM(name.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut length));
        if !give(dialog, folder) {
            return false;
        }
        if length > 0 && !name[..length.min(name.len())].contains(&(b'\\' as u16)) {
            let (dialog, field) = (dialog.0 as isize, field.0 as isize);
            let sent = wide(folder);
            std::thread::spawn(move || {
                // The window goes to the folder in its own time. Only when the folder's path has left the field is
                // that done, and if the field is then empty, the name goes back in.
                let (dialog, field) = (HWND(dialog as *mut _), HWND(field as *mut _));
                for _ in 0..40 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    if !IsWindowVisible(dialog).as_bool() {
                        return;
                    }
                    let mut now = [0u16; 520];
                    let mut length = 0;
                    _ = SendMessageTimeoutW(field, WM_GETTEXT, WPARAM(now.len()), LPARAM(now.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut length));
                    if now[..length.min(now.len())] != sent[..sent.len() - 1] {
                        if length == 0 {
                            _ = SendMessageTimeoutW(field, WM_SETTEXT, WPARAM(0), LPARAM(name.as_ptr() as isize), SMTO_ABORTIFHUNG, 3000, None);
                        }
                        return;
                    }
                }
            });
        }
        true
    }
}

impl Window {
    /// The bar at the bottom of the small window: the name when saving, then the button that does it and Cancel.
    pub(crate) fn paint_pick(&self) {
        let (c, look) = (&self.canvas, &self.look);
        let Some(pick) = &self.pick else { return };
        let r = rect(0., self.height - STATUS - self.pick_tall(), self.width, self.height - STATUS);
        c.fill(r, look.card, 0.);
        c.fill(rect(r.l, r.t, r.r, r.t + 1.), look.field_line, 0.);
        // What the program added to its own window, in the same order: the kind of file, tick boxes, choices, fields.
        for (i, (extra, place)) in pick.extras.iter().zip(self.extras_places().0).enumerate() {
            use crate::extras::Kind;
            let place = rect(place.l, r.t + place.t, place.r, r.t + place.b);
            let ink = if extra.enabled { look.text } else { look.faint };
            let (middle, over) = ((place.t + place.b) / 2., extra.enabled && self.is(Hot::Pick, 10 + i));
            match extra.kind {
                Kind::Label => c.text_in(&extra.text, place, Font::Body, ink, Align::Left, false),
                Kind::Check | Kind::Radio => {
                    let mark = rect(place.l, middle - 8., place.l + 16., middle + 8.);
                    let round = if extra.kind == Kind::Radio { 8. } else { crate::rules::corner::CONTROL };
                    if extra.on && extra.kind == Kind::Check {
                        c.fill(mark, if extra.enabled { look.accent } else { look.faint }, round);
                        c.icon(glyph::CHECK, mark, 10., look.on_accent);
                    } else {
                        c.fill(mark, if over { look.hover } else { look.field }, round);
                        c.stroke(mark, if over { look.dim } else { look.faint }, round, 1.);
                        if extra.on {
                            c.fill(mark.inset(4., 4.), if extra.enabled { look.accent } else { look.faint }, 4.);
                        }
                    }
                    c.text_in(&extra.text, rect(place.l + 24., place.t, place.r, place.b), Font::Body, ink, Align::Left, false);
                }
                Kind::Combo => {
                    self.text_box(place, false, over);
                    c.text_in(extra.items.get(extra.chosen).map_or("", |s| s.as_str()), rect(place.l + 10., place.t, place.r - 28., place.b), Font::Body, ink, Align::Left, false);
                    c.icon(glyph::CHEVRON_DOWN, rect(place.r - 26., place.t, place.r - 6., place.b), 9., look.dim);
                }
                Kind::Field => {
                    let editing = self.field == Some(Which::Extra) && self.extra_at == i;
                    self.text_box(place, editing, over);
                    let inner = rect(place.l + 8., place.t + 1., place.r - 6., place.b - 1.);
                    if editing {
                        self.extra_text.draw(c, look, inner, self.active, "");
                    } else {
                        c.text_in(&extra.text, inner, Font::Body, ink, Align::Left, false);
                    }
                }
            }
            if extra.kind != Kind::Label && extra.enabled {
                self.add(Hot::Pick, place, 10 + i, "");
            }
        }
        let r = rect(r.l, r.b - 52., r.r, r.b);
        // The button says what the program's own button says: "Export" stays "Export".
        let does: &str = match pick.button.to_lowercase().as_str() {
            "" | "save" | "open" => if pick.save { tr("Save") } else { tr("Open") },
            _ => &pick.button,
        };
        let mut right = r.r - 14.;
        for (id, label) in [(1, tr("Cancel")), (0, does)] {
            let wide = (c.measure(label, Font::Body) + 28.).max(86.);
            let button = rect(right - wide, r.t + 10., right, r.b - 10.);
            c.fill(button, if id == 0 { look.accent } else if self.is(Hot::Pick, id) { look.hover } else { look.field }, look.radius);
            if id == 1 {
                c.stroke(button, look.field_line, look.radius, 1.);
            }
            c.text_in(label, button, Font::Body, if id == 0 { look.on_accent } else { look.text }, Align::Center, false);
            self.add(Hot::Pick, button, id, "");
            right = button.l - 8.;
        }
        // What the program calls its window stands at the top, where there is room beside the tabs.
        let row = self.tab_row();
        let (from, to) = (row.start + row.each * self.tabs.len() as f32 + 56., row.start + row.room + 36.);
        if !pick.title.is_empty() && c.measure(&pick.title, Font::Body) + 8. < to - from {
            c.text_in(&pick.title, rect(from, 0., to, TITLE), Font::Body, if look.title.a > 0. { look.on_title } else { look.dim }, Align::Right, false);
        }
        {
            let words = if pick.folders { tr("Folder:") } else { tr("File name:") };
            let label = c.measure(words, Font::Body) + 12.;
            let field = rect(r.l + 14. + label, r.t + 10., right - 4., r.b - 10.);
            c.text_in(words, rect(r.l + 14., r.t, field.l - 8., r.b), Font::Body, look.text, Align::Left, false);
            let editing = self.field == Some(Which::Save);
            self.text_box(field, editing, self.is(Hot::Pick, 2));
            self.add(Hot::Pick, field, 2, "");
            self.save_name.draw(c, look, rect(field.l + 10., field.t + 1., field.r - 8., field.b - 1.), editing && self.active, if pick.save { tr("Name") } else { "" });
        }
    }

    /// Should the program have taken the keyboard back while its window was being put together, Kept takes it again.
    /// Only while the program itself is the one in front: someone who went to another program is left alone.
    pub(crate) fn pick_front(&mut self) {
        self.front_tries += 1;
        let Some(dialog) = self.pick.as_ref().map(|p| HWND(p.dialog as *mut _)) else { return self.stop_timer(T_FRONT) };
        unsafe {
            if !IsWindowVisible(dialog).as_bool() {
                return self.tidy_pick();
            }
            // Someone put Kept's window away, such as an assistant that hides the programs it does not work with. The
            // program would wait for a window nobody sees: the one of Windows comes back in its place.
            let owner = GetWindow(dialog, GW_OWNER).unwrap_or_default();
            if (!IsWindowVisible(self.hwnd).as_bool() || IsIconic(self.hwnd).as_bool()) && (owner.is_invalid() || !IsIconic(owner).as_bool()) {
                self.unseen += 1;
                if self.unseen >= 2 {
                    trace("Kept's window was put away: the window of Windows is back");
                    self.pick_back();
                }
                return;
            }
            self.unseen = 0;
            self.extras_look();
            if self.pick.is_none() {
                return;
            }
            if self.front_tries > 20 {
                return;
            }
            let front = GetForegroundWindow();
            let (mut theirs, mut in_front) = (0, 0);
            GetWindowThreadProcessId(dialog, Some(&mut theirs));
            GetWindowThreadProcessId(front, Some(&mut in_front));
            if front != self.hwnd && theirs == in_front {
                trace("the program took the keyboard back: Kept comes forward again");
                forward(self.hwnd, dialog);
            }
        }
    }

    /// The room the bar of the small window takes at the bottom: its buttons, and above them a row for each row of
    /// what the program added.
    pub(crate) fn pick_tall(&self) -> f32 {
        match &self.pick {
            None => 0.,
            Some(pick) if pick.extras.is_empty() => 52.,
            Some(_) => 52. + 6. + self.extras_places().1 * 36.,
        }
    }

    /// Where each addition of the program stands in the bar, from the bar's top edge, and how many rows they take.
    /// A label stays in the row of what it names.
    fn extras_places(&self) -> (Vec<Rect>, f32) {
        use crate::extras::Kind;
        let Some(pick) = &self.pick else { return (Vec::new(), 0.) };
        let c = &self.canvas;
        let wide = |e: &crate::extras::Extra| match e.kind {
            Kind::Label => c.measure(&e.text, Font::Body) + 2.,
            Kind::Check | Kind::Radio => c.measure(&e.text, Font::Body) + 26.,
            Kind::Combo => (e.items.iter().map(|i| c.measure(i, Font::Body)).fold(0., f32::max) + 44.).clamp(120., (self.width - 28.).min(320.)),
            Kind::Field => 110.,
        };
        let (mut places, mut x, mut row) = (Vec::new(), 14f32, 0f32);
        for (i, e) in pick.extras.iter().enumerate() {
            let w = wide(e);
            // A label and the thing after it go to the next row together.
            let with_next = if e.kind == Kind::Label { pick.extras.get(i + 1).map_or(0., |n| 8. + wide(n)) } else { 0. };
            if x > 14. && x + w + with_next > self.width - 14. {
                (x, row) = (14., row + 1.);
            }
            places.push(rect(x, 8. + row * 36., x + w, 8. + row * 36. + 28.));
            x += w + if e.kind == Kind::Label { 8. } else { 20. };
        }
        (places, row + 1.)
    }

    /// For the checks: where each addition stands on the screen, written to the trace.
    pub(crate) fn extras_told(&self) {
        if std::env::var_os("KEPT_TRACE").is_none() {
            return;
        }
        let Some(pick) = &self.pick else { return };
        trace(&format!("KIND [{}] only [{}] folders {} title [{}]", pick.kind, pick.only.join(";"), pick.folders, pick.title));
        let top = self.height - STATUS - self.pick_tall();
        for (e, r) in pick.extras.iter().zip(self.extras_places().0) {
            let at = self.to_screen(dot((r.l + r.r) / 2., top + (r.t + r.b) / 2.));
            trace(&format!("EXTRA {:?} {} {} [{}] on={} chosen={} enabled={}", e.kind, at.x, at.y, e.text, e.on, e.chosen, e.enabled));
        }
    }

    pub(crate) fn extra_is_field(&self, i: usize) -> bool {
        self.pick.as_ref().and_then(|p| p.extras.get(i)).is_some_and(|e| e.kind == crate::extras::Kind::Field)
    }

    /// Typing begins in a field of the program.
    pub(crate) fn extra_edit(&mut self, i: usize) {
        if self.field == Some(Which::Extra) && self.extra_at == i {
            return;
        }
        self.focus(None);
        let text = self.pick.as_ref().and_then(|p| p.extras.get(i)).map(|e| e.text.clone()).unwrap_or_default();
        self.extra_text.set(&text, true);
        self.extra_at = i;
        self.focus(Some(Which::Extra));
    }

    /// What was typed goes into the program's own field.
    pub(crate) fn extra_flush(&mut self) {
        let text = self.extra_text.text();
        let Some((h, before)) = self.pick.as_ref().and_then(|p| p.extras.get(self.extra_at)).map(|e| (e.h, e.text.clone())) else { return };
        if text == before {
            return;
        }
        let took = crate::extras::write(h, &text);
        self.extras_again(took, &|_| true);
    }

    /// What the program's window has now is what Kept shows. A program that greys, hides, renames or adds a part is
    /// followed; when it did not answer, everything stays as it was.
    fn extras_take(&mut self, read: crate::extras::Read) {
        let typing = self.field == Some(Which::Extra);
        let Some(pick) = self.pick.as_mut() else { return };
        if !read.sound || (pick.extras == read.extras && pick.button == read.button && pick.kind == read.kind) {
            return;
        }
        let other = (pick.kind != read.kind).then(|| crate::files::patterns(&read.kind).unwrap_or_default());
        pick.kind = read.kind;
        let at = pick.extras.get(self.extra_at).map(|e| e.h);
        (pick.extras, pick.button) = (read.extras, read.button);
        if typing {
            // The field somebody types in may stand elsewhere now, or be gone or greyed.
            match pick.extras.iter().position(|e| Some(e.h) == at && e.kind == crate::extras::Kind::Field && e.enabled) {
                Some(i) => self.extra_at = i,
                None => self.field = None,
            }
        }
        self.redraw();
        self.extras_told();
        if let Some(only) = other {
            self.pick_show_only(only);
        }
    }

    /// Whether Kept shows a state that cannot be: two marks in a group that had one, or a part it does not know.
    fn extras_wrong(&self, read: &crate::extras::Read) -> bool {
        let Some(pick) = &self.pick else { return false };
        !read.known || read.extras.iter().any(|e| crate::extras::marked(&read.extras, e.group) > pick.marks.max(1))
    }

    /// After a change the program may change other parts: all of them are read again, once it is done. A change that
    /// did not take, or a state that cannot be, is never shown as if all were well: the program's window comes back.
    fn extras_again(&mut self, took: bool, right: &dyn Fn(&crate::extras::Read) -> bool) {
        let Some(dialog) = self.pick.as_ref().map(|p| HWND(p.dialog as *mut _)) else { return };
        let read = crate::extras::settled(dialog, &|r| right(r) && !self.extras_wrong(r));
        if !took || !read.sound || self.extras_wrong(&read) {
            trace(&format!("an option did not take (took {took}, answered {}, known {}): the window of Windows is back", read.sound, read.known));
            return self.pick_back();
        }
        self.extras_take(read);
    }

    /// Looks again a few times a second: a program may change its options by itself, or late.
    fn extras_look(&mut self) {
        let Some(dialog) = self.pick.as_ref().map(|p| HWND(p.dialog as *mut _)) else { return };
        if self.quiet > 0 {
            self.quiet -= 1;
            return;
        }
        let read = crate::extras::read(dialog);
        if !read.sound {
            self.quiet = 10; // busy: it is left in peace for a while
            return;
        }
        if self.extras_wrong(&read) {
            self.wrong += 1;
            if self.wrong >= 4 {
                trace("the options do not fit together: the window of Windows is back");
                self.pick_back();
            }
            return;
        }
        self.wrong = 0;
        self.extras_take(read);
    }

    /// A press on one of the program's additions: a tick box and a choice are pressed there, a list opens here.
    pub(crate) fn extra_click(&mut self, i: usize) {
        use crate::extras::Kind;
        let Some(extra) = self.pick.as_ref().and_then(|p| p.extras.get(i)).filter(|e| e.enabled).cloned() else { return };
        let h = extra.h;
        match extra.kind {
            Kind::Check => {
                let took = crate::extras::tick(h, !extra.on);
                self.extras_again(took, &|_| true);
            }
            Kind::Radio => {
                // Pressed as a person presses it: the others standing with it lose their mark by themselves, in some
                // programs a moment later. Where one keeps it, the choice is clicked once more.
                let crowded = |r: &[crate::extras::Extra]| crate::extras::marked(r, extra.group) > 1;
                let (before, dialog) = self.pick.as_ref().map(|p| (crowded(&p.extras), p.dialog)).unwrap_or_default();
                if extra.on && !before {
                    return;
                }
                let mut took = crate::extras::tick(h, true);
                if took && crowded(&crate::extras::settled(HWND(dialog as *mut _), &|r| !crowded(&r.extras)).extras) {
                    took = crate::extras::click(h, true);
                }
                self.extras_again(took, &|r| !crowded(&r.extras));
            }
            Kind::Combo => {
                let lines: Vec<crate::shell::Line> = extra.items.iter().enumerate().map(|(k, text)| crate::shell::check(3000 + k as u32, text, k == extra.chosen)).collect();
                let place = self.extras_places().0.get(i).copied().unwrap_or_default();
                let at = self.to_screen(dot(place.l, self.height - STATUS - self.pick_tall() + place.b + 2.));
                self.later(move |window| {
                    let id = crate::shell::popup(window, &lines, at);
                    if id >= 3000 {
                        let line = (id - 3000) as usize;
                        with(window, |w| w.extra_choose(h, line, &extra.items[line]));
                    }
                });
            }
            Kind::Field | Kind::Label => {}
        }
    }

    fn extra_choose(&mut self, h: isize, line: usize, words: &str) {
        let Some(pick) = self.pick.as_ref() else { return };
        // The list may have changed while it was open here: only a line that is still there is chosen.
        let Some(extra) = pick.extras.iter().find(|e| e.h == h && e.kind == crate::extras::Kind::Combo && e.enabled) else { return };
        if extra.items.get(line).is_none_or(|w| w != words) {
            return;
        }
        let (dialog, save) = (HWND(pick.dialog as *mut _), pick.save);
        let took = crate::extras::choose(h, line);
        self.extras_again(took, &|_| true);
        if self.pick.is_none() {
            return;
        }
        // Another kind of file gives the name another ending in the program's window: the name here follows.
        if save && let Some(field) = name_field(dialog) {
            let mut text = [0u16; 520];
            let mut length = 0;
            unsafe { _ = SendMessageTimeoutW(field, WM_GETTEXT, WPARAM(text.len()), LPARAM(text.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut length)) };
            let theirs = String::from_utf16_lossy(&text[..length.min(text.len())]);
            let (ending, mine) = (extension_of(leaf(&theirs)).to_string(), self.save_name.text());
            if !ending.is_empty() && !mine.is_empty() && !extension_of(&mine).eq_ignore_ascii_case(&ending) {
                // "Logo v1.2" has no ending yet: what follows its dot is part of the name.
                let ends = extension_of(&mine);
                let known = ends.len() <= 6 && ends.contains(|c: char| c.is_ascii_alphabetic());
                self.save_name.set(&format!("{}{ending}", if known { stem(&mine) } else { &mine }), false);
                if let Some(p) = self.pick.as_mut() {
                    p.named = self.save_name.text();
                }
            }
        }
        self.redraw();
    }

    /// Leaves out what the program does not want, as the window of Windows does: files of another kind, and every file
    /// when it asks for a folder. Folders stay, and shortcuts to them. Says how many were left out.
    pub(crate) fn pick_only(&self, tab: usize, items: &mut Vec<crate::files::Item>) -> usize {
        let Some(pick) = &self.pick else { return 0 };
        let t = &self.tabs[tab];
        if (pick.only.is_empty() && !pick.folders) || crate::net::root(&t.path) || crate::device::is(&t.path) {
            return 0;
        }
        let before = items.len();
        items.retain(|i| {
            if i.folder() || (!pick.folders && crate::files::fits(&i.name, &pick.only)) {
                return true;
            }
            extension_of(&i.name).eq_ignore_ascii_case(".lnk") && crate::shell::link_words(&t.path_of(i)).is_some_and(|(to, folder)| folder || (!pick.folders && crate::files::fits(leaf(&to), &pick.only)))
        });
        trace(&format!("LIST {} of {before} [{}]", items.len(), items.iter().take(12).map(|i| i.name.as_str()).collect::<Vec<_>>().join("|")));
        before - items.len()
    }

    /// What an empty list says when files were left out of it.
    pub(crate) fn pick_none(&self) -> String {
        let Some(pick) = &self.pick else { return String::new() };
        let endings: Vec<&str> = pick.only.iter().filter_map(|p| p.strip_prefix('*')).filter(|p| p.starts_with('.') && !p.contains(['*', '?'])).collect();
        match endings.len() {
            _ if pick.folders => tr("No folders here").into(),
            n if (1..=3).contains(&n) && n == pick.only.len() => trf("No {} files here", &[&endings.join(crate::words::comma())]),
            _ => tr("No files of this kind here").into(),
        }
    }

    /// Shows only these from now on, in every tab.
    fn pick_show_only(&mut self, only: Vec<String>) {
        let Some(pick) = self.pick.as_mut().filter(|p| p.only != only) else { return };
        trace(&format!("shows only [{}]", only.join(";")));
        pick.only = only;
        for i in 0..self.tabs.len() {
            self.load(i, true);
        }
    }

    /// The name in the strip is the file that is selected, as in the windows of Windows; several stand there in quotes.
    pub(crate) fn pick_follow(&mut self) {
        let Some(pick) = &self.pick else { return };
        let t = self.tab();
        let chosen: Vec<String> = t.items.iter().filter(|i| i.selected && i.folder() == pick.folders).map(|i| t.path_of(i)).collect();
        if chosen == pick.followed || t.packed || t.drives() {
            return;
        }
        let name = match &chosen[..] {
            [] => None,
            [one] => Some(leaf(one).to_string()),
            _ if pick.save => None,
            several => Some(several.iter().map(|p| format!("\"{}\"", leaf(p))).collect::<Vec<_>>().join(" ")),
        };
        // What no longer is selected leaves the name, unless something else was typed there or it is the name to save as.
        let gone = chosen.is_empty() && !pick.save && self.save_name.text() == pick.named;
        if let Some(pick) = self.pick.as_mut() {
            pick.followed = chosen;
            if name.is_some() || gone {
                pick.named = name.clone().unwrap_or_default();
            }
        }
        if let Some(name) = name {
            self.save_name.set(&name, false);
        } else if gone {
            self.save_name.set("", false);
        }
        self.redraw();
    }

    /// The button that does it.
    pub(crate) fn pick_button(&mut self) {
        let Some(pick) = &self.pick else { return };
        // What stands in the name counts, when it was typed; else what is selected in the list.
        let typed = self.save_name.text();
        if pick.save || (!typed.trim().is_empty() && (typed != pick.named || pick.followed.is_empty())) {
            self.answer_save();
        } else {
            self.pick_open();
        }
    }

    /// The button "Open": the files that are selected, or else the folder that is open (which is what a program that
    /// asks for a folder wants).
    pub fn pick_open(&mut self) {
        if matches!(self.field, Some(Which::Extra | Which::Save)) {
            self.focus(None); // what was typed in a field of the program goes there first
        }
        let Some(folders) = self.pick.as_ref().map(|p| p.folders) else { return };
        let chosen = self.tab().selected();
        let files: Vec<String> = chosen.iter().filter(|p| !is_folder(p)).cloned().collect();
        match &chosen[..] {
            [path, ..] if folders => self.answer_pick(Some(path)),
            [one] if files.is_empty() => self.go(one),
            [_] => {
                if let Some(at) = self.tab().items.iter().position(|i| i.selected) {
                    self.open(at, false);
                }
            }
            [_, ..] => {
                if let [one] = &files[..] {
                    self.answer_pick(Some(one));
                } else if !files.is_empty() {
                    let all: Vec<String> = files.iter().map(|f| format!("\"{f}\"")).collect();
                    self.hand_over(&all.join(" "));
                }
            }
            [] => {
                let folder = self.tab().path.clone();
                if folders && !folder.is_empty() {
                    self.answer_pick(Some(&folder));
                } else {
                    self.focus(Some(Which::Save));
                }
            }
        }
    }

    /// The small window has done its work and goes.
    fn pick_done(&mut self) {
        if self.small {
            self.later(|h| unsafe { _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) });
        }
        self.redraw();
    }

    /// Hands the chosen file or folder to the program that asked, or goes back to its own window.
    pub fn answer_pick(&mut self, path: Option<&str>) {
        if self.field == Some(Which::Extra) {
            self.focus(None); // what was typed in a field of the program goes there first
        }
        let Some(pick) = self.pick.take() else { return };
        if self.field == Some(Which::Save) {
            self.focus(None);
        }
        let dialog = HWND(pick.dialog as *mut _);
        match path {
            Some(path) if pick.folders && give(dialog, path) => press_again(dialog, path),
            Some(path) if std::path::Path::new(path).is_dir() && give_folder(dialog, path) => bring_back(dialog), // the name is typed and Save pressed there
            Some(path) if !std::path::Path::new(path).is_dir() && give(dialog, path) => {}
            Some(_) => {
                bring_back(dialog);
                unsafe { _ = SetForegroundWindow(dialog) }
                self.say(tr("That window did not take the file from Kept. Choose it there instead."), false);
            }
            // Nothing chosen: the program is told so, as with Cancel in the window of Windows.
            None => unsafe {
                _ = SetForegroundWindow(dialog);
                _ = PostMessageW(Some(dialog), WM_COMMAND, WPARAM(2), LPARAM(0));
            },
        }
        self.pick_done();
    }

    /// Takes what stands in the strip, as the windows of Windows do: a name, several in quotes, a whole path, a folder
    /// to go to, or a pattern such as *.png that leaves the rest out. Saving, the window of Windows gets the whole path
    /// and its own button is pressed: what it then has to ask, such as whether to replace a file, it asks itself.
    pub fn answer_save(&mut self) {
        if self.field == Some(Which::Extra) {
            self.focus(None); // what was typed in a field of the program goes there first
        }
        let Some((save, folders)) = self.pick.as_ref().map(|p| (p.save, p.folders)) else { return };
        let (folder, typed) = (self.tab().path.clone(), self.save_name.text().trim().to_string());
        if typed.is_empty() && !save {
            return self.pick_open();
        }
        // Straight from the web, which the window of Windows can do by itself.
        if !save && !folders && ["http://", "https://"].iter().any(|s| typed.get(..s.len()).is_some_and(|t| t.eq_ignore_ascii_case(s))) {
            return self.hand_over(&typed);
        }
        if save && typed.rsplit(['\\', '/']).next().is_some_and(|n| n.contains(['?', '"', '<', '>', '|']) || n.char_indices().any(|(i, c)| c == ':' && (i != 1 || typed.len() > 2))) && !(typed.len() > 2 && typed.starts_with('"') && typed.ends_with('"')) {
            return self.say(tr(crate::jobs::why_not("?")), false);
        }
        if !typed.contains(['\\', '/']) && typed.contains(['*', '?']) && !folders {
            let only = crate::files::patterns(&typed).unwrap_or_default();
            return self.pick_show_only(only);
        }
        let whole = typed.contains(['\\', '/', ':', '%']) || typed == "..";
        // "Poster" is enough for Poster.png, and so is the beginning of a name that only one has.
        if !save && !whole && !typed.starts_with('"') && (folder.is_empty() || !exists(&join(&folder, &typed))) {
            let low = typed.to_lowercase();
            let t = self.tab();
            let like = |fits: &dyn Fn(&str) -> bool| (0..t.items.len()).filter(|&i| fits(&t.items[i].name.to_lowercase())).collect::<Vec<_>>();
            let found = [like(&|n| n == low), like(&|n| stem(n) == low), like(&|n| n.starts_with(&low))].into_iter().find(|l| !l.is_empty()).unwrap_or_default();
            return match found[..] {
                [one] => {
                    self.focus(None);
                    self.select_only(one);
                    self.pick_open()
                }
                [] => self.say(&trf("{} is not there", &[&typed]), false),
                _ => self.say(&trf("Several files begin with \"{}\". Type the whole name.", &[&typed]), false),
            };
        }
        if !whole && (folder.is_empty() || self.tab().packed || !self.tab().query.is_empty()) {
            return self.say(tr("Open the folder to save in first."), false);
        }
        let place = |name: &str| {
            let name = crate::tools::filled(name).replace('/', "\\");
            match () {
                _ if name == ".." => parent(&folder).to_string(),
                _ if name.len() == 2 && name.ends_with(':') => format!("{name}\\"), // a drive, not the folder a program last used on it
                _ if name.starts_with("\\\\") || name.get(1..2) == Some(":") => name,
                _ if name.starts_with('\\') => format!("{}{name}", folder.get(..2).unwrap_or("")),
                _ if folder.is_empty() => name,
                _ => join(&folder, &name),
            }
        };
        // Several names in quotes: all of them, for a program that takes more than one.
        let quoted: Vec<&str> = typed.split('"').map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        if !save && typed.starts_with('"') && quoted.len() > 1 {
            if let Some(gone) = quoted.iter().find(|n| !exists(&place(n))) {
                return self.say(&trf("{} is not there", &[gone]), false);
            }
            let all: Vec<String> = quoted.iter().map(|n| format!("\"{}\"", place(n))).collect();
            self.focus(None);
            return self.hand_over(&all.join(" "));
        }
        let path = place(quoted.first().copied().unwrap_or_default());
        if is_folder(&path) {
            if folders {
                return self.answer_pick(Some(&path));
            }
            // A folder: Kept goes there, and the name to save as is back in the strip.
            let name = self.pick.as_ref().map(|p| p.named.clone()).filter(|_| save).unwrap_or_default();
            self.go(&path);
            self.save_name.set(&name, false);
            self.save_name.select(0, stem(&name).encode_utf16().count());
            return self.focus(Some(Which::Save));
        }
        if !good_name(leaf(&path)) {
            self.focus(Some(Which::Save));
            if !typed.is_empty() {
                return self.say(tr(crate::jobs::why_not(leaf(&path))), false);
            }
            return self.say(tr("Give the file a name first."), false);
        }
        if !is_folder(parent(&path)) {
            self.focus(Some(Which::Save));
            return self.say(&trf("{} is not there", &[parent(&path)]), false);
        }
        if !save && !exists(&path) {
            return self.say(&trf("{} is not there", &[leaf(&path)]), false);
        }
        self.focus(None);
        self.hand_over(&path);
    }

    /// Gives the window of Windows the name or names, presses its button, and is done.
    fn hand_over(&mut self, what: &str) {
        let Some(pick) = self.pick.take() else { return };
        let dialog = HWND(pick.dialog as *mut _);
        if !give(dialog, what) {
            bring_back(dialog);
            unsafe { _ = SetForegroundWindow(dialog) }
            self.say(tr("That window did not take the file from Kept. Choose it there instead."), false);
        }
        self.pick_done();
    }

    /// The window of Windows after all: it shows again and Kept steps back.
    pub fn pick_back(&mut self) {
        if let Some(pick) = self.pick.take() {
            bring_back(HWND(pick.dialog as *mut _));
        }
        if self.field == Some(Which::Save) {
            self.focus(None);
        }
        self.pick_done();
    }

    /// The window that asked is gone: nothing is waiting any more.
    pub(crate) fn tidy_pick(&mut self) {
        if self.pick.as_ref().is_some_and(|p| !unsafe { IsWindowVisible(HWND(p.dialog as *mut _)) }.as_bool()) {
            self.pick = None;
            if self.field == Some(Which::Save) {
                self.focus(None);
            }
            if self.small {
                self.later(|h| unsafe { _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) });
            }
        }
    }
}
