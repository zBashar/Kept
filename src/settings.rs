//! Settings: one small text file. Unknown lines are ignored, so an older version can read a newer file.
use crate::base::*;
use crate::files::Sort;
use crate::look::Theme;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

pub fn known_folder(id: &GUID) -> String {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) }.map_or(String::new(), owned)
}

/// Where Kept keeps its own files.
pub fn folder() -> String {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| {
        // Only the tests set this, so that they never touch someone's own settings.
        let path = std::env::var("KEPT_FOLDER").unwrap_or_else(|_| join(&known_folder(&FOLDERID_LocalAppData), crate::NAME));
        _ = std::fs::create_dir_all(&path);
        path
    })
    .clone()
}

/// How one folder is shown.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct View {
    /// 0: the details list. -1: columns, the folders above shown beside this one.
    pub icons: i32,
    pub sort: Sort,
    pub down: bool,
    /// Files standing together under a title: 0 not, 1 by kind, 2 by date, 3 by size.
    pub group: u8,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub place: Option<[i32; 4]>,
    pub maximized: bool,
    /// How large somebody made the window in which a file is chosen for another program: screen, width, height.
    pub pick_sizes: Vec<(String, i32, i32)>,
    /// Where the last one was chosen.
    pub pick_folder: String,
    /// Where a file was last saved through Kept's small window.
    pub save_folder: String,
    pub hidden: bool,
    pub extensions: bool,
    /// Folders show how much is in them, counted in the background.
    pub sizes: bool,
    pub preview: bool,
    /// Test versions too. On until there is a first real release.
    pub tests: bool,
    /// The list of all names on this PC.
    pub find: bool,
    /// Small movements, such as a tile that lifts under the mouse.
    pub motion: bool,
    /// When a program asks for a file, Kept comes forward to choose it in.
    pub dialogs: bool,
    /// Whether that was ever chosen in the settings. Until then it follows the File Explorer switch.
    pub dialogs_chosen: bool,
    /// An "off" from before the one switch meant everything has been set aside once.
    pub together: bool,
    /// A preview shows the details of the file below it.
    pub details: bool,
    /// The settings were shown once, on the first start.
    pub seen: bool,
    /// A copy from before Kept took the place of File Explorer by itself was given that once.
    pub offered: bool,
    /// Which of Kept's own icons Windows was last told about: it keeps old ones in a store of its own.
    pub icon: u8,
    /// Yes or no to Kept in place of File Explorer was said in the installer: the first start changes nothing.
    pub chosen: bool,
    /// Kept started again for an update that was asked for in the settings: they open again, on the same page.
    pub after_update: bool,
    /// Windows + E opens Kept, also while File Explorer keeps the folders.
    pub win_e: bool,
    /// Keys that open Kept from anywhere, such as Ctrl+Alt+K. Empty: none.
    pub hotkey: String,
    /// "en", "ar", or empty for the language of Windows.
    pub language: String,
    /// The last choice of a language, in any of our programs, that was taken over here.
    pub language_seen: u64,
    pub sidebar: f32,
    pub pane: f32,
    /// Modified, type, size.
    pub columns: [f32; 3],
    /// For folders that have none of their own.
    pub view: View,
    pub theme: Theme,
    pub pins: Vec<String>,
    /// The order of the folders at the top of the sidebar, where it was changed by dragging.
    pub order: Vec<String>,
    /// Places taken out of the sidebar. The folders themselves are untouched.
    pub hide: Vec<String>,
    pub tabs: Vec<String>,
    pub tab: usize,
    pub folders: BTreeMap<String, View>,
    /// Folders with a colour of their own.
    pub colors: BTreeMap<String, u32>,
    /// Which tags a path carries, one bit for each of `look::TAGS`, and the path as it is spelled.
    pub tags: BTreeMap<String, (u8, String)>,
}

/// What the person chose in Windows' own explorer.
fn windows_says(name: PCWSTR, value: u32) -> bool {
    let (mut v, mut size) = (0u32, 4u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut size)) == ERROR_SUCCESS && v == value }
}

