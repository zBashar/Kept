//! What a program put into its Open or Save window besides the file list: the kind of file to save as, an encoding,
//! tick boxes such as "Use Artboards", a choice between "All" and "Range", a field for the range.
//! Kept shows them in its own small window and presses the real ones for every change. What it shows is always read from
//! there, after each change and a few times a second, never its own guess. Nothing is put into the program. A part Kept does not understand makes the whole window stay with
//! Windows: a file is never saved with a choice nobody saw.
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Label,
    Check,
    Radio,
    Combo,
    Field,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Extra {
    pub h: isize,
    pub kind: Kind,
    pub text: String,
    pub on: bool,
    pub enabled: bool,
    pub items: Vec<String>,
    pub chosen: usize,
    /// Where it stands in the program's window, for the order: top, then left.
    pub at: (i32, i32),
    /// Round choices with the same number belong together: one of them has the mark.
    pub group: isize,
}

#[derive(Default)]
pub struct Read {
    pub extras: Vec<Extra>,
    /// False when the window holds something Kept cannot show.
    pub known: bool,
    /// False when the program did not answer in time: what was read then is worth nothing.
    pub sound: bool,
    /// What the program wrote on the button that does it: "Save", "Export", "Open".
    pub button: String,
    /// The kind of file that is chosen, as the program words it: "Pictures (*.jpg;*.png)".
    pub kind: String,
}

fn class_of(h: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut name) };
    String::from_utf16_lossy(&name[..n.max(0) as usize])
}

