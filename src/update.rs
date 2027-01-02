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
    /// Someone pressed "Check for updates" and waits for an answer.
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

/// Kept was put on this PC by its installer: it lives where only Windows may write (Program Files), so it can not
/// replace itself. The installer's own task does the updating there, and Kept starts again when its file has changed.
pub fn installed() -> bool {
    static INSTALLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *INSTALLED.get_or_init(|| {
        let probe = join(parent(own_path()), &format!("kept-{}.try", std::process::id()));
        let writable = std::fs::File::create(&probe).is_ok();
        _ = std::fs::remove_file(&probe);
        !writable
    })
}

/// The size and time of the program's own file. The first call, at the start, is what later ones are held against.
fn own_file() -> Option<(u64, std::time::SystemTime)> {
    std::fs::metadata(own_path()).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

fn started_as() -> Option<(u64, std::time::SystemTime)> {
    static AT_START: std::sync::OnceLock<Option<(u64, std::time::SystemTime)>> = std::sync::OnceLock::new();
    *AT_START.get_or_init(own_file)
}

/// For an installed copy, at its start: notes what its file looks like, and says through a small file whether this
/// person wants test versions, which is where the installer's task reads it.
pub fn begin_installed(tests: bool) {
    if !installed() {
        return;
    }
    started_as();
    let folder = join(&std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into()), crate::NAME);
    let mark = join(&folder, "test-versions");
    if tests {
        _ = std::fs::create_dir_all(&folder);
        _ = std::fs::write(&mark, "");
    } else {
        _ = std::fs::remove_file(&mark);
    }
}

/// Whether the switch for test versions is on show. They are for whoever builds and tries the programs, so other people
/// never see it: only a PC with the mark below does, and a copy that followed them when it was started, so that
/// nobody is left with a switch that cannot be turned off. The answer holds until the program ends.
pub fn tester(tests: bool) -> bool {
    static SHOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SHOWN.get_or_init(|| tests || crate::switch::number("Software\\Kashkool Kit", "Tester") == Some(1))
}

/// Looks for an update of an installed copy. When someone asked, the installer's task is started now and given a
/// while; otherwise only what that task did by itself is noticed.
fn look_installed(asked: bool, places: &[String]) -> What {
    let changed = || started_as().is_some() && own_file().is_some_and(|now| Some(now) != started_as());
    if changed() {
        return What::Ready;
    }
    if !asked {
        return What::Latest;
    }
    // Asked here first: the task says nothing about there being no connection, and takes its time when nothing is new.
    let offers: Vec<String> = places.iter().filter_map(|p| fetch(&format!("{p}/kept.json"), 4096)).map(|a| value(&String::from_utf8_lossy(&a), "version")).collect();
    if offers.is_empty() {
        return What::Unreachable;
    }
    if !offers.iter().any(|v| newer(v, crate::VERSION)) {
        return What::Latest;
    }
    use std::os::windows::process::CommandExt;
    // A note for the updater that someone asked: it then looks at once, whatever its turn would be, and removes the note.
    if let Some(data) = std::env::var_os("ProgramData") {
        _ = std::fs::write(std::path::Path::new(&data).join("Kept").join("look-now"), b"");
    }
    // The word for how the task is doing is in the language of Windows: what it says at rest is compared with later.
    let state = || {
        let said = std::process::Command::new("schtasks.exe").args(["/query", "/tn", "Kept update", "/fo", "csv", "/nh"]).creation_flags(0x0800_0000).output().ok()?;
        said.stdout.split(|b| *b == b',').next_back().map(|w| w.trim_ascii().to_vec()).filter(|w| !w.is_empty())
    };
    let rests = state();
    let ran = std::process::Command::new("schtasks.exe").args(["/run", "/tn", "Kept update"]).creation_flags(0x0800_0000).status();
    if !ran.is_ok_and(|s| s.success()) {
        return What::Blocked;
    }
    // The task asks GitHub, downloads and puts the new program in place. Two minutes are plenty for that.
    for second in 0..120 {
        std::thread::sleep(std::time::Duration::from_secs(1));
        STAGE.store(if second < 6 { 1 } else { 2 }, Ordering::Relaxed);
        if changed() {
            return What::Ready;
        }
        // Nothing after half a minute and the task is done: it did not work.
        if second >= 30 && second % 5 == 0 && rests.is_some() && state() == rests {
            break;
        }
    }
    if changed() { What::Ready } else { What::Blocked }
}

pub fn sweep_old_versions() {
    if installed() {
        return; // there the installer looks after the older files
    }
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
    // Pressed while the look of every half hour is on its way: its answer is the one waited for.
    static ASKED: AtomicBool = AtomicBool::new(false);
    if asked {
        ASKED.store(true, Ordering::Relaxed);
    }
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
        if installed() {
            SIZE.store(0, Ordering::Relaxed);
            let what = look_installed(asked, &places);
            BUSY.store(false, Ordering::Relaxed);
            STAGE.store(0, Ordering::Relaxed);
            return window.send(message, 0, Answer { what, version: String::new(), asked: ASKED.swap(false, Ordering::Relaxed) });
        }
        let (mut what, version) = update_from(&places, own_path(), &current);
        if what == What::Ready {
            *placed = Some(version.clone());
        } else if what == What::Latest && placed.is_some() {
            what = What::Ready; // waiting for a restart
        }
        BUSY.store(false, Ordering::Relaxed);
        STAGE.store(0, Ordering::Relaxed);
        window.send(message, 0, Answer { what, version, asked: ASKED.swap(false, Ordering::Relaxed) });
    });
}
