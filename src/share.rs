//! Files between this PC and a phone, over the network both are on. Kept answers a web browser for as long as its card is open:
//! the phone scans the code, sees a page, takes the offered files and can drop files into the open folder.
//! Nothing runs before that, and the address holds a word that only the code tells.
use crate::base::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Told {
    stop: AtomicBool,
    /// How often an offered file was taken.
    pub taken: AtomicUsize,
    /// What arrived: the full paths.
    pub arrived: Mutex<Vec<String>>,
}

pub struct Share {
    /// What the phone opens.
    pub address: String,
    pub paths: Vec<String>,
    pub folder: String,
    pub told: Arc<Told>,
    port: u16,
}

impl Drop for Share {
    fn drop(&mut self) {
        self.told.stop.store(true, Ordering::Relaxed);
        _ = TcpStream::connect(("127.0.0.1", self.port)); // wakes the one that waits for a caller
    }
}

/// The address of this PC on its network. No packet is sent: this only asks which way one would go.
fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

fn secret() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(std::process::id());
    format!("{:012x}", h.finish() & 0xFFFF_FFFF_FFFF)
}

/// Offers `paths` and takes what is sent into `folder`. `arabic`: the language of the page.
pub fn start(paths: Vec<String>, folder: String, arabic: bool) -> std::io::Result<Share> {
    let listener = TcpListener::bind("0.0.0.0:0")?;
    let port = listener.local_addr()?.port();
    let word = secret();
    let host = own_address().map_or("127.0.0.1".to_string(), |ip| ip.to_string());
    let told = Arc::new(Told::default());
    let share = Share { address: format!("http://{host}:{port}/{word}/"), paths: paths.clone(), folder: folder.clone(), told: told.clone(), port };
    std::thread::spawn(move || {
        for caller in listener.incoming() {
            if told.stop.load(Ordering::Relaxed) {
                break;
            }
            let Ok(caller) = caller else { continue };
            let (told, paths, folder, word) = (told.clone(), paths.clone(), folder.clone(), word.clone());
            std::thread::spawn(move || _ = answer(caller, &told, &paths, &folder, &word, arabic));
        }
    });
    Ok(share)
}

/// `%D8%B4 name` as it was typed.
pub fn plain(text: &str) -> String {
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

fn coded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn safe_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A name that came from outside, made fit for a file here: no folders, no signs Windows refuses.
pub fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut clean: String = last.chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || c < ' ' { '_' } else { c }).collect();
    while clean.ends_with(['.', ' ']) {
        clean.pop();
    }
    let mut clean = clean.trim_start().to_string();
    if device_name(&clean) {
        clean.insert(0, '_');
    }
    if clean.is_empty() || clean.chars().all(|c| c == '.') { "file".into() } else { clean }
}

fn reply(to: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(to, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len())?;
    to.write_all(body)
}

