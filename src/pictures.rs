//! Icons and thumbnails. Windows makes them, a few threads fetch them, so a slow file never holds up the window.
use crate::base::*;
use crate::files::Com;
use std::collections::{HashSet, VecDeque};
use std::sync::{Condvar, Mutex, Once};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// An icon or a thumbnail, as pixels.
#[derive(Default, Clone)]
pub struct Picture {
    pub key: String,
    pub width: i32,
    pub height: i32,
    /// BGRA, premultiplied. Empty: there is none.
    pub pixels: Vec<u8>,
    /// "1920 x 1080", only for the preview.
    pub dimensions: String,
    /// The main colours, only for the preview of a picture.
    pub colors: Vec<u32>,
    /// A picture file of which only the sign of its kind could be had: it is empty or broken.
    pub sign: bool,
}

#[derive(Clone, Default)]
pub struct Wanted {
    pub key: String,
    pub path: String,
    pub size: i32,
    pub thumbnail: bool,
    pub in_cloud: bool,
    pub folder: bool,
    pub by_type: bool,
    pub dimensions: bool,
}

struct Queue {
    list: VecDeque<(Win, Wanted)>,
    busy: Option<HashSet<(isize, String)>>,
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue { list: VecDeque::new(), busy: None });
static WAKE: Condvar = Condvar::new();

fn pixels(bitmap: HBITMAP, p: &mut Picture) -> bool {
    unsafe {
        let mut info = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _)) == 0 || info.bmWidth <= 0 || info.bmHeight == 0 {
            return false;
        }
        let (width, height) = (info.bmWidth, info.bmHeight.abs());
        let mut want = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut out = vec![0u8; width as usize * height as usize * 4];
        let dc = GetDC(None);
        let ok = GetDIBits(dc, bitmap, 0, height as u32, Some(out.as_mut_ptr() as *mut _), &mut want, DIB_RGB_COLORS) == height;
        ReleaseDC(None, dc);
        if !ok {
            return false;
        }
        let clear = info.bmBitsPixel != 32 || out.iter().skip(3).step_by(4).all(|&a| a == 0);
        for c in out.as_chunks_mut::<4>().0 {
            if clear {
                c[3] = 255; // no transparency at all means it was left out
            }
            for i in 0..3 {
                c[i] = c[i].min(c[3]); // some thumbnails come without premultiplied edges
            }
        }
        (p.width, p.height, p.pixels) = (width, height, out);
        true
    }
}

fn from_icon(icon: HICON, size: i32, p: &mut Picture) {
    unsafe {
        let want = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &want, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, bitmap.into());
            _ = DrawIconEx(dc, 0, 0, icon, size, size, 0, None, DI_NORMAL);
            _ = GdiFlush();
            SelectObject(dc, old);
            pixels(bitmap, p);
            _ = DeleteObject(bitmap.into());
        }
        _ = DeleteDC(dc);
    }
}

/// Describes a file that need not exist.
#[implement(IFileSystemBindData)]
struct About(std::sync::Mutex<WIN32_FIND_DATAW>);
impl IFileSystemBindData_Impl for About_Impl {
    fn SetFindData(&self, data: *const WIN32_FIND_DATAW) -> Result<()> {
        *self.0.lock().unwrap() = unsafe { *data };
        Ok(())
    }
    fn GetFindData(&self, data: *mut WIN32_FIND_DATAW) -> Result<()> {
        unsafe { *data = *self.0.lock().unwrap() }
        Ok(())
    }
}

/// System.Image.Dimensions
const DIMENSIONS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x6444048F_4C8B_11D1_8B70_080036B11A03), pid: 13 };

/// Up to this size a PDF is read whole, so that it is not held open while it is shown and can be moved or deleted.
const WHOLE: u64 = 96 << 20;

