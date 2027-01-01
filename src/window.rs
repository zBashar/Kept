//! One window: its tabs and folders. Keys and mouse are in input.rs, menus in menus.rs, painting in paint.rs.
//!
//! Windows can call a window again while it is still busy, for example when a menu opens. So nothing that shows something of
//! its own runs while the window is in use: it is put aside with `later` and runs right after.
use crate::app::*;
use crate::words::{arabic, tr, trf};
use crate::base::*;
use crate::field::Field;
use crate::files::*;
use crate::jobs::{self, Job, Kind};
use crate::panel::Question;
use crate::look::*;
use crate::pictures::{Picture, Wanted};
use crate::settings::{View, known_folder};
use crate::{copy, explorer, paint, shell, update};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// A locked archive and what is to happen once its password is there.
pub struct Ask {
    pub zip: String,
    pub then: Then,
    pub wrong: bool,
    pub trying: bool,
}

pub enum Then {
    Start(Box<Job>),
    /// Its list is read again.
    Look,
    Nothing,
}

pub struct Tried {
    zip: String,
    fits: bool,
}

#[derive(Default)]
pub struct Tab {
    /// A new folder was asked for and its files have not come yet.
    pub fresh: bool,
    /// Files that are here but not shown, as the program that asks wants another kind.
    pub held: usize,
    /// When the files of a new folder came, so that they can fade in.
    pub arrived: u64,
    pub id: usize,
    /// Empty: This PC.
    pub path: String,
    pub back: Vec<String>,
    pub next: Vec<String>,
    pub items: Vec<Item>,
    /// With "Group by": where each group starts among the files, and its title. Empty without.
    pub groups: Vec<(usize, String)>,
    pub focus: Option<usize>,
    pub anchor: Option<usize>,
    pub scroll: f32,
    pub scroll_to: f32,
    pub view: View,
    pub error: u32,
    pub loading: bool,
    pub dirty: bool,
    pub serial: u32,
    pub asked: u64,
    pub query: String,
    /// Search the whole PC, not only this folder.
    pub whole: bool,
    /// The folder is inside a ZIP: it can be read and copied out of, and nothing else.
    pub packed: bool,
    pub cancel: Cancel,
    pub watcher: Watcher,
    /// Select these once they are listed.
    pub pick: Vec<String>,
    /// And start renaming this one.
    pub rename_next: String,
}

impl Tab {
    /// One file large, all of them in a strip below.
    pub fn gallery(&self) -> bool {
        self.view.icons == crate::paint::GALLERY && self.query.is_empty() && !self.drives()
    }

    /// Names with small signs, in several columns.
    pub fn compact(&self) -> bool {
        matches!(self.view.icons, crate::paint::SMALL | crate::paint::LIST) && self.query.is_empty() && !self.drives()
    }
    /// The one of these that goes down and then across.
    pub fn list(&self) -> bool {
        self.view.icons == crate::paint::LIST && self.compact()
    }
    /// The files move sideways.
    pub fn aside(&self) -> bool {
        self.gallery() || self.list()
    }

    /// The list shows the drives.
    pub fn drives(&self) -> bool {
        self.path.is_empty() && self.query.is_empty()
    }
    pub fn everywhere(&self) -> bool {
        !self.query.is_empty() && (self.whole || self.path.is_empty())
    }
    /// The Recycle Bin, where every line says where it came from.
    pub fn bin(&self) -> bool {
        crate::bin::is(&self.path) && !self.everywhere()
    }
    pub fn path_of(&self, i: &Item) -> String {
        if self.drives() || (crate::device::is(&self.path) && !self.everywhere()) {
            i.place.clone()
        } else if crate::net::root(&self.path) && !self.everywhere() {
            format!("\\\\{}", i.name)
        } else if self.everywhere() || self.bin() {
            join(&i.place, &i.name)
        } else if i.place.is_empty() {
            join(&self.path, &i.name)
        } else {
            join(&join(&self.path, &i.place), &i.name)
        }
    }
    pub fn path_at(&self, i: usize) -> String {
        self.items.get(i).map_or(String::new(), |i| self.path_of(i))
    }
    pub fn chosen(&self) -> usize {
        self.items.iter().filter(|i| i.selected).count()
    }
    pub fn selected(&self) -> Vec<String> {
        self.items.iter().filter(|i| i.selected).map(|i| self.path_of(i)).collect()
    }
    /// In the Recycle Bin two files can have the same name and place: the time each was deleted tells them apart.
    pub fn selected_in_bin(&self) -> Vec<(String, u64)> {
        self.items.iter().filter(|i| i.selected).map(|i| (self.path_of(i), i.modified)).collect()
    }
}

/// Column view: one folder above the open one.
pub struct Above {
    pub path: String,
    pub items: Vec<Item>,
    /// Below zero until it is first shown.
    pub scroll: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub enum Hot {
    #[default]
    None,
    Drag,
    Tab,
    TabClose,
    TabAdd,
    BinEmpty,
    BinRestore,
    Minimize,
    Maximize,
    Close,
    Back,
    Forward,
    Up,
    Refresh,
    Address,
    Crumb,
    Search,
    SearchClear,
    KeyField,
    Stage,
    AskNo,
    AskCard,
    Unlock,
    Scope,
    New,
    Cut,
    Copy,
    Paste,
    Rename,
    Delete,
    Sort,
    View,
    Tools,
    More,
    /// The folders at the side as a menu, where a window is too small for them.
    Places,
    Preview,
    Place,
    PlaceEdge,
    /// The card with the code for a phone: a press beside it closes it.
    Share,
    ShareCard,
    /// One of the linked tools in the toolbar.
    Tool,
    /// The settings: the button, the sheet itself, and one thing in it that can be pressed.
    Gear,
    /// The small "i" on a preview.
    Info,
    /// A video or a sound in the preview, and the line that shows how far it is.
    Play,
    Seek,
    /// The pages of a PDF in the preview, which the wheel moves.
    Pages,
    /// One of the small pages beside a PDF.
    Leaf,
    /// The look at a font: installing, removing and its styles; a slider; the words of one's own.
    Font,
    Axis,
    SampleField,
    /// Install in the bar of tools, for the selected files.
    Install,
    /// Starts the installer that is looked at.
    Setup,
    /// While a program waits for a file: use this folder, or go back to its own window.
    Pick,
    Sheet,
    Set,
    List,
    /// Column view: a line in one of the folders above. The column is in the high part of the index.
    Above,
    Column,
    ColumnEdge,
    Scroll,
    PaneEdge,
    ViewList,
    ViewGrid,
    RenameField,
    Look,
    LookOpen,
    Restart,
    StopWork,
    /// A colour of the picture in the preview. Its index is the colour.
    Swatch,
}

/// Something on screen that answers to the mouse.
#[derive(Clone, Copy, Default, Debug)]
pub struct Zone {
    pub hot: Hot,
    pub index: usize,
    pub area: Rect,
    pub tip: &'static str,
}

#[derive(Clone, Default)]
pub struct Place {
    pub name: String,
    pub path: String,
    pub line: bool,
    pub pinned: bool,
    /// One of the folders at the top, which can be put in another order by dragging.
    pub quick: bool,
    /// One of `look::TAGS`: pressing it shows everything that carries the tag.
    pub tag: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Hold {
    #[default]
    None,
    Item,
    Marquee,
    Scroll,
    Sidebar,
    /// A folder of the sidebar is held, to be put elsewhere in it.
    Place,
    Pane,
    Column,
    Text,
    /// The colour wheel in the settings, or its slider.
    Wheel,
    /// A slider of a font.
    Axis,
    /// A tab is held: it goes to another place in the row, or out into a window of its own.
    Tab,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Address,
    Search,
    Rename,
    /// The name a program's file is saved under, in the strip at the bottom.
    Save,
    /// A field the program added to its Open or Save window, shown in Kept's bar.
    Extra,
    /// The password of the PDF that is previewed.
    Key,
    /// Words of one's own, to see them in the font that is looked at.
    Sample,
}

pub struct Cached {
    pub bitmap: Option<ID2D1Bitmap>,
    pub used: Cell<u64>,
    pub dimensions: String,
    pub colors: Vec<u32>,
    /// Only the sign of its kind: the picture in it cannot be shown.
    pub sign: bool,
}

pub const T_CHANGED: usize = 1;
pub const T_BLINK: usize = 2;
pub const T_MARQUEE: usize = 3;
pub const T_HOVER: usize = 4;
pub const T_NOTICE: usize = 5;
pub const T_WORK: usize = 6;
pub const T_SHARE: usize = 7;
pub const T_PLAY: usize = 8;
pub const T_UPDATING: usize = 9;
/// The small window for a program's file makes sure, for a few seconds, that it is the one in front.
pub const T_FRONT: usize = 10;
/// Looks now and then whether another Kashkool program gave all of them a new style.
pub const T_STYLE: usize = 11;
/// In Clear: looks whether another window lies under this one (`under.rs`).
pub const T_UNDER: usize = 12;

type Later = Box<dyn FnOnce(HWND)>;

pub struct Window {
    pub hwnd: HWND,
    pub tips: HWND,
    pub canvas: Canvas,
    pub look: Look,
    pub tabs: Vec<Tab>,
    pub closed: Vec<String>,
    pub current: usize,
    pub last_tab: usize,
    /// Where the left edge of the held tab is while it is being moved.
    pub tab_at: Option<f32>,
    /// The tabs beside it make room softly until then.
    pub tabs_settle: u64,
    /// This window hangs on the mouse by its only tab. Let go over the tabs of another window it goes in there.
    pub torn: bool,
    /// The colour wheel: its picture, where it and its slider are, and the colour under the mouse while it is held.
    pub wheel: RefCell<Option<(u32, ID2D1Bitmap)>>,
    pub wheel_places: Cell<(Rect, Rect)>,
    pub wheel_at: Option<(f32, f32, f32)>,
    /// Where it was let go.
    pub wheel_last: Option<(f32, f32, f32)>,
    /// The style the arrow keys point at, by its place in the list. The window does not wear it.
    pub pointed: Option<usize>,
    /// A tab of another window would be put here.
    pub tab_slot: Option<usize>,
    pub width: f32,
    pub height: f32,
    pub sidebar: f32,
    /// What this window is too small for.
    pub fold: Cell<crate::paint::Fold>,
    pub pane: f32,
    pub preview: bool,

    // Filled while painting.
    pub zones: RefCell<Vec<Zone>>,
    pub crumbs: RefCell<Vec<String>>,
    /// Column view: what is in the folders above, read when first shown.
    pub above: RefCell<Vec<Above>>,
    /// Gallery: the file that stands large.
    pub stage: RefCell<String>,
    /// A file drawn by a part of Windows, and where this frame wants one.
    pub layout: RefCell<Option<crate::layout::Layout>>,
    pub layout_want: RefCell<Option<(String, Rect)>>,
    pub wanted: RefCell<Vec<Wanted>>,
    pub moving: Cell<bool>,
    /// Liquid glass is to be drawn once unseen, while nothing else goes on.
    pub warming: bool,
    /// Does another window lie under this one? Only known where one sees through the window.
    pub under: Option<bool>,
    /// How far each thing under the mouse has lit up, from 0 to 1, for the small animations.
    pub glow: RefCell<HashMap<(Hot, usize), f32>>,
    /// Things on their way from one place or state to another, by a number of their own: how far each is.
    pub slides: RefCell<HashMap<usize, f32>>,
    pub lively: bool,
    pub rename_box: Cell<Rect>,

    pub hot: Zone,
    pub pressed_zone: Zone,
    pub mouse: Dot,
    pub pressed: Dot,
    pub places: Vec<Place>,
    /// Snipt, Typt, Kashkool and whatever else is linked: each has a button of its own.
    pub tools: Vec<crate::tools::Tool>,
    /// The little pictures of the styles, by what they show.
    pub littles: RefCell<std::collections::HashMap<String, windows::Win32::Graphics::Direct2D::ID2D1Bitmap>>,
    /// When they were last looked up.
    pub tools_seen: u64,
    /// What the settings showed when they were last painted, for screen readers.
    pub parts: RefCell<Vec<crate::describe::Part>>,

    pub address: Field,
    pub search: Field,
    pub rename: Field,
    pub save_name: Field,
    /// The field of the program that is being typed in, and which one of its additions that is.
    pub extra_text: Field,
    pub pdf_key: Field,
    pub sample: Field,
    pub font: RefCell<crate::fonts::Shown>,
    pub setup: RefCell<crate::setups::Shown>,
    /// The locked PDF that is shown.
    pub pdf_path: RefCell<String>,
    pub extra_at: usize,
    pub front_tries: u32,
    /// How often in a row it was found put away while a program waits for it.
    pub unseen: u32,
    /// Rounds the options of a busy program are not read, and how often in a row they did not fit together.
    pub quiet: u32,
    pub wrong: u32,
    /// A small window that is only there to choose a file for another program. It closes when that is done.
    pub small: bool,
    /// It was made for saving. Where something was saved is not where the next file to open is looked for.
    pub save_window: bool,
    pub field: Option<Which>,
    /// The full path of the file being renamed.
    pub renaming: String,

    pub hold: Hold,
    /// In the list's own coordinates.
    /// Where the Tab key has gone, see ring.rs. None: to the files, or to a field.
    pub ring: Option<(Hot, usize)>,
    /// How high and low the parts of the settings really stand, also those out of sight.
    pub spans: std::cell::RefCell<Vec<(usize, f32, f32)>>,
    pub weighed: std::cell::RefCell<Option<Weighed>>,
    /// A letter was typed that no name can have: said right at the name, until the next one.
    pub bad_name: bool,
    /// With the settings open: the files beside them were pressed last, so the keys are for those.
    pub on_files: bool,
    /// Something changed in an open folder, and it will be read again shortly. And when that was last done.
    changes: bool,
    refreshed: u64,
    pub marquee: Rect,
    /// Selected when the marquee started.
    pub before: HashSet<usize>,
    pub jumped: bool,
    pub grab: f32,
    pub pressed_index: Option<usize>,
    /// A click on one of several selected files selects only it, but not before the button is up.
    pub single: bool,
    /// Pressed with Ctrl on a file that was chosen: it is no longer, once it is let go.
    pub leaves: bool,

    /// The folder a drag is over.
    pub drop_on: Option<String>,
    /// Where the rows of the sidebar are: which place, its top and its bottom.
    pub place_rows: RefCell<Vec<(usize, f32, f32)>>,
    /// How far down the sidebar is, and how far it can go: it has more rows than room with many disks, tags or pins.
    pub side_to: Cell<f32>,
    pub side_most: Cell<f32>,
    /// What a touchpad has pinched so far: many small turns are one step of the size.
    pinched: f32,
    /// Where the mark of the place one is in stands in the sidebar right now, on its way to its row.
    pub marker: Cell<f32>,
    /// How long the last picture took, in seconds: what moves goes that much further.
    pub step: Cell<f32>,
    /// Where in the sidebar a folder would land: before this place.
    pub slot: Option<usize>,
    /// The files that are dragged would be put where the mouse is, within their own folder.
    pub loose: bool,
    pub dropping: bool,
    pub dragging: bool,

