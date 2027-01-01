//! Fonts: a real look at one before it is installed, with its styles, its sliders and words of one's own, and the
//! installing itself. A font is put in place for the person who is signed in, the way Windows' own Install does it, so
//! no permission is asked for. The file that is looked at is read into memory and never held open.
use crate::app::*;
use crate::base::*;
use crate::files::*;
use crate::look::*;
use crate::window::*;
use crate::words::{tr, trf};
use std::collections::HashMap;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{AddFontResourceW, InvalidateRect, RemoveFontResourceW};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SendNotifyMessageW, WM_FONTCHANGE};
use windows::core::{BOOL, HSTRING, IUnknown, Interface, PWSTR, Result};

const KINDS: [&str; 6] = [".ttf", ".otf", ".ttc", ".otc", ".woff", ".woff2"];
const LIST: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts";
/// Larger than any font there is.
const MOST: u64 = 300 << 20;

pub fn is_font(name: &str) -> bool {
    KINDS.contains(&extension(name).as_str())
}

// ---------------------------------------------------------------- what stands in the file

/// What a font says about itself.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Facts {
    pub family: String,
    /// The name Windows lists it under. A collection has one for each font in it.
    pub full: Vec<String>,
    pub version: String,
    pub maker: String,
    pub glyphs: u32,
    /// Letters drawn the PostScript way, in a file that ends in .otf.
    pub post: bool,
}

/// Reads the tables with the names. `data` is a TTF, an OTF or a collection of them, never a packed web font.
pub fn facts(data: &[u8]) -> Option<Facts> {
    let two = |at: usize| Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize);
    let four = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
    let fonts: Vec<usize> = if data.get(..4)? == b"ttcf" { (0..four(8)?.min(256)).map_while(|i| four(12 + i * 4)).collect() } else { vec![0] };
    let mut out = Facts::default();
    for start in fonts {
        out.post |= data.get(start..start + 4)? == b"OTTO";
        let table = |name: &[u8; 4]| (0..two(start + 4)?).map(|i| start + 12 + i * 16).find(|at| data.get(*at..at + 4) == Some(name)).and_then(|at| four(at + 8));
        let names = table(b"name")?;
        let (count, words) = (two(names + 2)?, names + two(names + 4)?);
        // The English one of Windows first, then any other of Windows, then the old one of the Mac.
        let get = |which: usize| {
            let mut best: Option<(u8, String)> = None;
            for i in 0..count {
                let at = names + 6 + i * 12;
                let (platform, language, id, long, from) = (two(at)?, two(at + 4)?, two(at + 6)?, two(at + 8)?, two(at + 10)?);
                if id != which {
                    continue;
                }
                let Some(raw) = data.get(words + from..words + from + long) else { continue };
                let (rank, text) = match (platform, language) {
                    (3, 0x409) => (3, None),
                    (3 | 0, _) => (2, None),
                    _ => (1, Some(raw.iter().map(|b| *b as char).collect::<String>())),
                };
                let text = text.unwrap_or_else(|| String::from_utf16_lossy(&raw.chunks_exact(2).map(|p| u16::from_be_bytes([p[0], p[1]])).collect::<Vec<_>>()));
                let text: String = text.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
                if !text.is_empty() && best.as_ref().is_none_or(|b| b.0 < rank) {
                    best = Some((rank, text));
                }
            }
            best.map(|b| b.1)
        };
        let family = get(16).or_else(|| get(1)).unwrap_or_default();
        let full = get(4).unwrap_or_else(|| family.clone());
        if !full.is_empty() && !out.full.contains(&full) {
            out.full.push(full);
        }
        if out.family.is_empty() {
            out.family = family;
            out.version = get(5).unwrap_or_default();
            out.maker = get(9).or_else(|| get(8)).unwrap_or_default();
            out.glyphs = table(b"maxp").and_then(|at| two(at + 4)).unwrap_or(0) as u32;
        }
    }
    (!out.full.is_empty()).then_some(out)
}

