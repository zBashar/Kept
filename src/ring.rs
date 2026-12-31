//! The Tab key: it walks through the parts of the window, and the arrow keys go along inside a part. A ring shows
//! where one is. In the settings it reaches everything that can be set.
use crate::describe::{Area, Kind, Part};
use crate::words::{tr, trf};
use crate::field::down;
use crate::look::{Rect, dot, rect};
use crate::sheet::{SHADE, WHEEL};
use crate::window::{Hot, Which, Window, Zone};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// The files themselves, among the parts below.
const FILES: usize = 7;
const SEARCH: usize = 3;
/// From here on each thing in the strip of an Open or Save window is a part of its own.
const STRIP: usize = 20;

/// To which part of the window something belongs. They come in this order.
fn part_of(z: &Zone) -> Option<usize> {
    Some(match z.hot {
        Hot::Tab | Hot::TabAdd => 0,
        Hot::Back | Hot::Forward | Hot::Up | Hot::Refresh | Hot::Places => 1,
        Hot::Address | Hot::Crumb => 2,
        Hot::Search => SEARCH,
        Hot::New | Hot::Cut | Hot::Copy | Hot::Paste | Hot::Rename | Hot::Delete | Hot::Sort | Hot::View | Hot::Tools | Hot::Tool | Hot::More | Hot::Install | Hot::Scope | Hot::BinEmpty | Hot::BinRestore | Hot::Gear | Hot::Preview => 4,
        Hot::Place => 5,
        Hot::Column => 6,
        Hot::ViewList | Hot::ViewGrid | Hot::Restart | Hot::StopWork => 8,
        Hot::Pick => STRIP,
        _ => return None,
    })
}

/// One number for something in the window, for the outside.
fn number(hot: Hot, index: usize) -> usize {
    (hot as usize) << 16 | index & 0xFFFF
}

/// The parts of the settings that keys can reach.
fn reached(p: &Part) -> bool {
    p.kind != Kind::Words || matches!(p.id, WHEEL | SHADE)
}

/// Whether two that follow each other are one row of choices.
fn together(a: &Part, b: &Part) -> bool {
    a.kind == b.kind && (a.kind == Kind::Page || a.kind == Kind::Option && a.about == b.about)
}

impl Window {
    /// Everything with a ring, part by part.
    fn stops(&self) -> Vec<(usize, Vec<Zone>)> {
        let mut parts: std::collections::BTreeMap<usize, Vec<Zone>> = Default::default();
        for z in self.zones.borrow().iter() {
            if let Some(p) = part_of(z) {
                parts.entry(p).or_default().push(*z);
            }
        }
        // As they are read: line by line, not in the order they were drawn.
        for zones in parts.values_mut() {
            zones.sort_by(|a, b| (a.area.t / 30.).round().total_cmp(&(b.area.t / 30.).round()).then(a.area.l.total_cmp(&b.area.l)));
        }
        if let Some(strip) = parts.remove(&STRIP) {
            parts.extend(strip.into_iter().enumerate().map(|(i, z)| (STRIP + i, vec![z])));
        }
        parts.into_iter().collect()
    }

    fn press_stop(&mut self, zone: Zone) {
        self.mouse = dot((zone.area.l + zone.area.r) / 2., (zone.area.t + zone.area.b) / 2.);
        match zone.hot {
            Hot::Address => self.edit_address(),
            Hot::Search => self.edit_search(),
            Hot::Tab => self.show(zone.index),
            _ => self.click(zone),
        }
        self.redraw();
    }

    /// A screen reader pressed something in the window itself.
    pub fn press_told(&mut self, id: usize) {
        if self.looking || self.sharing.is_some() || self.asking.is_some() || self.sheet.is_some() {
            return;
        }
        let zone = self.stops().into_iter().flat_map(|s| s.1).find(|z| number(z.hot, z.index) == id);
        if let Some(z) = zone {
            self.press_stop(z);
        }
    }

    /// Where the keys go to at this moment, if that is not the files.
    pub fn told_at(&self) -> Option<usize> {
        match (self.field, self.ring) {
            (Some(Which::Address), _) => Some(number(Hot::Address, 0)),
            (Some(Which::Search), _) => Some(number(Hot::Search, 0)),
            (Some(Which::Save), _) => Some(number(Hot::Pick, 2)),
            (Some(Which::Extra), _) => Some(number(Hot::Pick, 10 + self.extra_at)),
            (None, Some((hot, index))) if hot != Hot::Set => Some(number(hot, index)),
            _ => None,
        }
    }

