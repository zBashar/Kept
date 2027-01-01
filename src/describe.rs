//! Telling Windows what a window is made of: the tabs, the bars, the places, the files, the preview.
//!
//! Kept paints everything itself, so to other programs a window would be one blank surface. Screen readers,
//! and tools such as Snipt that capture one panel of a window, ask Windows what is inside, and Windows asks here.
//! Nothing of this is loaded or worked out until somebody asks. From then on each painting notes where things are, and the
//! answers come from those notes on whatever thread Windows asks on: the window is never held up by a question, and a
//! question never waits for a window that is busy with a drag or a menu.
#![allow(non_upper_case_globals)] // the names Windows gave its numbers

use crate::look::*;
use crate::app::{WM_PRESS, WM_SCROLLTO};
use crate::window::*;
use crate::words::{arabic, comma, tr, trf};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{EVENT_SYSTEM_MENUPOPUPSTART, GetClientRect, OBJID_CLIENT, PostMessageW};
use windows::core::*;

/// One of the large parts of a window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Area {
    Tabs,
    Navigation,
    Tools,
    Places,
    Files,
    Preview,
    Status,
    Settings,
    /// What lies over everything else: the large preview, or the card for a phone.
    Card,
}

/// Where everything was when the window was last painted, in its own pixels.
#[derive(Clone, Default)]
pub struct Described {
    pub areas: Vec<(Area, RECT)>,
    /// The files that can be seen: which one, where, and its name.
    pub rows: Vec<(usize, RECT, String)>,
    /// What the card says that lies over everything else.
    pub card: String,
    pub focus: Option<usize>,
    /// The part of the settings with the ring.
    pub ring: Option<usize>,
    /// How far down the files are, from 0 to 100, and how much of them fits, also out of 100.
    pub scrolled: f64,
    pub fits: f64,
    /// The lines, when the window is a menu.
    pub lines: Vec<MenuLine>,
    /// What the open settings are made of, in the order it is read.
    pub parts: Vec<(Part, RECT)>,
    /// What the Tab key reaches in the window itself, and which of it the keys go to.
    pub stops: Vec<(Area, Part, RECT)>,
    pub at: Option<usize>,
}

impl Described {
    /// What the keys go to.
    fn focused(&self) -> Option<What> {
        if let Some(id) = self.ring {
            return Some(What::Part(id));
        }
        if let Some(id) = self.at.filter(|id| self.stops.iter().any(|s| s.1.id == *id)) {
            return Some(What::Stop(id));
        }
        self.focus.map(|i| if self.lines.is_empty() { What::Row(i) } else { What::Line(i) })
    }

