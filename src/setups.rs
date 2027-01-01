//! Programs and installers in the large look: what it is, which version, who made it and whether that is proven, and a
//! button that starts it. Nothing of the file runs until that button is pressed, and Windows asks what it always asks.
use crate::base::*;
use crate::files::*;
use crate::look::*;
use crate::window::*;
use crate::words::{tr, trf};
use std::ffi::c_void;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::Security::Cryptography::{CERT_CONTEXT, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR, s, w};

const KINDS: [&str; 10] = [".exe", ".msi", ".msix", ".msixbundle", ".appx", ".appxbundle", ".appinstaller", ".msu", ".msp", ".inf"];

pub fn is_setup(name: &str) -> bool {
    KINDS.contains(&extension(name).as_str())
}

/// Whether its name alone says that it installs something. An .exe may be any program.
pub fn installs(name: &str) -> bool {
    let lower = name.to_lowercase();
    is_setup(name) && (extension(name) != ".exe" || lower.contains("setup") || lower.contains("install") && !lower.contains("uninstall"))
}

#[derive(Clone, Default, PartialEq, Debug)]
pub enum Signed {
    /// Nobody was asked, or this kind of file carries none.
    #[default]
    Unknown,
    By(String),
    No,
    /// It was changed after it was signed, or the one who signed is not known to Windows.
    Bad,
}

#[derive(Clone, Default, Debug)]
pub struct About {
    pub name: String,
    pub version: String,
    pub maker: String,
    pub signed: Signed,
    pub installs: bool,
}

#[derive(Default)]
pub struct Shown {
    key: String,
    about: Option<About>,
}

static READ: Mutex<Vec<(String, About)>> = Mutex::new(Vec::new());

/// Looks into the file. It is only read, never started.
pub fn about(path: &str) -> About {
    let end = extension(path);
    let mut a = match end.as_str() {
        ".exe" => of_program(path),
        ".msi" => of_msi(path).unwrap_or_default(),
        ".msix" | ".appx" => of_package(path, "AppxManifest.xml").unwrap_or_default(),
        ".msixbundle" | ".appxbundle" => of_package(path, "AppxMetadata/AppxBundleManifest.xml").unwrap_or_default(),
        _ => About::default(),
    };
    a.installs |= installs(leaf(path));
    // What an .inf file belongs to is signed in a file beside it.
    if !matches!(end.as_str(), ".inf" | ".appinstaller") {
        a.signed = signed(path);
    }
    a
}

/// The version a program says it is, or nothing.
pub fn version_of(path: &str) -> String {
    of_program(path).version
}

fn of_program(path: &str) -> About {
    let mut a = About::default();
    let name = long(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&name, None);
        let mut data = vec![0u8; size as usize];
        if size > 0 && GetFileVersionInfoW(&name, None, size, data.as_mut_ptr() as *mut _).is_ok() {
            let query = |what: &str| -> Option<(*mut c_void, u32)> {
                let (mut at, mut long) = (std::ptr::null_mut(), 0);
                (VerQueryValueW(data.as_ptr() as *const _, &h(what), &mut at, &mut long).as_bool() && long > 0 && !at.is_null()).then_some((at, long))
            };
            // The words stand there once for each language: the first one listed is taken, then the usual English ones.
            let mut tongues = Vec::new();
            if let Some((at, long)) = query("\\VarFileInfo\\Translation")
                && long >= 4
            {
                let two = std::slice::from_raw_parts(at as *const u16, 2);
                tongues.push(format!("{:04x}{:04x}", two[0], two[1]));
            }
            tongues.extend(["040904b0", "040904e4", "000004b0"].map(String::from));
            let word = |what: &str| {
                tongues.iter().find_map(|t| {
                    let (at, long) = query(&format!("\\StringFileInfo\\{t}\\{what}"))?;
                    Some(text(std::slice::from_raw_parts(at as *const u16, long as usize)).trim().to_string()).filter(|w| !w.is_empty())
                })
            };
            let about = word("FileDescription").unwrap_or_default();
            a.installs = ["setup", "install"].iter().any(|w| about.to_lowercase().contains(w)) && !about.to_lowercase().contains("uninstall");
            // Every part of Windows calls its product Windows: there the description says what it is.
            a.name = word("ProductName").filter(|n| about.is_empty() || !n.contains("Operating System")).unwrap_or(about);
            a.version = word("ProductVersion").or_else(|| word("FileVersion")).unwrap_or_default();
            a.maker = word("CompanyName").unwrap_or_default();
        }
    }
    if !a.installs {
        // The two that most installers are made with leave their name near the beginning.
        use std::io::Read;
        let mut head = Vec::new();
        if let Ok(file) = std::fs::File::open(crate::archive::open_path(path)) {
            _ = file.take(2 << 20).read_to_end(&mut head);
        }
        a.installs = [b"NullsoftInst".as_slice(), b"Inno Setup"].iter().any(|w| memchr::memmem::find(&head, w).is_some());
    }
    a
}