/// The font as Windows takes it: one made for web pages is unpacked first.
pub fn read(path: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut data = Vec::new();
    std::fs::File::open(crate::archive::open_path(path)).ok()?.take(MOST).read_to_end(&mut data).ok()?;
    let kind = match data.get(..4)? {
        b"wOFF" => DWRITE_CONTAINER_TYPE_WOFF,
        b"wOF2" => DWRITE_CONTAINER_TYPE_WOFF2,
        _ => return Some(data),
    };
    unsafe {
        let write: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let stream = write.UnpackFontFile(kind, data.as_ptr() as *const _, data.len() as u32).ok()?;
        let long = stream.GetFileSize().ok()?.min(MOST);
        let (mut from, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
        stream.ReadFileFragment(&mut from, 0, long, &mut context).ok()?;
        let out = std::slice::from_raw_parts(from as *const u8, long as usize).to_vec();
        stream.ReleaseFileFragment(context);
        Some(out)
    }
}

// ---------------------------------------------------------------- installed or not

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Place {
    #[default]
    No,
    /// For the one who is signed in: it can be taken off again here.
    Mine,
    /// For everyone on this PC, or a part of Windows.
    Everyone,
}

/// "Rubik Light (TrueType)" and "A & B (OpenType)" as names that can be compared.
fn plain(name: &str) -> Vec<String> {
    let name = name.strip_suffix(')').and_then(|n| n.rsplit_once(" (")).map_or(name, |n| n.0);
    let mut all: Vec<String> = name.split(" & ").map(|n| n.trim().to_lowercase()).collect();
    all.sort();
    all
}

/// Every font Windows lists for one of the two: its name there, and its file.
fn listed(whose: HKEY) -> Vec<(String, String)> {
    let mut out = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(whose, &HSTRING::from(LIST), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            let (mut name, mut value) = (vec![0u16; 16384], vec![0u16; 2048]);
            let (mut long, mut size) = (name.len() as u32, value.len() as u32 * 2);
            let got = RegEnumValueW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut long, None, None, Some(value.as_mut_ptr() as *mut u8), Some(&mut size));
            if got == ERROR_MORE_DATA {
                continue;
            }
            if got != ERROR_SUCCESS {
                break;
            }
            out.push((String::from_utf16_lossy(&name[..long as usize]), text(&value)));
        }
        _ = RegCloseKey(key);
    }
    out
}

fn mine(facts: &Facts) -> Vec<(String, String)> {
    let want = plain(&facts.full.join(" & "));
    listed(HKEY_CURRENT_USER).into_iter().filter(|f| plain(&f.0) == want).collect()
}

pub fn place(facts: &Facts) -> Place {
    if !mine(facts).is_empty() {
        return Place::Mine;
    }
    let want = plain(&facts.full.join(" & "));
    if listed(HKEY_LOCAL_MACHINE).iter().any(|f| plain(&f.0) == want) { Place::Everyone } else { Place::No }
}

fn home() -> Option<String> {
    Some(join(&std::env::var("LOCALAPPDATA").ok()?, "Microsoft\\Windows\\Fonts"))
}

/// Tells every program that there are other fonts now.
fn spread() {
    unsafe { _ = SendNotifyMessageW(HWND_BROADCAST, WM_FONTCHANGE, WPARAM(0), LPARAM(0)) }
}

fn unload(file: &str) {
    for _ in 0..10 {
        if !unsafe { RemoveFontResourceW(&h(file)) }.as_bool() {
            break;
        }
    }
}

fn unlist(name: &str, file: &str) {
    unload(file);
    unsafe {
        _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(LIST), &HSTRING::from(name));
    }
}

/// Puts the font in place for the one who is signed in. Answers its name.
pub fn install(path: &str) -> Option<String> {
    let data = read(path)?;
    let facts = facts(&data)?;
    let folder = home()?;
    std::fs::create_dir_all(&folder).ok()?;
    let end = if data.starts_with(b"ttcf") { ".ttc" } else if facts.post { ".otf" } else { ".ttf" };
    let same = |file: &str| std::fs::read(file).is_ok_and(|d| d == data);
    let mut file = join(&folder, &format!("{}{end}", stem(leaf(path))));
    let there = same(&file);
    if !there {
        if exists(&file) {
            file = join(&folder, &free_name(&folder, stem(leaf(path)), end));
        }
        std::fs::write(&file, &data).ok()?;
    }
    let before = mine(&facts);
    let name = format!("{} ({})", facts.full.join(" & "), if facts.post { "OpenType" } else { "TrueType" });
    let units: Vec<u16> = file.encode_utf16().chain([0]).collect();
    let done = unsafe {
        AddFontResourceW(&h(&file)) > 0 && RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(LIST), &HSTRING::from(&name), REG_SZ.0, Some(units.as_ptr() as *const _), units.len() as u32 * 2) == ERROR_SUCCESS
    };
    if !done {
        // What was there before stays as it was.
        unsafe { _ = RemoveFontResourceW(&h(&file)) };
        if !there {
            _ = std::fs::remove_file(&file);
        }
        return None;
    }
    // Another version of the same font gives way to this one, now that this one is in place.
    for (old_name, old) in before {
        if !same_path(&old, &file) {
            unload(&old);
            if same(&old) && inside(&old, &folder) {
                _ = std::fs::remove_file(&old);
            }
        }
        if old_name != name {
            unsafe { _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(LIST), &HSTRING::from(&old_name)) };
        }
    }
    Some(if facts.family.is_empty() { facts.full[0].clone() } else { facts.family })
}

