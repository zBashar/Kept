//! What a window looks like. Everything drawn that can be clicked is also noted as a Zone.
use crate::app::*;
use crate::words::{arabic, comma, tr, trf};
use crate::base::*;
use crate::field::down;
use crate::files::*;
use crate::look::*;
use crate::pictures::{self, Wanted};
use crate::window::*;
use crate::{copy, index, jobs, shell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

const COMPUTER: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

/// How tall the title of a group of files is.
pub const GROUP_HEAD: f32 = 32.;

/// Where the files are, for painting as well as for the mouse.
#[derive(Clone, Copy, Default)]
pub struct Grid {
    /// Of the files themselves, without the column titles.
    pub area: Rect,
    pub columns: usize,
    /// How much larger than usual the letters are.
    pub large: f32,
    pub left: f32,
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub all: f32,
    /// Some files of this folder lie where they were put, not in the rows.
    pub free: bool,
    pub details: bool,
    /// Column view: how wide the folders above are, left of the files, and how many of them.
    pub beside: f32,
    pub above: usize,
    /// Column view: names only.
    pub narrow: bool,
    /// Gallery: one file large, and all of them in a strip below it, which is `area` and moves sideways.
    pub gallery: bool,
    /// It moves sideways, with this many files below each other: the gallery with one, and the list.
    pub aside: bool,
    pub rows: usize,
    /// Small signs with names beside them, in several columns.
    pub compact: bool,
    /// How big the pictures are: as chosen, or as there is room for.
    pub icon: f32,
    /// The column titles have room.
    pub titled: bool,
}

/// The view that is a gallery, in `View::icons`.
pub const GALLERY: i32 = -2;
/// Names with a small sign, in several columns: row by row, or down and then across, in `View::icons`.
pub const SMALL: i32 = -3;
pub const LIST: i32 = -4;
/// The least width of a name in these two.
const NAME_CELL: f32 = 240.;
/// The strip of the gallery: how high it is, how wide one file stands in it, and its picture.
const STRIP: f32 = 124.;
const STRIP_CELL: f32 = 104.;
const STRIP_ICON: f32 = 68.;

/// The width of one folder above, in column view.
pub const BESIDE: f32 = 210.;

/// The smallest window. Dockt's tiling and every other arranger of windows can go down to it.
pub const LEAST: (f32, f32) = (200., 150.);
/// Below these widths the folders at the side are signs only, and then a button that opens them as a menu.
pub(crate) const RAIL_FROM: f32 = 560.;
pub(crate) const HIDE_FROM: f32 = 340.;
/// How wide the folders at the side are as signs only.
const RAIL: f32 = 52.;
/// Below this width there is no preview at the side.
const PANE_FROM: f32 = 520.;
/// Below these heights the tools go, and then the line at the foot and the column titles.
const TOOLS_FROM: f32 = 300.;
const FOOT_FROM: f32 = 220.;
/// The sizes a picture is shown in when there is no room for the size that was chosen.
const ICONS: [f32; 6] = [48., 64., 96., 128., 176., 256.];

/// What a small window has folded away, on its way there: 0 all of it is out.
#[derive(Clone, Copy, Default)]
pub struct Fold {
    /// The folders at the side: 1 signs only, 2 gone.
    side: f32,
    tools: f32,
    foot: f32,
}

impl Window {
    /// How wide the folders at the side are now.
    pub(crate) fn side(&self) -> f32 {
        let (f, whole) = (self.fold.get().side, self.sidebar.min(self.width.max(RAIL_FROM) * 0.42));
        if f <= 1. { whole + (RAIL - whole) * f } else { RAIL * (2. - f) }
    }
    /// Where the files begin, and how high the line at the foot is.
    pub(crate) fn top(&self) -> f32 {
        TITLE + NAV + TOOLS * (1. - self.fold.get().tools)
    }
    pub(crate) fn foot(&self) -> f32 {
        STATUS * (1. - self.fold.get().foot)
    }
    /// One of the three window buttons, and how many of them there is room for.
    pub(crate) fn caption(&self) -> (f32, usize) {
        (if self.width < HIDE_FROM { 36. } else { CAPTION }, if self.width < 260. { 2 } else { 3 })
    }
    /// Whether what is under the mouse shows only its sign: then its name is the tip.
    pub(crate) fn name_of_sign(&self) -> Option<&str> {
        match self.hot.hot {
            Hot::Place if self.width < RAIL_FROM => self.places.get(self.hot.index).map(|p| p.name.as_str()),
            Hot::Tool if self.width < RAIL_FROM => self.tools.get(self.hot.index).map(|t| t.name.as_str()),
            _ => None,
        }
    }
    /// The size of the window decides what is folded away, and it goes there softly.
    fn fold_up(&self) {
        let out = |key: usize, to: f32| self.glide(key, to, to, crate::rules::motion::SMALL);
        let part = |less: bool| if less { 1. } else { 0. };
        self.fold.set(Fold {
            side: out(SLIDE_FOLD, part(self.width < RAIL_FROM) + part(self.width < HIDE_FROM)),
            tools: out(SLIDE_FOLD + 1, part(self.height < TOOLS_FROM)),
            foot: out(SLIDE_FOLD + 2, part(self.height < FOOT_FROM)),
        });
    }
}

impl Grid {
    pub fn of(w: &Window, t: &Tab) -> Grid {
        let (top, foot) = (w.top(), w.foot());
        let (left, right) = ((w.side() + 4.).max(8.), w.width - 8. - (w.pane_wide() + 4.) * w.pane_shown());
        if t.gallery() {
            let bottom = (w.height - foot - w.pick_tall()).max(top + 60.);
            let area = rect(left, (bottom - STRIP).max(top + 1.), right.max(left + 60.), bottom);
            let count = t.items.len();
            let all = count as f32 * STRIP_CELL + 16.;
            // A few files stand in the middle, many begin at the side.
            let first = ((area.w() - all) / 2.).max(0.) + 8.;
            return Grid { area, columns: count.max(2), width: STRIP_CELL, height: STRIP - 12., left: first, top: 4., all, gallery: true, aside: true, rows: 1, ..Default::default() };
        }
        let compact = t.compact();
        let details = !t.drives() && !compact && (t.view.icons <= 0 || !t.query.is_empty());
        // Column view: as many of the folders above as fit, and at least 300 for this one.
        let above = if t.view.icons < 0 && details && t.query.is_empty() { (((right - left - 300.) / BESIDE).max(0.) as usize).min(3).min(t.path.trim_end_matches('\\').matches('\\').count() + 1) } else { 0 };
        let beside = above as f32 * BESIDE;
        let narrow = t.view.icons < 0 && details && t.query.is_empty();
        let titled = details && !narrow && w.fold.get().foot < 0.5;
        let area = rect(left + beside, top + if titled { HEADER } else { 1. }, right.max(left + beside + 60.), (w.height - foot - w.pick_tall()).max(top + 60.));
        let (space, count) = (area.w(), t.items.len());
        let large = w.canvas.large.get();
        let mut g = Grid { large, area, columns: 1, details, beside, above, narrow, titled, ..Default::default() };
        if details {
            (g.width, g.height, g.left, g.top) = (space - 16., w.look.row, 6., 4.);
        } else if compact {
            // As many columns as fit whole, with the room shared among them.
            g.compact = true;
            let fit = (((space - 16.) / (NAME_CELL * large)) as usize).max(1);
            (g.width, g.height, g.left, g.top) = ((space - 16.) / fit as f32, w.look.row, 6., 4.);
            g.columns = fit;
            if t.list() {
                g.aside = true;
                g.rows = (((area.h() - 18.) / g.height) as usize).max(1);
                g.columns = count.div_ceil(g.rows).max(2);
                g.all = 14. + count.div_ceil(g.rows) as f32 * g.width;
                return g;
            }
        } else {
            let mut icons = t.view.icons as f32;
            // Where a picture and its name would not be seen whole it takes the next smaller size.
            let room = (space - 52.).min((area.h() - 72.).max(48.));
            if icons > room {
                icons = ICONS.into_iter().rev().find(|&s| s <= room).unwrap_or(ICONS[0]).min(icons);
            }
            g.icon = icons;
            (g.width, g.height) = if t.drives() { (270. * large, 80.) } else { ((icons + 28.).max(96.), icons + 64.) };
            g.columns = (((space - 24.) / g.width) as usize).max(1);
            if t.drives() {
                g.width = g.width.min(space - 24.);
            } else {
                // Share the room that is left. A few files share it too, but do not drift far apart.
                let most = t.groups.iter().enumerate().map(|(k, (from, _))| t.groups.get(k + 1).map_or(count, |g| g.0) - from).max().unwrap_or(count);
                let among = g.columns.min(most.max(1));
                let even = (space - 24.) / among as f32;
                g.width = if among < g.columns { even.min(g.width * 1.4) } else { even };
            }
            (g.left, g.top) = (8., 8.);
        }
        g.all = g.top + if t.groups.is_empty() { count.div_ceil(g.columns) as f32 * g.height } else { g.cell(t, count).1 } + 12.;
        g.free = t.groups.is_empty() && !details && !compact && !t.drives() && !t.packed && t.query.is_empty() && crate::spots::any(&t.path);
        if g.free {
            g.all = g.all.max(crate::spots::lowest(&t.path) + g.height + 12.);
        }
        g
    }

    /// How much of the files is in sight, along the way they scroll.
    pub fn seen(&self) -> f32 {
        if self.aside { self.area.w() } else { self.area.h() }
    }

    /// Where the thumb of the scroll bar begins, how long it can go, and how long it is.
    pub fn thumb(&self) -> (f32, f32, f32) {
        let track = self.seen() - 8.;
        let size = (track * self.seen() / self.all).max(32.).min(track);
        (if self.aside { self.area.l } else { self.area.t } + 4., track - size, size)
    }

    /// Where this file was put by hand, if it was: from the corner of the files, before scrolling.
    pub fn spot(&self, t: &Tab, i: usize) -> Option<(f32, f32)> {
        if !self.free {
            return None;
        }
        crate::spots::get(&t.path, &t.items.get(i)?.name)
    }

    /// In which column a file stands and how far down, from the first file, before scrolling. With groups, each
    /// group begins on a row of its own below its title. Asked for one past the last file, it says where all ends.
    pub fn cell(&self, t: &Tab, i: usize) -> (usize, f32) {
        if self.aside {
            return (i / self.rows, (i % self.rows) as f32 * self.height);
        }
        if t.groups.is_empty() {
            return (i % self.columns, (i / self.columns) as f32 * self.height);
        }
        let mut y = 0.;
        for (k, (start, _)) in t.groups.iter().enumerate() {
            let end = t.groups.get(k + 1).map_or(t.items.len(), |g| g.0);
            y += GROUP_HEAD;
            if i < end {
                return ((i - start) % self.columns, y + ((i - start) / self.columns) as f32 * self.height);
            }
            y += (end - start).div_ceil(self.columns) as f32 * self.height;
        }
        (0, y)
    }

    /// The file at a point given from the first file's corner, scrolling counted in.
    pub fn index_at(&self, t: &Tab, x: f32, y: f32) -> Option<usize> {
        if self.aside {
            let (column, row) = ((x.max(0.) / self.width) as usize, (y.max(0.) / self.height) as usize);
            return Some(column * self.rows + row).filter(|i| x >= 0. && y >= 0. && row < self.rows && *i < t.items.len());
        }
        if x < 0. || y < 0. || x >= self.columns as f32 * self.width {
            return None;
        }
        let column = (x / self.width) as usize;
        if t.groups.is_empty() {
            return Some((y / self.height) as usize * self.columns + column).filter(|i| *i < t.items.len());
        }
        let mut top = 0.;
        for (k, (start, _)) in t.groups.iter().enumerate() {
            let end = t.groups.get(k + 1).map_or(t.items.len(), |g| g.0);
            top += GROUP_HEAD;
            let tall = (end - start).div_ceil(self.columns) as f32 * self.height;
            if y < top {
                return None; // on a title
            }
            if y < top + tall {
                return Some(start + ((y - top) / self.height) as usize * self.columns + column).filter(|i| *i < end && *i < t.items.len());
            }
            top += tall;
        }
        None
    }

    /// The files that can be in sight, from the first to one past the last.
    pub fn range(&self, t: &Tab) -> (usize, usize) {
        let count = t.items.len();
        if self.aside {
            let first = (((t.scroll - self.left) / self.width).max(0.) as usize * self.rows).min(count);
            return (first, ((((t.scroll + self.area.w() - self.left) / self.width).max(0.) as usize + 1) * self.rows).clamp(first, count));
        }
        if t.groups.is_empty() {
            let first = (((t.scroll - self.top) / self.height).max(0.) as usize) * self.columns;
            let last = ((((t.scroll + self.area.h() - self.top) / self.height).max(0.) as usize + 1) * self.columns).min(count);
            return (first.min(count), last);
        }
        let (from, to) = (t.scroll - self.top - self.height, t.scroll + self.area.h() - self.top);
        let first = (0..count).position(|i| self.cell(t, i).1 >= from).unwrap_or(count);
        let last = (first..count).find(|&i| self.cell(t, i).1 > to).unwrap_or(count);
        (first, last)
    }

    /// The titles of the groups: how far down each stands, its words, and how many files it has.
    pub fn heads(&self, t: &Tab) -> Vec<(f32, String, usize)> {
        let mut y = 0.;
        let mut heads = Vec::new();
        for (k, (start, title)) in t.groups.iter().enumerate() {
            let end = t.groups.get(k + 1).map_or(t.items.len(), |g| g.0);
            heads.push((y, title.clone(), end - start));
            y += GROUP_HEAD + (end - start).div_ceil(self.columns) as f32 * self.height;
        }
        heads
    }

    /// On screen.
    pub fn place(&self, t: &Tab, i: usize) -> Rect {
        if let Some((x, y)) = self.spot(t, i) {
            let (x, y) = (self.area.l + x, self.area.t + y - t.scroll);
            return rect(x, y, x + self.width, y + self.height);
        }
        let (column, down) = self.cell(t, i);
        if self.aside {
            let (x, y) = (self.area.l + self.left + column as f32 * self.width - t.scroll, self.area.t + self.top + down);
            return rect(x, y, x + self.width, y + self.height);
        }
        let x = self.area.l + self.left + column as f32 * self.width;
        let y = self.area.t + self.top + down - t.scroll;
        rect(x, y, x + self.width, y + self.height)
    }

    /// Where name, modified, type and size start, and the end. Without room some have no width.
    pub fn edges(&self) -> [f32; 5] {
        let (left, right) = (self.area.l + self.left, self.area.l + self.left + self.width);
        if self.narrow {
            return [left, right, right, right, right];
        }
        // The widths are kept as they are with the usual letters.
        let mut w = app().settings.columns.map(|w| w * self.large.max(1.));
        for least in [1, 0, 2] {
            if self.width - w.iter().sum::<f32>() < 220. {
                w[least] = 0.; // the name matters most, then size, date and type
            }
        }
        [left, right - w[2] - w[1] - w[0], right - w[2] - w[1], right - w[2], right]
    }

    pub fn name(&self, r: Rect) -> Rect {
        if self.compact {
            rect(r.l + 36., r.t + 2., r.r - 2., r.b - 2.)
        } else if self.details {
            rect(r.l + 36., r.t + 2., self.edges()[1], r.b - 2.)
        } else { rect(r.l + 4., r.b - 42., r.r - 4., r.b - 6.) }
    }
}

/// Files that bring their own icon instead of the one of their kind.
fn own_icon(name: &str) -> bool {
    [".exe", ".lnk", ".ico", ".url", ".cur", ".ani", ".scr", ".msc", ".appref-ms", ".library-ms"].contains(&extension(name).as_str())
}

/// Nine colours for folders, each with its name.
pub const FOLDER_COLORS: [(&str, u32); 9] =
    [("Red", 0xE5534B), ("Orange", 0xEE8B3A), ("Yellow", 0xEFC044), ("Green", 0x57B26A), ("Teal", 0x3DB4B0), ("Blue", 0x4C8DF0), ("Purple", 0x9A6BE8), ("Pink", 0xE96AA8), ("Grey", 0x8B94A0)];

/// The folders Kept can draw, and last the one of Windows.
pub const FOLDER_LOOKS: [&str; 8] = ["Soft", "Flat", "Line", "Glass", "Match Windows", "Paper", "Block", "Pocket"];
/// The colour of a folder that was given none.
pub const FOLDER_YELLOW: u32 = 0xF2B63C;

thread_local! {
    /// Which folders are plain ones, so that Kept may draw them: not Desktop, Downloads and others with a picture of their own.
    static PLAIN: std::cell::RefCell<std::collections::HashMap<String, bool>> = Default::default();
}

fn plain_folder(path: &str) -> bool {
    if path.len() <= 3 || path.starts_with("::") {
        return false;
    }
    if far(path) {
        return true; // not asked: drawing must not wait for another computer
    }
    PLAIN.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() > 4000 {
            p.clear();
        }
        *p.entry(path.to_string()).or_insert_with(|| {
            std::fs::metadata(crate::archive::open_path(path)).is_ok_and(|m| {
                use std::os::windows::fs::MetadataExt;
                m.is_dir() && m.file_attributes() & (1 | SYSTEM) == 0
            })
        })
    })
}

