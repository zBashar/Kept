//! SVG files as pictures. Windows itself only shows the icon of the browser for them.
use crate::pictures::Picture;
use resvg::{tiny_skia, usvg};
use std::sync::OnceLock;

/// Larger ones are no drawings for a small picture any more.
const MOST: u64 = 16 << 20;

/// The fonts of this PC, read when the first drawing with words in it is shown.
fn fonts() -> &'static usvg::FontdbResolver {
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(|| {
        usvg::FontdbResolver::new(|| {
            let (mut all, begun) = (usvg::fontdb::Database::new(), crate::base::ticks());
            all.load_system_fonts();
            crate::peek::note(&format!("{} fonts for drawings read in {} ms", all.len(), crate::base::ticks() - begun));
            all.set_sans_serif_family("Segoe UI");
            all
        })
    })
}

/// The drawing, its longer side `size` points. Its own size goes into `dimensions`.
pub fn draw(data: &[u8], size: u32) -> Option<Picture> {
    let how = usvg::Options { font_family: "Segoe UI".into(), ..Default::default() };
    // Nothing else is opened because of a drawing: only pictures that are inside of it.
    let mut from = usvg::Resolvers { font: fonts(), ..Default::default() };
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
    let me = std::process::id().to_string();
    if std::fs::read_to_string(&note).is_ok_and(|by| by != me) {
        return None;
    }
    _ = std::fs::create_dir_all(note.parent()?);
    _ = std::fs::write(&note, &me);
    let begun = crate::base::ticks();
    let drawn = draw(&data, size);
    crate::peek::note(&format!("drawing at {size}: {} in {} ms", if drawn.is_some() { "there" } else { "nothing" }, crate::base::ticks() - begun));
    _ = std::fs::remove_file(&note);
    drawn
}
