//! What Windows and the other programs offer for files: the lines of their right-click menu.
//!
//! They come out of code of other programs that Windows loads into Kept, and some of it takes seconds the first time.
//! So it all happens on a thread of its own: it asks, reads the lines, and later does what was chosen. Kept's window
//! goes on drawing meanwhile, and a program that hangs holds up nothing but its own lines.
use crate::base::*;
use crate::pictures::Picture;
use crate::shell::Line;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// The lines of Windows are numbered from here on; everything below is Kept's own.
pub const FIRST: u32 = 5000;

/// One line as it is shown.
#[derive(Default, Clone)]
pub struct Entry {
    pub id: u32,
    pub text: String,
    /// The keys that do the same, at the end of the line.
    pub keys: String,
    /// The letter that chooses the line.
    pub letter: Option<char>,
    pub checked: bool,
    pub off: bool,
    /// What a double click would do.
    pub strong: bool,
    pub gap: bool,
    pub below: Below,
    pub picture: Option<Picture>,
    /// Its program draws the whole line itself, and `picture` is that drawing.
    pub whole: bool,
    pub logo: String,
    pub dot: Option<u32>,
}

#[derive(Default, Clone)]
pub enum Below {
    #[default]
    None,
    Ours(Vec<Entry>),
    /// Read when it opens: the menu of Windows it is, and the place of its line.
    Theirs(isize, usize),
}

impl Entry {
    pub fn of(l: &Line) -> Entry {
        let (text, keys) = l.text.split_once('\t').unwrap_or((&l.text, ""));
        Entry {
            id: l.id,
            text: text.into(),
            keys: keys.into(),
            checked: l.checked,
            off: l.off,
            strong: l.strong,
            gap: l.text.is_empty(),
            below: if l.below.is_empty() { Below::None } else { Below::Ours(l.below.iter().map(Entry::of).collect()) },
            logo: l.logo.clone(),
            dot: l.dot,
            ..Default::default()
        }
    }
    pub fn gap() -> Entry {
        Entry { gap: true, ..Default::default() }
    }
    /// A line that only says something.
    pub fn note(text: &str) -> Entry {
        Entry { text: text.into(), off: true, ..Default::default() }
    }
}

/// No dividing line at the start, at the end, or next to another.
pub fn tidy(entries: &mut Vec<Entry>) {
    let mut last = true;
    entries.retain(|e| {
        let keep = !(e.gap && last);
        if keep {
            last = e.gap;
        }
        keep
    });
    if entries.last().is_some_and(|e| e.gap) {
        entries.pop();
    }
}

/// Windows writes a line as "&Copy\tCtrl+C": the letter after "&" chooses it. In languages without Latin letters it
/// stands behind the words, "(&C)", which says nothing to a reader and is left out.
pub fn read_text(raw: &str) -> (String, String, Option<char>) {
    let (raw, keys) = raw.split_once('\t').unwrap_or((raw, ""));
    let (mut text, mut letter) = (String::new(), None);
    let mut letters = raw.chars().peekable();
    while let Some(c) = letters.next() {
        if c != '&' {
            text.push(c);
        } else if let Some(&next) = letters.peek() {
            letters.next();
            if next != '&' {
                letter = next.to_lowercase().next();
            }
            text.push(next);
        }
    }
    if let Some(l) = letter {
        let tail = format!("({})", l.to_uppercase());
        if let Some(at) = text.to_uppercase().rfind(&tail)
            && at > 0
            && text.is_char_boundary(at)
            && text[at..].len() <= tail.len() + 3
        {
            let rest = text.get(at + tail.len()..).unwrap_or("").to_string();
            text = format!("{}{rest}", text[..at].trim_end());
        }
    }
    (text.trim().into(), keys.trim().into(), letter)
}

/// What the menu is for.
#[derive(Clone, Default)]
pub struct About {
    pub folder: String,
    /// None: the empty room in the folder.
    pub paths: Vec<String>,
}

pub struct Answer {
    pub ticket: u64,
    pub entries: Vec<Entry>,
}

