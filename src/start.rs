//! Kept's own Start menu. It is a second, small run of the same program (`Kept.exe --start`) that waits for the Windows key:
//! pressed alone, the key opens this menu instead of the one of Windows. Held with another key (Windows + E, Windows + L)
//! it works as always. When this program is not running, Windows' own Start is back, so nothing can be left broken.
use crate::base::*;
use crate::field::Field;
use crate::files::Com;
use crate::look::*;
use crate::pictures::{self, Picture, Wanted};
use crate::settings::{Settings, folder, known_folder};
use crate::words::{arabic, tr};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{AttachThreadInput, CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS: PCWSTR = w!("KeptStart");
const WM_TOGGLE: u32 = WM_APP + 1;
const WM_ICON: u32 = WM_APP + 2;
const WM_APPS: u32 = WM_APP + 3;
/// The settings changed: read them again.
const WM_READ: u32 = WM_APP + 4;
const HOTKEY: i32 = 1;
/// Marks the keys this program presses itself, so that it does not answer to them.
const OURS: usize = 0x4B53_7472;
const WIDTH: f32 = 620.;
const HEIGHT: f32 = 660.;
const ROW: f32 = 40.;

// ---------------------------------------------------------------- on and off, used by Kept

pub fn is_on() -> bool {
    unsafe { FindWindowW(CLASS, None).is_ok() }
}

/// Makes the helper run when the settings give it something to do, now and with every sign-in, and end when they do not.
/// It reads the settings itself, so a change is enough. Answers whether it now is as the settings say.
/// A number that stands for this version, which the helper carries on its window.
fn version_mark() -> usize {
    crate::VERSION.bytes().fold(7usize, |all, b| all.wrapping_mul(31).wrapping_add(b as usize)) | 1
}

pub fn sync(settings: &Settings) -> bool {
    let wanted = settings.start || settings.win_e || !settings.hotkey.is_empty();
    crate::switch::start_with_windows("KeptStart", wanted.then(|| format!("\"{}\" --start", own_path())).as_deref());
    // A helper left over from the version before an update makes room for one of this version.
    unsafe {
        if wanted
            && let Ok(window) = FindWindowW(CLASS, None)
            && GetPropW(window, w!("KeptVersion")).0 as usize != version_mark()
        {
            _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            for _ in 0..40 {
                if !is_on() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
    if wanted && !is_on() {
        crate::shell::open_with(None, None, own_path(), "--start", "");
    } else if !wanted {
        unsafe {
            if let Ok(window) = FindWindowW(CLASS, None) {
                _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
    for _ in 0..40 {
        if is_on() == wanted {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if wanted && let Ok(window) = unsafe { FindWindowW(CLASS, None) } {
        unsafe { _ = PostMessageW(Some(window), WM_READ, WPARAM(0), LPARAM(0)) }
    }
    is_on() == wanted
}

// ---------------------------------------------------------------- the Windows key

static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static USED: AtomicBool = AtomicBool::new(false);
static MENU: AtomicIsize = AtomicIsize::new(0);
/// What the settings ask of the Windows key.
static START_ON: AtomicBool = AtomicBool::new(false);
static WIN_E_ON: AtomicBool = AtomicBool::new(false);

fn press(key: u16, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(key), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: OURS, ..Default::default() } } }
}

/// Windows shows this every key before any program gets it. It must be quick, and it only ever holds back one thing:
/// the letting go of a Windows key that was pressed alone.
unsafe extern "system" fn watch(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                if k.vkCode == VK_LWIN.0 as u32 || k.vkCode == VK_RWIN.0 as u32 {
                    if down {
                        if !WIN_DOWN.swap(true, Ordering::Relaxed) {
                            USED.store(false, Ordering::Relaxed);
                        }
                    } else if WIN_DOWN.swap(false, Ordering::Relaxed) && !USED.load(Ordering::Relaxed) && START_ON.load(Ordering::Relaxed) {
                        // Windows opens its Start when the key goes up with nothing in between. So a key that means nothing
                        // goes in between, and then the Windows key is let go by us.
                        let keys = [press(0xE8, false), press(0xE8, true), press(k.vkCode as u16, true)];
                        SendInput(&keys, size_of::<INPUT>() as i32);
                        _ = PostMessageW(Some(HWND(MENU.load(Ordering::Relaxed) as *mut _)), WM_TOGGLE, WPARAM(0), LPARAM(0));
                        return LRESULT(1);
                    }
                } else if down && WIN_DOWN.load(Ordering::Relaxed) {
                    let first = !USED.swap(true, Ordering::Relaxed);
                    // Windows + E, and nothing else held: Kept opens, and File Explorer does not hear of it.
                    if k.vkCode == 0x45 && WIN_E_ON.load(Ordering::Relaxed) && [VK_CONTROL, VK_SHIFT, VK_MENU].iter().all(|&key| GetAsyncKeyState(key.0 as i32) >= 0) {
                        if first {
                            _ = PostMessageW(Some(HWND(MENU.load(Ordering::Relaxed) as *mut _)), WM_HOTKEY, WPARAM(HOTKEY as usize), LPARAM(0));
                        }
                        return LRESULT(1);
                    }
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

// ---------------------------------------------------------------- what is on this PC

/// A program as Windows lists it: desktop programs and the ones from the Store alike.
#[derive(Clone, Default)]
pub struct Program {
    pub name: String,
    /// What Windows starts it by.
    pub id: String,
    /// For its icon.
    pub path: String,
    pub lower: String,
}

impl Program {
    /// After the name was given: how it is compared.
    pub fn set_name(&mut self) {
        self.lower = self.name.to_lowercase();
    }
}

/// Every program in the list of Windows (the same that its own Start shows), by name.
pub fn programs() -> Vec<Program> {
    let mut found: Vec<Program> = Vec::new();
    unsafe {
        let Ok(apps) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return found };
        let Ok(list) = apps.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return found };
        loop {
            let mut one = [None];
            let mut got = 0;
            if list.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map_or(String::new(), owned);
            let id = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map_or(String::new(), owned);
            let path = format!("shell:AppsFolder\\{id}"); // what Windows finds it by again, for the icon
            let lower = name.to_lowercase();
            // Removal programs and web links to a maker's site only stand in the way.
            if name.is_empty() || id.is_empty() || lower.contains("uninstall") || id.starts_with("http") {
                continue;
            }
            found.push(Program { name, id, path, lower });
        }
    }
    found.sort_by(|a, b| crate::files::compare_names(&a.name, &b.name));
    found.dedup_by(|a, b| a.id == b.id);
    found
}

/// Which programs fit what was typed, the best first. `uses` says how often each was started from here.
pub fn fitting(all: &[Program], typed: &str, uses: &HashMap<String, u32>) -> Vec<usize> {
    let typed = typed.trim().to_lowercase();
    let mut fit: Vec<(u8, u32, usize)> = Vec::new();
    for (i, p) in all.iter().enumerate() {
        let rank = if typed.is_empty() {
            0
        } else if p.lower.starts_with(&typed) {
            0
        } else if p.lower.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(&typed)) {
            1
        } else if p.lower.contains(&typed) {
            2
        } else {
            continue;
        };
        fit.push((rank, uses.get(&p.id).copied().unwrap_or(0), i));
    }
    // Among equals, what is used most comes first. The list is by name already.
    fit.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    fit.into_iter().map(|f| f.2).collect()
}

fn uses_file() -> String {
    join(&folder(), "start.txt")
}

pub fn read_uses(text: &str) -> HashMap<String, u32> {
    text.lines().filter_map(|l| l.split_once('\t')).filter_map(|(n, id)| Some((id.to_string(), n.parse().ok()?))).collect()
}

pub fn write_uses(uses: &HashMap<String, u32>) -> String {
    let mut lines: Vec<String> = uses.iter().map(|(id, n)| format!("{n}\t{id}")).collect();
    lines.sort();
    lines.join("\r\n")
}

// ---------------------------------------------------------------- the menu

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Program(usize),
    Chip(usize),
    Power(usize),
}

struct Chip {
    name: String,
    /// A folder opens in Kept, anything else is started.
    target: String,
    folder: bool,
}

struct Menu {
    hwnd: HWND,
    canvas: Canvas,
    look: Look,
    field: Field,
    all: Vec<Program>,
    shown: Vec<usize>,
    chosen: usize,
    scroll: f32,
    uses: HashMap<String, u32>,
    icons: HashMap<String, Option<ID2D1Bitmap>>,
    chips: Vec<Chip>,
    zones: Vec<(Rect, Act)>,
    hot: Option<Act>,
    /// Restart or shut down, after the first of two presses.
    armed: Option<usize>,
    /// Where the window stands when it is fully up.
    rest: (i32, i32),
}

thread_local! {
    static THE: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
    THE.with(|m| m.try_borrow_mut().ok().and_then(|mut m| m.as_mut().map(f)))
}

const POWER: [&str; 4] = ["Lock", "Sleep", "Restart", "Shut down"];
/// Their signs in the icon font of Windows.
const POWER_SIGNS: [u16; 4] = [0xE72E, 0xE708, 0xE777, 0xE7E8];

/// Moves the window from one height to another over some milliseconds, quick at first and slower at the end, one
/// step for each picture the screen shows.
fn slide(hwnd: HWND, x: i32, from: i32, to: i32, time: u64) {
    let began = std::time::Instant::now();
    loop {
        let part = (began.elapsed().as_millis() as f32 / time as f32).min(1.);
        let eased = 1. - (1. - part).powi(3);
        unsafe {
            _ = SetWindowPos(hwnd, None, x, from + ((to - from) as f32 * eased).round() as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            if part >= 1. {
                return;
            }
            if windows::Win32::Graphics::Dwm::DwmFlush().is_err() {
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
        }
    }
}

fn chips() -> Vec<Chip> {
    let mut chips = vec![Chip { name: crate::NAME.into(), target: String::new(), folder: true }];
    for (name, id) in [("Documents", &FOLDERID_Documents), ("Downloads", &FOLDERID_Downloads), ("Pictures", &FOLDERID_Pictures), ("Desktop", &FOLDERID_Desktop)] {
        let path = known_folder(id);
        if !path.is_empty() {
            chips.push(Chip { name: tr(name).into(), target: path, folder: true });
        }
    }
    // The tools that Kept knows, so that each is one press away.
    for tool in crate::tools::all() {
        if !tool.program.is_empty() && chips.len() < 9 {
            chips.push(Chip { name: tool.name, target: tool.program, folder: false });
        }
    }
    chips
}

impl Menu {
    fn redraw(&self) {
        unsafe { _ = InvalidateRect(Some(self.hwnd), None, false) }
    }

    fn filter(&mut self) {
        self.shown = fitting(&self.all, &self.field.text(), &self.uses);
        (self.chosen, self.scroll, self.armed) = (0, 0., None);
        self.redraw();
    }

    /// Reads again what may have changed since the last time: the look, the language, the tools.
    fn refresh(&mut self) {
        let settings = Settings::load();
        crate::words::choose(&settings.language);
        self.look = Look::read(&settings.theme);
        self.look.solid();
        _ = self.canvas.set_fonts(&settings.theme);
        self.chips = chips();
        self.uses = std::fs::read(uses_file()).map_or(HashMap::new(), |b| read_uses(&String::from_utf8_lossy(&b)));
        let window = Win::of(self.hwnd);
        std::thread::spawn(move || {
            let _com = Com::start();
            window.send(WM_APPS, 0, programs());
        });
    }

    fn show(&mut self) {
        self.refresh();
        self.field.set("", false);
        self.filter();
        unsafe {
            let mut area = RECT::default();
            _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as *mut _), Default::default());
            let s = self.canvas.scale();
            let (w, h) = (((WIDTH * s) as i32).min(area.right - area.left - 16), ((HEIGHT * s) as i32).min(area.bottom - area.top - 16));
            // Where the Start button is: in the middle on a new Windows, at the side when the person moved it there.
            let centered = crate::switch::number("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced", "TaskbarAl").unwrap_or(1) != 0;
            let gap = (12. * s) as i32;
            let x = if centered { (area.left + area.right - w) / 2 } else if arabic() { area.right - w - gap } else { area.left + gap };
            // It comes up from a little below, as the menu of Windows does.
            let (y, low) = (area.bottom - h - gap, (24. * s) as i32);
            self.rest = (x, y);
            _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y + low, w, h, SWP_SHOWWINDOW | SWP_NOACTIVATE);
            self.canvas.resize();
            self.paint();
            // Windows gives the keyboard only to the program in front. Being asked for by a key is not always enough for it,
            // so this joins the program that is in front for a moment.
            if !SetForegroundWindow(self.hwnd).as_bool() || GetForegroundWindow() != self.hwnd {
                let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
                let own = GetCurrentThreadId();
                _ = AttachThreadInput(own, front, true);
                _ = BringWindowToTop(self.hwnd);
                _ = SetForegroundWindow(self.hwnd);
                _ = AttachThreadInput(own, front, false);
            }
            _ = SetFocus(Some(self.hwnd));
            slide(self.hwnd, x, y + low, y, 180);
        }
        self.redraw();
    }

    fn hide(&mut self) {
        if self.visible() {
            let low = (24. * self.canvas.scale()) as i32;
            slide(self.hwnd, self.rest.0, self.rest.1, self.rest.1 + low, 110);
        }
        unsafe { _ = ShowWindow(self.hwnd, SW_HIDE) }
        self.armed = None;
    }

    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    fn start(&mut self, index: usize) {
        let Some(p) = self.shown.get(index).and_then(|&i| self.all.get(i)).cloned() else { return };
        *self.uses.entry(p.id.clone()).or_insert(0) += 1;
        _ = std::fs::write(uses_file(), write_uses(&self.uses));
        self.hide();
        crate::shell::open_with(None, None, &format!("shell:AppsFolder\\{}", p.id), "", "");
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Program(i) => self.start(i),
            Act::Chip(i) => {
                let Some(chip) = self.chips.get(i) else { return };
                let (target, is_folder) = (chip.target.clone(), chip.folder);
                self.hide();
                if is_folder {
                    crate::shell::open_with(None, None, own_path(), &if target.is_empty() { "--window".to_string() } else { format!("\"{target}\"") }, "");
                } else {
                    crate::shell::open_with(None, None, &target, "", "");
                }
            }
            Act::Power(i) => {
                // Restart and shut down end everything that is open, so they ask for a second press.
                if i >= 2 && self.armed != Some(i) {
                    self.armed = Some(i);
                    return self.redraw();
                }
                self.hide();
                match i {
                    0 => unsafe { _ = windows::Win32::System::Shutdown::LockWorkStation() },
                    1 => sleep(),
                    2 => _ = crate::shell::open_with(None, None, "shutdown.exe", "/r /t 0", ""),
                    _ => _ = crate::shell::open_with(None, None, "shutdown.exe", "/s /t 0", ""),
                }
            }
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        let count = self.shown.len();
        let page = ((HEIGHT - 200.) / ROW) as usize;
        match key {
            VK_ESCAPE if !self.field.is_empty() => {
                self.field.set("", false);
                self.filter();
            }
            VK_ESCAPE => self.hide(),
            VK_RETURN => self.start(self.chosen),
            VK_DOWN => self.chosen = (self.chosen + 1).min(count.saturating_sub(1)),
            VK_UP => self.chosen = self.chosen.saturating_sub(1),
            VK_NEXT => self.chosen = (self.chosen + page).min(count.saturating_sub(1)),
            VK_PRIOR => self.chosen = self.chosen.saturating_sub(page),
            _ => {
                if self.field.key(key) {
                    self.filter();
                }
                return;
            }
        }
        self.armed = None;
        self.scroll = self.scroll.min(self.chosen as f32 * ROW).max((self.chosen + 1) as f32 * ROW - self.list().h());
        self.redraw();
    }

    fn size(&self) -> (f32, f32) {
        let mut r = RECT::default();
        unsafe { _ = GetClientRect(self.hwnd, &mut r) }
        (r.right as f32 / self.canvas.scale(), r.bottom as f32 / self.canvas.scale())
    }

    /// Where the programs are listed.
    fn list(&self) -> Rect {
        let (w, h) = self.size();
        rect(12., 122., w - 12., h - 62.)
    }

    fn at(&self, l: LPARAM) -> Dot {
        let s = self.canvas.scale();
        let (x, y) = ((l.0 & 0xFFFF) as i16 as f32 / s, (l.0 >> 16 & 0xFFFF) as i16 as f32 / s);
        dot(if arabic() { self.size().0 - x } else { x }, y)
    }

    fn zone(&self, at: Dot) -> Option<Act> {
        self.zones.iter().rev().find(|z| z.0.has(at)).map(|z| z.1)
    }

    fn paint(&mut self) {
        let (w, h) = self.size();
        if w < 1. || h < 1. {
            return;
        }
        self.canvas.mirror(arabic(), w);
        if !self.canvas.begin(self.look.base) {
            return;
        }
        if self.canvas.lost.take() {
            self.icons.clear();
        }
        self.zones.clear();
        let (c, look) = (&self.canvas, &self.look);
        c.stroke(rect(0.5, 0.5, w - 0.5, h - 0.5), look.line, 8., 1.);

        // The search, which has the keyboard all the time.
        let search = rect(16., 16., w - 16., 56.);
        c.fill(search, look.field, look.radius + 2.);
        c.stroke(search, look.field_line, look.radius + 2., 1.);
        c.fill(rect(search.l + 8., search.b - 2., search.r - 8., search.b), look.accent, 1.);
        c.icon(glyph::SEARCH, rect(search.l + 8., search.t, search.l + 36., search.b), 12., look.dim);
        self.field.draw(c, look, rect(search.l + 40., search.t + 9., search.r - 12., search.b - 9.), true, tr("Type to find a program"));

        // Kept, the person's folders and the tools.
        let mut x = 16.;
        for (i, chip) in self.chips.iter().enumerate() {
            let wide = (c.measure(&chip.name, Font::Small) + 26.).min(150.);
            if x + wide > w - 16. {
                break;
            }
            let r = rect(x, 68., x + wide, 100.);
            let over = self.hot == Some(Act::Chip(i));
            c.fill(r, if over { look.hover } else { look.panel }, 16.);
            c.stroke(r, look.panel_line, 16., 1.);
            c.text_in(&chip.name, r, Font::Small, look.text, Align::Center, false);
            self.zones.push((r, Act::Chip(i)));
            x += wide + 8.;
        }
        c.line(dot(16., 111.5), dot(w - 16., 111.5), look.line, 1.);

        // The programs.
        let list = self.list();
        self.scroll = self.scroll.clamp(0., (self.shown.len() as f32 * ROW - list.h()).max(0.));
        let mut wanted = Vec::new();
        let px = (28. * c.scale()).round() as i32;
        c.push(list);
        let first = (self.scroll / ROW) as usize;
        let last = (((self.scroll + list.h()) / ROW) as usize + 1).min(self.shown.len());
        for n in first..last {
            let p = &self.all[self.shown[n]];
            let r = rect(list.l, list.t + n as f32 * ROW - self.scroll, list.r, list.t + (n + 1) as f32 * ROW - self.scroll);
            if n == self.chosen {
                c.fill(r.inset(0., 1.), look.selected, look.radius);
            } else if self.hot == Some(Act::Program(n)) {
                c.fill(r.inset(0., 1.), look.hover, look.radius);
            }
            let middle = (r.t + r.b) / 2.;
            let key = format!("{}|{px}", p.id);
            match self.icons.get(&key) {
                Some(Some(bitmap)) => c.image(bitmap, rect(r.l + 10., middle - 14., r.l + 38., middle + 14.), 1.),
                Some(None) => {}
                None => wanted.push(Wanted { key, path: p.path.clone(), size: px, ..Default::default() }),
            }
            c.text(&p.name, rect(r.l + 50., r.t, r.r - 12., r.b), Font::Body, look.text);
            self.zones.push((rect(r.l, r.t.max(list.t), r.r, r.b.min(list.b)), Act::Program(n)));
        }
        c.pop();
        if self.shown.is_empty() {
            let text = if self.all.is_empty() { tr("Reading the programs\u{2026}") } else { tr("No program is called that") };
            c.text_in(text, rect(list.l, list.t + 30., list.r, list.t + 60.), Font::Body, look.dim, Align::Center, false);
        }

        // Power, at the far end.
        c.line(dot(16., h - 55.5), dot(w - 16., h - 55.5), look.line, 1.);
        let mut x = w - 16.;
        for (i, name) in POWER.iter().enumerate().rev() {
            let armed = self.armed == Some(i);
            let text = if armed { tr("Press again") } else { tr(name) };
            let wide = c.measure(text, Font::Small) + 46.;
            let r = rect(x - wide, h - 44., x, h - 12.);
            let over = self.hot == Some(Act::Power(i));
            c.fill(r, if armed { look.danger } else if over { look.hover } else { look.panel }, 16.);
            c.stroke(r, look.panel_line, 16., 1.);
            let ink = if armed { look.on_accent } else { look.text };
            c.icon(POWER_SIGNS[i], rect(r.l + 10., r.t, r.l + 30., r.b), 13., if armed { ink } else if i == 3 { look.danger } else { look.dim });
            c.text_in(text, rect(r.l + 30., r.t, r.r - 12., r.b), Font::Small, ink, Align::Center, false);
            self.zones.push((r, Act::Power(i)));
            x -= wide + 8.;
        }
        c.text(tr("Esc closes"), rect(18., h - 44., x - 8., h - 12.), Font::Small, look.faint);
        if !self.canvas.end() {
            self.redraw();
        }
        if !wanted.is_empty() {
            pictures::want(Win::of(self.hwnd), WM_ICON, wanted);
        }
    }
}

/// Windows' own way to sleep, fetched only when asked for.
fn sleep() {
    unsafe {
        let Ok(power) = LoadLibraryW(w!("powrprof.dll")) else { return };
        if let Some(door) = GetProcAddress(power, s!("SetSuspendState")) {
            let suspend: unsafe extern "system" fn(u8, u8, u8) -> u8 = std::mem::transmute(door);
            suspend(0, 0, 0);
        }
    }
}

/// Takes from the settings what the keys should do. With nothing to do, the helper ends.
fn read_settings(h: HWND) {
    let settings = Settings::load();
    START_ON.store(settings.start, Ordering::Relaxed);
    WIN_E_ON.store(settings.win_e, Ordering::Relaxed);
    unsafe {
        _ = UnregisterHotKey(Some(h), HOTKEY);
        if let Some(keys) = crate::keys::combination(&settings.hotkey) {
            let held = if keys & crate::keys::CONTROL != 0 { MOD_CONTROL } else { Default::default() } | if keys & crate::keys::SHIFT != 0 { MOD_SHIFT } else { Default::default() } | if keys & crate::keys::ALT != 0 { MOD_ALT } else { Default::default() };
            _ = RegisterHotKey(Some(h), HOTKEY, held | MOD_NOREPEAT, keys & 0xFFFF);
        }
        if !settings.start && !settings.win_e && settings.hotkey.is_empty() {
            _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_READ => read_settings(h),
            // The person's own keys, or Windows + E: a window of Kept.
            WM_HOTKEY => _ = crate::shell::open_with(None, None, own_path(), "--window", ""),
            WM_TOGGLE => _ = with(|m| if m.visible() { m.hide() } else { m.show() }),
            WM_APPS => {
                let all = take::<Vec<Program>>(l);
                with(|m| {
                    if m.all.len() != all.len() || m.all.iter().zip(all.iter()).any(|(a, b)| a.id != b.id) {
                        m.all = *all;
                        m.filter();
                    }
                });
            }
            WM_ICON => {
                let p = take::<Picture>(l);
                with(|m| {
                    let bitmap = m.canvas.bitmap(&p);
                    m.icons.insert(p.key.clone(), bitmap);
                    m.redraw();
                });
            }
            WM_PAINT => {
                with(|m| m.paint());
                _ = ValidateRect(Some(h), None);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => _ = with(|m| m.canvas.resize()),
            // Anything else in front: the menu steps aside.
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => _ = with(|m| m.hide()),
            WM_KEYDOWN | WM_SYSKEYDOWN => _ = with(|m| m.key(VIRTUAL_KEY(w.0 as u16))),
            WM_CHAR => {
                with(|m| {
                    if m.field.char(w.0 as u16) {
                        m.filter();
                    }
                });
            }
            WM_MOUSEMOVE => {
                with(|m| {
                    let hot = m.zone(m.at(l));
                    if hot != m.hot {
                        m.hot = hot;
                        m.redraw();
                    }
                });
            }
            WM_LBUTTONUP => {
                with(|m| {
                    if let Some(act) = m.zone(m.at(l)) {
                        m.act(act);
                    }
                });
            }
            WM_MOUSEWHEEL => {
                with(|m| {
                    m.scroll -= (w.0 >> 16 & 0xFFFF) as i16 as f32 / 120. * ROW * 3.;
                    m.redraw();
                });
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DPICHANGED => _ = with(|m| m.redraw()),
            WM_CLOSE => _ = DestroyWindow(h),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, message, w, l),
        }
        LRESULT(0)
    }
}

/// The whole life of `Kept.exe --start`.
pub fn run() {
    unsafe {
        let _one = CreateMutexW(None, true, w!("Kept.Start"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        if windows::Win32::System::Ole::OleInitialize(None).is_err() {
            return;
        }
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let about = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: instance, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassExW(&about);
        let settings = Settings::load();
        crate::words::choose(&settings.language);
        let mut made = None;
        // Like Kept's own window: with a surface of its own where Windows can, an ordinary one where it cannot.
        for style in [WS_EX_NOREDIRECTIONBITMAP, WINDOW_EX_STYLE(0)] {
            let Ok(hwnd) = CreateWindowExW(style | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, w!("Kept Start"), WS_POPUP, 0, 0, 100, 100, None, None, Some(instance), None) else { continue };
            _ = SetPropW(hwnd, w!("KeptVersion"), Some(HANDLE(version_mark() as *mut _)));
            match Canvas::new(hwnd, &settings.theme) {
                Ok(canvas) => {
                    made = Some((hwnd, canvas));
                    break;
                }
                Err(_) => _ = DestroyWindow(hwnd),
            }
        }
        let Some((hwnd, canvas)) = made else { return };
        let round = 2u32; // rounded corners, on a Windows that has them
        _ = DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(33), &round as *const _ as *const _, 4);
        let mut look = Look::read(&settings.theme);
        look.solid();
        let menu = Menu { hwnd, canvas, look, field: Field::default(), all: Vec::new(), shown: Vec::new(), chosen: 0, scroll: 0., uses: HashMap::new(), icons: HashMap::new(), chips: Vec::new(), zones: Vec::new(), hot: None, armed: None, rest: (0, 0) };
        THE.with(|m| *m.borrow_mut() = Some(menu));
        with(|m| m.refresh());
        MENU.store(hwnd.0 as isize, Ordering::Relaxed);
        read_settings(hwnd);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(watch), Some(instance), 0);

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if let Ok(hook) = hook {
            _ = UnhookWindowsHookEx(hook);
        }
        std::process::exit(0); // a thread that fetches an icon must not keep it alive
    }
}