/// A PDF that Windows' own reader has opened, with the password if it has one.
pub fn open_pdf(path: &str, word: Option<&HSTRING>) -> Result<windows::Data::Pdf::PdfDocument> {
    use windows::Data::Pdf::PdfDocument;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    let open = crate::archive::open_path(path);
    let small = std::fs::metadata(&open).is_ok_and(|m| m.len() <= WHOLE);
    if let Some(bytes) = std::fs::read(&open).ok().filter(|_| small) {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(&bytes)?;
        drop(bytes);
        writer.StoreAsync()?.join()?;
        return match word {
            Some(word) => PdfDocument::LoadFromStreamWithPasswordAsync(&stream, word)?.join(),
            None => PdfDocument::LoadFromStreamAsync(&stream)?.join(),
        };
    }
    let file = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    match word {
        Some(word) => PdfDocument::LoadFromFileWithPasswordAsync(&file, word)?.join(),
        None => PdfDocument::LoadFromFileAsync(&file)?.join(),
    }
}

/// The first page of a PDF, as Windows draws it, `wide` across. An Illustrator file mostly holds a PDF of itself and
/// is drawn the same way. Nothing is started for it: Windows' own reader of PDFs does the work.
fn first_page(path: &str, wide: u32) -> Result<crate::convert::Pixels> {
    use windows::Data::Pdf::PdfPageRenderOptions;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    let page = open_pdf(path, None)?.GetPage(0)?;
    let size = page.Size()?;
    let options = PdfPageRenderOptions::new()?;
    // The longer side decides, so that a tall page is not drawn larger than it will be shown.
    let across = if size.Height > size.Width && size.Height > 0. { (wide as f32 * size.Width / size.Height).max(16.) as u32 } else { wide };
    options.SetDestinationWidth(across)?;
    let stream = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
    let length = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(length)?.join()?;
    let mut bytes = vec![0u8; length as usize];
    reader.ReadBytes(&mut bytes)?;
    read_bytes(&bytes, "png")
}

/// A picture that is held in memory, by way of a file that is gone again at once.
fn read_bytes(bytes: &[u8], ending: &str) -> Result<crate::convert::Pixels> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let folder = format!("{}Kept", std::env::temp_dir().to_string_lossy());
    _ = std::fs::create_dir_all(&folder);
    let temp = format!("{folder}\\small-{}-{}.{ending}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    std::fs::write(&temp, bytes).map_err(|_| Error::empty())?;
    let read = crate::convert::read(&temp);
    _ = std::fs::remove_file(&temp);
    read
}

/// The small picture Photoshop keeps inside its files, ready made (image resource 1036, a JPEG).
fn inside_psd(path: &str) -> Option<crate::convert::Pixels> {
    use std::io::Read;
    let mut file = std::fs::File::open(crate::archive::open_path(path)).ok()?;
    // The resources come early in the file, before the layers: two megabytes hold them.
    let mut head = Vec::new();
    file.by_ref().take(2 << 20).read_to_end(&mut head).ok()?;
    let number = |at: usize| Some(u32::from_be_bytes(head.get(at..at + 4)?.try_into().ok()?) as usize);
    if head.get(..4)? != b"8BPS" {
        return None;
    }
    let mut at = 26 + 4 + number(26)?;
    let end = at + 4 + number(at)?;
    at += 4;
    while at + 12 <= end.min(head.len()) {
        if head.get(at..at + 4)? != b"8BIM" {
            return None;
        }
        let id = u16::from_be_bytes(head.get(at + 4..at + 6)?.try_into().ok()?);
        let name = (*head.get(at + 6)? as usize + 2) & !1;
        let size = number(at + 6 + name)?;
        let data = at + 6 + name + 4;
        if id == 1036 {
            return read_bytes(head.get(data + 28..data + size)?, "jpg").ok();
        }
        at = data + ((size + 1) & !1);
    }
    None
}

