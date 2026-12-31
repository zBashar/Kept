//! Files glide to their new places when the number of columns changes, as while the window is made wider or narrower.
//! Each file keeps how far it still is from its place and how fast it goes, so it can be turned round halfway.

use crate::look::{Rect, rect};
use crate::paint::Grid;
use crate::window::{Tab, Window};
use std::collections::HashMap;

/// How quickly a file is drawn to its place: there in about a quarter of a second, without a jolt and without swinging past.
const PULL: f32 = 20.;

/// What is still missing to the place, and its speed: across, down, and in width.
type Way = [(f32, f32); 3];

/// Which files these are: with other files, or the same in another size, there is nothing to glide from.
type Same = (usize, u64, usize, i32, bool);

#[derive(Default)]
pub struct Flow {
    same: Same,
    grid: Grid,
    scroll: f32,
    /// By file. The titles of the groups come after the last file.
    ways: HashMap<usize, Way>,
    /// The file at the top stays there: which, how far from the top, and the scrolling that was set for it.
    top: Option<(usize, f32, f32)>,
}

fn same(t: &Tab, g: &Grid) -> Same {
    (t.id, t.arrived, t.items.len(), t.view.icons, g.aside || g.details)
}

fn on(way: Option<&Way>, r: Rect) -> Rect {
    let Some(w) = way else { return r };
    let l = r.l + w[0].0;
    rect(l, r.t + w[1].0, l + r.w() + w[2].0, r.b + w[1].0)
}

impl Window {
    /// Before the scrolling of this frame: with other columns, what was at the top of the list stays at the top.
    pub fn hold_top(&mut self, g: &Grid) {
        let mut flow = std::mem::take(&mut *self.flow.borrow_mut());
        let t = self.tab_mut();
        if !g.aside && flow.same == same(t, g) && flow.grid.columns != g.columns && t.scroll > 1. {
            let (file, off) = match flow.top {
                Some((file, off, set)) if (t.scroll_to - set).abs() < 1. => (file, off),
                _ => {
                    let (first, last) = flow.grid.range(t);
                    let down = |i| flow.grid.cell(t, i).1 - t.scroll;
                    let file = (first..last).find(|&i| down(i) > -flow.grid.height / 2.).unwrap_or(first);
                    (file, down(file))
                }
            };
            let to = (g.cell(t, file).1 - off).clamp(0., (g.all - g.seen()).max(0.));
            (t.scroll, t.scroll_to) = (to, to);
            flow.top = Some((file, off, to));
        }
        *self.flow.borrow_mut() = flow;
    }

    /// After the scrolling of this frame: starts, turns and moves on the ways of the files.
    pub fn flow_on(&self, g: &Grid) {
        let t = self.tab();
        let mut flow = self.flow.borrow_mut();
        let now = same(t, g);
        if !self.lively || now != flow.same || now.4 {
            flow.ways.clear();
            flow.top = None;
        } else if flow.grid.columns != g.columns {
            let count = t.items.len();
            let (was, then) = (flow.grid, flow.scroll);
            let old = std::mem::take(&mut flow.ways);
            let before = |r: Rect| rect(r.l, r.t + t.scroll - then, r.r, r.b + t.scroll - then);
            let mut start = |key: usize, from: Rect, to: Rect| {
                let (from, speed) = (on(old.get(&key), from), old.get(&key).copied().unwrap_or_default());
                let gap = [from.l - to.l, from.t - to.t, from.w() - to.w()];
                if gap.iter().any(|d| d.abs() > 0.5) {
                    flow.ways.insert(key, [0, 1, 2].map(|k| (gap[k], speed[k].1)));
                }
            };
            // Those in sight now, those that were, and those still on their way.
            let (a, b) = (was.range(t), g.range(t));
            let mut files: Vec<usize> = (a.0..a.1).chain(b.0..b.1).chain(old.keys().copied().filter(|&i| i < count)).collect();
            files.sort_unstable();
            files.dedup();
            for i in files {
                start(i, before(was.place(t, i)), g.place(t, i));
            }
            for (k, (from, to)) in was.heads(t).iter().zip(g.heads(t)).enumerate() {
                let line = |y: f32| rect(0., y, 0., y);
                start(count + k, line(from.0 - then), line(to.0 - t.scroll));
            }
        }
        (flow.same, flow.grid, flow.scroll) = (now, *g, t.scroll);
        let step = self.step.get();
        let fade = (-PULL * step).exp();
        flow.ways.retain(|_, way| {
            for (far, speed) in way.iter_mut() {
                let pull = *speed + PULL * *far;
                (*far, *speed) = ((*far + pull * step) * fade, (*speed - PULL * pull * step) * fade);
            }
            way.iter().any(|w| w.0.abs() > 0.3 || w.1.abs() > 8.)
        });
        if !flow.ways.is_empty() {
            self.moving.set(true);
        }
    }

    /// Where a file is drawn in this frame.
    pub fn flowing(&self, i: usize, r: Rect) -> Rect {
        on(self.flow.borrow().ways.get(&i), r)
    }

    /// The files to draw: those in sight and those still leaving it. The furthest from their places come first, so
    /// that they pass below the ones that hardly move.
    pub fn in_order(&self, first: usize, last: usize) -> Vec<usize> {
        let flow = self.flow.borrow();
        if flow.ways.is_empty() {
            return (first..last).collect();
        }
        let count = self.tab().items.len();
        let far = |i: &usize| flow.ways.get(i).map_or(0, |w| (w[0].0.abs() + w[1].0.abs()) as i32);
        let mut all: Vec<usize> = (first..last).chain(flow.ways.keys().copied().filter(|&i| i < count && (i < first || i >= last))).collect();
        all.sort_unstable_by_key(|i| (-far(i), *i));
        all
    }
}

/// For the checks: with KEPT_FRAMES set, how far apart the frames were and how long each took, and how long after the last size it was there, goes into that file.
pub fn note(apart: f32, took: f32, wide: f32, columns: usize, sized: f32, goes_on: bool) {
    static TO: std::sync::LazyLock<Option<std::ffi::OsString>> = std::sync::LazyLock::new(|| std::env::var_os("KEPT_FRAMES"));
    static LINES: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let Some(to) = TO.as_ref() else { return };
    let mut lines = LINES.lock().unwrap();
    *lines += &format!("{:.1} {:.1} {wide:.0} {columns} {:.1}\r\n", apart * 1000., took * 1000., sized * 1000.);
    if !goes_on || lines.len() > 20_000 {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(to) {
            _ = f.write_all(lines.as_bytes());
        }
        lines.clear();
    }
}
