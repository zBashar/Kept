//! The row of tabs: moving a tab along it, out of it into a window of its own, and into the row of another window.
//! And the short menus of a tab, of a folder in the address bar, and of a line of text that is being edited.
use crate::app::*;
use crate::base::*;
use crate::look::*;
use crate::paint::SLIDE_PLACE;
use crate::shell::{self, gap, line};
use crate::window::*;
use crate::words::{arabic, tr};
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// How the tabs share the title bar. With more than fit, the row starts so that the current one is in it.
pub struct TabRow {
    pub start: f32,
    pub room: f32,
    pub each: f32,
    pub first: usize,
    pub many: usize,
}

/// A tab on its way to another window.
struct Moved {
    path: String,
    back: Vec<String>,
    next: Vec<String>,
    view: crate::settings::View,
    query: String,
    whole: bool,
    scroll: f32,
    pick: Vec<String>,
}

const TAB_NEW: u32 = 1;
const TAB_AGAIN: u32 = 2;
const TAB_OUT: u32 = 3;
const TAB_CLOSE: u32 = 4;
const TAB_OTHERS: u32 = 5;
const TAB_AFTER: u32 = 6;
const TAB_BACK: u32 = 7;
const CUT: u32 = 11;
const COPY: u32 = 12;
const PASTE: u32 = 13;
const ALL: u32 = 14;
const UNDO: u32 = 15;
const EDIT: u32 = 16;

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe { _ = GetCursorPos(&mut p) }
    p
}

pub fn button_down() -> bool {
    // With swapped buttons the hand presses the other one, and this asks for the button itself.
    let button = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
    unsafe { GetAsyncKeyState(button.0 as i32) < 0 }
}

/// The window of Kept whose row of tabs is under the mouse, and the place in it. Another window in front hides it.
fn row_under(moving: HWND, p: POINT) -> Option<(HWND, usize)> {
    unsafe {
        let mut at = GetTopWindow(None).ok();
        while let Some(h) = at {
            let mut r = RECT::default();
            let mut cloaked = 0u32;
            let there = h != moving
                && IsWindowVisible(h).as_bool()
                && GetWindowRect(h, &mut r).is_ok()
                && (r.left..r.right).contains(&p.x)
                && (r.top..r.bottom).contains(&p.y)
                && !(DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4).is_ok() && cloaked != 0)
                && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 == 0;
            if there {
                if !app().windows.iter().any(|w| w.hwnd() == h) {
                    return None;
                }
                return with(h, |w| {
                    let at = w.to_window(p);
                    let row = w.tab_row();
                    (!w.small && w.pick.is_none() && at.y < TITLE + 4. && at.x < row.start + row.room).then(|| (row.first + ((at.x - row.start) / row.each).round().max(0.) as usize).min(w.tabs.len()))
                })
                .flatten()
                .map(|slot| (h, slot));
            }
            at = GetWindow(h, GW_HWNDNEXT).ok();
        }
        None
    }
}

fn mark(target: Option<(HWND, usize)>) {
    each(|w| {
        let slot = target.filter(|t| t.0 == w.hwnd).map(|t| t.1);
        if w.tab_slot != slot {
            w.tab_slot = slot;
            w.redraw();
        }
    });
}

/// While a window hangs on the mouse by its tab: show where the tab would go in.
pub fn point_out(h: HWND) {
    mark(row_under(h, cursor()));
}

