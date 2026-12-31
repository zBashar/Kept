//! Kept's menus, drawn by Kept in the look that was chosen: the ones behind its buttons and the right-click menu.
//!
//! A menu is one or more small windows, one for each level. While it is open `track` reads every key and every move of
//! the mouse itself, and lets everything else go on: the files behind it keep loading and drawing. What Windows and
//! other programs add comes from `entries.rs`, a moment later if they are slow.
use crate::base::*;
use crate::describe;
use crate::entries::{self, About, Answer, Below, Entry};
use crate::look::*;
use crate::rules::{corner, gap, motion};
use crate::words::{arabic, tr};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS: PCWSTR = w!("KeptMenu");
const WM_ANSWER: u32 = WM_APP + 1;

/// Moves things on while something is changing.
const T_TICK: usize = 1;
/// The mouse has rested on a line: its own menu opens, or the one of another line closes.
const T_REST: usize = 2;
/// Looks whether another program came to the front.
const T_WATCH: usize = 3;
/// The other programs were given their moment.
const T_SHOW: usize = 4;

/// Where the pictures, the words and the arrow stand.
const PAD: f32 = gap::TINY;
const ICON: f32 = gap::NORMAL;
const WORDS: f32 = 40.;
const END: f32 = gap::ROOMY;
const SPLIT: f32 = 9.;
/// How much of a menu that is too tall says that there is more.
const EDGE: f32 = 20.;
const REST: u32 = 180;
const WAIT: u32 = 200;
const PATIENCE: u64 = 20_000;

/// A window for one level, kept for the next menu: making its surface takes longer than a menu may.
struct Pane {
    h: HWND,
    canvas: Canvas,
    look: Look,
    theme: Theme,
}

struct Level {
    pane: Pane,
    entries: Vec<Entry>,
    /// Where each line starts, and where the last one ends.
    tops: Vec<f32>,
    warm: Vec<f32>,
    /// On the screen, in its dots.
    place: RECT,
    width: f32,
    height: f32,
    scroll: f32,
    hot: Option<usize>,
    /// The line whose menu is open beside this one.
    opened: Option<usize>,
    born: u64,
    /// It has come in wholly.
    full: bool,
    /// It stands above the place it was asked at.
    up: bool,
}

thread_local! {
    static KEPT: RefCell<Vec<Pane>> = const { RefCell::new(Vec::new()) };
    static OPEN: Cell<bool> = const { Cell::new(false) };
}

extern "system" fn proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                _ = ValidateRect(Some(h), None);
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // An answer for a menu that has closed meanwhile.
            WM_ANSWER => {
                drop(take::<Answer>(l));
                LRESULT(0)
            }
            WM_GETOBJECT => describe::answer(h, w, l).unwrap_or_else(|| DefWindowProcW(h, message, w, l)),
            WM_NCDESTROY => {
                describe::forget(h);
                DefWindowProcW(h, message, w, l)
            }
            _ => DefWindowProcW(h, message, w, l),
        }
    }
}

impl Pane {
    fn new() -> Option<Pane> {
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let class = WNDCLASSW { style: CS_DROPSHADOW, lpfnWndProc: Some(proc), hInstance: instance, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: CLASS, ..Default::default() };
            RegisterClassW(&class);
            let theme = crate::app::app().settings.theme.clone();
            for style in [WS_EX_NOREDIRECTIONBITMAP, WINDOW_EX_STYLE(0)] {
                let h = CreateWindowExW(style | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, None, WS_POPUP, 0, 0, 16, 16, None, None, Some(instance), None).ok()?;
                match Canvas::new(h, &theme) {
                    Ok(canvas) if style.0 == 0 || canvas.glass() => {
                        let mut pane = Pane { h, canvas, look: Look::default(), theme };
                        pane.dress(None);
                        return Some(pane);
                    }
                    _ => _ = DestroyWindow(h),
                }
            }
            None
        }
    }

    /// Takes the look that is chosen now.
    fn dress(&mut self, theme: Option<Theme>) {
        let fresh = theme.is_none();
        if let Some(theme) = theme {
            if self.theme != theme {
                self.theme = theme;
                _ = self.canvas.set_fonts(&self.theme);
            }
        }
        let (was, look) = ((self.look.dark, self.look.glass, self.look.near, self.look.lens, self.look.panel_radius, self.look.sharp), Look::read(&self.theme));
        self.look = look;
        unsafe {
            if fresh || was != (look.dark, look.glass, look.near, look.lens, look.panel_radius, look.sharp) {
                let set = |which: DWMWINDOWATTRIBUTE, value: i32| DwmSetWindowAttribute(self.h, which, &value as *const _ as *const _, 4).is_ok();
                set(DWMWA_USE_IMMERSIVE_DARK_MODE, look.dark as i32);
                set(DWMWA_WINDOW_CORNER_PREFERENCE, if look.radius < 1. { DWMWCP_DONOTROUND.0 } else { DWMWCP_ROUND.0 });
                set(DWMWA_SYSTEMBACKDROP_TYPE, if look.glass && !look.sharp { DWMSBT_TRANSIENTWINDOW.0 } else { DWMSBT_NONE.0 });
                _ = DwmExtendFrameIntoClientArea(self.h, &if look.glass && !look.sharp { MARGINS { cyBottomHeight: 32000, ..Default::default() } } else { MARGINS::default() });
                // Windows shows glass only behind a window that is in use, which a menu never is.
                DefWindowProcW(self.h, WM_NCACTIVATE, WPARAM(1), LPARAM(-1));
            }
            self.canvas.set_glass(look.tints(&self.theme));
        }
        if !self.canvas.glass() {
            self.look.solid();
        }
    }

    /// What lies under the words. A menu has to read over anything, so its glass is thicker than the window's.
    fn ground(&self) -> Color {
        match (self.look.glass, self.look.lens) {
            (false, _) => self.look.card,
            (true, true) => self.look.clear,
            (true, false) => alpha(self.look.card, if self.look.sharp { 0.92 } else { 0.82 }),
        }
    }
}