    /// What an area holds, in the order it is read.
    fn within(&self, area: Area) -> Vec<What> {
        if area == Area::Settings {
            return self.parts.iter().map(|p| What::Part(p.0.id)).collect();
        }
        let mut all: Vec<What> = self.stops.iter().filter(|s| s.0 == area).map(|s| What::Stop(s.1.id)).collect();
        if area == Area::Files {
            all.extend(self.rows.iter().map(|r| What::Row(r.0)));
        }
        all
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// One of the pages.
    Page,
    Switch,
    /// One of several.
    Option,
    Button,
    /// Something to write in.
    Edit,
    /// Words only.
    Words,
}

/// One part of the settings, or something in the window that the Tab key reaches.
#[derive(Clone, Debug)]
pub struct Part {
    pub id: usize,
    pub kind: Kind,
    pub name: String,
    /// What it does, or the setting it belongs to.
    pub about: String,
    pub on: bool,
    pub area: Rect,
    /// It is not scrolled out of sight.
    pub seen: bool,
}

#[derive(Clone, Default)]
pub struct MenuLine {
    pub index: usize,
    pub place: RECT,
    pub name: String,
    pub keys: String,
    pub on: bool,
    pub checked: bool,
    /// Another menu opens from it.
    pub more: bool,
}

static ASKED: AtomicBool = AtomicBool::new(false);
/// What each window last noted, by its handle.
static KNOWN: Mutex<Option<HashMap<isize, Arc<Described>>>> = Mutex::new(None);

/// The window is gone.
pub fn forget(h: HWND) {
    if let Ok(mut known) = KNOWN.lock() && let Some(all) = known.as_mut() {
        all.remove(&(h.0 as isize));
    }
}

/// Somebody has asked, so from now on every painting notes where things are.
pub fn asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// What a menu shows now and which line is chosen. None: it has closed. Noted even before anybody has asked: a menu
/// that stands still is not painted again, and the first question may come then.
pub fn note_menu(h: HWND, what: Option<(Vec<MenuLine>, Option<usize>)>) {
    if let Ok(mut known) = KNOWN.lock() {
        let all = known.get_or_insert_default();
        match what {
            Some((lines, focus)) => _ = all.insert(h.0 as isize, Arc::new(Described { lines, focus, ..Default::default() })),
            None => _ = all.remove(&(h.0 as isize)),
        }
    }
}

/// Tells whoever listens that a menu is there. The usual notice also reaches those who have not asked yet.
pub fn menu_opened(h: HWND) {
    unsafe { NotifyWinEvent(EVENT_SYSTEM_MENUPOPUPSTART, h, OBJID_CLIENT.0, 0) };
}

/// Another line is chosen: screen readers say it.
pub fn menu_moved(h: HWND, line: Option<usize>) {
    if let (Some(i), Some(doors)) = (line, doors()) {
        let piece: IRawElementProviderSimple = Piece::new(h, What::Line(i)).into();
        unsafe { _ = (doors.raise)(piece.as_raw(), UIA_AutomationFocusChangedEventId) };
    }
}

/// The keys go to something else now.
fn moved(h: HWND, what: What) {
    if let Some(doors) = doors() {
        let piece: IRawElementProviderSimple = Piece::new(h, what).into();
        unsafe { _ = (doors.raise)(piece.as_raw(), UIA_AutomationFocusChangedEventId) };
    }
}

impl Window {
    pub fn describe(&self) -> Described {
        let mut d = Described::default();
        if self.tabs.is_empty() || self.width <= 0. {
            return d;
        }
        let s = self.canvas.scale();
        // In Arabic the window is a mirror image of what is worked out here.
        let px = |r: Rect| {
            let (l, right) = if arabic() { (self.width - r.r, self.width - r.l) } else { (r.l, r.r) };
            RECT { left: (l * s).round() as i32, top: (r.t * s).round() as i32, right: (right * s).round() as i32, bottom: (r.b * s).round() as i32 }
        };
        let (w, h) = (self.width, self.height);
        if self.looking || self.sharing.is_some() || self.asking.is_some() {
            let card = if self.looking {
                rect(w * 0.08, h * 0.06, w * 0.92, h * 0.94)
            } else if self.asking.is_some() {
                let cw = 380f32.min(w - 24.);
                rect((w - cw) / 2., (h - 184.) / 2., (w + cw) / 2., (h + 184.) / 2.)
            } else {
                let (cw, ch) = (380f32.min(w - 24.), 500f32.min(h - 24.));
                rect((w - cw) / 2., (h - ch) / 2., (w + cw) / 2., (h + ch) / 2.)
            };
            d.card = if self.asking.is_some() { tr("This archive is locked with a password").into() } else if self.looking { format!("{}{}{}", tr("Preview"), comma(), self.tab().focus.and_then(|f| self.tab().items.get(f)).map_or("", |i| &i.name)) } else { self.sharing.as_ref().map_or(String::new(), |s| if s.paths.is_empty() { tr("Receive from a phone").into() } else { trf("Send to a phone: {}", &[&s.paths.len().to_string()]) }) };
            d.areas.push((Area::Card, px(card)));
            return d;
        }
        // The settings lie over the right side: nothing behind them is said to be there.
        let sheet = self.sheet.as_ref().filter(|_| !self.sheet_out).map(|_| self.sheet_place());
        let whole = px;
        let px = |r: Rect| {
            let r = if let Some(s) = sheet.filter(|s| r.b > s.t && r.r > s.l) { rect(r.l, r.t, s.l.max(r.l), r.b) } else { r };
            whole(r)
        };
        let (t, bottom, top) = (self.tab(), h - self.foot(), self.top());
        let g = self.grid(t);
        d.areas.push((Area::Tabs, px(rect(0., 0., w, TITLE))));
        d.areas.push((Area::Navigation, px(rect(0., TITLE, w, TITLE + NAV))));
        d.areas.push((Area::Tools, px(rect(0., TITLE + NAV, w, top))));
        d.areas.push((Area::Places, px(rect(0., top, self.side(), bottom))));
        d.areas.push((Area::Files, px(rect(g.area.l - g.beside, top, g.area.r, g.area.b))));
        if g.gallery {
            d.areas.push((Area::Preview, px(rect(g.area.l, top, g.area.r, g.area.t))));
        } else if self.pane_shown() > 0.5 {
            d.areas.push((Area::Preview, px(rect(w - 8. - self.pane_wide(), top, w - 8., bottom))));
        }
        d.areas.push((Area::Status, px(rect(0., bottom, w, h))));
        d.areas.retain(|a| a.1.right > a.1.left);
        if let Some(s) = sheet {
            d.areas.push((Area::Settings, whole(s)));
            d.ring = self.ring.filter(|r| r.0 == crate::window::Hot::Set).map(|r| r.1);
            d.parts = self.parts.borrow().iter().map(|p| (p.clone(), whole(p.area))).collect();
        } else {
            d.at = self.told_at();
            d.stops = self.told().into_iter().map(|(a, p)| (a, p.clone(), whole(p.area))).collect();
        }

        let first = g.range(t).0;
        for i in first..t.items.len().min(first + 600) {
            let r = g.place(t, i);
            if r.t >= g.area.b || g.aside && r.l >= g.area.r {
                break;
            }
            let seen = rect(r.l.max(g.area.l), r.t.max(g.area.t), r.r.min(g.area.r), r.b.min(g.area.b));
            if seen.w() > 0. && seen.h() > 0. && sheet.is_none_or(|s| r.l < s.l - 20.) {
                d.rows.push((i, px(seen), t.items[i].name.clone()));
            }
        }
        d.focus = t.focus.filter(|f| d.rows.iter().any(|r| r.0 == *f));
        let more = (g.all - g.seen()).max(0.);
        d.scrolled = if more > 0. { (t.scroll / more * 100.).clamp(0., 100.) as f64 } else { -1. }; // -1 is how "does not scroll" is said
        d.fits = if g.all > 0. { (g.seen() / g.all * 100.).clamp(0., 100.) as f64 } else { 100. };
        d
    }

