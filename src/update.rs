//! Updates, from the project's own releases on GitHub. This is the only file that goes online.
//!
//! Next to the program, every release holds a small text with its version and its SHA-256. When that version is newer, the
//! program is downloaded, checked against the SHA-256 and put in the place of the old one. Windows does not let a running
//! program be overwritten, but it can be renamed, so the old one steps aside. The new one runs from the next start.
use crate::base::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// How far a look for updates is, for the bar in the settings: 0 nothing, 1 asking, 2 downloading, 3 putting in place.
pub static STAGE: AtomicU32 = AtomicU32::new(0);
/// The bytes of the new program that arrived so far, and how many there will be (0: not known).
pub static GOT: AtomicU64 = AtomicU64::new(0);
pub static SIZE: AtomicU64 = AtomicU64::new(0);
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;
use windows::core::*;

const RELEASES: &str = "https://github.com/zBashar/Kept/releases";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Latest,
    Ready,
    Unreachable,
    Refused,
    Blocked,
}

pub struct Answer {
    pub what: What,
    pub version: String,
    /// Someone pressed "Look for updates" and waits for an answer.
    pub asked: bool,
}

/// 1.4.0-test.2 comes after 1.4.0-test.1 and before 1.4.0.
pub fn newer(candidate: &str, current: &str) -> bool {
    let parts = |v: &str| {
        let (main, test) = v.split_once("-test.").map_or((v, u32::MAX), |(m, t)| (m, t.parse().unwrap_or(0)));
        let mut n: Vec<u32> = main.split('.').map(|p| p.parse().unwrap_or(0)).collect();
        n.resize(3, 0);
        if v.is_empty() { (vec![0; 3], 0) } else { (n, test) }
    };
    parts(candidate) > parts(current)
}

struct Net(*mut std::ffi::c_void);
impl Net {
    fn of(raw: *mut std::ffi::c_void) -> Option<Net> {
        (!raw.is_null()).then_some(Net(raw))
    }
}
impl Drop for Net {
    fn drop(&mut self) {
        unsafe { _ = WinHttpCloseHandle(self.0) }
    }
}

fn fetch(url: &str, limit: usize) -> Option<Vec<u8>> {
    unsafe {
        let (secure, rest) = url.strip_prefix("https://").map(|r| (true, r)).or_else(|| url.strip_prefix("http://").map(|r| (false, r)))?;
        let (host, path) = rest.split_at(rest.find('/')?);
        let (host, port) = host.split_once(':').map_or((host, if secure { 443 } else { 80 }), |(h, p)| (h, p.parse().unwrap_or(80)));
        let session = Net::of(WinHttpOpen(&h(&format!("Kept/{}", crate::VERSION)), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        _ = WinHttpSetTimeouts(session.0, 10000, 10000, 15000, 30000);
        let connection = Net::of(WinHttpConnect(session.0, &h(host), port, 0))?;
        let flags = WINHTTP_FLAG_REFRESH | if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = Net::of(WinHttpOpenRequest(connection.0, w!("GET"), &h(path), None, None, std::ptr::null(), flags))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut status as *mut _ as *mut _), &mut size, std::ptr::null_mut()).ok()?;
        if status != 200 {
            return None;
        }
        // The program itself is the only large thing that is fetched: its size is for the bar.
        let large = limit > 1 << 20;
        if large {
            let (mut whole, mut size) = (0u32, 4u32);
            _ = WinHttpQueryHeaders(request.0, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut whole as *mut _ as *mut _), &mut size, std::ptr::null_mut());
            SIZE.store(whole as u64, Ordering::Relaxed);
            GOT.store(0, Ordering::Relaxed);
        }
        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut got = 0;
            WinHttpReadData(request.0, chunk.as_mut_ptr() as *mut _, chunk.len() as u32, &mut got).ok()?;
            if got == 0 {
                return Some(body);
            }
            if body.len() + got as usize > limit {
                return None;
            }
            body.extend_from_slice(&chunk[..got as usize]);
            if large {
                GOT.store(body.len() as u64, Ordering::Relaxed);
            }
        }
    }
}

pub fn sha256(data: &[u8]) -> String {
    let mut hash = [0u8; 32];
    if unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }.is_err() {
        return String::new();
    }
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// Enough for {"version":"1.0.0","sha256":"..."}
fn value(json: &str, name: &str) -> String {
    let start = format!("\"{name}\":\"");
    json.find(&start).and_then(|at| json[at + start.len()..].split('"').next()).unwrap_or("").into()
}

/// Puts a newer program from one of these places where `exe` is, and says which version that is.
pub fn update_from(places: &[String], exe: &str, current: &str) -> (What, String) {
    let (mut version, mut found, mut answered) = (current.to_string(), None, false);
    for place in places {
        let Some(about) = fetch(&format!("{place}/kept.json"), 4096) else { continue };
        answered = true;
        let about = String::from_utf8_lossy(&about);
        let v = value(&about, "version");
        if newer(&v, &version) {
            version = v;
            found = Some((place, value(&about, "sha256")));
        }
    }
    let Some((place, hash)) = found else { return (if answered { What::Latest } else { What::Unreachable }, version) };
    STAGE.store(2, Ordering::Relaxed);
    let Some(program) = fetch(&format!("{place}/Kept.exe"), 64 << 20) else { return (What::Unreachable, version) };
    STAGE.store(3, Ordering::Relaxed);
    if hash.len() != 64 || sha256(&program) != hash {
        return (What::Refused, version);
    }
    let (fresh, old) = (format!("{exe}.new"), format!("{exe}.old"));
    let whole = std::fs::File::create(&fresh).and_then(|mut f| std::io::Write::write_all(&mut f, &program).and_then(|_| f.sync_all()));
    if whole.is_ok() {
        // Another copy may still be running from the older "old" file. Then that one steps aside too.
        if exists(&old) && std::fs::remove_file(&old).is_err() {
            _ = std::fs::rename(&old, format!("{old}{}", ticks()));
        }
        if std::fs::rename(exe, &old).is_ok() {
            if std::fs::rename(&fresh, exe).is_ok() {
                return (What::Ready, version);
            }
            _ = std::fs::rename(&old, exe); // it did not work: the old one goes straight back
        }
    }
    _ = std::fs::remove_file(&fresh);
    (What::Blocked, version)
}

pub fn sweep_old_versions() {
    let exe = own_path();
    let start = format!("{}.old", leaf(exe));
    for f in std::fs::read_dir(parent(exe)).into_iter().flatten().flatten() {
        if f.file_name().to_string_lossy().starts_with(&start) {
            _ = std::fs::remove_file(f.path());
        }
    }
}

/// Answers with `message` and an `Answer`.
pub fn look(window: Win, message: u32, tests: bool, asked: bool) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    static PLACED: Mutex<Option<String>> = Mutex::new(None);
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let mut placed = PLACED.lock().unwrap();
        let current = placed.clone().unwrap_or(crate::VERSION.into());
        STAGE.store(1, Ordering::Relaxed);
        let mut places = vec![format!("{RELEASES}/latest/download")];
        // Only for those who chose them. A copy that is a test version itself and has them turned off waits for the
        // next release for everyone.
        if tests {
            places.push(format!("{RELEASES}/download/test"));
        }
        let (mut what, version) = update_from(&places, own_path(), &current);
        if what == What::Ready {
            *placed = Some(version.clone());
        } else if what == What::Latest && placed.is_some() {
            what = What::Ready; // waiting for a restart
        }
        BUSY.store(false, Ordering::Relaxed);
        STAGE.store(0, Ordering::Relaxed);
        window.send(message, 0, Answer { what, version, asked });
    });
}