const SLIDE_TAB: usize = 100_000;
/// Where a tab stands while tabs are being moved.
pub(crate) const SLIDE_PLACE: usize = 10_000_000;
pub(crate) const SLIDE_PANE: usize = 9001;
const SLIDE_LOOK: usize = 9002;
/// Three numbers from here on.
const SLIDE_FOLD: usize = 9010;
pub(crate) const SLIDE_UNDER: usize = 9015;
const SLIDE_STAGE: usize = 9003;
const SLIDE_SIDE: usize = 9030;

thread_local! {
    /// The drive asked last, when, and how much room it had.
    static FREE: std::cell::RefCell<(String, u64, Option<u64>)> = const { std::cell::RefCell::new((String::new(), 0, None)) };
}

/// How much room is left on the disk of a folder. Asked again every few seconds at most, and never of a
/// network place, which can take its time to answer.
fn free_on(path: &str) -> Option<u64> {
    let b = path.as_bytes();
    if b.len() < 3 || b[1] != b':' || b[2] != b'\\' {
        return None;
    }
    let root = &path[..3];
    FREE.with_borrow_mut(|f| {
        if f.0 != root || ticks().wrapping_sub(f.1) > 5000 {
            let mut free = 0u64;
            // 4: a drive letter that stands for a place on the network.
            let got = unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&h(root)) != 4 && windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&h(root), Some(&mut free), None, None).is_ok() };
            *f = (root.to_string(), ticks(), got.then_some(free));
        }
        f.2
    })
}

/// A button while it is held: it gives way a little, around its middle.
/// Where the springs keep which way they went, next to how long ago (`Window::settle`).
const SETTLING: usize = 1 << 40;

pub(crate) fn pressed(r: Rect) -> Rect {
    let part = (1. - crate::rules::motion::PRESSED) / 2.;
    r.inset(r.w() * part, r.h() * part)
}

impl Window {
    // ------------------------------------------------------------ pictures