    /// A screen reader pressed a part of the settings. Only what is there now can be pressed.
    pub fn press_part(&mut self, id: usize) {
        if self.sheet.is_some() && !self.sheet_out && self.parts.borrow().iter().any(|p| p.id == id && p.kind != Kind::Words) {
            self.set(id);
            self.redraw();
        }
    }

    /// Notes where things are, for whoever asks next.
    pub fn note(&self) {
        let d = Arc::new(self.describe());
        let Ok(mut known) = KNOWN.lock() else { return };
        let was = known.get_or_insert_default().insert(self.hwnd.0 as isize, d.clone());
        drop(known);
        // Screen readers say what the keys go to as soon as that is something else.
        let name = |d: &Described| d.focused().map(|w| (w, match w {
            What::Row(i) => d.rows.iter().find(|r| r.0 == i).map(|r| r.2.clone()),
            _ => None,
        }));
        if self.active
            && let (Some(now), Some(was)) = (name(&d), was)
            && Some(&now) != name(&was).as_ref()
        {
            moved(self.hwnd, now.0);
        }
    }
}

/// The doors into the part of Windows that does the asking. Using them in the usual way
/// would load it every time Kept starts.
struct Doors {
    give: unsafe extern "system" fn(HWND, WPARAM, LPARAM, *mut c_void) -> LRESULT,
    host: unsafe extern "system" fn(HWND, *mut *mut c_void) -> HRESULT,
    raise: unsafe extern "system" fn(*mut c_void, UIA_EVENT_ID) -> HRESULT,
}

fn doors() -> Option<&'static Doors> {
    static DOORS: std::sync::OnceLock<Option<Doors>> = std::sync::OnceLock::new();
    DOORS
        .get_or_init(|| unsafe {
            let core = LoadLibraryW(w!("uiautomationcore.dll")).ok()?;
            Some(Doors { give: std::mem::transmute(GetProcAddress(core, s!("UiaReturnRawElementProvider"))?), host: std::mem::transmute(GetProcAddress(core, s!("UiaHostProviderFromHwnd"))?), raise: std::mem::transmute(GetProcAddress(core, s!("UiaRaiseAutomationEvent"))?) })
        })
        .as_ref()
}