/// An MSI is a small database: its table "Property" has the names. Windows' own part for it is only loaded here.
fn of_msi(path: &str) -> Option<About> {
    type Open = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut u32) -> u32;
    type View = unsafe extern "system" fn(u32, PCWSTR, *mut u32) -> u32;
    type Run = unsafe extern "system" fn(u32, u32) -> u32;
    type Fetch = unsafe extern "system" fn(u32, *mut u32) -> u32;
    type Words = unsafe extern "system" fn(u32, u32, PWSTR, *mut u32) -> u32;
    type Close = unsafe extern "system" fn(u32) -> u32;
    unsafe {
        let msi = LoadLibraryW(w!("msi.dll")).ok()?;
        let open: Open = std::mem::transmute(GetProcAddress(msi, s!("MsiOpenDatabaseW"))?);
        let view: View = std::mem::transmute(GetProcAddress(msi, s!("MsiDatabaseOpenViewW"))?);
        let run: Run = std::mem::transmute(GetProcAddress(msi, s!("MsiViewExecute"))?);
        let fetch: Fetch = std::mem::transmute(GetProcAddress(msi, s!("MsiViewFetch"))?);
        let words: Words = std::mem::transmute(GetProcAddress(msi, s!("MsiRecordGetStringW"))?);
        let close: Close = std::mem::transmute(GetProcAddress(msi, s!("MsiCloseHandle"))?);
        let mut base = 0;
        // Null: only for reading.
        if open(PCWSTR(h(path).as_ptr()), PCWSTR::null(), &mut base) != 0 {
            return None;
        }
        let get = |what: &str| {
            let (mut v, mut line, mut out) = (0, 0, String::new());
            if view(base, PCWSTR(h(&format!("SELECT `Value` FROM `Property` WHERE `Property`='{what}'")).as_ptr()), &mut v) == 0 {
                if run(v, 0) == 0 && fetch(v, &mut line) == 0 {
                    let (mut value, mut long) = ([0u16; 512], 512);
                    if words(line, 1, PWSTR(value.as_mut_ptr()), &mut long) == 0 {
                        out = text(&value);
                    }
                    close(line);
                }
                close(v);
            }
            out
        };
        let a = About { name: get("ProductName"), version: get("ProductVersion"), maker: get("Manufacturer"), ..Default::default() };
        close(base);
        Some(a)
    }
}

/// A package of the Microsoft Store is a ZIP with a page about itself.
fn of_package(path: &str, page: &str) -> Option<About> {
    let folder = crate::shell::fresh_temp();
    let page = crate::archive::take(path, &[page.to_string()], &folder, || true).ok()?.into_iter().next().and_then(|p| std::fs::read_to_string(p).ok());
    _ = std::fs::remove_dir_all(&folder);
    let page = page?;
    let head = page.split_once("<Identity")?.1.split_once('>')?.0;
    let value = |name: &str| head.split_once(&format!("{name}=\"")).and_then(|r| r.1.split_once('"')).map_or(String::new(), |r| clean(r.0));
    let inside = |name: &str| page.split_once(&format!("<{name}>")).and_then(|r| r.1.split_once('<')).map(|r| clean(r.0)).filter(|n| !n.is_empty() && !n.starts_with("ms-resource"));
    let publisher = value("Publisher");
    let maker = inside("PublisherDisplayName").unwrap_or_else(|| publisher.split(',').find_map(|p| p.trim().strip_prefix("CN=").or(p.trim().strip_prefix("O="))).unwrap_or_default().trim_matches('"').to_string());
    Some(About { name: inside("DisplayName").unwrap_or_else(|| value(" Name")), version: value("Version"), maker, ..Default::default() })
}

fn clean(words: &str) -> String {
    words.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&apos;", "'").replace("&amp;", "&").trim().to_string()
}