    pub pictures: HashMap<String, Cached>,
    pub frame: u64,
    pub painted: std::time::Instant,
    /// When the window last got another size.
    pub sized: std::time::Instant,
    pub flow: RefCell<crate::flow::Flow>,

    pub cut: HashSet<String>,
    /// The clipboard as it was when a cut was pasted.
    pub pasted: u32,
    pub notice: String,
    pub notice_at: u64,
    pub notice_good: bool,
    pub typed: String,
    pub typed_at: u64,
    /// The space bar: the selected file, large.
    pub looking: bool,
    /// The look at a file is on its way back into the file.
    pub look_out: bool,
    /// The settings are on their way out.
    pub sheet_out: bool,
    /// The card with the code for a phone, while files are offered to one.
    pub sharing: Option<crate::share::Share>,
    /// A locked archive waits for its password.
    pub asking: Option<Ask>,
    /// The settings, open at the side.
    pub sheet: Option<crate::sheet::Sheet>,
    /// The text file that is previewed: what it is, and its first part.
    pub peek_words: RefCell<crate::peek::Words>,
    pub waves: RefCell<(String, std::sync::Arc<std::sync::Mutex<Vec<f32>>>)>,
    pub player: RefCell<Option<crate::peek::Player>>,
    /// The file that nothing here could play: the preview says so instead of showing a player.
    pub unplayable: RefCell<String>,
    pub seek_line: Cell<(f32, f32)>,
    pub pdf: RefCell<crate::peek::Pdf>,
    /// A program is waiting for a file to be chosen here.
    pub pick: Option<crate::dialogs::Pick>,
    /// How many arrived files were already told about.
    pub share_told: usize,
    pub active: bool,
    pub closing: bool,
    /// "Check for updates" was pressed here and the answer is not in yet: the settings show how far it is.
    pub updating: bool,
    /// What the last look for an update found, for the button that asked: "Up to date".
    pub update_said: &'static str,

    after: Vec<Later>,
}

/// What stands behind an address on another computer: the path, and whether it is a folder. None: nothing.
pub struct Found {
    pub typed: String,
    pub path: Option<(String, bool)>,
}

/// What the window handle points to.
struct Holder {
    window: RefCell<Option<Window>>,
    /// Asked for while it was busy.
    paint: Cell<bool>,
    size: Cell<bool>,
}

const CLASS: PCWSTR = w!("KeptWindow");

fn holder(h: HWND) -> Option<Rc<Holder>> {
    unsafe {
        let raw = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Holder;
        if raw.is_null() {
            return None;
        }
        Rc::increment_strong_count(raw);
        Some(Rc::from_raw(raw))
    }
}

/// Uses a window, then runs what was put aside meanwhile.
pub fn with<R>(h: HWND, use_it: impl FnOnce(&mut Window) -> R) -> Option<R> {
    let holder = holder(h)?;
    let (result, after) = {
        let mut slot = holder.window.try_borrow_mut().ok()?;
        let window = slot.as_mut()?;
        let result = use_it(window);
        if holder.size.take() {
            window.canvas.resize();
            holder.paint.set(true);
        }
        (result, std::mem::take(&mut window.after))
    };
    if holder.paint.take() {
        unsafe { _ = InvalidateRect(Some(h), None, false) }
    }
    for work in after {
        work(h);
    }
    Some(result)
}

pub fn each(mut use_it: impl FnMut(&mut Window)) {
    let all = app().windows.clone();
    for w in all {
        with(w.hwnd(), &mut use_it);
    }
}

fn frame_top(h: HWND) -> i32 {
    unsafe {
        let dpi = GetDpiForWindow(h);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

extern "system" fn proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let usual = || DefWindowProcW(h, message, w, l);
        match message {
            WM_NCCREATE => {
                let about = &*(l.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(h, GWLP_USERDATA, about.lpCreateParams as isize);
                return usual();
            }
            WM_NCCALCSIZE if w.0 != 0 => {
                let r = &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                let top = r.top;
                usual(); // keeps the invisible borders for resizing
                let r = &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                r.top = top + if IsZoomed(h).as_bool() { frame_top(h) } else { 0 };
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let s = GetDpiForWindow(h) as f32 / 96.;
                // One that stands in for a program's window has that program's choices at its foot.
                let least = if GetPropW(h, w!("KeptPick")).is_invalid() { crate::paint::LEAST } else { (480., 360.) };
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (least.0 * s) as i32, y: (least.1 * s) as i32 };
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_NCDESTROY => {
                crate::describe::forget(h);
                let raw = SetWindowLongPtrW(h, GWLP_USERDATA, 0) as *const Holder;
                if !raw.is_null() {
                    let holder = Rc::from_raw(raw);
                    if let Ok(mut slot) = holder.window.try_borrow_mut() {
                        drop(slot.take());
                    }
                }
                return usual();
            }
            WM_DESTROY => {
                let known = app().windows.contains(&Win::of(h));
                if known {
                    _ = RevokeDragDrop(h);
                    _ = RemoveClipboardFormatListener(h);
                    if shell::clipboard_is_ours() {
                        _ = OleFlushClipboard(); // so it can still be pasted after this closes
                    }
                    app().windows.retain(|w| *w != Win::of(h));
                    if app().windows.is_empty() {
                        nobody_left();
                    }
                }
                return LRESULT(0);
            }
            _ => {}
        }
        if message == WM_GETOBJECT {
            // Works while the window is busy too, from what the last painting noted.
            return crate::describe::answer(h, w, l).unwrap_or_else(usual);
        }
        let Some(holder) = holder(h) else { return usual() };
        if holder.window.try_borrow_mut().is_err() {
            match message {
                WM_PAINT => {
                    _ = ValidateRect(Some(h), None);
                    holder.paint.set(true);
                }
                WM_SIZE => holder.size.set(true),
                WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
                WM_LISTED | WM_FOUND | WM_CHANGED | WM_PICTURE | WM_JOBDONE | WM_SIZED | WM_FONTS | WM_TOOLS | WM_WEIGHED | WM_PRESS | WM_WORD | WM_SCROLLTO => _ = PostMessageW(Some(h), message, w, l),
                _ => return usual(),
            }
            return LRESULT(0);
        }
        match with(h, |window| window.message(message, w, l)).flatten() {
            Some(answer) => LRESULT(answer),
            None => usual(),
        }
    }
}

fn low(l: LPARAM) -> i32 {
    (l.0 & 0xFFFF) as i16 as i32
}
fn high(l: LPARAM) -> i32 {
    (l.0 >> 16 & 0xFFFF) as i16 as i32
}

thread_local! {
    /// The next window to be made is a small one, for choosing a file.
    /// The window of the program that asks for a file.
    pub static OVER: Cell<isize> = const { Cell::new(0) };
    /// The border is held right now, and was moved.
    static PULLED: Cell<bool> = const { Cell::new(false) };
    pub static SMALL: Cell<bool> = const { Cell::new(false) };
    /// The next window comes back by itself and must not come to the front.
    pub static BEHIND: Cell<bool> = const { Cell::new(false) };
    /// Where the next window is to be: left, top, width and height on the screen.
    pub static AT: Cell<Option<[i32; 4]>> = const { Cell::new(None) };
}

/// Puts the files of a tab into their groups, in the order they already have, and notes where each group starts.
/// Not in a search, in This PC, or in column view.
pub(crate) fn regroup(t: &mut Tab) {
    t.groups.clear();
    if t.view.group == 0 || t.drives() || !t.query.is_empty() || (t.view.icons < 0 && t.view.icons != crate::paint::SMALL) || t.items.is_empty() {
        return;
    }
    // A FILETIME counts tenths of microseconds since 1601.
    // Days are counted by the clock of this PC, so "Today" begins at its midnight.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToLocalFileTime(from: *const u64, to: *mut u64) -> i32;
    }
    let here = |time: u64| {
        let mut local = time;
        unsafe { FileTimeToLocalFileTime(&time, &mut local) };
        local / 10_000_000
    };
    let now = here((std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) + 11_644_473_600) * 10_000_000);
    const DAY: u64 = 86_400;
    let today = now / DAY;
    let kinds: Vec<&'static str> = {
        let mut kinds: Vec<&'static str> = t.items.iter().filter(|i| !i.folder()).map(|i| i.kind).collect::<std::collections::HashSet<_>>().into_iter().collect();
        kinds.sort_by_key(|k| k.to_lowercase());
        kinds
    };
    let by = t.view.group;
    let of = |i: &Item| -> (usize, String) {
        match by {
            1 if i.folder() => (0, tr("Folders").to_string()),
            1 => (1 + kinds.iter().position(|k| *k == i.kind).unwrap_or(0), if i.kind.is_empty() { tr("Files").to_string() } else { i.kind.to_string() }),
            2 => {
                let day = here(i.modified) / DAY;
                let ago = today.saturating_sub(day);
                match ago {
                    0 => (0, tr("Today")),
                    1 => (1, tr("Yesterday")),
                    2..=7 => (2, tr("Last 7 days")),
                    8..=30 => (3, tr("Last 30 days")),
                    31..=365 => (4, tr("Last 12 months")),
                    _ => (5, tr("Older")),
                }
                .pipe(|(n, s)| (n, s.to_string()))
            }
            _ if i.folder() => (0, tr("Folders").to_string()),
            _ => match i.size {
                0 => (1, tr("Empty")),
                1..=1_048_575 => (2, tr("Small, under 1 MB")),
                1_048_576..=104_857_599 => (3, tr("Medium, 1 to 100 MB")),
                104_857_600..=1_073_741_823 => (4, tr("Large, 100 MB to 1 GB")),
                _ => (5, tr("Huge, over 1 GB")),
            }
            .pipe(|(n, s)| (n, s.to_string())),
        }
    };
    let mut ranked: Vec<(usize, String, Item)> = std::mem::take(&mut t.items).into_iter().map(|i| { let (n, title) = of(&i); (n, title, i) }).collect();
    ranked.sort_by_key(|r| r.0); // stable: inside a group the chosen order stays
    let mut last = usize::MAX;
    for (index, (n, title, item)) in ranked.into_iter().enumerate() {
        if n != last {
            t.groups.push((index, title));
            last = n;
        }
        t.items.push(item);
    }
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}

fn screen_of(monitor: windows::Win32::Graphics::Gdi::HMONITOR) -> (String, RECT) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO, MONITORINFOEXW};
    let mut m = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
    unsafe { _ = GetMonitorInfoW(monitor, &mut m as *mut _ as *mut MONITORINFO) }
    (text(&m.szDevice), m.monitorInfo.rcWork)
}