/// Gets the first menu ready, so that it opens as fast as the later ones.
pub fn warm() {
    if !OPEN.get() && KEPT.with_borrow(|k| k.is_empty())
        && let Some(pane) = Pane::new()
    {
        KEPT.with_borrow_mut(|k| k.push(pane));
    }
}

/// What the mouse or a key did to the menu.
enum Step {
    Go,
    Close,
    Chosen(u32),
}

struct Menu {
    window: HWND,
    levels: Vec<Level>,
    at: POINT,
    /// The number of the last question, and for which line of which level it was. None: for the menu itself.
    ticket: u64,
    asked: Option<(u64, u64)>,
    waits: Option<(usize, usize, bool, u64)>,
    /// Before this time a click does nothing: the lines have just moved.
    still: u64,
    mouse: POINT,
    last: u64,
    room: f32,
}

/// Shows the lines at a place of the screen and answers with the number of the one that was chosen, 0 for none.
pub fn track(window: HWND, entries: Vec<Entry>, at: POINT, about: Option<About>) -> u32 {
    if OPEN.replace(true) {
        return 0;
    }
    let mut mouse = POINT::default();
    unsafe {
        _ = SetForegroundWindow(window);
        _ = GetCursorPos(&mut mouse);
    }
    let room = {
        let a = crate::app::app();
        let t = &a.settings.theme;
        [26., 30., 36.][t.room.min(2)] + (t.text - 1.).max(0.) * 14.
    };
    let mut menu = Menu { window, levels: Vec::new(), at, ticket: 0, asked: None, waits: None, still: 0, mouse, last: 0, room };
    let chosen = menu.run(entries, about);
    for level in menu.levels.drain(..).rev() {
        put_away(level.pane);
    }
    OPEN.set(false);
    chosen
}

fn put_away(pane: Pane) {
    unsafe {
        _ = ShowWindow(pane.h, SW_HIDE);
        for t in [T_TICK, T_REST, T_WATCH, T_SHOW] {
            _ = KillTimer(Some(pane.h), t);
        }
    }
    describe::note_menu(pane.h, None);
    KEPT.with_borrow_mut(|k| k.push(pane));
}

fn work_area(at: POINT) -> RECT {
    unsafe {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut m);
        m.rcWork
    }
}

/// Where a menu of this size goes. `beside`: the box it opens next to; else it hangs from the point `at`.
/// Answers its left upper corner, and whether it stands above the point.
pub fn place(area: RECT, size: (i32, i32), at: POINT, beside: Option<RECT>, mirrored: bool) -> (i32, i32, bool) {
    let (w, h) = size;
    let within = |v: i32, low: i32, high: i32| v.min(high).max(low);
    match beside {
        Some(b) => {
            let (right, left) = (b.right, b.left - w);
            let x = if mirrored {
                if left >= area.left { left } else { right }
            } else if right + w <= area.right {
                right
            } else {
                left
            };
            (within(x, area.left, area.right - w), within(at.y, area.top, area.bottom - h), false)
        }
        None => {
            let x = if mirrored { if at.x - w >= area.left { at.x - w } else { at.x } } else if at.x + w <= area.right { at.x } else { at.x - w };
            let up = at.y + h > area.bottom && at.y - h >= area.top;
            (within(x, area.left, area.right - w), within(if up { at.y - h } else { at.y }, area.top, area.bottom - h), up)
        }
    }
}