/// Whether the file is signed and still as it was then, by Windows' own judgement, and by whom. Nothing is asked of the network.
pub fn signed(path: &str) -> Signed {
    type Verify = unsafe extern "system" fn(HWND, *mut GUID, *mut c_void) -> i32;
    type State = unsafe extern "system" fn(HANDLE) -> *mut c_void;
    type Signer = unsafe extern "system" fn(*mut c_void, u32, i32, u32) -> *mut CRYPT_PROVIDER_SGNR;
    type Name = unsafe extern "system" fn(*const CERT_CONTEXT, u32, u32, *const c_void, PWSTR, u32) -> u32;
    let work = || unsafe {
        let (trust, crypt) = (LoadLibraryW(w!("wintrust.dll")).ok()?, LoadLibraryW(w!("crypt32.dll")).ok()?);
        let verify: Verify = std::mem::transmute(GetProcAddress(trust, s!("WinVerifyTrust"))?);
        let state: State = std::mem::transmute(GetProcAddress(trust, s!("WTHelperProvDataFromStateData"))?);
        let signer: Signer = std::mem::transmute(GetProcAddress(trust, s!("WTHelperGetProvSignerFromChain"))?);
        let called: Name = std::mem::transmute(GetProcAddress(crypt, s!("CertGetNameStringW"))?);
        let name: HSTRING = long(path);
        let mut file = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(name.as_ptr()), ..Default::default() };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            ..Default::default()
        };
        let mut how = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let nobody = HWND(-1isize as *mut _);
        let got = verify(nobody, &mut how, &mut data as *mut _ as *mut c_void);
        let mut by = String::new();
        let all = state(data.hWVTStateData);
        if !all.is_null() {
            let one = signer(all, 0, 0, 0);
            if !one.is_null() && (*one).csCertChain > 0 && !(*one).pasCertChain.is_null() {
                let mut words = [0u16; 256];
                called((*(*one).pasCertChain).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, std::ptr::null(), PWSTR(words.as_mut_ptr()), 256);
                by = text(&words);
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        verify(nobody, &mut how, &mut data as *mut _ as *mut c_void);
        Some(match got as u32 {
            0 => Signed::By(by),
            // No signature, or a kind of file that has none.
            0x800B0100 | 0x800B0003 | 0x800B0001 => if in_catalogue(path).unwrap_or(false) { Signed::By(String::new()) } else { Signed::No },
            _ => Signed::Bad,
        })
    };
    work().unwrap_or_default()
}

/// Parts of Windows and many drivers carry no signature themselves: a signed list on this PC names them.
fn in_catalogue(path: &str) -> Option<bool> {
    use std::os::windows::io::AsRawHandle;
    type Begin = unsafe extern "system" fn(*mut isize, *const GUID, PCWSTR, *const c_void, u32) -> i32;
    type Sum = unsafe extern "system" fn(isize, *mut c_void, *mut u32, *mut u8, u32) -> i32;
    type Find = unsafe extern "system" fn(isize, *const u8, u32, u32, *mut isize) -> isize;
    type Drop = unsafe extern "system" fn(isize, isize, u32) -> i32;
    type End = unsafe extern "system" fn(isize, u32) -> i32;
    let file = std::fs::File::open(crate::archive::open_path(path)).ok()?;
    unsafe {
        let trust = LoadLibraryW(w!("wintrust.dll")).ok()?;
        let begin: Begin = std::mem::transmute(GetProcAddress(trust, s!("CryptCATAdminAcquireContext2"))?);
        let sum: Sum = std::mem::transmute(GetProcAddress(trust, s!("CryptCATAdminCalcHashFromFileHandle2"))?);
        let find: Find = std::mem::transmute(GetProcAddress(trust, s!("CryptCATAdminEnumCatalogFromHash"))?);
        let let_go: Drop = std::mem::transmute(GetProcAddress(trust, s!("CryptCATAdminReleaseCatalogContext"))?);
        let end: End = std::mem::transmute(GetProcAddress(trust, s!("CryptCATAdminReleaseContext"))?);
        for kind in [w!("SHA256"), w!("SHA1")] {
            let mut lists = 0;
            if begin(&mut lists, std::ptr::null(), kind, std::ptr::null(), 0) == 0 {
                continue;
            }
            let (mut hash, mut long) = ([0u8; 64], 64);
            let mut found = 0;
            if sum(lists, file.as_raw_handle(), &mut long, hash.as_mut_ptr(), 0) != 0 {
                found = find(lists, hash.as_ptr(), long, 0, std::ptr::null_mut());
                if found != 0 {
                    let_go(lists, found, 0);
                }
            }
            end(lists, 0);
            if found != 0 {
                return Some(true);
            }
        }
    }
    Some(false)
}

