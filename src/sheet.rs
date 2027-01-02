//! The settings: a sheet at the side of the window. The window beside it stays as it is, so every change shows at once.
//! Each setting says in one line what it does.
use crate::describe::{Kind, Part};
use crate::app::*;
use crate::look::*;
use crate::menus;
use crate::paint::{FOLDER_LOOKS, FOLDER_YELLOW};
use crate::window::*;
use crate::words::{tr, trf};
use crate::explorer;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct Sheet {
    pub page: usize,
    pub scroll: f32,
    /// How tall everything on the page was when it was last drawn.
    pub tall: std::cell::Cell<f32>,
    /// The next keys pressed become the keys that open Kept.
    pub listening: bool,
    /// A button that was pressed once and is done when it is pressed again; and the backups there are.
    pub sure: Option<usize>,
    pub backups: Vec<(String, String)>,
}

pub const PAGES: [&str; 5] = ["Style", "Files", "Windows", "Tools", "About"];
const WIDE: f32 = 420.;
/// Numbers for `Window::slide`: the sheet itself, and from there on one for each switch.
pub(crate) const SLIDE_SHEET: usize = 9000;
const SLIDE_SWITCH: usize = 9100;
const SLIDE_PAGES: usize = 9020;
const SLIDE_TILE: usize = 9_000_000;
const HEAD: f32 = 96.;
/// The room of the version and its button, under every page.
const FOOT: f32 = 56.;
/// Below this height of the window the settings keep only what is needed.
const LOW: f32 = 290.;

// What can be pressed, by number.
const CLOSE: usize = 1;
const PAGE: usize = 10;
const LIGHT: usize = 34;
const OWN_COLOUR: usize = 40;
const BEFORE: usize = 45;
/// The colour wheel, and the slider beside it for lighter and darker. Both are held and drawn along.
pub(crate) const WHEEL: usize = 60;
pub(crate) const SHADE: usize = 61;
const UNIVERSAL: usize = 80;
const FOLDER: usize = 90;
const FONT: usize = 100; // as Windows, another
const SIZE: usize = 110;
const ROOM: usize = 120;
const LANGUAGE: usize = 130;
const MOTION: usize = 140;
const PRESET: usize = 150; // one for each style, with room for more
/// Those someone made come right after the eight.
const MADE: usize = PRESET + crate::kit::STYLES.len();
const MOST: usize = 200 - MADE;
const HIDDEN: usize = 200;
const EXTENSIONS: usize = 201;
const SIZES: usize = 202;
const PREVIEW: usize = 203;
const FIND: usize = 204;
const REPLACE: usize = 300;
const WIN_E: usize = 301;
const HOTKEY: usize = 302; // none, two ready ones, one's own
const EVERYWHERE: usize = 308;
const DIALOGS: usize = 309;
const TOOLS_FOLDER: usize = 400;
const KEYS: usize = 401;
const UPDATE: usize = 500;
const TESTS: usize = 501;
const DONATE: usize = 502;
const BACKUP: usize = 510;
const RESET: usize = 511; // the settings, everything
const BRING: usize = 520; // one of the backups there are

/// Words of the settings, for screen readers, are numbered from here on.
pub(crate) const WORDS: usize = 20000;

const READY_KEYS: [&str; 2] = ["Ctrl+Alt+E", "Ctrl+Alt+K"];
const TEXT_SIZES: [(f32, &str); 5] = [(0.9, "Small"), (1., "Normal"), (1.1, "Large"), (1.25, "Larger"), (1.5, "Largest")];

/// The looks from before each change, the newest last: "Undo" goes back through them.
static WORN: std::sync::Mutex<Vec<crate::kit::Own>> = std::sync::Mutex::new(Vec::new());

/// A style, a colour or light and dark is chosen, and what was there before can be had back.
fn choose(look: Option<&str>, colour: Option<Option<u32>>, dark: Option<Option<bool>>) {
    let was = app().settings.theme.kit.clone();
    menus::restyle(|t| t.choose(look, colour, dark));
    remember(was);
}

/// The same for a style someone made.
fn choose_made(made: &crate::kit::Made) {
    let was = app().settings.theme.kit.clone();
    menus::restyle(|t| t.kit.chose_made(made, false));
    remember(was);
}

fn remember(was: crate::kit::Own) {
    let now = app().settings.theme.kit.clone();
    if (&was.look, was.colour, was.dark, was.worn()) != (&now.look, now.colour, now.dark, now.worn()) {
        let mut worn = WORN.lock().unwrap();
        worn.push(was);
        if worn.len() > 30 {
            worn.remove(0);
        }
    }
}

/// The styles someone made and saved, in Dockt for now, and the one that is worn where it is not among them.
/// Read from the disk once a second at most: this is asked many times while something moves.
fn made() -> Vec<crate::kit::Made> {
    thread_local! { static SEEN: std::cell::RefCell<(u64, Vec<crate::kit::Made>)> = const { std::cell::RefCell::new((0, Vec::new())) }; }
    let mut all = SEEN.with_borrow_mut(|seen| {
        let now = crate::base::ticks();
        if seen.0 == 0 || now.wrapping_sub(seen.0) > 1000 {
            *seen = (now, crate::kit::saved());
        }
        seen.1.clone()
    });
    if let Some(worn) = app().settings.theme.kit.worn() {
        if !all.iter().any(|m| m.name == worn.name) {
            all.insert(0, worn.clone());
        }
    }
    all.truncate(MOST);
    all
}

/// Where the next line of the sheet goes.
struct Pen<'a> {
    w: &'a Window,
    l: f32,
    r: f32,
    y: f32,
}