    /// Everything the Tab key reaches, with its name, for screen readers.
    pub fn told(&self) -> Vec<(Area, Part)> {
        let mut all = Vec::new();
        for (part, zones) in self.stops() {
            let area = match part {
                0 => Area::Tabs,
                1..=3 => Area::Navigation,
                4 => Area::Tools,
                5 => Area::Places,
                6 => Area::Files,
                _ => Area::Status,
            };
            for z in zones {
                let (kind, name, about, on) = self.told_as(&z);
                all.push((area, Part { id: number(z.hot, z.index), kind, name, about, on, area: z.area, seen: true }));
            }
        }
        all
    }

    fn told_as(&self, z: &Zone) -> (Kind, String, String, bool) {
        let plain = |name: &str| (Kind::Button, name.to_string(), z.tip.to_string(), false);
        let i = z.index;
        match z.hot {
            Hot::Tab => {
                let Some(t) = self.tabs.get(i) else { return plain("") };
                let name = if t.query.is_empty() { self.title_of(&t.path) } else { trf("Search: {}", &[&t.query]) };
                (Kind::Page, name, t.path.clone(), i == self.current)
            }
            Hot::Address => (Kind::Edit, tr("Address").into(), self.tab().path.clone(), false),
            Hot::Search => (Kind::Edit, tr("Search").into(), self.tab().query.clone(), false),
            Hot::Crumb => plain(&self.crumbs.borrow().get(i).map_or(String::new(), |p| self.title_of(p))),
            Hot::Place => self.places.get(i).map_or_else(|| plain(""), |p| (Kind::Button, p.name.clone(), p.path.clone(), false)),
            Hot::Tool => plain(self.tools.get(i).map_or("", |t| &t.name)),
            Hot::Sort => plain(tr("Sort")),
            Hot::View => plain(tr("View")),
            Hot::Tools => plain(tr("Tools")),
            Hot::Install => plain(tr("Install")),
            Hot::BinRestore => plain(tr("Restore")),
            Hot::BinEmpty => plain(tr("Empty the Recycle Bin\u{2026}")),
            Hot::Scope => (Kind::Option, tr(if i == 0 { "This folder" } else { "Whole PC" }).into(), z.tip.into(), self.tab().whole == (i == 1)),
            Hot::Column => plain(&format!("{}: {}", tr("Sort"), [tr("Name"), if self.tab().bin() { tr("Date deleted") } else { tr("Date modified") }, tr("Type"), tr("Size")].get(i).unwrap_or(&""))),
            Hot::Pick => {
                let Some(pick) = &self.pick else { return plain("") };
                match i {
                    0 if pick.button.is_empty() => plain(if pick.save { tr("Save") } else { tr("Open") }),
                    0 => plain(&pick.button),
                    1 => plain(tr("Cancel")),
                    2 => (Kind::Edit, tr(if pick.folders { "Folder:" } else { "File name:" }).into(), String::new(), false),
                    _ => pick.extras.get(i.wrapping_sub(10)).map_or_else(|| plain(""), |e| {
                        // A list and a field have their name in front of them.
                        let before = pick.extras[..i - 10].last().filter(|b| b.kind == crate::extras::Kind::Label).map_or("", |b| &b.text);
                        match e.kind {
                            crate::extras::Kind::Combo => plain(&format!("{before} {}", e.items.get(e.chosen).map_or("", |s| s))),
                            crate::extras::Kind::Field => (Kind::Edit, before.into(), e.text.clone(), false),
                            _ => (Kind::Option, e.text.clone(), String::new(), e.on),
                        }
                    }),
                }
            }
            // "New folder (Ctrl+Shift+N)": the keys are not part of the name.
            _ => plain(z.tip.split(" (").next().unwrap_or("")),
        }
    }