/// Takes it off again. Its copy among the fonts of Windows goes only where it is the very file that is looked at.
pub fn remove(path: &str) -> Option<String> {
    let data = read(path)?;
    let facts = facts(&data)?;
    let all = mine(&facts);
    let folder = home()?;
    for (name, file) in &all {
        unlist(name, file);
        if !same_path(file, path) && inside(file, &folder) && std::fs::read(file).is_ok_and(|d| d == data) {
            _ = std::fs::remove_file(file);
        }
    }
    (!all.is_empty()).then_some(facts.family)
}

/// What came of installing or removing, for the window that asked.
pub struct Worked {
    pub words: String,
    pub good: bool,
}

// ---------------------------------------------------------------- how it looks

pub struct Face {
    name: String,
    family: HSTRING,
    values: Vec<DWRITE_FONT_AXIS_VALUE>,
}

#[derive(Clone)]
pub struct Axis {
    tag: DWRITE_FONT_AXIS_TAG,
    name: String,
    least: f32,
    most: f32,
}

/// A font that Windows draws with straight from memory.
pub struct Drawn {
    fonts: IDWriteFontCollection2,
    faces: Vec<Face>,
    axes: Vec<Axis>,
    latin: bool,
    arabic: bool,
    /// For a font of signs: the first of them.
    signs: String,
    some: IDWriteFont3,
    _file: IDWriteFontFile,
    loader: IDWriteInMemoryFontFileLoader,
    write: IDWriteFactory6,
}
impl Drop for Drawn {
    fn drop(&mut self) {
        unsafe { _ = self.write.UnregisterFontFileLoader(&self.loader) }
    }
}

fn first(names: &IDWriteLocalizedStrings) -> String {
    unsafe {
        let (mut at, mut there) = (0, BOOL(0));
        if names.FindLocaleName(&h("en-us"), &mut at, &mut there).is_err() || !there.as_bool() {
            at = 0;
        }
        let mut name = vec![0u16; names.GetStringLength(at).unwrap_or(0) as usize + 1];
        if names.GetString(at, &mut name).is_err() { String::new() } else { text(&name) }
    }
}

impl Drawn {
    fn new(write: IDWriteFactory6, data: &[u8]) -> Result<Drawn> {
        unsafe {
            let loader = write.CreateInMemoryFontFileLoader()?;
            write.RegisterFontFileLoader(&loader)?;
            let made = Self::with(&write, &loader, data);
            if made.is_err() {
                _ = write.UnregisterFontFileLoader(&loader);
            }
            made
        }
    }

    fn with(write: &IDWriteFactory6, loader: &IDWriteInMemoryFontFileLoader, data: &[u8]) -> Result<Drawn> {
        unsafe {
            // Without an owner the bytes are copied.
            let file = loader.CreateInMemoryFontFileReference(write, data.as_ptr() as *const _, data.len() as u32, None::<&IUnknown>)?;
            let set: IDWriteFontSetBuilder2 = write.CreateFontSetBuilder()?;
            set.cast::<IDWriteFontSetBuilder1>()?.AddFontFile(&file)?;
            let fonts = write.CreateFontCollectionFromFontSet(&set.CreateFontSet()?, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)?;
            let (mut faces, mut axes, mut some) = (Vec::new(), Vec::new(), None);
            let many = fonts.GetFontFamilyCount();
            for f in 0..many {
                let family = fonts.cast::<IDWriteFontCollection>()?.GetFontFamily(f)?;
                let called = first(&family.GetFamilyNames()?);
                for i in 0..family.GetFontCount().min(200) {
                    let font = family.GetFont(i)?;
                    if font.GetSimulations() != DWRITE_FONT_SIMULATIONS_NONE {
                        continue;
                    }
                    let face: IDWriteFontFace5 = font.CreateFontFace()?.cast()?;
                    let mut values = vec![DWRITE_FONT_AXIS_VALUE::default(); face.GetFontAxisValueCount() as usize];
                    face.GetFontAxisValues(&mut values)?;
                    if axes.is_empty() && face.HasVariations().as_bool() {
                        axes = Self::axes(&face).unwrap_or_default();
                    }
                    let style = first(&font.GetFaceNames()?);
                    let name = if many > 1 { format!("{called} {style}") } else { style };
                    if !faces.iter().any(|f: &Face| f.name == name) {
                        faces.push(Face { name, family: HSTRING::from(&called), values });
                    }
                    if some.is_none() {
                        some = Some(font.cast::<IDWriteFont3>()?);
                    }
                }
            }
            let some = some.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let has = |c: char| some.HasCharacter(c as u32).as_bool();
            let (latin, arabic) = (has('A') && has('n'), has('\u{0639}') && has('\u{0628}'));
            let signs = if latin || arabic { String::new() } else { (0x21..0xFFFF).chain(0x1F300..0x1FAFF).filter_map(char::from_u32).filter(|c| !c.is_control() && has(*c)).take(160).flat_map(|c| [c, ' ']).collect() };
            Ok(Drawn { fonts, faces, axes, latin, arabic, signs, some, _file: file, loader: loader.clone(), write: write.clone() })
        }
    }

