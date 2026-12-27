//! Kept for the Open and Save windows of other programs.
//! Nothing is put into those programs. Kept only notices that such a window opened, comes forward, and when a file is
//! chosen writes its path into the window's own name field and presses its own button. The window of Windows stays where
//! it is the whole time, so it is always there when Kept is not wanted or cannot reach it.
use crate::app::*;
use crate::base::*;
use crate::look::*;
use crate::window::*;
use crate::words::tr;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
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

/// Puts it back where it stood, in front.
pub fn bring_back(dialog: HWND) {
    let mut places = PLACES.lock().unwrap();
    let Some(at) = places.iter().position(|p| p.0 == dialog.0 as isize) else { return };
    let (_, x, y) = places.remove(at);
    drop(places);
    unsafe {
        if IsWindow(Some(dialog)).as_bool() {
            _ = SetWindowPos(dialog, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            _ = SetForegroundWindow(dialog);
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
fn trace(what: &str) {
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

/// Whether the program put something of its own into the window: a choice of encoding, "Use Artboards", a range of
/// pages. Kept cannot show those yet, and a file must never be saved with options nobody saw, so such a window stays
/// with Windows. Only looked at once, when the window shows; nothing is put into the program.
pub fn has_extras(dialog: HWND) -> bool {
    struct Seen {
        dialog: HWND,
        new_kind: bool,
        extras: bool,
    }
    extern "system" fn look(h: HWND, seen: LPARAM) -> BOOL {
        unsafe {
            let seen = &mut *(seen.0 as *mut Seen);
            if GetParent(h).ok() != Some(seen.dialog) {
                return true.into();
            }
            let (class, id) = (class_of(h), GetDlgCtrlID(h));
            if class == "DUIViewWndClassName" {
                seen.new_kind = true;
            }
            if !IsWindowVisible(h).as_bool() {
                return true.into();
            }
            let frame = matches!(class.as_str(), "DUIViewWndClassName" | "WorkerW" | "ToolbarWindow32" | "ScrollBar" | "SHELLDLL_DefView");
            // Windows numbers its own parts: Save or Open is 1, Cancel 2, Help 9, the name and the kind of file
            // with their labels 1148, 1090, 1136 and 1089, and in the older window everything from 0x400 on.
            let own = matches!(id, 1 | 2 | 9 | 1089 | 1090 | 1136 | 1148) || (0x440..0x500).contains(&id);
            // A plain button of the program (a browser's "Upload from mobile") and an empty label choose nothing
            // about the file, so they do not count.
            let style = GetWindowLongW(h, GWL_STYLE) as u32;
            let harmless = (class == "Button" && style & 0xF <= 1) || (class == "Static" && GetWindowTextLengthW(h) == 0);
            if !frame && !own && !harmless {
                seen.extras = true;
            }
        }
        true.into()
    }
    let mut seen = Seen { dialog, new_kind: false, extras: false };
    unsafe { _ = EnumChildWindows(Some(dialog), Some(look), LPARAM(&mut seen as *mut _ as isize)) }
    _ = seen.new_kind;
    seen.extras
}

pub fn is_file_window(h: HWND) -> bool {
    unsafe { IsWindowVisible(h).as_bool() && class_of(h) == "#32770" && GetDlgItem(Some(h), 1).is_ok() && name_field(h).is_some() }
}

extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != 0 || h.is_invalid() || !ON.load(Ordering::Relaxed) || class_of(h) != "#32770" {
        return;
    }
    trace(&format!("a dialog shows: {:?}", h.0));
    // Its parts are put in after it shows, and the first such window of a program takes seconds for that. A thread
    // of its own waits, so that the next window is not kept waiting.
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let h = HWND(h as *mut _);
        for _ in 0..60 {
            if is_file_window(h) {
                if has_extras(h) {
                    trace("the program has options of its own in it: left to Windows");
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
            windows::Win32::System::Threading::Sleep(80);
        }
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
            SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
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
    if let Some(field) = name_field(dialog) {
        unsafe {
            save = class_of(GetParent(GetParent(field).unwrap_or_default()).unwrap_or_default()) == "FloatNotifySink";
            let mut text = [0u16; 520];
            let mut length = 0;
            _ = SendMessageTimeoutW(field, WM_GETTEXT, WPARAM(text.len()), LPARAM(text.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut length));
            name = String::from_utf16_lossy(&text[..length.min(text.len())]);
        }
    }
    // A small window of its own. The windows that are open stay as they are. Saving begins in Downloads; a file to
    // open is looked for where the last one was chosen.
    let downloads = crate::shell::resolve("shell:Downloads", "");
    let folder = if save { downloads } else { Some(app().settings.pick_folder.clone()).filter(|f| is_folder(f)).or(downloads) }.unwrap_or_default();
    crate::window::SMALL.set(true);
    let made = Window::create(vec![(folder, None)]);
    crate::window::SMALL.set(false);
    trace(&format!("a window of Kept: {}", made.is_some()));
    let Some(window) = made else { return bring_back(dialog) };
    TAKEN.store(dialog.0 as isize, Ordering::Relaxed);
    with(window.hwnd(), |w| {
        w.pick = Some(Pick { dialog: dialog.0 as isize, program, save });
        w.save_window = save;
        if save {
            // As in the window of Windows: the name is ready to be typed over, up to its ending.
            let name = leaf(&name);
            w.save_name.set(name, false);
            w.save_name.select(0, stem(name).encode_utf16().count());
            w.focus(Some(Which::Save));
        }
        w.redraw();
    });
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
        let r = rect(0., self.height - STATUS - 52., self.width, self.height - STATUS);
        c.fill(r, look.card, 0.);
        c.fill(rect(r.l, r.t, r.r, r.t + 1.), look.field_line, 0.);
        let mut right = r.r - 14.;
        for (id, label) in [(1, tr("Cancel")), (0, if pick.save { tr("Save") } else { tr("Open") })] {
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
        if pick.save {
            let words = tr("File name:");
            let label = c.measure(words, Font::Body) + 12.;
            let field = rect(r.l + 14. + label, r.t + 10., right - 4., r.b - 10.);
            c.text_in(words, rect(r.l + 14., r.t, field.l - 8., r.b), Font::Body, look.text, Align::Left, false);
            let editing = self.field == Some(Which::Save);
            self.text_box(field, editing, self.is(Hot::Pick, 2));
            self.add(Hot::Pick, field, 2, "");
            self.save_name.draw(c, look, rect(field.l + 10., field.t + 1., field.r - 8., field.b - 1.), editing && self.active, tr("Name"));
        }
    }

    /// The button "Open": the file that is selected, or else the folder that is open (which is what a program that
    /// asks for a folder, or an older Save window, wants).
    pub fn pick_open(&mut self) {
        let chosen = self.tab().selected();
        match chosen.first() {
            Some(path) if is_folder(path) => {
                let path = path.clone();
                self.go(&path);
            }
            Some(path) => {
                let path = path.clone();
                self.answer_pick(Some(&path));
            }
            None => {
                let folder = self.tab().path.clone();
                if folder.is_empty() {
                    return;
                }
                self.answer_pick(Some(&folder));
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
        let Some(pick) = self.pick.take() else { return };
        if self.field == Some(Which::Save) {
            self.focus(None);
        }
        let dialog = HWND(pick.dialog as *mut _);
        match path {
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

    /// Saves under the name in the strip, in the folder that is open. The window of Windows gets the whole path and
    /// its own Save button is pressed: what it then has to ask, such as whether to replace a file, it asks itself.
    pub fn answer_save(&mut self) {
        let (folder, name) = (self.tab().path.clone(), self.save_name.text().trim().to_string());
        if folder.is_empty() || self.tab().packed || !self.tab().query.is_empty() {
            return self.say(tr("Open the folder to save in first."), false);
        }
        if !good_name(&name) {
            self.focus(Some(Which::Save));
            return self.say(tr("Give the file a name first."), false);
        }
        let Some(pick) = self.pick.take() else { return };
        self.focus(None);
        let dialog = HWND(pick.dialog as *mut _);
        if !give(dialog, &join(&folder, &name)) {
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