/// A window in which a file is chosen: over the program that asks, on its screen, at the size it was given there by
/// hand. Without one it is roomy, about two thirds of the screen.
fn arrange(h: HWND) {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromWindow};
    unsafe {
        let program = HWND(OVER.take() as *mut _);
        let (mut r, mut at) = (RECT::default(), POINT::default());
        let there = !program.is_invalid() && IsWindowVisible(program).as_bool() && !IsIconic(program).as_bool() && GetWindowRect(program, &mut r).is_ok() && r.left > -20000 && r.right - r.left > 200;
        _ = GetCursorPos(&mut at);
        let (screen, area) = screen_of(if there { MonitorFromWindow(program, MONITOR_DEFAULTTONEAREST) } else { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) });
        // First onto that screen: its scale counts.
        _ = SetWindowPos(h, None, area.left + 8, area.top + 8, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE);
        let s = crate::look::dots(h) / 96.;
        let (wide, tall) = ((area.right - area.left) as f32, (area.bottom - area.top) as f32);
        let given = app().settings.pick_sizes.iter().find(|p| p.0 == screen).map(|p| (p.1 as f32, p.2 as f32));
        let (w, t) = given.unwrap_or(((wide * 0.65).clamp(960. * s, 1500. * s).min(wide * 0.94), (tall * 0.75).clamp(620. * s, 1060. * s).min(tall * 0.94)));
        let (w, t) = (w.max(480. * s).min(wide) as i32, t.max(360. * s).min(tall) as i32);
        let middle = if there { (r.left.max(area.left) + r.right.min(area.right), r.top.max(area.top) + r.bottom.min(area.bottom)) } else { (area.left + area.right, area.top + area.bottom) };
        // A little air to the edges, where there is room for it.
        let air = |free: i32| 8.min(free / 2);
        let (ax, ay) = (air(area.right - area.left - w), air(area.bottom - area.top - t));
        let (x, y) = (((middle.0 - w) / 2).clamp(area.left + ax, area.right - w - ax), ((middle.1 - t) / 2).clamp(area.top + ay, area.bottom - t - ay));
        _ = SetWindowPos(h, None, x, y, w, t, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// The same window, no larger than the free part of its screen and wholly on it. `edge`: the frame of Windows that is
/// there but not seen, and may lie outside.
fn within_screen(r: RECT, area: RECT, edge: i32, air: i32) -> RECT {
    let (w, t) = ((r.right - r.left).min(area.right - area.left + 2 * edge - 2 * air), (r.bottom - r.top).min(area.bottom - area.top + edge - 2 * air));
    let x = r.left.clamp(area.left - edge + air, area.right + edge - air - w);
    let y = r.top.clamp(area.top + air, area.bottom + edge - air - t);
    RECT { left: x, top: y, right: x + w, bottom: y + t }
}

impl Window {
    // ------------------------------------------------------------ the window itself

    /// Each with the file to select in it.
    pub fn create(open: Vec<(String, Option<String>)>) -> Option<Win> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
            let about = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hIcon: LoadIconW(Some(instance), PCWSTR(1 as *const u16)).unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&about);
            let theme = app().settings.theme.clone();
            let mut made = None;
            // Without a surface of its own the window can let Mica through. Where that is not possible, it is an ordinary one.
            for style in [WS_EX_NOREDIRECTIONBITMAP, WINDOW_EX_STYLE(0)] {
                let holder = Rc::new(Holder { window: RefCell::new(None), paint: Cell::new(false), size: Cell::new(false) });
                let raw = Rc::into_raw(holder.clone());
                let h = CreateWindowExW(style | WS_EX_APPWINDOW, CLASS, w!("Kept"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 1180, 760, None, None, Some(instance), Some(raw as *const _)).ok()?;
                let canvas = Canvas::new(h, &theme).ok()?;
                if style.0 == 0 || canvas.glass() {
                    made = Some((h, canvas, holder));
                    break;
                }
                drop(canvas);
                _ = DestroyWindow(h);
            }
            let (h, canvas, holder) = made?;
            let scale = canvas.scale();
            let (sidebar, pane, preview, mut place, mut maximized, others) = {
                let a = app();
                (a.settings.sidebar, a.settings.pane, a.settings.preview, a.settings.place, a.settings.maximized, a.windows.len())
            };
            let small = SMALL.take();
            let mut exact = false; // a tab in the hand: its window stays under the mouse
            if small {
                _ = SetPropW(h, w!("KeptPick"), Some(HANDLE(1 as *mut _)));
            }
            if small {
                maximized = false;
            } else if let Some(there) = AT.take() {
                (place, maximized, exact) = (Some(there), false, true);
            } else if others > 0 {
                place = place.map(|[x, y, w, h]| [x + 28 * (others % 8) as i32, y + 28 * (others % 8) as i32, w, h]);
            }
            let tips = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, None, WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX), 0, 0, 0, 0, Some(h), None, Some(instance), None).unwrap_or_default();
            let tool = TTTOOLINFOW { cbSize: size_of::<TTTOOLINFOW>() as u32, uFlags: TTF_SUBCLASS, hwnd: h, uId: 1, rect: RECT { left: 0, top: 0, right: 32000, bottom: 32000 }, lpszText: PWSTR(-1isize as *mut u16), ..Default::default() };
            SendMessageW(tips, TTM_ADDTOOLW, None, Some(LPARAM(&tool as *const _ as isize)));

            let mut window = Window {
                hwnd: h,
                tips,
                canvas,
                look: Look::default(),
                tabs: Vec::new(),
                closed: Vec::new(),
                current: 0,
                last_tab: 0,
                tab_at: None,
                tabs_settle: 0,
                torn: false,
                tab_slot: None,
                wheel: Default::default(),
                wheel_places: Default::default(),
                wheel_at: None,
                wheel_last: None,
                pointed: None,
                width: 0.,
                height: 0.,
                sidebar,
                fold: Default::default(),
                pane,
                preview,
                zones: RefCell::default(),
                crumbs: RefCell::default(),
                tools: Vec::new(),
                tools_seen: 0,
                parts: Default::default(),
                littles: Default::default(),
                above: RefCell::default(),
                stage: RefCell::default(),
                layout: RefCell::default(),
                layout_want: RefCell::default(),
                wanted: RefCell::default(),
                moving: Cell::new(false),
                rename_box: Cell::default(),
                hot: Zone::default(),
                pressed_zone: Zone::default(),
                mouse: dot(-1., -1.),
                pressed: dot(0., 0.),
                places: Vec::new(),
                address: Field::default(),
                search: Field::default(),
                rename: Field::default(),
                save_name: Field::default(),
                extra_text: Field::default(),
                pdf_key: Field::password(),
                sample: Field::default(),
                font: Default::default(),
                setup: Default::default(),
                pdf_path: Default::default(),
                extra_at: 0,
                front_tries: 0,
                unseen: 0,
                quiet: 0,
                wrong: 0,
                small,
                save_window: false,
                field: None,
                renaming: String::new(),
                bad_name: false,
                on_files: false,
                changes: false,
                refreshed: 0,
                ring: None,
                spans: Default::default(),
                weighed: Default::default(),
                hold: Hold::None,
                marquee: Rect::default(),
                before: HashSet::new(),
                jumped: false,
                grab: 0.,
                place_rows: Default::default(),
                side_to: Default::default(),
                side_most: Default::default(),
                pinched: 0.,
                marker: Cell::new(f32::NAN),
                step: Cell::new(0.016),
                slot: None,
                loose: false,
                pressed_index: None,
                single: false,
                leaves: false,
                drop_on: None,
                dropping: false,
                dragging: false,
                pictures: HashMap::new(),
                frame: 0,
                painted: std::time::Instant::now(),
                sized: std::time::Instant::now(),
                flow: Default::default(),
                cut: HashSet::new(),
                pasted: 0,
                notice: String::new(),
                notice_at: 0,
                notice_good: false,
                typed: String::new(),
                typed_at: 0,
                looking: false,
                look_out: false,
                sheet_out: false,
                sharing: None,
                asking: None,
                sheet: None,
                peek_words: Default::default(),
                waves: Default::default(),
                player: Default::default(),
                unplayable: Default::default(),
                seek_line: Default::default(),
                pdf: Default::default(),
                pick: None,
                warming: false,
                under: None,
                glow: Default::default(),
                slides: Default::default(),
                lively: true,
                share_told: 0,
                active: true,
                closing: false,
                updating: false,
                update_said: "",
                after: Vec::new(),
            };
            window.dress();
            window.find_places();
            window.open_tabs(open);
            if !small {
                window.welcome();
            }
            let look = window.look;
            *holder.window.borrow_mut() = Some(window);
            app().windows.push(Win::of(h));

            let kept = place.map(|[x, y, w, t]| RECT { left: x, top: y, right: x + w, bottom: y + t }).filter(|r| r.right - r.left >= 200 && r.bottom - r.top >= 150 && !MonitorFromRect(r, MONITOR_DEFAULTTONULL).is_invalid());
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            _ = match kept {
                _ if small => {
                    arrange(h);
                    Ok(())
                }
                Some(r) => {
                    let area = screen_of(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST)).1;
                    let r = if exact { r } else { within_screen(r, area, frame_top(h), 0) };
                    SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags)
                }
                None => {
                    // The size it is made for, or as much of it as there is room for.
                    let mut r = RECT::default();
                    _ = GetWindowRect(h, &mut r);
                    (r.right, r.bottom) = (r.left + (1180. * scale) as i32, r.top + (760. * scale) as i32);
                    let area = screen_of(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)).1;
                    let r = within_screen(r, area, frame_top(h), (12. * scale) as i32);
                    SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags)
                }
            };
            if look.dark {
                _ = SetWindowTheme(tips, w!("DarkMode_Explorer"), None);
            }
            _ = AddClipboardFormatListener(h);
            let target: IDropTarget = crate::drop::Target::new(h).into();
            _ = RegisterDragDrop(h, &target);
            let before = GetForegroundWindow();
            if BEHIND.take() && !before.is_invalid() {
                // It comes back by itself, and somebody is at another window: it goes below that one.
                _ = ShowWindow(h, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE });
                _ = SetWindowPos(h, Some(before), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                if GetForegroundWindow() != before {
                    _ = SetForegroundWindow(before);
                }
            } else {
                _ = ShowWindow(h, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
                crate::front::front(h);
            }
            Some(Win::of(h))
        }
    }

    /// Runs as soon as this window is not in use any more. For everything that shows a menu, a question or another program.
    pub fn later(&mut self, work: impl FnOnce(HWND) + 'static) {
        self.after.push(Box::new(work));
    }

    pub fn redraw(&self) {
        unsafe { _ = InvalidateRect(Some(self.hwnd), None, false) }
    }
    pub fn timer(&self, id: usize, ms: u32) {
        unsafe { SetTimer(Some(self.hwnd), id, ms, None) };
    }
    pub fn stop_timer(&self, id: usize) {
        unsafe { _ = KillTimer(Some(self.hwnd), id) }
    }
    pub fn win(&self) -> Win {
        Win::of(self.hwnd)
    }

    /// Colours, frame and Mica.
    pub fn dress(&mut self) {
        // The style the Kashkool programs share is taken where Kept goes with it.
        let theme = {
            let mut a = app();
            if a.settings.theme.kit.take() {
                a.settings.save();
            }
            a.settings.theme.clone()
        };
        self.timer(T_STYLE, 2000);
        self.pointed = None;
        self.wear(&theme);
    }

    /// Puts a look on this window.
    pub fn wear(&mut self, theme: &crate::look::Theme) {
        self.look = Look::read(theme);
        crate::shell::menus_dark(self.look.dark);
        unsafe {
            let dark = BOOL::from(self.look.dark);
            _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
            // Clear glass has nothing between: the desktop shows as sharp as it is.
            let mica = if !self.look.glass || self.look.sharp { DWMSBT_NONE } else if self.look.near { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_MAINWINDOW };
            let got = DwmSetWindowAttribute(self.hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &mica as *const _ as *const _, 4).is_ok();
            if !(got && self.canvas.glass()) {
                self.look.solid();
            }
            // Liquid glass has a light of its own along the edge, in place of Windows' even line.
            let own_edge = self.look.lens && self.look.glass || self.look.sharp || self.look.linux || self.look.kashkool;
            let edge: u32 = if own_edge { DWMWA_COLOR_NONE } else { DWMWA_COLOR_DEFAULT };
            _ = DwmSetWindowAttribute(self.hwnd, DWMWA_BORDER_COLOR, &edge as *const _ as *const _, 4);
            let corners = if self.look.radius < 1. { DWMWCP_DONOTROUND } else { DWMWCP_ROUND };
            _ = DwmSetWindowAttribute(self.hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const _ as *const _, 4);
            self.canvas.set_glass(self.look.tints(theme));
            _ = self.canvas.set_fonts(theme);
            if self.look.glass && !self.look.sharp {
                // Up from the bottom: extended from the top, Windows would draw its own three buttons under ours.
                _ = DwmExtendFrameIntoClientArea(self.hwnd, &MARGINS { cyBottomHeight: 32000, ..Default::default() });
            } else {
                _ = DwmExtendFrameIntoClientArea(self.hwnd, &MARGINS::default());
            }
            // The menus of Windows follow light or dark only when asked to, through two functions without a name.
            if let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                && let (Some(allow), Some(flush)) = (GetProcAddress(library, PCSTR(135 as *const u8)), GetProcAddress(library, PCSTR(136 as *const u8)))
            {
                let allow: extern "system" fn(i32) -> i32 = std::mem::transmute(allow);
                let flush: extern "system" fn() = std::mem::transmute(flush);
                allow(match theme.kit.dark {
                    None => 1,
                    Some(true) => 2,
                    Some(false) => 3,
                });
                flush();
            }
        }
        self.redraw();
    }

    fn from_screen(&self, l: LPARAM) -> Dot {
        self.to_window(POINT { x: low(l), y: high(l) })
    }
    pub fn to_window(&self, mut p: POINT) -> Dot {
        unsafe { _ = ScreenToClient(self.hwnd, &mut p) }
        self.turned(dot(p.x as f32 / self.canvas.scale(), p.y as f32 / self.canvas.scale()))
    }
    /// In Arabic the window is a mirror image, so a place on the screen is the other way round inside. Works both ways.
    fn turned(&self, at: Dot) -> Dot {
        if arabic() { dot(self.width - at.x, at.y) } else { at }
    }
    pub fn to_screen(&self, at: Dot) -> POINT {
        let at = self.turned(at);
        let mut p = POINT { x: (at.x * self.canvas.scale()) as i32, y: (at.y * self.canvas.scale()) as i32 };
        unsafe { _ = ClientToScreen(self.hwnd, &mut p) }
        p
    }
    pub fn zone_at(&self, p: Dot) -> Zone {
        self.zones.borrow().iter().rev().find(|z| z.area.has(p)).copied().unwrap_or_default()
    }
    pub fn zoomed(&self) -> bool {
        unsafe { IsZoomed(self.hwnd).as_bool() }
    }
    fn track(&self, flags: TRACKMOUSEEVENT_FLAGS) {
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: flags, hwndTrack: self.hwnd, dwHoverTime: 0 };
        unsafe { _ = TrackMouseEvent(&mut t) }
    }
    pub fn captured(&self) -> bool {
        unsafe { GetCapture() == self.hwnd }
    }

    /// None: Windows should do what it always does.
    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        let at = self.turned(dot(low(l) as f32 / self.canvas.scale(), high(l) as f32 / self.canvas.scale()));
        let caption = |w: WPARAM| matches!(w.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE);
        unsafe {
            match message {
                WM_NCHITTEST => {
                    let edge = DefWindowProcW(self.hwnd, message, w, l).0;
                    if !matches!(edge as u32, HTCLIENT | HTCAPTION | HTSYSMENU | HTMINBUTTON | HTMAXBUTTON | HTCLOSE) {
                        return Some(edge);
                    }
                    if self.looking || self.sharing.is_some() || self.asking.is_some() {
                        return Some(HTCLIENT as isize);
                    }
                    let p = self.from_screen(l);
                    let hot = self.zone_at(p).hot;
                    Some(match hot {
                        Hot::Minimize => HTMINBUTTON,
                        Hot::Maximize => HTMAXBUTTON, // Windows 11 shows its snap layouts for this answer
                        Hot::Close => HTCLOSE,
                        _ if p.y < 5. && !self.zoomed() => HTTOP,
                        Hot::Drag => HTCAPTION,
                        _ => HTCLIENT,
                    } as isize)
                }
                WM_NCMOUSEMOVE => {
                    self.hover(self.from_screen(l));
                    self.track(TME_LEAVE | TME_NONCLIENT);
                    caption(w).then_some(0)
                }
                WM_MOVING if self.torn => {
                    self.later(crate::tabs::point_out);
                    None
                }
                WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
                    if self.field.is_some() {
                        self.focus(None);
                    }
                    if !caption(w) {
                        return None;
                    }
                    self.pressed_zone = self.zone_at(self.from_screen(l));
                    Some(0)
                }
                WM_NCLBUTTONUP if caption(w) => {
                    let was = std::mem::take(&mut self.pressed_zone).hot;
                    let zoomed = self.zoomed();
                    match (w.0 as u32, was) {
                        (HTMINBUTTON, Hot::Minimize) => self.later(|h| _ = ShowWindow(h, SW_MINIMIZE)),
                        (HTMAXBUTTON, Hot::Maximize) => self.later(move |h| _ = ShowWindow(h, if zoomed { SW_RESTORE } else { SW_MAXIMIZE })),
                        (HTCLOSE, Hot::Close) => self.close(),
                        _ => {}
                    }
                    Some(0)
                }
                WM_NCACTIVATE => {
                    self.active = w.0 != 0;
                    if self.active {
                        self.look_for_tools();
                    }
                    if self.active {
                        let me = self.win();
                        let mut a = app();
                        a.windows.retain(|w| *w != me);
                        a.windows.push(me);
                    }
                    self.redraw();
                    // Windows takes Mica and glass away from a window it holds for not in use. Told that the window
                    // is still in use, it leaves them.
                    let told = if self.look.glass { WPARAM(1) } else { w };
                    Some(DefWindowProcW(self.hwnd, message, told, LPARAM(-1)).0) // -1: do not paint the old frame
                }
                WM_PAINT => {
                    _ = ValidateRect(Some(self.hwnd), None);
                    // While the window is pulled to another size, the next size goes first: a frame in between waits
                    // for its turn on the screen, but steps aside at once when a size comes.
                    let pulled = self.sized.elapsed().as_millis() < 120;
                    if pulled && self.size_comes() {
                        self.redraw();
                        return Some(0);
                    }
                    self.canvas.hurry(pulled);
                    self.paint();
                    Some(0)
                }
                WM_SIZE => {
                    if w.0 as u32 != SIZE_MINIMIZED {
                        // Shown with the next picture of the screen, without waiting for it here: whoever pulls
                        // the window waits for this answer.
                        self.sized = std::time::Instant::now();
                        self.canvas.hurry(true);
                        self.canvas.resize();
                        self.paint();
                    }
                    Some(0)
                }
                WM_ENTERSIZEMOVE if self.small => {
                    PULLED.set(false);
                    None
                }
                WM_SIZING if self.small => {
                    PULLED.set(true);
                    None
                }
                // Only a size somebody gave it by hand is remembered, never one that a tiling program or a change of the
                // screen forced on it.
                WM_EXITSIZEMOVE if self.small => {
                    let mut r = RECT::default();
                    if PULLED.take() && GetWindowRect(self.hwnd, &mut r).is_ok() {
                        let (screen, area) = screen_of(windows::Win32::Graphics::Gdi::MonitorFromWindow(self.hwnd, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST));
                        let (w, t) = ((r.right - r.left).min(area.right - area.left), (r.bottom - r.top).min(area.bottom - area.top));
                        let mut a = app();
                        a.settings.pick_sizes.retain(|p| p.0 != screen);
                        a.settings.pick_sizes.push((screen, w, t));
                        a.settings.save();
                    }
                    None
                }
                WM_DPICHANGED => {
                    let r = *(l.0 as *const RECT);
                    self.later(move |h| {
                        _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                        with(h, |w| {
                            w.canvas.resize();
                            w.redraw()
                        });
                    });
                    Some(0)
                }
                WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
                    self.dress();
                    None
                }

                WM_MOUSEMOVE => {
                    self.track(TME_LEAVE);
                    if self.captured() { self.drag(at) } else { self.hover(at) }
                    Some(0)
                }
                WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
                    if !self.captured() {
                        self.hot = Zone::default();
                        self.mouse = dot(-1., -1.);
                        self.redraw();
                    }
                    Some(0)
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    self.press(at, message == WM_LBUTTONDBLCLK);
                    self.pick_follow();
                    Some(0)
                }
                WM_LBUTTONUP => {
                    if self.captured() {
                        self.let_go(at);
                        self.pick_follow();
                    }
                    Some(0)
                }
                WM_CAPTURECHANGED => {
                    self.release();
                    Some(0)
                }
                WM_RBUTTONUP => {
                    self.right_click(at);
                    Some(0)
                }
                WM_MBUTTONUP => {
                    self.middle_click(at);
                    Some(0)
                }
                WM_XBUTTONUP => {
                    self.step(w.0 >> 16 & 0xFFFF == 1);
                    Some(1)
                }
                WM_MOUSEWHEEL => {
                    let notches = (w.0 >> 16 & 0xFFFF) as i16 as f32 / 120.;
                    if w.0 & 8 != 0 {
                        // A mouse turns in whole notches; a pinch on a touchpad comes in many small parts.
                        if self.pinched * notches < 0. {
                            self.pinched = 0.;
                        }
                        self.pinched += notches;
                        if self.pinched.abs() >= 0.99 {
                            self.pinched = 0.;
                            self.zoom(if notches > 0. { 1 } else { -1 });
                        }
                        return Some(0);
                    }
                    let mut lines = 3u32;
                    _ = SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some(&mut lines as *mut _ as *mut _), Default::default());
                    if self.hot.hot == Hot::Pages {
                        self.scroll_pdf(-notches * 90.);
                        return Some(0);
                    }
                    if matches!(self.hot.hot, Hot::Sheet | Hot::Set) && self.sheet.is_some() {
                        self.scroll_sheet(-notches * 60.);
                        return Some(0);
                    }
                    if self.hot.hot == Hot::Above {
                        if let Some(a) = self.above.borrow_mut().get_mut(self.hot.index >> 24) {
                            a.scroll = (a.scroll - notches * lines.min(10) as f32 * 34.).max(0.);
                        }
                        self.redraw();
                        return Some(0);
                    }
                    if self.on_side() && self.side_most.get() > 0. {
                        self.scroll_side(-notches * lines.min(10) as f32 * 34.);
                        return Some(0);
                    }
                    self.scroll_by(-notches * if lines == u32::MAX { self.height * 0.7 } else { lines as f32 * 34. });
                    Some(0)
                }
                // Sideways, with a touchpad or a wheel that tilts: where the files stand side by side.
                WM_MOUSEHWHEEL => {
                    if self.tab().aside() && !self.looking && self.sharing.is_none() && self.asking.is_none() && !matches!(self.hot.hot, Hot::Sheet | Hot::Set) {
                        let notches = (w.0 >> 16 & 0xFFFF) as i16 as f32 / 120.;
                        self.scroll_by(notches * if arabic() { -100. } else { 100. });
                    }
                    Some(0)
                }
                WM_SETCURSOR => {
                    if l.0 as u32 & 0xFFFF != HTCLIENT {
                        return None;
                    }
                    let shape = match self.hot.hot {
                        Hot::PlaceEdge | Hot::PaneEdge | Hot::ColumnEdge => IDC_SIZEWE,
                        Hot::Search | Hot::RenameField | Hot::KeyField | Hot::SampleField => IDC_IBEAM,
                        Hot::Pick if self.hot.index == 2 => IDC_IBEAM,
                        Hot::Address if self.field == Some(Which::Address) => IDC_IBEAM,
                        _ => IDC_ARROW,
                    };
                    SetCursor(LoadCursorW(None, shape).ok());
                    Some(1)
                }

                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let taken = self.key(VIRTUAL_KEY(w.0 as u16));
                    self.pick_follow();
                    taken.then_some(0)
                }
                WM_CHAR => {
                    self.char(w.0 as u16);
                    self.pick_follow();
                    Some(0)
                }
                WM_SYSCHAR => (w.0 != 32).then_some(0), // no beep for Alt+D and the like
                WM_SETFOCUS => {
                    self.redraw();
                    Some(0)
                }
                WM_KILLFOCUS => {
                    if self.field == Some(Which::Rename) {
                        self.end_rename(true);
                    }
                    self.redraw();
                    Some(0)
                }
                WM_TIMER => {
                    self.tick(w.0);
                    Some(0)
                }
                WM_MOVE => {
                    if self.under.is_some() {
                        self.look_under();
                    }
                    // The picture of a video lies on the window and has to follow it.
                    if self.player.borrow().is_some() || self.layout.borrow().is_some() {
                        self.redraw();
                    }
                    None
                }

                WM_LISTED => {
                    self.listed(*take::<Listing>(l));
                    Some(0)
                }
                WM_FOUND => {
                    let f = *take::<Found>(l);
                    self.address_found(&f.typed, f.path);
                    Some(0)
                }
                WM_SIZED => {
                    self.sized(*take::<Sizes>(l));
                    Some(0)
                }
                WM_WEIGHED => {
                    let (path, all) = *take::<(String, (u64, usize, usize))>(l);
                    if let Some(w) = self.weighed.borrow_mut().as_mut().filter(|w| w.path == path) {
                        w.all = all;
                    }
                    self.redraw();
                    Some(0)
                }
                WM_TOOLS => {
                    self.tools_are(*take::<Vec<crate::tools::Tool>>(l));
                    Some(0)
                }
                WM_PRESS => {
                    if l.0 == 1 { self.press_told(w.0) } else { self.press_part(w.0) }
                    Some(0)
                }
                WM_SCROLLTO => {
                    self.scroll_asked(w.0);
                    Some(0)
                }
                WM_FONTS => {
                    self.fonts_worked(*take::<crate::fonts::Worked>(l));
                    Some(0)
                }
                WM_WORD => {
                    self.word_tried(*take::<Tried>(l));
                    Some(0)
                }
                WM_JOBDONE => {
                    self.job_done(*take::<jobs::Done>(l));
                    Some(0)
                }
                WM_CHANGED => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == w.0) {
                        t.dirty = true;
                        // Not put off again and again: in a folder that never rests nothing new would show.
                        if !std::mem::replace(&mut self.changes, true) {
                            self.timer(T_CHANGED, if ticks() - self.refreshed < 1500 { 700 } else { 150 });
                        }
                    }
                    Some(0)
                }
                WM_PICTURE => {
                    let p = take::<Picture>(l);
                    let bitmap = self.canvas.bitmap(&p);
                    self.pictures.insert(p.key, Cached { bitmap, used: Cell::new(self.frame), dimensions: p.dimensions, colors: p.colors, sign: p.sign });
                    self.redraw();
                    Some(0)
                }
                WM_CLIPBOARDUPDATE => {
                    if !shell::clipboard_is_ours() {
                        self.cut.clear();
                    }
                    self.redraw();
                    Some(0)
                }
                WM_DEVICECHANGE => {
                    let what = w.0 as u32;
                    if what == DBT_DEVICEQUERYREMOVE && l.0 != 0 && (*(l.0 as *const DEV_BROADCAST_HDR)).dbch_devicetype == DBT_DEVTYP_HANDLE {
                        let which = (*(l.0 as *const DEV_BROADCAST_HANDLE)).dbch_hdevnotify.0 as isize;
                        self.tabs.iter_mut().filter(|t| t.watcher.notify == which).for_each(|t| t.watcher.stop()); // let the drive go
                    }
                    if matches!(what, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE | DBT_DEVNODES_CHANGED) {
                        self.ask_drives();
                    }
                    Some(1)
                }
                WM_NOTIFY => {
                    if (*(l.0 as *const NMHDR)).code != TTN_GETDISPINFOW {
                        return None;
                    }
                    let info = &mut *(l.0 as *mut NMTTDISPINFOW);
                    let tip = if self.captured() { "" } else { self.name_of_sign().unwrap_or(self.hot.tip) };
                    for (to, from) in info.szText.iter_mut().zip(tip.encode_utf16().take(79).chain([0])) {
                        *to = from;
                    }
                    info.lpszText = PWSTR(info.szText.as_mut_ptr());
                    Some(0)
                }
                WM_CLOSE => {
                    if self.field == Some(Which::Rename) {
                        self.end_rename(true);
                    }
                    if self.small && let Some(pick) = self.pick.take() {
                        // Closed without choosing: the program is told so, as with Cancel.
                        _ = PostMessageW(Some(HWND(pick.dialog as *mut _)), WM_COMMAND, WPARAM(2), LPARAM(0));
                    }
                    self.remember();
                    if jobs::running() > 0 {
                        // Files are still being copied: go out of sight, but finish the work.
                        self.closing = true;
                        self.timer(T_WORK, 100); // the work may be another window's: look again until it is done
                        self.later(|h| _ = ShowWindow(h, SW_HIDE));
                    } else {
                        self.later(|h| _ = DestroyWindow(h));
                    }
                    Some(0)
                }
                _ => None,
            }
        }
    }

    fn tick(&mut self, id: usize) {
        match id {
            T_BLINK => self.redraw(),
            T_FRONT => self.pick_front(),
            T_UNDER => self.look_under(),
            T_WORK => {
                if jobs::running() == 0 {
                    self.stop_timer(T_WORK);
                    if self.closing {
                        self.later(|h| _ = unsafe { DestroyWindow(h) });
                        return;
                    }
                }
                if copy::progress().is_some() || jobs::running() == 0 {
                    self.redraw();
                }
            }
            T_UPDATING => {
                if !self.updating {
                    self.stop_timer(T_UPDATING);
                }
                self.redraw();
            }
            T_STYLE => {
                if self.canvas.cold() && self.sheet.is_none() {
                    self.warming = true;
                    self.redraw();
                }
                thread_local! { static AT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
                self.later(|_| crate::menu::warm());
                self.later(|_| crate::menus::language_news());
                let now = crate::kit::written();
                if AT.replace(now) != now && now != 0 {
                    self.later(|_| crate::menus::restyle(|_| {}));
                }
            }
            T_PLAY => {
                // Windows starts a file in the background. When nothing came of it after a while, say so.
                let dead = self.player.borrow().as_ref().is_some_and(|p| p.dead());
                if dead {
                    let mut player = self.player.borrow_mut();
                    let (path, fresh, seen) = player.as_ref().map(|p| (p.path.clone(), p.fresh, p.seen.get())).unwrap_or_default();
                    *player = None;
                    // One way refused: the other one is tried before anything is said.
                    if fresh {
                        crate::peek::note("the new way refused, the older one is tried");
                        *player = Some(crate::peek::Player::begin(self.hwnd, &path, false, true));
                        if let Some(p) = player.as_ref() {
                            p.seen.set(seen.max(self.frame));
                        }
                    }
                    if player.is_none() {
                        crate::peek::note("nothing came of it");
                        *self.unplayable.borrow_mut() = path;
                    }
                }
                if self.player.borrow().is_none() {
                    self.stop_timer(T_PLAY);
                }
                self.redraw();
            }
            T_SHARE => {
                let news = self.sharing.as_ref().map(|s| s.told.arrived.lock().unwrap().clone());
                match news {
                    None => self.stop_timer(T_SHARE),
                    Some(arrived) if arrived.len() > self.share_told => {
                        self.share_told = arrived.len();
                        self.tab_mut().pick = arrived;
                        self.load(self.current, true);
                    }
                    Some(_) => {}
                }
                self.redraw();
            }
            T_MARQUEE => self.drag(self.mouse),
            T_NOTICE => {
                self.stop_timer(T_NOTICE);
                self.redraw();
            }
            T_CHANGED => {
                self.stop_timer(T_CHANGED);
                (self.changes, self.refreshed) = (false, ticks());
                for i in 0..self.tabs.len() {
                    // A long folder that is still being read is read to its end first.
                    if self.tabs[i].dirty && self.tabs[i].loading && self.tabs[i].query.is_empty() && ticks() - self.tabs[i].asked < 30_000 {
                        if !std::mem::replace(&mut self.changes, true) {
                            self.timer(T_CHANGED, 700);
                        }
                        continue;
                    }
                    if std::mem::take(&mut self.tabs[i].dirty) && self.tabs[i].query.is_empty() {
                        self.load(i, true);
                    }
                }
            }
            T_HOVER => {
                // A drag rests on a tab: show it.
                self.stop_timer(T_HOVER);
                if self.dropping && self.hot.hot == Hot::Tab && self.hot.index != self.current {
                    self.show(self.hot.index);
                }
            }
            _ => {}
        }
    }

    pub fn close(&mut self) {
        self.win().tell(WM_CLOSE, 0);
    }

    pub fn restart(&mut self) {
        if jobs::running() > 0 {
            self.say(tr("Files are still being copied. Try again when that is done."), false);
            return;
        }
        self.later(|_| restart(false));
    }

    /// Where this window stands and what is open in it, in one line, for the copy that takes over after an update.
    pub fn as_line(&self) -> Option<String> {
        if self.small || self.closing {
            return None;
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe {
            _ = GetWindowPlacement(self.hwnd, &mut p);
            if p.showCmd != SW_SHOWMAXIMIZED.0 as u32 && !IsIconic(self.hwnd).as_bool() {
                _ = GetWindowRect(self.hwnd, &mut p.rcNormalPosition);
            }
        }
        let r = p.rcNormalPosition;
        let paths: Vec<&str> = self.tabs.iter().map(|t| t.path.as_str()).collect();
        Some(format!("{},{},{},{},{}|{}", r.left, r.top, r.right - r.left, r.bottom - r.top, self.current, paths.join("|")))
    }

    /// The other way round.
    pub fn from_line(line: &str) -> Option<([i32; 4], usize, Vec<String>)> {
        let (numbers, paths) = line.split_once('|')?;
        let n: Vec<i32> = numbers.split(',').filter_map(|n| n.parse().ok()).collect();
        let [x, y, w, h, current] = n[..] else { return None };
        Some(([x, y, w, h], current.max(0) as usize, paths.split('|').map(String::from).collect()))
    }

    pub fn remember(&mut self) {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let mut a = app();
        if self.small {
            // The windows of every day stay as they were. Its size was noted when somebody changed it.
            let folder = self.tab().path.clone();
            if is_folder(&folder) {
                if self.save_window { a.settings.save_folder = folder } else { a.settings.pick_folder = folder }
            }
            return a.settings.save();
        }
        unsafe {
            _ = GetWindowPlacement(self.hwnd, &mut p);
            a.settings.maximized = p.showCmd == SW_SHOWMAXIMIZED.0 as u32;
            if !a.settings.maximized && !IsIconic(self.hwnd).as_bool() {
                _ = GetWindowRect(self.hwnd, &mut p.rcNormalPosition);
            }
        }
        let r = p.rcNormalPosition;
        a.settings.place = Some([r.left, r.top, r.right - r.left, r.bottom - r.top]);
        a.settings.tabs = self.tabs.iter().map(|t| t.path.clone()).collect();
        a.settings.tab = self.current;
        (a.settings.sidebar, a.settings.pane, a.settings.preview) = (self.sidebar, self.pane, self.preview);
        a.settings.save();
    }

    pub fn updated(&mut self, a: &update::Answer) {
        let here = std::mem::take(&mut self.updating);
        if a.asked {
            self.update_said = match a.what {
                update::What::Latest => "Up to date",
                update::What::Unreachable => "No connection to the updates. Try again later.",
                update::What::Refused | update::What::Blocked => "It did not work. Try again later.",
                update::What::Ready => "",
            };
            match a.what {
                // Asked for in this window: the new version starts at once, with the same windows and tabs, and the
                // settings open again where they were.
                update::What::Ready if here && jobs::running() == 0 => {
                    {
                        let mut s = app();
                        s.settings.after_update = true;
                        s.settings.save();
                    }
                    self.say(&if a.version.is_empty() { tr("The new version is here. Kept starts again…").to_string() } else { trf("Version {} is here. Kept starts again…", &[&a.version]) }, true);
                    self.later(|_| restart(false));
                }
                update::What::Ready if here => self.say(&trf("Version {} is ready. Files are still being copied: Kept starts again by itself when that is done.", &[&a.version]), true),
                update::What::Ready if a.version.is_empty() => self.say(tr("A new version is ready"), true),
                update::What::Ready => self.say(&trf("Version {} is ready", &[&a.version]), true),
                update::What::Latest => self.say(tr("This is the newest version"), true),
                update::What::Unreachable => self.say(tr("Couldn't reach the updates. Try again later."), false),
                update::What::Refused => self.say(tr("The update was damaged on the way, so it was not used."), false),
                update::What::Blocked if update::installed() => self.say(tr("The updater that came with Kept's setup did not start. Install Kept again to bring it back."), false),
                update::What::Blocked => self.say(tr("Windows did not let the update replace Kept.exe in its folder."), false),
            }
        }
        self.redraw();
    }

    // ------------------------------------------------------------ folders and tabs

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.current]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }

    pub fn title_of(&self, path: &str) -> String {
        if path.is_empty() {
            return tr("This PC").into();
        }
        if crate::bin::is(path) {
            return tr("Recycle Bin").into();
        }
        if crate::net::root(path) {
            return tr("Network").into();
        }
        if crate::device::is(path) {
            return Some(crate::device::name(path)).filter(|n| !n.is_empty()).unwrap_or_else(|| tr("Device").into());
        }
        if path.len() <= 3
            && let Some(d) = app().drives.iter().find(|d| same_path(&d.place, path))
        {
            return d.name.clone();
        }
        leaf(path).into()
    }

    pub fn set_title(&self) {
        unsafe { _ = SetWindowTextW(self.hwnd, &h(&format!("{} - Kept", self.title_of(&self.tab().path)))) }
    }

    pub fn go(&mut self, path: &str) {
        self.go_to(path, true);
    }

    fn go_to(&mut self, path: &str, remember: bool) {
        if self.field == Some(Which::Rename) {
            self.end_rename(true);
        }
        self.forget_notice();
        let view = app().settings.view_for(path);
        let window = self.win();
        self.search.set("", false);
        self.field = None;
        self.stop_timer(T_BLINK);
        let t = self.tab_mut();
        let from = std::mem::replace(&mut t.path, path.into());
        if remember && !same_path(path, &from) {
            t.back.push(from.clone());
            t.next.clear();
        }
        t.query.clear();
        t.whole = false;
        t.packed = false;
        // Column view and the gallery go along from folder to folder.
        t.view = if matches!(t.view.icons, -1 | crate::paint::GALLERY) { View { icons: t.view.icons, ..view } } else { view };
        t.items.clear();
        t.groups.clear();
        t.fresh = true;
        (t.focus, t.anchor, t.scroll, t.scroll_to) = (None, None, 0., 0.);
        t.pick.clear();
        // Going up: point out where we came from.
        if !from.is_empty() && !same_path(&from, path) && (path.is_empty() || inside(&from, path)) {
            let mut child = from.as_str();
            while !parent(child).is_empty() && !same_path(parent(child), path) {
                child = parent(child);
            }
            t.pick.push(child.into());
        }
        t.watcher.stop();
        if !path.is_empty() {
            t.watcher.start(window, WM_CHANGED, t.id, path);
        }
        self.typed.clear();
        self.looking = false;
        self.set_title();
        self.load(self.current, false);
    }

    pub fn step(&mut self, back: bool) {
        let t = self.tab_mut();
        let Some(path) = (if back { t.back.pop() } else { t.next.pop() }) else { return };
        let here = t.path.clone();
        if back { t.next.push(here) } else { t.back.push(here) }
        self.go_to(&path, false);
    }

    pub fn go_up(&mut self) {
        let path = self.tab().path.clone();
        if !path.is_empty() {
            self.go(parent(&path));
        }
    }

    pub fn ask_drives(&self) {
        drives_in_background(app().home, WM_PLACES);
    }

    pub fn load(&mut self, index: usize, keep: bool) {
        let window = self.win();
        let (hidden, drives) = {
            let a = app();
            (a.settings.hidden, a.drives.clone())
        };
        let t = &mut self.tabs[index];
        t.serial += 1;
        t.loading = true;
        t.asked = ticks();
        t.cancel.store(true, Ordering::Relaxed);
        t.cancel = Arc::new(AtomicBool::new(false));
        if !keep {
            t.error = 0;
            self.above.borrow_mut().clear();
        }
        if t.drives() {
            t.loading = drives.is_empty();
            t.items = drives;
            t.groups.clear();
            for (i, item) in t.items.iter_mut().enumerate() {
                if t.pick.iter().any(|p| same_path(&item.place, p)) {
                    item.selected = true;
                    (t.focus, t.anchor) = (Some(i), Some(i));
                }
            }
            t.pick.clear();
            self.ask_drives();
        } else if !t.query.is_empty() {
            let root = if t.everywhere() { String::new() } else { t.path.clone() };
            match tagged(&t.query, &root) {
                _ if t.query.starts_with(COMPARE) && !root.is_empty() => differences_in_background(window, WM_LISTED, t.id, t.serial, root, t.query[COMPARE.len()..].trim().to_string(), hidden, t.cancel.clone()),
                _ if t.query.trim() == DUPLICATES && !root.is_empty() => duplicates_in_background(window, WM_LISTED, t.id, t.serial, root, hidden, t.cancel.clone()),
                Some(paths) => paths_in_background(window, WM_LISTED, t.id, t.serial, root, paths, hidden),
                None => search_in_background(window, WM_LISTED, t.id, t.serial, root, t.query.clone(), hidden, t.cancel.clone()),
            }
        } else {
            list_in_background(window, WM_LISTED, t.id, t.serial, t.path.clone(), hidden, t.view.sort, t.view.down);
        }
        self.timer(T_NOTICE, 300); // tr("Opening") shows only when it takes that long
        self.redraw();
    }

    /// Some folders of a listing have been counted.
    fn sized(&mut self, a: Sizes) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == a.tab && t.serial == a.serial) else { return };
        let known: std::collections::HashMap<&str, u64> = a.sizes.iter().map(|(n, s)| (n.as_str(), *s)).collect();
        for item in t.items.iter_mut().filter(|i| i.folder() && i.place.is_empty()) {
            if let Some(&size) = known.get(item.name.as_str()) {
                (item.size, item.total) = (size, 1); // `total` marks a folder whose size is known, also when it is empty
            }
        }
        if t.view.sort == Sort::Size {
            // Put them where their size belongs, and keep what was selected and in focus.
            let (focused, anchored) = (t.focus.map(|i| t.items[i].name.clone()), t.anchor.map(|i| t.items[i].name.clone()));
            sort_items(&mut t.items, t.view.sort, t.view.down);
            regroup(t);
            t.focus = focused.and_then(|n| t.items.iter().position(|i| i.name == n));
            t.anchor = anchored.and_then(|n| t.items.iter().position(|i| i.name == n));
        }
        self.redraw();
    }

    fn listed(&mut self, mut a: Listing) {
        let Some(index) = self.tabs.iter().position(|t| t.id == a.tab && t.serial == a.serial) else { return };
        if a.done && !a.search && !a.more && !a.packed && a.error == 0 && app().settings.sizes {
            let t = &self.tabs[index];
            let names: Vec<String> = a.items.iter().filter(|i| i.folder() && !i.in_cloud()).map(|i| i.name.clone()).collect();
            if !t.path.is_empty() && !names.is_empty() {
                sizes_in_background(Win::of(self.hwnd), WM_SIZED, t.id, t.serial, t.path.clone(), names, t.cancel.clone());
            }
        }
        let held = self.pick_only(index, &mut a.items);
        let t = &mut self.tabs[index];
        t.held = if a.more { t.held + held } else { held };
        t.loading = !a.done;
        t.packed = a.packed;
        // Found files come best first. Another order, once chosen, holds for them too.
        let chosen_order = a.search && (t.view.sort, t.view.down) != (Sort::Name, false) && !t.query.starts_with(COMPARE) && t.query.trim() != DUPLICATES;
        if chosen_order && !a.more {
            sort_items(&mut a.items, t.view.sort, t.view.down);
        }
        if a.more {
            let some = !a.items.is_empty();
            t.items.append(&mut a.items);
            if chosen_order && some {
                let (focused, anchored) = (t.focus.map(|i| t.path_at(i)), t.anchor.map(|i| t.path_at(i)));
                sort_items(&mut t.items, t.view.sort, t.view.down);
                let find = |t: &Tab, path: Option<String>| path.and_then(|p| (0..t.items.len()).find(|&i| t.path_at(i) == p));
                (t.focus, t.anchor) = (find(t, focused), find(t, anchored));
            }
            self.redraw();
            return;
        }
        // What is selected stays selected. Only looked at when there is something to keep, as folders can be long.
        let chosen: HashSet<String> = t.items.iter().filter(|i| i.selected).map(|i| t.path_of(i)).collect();
        let focused = t.focus.map(|i| t.path_at(i));
        let anchored = t.anchor.map(|i| t.path_at(i));
        let was = t.focus;
        t.error = a.error;
        if index == self.current && a.error == ERROR_WRONG_PASSWORD.0 && self.asking.is_none() {
            let path = t.path.clone();
            // Not while the tab is still being filled.
            self.later(move |h| {
                with(h, |w| {
                    if let Some((zip, _)) = crate::archive::inside(&path) {
                        w.ask_word(zip, Then::Look);
                    }
                });
            });
        }
        let t = &mut self.tabs[index];
        // Read again: what is known of the sizes of its folders stays until they are counted anew.
        if !a.search && !t.fresh && app().settings.sizes {
            let known: HashMap<&str, u64> = t.items.iter().filter(|i| i.folder() && i.total == 1).map(|i| (i.name.as_str(), i.size)).collect();
            if !known.is_empty() {
                for item in a.items.iter_mut().filter(|i| i.folder()) {
                    if let Some(&size) = known.get(item.name.as_str()) {
                        (item.size, item.total) = (size, 1);
                    }
                }
                if t.view.sort == Sort::Size {
                    sort_items(&mut a.items, t.view.sort, t.view.down);
                }
            }
        }
        t.items = a.items;
        regroup(t);
        if std::mem::take(&mut t.fresh) {
            t.arrived = ticks();
        }
        let pick: HashSet<String> = std::mem::take(&mut t.pick).iter().map(|p| key(p)).collect();
        let pick_names: HashSet<String> = pick.iter().map(|p| leaf(p).to_string()).collect();
        let picking = !pick.is_empty();
        (t.focus, t.anchor) = (None, None);
        if picking || !chosen.is_empty() || focused.is_some() {
            for i in 0..t.items.len() {
                if picking && !pick_names.contains(&t.items[i].name.to_lowercase()) {
                    continue;
                }
                let path = t.path_at(i);
                if picking {
                    if pick.contains(&key(&path)) {
                        t.items[i].selected = true;
                        if t.focus.is_none() {
                            (t.focus, t.anchor) = (Some(i), Some(i));
                        }
                    }
                } else {
                    t.items[i].selected = chosen.contains(&path);
                    if focused.as_ref() == Some(&path) {
                        t.focus = Some(i);
                    }
                    if anchored.as_ref() == Some(&path) {
                        t.anchor = Some(i);
                    }
                }
            }
        }
        if t.focus.is_none() && !t.items.is_empty() {
            t.focus = was.map(|w| w.min(t.items.len() - 1)); // what had the focus is gone: stay near it
        }
        if index == self.current {
            let t = &mut self.tabs[index];
            let focus = t.focus;
            let next = focus.is_some_and(|f| !t.rename_next.is_empty() && same_path(&t.path_at(f), &t.rename_next));
            if next {
                t.rename_next.clear();
            }
            if let Some(f) = focus.filter(|_| picking) {
                self.reveal(f);
            }
            if self.field == Some(Which::Rename) && !self.tab().items.iter().any(|i| self.tab().path_of(i) == self.renaming) {
                self.end_rename(false);
            }
            if next {
                self.start_rename(focus.unwrap());
            }
        }
        self.redraw();
    }

    /// Sorts again, keeping selection and focus.
    fn arrange(&mut self) {
        let t = self.tab_mut();
        let focused = t.focus.map(|i| t.path_at(i));
        sort_items(&mut t.items, t.view.sort, t.view.down);
        regroup(t);
        t.focus = focused.and_then(|f| (0..t.items.len()).find(|&i| t.path_at(i) == f));
        t.anchor = t.focus;
        if let Some(f) = t.focus {
            self.reveal(f);
        }
        self.redraw();
    }

    pub fn add_tab(&mut self, path: &str, show: bool) {
        self.last_tab += 1;
        let mut t = Tab { id: self.last_tab, path: path.into(), view: app().settings.view_for(path), ..Default::default() };
        if !path.is_empty() {
            t.watcher.start(self.win(), WM_CHANGED, t.id, path);
        }
        self.tabs.push(t);
        self.load(self.tabs.len() - 1, false);
        if show {
            self.show(self.tabs.len() - 1);
        }
    }

    pub fn open_tabs(&mut self, wanted: Vec<(String, Option<String>)>) {
        let first = self.tabs.len();
        for (folder, file) in wanted {
            // It is open already: show that tab.
            if let Some(i) = self.tabs.iter().position(|t| t.query.is_empty() && same_path(&t.path, &folder)).filter(|_| first > 0) {
                if let Some(f) = &file {
                    self.tabs[i].pick = vec![f.clone()];
                    self.load(i, true);
                }
                self.show(i);
                continue;
            }
            self.add_tab(&folder, false);
            let t = self.tabs.last_mut().unwrap();
            t.pick.extend(file);
            if first > 0 {
                self.show(self.tabs.len() - 1);
            }
        }
        if first == 0 {
            self.show(0);
        }
    }

    pub fn close_tab(&mut self, index: usize) {
        if self.tabs.len() == 1 {
            self.close();
            return;
        }
        if self.field == Some(Which::Rename) {
            self.end_rename(true);
        }
        let t = self.tabs.remove(index);
        t.cancel.store(true, Ordering::Relaxed);
        self.closed.push(t.path.clone());
        let next = if index < self.current || self.current == self.tabs.len() { self.current - 1 } else { self.current };
        self.show(next);
    }

    pub fn show(&mut self, index: usize) {
        if self.field == Some(Which::Rename) {
            self.end_rename(true);
        }
        if index != self.current {
            self.forget_notice();
        }
        self.current = index.min(self.tabs.len() - 1);
        self.field = None;
        self.looking = false;
        self.typed.clear();
        let query = self.tab().query.clone();
        self.search.set(&query, false);
        self.set_title();
        self.redraw();
    }

    pub fn open(&mut self, index: usize, new_tab: bool) {
        let t = self.tab();
        let Some(item) = t.items.get(index) else { return };
        let path = t.path_of(item);
        if self.pick.is_some() && !item.folder() && !new_tab && !t.packed {
            // A program is waiting for this file. A shortcut to a folder leads there.
            return match shell::link_target(&path) {
                Some(folder) => self.go(&folder),
                None => self.answer_pick(Some(&path)),
            };
        }
        if t.packed && !item.folder() {
            return self.take(vec![path], "open");
        }
        // A ZIP opens like a folder.
        let zip = !item.folder() && crate::archive::opens(&path);
        let target = if item.folder() || zip { Some(path.clone()) } else { shell::link_target(&path) };
        match target {
            None => self.later(move |h| shell::open_file(h, &path)),
            Some(target) if new_tab => self.add_tab(&target, false),
            Some(target) => self.go(&target),
        }
    }

    pub fn open_selected(&mut self) {
        let which: Vec<usize> = self.tab().items.iter().enumerate().filter(|(_, i)| i.selected).map(|(i, _)| i).collect();
        if let [one] = which[..] {
            return self.open(one, false);
        }
        if self.pick.is_some() {
            return self.pick_open();
        }
        if which.len() <= 15 {
            which.into_iter().for_each(|i| self.open(i, true));
            return;
        }
        let names: HashSet<String> = which.iter().map(|&i| self.tab().path_at(i)).collect();
        self.later(move |handle| {
            let question = Question { title: trf("Open all {} items?", &[&which.len().to_string()]), text: tr("Each one opens in a tab or a window of its own.").into(), buttons: vec![tr("Open all").into(), tr("Cancel").into()], quit: 1, ..Default::default() };
            let window = Win::of(handle);
            crate::panel::ask_then(question, move |button, _| {
                if button == 0 {
                    // The list may have changed while the question stood there: by name, not by place.
                    with(window.hwnd(), |w| {
                        let now: Vec<usize> = (0..w.tab().items.len()).filter(|&i| names.contains(&w.tab().path_at(i))).collect();
                        now.into_iter().for_each(|i| w.open(i, true))
                    });
                }
            });
        });
    }

    pub fn drives_changed(&mut self) {
        self.find_places();
        let drives = app().drives.clone();
        for t in self.tabs.iter_mut().filter(|t| t.drives()) {
            let chosen: Vec<String> = t.items.iter().filter(|i| i.selected).map(|i| i.place.clone()).collect();
            t.items = drives.clone();
            t.groups.clear();
            t.items.iter_mut().for_each(|i| i.selected = chosen.contains(&i.place));
            t.focus = t.focus.filter(|_| !t.items.is_empty()).map(|f| f.min(t.items.len() - 1));
            t.loading = false;
        }
        // A folder on a drive that left does not go on showing its files, and one whose drive is back is read again.
        let window = self.win();
        for i in 0..self.tabs.len() {
            let t = &mut self.tabs[i];
            if !t.query.is_empty() || t.path.as_bytes().get(1..3) != Some(b":\\") {
                continue;
            }
            let there = drives.iter().any(|d| d.place.get(..1).is_some_and(|l| l.eq_ignore_ascii_case(&t.path[..1])));
            // 2, 3, 15, 21, 55, 1167: not found, no such drive, nothing in it, not there any more.
            if if there { !matches!(t.error, 2 | 3 | 15 | 21 | 55 | 1167) } else { t.error != 0 } {
                continue;
            }
            if there {
                t.watcher.stop();
                let path = t.path.clone();
                t.watcher.start(window, WM_CHANGED, t.id, &path);
            }
            self.load(i, true);
        }
        self.redraw();
    }

    /// The window comes to the front: a tool may have been installed or removed meanwhile. Looked up away from the window.
    fn look_for_tools(&mut self) {
        let (window, now) = (self.win(), ticks());
        if self.tools_seen != 0 && now - self.tools_seen < 1000 {
            return;
        }
        self.tools_seen = now;
        std::thread::spawn(move || window.send(WM_TOOLS, 0, crate::tools::all()));
    }
    fn tools_are(&mut self, tools: Vec<crate::tools::Tool>) {
        if tools != self.tools {
            self.find_places();
            self.redraw();
        }
    }

    pub fn find_places(&mut self) {
        let a = app();
        let place = |name: &str, path: &str| Place { name: name.into(), path: path.into(), ..Default::default() };
        let line = || Place { line: true, ..Default::default() };
        let mut places = vec![place(tr("This PC"), ""), line()];
        let mut quick: Vec<Place> = a.settings.pins.iter().map(|p| Place { pinned: true, ..place(leaf(p), p) }).collect();
        let known = [(&FOLDERID_Desktop, tr("Desktop")), (&FOLDERID_Downloads, tr("Downloads")), (&FOLDERID_Documents, tr("Documents")), (&FOLDERID_Pictures, tr("Pictures")), (&FOLDERID_Music, tr("Music")), (&FOLDERID_Videos, tr("Videos"))];
        for (id, name) in known {
            let path = known_folder(id);
            if !path.is_empty() && !quick.iter().any(|q| same_path(&q.path, &path)) {
                quick.push(place(name, &path));
            }
        }
        let cloud = known_folder(&FOLDERID_SkyDrive);
        if !cloud.is_empty() && is_folder(&cloud) {
            quick.push(place("OneDrive", &cloud));
        }
        // The order they were dragged into. What is not in it yet follows, as it came.
        let order = &a.settings.order;
        quick.sort_by_key(|q| order.iter().position(|o| same_path(o, &q.path)).unwrap_or(usize::MAX));
        quick.iter_mut().for_each(|q| q.quick = true);
        places.extend(quick);
        self.tools = crate::tools::all();
        places.extend(self.tools.iter().flat_map(|t| t.places.iter()).map(|(name, path)| place(name, path)));
        places.push(line());
        places.extend(a.drives.iter().map(|d| place(&d.name, &d.place)));
        let used = a.settings.tags.values().fold(0u8, |all, t| all | t.0);
        if used != 0 {
            places.push(line());
            places.extend(crate::look::TAGS.iter().enumerate().filter(|(i, _)| used & 1 << i != 0).map(|(i, t)| Place { tag: Some(i), ..place(tr(t.0), &format!("tag:{}", t.0.to_lowercase())) }));
        }
        places.push(line());
        places.push(place(tr("Recycle Bin"), "::{645FF040-5081-101B-9F08-00AA002F954E}"));
        places.push(place(tr("Network"), crate::net::NETWORK));
        // What its owner took out of the sidebar stays out, and no two lines are left side by side.
        let hide = &a.settings.hide;
        places.retain(|p| p.line || p.path.is_empty() || !hide.iter().any(|h| h.eq_ignore_ascii_case(&p.path)));
        places.dedup_by(|b, a| a.line && b.line);
        while places.last().is_some_and(|p| p.line) {
            places.pop();
        }
        self.places = places;
    }

    /// The mouse is over the places at the side.
    pub fn on_side(&self) -> bool {
        !self.looking && self.sharing.is_none() && self.asking.is_none() && self.mouse.x >= 0. && self.mouse.x < self.side() && self.mouse.y > self.top() && self.mouse.y < self.height - self.foot() - self.pick_tall()
    }

    pub fn scroll_side(&self, by: f32) {
        self.side_to.set((self.side_to.get() + by).clamp(0., self.side_most.get()));
        self.redraw();
    }

    /// Brings a place into sight that the keys went to.
    pub fn reveal_place(&self, index: usize) {
        let tall = |p: &Place| if p.line { 17. } else { self.look.place };
        let at: f32 = self.places[..index.min(self.places.len())].iter().map(tall).sum();
        let room = self.height - self.foot() - self.pick_tall() - self.top() - 12.;
        self.side_to.set(self.side_to.get().min(at).max(at + self.look.place - room).clamp(0., self.side_most.get()));
        self.redraw();
    }

    /// Before which place of the sidebar a folder dragged to this height would land. Only between the folders at
    /// the top; over the middle of a row there is none, since that means "into this folder".
    pub fn slot_at(&self, y: f32, between_only: bool) -> Option<usize> {
        let rows = self.place_rows.borrow();
        let quick: Vec<&(usize, f32, f32)> = rows.iter().filter(|r| self.places.get(r.0).is_some_and(|p| p.quick)).collect();
        let (first, last) = (quick.first()?, quick.last()?);
        if y < first.1 - 6. || y > last.2 + 12. {
            return None;
        }
        for r in &quick {
            let edge = if between_only { (r.2 - r.1) * 0.28 } else { (r.2 - r.1) * 0.5 };
            if y < r.1 + edge {
                return Some(r.0);
            }
            if y < r.2 - edge {
                return None;
            }
        }
        Some(last.0 + 1)
    }

    /// Puts folders into the sidebar before the place `slot`: new ones are pinned, and one that is there moves.
    pub fn place_into(&mut self, paths: &[String], slot: usize) {
        {
            let mut order: Vec<String> = self.places.iter().filter(|p| p.quick).map(|p| p.path.clone()).collect();
            let before = self.places.get(slot).filter(|p| p.quick).map(|p| p.path.clone());
            order.retain(|o| !paths.iter().any(|p| same_path(p, o)));
            let at = before.and_then(|b| order.iter().position(|o| same_path(o, &b))).unwrap_or(order.len());
            order.splice(at..at, paths.iter().cloned());
            let mut a = app();
            for p in paths {
                if !self.places.iter().any(|q| q.quick && same_path(&q.path, p)) {
                    a.settings.pins.push(p.clone());
                }
            }
            a.settings.order = order;
            a.settings.save();
        }
        self.slot = None;
        self.later(|_| {
            each(|w| {
                w.find_places();
                w.redraw();
            })
        });
    }

    /// The chosen files were dragged within their own folder and let go at `at`: they stay where they were put.
    pub fn place_free(&mut self, at: Dot) {
        let t = self.tab();
        let g = self.grid(t);
        let (dx, dy) = (at.x - self.pressed.x, at.y - self.pressed.y);
        let spots: Vec<(String, (f32, f32))> = t
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.selected)
            .map(|(i, item)| {
                let now = g.place(t, i);
                let x = (now.l - g.area.l + dx).clamp(0., (g.area.w() - g.width).max(0.));
                (item.name.clone(), (x, (now.t - g.area.t + t.scroll + dy).max(0.)))
            })
            .collect();
        crate::spots::set(&t.path, &spots);
        self.redraw();
    }

    /// Whether files dragged within this folder can be put anywhere: only where the icons are large.
    pub fn takes_spots(&self) -> bool {
        let t = self.tab();
        let g = self.grid(t);
        self.dragging && !g.details && !g.gallery && !g.compact && !t.drives() && !t.packed && t.query.is_empty()
    }

    pub fn pin(&mut self, path: &str, on: bool) {
        {
            let mut a = app();
            a.settings.pins.retain(|p| !same_path(p, path));
            if on {
                a.settings.pins.push(path.into());
            }
            a.settings.save();
        }
        self.later(|_| {
            each(|w| {
                w.find_places();
                w.redraw();
            })
        });
    }

    // ------------------------------------------------------------ changing files

    pub fn say(&mut self, text: &str, good: bool) {
        self.notice = text.into();
        self.notice_good = good;
        self.notice_at = ticks();
        self.timer(T_NOTICE, 6100);
        self.redraw();
    }

    /// What was said about one place is not left standing in the next.
    fn forget_notice(&mut self) {
        if ticks().wrapping_sub(self.notice_at) > 400 {
            self.notice.clear();
        }
    }

    pub fn start(&mut self, job: Job) {
        let window = self.win();
        jobs::start(Job { window, ..job }, WM_JOBDONE);
        self.timer(T_WORK, 100);
        self.redraw();
    }

    /// What a server or a phone can't do. Says so and answers true there.
    pub fn only_here(&mut self) -> bool {
        let out = beyond(&self.tab().path);
        if out {
            self.say(tr("That works only with files on this PC. Copy it here first."), false);
        }
        out
    }

    /// In a ZIP nothing can be changed. Says so and answers true there.
    pub fn only_reading(&mut self) -> bool {
        let packed = self.tab().packed && !beyond(&self.tab().path);
        if crate::net::is(&self.tab().path) {
            self.say(tr("Open a shared folder first: files live inside those."), false);
        } else if self.tab().bin() {
            self.say(tr("In the Recycle Bin a file can be restored or deleted for good. Restore it to work with it."), false);
        } else if packed {
            self.say(tr("A ZIP can only be looked into and copied from. To change what is in it, unpack it first."), false);
        }
        packed
    }

    /// Brings files out of the ZIP this tab is in, then opens the first or puts them all on the clipboard.
    pub fn take(&mut self, paths: Vec<String>, then: &str) {
        if self.only_reading_bin() {
            return;
        }
        self.start(Job { kind: Kind::Take, paths, folder: shell::fresh_temp(), names: vec![then.into()], ..Default::default() });
    }

    pub fn new_folder(&mut self) {
        if self.only_reading() {
            return;
        }
        let t = self.tab();
        if t.path.is_empty() || !t.query.is_empty() {
            return;
        }
        let folder = t.path.clone();
        self.start(Job { kind: Kind::NewFolder, folder, names: vec![tr("New folder").into()], ..Default::default() });
    }

    /// An empty text file, with its name ready to be typed over.
    pub fn new_file(&mut self) {
        if self.only_reading() || self.only_here() {
            return;
        }
        let t = self.tab();
        if t.path.is_empty() || !t.query.is_empty() {
            return;
        }
        let folder = t.path.clone();
        self.start(Job { kind: Kind::NewFolder, folder, names: vec![format!("{}.txt", tr("New text file")), "file".into()], ..Default::default() });
    }

    pub fn copy_files(&mut self, cut: bool) {
        let t = self.tab();
        let paths = if t.drives() { Vec::new() } else { t.selected() };
        if paths.is_empty() || cut && (self.only_reading() || self.only_here()) {
            return;
        }
        if self.tab().packed {
            return self.take(paths, "copy");
        }
        self.cut.clear();
        if !shell::put_files(&paths, cut) {
            self.say(tr("The clipboard is in use by another program. Try again."), false);
            return;
        }
        if cut {
            self.cut.extend(paths);
        }
        self.redraw();
    }

    pub fn paste_files(&mut self) {
        let folder = self.tab().path.clone();
        if folder.is_empty() || !self.tab().query.is_empty() || self.only_reading() {
            return;
        }
        let Some((data, paths, cut)) = shell::clipboard_files() else {
            // A copied link: the file behind it comes into this folder.
            if let Some(link) = crate::download::link(&shell::clipboard_text()) {
                if self.only_here() {
                    return;
                }
                self.start(Job { kind: Kind::Download, folder, names: vec![link], ..Default::default() });
            }
            return;
        };
        if paths.is_empty() {
            if self.only_here() {
                return;
            }
            self.later(move |h| _ = shell::drop_with_windows(h, &data, &folder));
            return;
        }
        if cut && paths.iter().all(|p| same_path(parent(p), &folder)) {
            return; // cut and pasted in the same place
        }
        self.pasted = if cut { unsafe { GetClipboardSequenceNumber() } } else { 0 };
        self.start(Job { kind: if cut { Kind::Move } else { Kind::Copy }, paths, folder, ..Default::default() });
    }

    pub fn delete_files(&mut self, forever: bool) {
        if self.tab().bin() {
            return self.bin_destroy();
        }
        let t = self.tab();
        let paths = if t.drives() { Vec::new() } else { t.selected() };
        if !paths.is_empty() && beyond(&paths[0]) {
            // No Recycle Bin there, so this asks first.
            let names: Vec<String> = t.items.iter().filter(|i| i.selected).map(|i| i.name.clone()).collect();
            self.later(move |handle| {
                let window = Win::of(handle);
                let question = Question { first: 1, ..crate::work::delete_question(&names, tr("There is no Recycle Bin there. This cannot be undone.")) };
                crate::panel::ask_then(question, move |button, _| {
                    if button == 0 {
                        with(window.hwnd(), |w| w.start(Job { kind: Kind::Destroy, paths, ..Default::default() }));
                    }
                });
            });
        } else if !paths.is_empty() && !self.only_reading() {
            self.start(Job { kind: if forever { Kind::Destroy } else { Kind::Recycle }, paths, ..Default::default() });
        }
    }

    /// Column view: what is in the folders above is read again too, and stays where it was scrolled to.
    fn above_again(&self) {
        let hidden = app().settings.hidden;
        for a in self.above.borrow_mut().iter_mut().filter(|a| !far(&a.path) && !beyond(&a.path)) {
            let mut items = Vec::new();
            if read_folder(&a.path, hidden, &mut items) == 0 {
                sort_items(&mut items, Sort::Name, false);
                a.items = items;
            }
        }
    }

    /// Reads the open folder again.
    pub fn reload(&mut self) {
        self.above_again();
        self.load(self.current, true);
    }

    fn only_reading_bin(&mut self) -> bool {
        self.tab().bin() && self.only_reading()
    }

    /// Puts the selected files of the Recycle Bin back where they were, or all of them when none is selected.
    pub fn bin_restore(&mut self, all: bool) {
        let t = self.tab();
        if !t.bin() {
            return;
        }
        let what = if all { crate::bin::list() } else { crate::bin::find(&t.selected_in_bin()) };
        if what.is_empty() {
            return;
        }
        match crate::bin::restore(&what) {
            Ok(back) if back.len() == 1 => self.say(&trf("Restored to {}", &[parent(&back[0])]), true),
            Ok(back) if back.len() < what.len() => self.say(&trf("Restored: {}. Not restored: {}, something is using them or their drive is not there.", &[&back.len().to_string(), &(what.len() - back.len()).to_string()]), false),
            Ok(back) => self.say(&trf("Restored: {}", &[&back.len().to_string()]), true),
            Err(e) => self.say(&format!("{}: {}", tr("Could not restore"), fault(&e)), false),
        }
        self.reload();
    }

    /// Deletes the selected files of the Recycle Bin for good, after asking.
    pub fn bin_destroy(&mut self) {
        let paths = self.tab().selected();
        let chosen = self.tab().selected_in_bin();
        if !self.tab().bin() || paths.is_empty() {
            return;
        }
        self.later(move |handle| {
            let window = Win::of(handle);
            let question = Question { first: 1, ..crate::work::delete_question(&paths, tr("This cannot be undone.")) };
            crate::panel::ask_then(question, move |button, _| {
                if button != 0 {
                    return;
                }
                // Large folders take their time, and the window goes on meanwhile.
                std::thread::spawn(move || {
                    let note = crate::bin::destroy(&crate::bin::find(&chosen)).map_or_else(|e| format!("{}: {}", tr("Could not delete"), fault(&e)), |()| String::new());
                    window.send(WM_JOBDONE, 0, jobs::Done { stopped: !note.is_empty(), note, job: Job { kind: Kind::Destroy, ..Default::default() }, ..Default::default() });
                });
            });
        });
    }

    /// Empties the Recycle Bin, after asking.
    pub fn bin_empty(&mut self) {
        self.later(|handle| {
            let window = Win::of(handle);
            let question = Question { title: tr("Empty the Recycle Bin?").into(), text: tr("Everything in it is deleted for good. This cannot be undone.").into(), buttons: vec![tr("Delete for good").into(), tr("Cancel").into()], first: 1, quit: 1, careful: true, ..Default::default() };
            crate::panel::ask_then(question, move |button, _| {
                if button == 0 {
                    std::thread::spawn(move || {
                        let _com = Com::start();
                        unsafe { _ = SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }
                        window.send(WM_JOBDONE, 0, jobs::Done { job: Job { kind: Kind::Destroy, ..Default::default() }, ..Default::default() });
                    });
                }
            });
        });
    }

    pub fn undo(&mut self) {
        if jobs::wish(true) {
            return self.say(tr("The last step is still running. This follows as soon as it is done."), true);
        }
        let last = {
            let mut a = app();
            a.undo.pop().map(|undo| (undo, a.did.pop()))
        };
        match last {
            Some((undo, _)) if undo.is_empty() => self.say(tr("The last step replaced files and cannot be undone. Ctrl+Z again takes back the one before."), false),
            Some((undo, was)) => self.start(Job { kind: Kind::Undo, undo, was: was.map(Box::new), ..Default::default() }),
            None => self.say(tr("Nothing to undo"), true),
        }
    }

    /// What Ctrl+Z took back is done once more.
    pub fn redo(&mut self) {
        if jobs::wish(false) {
            return self.say(tr("The last step is still running. This follows as soon as it is done."), true);
        }
        let last = app().redo.pop();
        match last {
            Some(job) => self.start(Job { again: true, undo: Vec::new(), was: None, ..job }),
            None => self.say(tr("Nothing to redo"), true),
        }
    }

    fn job_done(&mut self, a: jobs::Done) {
        let wishes = jobs::ended(a.job.turn);
        if self.closing {
            keep_track(&a); // a new name typed last keeps the folder's colour, and Ctrl+Z in another window knows of it
            if jobs::running() == 0 {
                self.later(|h| _ = unsafe { DestroyWindow(h) });
            }
            return;
        }
        if let Some(zip) = a.locked {
            return self.ask_word(zip, Then::Start(Box::new(a.job)));
        }
        if !a.note.is_empty() {
            self.say(&a.note, !a.stopped);
        }
        if a.job.kind == Kind::Take {
            if a.job.names.first().is_some_and(|n| n == "open") {
                if let Some(path) = a.made.first().cloned() {
                    self.later(move |h| shell::open_file(h, &path));
                }
            } else if a.job.names.first().is_some_and(|n| n == "drag") && !a.made.is_empty() && crate::tabs::button_down() {
                let paths = a.made;
                self.later(move |h| crate::drop::hand_over(h, &paths));
            } else if !a.made.is_empty() {
                let good = shell::put_files(&a.made, false);
                self.say(&if good { trf(if a.job.paths.first().is_some_and(|p| crate::ftp::is(p)) { "Copied {} from the server. Paste it where you want it." } else { "Copied {} out of the archive. Paste it where you want it." }, &[&a.made.len().to_string()]) } else { tr("The clipboard is in use by another program. Try again.").to_string() }, good);
            }
            return;
        }
        let (moved, count) = keep_track(&a);
        let failed = a.result.is_err();
        let cancelled = matches!(a.result.0 as u32, 0x800704C7 | 0x80270000);
        if a.job.kind == Kind::Undo {
            let good = !a.stopped && !failed;
            self.say(if good { tr("Undone") } else { tr("Not everything could be undone") }, good);
        } else if failed && !cancelled {
            let text = error_text(a.result.0 as u32);
            self.say(if text.is_empty() { tr("Windows could not do that") } else { &text }, false);
        } else if a.job.kind == Kind::Recycle && count > 0 {
            let text = if arabic() {
                trf("Moved to the Recycle Bin: {}. Ctrl+Z brings it back.", &[&count.to_string()])
            } else {
                let (items, them) = if count == 1 { ("item", "it") } else { ("items", "them") };
                format!("{count} {items} moved to the Recycle Bin. Ctrl+Z brings {them} back.")
            };
            self.say(&text, true);
        }
        if a.job.kind == Kind::Move {
            // A cut is pasted once.
            unsafe {
                if self.pasted != 0 && !failed && !a.stopped && self.pasted == GetClipboardSequenceNumber() {
                    _ = OleSetClipboard(None);
                }
            }
            self.pasted = 0;
        }
        for i in 0..self.tabs.len() {
            // A tab that shows a folder with a new name goes along.
            let new = moved.iter().find(|(from, _)| !self.tabs[i].path.is_empty() && !self.tabs[i].packed && inside(&self.tabs[i].path, from)).map(|(from, to)| {
                let rest: String = self.tabs[i].path.chars().skip(trimmed(from).chars().count()).collect();
                format!("{}{rest}", trimmed(to))
            });
            if let Some(new) = new.filter(|n| is_folder(n) && !exists(&self.tabs[i].path)) {
                let window = self.win();
                let t = &mut self.tabs[i];
                t.watcher.stop();
                t.watcher.start(window, WM_CHANGED, t.id, &new);
                t.path = new;
                if i == self.current {
                    self.set_title();
                }
            }
            let t = &mut self.tabs[i];
            if t.path.is_empty() {
                continue;
            }
            let here: Vec<String> = a.made.iter().filter(|p| same_path(parent(p), &t.path)).cloned().collect();
            if !here.is_empty() && t.query.is_empty() {
                if a.job.kind == Kind::NewFolder && i == self.current {
                    t.rename_next = here[0].clone();
                }
                t.pick = here;
            }
            self.load(i, true);
        }
        self.above_again();
        self.ask_drives();
        // Pressed while this was running. What left nothing to take back must not cost an older step.
        if count > 0 || !a.made.is_empty() || a.job.kind == Kind::Undo {
            for back in wishes {
                if back { self.undo() } else { self.redo() }
            }
        }
    }

    // ------------------------------------------------------------ renaming and searching

    pub fn focus(&mut self, which: Option<Which>) {
        if self.field == Some(Which::Rename) && which != self.field {
            self.end_rename(true);
        }
        if self.field == Some(Which::Extra) && which != self.field {
            self.extra_flush();
        }
        if which.is_some() {
            self.ring = None;
        }
        self.field = which;
        let blink = unsafe { GetCaretBlinkTime() };
        if which.is_some() && blink != 0 && blink != u32::MAX { self.timer(T_BLINK, blink) } else { self.stop_timer(T_BLINK) }
        self.redraw();
    }

    pub fn field_mut(&mut self) -> Option<&mut Field> {
        match self.field? {
            Which::Address => Some(&mut self.address),
            Which::Search => Some(&mut self.search),
            Which::Rename => Some(&mut self.rename),
            Which::Save => Some(&mut self.save_name),
            Which::Extra => Some(&mut self.extra_text),
            Which::Key => Some(&mut self.pdf_key),
            Which::Sample => Some(&mut self.sample),
        }
    }

    pub fn edit_address(&mut self) {
        let path = self.tab().path.clone();
        self.address.set(&path, true);
        self.focus(Some(Which::Address));
    }
    pub fn edit_search(&mut self) {
        self.search.select_all();
        self.focus(Some(Which::Search));
    }

    pub fn start_rename(&mut self, index: usize) {
        let t = self.tab();
        let Some(item) = t.items.get(index).filter(|_| !t.drives()) else { return };
        if t.packed && !beyond(&t.path) {
            self.only_reading();
            return;
        }
        let extensions = app().settings.extensions;
        let stem = if item.folder() { item.name.as_str() } else { stem(&item.name) };
        let text = if item.folder() || extensions { item.name.clone() } else { stem.into() };
        let length = stem.encode_utf16().count();
        let path = t.path_of(item);
        self.rename.use_font(if (self.tab().view.icons > 0 || self.tab().gallery()) && self.tab().query.is_empty() { Font::Small } else { Font::Body });
        self.rename.set(&text, false);
        self.rename.select(0, length); // the extension stays unless someone means to change it
        self.renaming = path;
        self.bad_name = false;
        self.reveal(index);
        self.focus(Some(Which::Rename));
    }

    /// Whether the name that is being typed holds letters no name can have, such as from a paste.
    pub fn name_is_bad(&self) -> bool {
        let several = self.tab().chosen() > 1;
        self.rename.text().chars().any(|c| "\\/:*?\"<>|".contains(c) && !(several && c == '*'))
    }

    pub fn end_rename(&mut self, keep: bool) {
        if self.field != Some(Which::Rename) {
            return;
        }
        self.field = None;
        self.bad_name = false;
        self.stop_timer(T_BLINK);
        self.redraw();
        let path = std::mem::take(&mut self.renaming);
        // On a phone the address of a file is not made of names.
        let old = self.tab().items.iter().find(|i| self.tab().path_of(i) == path).map_or_else(|| leaf(&path).to_string(), |i| leaf(&i.name).to_string());
        let mut name = self.rename.text().trim_end_matches([' ', '.']).trim_start_matches(' ').to_string();
        if !keep || name.is_empty() || self.rename.text() == old {
            return;
        }
        let t = self.tab();
        let Some(item) = t.items.iter().find(|i| t.path_of(i) == path) else { return };
        let (folder, selected) = (item.folder(), item.selected);
        let alone = beyond(&path);
        if selected && !alone && name.contains(['*', '#']) {
            // A pattern for all of them: "Client * final" or "Poster ##".
            let typed = if folder || !app().settings.extensions { name.clone() } else { stem(&name).to_string() };
            let (mut paths, mut names) = (Vec::new(), Vec::new());
            for (i, p) in t.selected().into_iter().enumerate() {
                let (was, end) = if is_folder(&p) { (leaf(&p), "") } else { (stem(leaf(&p)), extension_of(leaf(&p))) };
                let new = format!("{}{end}", patterned(&typed, was, i + 1).unwrap_or_default());
                if !good_name(&new) {
                    self.say(tr(jobs::why_not(&new)), false);
                    return;
                }
                if new != leaf(&p) {
                    names.push(new);
                    paths.push(p);
                }
            }
            if !paths.is_empty() {
                self.start(Job { kind: Kind::Rename, paths, names, ..Default::default() });
            }
            return;
        }
        if !folder && !app().settings.extensions {
            name += extension_of(&old);
        }
        if selected && !alone && !folder && t.chosen() > 1 && extension_of(&name).is_empty() {
            // One name for several files is about the name: each of them keeps its ending, the first one too.
            name += extension_of(&old);
        }
        if name == old {
            return;
        }
        if !good_name(&name) {
            self.say(tr(jobs::why_not(&name)), false);
            return;
        }
        let (mut paths, mut names) = (vec![path.clone()], vec![name.clone()]);
        if selected && !alone {
            // The others get the same name with a number, as in Windows.
            let start = if folder { name.as_str() } else { stem(&name) };
            for (i, p) in t.selected().into_iter().filter(|p| *p != path).enumerate() {
                names.push(numbered(start, i + 1, if is_folder(&p) { "" } else { extension_of(leaf(&p)) }));
                paths.push(p);
            }
        }
        self.start(Job { kind: Kind::Rename, paths, names, ..Default::default() });
    }

    pub fn search_changed(&mut self) {
        let mut query = self.search.text();
        if words(&query).is_empty() {
            query.clear();
        }
        let current = self.current;
        let t = self.tab_mut();
        if t.query == query {
            return;
        }
        let selected = t.selected();
        t.query = query;
        (t.scroll, t.scroll_to, t.focus, t.anchor) = (0., 0., None, None);
        if t.query.is_empty() {
            t.pick = selected; // back in the folder, keep what was found
            t.whole = false;
            t.items.clear();
            t.groups.clear();
        } else {
            t.items.iter_mut().for_each(|i| i.selected = false);
        }
        self.load(current, false);
    }

    /// This folder, or the whole PC.
    pub fn set_scope(&mut self, whole: bool) {
        let current = self.current;
        let t = self.tab_mut();
        if t.whole == whole {
            return;
        }
        t.whole = whole;
        if !t.query.is_empty() {
            (t.focus, t.anchor, t.scroll, t.scroll_to) = (None, None, 0., 0.);
            t.items.clear();
            t.groups.clear();
            self.load(current, false);
        }
        self.redraw();
    }

    // ------------------------------------------------------------ views

    pub fn set_view(&mut self, icons: i32) {
        let t = self.tab_mut();
        if t.path.is_empty() {
            return;
        }
        t.view.icons = icons;
        regroup(t); // some views have no groups
        let (path, view, focus) = (t.path.clone(), t.view, t.focus);
        {
            let mut a = app();
            a.settings.remember(&path, view);
            a.settings.save();
        }
        if let Some(f) = focus {
            self.reveal(f);
        }
        self.redraw();
    }

    /// Column view: a press on a line in a folder above goes there. A file is shown selected in its folder.
    pub fn press_above(&mut self, index: usize) {
        let found = self.above.borrow().get(index >> 24).and_then(|a| a.items.get(index & 0xFF_FFFF).map(|i| (a.path.clone(), i.name.clone(), i.folder())));
        let Some((folder, name, is_folder)) = found else { return };
        let path = join(&folder, &name);
        if is_folder {
            self.go(&path);
        } else {
            self.go(&folder);
            self.tab_mut().pick = vec![path];
        }
    }

    /// Shows the code a phone scans to take `paths` and to send files into the open folder.
    pub fn share(&mut self, paths: Vec<String>) {
        let t = self.tab();
        if t.path.is_empty() || t.packed || !t.query.is_empty() {
            self.say(tr("Open a folder first: what the phone sends lands in it."), false);
            return;
        }
        match crate::share::start(paths, t.path.clone(), arabic()) {
            Ok(share) => {
                (self.sharing, self.share_told, self.looking) = (Some(share), 0, false);
                self.timer(T_SHARE, 600);
            }
            Err(e) => self.say(&e.to_string(), false),
        }
        self.redraw();
    }

    pub fn end_share(&mut self) {
        self.sharing = None;
        self.stop_timer(T_SHARE);
        self.redraw();
    }

    /// Asks for the password of a locked archive, and goes on with `then` once it fits.
    pub fn ask_word(&mut self, zip: String, then: Then) {
        self.looking = false;
        self.pdf_key.set("", false);
        self.asking = Some(Ask { zip, then, wrong: false, trying: false });
        self.focus(Some(Which::Key));
    }

    pub fn end_ask(&mut self) {
        self.asking = None;
        self.pdf_key.set("", false);
        self.focus(None);
    }

    /// The password is tried in the background: finding out takes a moment, as long as whoever made the archive wanted.
    pub(crate) fn try_word(&mut self) {
        let (word, window) = (self.pdf_key.text(), self.win());
        let Some(ask) = self.asking.as_mut().filter(|a| !a.trying && !word.is_empty()) else { return };
        (ask.trying, ask.wrong) = (true, false);
        let zip = ask.zip.clone();
        std::thread::spawn(move || {
            let fits = crate::archive::try_word(&zip, &word);
            window.send(WM_WORD, 0, Tried { zip, fits });
        });
        self.redraw();
    }

    fn word_tried(&mut self, tried: Tried) {
        let Some(ask) = self.asking.as_mut().filter(|a| a.zip == tried.zip) else { return };
        if !tried.fits {
            (ask.trying, ask.wrong) = (false, true);
            self.pdf_key.set("", false);
            return self.focus(Some(Which::Key));
        }
        let Some(ask) = self.asking.take() else { return };
        self.end_ask();
        match ask.then {
            Then::Start(job) => self.start(*job),
            Then::Look => self.load(self.current, false),
            Then::Nothing => self.say(tr("Unlocked. Its files can be dragged out now."), true),
        }
    }

    pub fn toggle_preview(&mut self) {
        let was = self.pane_shown();
        self.preview = !self.preview;
        if let Some(f) = self.tab().focus.filter(|_| self.tab().chosen() > 0) {
            // Measured as it will be once the pane has arrived.
            self.slides.borrow_mut().insert(crate::paint::SLIDE_PANE, if self.preview { 1. } else { 0. });
            self.reveal(f); // the files moved to make room
            self.slides.borrow_mut().insert(crate::paint::SLIDE_PANE, was);
        }
        self.redraw();
    }

    /// Files of a kind, a time or a size stand together under a title, or not (0).
    pub fn set_group(&mut self, group: u8) {
        let t = self.tab_mut();
        t.view.group = group;
        if !t.path.is_empty() {
            let (path, view) = (t.path.clone(), t.view);
            let mut a = app();
            a.settings.remember(&path, view);
            a.settings.save();
        }
        self.arrange();
    }

    pub fn set_sort(&mut self, by: Sort, down: bool) {
        let t = self.tab_mut();
        (t.view.sort, t.view.down) = (by, down);
        if !t.path.is_empty() {
            let (path, view) = (t.path.clone(), t.view);
            app().settings.remember(&path, view);
        }
        self.arrange();
    }

    pub fn zoom(&mut self, steps: i32) {
        const SIZES: [i32; 8] = [0, crate::paint::LIST, crate::paint::SMALL, 64, 96, 128, 176, 256];
        let now = self.tab().view.icons;
        let at = SIZES.iter().position(|&s| s == now).or_else(|| SIZES.iter().rposition(|&s| s > 0 && s <= now)).unwrap_or(0) as i32;
        self.set_view(SIZES[(at + steps).clamp(0, 7) as usize]);
    }

    pub fn reveal(&mut self, index: usize) {
        let g = self.grid(self.tab());
        let top = g.spot(self.tab(), index).map_or(g.top + g.cell(self.tab(), index).1, |s| s.1);
        if g.gallery {
            let at = index as f32 * g.width;
            let t = self.tab_mut();
            // The chosen one keeps a neighbour in sight on both sides.
            t.scroll_to = t.scroll_to.min((at - g.width).max(0.)).max(at + g.width * 2. - g.seen() + 16.);
            return self.redraw();
        }
        if g.aside {
            let at = (index / g.rows) as f32 * g.width;
            let t = self.tab_mut();
            t.scroll_to = t.scroll_to.min(at).max(at + g.width + 14. - g.seen());
            return self.redraw();
        }
        let t = self.tab_mut();
        if top < t.scroll_to {
            t.scroll_to = top - 4.;
        } else if top + g.height > t.scroll_to + g.area.h() {
            t.scroll_to = top + g.height - g.area.h() + 4.;
        }
        self.redraw();
    }

    /// Waits until the screen can take the next frame. True: something else was sent to the window before that.
    fn size_comes(&self) -> bool {
        let mut about = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
        let known = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut about) }.is_ok();
        let (parts, whole) = (about.rateRefresh.uiDenominator, about.rateRefresh.uiNumerator);
        let frame = if known && parts > 0 && whole > 0 { (parts as f32 / whole as f32).clamp(0.002, 0.034) } else { 1. / 60. };
        let left = frame - self.painted.elapsed().as_secs_f32();
        left > 0.001 && unsafe { MsgWaitForMultipleObjectsEx(None, (left * 1000.) as u32, QS_SENDMESSAGE | QS_POSTMESSAGE | QS_INPUT, MWMO_INPUTAVAILABLE) } != WAIT_TIMEOUT
    }

    pub fn grid(&self, t: &Tab) -> paint::Grid {
        paint::Grid::of(self, t)
    }

    /// This window takes one half of its screen and a new one, on the same folder, the other half: two panes to work between.
    pub fn beside(&mut self) {
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
        let path = self.tab().path.clone();
        let first = self.hwnd;
        self.later(move |_| unsafe {
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(MonitorFromWindow(first, MONITOR_DEFAULTTONEAREST), &mut screen).as_bool() {
                return;
            }
            let Some(second) = Window::create(vec![(path, None)]) else { return };
            let area = screen.rcWork;
            let half = (area.right - area.left) / 2;
            // The one in use stays on the side reading starts from.
            let (mine, other) = if arabic() { (area.left + half, area.left) } else { (area.left, area.left + half) };
            for (window, left) in [(first, mine), (second.hwnd(), other)] {
                _ = ShowWindow(window, SW_RESTORE);
                _ = SetWindowPos(window, None, left, area.top, half, area.bottom - area.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            _ = SetForegroundWindow(second.hwnd());
        });
    }

    pub fn replacing(&self) -> bool {
        explorer::is_on()
    }
}

/// "tag:red" in the search field: everything below `root` that carries the tag. "tag:" alone: everything tagged.
fn tagged(query: &str, root: &str) -> Option<Vec<String>> {
    let lower = query.trim().to_lowercase();
    let name = lower.strip_prefix("tag:")?.trim();
    let bits = if name.is_empty() { 0xFF } else { crate::look::TAGS.iter().enumerate().filter(|(_, t)| t.0.to_lowercase().starts_with(name)).fold(0u8, |all, (i, _)| all | 1 << i) };
    Some(app().settings.tags.values().filter(|(b, p)| b & bits != 0 && (root.is_empty() || inside(p, root))).map(|(_, p)| p.clone()).collect())
}

/// In the search field, this shows the files below the folder that are there more than once.
pub const DUPLICATES: &str = "duplicates:";
/// In the search field, followed by another folder: what is different between this folder and that one.
pub const COMPARE: &str = "compare:";

/// Colours, tags, pins and spots follow what a job renamed or moved, and come back with an undo. And the job goes to what
/// Ctrl+Z can take back. Answers what has a new place now, and how many steps there are to take back.
pub fn keep_track(a: &jobs::Done) -> (Vec<(String, String)>, usize) {
    let mut moved: Vec<(String, String)> = Vec::new();
    for step in &a.undo {
        match step {
            jobs::Step::Rename { path, name } => moved.push((join(parent(path), name), path.clone())),
            jobs::Step::MoveBack { path, folder, name } => moved.push((join(folder, name), path.clone())),
            _ => {}
        }
    }
    if a.job.kind == Kind::Undo {
        let back: Vec<(String, String)> = a.job.undo.iter().filter_map(|step| match step {
            jobs::Step::Rename { path, name } => Some((path.clone(), join(parent(path), name))),
            jobs::Step::MoveBack { path, folder, name } => Some((path.clone(), join(folder, name))),
            _ => None,
        }).collect();
        // Only what is really back: an undo can fail half way. Where two swap their names, both names are there.
        let taken: HashSet<String> = back.iter().map(|b| key(&b.1)).collect();
        moved.extend(back.into_iter().filter(|(from, to)| exists(to) && (!exists(from) || taken.contains(&key(from)) && !a.stopped)));
    }
    let mut app = app();
    if !moved.is_empty() {
        if app.settings.carry_all(&moved) {
            app.settings.save();
        }
        crate::spots::carry(&moved);
    }
    let count = a.undo.len();
    // Older files were replaced, and those do not come back. Ctrl+Z says so, instead of taking back what was done before.
    let final_one = count == 0 && !a.made.is_empty() && matches!(a.job.kind, Kind::Copy | Kind::Move | Kind::Rename);
    if count > 0 || final_one {
        app.undo.push(a.undo.clone());
        app.did.push(Job { undo: Vec::new(), was: None, ..a.job.clone() });
    }
    if a.job.kind == Kind::Undo {
        // Taken back without a hitch: it can be done again.
        if let Some(was) = a.job.was.clone().filter(|_| !a.stopped && a.result.is_ok()) {
            app.redo.push(*was);
        }
    } else if !a.job.again && (count > 0 || final_one) {
        app.redo.clear(); // something new was done: the old way forward is gone
    }
    (moved, count)
}