impl Menu {
    fn run(&mut self, mut entries: Vec<Entry>, about: Option<About>) -> u32 {
        entries::tidy(&mut entries);
        if !self.open(entries, None) {
            return 0;
        }
        let root = self.levels[0].pane.h;
        unsafe {
            SetTimer(Some(root), T_WATCH, 120, None);
            match about {
                Some(about) => {
                    self.ticket += 1;
                    self.asked = Some((self.ticket, ticks()));
                    entries::ask(self.ticket, Win::of(root), WM_ANSWER, about, self.levels[0].pane.look.dark);
                    SetTimer(Some(root), T_SHOW, WAIT, None);
                }
                None => self.show(0),
            }
            let front = GetForegroundWindow();
            let mut m = MSG::default();
            loop {
                match GetMessageW(&mut m, None, 0, 0).0 {
                    0 => {
                        PostQuitMessage(m.wParam.0 as i32); // it was for the program, which is ending
                        return 0;
                    }
                    -1 => return 0,
                    _ => {}
                }
                if !IsWindow(Some(self.window)).as_bool() {
                    DispatchMessageW(&m);
                    return 0;
                }
                match self.message(&m, front) {
                    Step::Go => {}
                    Step::Close => return 0,
                    Step::Chosen(id) => return id,
                }
            }
        }
    }

    fn message(&mut self, m: &MSG, front: HWND) -> Step {
        let ours = self.levels.iter().position(|l| l.pane.h == m.hwnd);
        unsafe {
            match m.message {
                WM_PAINT if ours.is_some() => {
                    _ = ValidateRect(Some(m.hwnd), None);
                    self.paint(ours.unwrap_or(0));
                }
                WM_TIMER if ours.is_some() => return self.timer(m.wParam.0, front),
                WM_ANSWER if ours.is_some() => {
                    let answer = *take::<Answer>(m.lParam);
                    self.answered(answer);
                }
                WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                    // Windows also sends one when a window opens under a mouse that rests.
                    if m.pt != self.mouse {
                        self.mouse = m.pt;
                        self.moved(m.pt);
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => match self.hit(m.pt) {
                    None => return Step::Close,
                    Some((level, Some(i))) if !matches!(self.levels[level].entries[i].below, Below::None) => {
                        if self.levels[level].opened != Some(i) {
                            self.open_below(level, i, false);
                        }
                    }
                    Some(_) => {}
                },
                WM_LBUTTONUP | WM_RBUTTONUP | WM_NCLBUTTONUP | WM_NCRBUTTONUP => {
                    if ticks() >= self.still
                        && let Some((level, Some(i))) = self.hit(m.pt)
                    {
                        let e = &self.levels[level].entries[i];
                        if matches!(e.below, Below::None) && !e.off {
                            return Step::Chosen(e.id);
                        }
                    }
                }
                WM_MOUSEWHEEL => {
                    if let Some((level, _)) = self.hit(m.pt) {
                        let notches = (m.wParam.0 >> 16 & 0xFFFF) as i16 as f32 / 120.;
                        self.scroll(level, -notches * self.room * 3.);
                        self.moved(m.pt);
                    }
                }
                WM_MBUTTONUP | WM_XBUTTONUP | WM_NCMBUTTONUP | WM_MOUSEHWHEEL => {}
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let key = VIRTUAL_KEY(m.wParam.0 as u16);
                    let step = self.key(key);
                    if matches!(step, Step::Go) && !matches!(key, VK_RETURN | VK_ESCAPE | VK_TAB | VK_SPACE) {
                        _ = TranslateMessage(m); // a letter comes back as one
                    }
                    return step;
                }
                WM_CHAR | WM_SYSCHAR => {
                    if let Some(c) = char::from_u32(m.wParam.0 as u32) {
                        return self.letter(c);
                    }
                }
                WM_KEYUP | WM_SYSKEYUP | WM_DEADCHAR | WM_CONTEXTMENU => {}
                _ => _ = DispatchMessageW(m),
            }
        }
        Step::Go
    }