    unsafe fn axes(face: &IDWriteFontFace5) -> Result<Vec<Axis>> {
        unsafe {
            let all = face.GetFontResource()?;
            let mut ranges = vec![DWRITE_FONT_AXIS_RANGE::default(); all.GetFontAxisCount() as usize];
            all.GetFontAxisRanges(&mut ranges)?;
            let mut out = Vec::new();
            for (i, r) in ranges.iter().enumerate() {
                let kind = all.GetFontAxisAttributes(i as u32);
                if r.maxValue <= r.minValue || kind.0 & DWRITE_FONT_AXIS_ATTRIBUTES_VARIABLE.0 == 0 || kind.0 & DWRITE_FONT_AXIS_ATTRIBUTES_HIDDEN.0 != 0 {
                    continue;
                }
                let name = match &r.axisTag.0.to_le_bytes() {
                    b"wght" => tr("Weight").to_string(),
                    b"wdth" => tr("Width").to_string(),
                    b"slnt" => tr("Slant").to_string(),
                    b"ital" => tr("Italic").to_string(),
                    b"opsz" => tr("For size").to_string(),
                    tag => Some(all.GetAxisNames(i as u32).map(|n| first(&n)).unwrap_or_default()).filter(|n| !n.is_empty()).unwrap_or_else(|| String::from_utf8_lossy(tag).into_owned()),
                };
                out.push(Axis { tag: r.axisTag, name, least: r.minValue, most: r.maxValue });
            }
            Ok(out)
        }
    }

    /// The letters of these words the font does not have.
    fn lacks(&self, words: &str) -> Vec<char> {
        let mut out: Vec<char> = Vec::new();
        for c in words.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{200B}'..='\u{200F}')) {
            if !out.contains(&c) && unsafe { !self.some.HasCharacter(c as u32).as_bool() } {
                out.push(c);
            }
        }
        out
    }
}

/// The font that is looked at now.
#[derive(Default)]
pub struct Shown {
    key: String,
    facts: Option<Facts>,
    drawn: Option<Drawn>,
    failed: bool,
    pub place: Place,
    /// Something is being installed or removed.
    pub busy: bool,
    face: usize,
    values: Vec<DWRITE_FONT_AXIS_VALUE>,
    pub scroll: f32,
    tall: f32,
    /// The words laid out, by their size and width, for as long as the style stays.
    laid: HashMap<(String, i32, i32), (IDWriteTextLayout, f32)>,
}

/// What the threads have read, with the file it is of.
static READ: Mutex<Vec<(String, Option<(Vec<u8>, Facts, Place)>)>> = Mutex::new(Vec::new());

const INSTALL: usize = 0;
const REMOVE: usize = 1;
const FACE: usize = 100;
const SLIDE_FACES: usize = 9050;

const ENGLISH: &str = "The quick brown fox jumps over the lazy dog";
const ARABIC: &str = "نص حكيم له سر قاطع وذو شأن عظيم مكتوب على ثوب أخضر ومغلف بجلد أزرق";

impl Window {
    /// Whether this file shows as a font: not one in an archive, on a server or a phone, which is a picture until it is copied out.
    pub(crate) fn shows_font(&self, path: &str, item: &Item) -> bool {
        !item.folder() && is_font(&item.name) && !item.in_cloud() && !self.tab().packed && !beyond(path) && self.canvas.write().cast::<IDWriteFactory6>().is_ok()
    }

    /// The selected files, where all of them are fonts that can be installed.
    pub(crate) fn chosen_fonts(&self) -> Vec<String> {
        let t = self.tab();
        if t.drives() || t.packed || t.bin() || self.pick.is_some() {
            return Vec::new();
        }
        let chosen: Vec<&Item> = t.items.iter().filter(|i| i.selected).collect();
        if chosen.is_empty() || chosen.iter().any(|i| i.folder() || !is_font(&i.name)) {
            return Vec::new();
        }
        let paths: Vec<String> = chosen.iter().map(|i| t.path_of(i)).collect();
        if beyond(&paths[0]) { Vec::new() } else { paths }
    }