/// The whole picture of a Photoshop file, all layers together, as Photoshop keeps it at the end of the file. Made
/// smaller while it is read, so that the longer side is about `size`. Only the common kind: 8 bits, RGB or grey.
fn whole_psd(path: &str, size: u32) -> Option<crate::convert::Pixels> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(crate::archive::open_path(path)).ok()?);
    let mut head = [0u8; 26];
    file.read_exact(&mut head).ok()?;
    let big = match (&head[..4], u16::from_be_bytes([head[4], head[5]])) {
        (b"8BPS", 1) => false,
        (b"8BPS", 2) => true,
        _ => return None,
    };
    let channels = u16::from_be_bytes([head[12], head[13]]) as usize;
    let (tall, wide) = (u32::from_be_bytes(head[14..18].try_into().ok()?) as usize, u32::from_be_bytes(head[18..22].try_into().ok()?) as usize);
    let (depth, mode) = (u16::from_be_bytes([head[22], head[23]]), u16::from_be_bytes([head[24], head[25]]));
    let colours = match mode {
        1 => 1,
        3 => 3,
        _ => return None,
    };
    // Photoshop itself goes no further than 56 channels and 300,000 points: a damaged file can claim anything.
    if depth != 8 || channels < colours || channels > 56 || wide == 0 || tall == 0 || wide.max(tall) > 300_000 || wide * tall > 120_000_000 {
        return None;
    }
    let number = |file: &mut std::io::BufReader<std::fs::File>, eight: bool| -> Option<u64> {
        let mut b = [0u8; 8];
        if eight {
            file.read_exact(&mut b).ok()?;
            Some(u64::from_be_bytes(b))
        } else {
            file.read_exact(&mut b[..4]).ok()?;
            Some(u32::from_be_bytes(b[..4].try_into().ok()?) as u64)
        }
    };
    // The colour table, the notes and the layers are stepped over.
    for part in 0..3 {
        let long = number(&mut file, big && part == 2)?;
        file.seek(SeekFrom::Current(long as i64)).ok()?;
    }
    let mut two = [0u8; 2];
    file.read_exact(&mut two).ok()?;
    let packed = match u16::from_be_bytes(two) {
        0 => false,
        1 => true,
        _ => return None,
    };
    // Packed rows say first how long each one is.
    let mut longs = Vec::new();
    if packed {
        let mut all = vec![0u8; channels * tall * if big { 4 } else { 2 }];
        file.read_exact(&mut all).ok()?;
        longs = if big { all.chunks(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize).collect() } else { all.chunks(2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize).collect() };
    }
    let step = (wide.max(tall) / size.max(64) as usize).max(1);
    let (w, t) = (wide / step, tall / step);
    if w == 0 || t == 0 {
        return None;
    }
    let mut sums = vec![0u32; w * t * colours];
    let (mut row, mut tight) = (vec![0u8; wide], Vec::new());
    for channel in 0..colours {
        for y in 0..tall {
            if packed {
                let long = *longs.get(channel * tall + y)?;
                if long > wide * 2 + 64 {
                    return None; // no row grows by being packed
                }
                tight.resize(long, 0);
                file.read_exact(&mut tight).ok()?;
                unpack(&tight, &mut row);
            } else {
                file.read_exact(&mut row).ok()?;
            }
            if y / step >= t {
                continue;
            }
            let line = &mut sums[(y / step) * w * colours..];
            for x in 0..w * step {
                line[(x / step) * colours + channel] += row[x] as u32;
            }
        }
    }
    let area = (step * step) as u32;
    let mut data = vec![255u8; w * t * 4];
    for i in 0..w * t {
        let at = |c: usize| (sums[i * colours + c.min(colours - 1)] / area) as u8;
        (data[i * 4], data[i * 4 + 1], data[i * 4 + 2]) = (at(2), at(1), at(0));
    }
    Some(crate::convert::Pixels { width: w as u32, height: t as u32, data, dpi: 96. })
}

