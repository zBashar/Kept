//! The settings: a sheet at the side of the window. The window beside it stays as it is, so every change shows at once.
//! Each setting says in one line what it does.
use crate::app::*;
use crate::look::*;
use crate::kit::Shape;
use crate::menus;
use crate::paint::{FOLDER_COLORS, FOLDER_LOOKS, FOLDER_YELLOW};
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
}

pub const PAGES: [&str; 5] = ["Look", "Files", "Windows", "Tools", "About"];
const WIDE: f32 = 420.;
/// Numbers for `Window::slide`: the sheet itself, and from there on one for each switch.
pub(crate) const SLIDE_SHEET: usize = 9000;
const SLIDE_SWITCH: usize = 9100;
const HEAD: f32 = 96.;
/// The room of the version and its button, under every page.
const FOOT: f32 = 56.;

// What can be pressed, by number.
const CLOSE: usize = 1;
const PAGE: usize = 10;
const LIGHT: usize = 34;
const PALETTE: usize = 40;
const ACCENT: usize = 60; // none, the nine, another
const UNIVERSAL: usize = 80;
const FOLDER: usize = 90;
const FONT: usize = 100; // as Windows, another
const SIZE: usize = 110;
const ROOM: usize = 120;
const LANGUAGE: usize = 130;
const MOTION: usize = 140;
const PRESET: usize = 150; // one for each style, with room for more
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

const READY_KEYS: [&str; 2] = ["Ctrl+Alt+E", "Ctrl+Alt+K"];
const TEXT_SIZES: [(f32, &str); 5] = [(0.9, "Small"), (1., "Normal"), (1.1, "Large"), (1.25, "Larger"), (1.5, "Largest")];

/// Where the next line of the sheet goes.
struct Pen<'a> {
    w: &'a Window,
    l: f32,
    r: f32,
    y: f32,
}

