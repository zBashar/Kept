//! Kept's small window for work on files: how far a copy is, with pause and cancel, and every question that comes up
//! while files are changed. The work itself runs on threads of its own (`jobs.rs`); they write down here how far they
//! are and wait here for an answer. The window belongs to the main thread and only shows what is written down.
use crate::base::*;
use crate::look::*;
use crate::words::{arabic, tr, trf};
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const CLASS: PCWSTR = w!("KeptWork");
const WIDTH: f32 = 440.;
const PAD: f32 = 16.;
const BUTTON: f32 = 32.;
/// Where what is known begins, beside its name.
const FACT: f32 = 112.;
/// Work that is over sooner is not shown at all.
const SOON: u64 = 700;
const T_BEAT: usize = 1;

/// Something only a person can decide.
#[derive(Clone, Default, Debug)]
pub struct Question {
    pub title: String,
    pub text: String,
    /// Files it is about: what each one is, and its size and date.
    pub files: Vec<(String, String)>,
    /// What is known about something, one line each: the name of it and what it is.
    pub facts: Vec<(String, String)>,
    /// So many more questions of this kind wait: one answer can be for all of them.
    pub more: usize,
    pub buttons: Vec<String>,
    /// The button that Enter presses, and the one that Escape and the cross stand for.
    pub first: usize,
    pub quit: usize,
    /// The first button takes something away for good.
    pub careful: bool,
}

type Then = Box<dyn FnOnce(usize, bool) + Send>;

enum Reply {
    Waits,
    Given(usize, bool),
    Calls(Then),
}

struct One {
    id: u64,
    title: String,
    now: String,
    /// How far, out of how much: as Windows counts it, in bytes and in files.
    parts: (u64, u64),
    bytes: (u64, u64),
    files: (u64, u64),
    paused: bool,
    stopped: bool,
    begun: u64,
    /// Bytes in a second, evened out, and what it was worked out from.
    rate: f64,
    seen: (u64, u64),
    /// The bar as it is drawn: it glides after the real one.
    shown: f32,
    question: Option<(Question, Reply)>,
    all: bool,
    focus: usize,
}

static ALL: Mutex<Vec<One>> = Mutex::new(Vec::new());
static ANSWERED: Condvar = Condvar::new();
static NEXT: AtomicU64 = AtomicU64::new(1);
/// The hidden window of Kept that lives as long as Kept does. 0 in the tests: then nothing is shown and every question is answered with its way out.
static HOME: AtomicIsize = AtomicIsize::new(0);

fn all() -> MutexGuard<'static, Vec<One>> {
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn home(window: HWND) {
    HOME.store(window.0 as isize, Ordering::Relaxed);
}

pub fn there() -> bool {
    HOME.load(Ordering::Relaxed) != 0
}

/// One piece of work, for as long as it lasts.
pub struct Ticket(u64);

fn put(title: String, question: Option<(Question, Reply)>) -> u64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let focus = question.as_ref().map_or(0, |q| q.0.first);
    all().push(One { id, title, now: String::new(), parts: (0, 0), bytes: (0, 0), files: (0, 0), paused: false, stopped: false, begun: ticks(), rate: 0., seen: (0, 0), shown: 0., question, all: false, focus });
    let home = HOME.load(Ordering::Relaxed);
    if home != 0 {
        Win(home).tell(crate::app::WM_PANEL, 0);
    }
    id
}

pub fn begin(title: String) -> Ticket {
    Ticket(put(title, None))
}

/// Asks from the main thread, which goes on; `then` is called there with the button and whether it is for all.
pub fn ask_then(question: Question, then: impl FnOnce(usize, bool) + Send + 'static) -> u64 {
    put(String::new(), Some((question, Reply::Calls(Box::new(then)))))
}

/// A fact that took time to find out. False: nobody looks at it any more.
pub fn learn(id: u64, which: usize, what: String) -> bool {
    let mut list = all();
    let Some((q, _)) = list.iter_mut().find(|o| o.id == id).and_then(|o| o.question.as_mut()) else { return false };
    if let Some(f) = q.facts.get_mut(which) {
        f.1 = what;
    }
    true
}