fn view_text(v: &View) -> String {
    format!("{}\t{}\t{}\t{}", v.icons, v.sort as i32, v.down as i32, v.group)
}
fn read_view(text: &str) -> View {
    let n: Vec<i32> = text.split('\t').map(|p| p.parse().unwrap_or(0)).collect();
    let at = |i: usize| n.get(i).copied().unwrap_or(0);
    View { icons: if at(0) <= 0 { at(0).max(crate::paint::LIST) } else { at(0).clamp(48, 256) }, sort: Sort::from(at(1)), down: at(2) != 0, group: at(3).clamp(0, 3) as u8 }
}

/// Whether Kept's own folder on this PC was made before that moment (seconds since 1970).
pub fn older_than(moment: u64) -> bool {
    std::fs::metadata(folder()).and_then(|m| m.created()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|d| d.as_secs() < moment)
}

impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings {
            place: None,
            maximized: false,
            pick_sizes: Vec::new(),
            pick_folder: String::new(),
            save_folder: String::new(),
            hidden: windows_says(w!("Hidden"), 1),
            extensions: !windows_says(w!("HideFileExt"), 1),
            sizes: false,
            preview: false,
            tests: false,
            find: true,
            motion: true,
            dialogs: false,
            dialogs_chosen: false,
            together: false,
            details: false,
            seen: false,
            offered: false,
            icon: 0,
            chosen: false,
            after_update: false,
            win_e: false,
            hotkey: String::new(),
            language: String::new(),
            language_seen: 0,
            sidebar: 220.,
            pane: 300.,
            columns: [150., 140., 90.],
            view: View::default(),
            theme: Theme::default(),
            pins: Vec::new(),
            order: Vec::new(),
            hide: Vec::new(),
            tabs: Vec::new(),
            tab: 0,
            folders: BTreeMap::new(),
            colors: BTreeMap::new(),
            tags: BTreeMap::new(),
        };
        // Another program may be looking at the file just now. Starting without it would throw away what was set.
        let file = join(&folder(), "settings.txt");
        let bytes = (0..40).find_map(|_| match std::fs::read(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                std::thread::sleep(std::time::Duration::from_millis(50));
                None
            }
            read => Some(read.unwrap_or_default()),
        });
        let text = String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
        // Test versions: off unless chosen. Up to version 1.0.0 the setting was written as "tests" and was on for
        // everybody, which was right while there were only test versions. Only a copy that was in use before the
        // first release (23 December 2026, 23:19 world time) keeps it on from that older line. The age of Kept's
        // own folder tells: the settings file itself is written anew with every change.
        let (mut early, mut tests_before) = (None, false);
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let n: i32 = value.parse().unwrap_or(0);
            let numbers = || value.split(' ').filter_map(|p| p.parse::<i32>().ok()).collect::<Vec<_>>();
            match key {
                "window" => s.place = numbers().try_into().ok(),
                // The older "pick" held whatever size the window had when it closed, also one it was squeezed into.
                "pickscreen" => {
                    let mut parts = value.rsplitn(3, ' ');
                    if let (Some(h), Some(w), Some(screen)) = (parts.next().and_then(|p| p.parse().ok()), parts.next().and_then(|p| p.parse().ok()), parts.next()) {
                        s.pick_sizes.push((screen.into(), w, h));
                    }
                }
                "pickfolder" => s.pick_folder = value.to_string(),
                "savefolder" => s.save_folder = value.to_string(),
                "maximized" => s.maximized = n != 0,
                "hidden" => s.hidden = n != 0,
                "extensions" => s.extensions = n != 0,
                "sizes" => s.sizes = n != 0,
                "preview" => s.preview = n != 0,
                "tests" => tests_before = n != 0,
                "early" => early = Some(n != 0),
                "find" => s.find = n != 0,
                "motion" => s.motion = n != 0,
                "dialogs" => (s.dialogs, s.dialogs_chosen) = (n != 0, true),
                "together" => s.together = n != 0,
                "details" => s.details = n != 0,
                "seen" => s.seen = n != 0,
                "offered" => s.offered = n != 0,
                "icon" => s.icon = n.clamp(0, 255) as u8,
                "chosen" => s.chosen = n != 0,
                "afterupdate" => s.after_update = n != 0,
                "wine" => s.win_e = n != 0,
                "hotkey" => s.hotkey = value.to_string(),
                "language" => s.language = value.to_string(),
                "languageseen" => s.language_seen = value.parse().unwrap_or(0),
                "sidebar" => s.sidebar = n.clamp(140, 480) as f32,
                "pane" => s.pane = n.clamp(200, 640) as f32,
                "columns" => {
                    for (i, c) in numbers().into_iter().take(3).enumerate() {
                        s.columns[i] = c.clamp(60, 400) as f32;
                    }
                }
                "view" => s.view = read_view(value),
                k if s.theme.kit.line(k, value) => {}
                // Lines of before the shared styles: the closest of today's styles takes their place. Glass and
                // Clear glass are Frosted now.
                "style" => s.theme.kit.look = ["Windows", "Mac", "Kashkool", "Aero", "Frosted"][n.clamp(0, 4) as usize].into(),
                "back" if n == 3 && s.theme.kit.look == "Mac" => s.theme.kit.look = "Liquid Glass".into(),
                "back" => {}
                "dark" => s.theme.kit.dark = Some(n != 0),
                "palette" if n == 7 && s.theme.kit.look == "Mac" => _ = s.theme.kit.line("kit_style", "Midnight"),
                "palette" => {
                    if !matches!(s.theme.kit.look.as_str(), "Frosted" | "Liquid Glass") {
                        s.theme.kit.line("kit_style_tone", &n.clamp(0, 11).to_string());
                    }
                }
                // The accent colour once stood beside the colours of the style. There is one colour now, and what was chosen stays.
                "accent" => s.theme.kit.colour = u32::from_str_radix(value, 16).ok().filter(|c| *c <= 0xFFFFFF).or(s.theme.kit.colour),
                "font" => s.theme.font = value.into(),
                "text" => s.theme.text = n.clamp(85, 150) as f32 / 100.,
                "room" => s.theme.room = n.clamp(0, 2) as usize,
                "folders" => s.theme.folder = n.clamp(0, 4) as usize,
                "pin" => s.pins.push(value.into()),
                "order" => s.order.push(value.into()),
                "hide" => s.hide.push(value.into()),
                "tab" => s.tabs.push(value.into()),
                "current" => s.tab = n.max(0) as usize,
                "folder" => {
                    if let Some((path, view)) = value.split_once('\t') {
                        s.folders.insert(path.into(), read_view(view));
                    }
                }
                "tag" => {
                    if let Some((bits, path)) = value.split_once(' ') {
                        s.tags.extend(bits.parse::<u8>().ok().filter(|b| *b != 0).map(|b| (crate::base::key(path), (b, path.to_string()))));
                    }
                }
                "color" => {
                    if let Some((color, path)) = value.split_once(' ') {
                        s.colors.extend(u32::from_str_radix(color, 16).ok().map(|c| (path.to_string(), c)));
                    }
                }
                _ => {}
            }
        }
        let from_before = older_than(1_798_067_948);
        s.tests = early.unwrap_or(tests_before && from_before);
        s
    }

    /// A file or folder has a new name or place: its colour and tags go with it, and those of what is inside it.
    pub fn carry(&mut self, from: &str, to: &str) -> bool {
        self.carry_all(&[(from.to_string(), to.to_string())])
    }

    /// As `carry`, for all of a job at once: when two swap their names, each keeps its own colour. The pins at the side and
    /// the view a folder was given go along too.
    pub fn carry_all(&mut self, moved: &[(String, String)]) -> bool {
        use crate::base::{key, parent, trimmed};
        let map: std::collections::HashMap<String, &(String, String)> = moved.iter().filter(|(a, b)| !a.is_empty() && trimmed(a) != trimmed(b)).map(|m| (key(&m.0), m)).collect();
        if map.is_empty() {
            return false;
        }
        // The spelling keeps its capitals: the new beginning, then what came after the old one.
        let place = |path: &str| {
            let low = key(path);
            let mut up = low.as_str();
            while !up.is_empty() {
                if let Some((from, to)) = map.get(up) {
                    let rest: String = path.chars().skip(trimmed(from).chars().count()).collect();
                    return Some(format!("{}{rest}", trimmed(to)));
                }
                up = parent(up);
            }
            None
        };
        let mut changed = false;
        let colors: Vec<_> = self.colors.keys().filter_map(|k| place(k).map(|n| (k.clone(), key(&n)))).collect();
        let colors: Vec<_> = colors.into_iter().filter_map(|(k, n)| self.colors.remove(&k).map(|c| (n, c))).collect();
        let tags: Vec<_> = self.tags.iter().filter_map(|(k, (_, spelled))| place(spelled).map(|n| (k.clone(), n))).collect();
        let tags: Vec<_> = tags.into_iter().filter_map(|(k, n)| self.tags.remove(&k).map(|(bits, _)| (key(&n), (bits, n)))).collect();
        let folders: Vec<_> = self.folders.keys().filter_map(|k| place(k).map(|n| (k.clone(), key(&n)))).collect();
        let folders: Vec<_> = folders.into_iter().filter_map(|(k, n)| self.folders.remove(&k).map(|v| (n, v))).collect();
        changed |= !colors.is_empty() || !tags.is_empty() || !folders.is_empty();
        self.colors.extend(colors);
        self.tags.extend(tags);
        self.folders.extend(folders);
        for pin in &mut self.pins {
            if let Some(new) = place(pin) {
                *pin = new;
                changed = true;
            }
        }
        changed
    }

    pub fn save(&self) {
        let mut out = String::new();
        let mut put = |key: &str, value: &str| {
            out.push_str(key);
            out.push('=');
            out.push_str(value);
            out.push('\n');
        };
        let on = |b: bool| if b { "1" } else { "0" };
        if let Some([x, y, w, h]) = self.place {
            put("window", &format!("{x} {y} {w} {h}"));
        }
        put("maximized", on(self.maximized));
        for (screen, w, h) in &self.pick_sizes {
            put("pickscreen", &format!("{screen} {w} {h}"));
        }
        put("pickfolder", &self.pick_folder);
        put("savefolder", &self.save_folder);
        put("hidden", on(self.hidden));
        put("extensions", on(self.extensions));
        put("sizes", on(self.sizes));
        put("preview", on(self.preview));
        put("early", on(self.tests));
        put("find", on(self.find));
        put("motion", on(self.motion));
        put("together", on(self.together));
        if self.dialogs_chosen {
            put("dialogs", on(self.dialogs));
        }
        put("details", on(self.details));
        put("seen", on(self.seen));
        put("offered", on(self.offered));
        put("icon", &self.icon.to_string());
        put("chosen", on(self.chosen));
        if self.after_update {
            put("afterupdate", "1");
        }
        put("wine", on(self.win_e));
        put("hotkey", &self.hotkey);
        put("language", &self.language);
        put("languageseen", &self.language_seen.to_string());
        put("sidebar", &(self.sidebar as i32).to_string());
        put("pane", &(self.pane as i32).to_string());
        put("columns", &self.columns.map(|c| (c as i32).to_string()).join(" "));
        put("view", &view_text(&self.view));
        let t = &self.theme;
        for line in t.kit.lines().lines() {
            if let Some((key, value)) = line.split_once('=') {
                put(key, value);
            }
        }
        if !t.font.is_empty() {
            put("font", &t.font);
        }
        put("text", &((t.text * 100.).round() as i32).to_string());
        put("room", &t.room.to_string());
        put("folders", &t.folder.to_string());
        self.pins.iter().for_each(|p| put("pin", p));
        self.order.iter().for_each(|p| put("order", p));
        self.hide.iter().for_each(|p| put("hide", p));
        self.tabs.iter().for_each(|p| put("tab", p));
        put("current", &self.tab.to_string());
        self.folders.iter().for_each(|(p, v)| put("folder", &format!("{p}\t{}", view_text(v))));
        self.colors.iter().for_each(|(p, c)| put("color", &format!("{c:06X} {p}")));
        self.tags.values().for_each(|(bits, p)| put("tag", &format!("{bits} {p}")));
        // Written beside the old file first, so a power cut can not leave half a file.
        let file = join(&folder(), "settings.txt");
        let fresh = format!("{file}.new");
        if std::fs::write(&fresh, out).is_ok() {
            _ = std::fs::rename(&fresh, &file);
        }
    }

    pub fn view_for(&self, path: &str) -> View {
        self.folders.get(&key(path)).copied().unwrap_or(self.view)
    }

    pub fn remember(&mut self, path: &str, view: View) {
        if self.folders.len() >= 5000 {
            self.folders.pop_first();
        }
        self.folders.insert(key(path), view);
    }
}