impl Pen<'_> {
    fn heading(&mut self, text: &str) {
        self.y += 8.;
        self.w.canvas.text(text, rect(self.l, self.y, self.r, self.y + 22.), Font::Strong, self.w.look.text);
        self.y += 30.;
    }

    /// The name of a setting and one line on what it does. Answers how tall the two were.
    fn words(&self, title: &str, about: &str, right: f32) -> f32 {
        let (c, look) = (&self.w.canvas, &self.w.look);
        c.text(title, rect(self.l, self.y, right, self.y + 20.), Font::Body, look.text);
        if about.is_empty() {
            return 22.;
        }
        let tall = c.tall(about, Font::Small, right - self.l).max(16.);
        c.text_in(about, rect(self.l, self.y + 21., right, self.y + 22. + tall), Font::Small, look.dim, Align::Left, true);
        25. + tall
    }

    fn toggle(&mut self, id: usize, title: &str, about: &str, on: bool) {
        let (c, look) = (&self.w.canvas, &self.w.look);
        let tall = self.words(title, about, self.r - 58.);
        let s = rect(self.r - 42., self.y + 2., self.r, self.y + 24.);
        let over = self.w.is(Hot::Set, id);
        // The knob slides across and stretches a little on the way, and the colour comes with it.
        let to = if on { 1. } else { 0. };
        let far = if look.lens { self.w.settle(SLIDE_SWITCH + id, to) } else { self.w.glide(SLIDE_SWITCH + id, to, to, 0.14) };
        let round = if look.radius == 0. { 0. } else { 11. };
        c.fill(s, if over { look.hover } else { look.field }, round);
        c.fill(s, fade(look.accent, far.clamp(0., 1.)), round);
        if far < 0.5 {
            c.stroke(s, fade(look.field_line, 1. - far * 2.), round, 1.);
        }
        let knob = dot(s.l + 11. + (s.r - s.l - 22.) * far, s.t + 11.);
        let (size, stretch) = (if over { 7. } else { 6. }, (far * (1. - far)).max(0.) * if look.lens { 2. * crate::lens::STRETCH * 12. } else { 10. });
        let ink = if far > 0.5 { look.on_accent } else { look.dim };
        c.fill(rect(knob.x - size - stretch, knob.y - size, knob.x + size + stretch, knob.y + size), ink, if look.radius == 0. { 0. } else { size });
        self.w.add(Hot::Set, rect(self.l - 6., self.y - 4., self.r + 6., self.y + tall), id, "");
        self.y += tall + 12.;
    }

    /// One of several, as small buttons in a row that goes on below when it is full.
    fn choice(&mut self, first: usize, title: &str, about: &str, names: &[&str], now: Option<usize>) {
        if !title.is_empty() {
            self.y += self.words(title, about, self.r) + 4.;
        }
        let mut x = self.l;
        for (i, name) in names.iter().enumerate() {
            let wide = self.w.canvas.measure(name, Font::Small) + 22.;
            if x + wide > self.r && x > self.l {
                x = self.l;
                self.y += 32.;
            }
            x = self.w.pill(Hot::Set, first + i, name, x, self.y, now == Some(i), "") + 6.;
        }
        self.y += 26. + 16.;
    }

    /// Round spots of colour. `none` is a first one that stands for "as it comes".
    fn spots(&mut self, first: usize, title: &str, about: &str, colors: &[(u32, u32)], now: Option<usize>) {
        let (c, look) = (&self.w.canvas, &self.w.look);
        self.y += self.words(title, about, self.r) + 6.;
        // A little closer together when that keeps them all on one line, so that none is left alone on a second.
        let near = ((self.r - self.l - 30.) / (colors.len().max(2) - 1) as f32).floor();
        let step = if (32. ..36.).contains(&near) { near } else { 36. };
        let mut x = self.l;
        for (i, &(inner, ring)) in colors.iter().enumerate() {
            if x + 30. > self.r {
                x = self.l;
                self.y += 36.;
            }
            let at = dot(x + 15., self.y + 15.);
            let (on, over) = (now == Some(i), self.w.is(Hot::Set, first + i));
            if on {
                c.circle(at, 15., look.accent);
                c.circle(at, 13., look.card);
            }
            c.circle(at, if over && !on { 12. } else { 11. }, rgb(ring, 1.));
            c.circle(at, 7., rgb(inner, 1.));
            self.w.add(Hot::Set, rect(x, self.y, x + 30., self.y + 30.), first + i, "");
            x += step;
        }
        self.y += 30. + 16.;
    }

    /// Small pictures to choose from, with a name below each.
    fn tiles(&mut self, first: usize, title: &str, about: &str, names: &[&str], now: Option<usize>, draw: impl Fn(usize, Rect)) {
        let (c, look) = (&self.w.canvas, &self.w.look);
        self.y += self.words(title, about, self.r) + 6.;
        let gap = 8.;
        // Up to five stand on one line, up to twelve on two and more on three, so that each stays large enough to tell apart.
        let each = names.len().div_ceil(match names.len() {
            0..=5 => 1,
            6..=12 => 2,
            _ => 3,
        });
        let wide = ((self.r - self.l + gap) / each as f32 - gap).floor();
        for (i, name) in names.iter().enumerate() {
            if i > 0 && i % each == 0 {
                self.y += 74. + 8.;
            }
            let x = self.l + (i % each) as f32 * (wide + gap);
            let r = rect(x, self.y, x + wide, self.y + 52.);
            let (on, over) = (now == Some(i), self.w.is(Hot::Set, first + i));
            let lift = if over && !on { 2. } else { 0. };
            let r = rect(r.l, r.t - lift, r.r, r.b - lift);
            let round = if look.lens { 10. } else { look.radius + 2. };
            let cut = c.within(r, round);
            draw(i, r);
            if cut {
                c.whole();
            }
            c.stroke(r, if on { look.accent } else if over { look.dim } else { look.field_line }, round, if on { 2. } else { 1. });
            c.text_in(name, rect(x - 4., self.y + 56., x + wide + 4., self.y + 74.), Font::Small, if on { look.text } else { look.dim }, Align::Center, false);
            self.w.add(Hot::Set, rect(x, self.y, x + wide, self.y + 74.), first + i, "");
        }
        self.y += 74. + 14.;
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
        self.y += 30. + 16.;
    }

    /// Words only, for what cannot be set but should be known.
    fn note(&mut self, title: &str, about: &str) {
        self.y += self.words(title, about, self.r) + 10.;
    }
}