enum Ask {
    Menu { ticket: u64, to: Win, message: u32, about: About, more: bool, dark: bool },
    Below { ticket: u64, to: Win, message: u32, menu: isize, at: usize, dark: bool },
    Verb { id: u32, to: mpsc::Sender<String> },
    Do { id: u32, owner: Win, folder: String, at: POINT, control: bool, shift: bool },
}

#[derive(Clone)]
struct Worker {
    window: Win,
    /// Since when it is at work on something, in ticks. 0: it is free.
    busy: Arc<AtomicU64>,
}

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
const WM_ASK: u32 = WM_APP + 1;

/// The thread that asks. One that has been at something for a while is left to it, and a new one takes over.
fn worker(fresh: bool) -> Option<Worker> {
    let mut slot = WORKER.lock().ok()?;
    if let Some(w) = slot.as_ref() {
        let since = w.busy.load(Ordering::Relaxed);
        if !fresh || since == 0 || ticks().saturating_sub(since) < 1200 {
            return Some(w.clone());
        }
    }
    let (tell, told) = mpsc::channel();
    let busy = Arc::new(AtomicU64::new(0));
    let mark = busy.clone();
    std::thread::spawn(move || serve(tell, mark));
    let window = told.recv().ok().flatten()?;
    *slot = Some(Worker { window, busy });
    slot.clone()
}

pub fn ask(ticket: u64, to: Win, message: u32, about: About, dark: bool) {
    let more = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
    if let Some(w) = worker(true) {
        w.window.send(WM_ASK, 0, Ask::Menu { ticket, to, message, about, more, dark });
    }
}

pub fn ask_below(ticket: u64, to: Win, message: u32, menu: isize, at: usize, dark: bool) {
    if let Some(w) = worker(false) {
        w.window.send(WM_ASK, 0, Ask::Below { ticket, to, message, menu, at, dark });
    }
}

