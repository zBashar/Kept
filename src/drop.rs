//! Dragging files in and out of a window.
use crate::base::*;
use crate::bin::BIN;
use crate::jobs::{Job, Kind};
use crate::shell;
use crate::window::*;
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows::core::*;

impl Window {
    pub fn drag_out(&mut self) {
        let mut paths = self.tab().selected();
        let packed = self.tab().packed;
        if packed && beyond(&self.tab().path) {
            // The files come first. If the mouse still holds them then, they go on with it, else they wait to be pasted.
            return self.take(paths, "drag");
        }
        self.later(move |h| {
            if packed {
                // Out of the ZIP first, so that there is a real file to hand over.
                let Some((zip, _)) = crate::archive::inside(&paths[0]) else { return };
                if crate::archive::needs_word(&zip) {
                    with(h, |w| w.ask_word(zip, Then::Nothing));
                    return;
                }
                let wanted: Vec<String> = paths.iter().filter_map(|p| crate::archive::inside(p)).map(|(_, w)| w).collect();
                let folder = shell::fresh_temp();
                match std::fs::create_dir_all(&folder).and_then(|_| crate::archive::take(&zip, &wanted, &folder, || true)) {
                    Ok(made) => paths = made,
                    Err(_) => return,
                }
            }
            hand_over(h, &paths);
        });
    }
}

/// The files hang on the mouse until they are let go. Not while a window is borrowed.
pub fn hand_over(h: HWND, paths: &[String]) {
    let Some(data) = shell::data_for(paths) else { return };
    with(h, |w| w.dragging = true);
    // Whoever receives the files moves or copies them. Nothing is deleted here, whatever the answer is.
    unsafe { _ = SHDoDragDrop(Some(h), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK) }
    with(h, |w| w.dragging = false);
}

#[implement(IDropTarget, Agile = false)]
pub struct Target {
    window: HWND,
    helper: Option<IDropTargetHelper>,
    paths: RefCell<Vec<String>>,
    /// The folder last looked at, and whether it is on the disk the files are on.
    checked: RefCell<(String, bool)>,
    /// Whether only folders are held.
    folders: std::cell::Cell<bool>,
}

// SAFETY: Windows calls a drop target only on the thread that registered it.
unsafe impl Send for Target {}
unsafe impl Sync for Target {}