impl Window {
    pub fn toggle_sheet(&mut self) {
        // It leaves the way it came, a little quicker; asked for again on its way out, it turns round.
        if self.sheet.is_some() {
            self.sheet_out = !self.sheet_out;
        } else {
            self.slides.borrow_mut().remove(&SLIDE_SHEET);
            (self.sheet, self.sheet_out) = (Some(Sheet { page: 0, scroll: 0., tall: Default::default(), listening: false }), false);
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
            self.sheet = Some(Sheet { page: PAGES.len() - 1, scroll: 0., tall: Default::default(), listening: false });
            self.say(&trf("Kept is now version {}", &[crate::VERSION]), true);
            return;
        }
        if first && std::env::var_os("KEPT_QUIET").is_none() {
            // A new copy takes the place of File Explorer at once, Windows + E included, and says so with the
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
                self.say(tr("Kept now opens in place of File Explorer, also with Windows + E. The first switch here turns that off."), true);
            }
        }
    }

    pub fn scroll_sheet(&mut self, by: f32) {
        let room = self.height - TITLE - HEAD - FOOT - self.sheet_gap();
        if let Some(s) = &mut self.sheet {
            s.scroll = (s.scroll + by).clamp(0., (s.tall.get() - room).max(0.));
        }
        self.redraw();
    }

    /// On liquid glass the sheet is a piece of its own with room around it, not a wall at the window's edge.
    fn sheet_gap(&self) -> f32 {
        if self.look.lens { 8. } else { 0. }
    }

    /// Where the settings lie once they are open.
    pub(crate) fn sheet_place(&self) -> Rect {
        let (wide, gap) = (WIDE.min(self.width - 40.), self.sheet_gap());
        rect(self.width - wide - gap, TITLE, self.width - gap, self.height - gap)
    }

    pub(crate) fn paint_sheet(&self) {
        let (c, look) = (&self.canvas, &self.look);
        let Some(sheet) = &self.sheet else { return };
        let wide = WIDE.min(self.width - 40.);
        // It comes in from the edge it belongs to, quick at first, and is there in a fifth of a second.
        let shown = self.slide(SLIDE_SHEET, if self.sheet_out { 0. } else { 1. }, 0., if self.sheet_out { crate::rules::motion::PANEL_OUT } else { crate::rules::motion::PANEL });
        // It slides whole, in from its edge and out past it, so its words never lie see-through over the files.
        // Only where Windows has movement turned off does it fade in its place.
        let aside = if self.lively { (1. - shown) * (wide + 8. + self.sheet_gap()) } else { 0. };
        let gap = self.sheet_gap();
        let all = rect(self.width - wide + aside - gap, TITLE, self.width + aside - gap, self.height - gap);
        if shown < 1. && !self.lively {
            c.veil(rect(all.l - 8., all.t, self.width, all.b), shown);
        }
        // Nothing below the sheet is pressed through it.
        self.add(Hot::Sheet, all, 0, "");
        if look.lens {
            if !c.pane(all, look.panel_radius) {
                c.fill(all, look.card, look.panel_radius);
                c.stroke(all, look.line, look.panel_radius, 1.);
            }
        } else {
            c.fill(rect(all.l - 6., all.t, all.l, all.b), rgb(0, if look.dark { 0.18 } else { 0.06 }), 0.);
            c.fill(all, look.card, 0.);
            c.fill(all, alpha(look.base, 0.35), 0.);
            c.line(dot(all.l + 0.5, all.t), dot(all.l + 0.5, all.b), look.panel_line, 1.);
        }
        let (l, r) = (all.l + 20., all.r - 20.);
        let all = rect(all.l, all.t, all.r, all.b - FOOT);

        let (settings, on) = {
            let a = app();
            (a.settings.clone(), explorer::is_on())
        };
        let t = &settings.theme;
        let top = all.t + HEAD;
        let mut p = Pen { w: self, l, r, y: top + 10. - sheet.scroll };
        c.push(rect(all.l + 1., top, all.r, all.b));
        match sheet.page {
            0 => {
                let preset = crate::kit::find(&t.kit.look).map(|f| f.0);
                let names: Vec<&str> = crate::kit::STYLES.iter().map(|p| p.name).collect();
                p.tiles(PRESET, tr("Whole look"), tr("The same styles as in Dockt, Typt and Snipt. Kept goes with the others until you choose one here."), &names, preset, |i, r| self.little_window(i, r));
                p.action(UNIVERSAL, tr("Make it universal"), tr("Gives this style, its colour and light or dark to all Kashkool programs on this PC."), tr("Make it universal"));
                p.choice(LIGHT, tr("Light or dark"), "", &[tr("As Windows"), tr("Light"), tr("Dark")], Some(match t.kit.dark {
                    None => 0,
                    Some(false) => 1,
                    Some(true) => 2,
                }));
                let palettes: Vec<(u32, u32)> = crate::kit::TONES.iter().map(|i| (*i, PALETTES[*i])).map(|(i, p)| if i == 0 { (windows_accent_now(look.dark), if look.dark { 0x2B2B2B } else { 0xE5E5E5 }) } else { (p.1[if look.dark { 5 } else { 4 }], p.1[if look.dark { 3 } else { 0 }]) }).collect();
                p.spots(PALETTE, tr("Colours"), &trf("The colours of the whole window. Now: {}", &[if t.kit.tone == 0 { tr("As the style") } else { PALETTES[t.kit.tone].0 }]), &palettes, crate::kit::TONES.iter().position(|i| *i == t.kit.tone));
                let mut accents: Vec<(u32, u32)> = vec![(if look.dark { 0x8A8A8A } else { 0x9A9A9A }, if look.dark { 0x3A3A3A } else { 0xDADADA })];
                accents.extend(FOLDER_COLORS.iter().map(|c| (c.1, c.1)));
                p.spots(ACCENT, tr("Accent colour"), tr("The colour of what is selected and switched on. The grey one follows the colours above."), &accents, Some(t.accent.map_or(0, |a| FOLDER_COLORS.iter().position(|c| c.1 == a).map_or(usize::MAX, |i| i + 1))));
                let folders: Vec<&str> = FOLDER_LOOKS.iter().map(|n| tr(n)).collect();
                p.tiles(FOLDER, tr("Folders"), tr("How folders are drawn. Their colours stay yours to give with a right-click."), &folders, Some(t.folder), |i, r| {
                    let box_ = rect((r.l + r.r) / 2. - 20., r.t + 6., (r.l + r.r) / 2. + 20., r.t + 46.);
                    if i != 4 {
                        self.draw_folder_as(i, box_, if i == 2 { look.accent } else { rgb(FOLDER_YELLOW, 1.) }, 1., &[]);
                    } else {
                        c.icon(0xE8B7, box_, 26., look.dim);
                    }
                });
                p.choice(FONT, tr("Font"), &trf("Any font installed on this PC, for English and Arabic alike. Now: {}", &[if t.font.is_empty() { tr("As Windows") } else { &t.font }]), &[tr("As Windows"), tr("Choose a font\u{2026}")], t.font.is_empty().then_some(0));
                let sizes: Vec<&str> = TEXT_SIZES.iter().map(|s| tr(s.1)).collect();
                p.choice(SIZE, tr("Text size"), "", &sizes, TEXT_SIZES.iter().position(|s| (s.0 - t.text).abs() < 0.02));
                p.choice(ROOM, tr("Spacing"), tr("How much air there is between the lines of a list."), &[tr("Tight"), tr("Normal"), tr("Roomy")], Some(t.room));
                p.choice(LANGUAGE, tr("Language"), tr("Arabic turns the whole window around, from right to left."), &[tr("As Windows"), "English", "العربية"], Some(match settings.language.as_str() {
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
                p.note(tr("Packing and unpacking"), tr("Right-click files to pack them into a ZIP or 7z. ZIP is quick and opens everywhere, 7z is smaller but slower."));
                p.note(tr("Downloads"), tr("Copy a link anywhere, then press Ctrl+V in a folder: Kept downloads the file into it."));
                p.note(tr("Phone"), tr("Right-click a file and choose Send to a phone, then scan the code. Both must be on the same Wi-Fi."));
            }
            2 => {
                p.toggle(REPLACE, tr("Kept in place of File Explorer"), tr("Folders opened anywhere in Windows open in Kept: from the desktop, from programs, from Show in folder."), on);
                p.toggle(WIN_E, tr("Windows + E opens Kept"), tr("The keys that normally open File Explorer."), settings.win_e || on);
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
                    tr("Kept for the Open and Save windows of programs"),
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
                    c.text_in(&trf("{} actions", &[&tool.actions.len().to_string()]), rect(row.r - 130., row.t, row.r - 10., row.b), Font::Small, look.dim, Align::Right, false);
                    p.y += 40.;
                }
                if self.tools.is_empty() {
                    p.note(tr("No tool was found yet"), tr("Snipt, Typt and Kashkool show up here once they are on this PC."));
                }
                p.y += 6.;
                p.note(tr("How they work together"), tr("Each tool has its own button above the files. What you selected goes straight to the tool."));
                p.action(TOOLS_FOLDER, tr("Add a tool of your own"), tr("Every tool is one small text file in a folder. A new file there becomes a new button."), tr("Open the folder"));
                p.action(KEYS, tr("Your own shortcuts"), tr("A text file with one line for each shortcut, such as F9 = Open: C:\\Work."), tr("Open the list"));
            }
            _ => {
                p.y += 8.;
                p.toggle(TESTS, tr("Test versions"), tr("Get changes early, before they are released to everyone. They can have rough edges."), settings.tests);
                p.note(tr("Privacy"), tr("Kept is free. It collects nothing about you, and only asks GitHub whether there is a new version."));
                // The one place where giving is mentioned: last on the last page, and nowhere else.
                p.action(DONATE, tr("Support Kept"), tr("Kept is free, and a cup of tea helps."), tr("Buy me a cup of tea"));
            }
        }
        c.pop();
        sheet.tall.set(p.y + sheet.scroll - top + 20.);
        // Whatever scrolled out of sight cannot be pressed.
        self.zones.borrow_mut().retain(|z| z.hot != Hot::Set || (z.area.b > top && z.area.t < all.b && (z.area.t + z.area.b) / 2. > top));

        c.text(tr("Settings"), rect(l, all.t + 14., r - 40., all.t + 44.), Font::Title, look.text);
        self.button_at(CLOSE, glyph::CLOSE, rect(all.r - 46., all.t + 12., all.r - 14., all.t + 44.));
        let mut x = l;
        for (i, name) in PAGES.iter().enumerate() {
            x = self.pill(Hot::Set, PAGE + i, tr(name), x, all.t + 56., sheet.page == i, "") + 6.;
        }
        c.line(dot(all.l, top - 0.5), dot(all.r, top - 0.5), look.split, 1.);
        self.paint_version(l, r, rect(all.l, all.b, all.r, all.b + FOOT));
        if shown < 1. && !self.lively {
            c.unveil();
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
                let (at, turn) = (dot(c.flip_x(l + 7.), middle + 10.), crate::base::ticks() % 1000);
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
        if !busy {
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

    /// A whole look as a tiny window: its background, a bar, a panel and a spot of its accent colour.
    fn little_window(&self, which: usize, r: Rect) {
        let c = &self.canvas;
        let style = &crate::kit::STYLES[which];
        let (palette, shape, glassy) = (style.palette, style.shape, style.back >= 4);
        let dark = style.dark.unwrap_or(self.look.dark);
        let p = PALETTES[palette].1;
        let (base, panel, accent) = if palette == 0 {
            (if dark { 0x202020 } else { 0xF3F3F3 }, if dark { 0x2B2B2B } else { 0xFFFFFF }, windows_accent_now(dark))
        } else {
            (p[if dark { 2 } else { 0 }], p[if dark { 3 } else { 1 }], p[if dark { 5 } else { 4 }])
        };
        let round = match shape {
            Shape::Kashkool => 0.,
            Shape::Mac => 6.,
            _ => 4.,
        };
        c.fill(r, rgb(base, 1.), round + 2.);
        if glassy {
            // Colours that show through, as behind real glass.
            c.push(r);
            let a = rgb(accent, 1.);
            c.spot(dot(r.l + 6., r.t + 8.), r.w() * 0.6, alpha(crate::look::turned(a, 0.), 0.7));
            c.spot(dot(r.r - 4., r.b), r.w() * 0.55, alpha(crate::look::turned(a, 70.), 0.6));
            c.spot(dot(r.r, r.t), r.w() * 0.4, alpha(crate::look::turned(a, -55.), 0.5));
            c.pop();
        }
        let ink = rgb(if dark { 0xFFFFFF } else { 0x000000 }, 1.);
        if style.name == "Mac" {
            for (i, spot) in [0xFF5F57, 0xFEBC2E, 0x28C840].iter().enumerate() {
                c.circle(dot(r.l + 9. + i as f32 * 7., r.t + 9.), 2.4, rgb(*spot, 1.));
            }
        } else {
            c.fill(rect(r.r - 12., r.t + 7., r.r - 7., r.t + 8.5), alpha(ink, 0.6), 0.);
        }
        if shape == Shape::Aero {
            c.fill(rect(r.l + 1., r.t + 1., r.r - 1., r.t + 9.), rgb(0xFFFFFF, if dark { 0.12 } else { 0.6 }), round);
        }
        let inner = if glassy { rect(r.l + r.w() * 0.3, r.t + 14., r.r - 5., r.b - 5.) } else { rect(r.l + 6., r.t + 16., r.r - 6., r.b - 6.) };
        // Liquid is one sheet: what holds things on it is a shade, not a lighter card.
        let one = style.back == 8;
        c.fill(inner, if one { rgb(if dark { 0 } else { 0xFFFFFF }, 0.3) } else { rgb(panel, if glassy { 0.9 } else { 1. }) }, round);
        if one {
            c.stroke(r, rgb(0xFFFFFF, 0.3), round + 2., 1.);
        } else if glassy {
            c.stroke(inner, rgb(0xFFFFFF, if dark { 0.2 } else { 0.9 }), round, 1.);
            c.fill(rect(r.l + 5., r.t + 16., inner.l - 4., r.t + 21.), rgb(0xFFFFFF, 0.92), 2.5);
            c.fill(rect(r.l + 5., r.t + 25., inner.l - 8., r.t + 28.), alpha(ink, 0.3), 1.5);
        }
        if shape == Shape::Kashkool {
            c.stroke(inner, ink, 0., 1.);
        }
        c.fill(rect(inner.l + 5., inner.t + 6., inner.r - 5., inner.t + 13.), alpha(rgb(accent, 1.), 0.9), round.min(3.));
        c.fill(rect(inner.l + 5., inner.t + 17., inner.r - 14., inner.t + 20.), alpha(ink, 0.3), 0.);
    }

    /// A press on something in the sheet.
    pub fn set(&mut self, id: usize) {
        if let Some(s) = &mut self.sheet {
            s.listening = id == HOTKEY + 3 && !s.listening;
        }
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
            CLOSE => self.sheet_out = true,
            _ if (PAGE..PAGE + PAGES.len()).contains(&id) => {
                if let Some(s) = &mut self.sheet {
                    (s.page, s.scroll) = (id - PAGE, 0.);
                }
            }
            _ if (PRESET..PRESET + crate::kit::STYLES.len()).contains(&id) => {
                // A new style comes with its own colours. Light or dark stays as chosen, except where the style is one
                // of the two by its nature: Pure white after "Dark" would otherwise be a black window.
                self.later(move |_| {
                    menus::restyle(|t| {
                        t.accent = None;
                        t.choose(Some(crate::kit::STYLES[id - PRESET].name), Some(0), crate::kit::STYLES[id - PRESET].dark.map(|_| None));
                    })
                });
            }
            UNIVERSAL => self.later(|_| {
                menus::restyle(|t| t.kit.universal("Kept", t.accent));
            }),
            LIGHT..PALETTE if id < LIGHT + 3 => self.later(move |_| menus::restyle(|t| t.choose(None, None, Some([None, Some(false), Some(true)][id - LIGHT])))),
            PALETTE..ACCENT if id < PALETTE + crate::kit::TONES.len() => self.later(move |_| menus::restyle(|t| t.choose(None, Some(crate::kit::TONES[id - PALETTE]), None))),
            ACCENT => self.later(|_| menus::restyle(|t| t.accent = None)),
            ACCENT..UNIVERSAL if id <= ACCENT + FOLDER_COLORS.len() => self.later(move |_| menus::restyle(|t| t.accent = Some(FOLDER_COLORS[id - ACCENT - 1].1))),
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
            _ => {}
        }
        self.redraw();
    }

    /// While the sheet waits for keys of one's own. Answers whether the key was taken.
    pub fn sheet_key(&mut self, key: VIRTUAL_KEY) -> bool {
        let Some(sheet) = &mut self.sheet else { return false };
        if !sheet.listening {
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