impl Pen<'_> {
    /// Notes a part for whoever asks what the settings are made of.
    fn part(&self, id: usize, kind: Kind, name: &str, about: &str, on: bool, area: Rect) {
        self.w.parts.borrow_mut().push(Part { id, kind, name: name.into(), about: about.into(), on, area, seen: true });
    }

    /// The same for words that cannot be pressed.
    fn reads(&self, name: &str, about: &str, area: Rect) {
        let id = WORDS + self.w.parts.borrow().len();
        self.part(id, Kind::Words, name, about, false, area);
    }

    fn heading(&mut self, text: &str) {
        self.y += 8. * self.w.canvas.large.get();
        self.reads(text, "", rect(self.l, self.y, self.r, self.y + 22.));
        self.w.canvas.text(&self.w.look.titled(text), rect(self.l, self.y, self.r, self.y + 22.), Font::Strong, self.w.look.text);
        self.y += 30.;
    }

    /// The name of a setting and one line on what it does. Answers how tall the two were.
    fn words(&self, title: &str, about: &str, right: f32) -> f32 {
        let (c, look) = (&self.w.canvas, &self.w.look);
        let line = 20. * c.large.get();
        c.text(title, rect(self.l, self.y, right, self.y + line), Font::Body, look.text);
        if about.is_empty() {
            return line + 2.;
        }
        let tall = c.tall(about, Font::Small, right - self.l).max(16.);
        c.text_in(about, rect(self.l, self.y + line + 1., right, self.y + line + 2. + tall), Font::Small, look.dim, Align::Left, true);
        line + 5. + tall
    }

    fn toggle(&mut self, id: usize, title: &str, about: &str, on: bool) {
        let (c, look) = (&self.w.canvas, &self.w.look);
        let tall = self.words(title, about, self.r - 58.);
        let s = rect(self.r - 42., self.y + 2., self.r, self.y + 24.);
        let over = self.w.is(Hot::Set, id);
        // The knob slides across and stretches a little on the way, and the colour comes with it.
        let to = if on { 1. } else { 0. };
        let far = if look.damping < 1. { self.w.settle(SLIDE_SWITCH + id, to) } else { self.w.glide(SLIDE_SWITCH + id, to, to, 0.14) };
        let round = if look.radius == 0. { 0. } else { 11. };
        c.fill(s, if over { look.hover } else { look.field }, round);
        c.fill(s, fade(look.accent, far.clamp(0., 1.)), round);
        c.stroke(s, if far < 0.5 { fade(look.field_line, 1. - far * 2.) } else { fade(look.accent_edge, far.min(1.) * 2. - 1.) }, round, 1.);
        let knob = dot(s.l + 11. + (s.r - s.l - 22.) * far, s.t + 11.);
        let (size, stretch) = (if over { 7. } else { 6. }, (far * (1. - far)).max(0.) * if look.lens { 2. * crate::lens::STRETCH * 12. } else { 10. });
        let ink = if far > 0.5 { look.on_accent } else { look.dim };
        c.fill(rect(knob.x - size - stretch, knob.y - size, knob.x + size + stretch, knob.y + size), ink, if look.radius == 0. { 0. } else { size });
        self.w.add(Hot::Set, rect(self.l - 6., self.y - 4., self.r + 6., self.y + tall), id, "");
        self.part(id, Kind::Switch, title, about, on, rect(self.l, self.y, self.r, self.y + tall));
        self.y += tall + 12.;
    }

    /// One of several, as small buttons in a row that goes on below when it is full.
    fn choice(&mut self, first: usize, title: &str, about: &str, names: &[&str], now: Option<usize>) {
        if !title.is_empty() {
            self.reads(title, about, rect(self.l, self.y, self.r, self.y + 20.));
            self.y += self.words(title, about, self.r) + 4.;
        }
        let mut x = self.l;
        for (i, name) in names.iter().enumerate() {
            let wide = self.w.canvas.measure(name, Font::Small) + 22.;
            if x + wide > self.r && x > self.l {
                x = self.l;
                self.y += 32.;
            }
            // Where none is ever the chosen one they are buttons.
            let kind = if matches!(first, RESET | BRING) { Kind::Button } else { Kind::Option };
            // "Match Windows" stands under three settings: which one is said with it.
            let told = if title.is_empty() || first == RESET { name.to_string() } else { format!("{title}: {name}") };
            self.part(first + i, kind, &told, title, now == Some(i), rect(x, self.y, x + wide, self.y + 26.));
            x = self.w.pill(Hot::Set, first + i, name, x, self.y, now == Some(i), "") + 6.;
        }
        self.y += 26. + 16.;
    }

    /// One colour for everything, from a wheel. What it needs to be read on this style is worked out from it.
    fn wheel(&mut self, own: Option<u32>) {
        let (c, look) = (&self.w.canvas, &self.w.look);
        self.reads(tr("Colour"), "", rect(self.l, self.y, self.r, self.y + 20.));
        self.y += self.words(tr("Colour"), tr("For buttons, switches and what is chosen. Words on it and beside it are made light or dark by themselves, so that they always read."), self.r) + 8.;
        let size = 148.;
        let round = rect(self.l, self.y, self.l + size, self.y + size);
        let now = own.unwrap_or(crate::look::number(look.accent));
        let (turn, out, light) = self.w.on_wheel(own);
        let middle = dot((round.l + round.r) / 2., (round.t + round.b) / 2.);
        if let Some(b) = self.w.wheel_picture() {
            c.image(&b, round, 1.);
        }
        c.ring(middle, size / 2. - 0.5, look.field_line, 1.);
        let a = turn * std::f32::consts::TAU;
        let at = dot(middle.x + a.cos() * out * (size / 2. - 8.), middle.y + a.sin() * out * (size / 2. - 8.));
        let big = if self.w.hold == Hold::Wheel || self.w.is(Hot::Set, WHEEL) { 9.5 } else { 8. };
        c.circle(at, big + 1.5, rgb(0, 0.45));
        c.circle(at, big, rgb(0xFFFFFF, 1.));
        c.circle(at, big - 2.5, rgb(now, 1.));
        self.w.add(Hot::Set, round, WHEEL, "");
        self.part(WHEEL, Kind::Words, &trf("Colour wheel: {}", &[&format!("#{now:06X}")]), "", false, round);

        // Beside it: what the colour is now, how it reads, and the way back.
        let x = round.r + 20.;
        let sample = rect(x, round.t, self.r, round.t + 32.);
        c.fill(sample, look.accent, look.radius);
        c.stroke(sample, look.accent_edge, look.radius, 1.);
        c.text_in(&format!("#{now:06X}"), sample, Font::Body, look.on_accent, Align::Center, false);
        c.text(tr("Words in this colour"), rect(x, round.t + 36., self.r, round.t + 60.), Font::Small, look.accent_text);
        // Lighter and darker.
        let bar = rect(x, round.t + 76., self.r, round.t + 88.);
        let steps = 24;
        for i in 0..steps {
            let part = |i: usize| bar.l + bar.w() * i as f32 / steps as f32;
            c.fill(rect(part(i), bar.t, part(i + 1) + 0.5, bar.b), rgb(crate::colour::wheel(turn, out, (i as f32 + 0.5) / steps as f32), 1.), 0.);
        }
        c.stroke(bar, look.field_line, 0., 1.);
        let knob = dot(bar.l + bar.w() * light.clamp(0., 1.), (bar.t + bar.b) / 2.);
        c.circle(knob, 9.5, rgb(0, 0.45));
        c.circle(knob, 8., rgb(0xFFFFFF, 1.));
        c.circle(knob, 5.5, rgb(now, 1.));
        self.w.add(Hot::Set, rect(bar.l - 8., bar.t - 8., bar.r + 8., bar.b + 8.), SHADE, "");
        self.part(SHADE, Kind::Words, tr("Lighter or darker"), &format!("{}%", (light.clamp(0., 1.) * 100.).round()), false, bar.inset(-8., -8.));
        self.w.wheel_places.set((rect(middle.x, middle.y, middle.x + size / 2. - 8., 0.), bar));
        if own.is_some() {
            self.part(OWN_COLOUR, Kind::Button, tr("Reset colour"), "", false, rect(x, round.t + 112., self.r, round.t + 138.));
            self.w.pill(Hot::Set, OWN_COLOUR, tr("Reset colour"), x, round.t + 112., false, tr("Back to the colour of the style"));
        }
        self.y += size + 18.;
    }

    /// Small pictures to choose from, with a name below each.
    fn tiles(&mut self, first: usize, title: &str, about: &str, names: &[&str], now: Option<usize>, draw: impl Fn(usize, Rect)) {
        let (c, look) = (&self.w.canvas, &self.w.look);
        self.reads(title, about, rect(self.l, self.y, self.r, self.y + 20.));
        self.y += self.words(title, about, self.r) + 6.;
        let (gap, tile) = (8., 56. + 18. * c.large.get());
        // Up to five stand on one line, up to twelve on two and more on three, so that each stays large enough to tell apart.
        let each = if first == MADE { 4 } else { names.len().div_ceil(match names.len() {
            0..=5 => 1,
            6..=12 => 2,
            _ => 3,
        }) };
        let wide = ((self.r - self.l + gap) / each as f32 - gap).floor();
        for (i, name) in names.iter().enumerate() {
            if i > 0 && i % each == 0 {
                self.y += tile + 8.;
            }
            let x = self.l + (i % each) as f32 * (wide + gap);
            let r = rect(x, self.y, x + wide, self.y + 52.);
            let (on, pointed) = (now == Some(i), (PRESET..=MADE).contains(&first) && self.w.pointed == Some(first - PRESET + i));
            let over = self.w.is(Hot::Set, first + i) || pointed;
            let up = if over && !on { 2. } else { 0. };
            let lift = self.w.glide(SLIDE_TILE + first + i, up, up, 0.14);
            let r = rect(r.l, r.t - lift, r.r, r.b - lift);
            let round = if look.radius < 1. { 0. } else { (look.radius + 2.).min(10.) };
            let cut = c.within(r, round);
            draw(i, r);
            if cut {
                c.whole();
            }
            c.stroke(r, if on { look.accent } else if pointed { look.text } else if over { look.dim } else { look.field_line }, round, if on || pointed { 2. } else { 1. });
            let name = &if on { format!("✓ {name}") } else { name.to_string() };
            c.text_in(name, rect(x - 4., self.y + 56., x + wide + 4., self.y + tile), Font::Small, if on { look.text } else { look.dim }, Align::Center, false);
            self.w.add(Hot::Set, rect(x, self.y, x + wide, self.y + tile), first + i, "");
            self.part(first + i, Kind::Option, names[i], title, now == Some(i), rect(x, self.y, x + wide, self.y + tile));
        }
        self.y += tile + 14.;
    }

    /// Something to do, as a button below its words.
    fn action(&mut self, id: usize, title: &str, about: &str, label: &str) {
        let (c, look) = (&self.w.canvas, &self.w.look);
        self.y += self.words(title, about, self.r) + 4.;
        // The tea has its cup in front of the words.
        let sign = if id == DONATE { 24. } else { 0. };
        let r = rect(self.l, self.y, self.l + c.measure(label, Font::Body) + 28. + sign, self.y + 30.);
        let held = self.w.held(Hot::Set, id);
        let shape = if held { crate::paint::pressed(r) } else { r };
        c.fill(shape, if held { look.press } else if self.w.is(Hot::Set, id) { look.hover } else { look.field }, look.radius);
        c.stroke(shape, look.field_line, look.radius, 1.);
        if id == DONATE {
            c.tea(rect(r.l + 12., r.t, r.l + 12. + 18., r.b), 18., look.text);
        }
        c.text_in(label, rect(r.l + sign, r.t, r.r, r.b), Font::Body, look.text, Align::Center, false);
        self.w.add(Hot::Set, r, id, "");
        self.part(id, Kind::Button, label, about, false, r);
        self.y += 30. + 16.;
    }

    /// Words only, for what cannot be set but should be known.
    fn note(&mut self, title: &str, about: &str) {
        let from = self.y;
        self.y += self.words(title, about, self.r) + 10.;
        self.reads(title, about, rect(self.l, from, self.r, self.y - 10.));
    }
}