/// A row as Photoshop packs it: a count, then either that many bytes as they are or one byte that many times.
fn unpack(tight: &[u8], row: &mut [u8]) {
    let (mut at, mut to) = (0, 0);
    while at < tight.len() && to < row.len() {
        let n = tight[at] as i8;
        at += 1;
        if n >= 0 {
            let many = (n as usize + 1).min(tight.len() - at).min(row.len() - to);
            row[to..to + many].copy_from_slice(&tight[at..at + many]);
            (at, to) = (at + many, to + many);
        } else if n != -128 {
            let many = (1 - n as isize) as usize;
            let many = many.min(row.len() - to);
            if let Some(&b) = tight.get(at) {
                row[to..to + many].fill(b);
            }
            (at, to) = (at + 1, to + many);
        }
    }
}

/// A page on white paper with a thin edge, as the picture of its file.
fn paper(page: crate::convert::Pixels, p: &mut Picture) {
    let (w, t) = (page.width as usize, page.height as usize);
    if w < 4 || t < 4 || page.data.len() < w * t * 4 {
        return;
    }
    let mut out = vec![0u8; w * t * 4];
    for y in 0..t {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let edge = x == 0 || y == 0 || x == w - 1 || y == t - 1;
            let a = page.data[i + 3] as u32;
            for c in 0..3 {
                // Over white: a page without a ground of its own is paper.
                out[i + c] = if edge { 0xB4 } else { ((page.data[i + c] as u32 * a + 255 * (255 - a)) / 255) as u8 };
            }
            out[i + 3] = 255;
        }
    }
    (p.width, p.height, p.pixels) = (w as i32, t as i32, out);
}

/// How far a point is from a line between two points.
fn far(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = if dx == 0. && dy == 0. { 0. } else { (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy)).clamp(0., 1.) };
    ((px - a.0 - along * dx).powi(2) + (py - a.1 - along * dy).powi(2)).sqrt()
}

/// Lays a colour over a picture where `cover` says so (0 to 1 for each point), with soft edges.
fn lay(page: &mut crate::convert::Pixels, area: (f32, f32, f32, f32), colour: [u8; 3], cover: impl Fn(f32, f32) -> f32) {
    let (w, t) = (page.width as i32, page.height as i32);
    for y in (area.1.floor() as i32).max(0)..(area.3.ceil() as i32).min(t) {
        for x in (area.0.floor() as i32).max(0)..(area.2.ceil() as i32).min(w) {
            let much = cover(x as f32 + 0.5, y as f32 + 0.5).clamp(0., 1.);
            if much > 0. {
                let i = ((y * w + x) * 4) as usize;
                for c in 0..3 {
                    page.data[i + c] = (page.data[i + c] as f32 * (1. - much) + colour[c] as f32 * much) as u8;
                }
                page.data[i + 3] = (page.data[i + 3] as f32 * (1. - much) + 255. * much) as u8;
            }
        }
    }
}

/// A coloured band from the left edge with a few capital letters in white: "PDF" or "AI". Drawn from lines, since
/// no text can be written here, away from the window. The colour is blue, green, red, as the picture is.
fn mark(page: &mut crate::convert::Pixels, left: u32, top: u32, high: u32, colour: [u8; 3], letters: &str) {
    let (high, top, left) = (high as f32, top as f32, left as f32);
    let tall = (high * 0.52).max(7.); // of the letters
    let thick = (tall * 0.2).max(1.4);
    let bend = |cx: f32, cy: f32, rx: f32, ry: f32| -> Vec<(f32, f32)> { (0..=10).map(|i| { let a = (i as f32 / 10. - 0.5) * std::f32::consts::PI; (cx + rx * a.cos(), cy + ry * a.sin()) }).collect() };
    // Each letter: its lines in a box one high, and how wide it is.
    let shape = |letter: char| -> (Vec<Vec<(f32, f32)>>, f32) {
        match letter {
            'P' => (vec![vec![(0., 0.), (0., 1.)], [vec![(0., 0.)], bend(0.3, 0.27, 0.27, 0.27), vec![(0., 0.54)]].concat()], 0.57),
            'D' => (vec![vec![(0., 0.), (0., 1.)], [vec![(0., 0.)], bend(0.2, 0.5, 0.42, 0.5), vec![(0., 1.)]].concat()], 0.62),
            'F' => (vec![vec![(0., 0.), (0., 1.)], vec![(0., 0.), (0.52, 0.)], vec![(0., 0.5), (0.44, 0.5)]], 0.52),
            'A' => (vec![vec![(0., 1.), (0.33, 0.), (0.66, 1.)], vec![(0.12, 0.66), (0.54, 0.66)]], 0.66),
            _ => (vec![vec![(0., 0.), (0., 1.)]], 0.),
        }
    };
    let gap = tall * 0.3;
    let room = high * 0.3;
    let mut lines: Vec<((f32, f32), (f32, f32))> = Vec::new();
    let mut x = left + room + thick / 2.;
    let y = top + (high - tall) / 2.;
    for letter in letters.chars() {
        let (strokes, wide) = shape(letter);
        for stroke in strokes {
            for pair in stroke.windows(2) {
                lines.push(((x + pair[0].0 * tall, y + pair[0].1 * tall), (x + pair[1].0 * tall, y + pair[1].1 * tall)));
            }
        }
        x += wide * tall + gap + thick;
    }
    let right = (x - gap - thick / 2. + room).min(page.width as f32);
    lay(page, (left, top, right, top + high), colour, |_, _| 1.);
    lay(page, (left, top, right, top + high), [255, 255, 255], |px, py| thick / 2. + 0.5 - lines.iter().map(|l| far(px, py, l.0, l.1)).fold(f32::MAX, f32::min));
}