    /// Whether Install stands in the bar of tools: fonts are selected, or one installer.
    pub(crate) fn can_install(&self) -> bool {
        !self.chosen_fonts().is_empty() || self.chosen_setup().is_some()
    }

    fn chosen_setup(&self) -> Option<usize> {
        let t = self.tab();
        if t.drives() || t.packed || t.bin() || self.pick.is_some() || t.chosen() != 1 {
            return None;
        }
        t.items.iter().position(|i| i.selected).filter(|&i| !t.items[i].folder() && crate::setups::installs(&t.items[i].name) && !beyond(&t.path_of(&t.items[i])))
    }

    pub fn install_chosen(&mut self) {
        let fonts = self.chosen_fonts();
        if !fonts.is_empty() {
            self.work_fonts(fonts, false);
        } else if let Some(one) = self.chosen_setup() {
            self.tab_mut().focus = Some(one);
            self.start_setup();
        }
    }

    /// Installs them one after the other in the background, or takes them off, and says what came of it.
    pub fn work_fonts(&mut self, paths: Vec<String>, take_off: bool) {
        if paths.is_empty() {
            return;
        }
        self.font.borrow_mut().busy = true;
        let window = self.win();
        std::thread::spawn(move || {
            let (mut names, mut failed) = (Vec::new(), 0);
            for p in &paths {
                match if take_off { remove(p) } else { install(p) } {
                    Some(name) => names.push(name),
                    None => failed += 1,
                }
            }
            spread();
            let words = match (names.len(), failed, take_off) {
                (1, 0, false) => trf("{} is installed", &[&names[0]]),
                (n, 0, false) => trf("Fonts installed: {}", &[&n.to_string()]),
                (0, _, false) => tr("This font could not be installed. The file may be damaged.").into(),
                (n, f, false) => trf("Fonts installed: {}. Not installed: {}", &[&n.to_string(), &f.to_string()]),
                (0, _, true) => tr("This font could not be removed").into(),
                (_, _, true) => trf("{} is removed", &[&names[0]]),
            };
            window.send(WM_FONTS, 0, Worked { words, good: failed == 0 });
        });
        self.redraw();
    }

    pub(crate) fn fonts_worked(&mut self, done: Worked) {
        self.say(&done.words, done.good);
        // Every window that shows a font looks again whether it is there.
        self.later(|_| {
            each(|w| {
                {
                    let mut f = w.font.borrow_mut();
                    f.busy = false;
                    if let Some(facts) = &f.facts {
                        let now = place(facts);
                        f.place = now;
                    }
                }
                w.redraw();
            })
        });
    }

    /// A press on something in the look at a font.
    pub fn font_pressed(&mut self, id: usize) {
        let Some(path) = self.tab().focus.and_then(|f| self.tab().items.get(f)).map(|i| self.tab().path_of(i)) else { return };
        match id {
            INSTALL | REMOVE => self.work_fonts(vec![path], id == REMOVE),
            _ => {
                let mut f = self.font.borrow_mut();
                let Some(values) = f.drawn.as_ref().and_then(|d| d.faces.get(id - FACE)).map(|face| face.values.clone()) else { return };
                (f.face, f.values) = (id - FACE, values);
                f.laid.clear();
            }
        }
        self.redraw();
    }

    /// A slider is held here.
    pub fn slide_font(&mut self, which: usize, track: Rect, x: f32) {
        let mut f = self.font.borrow_mut();
        let Some(axis) = f.drawn.as_ref().and_then(|d| d.axes.get(which)).cloned() else { return };
        let much = ((x - track.l) / track.w().max(1.)).clamp(0., 1.);
        let value = axis.least + (axis.most - axis.least) * much;
        let value = if axis.most - axis.least > 20. { value.round() } else { (value * 100.).round() / 100. };
        match f.values.iter_mut().find(|v| v.axisTag == axis.tag) {
            Some(v) => v.value = value,
            None => f.values.push(DWRITE_FONT_AXIS_VALUE { axisTag: axis.tag, value }),
        }
        f.laid.clear();
        drop(f);
        self.redraw();
    }