    /// Tab, and Shift+Tab for the other way.
    pub fn tab_key(&mut self, back: bool) -> bool {
        if self.looking || self.sharing.is_some() || self.asking.is_some() || self.sheet.is_some() {
            return false;
        }
        if self.field == Some(Which::Rename) {
            // The next name, as in File Explorer.
            if self.name_is_bad() {
                self.bad_name = true;
                self.redraw();
                return true;
            }
            let (at, count) = (self.tab().focus.unwrap_or(0) as isize, self.tab().items.len() as isize);
            let next = at + if back { -1 } else { 1 };
            self.end_rename(true);
            if (0..count).contains(&next) {
                self.select_only(next as usize);
                self.start_rename(next as usize);
            }
            return true;
        }
        let stops = self.stops();
        let here = match (self.field, self.ring) {
            (Some(Which::Address), _) => 2,
            (Some(Which::Search), _) => SEARCH,
            (Some(Which::Save), _) => stops.iter().find(|s| s.1[0].hot == Hot::Pick && s.1[0].index == 2).map_or(FILES, |s| s.0),
            (Some(Which::Extra), _) => stops.iter().find(|s| s.1[0].hot == Hot::Pick && s.1[0].index == 10 + self.extra_at).map_or(FILES, |s| s.0),
            (None, Some(r)) => stops.iter().find(|s| s.1.iter().any(|z| (z.hot, z.index) == r)).map_or(FILES, |s| s.0),
            _ => FILES,
        };
        let mut order: Vec<usize> = stops.iter().map(|s| s.0).collect();
        order.push(FILES);
        order.sort_unstable();
        let at = order.iter().position(|&p| p == here).unwrap_or(0);
        let to = order[(at + if back { order.len() - 1 } else { 1 }) % order.len()];
        self.focus(None);
        self.ring = None;
        if to == FILES {
            let t = self.tab_mut();
            if t.focus.is_none() && !t.items.is_empty() {
                (t.focus, t.anchor) = (Some(0), Some(0));
            }
            if let Some(f) = self.tab().focus {
                self.reveal(f);
            }
        } else if to == SEARCH {
            self.edit_search();
        } else if let Some((_, zones)) = stops.iter().find(|s| s.0 == to) {
            let current = |z: &&Zone| match z.hot {
                Hot::Tab => z.index == self.current,
                Hot::Place => crate::base::same_path(&self.places[z.index].path, &self.tab().path),
                _ => false,
            };
            let z = *zones.iter().find(current).unwrap_or(&zones[0]);
            match z.hot {
                Hot::Pick if z.index == 2 => self.focus(Some(Which::Save)),
                Hot::Pick if z.index >= 10 && self.extra_is_field(z.index - 10) => self.extra_edit(z.index - 10),
                _ => self.ring = Some((z.hot, z.index)),
            }
        }
        self.redraw();
        true
    }

    /// A key while the ring is on something. Answers whether it was for it.
    pub fn ring_key(&mut self, key: VIRTUAL_KEY, shift: bool) -> bool {
        let Some(ring) = self.ring else { return false };
        // The places at the side go on where they are out of sight.
        if ring.0 == Hot::Place && self.side_most.get() > 0. {
            let there = |i: &usize| !self.places[*i].line;
            let (at, all) = (ring.1.min(self.places.len()), self.places.len());
            let to = match key {
                VK_UP => (0..at).rev().find(there),
                VK_DOWN => (at + 1..all).find(there),
                VK_HOME => (0..all).find(there),
                VK_END => (0..all).rev().find(there),
                _ => None,
            };
            if let Some(to) = to {
                self.ring = Some((Hot::Place, to));
                self.reveal_place(to);
                return true;
            }
        }
        let stops = self.stops();
        let Some((zones, at)) = stops.iter().find_map(|s| s.1.iter().position(|z| (z.hot, z.index) == ring).map(|i| (&s.1, i))) else {
            self.ring = None;
            return false;
        };
        let zone = zones[at];
        let ahead = if crate::words::arabic() { VK_LEFT } else { VK_RIGHT };
        let last = zones.len() - 1;
        let to = match key {
            VK_LEFT | VK_RIGHT if key == ahead => (at + 1).min(last),
            VK_LEFT | VK_RIGHT => at.saturating_sub(1),
            VK_UP => at.saturating_sub(1),
            VK_DOWN => (at + 1).min(last),
            VK_HOME => 0,
            VK_END => last,
            VK_RETURN | VK_SPACE => {
                self.press_stop(zone);
                return true;
            }
            VK_DELETE if zone.hot == Hot::Tab => {
                self.ring = None;
                self.close_tab(zone.index);
                return true;
            }
            VK_APPS | VK_F10 if key == VK_APPS || shift => {
                self.right_click(dot((zone.area.l + zone.area.r) / 2., (zone.area.t + zone.area.b) / 2.));
                self.ring = Some(ring);
                return true;
            }
            VK_ESCAPE => {
                self.ring = None;
                self.redraw();
                return true;
            }
            VK_DELETE => return true, // the files are not meant while the ring is elsewhere
            _ => return false,
        };
        self.ring = Some((zones[to].hot, zones[to].index));
        self.redraw();
        true
    }

