//! What a program put into its Open or Save window besides the file list: the kind of file to save as, an encoding,
//! tick boxes such as "Use Artboards", a choice between "All" and "Range", a field for the range.
//! Kept reads them once when the window shows and once after each change it makes itself, shows them in its own small
//! window, and passes every change to the real control with the messages Windows has for that. Nothing is put into
//! the program, and its window is never watched. A part Kept does not understand makes the whole window stay with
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

#[derive(Clone, Debug)]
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
}

#[derive(Default)]
pub struct Read {
    pub extras: Vec<Extra>,
    /// False when the window holds something Kept cannot show.
    pub known: bool,
    /// What the program wrote on the button that does it: "Save", "Export", "Open".
    pub button: String,
}

fn class_of(h: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut name) };
    String::from_utf16_lossy(&name[..n.max(0) as usize])
}

fn ask(h: HWND, message: u32, w: usize, l: isize) -> isize {
    let mut answer = 0usize;
    unsafe { _ = SendMessageTimeoutW(h, message, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, 1500, Some(&mut answer)) }
    answer as isize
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
        let old_own = (0x440..0x500).contains(&id) && !matches!(id, 0x470 | 0x441);
        if matches!(id, 1 | 2 | 9 | 1090 | 1148) || old_own {
            return true.into();
        }
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let mut place = RECT::default();
        _ = GetWindowRect(h, &mut place);
        let mut extra = Extra { h: h.0 as isize, kind: Kind::Label, text: String::new(), on: false, enabled: windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(h).as_bool(), items: Vec::new(), chosen: 0, at: ((place.top + place.bottom) / 2 / 20, place.left) };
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
            "Edit" => (extra.kind, extra.text) = (Kind::Field, words(h)),
            _ => seen.read.known = false,
        }
        seen.read.extras.push(extra);
    }
    true.into()
}

/// Everything the program added, in the order it stands there.
pub fn read(dialog: HWND) -> Read {
    let mut seen = Seen { dialog, read: Read { known: true, ..Default::default() }, types: None };
    unsafe { _ = EnumChildWindows(Some(dialog), Some(look), LPARAM(&mut seen as *mut _ as isize)) }
    let mut read = seen.read;
    if let Some(types) = seen.types
        && let Some((items, chosen)) = combo(types)
        && items.len() > 1
    {
        // First in the row, with the words Windows uses for it.
        read.extras.push(Extra { h: types.0 as isize, kind: Kind::Label, text: crate::words::tr("Save as type:").to_string(), on: false, enabled: true, items: Vec::new(), chosen: 0, at: (i32::MIN, 0) });
        read.extras.push(Extra { h: types.0 as isize, kind: Kind::Combo, text: String::new(), on: false, enabled: true, items, chosen, at: (i32::MIN, 1) });
    }
    read.extras.sort_by_key(|e| e.at);
    // A list with a single line leaves nothing to choose: it goes, with the label before it.
    while let Some(i) = read.extras.iter().position(|e| e.kind == Kind::Combo && e.items.len() < 2) {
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
    read
}

/// Whether the program's window can go through Kept: nothing in it that Kept cannot show.
pub fn understood(dialog: HWND) -> bool {
    read(dialog).known
}

/// Ticks a box or a choice, or takes the tick away, the way a person does: the box gets the keyboard for a moment
/// and the space bar is pressed. Where that does not take, the box is set directly and its window told.
pub fn tick(h: isize, on: bool, tell: bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;
    let w = HWND(h as *mut _);
    let is = |w: HWND| ask(w, BM_GETCHECK, 0, 0) == 1;
    if tell && is(w) != on {
        press(w, &[VK_SPACE], &|| is(w) == on);
    }
    if is(w) != on {
        ask(w, BM_SETCHECK, on as usize, 0);
        if tell && let Ok(parent) = unsafe { GetParent(w) } {
            let id = unsafe { GetDlgCtrlID(w) } as usize & 0xFFFF;
            ask(parent, WM_COMMAND, id, h); // BN_CLICKED
        }
    }
}

/// Keys pressed in a part of the program's window as a person would press them. A program only believes a choice
/// that was really made in its window: for a moment that part has the keyboard, then it goes back to where it was.
fn press(h: HWND, keys: &[windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY], done: &dyn Fn() -> bool) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, SetFocus, VIRTUAL_KEY};
    unsafe {
        let before = GetForegroundWindow();
        let dialog = GetAncestor(h, GA_ROOT);
        let (ours, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(h, None));
        _ = AttachThreadInput(ours, theirs, true);
        _ = SetForegroundWindow(dialog);
        _ = SetFocus(Some(h));
        let key = |k: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } } };
        let all: Vec<INPUT> = keys.iter().flat_map(|k| [key(*k, false), key(*k, true)]).collect();
        SendInput(&all, size_of::<INPUT>() as i32);
        // The program takes the keys in its own time: a short wait, until it shows what was asked.
        for _ in 0..40 {
            windows::Win32::System::Threading::Sleep(25);
            if done() {
                break;
            }
        }
        _ = AttachThreadInput(ours, theirs, false);
        _ = SetForegroundWindow(before);
    }
}

/// Another line of a list. A program only believes a choice that was really made in its window, so it is made
/// there: for a moment the list has the keyboard, the keys Home and Down are pressed as a person would press them,
/// and the keyboard goes back to where it was. (Tried and proven in exactly this order; a gentler-looking order
/// left the keyboard with the program's hidden window.)
pub fn choose(h: isize, index: usize) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, SetFocus, VIRTUAL_KEY, VK_DOWN, VK_HOME};
    let h = HWND(h as *mut _);
    unsafe {
        let before = GetForegroundWindow();
        let dialog = GetAncestor(h, GA_ROOT);
        let (ours, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(h, None));
        _ = AttachThreadInput(ours, theirs, true);
        _ = SetForegroundWindow(dialog);
        _ = SetFocus(Some(h));
        let key = |k: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } } };
        let mut keys = vec![key(VK_HOME, false), key(VK_HOME, true)];
        for _ in 0..index {
            keys.extend([key(VK_DOWN, false), key(VK_DOWN, true)]);
        }
        SendInput(&keys, size_of::<INPUT>() as i32);
        // The program takes the keys in its own time: a short wait, until the list stands where it should.
        for _ in 0..40 {
            windows::Win32::System::Threading::Sleep(25);
            if ask(h, CB_GETCURSEL, 0, 0) == index as isize {
                break;
            }
        }
        _ = AttachThreadInput(ours, theirs, false);
        _ = SetForegroundWindow(before);
    }
    if ask(h, CB_GETCURSEL, 0, 0) != index as isize {
        // A list that did not follow the keys is set directly, and its window told.
        ask(h, CB_SETCURSEL, index, 0);
        if let Ok(parent) = unsafe { GetParent(h) } {
            let id = unsafe { GetDlgCtrlID(h) } as usize & 0xFFFF;
            ask(parent, WM_COMMAND, id | (9 << 16), h.0 as isize); // CBN_SELENDOK
            ask(parent, WM_COMMAND, id | (1 << 16), h.0 as isize); // CBN_SELCHANGE
        }
    }
}

/// Other words in a field. An edit field tells its window by itself that it changed.
pub fn write(h: isize, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    ask(HWND(h as *mut _), WM_SETTEXT, 0, wide.as_ptr() as isize);
}
