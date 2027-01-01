//! SVG files as pictures. Windows itself only shows the icon of the browser for them.
use crate::base::*;
use crate::pictures::Picture;
use resvg::usvg::{FontData, FontKey, FontResolver};
use resvg::{tiny_skia, usvg};
use std::sync::Mutex;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, Error, Interface, Result};

/// Larger ones are no drawings for a small picture any more.
const MOST: u64 = 16 << 20;

/// The fonts of this PC, as Windows lists them: only the files of those that a drawing really uses are read.
struct Fonts;

/// The font files found so far, each with its place in a collection. The number of one is what the drawing knows it by.
static FOUND: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

/// Looked through for a letter that the wanted font does not have.
const OTHERS: [&str; 10] = ["Segoe UI", "Segoe UI Symbol", "Segoe UI Emoji", "Microsoft YaHei", "Yu Gothic", "Malgun Gothic", "Nirmala UI", "Leelawadee UI", "Ebrima", "Arial"];

/// The font of this name that comes closest, where it has this letter.
fn find(names: &[&str], font: &usvg::Font, letter: Option<char>, used: &[FontKey]) -> Option<FontKey> {
    unsafe {
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut all = None;
        write.GetSystemFontCollection(&mut all, false).ok()?;
        let all = all?;
        let style = if font.style() == usvg::FontStyle::Normal { DWRITE_FONT_STYLE_NORMAL } else { DWRITE_FONT_STYLE_ITALIC };
        for name in names {
            let (mut at, mut there) = (0, BOOL(0));
            if all.FindFamilyName(&h(name), &mut at, &mut there).is_err() || !there.as_bool() {
                continue;
            }
            let one = || -> Result<(String, u32)> {
                let found = all.GetFontFamily(at)?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT(font.weight() as i32), DWRITE_FONT_STRETCH(font.stretch() as i32 + 1), style)?;
                if let Some(c) = letter
                    && !found.HasCharacter(c as u32)?.as_bool()
                {
                    return Err(Error::empty());
                }
                let face = found.CreateFontFace()?;
                let (mut count, mut file) = (1, [None]);
                face.GetFiles(&mut count, Some(file.as_mut_ptr()))?;
                let [Some(file)] = file else { return Err(Error::empty()) };
                let loader: IDWriteLocalFontFileLoader = file.GetLoader()?.cast()?;
                let (mut key, mut long) = (std::ptr::null_mut(), 0);
                file.GetReferenceKey(&mut key, &mut long)?;
                let mut path = vec![0u16; loader.GetFilePathLengthFromKey(key, long)? as usize + 1];
                loader.GetFilePathFromKey(key, long, &mut path)?;
                Ok((text(&path), face.GetIndex()))
            };
            let Ok(one) = one() else { continue };
            let mut found = FOUND.lock().unwrap();
            let at = found.iter().position(|f| *f == one).unwrap_or_else(|| {
                found.push(one);
                found.len() - 1
            });
            let key = FontKey(at as u64);
            if !used.contains(&key) {
                return Some(key);
            }
        }
        None
    }
}

impl FontResolver for Fonts {
    fn select_font(&self, font: &usvg::Font) -> Option<FontKey> {
        let mut names: Vec<&str> = font.families().iter().map(|f| match f {
            usvg::FontFamily::Serif => "Times New Roman",
            usvg::FontFamily::SansSerif => "Segoe UI",
            usvg::FontFamily::Cursive => "Comic Sans MS",
            usvg::FontFamily::Fantasy => "Impact",
            usvg::FontFamily::Monospace => "Consolas",
            usvg::FontFamily::Named(name) => name.as_str(),
        }).collect();
        names.extend(["Segoe UI", "Arial"]);
        find(&names, font, None, &[])
    }
    fn select_fallback(&self, c: char, font: &usvg::Font, used: &[FontKey]) -> Option<FontKey> {
        find(&OTHERS, font, Some(c), used)
    }
    fn load(&self, key: FontKey) -> Option<FontData> {
        let (file, index) = FOUND.lock().unwrap().get(key.0 as usize)?.clone();
        Some(FontData::new(std::fs::read(file).ok()?, index))
    }
}

