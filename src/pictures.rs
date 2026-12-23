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

fn fetch(want: &Wanted, p: &mut Picture) {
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