/// From here on Windows moves the window with the mouse, as if it were held by its title bar, with all that belongs
/// to it: snapping to the sides, the layouts, Esc. When it is let go over the tabs of another window, it goes in there.
fn hang_on_mouse(h: HWND) {
    if button_down() {
        let p = cursor();
        let place = LPARAM(((p.y as u16 as isize) << 16) | p.x as u16 as isize);
        unsafe {
            _ = ReleaseCapture();
            SendMessageW(h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(place));
        }
    }
    let target = row_under(h, cursor());
    mark(None);
    let Some(alone) = with(h, |w| {
        w.torn = false;
        w.tabs.len() == 1
    }) else {
        return;
    };
    let (Some((into, slot)), true) = (target, alone) else { return };
    if button_down() {
        return;
    }
    let Some(moved) = with(h, |w| w.packed_up(0)) else { return };
    let taken = with(into, |w| {
        w.take_in(moved, Some(slot));
    });
    if taken.is_some() {
        unsafe {
            _ = ShowWindow(h, SW_HIDE);
            _ = SetForegroundWindow(into);
        }
        with(h, |w| w.close());
    }
}

impl Window {
    pub fn tab_row(&self) -> TabRow {
        let start = 8.;
        let end = if self.look.mac { 88. } else { { let (wide, many) = self.caption(); wide * many as f32 } };
        let room = (self.width - end - if self.width >= 300. { 48. } else { 8. } - start).max(TAB_LEAST);
        let each = (room / self.tabs.len().max(1) as f32).clamp(TAB_LEAST, TAB);
        let many = ((room / each + 0.01) as usize).max(1);
        TabRow { start, room, each, first: (self.current + 1).saturating_sub(many), many }
    }

    fn packed_up(&self, index: usize) -> Moved {
        let t = &self.tabs[index];
        Moved {
            path: t.path.clone(),
            back: t.back.clone(),
            next: t.next.clone(),
            view: t.view,
            query: t.query.clone(),
            whole: t.whole,
            scroll: t.scroll,
            pick: t.items.iter().filter(|i| i.selected).map(|i| t.path_of(i)).collect(),
        }
    }

    /// Fills a tab with what another one had: where it was, its way back, the search and what was selected.
    fn unpack(&mut self, index: usize, m: Moved) {
        let t = &mut self.tabs[index];
        (t.back, t.next, t.view, t.whole) = (m.back, m.next, m.view, m.whole);
        (t.scroll, t.scroll_to) = (m.scroll, m.scroll);
        t.pick = m.pick;
        t.query = m.query;
        self.load(index, true);
    }

    fn take_in(&mut self, m: Moved, slot: Option<usize>) {
        self.add_tab(&m.path.clone(), false);
        let last = self.tabs.len() - 1;
        self.unpack(last, m);
        let to = slot.unwrap_or(last).min(last);
        let t = self.tabs.remove(last);
        self.tabs.insert(to, t);
        if to <= self.current {
            self.current += 1; // so that `show` knows it is another one
        }
        self.show(to);
    }

    /// The held tab follows the mouse. The others make room, and beyond the row it comes out.
    pub fn drag_tab(&mut self, at: Dot) {
        let far = (at.x - self.pressed.x).abs() > 6. || (at.y - self.pressed.y).abs() > 12.;
        if self.tab_at.is_none() && !far {
            return;
        }
        if self.tabs.len() == 1 {
            // Its only tab: the window itself is moved by it.
            self.leave_row();
            if !self.small {
                self.torn = true;
            }
            return self.later(hang_on_mouse);
        }
        let row = self.tab_row();
        if self.tab_at.is_none() {
            self.slides.borrow_mut().retain(|&k, _| k < SLIDE_PLACE || k >= SLIDE_PLACE * 2);
        }
        if !self.small && self.pick.is_none() && (at.y < -20. || at.y > TITLE + 28. || at.x < -20. || at.x > self.width + 20.) {
            return self.tear_out();
        }
        let shown = row.many.min(self.tabs.len() - row.first);
        let left = (at.x - self.grab).clamp(row.start, row.start + (shown - 1) as f32 * row.each);
        self.tab_at = Some(left);
        let to = row.first + ((left - row.start) / row.each).round() as usize;
        if to != self.current {
            let t = self.tabs.remove(self.current);
            self.tabs.insert(to, t);
            self.current = to;
        }
        self.redraw();
    }