/// A grey padlock, `size` high, around a middle point: the sheet of a PDF that wants a password.
fn lock(page: &mut crate::convert::Pixels, cx: f32, cy: f32, size: f32) {
    let grey = [0x8E, 0x8A, 0x86];
    let (wide, body) = (size * 0.74, size * 0.56);
    let (l, t, r, b) = (cx - wide / 2., cy + size / 2. - body, cx + wide / 2., cy + size / 2.);
    let round = size * 0.1;
    // The body: a box with round corners.
    lay(page, (l, t, r, b), grey, |px, py| {
        let (dx, dy) = ((l + round - px).max(px - (r - round)).max(0.), (t + round - py).max(py - (b - round)).max(0.));
        round + 0.5 - (dx * dx + dy * dy).sqrt()
    });
    // The bow above it.
    let (thick, reach) = (size * 0.12, wide * 0.3);
    let top = cy - size / 2. + thick / 2.;
    let mut bow = vec![(cx - reach, t)];
    bow.extend((0..=12).map(|i| { let a = std::f32::consts::PI * (1. - i as f32 / 12.); (cx + reach * a.cos(), top + reach - reach * a.sin()) }));
    bow.push((cx + reach, t));
    lay(page, (l, top - thick, r, t + 1.), grey, |px, py| thick / 2. + 0.5 - bow.windows(2).map(|p| far(px, py, p[0], p[1])).fold(f32::MAX, f32::min));
    // The keyhole.
    lay(page, (l, t, r, b), [255, 255, 255], |px, py| size * 0.07 + 0.5 - far(px, py, (cx, t + body * 0.42), (cx, t + body * 0.6)));
}

/// Kinds that are simply pictures (and things that carry their own sign): they get no program icon in the corner.
const PLAIN: [&str; 18] = [".png", ".jpg", ".jpeg", ".jpe", ".gif", ".bmp", ".webp", ".tif", ".tiff", ".heic", ".heif", ".avif", ".ico", ".svg", ".jfif", ".exe", ".lnk", ".url"];

