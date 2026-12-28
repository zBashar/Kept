//! Pictures into PNG, JPG, WebP or one PDF, and the main colours of a picture. Windows opens them, so everything it can show
//! works, also HEIC and camera files when their support is installed. Colours are brought to sRGB and turned photos stand upright.
use crate::base::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::core::*;

pub const KINDS: [&str; 16] = [".png", ".jpg", ".jpeg", ".jfif", ".webp", ".bmp", ".gif", ".tif", ".tiff", ".ico", ".heic", ".heif", ".avif", ".jxr", ".dng", ".cr2"];

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// BGRA, not premultiplied.
    pub data: Vec<u8>,
    pub dpi: f64,
}

pub(crate) fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER).or_else(|_| CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)) }
}

/// How a camera was held: a number from 1 to 8.
fn turned(frame: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        let Ok(reader) = frame.GetMetadataQueryReader() else { return 1 };
        let mut value = PROPVARIANT::default();
        if reader.GetMetadataByName(w!("System.Photo.Orientation"), &mut value).is_err() {
            return 1;
        }
        u16::try_from(&value).unwrap_or(1)
    }
}

/// The profile the picture carries, when it is not sRGB already.
fn profile(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<IWICColorContext> {
    unsafe {
        let mut count = 0;
        frame.GetColorContexts(&mut [], &mut count).ok()?;
        let mut all: Vec<Option<IWICColorContext>> = (0..count.min(8)).map(|_| factory.CreateColorContext().ok()).collect();
        if all.is_empty() {
            return None;
        }
        frame.GetColorContexts(&mut all, &mut count).ok()?;
        // A real profile says more than the number a camera writes. The number 1 is sRGB.
        let is = |c: &&IWICColorContext, kind| c.GetType().is_ok_and(|t| t == kind);
        let all: Vec<IWICColorContext> = all.into_iter().flatten().collect();
        all.iter().find(|c| is(c, WICColorContextProfile)).or_else(|| all.iter().find(|c| is(c, WICColorContextExifColorSpace) && c.GetExifColorSpace().is_ok_and(|n| n == 2))).cloned()
    }
}

pub fn read(path: &str) -> Result<Pixels> {
    let read = read_windows(path);
    if read.is_err() && extension(path) == ".webp" {
        // Windows reads WebP only where its add-on is installed.
        if let Some(p) = read_webp(path) {
            return Ok(p);
        }
    }
    read
}

fn read_webp(path: &str) -> Option<Pixels> {
    let bytes = std::fs::read(long(path).to_string_lossy()).ok()?;
    let image = webp::Decoder::new(&bytes).decode()?;
    let step = if image.is_alpha() { 4 } else { 3 };
    let mut data = Vec::with_capacity(image.width() as usize * image.height() as usize * 4);
    for p in image.chunks_exact(step) {
        data.extend([p[2], p[1], p[0], if step == 4 { p[3] } else { 255 }]);
    }
    Some(Pixels { width: image.width(), height: image.height(), data, dpi: 96. })
}

fn read_windows(path: &str) -> Result<Pixels> {
    unsafe {
        let f = factory()?;
        let frame = f.CreateDecoderFromFilename(&long(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let mut source: IWICBitmapSource = frame.cast()?;
        if let Some(from) = profile(&f, &frame) {
            let to = f.CreateColorContext()?;
            to.InitializeFromExifColorSpace(1)?;
            let transform = f.CreateColorTransformer()?;
            if transform.Initialize(&source, &from, &to, &GUID_WICPixelFormat32bppBGRA).is_ok() {
                source = transform.cast()?;
            }
        }
        let plain = f.CreateFormatConverter()?;
        plain.Initialize(&source, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        source = plain.cast()?;
        let turn = match turned(&frame) {
            2 => WICBitmapTransformFlipHorizontal,
            3 => WICBitmapTransformRotate180,
            4 => WICBitmapTransformFlipVertical,
            5 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
            6 => WICBitmapTransformRotate90,
            7 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
            8 => WICBitmapTransformRotate270,
            _ => WICBitmapTransformRotate0,
        };
        if turn != WICBitmapTransformRotate0 {
            // Turning asks for the lines out of order, so it needs all of them in memory.
            let whole = f.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad)?;
            let turner = f.CreateBitmapFlipRotator()?;
            turner.Initialize(&whole, turn)?;
            source = turner.cast()?;
        }
        let (mut width, mut height, mut dpi, mut other) = (0, 0, 0., 0.);
        source.GetSize(&mut width, &mut height)?;
        _ = frame.GetResolution(&mut dpi, &mut other);
        if (dpi - dpi.round()).abs() < 0.02 {
            dpi = dpi.round(); // a PNG counts in dots per metre, so 96 comes back as 96.012
        }
        let bytes = width as u64 * height as u64 * 4;
        if bytes == 0 || bytes > 3 << 30 {
            return Err(Error::from_hresult(E_OUTOFMEMORY));
        }
        let mut data = vec![0u8; bytes as usize];
        source.CopyPixels(std::ptr::null(), width * 4, &mut data)?;
        Ok(Pixels { width, height, data, dpi })
    }
}

impl Pixels {
    pub fn see_through(&self) -> bool {
        self.data.as_chunks::<4>().0.iter().any(|p| p[3] != 255)
    }
    /// Without transparency, on white.
    fn flat(&self) -> Vec<u8> {
        let on = |c: u8, a: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8;
        self.data.as_chunks::<4>().0.iter().flat_map(|p| [on(p[0], p[3]), on(p[1], p[3]), on(p[2], p[3])]).collect()
    }

    fn encode(&self, stream: &IStream, jpeg: bool) -> Result<()> {
        unsafe {
            let f = factory()?;
            let encoder = f.CreateEncoder(if jpeg { &GUID_ContainerFormatJpeg } else { &GUID_ContainerFormatPng }, std::ptr::null())?;
            encoder.Initialize(stream, WICBitmapEncoderNoCache)?;
            let (mut frame, mut options) = (None, None);
            encoder.CreateNewFrame(&mut frame, &mut options)?;
            let frame: IWICBitmapFrameEncode = frame.ok_or_else(|| Error::from_hresult(E_FAIL))?;
            if jpeg && let Some(options) = &options {
                let quality = PROPBAG2 { pstrName: PWSTR(w!("ImageQuality").0 as *mut u16), ..Default::default() };
                _ = options.Write(1, &quality, &VARIANT::from(0.92f32));
            }
            frame.Initialize(options.as_ref())?;
            frame.SetSize(self.width, self.height)?;
            if self.dpi > 1. {
                frame.SetResolution(self.dpi, self.dpi)?;
            }
            let alpha = !jpeg && self.see_through();
            let mut format = if alpha { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
            frame.SetPixelFormat(&mut format)?;
            let flat;
            let (data, each) = if alpha {
                (&self.data, 4)
            } else {
                flat = self.flat();
                (&flat, 3)
            };
            let stride = self.width as usize * each;
            // In parts, as one call can't take more than 4 GB and some encoders keep a copy.
            for lines in data.chunks(stride * 256) {
                frame.WritePixels((lines.len() / stride) as u32, stride as u32, lines)?;
            }
            frame.Commit()?;
            encoder.Commit()
        }
    }

    /// As a PNG.
    pub fn save(&self, path: &str) -> Result<()> {
        std::fs::write(long(path).to_string_lossy(), self.bytes(false)?).map_err(failed)
    }

    /// The picture as the bytes of a JPG or a PNG file.
    pub fn bytes(&self, jpeg: bool) -> Result<Vec<u8>> {
        unsafe {
            let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            self.encode(&stream, jpeg)?;
            let mut size = 0;
            stream.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut out = vec![0u8; size as usize];
            let mut got = 0;
            stream.Read(out.as_mut_ptr() as *mut _, size as u32, Some(&mut got)).ok()?;
            Ok(out)
        }
    }

    fn jpeg(&self) -> Result<Vec<u8>> {
        self.bytes(true)
    }

    fn webp(&self) -> Option<Vec<u8>> {
        if self.width > 16383 || self.height > 16383 {
            return None; // the most a WebP can hold
        }
        let rgba: Vec<u8> = self.data.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        Some(webp::Encoder::from_rgba(&rgba, self.width, self.height).encode(90.).to_vec())
    }
}

fn failed(e: std::io::Error) -> Error {
    e.raw_os_error().map_or_else(|| Error::from_hresult(E_FAIL), |c| WIN32_ERROR(c as u32).into())
}

/// `to` must not be there yet. If it does not work, nothing stays behind.
pub fn picture(from: &str, to: &str) -> Result<()> {
    use std::io::Write;
    let p = read(from)?;
    let bytes = match extension(to).as_str() {
        ".webp" => p.webp().ok_or_else(|| Error::from_hresult(E_INVALIDARG))?,
        kind => p.bytes(kind == ".jpg")?,
    };
    // Never over a file that is there: the file is made new or not at all.
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(long(to).to_string_lossy()).map_err(failed)?;
    let done = file.write_all(&bytes).map_err(failed);
    drop(file);
    if done.is_err() {
        _ = std::fs::remove_file(long(to).to_string_lossy());
    }
    done
}

/// One page for each picture, as large as the picture says it is. `each` is told after every page and answers whether to go on.
/// Answers which pictures could not be read.
pub fn pdf(pictures: &[String], to: &str, mut each: impl FnMut() -> bool) -> Result<Vec<String>> {
    use std::io::Write;
    let mut bad = Vec::new();
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(long(to).to_string_lossy()).map_err(failed)?;
    let mut out = std::io::BufWriter::new(file);
    let mut work = || -> std::io::Result<bool> {
        // Where each object starts. 1 is the catalogue, 2 the list of pages, then a page, its picture and its drawing for each.
        let (mut at, mut starts) = (0usize, vec![0usize; 3]);
        let mut put = |bytes: &[u8], starts: Option<&mut Vec<usize>>| -> std::io::Result<()> {
            if let Some(starts) = starts {
                starts.push(at);
            }
            at += bytes.len();
            out.write_all(bytes)
        };
        put(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n", None)?;
        for path in pictures {
            match read(path).and_then(|p| Ok((p.jpeg()?, p.width, p.height, p.dpi))) {
                Err(_) => bad.push(path.clone()),
                Ok((jpeg, w, h, dpi)) => {
                    let per = 72. / if (30. ..=1200.).contains(&dpi) { dpi } else { 96. };
                    let per = per.min(14400. / w.max(h) as f64); // no page of a PDF may be longer than 200 inches
                    let (pw, ph) = (w as f64 * per, h as f64 * per);
                    let n = starts.len();
                    let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /P Do Q");
                    put(format!("{n} 0 obj\n<</Type/Page/Parent 2 0 R/MediaBox[0 0 {pw:.2} {ph:.2}]/Resources<</XObject<</P {} 0 R>>>>/Contents {} 0 R>>\nendobj\n", n + 1, n + 2).as_bytes(), Some(&mut starts))?;
                    put(format!("{} 0 obj\n<</Type/XObject/Subtype/Image/Width {w}/Height {h}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length {}>>\nstream\n", n + 1, jpeg.len()).as_bytes(), Some(&mut starts))?;
                    put(&jpeg, None)?;
                    put(b"\nendstream\nendobj\n", None)?;
                    put(format!("{} 0 obj\n<</Length {}>>\nstream\n{draw}\nendstream\nendobj\n", n + 2, draw.len()).as_bytes(), Some(&mut starts))?;
                }
            }
            if !each() {
                return Ok(false);
            }
        }
        let pages: Vec<String> = (3..starts.len()).step_by(3).map(|n| format!("{n} 0 R")).collect();
        let mut first = Vec::new();
        put(b"1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n", Some(&mut first))?;
        put(format!("2 0 obj\n<</Type/Pages/Count {}/Kids[{}]>>\nendobj\n", pages.len(), pages.join(" ")).as_bytes(), Some(&mut first))?;
        starts[1..3].copy_from_slice(&first);
        let mut table = Vec::new();
        put(format!("xref\n0 {}\n0000000000 65535 f \n", starts.len()).as_bytes(), Some(&mut table))?;
        for p in &starts[1..] {
            put(format!("{p:010} 00000 n \n").as_bytes(), None)?;
        }
        put(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{}\n%%EOF\n", starts.len(), table[0]).as_bytes(), None)?;
        Ok(!pages.is_empty())
    };
    let done = work().and_then(|some| out.flush().map(|_| some));
    drop(out);
    if !matches!(done, Ok(true)) {
        _ = std::fs::remove_file(long(to).to_string_lossy());
    }
    done.map_err(failed)?;
    Ok(bad)
}

/// The colours a picture is made of, the most used first. `data` is BGRA.
pub fn colors(data: &[u8]) -> Vec<u32> {
    // Counted in small boxes of similar colours. Each box remembers its average, so the colour shown is a real one.
    let mut boxes = vec![[0u64; 4]; 4096];
    let pixels = data.as_chunks::<4>().0;
    for p in pixels.iter().step_by((pixels.len() / 60000).max(1)).filter(|p| p[3] > 200) {
        let b = &mut boxes[(p[2] as usize >> 4) << 8 | (p[1] as usize >> 4) << 4 | p[0] as usize >> 4];
        b[0] += 1;
        (0..3).for_each(|i| b[i + 1] += p[2 - i] as u64);
    }
    let all: u64 = boxes.iter().map(|b| b[0]).sum();
    boxes.sort_unstable_by_key(|b| std::cmp::Reverse(b[0]));
    let mut out: Vec<[i32; 3]> = Vec::new();
    for b in boxes.iter().take_while(|b| b[0] * 400 > all) {
        let c = [1, 2, 3].map(|i| (b[i] / b[0]) as i32);
        if out.iter().all(|o| (0..3).map(|i| (o[i] - c[i]).pow(2)).sum::<i32>() > 40 * 40) {
            out.push(c);
        }
        if out.len() == 6 {
            break;
        }
    }
    out.iter().map(|c| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect()
}