    /// The font in this room. In the large look with everything that can be changed, at the side only how it looks.
    pub(crate) fn paint_font(&self, path: &str, item: &Item, r: Rect) {
        let (c, look) = (&self.canvas, &self.look);
        // With the window's own number: another window that shows the same font reads it for itself.
        let own = format!("{}|", self.hwnd.0 as isize);
        let key = format!("{own}{path}|{}|{}", item.modified, item.size);
        let mut shown = self.font.borrow_mut();
        let f = &mut *shown;
        if f.key != key {
            let busy = f.busy;
            *f = Shown { key: key.clone(), busy, ..Default::default() };
            let (path, key, window) = (path.to_string(), key.clone(), self.win());
            std::thread::spawn(move || {
                let got = read(&path).and_then(|d| facts(&d).map(|f| { let p = place(&f); (d, f, p) }));
                READ.lock().unwrap().push((key, got));
                unsafe { _ = InvalidateRect(Some(window.hwnd()), None, false) }
            });
        }
        {
            let mut read = READ.lock().unwrap();
            let news: Vec<_> = read.extract_if(.., |x| x.0.starts_with(&own)).collect();
            drop(read);
            // The others were read for a file that is no longer looked at.
            for (_, got) in news.into_iter().filter(|x| x.0 == key) {
                let Some((data, facts, place)) = got else {
                    f.failed = true;
                    continue;
                };
                match c.write().cast::<IDWriteFactory6>().and_then(|w| Drawn::new(w, &data)) {
                    Ok(drawn) => {
                        // The plain style first, as one would write with.
                        let plain = |v: &Face| v.values.iter().map(|v| if v.axisTag == DWRITE_FONT_AXIS_TAG_WEIGHT { (v.value - 400.).abs() } else if v.axisTag == DWRITE_FONT_AXIS_TAG_ITALIC || v.axisTag == DWRITE_FONT_AXIS_TAG_SLANT { v.value.abs() * 1000. } else { 0. }).sum::<f32>();
                        f.face = (0..drawn.faces.len()).min_by(|a, b| plain(&drawn.faces[*a]).total_cmp(&plain(&drawn.faces[*b]))).unwrap_or(0);
                        f.values = drawn.faces[f.face].values.clone();
                        f.drawn = Some(drawn);
                    }
                    Err(_) => f.failed = true,
                }
                (f.facts, f.place) = (Some(facts), place);
            }
        }
        if f.failed || f.drawn.is_none() {
            if f.failed {
                let middle = (r.t + r.b) / 2.;
                c.text_in(tr("This font cannot be shown"), rect(r.l, middle - 22., r.r, middle), Font::Body, look.text, Align::Center, false);
                c.text_in(tr("The file may be damaged or incomplete"), rect(r.l, middle, r.r, middle + 20.), Font::Small, look.dim, Align::Center, false);
            }
            return;
        }
        let (facts, drawn) = (f.facts.as_ref().unwrap(), f.drawn.as_ref().unwrap());
        let large = self.looking && r.w() >= 200.;
        let wide = r.w() >= 440.;
        let mut y = r.t;

        // Its name, and at the other end whether it is installed.
        let button = |label: &str, id: usize, right: f32, y: f32, strong: bool| {
            let a = rect(right - c.measure(label, Font::Body) - 28., y, right, y + 30.);
            let warm = self.warm(Hot::Font, id);
            c.fill(a, if strong { look.accent } else { look.field }, look.radius);
            c.fill(a, if strong { alpha(look.on_accent, 0.12 * warm) } else { alpha(look.hover, look.hover.a * warm) }, look.radius);
            c.stroke(a, if strong { look.accent_edge } else { look.field_line }, look.radius, 1.);
            c.text_in(label, a, Font::Body, if strong { look.on_accent } else { look.text }, Align::Center, false);
            self.add(Hot::Font, a, id, "");
            a.l
        };
        let own_file = home().is_some_and(|h| inside(path, &h));
        // Answers how wide it is when it stands with its right end here.
        let state = |right: f32, y: f32| -> f32 {
            let mut at = right;
            match f.place {
                _ if f.busy => {
                    let words = tr("One moment\u{2026}");
                    let wide = c.measure(words, Font::Small);
                    c.text(words, rect(right - wide - 4., y, right, y + 30.), Font::Small, look.dim);
                    at -= wide + 4.;
                }
                Place::No => at = button(tr("Install"), INSTALL, right, y, true),
                _ => {
                    if f.place == Place::Mine && !own_file {
                        at = button(tr("Remove"), REMOVE, right, y, false) - 12.;
                    }
                    let words = if f.place == Place::Everyone { tr("Installed for everyone") } else { tr("Installed") };
                    let wide = c.measure(words, Font::Small) + 4.;
                    c.text(words, rect(at - wide, y, at, y + 30.), Font::Small, look.dim);
                    c.icon(glyph::CHECK, rect(at - wide - 20., y, at - wide - 2., y + 30.), 12., look.accent_text);
                    at -= wide + 20.;
                }
            }
            at
        };
        let end = if wide { state(r.r, y + 4.) - 16. } else { r.r };
        c.text(&facts.family, rect(r.l, y, end, y + 28.), Font::Title, look.text);
        y += 30.;
        let mut about = vec![match drawn.faces.len() { 1 => drawn.faces[0].name.clone(), n => trf("{} styles", &[&n.to_string()]) }];
        if !drawn.axes.is_empty() {
            about.push(tr("Variable").into());
        }
        if wide {
            about.push(trf("{} characters", &[&count_text(facts.glyphs as usize)]));
            about.extend(Some(facts.maker.clone()).filter(|m| !m.is_empty() && m.chars().count() < 40));
        }
        c.text(&about.join("  \u{00B7}  "), rect(r.l, y, end, y + 18.), Font::Small, look.dim);
        y += 26.;
        if !wide {
            let mut from = 0.;
            if r.h() > 120. {
                // Beside each other from the left: drawn once at the end to learn how wide it is would press twice, so
                // it simply stands at the right end of a line of its own.
                from = 38.;
                state(r.r, y);
            }
            y += from;
        }

        // The styles in one row; where they do not all fit it stands so that the chosen one is in the middle.
        if large && drawn.faces.len() > 1 && r.b - y > 110. {
            let wides: Vec<f32> = drawn.faces.iter().map(|x| c.measure(&x.name, Font::Small) + 28.).collect();
            let over = (wides.iter().sum::<f32>() - 6. - r.w()).max(0.);
            let back = (wides[..f.face].iter().sum::<f32>() + wides[f.face] / 2. - r.w() / 2.).clamp(0., over);
            let mut x = r.l - self.glide(SLIDE_FACES, back, back, 0.2);
            c.push(rect(r.l - 2., y - 2., r.r + 2., y + 28.));
            let on = |i: usize| i == f.face && drawn.faces[i].values.iter().all(|v| f.values.iter().any(|n| n == v));
            for (i, face) in drawn.faces.iter().enumerate() {
                let next = x + wides[i];
                if next > r.l && x < r.r {
                    self.pill(Hot::Font, FACE + i, &face.name, x, y, on(i), "");
                }
                x = next;
            }
            c.pop();
            y += 36.;
        }
        if large && r.b - y > 170. {
            let two = r.w() >= 520. && drawn.axes.len() > 1;
            let each = if two { (r.w() - 28.) / 2. } else { r.w() };
            for (i, axis) in drawn.axes.iter().enumerate().take(4) {
                let l = if two && i % 2 == 1 { r.l + each + 28. } else { r.l };
                let now = f.values.iter().find(|v| v.axisTag == axis.tag).map_or(axis.least, |v| v.value);
                let track = rect(l + 84., y, l + each - 50., y + 26.);
                let middle = (track.t + track.b) / 2.;
                let at = track.l + track.w() * ((now - axis.least) / (axis.most - axis.least)).clamp(0., 1.);
                c.text(&axis.name, rect(l, y, l + 80., y + 26.), Font::Small, look.dim);
                c.fill(rect(track.l, middle - 2., track.r, middle + 2.), look.field_line, look.round(2.));
                c.fill(rect(track.l, middle - 2., at, middle + 2.), look.accent, look.round(2.));
                let big = if self.hold == Hold::Axis && self.pressed_zone.index == i { 8. } else { 6.5 + 1.5 * self.warm(Hot::Axis, i) };
                c.circle(dot(at, middle), big + 1., look.card);
                c.circle(dot(at, middle), big, look.accent);
                c.text_in(&format!("{now}"), rect(track.r + 10., y, l + each, y + 26.), Font::Small, look.text, Align::Right, false);
                self.add(Hot::Axis, track, i, "");
                if !two || i % 2 == 1 || i + 1 == drawn.axes.len().min(4) {
                    y += 30.;
                }
            }
            if !drawn.axes.is_empty() {
                y += 6.;
            }
        }
        // Words of one's own.
        let own = if large { self.sample.text() } else { String::new() };
        if large && r.b - y > 100. {
            let field = rect(r.l, y, r.r, y + 32.);
            let typing = self.field == Some(Which::Sample);
            self.text_box(field, typing, self.hot.hot == Hot::SampleField);
            self.add(Hot::SampleField, field, 0, "");
            self.sample.draw(c, look, rect(field.l + 12., field.t + 1., field.r - 8., field.b - 1.), typing && self.active, tr("Type your own words here"));
            y += 40.;
        }
        let lacking = if own.trim().is_empty() { Vec::new() } else { drawn.lacks(&own) };
        if !lacking.is_empty() && r.b - y > 60. {
            let list: Vec<String> = lacking.iter().take(12).map(|c| c.to_string()).collect();
            c.text(&trf("Not in this font: {}", &[&list.join(" ")]), rect(r.l, y - 2., r.r, y + 18.), Font::Small, look.warn);
            y += 24.;
        }

        // How it writes.
        let area = rect(r.l, y, r.r, r.b);
        if area.h() < 20. {
            return;
        }
        let much = if wide { 1. } else { 0.72 };
        let mut lines: Vec<(String, f32, bool)> = Vec::new();
        if !own.trim().is_empty() {
            lines.extend([64., 40., 28., 20., 16., 13.].map(|s| (own.clone(), s, true)));
        } else if !drawn.signs.is_empty() {
            lines.push((drawn.signs.clone(), 34., false));
        } else {
            let both = drawn.latin && drawn.arabic;
            lines.push((facts.family.clone(), 56., false));
            if drawn.arabic {
                lines.push((ARABIC.into(), if both { 30. } else { 40. }, false));
            }
            if drawn.latin {
                lines.push((ENGLISH.into(), 30., false));
                lines.push(("ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz".into(), 24., false));
            }
            if drawn.arabic {
                lines.push(("ا ب ت ث ج ح خ د ذ ر ز س ش ص ض ط ظ ع غ ف ق ك ل م ن ه و ي".into(), 24., false));
            }
            lines.push((if drawn.arabic { "0123456789  ٠١٢٣٤٥٦٧٨٩  !?&@%()".into() } else { "0123456789  !?&@%()[]{}".into() }, 24., false));
            for s in [48., 36., 24., 18., 14., 12.] {
                if drawn.latin {
                    lines.push((ENGLISH.into(), s, true));
                }
                if drawn.arabic {
                    lines.push((ARABIC.into(), s, true));
                }
            }
        }
        c.push(area);
        let mut at = area.t - f.scroll;
        let room = area.w() - 10.;
        for (words, size, label) in lines {
            let size = (size * much).round();
            let key = (words.clone(), size as i32, room as i32);
            if !f.laid.contains_key(&key)
                && let Some(l) = lay(drawn, &drawn.faces[f.face].family, &f.values, &words, size, room)
            {
                f.laid.insert(key.clone(), l);
            }
            let Some((layout, tall)) = f.laid.get(&key) else { continue };
            if label {
                if at + 16. > area.t && at < area.b {
                    c.text(&format!("{size}"), rect(area.l, at, area.r, at + 16.), Font::Small, look.faint);
                }
                at += 16.;
            }
            if at + tall > area.t && at < area.b {
                let place = c.flip(rect(area.l, at, area.l + room, at + tall));
                c.draw(layout, dot(place.l, place.t), look.text);
            }
            at += tall + 14.;
        }
        c.pop();
        f.tall = at + f.scroll - area.t;
        let most = (f.tall - area.h()).max(0.);
        if f.scroll > most {
            f.scroll = most;
            self.redraw();
        }
        if f.tall > area.h() {
            let top = area.t + f.scroll / f.tall * area.h();
            c.fill(rect(area.r - 4., top, area.r - 1., top + area.h() * area.h() / f.tall), look.faint, look.round(2.));
        }
        self.add(Hot::Pages, area, 0, "");
    }