    /// Puts the current tab one place further, for the keys.
    pub fn move_tab(&mut self, on: bool) {
        let to = if on { self.current + 1 } else { self.current.wrapping_sub(1) };
        if to < self.tabs.len() {
            self.tabs.swap(self.current, to);
            self.current = to;
            self.tabs_settle = ticks() + 400;
            self.redraw();
        }
    }

    /// The hand let go of the tab: it slides to its place.
    pub fn settle_tab(&mut self) {
        if self.tab_at.take().is_some() {
            self.tabs_settle = ticks() + 400;
            self.redraw();
        }
    }

    fn leave_row(&mut self) {
        unsafe { _ = ReleaseCapture() }
        self.release();
    }

    /// The current tab gets a window of its own, under the mouse, and goes on hanging on it.
    fn tear_out(&mut self) {
        let grab = self.grab.clamp(12., TAB - 40.);
        self.leave_row();
        self.tabs_settle = 0;
        self.window_of(self.current, Some(grab));
    }

    /// Moves a tab into a new window: held by the mouse there, or beside this one.
    fn window_of(&mut self, index: usize, grab: Option<f32>) {
        let moved = self.packed_up(index);
        let t = self.tabs.remove(index);
        t.cancel.store(true, Ordering::Relaxed);
        let next = if index < self.current || self.current == self.tabs.len() { self.current - 1 } else { self.current };
        self.show(next);
        // As large as this window, or as this one is when it does not fill the screen.
        let scale = self.canvas.scale();
        let mut now = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe { _ = GetWindowPlacement(self.hwnd, &mut now) };
        let r = now.rcNormalPosition;
        let (wide, tall) = ((r.right - r.left).max(400), (r.bottom - r.top).max(300));
        self.later(move |h| {
            let place = move || {
                let p = cursor();
                match grab {
                    Some(grab) => {
                        let side = ((grab + 8.) * scale) as i32;
                        [if arabic() { p.x + side - wide } else { p.x - side }, p.y - (25. * scale) as i32, wide, tall]
                    }
                    None => [r.left + 28, r.top + 28, wide, tall],
                }
            };
            AT.set(Some(place()));
            let made = Window::create(vec![(moved.path.clone(), None)]);
            AT.set(None);
            let Some(made) = made.map(|w| w.hwnd()) else {
                with(h, |w| w.take_in(moved, Some(index))); // no window could be made: it stays here
                return;
            };
            with(made, |w| {
                w.unpack(0, moved);
                w.torn = grab.is_some();
                let query = w.tabs[0].query.clone();
                w.search.set(&query, false);
                w.set_title();
            });
            if grab.is_some() {
                // The mouse went on while the window was being made.
                let [x, y, ..] = place();
                unsafe { _ = SetWindowPos(made, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
                hang_on_mouse(made);
            }
        });
    }

    pub fn tab_menu(&mut self, index: usize, at: POINT) {
        let many = self.tabs.len();
        let id = self.tabs[index].id;
        let mut lines = vec![line(TAB_NEW, &format!("{}\tCtrl+T", tr("New tab"))), line(TAB_AGAIN, tr("Duplicate tab"))];
        if !self.small {
            lines.push(line(TAB_OUT, tr("Move to a new window")).when(many > 1));
        }
        lines.extend([
            line(TAB_BACK, &format!("{}\tCtrl+Shift+T", tr("Reopen closed tab"))).when(!self.closed.is_empty()),
            gap(),
            line(TAB_CLOSE, &format!("{}\tCtrl+W", tr("Close tab"))),
            line(TAB_OTHERS, tr("Close the other tabs")).when(many > 1),
            line(TAB_AFTER, tr("Close the tabs after it")).when(index + 1 < many),
        ]);
        self.later(move |h| {
            let chosen = shell::popup(h, &lines, at);
            with(h, |w| {
                // The menu may have stood open for a while: the tab is looked for again.
                let Some(index) = w.tabs.iter().position(|t| t.id == id) else { return };
                match chosen {
                    TAB_NEW => w.add_tab("", true),
                    TAB_AGAIN => {
                        let copy = w.packed_up(index);
                        w.take_in(copy, Some(index + 1));
                    }
                    TAB_OUT => w.window_of(index, None),
                    TAB_BACK => {
                        if let Some(path) = w.closed.pop() {
                            w.add_tab(&path, true);
                        }
                    }
                    TAB_CLOSE => w.close_tab(index),
                    TAB_OTHERS | TAB_AFTER => {
                        for i in (0..w.tabs.len()).rev().filter(|&i| i > index || (chosen == TAB_OTHERS && i < index)) {
                            w.close_tab(i);
                        }
                    }
                    _ => {}
                }
            });
        });
    }

    /// A folder in the address bar.
    pub fn crumb_menu(&mut self, index: usize, at: POINT) {
        let Some(path) = self.crumbs.borrow().get(index).cloned() else { return };
        let plain = !path.is_empty() && !path.starts_with(':');
        let mut lines = vec![line(TAB_NEW, tr("Open in new tab"))];
        if !self.small {
            lines.push(line(TAB_OUT, tr("Open in new window")));
        }
        lines.extend([gap(), line(COPY, tr("Copy as path")).when(plain), line(EDIT, &format!("{}\tCtrl+L", tr("Edit the address")))]);
        self.later(move |h| match shell::popup(h, &lines, at) {
            TAB_NEW => _ = with(h, |w| w.add_tab(&path, false)),
            TAB_OUT => _ = Window::create(vec![(path, None)]),
            COPY => _ = shell::put_text(&path),
            EDIT => _ = with(h, |w| w.edit_address()),
            _ => {}
        });
    }

    /// Cut, copy and paste for the words that are being edited. False: the mouse is not on them.
    pub fn words_menu(&mut self, at: Dot, screen: POINT) -> bool {
        let hot = self.hot;
        match hot.hot {
            Hot::Address if self.field != Some(Which::Address) => self.edit_address(),
            Hot::Search if self.field != Some(Which::Search) => self.edit_search(),
            Hot::Address | Hot::Search => {}
            Hot::RenameField if self.field == Some(Which::Rename) => {}
            Hot::Pick if hot.index == 2 => {
                if self.field != Some(Which::Save) {
                    self.focus(Some(Which::Save));
                }
            }
            _ => return false,
        }
        let which = self.field;
        let canvas = &self.canvas;
        let field = match which {
            Some(Which::Address) => &mut self.address,
            Some(Which::Search) => &mut self.search,
            Some(Which::Rename) => &mut self.rename,
            Some(Which::Save) => &mut self.save_name,
            _ => return false,
        };
        if !field.chosen() {
            field.press(canvas, at, false); // the caret goes where the mouse is, and pasting with it
        }
        let some = field.chosen();
        let lines = vec![
            line(UNDO, &format!("{}\tCtrl+Z", tr("Undo"))).when(field.can_undo()),
            gap(),
            line(CUT, &format!("{}\tCtrl+X", tr("Cut"))).when(some),
            line(COPY, &format!("{}\tCtrl+C", tr("Copy"))).when(some),
            line(PASTE, &format!("{}\tCtrl+V", tr("Paste"))).when(!shell::clipboard_text().is_empty()),
            gap(),
            line(ALL, &format!("{}\tCtrl+A", tr("Select all"))).when(!field.is_empty()),
        ];
        self.redraw();
        self.later(move |h| {
            let chosen = shell::popup(h, &lines, screen);
            with(h, |w| {
                if w.field != which {
                    return;
                }
                let Some(field) = w.field_mut() else { return };
                match chosen {
                    UNDO => field.undo(true),
                    CUT | COPY => field.copy(chosen == CUT),
                    PASTE => field.paste(),
                    ALL => field.select_all(),
                    _ => {}
                }
                if matches!(chosen, UNDO | CUT | PASTE) && which == Some(Which::Search) {
                    w.search_changed();
                }
                w.redraw();
            });
        });
        true
    }
}
