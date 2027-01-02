//! What the menus say and what their lines do.
use crate::app::*;
use crate::words::tr;
use crate::base::*;
use crate::files::Sort;
use crate::field::down;
use crate::look::*;
use crate::paint::FOLDER_COLORS;
use crate::shell::{self, Choice, Line, check, gap, line};
use crate::window::*;
use crate::{explorer, index, tools, update};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const SORT: u32 = 1;
const UP: u32 = 10;
const DOWN: u32 = 11;
const DETAILS: u32 = 12;
const MEDIUM: u32 = 13;
const LARGE: u32 = 14;
const HUGE: u32 = 15;
pub(crate) const PREVIEW: u32 = 16;
pub(crate) const HIDDEN: u32 = 17;
pub(crate) const EXTENSIONS: u32 = 18;
pub(crate) const SIZES_ON: u32 = 19;
const UNDO: u32 = 20;
const SELECT_ALL: u32 = 21;
const COPY_PATH: u32 = 22;
const TERMINAL: u32 = 23;
pub(crate) const UPDATE: u32 = 24;
pub(crate) const TESTS: u32 = 25;
const REPLACE: u32 = 26;
const WINDOWS_OWN: u32 = 27;
const PICK_BACK: u32 = 145;
pub(crate) const FIND: u32 = 28;
const OPEN_TAB: u32 = 30;
const PIN: u32 = 31;
const UNPIN: u32 = 32;
const NEW_FOLDER: u32 = 33;
const PASTE: u32 = 34;
const SHOW_IN_FOLDER: u32 = 35;
const OPEN_WINDOW: u32 = 36;
const STYLE: u32 = 40; // two
const LIGHT: u32 = 45; // three
const COLOUR_OWN: u32 = 50;
const COLOUR_WHEEL: u32 = 51;
const FONT: u32 = 90;
pub(crate) const OTHER_FONT: u32 = 91;
const SIZE: u32 = 95; // five
const FOLDER_LOOK: u32 = 100; // five
const ROOM: u32 = 105; // three
const COLOR: u32 = 110; // none, the nine, another one
const CONVERT: u32 = 130; // four
const PACK: u32 = 134; // two
pub(crate) const LANGUAGE: u32 = 150; // three
const TAG: u32 = 140; // the seven, then none
const UNPACK: u32 = 136;
const SOUND: u32 = 137;
const INSTALL_FONTS: u32 = 148;
const FIND_DOUBLES: u32 = 138;
const CLEAN_UP: u32 = 139;
const COMPARE: u32 = 149; // not 140: that is the first tag
const BIN_RESTORE: u32 = 141;
const BIN_DESTROY: u32 = 142;
const BIN_ALL: u32 = 143;
const BIN_EMPTY: u32 = 144;
const BESIDE: u32 = 60;
const OPEN_PACKED: u32 = 37;
const COLUMNS: u32 = 39;
// Every line of the menus that `command` answers has a number of its own.
const GALLERY: u32 = 57;
const SMALL: u32 = 58;
const LIST: u32 = 59;
const SELECT_OTHERS: u32 = 146;
const NEW_FILE: u32 = 108; // below 110: from there on the numbers belong to colours, tags and converting
const DUPLICATE: u32 = 61;
const SHARE: u32 = 109;
pub(crate) const KEYS: u32 = 29;
const MAP: u32 = 153;
const UNMAP: u32 = 154;
/// Only in the menu of a place in the sidebar.
const GROUP: u32 = 5; // four: none, type, date, size
const GROUP_LAST: u32 = 8;
// Only in the menu of a place in the sidebar, which answers by itself.
const HIDE_PLACE: u32 = 42;
const SHOW_PLACES: u32 = 43;
const PLACE_MORE: u32 = 44;
const PLACE_ABOUT: u32 = 48;
const PLACE_OPEN: u32 = 49;
const COPY_PACKED: u32 = 38;
// In a folder on a server or a phone.
const PASTE_OUT: u32 = 52;
const NEW_OUT: u32 = 53;
const SETTINGS: u32 = 56;
const RENAME_OUT: u32 = 54;
const DELETE_OUT: u32 = 55;
const TOOL: u32 = 1000; // as many as there are, below 5000

const SIZES: [(f32, &str); 5] = [(0.9, "Small"), (1., "Normal"), (1.1, "Large"), (1.2, "Larger"), (1.35, "Largest")];

/// The lines are made while the window is ours, the menu shows when it is not, and then the chosen line is carried out.
fn choose(h: HWND, lines: Vec<Line>, at: POINT) {
    let id = shell::popup(h, &lines, at);
    if id != 0 {
        with(h, |w| w.command(id));
    }
}

fn colors(first: u32, none: &str, now: Option<u32>) -> Vec<Line> {
    let mut lines = vec![check(first, none, now.is_none()), gap()];
    let known = FOLDER_COLORS.iter().any(|c| Some(c.1) == now);
    lines.extend(FOLDER_COLORS.iter().enumerate().map(|(i, c)| check(first + 1 + i as u32, tr(c.0), Some(c.1) == now).dot(c.1)));
    lines.extend([gap(), check(first + 10, tr("Another colour\u{2026}"), now.is_some() && !known)]);
    lines
}