    /// Whether a font stands large in front, with its line for words of one's own.
    pub(crate) fn takes_sample(&self) -> bool {
        self.looking && self.zones.borrow().iter().any(|z| z.hot == Hot::SampleField)
    }

    /// The wheel over a font. False where none is shown.
    pub(crate) fn scroll_font(&mut self, by: f32) -> bool {
        let shows = self.tab().items.iter().enumerate().find(|(i, x)| if self.looking || self.tab().gallery() { self.tab().focus == Some(*i) } else { x.selected }).is_some_and(|(_, x)| self.shows_font(&self.tab().path_of(x), x));
        if shows {
            let mut f = self.font.borrow_mut();
            f.scroll = (f.scroll + by).max(0.);
            drop(f);
            self.redraw();
        }
        shows
    }
}

/// These words in the font, as wide as there is room, and how high they are then.
fn lay(d: &Drawn, family: &HSTRING, values: &[DWRITE_FONT_AXIS_VALUE], words: &str, size: f32, room: f32) -> Option<(IDWriteTextLayout, f32)> {
    unsafe {
        let format = d.write.CreateTextFormat(family, &d.fonts, values, size, &h("")).ok()?;
        let units: Vec<u16> = words.encode_utf16().collect();
        let layout = d.write.CreateTextLayout(&units, &format, room, 10_000.).ok()?;
        // Arabic is written from the right, in an English window too.
        if words.chars().any(|c| matches!(c, '\u{0590}'..='\u{08FF}')) && words.chars().find(|c| c.is_alphabetic()).is_some_and(|c| matches!(c, '\u{0590}'..='\u{08FF}')) {
            _ = layout.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
        }
        _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK);
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut m).ok()?;
        Some((layout, m.height.ceil()))
    }
}
