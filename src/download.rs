//! A file from a link into a folder. Windows does the talking to the web (WinINet, with the proxy and certificates of the PC),
//! and its part is only loaded when the first link is asked for.
use crate::base::*;
use crate::words::trf;
use std::ffi::c_void;
use std::io::{self, Write};
use windows::Win32::Foundation::GetLastError;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PCWSTR, s, w};

type Handle = *mut c_void;

struct Doors {
    open: unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, u32) -> Handle,
    open_url: unsafe extern "system" fn(Handle, PCWSTR, PCWSTR, u32, u32, usize) -> Handle,
    about: unsafe extern "system" fn(Handle, u32, *mut c_void, *mut u32, *mut u32) -> i32,
    option: unsafe extern "system" fn(Handle, u32, *mut c_void, *mut u32) -> i32,
    read: unsafe extern "system" fn(Handle, *mut c_void, u32, *mut u32) -> i32,
    close: unsafe extern "system" fn(Handle) -> i32,
}

fn doors() -> io::Result<&'static Doors> {
    static DOORS: std::sync::OnceLock<Option<Doors>> = std::sync::OnceLock::new();
    DOORS
        .get_or_init(|| unsafe {
            let net = LoadLibraryW(w!("wininet.dll")).ok()?;
            Some(Doors {
                open: std::mem::transmute(GetProcAddress(net, s!("InternetOpenW"))?),
                open_url: std::mem::transmute(GetProcAddress(net, s!("InternetOpenUrlW"))?),
                about: std::mem::transmute(GetProcAddress(net, s!("HttpQueryInfoW"))?),
                option: std::mem::transmute(GetProcAddress(net, s!("InternetQueryOptionW"))?),
                read: std::mem::transmute(GetProcAddress(net, s!("InternetReadFile"))?),
                close: std::mem::transmute(GetProcAddress(net, s!("InternetCloseHandle"))?),
            })
        })
        .as_ref()
        .ok_or_else(|| io::Error::other("Windows cannot open links on this PC"))
}

/// Closes what was opened, also when something fails on the way.
struct Open(Handle);
impl Drop for Open {
    fn drop(&mut self) {
        if let Ok(d) = doors() {
            unsafe { (d.close)(self.0) };
        }
    }
}

fn failed() -> io::Error {
    let code = unsafe { GetLastError() }.0;
    // The numbers from 12000 on are WinINet's own.
    io::Error::other(match code {
        12007 => "the address was not found. Is the PC online?".to_string(),
        12002 => "the site took too long to answer".to_string(),
        12029 | 12030 | 12031 => "the site could not be reached".to_string(),
        12157 | 12175 | 12037 | 12038 | 12045 => "the site's security certificate is not in order".to_string(),
        _ => trf("the download failed (Windows says {})", &[&code.to_string()]),
    })
}

/// A copied text that is one link to the web, or nothing.
pub fn link(text: &str) -> Option<String> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    ((lower.starts_with("https://") || lower.starts_with("http://")) && text.len() > 10 && text.len() < 4000 && !text.contains(char::is_whitespace)).then(|| text.to_string())
}

/// `%D8%B4` as it was written.
fn plain(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The name for the file: what the site says it is called, else the end of the address.
pub fn name_for(said: &str, address: &str, kind: &str) -> String {
    let lower = said.to_ascii_lowercase();
    let mut name = String::new();
    if let Some(at) = lower.find("filename*=") {
        let value = said[at + 10..].split(';').next().unwrap_or("").trim().trim_matches('"');
        name = plain(value.rsplit('\'').next().unwrap_or(""));
    } else if let Some(at) = lower.find("filename=") {
        name = said[at + 9..].split(';').next().unwrap_or("").trim().trim_matches('"').to_string();
    }
    if name.trim().is_empty() {
        let path = address.split(['?', '#']).next().unwrap_or("");
        let path = path.split_once("://").map_or(path, |(_, rest)| rest.split_once('/').map_or("", |(_, p)| p));
        name = plain(path.trim_end_matches('/').rsplit('/').next().unwrap_or(""));
    }
    let mut name = if name.trim().is_empty() { "download".to_string() } else { crate::share::clean_name(&name) };
    if !name.contains('.') || name.ends_with('.') {
        // A page without a name is a page.
        name += match kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "text/html" => ".html",
            "application/pdf" => ".pdf",
            "image/png" => ".png",
            "image/jpeg" => ".jpg",
            "image/webp" => ".webp",
            "image/svg+xml" => ".svg",
            "application/zip" => ".zip",
            "text/plain" => ".txt",
            _ => "",
        };
    }
    name
}