/// The icon of the program that opens files of a kind, as Windows has it on this PC, at a size. Asked once for
/// each kind and size. Nothing where Windows knows no program for the kind.
fn program_icon(kind: &str, size: i32) -> Option<std::sync::Arc<(i32, i32, Vec<u8>)>> {
    type Kept = std::collections::HashMap<(String, i32), Option<std::sync::Arc<(i32, i32, Vec<u8>)>>>;
    static KNOWN: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    if kind.len() < 2 {
        return None;
    }
    let key = (kind.to_string(), size);
    if let Some(found) = KNOWN.lock().unwrap().get_or_insert_default().get(&key) {
        return found.clone();
    }
    let found = unsafe {
        let mut name = [0u16; 520];
        let mut length = name.len() as u32;
        // 0x400: a kind nobody opens gives nothing, not the "Open with" window of Windows.
        let asked = AssocQueryStringW(ASSOCF(0x400), ASSOCSTR_EXECUTABLE, &h(kind), PCWSTR::null(), Some(PWSTR(name.as_mut_ptr())), &mut length);
        let program = String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)]);
        let lower = program.to_lowercase();
        if asked.is_err() || program.is_empty() || lower.ends_with("openwith.exe") || lower.ends_with("rundll32.exe") {
            None
        } else {
            SHCreateItemFromParsingName::<_, _, IShellItem>(&h(&program), None).ok().and_then(|item| item.cast::<IShellItemImageFactory>().ok()).and_then(|factory| factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY).ok()).and_then(|bitmap| {
                let mut icon = Picture::default();
                let ok = pixels(bitmap, &mut icon);
                _ = DeleteObject(bitmap.into());
                // A program without an icon of its own gets the blank one of Windows: fully covered, no shape.
                (ok && icon.pixels.iter().skip(3).step_by(4).any(|a| *a < 128)).then(|| std::sync::Arc::new((icon.width, icon.height, icon.pixels)))
            })
        }
    };
    KNOWN.lock().unwrap().get_or_insert_default().insert(key, found.clone());
    found
}

/// Sets the icon of the program that opens this kind of file into the lower corner of its picture: small, on
/// nothing, where the name begins.
fn badge(p: &mut Picture, kind: &str) {
    let (w, t) = (p.width, p.height);
    if w.min(t) < 40 || p.pixels.len() < (w * t * 4) as usize {
        return;
    }
    let size = ((w.min(t) as f32 * 0.24) as i32).clamp(16, 64);
    let Some(icon) = program_icon(kind, size) else { return };
    let (iw, it, data) = (icon.0, icon.1, &icon.2);
    let gap = (size / 6).max(3);
    let (left, top) = (gap, t - gap - it);
    if iw > w || top < 0 {
        return;
    }
    for y in 0..it {
        for x in 0..iw {
            let (from, to) = (((y * iw + x) * 4) as usize, (((top + y) * w + left + x) * 4) as usize);
            let a = data[from + 3] as u32;
            for c in 0..4 {
                p.pixels[to + c] = (data[from + c] as u32 + p.pixels[to + c] as u32 * (255 - a) / 255).min(255) as u8;
            }
        }
    }
}