/// Asks Windows for any colour. None: cancelled.
fn ask_color(window: HWND, now: u32) -> Option<u32> {
    let swap = |c: u32| (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    let mut own = [COLORREF(0xFFFFFF); 16];
    let mut ask = CHOOSECOLORW { lStructSize: size_of::<CHOOSECOLORW>() as u32, hwndOwner: window, rgbResult: COLORREF(swap(now)), lpCustColors: own.as_mut_ptr(), Flags: CC_FULLOPEN | CC_RGBINIT, ..Default::default() };
    unsafe { ChooseColorW(&mut ask) }.as_bool().then(|| swap(ask.rgbResult.0))
}

fn ask_font(window: HWND, now: &str) -> Option<String> {
    let mut font = LOGFONTW { lfHeight: -18, lfCharSet: DEFAULT_CHARSET, ..Default::default() };
    for (to, from) in font.lfFaceName.iter_mut().zip(now.encode_utf16().take(31)) {
        *to = from;
    }
    let mut ask = CHOOSEFONTW { lStructSize: size_of::<CHOOSEFONTW>() as u32, hwndOwner: window, lpLogFont: &mut font, Flags: CF_INITTOLOGFONTSTRUCT | CF_NOVERTFONTS | CF_NOSCRIPTSEL | CF_NOSIZESEL | CF_FORCEFONTEXIST, ..Default::default() };
    unsafe { ChooseFontW(&mut ask) }.as_bool().then(|| text(&font.lfFaceName))
}

/// Changes the look of every window.
/// A language that was chosen here or in another of our programs.
fn speak(language: &str, seen: u64) {
    {
        let mut a = app();
        (a.settings.language, a.settings.language_seen) = (language.into(), seen);
        a.settings.save();
        crate::words::choose(language);
    }
    each(|w| {
        w.find_places();
        w.set_title();
        w.redraw();
    });
}

pub(crate) fn language_news() {
    let mut seen = app().settings.language_seen;
    if let Some(language) = crate::tongue::news(&mut seen) {
        speak(language, seen);
    }
}

pub(crate) fn restyle(change: impl FnOnce(&mut Theme)) {
    let theme = {
        let mut a = app();
        change(&mut a.settings.theme);
        a.settings.save();
        a.settings.theme.clone()
    };
    each(|w| {
        _ = w.canvas.set_fonts(&theme);
        w.dress();
    });
}

fn paint_folder(paths: &[String], color: Option<u32>) {
    {
        let mut a = app();
        for p in paths {
            match color {
                Some(c) => _ = a.settings.colors.insert(key(p), c),
                None => _ = a.settings.colors.remove(&key(p)),
            }
        }
        a.settings.save();
    }
    each(|w| w.redraw());
}

impl Window {
    fn below(&self, what: Hot) -> POINT {
        let at = self.zones.borrow().iter().find(|z| z.hot == what).map_or(self.mouse, |z| dot(z.area.l, z.area.b + 2.));
        self.to_screen(at)
    }

    pub fn sort_menu(&mut self) {
        let at = self.below(Hot::Sort);
        self.sort_menu_at(at);
    }

    pub fn sort_menu_at(&mut self, at: POINT) {
        let bin = self.tab().bin();
        let v = self.tab().view;
        let mut lines: Vec<Line> = [tr("Name"), if bin { tr("Date deleted") } else { tr("Date modified") }, tr("Type"), tr("Size")].iter().enumerate().map(|(i, n)| check(SORT + i as u32, n, v.sort as usize == i)).collect();
        lines.extend([gap(), check(UP, tr("Ascending"), !v.down), check(DOWN, tr("Descending"), v.down)]);
        lines.push(gap());
        lines.extend([tr("No groups"), tr("Group by type"), tr("Group by date"), tr("Group by size")].iter().enumerate().map(|(i, n)| check(GROUP + i as u32, n, v.group as usize == i)));
        self.later(move |h| choose(h, lines, at));
    }

    pub fn view_menu(&mut self) {
        let now = self.tab().view.icons;
        let a = app();
        let lines = vec![
            check(HUGE, &format!("{}\tCtrl+Shift+1", tr("Extra large icons")), now >= 256),
            check(LARGE, &format!("{}\tCtrl+Shift+2", tr("Large icons")), (128..256).contains(&now)),
            check(MEDIUM, &format!("{}\tCtrl+Shift+3", tr("Medium icons")), (1..128).contains(&now)),
            check(SMALL, &format!("{}\tCtrl+Shift+4", tr("Small icons")), now == crate::paint::SMALL),
            check(LIST, &format!("{}\tCtrl+Shift+5", tr("List")), now == crate::paint::LIST),
            check(DETAILS, &format!("{}\tCtrl+Shift+6", tr("Details")), now == 0),
            check(COLUMNS, &format!("{}\tCtrl+Shift+7", tr("Columns")), now == -1),
            check(GALLERY, &format!("{}\tCtrl+Shift+8", tr("Gallery")), now == crate::paint::GALLERY),
            gap(),
            check(PREVIEW, &format!("{}\tAlt+P", tr("Preview")), self.preview),
            check(HIDDEN, tr("Hidden files"), a.settings.hidden),
            check(EXTENSIONS, tr("File name extensions"), a.settings.extensions),
            check(SIZES_ON, tr("Folder sizes"), a.settings.sizes),
        ];
        drop(a);
        let at = self.below(Hot::View);
        self.later(move |h| choose(h, lines, at));
    }

    /// What one tool can do: first with the selected files, then by itself. One level, nothing to dig for.
    pub fn tool_menu(&mut self, index: usize) {
        let Some(tool) = self.tools.get(index).cloned() else { return };
        let t = self.tab();
        let paths = if t.drives() { Vec::new() } else { t.selected() };
        let kinds: Vec<String> = paths.iter().map(|p| extension(p)).collect();
        let fits = |a: &tools::Action| !paths.is_empty() && !a.kinds.is_empty() && kinds.iter().all(|k| a.kinds.iter().any(|w| w == k || w == "*"));
        let mut actions: Vec<tools::Action> = tool.actions.iter().filter(|a| fits(a)).cloned().collect();
        let with_files = actions.len();
        actions.extend(tool.actions.iter().filter(|a| a.kinds.is_empty()).cloned());
        let mut lines = Vec::new();
        if with_files > 0 {
            let about = if paths.len() == 1 { leaf(&paths[0]).to_string() } else { crate::words::trf("{} selected files", &[&paths.len().to_string()]) };
            lines.push(line(0, &about).when(false));
        }
        for (i, a) in actions.iter().enumerate() {
            if i == with_files && with_files > 0 {
                lines.push(gap());
            }
            lines.push(line(TOOL + i as u32, &crate::words::said(&a.label)));
        }
        if with_files == 0 && tool.actions.iter().any(|a| !a.kinds.is_empty()) {
            lines.extend([gap(), line(0, tr("Select a picture to see what the tools can do with it")).when(false)]);
        }
        let at = self.zones.borrow().iter().find(|z| z.hot == Hot::Tool && z.index == index).map_or(self.mouse, |z| dot(z.area.l, z.area.b + 2.));
        let at = self.to_screen(at);
        self.later(move |h| {
            let id = shell::popup(h, &lines, at);
            if id >= TOOL {
                use_tool(h, &actions[(id - TOOL) as usize], &paths);
            }
        });
    }

    pub fn tools_menu(&mut self) {
        let tools = tools::all();
        let t = self.tab();
        let paths = if t.drives() { Vec::new() } else { t.selected() };
        // With files selected, first what can be done with them.
        let (mut lines, mut actions) = if paths.is_empty() { Default::default() } else { tools::lines(&tools, &paths, TOOL) };
        let (more, others) = tools::lines(&tools, &[], TOOL + actions.len() as u32);
        if !lines.is_empty() && !more.is_empty() {
            lines.push(gap());
        }
        lines.extend(more);
        actions.extend(others);
        if lines.is_empty() {
            lines.push(line(0, tr("Select a picture to see what the tools can do with it")).when(false));
        }
        let at = self.below(Hot::Tools);
        self.later(move |h| {
            let id = shell::popup(h, &lines, at);
            if id >= TOOL {
                use_tool(h, &actions[(id - TOOL) as usize], &paths);
            }
        });
    }

    fn look_lines(&self) -> Vec<Line> {
        let t = app().settings.theme.clone();
        let group = |text: &str, below: Vec<Line>| Line { text: text.into(), below, ..Default::default() };
        let mut colour = vec![check(COLOUR_WHEEL, tr("Choose on the wheel\u{2026}"), t.kit.colour.is_some())];
        if t.kit.colour.is_some() {
            colour.push(line(COLOUR_OWN, tr("Reset colour")));
        }
        let sizes = SIZES.iter().enumerate().map(|(i, s)| check(SIZE + i as u32, tr(s.1), (t.text - s.0).abs() < 0.02)).collect();
        let mut fonts = vec![check(FONT, tr("Match Windows"), t.font.is_empty())];
        if !t.font.is_empty() {
            fonts.push(check(0, &t.font, true));
        }
        fonts.push(line(OTHER_FONT, tr("Another font\u{2026}")));
        vec![
            check(LIGHT, tr("Match Windows"), t.kit.dark.is_none()),
            check(LIGHT + 1, tr("Always light"), t.kit.dark == Some(false)),
            check(LIGHT + 2, tr("Always dark"), t.kit.dark == Some(true)),
            gap(),
            group(tr("Colour"), colour),
            group(tr("Folders"), crate::paint::FOLDER_LOOKS.iter().enumerate().map(|(i, n)| check(FOLDER_LOOK + i as u32, tr(n), t.folder == i)).collect()),
            group(tr("Font"), fonts),
            group(tr("Text size"), sizes),
            group(tr("Language"), {
                let now = app().settings.language.clone();
                vec![check(LANGUAGE, tr("Match Windows"), !matches!(now.as_str(), "en" | "ar")), check(LANGUAGE + 1, "English", now == "en"), check(LANGUAGE + 2, "العربية", now == "ar")]
            }),
            group(tr("Spacing"), [tr("Tight"), tr("Normal"), tr("Roomy")].iter().enumerate().map(|(i, n)| check(ROOM + i as u32, n, t.room == i)).collect()),
        ]
    }

    /// The folders at the side, where the window has no room for them.
    fn places_lines(&self) -> Vec<Line> {
        let here = &self.tab().path;
        self.places.iter().enumerate().map(|(i, p)| if p.line { gap() } else { check(i as u32 + 1, &p.name, same_path(&p.path, here)) }).collect()
    }
    pub fn places_menu(&mut self) {
        let (lines, at) = (self.places_lines(), self.below(Hot::Places));
        self.later(move |h| {
            if let Some(i) = shell::popup(h, &lines, at).checked_sub(1) {
                with(h, |w| w.open_place(i as usize));
            }
        });
    }

    /// Goes to one of the places at the side.
    pub fn open_place(&mut self, index: usize) {
        let Some(place) = self.places.get(index) else { return };
        let (path, tag) = (place.path.clone(), place.tag.is_some());
        if tag {
            self.go("");
            self.search.set(&path, false);
            return self.search_changed();
        }
        if path.starts_with(':') && !crate::bin::is(&path) && !crate::net::is(&path) && !crate::device::is(&path) { self.later(move |h| shell::open_file(h, &path)) } else { self.go(&path) }
    }

    pub fn more_menu(&mut self) {
        let t = self.tab();
        let (here, folder) = (!t.items.is_empty() || !t.path.is_empty(), !t.path.is_empty());
        let some = t.chosen() > 0 && !t.drives();
        let look = self.look_lines();
        let a = app();
        let lines = vec![
            line(UNDO, &format!("{}\tCtrl+Z", tr("Undo"))).when(!a.undo.is_empty()),
            line(SELECT_ALL, &format!("{}\tCtrl+A", tr("Select all"))).when(here),
            line(SELECT_OTHERS, &format!("{}\tCtrl+I", tr("Select the others"))).when(here),
            line(DUPLICATE, &format!("{}\tCtrl+D", tr("Duplicate"))).when(some && folder),
            gap(),
            line(COPY_PATH, &format!("{}\tCtrl+Shift+C", if some { tr("Copy as path") } else { tr("Copy this folder's path") })).when(folder || some),
            line(TERMINAL, tr("Open in Terminal")).when(folder),
            line(WINDOWS_OWN, tr("Open in File Explorer")),
            line(BESIDE, &format!("{}\tCtrl+Shift+E", tr("Two windows side by side"))),
            gap(),
            Line { text: tr("Style").into(), below: look, ..Default::default() },
            line(KEYS, tr("Your own shortcuts\u{2026}")),
            line(SETTINGS, &format!("{}\tCtrl+,", tr("Settings"))),
            check(REPLACE, tr("Use Kept in place of File Explorer"), explorer::is_on()),
            check(FIND, tr("Keep a list of this PC for instant search"), a.settings.find),
            gap(),
            line(UPDATE, tr("Check for updates")),
            check(TESTS, tr("Test versions"), a.settings.tests),
            line(0, &format!("{} {}", crate::NAME, crate::VERSION)).when(false),
        ];
        let tester = update::tester(a.settings.tests);
        drop(a);
        let mut lines = lines;
        if !tester {
            lines.retain(|l| l.id != TESTS);
        }
        if self.tab().drives() || crate::net::is(&self.tab().path) {
            // Before "Style": the places of other computers.
            lines.splice(9..9, [gap(), line(MAP, tr("Give a shared folder a drive letter\u{2026}")), line(UNMAP, tr("Take a drive letter away\u{2026}"))]);
        }
        if self.pick.is_some() {
            // A program waits for a file: the way to its own window, for when Kept can not finish the job.
            lines.insert(0, gap());
            lines.insert(0, line(PICK_BACK, tr("Choose in the window of Windows instead")));
        }
        let at = self.below(Hot::More);
        self.later(move |h| choose(h, lines, at));
    }

    /// A line of one of the menus above.
    /// For shortcuts of one's own: a line of the menus by its name.
    pub fn menu_action(&mut self, name: &str) {
        self.command(match name {
            "Terminal" => TERMINAL,
            "Folder sizes" => SIZES_ON,
            _ => HIDDEN,
        });
    }

    pub(crate) fn command(&mut self, id: u32) {
        let v = self.tab().view;
        match id {
            GROUP..=GROUP_LAST => self.set_group((id - GROUP) as u8),
            SORT..UP => self.set_sort(Sort::from((id - SORT) as i32), v.down),
            UP | DOWN => self.set_sort(v.sort, id == DOWN),
            DETAILS => self.set_view(0),
            COLUMNS => self.set_view(-1),
            GALLERY => self.set_view(crate::paint::GALLERY),
            SMALL => self.set_view(crate::paint::SMALL),
            LIST => self.set_view(crate::paint::LIST),
            MEDIUM => self.set_view(96),
            LARGE => self.set_view(176),
            HUGE => self.set_view(256),
            PREVIEW => self.toggle_preview(),
            SETTINGS => self.toggle_sheet(),
            HIDDEN | EXTENSIONS | SIZES_ON => {
                {
                    let mut a = app();
                    let s = &mut a.settings;
                    let which = if id == HIDDEN { &mut s.hidden } else if id == SIZES_ON { &mut s.sizes } else { &mut s.extensions };
                    *which = !*which;
                    s.save();
                }
                self.later(move |_| {
                    each(|w| {
                        if id == HIDDEN || id == SIZES_ON {
                            (0..w.tabs.len()).for_each(|i| w.load(i, true));
                        }
                        w.redraw();
                    })
                });
            }
            BESIDE => self.beside(),
            MAP | UNMAP => self.later(move |h| {
                crate::net::letters(h, id == MAP);
                with(h, |w| w.ask_drives());
            }),
            KEYS => {
                let file = crate::keys::file();
                if !exists(&file) {
                    _ = std::fs::write(&file, crate::keys::first_text());
                }
                self.later(move |h| _ = shell::open_with(Some(h), None, "notepad.exe", &format!("\"{file}\""), ""));
            }
            OPEN_PACKED => self.open_selected(),
            BIN_RESTORE => self.bin_restore(false),
            BIN_ALL => self.bin_restore(true),
            BIN_DESTROY => self.bin_destroy(),
            BIN_EMPTY => self.bin_empty(),
            COPY_PACKED => self.copy_files(false),
            PASTE_OUT => self.paste_files(),
            NEW_OUT => self.new_folder(),
            RENAME_OUT => self.rename_selected(),
            DELETE_OUT => self.delete_files(true),
            UNDO => self.undo(),
            SELECT_ALL => self.select_all(),
            SELECT_OTHERS => self.select_others(),
            DUPLICATE => self.duplicate(),
            NEW_FILE => self.new_file(),
            COPY_PATH => self.copy_path(),
            TERMINAL => {
                let path = self.tab().path.clone();
                self.later(move |h| {
                    let place = format!("-d \"{}\"", if path.ends_with('\\') { format!("{path}.") } else { path.clone() }).replace(';', "\\;"); // else Terminal takes what follows for another order
                    if !shell::open_with(None, None, "wt.exe", &place, &path) {
                        shell::open_with(Some(h), None, "powershell.exe", "", &path);
                    }
                });
            }
            PICK_BACK => self.pick_back(),
            WINDOWS_OWN => {
                let path = self.tab().path.clone();
                explorer::let_one_through();
                self.later(move |h| _ = shell::open_with(Some(h), None, "explorer.exe", &if path.is_empty() { "shell:MyComputerFolder".into() } else { format!("\"{path}\"") }, ""));
            }
            REPLACE => {
                let on = !explorer::is_on();
                let done = if on { explorer::turn_on() } else { explorer::turn_off() };
                if on && done {
                    let mut a = app();
                    a.settings.dialogs_chosen = false;
                    a.settings.save();
                }
                self.later(|_| crate::dialogs::sync(crate::dialogs::wanted()));
                let settings = app().settings.clone();
                std::thread::spawn(move || crate::start::sync(&settings));
                self.say(
                    match (done, on) {
                        (true, true) => tr("Folders now open in Kept. The same line in this menu turns it off again."),
                        (true, false) => tr("Folders open in File Explorer again."),
                        _ => tr("Windows did not allow that change, so nothing is different."),
                    },
                    done,
                );
            }
            FIND => {
                let on = {
                    let mut a = app();
                    a.settings.find = !a.settings.find;
                    a.settings.save();
                    a.settings.find
                };
                index::switch(on);
                self.say(if on { tr("Reading the names of all files. They stay on this PC.") } else { tr("The list is gone. Searching the whole PC now takes longer.") }, true);
            }
            UPDATE => {
                self.updating = true;
                unsafe { windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), T_UPDATING, 60, None) };
                let a = app();
                update::look(a.home, WM_UPDATED, a.settings.tests, true);
            }
            TESTS => {
                let mut a = app();
                a.settings.tests = !a.settings.tests;
                a.settings.save();
                update::begin_installed(a.settings.tests);
            }
            OTHER_FONT => self.later(|h| {
                let now = app().settings.theme.font.clone();
                if let Some(font) = ask_font(h, if now.is_empty() { "Segoe UI" } else { &now }) {
                    restyle(|t| t.font = font);
                }
            }),
            COLOUR_WHEEL => {
                if self.sheet.is_none() || self.sheet_out {
                    self.toggle_sheet();
                }
                if let Some(s) = &mut self.sheet {
                    (s.page, s.scroll) = (0, 0.);
                }
                self.redraw();
            }
            LANGUAGE..MAP => self.later(move |_| {
                let language = crate::tongue::ALL[(id - LANGUAGE) as usize];
                // The other programs take it over.
                let mut seen = app().settings.language_seen;
                crate::tongue::chose(language, "Kept", &mut seen);
                speak(language, seen);
            }),
            _ => self.later(move |_| {
                restyle(|t| match id {
                    STYLE..LIGHT => {}
                    LIGHT..COLOUR_OWN => t.choose(None, None, Some([None, Some(false), Some(true)][(id - LIGHT) as usize])),
                    COLOUR_OWN => t.choose(None, Some(None), None),
                    FONT => t.font.clear(),
                    FOLDER_LOOK..ROOM => t.folder = (id - FOLDER_LOOK) as usize,
                    SIZE..ROOM => t.text = SIZES[(id - SIZE) as usize].0,
                    ROOM..COLOR => t.room = (id - ROOM) as usize,
                    _ => {}
                })
            }),
        }
    }

    // ------------------------------------------------------------ the right-click menus

    pub fn files_menu(&mut self, at: POINT, on_items: bool) {
        let t = self.tab();
        let paths = if on_items { t.selected() } else { Vec::new() };
        if paths.is_empty() && (t.path.is_empty() || !t.query.is_empty()) {
            return;
        }
        if t.bin() {
            let some = !paths.is_empty();
            let lines = vec![
                line(BIN_RESTORE, tr("Restore")).when(some),
                line(BIN_DESTROY, &format!("{}\tDelete", tr("Delete for good…"))).when(some),
                gap(),
                line(BIN_ALL, tr("Restore all")).when(!t.items.is_empty()),
                line(BIN_EMPTY, tr("Empty the Recycle Bin…")).when(!t.items.is_empty()),
                gap(),
                line(SELECT_ALL, &format!("{}\tCtrl+A", tr("Select all"))),
            ];
            let h = self.hwnd;
            self.later(move |_| choose(h, lines, at));
            return;
        }
        if t.packed {
            // Windows knows nothing about a place inside a ZIP, so this short menu is Kept's own.
            let mut lines = vec![line(OPEN_PACKED, tr("Open")).when(!paths.is_empty()), line(COPY_PACKED, &format!("{}\tCtrl+C", tr("Copy"))).when(!paths.is_empty()), gap(), line(SELECT_ALL, &format!("{}\tCtrl+A", tr("Select all")))];
            if beyond(&t.path) {
                let some = !paths.is_empty();
                lines.splice(2..2, [line(PASTE_OUT, &format!("{}\tCtrl+V", tr("Paste"))).when(shell::clipboard_has_files()), gap(), line(NEW_OUT, &format!("{}\tCtrl+Shift+N", tr("New folder"))), line(RENAME_OUT, &format!("{}\tF2", tr("Rename"))).when(some), line(DELETE_OUT, &format!("{}\tDelete", tr("Delete for good…"))).when(some)]);
            }
            let h = self.hwnd;
            self.later(move |_| choose(h, lines, at));
            return;
        }
        let mut extras = Vec::new();
        if !paths.is_empty() {
            extras.push(Line { strong: true, ..line(OPEN_PACKED, &format!("{}\tEnter", tr("Open"))) });
        }
        {
            let a = app();
            let folders = !t.drives() && !paths.is_empty() && t.items.iter().filter(|i| i.selected).all(|i| i.folder());
            let files = !t.items.iter().any(|i| i.selected && i.folder());
            if let ([one], true) = (&paths[..], folders || t.drives()) {
                let pinned = a.settings.pins.iter().any(|p| same_path(p, one));
                extras.extend([line(OPEN_TAB, tr("Open in new tab")), line(OPEN_WINDOW, tr("Open in new window"))]);
                extras.push(if pinned { line(UNPIN, tr("Unpin from sidebar")) } else { line(PIN, tr("Pin to sidebar")) });
            }
            if folders {
                let now = a.settings.colors.get(&key(&paths[0])).copied();
                extras.push(Line { text: tr("Folder colour").into(), below: colors(COLOR, tr("Match Windows"), now), ..Default::default() });
            }
            if !t.drives() && !paths.is_empty() && paths.iter().all(|p| crate::convert::KINDS.contains(&extension(p).as_str()) && files) {
                let kinds = ["PNG", "JPG", "WebP", tr("PDF, one page for each")].iter().enumerate().map(|(i, k)| line(CONVERT + i as u32, k)).collect();
                extras.push(Line { text: tr("Convert to").into(), below: kinds, ..Default::default() });
            }
            if !t.drives() && !paths.is_empty() && paths.iter().all(|p| crate::sound::KINDS.contains(&extension(p).as_str()) && files) {
                extras.push(line(SOUND, tr("Save the sound as M4A")));
            }
            if !paths.is_empty() && !self.chosen_fonts().is_empty() {
                extras.push(line(INSTALL_FONTS, if paths.len() == 1 { tr("Install") } else { tr("Install these fonts") }));
            }
            if !t.drives() && !paths.is_empty() {
                if paths.iter().all(|p| crate::archive::KINDS.contains(&extension(p).as_str()) && files) {
                    extras.push(line(UNPACK, if paths.len() == 1 { tr("Unpack into a folder") } else { tr("Unpack each into a folder") }));
                }
                extras.push(Line { text: tr("Pack into").into(), below: vec![line(PACK, "ZIP"), line(PACK + 1, "7z")], ..Default::default() });
            }
            if !t.drives() && !paths.is_empty() {
                let has = |bit: usize| paths.iter().all(|p| a.settings.tags.get(&key(p)).is_some_and(|t| t.0 & 1 << bit != 0));
                let mut tags: Vec<Line> = crate::look::TAGS.iter().enumerate().map(|(i, t)| check(TAG + i as u32, tr(t.0), has(i)).dot(t.1)).collect();
                tags.extend([gap(), line(TAG + 7, tr("No tags"))]);
                extras.push(Line { text: tr("Tags").into(), below: tags, ..Default::default() });
            }
            if !t.drives() && t.query.is_empty() && !paths.is_empty() {
                extras.push(line(SHARE, tr("Send to a phone\u{2026}")));
            }
            if paths.len() == 2 && t.query.is_empty() && !t.packed && folders {
                extras.push(line(COMPARE, tr("Compare these two folders")));
            }
            if !paths.is_empty() && !t.query.is_empty() {
                extras.push(line(SHOW_IN_FOLDER, tr("Show in its folder")));
            }
            if paths.is_empty() {
                extras.push(line(NEW_FOLDER, &format!("{}\tCtrl+Shift+N", tr("New folder"))));
                extras.push(line(NEW_FILE, tr("New text file")));
                if shell::clipboard_has_files() {
                    extras.push(line(PASTE, &format!("{}\tCtrl+V", tr("Paste"))));
                } else if crate::download::link(&shell::clipboard_text()).is_some() {
                    extras.push(line(PASTE, tr("Download the copied link here")));
                }
                if !a.undo.is_empty() {
                    extras.push(line(UNDO, &format!("{}\tCtrl+Z", tr("Undo"))));
                }
                extras.push(gap());
                if crate::spots::any(&t.path) {
                    extras.push(line(CLEAN_UP, tr("Clean up")));
                }
                if !t.drives() && t.query.is_empty() {
                    extras.push(line(SHARE, tr("Receive from a phone\u{2026}")));
                }
                extras.push(line(FIND_DOUBLES, tr("Find files that are here twice")));
            }
        }
        let (tools, actions) = if paths.is_empty() { Default::default() } else { tools::lines(&tools::all(), &paths, TOOL) };
        extras.extend(tools);
        let folder = t.path.clone();
        self.later(move |h| {
            let choice = shell::context_menu(h, at, &folder, &paths, &extras);
            match choice {
                Choice::Nothing => {}
                Choice::Ours(id) if id >= TOOL => use_tool(h, &actions[(id - TOOL) as usize], &paths),
                Choice::Ours(id) if (TAG..=TAG + 7).contains(&id) => tag(&paths, (id - TAG) as usize),
                Choice::Ours(FIND_DOUBLES) => {
                    with(h, |w| {
                        w.search.set(crate::window::DUPLICATES, false);
                        w.search_changed();
                    });
                }
                Choice::Ours(COMPARE) => {
                    with(h, |w| {
                        w.go(&paths[0]);
                        w.search.set(&format!("{}{}", crate::window::COMPARE, paths[1]), false);
                        w.search_changed();
                    });
                }
                Choice::Ours(CLEAN_UP) => {
                    crate::spots::clear(&folder);
                    each(|w| w.redraw());
                }
                Choice::Ours(INSTALL_FONTS) => _ = with(h, |w| w.work_fonts(paths, false)),
                Choice::Ours(SOUND) => _ = with(h, |w| w.start(crate::jobs::Job { kind: crate::jobs::Kind::Sound, paths, ..Default::default() })),
                Choice::Ours(id) if (PACK..=UNPACK).contains(&id) => {
                    let kind = if id == UNPACK { crate::jobs::Kind::Unpack } else { crate::jobs::Kind::Pack };
                    let names = vec![if id == PACK { ".zip" } else { ".7z" }.to_string()];
                    with(h, |w| w.start(crate::jobs::Job { kind, paths, names, ..Default::default() }));
                }
                Choice::Ours(id) if id >= CONVERT => {
                    let kind = [".png", ".jpg", ".webp", ".pdf"][(id - CONVERT) as usize].to_string();
                    with(h, |w| w.start(crate::jobs::Job { kind: crate::jobs::Kind::Convert, paths, names: vec![kind], ..Default::default() }));
                }
                Choice::Ours(id) if id >= COLOR => color_folders(h, &paths, id - COLOR),
                Choice::Ours(id) => _ = with(h, |w| w.files_command(id, &paths)),
                Choice::Verb(verb) => _ = with(h, |w| w.verb(&verb, paths)),
            }
        });
    }

    fn files_command(&mut self, id: u32, paths: &[String]) {
        match id {
            OPEN_PACKED => self.open_selected(),
            OPEN_TAB => self.add_tab(&paths[0], false),
            SHARE => self.share(paths.to_vec()),
            OPEN_WINDOW => {
                let path = paths[0].clone();
                self.later(move |_| _ = Window::create(vec![(path, None)]));
            }
            PIN | UNPIN => self.pin(&paths[0], id == PIN),
            SHOW_IN_FOLDER => {
                self.go(parent(&paths[0]));
                self.tab_mut().pick = paths.to_vec();
            }
            NEW_FOLDER => self.new_folder(),
            NEW_FILE => self.new_file(),
            PASTE => self.paste_files(),
            UNDO => self.undo(),
            _ => {}
        }
    }

    /// Things in the menu of Windows that Kept does itself, so that they can be undone here.
    fn verb(&mut self, verb: &str, mut paths: Vec<String>) {
        match verb {
            "open" => self.open_selected(),
            "rename" => self.rename_selected(),
            "delete" => self.delete_files(down(VK_SHIFT)),
            "cut" | "copy" => self.copy_files(verb == "cut"),
            "paste" => {
                if let [one] = &paths[..]
                    && is_folder(one)
                {
                    self.go(&one.clone());
                }
                self.paste_files();
            }
            "undo" => self.undo(),
            "properties" => {
                if paths.is_empty() {
                    paths.push(self.tab().path.clone());
                }
                self.later(move |h| shell::properties(h, &paths));
            }
            _ => {}
        }
    }

    pub fn place_menu(&mut self, index: usize, at: POINT) {
        let place = self.places[index].clone();
        let any_hidden = !app().settings.hide.is_empty();
        let hide = |path: Option<String>| {
            {
                let mut a = app();
                match path {
                    Some(path) => a.settings.hide.push(path),
                    None => a.settings.hide.clear(),
                }
                a.settings.save();
            }
            each(|w| {
                w.find_places();
                w.redraw();
            });
        };
        if place.path.is_empty() || place.tag.is_some() {
            // This PC always stays, and from it everything that was taken out comes back.
            if any_hidden && place.tag.is_none() {
                self.later(move |h| {
                    if shell::popup(h, &[line(SHOW_PLACES, tr("Restore the sidebar"))], at) == SHOW_PLACES {
                        hide(None);
                    }
                });
            }
            return;
        }
        // A short menu of Kept's own; what Windows and other programs add waits behind "More options".
        let bin = place.path.starts_with(':');
        let real = !bin && !crate::net::is(&place.path) && !place.path.starts_with("ftp://");
        let mut lines = Vec::new();
        if bin {
            lines.push(line(PLACE_OPEN, tr("Open")));
            if crate::bin::is(&place.path) {
                lines.push(line(BIN_EMPTY, tr("Empty the Recycle Bin…")));
            }
        } else {
            lines.extend([line(OPEN_TAB, tr("Open in new tab")), line(OPEN_WINDOW, tr("Open in new window"))]);
        }
        lines.push(gap());
        lines.push(if place.pinned { line(UNPIN, tr("Unpin from sidebar")) } else { line(HIDE_PLACE, tr("Remove from sidebar")) });
        if any_hidden {
            lines.push(line(SHOW_PLACES, tr("Restore the sidebar")));
        }
        if real {
            lines.extend([gap(), line(PLACE_ABOUT, tr("Properties")), line(PLACE_MORE, tr("More options"))]);
        }
        self.later(move |h| {
            let paths = [place.path.clone()];
            match shell::popup(h, &lines, at) {
                0 => {}
                HIDE_PLACE => hide(Some(place.path.clone())),
                SHOW_PLACES => hide(None),
                PLACE_OPEN => _ = with(h, |w| w.go(&place.path)),
                BIN_EMPTY => _ = with(h, |w| w.bin_empty()),
                PLACE_ABOUT => shell::properties(h, &paths),
                PLACE_MORE => match shell::context_menu(h, at, "", &paths, &[]) {
                    Choice::Ours(id) => _ = with(h, |w| w.files_command(id, &paths)),
                    Choice::Verb(verb) => match verb.as_str() {
                        "open" => _ = with(h, |w| w.go(&place.path)),
                        "properties" => shell::properties(h, &paths),
                        "copy" => _ = shell::put_files(&paths, false),
                        "cut" => _ = shell::put_files(&paths, true),
                        // These need the folder in sight: there it is selected, and one more key does it.
                        "rename" | "delete" if !parent(&place.path).is_empty() => _ = with(h, |w| w.files_command(SHOW_IN_FOLDER, &paths)),
                        _ => {}
                    },
                    Choice::Nothing => {}
                },
                id => _ = with(h, |w| w.files_command(id, &paths)),
            }
        });
    }
}