/// Answers WM_GETOBJECT. None: the question was another one, and Windows answers it itself.
pub fn answer(h: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if l.0 as i32 != UiaRootObjectId {
        return None;
    }
    let doors = doors()?;
    ASKED.store(true, Ordering::Relaxed);
    with(h, |window| window.note()); // when the window is busy, what the last painting noted has to do
    let root: IRawElementProviderSimple = Piece::new(h, What::Window).into();
    Some(unsafe { (doors.give)(h, w, l, root.as_raw()) })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Window,
    Area(Area),
    /// A file, by its place in the list.
    Row(usize),
    /// A line of a menu.
    Line(usize),
    /// A part of the settings, by its number.
    Part(usize),
    /// Something in the window itself, by its number.
    Stop(usize),
}

/// Asked on any thread, so it knows the window only by its number and never touches it.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot, IScrollProvider, IInvokeProvider, IToggleProvider, ISelectionItemProvider)]
struct Piece {
    window: isize,
    what: What,
}

fn nothing<T>() -> Result<T> {
    Err(Error::empty()) // "there is none", which is not a failure
}

impl Piece {
    fn new(window: HWND, what: What) -> Piece {
        Piece { window: window.0 as isize, what }
    }

    fn hwnd(&self) -> HWND {
        HWND(self.window as *mut c_void)
    }

    fn fragment(&self, what: What) -> Result<IRawElementProviderFragment> {
        Ok(Piece::new(self.hwnd(), what).into())
    }

    fn known(&self) -> Result<Arc<Described>> {
        let known = KNOWN.lock().ok().and_then(|k| k.as_ref()?.get(&self.window).cloned());
        known.ok_or_else(|| Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)))
    }

    /// In the window's own pixels.
    fn place(&self, d: &Described) -> Option<RECT> {
        match self.what {
            What::Window => {
                let mut r = RECT::default();
                unsafe { GetClientRect(self.hwnd(), &mut r).ok()? }
                Some(r)
            }
            What::Area(a) => d.areas.iter().find(|x| x.0 == a).map(|x| x.1),
            What::Row(i) => d.rows.iter().find(|x| x.0 == i).map(|x| x.1),
            What::Line(i) => d.lines.iter().find(|x| x.index == i).map(|x| x.place),
            What::Part(i) => d.parts.iter().find(|x| x.0.id == i).map(|x| x.1),
            What::Stop(i) => d.stops.iter().find(|x| x.1.id == i).map(|x| x.2),
        }
    }

    fn name(&self) -> String {
        match self.what {
            What::Window => String::new(),
            What::Area(a) => tr(match a {
                Area::Tabs => "Tabs",
                Area::Navigation => "Navigation",
                Area::Tools => "Tools",
                Area::Places => "Places",
                Area::Files => "Files",
                Area::Card => return self.known().map(|d| d.card.clone()).unwrap_or_default(),
                Area::Preview => "Preview",
                Area::Status => "Status",
                Area::Settings => "Settings",
            })
            .to_string(),
            What::Line(_) => self.line().map(|l| l.name).unwrap_or_default(),
            What::Part(_) | What::Stop(_) => self.part().map(|p| p.name).unwrap_or_default(),
            What::Row(i) => self.known().ok().and_then(|d| d.rows.iter().find(|r| r.0 == i).map(|r| r.2.clone())).unwrap_or_default(),
        }
    }

    fn line(&self) -> Option<MenuLine> {
        let What::Line(i) = self.what else { return None };
        self.known().ok()?.lines.iter().find(|l| l.index == i).cloned()
    }

    fn part(&self) -> Option<Part> {
        match self.what {
            What::Part(i) => self.known().ok()?.parts.iter().find(|p| p.0.id == i).map(|p| p.0.clone()),
            What::Stop(i) => self.known().ok()?.stops.iter().find(|p| p.1.id == i).map(|p| p.1.clone()),
            _ => None,
        }
    }

    /// Presses a part of the settings, when the window gets to it.
    fn press(&self) -> Result<()> {
        let Some(p) = self.part().filter(|p| p.kind != Kind::Words) else { return Err(Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))) };
        unsafe { PostMessageW(Some(self.hwnd()), WM_PRESS, WPARAM(p.id), LPARAM(matches!(self.what, What::Stop(_)) as isize)) }
    }

    /// Asks the window to do it, when it gets to it.
    fn scroll_to(&self, percent: f64) -> Result<()> {
        if self.what != What::Area(Area::Files) {
            return Err(E_INVALIDARG.into());
        }
        unsafe { PostMessageW(Some(self.hwnd()), WM_SCROLLTO, WPARAM((percent.clamp(0., 100.) * 1000.) as usize), LPARAM(0)) }
    }
}