    fn timer(&mut self, id: usize, front: HWND) -> Step {
        let root = self.levels[0].pane.h;
        let stop = |id: usize| unsafe { _ = KillTimer(Some(root), id) };
        match id {
            T_TICK => {
                if !self.tick() {
                    stop(T_TICK);
                }
            }
            T_REST => {
                stop(T_REST);
                self.rested();
            }
            T_SHOW => {
                stop(T_SHOW);
                // They take longer: our own lines are here already, and a line says that more is coming.
                if self.asked.is_some() {
                    let mut entries = std::mem::take(&mut self.levels[0].entries);
                    if !entries.is_empty() {
                        entries.push(Entry::gap());
                    }
                    entries.push(Entry::note(tr("Loading\u{2026}")));
                    self.fill(0, entries);
                    self.show(0);
                }
            }
            T_WATCH => {
                if unsafe { GetForegroundWindow() } != front {
                    return Step::Close;
                }
                let late = |since: u64| ticks().saturating_sub(since) > PATIENCE;
                if self.asked.is_some_and(|a| late(a.1)) {
                    self.asked = None;
                    self.levels[0].entries.pop();
                    let mut entries = std::mem::take(&mut self.levels[0].entries);
                    entries.push(Entry::note(tr("The other programs did not answer")));
                    self.fill(0, entries);
                    self.paint(0);
                }
                if self.waits.is_some_and(|a| late(a.3)) {
                    self.waits = None;
                }
            }
            _ => {}
        }
        Step::Go
    }

    fn answered(&mut self, answer: Answer) {
        if let Some((level, i, keys, _)) = self.waits
            && answer.ticket == self.ticket
        {
            self.waits = None;
            if self.levels.get(level).is_some_and(|l| i < l.entries.len()) {
                let entries = if answer.entries.is_empty() { vec![Entry::note(tr("Nothing here"))] } else { answer.entries };
                self.open_at(level, i, entries, keys);
            }
            return;
        }
        if self.asked.is_none_or(|a| a.0 != answer.ticket) {
            return;
        }
        self.asked = None;
        let shown = unsafe { IsWindowVisible(self.levels[0].pane.h) }.as_bool();
        let mut entries = std::mem::take(&mut self.levels[0].entries);
        if shown {
            entries.pop(); // the line that said that more is coming
        }
        if !entries.is_empty() && !entries.last().is_some_and(|e| e.gap) {
            entries.push(Entry::gap());
        }
        entries.extend(answer.entries);
        entries::tidy(&mut entries);
        if entries.is_empty() {
            entries.push(Entry::note(tr("Nothing here")));
        }
        let before = self.levels[0].place;
        self.fill(0, entries);
        if shown {
            if self.levels[0].place.top != before.top {
                self.still = ticks() + 350;
            }
            self.paint(0);
        } else {
            unsafe { _ = KillTimer(Some(self.levels[0].pane.h), T_SHOW) };
            self.show(0);
        }
    }

    // ------------------------------------------------------------ the windows

    /// Gets a window ready for these lines, not yet to be seen.
    fn open(&mut self, entries: Vec<Entry>, beside: Option<(usize, usize)>) -> bool {
        let theme = crate::app::app().settings.theme.clone();
        let Some(mut pane) = KEPT.with_borrow_mut(|k| k.pop()).or_else(Pane::new) else { return false };
        pane.dress(Some(theme));
        let level = Level { pane, entries: Vec::new(), tops: Vec::new(), warm: Vec::new(), place: RECT::default(), width: 0., height: 0., scroll: 0., hot: None, opened: None, born: 0, full: false, up: false };
        if let Some((from, i)) = beside {
            self.levels[from].opened = Some(i);
        }
        self.levels.push(level);
        self.fill(self.levels.len() - 1, entries);
        true
    }

    /// Gives a level its lines, its size and its place.
    fn fill(&mut self, index: usize, entries: Vec<Entry>) {
        let room = self.room;
        let beside = (index > 0).then(|| {
            let above = &self.levels[index - 1];
            let i = above.opened.unwrap_or(0);
            let s = above.pane.canvas.scale();
            let y = above.place.top + ((above.tops.get(i).copied().unwrap_or(0.) - above.scroll - PAD) * s) as i32;
            // The two overlap a little, so that the way from one to the other has no gap.
            let over = (gap::TINY * s) as i32;
            (RECT { left: above.place.left + over, right: above.place.right - over, ..above.place }, y)
        });
        let at = beside.map_or(self.at, |b| POINT { x: if arabic() { b.0.left } else { b.0.right }, y: b.1 });
        let area = work_area(at);
        let l = &mut self.levels[index];
        unsafe {
            if !IsWindowVisible(l.pane.h).as_bool() {
                // On its own screen it learns how large that one draws.
                _ = SetWindowPos(l.pane.h, None, at.x.clamp(area.left, area.right - 1), at.y.clamp(area.top, area.bottom - 1), 16, 16, SWP_NOACTIVATE | SWP_NOZORDER);
            }
        }
        let s = unsafe { GetDpiForWindow(l.pane.h) } as f32 / 96.;
        let c = &l.pane.canvas;
        let (mut words, mut keys, mut y) = (0f32, 0f32, PAD);
        l.tops.clear();
        for e in &entries {
            l.tops.push(y);
            y += if e.gap {
                SPLIT
            } else if let (true, Some(p)) = (e.whole, &e.picture) {
                words = words.max(p.width as f32 / s - WORDS + ICON);
                room.max(p.height as f32 / s + gap::TINY)
            } else {
                words = words.max(c.measure(&e.text, if e.strong { Font::Strong } else { Font::Body }));
                if !e.keys.is_empty() {
                    keys = keys.max(c.measure(&e.keys, Font::Small) + gap::LARGE);
                }
                if !matches!(e.below, Below::None) {
                    keys = keys.max(gap::LARGE);
                }
                room
            };
        }
        l.tops.push(y);
        let most = (area.right - area.left) as f32 / s - gap::HUGE;
        l.width = (WORDS + words + keys + END).clamp(168., 620f32.min(most));
        l.height = (y + PAD).min((area.bottom - area.top) as f32 / s - gap::ROOMY);
        l.warm = vec![0.; entries.len()];
        l.hot = l.hot.filter(|i| entries.get(*i).is_some_and(|e| !e.off && !e.gap));
        l.entries = entries;
        l.scroll = l.scroll.min((y + PAD - l.height).max(0.));
        let size = ((l.width * s).ceil() as i32, (l.height * s).ceil() as i32);
        let (x, top, up) = place(area, size, at, beside.map(|b| b.0), arabic());
        // One that is open already stays where its first line is, as long as it fits.
        l.up = up;
        l.place = RECT { left: x, top, right: x + size.0, bottom: top + size.1 };
        unsafe { _ = SetWindowPos(l.pane.h, None, x, top, size.0, size.1, SWP_NOACTIVATE | SWP_NOZORDER) };
        l.pane.canvas.resize();
    }