/// Windows sends messages to threads that use its parts, and other programs would wait for them.
fn pump() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

impl Ticket {
    fn with<T>(&self, work: impl FnOnce(&mut One) -> T) -> Option<T> {
        all().iter_mut().find(|o| o.id == self.0).map(work)
    }
    pub fn name(&self, title: String) {
        self.with(|o| o.title = title);
    }
    pub fn now(&self, file: &str) {
        self.with(|o| {
            if o.now != file {
                o.now = file.into();
            }
        });
    }
    pub fn at(&self, parts: (u64, u64), bytes: (u64, u64), files: (u64, u64)) {
        self.with(|o| {
            (o.parts, o.bytes, o.files) = (parts, bytes, files);
            let now = ticks();
            let since = now.saturating_sub(o.seen.0);
            if o.seen.0 == 0 || bytes.0 < o.seen.1 {
                o.seen = (now, bytes.0);
            } else if since >= 400 {
                let fresh = (bytes.0 - o.seen.1) as f64 * 1000. / since as f64;
                o.rate = if o.rate == 0. { fresh } else { o.rate * 0.75 + fresh * 0.25 };
                o.seen = (now, bytes.0);
            }
        });
    }
    pub fn pump(&self) {
        pump();
    }
    pub fn stopped(&self) -> bool {
        self.with(|o| o.stopped).unwrap_or(false)
    }
    pub fn stop(&self) {
        self.with(|o| o.stopped = true);
    }
    pub fn paused(&self) -> bool {
        self.with(|o| o.paused && !o.stopped).unwrap_or(false)
    }
    /// Waits while the work is paused. Answers whether to go on. `windows`: this thread uses parts of Windows that get messages.
    pub fn rest(&self, windows: bool) -> bool {
        while self.paused() {
            if windows {
                pump();
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        !self.stopped()
    }
    /// Asks and waits. Answers the button, and whether it is meant for all that are left.
    pub fn ask(&self, question: Question) -> (usize, bool) {
        let quit = question.quit;
        if HOME.load(Ordering::Relaxed) == 0 {
            return (quit, true);
        }
        self.with(|o| {
            (o.focus, o.all) = (question.first, false);
            o.question = Some((question, Reply::Waits));
        });
        Win(HOME.load(Ordering::Relaxed)).tell(crate::app::WM_PANEL, 0);
        loop {
            {
                let (mut list, _) = ANSWERED.wait_timeout(all(), std::time::Duration::from_millis(30)).unwrap_or_else(|e| e.into_inner());
                let Some(o) = list.iter_mut().find(|o| o.id == self.0) else { return (quit, true) };
                if let Some((_, Reply::Given(button, whole))) = o.question {
                    o.question = None;
                    // The time for the answer is not time of the work.
                    o.seen = (0, 0);
                    return (button, whole);
                }
            }
            pump();
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        all().retain(|o| o.id != self.0);
    }
}

// ---------------------------------------------------------------- the window

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Away,
    Pause(u64),
    Stop(u64),
    Press(u64, usize),
    All(u64),
}

struct Panel {
    h: HWND,
    canvas: Canvas,
    look: Look,
    theme: Theme,
    size: (i32, i32),
    zones: Vec<(Rect, Act)>,
    hot: Option<Act>,
    held: Option<Act>,
    /// How far what the mouse is over has taken its colour.
    warm: f32,
    /// The question that was brought in front last.
    fronted: u64,
    painted: u64,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

/// Called by the hidden window: something is new, or time has passed. Answers whether to be called again.
pub fn beat() -> bool {
    let now = ticks();
    let (some, wanted) = {
        let list = all();
        (!list.is_empty(), list.iter().any(|o| o.question.is_some() || now.saturating_sub(o.begun) > SOON))
    };
    let there = PANEL.with_borrow(|p| p.is_some());
    if wanted && !there {
        let made = Panel::new();
        PANEL.with_borrow_mut(|p| *p = made);
        draw();
    }
    some
}

extern "system" fn proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                _ = ValidateRect(Some(h), None);
                LRESULT(0)
            }
            WM_TIMER if w.0 == T_BEAT => {
                draw();
                LRESULT(0)
            }
            // What is no button moves the window.
            WM_NCHITTEST => {
                let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
                _ = ScreenToClient(h, &mut p);
                LRESULT(if hit(p.x, p.y).is_some() || held() { HTCLIENT } else { HTCAPTION } as isize)
            }
            WM_NCMOUSEMOVE | WM_MOUSELEAVE => {
                point(None);
                DefWindowProcW(h, message, w, l)
            }
            WM_MOUSEMOVE => {
                point(hit(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32));
                let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, ..Default::default() };
                _ = TrackMouseEvent(&mut track);
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let on = hit(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
                with(|p| p.held = on);
                SetCapture(h);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let on = hit(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
                let was = with(|p| p.held.take()).flatten();
                _ = ReleaseCapture();
                if let Some(act) = on.filter(|_| on == was) {
                    act_on(h, act);
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                key(h, VIRTUAL_KEY(w.0 as u16));
                LRESULT(0)
            }
            WM_CLOSE => {
                quit(true);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                with(|p| {
                    p.canvas.resize();
                    p.size = (0, 0);
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(h, message, w, l),
        }
    }
}

/// Windows calls back while it is asked something: then the panel is in use, and what it called for can wait.
fn with<T>(work: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    PANEL.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(work)))
}

fn held() -> bool {
    with(|p| p.held.is_some()).unwrap_or(false)
}

fn hit(x: i32, y: i32) -> Option<Act> {
    with(|p| {
        let s = p.canvas.scale();
        let at = dot(p.canvas.flip_x(x as f32 / s), y as f32 / s);
        p.zones.iter().rev().find(|z| z.0.has(at)).map(|z| z.1)
    })
    .flatten()
}

fn point(on: Option<Act>) {
    with(|p| {
        if p.hot != on {
            (p.hot, p.warm) = (on, 0.);
        }
    });
}

fn act_on(h: HWND, act: Act) {
    match act {
        Act::Away => unsafe { _ = ShowWindow(h, SW_MINIMIZE) },
        Act::Pause(id) => all().iter_mut().filter(|o| o.id == id).for_each(|o| (o.paused, o.seen) = (!o.paused, (0, 0))),
        Act::Stop(id) => all().iter_mut().filter(|o| o.id == id).for_each(|o| o.stopped = true),
        Act::All(id) => all().iter_mut().filter(|o| o.id == id).for_each(|o| o.all = !o.all),
        Act::Press(id, button) => answer(id, button),
    }
    draw();
}

fn answer(id: u64, button: usize) {
    let mut call = None;
    {
        let mut list = all();
        if let Some(i) = list.iter().position(|o| o.id == id)
            && list[i].question.is_some()
        {
            let whole = list[i].all;
            let (question, reply) = list[i].question.take().unwrap();
            match reply {
                // Nobody waits on another thread: the question was all there is.
                Reply::Calls(then) => {
                    list.remove(i);
                    call = Some((then, whole));
                }
                _ => list[i].question = Some((question, Reply::Given(button, whole))),
            }
        }
    }
    ANSWERED.notify_all();
    if let Some((then, whole)) = call {
        then(button, whole);
    }
}

/// The cross, Alt+F4 and Escape: the way out of a question. `work`: without a question, everything is stopped.
fn quit(work: bool) {
    let open = all().iter().find_map(|o| match &o.question {
        Some((q, Reply::Waits | Reply::Calls(_))) => Some((o.id, q.quit)),
        _ => None,
    });
    match open {
        Some((id, button)) => answer(id, button),
        None if work => all().iter_mut().for_each(|o| o.stopped = true),
        None => {}
    }
    draw();
}

fn key(h: HWND, key: VIRTUAL_KEY) {
    if key == VK_ESCAPE {
        return quit(false);
    }
    let mut act = None;
    {
        let mut list = all();
        let Some(o) = list.iter_mut().find(|o| matches!(&o.question, Some((_, Reply::Waits | Reply::Calls(_))))) else { return };
        let Some((q, _)) = &o.question else { return };
        // The line for all of them comes after the buttons.
        let count = q.buttons.len() + (q.more > 0) as usize;
        let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let step = match key {
            VK_TAB => if back { count - 1 } else { 1 },
            VK_RIGHT => if arabic() { count - 1 } else { 1 },
            VK_LEFT => if arabic() { 1 } else { count - 1 },
            VK_DOWN => 1,
            VK_UP => count - 1,
            _ => 0,
        };
        o.focus = (o.focus + step) % count.max(1);
        if matches!(key, VK_RETURN | VK_SPACE) {
            act = Some(if o.focus < q.buttons.len() {
                Act::Press(o.id, o.focus)
            } else if key == VK_RETURN {
                Act::Press(o.id, q.first)
            } else {
                Act::All(o.id)
            });
        }
    }
    match act {
        Some(act) => act_on(h, act),
        None => draw(),
    }
}

/// Paints, or takes the window away when nothing is left. Windows is asked for changes only while the panel is not held.
fn draw() {
    if all().is_empty() {
        let gone = PANEL.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.take()));
        if let Some(p) = gone {
            let h = p.h;
            unsafe {
                _ = KillTimer(Some(h), T_BEAT);
                _ = ShowWindow(h, SW_HIDE);
            }
            drop(p);
            unsafe { _ = DestroyWindow(h) }
        }
        return;
    }
    let Some((h, first, size, was, asks, scale)) = with(|p| {
        let was = p.size;
        let height = p.height();
        let scale = p.canvas.scale();
        let size = ((p.wide() * scale).round() as i32, (height * scale).round() as i32);
        p.size = size;
        let asks = all().iter().find(|o| matches!(o.question, Some((_, Reply::Waits | Reply::Calls(_))))).map(|o| (o.id, o.begun));
        let asks = asks.filter(|a| p.fronted != a.0);
        p.fronted = asks.map_or(p.fronted, |a| a.0);
        // The next question of the same work comes in front too.
        if !all().iter().any(|o| o.question.is_some()) {
            p.fronted = 0;
        }
        (p.h, was == (0, 0) && !unsafe { IsWindowVisible(p.h) }.as_bool(), size, was, asks, scale)
    }) else {
        return;
    };
    _ = scale;
    unsafe {
        if first {
            let area = around();
            let (x, y) = (area.left + (area.right - area.left - size.0) / 2, area.top + (area.bottom - area.top - size.1) * 2 / 5);
            _ = SetWindowPos(h, None, x, y, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE);
        } else if was != size {
            // It grows downwards, and never out of the screen.
            let mut r = RECT::default();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            _ = GetWindowRect(h, &mut r);
            _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m);
            let y = if r.top + size.1 > m.rcWork.bottom { (m.rcWork.bottom - size.1 - 8).max(m.rcWork.top).min(r.top) } else { r.top };
            _ = SetWindowPos(h, None, r.left, y, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if first || was != size {
            with(|p| p.canvas.resize());
        }
    }
    let title = with(|p| p.paint()).flatten();
    unsafe {
        if let Some(title) = title {
            _ = SetWindowTextW(h, &crate::base::h(&title));
        }
        if first {
            _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SetTimer(Some(h), T_BEAT, 16, None);
        }
        if let Some((_, begun)) = asks {
            // Somebody who is at another program by now is not torn away from it: the taskbar blinks.
            let mut front = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut front));
            if front == std::process::id() || ticks().saturating_sub(begun) < 3000 {
                crate::front::front(h);
            } else {
                let how = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: h, dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG, uCount: 3, dwTimeout: 0 };
                _ = FlashWindowEx(&how);
            }
        }
    }
}