impl Window {
    /// The files, as far down as a program asked: in thousandths of a hundredth of the way.
    pub fn scroll_asked(&mut self, thousandths: usize) {
        let g = self.grid(self.tab());
        let more = (g.all - g.seen()).max(0.);
        self.tab_mut().scroll_to = (more * thousandths as f32 / 100_000.).clamp(0., more);
        self.redraw();
    }
}

impl IRawElementProviderSimple_Impl for Piece_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        if pattern == UIA_ScrollPatternId && self.what == What::Area(Area::Files) {
            let scroll: IScrollProvider = Piece::new(self.hwnd(), self.what).into();
            return scroll.cast();
        }
        if let Some(part) = self.part() {
            let piece = Piece::new(self.hwnd(), self.what);
            match (part.kind, pattern) {
                (Kind::Button | Kind::Edit, UIA_InvokePatternId) => return IInvokeProvider::from(piece).cast(),
                (Kind::Switch, UIA_TogglePatternId) => return IToggleProvider::from(piece).cast(),
                (Kind::Page | Kind::Option, UIA_SelectionItemPatternId) => return ISelectionItemProvider::from(piece).cast(),
                _ => {}
            }
        }
        nothing()
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let kind = match self.what {
            What::Window if property == UIA_ControlTypePropertyId && self.known().is_ok_and(|d| !d.lines.is_empty()) => UIA_MenuControlTypeId,
            What::Window => return Ok(VARIANT::default()), // Windows knows about the window itself
            What::Line(_) => UIA_MenuItemControlTypeId,
            What::Area(Area::Tabs) => UIA_TabControlTypeId,
            What::Area(Area::Navigation | Area::Tools) => UIA_ToolBarControlTypeId,
            What::Area(Area::Places | Area::Files) => UIA_ListControlTypeId,
            What::Area(Area::Status) => UIA_StatusBarControlTypeId,
            What::Area(_) => UIA_PaneControlTypeId,
            What::Row(_) => UIA_ListItemControlTypeId,
            What::Part(_) | What::Stop(_) => match self.part().map(|p| p.kind) {
                Some(Kind::Page) => UIA_TabItemControlTypeId,
                Some(Kind::Switch) => UIA_CheckBoxControlTypeId,
                Some(Kind::Option) => UIA_RadioButtonControlTypeId,
                Some(Kind::Button) => UIA_ButtonControlTypeId,
                Some(Kind::Edit) => UIA_EditControlTypeId,
                _ => UIA_TextControlTypeId,
            },
        };
        Ok(match property {
            UIA_ControlTypePropertyId => VARIANT::from(kind.0),
            UIA_NamePropertyId => VARIANT::from(BSTR::from(self.name())),
            UIA_IsEnabledPropertyId if matches!(self.what, What::Line(_)) => VARIANT::from(self.line().is_some_and(|l| l.on)),
            UIA_AcceleratorKeyPropertyId => VARIANT::from(BSTR::from(self.line().map(|l| l.keys).unwrap_or_default())),
            UIA_ItemStatusPropertyId => VARIANT::from(BSTR::from(self.line().map_or("", |l| if l.checked { tr("Chosen") } else if l.more { tr("Has more") } else { "" }))),
            UIA_HelpTextPropertyId if matches!(self.what, What::Part(_) | What::Stop(_)) => VARIANT::from(BSTR::from(self.part().map(|p| p.about).unwrap_or_default())),
            UIA_IsOffscreenPropertyId if matches!(self.what, What::Part(_)) => VARIANT::from(!self.part().is_some_and(|p| p.seen)),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId | UIA_IsEnabledPropertyId => VARIANT::from(true),
            UIA_IsOffscreenPropertyId => VARIANT::from(self.known().is_ok_and(|d| self.place(&d).is_none())),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(match self.what {
                What::Row(_) | What::Line(_) => true,
                What::Part(_) | What::Stop(_) => self.part().is_some_and(|p| p.kind != Kind::Words),
                _ => false,
            }),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(self.known().is_ok_and(|d| d.focused() == Some(self.what))),
            UIA_FrameworkIdPropertyId => VARIANT::from(BSTR::from("Kept")),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        if self.what != What::Window {
            return nothing();
        }
        let doors = doors().ok_or_else(|| Error::from(E_NOTIMPL))?;
        unsafe {
            let mut out = std::ptr::null_mut();
            (doors.host)(self.hwnd(), &mut out).ok()?;
            Ok(IRawElementProviderSimple::from_raw(out))
        }
    }
}

