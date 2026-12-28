//! The logos of our own tools, carried by Kept itself. So they are the same everywhere, and neither an older version
//! of a tool on this PC nor the icons that Windows remembers can bring an old one back.
use crate::pictures::Picture;
use std::collections::HashMap;
use std::sync::Mutex;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
use windows::core::Result;

macro_rules! sizes {
    ($name:literal) => {
        ($name, [
            (16, include_bytes!(concat!("../res/tools/", $name, "-16.png"))),
            (20, include_bytes!(concat!("../res/tools/", $name, "-20.png"))),
            (24, include_bytes!(concat!("../res/tools/", $name, "-24.png"))),
            (32, include_bytes!(concat!("../res/tools/", $name, "-32.png"))),
            (40, include_bytes!(concat!("../res/tools/", $name, "-40.png"))),
            (48, include_bytes!(concat!("../res/tools/", $name, "-48.png"))),
        ])
    };
}
type Sizes = [(i32, &'static [u8]); 6];
const ALL: [(&str, Sizes); 4] = [sizes!("snipt"), sizes!("typt"), sizes!("dockt"), sizes!("kashkool")];

/// The logo of the tool with this name, in the drawn size that is nearest to so many dots. None: it is not one of ours.
/// Each size was drawn for itself, so it is shown as it is and never stretched.
pub fn of(name: &str, size: i32) -> Option<&'static Picture> {
    static READ: Mutex<Option<HashMap<(usize, i32), Option<&'static Picture>>>> = Mutex::new(None);
    let which = ALL.iter().position(|(n, _)| n.eq_ignore_ascii_case(name))?;
    let (real, file) = ALL[which].1.iter().min_by_key(|(s, _)| (s - size).abs())?;
    let mut read = READ.lock().unwrap();
    *read.get_or_insert_default().entry((which, *real)).or_insert_with(|| decode(file).ok().map(|p| &*Box::leak(Box::new(p))))
}

fn decode(file: &[u8]) -> Result<Picture> {
    unsafe {
        let factory = crate::convert::factory()?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(file)?;
        let frame = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame)?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        source.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
        Ok(Picture { width: width as i32, height: height as i32, pixels, ..Default::default() })
    }
}

/// The same for a line of a menu. Made once and kept, because a menu does not free its pictures.
pub fn for_menu(name: &str) -> Option<HBITMAP> {
    static MADE: Mutex<Option<HashMap<usize, isize>>> = Mutex::new(None);
    let p = of(name, unsafe { GetSystemMetrics(SM_CXSMICON) } * 5 / 4)?;
    let mut made = MADE.lock().unwrap();
    let made = made.get_or_insert_default().entry(p as *const Picture as usize).or_insert_with(|| unsafe {
        let about = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: p.width, biHeight: -p.height, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(None, &about, DIB_RGB_COLORS, &mut bits, None, 0) else { return 0 };
        std::ptr::copy_nonoverlapping(p.pixels.as_ptr(), bits as *mut u8, p.pixels.len());
        bitmap.0 as isize
    });
    (*made != 0).then_some(HBITMAP(*made as *mut _))
}