impl Window {
    pub fn toggle_sheet(&mut self) {
        // It leaves the way it came, a little quicker; asked for again on its way out, it turns round.
        if self.sheet.is_some() {
            self.sheet_out = !self.sheet_out;
            self.point_at(None);
        } else {
            self.slides.borrow_mut().remove(&SLIDE_SHEET);
            self.on_files = false;
            (self.sheet, self.sheet_out) = (Some(Sheet { page: 0, scroll: 0., tall: Default::default(), listening: false, sure: None, backups: crate::backup::made() }), false);
        }
        self.redraw();
    }

    /// On the very first start the settings are open, so that nobody has to look for them.
    pub fn welcome(&mut self) {
        let first = {
            let mut a = app();
            // Also once for a copy from before version 1.0.1 (out on 24 December 2026, 00:47 world time), where this
            // was off without anybody having chosen so.
            let first = !a.settings.seen || (!a.settings.offered && !explorer::is_on() && crate::settings::older_than(1_798_073_219));
            if !a.settings.seen || !a.settings.offered {
                (a.settings.seen, a.settings.offered) = (true, true);
                a.settings.save();
            }
            // Kept has a new icon: Windows is told once, so that the taskbar and the Start menu let go of the old one.
            if a.settings.icon < 2 {
                a.settings.icon = 2;
                a.settings.save();
                unsafe { windows::Win32::UI::Shell::SHChangeNotify(windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED, windows::Win32::UI::Shell::SHCNF_IDLIST, None, None) }
            }
            first
        };
        let updated = {
            let mut a = app();
            let updated = std::mem::take(&mut a.settings.after_update);
            if updated {
                a.settings.save();
            }
            updated
        };
        if updated {
            // Back from an update that was asked for in the settings: they are open again, on the page it was asked on.
            self.sheet = Some(Sheet { page: PAGES.len() - 1, scroll: 0., tall: Default::default(), listening: false, sure: None, backups: crate::backup::made() });
            self.say(&trf("Kept is now version {}", &[crate::VERSION]), true);
            return;
        }
        if first && std::env::var_os("KEPT_QUIET").is_none() {
            // A new copy takes the place of File Explorer at once, Win+E included, and says so with the
            // switch in sight. A copy that was here before keeps what its owner chose.
            self.toggle_sheet();
            let chosen = app().settings.chosen;
            if chosen {
                // The installer asked already, and its answer stands.
            } else if explorer::turn_on() {
                crate::dialogs::sync(crate::dialogs::wanted());
                let settings = app().settings.clone();
                std::thread::spawn(move || crate::start::sync(&settings));
                if let Some(sheet) = &mut self.sheet {
                    sheet.page = 2;
                }
                self.say(tr("Kept now opens in place of File Explorer, also with Win+E. The first switch here turns that off."), true);
            }
        }
    }

    pub fn scroll_sheet(&mut self, by: f32) {
        let (head, foot) = self.sheet_ends();
        let room = self.height - TITLE - head - foot - self.sheet_gap();
        if let Some(s) = &mut self.sheet {
            s.scroll = (s.scroll + by).clamp(0., (s.tall.get() - room).max(0.));
        }
        self.redraw();
    }

    /// Whether the sheet is a piece of its own with room around it. In the others it is a wall at the window's edge.
    fn floats(&self) -> bool {
        self.look.frost || self.look.mac || self.look.kashkool
    }
    fn sheet_gap(&self) -> f32 {
        if self.look.kashkool { 12. } else if self.floats() { 8. } else { 0. }
    }

    /// In a small window they take all of it.
    fn sheet_wide(&self) -> f32 {
        let all = self.width - 2. * self.sheet_gap();
        let wide = WIDE * (1. + (self.canvas.large.get() - 1.) * 0.6);
        if all < wide + 60. { all } else { wide }
    }

    /// How high the head and the foot stand. In a very low window the names of the pages take the place of the title,
    /// and the foot is found at the end of the page, so that something of the page itself is always seen.
    fn sheet_ends(&self) -> (f32, f32) {
        if self.height < LOW { (44., 0.) } else { (HEAD, FOOT) }
    }

    /// Where the settings lie once they are open.
    pub(crate) fn sheet_place(&self) -> Rect {
        let (wide, gap) = (self.sheet_wide(), self.sheet_gap());
        rect(self.width - wide - gap, TITLE, self.width - gap, self.height - gap)
    }