impl Target {
    pub fn new(window: HWND) -> Target {
        let helper = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() };
        Target { window, helper, paths: RefCell::default(), checked: RefCell::default(), folders: Default::default() }
    }

    fn finish(&self) {
        self.paths.borrow_mut().clear();
        with(self.window, |w| {
            w.dropping = false;
            w.drop_on = None;
            w.slot = None;
            w.loose = false;
            w.stop_timer(T_HOVER);
            w.redraw();
        });
    }

    /// Which folder is under the mouse, and what letting go there would do.
    fn choose(&self, keys: MODIFIERKEYS_FLAGS, screen: &POINTL, allowed: DROPEFFECT) -> DROPEFFECT {
        let paths = self.paths.borrow();
        with(self.window, |w| {
            let at = w.to_window(POINT { x: screen.x, y: screen.y });
            let old = w.hot;
            w.hover(at);
            let z = w.hot;
            if z.hot == Hot::Tab && (old.hot != z.hot || old.index != z.index) {
                w.timer(T_HOVER, 600);
            }
            // Folders held between two rows of the sidebar are pinned there. On a row they go into that folder.
            let slot = if at.x < w.side() && !paths.is_empty() && self.folders.get() { w.slot_at(at.y, z.hot == Hot::Place) } else { None };
            // Near its ends the sidebar goes on, where it has more rows than room.
            if at.x < w.side() && w.side_most.get() > 0. {
                let (top, bottom) = (w.top(), w.height - w.foot());
                if at.y > top && at.y < top + 20. {
                    w.scroll_side(-10.);
                } else if at.y < bottom && at.y > bottom - 20. {
                    w.scroll_side(10.);
                }
            }
            if slot != w.slot {
                w.slot = slot;
                w.redraw();
            }
            if slot.is_some() {
                if w.drop_on.take().is_some() {
                    w.redraw();
                }
                return DROPEFFECT_LINK & allowed;
            }
            let folder = match z.hot {
                Hot::Tab | Hot::TabClose => w.tabs[z.index].path.clone(),
                Hot::Crumb => w.crumbs.borrow().get(z.index).cloned().unwrap_or_default(),
                Hot::Place => Some(w.places[z.index].path.clone()).filter(|p| !p.starts_with(':') || same_path(p, BIN)).unwrap_or_default(),
                Hot::Stage if !w.tab().packed || beyond(&w.tab().path) => w.tab().path.clone(),
                Hot::List if w.tab().packed && !beyond(&w.tab().path) => String::new(),
                Hot::List => {
                    let area = w.grid(w.tab()).area;
                    let (before, after) = if w.tab().aside() { (at.x - area.l, area.r - at.x) } else { (at.y - area.t, area.b - at.y) };
                    if before < 24. {
                        w.scroll_by(-14.);
                    }
                    if after < 24. {
                        w.scroll_by(14.);
                    }
                    let t = w.tab();
                    match w.index_at(at).map(|i| &t.items[i]) {
                        Some(i) if i.folder() && !(w.dragging && i.selected) => t.path_of(i),
                        _ if t.query.is_empty() => t.path.clone(),
                        _ => String::new(),
                    }
                }
                _ => String::new(),
            };
            // Let go on the Recycle Bin: deleted, as in File Explorer. Not what lies in it already or in a ZIP.
            if same_path(&folder, BIN) {
                let fits = !paths.is_empty() && !paths.iter().any(|p| beyond(p)) && !(w.dragging && (w.tab().bin() || w.tab().packed)) && allowed.contains(DROPEFFECT_MOVE);
                let on = fits.then_some(folder);
                w.loose = false;
                if on != w.drop_on {
                    w.drop_on = on;
                    w.redraw();
                }
                return if fits { DROPEFFECT_MOVE } else { DROPEFFECT_NONE };
            }
            let mut effect = if folder.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY };
            if effect != DROPEFFECT_NONE && !paths.is_empty() {
                let (control, shift) = (keys.contains(MK_CONTROL), keys.contains(MK_SHIFT));
                let mut checked = self.checked.borrow_mut();
                if checked.0 != folder {
                    *checked = (folder.clone(), same_volume(&paths[0], &folder));
                }
                if !control && !beyond(&folder) && (shift || checked.1) && allowed.contains(DROPEFFECT_MOVE) {
                    effect = DROPEFFECT_MOVE;
                }
                let there = effect == DROPEFFECT_MOVE && same_path(parent(&paths[0]), &folder);
                // Within its own folder a file is put where the mouse lets go of it.
                let loose = !control && z.hot == Hot::List && same_path(parent(&paths[0]), &folder) && same_path(&folder, &w.tab().path) && w.takes_spots();
                if loose != w.loose {
                    w.loose = loose;
                }
                if loose {
                    if w.drop_on.take().is_some() {
                        w.redraw();
                    }
                    return DROPEFFECT_MOVE & allowed;
                }
                if there || paths.iter().any(|p| inside(&folder, p)) {
                    effect = DROPEFFECT_NONE; // it is there already, or a folder would go into itself
                }
            }
            if (effect & allowed) == DROPEFFECT_NONE {
                effect = DROPEFFECT_NONE;
            }
            let on = (effect != DROPEFFECT_NONE).then_some(folder);
            if on != w.drop_on {
                w.drop_on = on;
                w.redraw();
            }
            effect
        })
        .unwrap_or(DROPEFFECT_NONE)
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let data = data.ok()?;
        let paths = shell::paths_from(data);
        self.folders.set(paths.iter().all(|p| !far(p) && is_folder(p)));
        *self.paths.borrow_mut() = paths;
        *self.checked.borrow_mut() = Default::default();
        with(self.window, |w| w.dropping = true);
        unsafe {
            *effect = self.choose(keys, at, *effect);
            if let Some(helper) = &self.helper {
                _ = helper.DragEnter(self.window, data, &POINT { x: at.x, y: at.y }, *effect);
            }
        }
        Ok(())
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *effect = self.choose(keys, at, *effect);
            if let Some(helper) = &self.helper {
                _ = helper.DragOver(&POINT { x: at.x, y: at.y }, *effect);
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if let Some(helper) = &self.helper {
            unsafe { _ = helper.DragLeave() }
        }
        self.finish();
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let data = data.ok()?;
        unsafe {
            let chosen = self.choose(keys, at, *effect);
            let folder = with(self.window, |w| w.drop_on.clone()).flatten();
            let slot = with(self.window, |w| w.slot).flatten();
            let loose = with(self.window, |w| w.loose) == Some(true);
            let paths = self.paths.borrow().clone();
            if let Some(helper) = &self.helper {
                _ = helper.Drop(data, &POINT { x: at.x, y: at.y }, chosen);
            }
            self.finish();
            if loose && chosen != DROPEFFECT_NONE {
                *effect = DROPEFFECT_NONE;
                with(self.window, |w| {
                    let to = w.to_window(POINT { x: at.x, y: at.y });
                    w.place_free(to);
                });
                return Ok(());
            }
            if let Some(slot) = slot {
                *effect = DROPEFFECT_LINK;
                with(self.window, |w| w.place_into(&paths, slot));
                return Ok(());
            }
            // "Moved" would tell the other program to delete its files, while Windows is still busy moving them. So never say that.
            *effect = if chosen == DROPEFFECT_COPY { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            let Some(folder) = folder.filter(|_| chosen != DROPEFFECT_NONE) else { return Ok(()) };
            _ = SetForegroundWindow(self.window);
            if paths.is_empty() {
                if beyond(&folder) {
                    with(self.window, |w| w.only_here());
                    return Ok(());
                }
                shell::drop_with_windows(self.window, data, &folder);
                return Ok(());
            }
            if same_path(&folder, BIN) {
                with(self.window, |w| w.start(Job { kind: Kind::Recycle, paths, ..Default::default() }));
                return Ok(());
            }
            let kind = if chosen == DROPEFFECT_MOVE { Kind::Move } else { Kind::Copy };
            with(self.window, |w| w.start(Job { kind, paths, folder, ..Default::default() }));
        }
        Ok(())
    }
}