fn answer(stream: TcpStream, told: &Told, paths: &[String], folder: &str, word: &str, arabic: bool) -> std::io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
    let mut to = stream.try_clone()?;
    let mut from = BufReader::with_capacity(1 << 16, stream);
    let mut first = String::new();
    from.by_ref().take(8192).read_line(&mut first)?;
    let mut length = 0u64;
    loop {
        let mut line = String::new();
        if from.by_ref().take(8192).read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') && name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let path = path.split('?').next().unwrap_or("");
    // Without the word of the code, there is nothing here.
    let Some(rest) = path.strip_prefix(&format!("/{word}")) else { return reply(&mut to, "404 Not Found", "text/plain", b"Not found") };
    let rest = rest.trim_start_matches('/');
    match (method, rest) {
        ("GET", "") => reply(&mut to, "200 OK", "text/html; charset=utf-8", page(paths, arabic).as_bytes()),
        ("GET", r) if r.starts_with("f/") => {
            let Some(path) = r[2..].parse::<usize>().ok().and_then(|n| paths.get(n)) else { return reply(&mut to, "404 Not Found", "text/plain", b"Not found") };
            // A folder travels as one ZIP, packed now.
            let (file, name, made) = if is_folder(path) {
                let zip = join(&crate::shell::fresh_temp(), &format!("{}.zip", leaf(path)));
                std::fs::create_dir_all(parent(&zip))?;
                if crate::archive::zip(&[path.clone()], &zip, || !told.stop.load(Ordering::Relaxed)).is_err() {
                    _ = std::fs::remove_file(crate::archive::open_path(&zip));
                    let why = if arabic { "تعذّر ضغط هذا المجلد: أحد ملفاته يستخدمه برنامج آخر، أو لا توجد مساحة كافية على الحاسوب." } else { "This folder could not be packed: another program is using one of its files, or the PC has no room left." };
                    return reply(&mut to, "500 Internal Server Error", "text/plain; charset=utf-8", why.as_bytes());
                }
                (zip.clone(), format!("{}.zip", leaf(path)), Some(zip))
            } else {
                (path.clone(), leaf(path).to_string(), None)
            };
            let mut source = std::fs::File::open(crate::archive::open_path(&file))?;
            let size = source.metadata()?.len();
            write!(to, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {size}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nConnection: close\r\n\r\n", coded(&name))?;
            let sent = std::io::copy(&mut source, &mut to);
            if let Some(zip) = made {
                _ = std::fs::remove_file(crate::archive::open_path(&zip));
            }
            if sent? == size {
                told.taken.fetch_add(1, Ordering::Relaxed);
            }
            Ok(())
        }
        ("PUT" | "POST", r) if r.starts_with("up/") => {
            let name = clean_name(&plain(&r[3..]));
            let (stem, extension) = match name.rfind('.').filter(|&i| i > 0) {
                Some(i) => (&name[..i], &name[i..]),
                None => (name.as_str(), ""),
            };
            let path = free_name(folder, stem, extension);
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(crate::archive::open_path(&path))?;
            let got = std::io::copy(&mut from.by_ref().take(length), &mut file);
            drop(file);
            if got.as_ref().ok() != Some(&length) || told.stop.load(Ordering::Relaxed) {
                _ = std::fs::remove_file(crate::archive::open_path(&path)); // half a file is worse than none
                return reply(&mut to, "400 Bad Request", "text/plain", b"Not all of it arrived");
            }
            told.arrived.lock().unwrap().push(path);
            reply(&mut to, "200 OK", "text/plain", b"ok")
        }
        _ => reply(&mut to, "404 Not Found", "text/plain", b"Not found"),
    }
}

/// What the phone shows. Plain and small: it has to work in any browser.
fn page(paths: &[String], arabic: bool) -> String {
    let w = |english: &'static str, other: &'static str| if arabic { other } else { english };
    let mut list = String::new();
    for (i, path) in paths.iter().enumerate() {
        let size = if is_folder(path) { w("Folder, as a ZIP", "مجلد، كملف ZIP").to_string() } else { size_text(std::fs::metadata(crate::archive::open_path(path)).map_or(0, |m| m.len())) };
        list += &format!("<a class=f href=\"f/{i}\" download><b>{}</b><span>{}</span></a>", safe_text(leaf(path)), safe_text(&size));
    }
    if paths.is_empty() {
        list = format!("<p class=n>{}</p>", w("Nothing is offered from the PC right now.", "لا توجد ملفات معروضة من الحاسوب الآن."));
    }
    format!(
        r##"<!doctype html><html lang="{lang}" dir="{dir}"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Kept</title>
<style>:root{{color-scheme:light dark}}body{{font:16px system-ui,sans-serif;margin:0;padding:20px;max-width:560px;margin:auto;background:Canvas;color:CanvasText}}
h1{{font-size:20px;margin:6px 0 2px}}h2{{font-size:14px;font-weight:600;opacity:.65;margin:26px 0 8px}}
.f{{display:flex;justify-content:space-between;gap:12px;padding:14px 16px;margin:8px 0;border:1px solid color-mix(in srgb,CanvasText 18%,transparent);border-radius:12px;color:inherit;text-decoration:none}}
.f b{{font-weight:500;overflow-wrap:anywhere}}.f span{{opacity:.6;white-space:nowrap}}.n{{opacity:.6}}
label{{display:block;text-align:center;padding:26px 16px;border:2px dashed color-mix(in srgb,CanvasText 30%,transparent);border-radius:12px}}input{{display:none}}
#s div{{padding:8px 2px;border-bottom:1px solid color-mix(in srgb,CanvasText 12%,transparent);display:flex;justify-content:space-between;gap:12px}}#s i{{font-style:normal;opacity:.65;white-space:nowrap}}</style>
<h1>Kept</h1><h2>{take}</h2>{list}<h2>{give}</h2><label>{choose}<input type=file multiple id=p></label><div id=s></div>
<script>p.onchange=async()=>{{for(const f of p.files){{const d=document.createElement('div'),n=document.createElement('b'),i=document.createElement('i');n.textContent=f.name;n.style.fontWeight=500;n.style.overflowWrap='anywhere';i.textContent='…';d.append(n,i);s.append(d);
await new Promise(r=>{{const x=new XMLHttpRequest();x.open('PUT','up/'+encodeURIComponent(f.name));x.upload.onprogress=e=>i.textContent=Math.round(e.loaded/e.total*100)+'%';x.onload=()=>{{i.textContent=x.status==200?'{done}':'{failed}';r()}};x.onerror=()=>{{i.textContent='{failed}';r()}};x.send(f)}})}}p.value=''}}</script></html>"##,
        lang = w("en", "ar"),
        dir = w("ltr", "rtl"),
        take = w("From the PC", "من الحاسوب"),
        give = w("To the PC", "إلى الحاسوب"),
        choose = w("Choose files to send", "اختر ملفات لإرسالها"),
        done = w("Sent", "أُرسل"),
        failed = w("Did not arrive", "لم يصل"),
    )
}