impl Window {
    /// Only in the large look, and only where the file lies on this PC: the whole of it is read to prove who signed it.
    pub(crate) fn shows_setup(&self, path: &str, item: &Item) -> bool {
        self.looking && !item.folder() && is_setup(&item.name) && !item.in_cloud() && !self.tab().packed && !beyond(path)
    }

    /// Starts it as a double click does. An .inf file has a line of its own for that in Windows.
    pub fn start_setup(&mut self) {
        let Some((focus, path)) = self.tab().focus.and_then(|f| self.tab().items.get(f).map(|i| (f, self.tab().path_of(i)))) else { return };
        self.looking = false;
        if extension(&path) == ".inf" {
            self.later(move |h| _ = crate::shell::open_with(Some(h), Some("Install"), &path, "", parent(&path)));
        } else {
            self.open(focus, false);
        }
        self.redraw();
    }

    pub(crate) fn paint_setup(&self, path: &str, item: &Item, r: Rect) {
        let (c, look) = (&self.canvas, &self.look);
        let own = format!("{}|", self.hwnd.0 as isize);
        let key = format!("{own}{path}|{}|{}", item.modified, item.size);
        let mut shown = self.setup.borrow_mut();
        if shown.key != key {
            *shown = Shown { key: key.clone(), about: None };
            let (path, key, window) = (path.to_string(), key.clone(), self.win());
            std::thread::spawn(move || {
                let got = about(&path);
                READ.lock().unwrap().push((key, got));
                unsafe { _ = InvalidateRect(Some(window.hwnd()), None, false) }
            });
        }
        {
            let mut read = READ.lock().unwrap();
            for (of, got) in read.extract_if(.., |x| x.0.starts_with(&own)) {
                if of == key {
                    shown.about = Some(got);
                }
            }
        }
        let known = shown.about.is_some();
        let a = shown.about.clone().unwrap_or_default();
        let foot = r.b - 40.;
        // The picture and the name beside each other, what is known below, the button at the end.
        let side = 72f32.min(r.w() * 0.24).min((foot - r.t) * 0.6).max(24.);
        self.paint_large(path, item, rect(r.l, r.t, r.l + side, r.t + side), 256.);
        let l = r.l + side + 16.;
        let name = if a.name.is_empty() { stem(&item.name) } else { &a.name };
        let mut y = r.t + ((side - 48.) / 2.).max(0.);
        c.text(name, rect(l, y, r.r, y + 28.), Font::Title, look.text);
        y += 28.;
        let mut about = Vec::new();
        if !a.version.is_empty() {
            about.push(trf("Version {}", &[&a.version]));
        }
        about.push(size_text(item.size));
        c.text(&about.join("  \u{00B7}  "), rect(l, y, r.r, y + 20.), Font::Small, look.dim);
        let mut y = r.t + side.max(48.) + 16.;
        let words = rect(r.l + 88f32.min(r.w() * 0.3), 0., r.r, 0.);
        let mut row = |name: &str, value: &str, color: Color| {
            if y + 24. <= foot && !value.is_empty() {
                c.text(name, rect(r.l, y, words.l - 8., y + 24.), Font::Small, look.dim);
                c.text(value, rect(words.l, y, words.r, y + 24.), Font::Small, color);
                y += 24.;
            }
        };
        row(tr("File"), &item.name, look.text);
        row(tr("Made by"), &a.maker, look.text);
        if !known {
            row(tr("Signature"), tr("Checking\u{2026}"), look.dim);
        }
        match &a.signed {
            Signed::By(by) => row(tr("Signature"), &if by.is_empty() { tr("Valid").to_string() } else { trf("Valid, from {}", &[by]) }, look.text),
            Signed::No => row(tr("Signature"), tr("Not signed: nobody vouches for who made it"), look.warn),
            Signed::Bad => row(tr("Signature"), tr("Not valid. The file may have been changed"), look.danger),
            Signed::Unknown => {}
        }
        let label = if a.installs || installs(&item.name) { tr("Install") } else { tr("Start") };
        let go = rect(r.l, r.b - 32., r.l + c.measure(label, Font::Body) + 40., r.b);
        c.fill(go, look.accent, look.radius);
        c.fill(go, alpha(look.on_accent, 0.12 * self.warm(Hot::Setup, 0)), look.radius);
        c.stroke(go, look.accent_edge, look.radius, 1.);
        c.text_in(label, go, Font::Body, look.on_accent, Align::Center, false);
        self.add(Hot::Setup, go, 0, "");
    }
}