thread_local! {
    /// The program did not answer: the rest of that reading is not asked for, so that Kept never waits long.
    static SILENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn ask(h: HWND, message: u32, w: usize, l: isize) -> isize {
    let mut answer = 0usize;
    if SILENT.get() || unsafe { SendMessageTimeoutW(h, message, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, 1000, Some(&mut answer)) }.0 == 0 {
        SILENT.set(true);
        return -1;
    }
    answer as isize
}

/// What is written in a field, exactly.
fn written(h: HWND) -> String {
    let mut text = [0u16; 1000];
    let n = ask(h, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize).clamp(0, text.len() as isize) as usize;
    String::from_utf16_lossy(&text[..n])
}

/// The words on a control, without the "&" that marks its key.
fn words(h: HWND) -> String {
    let mut text = [0u16; 300];
    let n = ask(h, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize).clamp(0, text.len() as isize) as usize;
    String::from_utf16_lossy(&text[..n]).replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&").trim().to_string()
}

fn combo(h: HWND) -> Option<(Vec<String>, usize)> {
    let count = ask(h, CB_GETCOUNT, 0, 0);
    if !(1..=80).contains(&count) {
        return None;
    }
    let mut items = Vec::new();
    for i in 0..count as usize {
        let length = ask(h, CB_GETLBTEXTLEN, i, 0);
        if !(0..400).contains(&length) {
            return None;
        }
        let mut text = [0u16; 402];
        let n = ask(h, CB_GETLBTEXT, i, text.as_mut_ptr() as isize).clamp(0, 400) as usize;
        items.push(String::from_utf16_lossy(&text[..n]));
    }
    // A list drawn by the program itself hands out no words: that one cannot be shown.
    if items.iter().all(|i| i.is_empty()) {
        return None;
    }
    Some((items, ask(h, CB_GETCURSEL, 0, 0).max(0) as usize))
}

struct Seen {
    dialog: HWND,
    read: Read,
    types: Option<HWND>,
    /// Counts the marks Windows sets where a new group begins.
    run: isize,
}

extern "system" fn look(h: HWND, seen: LPARAM) -> BOOL {
    unsafe {
        let seen = &mut *(seen.0 as *mut Seen);
        let parent = GetParent(h).unwrap_or_default();
        let class = class_of(h);
        // In a window of the newer kind Windows puts each part into a small box of its own (FloatNotifySink): the
        // name, the kinds of file, and after them whatever the program added. Round choices stand together in a
        // box inside such a box.
        let inside = class_of(parent);
        let boxed = inside == "FloatNotifySink" || (inside == "RadioButtonList" && GetParent(parent).is_ok_and(|p| class_of(p) == "FloatNotifySink"));
        if parent != seen.dialog && !boxed {
            return true.into();
        }
        if !boxed && GetWindowLongW(h, GWL_STYLE) as u32 & WS_GROUP.0 != 0 {
            seen.run += 1;
        }
        if boxed {
            if class == "RadioButtonList" {
                return true.into();
            }
            if class == "ComboBox" && GetWindow(h, GW_CHILD).is_ok() {
                return true.into(); // the name
            }
            // The first list nobody can type in is the kinds of file.
            if class == "ComboBox" && seen.types.is_none() {
                seen.types = Some(h);
                return true.into();
            }
        }
        let id = GetDlgCtrlID(h);
        // The window for opening keeps the kinds of file, and the words before them, beside the name.
        if !boxed && matches!(id, 0x470 | 0x441) {
            if class == "ComboBox" && IsWindowVisible(h).as_bool() {
                seen.types = Some(h);
            }
            return true.into();
        }
        if id == 1 && class == "Button" {
            seen.read.button = words(h);
        }
        if !IsWindowVisible(h).as_bool() {
            return true.into();
        }
        if matches!(class.as_str(), "DUIViewWndClassName" | "WorkerW" | "ToolbarWindow32" | "ScrollBar" | "SHELLDLL_DefView") {
            return true.into();
        }
        // Windows' own: the buttons, the name and its label, the label of the kinds, and the older window's list.
        let old_own = (0x440..0x500).contains(&id);
        if matches!(id, 1 | 2 | 9 | 1090 | 1148) || old_own {
            return true.into();
        }
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let mut place = RECT::default();
        _ = GetWindowRect(h, &mut place);
        let mut extra = Extra { h: h.0 as isize, kind: Kind::Label, text: String::new(), on: false, enabled: usable(h, seen.dialog), items: Vec::new(), chosen: 0, at: ((place.top + place.bottom) / 2 / 20, place.left), group: if boxed { parent.0 as isize } else { seen.run } };
        if boxed {
            // What Windows keeps in boxes stands in the order the program added it, whatever the boxes' places.
            extra.at = (1_000_000 + seen.read.extras.len() as i32, 0);
        }
        match class.as_str() {
            "Static" => {
                extra.text = words(h);
                if extra.text.is_empty() {
                    return true.into();
                }
            }
            "Button" => match style & 0xF {
                0 | 1 => return true.into(), // a plain button chooses nothing about the file
                2 | 3 => (extra.kind, extra.text, extra.on) = (Kind::Check, words(h), ask(h, BM_GETCHECK, 0, 0) == 1),
                4 | 9 => (extra.kind, extra.text, extra.on) = (Kind::Radio, words(h), ask(h, BM_GETCHECK, 0, 0) == 1),
                7 => return true.into(), // a frame around others
                _ => seen.read.known = false,
            },
            "ComboBox" if style & 3 == 3 => match combo(h) {
                Some((items, chosen)) => (extra.kind, extra.items, extra.chosen) = (Kind::Combo, items, chosen),
                None => seen.read.known = false,
            },
            "Edit" => {
                (extra.kind, extra.text) = (Kind::Field, written(h));
                extra.enabled &= style & ES_READONLY as u32 == 0;
            }
            _ => seen.read.known = false,
        }
        seen.read.extras.push(extra);
    }
    true.into()
}

/// Whether it can be used: neither greyed itself nor inside something that is.
fn usable(h: HWND, dialog: HWND) -> bool {
    let mut at = h;
    while at != dialog && !at.is_invalid() {
        if !unsafe { windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(at) }.as_bool() {
            return false;
        }
        at = unsafe { GetParent(at) }.unwrap_or_default();
    }
    true
}

/// How many round choices have the mark in the group of each. More than one, where there was one: something is wrong.
pub fn marked(extras: &[Extra], group: isize) -> usize {
    extras.iter().filter(|e| e.kind == Kind::Radio && e.on && e.group == group).count()
}

/// A group of one makes no sense: it belongs to the round choice before it. A field may stand between two, as after
/// "Range", anything else ends the row.
fn together(extras: &mut [Extra]) {
    let alone = |extras: &[Extra], g: isize| extras.iter().filter(|e| e.kind == Kind::Radio && e.group == g).count() == 1;
    let mut before: Option<usize> = None;
    for i in 0..extras.len() {
        match extras[i].kind {
            Kind::Field => {}
            Kind::Radio => {
                if let Some(b) = before
                    && extras[b].group != extras[i].group
                    && (alone(extras, extras[i].group) || alone(extras, extras[b].group))
                {
                    let (from, to) = if alone(extras, extras[i].group) { (i, extras[b].group) } else { (b, extras[i].group) };
                    extras[from].group = to;
                }
                before = Some(i);
            }
            _ => before = None,
        }
    }
}

/// Everything the program added, in the order it stands there.
pub fn read(dialog: HWND) -> Read {
    SILENT.set(false);
    let mut seen = Seen { dialog, read: Read { known: true, ..Default::default() }, types: None, run: 0 };
    unsafe { _ = EnumChildWindows(Some(dialog), Some(look), LPARAM(&mut seen as *mut _ as isize)) }
    let mut read = seen.read;
    // Only a Save window of the newer kind keeps the kinds in a box beside the name.
    let saves = seen.types.is_some_and(|t| unsafe { GetParent(t) }.is_ok_and(|p| class_of(p) == "FloatNotifySink"));
    if let Some(types) = seen.types
        && let Some((items, chosen)) = combo(types)
        && {
            read.kind = items.get(chosen).cloned().unwrap_or_default();
            // A single kind is worth a line only when it leaves files out: then it says why.
            items.len() > 1 || crate::files::patterns(&read.kind).is_some_and(|p| !p.is_empty())
        }
    {
        // First in the row, with the words Windows uses for it.
        read.extras.push(Extra { h: types.0 as isize, kind: Kind::Label, text: crate::words::tr(if saves { "Save as type:" } else { "Files of type:" }).to_string(), on: false, enabled: true, items: Vec::new(), chosen: 0, at: (i32::MIN, 0), group: 0 });
        read.extras.push(Extra { h: types.0 as isize, kind: Kind::Combo, text: String::new(), on: false, enabled: usable(types, dialog), items, chosen, at: (i32::MIN, 1), group: 0 });
    }
    read.extras.sort_by_key(|e| e.at);
    // A list with a single line leaves nothing to choose: it goes, with the label before it.
    while let Some(i) = read.extras.iter().position(|e| e.kind == Kind::Combo && e.items.len() < 2 && Some(e.h) != seen.types.map(|t| t.0 as isize)) {
        read.extras.remove(i);
        if i > 0 && read.extras[i - 1].kind == Kind::Label {
            read.extras.remove(i - 1);
        }
    }
    // A lone label of the kinds of file whose list has a single kind says nothing.
    let lists = read.extras.iter().filter(|e| e.kind != Kind::Label).count();
    if lists == 0 {
        read.extras.clear();
    }
    together(&mut read.extras);
    read.sound = !SILENT.replace(false);
    read
}

/// The options once the program is done with a change: some clear the other choice, grey a field or put in other
/// options a moment later. Two readings in a row must agree, and `right` must hold; after a while it is as it is.
pub fn settled(dialog: HWND, right: &dyn Fn(&Read) -> bool) -> Read {
    let mut last = read(dialog);
    let begun = std::time::Instant::now();
    for _ in 0..24 {
        if begun.elapsed().as_secs() >= 5 {
            break;
        }
        unsafe { windows::Win32::System::Threading::Sleep(60) };
        let now = read(dialog);
        let same = now.sound && last.sound && now.extras == last.extras;
        last = now;
        if same && right(&last) {
            break;
        }
    }
    last
}

/// Whether the program's window can go through Kept: nothing in it that Kept cannot show.
pub fn understood(dialog: HWND) -> bool {
    // A program still busy putting its window together gets a second and a third chance to answer.
    (0..3).map(|_| read(dialog)).find(|r| r.sound).is_some_and(|r| r.known)
}

/// Presses a box or a choice the way a person does: it gets the keyboard for a moment and the space bar is pressed,
/// and where that does not take, it is clicked. Never set from outside: a program believes only what was really
/// pressed, and the others of a group would keep their mark. Says whether it took.
pub fn tick(h: isize, on: bool) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;
    let w = HWND(h as *mut _);
    SILENT.set(false);
    let done = || ask(w, BM_GETCHECK, 0, 0) == (on as isize);
    done() || hold(w, || keys(&[VK_SPACE]), &done) || click(h, on)
}