/// The drawing, its longer side `size` points. Its own size goes into `dimensions`.
pub fn draw(data: &[u8], size: u32) -> Option<Picture> {
    let how = usvg::Options { font_family: "Segoe UI".into(), ..Default::default() };
    // Nothing else is opened because of a drawing: only pictures that are inside of it.
    let mut from = usvg::Resolvers { font: &Fonts, ..Default::default() };
    from.image_href.resolve_string = Box::new(|_, _, _| None);
    let tree = usvg::Tree::from_data(data, &how, &from).ok()?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = size as f32 / w.max(h);
    let (wide, tall) = (((w * scale).round() as u32).clamp(1, size), ((h * scale).round() as u32).clamp(1, size));
    let mut sheet = tiny_skia::Pixmap::new(wide, tall)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(wide as f32 / w, tall as f32 / h), &mut sheet.as_mut());
    let mut pixels = sheet.take();
    if !pixels.iter().skip(3).step_by(4).any(|a| *a > 0) {
        return None; // nothing to be seen: the icon says more
    }
    for c in pixels.as_chunks_mut::<4>().0 {
        c.swap(0, 2);
    }
    ground(&mut pixels);
    Some(Picture { width: wide as i32, height: tall as i32, pixels, dimensions: format!("{} x {}", w.round(), h.round()), ..Default::default() })
}

/// A drawing without a ground of its own gets one that it can be seen on: a black logo white paper, a white one dark.
fn ground(pixels: &mut [u8]) {
    let (mut light, mut cover) = (0u64, 0u64);
    for c in pixels.as_chunks::<4>().0 {
        light += (c[0] as u64 + c[1] as u64 * 6 + c[2] as u64 * 3) / 10;
        cover += c[3] as u64;
    }
    if cover >= pixels.len() as u64 / 4 * 250 {
        return;
    }
    let paper = if light * 100 > cover * 82 { 0x2Bu32 } else { 0xFF };
    for c in pixels.as_chunks_mut::<4>().0 {
        let left = 255 - c[3] as u32;
        for i in 0..3 {
            c[i] = (c[i] as u32 + paper * left / 255).min(255) as u8;
        }
        c[3] = 255;
    }
}

/// The picture of this file. Should a drawing ever bring Kept down, it is not drawn again, so that its folder can be
/// opened: a note lies there while it is being drawn.
pub fn of(path: &str, size: u32) -> Option<Picture> {
    let real = crate::archive::open_path(path);
    let about = std::fs::metadata(&real).ok()?;
    if about.len() > MOST {
        return None;
    }
    let data = std::fs::read(&real).ok()?;
    use std::hash::{Hash, Hasher};
    let mut name = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut name);
    let note = std::env::temp_dir().join("Kept").join(format!("drawing-{:x}", name.finish()));
    // Kept can also have been closed in that moment: only after the second time it is believed, and for a day.
    let me = std::process::id().to_string();
    let before = std::fs::read_to_string(&note).unwrap_or_default();
    let (by, times) = before.split_once(' ').unwrap_or((&me, "0"));
    let times = times.parse::<u32>().unwrap_or(0) + (by != me) as u32;
    let fresh = std::fs::metadata(&note).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 86400));
    if times >= 2 && fresh {
        return None;
    }
    _ = std::fs::create_dir_all(note.parent()?);
    _ = std::fs::write(&note, format!("{me} {times}"));
    let begun = crate::base::ticks();
    let drawn = draw(&data, size);
    crate::peek::note(&format!("drawing at {size}: {} in {} ms", if drawn.is_some() { "there" } else { "nothing" }, crate::base::ticks() - begun));
    _ = std::fs::remove_file(&note);
    drawn
}