    pub(crate) fn paint_sheet(&self) {
        let (c, look) = (&self.canvas, &self.look);
        let Some(sheet) = &self.sheet else { return };
        let wide = self.sheet_wide();
        let gap = self.sheet_gap();
        let shown = self.arrive(SLIDE_SHEET, !self.sheet_out);
        // In some styles it comes in from its edge, whole; in the others it grows or rises where it stands.
        // Where Windows has movement turned off it fades.
        let slides = self.lively && (!self.floats() || look.lens) && !look.aero;
        let aside = if slides { (1. - shown) * (wide + 8. + gap) } else { 0. };
        let all = rect(self.width - wide + aside - gap, TITLE, self.width + aside - gap, self.height - gap);
        let veiled = !slides && shown < 1. && self.slides.borrow().get(&SLIDE_SHEET).is_some_and(|p| *p < 1.);
        if !slides && self.lively {
            // It grows out of the button it belongs to.
            let (from, left) = (dot(all.r - 60., all.t), 1. - shown);
            let to = if look.kashkool { dot(from.x + look.slide * left, from.y + look.slide * left) } else { dot(from.x, from.y + look.slide * left) };
            c.zoom(from, to, look.from + (1. - look.from) * shown);
        }
        if veiled {
            c.veil(rect(all.l - 20., all.t - 8., self.width + 20., self.height + 20.), (shown * 1.4).clamp(0., 1.));
        }
        // Nothing below the sheet is pressed through it.
        self.add(Hot::Sheet, all, 0, "");
        if look.lens {
            if !c.pane(all, look.panel_radius) {
                c.fill(all, look.card, look.panel_radius);
                c.stroke(all, look.line, look.panel_radius, 1.);
            }
        } else if self.floats() {
            if look.kashkool {
                c.fill(rect(all.l + 8., all.t + 8., all.r + 8., all.b + 8.), look.panel_line, 0.);
            } else {
                for i in 1..5 {
                    c.fill(all.inset(-(i as f32) * 2., -(i as f32) * 2.), rgb(0, if look.dark { 0.07 } else { 0.025 }), look.panel_radius + i as f32 * 2.);
                }
            }
            c.fill(all, look.card, look.panel_radius);
            if look.grain > 0. {
                c.push(all.inset(6., 6.));
                c.grain(rect(0., 0., self.width, self.height), look.grain);
                c.pop();
            }
            c.stroke(all, look.panel_line, look.panel_radius, look.edge);
        } else {
            c.fill(rect(all.l - 6., all.t, all.l, all.b), rgb(0, if look.dark { 0.18 } else { 0.06 }), 0.);
            c.fill(all, look.card, 0.);
            c.line(dot(all.l + look.edge / 2., all.t), dot(all.l + look.edge / 2., all.b), look.panel_line, look.edge);
        }
        let (l, r) = (all.l + 20., all.r - 20.);
        let (head, foot) = self.sheet_ends();
        let all = rect(all.l, all.t, all.r, all.b - foot);

        let (settings, on) = {
            let a = app();
            (a.settings.clone(), explorer::is_on())
        };
        let t = &settings.theme;
        let top = all.t + head;
        self.parts.borrow_mut().clear();
        let mut p = Pen { w: self, l, r, y: top + 10. - sheet.scroll };
        c.push(rect(all.l + look.edge, top, all.r - look.edge, all.b));
        match sheet.page {
            0 => {
                let worn = t.kit.worn();
                let preset = if worn.is_none() { crate::kit::find(&t.kit.look).map(|f| f.0) } else { None };
                let names: Vec<&str> = crate::kit::STYLES.iter().map(|p| crate::words::style(p.name)).collect();
                if !WORN.lock().unwrap().is_empty() {
                    let label = tr("Undo");
                    p.part(BEFORE, Kind::Button, label, tr("Back to the style before (Ctrl+Z)"), false, rect(r - c.measure(label, Font::Small) - 22., p.y - 4., r, p.y + 22.));
                    self.pill(Hot::Set, BEFORE, label, r - c.measure(label, Font::Small) - 22., p.y - 4., false, tr("Back to the style before (Ctrl+Z)"));
                }
                p.tiles(PRESET, tr("Style"), tr("The same styles as in Dockt, Typt and Snipt. Kept goes with the others until you choose one here."), &names, preset, |i, r| {
                    self.little(&crate::kit::Own { look: crate::kit::STYLES[i].name.into(), dark: Some(look.dark), ..Default::default() }, r)
                });
                let own = made();
                if !own.is_empty() {
                    let names: Vec<&str> = own.iter().map(|m| if m.name.is_empty() { tr("Unnamed") } else { m.name.as_str() }).collect();
                    let on = worn.and_then(|w| own.iter().position(|m| m.name == w.name));
                    p.tiles(MADE, tr("Your own styles"), tr("Made in Dockt. A new one is here as soon as it is saved there."), &names, on, |i, r| {
                        let m = &own[i];
                        self.little(&crate::kit::Own { look: m.base.clone(), colour: m.colour, dark: m.dark.or(Some(windows_dark_now())), made: Some(m.clone()), ..Default::default() }, r)
                    });
                }
                p.action(UNIVERSAL, tr("All your apps"), tr("Gives this style, its colour and light or dark to all Kashkool programs on this PC."), tr("Make it universal"));
                p.choice(LIGHT, tr("Light or dark"), "", &[tr("Match Windows"), tr("Light"), tr("Dark")], Some(match t.kit.dark {
                    None => 0,
                    Some(false) => 1,
                    Some(true) => 2,
                }));
                p.wheel(t.kit.colour);
                let folders: Vec<&str> = FOLDER_LOOKS.iter().map(|n| tr(n)).collect();
                p.tiles(FOLDER, tr("Folders"), tr("How folders are drawn. Their colours stay yours to give with a right-click."), &folders, Some(t.folder), |i, r| {
                    let box_ = rect((r.l + r.r) / 2. - 20., r.t + 6., (r.l + r.r) / 2. + 20., r.t + 46.);
                    if i != 4 {
                        self.draw_folder_as(i, box_, if i == 2 { look.accent } else { rgb(FOLDER_YELLOW, 1.) }, 1., &[]);
                    } else {
                        c.icon(0xE8B7, box_, 26., look.dim);
                    }
                });
                p.choice(FONT, tr("Font"), &trf("Any font installed on this PC, for English and Arabic alike. Now: {}", &[if t.font.is_empty() { tr("Match Windows") } else { &t.font }]), &[tr("Match Windows"), tr("Choose a font\u{2026}")], t.font.is_empty().then_some(0));
                let sizes: Vec<&str> = TEXT_SIZES.iter().map(|s| tr(s.1)).collect();
                p.choice(SIZE, tr("Text size"), "", &sizes, TEXT_SIZES.iter().position(|s| (s.0 - t.text).abs() < 0.02));
                p.choice(ROOM, tr("Spacing"), tr("How much air there is between the lines of a list."), &[tr("Tight"), tr("Normal"), tr("Roomy")], Some(t.room));
                p.choice(LANGUAGE, tr("Language"), tr("Arabic turns the whole window around, from right to left."), &[tr("Match Windows"), "English", "العربية"], Some(match settings.language.as_str() {
                    "en" => 1,
                    "ar" => 2,
                    _ => 0,
                }));
            }
            1 => {
                p.toggle(HIDDEN, tr("Show hidden files"), tr("Files that Windows and programs keep out of sight. Shown paler than the others."), settings.hidden);
                p.toggle(EXTENSIONS, tr("Show file endings"), tr("The letters after the dot, such as .png or .pdf, which say what kind of file it is."), settings.extensions);
                p.toggle(SIZES, tr("Folder sizes"), tr("Counts how much is inside every folder. Takes a moment in large folders."), settings.sizes);
                p.toggle(PREVIEW, tr("Preview at the side"), tr("Shows the selected file large beside the list. Also Alt+P."), self.preview);
                p.toggle(FIND, tr("Instant search of the whole PC"), tr("Kept keeps a list of every file name so that a search answers at once. Off: only the open folder is searched."), settings.find);
            }
            2 => {
                p.toggle(REPLACE, tr("Kept in place of File Explorer"), tr("Folders opened anywhere in Windows open in Kept: from the desktop, from programs, from Show in folder."), on);
                p.toggle(WIN_E, tr("Win+E opens Kept"), tr("The keys that normally open File Explorer."), settings.win_e || on);
                let own = !settings.hotkey.is_empty() && !READY_KEYS.contains(&settings.hotkey.as_str());
                let last = if sheet.listening { tr("Press the keys now\u{2026}").to_string() } else if own { settings.hotkey.clone() } else { tr("Your own\u{2026}").to_string() };
                p.choice(
                    HOTKEY,
                    tr("Keys that open Kept from anywhere"),
                    tr("Works in every program. For your own, press the last button and then the keys, with Ctrl or Alt among them."),
                    &[tr("None"), READY_KEYS[0], READY_KEYS[1], &last],
                    Some(if sheet.listening || own { 3 } else { READY_KEYS.iter().position(|k| *k == settings.hotkey).map_or(0, |i| i + 1) }),
                );
                p.toggle(
                    DIALOGS,
                    tr("Kept for Open and Save windows"),
                    tr("When a program asks for a file, only Kept shows: choose the file there. Esc cancels, and one button brings the window of Windows instead. On by itself while Kept is in the place of File Explorer."),
                    if settings.dialogs_chosen { settings.dialogs } else { explorer::is_on() },
                );
                p.action(EVERYWHERE, tr("Make Kept the default everywhere"), tr("Turns on all of the above that take the place of Windows' own, in one press."), tr("Use Kept everywhere"));
                p.note(
                    tr("Where Windows does not let go"),
                    tr("The Control Panel stays with Windows. So does the File Explorer button on the taskbar: unpin it and pin Kept there instead. Programs that run as administrator keep their own Open and Save windows."),
                );
            }
            3 => {
                p.heading(tr("Linked tools"));
                for tool in &self.tools {
                    let row = rect(p.l, p.y, p.r, p.y + 34.);
                    c.fill(row, look.field, look.radius);
                    self.draw_tool(tool, rect(row.l + 6., row.t, row.l + 34., row.b));
                    c.text(&tool.name, rect(row.l + 40., row.t, row.r - 130., row.b), Font::Body, look.text);
                    let does = if tool.actions.len() == 1 { tr("1 action").into() } else { trf("{} actions", &[&tool.actions.len().to_string()]) };
                    p.reads(&tool.name, &does, row);
                    c.text_in(&does, rect(row.r - 130., row.t, row.r - 10., row.b), Font::Small, look.dim, Align::Right, false);
                    p.y += 40.;
                }
                if self.tools.is_empty() {
                    p.note(tr("No tool was found yet"), tr("Snipt, Typt, Dockt and Kashkool show up here once they are on this PC."));
                }
                p.y += 6.;
                p.note(tr("How they work together"), tr("Each tool has its own button above the files. What you selected goes straight to the tool."));
                p.note(tr("Good to know"), tr("Right-click files to pack them into a ZIP or 7z, or to send them to a phone. Copy a link and press Ctrl+V in a folder: Kept downloads the file."));
                p.action(TOOLS_FOLDER, tr("Add a tool of your own"), tr("Every tool is one small text file in a folder. A new file there becomes a new button."), tr("Open the folder"));
                p.action(KEYS, tr("Your own shortcuts"), tr("A text file with one line for each shortcut, such as F9 = Open: C:\\Work."), tr("Open the list"));
            }
            _ => {
                p.y += 8.;
                if crate::update::tester(settings.tests) {
                    p.toggle(TESTS, tr("Test versions"), tr("Get changes early, before they are released to everyone. They can have rough edges."), settings.tests);
                }
                p.action(BACKUP, tr("Backup"), tr("Settings, folder colours, tags, shortcuts and tools in one file in Documents. A backup in Documents or Downloads can be restored here."), tr("Save a backup"));
                let sure = |id: usize, words: String| if sheet.sure == Some(id) { tr("Press again").to_string() } else { words };
                let made: Vec<String> = sheet.backups.iter().enumerate().map(|(i, b)| sure(BRING + i, b.1.clone())).collect();
                if !made.is_empty() {
                    p.choice(BRING, tr("Restore from a backup"), tr("Kept restarts. Your current settings are saved first."), &made.iter().map(|m| m.as_str()).collect::<Vec<_>>(), None);
                }
                let both = [sure(RESET, tr("Reset settings").into()), sure(RESET + 1, tr("Reset everything").into())];
                p.choice(RESET, tr("Reset"), tr("Folder colours and tags stay when only the settings are reset. A backup is saved first."), &[&both[0], &both[1]], None);
                p.note(tr("Privacy"), tr("Kept is free. It collects nothing about you, and only asks GitHub whether there is a new version."));
                // The one place where giving is mentioned: last on the last page, and nowhere else.
                p.action(DONATE, tr("Support Kept"), tr("Kept is free, and a cup of tea helps."), tr("Buy me a cup of tea"));
            }
        }
        if foot == 0. {
            self.paint_version(l, r, rect(all.l, p.y, all.r, p.y + FOOT));
            p.y += FOOT - 20.;
        }
        c.pop();
        sheet.tall.set(p.y + sheet.scroll - top + 20.);
        *self.spans.borrow_mut() = self.parts.borrow().iter().map(|p| (p.id, p.area.t, p.area.b)).collect();
        for part in self.parts.borrow_mut().iter_mut() {
            let cut = rect(part.area.l, part.area.t.max(top), part.area.r, part.area.b.min(all.b));
            part.seen = cut.b > cut.t;
            if part.seen {
                part.area = cut;
            }
        }
        // Whatever scrolled out of sight cannot be pressed.
        self.zones.borrow_mut().retain(|z| z.hot != Hot::Set || (z.area.b > top && z.area.t < all.b && (z.area.t + z.area.b) / 2. > top));

        let low = foot == 0.;
        if !low {
            c.text(&look.titled(tr("Settings")), rect(l, all.t + 14., r - 40., all.t + 44.), Font::Title, look.text);
        }
        // Where the names of the pages do not all fit, the row stands so that the chosen one is in the middle.
        let wides: Vec<f32> = PAGES.iter().map(|n| c.measure(tr(n), Font::Small) + 28.).collect();
        let (from, to) = (l, if low { all.r - 50. } else { r });
        let before: f32 = wides[..sheet.page].iter().sum();
        let over = (wides.iter().sum::<f32>() - 6. - (to - from)).max(0.);
        let back = (before + wides[sheet.page] / 2. - (to - from) / 2.).clamp(0., over);
        let mut x = l - self.glide(SLIDE_PAGES, back, back, 0.2);
        let y = all.t + if low { 9. } else { 56. };
        c.push(rect(from - 2., y - 2., to + 2., y + 28.));
        for (i, name) in PAGES.iter().enumerate() {
            let from = x;
            x = self.pill(Hot::Set, PAGE + i, tr(name), x, y, sheet.page == i, "") + 6.;
            // The pages are read before what is on them.
            self.parts.borrow_mut().insert(i, Part { id: PAGE + i, kind: Kind::Page, name: tr(name).into(), about: String::new(), on: sheet.page == i, area: rect(from, y, x - 6., y + 26.), seen: true });
        }
        c.pop();
        let close = all.t + if low { 6. } else { 12. };
        self.button_at(CLOSE, glyph::CLOSE, rect(all.r - 46., close, all.r - 14., close + 32.));
        self.parts.borrow_mut().push(Part { id: CLOSE, kind: Kind::Button, name: tr("Close the settings").into(), about: String::new(), on: false, area: rect(all.r - 46., close, all.r - 14., close + 32.), seen: true });
        c.line(dot(all.l, top - 0.5), dot(all.r, top - 0.5), look.split, 1.);
        if !low {
            self.paint_version(l, r, rect(all.l, all.b, all.r, all.b + FOOT));
        }
        if veiled {
            c.unveil();
        }
        if !slides && self.lively {
            c.unzoom();
        }
    }

