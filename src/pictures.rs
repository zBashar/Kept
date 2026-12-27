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
#[derive(Default)]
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

/// The first page of a PDF, as Windows draws it, `wide` across. An Illustrator file mostly holds a PDF of itself and
/// is drawn the same way. Nothing is started for it: Windows' own reader of PDFs does the work.
fn first_page(path: &str, wide: u32) -> Result<crate::convert::Pixels> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let page = PdfDocument::LoadFromFileAsync(&file)?.join()?.GetPage(0)?;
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
    if depth != 8 || channels < colours || wide == 0 || tall == 0 || wide * tall > 120_000_000 {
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
                tight.resize(*longs.get(channel * tall + y)?, 0);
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

fn fetch(want: &Wanted, p: &mut Picture) {
    // What Windows shows as the icon of the program that opens it, Kept shows as what is in it.
    if want.thumbnail && !want.in_cloud && !want.folder && !want.by_type && want.size > 32 {
        let kind = extension(&want.path);
        if matches!(kind.as_str(), ".pdf" | ".ai") && std::fs::metadata(crate::archive::open_path(&want.path)).is_ok_and(|m| m.len() < 400 << 20) {
            match first_page(&want.path, (want.size as u32).clamp(64, 1024)) {
                Ok(page) => paper(page, p),
                // Locked or broken: a plain sheet with a red band, not the sign of whatever program opens PDFs.
                Err(_) if kind == ".pdf" => {
                    let t = (want.size as u32).clamp(64, 512);
                    let w = t * 3 / 4;
                    let mut data = vec![255u8; (w * t * 4) as usize];
                    for y in t * 62 / 100..t * 80 / 100 {
                        for x in 0..w * 70 / 100 {
                            let i = ((y * w + x) * 4) as usize;
                            data[i..i + 4].copy_from_slice(&[0x35, 0x3B, 0xD9, 255]);
                        }
                    }
                    paper(crate::convert::Pixels { width: w, height: t, data, dpi: 96. }, p);
                }
                Err(_) => {}
            }
        } else if kind == ".psd" || kind == ".psb" {
            // For the large look the picture itself is read, as Photoshop last saved it; for an icon the small
            // one Photoshop keeps ready is enough.
            let whole = if want.size > 256 { whole_psd(&want.path, want.size as u32) } else { None };
            if let Some(picture) = whole.or_else(|| inside_psd(&want.path)) {
                paper(picture, p);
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
        } else {
            SHCreateItemFromParsingName(&path, None).ok()
        };
        if let Some(factory) = item.as_ref().and_then(|i| i.cast::<IShellItemImageFactory>().ok()) {
            let size = SIZE { cx: want.size, cy: want.size };
            let mut got = Err(Error::empty());
            if want.thumbnail && want.in_cloud {
                got = factory.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY); // never start a download for a picture
            } else if want.thumbnail {
                got = factory.GetImage(size, SIIGBF_THUMBNAILONLY).or_else(|_| factory.GetImage(size, SIIGBF_RESIZETOFIT));
            }
            if let Ok(bitmap) = got.or_else(|_| factory.GetImage(size, SIIGBF_ICONONLY)) {
                pixels(bitmap, p);
                _ = DeleteObject(bitmap.into());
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
        fetch(&want, &mut picture);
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