/// The name Windows has for what a line does, such as "delete". Empty: none. The window goes on working meanwhile.
pub fn verb(id: u32) -> String {
    let Some(w) = worker(false) else { return String::new() };
    let (to, answer) = mpsc::channel();
    w.window.send(WM_ASK, 0, Ask::Verb { id, to });
    let start = ticks();
    while ticks() - start < 3000 {
        match answer.try_recv() {
            Ok(verb) => return verb,
            Err(mpsc::TryRecvError::Disconnected) => break,
            Err(_) => {}
        }
        unsafe {
            MsgWaitForMultipleObjects(None, false, 5, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    PostQuitMessage(m.wParam.0 as i32);
                    return String::new();
                }
                _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    String::new()
}

pub fn carry_out(id: u32, owner: HWND, folder: &str, at: POINT) {
    let held = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
    if let Some(w) = worker(false) {
        w.window.send(WM_ASK, 0, Ask::Do { id, owner: Win::of(owner), folder: folder.into(), at, control: held(VK_CONTROL), shift: held(VK_SHIFT) });
    }
}

// ---------------------------------------------------------------- on the thread

struct Open {
    theirs: IContextMenu,
    menu: HMENU,
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { _ = DestroyMenu(self.menu) }
    }
}
thread_local! {
    static OPEN: RefCell<Option<std::rc::Rc<Open>>> = const { RefCell::new(None) };
    static BUSY: RefCell<Arc<AtomicU64>> = RefCell::default();
}

fn serve(tell: mpsc::Sender<Option<Win>>, busy: Arc<AtomicU64>) {
    unsafe {
        _ = OleInitialize(None);
        BUSY.set(busy);
        let instance = GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).unwrap_or_default();
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: w!("KeptEntries"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("KeptEntries"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None) else {
            _ = tell.send(None);
            return;
        };
        _ = tell.send(Some(Win::of(h)));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

extern "system" fn proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_ASK {
        let ask = unsafe { take::<Ask>(l) };
        let busy = BUSY.with_borrow(|b| b.clone());
        let before = busy.swap(ticks().max(1), Ordering::Relaxed);
        unsafe { answer(h, *ask) };
        busy.store(before, Ordering::Relaxed);
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(h, message, w, l) }
}

/// Windows' own name for what a line does.
unsafe fn name_of(one: &Open, id: u32) -> String {
    let mut name = [0u16; 128];
    let known = unsafe { one.theirs.GetCommandString((id - FIRST) as usize, GCS_VERBW, None, PSTR(name.as_mut_ptr() as *mut u8), 128) }.is_ok();
    if known { text(&name).to_lowercase() } else { String::new() }
}

unsafe fn answer(h: HWND, ask: Ask) {
    unsafe {
        let open = || OPEN.with_borrow(|o| o.clone());
        match ask {
            Ask::Menu { ticket, to, message, about, more, dark } => {
                OPEN.set(None);
                let theirs: Option<IContextMenu> = if about.paths.is_empty() {
                    crate::shell::folder_object(&about.folder).and_then(|f| f.CreateViewObject(h).ok())
                } else {
                    crate::shell::items(&about.paths).and_then(|i| i.BindToHandler(None, &BHID_SFUIObject).ok())
                };
                let mut entries = Vec::new();
                if let (Some(theirs), Ok(menu)) = (theirs, CreatePopupMenu()) {
                    let mut flags = CMF_NORMAL;
                    if more {
                        flags |= CMF_EXTENDEDVERBS;
                    }
                    if !about.paths.is_empty() {
                        flags |= CMF_CANRENAME | CMF_ITEMMENU;
                    }
                    let one = std::rc::Rc::new(Open { theirs, menu });
                    OPEN.set(Some(one.clone()));
                    _ = one.theirs.QueryContextMenu(menu, 0, FIRST, 0x7FFF, flags);
                    pass(&one.theirs, WM_INITMENUPOPUP, WPARAM(menu.0 as usize), LPARAM(0));
                    entries = read(&one, menu, dark);
                    // What Kept's own lines above do already is not said again.
                    let twice: &[&str] = if about.paths.is_empty() { &["paste", "undo", "redo"] } else { &["open", "kept", "opennewwindow", "opennewtab", "pintohome"] };
                    entries.retain(|e| e.gap || e.id < FIRST || !matches!(e.below, Below::None) || !twice.contains(&name_of(&one, e.id).as_str()));
                    if !about.paths.is_empty() {
                        entries.iter_mut().for_each(|e| e.strong = false);
                    }
                    // Kept has its own line for installing fonts.
                    if !about.paths.is_empty() && about.paths.iter().all(|p| crate::fonts::is_font(p)) {
                        entries.retain(|e| {
                            let words = e.text.replace(['&', '\u{200F}', '\u{200E}'], "");
                            e.id < FIRST || !matches!(e.below, Below::None) || !(name_of(&one, e.id) == "install" || words == "Install" || words == "\u{062A}\u{062B}\u{0628}\u{064A}\u{062A}")
                        });
                    }
                }
                to.send(message, 0, Answer { ticket, entries });
            }
            Ask::Below { ticket, to, message, menu, at, dark } => {
                let entries = open().map_or(Vec::new(), |one| {
                    let menu = HMENU(menu as *mut _);
                    pass(&one.theirs, WM_INITMENUPOPUP, WPARAM(menu.0 as usize), LPARAM(at as isize));
                    read(&one, menu, dark)
                });
                to.send(message, 0, Answer { ticket, entries });
            }
            Ask::Verb { id, to } => {
                let verb = open().map_or(String::new(), |one| name_of(&one, id));
                _ = to.send(verb);
            }
            Ask::Do { id, owner, folder, at, control, shift } => {
                let Some(one) = open() else { return };
                let place = self::h(&folder);
                let mut call = CMINVOKECOMMANDINFOEX {
                    cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                    fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE | SEE_MASK_ASYNCOK,
                    hwnd: owner.hwnd(),
                    lpVerb: PCSTR((id - FIRST) as usize as *const u8),
                    lpVerbW: PCWSTR((id - FIRST) as usize as *const u16),
                    lpDirectoryW: PCWSTR(place.as_ptr()),
                    nShow: SW_SHOWNORMAL.0,
                    ptInvoke: at,
                    ..Default::default()
                };
                if control {
                    call.fMask |= CMIC_MASK_CONTROL_DOWN;
                }
                if shift {
                    call.fMask |= CMIC_MASK_SHIFT_DOWN;
                }
                _ = one.theirs.InvokeCommand(&call as *const _ as *const CMINVOKECOMMANDINFO);
            }
        }
    }
}

/// Hands a message of a menu to the program whose lines it is about, as Windows does for a menu it shows itself.
unsafe fn pass(menu: &IContextMenu, message: u32, w: WPARAM, l: LPARAM) -> bool {
    unsafe {
        if let Ok(m) = menu.cast::<IContextMenu3>() {
            let mut result = LRESULT(0);
            m.HandleMenuMsg2(message, w, l, Some(&mut result)).is_ok()
        } else if let Ok(m) = menu.cast::<IContextMenu2>() {
            m.HandleMenuMsg(message, w, l).is_ok()
        } else {
            false
        }
    }
}

unsafe fn read(open: &Open, menu: HMENU, dark: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    unsafe {
        for i in 0..GetMenuItemCount(Some(menu)).max(0) {
            let mut words = vec![0u16; 1024];
            let mut m = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_BITMAP | MIIM_CHECKMARKS | MIIM_DATA | MIIM_STRING,
                dwTypeData: PWSTR(words.as_mut_ptr()),
                cch: words.len() as u32,
                ..Default::default()
            };
            if GetMenuItemInfoW(menu, i as u32, true, &mut m).is_err() {
                continue;
            }
            let is = |t: MENU_ITEM_TYPE| m.fType.0 & t.0 != 0;
            if is(MFT_SEPARATOR) {
                entries.push(Entry::gap());
                continue;
            }
            let (mut text, keys, letter) = read_text(&if m.cch > 0 { crate::base::text(&words) } else { String::new() });
            let own = is(MFT_OWNERDRAW);
            let state = |s: MENU_ITEM_STATE| m.fState.0 & s.0 != 0;
            let mut picture = if own {
                drawn(open, menu, &m, true, dark)
            } else if m.hbmpItem == HBMMENU_CALLBACK {
                drawn(open, menu, &m, false, dark)
            } else if m.hbmpItem.0 as usize > 16 {
                of_bitmap(m.hbmpItem)
            } else if !m.hbmpUnchecked.is_invalid() && !state(MFS_CHECKED) {
                of_bitmap(m.hbmpUnchecked) // how older programs give a line its picture
            } else {
                None
            };
            let whole = own && picture.is_some();
            if text.is_empty() && !whole {
                // Never lost: what it is called is asked of its program.
                text = help(open, m.wID);
                if text.is_empty() {
                    if m.hSubMenu.is_invalid() && picture.is_none() {
                        continue;
                    }
                    text = "\u{2026}".into();
                }
            }
            if whole && !text.is_empty() {
                picture = None; // it said its words too, so they can be written like all others
            }
            entries.push(Entry {
                id: m.wID,
                keys,
                letter,
                checked: state(MFS_CHECKED),
                off: state(MFS_DISABLED),
                strong: state(MFS_DEFAULT),
                below: if m.hSubMenu.is_invalid() { Below::None } else { Below::Theirs(m.hSubMenu.0 as isize, i as usize) },
                whole: whole && text.is_empty(),
                text,
                picture,
                ..Default::default()
            });
        }
    }
    tidy(&mut entries);
    entries
}

unsafe fn help(open: &Open, id: u32) -> String {
    if id < FIRST {
        return String::new();
    }
    let mut name = [0u16; 260];
    let known = unsafe { open.theirs.GetCommandString((id - FIRST) as usize, GCS_HELPTEXTW, None, PSTR(name.as_mut_ptr() as *mut u8), 260) }.is_ok();
    if known { text(&name) } else { String::new() }
}

/// Lets a program draw its line, or only the picture in front of it, and takes what it drew. It is drawn once on black
/// and once on white: what differs tells how see-through each dot is.
unsafe fn drawn(open: &Open, menu: HMENU, m: &MENUITEMINFOW, whole: bool, dark: bool) -> Option<Picture> {
    unsafe {
        let mut size = MEASUREITEMSTRUCT { CtlType: ODT_MENU, itemID: m.wID, itemData: m.dwItemData, ..Default::default() };
        if !pass(&open.theirs, WM_MEASUREITEM, WPARAM(0), LPARAM(&mut size as *mut _ as isize)) {
            return None;
        }
        let (w, h) = (size.itemWidth as i32 + if whole { 24 } else { 0 }, size.itemHeight as i32);
        if !(1..=1400).contains(&w) || !(1..=200).contains(&h) {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        let mut both = Vec::new();
        for back in [0u8, 255] {
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(None, &sheet(w, h), DIB_RGB_COLORS, &mut bits, None, 0) else { break };
            let all = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            all.fill(back);
            let was = SelectObject(dc, bitmap.into());
            let font = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(if dark { 0xFFFFFF } else { 0 }));
            let mut draw = DRAWITEMSTRUCT {
                CtlType: ODT_MENU,
                itemID: m.wID,
                itemAction: ODA_DRAWENTIRE,
                hwndItem: HWND(menu.0),
                hDC: dc,
                rcItem: RECT { left: 0, top: 0, right: w, bottom: h },
                itemData: m.dwItemData,
                ..Default::default()
            };
            if m.fState.0 & MFS_DISABLED.0 != 0 {
                draw.itemState = ODS_GRAYED;
            }
            pass(&open.theirs, WM_DRAWITEM, WPARAM(0), LPARAM(&mut draw as *mut _ as isize));
            _ = GdiFlush();
            both.push(all.to_vec());
            SelectObject(dc, font);
            SelectObject(dc, was);
            _ = DeleteObject(bitmap.into());
        }
        _ = DeleteDC(dc);
        let [black, white] = &both[..] else { return None };
        let pixels = see_through(black, white);
        pixels.chunks(4).any(|p| p[3] > 0).then(|| Picture { width: w, height: h, pixels, ..Default::default() })
    }
}

/// The colour and see-through part of a drawing, from how it looks on black and on white.
pub fn see_through(black: &[u8], white: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; black.len()];
    for ((o, b), w) in out.chunks_mut(4).zip(black.chunks(4)).zip(white.chunks(4)) {
        let less = (0..3).map(|i| w[i].saturating_sub(b[i])).min().unwrap_or(0);
        let a = 255 - less;
        for i in 0..3 {
            o[i] = b[i].min(a);
        }
        o[3] = a;
    }
    out
}