fn use_tool(h: HWND, action: &tools::Action, paths: &[String]) {
    if let Some((text, good)) = tools::act(h, action, paths) {
        with(h, |w| w.say(text, good));
    }
}

/// Puts the tag on all of them, or takes it off when all of them have it. 7 takes every tag off.
fn tag(paths: &[String], which: usize) {
    {
        let mut a = app();
        let bit = 1u8 << (which % 8);
        let all = which < 7 && paths.iter().all(|p| a.settings.tags.get(&key(p)).is_some_and(|t| t.0 & bit != 0));
        for p in paths {
            let now = a.settings.tags.get(&key(p)).map_or(0, |t| t.0);
            let then = if which == 7 { 0 } else if all { now & !bit } else { now | bit };
            if then == 0 {
                a.settings.tags.remove(&key(p));
            } else {
                a.settings.tags.insert(key(p), (then, p.clone()));
            }
        }
        a.settings.save();
    }
    each(|w| {
        w.find_places();
        w.redraw();
    });
}

fn color_folders(h: HWND, paths: &[String], which: u32) {
    match which {
        0 => paint_folder(paths, None),
        1..=9 => paint_folder(paths, Some(FOLDER_COLORS[which as usize - 1].1)),
        _ => {
            let now = app().settings.colors.get(&key(&paths[0])).copied().unwrap_or(0x4C8DF0);
            if let Some(c) = ask_color(h, now) {
                paint_folder(paths, Some(c));
            }
        }
    }
}