/// The click alone, for a round choice that has its mark while another one kept its own.
pub fn click(h: isize, on: bool) -> bool {
    SILENT.set(false);
    let w = HWND(h as *mut _);
    hold(w, || unsafe { _ = PostMessageW(Some(w), BM_CLICK, WPARAM(0), LPARAM(0)) }, &|| ask(w, BM_GETCHECK, 0, 0) == (on as isize))
}

fn keys(keys: &[windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY]) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY};
    let key = |k: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } } };
    let all: Vec<INPUT> = keys.iter().flat_map(|k| [key(*k, false), key(*k, true)]).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

/// Something done in a part of the program's window as a person would do it. A program only believes a choice
/// that was really made in its window: for a moment that part has the keyboard, then it goes back to where it was.
/// (Tried and proven in exactly this order; a gentler-looking order left the keyboard with the hidden window.)
fn hold(h: HWND, act: impl FnOnce(), done: &dyn Fn() -> bool) -> bool {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId, Sleep};
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    unsafe {
        let before = GetForegroundWindow();
        let dialog = GetAncestor(h, GA_ROOT);
        let (ours, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(h, None));
        _ = AttachThreadInput(ours, theirs, true);
        _ = SetForegroundWindow(dialog);
        _ = SetFocus(Some(h));
        act();
        // The program takes it in its own time: a short wait, until it shows what was asked.
        let mut took = false;
        for _ in 0..40 {
            Sleep(25);
            SILENT.set(false); // busy with the change just now: it is asked again
            took = done();
            if took {
                break;
            }
        }
        _ = AttachThreadInput(ours, theirs, false);
        _ = SetForegroundWindow(before);
        took
    }
}