    /// The same in the settings. There each setting is a part, and a row of choices is one.
    pub fn sheet_ring_key(&mut self, key: VIRTUAL_KEY) -> bool {
        let parts: Vec<Part> = self.parts.borrow().iter().filter(|p| reached(p)).cloned().collect();
        if parts.is_empty() {
            return false;
        }
        let at = self.ring.filter(|r| r.0 == Hot::Set).and_then(|r| parts.iter().position(|p| p.id == r.1));
        // The first and the last of the row that a part stands in.
        let row = |i: usize| {
            let (mut a, mut b) = (i, i);
            while a > 0 && together(&parts[a - 1], &parts[i]) {
                a -= 1;
            }
            while b + 1 < parts.len() && together(&parts[b + 1], &parts[i]) {
                b += 1;
            }
            (a, b)
        };
        let enter = |i: usize| {
            let (a, b) = row(i);
            (a..=b).find(|&k| parts[k].on).unwrap_or(a)
        };
        if key == VK_TAB {
            let to = match at {
                None => enter(if down(VK_SHIFT) { parts.len() - 1 } else { 0 }),
                Some(i) if down(VK_SHIFT) => enter((row(i).0 + parts.len() - 1) % parts.len()),
                Some(i) => enter((row(i).1 + 1) % parts.len()),
            };
            self.pointed = None;
            self.ring_to(parts[to].id);
            return true;
        }
        let Some(i) = at else { return false };
        let (a, b) = row(i);
        let arrow = matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN);
        let ahead = if crate::words::arabic() { VK_LEFT } else { VK_RIGHT };
        if matches!(parts[i].id, WHEEL | SHADE) && arrow {
            let by = if key == ahead || key == VK_UP { 1. } else { -1. };
            self.nudge_wheel(parts[i].id, matches!(key, VK_LEFT | VK_RIGHT), by);
            return true;
        }
        let to = match key {
            VK_LEFT | VK_RIGHT => if key == ahead { (i + 1).min(b) } else { i.max(a + 1) - 1 },
            VK_UP | VK_DOWN if a == b => {
                self.scroll_sheet(if key == VK_DOWN { 60. } else { -60. });
                return true;
            }
            VK_UP | VK_DOWN => {
                // The one straight above or below, where the choices fill more than one line.
                let middle = |p: &Part| dot((p.area.l + p.area.r) / 2., p.area.t);
                let from = middle(&parts[i]);
                (a..=b)
                    .filter(|&k| if key == VK_DOWN { middle(&parts[k]).y > from.y + 4. } else { middle(&parts[k]).y < from.y - 4. })
                    .min_by(|&x, &y| {
                        let far = |k: usize| (middle(&parts[k]).y - from.y).abs() * 100. + (middle(&parts[k]).x - from.x).abs();
                        far(x).total_cmp(&far(y))
                    })
                    .unwrap_or(i)
            }
            VK_HOME => a,
            VK_END => b,
            VK_RETURN | VK_SPACE => {
                self.set(parts[i].id);
                self.redraw();
                return true;
            }
            _ => return false,
        };
        self.ring_to(parts[to].id);
        true
    }

    /// Puts the ring there and brings it into sight.
    fn ring_to(&mut self, id: usize) {
        self.ring = Some((Hot::Set, id));
        let span = self.spans.borrow().iter().find(|s| s.0 == id).copied();
        if let Some((_, t, b)) = span {
            let (top, bottom) = self.sheet_sight();
            if t < top + 12. {
                self.scroll_sheet(t - top - 12.);
            } else if b > bottom - 12. {
                self.scroll_sheet((b - bottom + 12.).min(t - top - 12.));
            }
        }
        self.redraw();
    }

    /// The ring itself, over everything else.
    pub(crate) fn paint_ring(&self) {
        let Some((hot, index)) = self.ring else { return };
        if self.looking || self.sharing.is_some() || self.asking.is_some() || (hot == Hot::Set) != (self.sheet.is_some() && !self.sheet_out) {
            return;
        }
        let (mut pill, mut out) = (false, 0.);
        let area: Option<Rect> = if hot == Hot::Set {
            self.parts.borrow().iter().find(|p| p.id == index && p.seen).map(|p| {
                pill = matches!(p.kind, Kind::Page | Kind::Option) && p.area.h() < 30.;
                out = if p.kind == Kind::Switch { 7. } else { 3. };
                p.area
            })
        } else {
            self.zones.borrow().iter().rev().find(|z| (z.hot, z.index) == (hot, index)).map(|z| z.area)
        };
        let Some(r) = area else { return };
        let look = &self.look;
        let r = rect((r.l - out).max(2.), (r.t - out).max(2.), (r.r + out).min(self.width - 2.), (r.b + out).min(self.height - 2.));
        // Where it stands around something round, such as the names of the pages, it is round as well.
        let round = if look.radius < 1. { 0. } else if pill { look.round(16.) } else { look.radius + out };
        // Dark and light together, so that it is seen on every colour.
        self.canvas.stroke(r.inset(-1., -1.), crate::look::alpha(look.card, 0.8), round + 1., 1.);
        self.canvas.stroke(r, look.text, round, 2.);
    }
}