    fn picture<'a>(&'a self, path: &str, item: Option<&Item>, size: f32, thumbnail: bool, dimensions: bool) -> Option<&'a Cached> {
        self.picture_or(path, item, size, thumbnail, dimensions, true)
    }

    /// A smaller picture of the file that is there already, from the list or the pane: it stands in, drawn large,
    /// until the large one has been read, so that no empty card is ever shown.
    fn standby<'a>(&'a self, path: &str, item: &Item) -> Option<&'a Cached> {
        let icons = if self.tab().gallery() { STRIP_ICON } else { self.tab().view.icons.max(0) as f32 };
        // Only for what is a picture itself: the small picture of another kind of file is just its icon.
        if item.folder() || !(crate::convert::KINDS.contains(&extension_of(&item.name).to_lowercase().as_str()) || [".psd", ".ai", ".svg"].contains(&extension_of(&item.name).to_lowercase().as_str())) {
            return None;
        }
        self.picture_or(path, Some(item), 512., true, true, false).or_else(|| self.picture_or(path, Some(item), icons, true, false, false)).filter(|p| p.bitmap.is_some())
    }

    fn picture_or<'a>(&'a self, path: &str, item: Option<&Item>, size: f32, thumbnail: bool, dimensions: bool, ask: bool) -> Option<&'a Cached> {
        let folder = item.is_none_or(|i| i.folder());
        let in_cloud = item.is_some_and(|i| i.in_cloud());
        let px = (size * self.canvas.scale()).round() as i32;
        let mut want = Wanted { size: px, path: path.into(), thumbnail, dimensions, folder, in_cloud, ..Default::default() };
        let by_type = item.filter(|i| !thumbnail && path.len() > 3 && !i.name.is_empty()).filter(|i| if i.folder() { i.attributes & (1 | SYSTEM) == 0 } else { !own_icon(&i.name) || in_cloud });
        if let Some(i) = by_type {
            let kind = if i.folder() { "folder".into() } else { format!("file{}", extension(&i.name)) };
            want.path = format!("C:\\{kind}");
            want.key = format!("kind|{kind}{}|{px}", if i.folder() { "\\" } else { "" });
            want.by_type = true;
        } else {
            want.key = format!("{path}|{}|{}|{px}{}{}", item.map_or(0, |i| i.modified), item.map_or(0, |i| i.size), if thumbnail { "t" } else { "i" }, if dimensions { "d" } else { "" });
        }
        if let Some(found) = self.pictures.get(&want.key) {
            found.used.set(self.frame);
            return Some(found);
        }
        if ask {
            self.wanted.borrow_mut().push(want);
        }
        None
    }

    /// How wide and tall a file's picture is on screen at its own size, once that is known: what Windows says its
    /// dimensions are, or else the size of the picture Windows made of it.
    pub(crate) fn size_of(&self, path: &str, item: &Item) -> Option<(f32, f32)> {
        let size = (self.width.max(self.height).clamp(256., 1600.) / 256.).round() * 256.;
        let Some(found) = self.picture(path, Some(item), size, true, true) else {
            // Not read yet: the shape of the smaller picture will do, as large as the window lets it be.
            let real = unsafe { self.standby(path, item)?.bitmap.as_ref()?.GetPixelSize() };
            let grow = 4000. / real.width.max(real.height).max(1) as f32;
            return Some((real.width as f32 * grow, real.height as f32 * grow));
        };
        let real = unsafe { found.bitmap.as_ref()?.GetPixelSize() };
        if real.height == 0 || real.width == 0 {
            return None;
        }
        let s = self.canvas.scale();
        let numbers: Vec<f32> = found.dimensions.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
        let shape = real.width as f32 / real.height as f32;
        match numbers[..] {
            // Only believed when it has the shape of the picture: a turned photo says its sizes the other way round.
            // A drawing has no size of its own: as large as the window lets it be.
            _ if extension(&item.name) == ".svg" => Some((real.width as f32 * 4., real.height as f32 * 4.)),
            [w, h] if h > 0. && ((w / h) / shape - 1.).abs() < 0.05 => Some((w / s, h / s)),
            [w, h] if w > 0. && ((h / w) / shape - 1.).abs() < 0.05 => Some((h / s, w / s)),
            _ => Some((real.width as f32 / s, real.height as f32 / s)),
        }
    }

    /// In the middle of the box, never larger than it really is.
    fn draw_picture(&self, bitmap: Option<&ID2D1Bitmap>, r: Rect, opacity: f32) {
        let Some(bitmap) = bitmap else { return };
        let real = unsafe { bitmap.GetPixelSize() };
        let s = self.canvas.scale();
        let (w, h) = (real.width as f32 / s, real.height as f32 / s);
        let fit = (r.w() / w).min(r.h() / h).min(1.);
        let (w, h) = (w * fit, h * fit);
        let snap = |v: f32| (v * s).round() / s;
        let (x, y) = (snap(r.l + (r.w() - w) / 2.), snap(r.t + (r.h() - h) / 2.));
        self.canvas.image(bitmap, rect(x, y, x + w, y + h), opacity);
    }

    /// A folder drawn by Kept, for those with a colour of their own.
    fn draw_folder(&self, r: Rect, color: Color, opacity: f32) {
        let design = app().settings.theme.folder;
        self.draw_folder_as(design, r, color, opacity, &[]);
    }

    /// One of the folders Kept draws: 0 soft, 1 flat, 2 line, 3 glass, 5 paper, 6 block, 7 pocket. What is given as
    /// inside stands in the folder, between its back and its front.
    pub(crate) fn draw_folder_as(&self, design: usize, r: Rect, color: Color, opacity: f32, inside: &[&ID2D1Bitmap]) {
        let side = r.w().min(r.h());
        let (x, y) = (r.l + (r.w() - side) / 2., r.t + (r.h() - side) / 2.);
        let at = |a: f32, b: f32, c: f32, d: f32| rect(x + a * side, y + b * side, x + c * side, y + d * side);
        let shade = |m: f32| Color { r: color.r * m, g: color.g * m, b: color.b * m, a: opacity };
        let light = |m: f32| Color { r: color.r + (1. - color.r) * m, g: color.g + (1. - color.g) * m, b: color.b + (1. - color.b) * m, a: opacity };
        let white = |a: f32| Color { r: 1., g: 1., b: 1., a: opacity * a };
        let c = &self.canvas;
        // The back, with the tab.
        match design {
            1 => {
                let round = (side * 0.04).min(3.);
                c.fill(at(0.08, 0.2, 0.46, 0.4), shade(0.75), round);
                c.fill(at(0.08, 0.27, 0.92, 0.83), shade(0.75), round);
            }
            2 => {
                let width = (side * 0.05).clamp(1., 6.);
                c.fill(at(0.11, 0.19, 0.5, 0.45), Color { a: opacity * 0.22, ..color }, side * 0.07);
                c.stroke(at(0.11, 0.19, 0.5, 0.45), Color { a: opacity, ..color }, side * 0.07, width);
            }
            3 => {
                c.fill(at(0.09, 0.16, 0.5, 0.5), shade(0.88), side * 0.1);
                c.fill(at(0.09, 0.25, 0.91, 0.8), shade(0.88), side * 0.1);
            }
            6 => {
                // Block: square, with one strong line around it.
                let width = (side * 0.045).clamp(1., 5.);
                c.fill(at(0.1, 0.18, 0.48, 0.4), shade(0.7), 0.);
                c.stroke(at(0.1, 0.18, 0.48, 0.4), Color { r: 0.05, g: 0.05, b: 0.05, a: opacity }, 0., width);
                c.fill(at(0.1, 0.28, 0.9, 0.84), shade(0.7), 0.);
            }
            7 => {
                // Pocket: one round shape with a wide tab.
                c.fill(at(0.08, 0.14, 0.62, 0.5), shade(0.82), side * 0.13);
                c.fill(at(0.08, 0.24, 0.92, 0.84), shade(0.82), side * 0.13);
            }
            _ => {
                c.fill(at(0.09, 0.16, 0.5, 0.5), shade(0.8), side * 0.09);
                c.fill(at(0.09, 0.25, 0.91, 0.7), shade(0.8), side * 0.09);
            }
        }
        // What is inside: up to two pictures standing in it. The paper folder always holds two sheets.
        let front_top = match design {
            1 => 0.36,
            2 => 0.4,
            3 | 7 => 0.39,
            6 => 0.38,
            _ => 0.34,
        };
        if side >= 40. {
            let spots = [at(0.18, 0.2, 0.6, 0.78), at(0.4, 0.26, 0.84, 0.78)];
            c.push(at(0., 0., 1., front_top + 0.05));
            for (i, spot) in spots.iter().enumerate() {
                match inside.get(i) {
                    Some(picture) if i < inside.len() => {
                        let real = unsafe { picture.GetPixelSize() };
                        let fit = (spot.w() / real.width as f32).max(spot.h() * 0.6 / real.height as f32);
                        let (w, h) = ((real.width as f32 * fit).min(spot.w()), real.height as f32 * fit);
                        let place = rect(spot.l, spot.t, spot.l + w, spot.t + h);
                        c.fill(place.inset(-1.5, -1.5), white(1.), 2.);
                        c.push(place);
                        c.image(picture, rect(spot.l, spot.t, spot.l + real.width as f32 * fit, spot.t + h), opacity);
                        c.pop();
                    }
                    _ if design == 5 => {
                        c.fill(*spot, white(1.), side * 0.03);
                        c.stroke(*spot, Color { r: 0., g: 0., b: 0., a: opacity * 0.12 }, side * 0.03, 1.);
                        for k in 0..3 {
                            let line = spot.t + side * (0.045 + 0.035 * k as f32);
                            c.fill(rect(spot.l + side * 0.05, line, spot.r - side * 0.08, line + (side * 0.012).max(1.)), Color { r: 0., g: 0., b: 0., a: opacity * 0.16 }, 0.);
                        }
                    }
                    _ => {}
                }
            }
            c.pop();
        }
        // The front.
        match design {
            1 => c.fill(at(0.08, 0.36, 0.92, 0.83), Color { a: opacity, ..color }, (side * 0.04).min(3.)),
            2 => {
                let width = (side * 0.05).clamp(1., 6.);
                let (tint, line) = (Color { a: opacity * if inside.is_empty() { 0.22 } else { 0.85 }, ..light(0.6) }, Color { a: opacity, ..color });
                c.fill(at(0.11, 0.28, 0.89, 0.83), if inside.is_empty() { Color { a: opacity * 0.22, ..color } } else { tint }, side * 0.08);
                c.stroke(at(0.11, 0.28, 0.89, 0.83), line, side * 0.08, width);
                c.fill(at(0.11, 0.4, 0.89, 0.4 + width / side), line, 0.);
            }
            3 => {
                if inside.is_empty() {
                    c.fill(at(0.22, 0.3, 0.78, 0.46), white(0.9), side * 0.05);
                }
                c.fill(at(0.06, 0.39, 0.94, 0.86), Color { a: opacity * 0.82, ..light(0.3) }, side * 0.12);
                c.stroke(at(0.06, 0.39, 0.94, 0.86), white(0.5), side * 0.12, (side * 0.016).max(0.75));
            }
            6 => {
                let width = (side * 0.045).clamp(1., 5.);
                let ink = Color { r: 0.05, g: 0.05, b: 0.05, a: opacity };
                c.stroke(at(0.1, 0.28, 0.9, 0.84), ink, 0., width);
                c.fill(at(0.1, 0.38, 0.9, 0.84), Color { a: opacity, ..color }, 0.);
                c.stroke(at(0.1, 0.38, 0.9, 0.84), ink, 0., width);
            }
            7 => {
                c.fill(at(0.08, 0.39, 0.92, 0.84), light(0.18), side * 0.13);
                c.fill(at(0.08, 0.39, 0.92, 0.6), light(0.18), side * 0.03);
                c.fill(at(0.4, 0.72, 0.6, 0.745), white(0.55), side * 0.0125);
            }
            _ => {
                c.fill(at(0.09, 0.34, 0.91, 0.84), light(0.1), side * 0.09);
                c.fill(at(0.15, 0.375, 0.85, 0.4), light(0.5), side * 0.0125);
            }
        }
    }

    /// Up to two files of a folder that have a picture to show, for the folder to hold. Looked for on another
    /// thread, once for each state of the folder; until then, and when there are none, nothing.
    fn inside_of(&self, path: &str, modified: u64) -> Vec<String> {
        use std::sync::{Mutex, OnceLock, mpsc};
        type Found = std::collections::HashMap<String, Vec<String>>;
        static FOUND: OnceLock<Mutex<Found>> = OnceLock::new();
        static ASK: OnceLock<Mutex<mpsc::Sender<(String, String, isize)>>> = OnceLock::new();
        const SHOWN: [&str; 22] = [".jpg", ".jpeg", ".png", ".webp", ".gif", ".bmp", ".tif", ".tiff", ".heic", ".psd", ".ai", ".pdf", ".svg", ".mp4", ".mov", ".mkv", ".avi", ".webm", ".m4v", ".ico", ".eps", ".indd"];
        let found = FOUND.get_or_init(Default::default);
        let key = format!("{path}|{modified}");
        let mut map = found.lock().unwrap();
        if let Some(names) = map.get(&key) {
            return names.clone();
        }
        if map.len() > 6000 {
            map.clear();
        }
        map.insert(key.clone(), Vec::new());
        drop(map);
        let ask = ASK.get_or_init(|| {
            let (ask, asked) = mpsc::channel::<(String, String, isize)>();
            std::thread::spawn(move || {
                while let Ok((key, path, hwnd)) = asked.recv() {
                    let mut names = Vec::new();
                    if let Ok(read) = std::fs::read_dir(crate::archive::open_path(&path)) {
                        for entry in read.flatten().take(400) {
                            let name = entry.file_name().to_string_lossy().into_owned();
                            // Hidden ones are not shown, and those that are only in the cloud are not fetched for a picture.
                            let attributes = entry.metadata().map_or(0, |m| std::os::windows::fs::MetadataExt::file_attributes(&m));
                            let one = Item { attributes, ..Default::default() };
                            if one.hidden() || one.in_cloud() {
                                continue;
                            }
                            if SHOWN.contains(&extension(&name).as_str()) && !name.starts_with('.') {
                                names.push(join(&path, &name));
                                if names.len() == 2 {
                                    break;
                                }
                            }
                        }
                    }
                    if !names.is_empty() {
                        FOUND.get_or_init(Default::default).lock().unwrap().insert(key, names);
                        unsafe { _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(HWND(hwnd as *mut _)), None, false) };
                    }
                }
            });
            Mutex::new(ask)
        });
        _ = ask.lock().unwrap().send((key, path.to_string(), self.hwnd.0 as isize));
        Vec::new()
    }

    /// The colour in which Kept draws this folder itself, if it does: one that was given a colour, or any plain one unless the
    /// folders of Windows were chosen.
    fn own_folder(&self, path: &str, plain: bool) -> Option<Color> {
        if let Some(c) = self.folder_color(path) {
            return Some(c);
        }
        let (design, accent) = (app().settings.theme.folder, self.look.accent);
        if design == 4 || !plain {
            return None;
        }
        Some(if design == 2 || (self.look.mac && design < 3) { accent } else { rgb(FOLDER_YELLOW, 1.) })
    }

    fn folder_color(&self, path: &str) -> Option<Color> {
        let a = app();
        if a.settings.colors.is_empty() {
            return None;
        }
        a.settings.colors.get(&key(path)).map(|&c| rgb(c, 1.))
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_item(&self, path: &str, item: &Item, r: Rect, size: f32, large: bool, opacity: f32, chosen: bool) {
        if item.folder()
            && let Some(c) = self.own_folder(path, path.len() > 3 && item.attributes & (1 | SYSTEM) == 0)
        {
            // In the large views a folder holds what is in it, as far as that has a picture.
            let names = if large && size >= 40. && !self.tab().packed { self.inside_of(path, item.modified) } else { Vec::new() };
            let pictures: Vec<&ID2D1Bitmap> = names.iter().filter_map(|n| self.picture(n, Some(&Item { name: n.clone(), attributes: 0x80, ..Default::default() }), size, true, false).and_then(|p| p.bitmap.as_ref())).collect();
            let c = if chosen { self.seen_on_selection(c) } else { c };
            self.draw_folder_as(app().settings.theme.folder, r, c, opacity, &pictures);
            return;
        }
        let picture = (if large { self.picture(path, Some(item), size, true, false) } else { None }).or_else(|| self.picture(path, Some(item), size, false, false)); // the plain icon until the thumbnail is there
        self.draw_picture(picture.and_then(|p| p.bitmap.as_ref()), r, opacity);
    }

    /// For the sidebar, the tabs and the drives.
    /// The tags of a path as small dots that end at `right`. Answers how much room they took.
    fn tag_dots(&self, path: &str, right: f32, middle: f32) -> f32 {
        let bits = {
            let a = app();
            if a.settings.tags.is_empty() {
                return 0.;
            }
            a.settings.tags.get(&key(path)).map_or(0, |t| t.0)
        };
        let mut x = right;
        for (i, tag) in crate::look::TAGS.iter().enumerate().rev() {
            if bits & 1 << i != 0 {
                self.canvas.fill(rect(x - 8., middle - 4., x, middle + 4.), rgb(tag.1, 1.), 4.);
                x -= 11.;
            }
        }
        right - x
    }

    /// The logo of a linked tool in the middle of the box: ours for our own tools, for others the icon of their program.
    pub(crate) fn draw_tool(&self, tool: &crate::tools::Tool, r: Rect) {
        let (x, y) = ((r.l + r.r) / 2., (r.t + r.b) / 2.);
        if let Some(logo) = crate::logos::of(&tool.name, (20. * self.canvas.scale()).round() as i32) {
            self.canvas.exact(logo, r);
        } else if tool.program.is_empty() {
            self.canvas.icon(glyph::TOOLS, r, 16., self.look.accent_text);
        } else {
            self.draw_place(&tool.program, rect(x - 8., y - 8., x + 8., y + 8.), false);
        }
    }

    /// A folder of the colour of the selection would vanish in it: while it is chosen it takes the colour of the words there,
    /// white on most, as on a Mac. A folder that stands out keeps its own.
    fn seen_on_selection(&self, c: Color) -> Color {
        let (on, ink) = (self.look.selected, self.look.on_selected);
        let apart = ((c.r - on.r).powi(2) + (c.g - on.g).powi(2) + (c.b - on.b).powi(2)).sqrt();
        if on.a > 0.9 && apart < 0.45 { Color { a: c.a, ..ink } } else { c }
    }

    pub(crate) fn draw_place(&self, path: &str, r: Rect, chosen: bool) {
        if let Some(c) = self.own_folder(path, plain_folder(path)) {
            return self.draw_folder(r, if chosen { self.seen_on_selection(c) } else { c }, 1.);
        }
        self.draw_picture(self.picture(if path.is_empty() { COMPUTER } else { path }, None, r.w(), false, false).and_then(|p| p.bitmap.as_ref()), r, 1.);
    }

    // ------------------------------------------------------------ pieces

    pub(crate) fn add(&self, hot: Hot, area: Rect, index: usize, tip: &'static str) {
        self.zones.borrow_mut().push(Zone { hot, index, area, tip });
    }
    pub(crate) fn is(&self, hot: Hot, index: usize) -> bool {
        self.hot.hot == hot && self.hot.index == index
    }

    /// How much the mouse is on something, from 0 to 1. It rises and falls softly when the small animations are on.
    pub(crate) fn warm(&self, hot: Hot, index: usize) -> f32 {
        let v = self.glow.borrow().get(&(hot, index)).copied().unwrap_or(0.);
        v * v * (3. - 2. * v)
    }

    /// How wide the preview pane may be now. In a small window it gives way, so that the files keep their room.
    pub(crate) fn pane_wide(&self) -> f32 {
        self.pane.min(self.width - self.side() - 270.).max(140.)
    }

    /// How far the preview pane is out: 0 hidden, 1 wholly there.
    /// Neither the large look nor the preview at the side is on its way in or out.
    pub(crate) fn canvas_still(&self) -> bool {
        let slides = self.slides.borrow();
        let at = |key: usize| slides.get(&key).copied().unwrap_or(1.);
        (!self.looking || !self.look_out && at(SLIDE_LOOK) > 0.99) && (self.looking || self.tab().gallery() || at(SLIDE_PANE) > 0.99)
    }

    /// How far the preview at the side is out. The gallery shows the file large itself and needs none.
    pub(crate) fn pane_shown(&self) -> f32 {
        if self.tab().gallery() {
            return 0.;
        }
        self.slides.borrow().get(&SLIDE_PANE).copied().unwrap_or(if self.preview { 1. } else { 0. })
    }

    /// Where something is on its way to `to`: quick at first and soft at the end, done in about `time` seconds.
    /// Seen for the first time it starts at `from`.
    pub(crate) fn slide(&self, key: usize, to: f32, from: f32, time: f32) -> f32 {
        let mut slides = self.slides.borrow_mut();
        let now = slides.entry(key).or_insert(from);
        if (to - *now).abs() < 0.004 {
            *now = to;
        } else {
            *now += (to - *now) * (1. - (-self.step.get() * 4.6 / time).exp());
            self.moving.set(true);
        }
        *now
    }

    /// How far a panel is there, from 0 to 1, in the way of the style: its own time, and a spring where it has one.
    pub(crate) fn arrive(&self, key: usize, open: bool) -> f32 {
        let look = &self.look;
        let mut slides = self.slides.borrow_mut();
        let towards = if open { 1. } else { 0. };
        let was = slides.insert(key + SETTLING, towards).unwrap_or(1.);
        let mut p = *slides.get(&key).unwrap_or(&0.);
        let coming = |p: f32| if p >= 1.6 { 1. } else { crate::lens::spring(p * look.open, (look.open, look.damping)) };
        if was != towards {
            // Turned round halfway: it goes on from where it is.
            p = if open {
                let (now, mut low, mut high) = (p.min(1.).powi(3), 0f32, 1f32);
                for _ in 0..12 {
                    let half = (low + high) / 2.;
                    if coming(half) < now { low = half } else { high = half }
                }
                low
            } else {
                coming(p).clamp(0., 1.).cbrt()
            };
        }
        let step = self.step.get();
        p = if open { (p + step / look.open).min(1.6) } else { (p - step / look.close).max(0.) };
        slides.insert(key, p);
        if (open && p < 1.6) || (!open && p > 0.) {
            self.moving.set(true);
        }
        if !self.lively {
            p.min(1.)
        } else if open {
            coming(p)
        } else {
            p.min(1.).powi(3)
        }
    }

    /// The same for something that moves or grows. With "Animation effects" turned off in Windows it is simply
    /// there: fades stay, movement goes.
    pub(crate) fn glide(&self, key: usize, to: f32, from: f32, time: f32) -> f32 {
        if !self.lively {
            self.slides.borrow_mut().insert(key, to);
            return to;
        }
        self.slide(key, to, from, time)
    }

    pub(crate) fn put_slide(&self, key: usize, at: f32) {
        self.slides.borrow_mut().insert(key, at);
    }

    /// The same with a spring: it swings a little past its end and settles.
    pub(crate) fn settle(&self, key: usize, to: f32) -> f32 {
        let mut slides = self.slides.borrow_mut();
        let was = slides.insert(key + SETTLING, to).unwrap_or(to);
        if !self.lively {
            return to;
        }
        let since = slides.entry(key).or_insert(9.);
        *since = if was != to { 0. } else { *since + self.step.get() };
        if *since > crate::lens::SETTLE.0 * 2. {
            return to;
        }
        self.moving.set(true);
        let far = crate::lens::spring(*since, crate::lens::SETTLE);
        if to > 0.5 { far } else { 1. - far }
    }

    pub(crate) fn button(&self, what: Hot, glyph: u16, r: Rect, tip: &'static str, enabled: bool, on: bool) {
        let (over, look) = (enabled && self.hot.hot == what, &self.look);
        let held = over && self.pressed_zone.hot == what;
        let warm = if enabled { self.warm(what, 0) } else { 0. };
        if held || on {
            self.canvas.fill(if held { pressed(r) } else { r }, if held { look.press } else { look.hover }, look.radius);
        } else if warm > 0. {
            self.canvas.fill(r, alpha(look.hover, look.hover.a * warm), look.radius);
        }
        self.canvas.icon(glyph, r, if held { 16. * crate::rules::motion::PRESSED } else { 16. }, if !enabled { look.faint } else if on { look.accent_text } else { look.text });
        if enabled {
            self.add(what, r, 0, tip);
        }
    }

    fn label_button(&self, what: Hot, glyph: u16, label: &str, x: &mut f32, y: f32, tip: &'static str, arrow: bool) {
        let text = self.canvas.measure(label, Font::Body);
        let r = rect(*x, y, *x + 34. + text + if arrow { 24. } else { 10. }, y + BUTTON);
        let look = &self.look;
        if self.hot.hot == what {
            let held = self.pressed_zone.hot == what;
            self.canvas.fill(if held { pressed(r) } else { r }, if held { look.press } else { look.hover }, look.radius);
        }
        self.canvas.icon(glyph, rect(*x + 4., y, *x + 32., y + BUTTON), 16., if what == Hot::New { look.accent_text } else { look.text });
        self.canvas.text(label, rect(*x + 34., y, *x + 36. + text, y + BUTTON), Font::Body, look.text);
        if arrow {
            self.canvas.icon(glyph::CHEVRON_DOWN, rect(r.r - 24., y, r.r - 4., y + BUTTON), 9., look.dim);
        }
        self.add(what, r, 0, tip);
        *x = r.r + 4.;
    }

    /// On liquid glass everything that is pressed lights up at once and gives way, before it is let go.
    pub(crate) fn held(&self, what: Hot, index: usize) -> bool {
        self.look.lens && self.is(what, index) && self.pressed_zone.hot == what && self.pressed_zone.index == index
    }

    /// A small one with only words. Answers with where it ends.
    pub(crate) fn pill(&self, what: Hot, index: usize, label: &str, x: f32, y: f32, on: bool, tip: &'static str) -> f32 {
        let r = rect(x, y, x + self.canvas.measure(label, Font::Small) + 22., y + 26.);
        let look = &self.look;
        let held = self.held(what, index);
        self.canvas.fill(if held { pressed(r) } else { r }, if on { look.accent } else if held { look.press } else if self.is(what, index) { look.hover } else { look.field }, look.round(13.));
        if !held {
            self.canvas.stroke(r, if on { look.accent_edge } else { look.field_line }, look.round(13.), 1.);
        }
        self.canvas.text_in(label, r, Font::Small, if on { look.on_accent } else { look.text }, Align::Center, false);
        self.add(what, r, index, tip);
        r.r
    }

    // ------------------------------------------------------------ the whole window

    pub fn paint(&mut self) {
        let mut r = RECT::default();
        unsafe { _ = GetClientRect(self.hwnd, &mut r) }
        if r.right <= 0 || r.bottom <= 0 || self.tabs.is_empty() {
            return;
        }
        (self.width, self.height) = (r.right as f32 / self.canvas.scale(), r.bottom as f32 / self.canvas.scale());
        let now = std::time::Instant::now();
        let passed = if self.moving.get() { (now - self.painted).as_secs_f32().min(0.05) } else { 0.016 };
        self.step.set(passed);
        // The preview pane slides in and out, and the files make room as it comes.
        self.painted = now;
        self.moving.set(false);
        self.fold_up();
        let pane = self.preview && self.width >= PANE_FROM;
        let open = if pane { 1. } else { 0. };
        self.glide(SLIDE_PANE, open, open, if pane { self.look.open } else { self.look.close });
        self.frame += 1;
        self.tidy_pick();
        self.canvas.mirror(arabic(), self.width);
        let ground = self.ground();
        if !self.canvas.begin(ground) {
            return;
        }
        if self.warming {
            self.warming = false;
            self.canvas.warm_up(self.sheet_place(), self.look.panel_radius, self.look.clear);
        }
        if self.look.aurora > 0. {
            self.canvas.aurora(self.width, self.height, self.look.accent, self.look.dark, self.look.aurora);
        }
        if self.look.grain > 0. {
            self.canvas.grain(rect(0., 0., self.width, self.height), self.look.grain);
        }
        if self.look.grid.a > 0. {
            self.canvas.grid(rect(0., TITLE, self.width, self.height), 16., self.look.grid);
        }
        if self.canvas.lost.take() {
            *self.wheel.borrow_mut() = None;
            self.littles.borrow_mut().clear();
            *self.pdf.borrow_mut() = Default::default();
            self.pictures.clear();
        }
        self.zones.borrow_mut().clear();
        self.wanted.borrow_mut().clear();

        let g = self.grid(self.tab());
        self.hold_top(&g);
        let most = (g.all - g.seen()).max(0.);
        let mut moving = false;
        let t = self.tab_mut();
        t.scroll_to = t.scroll_to.clamp(0., most);
        let left = t.scroll_to - t.scroll;
        if left.abs() < 0.5 {
            t.scroll = t.scroll_to;
        } else {
            t.scroll += left * (1. - (-passed * 22.).exp());
            moving = true;
        }
        t.scroll = t.scroll.clamp(0., most);
        if moving {
            self.moving.set(true);
        }
        self.flow_on(&g);
        // What the mouse is over lights up over a few frames, and what it left fades a little slower.
        if self.frame % 120 == 1 {
            self.lively = crate::rules::animations();
        }
        {
            let mut glow = self.glow.borrow_mut();
            let key = (self.hot.hot, self.hot.index);
            if key.0 != Hot::None {
                glow.entry(key).or_insert(0.);
            }
            let mut busy = false;
            glow.retain(|k, v| {
                let to = if *k == key { 1. } else { 0. };
                let step = passed / if to > *v { crate::rules::motion::HOVER } else { crate::rules::motion::HOVER_OUT };
                if (to - *v).abs() <= step {
                    *v = to;
                } else {
                    *v += step * (to - *v).signum();
                    busy = true;
                }
                *v > 0.
            });
            if busy {
                self.moving.set(true);
            }
        }
        if self.looking && (self.tab().drives() || self.tab().focus.is_none()) {
            self.looking = false;
        }

        self.paint_title();
        self.paint_navigation();
        self.paint_tools();
        self.paint_places();
        self.paint_files(&g);
        if self.pane_shown() > 0.01 {
            self.paint_pane();
        }
        self.paint_status();
        if self.bad_name && self.field == Some(Which::Rename) {
            self.paint_bad_name();
        }
        if !self.looking {
            *self.weighed.borrow_mut() = None;
            self.slides.borrow_mut().remove(&SLIDE_LOOK);
        }
        if self.looking {
            // The look at a file grows out of the file and goes back into it, and the rest darkens softly meanwhile.
            // Going is quicker than coming, and either can be turned round halfway.
            use crate::rules::motion::{PANEL, PANEL_OUT};
            let shown = self.slide(SLIDE_LOOK, if self.look_out { 0. } else { 1. }, 0., if self.look_out { PANEL_OUT } else { PANEL });
            if self.look_out && shown < 0.03 {
                (self.looking, self.look_out) = (false, false);
                self.slides.borrow_mut().remove(&SLIDE_LOOK);
                self.moving.set(true);
            } else {
                // The picture itself stays solid from the first frame to the last: only the dark behind it comes
                // and goes. Where Windows has movement turned off, the whole fades instead.
                let fade = shown < 1. && !self.lively;
                if fade {
                    self.canvas.veil(rect(0., 0., self.width, self.height), shown);
                }
                self.paint_look(shown);
                if fade {
                    self.canvas.unveil();
                }
            }
        }
        if self.sharing.is_some() {
            self.paint_share();
        }
        if self.asking.is_some() {
            self.paint_ask();
        }
        if self.pick.is_some() {
            self.paint_pick();
        }
        if self.sheet_out && self.slides.borrow().get(&crate::sheet::SLIDE_SHEET).is_none_or(|v| *v < 0.03) {
            (self.sheet, self.sheet_out) = (None, false);
            self.slides.borrow_mut().remove(&crate::sheet::SLIDE_SHEET);
        }
        // The settings hold words in both languages. They come a moment later rather than stop the window, see `letters`.
        let ready = crate::look::letters(self.win());
        if self.sheet.is_some() && ready && !self.looking && self.sharing.is_none() {
            self.paint_sheet();
        }
        self.paint_ring();
        if self.look.lens && self.look.glass && !self.zoomed() {
            self.canvas.rim(rect(0., 0., self.width, self.height), 8., self.look.dark);
        }
        if (self.look.bare || self.look.linux || self.look.kashkool) && !self.zoomed() {
            // These styles have a line of their own around the window.
            self.canvas.stroke(rect(0., 0., self.width, self.height), self.look.panel_line, self.look.round(8.), self.look.edge);
        }
        if !self.canvas.end() || self.canvas.leaving() {
            self.redraw();
        }
        if crate::describe::asked() {
            self.note();
        }
        self.tidy_player();
        self.tidy_layout();

        pictures::want(self.win(), WM_PICTURE, self.wanted.take());
        if self.pictures.len() > 1500 {
            // Forget the ones that have not been on screen for longest.
            let mut ages: Vec<u64> = self.pictures.values().map(|p| p.used.get()).collect();
            let middle = ages.len() / 2;
            let old = (*ages.select_nth_unstable(middle).1).min(self.frame - 1);
            self.pictures.retain(|_, p| p.used.get() > old);
        }
        if self.moving.get() {
            self.redraw();
        }
        crate::flow::note(passed, now.elapsed().as_secs_f32(), self.width, g.columns, self.sized.elapsed().as_secs_f32(), self.moving.get());
    }

    fn paint_title(&self) {
        let (c, look) = (&self.canvas, &self.look);
        self.add(Hot::Drag, rect(0., 0., self.width, TITLE), 0, "");
        let row = self.tab_row();
        let (start, room, each) = (row.start, row.room, row.each);
        if look.title.a > 0. {
            c.fill(rect(0., 0., self.width, TITLE), look.title, 0.);
            if look.kashkool {
                c.fill(rect(0., TITLE - 2., self.width, TITLE), look.panel_line, 0.);
            }
        } else if look.aero {
            // The shine of glass: the upper half is lighter, and ends in a clear line.
            c.fill(rect(0., 0., self.width, TITLE / 2.), rgb(0xFFFFFF, look.gloss * 0.45), 0.);
        }
        // Tabs that are chosen turn over wholly in some styles; in the others the bar below comes up into them.
        let turned = look.linux || look.bare;
        let (quiet, sign) = if look.title.a > 0. { (fade(look.on_title, 0.85), look.on_title) } else { (look.dim, look.text) };
        let mut x = start;
        // A tab in the hand is drawn last, over the others.
        let held = self.tab_at.map(|_| self.current);
        let shown = (row.first..(row.first + row.many).min(self.tabs.len())).filter(|&i| Some(i) != held).chain(held);
        let settling = held.is_some() || ticks() < self.tabs_settle;
        for i in shown {
            let t = &self.tabs[i];
            // A new tab grows out of the edge of the one before it, quickly.
            let grown = self.glide(SLIDE_TAB + t.id, 1., if self.frame < 3 { 1. } else { 0. }, crate::rules::motion::SMALL);
            if settling {
                let place = start + (i - row.first) as f32 * each;
                x = match self.tab_at.filter(|_| Some(i) == held) {
                    Some(at) => {
                        self.put_slide(SLIDE_PLACE + t.id, at);
                        at
                    }
                    None => self.glide(SLIDE_PLACE + t.id, place, place, crate::rules::motion::SMALL),
                };
            }
            let r = rect(x, 8., (x + each * grown).min(start + room), TITLE);
            let growing = grown < 1.;
            if growing {
                c.push(r);
            }
            let on = i == self.current;
            let over = self.is(Hot::Tab, i) || self.is(Hot::TabClose, i);
            c.push(r);
            if turned {
                c.fill(r.inset(2., 3.), if on { look.selected } else { look.film }, look.radius);
                if over && !on {
                    c.fill(r.inset(2., 3.), look.hover, look.radius);
                }
            } else if on && look.frost {
                c.fill(r.inset(2., 2.), look.selected, look.radius);
            } else if on && look.aero {
                let tab = rect(r.l, r.t, r.r, r.b + look.panel_radius);
                c.fill(tab, look.bar, look.panel_radius);
                c.fill(rect(tab.l, tab.t, tab.r, (r.t + r.b) / 2.), rgb(0xFFFFFF, look.gloss * 0.5), look.panel_radius);
                c.stroke(tab, look.panel_line, look.panel_radius, 1.);
            } else if on {
                let tab = rect(r.l, r.t, r.r, r.b + look.panel_radius + 2.);
                c.fill(tab, look.bar, look.panel_radius);
                if look.kashkool {
                    c.stroke(tab, look.panel_line, 0., look.edge);
                }
            } else if over {
                c.fill(r.inset(2., 2.), look.hover, look.radius + look.round(2.));
            }
            c.pop();
            let ink = if on && turned { look.on_selected } else if on { look.text } else { quiet };
            if !settling && !on && i + 1 != self.current && !over && i + 1 < self.tabs.len() && !turned {
                c.line(dot(r.r, 18.), dot(r.r, 32.), look.split, 1.);
            }
            self.draw_place(&t.path, rect(x + 10., 17., x + 26., 33.), false);
            let title = if t.query.is_empty() { self.title_of(&t.path) } else { trf("Search: {}", &[&t.query]) };
            c.text(&look.titled(&title), rect(x + 34., 8., r.r - 34., TITLE), Font::Small, ink);
            self.add(Hot::Tab, r, i, "");
            let close = rect(r.r - 30., 13., r.r - 6., 37.);
            if self.is(Hot::TabClose, i) {
                c.fill(close, look.hover, look.radius);
            }
            if on || over || each >= 150. {
                c.icon(glyph::CLOSE, close, 10., if on || over { ink } else { fade(ink, 0.6) });
                self.add(Hot::TabClose, close, i, tr("Close tab (Ctrl+W)"));
            }
            if growing {
                c.pop();
            }
            x = r.r;
        }
        let x = if settling { start + row.many.min(self.tabs.len() - row.first) as f32 * each } else { x };
        if let Some(slot) = self.tab_slot {
            // A tab of another window would go in here.
            let at = (start + slot.saturating_sub(row.first) as f32 * each).clamp(start + 1.5, start + room);
            c.fill(rect(at - 1.5, 12., at + 1.5, 38.), look.accent, 1.5);
        }
        let add = self.width >= 300.;
        if add {
            self.button(Hot::TabAdd, glyph::ADD, rect(x + 6., 10., x + 36., 40.), tr("New tab (Ctrl+T)"), true, false);
        }
        if add && look.title.a > 0. {
            c.icon(glyph::ADD, rect(x + 6., 10., x + 36., 40.), 16., look.on_title);
        }

        // The three window buttons are drawn here, but answer as the ones of Windows do, snap layouts included.
        if look.mac {
            let any = [Hot::Minimize, Hot::Maximize, Hot::Close].contains(&self.hot.hot);
            for (i, (what, color, sign)) in [(Hot::Minimize, 0xF4BE4F, glyph::MINIMIZE), (Hot::Maximize, 0x61C554, glyph::ADD), (Hot::Close, 0xEC6A5E, glyph::CLOSE)].into_iter().enumerate() {
                // On the right and in the order of Windows, close in the corner, where the hand looks for them.
                let x = self.width - 22. - (2 - i) as f32 * 21.;
                c.circle(dot(x, 21.), 6.5, if self.active || any { rgb(color, 1.) } else { look.press });
                if !self.active && !any {
                    c.circle(dot(x, 21.), 6.5, look.line);
                }
                if any {
                    c.icon(sign, rect(x - 7., 14., x + 7., 28.), 7., rgb(0, 0.6));
                }
                self.add(what, rect(x - 10.5, 8., x + 10.5, 34.), 0, "");
            }
            return;
        }
        let size = if self.zoomed() { glyph::RESTORE } else { glyph::MAXIMIZE };
        let (wide, many) = self.caption();
        for (i, (what, sign_of)) in [(Hot::Minimize, glyph::MINIMIZE), (Hot::Maximize, size), (Hot::Close, glyph::CLOSE_WINDOW)].into_iter().filter(|b| many == 3 || b.0 != Hot::Maximize).enumerate() {
            let r = rect(self.width - (many - i) as f32 * wide, 0., self.width - (many - 1 - i) as f32 * wide, 34.);
            let over = self.hot.hot == what;
            let red = over && what == Hot::Close;
            if look.aero && what == Hot::Close {
                // The red button of that Windows, with the shine on its upper half.
                let r = rect(r.l + 2., 0., r.r - 4., 22.);
                c.fill(rect(r.l, r.t - 6., r.r, r.b), rgb(if over { 0xE04343 } else { 0xC75050 }, if self.active || over { 1. } else { 0.5 }), 4.);
                c.fill(rect(r.l, r.t, r.r, r.t + 10.), rgb(0xFFFFFF, 0.28), 0.);
                c.icon(sign_of, r, 10., rgb(0xFFFFFF, 1.));
                self.add(what, rect(r.l, 0., self.width, 34.), 0, "");
                continue;
            }
            if over {
                c.fill(r, if red { rgb(0xC42B1C, 1.) } else { look.hover }, 0.);
            }
            c.icon(sign_of, r, 10., if red { rgb(0xFFFFFF, 1.) } else if self.active { sign } else { fade(sign, 0.55) });
            self.add(what, r, 0, "");
        }
    }

    pub(crate) fn text_box(&self, r: Rect, on: bool, over: bool) {
        let (c, look) = (&self.canvas, &self.look);
        c.fill(r, if on { look.card } else if over { look.hover } else { look.field }, look.radius);
        if look.mac && on {
            c.stroke(r, look.accent, look.radius, 2.);
            return;
        }
        c.stroke(r, look.field_line, look.radius, 1.);
        if on {
            c.push(rect(r.l, r.b - 2., r.r, r.b));
            c.fill(r, look.accent, look.radius);
            c.pop();
        }
    }

    fn paint_navigation(&self) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let y = TITLE + 8.;
        if look.bare {
            c.fill(rect(6., TITLE + 2., self.width - 6., TITLE + NAV - 2.), look.film, look.radius);
            if self.top() > TITLE + NAV + 8. {
                c.fill(rect(6., TITLE + NAV + 1., self.width - 6., self.top() - 4.), look.film, look.radius);
            }
        } else {
            c.fill(rect(0., TITLE, self.width, TITLE + NAV), look.bar, 0.);
        }
        if look.kashkool {
            c.fill(rect(0., TITLE + NAV, self.width, self.top()), look.bar, 0.);
        }
        if look.gloss > 0. {
            // The shine of glass: lighter in the upper half, with a bright edge on top.
            c.fill(rect(0., TITLE, self.width, TITLE + NAV / 2.), rgb(0xFFFFFF, look.gloss * 0.5), 0.);
            c.fill(rect(0., TITLE, self.width, TITLE + 1.), rgb(0xFFFFFF, look.gloss), 0.);
        }
        if !look.bare {
            c.line(dot(0., TITLE + NAV - 0.5), dot(self.width, TITLE + NAV - 0.5), look.split, 1.);
        }
        let mut x = 8.;
        let mut next = || {
            x += 38.;
            rect(x - 38., y, x - 2., y + BUTTON)
        };
        // In a small window the way back stays longest. The folders above are in the bar, and F5 and the keys go on.
        let wide = self.width;
        if wide < HIDE_FROM {
            self.button(Hot::Places, 0xE700, next(), tr("Folders and disks"), true, false);
        }
        self.button(Hot::Back, glyph::BACK, next(), tr("Back (Alt+Left)"), !t.back.is_empty(), false);
        if wide >= 400. {
            self.button(Hot::Forward, glyph::FORWARD, next(), tr("Forward (Alt+Right)"), !t.next.is_empty(), false);
        }
        if wide >= 260. {
            self.button(Hot::Up, glyph::UP, next(), tr("Up one level (Alt+Up)"), !t.path.is_empty(), false);
        }
        if wide >= 460. {
            self.button(Hot::Refresh, glyph::REFRESH, next(), tr("Refresh (F5)"), true, false);
        }

        // The search is a sign there, and takes the place of the bar while there is something in it.
        let sign = wide < 480.;
        let instead = sign && (self.field == Some(Which::Search) || !self.search.is_empty());
        let mut end = wide - 10.;
        if sign && self.fold.get().tools > 0.5 && wide >= 300. {
            self.button(Hot::More, glyph::MORE, rect(end - 36., y, end, y + BUTTON), tr("More"), true, false);
            end -= 38.;
        }
        let search = if sign { 36. } else { (wide * 0.24).clamp(150., 320.) };
        let find = if instead { rect(x + 6., y, end, y + BUTTON) } else { rect(end - search, y, end, y + BUTTON) };
        if !instead {
            self.paint_way(rect(x + 6., y, find.l - if sign { 4. } else { 10. }, y + BUTTON));
        }
        if sign && !instead {
            return self.button(Hot::Search, glyph::SEARCH, find, tr("Search (Ctrl+F)"), true, false);
        }
        let searching = self.field == Some(Which::Search);
        self.text_box(find, searching, self.hot.hot == Hot::Search);
        self.add(Hot::Search, find, 0, "");
        let hint = if t.path.is_empty() || t.whole { tr("Search this PC").into() } else { trf("Search {}", &[&self.title_of(&t.path)]) };
        self.search.draw(c, look, rect(find.l + 12., find.t + 1., find.r - 34., find.b - 1.), searching && self.active, &hint);
        let right = rect(find.r - 32., find.t + 3., find.r - 4., find.b - 3.);
        if self.search.is_empty() {
            c.icon(glyph::SEARCH, right, 14., look.dim);
        } else {
            self.button(Hot::SearchClear, glyph::CLOSE, right, tr("Clear (Esc)"), true, false);
        }
    }

    /// The bar with the folder one is in and those above it, or the address while it is typed.
    fn paint_way(&self, bar: Rect) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let editing = self.field == Some(Which::Address);
        self.text_box(bar, editing, self.hot.hot == Hot::Address);
        self.add(Hot::Address, bar, 0, "");
        if editing {
            self.address.draw(c, look, bar.inset(12., 1.), self.active, "");
        } else {
            let mut parts: Vec<(String, String, f32)> = Vec::new();
            let mut p = t.path.as_str();
            loop {
                let name = self.title_of(p);
                let w = (c.measure(&name, Font::Body) + 14.).min(260.) + 18.;
                parts.insert(0, (name, p.into(), w));
                if p.is_empty() {
                    break;
                }
                p = parent(p);
            }
            let mut all: f32 = parts.iter().map(|p| p.2).sum();
            let mut first = 0;
            let spare = if bar.w() < 200. { 16. } else { 40. };
            while first + 1 < parts.len() && all > bar.w() - spare {
                all -= parts[first].2; // the nearest folders matter most
                first += 1;
            }
            let mut at = bar.l + 6.;
            if first > 0 && bar.w() >= 120. {
                c.text_in("\u{2026}", rect(at, bar.t, at + 20., bar.b), Font::Body, look.dim, Align::Center, false);
                at += 20.;
            }
            let mut crumbs = self.crumbs.borrow_mut();
            crumbs.clear();
            let last = parts.len() - 1;
            for (i, (name, path, w)) in parts.into_iter().enumerate().skip(first) {
                let r = rect(at, bar.t + 3., (at + w - 18.).min(bar.r - 6.), bar.b - 3.);
                let index = crumbs.len();
                let drop = self.is_drop(&path);
                if drop || self.is(Hot::Crumb, index) {
                    c.fill(r, if drop { look.selected } else { look.hover }, look.radius);
                }
                c.text(&name, r.inset(7., 0.), Font::Body, if i == last { look.text } else { look.dim });
                self.add(Hot::Crumb, r, index, "");
                crumbs.push(path);
                at = r.r;
                if i != last {
                    c.icon(glyph::CHEVRON_RIGHT, rect(at, bar.t, at + 18., bar.b), 8., look.faint);
                }
                at += 18.;
            }
        }
    }

    fn paint_tools(&self) {
        let folded = self.fold.get().tools;
        if folded > 0.98 {
            return;
        }
        // Folding away, they slide up under the bar above.
        self.canvas.push(rect(0., TITLE + NAV, self.width, self.top()));
        self.paint_tools_at(TITLE + NAV + 6. - TOOLS * folded);
        self.canvas.pop();
    }

    fn paint_tools_at(&self, y: f32) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let out = beyond(&t.path); // a server, a phone: all but cutting works there
        let fixed = t.packed && !out || crate::net::is(&t.path); // a ZIP: files can only be copied out of it
        let here = !t.path.is_empty() && !t.everywhere() && !fixed;
        let some = !t.drives() && t.items.iter().any(|i| i.selected);
        let mut x = 8.;
        // What is always at the other end comes first, then as much of the rest as there is room for.
        let mut limit = self.width - 10.;
        if self.width >= PANE_FROM {
            self.button(Hot::Preview, glyph::PANE, rect(limit - 36., y, limit, y + BUTTON), tr("Preview (Alt+P)"), true, self.preview);
            limit -= 40.;
        }
        if self.width >= 300. {
            self.button(Hot::Gear, glyph::SETTINGS, rect(limit - 36., y, limit, y + BUTTON), tr("Settings"), true, self.sheet.is_some() && !self.sheet_out);
            limit -= 40.;
        }
        // In a small window the words go and the signs stay, so that nothing runs into the buttons on the other side.
        let narrow = self.width < 560. + c.measure(tr("New folder"), Font::Body) + c.measure(tr("Sort"), Font::Body) + c.measure(tr("View"), Font::Body);
        // In a very small one the signs go too, those last that are used most. All of them are in the menus of files and folders.
        let mut kept = vec![Hot::Copy, Hot::Paste, Hot::Delete, Hot::View, Hot::Sort, Hot::Cut, Hot::Rename];
        if here && t.query.is_empty() {
            kept.insert(0, Hot::New);
        }
        kept.truncate((((limit - x - 36. - 24.) / 40.).max(0.)) as usize);
        let ways = |x: &mut f32| {
            for (what, sign, word) in [(Hot::Sort, glyph::SORT, tr("Sort")), (Hot::View, glyph::GRID, tr("View"))] {
                if !narrow {
                    self.label_button(what, sign, word, x, y, "", true);
                } else if t.bin() && *x + 76. < limit || !t.bin() && kept.contains(&what) {
                    self.button(what, sign, rect(*x, y, *x + 36., y + BUTTON), word, true, false);
                    *x += 40.;
                }
            }
        };
        let split = |x: &mut f32| {
            c.line(dot(*x + 4., y + 6.), dot(*x + 4., y + 26.), look.split, 1.);
            *x += 12.;
        };
        if t.bin() {
            // The Recycle Bin has its own two: back to where it was, and away for good.
            let full = !t.items.is_empty();
            for (what, sign, word, tip) in [(Hot::BinRestore, glyph::BACK, if some { tr("Restore") } else { tr("Restore all") }, tr("Put back where it was")), (Hot::BinEmpty, glyph::DELETE, tr("Empty the Recycle Bin…"), tr("Delete everything in it for good"))] {
                if full && narrow {
                    self.button(what, sign, rect(x, y, x + 36., y + BUTTON), word, true, false);
                    x += 40.;
                } else if full {
                    self.label_button(what, sign, word, &mut x, y, tip, false);
                }
            }
            if full {
                split(&mut x);
            }
            ways(&mut x);
        } else if !t.drives() {
            if narrow && kept.contains(&Hot::New) {
                self.button(Hot::New, glyph::ADD, rect(x, y, x + 36., y + BUTTON), tr("New folder (Ctrl+Shift+N)"), true, false);
                x += 40.;
                split(&mut x);
            } else if !narrow && here && t.query.is_empty() {
                self.label_button(Hot::New, glyph::ADD, tr("New folder"), &mut x, y, tr("New folder (Ctrl+Shift+N)"), false);
                split(&mut x);
            }
            for (what, sign, tip, on) in [
                (Hot::Cut, glyph::CUT, tr("Cut (Ctrl+X)"), some && !fixed && !out),
                (Hot::Copy, glyph::COPY, tr("Copy (Ctrl+C)"), some),
                (Hot::Paste, glyph::PASTE, tr("Paste (Ctrl+V)"), here && t.query.is_empty() && shell::clipboard_has_files()),
                (Hot::Rename, glyph::RENAME, tr("Rename (F2)"), some && !fixed),
                (Hot::Delete, glyph::DELETE, if out { tr("Delete for good…") } else { tr("Move to the Recycle Bin (Delete)") }, some && !fixed),
            ] {
                if narrow && !kept.contains(&what) {
                    continue;
                }
                self.button(what, sign, rect(x, y, x + 36., y + BUTTON), tip, on, false);
                x += 40.;
            }
            if !narrow || kept.contains(&Hot::View) {
                split(&mut x);
            }
            ways(&mut x);
            // Fonts and installers can be installed right here.
            if self.can_install() {
                if narrow && x + 88. < limit {
                    self.button(Hot::Install, glyph::INSTALL, rect(x, y, x + 36., y + BUTTON), tr("Install"), true, false);
                    x += 40.;
                } else if !narrow {
                    split(&mut x);
                    self.label_button(Hot::Install, glyph::INSTALL, tr("Install"), &mut x, y, "", false);
                }
            }
        }
        // Each linked tool has its own button, with its own icon where it has a program.
        let small = self.width < RAIL_FROM;
        if !t.drives() && !self.tools.is_empty() && x + 88. < limit {
            split(&mut x);
        }
        for (i, tool) in self.tools.iter().enumerate() {
            let text = c.measure(&tool.name, Font::Body);
            let r = rect(x, y, x + if small { 36. } else { 34. + text + 24. }, y + BUTTON);
            if r.r > limit - if small { 40. } else { 54. } {
                break;
            }
            if self.is(Hot::Tool, i) {
                c.fill(if self.held(Hot::Tool, i) { pressed(r) } else { r }, if self.pressed_zone.hot == Hot::Tool && self.pressed_zone.index == i { look.press } else { look.hover }, look.radius);
            }
            self.draw_tool(tool, rect(x + 4., y, x + 32., y + BUTTON));
            if !small {
                c.text(&tool.name, rect(x + 34., y, x + 36. + text, y + BUTTON), Font::Body, look.text);
                c.icon(glyph::CHEVRON_DOWN, rect(r.r - 24., y, r.r - 4., y + BUTTON), 9., look.dim);
            }
            self.add(Hot::Tool, r, i, "");
            x = r.r + 4.;
        }
        if self.tools.is_empty() && !small {
            self.label_button(Hot::Tools, glyph::TOOLS, tr("Tools"), &mut x, y, tr("Snipt, Typt, Dockt, Kashkool and others"), true);
        } else if self.tools.is_empty() && x + 80. < limit {
            self.button(Hot::Tools, glyph::TOOLS, rect(x, y, x + 36., y + BUTTON), tr("Tools"), true, false);
            x += 40.;
        }
        self.button(Hot::More, glyph::MORE, rect(x, y, x + 36., y + BUTTON), tr("More"), true, false);
        x += 46.;
        if !t.query.is_empty() && !t.path.is_empty() {
            for (i, (word, on, tip)) in [(tr("This folder"), !t.whole, tr("Search only below this folder")), (tr("Whole PC"), t.whole, tr("Search every disk (Ctrl+Shift+F)"))].into_iter().enumerate() {
                if x + c.measure(word, Font::Small) + 22. < limit {
                    x = self.pill(Hot::Scope, i, word, x, y + 3., on, tip) + 6.;
                }
            }
        }
    }

    fn is_drop(&self, path: &str) -> bool {
        self.dropping && !path.is_empty() && self.drop_on.as_ref().is_some_and(|d| same_path(d, path))
    }

    fn paint_places(&self) {
        let (c, look) = (&self.canvas, &self.look);
        let (wide, top, folded) = (self.side(), self.top(), self.fold.get().side);
        if folded > 1.98 {
            self.place_rows.borrow_mut().clear();
            return;
        }
        let bottom = self.height - self.foot() - self.pick_tall();
        if look.mac {
            c.fill(rect(8., top, wide - 2., bottom), look.side, look.panel_radius);
            c.stroke(rect(8., top, wide - 2., bottom), look.panel_line, look.panel_radius, 1.);
        } else if look.side.a > 0. {
            let side = rect(if look.kashkool { 8. } else { 6. }, top, wide, bottom);
            c.fill(side, look.side, look.round(4.));
            c.stroke(side, look.panel_line, look.round(4.), look.edge);
        }
        c.push(rect(0., top, wide, bottom));
        let left = if look.mac { 14. } else { 8. };
        let begins = top + if look.mac { 8. } else { 4. };
        // With many disks, tags or pins there are more rows than room: they scroll.
        let all: f32 = self.places.iter().map(|p| if p.line { 17. } else { look.place }).sum();
        let most = (begins + all + 4. - bottom).max(0.);
        self.side_most.set(most);
        self.side_to.set(self.side_to.get().clamp(0., most));
        let to = self.side_to.get();
        let scrolled = self.glide(SLIDE_SIDE, to, to, 0.12).min(most).round();
        let mut y = begins - scrolled;
        let mut rows = Vec::new();
        let mut mark = None;
        // The mark of the place one is in slides to its new row: quick at first, soft at the end.
        let (right, tall) = (wide - if look.mac { 8. } else { 4. }, look.place - 2.);
        let mut target = None;
        let mut walk = begins; // as if nothing were scrolled, so that the mark goes along with its row
        for p in &self.places {
            if p.line {
                walk += 17.;
                continue;
            }
            if same_path(&p.path, &self.tab().path) && !self.tab().everywhere() {
                target = Some(walk);
                break;
            }
            walk += look.place;
        }
        let at = match (target, self.marker.get()) {
            (Some(to), was) if was.is_finite() && (to - was).abs() > 0.5 && self.lively => {
                let now = was + (to - was) * (1. - (-self.step.get() * 30.).exp());
                self.marker.set(now);
                self.moving.set(true);
                Some(now)
            }
            (Some(to), _) => {
                self.marker.set(to);
                Some(to)
            }
            (None, _) => {
                self.marker.set(f32::NAN);
                None
            }
        };
        let at = at.map(|at| at - scrolled);
        if let Some(at) = at {
            let m = rect(left, at, right, at + tall);
            // On glass the place one is in is a quiet grey, as a chosen file is: nothing bright, no colour.
            c.fill(m, look.selected, look.radius);
            if look.mark {
                c.fill(rect(8., at + tall / 2. - 8., 11., at + tall / 2. + 8.), look.accent, 1.5);
            }
        }
        // The words under the mark take its own ink as it passes.
        let under = |middle: f32| at.is_some_and(|at| middle > at && middle < at + tall);
        for (i, p) in self.places.iter().enumerate() {
            if self.slot == Some(i) {
                mark = Some(y);
            }
            if p.line {
                c.line(dot(left + 8., y + 8.), dot(wide - 12., y + 8.), look.split, 1.);
                y += 17.;
                continue;
            }
            let r = rect(left, y, wide - if look.mac { 8. } else { 4. }, y + look.place - 2.);
            if r.b <= top || r.t >= bottom {
                y += look.place;
                continue;
            }
            let middle = (r.t + r.b) / 2.;
            let on = same_path(&p.path, &self.tab().path) && !self.tab().everywhere();
            let pill = under(middle);
            if look.film.a > 0. && !pill {
                c.fill(r, look.film, look.radius);
            }
            if self.is_drop(&p.path) {
                c.fill(r, look.selected, look.radius);
            } else if !on {
                let warm = self.warm(Hot::Place, i);
                if warm > 0. {
                    c.fill(r, alpha(look.hover, look.hover.a * warm), look.radius);
                }
            }
            // Alone, the sign stands in the middle.
            let at_sign = (left + 12.).min((left + r.r) / 2. - 8.);
            match p.tag {
                Some(tag) => c.fill(rect(at_sign + 3., middle - 5., at_sign + 13., middle + 5.), rgb(crate::look::TAGS[tag].1, 1.), 5.),
                // Windows hands out a blank sheet for OneDrive's folder: it gets a cloud, in OneDrive's blue.
                None if p.quick && !p.pinned && p.name == "OneDrive" => c.icon(0xE753, rect(at_sign - 1., middle - 9., at_sign + 17., middle + 9.), 15., rgb(0x2B88D8, 1.)),
                None => self.draw_place(&p.path, rect(at_sign, middle - 8., at_sign + 16., middle + 8.), pill || self.is_drop(&p.path)),
            }
            let words = 1. - (folded * 1.6).min(1.);
            if words > 0. {
                c.text(&p.name, rect(left + 38., y, r.r - if p.pinned { 26. } else { 8. }, r.b), Font::Body, fade(look.ink(pill), words));
            }
            if p.pinned && words >= 1. {
                c.icon(glyph::PIN, rect(r.r - 24., y, r.r - 6., r.b), 10., if pill { fade(look.on_selected, 0.7) } else { look.faint });
            }
            self.add(Hot::Place, rect(r.l, r.t.max(top), r.r, r.b.min(bottom)), i, "");
            rows.push((i, r.t, r.b));
            y += look.place;
        }
        if let Some(y) = mark {
            // Where the folder that is held would land.
            c.fill(rect(left + 4., y - 2., wide - 10., y), look.accent, 1.);
            c.circle(dot(left + 4., y - 1.), 3., look.accent);
        }
        *self.place_rows.borrow_mut() = rows;
        if most > 0. {
            let (room, seen) = (bottom - top - 16., bottom - top);
            let size = (room * seen / (seen + most)).max(24.);
            let from = top + 8. + (room - size) * scrolled / most;
            c.fill(rect(wide - 4., from, wide - 2., from + size), look.faint, 1.);
        }
        c.pop();
        if folded < 0.01 {
            self.add(Hot::PlaceEdge, rect(wide - 2., top, wide + 6., bottom), 0, "");
        }
    }

    // ------------------------------------------------------------ the files

    /// The sheet the files or a preview lie on.
    fn sheet_of(&self, r: Rect) {
        let (c, look) = (&self.canvas, &self.look);
        if look.kashkool {
            // A hard shadow, set off to one side.
            c.fill(rect(r.l + 5., r.t + 5., r.r + 5., r.b + 5.), look.panel_line, 0.);
        }
        c.fill(r, look.panel, look.panel_radius);
        if look.grid.a > 0. {
            c.push(r);
            c.grid(r, 16., look.grid);
            c.pop();
        }
        c.stroke(r, look.panel_line, look.panel_radius, look.edge);
    }

    fn paint_files(&self, g: &Grid) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let panel = rect(g.area.l - g.beside, self.top(), g.area.r, g.area.b);
        self.sheet_of(panel);
        self.add(Hot::List, panel, usize::MAX, "");
        self.paint_above(g, panel);
        if self.is_drop(&t.path) {
            c.stroke(panel, look.accent, look.panel_radius, 2.);
        }
        let x = g.edges();
        if g.titled {
            let (y, ends) = (panel.t, panel.t + HEADER);
            c.push(rect(panel.l, y, panel.r, ends));
            if look.film.a > 0. {
                c.fill(rect(panel.l + 6., y + 4., panel.r - 6., ends - 1.), look.film, look.radius);
            }
            for (i, name) in [tr("Name"), if t.bin() { tr("Date deleted") } else { tr("Date modified") }, tr("Type"), tr("Size")].into_iter().enumerate() {
                let r = rect(x[i], y + 3., x[i + 1], ends - 3.);
                // A computer and what it shares have no date and no size.
                if r.w() < 10. || (i % 2 == 1 && crate::net::is(&t.path)) {
                    continue;
                }
                if self.is(Hot::Column, i) {
                    c.fill(r, look.hover, look.radius);
                }
                let (inner, align) = if i == 3 { (r.r - 10., Align::Right) } else { (r.r - 22., Align::Left) };
                c.text_in(name, rect(r.l + if i > 0 { 8. } else { 36. }, r.t, inner, r.b), Font::Small, look.dim, align, false);
                if t.view.sort as usize == i && (t.query.is_empty() || (t.view.sort, t.view.down) != (Sort::Name, false)) {
                    let m = (r.l + r.r) / 2.;
                    c.icon(if t.view.down { glyph::CHEVRON_DOWN } else { glyph::CHEVRON_UP }, rect(m - 8., y + 1., m + 8., y + 9.), 7., look.dim);
                }
                self.add(Hot::Column, r, i, "");
            }
            for i in 1..4 {
                if x[i + 1] - x[i] >= 10. {
                    c.line(dot(x[i], y + 9.), dot(x[i], ends - 9.), look.split, 1.);
                    self.add(Hot::ColumnEdge, rect(x[i] - 4., y, x[i] + 4., ends), i - 1, "");
                }
            }
            c.pop();
            c.line(dot(panel.l + 1., ends - 0.5), dot(panel.r - 1., ends - 0.5), look.split, 1.);
        }

        if g.gallery {
            self.paint_stage(rect(panel.l, panel.t, panel.r, g.area.t));
        }
        c.push(g.area.inset(1., 1.));
        // The files of a folder just opened come in softly, quick at first: over in an eighth of a second.
        let age = ticks().wrapping_sub(t.arrived) as f32 / 130.;
        let veiled = age < 1.;
        if veiled {
            c.veil(g.area, 1. - (1. - age).powi(3));
            self.moving.set(true);
        }
        let count = t.items.len();
        let (first, last) = g.range(t);
        // The title of each group: its words, how many, and a thin line to the edge.
        for (k, (down, title, many)) in g.heads(t).into_iter().enumerate() {
            let y = self.flowing(count + k, rect(0., g.area.t + g.top + down - t.scroll, 0., 0.)).t;
            if y + GROUP_HEAD < g.area.t || y > g.area.b {
                continue;
            }
            let l = g.area.l + g.left + 8.;
            let wide = c.measure(&title, Font::Strong);
            let row = rect(l, y + 6., g.area.r - 16., y + GROUP_HEAD);
            c.text_in(&title, rect(l, row.t, l + wide, row.b), Font::Strong, look.text, Align::Left, false);
            let number = many.to_string();
            let count_wide = c.measure(&number, Font::Small);
            c.text_in(&number, rect(l + wide + 8., row.t, l + wide + 8. + count_wide, row.b), Font::Small, look.dim, Align::Left, false);
            let from = l + wide + count_wide + 20.;
            if from < row.r {
                c.line(dot(from, (row.t + row.b) / 2. + 0.5), dot(row.r, (row.t + row.b) / 2. + 0.5), look.split, 1.);
            }
        }
        let extensions = app().settings.extensions;
        // Those put by hand are drawn last, above the rows, wherever they are.
        let placed = if g.free { crate::spots::of(&t.path) } else { Default::default() };
        let loose: Vec<usize> = if g.free && !placed.is_empty() { (0..count).filter(|&i| placed.contains_key(&t.items[i].name)).collect() } else { Vec::new() };
        for i in self.in_order(first, last).into_iter().filter(|i| !loose.contains(i)).chain(loose.iter().copied()) {
            let r = self.flowing(i, g.place(t, i));
            if r.b < g.area.t || r.t > g.area.b {
                continue;
            }
            if t.drives() {
                self.paint_drive(i, r);
            } else if g.details {
                self.paint_row(i, r, &x, extensions);
            } else if g.compact {
                self.paint_row(i, rect(r.l + 1., r.t, r.r - 1., r.b), &[r.l, r.r - 1., r.r - 1., r.r - 1., r.r - 1.], extensions);
            } else {
                self.paint_tile(i, r, g.icon, extensions);
            }
        }

        let message = if t.error != 0 {
            folder_error(t.error)
        } else if count > 0 || t.drives() {
            String::new()
        } else if t.loading {
            if ticks() - t.asked > 250 { if crate::net::root(&t.path) { tr("Looking for computers\u{2026}") } else if t.query.is_empty() { tr("Opening\u{2026}") } else { tr("Searching\u{2026}") }.into() } else { String::new() }
        } else if crate::net::root(&t.path) {
            tr("No computers found. Type \\\\name in the address bar to open one.").into()
        } else if t.query.is_empty() && t.held > 0 {
            self.pick_none()
        } else if t.query.is_empty() {
            tr("This folder is empty").into()
        } else {
            tr("Nothing found").into()
        };
        if !message.is_empty() {
            let top = if g.gallery { g.area.t + 24. } else { g.area.t + 40. };
            c.text_in(&message, rect(g.area.l + 20., top, g.area.r - 20., top + 30.), Font::Body, look.dim, Align::Center, false);
        }

        if self.hold == Hold::Marquee {
            let (m, dx, dy) = (self.marquee, g.area.l - if g.aside { t.scroll } else { 0. }, g.area.t - if g.aside { 0. } else { t.scroll });
            let r = rect(dx + m.l.min(m.r), dy + m.t.min(m.b), dx + m.l.max(m.r), dy + m.t.max(m.b));
            c.fill(r, alpha(look.text, 0.1), 2.);
            c.stroke(r, alpha(look.text, 0.45), 2., 1.);
        }
        if veiled {
            c.unveil();
        }
        c.pop();

        if g.all > g.seen() + 1. {
            let wide = self.hold == Hold::Scroll || self.hot.hot == Hot::Scroll;
            let (start, room, size) = g.thumb();
            let at = start + room * t.scroll / (g.all - g.seen()).max(1.);
            let w = if wide { 6. } else { 2. };
            if g.aside {
                c.fill(rect(at, g.area.b - 4. - w, at + size, g.area.b - 4.), look.faint, w / 2.);
                return self.add(Hot::Scroll, rect(g.area.l, g.area.b - 11., g.area.r, g.area.b), 0, "");
            }
            c.fill(rect(g.area.r - 4. - w, at, g.area.r - 4., at + size), look.faint, w / 2.);
            self.add(Hot::Scroll, rect(g.area.r - 14., g.area.t, g.area.r, g.area.b), 0, "");
        }
    }

    /// Gallery: the file in focus, as large as there is room for, with its name and what it is below.
    fn paint_stage(&self, r: Rect) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let index = t.focus.unwrap_or(0);
        let Some(item) = t.items.get(index).filter(|_| r.h() > 120.) else { return };
        let path = t.path_of(item);
        c.line(dot(r.l + 1., r.b - 0.5), dot(r.r - 1., r.b - 0.5), look.split, 1.);
        self.add(Hot::Stage, r, index, "");
        // The next file comes in softly.
        if *self.stage.borrow() != path {
            *self.stage.borrow_mut() = path.clone();
            self.slides.borrow_mut().insert(SLIDE_STAGE, 0.35);
        }
        let shown = self.slide(SLIDE_STAGE, 1., 1., 0.16);
        let fade = self.lively && shown < 1.;
        if fade {
            c.veil(r, shown);
        }
        c.push(r);
        // While the large look shows a PDF, the pages are left to it, as in the pane at the side.
        let busy = self.looking && !item.folder() && crate::peek::once(&item.name);
        let size = (r.w().max(r.h()).clamp(256., 1600.) / 256.).round() * 256.;
        let dimensions = if busy { String::new() } else { self.paint_peek(&path, item, rect(r.l + 24., r.t + 20., r.r - 24., r.b - 64.), size).0 };
        let mut about = item.kind.to_string();
        for more in [if item.folder() { String::new() } else { size_text(item.size) }, dimensions, date_text(item.modified)] {
            if !more.is_empty() {
                about += &format!("     {more}");
            }
        }
        c.text_in(shown_name(item), rect(r.l + 24., r.b - 54., r.r - 24., r.b - 32.), Font::Strong, look.text, Align::Center, false);
        c.text_in(&about, rect(r.l + 24., r.b - 32., r.r - 24., r.b - 12.), Font::Small, look.dim, Align::Center, false);
        c.pop();
        if fade {
            c.unveil();
        }
    }

    /// Column view: the folders above this one, each in a column of its own, with the way down marked.
    fn paint_above(&self, g: &Grid, panel: Rect) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let mut above = self.above.borrow_mut();
        // The nearest one is the last. "C:\\" has "" above it, which is This PC and is left out.
        let mut wanted: Vec<String> = Vec::new();
        let mut at = t.path.as_str();
        while wanted.len() < g.above {
            let up = parent(at);
            if up.is_empty() || up == at {
                break;
            }
            wanted.insert(0, up.to_string());
            at = up;
        }
        above.retain(|a| wanted.iter().any(|w| *w == a.path));
        let (hidden, extensions) = {
            let a = app();
            (a.settings.hidden, a.settings.extensions)
        };
        for (i, path) in wanted.iter().enumerate() {
            if above.get(i).is_none_or(|a| a.path != *path) {
                let mut items = Vec::new();
                crate::files::read_folder(path, hidden, &mut items);
                crate::files::sort_items(&mut items, Sort::Name, false);
                let at = i.min(above.len());
                above.insert(at, Above { path: path.clone(), items, scroll: -1. });
            }
        }
        above.truncate(wanted.len());
        let row = look.row;
        for (i, a) in above.iter_mut().enumerate() {
            let col = rect(panel.l + i as f32 * BESIDE, panel.t + 1., panel.l + (i + 1) as f32 * BESIDE, panel.b - 1.);
            let down = wanted.get(i + 1).map_or(t.path.as_str(), |p| p.as_str());
            let want = (!crate::device::is(down)).then(|| leaf(down));
            let child = a.items.iter().position(|item| want.is_none_or(|w| alike(&item.name, w)) && same_path(&join(&a.path, &item.name), down));
            let all = a.items.len() as f32 * row + 8.;
            if a.scroll < 0. {
                // First shown: the way down in the middle.
                a.scroll = child.map_or(0., |n| n as f32 * row - col.h() / 2. + row);
            }
            a.scroll = a.scroll.clamp(0., (all - col.h()).max(0.));
            c.push(col);
            let first = (a.scroll / row) as usize;
            let last = (((a.scroll + col.h()) / row) as usize + 1).min(a.items.len());
            for n in first..last {
                let item = &a.items[n];
                let r = rect(col.l + 4., col.t + 4. + n as f32 * row - a.scroll, col.r - 5., col.t + 4. + (n + 1) as f32 * row - a.scroll);
                let index = i << 24 | n;
                if look.film.a > 0. && Some(n) != child {
                    c.fill(r.inset(0., 2.), look.film, look.radius);
                }
                if Some(n) == child {
                    c.fill(r.inset(0., 1.), look.selected, look.radius);
                } else if self.is(Hot::Above, index) {
                    c.fill(r.inset(0., 1.), look.hover, look.radius);
                }
                let middle = (r.t + r.b) / 2.;
                let path = join(&a.path, &item.name);
                self.draw_item(&path, item, rect(r.l + 8., middle - 8., r.l + 24., middle + 8.), 16., false, 1., Some(n) == child);
                c.text(shown(item, extensions), rect(r.l + 32., r.t + 2., r.r - if item.folder() { 18. } else { 6. }, r.b - 2.), Font::Body, if item.folder() { look.ink(Some(n) == child) } else { look.soft_ink(Some(n) == child) });
                if item.folder() {
                    c.icon(glyph::CHEVRON_RIGHT, rect(r.r - 18., r.t, r.r - 4., r.b), 8., look.faint);
                }
                self.add(Hot::Above, r, index, "");
            }
            c.pop();
            c.line(dot(col.r - 0.5, col.t + 6.), dot(col.r - 0.5, col.b - 6.), look.split, 1.);
        }
    }

    fn back(&self, index: usize, item: &Item, path: &str, r: Rect, radius: f32) {
        let (c, look) = (&self.canvas, &self.look);
        let over = self.is(Hot::List, index) && self.hold != Hold::Marquee;
        let chosen = item.selected || (item.folder() && self.is_drop(path));
        if look.film.a > 0. && !chosen {
            c.fill(r, look.film, radius);
        }
        if chosen {
            c.fill(r, if over { look.selected_hover } else { look.selected }, radius);
            if look.aero {
                // The shine of Windows 7, and its thin blue line around what is chosen.
                c.fill(rect(r.l + 1., r.t + 1., r.r - 1., (r.t + r.b) / 2.), rgb(0xFFFFFF, look.gloss * 0.25), radius);
                c.stroke(r, alpha(look.accent, 0.7), radius, 1.);
            }
            if look.mark && matches!(self.tab().view.icons, SMALL | LIST | -1 | 0) {
                let middle = (r.t + r.b) / 2.;
                c.fill(rect(r.l + 1., middle - 8., r.l + 4., middle + 8.), look.accent, 1.5);
            }
        } else if self.hold != Hold::Marquee {
            let warm = self.warm(Hot::List, index);
            if warm > 0. {
                c.fill(r, alpha(look.hover, look.hover.a * warm), radius);
            }
        }
        if Some(index) == self.tab().focus && self.field.is_none() && self.active && (down(VK_CONTROL) || !item.selected) {
            c.stroke(r, look.faint, radius, 1.);
        }
    }

    fn faded(&self, item: &Item, path: &str) -> f32 {
        if item.hidden() || (!self.cut.is_empty() && self.cut.contains(path)) { 0.5 } else { 1. }
    }

    fn paint_rename(&self, r: Rect) {
        let (c, look) = (&self.canvas, &self.look);
        self.rename_box.set(r);
        c.fill(r, look.card, look.radius);
        c.stroke(r, look.accent, look.radius, 1.);
        self.rename.draw(c, look, r.inset(6., 1.), self.active, "");
        self.add(Hot::RenameField, r, 0, "");
    }

    /// Right at the name that is being typed: why a letter was not taken.
    fn paint_bad_name(&self) {
        let (c, look) = (&self.canvas, &self.look);
        let (words, name) = (tr("A name can't contain  \\ / : * ? \" < > |"), self.rename_box.get());
        let area = self.grid(self.tab()).area;
        if name.b < area.t || name.t > area.b {
            return;
        }
        let wide = (c.measure(words, Font::Small) + 24.).min(self.width - 16.);
        let l = name.l.min(self.width - 8. - wide).max(8.);
        let t = if name.b + 38. < self.height { name.b + 6. } else { name.t - 36. };
        let r = rect(l, t, l + wide, t + 30.);
        for i in 1..4 {
            c.fill(r.inset(-(i as f32) * 1.5, -(i as f32) * 1.5), rgb(0, if look.dark { 0.1 } else { 0.04 }), look.radius + i as f32 * 1.5);
        }
        c.fill(r, Color { a: 1., ..look.card }, look.radius);
        c.stroke(r, look.warn, look.radius, 1.);
        c.text_in(words, r.inset(12., 0.), Font::Small, look.text, Align::Center, false);
    }

    fn paint_row(&self, index: usize, r: Rect, x: &[f32; 5], extensions: bool) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let item = &t.items[index];
        let path = t.path_of(item);
        // Every other row a little darker, as the people who like that style know it.
        if look.mac && index % 2 == 1 && !t.compact() {
            c.fill(r, look.stripe, look.radius);
        }
        let place = r.inset(0., (look.gap / 2.).max(if look.linux || look.kashkool { 0. } else { 1. }));
        self.back(index, item, &path, place, look.radius);
        if look.kashkool {
            c.fill(rect(r.l, r.b - 1., r.r, r.b), look.line, 0.);
        }
        let faded = self.faded(item, &path);
        let chosen = item.selected || (item.folder() && self.is_drop(&path));
        let (text, dim) = (fade(look.ink(chosen), faded), fade(look.soft_ink(chosen), faded));
        let middle = (r.t + r.b) / 2.;
        let sign = rect(r.l + 12., middle - 8., r.l + 28., middle + 8.);
        if look.linux {
            // As a terminal lists them: d for a folder, - for a file.
            c.text_in(if item.folder() { "d" } else { "-" }, sign, Font::Body, if chosen { text } else if item.folder() { fade(look.accent_text, faded) } else { fade(look.faint, faded) }, Align::Center, false);
        } else {
            self.draw_item(&path, item, sign, 16., false, faded, chosen);
        }
        if look.kashkool {
            c.stroke(sign.inset(-3., -3.), text, 0., 1.);
        }
        let name = rect(r.l + 36., r.t + 2., x[1], r.b - 2.);
        for i in 0..3 {
            if x[i + 2] - x[i + 1] < 10. {
                continue;
            }
            // Only what shows is made into words.
            let made;
            let cell: &str = match i {
                0 => {
                    made = date_text(item.modified);
                    &made
                }
                1 => &item.kind,
                _ if item.folder() && item.total == 0 => "",
                _ => {
                    made = size_text(item.size);
                    &made
                }
            };
            c.text_in(cell, rect(x[i + 1] + 8., r.t, x[i + 2] - 10., r.b), Font::Small, dim, if i == 2 { Align::Right } else { Align::Left }, false);
        }
        if self.renaming == path && self.field == Some(Which::Rename) {
            return self.paint_rename(rect(name.l - 6., name.t, name.r, name.b));
        }
        let shown = shown(item, extensions);
        let mut line = rect(name.l, name.t, name.r - 8., name.b);
        line.r -= self.tag_dots(&path, line.r, middle);
        if (!t.query.is_empty() || t.bin()) && !item.place.is_empty() && !crate::device::is(&item.place) {
            let w = (c.measure(shown, Font::Body) + 14.).min(line.w() * 0.7);
            c.text(&item.place, rect(line.l + w, line.t, line.r, line.b), Font::Small, if chosen { dim } else { look.faint });
            line.r = line.l + w - 6.;
        }
        c.text(shown, line, Font::Body, text);
    }

    fn paint_tile(&self, index: usize, r: Rect, icon: f32, extensions: bool) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let item = &t.items[index];
        let path = t.path_of(item);
        self.back(index, item, &path, r.inset(2., 2.), look.radius + look.round(2.));
        let faded = self.faded(item, &path);
        let strip = t.gallery();
        let size = if strip { STRIP_ICON } else { icon };
        let r = if strip { rect(r.l, r.t - 6., r.r, r.b) } else { r };
        let x = (r.l + r.r - size) / 2.;
        // The same room above the picture as beside it (12 inside the highlight), and 8 between picture and name.
        self.draw_item(&path, item, rect(x, r.t + 14., x + size, r.t + 14. + size), size, true, faded, item.selected || (item.folder() && self.is_drop(&path)));
        let name = rect(r.l + 8., r.t + size + 22., r.r - 8., r.b - 6.);
        if self.renaming == path && self.field == Some(Which::Rename) {
            return self.paint_rename(rect(r.l + 4., name.t, r.r - 4., name.t + 26.));
        }
        let (shown, color) = (shown(item, extensions), fade(look.ink(item.selected || (item.folder() && self.is_drop(&path))), faded));
        self.tag_dots(&path, r.r - 10., r.t + 14.);
        let wide = c.measure(shown, Font::Small);
        if strip || wide <= name.w() {
            c.text_in(shown, rect(name.l, name.t, name.r, name.t + 18.), Font::Small, color, if wide <= name.w() { Align::Center } else { Align::Left }, false);
        } else {
            c.text_in(shown, name, Font::Small, color, Align::Center, true);
        }
    }

    fn paint_drive(&self, index: usize, r: Rect) {
        let (c, look) = (&self.canvas, &self.look);
        let item = &self.tab().items[index];
        // Under the mouse a disk lifts a little, and its edge takes the accent colour.
        let warm = self.warm(Hot::List, index);
        let r = r.inset(4., 4.);
        let r = rect(r.l, r.t - 2. * warm, r.r, r.b - 2. * warm);
        if warm > 0. && look.radius > 0. {
            c.fill(rect(r.l + 4., r.b - 6., r.r - 4., r.b + 3. * warm), rgb(0, 0.1 * warm), look.panel_radius);
        }
        c.fill(r, if item.selected { look.selected } else if look.field.a > 0. { look.field } else { look.panel }, look.panel_radius);
        if warm > 0. && !item.selected {
            c.fill(r, alpha(look.hover, look.hover.a * warm), look.panel_radius);
        }
        c.stroke(r, look.field_line, look.panel_radius, 1.);
        if warm > 0. {
            c.stroke(r, alpha(look.text, 0.3 * warm), look.panel_radius, 1.);
        }
        let tight = r.w() < 220.;
        self.draw_place(&item.place, if tight { rect(r.l + 10., r.t + 24., r.l + 34., r.t + 48.) } else { rect(r.l + 14., r.t + 18., r.l + 46., r.t + 50.) }, item.selected);
        let (x, right) = if tight { (r.l + 44., r.r - 10.) } else { (r.l + 60., r.r - 14.) };
        c.text(&item.name, rect(x, r.t + 8., right, r.t + 28.), Font::Body, look.ink(item.selected));
        if item.total == 0 {
            return;
        }
        let used = 1. - (item.free as f64 / item.total as f64) as f32;
        c.fill(rect(x, r.t + 33., right, r.t + 37.), look.line, 2.);
        c.fill(rect(x, r.t + 33., x + ((right - x) * used).max(4.), r.t + 37.), if used > 0.92 { look.danger } else if item.selected && look.selected.a > 0.9 { look.on_selected } else { look.accent }, look.round(2.));
        let room = if tight { trf("{} free", &[&size_text(item.free)]) } else { trf("{} free of {}", &[&size_text(item.free), &size_text(item.total)]) };
        c.text(&room, rect(x, r.t + 42., right, r.t + 60.), Font::Small, look.soft_ink(item.selected));
    }

    // ------------------------------------------------------------ preview, status, quick look

    fn paint_pane(&self) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let wide = self.pane_wide();
        let aside = (1. - self.pane_shown()) * (wide + 12.);
        let panel = rect(self.width - 8. - wide + aside, self.top(), self.width - 8. + aside, self.height - self.foot() - self.pick_tall());
        self.sheet_of(panel);
        if look.bare {
            c.fill(panel, look.film, look.panel_radius);
        }
        self.add(Hot::PaneEdge, rect(panel.l - 6., panel.t, panel.l + 3., panel.b), 0, "");
        let r = panel.inset(16., 16.);
        let count = t.chosen();
        let one = t.items.iter().find(|i| i.selected).filter(|_| count == 1 && !t.drives());
        c.push(panel);
        let Some(item) = one else {
            let size: u64 = t.items.iter().filter(|i| i.selected).map(|i| i.size).sum();
            let text = if count > 1 { format!("{}{}", trf("{} selected", &[&count_text(count)]), if size > 0 { format!("{}{}", comma(), size_text(size)) } else { String::new() }) } else if self.pane_wide() < 200. { tr("Preview").into() } else { tr("Select a file to see it here").into() };
            c.text_in(&text, rect(r.l, r.t + 20., r.r, r.t + 50.), Font::Body, look.dim, Align::Center, false);
            c.pop();
            return;
        };
        let path = t.path_of(item);
        let details = app().settings.details;
        // Only the file itself, unless the small "i" asked for more.
        let side = if details { r.w().min((r.h() - 190.).max(80.)) } else { r.h() - 26. };
        // While the large look shows a PDF, the pane behind it leaves the pages to it: the two would otherwise ask
        // for them at two sizes, over and over.
        let busy = self.looking && !item.folder() && crate::peek::once(&item.name);
        let (dimensions, colors) = if busy { Default::default() } else { self.paint_peek(&path, item, rect(r.l, r.t, r.r, r.t + side), 512.) };
        self.info_button(dot(panel.r - 6., panel.b - 6.), details);
        if !details {
            c.pop();
            return;
        }
        let mut y = r.t + side + 14.;
        c.text_in(shown(item, app().settings.extensions), rect(r.l, y, r.r, y + 40.), Font::Strong, look.text, Align::Left, true);
        y += 46.;
        for (name, value) in [(tr("Type"), item.kind.to_string()), (tr("Size"), if item.folder() { String::new() } else { size_text(item.size) }), (tr("Dimensions"), dimensions), (tr("Modified"), date_text(item.modified))] {
            if value.is_empty() {
                continue;
            }
            c.text(name, rect(r.l, y, r.l + 84., y + 24.), Font::Small, look.dim);
            c.text(&value, rect(r.l + 88., y, r.r, y + 24.), Font::Small, look.text);
            y += 24.;
        }
        if !colors.is_empty() {
            c.text(tr("Colours"), rect(r.l, y + 6., r.l + 84., y + 30.), Font::Small, look.dim);
            for (i, &color) in colors.iter().enumerate() {
                let at = dot(r.l + 99. + i as f32 * 28., y + 18.);
                let over = self.is(Hot::Swatch, color as usize);
                c.circle(at, if over { 12. } else { 10.5 }, look.faint);
                c.circle(at, if over { 11. } else { 9.5 }, rgb(color, 1.));
                self.add(Hot::Swatch, rect(at.x - 13., at.y - 13., at.x + 13., at.y + 13.), color as usize, tr("Click to copy this colour"));
            }
        }
        c.pop();
    }

    pub(crate) fn paint_large(&self, path: &str, item: &Item, r: Rect, size: f32) -> (String, Vec<u32>) {
        if item.folder()
            && let Some(color) = self.own_folder(path, path.len() > 3 && item.attributes & (1 | SYSTEM) == 0)
        {
            let side = r.w().min(r.h()).min(200.);
            let (x, y) = ((r.l + r.r - side) / 2., (r.t + r.b - side) / 2.);
            self.draw_folder(rect(x, y, x + side, y + side), color, 1.);
            return Default::default();
        }
        let large = self.picture(path, Some(item), size, true, true);
        if large.is_none()
            && let Some(small) = self.standby(path, item).and_then(|p| p.bitmap.as_ref())
        {
            let real = unsafe { small.GetPixelSize() };
            let fit = (r.w() / real.width as f32).min(r.h() / real.height as f32);
            let (w, h) = (real.width as f32 * fit, real.height as f32 * fit);
            self.canvas.image(small, rect(r.l + (r.w() - w) / 2., r.t + (r.h() - h) / 2., r.l + (r.w() + w) / 2., r.t + (r.h() + h) / 2.), 1.);
            return Default::default();
        }
        if large.is_some_and(|p| p.sign) && r.h() > 150. && r.w() > 150. {
            // The sign of its kind, small, and a plain word why there is no more.
            let (middle, look) = ((r.t + r.b) / 2., &self.look);
            self.draw_picture(large.and_then(|p| p.bitmap.as_ref()), rect(r.l, (middle - 96.).max(r.t), r.r, middle + 8.), 1.);
            let why = if item.size == 0 { tr("This file is empty") } else { tr("This picture cannot be shown") };
            self.canvas.text_in(why, rect(r.l + 12., middle + 20., r.r - 12., middle + 42.), Font::Body, look.text, Align::Center, false);
            if item.size > 0 && [".png", ".jpg", ".jpeg", ".jfif", ".bmp", ".gif", ".tif", ".tiff", ".ico", ".webp"].contains(&extension(&item.name).as_str()) {
                self.canvas.text_in(tr("The file may be damaged or incomplete"), rect(r.l + 12., middle + 42., r.r - 12., middle + 62.), Font::Small, look.dim, Align::Center, false);
            }
            return Default::default();
        }
        if large.is_none() && extension(&item.name) == ".svg" {
            // The sign of the browser would only stand here to go again.
            let middle = (r.t + r.b) / 2.;
            self.canvas.text_in(tr("Loading\u{2026}"), rect(r.l + 12., middle - 11., r.r - 12., middle + 11.), Font::Small, self.look.dim, Align::Center, false);
            return Default::default();
        }
        let shown = large.or_else(|| self.picture(path, Some(item), 96., false, false));
        self.draw_picture(shown.and_then(|p| p.bitmap.as_ref()), r, 1.);
        large.map_or(Default::default(), |p| (p.dimensions.clone(), p.colors.clone()))
    }

    fn paint_status(&self) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        if self.fold.get().foot > 0.98 {
            return;
        }
        let (y, side) = (self.height - self.foot(), self.side());
        let count = t.chosen();
        let mut text = if t.items.len() == 1 { tr("1 item").to_string() } else { trf("{} items", &[&count_text(t.items.len())]) };
        if count > 0 {
            text += &format!("     {}", trf("{} selected", &[&count_text(count)]));
            if !t.drives() && !t.items.iter().any(|i| i.selected && i.folder()) {
                text += &format!("{}{}", comma(), size_text(t.items.iter().filter(|i| i.selected).map(|i| i.size).sum()));
            }
        }
        if t.loading && !t.query.is_empty() {
            text += &format!("     {}", tr("Searching\u{2026}"));
        }
        if count == 0 && t.query.is_empty() && !t.packed && let Some(free) = free_on(&t.path) {
            text += &format!("     {}", trf("{} free", &[&size_text(free)]));
        }
        if t.everywhere() {
            let (names, ready) = index::state();
            if !app().settings.find {
                text += &format!("     {}", tr("The list of this PC is off, see More"));
            } else if !ready {
                text += &format!("     {}", trf("Still reading your disks, {} names so far", &[&count_text(names)]));
            }
        }
        if jobs::running() > 0 {
            text += &format!("     {}", tr("Working\u{2026}"));
        }
        let note = !self.notice.is_empty() && ticks() - self.notice_at < 6000;
        let color = if !note { look.dim } else if self.notice_good { look.text } else { look.warn };
        if let Some((done, all)) = copy::progress() {
            let done = done.min(all);
            let (x, middle) = (side + 14., y + STATUS / 2.);
            let long = 180f32.min(self.width - x - 60.);
            c.fill(rect(x, middle - 2., x + long, middle + 2.), look.line, 2.);
            c.fill(rect(x, middle - 2., x + (long * done as f32 / all as f32).max(4.), middle + 2.), look.accent, 2.);
            let words = trf("{}, {} of {}", &[tr(copy::word()), &count_text(done), &count_text(all)]);
            let end = (x + 194. + c.measure(&words, Font::Small)).min(self.width - 46.);
            c.text(&words, rect(x + 192., y, (end + 10.).max(x + 192.), self.height), Font::Small, look.text);
            self.button(Hot::StopWork, glyph::CLOSE, rect(end + 12., y + 3., end + 36., self.height - 3.), tr("Stop copying"), true, false);
            return;
        }
        if look.film.a > 0. {
            let wide = c.measure(if note { &self.notice } else { &text }, Font::Small).min(self.width - 114. - side).max(0.);
            c.fill(rect(side + 6., y + 3., side + 24. + wide, self.height - 3.), look.film, look.radius);
        }
        c.text(if note { &self.notice } else { &text }, rect(side + 14., y, (self.width - if self.width < 260. && !t.drives() { 12. } else { 100. }).max(side + 14.), self.height), Font::Small, color);
        if app().update.is_some() && self.width >= RAIL_FROM {
            let words = tr("Restart to update");
            let w = c.measure(words, Font::Small) + 20.;
            let r = rect(self.width - 90. - w, y + 3., self.width - 90., self.height - 3.);
            c.fill(r, look.accent, look.radius);
            c.text_in(words, r, Font::Small, look.on_accent, Align::Center, false);
            self.add(Hot::Restart, r, 0, tr("A new version is ready. Your tabs come back."));
        }
        if t.path.is_empty() || !t.query.is_empty() || self.width < 260. {
            return;
        }
        if look.film.a > 0. {
            c.fill(rect(self.width - 74., y + 3., self.width - 10., self.height - 3.), look.film, look.radius);
        }
        self.button(Hot::ViewList, glyph::LIST, rect(self.width - 72., y + 3., self.width - 44., self.height - 3.), tr("Details (Ctrl+Shift+6)"), true, matches!(t.view.icons, -1 | 0));
        self.button(Hot::ViewGrid, glyph::GRID, rect(self.width - 40., y + 3., self.width - 12., self.height - 3.), tr("Large icons (Ctrl+Shift+2)"), true, t.view.icons > 0);
    }

    /// The space bar: the selected file, large.
    /// The card with the code that a phone scans.
    fn paint_share(&self) {
        let (c, look) = (&self.canvas, &self.look);
        let Some(share) = &self.sharing else { return };
        let all = rect(0., 0., self.width, self.height);
        self.zones.borrow_mut().clear();
        self.add(Hot::Share, all, 0, "");
        c.fill(all, look.scrim, 0.);
        let (w, h) = (380f32.min(self.width - 24.), 500f32.min(self.height - 24.));
        let card = rect((self.width - w) / 2., (self.height - h) / 2., (self.width + w) / 2., (self.height + h) / 2.);
        if !c.pane(card, look.panel_radius) {
            c.fill(card, look.card, look.panel_radius);
            c.stroke(card, look.line, look.panel_radius, 1.);
        }
        self.add(Hot::ShareCard, card, 0, "");
        let title = if share.paths.is_empty() { tr("Receive from a phone").to_string() } else { trf("Send to a phone: {}", &[&share.paths.len().to_string()]) };
        c.text_in(&title, rect(card.l + 16., card.t + 16., card.r - 16., card.t + 42.), Font::Strong, look.text, Align::Center, false);
        c.text_in(tr("Scan this with the phone's camera"), rect(card.l + 16., card.t + 42., card.r - 16., card.t + 64.), Font::Small, look.dim, Align::Center, false);
        // The code is always black on white, which every camera reads.
        let side = (w - 100.).min(h - 220.).max(120.);
        let paper = rect((card.l + card.r - side) / 2., card.t + 78., (card.l + card.r + side) / 2., card.t + 78. + side);
        c.fill(paper, rgb(0xFFFFFF, 1.), 8.);
        if let Ok(code) = qrcodegen::QrCode::encode_text(&share.address, qrcodegen::QrCodeEcc::Medium) {
            let n = code.size();
            let dot = ((side - 16.) / (n + 2) as f32).floor().max(1.);
            let start = (paper.l + (side - dot * n as f32) / 2., paper.t + (side - dot * n as f32) / 2.);
            let black = rgb(0x000000, 1.);
            for y in 0..n {
                let mut x = 0;
                while x < n {
                    // In a mirrored window the code would be mirrored too, so it is drawn the other way round there.
                    let on = |x: i32| code.get_module(if arabic() { n - 1 - x } else { x }, y);
                    if !on(x) {
                        x += 1;
                        continue;
                    }
                    let from = x;
                    while x < n && on(x) {
                        x += 1;
                    }
                    c.fill(rect(start.0 + from as f32 * dot, start.1 + y as f32 * dot, start.0 + x as f32 * dot, start.1 + (y + 1) as f32 * dot), black, 0.);
                }
            }
        }
        let mut y = paper.b + 12.;
        c.text_in(&share.address, rect(card.l + 12., y, card.r - 12., y + 20.), Font::Small, look.text, Align::Center, false);
        y += 28.;
        let taken = share.told.taken.load(std::sync::atomic::Ordering::Relaxed);
        let arrived = share.told.arrived.lock().unwrap().len();
        let state = if taken + arrived == 0 { tr("The phone and this PC must be on the same Wi-Fi.").to_string() } else { trf("Taken by the phone: {}   Arrived here: {}", &[&taken.to_string(), &arrived.to_string()]) };
        c.text_in(&state, rect(card.l + 12., y, card.r - 12., y + 20.), Font::Small, if taken + arrived == 0 { look.dim } else { look.accent_text }, Align::Center, false);
        y += 22.;
        c.text_in(&trf("What the phone sends lands in {}", &[leaf(&share.folder)]), rect(card.l + 12., y, card.r - 12., y + 20.), Font::Small, look.dim, Align::Center, false);
        c.text_in(tr("Esc closes this and ends the sharing"), rect(card.l + 12., card.b - 32., card.r - 12., card.b - 12.), Font::Small, look.faint, Align::Center, false);
    }

    /// The card that asks for the password of a locked archive.
    fn paint_ask(&self) {
        let (c, look) = (&self.canvas, &self.look);
        let Some(ask) = &self.asking else { return };
        let all = rect(0., 0., self.width, self.height);
        self.zones.borrow_mut().clear();
        self.add(Hot::AskNo, all, 0, "");
        c.fill(all, look.scrim, 0.);
        let (w, h) = (380f32.min(self.width - 24.), 184.);
        let top = ((self.height - h) / 2.).min(self.height - h); // where it does not fit, its buttons stay in sight
        let card = rect((self.width - w) / 2., top, (self.width + w) / 2., top + h);
        if !c.pane(card, look.panel_radius) {
            c.fill(card, look.card, look.panel_radius);
            c.stroke(card, look.line, look.panel_radius, 1.);
        }
        self.add(Hot::AskCard, card, 0, "");
        let (l, r) = (card.l + 20., card.r - 20.);
        c.text_in(tr("This archive is locked with a password"), rect(l, card.t + 16., r, card.t + 40.), Font::Strong, look.text, Align::Left, false);
        c.text_in(leaf(&ask.zip), rect(l, card.t + 40., r, card.t + 60.), Font::Small, look.dim, Align::Left, false);
        let field = rect(l, card.t + 72., r, card.t + 104.);
        let typing = self.field == Some(Which::Key);
        self.text_box(field, typing, self.hot.hot == Hot::KeyField);
        self.add(Hot::KeyField, field, 0, "");
        self.pdf_key.draw(c, look, rect(field.l + 12., field.t + 1., field.r - 8., field.b - 1.), typing && self.active, tr("Password"));
        let said = if ask.wrong { Some((tr("That is not the password"), look.warn)) } else if ask.trying { Some((tr("Working\u{2026}"), look.dim)) } else { None };
        if let Some((text, color)) = said {
            c.text_in(text, rect(l, field.b + 4., r, field.b + 24.), Font::Small, color, Align::Left, false);
        }
        let (top, bottom) = (card.b - 48., card.b - 16.);
        let wide = |text: &str| c.measure(text, Font::Body) + 32.;
        let go = rect(r - wide(tr("Open")), top, r, bottom);
        let no = rect(go.l - 8. - wide(tr("Cancel")), top, go.l - 8., bottom);
        c.fill(no, look.hover, look.radius);
        c.fill(no, alpha(look.text, 0.08 * self.warm(Hot::AskNo, 1)), look.radius);
        c.text_in(tr("Cancel"), no, Font::Body, look.text, Align::Center, false);
        self.add(Hot::AskNo, no, 1, "");
        c.fill(go, look.accent, look.radius);
        c.fill(go, alpha(look.on_accent, 0.12 * self.warm(Hot::Unlock, 0)), look.radius);
        c.text_in(tr("Open"), go, Font::Body, look.on_accent, Align::Center, false);
        self.add(Hot::Unlock, go, 0, "");
    }

    /// Closes the look at a file: it goes back into the file it came from.
    pub fn look_away(&mut self) {
        if self.looking {
            self.look_out = true;
            self.redraw();
        }
    }

    fn paint_look(&self, shown: f32) {
        let (c, look, t) = (&self.canvas, &self.look, self.tab());
        let Some(item) = t.focus.and_then(|f| t.items.get(f)) else { return };
        let path = t.path_of(item);
        let all = rect(0., 0., self.width, self.height);
        self.zones.borrow_mut().clear();
        self.add(Hot::Look, all, 0, "");
        let mut scrim = look.scrim;
        if self.lively {
            scrim.a *= shown.clamp(0., 1.);
        }
        c.fill(all, scrim, 0.);
        let details = app().settings.details;
        let (mut card, pad) = self.look_card(&path, item);
        if details && pad == 0. {
            card.b += 56.; // the details stand below what is shown, not on it
        }
        let radius = if pad == 0. { look.radius } else { look.panel_radius };
        // A press on the card itself does not close it; one beside it does.
        self.add(Hot::None, card, 0, "");
        // On the way the card is drawn smaller, between the file's own place and the middle.
        let moving = shown < 1. && self.lively;
        if moving {
            let from = t.focus.map(|f| self.grid(t).place(t, f)).unwrap_or(card);
            let least = (from.w() / card.w()).max(from.h() / card.h()).clamp(0.05, 1.);
            let size = least + (1. - least) * shown;
            let middle = dot(from.l + from.w() / 2. + (card.l + card.w() / 2. - from.l - from.w() / 2.) * shown, from.t + from.h() / 2. + (card.t + card.h() / 2. - from.t - from.h() / 2.) * shown);
            c.zoom(dot(card.l + card.w() / 2., card.t + card.h() / 2.), middle, size);
        }
        self.paint_card(item, &path, card, pad, radius, details);
        if moving {
            c.unzoom();
            return; // Open and the cross come when the picture has arrived
        }
        // Above the card, at its end: Open, and the cross that closes. They never lie on what is shown.
        // Where there is no room above, they sit in the card's corner instead of on the window's own bar.
        let above = card.t >= TITLE + 40.;
        let (y, end) = if above { (card.t - 36., card.r) } else { (card.t + 3., card.r - 6.) };
        let chip = |hot: Hot, r: Rect, tip: &'static str| {
            let warm = self.warm(hot, 0);
            c.fill(r, rgb(0x202020, 0.62 + 0.2 * warm), 14.);
            self.add(hot, r, 0, tip);
        };
        let cross = rect(end - 28., y, end, y + 28.);
        chip(Hot::Look, cross, tr("Close"));
        c.icon(0xE8BB, cross, 10., rgb(0xFFFFFF, 0.95));
        let mut free = cross.l - 8.;
        if !item.folder() {
            let word = tr("Open");
            let wide = c.measure(word, Font::Small) + 24.;
            let open = rect(cross.l - 8. - wide, y, cross.l - 8., y + 28.);
            free = open.l - 8.;
            chip(Hot::LookOpen, open, "");
            c.text_in(word, open, Font::Small, rgb(0xFFFFFF, 0.95), Align::Center, false);
        }
        // At the other end: which file it is, and how large. Some cards say it themselves.
        if details || crate::peek::has_bar(&path, item, self) {
            return;
        }
        let (name, size) = (shown_name(item), if item.folder() { String::new() } else { size_text(item.size) });
        let more = if size.is_empty() { 0. } else { c.measure(&size, Font::Small) + 10. };
        let wide = c.measure(name, Font::Small) + more + 28.;
        let from = if above { card.l.min(free - wide).max(12.) } else { card.l + 6. };
        let r = rect(from, y, (from + wide).min(free), y + 28.);
        if r.w() < 70. {
            return;
        }
        c.fill(r, rgb(0x202020, 0.62), 14.);
        c.text(name, rect(r.l + 14., r.t, r.r - 12. - more, r.b), Font::Small, rgb(0xFFFFFF, 0.95));
        if !size.is_empty() {
            c.text_in(&size, rect(r.r - 14. - more, r.t, r.r - 14., r.b), Font::Small, rgb(0xFFFFFF, 0.7), Align::Right, false);
        }
    }

    /// What is in the folder of the large look: its size, its files and folders. Counted away from the window.
    fn weight(&self, path: &str) -> String {
        if self.tab().packed || beyond(path) || path.starts_with("::") {
            return String::new();
        }
        let mut held = self.weighed.borrow_mut();
        if held.as_ref().is_none_or(|w| w.path != path) {
            let stop = Cancel::default();
            weigh_in_background(self.win(), WM_WEIGHED, path.into(), stop.clone());
            *held = Some(Weighed { path: path.into(), all: (0, 0, 0), stop });
        }
        let (bytes, files, folders) = held.as_ref().unwrap().all;
        format!("{}     {}", size_text(bytes), trf("Files: {}, folders: {}", &[&count_text(files), &count_text(folders)]))
    }

    fn paint_card(&self, item: &Item, path: &str, card: Rect, pad: f32, radius: f32, details: bool) {
        let (c, look) = (&self.canvas, &self.look);
        c.fill(card, Color { a: 1., ..look.card }, radius); // never see-through, on glass either
        let pdf = !item.folder() && crate::peek::is_pdf(&item.name);
        let bar = crate::peek::has_bar(path, item, self) && !self.shows_setup(path, item);
        let top = if bar { 34. } else { pad };
        let crowded = !bar && card.t < TITLE + 40. && (self.shows_font(path, item) || self.shows_setup(path, item));
        let r = rect(card.l + pad, card.t + top + if crowded { 18. } else { 0. }, card.r - pad, card.b - if details { 60. } else { pad } - if item.folder() { 26. } else { 0. });
        let size = (self.width.max(self.height).clamp(256., 1600.) / 256.).round() * 256.;
        let (dimensions, _) = self.paint_peek(path, item, r, size);
        if bar {
            // The name, and which page of how many or how large it is, in a thin bar above what is shown.
            let count = if pdf { self.pdf_count() } else { size_text(item.size) };
            let wide = c.measure(&count, Font::Small);
            // Open and the cross may sit in this corner: the count steps aside for them.
            let end = card.r - if card.t < TITLE + 40. { 56. + c.measure(tr("Open"), Font::Small) + 24. } else { 12. };
            c.text_in(&item.name, rect(card.l + 14., card.t, end - wide - 16., card.t + 34.), Font::Small, look.text, Align::Left, false);
            c.text_in(&count, rect(end - wide - 4., card.t, end, card.t + 34.), Font::Small, look.dim, Align::Right, false);
        }
        c.stroke(card, look.line, radius, 1.);
        self.info_button(dot(card.r - 8., card.b - 8.), details);
        let weight = if item.folder() { self.weight(path) } else { String::new() };
        if !details {
            if !weight.is_empty() {
                c.text_in(&weight, rect(card.l + 36., card.b - 34., card.r - 36., card.b - 12.), Font::Small, look.dim, Align::Center, false);
            }
            return;
        }
        let mut about = item.kind.to_string();
        if !weight.is_empty() {
            about += &format!("     {weight}");
        }
        if !item.folder() {
            about += &format!("     {}", size_text(item.size));
        }
        if !dimensions.is_empty() {
            about += &format!("     {dimensions}");
        }
        c.text_in(&item.name, rect(card.l + 20., card.b - 52., card.r - 20., card.b - 30.), Font::Strong, look.text, Align::Center, false);
        c.text_in(&about, rect(card.l + 20., card.b - 30., card.r - 20., card.b - 10.), Font::Small, look.dim, Align::Center, false);
    }
}

fn shown_name(i: &Item) -> &str {
    shown(i, app().settings.extensions)
}

fn shown(i: &Item, extensions: bool) -> &str {
    if i.folder() {
        return &i.name;
    }
    let e = extension_of(&i.name);
    // Windows never shows these two.
    if !extensions || e.eq_ignore_ascii_case(".lnk") || e.eq_ignore_ascii_case(".url") { stem(&i.name) } else { &i.name }
}

fn folder_error(code: u32) -> String {
    match WIN32_ERROR(code) {
        ERROR_ACCESS_DENIED => tr("You don't have permission to open this folder.").into(),
        ERROR_LOGON_FAILURE => tr("The server did not accept the name or password. Write the address as ftp://name:password@server").into(),
        ERROR_PATH_NOT_FOUND | ERROR_FILE_NOT_FOUND | ERROR_INVALID_NAME | ERROR_DIRECTORY => tr("This folder is no longer here.").into(),
        ERROR_WRONG_PASSWORD => tr("This archive is locked with a password").into(),
        ERROR_NOT_READY => tr("There is no disk in this drive.").into(),
        ERROR_BAD_NETPATH | ERROR_BAD_NET_NAME => tr("The network folder can't be reached.").into(),
        _ => error_text(code),
    }
}