/// Another line of a list: the keys Home and Down, pressed in it. The list of the kinds of file does not follow the
/// keys in every window: then the line is set, and its window told the same as after a press. Says whether it took.
pub fn choose(h: isize, index: usize) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_HOME};
    let w = HWND(h as *mut _);
    SILENT.set(false);
    let mut all = vec![VK_HOME];
    all.resize(index + 1, VK_DOWN);
    let done = || ask(w, CB_GETCURSEL, 0, 0) == index as isize;
    if hold(w, || keys(&all), &done) {
        return true;
    }
    SILENT.set(false);
    ask(w, CB_SETCURSEL, index, 0);
    if let Ok(parent) = unsafe { GetParent(w) } {
        let id = unsafe { GetDlgCtrlID(w) } as usize & 0xFFFF;
        ask(parent, WM_COMMAND, id | (CBN_SELENDOK as usize) << 16, h);
        ask(parent, WM_COMMAND, id | (CBN_SELCHANGE as usize) << 16, h);
    }
    SILENT.set(false);
    done()
}

/// Other words in a field, and whether they are there. An edit field tells its window by itself that it changed; a
/// field that stands in the window itself also says that it was left, which is when many programs read it.
pub fn write(h: isize, text: &str) -> bool {
    let w = HWND(h as *mut _);
    SILENT.set(false);
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    ask(w, WM_SETTEXT, 0, wide.as_ptr() as isize);
    let took = written(w) == text;
    if let Ok(parent) = unsafe { GetParent(w) }
        && class_of(parent) == "#32770"
    {
        let id = unsafe { GetDlgCtrlID(w) } as usize & 0xFFFF;
        ask(parent, WM_COMMAND, id | (EN_KILLFOCUS as usize) << 16, h);
    }
    !SILENT.replace(false) && took
}