/// The free part of the screen that is in use.
fn around() -> RECT {
    unsafe {
        let front = GetForegroundWindow();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut at = POINT::default();
        _ = GetCursorPos(&mut at);
        let screen = if front.is_invalid() { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) } else { MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) };
        _ = GetMonitorInfoW(screen, &mut m);
        m.rcWork
    }
}

/// Those that are shown, a question first. Only one question at a time: the others wait.
fn order(list: &[One]) -> Vec<usize> {
    let first = list.iter().position(|o| o.asks()).or_else(|| list.iter().position(|o| o.question.is_some()));
    first.into_iter().chain((0..list.len()).filter(|i| Some(*i) != first)).take(5).collect()
}

fn time_left(seconds: f64) -> String {
    let s = seconds.ceil() as u64;
    match s {
        0..=4 => tr("a few seconds left").into(),
        5..=59 => trf("about {} seconds left", &[&(s.div_ceil(5) * 5).to_string()]),
        60..=90 => tr("about a minute left").into(),
        91..=3599 => trf("about {} minutes left", &[&s.div_ceil(60).to_string()]),
        _ => trf("about {} hours left", &[&format!("{:.1}", s as f64 / 3600.)]),
    }
}

impl One {
    fn share(&self) -> f32 {
        let of = |(now, all): (u64, u64)| (all > 0).then(|| (now as f64 / all as f64).clamp(0., 1.) as f32);
        of(self.parts).or(of(self.bytes)).or(of(self.files)).unwrap_or(0.)
    }
    fn asks(&self) -> bool {
        matches!(self.question, Some((_, Reply::Waits | Reply::Calls(_))))
    }
    fn about(&self) -> String {
        if self.asks() {
            return tr("Waits for your answer").into();
        }
        if self.stopped {
            return tr("Stopping\u{2026}").into();
        }
        // Numbers and units keep their order inside an Arabic line.
        let size_text = |n: u64| if arabic() { format!("\u{200F}{}\u{200F}", size_text(n)) } else { size_text(n) };
        let mut parts = Vec::new();
        if self.bytes.1 > 0 {
            parts.push(trf("{} of {}", &[&size_text(self.bytes.0), &size_text(self.bytes.1)]));
        } else if self.files.1 > 1 {
            parts.push(trf("{} of {}", &[&count_text(self.files.0 as usize), &count_text(self.files.1 as usize)]));
        }
        if self.paused {
            parts.push(tr("Paused").into());
        } else if self.rate > 1. && self.bytes.1 > self.bytes.0 {
            parts.push(trf("{} a second", &[&size_text(self.rate as u64)]));
            parts.push(time_left((self.bytes.1 - self.bytes.0) as f64 / self.rate));
        } else if parts.is_empty() {
            parts.push(tr("Getting ready\u{2026}").into());
        }
        parts.join("  \u{00B7}  ")
    }
}