fn fetch(want: &Wanted, p: &mut Picture) {
    // What Windows shows as the icon of the program that opens it, Kept shows as what is in it.
    if want.thumbnail && !want.in_cloud && !want.folder && !want.by_type && want.size > 32 {
        let kind = extension(&want.path);
        if kind == ".svg" {
            if let Some(drawn) = crate::drawing::of(&want.path, (want.size as u32).clamp(64, 2048)) {
                *p = Picture { key: std::mem::take(&mut p.key), ..drawn };
                if want.dimensions {
                    p.colors = crate::convert::colors(&p.pixels);
                }
            }
        } else if matches!(kind.as_str(), ".pdf" | ".ai") && std::fs::metadata(crate::archive::open_path(&want.path)).is_ok_and(|m| m.len() < 400 << 20) {
            match first_page(&want.path, (want.size as u32).clamp(64, 1024)) {
                Ok(mut page) => {
                    // Names show without their ending, so the page says what it is: a small mark in its lower corner.
                    // The icon of the program that opens it stands there; where Windows knows none, a mark drawn here.
                    if program_icon(&kind, 32).is_none() {
                        // Small and quiet, in the corner: no band of colour over the page.
                        let (wide, tall) = (page.width, page.height);
                        let high = (tall * 11 / 100).max(11);
                        mark(&mut page, wide * 5 / 100, tall.saturating_sub(high + tall * 5 / 100), high, [0x40, 0x40, 0x40], if kind == ".pdf" { "PDF" } else { "AI" });
                    }
                    paper(page, p);
                    badge(p, &kind)
                }
                // Locked or broken: a plain sheet, with a padlock when it is locked, and the same small mark in the corner.
                Err(_) if kind == ".pdf" => {
                    let t = (want.size as u32).clamp(64, 512);
                    let w = t * 3 / 4;
                    let mut sheet = crate::convert::Pixels { width: w, height: t, data: vec![255u8; (w * t * 4) as usize], dpi: 96. };
                    let known = program_icon(&kind, 32).is_some();
                    if !known {
                        let high = (t * 11 / 100).max(11);
                        mark(&mut sheet, w * 5 / 100, t.saturating_sub(high + t * 5 / 100), high, [0x40, 0x40, 0x40], "PDF");
                    }
                    if crate::peek::says_locked(&want.path) {
                        lock(&mut sheet, w as f32 / 2., t as f32 * 0.4, t as f32 * 0.3);
                    }
                    paper(sheet, p);
                    if known {
                        badge(p, &kind);
                    }
                }
                Err(_) => {}
            }
        } else if kind == ".psd" || kind == ".psb" {
            // For the large look the picture itself is read, as Photoshop last saved it; for an icon the small
            // one Photoshop keeps ready is enough.
            let whole = if want.size > 256 { whole_psd(&want.path, want.size as u32) } else { None };
            if let Some(picture) = whole.or_else(|| inside_psd(&want.path)) {
                paper(picture, p);
                badge(p, &kind);
            }
        }
        if !p.pixels.is_empty() {
            return;
        }
    }
    unsafe {
        let path = h(&want.path);
        let kind = if want.folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
        let item: Option<IShellItem> = if want.by_type {
            // Any file of this kind looks the same, so describe one instead of opening one.
            let bind: IFileSystemBindData = About(std::sync::Mutex::new(WIN32_FIND_DATAW { dwFileAttributes: kind.0, ..Default::default() })).into();
            CreateBindCtx(0).and_then(|c| c.RegisterObjectParam(w!("File System Bind Data"), &bind).and_then(|_| SHCreateItemFromParsingName(&path, &c))).ok()
        } else if crate::device::is(&want.path) {
            crate::device::item(&want.path).ok()
        } else {
            SHCreateItemFromParsingName(&path, None).ok()
        };
        if let Some(factory) = item.as_ref().and_then(|i| i.cast::<IShellItemImageFactory>().ok()) {
            let size = SIZE { cx: want.size, cy: want.size };
            let mut got = Err(Error::empty());
            let mut inside = false; // what is in the file, not a sign for its kind
            if want.thumbnail && want.in_cloud {
                got = factory.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY); // never start a download for a picture
            } else if want.thumbnail {
                got = factory.GetImage(size, SIIGBF_THUMBNAILONLY);
                inside = got.is_ok();
                got = got.or_else(|_| factory.GetImage(size, SIIGBF_RESIZETOFIT));
            }
            if let Ok(bitmap) = got.or_else(|_| factory.GetImage(size, SIIGBF_ICONONLY)) {
                pixels(bitmap, p);
                _ = DeleteObject(bitmap.into());
                // A film, a document or a design that shows what is in it also says which program it belongs to.
                // A plain picture needs no such sign, and neither do folders or programs.
                let kind = extension(&want.path);
                p.sign = want.dimensions && want.thumbnail && !inside && !want.in_cloud && !want.folder && (kind == ".svg" || crate::convert::KINDS.contains(&kind.as_str()) && crate::convert::read(&want.path).is_err());
                if inside && !want.folder && !want.by_type && !PLAIN.contains(&kind.as_str()) {
                    badge(p, &kind);
                }
            }
            if want.dimensions
                && !want.in_cloud
                && let Some(more) = item.as_ref().and_then(|i| i.cast::<IShellItem2>().ok())
                && let Ok(text) = more.GetString(&DIMENSIONS)
            {
                // Windows wraps it in invisible direction marks.
                p.dimensions = owned(text).chars().filter(|c| !('\u{200E}'..='\u{202E}').contains(c)).collect();
            }
        }
        if !p.pixels.is_empty() {
            if want.dimensions && want.thumbnail && crate::convert::KINDS.contains(&extension(&want.path).as_str()) {
                p.colors = crate::convert::colors(&p.pixels);
            }
            return;
        }
        let small = want.size <= 20;
        let mut info = SHFILEINFOW::default();
        let flags = SHGFI_ICON | if want.by_type { SHGFI_USEFILEATTRIBUTES } else { Default::default() } | if small { SHGFI_SMALLICON } else { SHGFI_LARGEICON };
        if SHGetFileInfoW(&path, kind, Some(&mut info), size_of::<SHFILEINFOW>() as u32, flags) != 0 && !info.hIcon.is_invalid() {
            from_icon(info.hIcon, GetSystemMetrics(if small { SM_CXSMICON } else { SM_CXICON }), p);
            _ = DestroyIcon(info.hIcon);
        }
    }
}