fn sheet(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }
}

unsafe fn of_bitmap(bitmap: HBITMAP) -> Option<Picture> {
    unsafe {
        let mut b = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _)) == 0 {
            return None;
        }
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
            return None;
        }
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let got = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as *mut _), &mut sheet(w, h), DIB_RGB_COLORS);
        _ = DeleteDC(dc);
        if got == 0 {
            return None;
        }
        clean(&mut pixels, b.bmBitsPixel == 32);
        Some(Picture { width: w, height: h, pixels, ..Default::default() })
    }
}

/// Makes a picture of another program one that can be laid on any ground: some carry how see-through they are, some
/// carry it without having worked it into the colours, and old ones stand on a colour that means "nothing here".
pub fn clean(pixels: &mut [u8], full: bool) {
    if full && pixels.chunks(4).any(|p| p[3] != 0) {
        if pixels.chunks(4).any(|p| p[..3].iter().any(|c| *c > p[3])) {
            for p in pixels.chunks_mut(4) {
                for i in 0..3 {
                    p[i] = (p[i] as u32 * p[3] as u32 / 255) as u8;
                }
            }
        }
        return;
    }
    let Some(corner) = pixels.get(..3).map(|c| [c[0], c[1], c[2]]) else { return };
    for p in pixels.chunks_mut(4) {
        if p[..3] == corner {
            p.fill(0);
        } else {
            p[3] = 255;
        }
    }
}