impl IRawElementProviderFragment_Impl for Piece_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let d = self.known()?;
        // The brothers and sisters of this one, in order, and which of them it is.
        let beside = |all: Vec<What>, forward: bool| {
            let at = all.iter().position(|w| *w == self.what)?;
            if forward { all.get(at + 1).copied() } else { at.checked_sub(1).map(|i| all[i]) }
        };
        let areas = || d.areas.iter().map(|a| What::Area(a.0)).collect::<Vec<_>>();
        let lines = || d.lines.iter().map(|l| What::Line(l.index)).collect::<Vec<_>>();
        // In which area this one stands.
        let home = || match self.what {
            What::Part(_) => Some(Area::Settings),
            What::Row(_) => Some(Area::Files),
            What::Stop(i) => d.stops.iter().find(|s| s.1.id == i).map(|s| s.0),
            _ => None,
        };
        let around = || home().map(|a| d.within(a)).unwrap_or_default();
        let to = match (self.what, direction) {
            (What::Part(_) | What::Row(_) | What::Stop(_), NavigateDirection_Parent) => home().map(What::Area),
            (What::Part(_) | What::Row(_) | What::Stop(_), NavigateDirection_NextSibling) => beside(around(), true),
            (What::Part(_) | What::Row(_) | What::Stop(_), NavigateDirection_PreviousSibling) => beside(around(), false),
            (What::Window, NavigateDirection_FirstChild) if !d.lines.is_empty() => lines().first().copied(),
            (What::Window, NavigateDirection_LastChild) if !d.lines.is_empty() => lines().last().copied(),
            (What::Line(_), NavigateDirection_Parent) => Some(What::Window),
            (What::Line(_), NavigateDirection_NextSibling) => beside(lines(), true),
            (What::Line(_), NavigateDirection_PreviousSibling) => beside(lines(), false),
            (What::Window, NavigateDirection_FirstChild) => areas().first().copied(),
            (What::Window, NavigateDirection_LastChild) => areas().last().copied(),
            (What::Area(_), NavigateDirection_Parent) => Some(What::Window),
            (What::Area(_), NavigateDirection_NextSibling) => beside(areas(), true),
            (What::Area(_), NavigateDirection_PreviousSibling) => beside(areas(), false),
            (What::Area(a), NavigateDirection_FirstChild) => d.within(a).first().copied(),
            (What::Area(a), NavigateDirection_LastChild) => d.within(a).last().copied(),
            _ => None,
        };
        match to {
            Some(what) => self.fragment(what),
            None => nothing(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let (kind, index) = match self.what {
            What::Window => return nothing(), // the window's own is used
            What::Area(a) => (1, a as i32),
            What::Row(i) => (2, i as i32),
            What::Line(i) => (3, i as i32),
            What::Part(i) => (4, i as i32),
            What::Stop(i) => (5, i as i32),
        };
        unsafe {
            let list = SafeArrayCreateVector(VT_I4, 0, 3);
            if list.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            for (i, value) in [UiaAppendRuntimeId as i32, kind, index].into_iter().enumerate() {
                SafeArrayPutElement(list, &(i as i32), &value as *const i32 as *const c_void)?;
            }
            Ok(list)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let d = self.known()?;
        let Some(r) = self.place(&d) else { return Ok(UiaRect::default()) };
        let mut corner = POINT::default();
        unsafe { _ = ClientToScreen(self.hwnd(), &mut corner) }
        Ok(UiaRect { left: (corner.x + r.left) as f64, top: (corner.y + r.top) as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        nothing()
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Piece::new(self.hwnd(), What::Window).into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Piece_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let d = self.known()?;
        let mut corner = POINT::default();
        unsafe { _ = ClientToScreen(self.hwnd(), &mut corner) }
        let (x, y) = (x as i32 - corner.x, y as i32 - corner.y);
        let has = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if let Some(line) = d.lines.iter().find(|l| has(&l.place)) {
            return self.fragment(What::Line(line.index));
        }
        // The settings lie over the rest, and are the last in the list.
        let Some(area) = d.areas.iter().rev().find(|a| has(&a.1)) else { return nothing() };
        if area.0 == Area::Files
            && let Some(row) = d.rows.iter().find(|r| has(&r.1))
        {
            return self.fragment(What::Row(row.0));
        }
        if area.0 == Area::Settings
            && let Some(part) = d.parts.iter().find(|p| p.0.seen && has(&p.1))
        {
            return self.fragment(What::Part(part.0.id));
        }
        self.fragment(What::Area(area.0))
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let d = self.known()?;
        match d.focused() {
            Some(what) => self.fragment(what),
            None => nothing(),
        }
    }
}

impl IInvokeProvider_Impl for Piece_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}

impl IToggleProvider_Impl for Piece_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.part().is_some_and(|p| p.on) { ToggleState_On } else { ToggleState_Off })
    }
}