/// Whether this is the plain folder that Windows gives for a place of its own (This PC, the network) while it has not
/// found the place's real icon yet.
fn only_a_folder(p: &Picture, size: i32) -> bool {
    let mut plain = Picture::default();
    fetch(&Wanted { path: "folder".into(), size, folder: true, by_type: true, ..Default::default() }, &mut plain);
    !plain.pixels.is_empty() && plain.pixels == p.pixels
}

/// The icon of This PC, straight from the file that Windows keeps it in.
fn computer(size: i32, p: &mut Picture) {
    unsafe {
        let mut info = SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
        if SHGetStockIconInfo(SIID_DESKTOPPC, SHGSI_ICONLOCATION, &mut info).is_err() {
            return;
        }
        let mut icon = HICON::default();
        if SHDefExtractIconW(PCWSTR(info.szPath.as_ptr()), info.iIcon, 0, Some(&mut icon), None, size as u32).is_ok() && !icon.is_invalid() {
            from_icon(icon, size, p);
            _ = DestroyIcon(icon);
        }
    }
}

fn work(message: u32) {
    let _com = Com::start();
    unsafe { _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) }
    loop {
        let (window, want) = {
            let mut q = QUEUE.lock().unwrap();
            loop {
                if let Some(next) = q.list.pop_front() {
                    if q.busy.get_or_insert_default().insert((next.0.0, next.1.key.clone())) {
                        break next;
                    }
                    continue;
                }
                q = WAKE.wait(q).unwrap();
            }
        };
        let mut picture = Picture { key: want.key.clone(), ..Default::default() };
        // Right after Windows has started or while it is busy it may have no icon to give yet. Ask again before showing none.
        for wait in [0, 120, 400] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            fetch(&want, &mut picture);
            if want.path.starts_with("::") && only_a_folder(&picture, want.size) {
                if wait == 400 && want.path.eq_ignore_ascii_case(crate::device::PC) {
                    computer(want.size, &mut picture);
                }
                continue;
            }
            if !picture.pixels.is_empty() || !(want.by_type || want.path.starts_with("::") || exists(&want.path)) {
                break;
            }
        }
        window.send(message, 0, picture);
        QUEUE.lock().unwrap().busy.get_or_insert_default().remove(&(window.0, want.key));
    }
}

/// Replaces what this window wanted before, so what is on screen comes first. Answers with `message` and a `Picture`.
pub fn want(window: Win, message: u32, list: Vec<Wanted>) {
    static START: Once = Once::new();
    if list.is_empty() {
        return;
    }
    START.call_once(|| {
        for _ in 0..(cores() / 2).clamp(3, 6) {
            std::thread::spawn(move || work(message));
        }
    });
    let mut q = QUEUE.lock().unwrap();
    q.list.retain(|(w, _)| *w != window);
    q.list.extend(list.into_iter().map(|w| (window, w)));
    drop(q);
    WAKE.notify_all();
}