impl Panel {
    fn new() -> Option<Panel> {
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let icon = LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default();
            let class = WNDCLASSW { style: CS_DROPSHADOW, lpfnWndProc: Some(proc), hInstance: instance, hIcon: icon, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: CLASS, ..Default::default() };
            RegisterClassW(&class);
            let theme = crate::app::app().settings.theme.clone();
            for style in [WS_EX_NOREDIRECTIONBITMAP, WINDOW_EX_STYLE(0)] {
                let h = CreateWindowExW(style | WS_EX_APPWINDOW, CLASS, w!("Kept"), WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX, 0, 0, 16, 16, None, None, Some(instance), None).ok()?;
                match Canvas::new(h, &theme) {
                    Ok(canvas) if style.0 == 0 || canvas.glass() => {
                        let mut p = Panel { h, canvas, look: Look::default(), theme, size: (0, 0), zones: Vec::new(), hot: None, held: None, warm: 0., fronted: 0, painted: 0 };
                        p.dress();
                        return Some(p);
                    }
                    _ => _ = DestroyWindow(h),
                }
            }
            None
        }
    }

    fn dress(&mut self) {
        self.look = Look::read(&self.theme);
        let look = &self.look;
        unsafe {
            let set = |which: DWMWINDOWATTRIBUTE, value: i32| DwmSetWindowAttribute(self.h, which, &value as *const _ as *const _, 4).is_ok();
            set(DWMWA_USE_IMMERSIVE_DARK_MODE, look.dark as i32);
            set(DWMWA_WINDOW_CORNER_PREFERENCE, if look.radius < 1. { DWMWCP_DONOTROUND.0 } else { DWMWCP_ROUND.0 });
            set(DWMWA_SYSTEMBACKDROP_TYPE, if look.glass && !look.sharp { DWMSBT_TRANSIENTWINDOW.0 } else { DWMSBT_NONE.0 });
            _ = DwmExtendFrameIntoClientArea(self.h, &if look.glass && !look.sharp { MARGINS { cyBottomHeight: 32000, ..Default::default() } } else { MARGINS::default() });
            // Its glass stays while another program is in use.
            DefWindowProcW(self.h, WM_NCACTIVATE, WPARAM(1), LPARAM(-1));
        }
        self.canvas.set_glass(self.look.tints(&self.theme));
        if !self.canvas.glass() {
            self.look.solid();
        }
    }

    fn ground(&self) -> Color {
        match (self.look.glass, self.look.lens) {
            (false, _) => self.look.card,
            (true, true) => self.look.clear,
            (true, false) => alpha(self.look.card, if self.look.sharp { 0.94 } else { 0.86 }),
        }
    }

    /// How wide it is, with larger letters wider.
    fn wide(&self) -> f32 {
        WIDTH * (1. + (self.canvas.large.get() - 1.) * 0.4)
    }
    /// Where the values of Properties begin, beside their names.
    fn beside(&self) -> f32 {
        FACT * self.canvas.large.get()
    }
    /// One of the two files that have the same name: two lines.
    fn file_row(&self) -> f32 {
        44. * self.canvas.large.get()
    }

    /// What one piece of work needs. The numbers are the same as in `paint`.
    fn tall(&self, o: &One, open: bool) -> f32 {
        let c = &self.canvas;
        let Some((q, _)) = o.question.as_ref().filter(|_| open) else { return PAD + BUTTON + 4. + 20. + 12. + 6. + 10. + 18. + PAD };
        let wide = self.wide() - 2. * PAD;
        let mut y = PAD + c.tall(&q.title, Font::Title, wide - BUTTON - 8.).max(BUTTON);
        if !q.text.is_empty() {
            y += 6. + c.tall(&q.text, Font::Body, wide);
        }
        if !q.files.is_empty() {
            y += 12. + q.files.len() as f32 * (self.file_row() + 8.) - 8.;
        }
        if !q.facts.is_empty() {
            y += 12. + q.facts.iter().map(|f| self.fact(f) + 8.).sum::<f32>() - 8.;
        }
        if q.more > 0 {
            y += 12. + 24.;
        }
        y + 16. + if self.stacked(q) { q.buttons.len() as f32 * (BUTTON + 8.) - 8. } else { BUTTON } + PAD
    }

    fn fact(&self, f: &(String, String)) -> f32 {
        self.canvas.tall(&f.1, Font::Body, self.wide() - 2. * PAD - self.beside()).max(20.)
    }

    fn stacked(&self, q: &Question) -> bool {
        q.buttons.iter().map(|b| self.broad(b) + 8.).sum::<f32>() - 8. > self.wide() - 2. * PAD
    }

    fn broad(&self, words: &str) -> f32 {
        (self.canvas.measure(words, Font::Body) + 32.).max(88.)
    }

    fn height(&self) -> f32 {
        let list = all();
        let open = order(&list).first().copied();
        let some: f32 = order(&list).into_iter().map(|i| self.tall(&list[i], Some(i) == open)).sum();
        some + (list.len().min(5).max(1) - 1) as f32
    }

    fn button(&mut self, act: Act, glyph: u16, r: Rect) {
        let hot = if self.hot == Some(act) { self.warm } else { 0. };
        let (c, look) = (&self.canvas, &self.look);
        if hot > 0. {
            c.fill(r, fade(if self.held == Some(act) { look.press } else { look.hover }, hot), look.radius);
        }
        c.icon(glyph, r, 14., look.text);
        self.zones.push((r, act));
    }

    /// Answers the words for the taskbar.
    fn paint(&mut self) -> Option<String> {
        let now = ticks();
        let gone = (now.saturating_sub(self.painted) as f32 / 1000.).min(0.1);
        self.painted = now;
        self.warm = (self.warm + gone / crate::rules::motion::HOVER).min(1.);
        let theme = crate::app::app().settings.theme.clone();
        if theme != self.theme {
            self.theme = theme;
            _ = self.canvas.set_fonts(&self.theme);
            self.dress();
        }
        self.zones.clear();
        let mut list = all();
        self.canvas.mirror(arabic(), self.wide());
        if !self.canvas.begin(self.ground()) {
            return None;
        }
        let whole = rect(0., 0., self.wide(), self.size.1 as f32 / self.canvas.scale());
        if self.look.grain > 0. {
            self.canvas.grain(whole, self.look.grain);
        }
        let mut title = None;
        let mut y = 0.;
        for (i, which) in order(&list).into_iter().enumerate() {
            let o = &mut list[which];
            if i > 0 {
                self.canvas.fill(rect(PAD, y, self.wide() - PAD, y + 1.), self.look.line, 0.);
                y += 1.;
            }
            let share = o.share();
            // The bar glides, and never runs back except for new work.
            o.shown = if share < o.shown || !crate::rules::animations() { share } else { o.shown + (share - o.shown) * (1. - (-gone * 9.).exp()) };
            title.get_or_insert_with(|| match &o.question {
                Some((q, _)) => q.title.clone(),
                None => format!("{}% \u{2013} {}", (share * 100.).floor(), o.title),
            });
            let tall = self.tall(o, i == 0);
            let r = rect(PAD, y + PAD, self.wide() - PAD, y + tall - PAD);
            if o.question.is_some() && i == 0 { self.paint_question(o, r) } else { self.paint_work(o, r, i == 0) }
            y += tall;
        }
        let (c, look) = (&self.canvas, &self.look);
        if look.lens {
            c.rim(whole, crate::rules::corner::CARD, look.dark);
        } else if look.linux || look.kashkool || look.bare {
            c.stroke(whole, look.panel_line, look.round(8.), look.edge);
        } else if !c.edged() {
            // Where Windows puts no line around it, it has one of its own: it would lie white on white over the files.
            c.stroke(whole, if look.panel_line.a > 0.1 { look.panel_line } else { look.field_line }, 0., 1.);
        }
        c.end();
        title
    }

    fn paint_work(&mut self, o: &One, r: Rect, first: bool) {
        let mut x = r.r - BUTTON;
        self.button(Act::Stop(o.id), glyph::CLOSE, rect(x, r.t, x + BUTTON, r.t + BUTTON));
        x -= BUTTON + 4.;
        self.button(Act::Pause(o.id), if o.paused { glyph::PLAY } else { glyph::PAUSE }, rect(x, r.t, x + BUTTON, r.t + BUTTON));
        if first {
            x -= BUTTON + 4.;
            self.button(Act::Away, glyph::MINIMIZE, rect(x, r.t, x + BUTTON, r.t + BUTTON));
        }
        let (c, look) = (&self.canvas, &self.look);
        c.text(&o.title, rect(r.l, r.t, x - 8., r.t + BUTTON), Font::Strong, look.text);
        let mut y = r.t + BUTTON + 4.;
        c.text(&o.now, rect(r.l, y, r.r, y + 20.), Font::Small, look.dim);
        y += 20. + 12.;
        let round = if look.radius < 1. { 0. } else { 3. };
        c.fill(rect(r.l, y, r.r, y + 6.), look.field_line, round);
        let to = r.l + r.w() * o.shown;
        if to > r.l + 1. {
            c.fill(rect(r.l, y, to.max(r.l + 6.), y + 6.), if o.paused { look.dim } else { look.accent }, round);
        }
        y += 6. + 10.;
        c.text(&o.about(), rect(r.l, y, r.r, y + 18.), Font::Small, look.dim);
    }

    fn paint_question(&mut self, o: &One, r: Rect) {
        let Some((q, reply)) = &o.question else { return };
        let open = !matches!(reply, Reply::Given(..));
        self.button(Act::Press(o.id, q.quit), glyph::CLOSE, rect(r.r - BUTTON, r.t, r.r, r.t + BUTTON));
        let mut y = r.t;
        {
            let (c, look) = (&self.canvas, &self.look);
            let tall = c.tall(&q.title, Font::Title, r.w() - BUTTON - 8.);
            c.text_in(&q.title, rect(r.l, y, r.r - BUTTON - 8., y + tall + 2.), Font::Title, look.text, Align::Left, true);
            y += tall.max(BUTTON);
            if !q.text.is_empty() {
                y += 6.;
                let tall = c.tall(&q.text, Font::Body, r.w());
                c.text_in(&q.text, rect(r.l, y, r.r, y + tall + 2.), Font::Body, look.dim, Align::Left, true);
                y += tall;
            }
            if !q.files.is_empty() {
                y += 12.;
                let high = self.file_row();
                for (name, about) in &q.files {
                    let row = rect(r.l, y, r.r, y + high);
                    c.fill(row, look.field, look.radius);
                    c.stroke(row, look.field_line, look.radius, 1.);
                    c.text(name, rect(row.l + 12., y + high * 0.09, row.r - 12., y + high * 0.55), Font::Body, look.text);
                    c.text(about, rect(row.l + 12., y + high * 0.5, row.r - 12., y + high * 0.91), Font::Small, look.dim);
                    y += high + 8.;
                }
                y -= 8.;
            }
        }
        if !q.facts.is_empty() {
            y += 12.;
            for f in &q.facts {
                let tall = self.fact(f);
                let (c, look) = (&self.canvas, &self.look);
                c.text(&f.0, rect(r.l, y, r.l + self.beside() - 8., y + 20.), Font::Body, look.dim);
                c.text_in(&f.1, rect(r.l + self.beside(), y, r.r, y + tall + 2.), Font::Body, look.text, Align::Left, true);
                y += tall + 8.;
            }
            y -= 8.;
        }
        if q.more > 0 {
            y += 12.;
            let line = rect(r.l, y, r.r, y + 24.);
            let hot = if self.hot == Some(Act::All(o.id)) { self.warm } else { 0. };
            let (c, look) = (&self.canvas, &self.look);
            let tick = rect(r.l, y + 3., r.l + 18., y + 21.);
            c.fill(tick, if o.all { look.accent } else { look.field }, look.radius.min(4.));
            c.fill(tick, fade(look.hover, hot), look.radius.min(4.));
            c.stroke(tick, if o.all { look.accent_edge } else { look.dim }, look.radius.min(4.), 1.);
            if o.all {
                c.icon(glyph::CHECK, tick, 12., look.on_accent);
            }
            if o.focus == q.buttons.len() {
                c.stroke(tick.inset(-3., -3.), look.text, look.radius.min(4.) + 2., 1.);
            }
            c.text(&if q.more == 1 { tr("The same for the other one").into() } else { trf("The same for the other {}", &[&count_text(q.more)]) }, rect(r.l + 28., y, r.r, y + 24.), Font::Body, look.text);
            self.zones.push((line, Act::All(o.id)));
            y += 24.;
        }
        y += 16.;
        let stacked = self.stacked(q);
        let mut x = r.r - q.buttons.iter().map(|b| self.broad(b) + 8.).sum::<f32>() + 8.;
        for (i, words) in q.buttons.iter().enumerate() {
            let b = if stacked { rect(r.l, y, r.r, y + BUTTON) } else { rect(x, y, x + self.broad(words), y + BUTTON) };
            let act = Act::Press(o.id, i);
            let hot = if self.hot == Some(act) { self.warm } else { 0. };
            let (c, look) = (&self.canvas, &self.look);
            let (fill, ink, edge) = match i {
                0 if q.careful => (look.danger, if look.dark { rgb(0x1A1A1A, 1.) } else { rgb(0xFFFFFF, 1.) }, look.danger),
                0 => (look.accent, look.on_accent, look.accent_edge),
                _ => (look.field, look.text, look.field_line),
            };
            c.fill(b, fill, look.radius);
            c.fill(b, if i == 0 { alpha(ink, 0.12 * hot) } else { fade(look.hover, hot) }, look.radius);
            c.stroke(b, edge, look.radius, 1.);
            if o.focus == i && open {
                c.stroke(b.inset(-3., -3.), look.text, if look.radius < 1. { 0. } else { look.radius + 2. }, 1.);
            }
            c.text_in(words, b, Font::Body, ink, Align::Center, false);
            if open {
                self.zones.push((b, act));
            }
            if stacked { y += BUTTON + 8. } else { x = b.r + 8. }
        }
    }
}