impl ISelectionItemProvider_Impl for Piece_Impl {
    fn Select(&self) -> Result<()> {
        self.press()
    }

    fn AddToSelection(&self) -> Result<()> {
        self.press()
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn IsSelected(&self) -> Result<BOOL> {
        Ok(self.part().is_some_and(|p| p.on).into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        let area = match self.what {
            What::Stop(i) => self.known()?.stops.iter().find(|s| s.1.id == i).map_or(Area::Tabs, |s| s.0),
            _ => Area::Settings,
        };
        Ok(Piece::new(self.hwnd(), What::Area(area)).into())
    }
}

impl IScrollProvider_Impl for Piece_Impl {
    fn Scroll(&self, _: ScrollAmount, vertical: ScrollAmount) -> Result<()> {
        let d = self.known()?;
        if d.scrolled < 0. {
            return Ok(());
        }
        let step = match vertical {
            ScrollAmount_LargeDecrement => -d.fits,
            ScrollAmount_SmallDecrement => -d.fits / 8.,
            ScrollAmount_SmallIncrement => d.fits / 8.,
            ScrollAmount_LargeIncrement => d.fits,
            _ => return Ok(()),
        };
        self.scroll_to((d.scrolled + step * 100. / (100. - d.fits).max(1.)).clamp(0., 100.))
    }

    fn SetScrollPercent(&self, _: f64, vertical: f64) -> Result<()> {
        if !(0. ..=100.).contains(&vertical) {
            return Ok(()); // -1 means "leave it where it is"
        }
        self.scroll_to(vertical)
    }

    fn HorizontalScrollPercent(&self) -> Result<f64> {
        Ok(-1.)
    }

    fn VerticalScrollPercent(&self) -> Result<f64> {
        Ok(self.known()?.scrolled)
    }

    fn HorizontalViewSize(&self) -> Result<f64> {
        Ok(100.)
    }

    fn VerticalViewSize(&self) -> Result<f64> {
        Ok(self.known()?.fits)
    }

    fn HorizontallyScrollable(&self) -> Result<BOOL> {
        Ok(false.into())
    }

    fn VerticallyScrollable(&self) -> Result<BOOL> {
        Ok((self.known()?.scrolled >= 0.).into())
    }
}