/// Brings what is at `address` into `folder` and answers where it is. `told` hears how far it is and answers whether to go on.
pub fn fetch(address: &str, folder: &str, mut told: impl FnMut(u64, u64) -> bool) -> io::Result<String> {
    let d = doors()?;
    unsafe {
        let session = Open((d.open)(w!("Kept"), 0, PCWSTR::null(), PCWSTR::null(), 0));
        if session.0.is_null() {
            return Err(failed());
        }
        // Fresh from the site, and no windows of Windows in between.
        let page = Open((d.open_url)(session.0, PCWSTR(wide(address).as_ptr()), PCWSTR::null(), 0, 0x8000_0000 | 0x0400_0000 | 0x200, 0));
        if page.0.is_null() {
            return Err(failed());
        }
        let text = |what: u32| {
            let mut buffer = vec![0u16; 2048];
            let (mut size, mut index) = (4096u32, 0u32);
            if (d.about)(page.0, what, buffer.as_mut_ptr() as *mut c_void, &mut size, &mut index) == 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buffer[..(size as usize / 2).min(buffer.len())])
        };
        let status: u32 = text(19).trim().parse().unwrap_or(200);
        if status >= 400 {
            return Err(io::Error::other(match status {
                404 => "there is nothing at this address (404)".to_string(),
                401 | 403 => "the site wants a sign-in for this".to_string(),
                _ => trf("the site answered with an error ({})", &[&status.to_string()]),
            }));
        }
        let total: u64 = text(5).trim().parse().unwrap_or(0);
        // Where it ended up after being sent on, for the name.
        let mut landed = vec![0u16; 4096];
        let mut size = 4096u32;
        let last = if (d.option)(page.0, 34, landed.as_mut_ptr() as *mut c_void, &mut size) != 0 {
            let end = landed.iter().position(|&c| c == 0).unwrap_or(landed.len());
            String::from_utf16_lossy(&landed[..end])
        } else {
            address.to_string()
        };
        let name = name_for(&text(47), &last, &text(1));
        let (stem, extension) = match name.rfind('.').filter(|&i| i > 0) {
            Some(i) => (&name[..i], &name[i..]),
            None => (name.as_str(), ""),
        };
        // Under another name until all of it is here, so that half a file is never taken for a whole one.
        let part = free_name(folder, &name, ".part");
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(crate::archive::open_path(&part))?;
        let mut buffer = vec![0u8; 1 << 16];
        let mut done = 0u64;
        let result = loop {
            let mut got = 0u32;
            if (d.read)(page.0, buffer.as_mut_ptr() as *mut c_void, buffer.len() as u32, &mut got) == 0 {
                break Err(failed());
            }
            if got == 0 {
                break if total > 0 && done < total { Err(io::Error::other("the connection broke off before the end")) } else { Ok(()) };
            }
            if let Err(e) = file.write_all(&buffer[..got as usize]) {
                break Err(e);
            }
            done += got as u64;
            if !told(done, total) {
                break Err(io::Error::from(io::ErrorKind::Interrupted));
            }
        };
        drop(file);
        if let Err(e) = result {
            _ = std::fs::remove_file(crate::archive::open_path(&part));
            return Err(e);
        }
        let to = free_name(folder, stem, extension);
        std::fs::rename(crate::archive::open_path(&part), crate::archive::open_path(&to))?;
        // As browsers do: Windows then asks before a program from the internet is started.
        _ = std::fs::write(format!("{}:Zone.Identifier", crate::archive::open_path(&to)), "[ZoneTransfer]\r\nZoneId=3\r\n");
        Ok(to)
    }
}