    /// The first picture is drawn before the window can be seen, so nothing flashes.
    fn show(&mut self, index: usize) {
        (self.levels[index].born, self.levels[index].full) = (ticks(), false);
        self.paint(index);
        unsafe {
            let h = self.levels[index].pane.h;
            _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.wake();
        describe::menu_opened(self.levels[index].pane.h);
    }

    fn wake(&mut self) {
        if self.last == 0 {
            self.last = ticks();
        }
        unsafe { SetTimer(Some(self.levels[0].pane.h), T_TICK, 10, None) };
    }

    /// Closes everything beyond this many levels.
    fn cut(&mut self, keep: usize) {
        while self.levels.len() > keep.max(1) {
            if let Some(level) = self.levels.pop() {
                put_away(level.pane);
            }
        }
        if let Some(last) = self.levels.last_mut() {
            last.opened = None;
        }
        self.waits = None;
    }

    fn open_below(&mut self, level: usize, i: usize, keys: bool) {
        self.cut(level + 1);
        self.set_hot(level, Some(i));
        match self.levels[level].entries[i].below.clone() {
            Below::None => {}
            Below::Ours(entries) => self.open_at(level, i, entries, keys),
            Below::Theirs(menu, at) => {
                self.ticket += 1;
                self.waits = Some((level, i, keys, ticks()));
                entries::ask_below(self.ticket, Win::of(self.levels[0].pane.h), WM_ANSWER, menu, at, self.levels[0].pane.look.dark);
            }
        }
    }

    fn open_at(&mut self, level: usize, i: usize, entries: Vec<Entry>, keys: bool) {
        self.cut(level + 1);
        self.levels[level].hot = Some(i);
        if self.open(entries, Some((level, i))) {
            let new = self.levels.len() - 1;
            if keys {
                self.levels[new].hot = self.next(new, None, true);
            }
            self.show(new);
            self.voice(if keys { new } else { level });
        }
    }

    // ------------------------------------------------------------ mouse and keys

    /// The level under this place of the screen, and its line.
    fn hit(&self, p: POINT) -> Option<(usize, Option<usize>)> {
        let level = self.levels.iter().rposition(|l| p.x >= l.place.left && p.x < l.place.right && p.y >= l.place.top && p.y < l.place.bottom)?;
        let l = &self.levels[level];
        if !unsafe { IsWindowVisible(l.pane.h) }.as_bool() {
            return None;
        }
        let y = (p.y - l.place.top) as f32 / l.pane.canvas.scale();
        if (l.above() && y < EDGE) || (l.more() && y > l.height - EDGE) {
            return Some((level, None));
        }
        let y = y + l.scroll;
        let i = (0..l.entries.len()).find(|&i| y >= l.tops[i] && y < l.tops[i + 1]).filter(|&i| !l.entries[i].gap);
        Some((level, i))
    }

    fn moved(&mut self, p: POINT) {
        let root = self.levels[0].pane.h;
        match self.hit(p) {
            None => {
                let last = self.levels.len() - 1;
                self.set_hot(last, None);
            }
            Some((level, i)) => {
                let i = i.filter(|&i| !self.levels[level].entries[i].off);
                self.set_hot(level, i);
                if self.levels[level].opened != i || self.levels.len() > level + 2 || (i.is_some() && self.levels[level].opened.is_none()) {
                    unsafe { SetTimer(Some(root), T_REST, REST, None) };
                } else {
                    unsafe { _ = KillTimer(Some(root), T_REST) };
                }
                // Where there is more above or below, the mouse at that end brings it.
                self.wake();
            }
        }
    }

    fn rested(&mut self) {
        let Some((level, i)) = self.hit(self.mouse) else { return };
        let Some(i) = i.filter(|&i| !self.levels[level].entries[i].off) else { return };
        if self.levels[level].opened == Some(i) {
            self.cut(level + 2);
            self.levels[level].opened = Some(i);
            return;
        }
        if self.waits.is_some_and(|w| (w.0, w.1) == (level, i)) {
            return;
        }
        if matches!(self.levels[level].entries[i].below, Below::None) {
            self.cut(level + 1);
            self.set_hot(level, Some(i));
        } else {
            self.open_below(level, i, false);
        }
    }

    fn set_hot(&mut self, level: usize, i: Option<usize>) {
        let l = &mut self.levels[level];
        // A line whose own menu is open stays lit while the mouse is on its way there.
        let i = i.or(l.opened);
        if l.hot != i {
            l.hot = i;
            self.wake();
            self.paint(level);
            self.voice(level);
        }
    }

    fn next(&self, level: usize, from: Option<usize>, down: bool) -> Option<usize> {
        let l = &self.levels[level];
        let n = l.entries.len();
        let good = |i: &usize| !l.entries[*i].gap && !l.entries[*i].off;
        match (from, down) {
            (None, true) => (0..n).find(good),
            (None, false) => (0..n).rev().find(good),
            (Some(f), true) => (f + 1..n).chain(0..f + 1).find(good),
            (Some(f), false) => (0..f).rev().chain((f..n).rev()).find(good),
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) -> Step {
        let level = self.levels.len() - 1;
        let hot = self.levels[level].hot;
        // In Arabic the next level is on the left.
        let key = match key {
            VK_LEFT if arabic() => VK_RIGHT,
            VK_RIGHT if arabic() => VK_LEFT,
            k => k,
        };
        match key {
            VK_DOWN | VK_UP | VK_HOME | VK_END | VK_TAB => {
                let back = key == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let to = match key {
                    VK_HOME => self.next(level, None, true),
                    VK_END => self.next(level, None, false),
                    _ => self.next(level, hot, key == VK_DOWN || (key == VK_TAB && !back)),
                };
                if let Some(i) = to {
                    unsafe { _ = KillTimer(Some(self.levels[0].pane.h), T_REST) };
                    self.levels[level].opened = None;
                    self.set_hot(level, Some(i));
                    self.reveal(level, i);
                }
            }
            VK_RIGHT => {
                if let Some(i) = hot
                    && !matches!(self.levels[level].entries[i].below, Below::None)
                {
                    self.open_below(level, i, true);
                }
            }
            VK_LEFT => {
                if level > 0 {
                    self.cut(level);
                    self.paint(level - 1);
                    self.voice(level - 1);
                }
            }
            VK_RETURN | VK_SPACE => {
                if let Some(i) = hot {
                    return self.press(level, i);
                }
            }
            VK_ESCAPE => {
                if level == 0 {
                    return Step::Close;
                }
                self.cut(level);
                self.paint(level - 1);
                self.voice(level - 1);
            }
            VK_MENU | VK_F10 | VK_LWIN | VK_RWIN => return Step::Close,
            _ => {}
        }
        Step::Go
    }

    fn press(&mut self, level: usize, i: usize) -> Step {
        let e = &self.levels[level].entries[i];
        if e.off || e.gap {
            return Step::Go;
        }
        if matches!(e.below, Below::None) {
            return Step::Chosen(e.id);
        }
        self.open_below(level, i, true);
        Step::Go
    }

    /// A letter chooses the line it belongs to. Where it belongs to several, it goes from one to the next.
    fn letter(&mut self, c: char) -> Step {
        let Some(c) = c.to_lowercase().next().filter(|c| c.is_alphanumeric()) else { return Step::Go };
        let level = self.levels.len() - 1;
        let l = &self.levels[level];
        let good = |i: &usize| !l.entries[*i].gap && !l.entries[*i].off;
        let mut found: Vec<usize> = (0..l.entries.len()).filter(good).filter(|&i| l.entries[i].letter == Some(c)).collect();
        if found.is_empty() {
            found = (0..l.entries.len()).filter(good).filter(|&i| fold(&l.entries[i].text).starts_with(&fold(&c.to_string()))).collect();
        }
        match found[..] {
            [] => Step::Go,
            [one] => {
                self.set_hot(level, Some(one));
                self.press(level, one)
            }
            _ => {
                let to = found.iter().copied().find(|&i| l.hot.is_none_or(|h| i > h)).unwrap_or(found[0]);
                self.set_hot(level, Some(to));
                self.reveal(level, to);
                Step::Go
            }
        }
    }

    fn reveal(&mut self, level: usize, i: usize) {
        let l = &self.levels[level];
        let (top, bottom) = (l.tops[i] - EDGE - PAD, l.tops[i + 1] + EDGE + PAD);
        let by = if top < l.scroll { top - l.scroll } else { (bottom - l.scroll - l.height).max(0.) };
        self.scroll(level, by);
    }

    fn scroll(&mut self, level: usize, by: f32) {
        let l = &mut self.levels[level];
        let most = (l.tops.last().copied().unwrap_or(0.) + PAD - l.height).max(0.);
        let to = (l.scroll + by).clamp(0., most);
        if to != l.scroll {
            l.scroll = to;
            self.paint(level);
        }
    }

    // ------------------------------------------------------------ drawing

    /// Moves on what is changing. False: nothing is any more.
    fn tick(&mut self) -> bool {
        let now = ticks();
        let step = (now.saturating_sub(std::mem::replace(&mut self.last, now)) as f32 / 1000.).min(0.05);
        let mut goes_on = false;
        if let Some((level, None)) = self.hit(self.mouse) {
            let l = &self.levels[level];
            let y = (self.mouse.y - l.place.top) as f32 / l.pane.canvas.scale();
            let by = if l.above() && y < EDGE { -1. } else if l.more() && y > l.height - EDGE { 1. } else { 0. };
            if by != 0. {
                self.scroll(level, by * step * 500.);
                goes_on = true;
            }
        }
        for i in 0..self.levels.len() {
            let l = &mut self.levels[i];
            // Until it was drawn once in full: on a slow PC the last picture can come late.
            let mut changed = !l.full;
            for (k, w) in l.warm.iter_mut().enumerate() {
                let to = if l.hot == Some(k) { 1f32 } else { 0. };
                if *w != to {
                    let by = step / if to > *w { motion::HOVER } else { motion::HOVER_OUT };
                    *w = if to > *w { (*w + by).min(1.) } else { (*w - by).max(0.) };
                    changed = true;
                }
            }
            if changed {
                goes_on = true;
                self.paint(i);
            }
        }
        if !goes_on {
            self.last = 0;
        }
        goes_on
    }

    fn paint(&mut self, index: usize) {
        let shown = (ticks().saturating_sub(self.levels[index].born) as f32 / 90.).clamp(0., 1.);
        self.levels[index].full = shown >= 1.;
        let l = &self.levels[index];
        let (c, look) = (&l.pane.canvas, &l.pane.look);
        let all = rect(0., 0., l.width, l.height);
        c.mirror(arabic(), l.place.right.saturating_sub(l.place.left) as f32 / c.scale());
        if !c.begin(l.pane.ground()) {
            return;
        }
        if look.grain > 0. {
            c.grain(all, look.grain);
        }
        if look.aero {
            c.fill(rect(0., 0., l.width, 12.), rgb(0xFFFFFF, look.gloss * 0.2), 0.);
        }
        let faded = shown < 1.;
        if faded {
            c.veil(all, 0.25 + 0.75 * shown);
        }
        let cut = l.above() || l.more();
        if cut {
            c.push(rect(0., if l.above() { EDGE } else { 0. }, l.width, if l.more() { l.height - EDGE } else { l.height }));
        }
        for (i, e) in l.entries.iter().enumerate() {
            let r = rect(PAD, l.tops[i] - l.scroll, l.width - PAD, l.tops[i + 1] - l.scroll);
            if r.b < 0. || r.t > l.height {
                continue;
            }
            if e.gap {
                let y = ((r.t + r.b) / 2. * c.scale()).round() / c.scale();
                c.fill(rect(ICON, y, l.width - ICON, y + (1. / c.scale()).max(0.5)), look.line, 0.);
                continue;
            }
            // Colours fade; the line that a key goes to is lit at once.
            let warm = l.warm.get(i).copied().unwrap_or(0.);
            // Where what is chosen turns over wholly, so does the line of a menu under the mouse.
            let turned = look.selected.a > 0.9;
            if warm > 0. {
                c.fill(r, fade(if turned { look.selected } else { look.hover }, warm), look.radius.min(corner::CARD - PAD).max(if look.radius < 1. { 0. } else { corner::CONTROL }));
            }
            let over = turned && warm > 0.5;
            let ink = if over { look.on_selected } else if e.off { look.faint } else { look.text };
            let quiet = if over { look.on_selected } else if e.off { look.faint } else { look.dim };
            let icon = rect(ICON, r.t, ICON + 16., r.b);
            if let (true, Some(p)) = (e.whole, &e.picture) {
                let w = p.width as f32 / c.scale();
                c.exact(p, rect(ICON, r.t, ICON + w, r.b));
            } else {
                self.sign(c, look, e, icon, ink);
                let end = if !matches!(e.below, Below::None) {
                    c.icon(glyph::CHEVRON_RIGHT, rect(l.width - 28., r.t, l.width - 12., r.b), 10., quiet);
                    l.width - 32.
                } else if !e.keys.is_empty() {
                    let w = c.measure(&e.keys, Font::Small);
                    c.text_in(&e.keys, rect(l.width - END - w, r.t, l.width - END, r.b), Font::Small, quiet, Align::Right, false);
                    l.width - END - w - gap::SMALL
                } else {
                    l.width - gap::SNUG
                };
                c.text(&e.text, rect(WORDS, r.t, end, r.b), if e.strong { Font::Strong } else { Font::Body }, ink);
            }
        }
        if cut {
            c.pop();
        }
        if l.above() {
            c.icon(glyph::CHEVRON_UP, rect(0., 0., l.width, EDGE), 10., look.dim);
        }
        if l.more() {
            c.icon(glyph::CHEVRON_DOWN, rect(0., l.height - EDGE, l.width, l.height), 10., look.dim);
        }
        if faded {
            c.unveil();
        }
        if look.lens {
            c.rim(all, corner::CARD, look.dark);
        } else if look.linux || look.kashkool || look.bare {
            c.stroke(all, look.panel_line, look.round(8.), look.edge);
        } else if !c.edged() {
            // Where Windows puts no line around it, it has one of its own: it would lie white on white over the files.
            c.stroke(all, if look.panel_line.a > 0.1 { look.panel_line } else { look.field_line }, 0., 1.);
        }
        if !c.end() || c.leaving() {
            unsafe { _ = InvalidateRect(Some(l.pane.h), None, false) }
        }
        self.tell(index);
    }

    /// What stands in front of the words: a picture, a colour, or a tick.
    fn sign(&self, c: &Canvas, look: &Look, e: &Entry, icon: Rect, ink: Color) {
        let middle = dot((icon.l + icon.r) / 2., (icon.t + icon.b) / 2.);
        let logo = if e.logo.is_empty() { None } else { crate::logos::of(&e.logo, (20. * c.scale()) as i32) };
        let small = rect(middle.x - 8., middle.y - 8., middle.x + 8., middle.y + 8.);
        if let Some(color) = e.dot {
            let at = middle;
            if e.checked {
                c.circle(at, 8., look.text);
                c.circle(at, 6.5, look.card);
            }
            c.circle(at, 5., rgb(color, 1.));
        } else if let Some(p) = logo.or(e.picture.as_ref()) {
            if e.checked {
                c.fill(small.inset(-3., -3.), look.selected, corner::CONTROL);
            }
            let most = 20. * c.scale() + 0.5;
            if p.width as f32 <= most && p.height as f32 <= most {
                c.exact(p, icon);
            } else if let Some(b) = c.bitmap(p) {
                c.image(&b, small, 1.);
            }
        } else if e.checked {
            c.icon(glyph::CHECK, icon, 12., ink);
        }
    }

    /// Notes for screen readers where the lines are.
    fn tell(&self, index: usize) {
        let l = &self.levels[index];
        let (s, wide) = (l.pane.canvas.scale(), l.place.right - l.place.left);
        let lines = l.entries.iter().enumerate().filter(|(_, e)| !e.gap).map(|(i, e)| {
            let (t, b) = (l.tops[i] - l.scroll, l.tops[i + 1] - l.scroll);
            describe::MenuLine {
                index: i,
                place: RECT { left: 0, top: (t.max(0.) * s) as i32, right: wide, bottom: (b.min(l.height).max(0.) * s) as i32 },
                name: e.text.clone(),
                keys: e.keys.clone(),
                on: !e.off,
                checked: e.checked,
                more: !matches!(e.below, Below::None),
            }
        });
        describe::note_menu(l.pane.h, Some((lines.collect(), l.hot)));
    }

    fn voice(&self, level: usize) {
        if describe::asked()
            && let Some(l) = self.levels.get(level)
        {
            self.tell(level);
            describe::menu_moved(l.pane.h, l.hot);
        }
    }
}

impl Level {
    fn above(&self) -> bool {
        self.scroll > 0.5
    }
    fn more(&self) -> bool {
        self.tops.last().copied().unwrap_or(0.) + PAD - self.scroll - self.height > 0.5
    }
}