    /// Under every page: the version, what is known about a newer one, and the button that looks.
    fn paint_version(&self, l: f32, r: f32, all: Rect) {
        use std::sync::atomic::Ordering::Relaxed;
        let (c, look, busy, middle) = (&self.canvas, &self.look, self.updating, (all.t + all.b) / 2.);
        c.line(dot(all.l, all.t + 0.5), dot(all.r, all.t + 0.5), look.line, 1.);
        let label = if app().update.is_some() { tr("Restart to update") } else { tr("Check for updates") };
        let button = rect(r - c.measure(label, Font::Body) - 28., middle - 15., r, middle + 15.);
        let version = format!("{} {}", crate::NAME, crate::VERSION);
        let words = button.l - 12.;
        let (got, size) = (crate::update::GOT.load(Relaxed) as f32, crate::update::SIZE.load(Relaxed) as f32);
        let said = match (busy, crate::update::STAGE.load(Relaxed)) {
            (true, 2) if size > 0. => trf("Downloading the new version\u{2026} {}%", &[&((got / size * 100.) as u32).to_string()]),
            (true, 2) => tr("Downloading the new version\u{2026}").into(),
            (true, 3) => tr("Putting it in place\u{2026}").into(),
            (true, _) => tr("Checking\u{2026}").into(),
            _ if app().update.is_some() => tr("A new version is ready").into(),
            _ => tr(self.update_said).to_string(),
        };
        if said.is_empty() {
            c.text(&version, rect(l, all.t, words, all.b), Font::Body, look.text);
        } else {
            c.text(&version, rect(l, middle - 19., words, middle + 1.), Font::Body, look.text);
            let mut x = l;
            if busy {
                // Eight dots in a ring, each brighter in its turn, for as long as the look goes on.
                let (at, turn) = (dot(l + 7., middle + 10.), crate::base::ticks() % 1000);
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4;
                    let bright = (i as f32 / 8. - turn as f32 / 1000.).rem_euclid(1.);
                    c.circle(dot(at.x + a.sin() * 5.5, at.y - a.cos() * 5.5), 1.2, alpha(look.text, 0.15 + 0.75 * bright));
                }
                x += 20.;
            }
            c.text(&said, rect(x, middle + 2., words, middle + 18.), Font::Small, look.dim);
        }
        let held = !busy && self.held(Hot::Set, UPDATE);
        let shape = if held { crate::paint::pressed(button) } else { button };
        c.fill(shape, if held { look.press } else if self.is(Hot::Set, UPDATE) && !busy { look.hover } else { look.field }, look.radius);
        c.stroke(shape, look.field_line, look.radius, 1.);
        c.text_in(label, button, Font::Body, if busy { look.faint } else { look.text }, Align::Center, false);
        let mut parts = self.parts.borrow_mut();
        let about = |id, name: &str, about: &str, kind, area| Part { id, kind, name: name.into(), about: about.into(), on: false, area, seen: true };
        parts.push(about(WORDS - 1, &version, &said, Kind::Words, rect(l, all.t, words, all.b)));
        if !busy {
            parts.push(about(UPDATE, label, "", Kind::Button, button));
            self.add(Hot::Set, button, UPDATE, "");
        }
    }

    fn button_at(&self, id: usize, glyph: u16, r: Rect) {
        if self.is(Hot::Set, id) {
            self.canvas.fill(r, self.look.hover, self.look.radius);
        }
        self.canvas.icon(glyph, r, 14., self.look.text);
        self.add(Hot::Set, r, id, "");
    }

    /// The little picture of a style, the same as in Dockt, Typt and Snipt.
    fn little(&self, own: &crate::kit::Own, r: Rect) {
        let c = &self.canvas;
        let t = crate::kit::tints(own, self.look.dark, (windows_accent_now(false), windows_accent_now(true)), true);
        let (pieces, letters) = crate::little::picture(own, &t, r.w(), r.h());
        let key = format!("{pieces:?}");
        let mut kept = self.littles.borrow_mut();
        if !kept.contains_key(&key) {
            if kept.len() > 60 {
                kept.clear();
            }
            let (width, height, dots) = crate::little::paint(&pieces, r.w(), r.h(), c.scale());
            let pixels = dots.iter().flat_map(|d| d.to_le_bytes()).collect();
            let picture = crate::pictures::Picture { width: width as i32, height: height as i32, pixels, ..Default::default() };
            let Some(b) = c.bitmap(&picture) else { return };
            kept.insert(key.clone(), b);
        }
        c.image(&kept[&key], r, 1.);
        c.letters("Aa", r, &letters);
    }

    /// Where the colour is on the wheel, and the slider. A black says no more which colour it came from, so the last
    /// place is remembered for as long as it is the colour's. Without a colour of one's own the slider is at its clear end.
    /// The keys on the wheel: around it and outwards, or along the slider. Kept at once.
    pub(crate) fn nudge_wheel(&mut self, what: usize, sideways: bool, by: f32) {
        let (mut turn, mut out, mut light) = self.on_wheel(app().settings.theme.kit.colour);
        match (what, sideways) {
            (WHEEL, true) => turn = (turn + by * 0.02).rem_euclid(1.),
            (WHEEL, false) => out = (out + by * 0.05).clamp(0., 1.),
            _ => light = (light + by * 0.05).clamp(0., 1.),
        }
        self.colour_to(turn, out, light);
        self.keep_wheel();
    }

    /// Between which heights a page of the settings is seen.
    pub(crate) fn sheet_sight(&self) -> (f32, f32) {
        let (all, (head, foot)) = (self.sheet_place(), self.sheet_ends());
        (all.t + head, all.b - foot)
    }

    fn on_wheel(&self, own: Option<u32>) -> (f32, f32, f32) {
        if let Some(held) = self.wheel_at {
            return held;
        }
        match own {
            Some(own) => self.wheel_last.filter(|l| crate::colour::wheel(l.0, l.1, l.2) == own).unwrap_or_else(|| crate::colour::place(own)),
            None => {
                let (turn, out, _) = crate::colour::place(crate::look::number(self.look.accent));
                (turn, out, 1.)
            }
        }
    }

    /// The wheel as a picture, always in its clear colours, whatever is chosen.
    fn wheel_picture(&self) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap> {
        let key = self.canvas.mirrored() as u32;
        let mut kept = self.wheel.borrow_mut();
        if kept.as_ref().is_none_or(|k| k.0 != key) {
            const SIDE: i32 = 148;
            let half = SIDE as f32 / 2.;
            let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let (dx, dy) = (x as f32 + 0.5 - half, y as f32 + 0.5 - half);
                    // In Arabic everything is the other way round, the wheel with it, so that a hand finds what it sees.
                    let dx = if self.canvas.mirrored() { -dx } else { dx };
                    let far = (dx * dx + dy * dy).sqrt();
                    let much = (half - far).clamp(0., 1.);
                    let c = if much > 0. { crate::colour::wheel(dy.atan2(dx) / std::f32::consts::TAU, (far / (half - 8.)).min(1.), 1.) } else { 0 };
                    for shift in [0, 8, 16] {
                        pixels.push(((c >> shift & 255) as f32 * much) as u8);
                    }
                    pixels.push((much * 255.) as u8);
                }
            }
            let picture = crate::pictures::Picture { width: SIDE, height: SIDE, pixels, ..Default::default() };
            *kept = self.canvas.bitmap(&picture).map(|b| (key, b));
        }
        kept.as_ref().map(|k| k.1.clone())
    }

    /// The mouse on the wheel or its slider: the whole window takes the colour at once. It is kept when it is let go.
    pub fn turn_wheel(&mut self, what: usize, at: Dot) {
        let (wheel, bar) = self.wheel_places.get();
        let now = app().settings.theme.clone();
        let (mut turn, mut out, mut light) = self.on_wheel(now.kit.colour);
        if what == WHEEL {
            let (dx, dy) = (at.x - wheel.l, at.y - wheel.t);
            (turn, out) = ((dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.), ((dx * dx + dy * dy).sqrt() / wheel.w()).min(1.));
            if self.wheel_at.is_none() && light < 0.25 {
                light = 1.; // near black every colour of the wheel would be the same
            }
        } else {
            light = ((at.x - bar.l) / bar.w()).clamp(0., 1.);
        }
        self.colour_to(turn, out, light);
    }

    fn colour_to(&mut self, turn: f32, out: f32, light: f32) {
        self.wheel_at = Some((turn, out, light));
        let mut theme = app().settings.theme.clone();
        theme.kit.colour = Some(crate::colour::wheel(turn, out, light));
        let shown = self.look.glass;
        self.look = Look::read(&theme);
        if !shown {
            self.look.solid();
        }
        self.redraw();
    }

    pub fn keep_wheel(&mut self) {
        if let Some((turn, out, light)) = self.wheel_at.take() {
            self.wheel_last = Some((turn, out, light));
            self.later(move |_| choose(None, Some(Some(crate::colour::wheel(turn, out, light))), None));
        }
    }

    fn ask_twice(&mut self, id: usize) {
        if let Some(s) = &mut self.sheet {
            s.sure = Some(id);
        }
    }

    fn look_for_backups(&mut self) {
        if let Some(s) = self.sheet.as_mut().filter(|s| s.page == PAGES.len() - 1) {
            s.backups = crate::backup::made();
        }
    }

    /// A press on something in the sheet.
    pub fn set(&mut self, id: usize) {
        if let Some(s) = &mut self.sheet {
            s.listening = id == HOTKEY + 3 && !s.listening;
        }
        let sure = self.sheet.as_mut().and_then(|s| s.sure.take());
        let change = |work: &dyn Fn(&mut crate::settings::Settings)| {
            let mut a = app();
            work(&mut a.settings);
            a.settings.save();
        };
        // The helper for the keys reads the settings again, away from the window.
        let helpers = || {
            let settings = app().settings.clone();
            std::thread::spawn(move || {
                crate::start::sync(&settings);
            });
        };
        match id {
            CLOSE => {
                self.sheet_out = true;
                self.point_at(None);
            }
            BEFORE => self.wear_before(),
            _ if (PAGE..PAGE + PAGES.len()).contains(&id) => {
                if let Some(s) = &mut self.sheet {
                    (s.page, s.scroll) = (id - PAGE, 0.);
                }
                self.look_for_backups();
            }
            _ if (PRESET..PRESET + crate::kit::STYLES.len()).contains(&id) => {
                // A new style comes with its own colour. Light or dark stays as chosen.
                self.later(move |_| choose(Some(crate::kit::STYLES[id - PRESET].name), Some(None), None));
            }
            _ if (MADE..MADE + MOST).contains(&id) => {
                if let Some(made) = made().into_iter().nth(id - MADE) {
                    self.later(move |_| choose_made(&made));
                }
            }
            UNIVERSAL => self.later(|_| {
                menus::restyle(|t| t.kit.universal("Kept"));
            }),
            WHEEL | SHADE => {}
            _ if (LIGHT..LIGHT + 3).contains(&id) => self.later(move |_| choose(None, None, Some([None, Some(false), Some(true)][id - LIGHT]))),
            OWN_COLOUR => self.later(|_| choose(None, Some(None), None)),
            FOLDER..FONT if id < FOLDER + FOLDER_LOOKS.len() => self.later(move |_| menus::restyle(|t| t.folder = id - FOLDER)),
            FONT => self.later(|_| menus::restyle(|t| t.font.clear())),
            _ if id == FONT + 1 => self.command(menus::OTHER_FONT),
            SIZE..ROOM if id < SIZE + TEXT_SIZES.len() => self.later(move |_| menus::restyle(|t| t.text = TEXT_SIZES[id - SIZE].0)),
            ROOM..LANGUAGE if id < ROOM + 3 => self.later(move |_| menus::restyle(|t| t.room = id - ROOM)),
            LANGUAGE..MOTION if id < LANGUAGE + 3 => self.command(menus::LANGUAGE + (id - LANGUAGE) as u32),
            HIDDEN => self.command(menus::HIDDEN),
            EXTENSIONS => self.command(menus::EXTENSIONS),
            SIZES => self.command(menus::SIZES_ON),
            PREVIEW => self.toggle_preview(),
            FIND => self.command(menus::FIND),
            REPLACE => {
                let on = !explorer::is_on();
                let done = if on { explorer::turn_on() } else { explorer::turn_off() };
                if on && done {
                    change(&|s| s.dialogs_chosen = false);
                }
                crate::dialogs::sync(crate::dialogs::wanted());
                helpers();
                if !done {
                    self.say(tr("Windows did not allow that change, so nothing is different."), false);
                }
            }
            // Whoever stands in the place of File Explorer gets its keys too: the switch could not go off.
            WIN_E if explorer::is_on() => self.say(tr("Win+E always opens Kept while it is in place of File Explorer."), true),
            WIN_E => {
                change(&|s| s.win_e = !s.win_e);
                helpers();
            }
            HOTKEY..=304 if id < HOTKEY + 3 => {
                change(&|s| s.hotkey = if id == HOTKEY { String::new() } else { READY_KEYS[id - HOTKEY - 1].to_string() });
                helpers();
            }
            DIALOGS => {
                let now = crate::dialogs::wanted();
                change(&|s| (s.dialogs, s.dialogs_chosen) = (!now, true));
                crate::dialogs::sync(!now);
            }
            EVERYWHERE => {
                let done = explorer::is_on() || explorer::turn_on();
                change(&|s| (s.win_e, s.dialogs_chosen) = (true, false));
                crate::dialogs::sync(crate::dialogs::wanted());
                helpers();
                self.say(if done { tr("Kept is now the default wherever Windows allows it.") } else { tr("Windows did not allow that change, so nothing is different.") }, done);
            }
            TOOLS_FOLDER => {
                let folder = format!("{}\\tools", crate::settings::folder());
                _ = std::fs::create_dir_all(&folder);
                self.go(&folder);
            }
            KEYS => self.command(menus::KEYS),
            UPDATE if app().update.is_some() => self.later(|_| crate::app::restart(false)),
            UPDATE => self.command(menus::UPDATE),
            DONATE => _ = crate::shell::open_with(Some(self.hwnd), None, "https://github.com/sponsors/zBashar", "", ""),
            TESTS => self.command(menus::TESTS),
            BACKUP => {
                let done = crate::backup::keep();
                self.look_for_backups();
                match done {
                    Some(file) => self.say(&trf("Saved in Documents: {}", &[crate::base::leaf(&file)]), true),
                    None => self.say(tr("The backup could not be saved."), false),
                }
            }
            // Asked twice: the first press only changes the words.
            _ if sure == Some(id) && crate::jobs::running() > 0 => self.restart(),
            _ if sure == Some(id) => {
                let done = match id {
                    RESET => crate::backup::reset(crate::backup::Reset::Settings),
                    _ if id == RESET + 1 => crate::backup::reset(crate::backup::Reset::All),
                    _ => self.sheet.as_ref().and_then(|s| s.backups.get(id - BRING).cloned()).is_some_and(|b| crate::backup::bring(&b.0)),
                };
                if done { self.restart() } else { self.say(tr(if id < BRING { "That did not work" } else { "This file is not a Kept backup." }), false) }
            }
            RESET..BRING => self.ask_twice(id),
            _ if (BRING..BRING + 10).contains(&id) => self.ask_twice(id),
            _ => {}
        }
        self.redraw();
    }

    /// The style the arrow keys point at. It is only marked: the window changes when it is taken, never before.
    pub fn point_at(&mut self, style: Option<usize>) {
        self.pointed = style;
        self.redraw();
    }

    /// The look from before the last change, step by step.
    fn wear_before(&mut self) {
        let Some(was) = WORN.lock().unwrap().pop() else { return };
        self.later(move |_| menus::restyle(|t| t.choose_whole(&was)));
    }

    /// The arrow keys go from style to style, Enter takes the marked one, Esc takes the mark away.
    fn style_key(&mut self, key: VIRTUAL_KEY) -> bool {
        let (own, now) = (made(), app().settings.theme.kit.clone());
        let all = MADE - PRESET + own.len();
        let at = self.pointed.unwrap_or_else(|| match now.worn() {
            Some(w) => MADE - PRESET + own.iter().position(|m| m.name == w.name).unwrap_or(0),
            None => crate::kit::find(&now.look).map_or(0, |f| f.0),
        });
        let ahead = if crate::words::arabic() { VK_LEFT } else { VK_RIGHT };
        match key {
            VK_LEFT | VK_RIGHT => self.point_at(Some(if key == ahead { (at + 1) % all } else { (at + all - 1) % all })),
            // Four stand on each line.
            VK_DOWN => self.point_at(Some(if at + 4 < all { at + 4 } else if at / 4 < (all - 1) / 4 { all - 1 } else { at % 4 })),
            VK_UP => self.point_at(Some(if at >= 4 { at - 4 } else { ((all - 1) / 4 * 4 + at).min(all - 1) })),
            VK_RETURN if self.pointed.is_some() => self.set(PRESET + at),
            VK_ESCAPE if self.pointed.is_some() => self.point_at(None),
            _ if key.0 == 0x5A && crate::field::down(VK_CONTROL) && !WORN.lock().unwrap().is_empty() => self.wear_before(),
            _ => return false,
        }
        true
    }

    /// While the sheet waits for keys of one's own. Answers whether the key was taken.
    pub fn sheet_key(&mut self, key: VIRTUAL_KEY) -> bool {
        let Some(sheet) = &mut self.sheet else { return false };
        if !sheet.listening {
            if !self.sheet_out && !crate::field::down(VK_CONTROL) && !crate::field::down(VK_MENU) && self.sheet_ring_key(key) {
                return true;
            }
            if key == VK_ESCAPE && self.ring.is_some_and(|r| r.0 == Hot::Set) {
                self.ring = None;
            }
            if self.sheet.as_ref().is_some_and(|s| s.page == 0) && !self.sheet_out && self.style_key(key) {
                return true;
            }
            if key == VK_ESCAPE {
                self.sheet_out = true;
                self.redraw();
                return true;
            }
            return false;
        }
        if matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) {
            return true;
        }
        sheet.listening = false;
        let down = crate::field::down;
        let name = match key.0 {
            0x30..=0x39 | 0x41..=0x5A => (key.0 as u8 as char).to_string(),
            0x70..=0x87 => format!("F{}", key.0 - 0x6F),
            0x20 => "Space".into(),
            _ => String::new(),
        };
        if key != VK_ESCAPE && !name.is_empty() && (down(VK_CONTROL) || down(VK_MENU)) {
            let keys = format!("{}{}{}{name}", if down(VK_CONTROL) { "Ctrl+" } else { "" }, if down(VK_MENU) { "Alt+" } else { "" }, if down(VK_SHIFT) { "Shift+" } else { "" });
            let settings = {
                let mut a = app();
                a.settings.hotkey = keys;
                a.settings.save();
                a.settings.clone()
            };
            std::thread::spawn(move || crate::start::sync(&settings));
        } else if key != VK_ESCAPE {
            self.say(tr("Use a letter, a number or an F key, together with Ctrl or Alt."), false);
        }
        self.redraw();
        true
    }
}

/// Whether Windows is dark: a style someone made without a choice of its own goes with it. Asked once a second at most.
fn windows_dark_now() -> bool {
    thread_local! { static SEEN: std::cell::Cell<(u64, bool)> = const { std::cell::Cell::new((0, false)) }; }
    let (at, was) = SEEN.get();
    let now = crate::base::ticks();
    if at != 0 && now.wrapping_sub(at) < 1000 {
        return was;
    }
    let dark = Look::read(&Theme::default()).dark;
    SEEN.set((now, dark));
    dark
}

/// The accent colour Windows is set to, for the little pictures.
fn windows_accent_now(dark: bool) -> u32 {
    // Asked of Windows once a second at most: this is drawn many times in every picture of the settings.
    thread_local! { static SEEN: std::cell::Cell<[(u64, u32); 2]> = const { std::cell::Cell::new([(0, 0); 2]) }; }
    let mut seen = SEEN.get();
    let (at, was) = seen[dark as usize];
    if at != 0 && crate::base::ticks().wrapping_sub(at) < 1000 {
        return was;
    }
    let c = Look::read(&Theme { kit: crate::kit::Own { look: "Windows".into(), dark: Some(dark), ..Default::default() }, ..Default::default() }).accent;
    let now = ((c.r * 255.) as u32) << 16 | ((c.g * 255.) as u32) << 8 | (c.b * 255.) as u32;
    seen[dark as usize] = (crate::base::ticks().max(1), now);
    SEEN.set(seen);
    now
}
