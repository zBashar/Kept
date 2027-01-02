//! Tests that work on real files, in a folder of their own below %TEMP%. Run build/tests.exe on Windows.
//!   tests.exe                                         all of them
//!   tests.exe update <address> <program> <version>    updates that program from a server of the test
//!   tests.exe speed <folder>                          how long reading, searching and copying take
use kept::base::*;
use kept::files::*;
use kept::jobs::{Done, Job, Kind, Step};
use kept::settings::{Settings, View};
use kept::{index, jobs, shell, tools, update};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

thread_local! {
    static PASSED: Cell<usize> = const { Cell::new(0) };
    static FAILED: Cell<usize> = const { Cell::new(0) };
    static HEARD: RefCell<Vec<Listing>> = const { RefCell::new(Vec::new()) };
    static CHANGES: Cell<usize> = const { Cell::new(0) };
}

fn check(ok: bool, what: &str, line: u32) {
    if ok {
        PASSED.set(PASSED.get() + 1);
    } else {
        FAILED.set(FAILED.get() + 1);
        println!("FAILED line {line}: {what}");
    }
}
macro_rules! check {
    ($x:expr) => {
        check($x, stringify!($x), line!())
    };
}

fn make(path: &str) {
    _ = std::fs::create_dir(long(path).to_string_lossy());
}
fn write(path: &str, text: &str) {
    std::fs::write(long(path).to_string_lossy(), text).unwrap();
}
fn read(path: &str) -> String {
    std::fs::read_to_string(long(path).to_string_lossy()).unwrap_or("<missing>".into())
}

fn job(kind: Kind, paths: &[&str], folder: &str, names: &[&str]) -> Done {
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
    jobs::run(Job { kind, paths: own(paths), folder: folder.into(), names: own(names), quiet: true, ..Default::default() })
}
fn back(d: &Done) -> Done {
    jobs::run(Job { kind: Kind::Undo, undo: d.undo.clone(), quiet: true, ..Default::default() })
}

/// A phone, played by this test: it opens the page, takes a file and a folder, and sends a file.
/// A small FTP server for the checks: one folder with an Arabic name, two files. Name "me" with password "secret";
/// for the name "old" it only knows the listing of older servers.
fn ftp_server(wanted: u16) -> u16 {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    let door = TcpListener::bind(("127.0.0.1", wanted)).unwrap();
    let port = door.local_addr().unwrap().port();
    // What was sent: the whole address, and the bytes of a file or none for a folder.
    type Sent = std::sync::Arc<std::sync::Mutex<Vec<(String, Option<Vec<u8>>)>>>;
    let sent = Sent::default();
    std::thread::spawn(move || {
        for stream in door.incoming() {
            let Ok(mut out) = stream else { break };
            let sent = sent.clone();
            std::thread::spawn(move || {
                let mut lines = BufReader::new(out.try_clone().unwrap()).lines();
                let (mut user, mut at, mut data): (String, String, Option<TcpListener>) = (String::new(), "/".into(), None);
                let mut from = String::new();
                _ = out.write_all(b"220-Welcome\r\n220 ready\r\n");
                while let Some(Ok(line)) = lines.next() {
                    let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
                    let mut send = |d: &mut Option<TcpListener>, bytes: &[u8]| {
                        _ = out.write_all(b"150 here it comes\r\n");
                        if let Some((mut to, _)) = d.take().and_then(|d| d.accept().ok()) {
                            _ = to.write_all(bytes);
                        }
                        "226 done".to_string()
                    };
                    let more = |at: &str| {
                        let all = sent.lock().unwrap();
                        all.iter().filter_map(|(p, b)| p.strip_prefix(at).map(|n| (n.trim_start_matches('/'), b))).filter(|(n, _)| !n.is_empty() && !n.contains('/')).map(|(n, b)| b.as_ref().map_or(format!("type=dir; {n}\r\n"), |b| format!("type=file;size={}; {n}\r\n", b.len()))).collect::<String>()
                    };
                    let place = |p: &str| if p == "/" { "/".to_string() } else { p.trim_end_matches('/').to_string() };
                    let answer = match word {
                        "USER" => {
                            user = rest.into();
                            "331 and the password".into()
                        }
                        "PASS" => if rest == "secret" { "230 in" } else { "530 no" }.into(),
                        "CWD" if place(rest) == "/" || place(rest) == "/تصاميم" || sent.lock().unwrap().iter().any(|(p, b)| *p == place(rest) && b.is_none()) => {
                            at = place(rest);
                            "250 there".into()
                        }
                        "CWD" => "550 no such folder".into(),
                        "PASV" => {
                            let d = TcpListener::bind("127.0.0.1:0").unwrap();
                            let p = d.local_addr().unwrap().port();
                            data = Some(d);
                            format!("227 Entering Passive Mode (10,9,8,7,{},{})", p / 256, p % 256)
                        }
                        "MLSD" if user != "old" => match at.as_str() {
                            "/" => send(&mut data, format!("type=cdir;modify=20261223163500; .\r\ntype=dir;modify=20261223163500; تصاميم\r\ntype=file;size=5;modify=20260102030405; read me.txt\r\n{}", more("/")).as_bytes()),
                            "/تصاميم" => send(&mut data, "type=pdir; ..\r\nType=file;Size=19;Modify=20261223163500.123; شعار.txt\r\n".as_bytes()),
                            _ => send(&mut data, more(&at).as_bytes()),
                        },
                        "LIST" => match at.as_str() {
                            "/" => send(&mut data, "total 2\r\ndrwxr-xr-x   2 ftp ftp 4096 Dec 23  2025 تصاميم\r\n-rw-r--r--   1 ftp ftp    5 Jan 02 03:04 read me.txt\r\nlrwxrwxrwx   1 ftp ftp    7 Jan 02 03:04 link -> read me.txt\r\n".as_bytes()),
                            _ => send(&mut data, "12-23-26  04:35PM                   19 شعار.txt\r\n12-23-26  04:35PM       <DIR>          deeper\r\n".as_bytes()),
                        },
                        "RETR" if rest == "/read me.txt" => send(&mut data, b"hello"),
                        "RETR" if rest == "/تصاميم/شعار.txt" => send(&mut data, "شعار من الخادم".as_bytes()),
                        "RETR" => {
                            let found = sent.lock().unwrap().iter().find(|(p, _)| p == rest).and_then(|(_, b)| b.clone());
                            match found {
                                Some(bytes) => send(&mut data, &bytes),
                                None => "550 no such file".into(),
                            }
                        }
                        "STOR" => {
                            _ = out.write_all(b"150 send it\r\n");
                            let mut bytes = Vec::new();
                            if let Some((mut from, _)) = data.take().and_then(|d| d.accept().ok()) {
                                _ = std::io::Read::read_to_end(&mut from, &mut bytes);
                            }
                            sent.lock().unwrap().push((rest.into(), Some(bytes)));
                            "226 it is here".into()
                        }
                        "MKD" => {
                            sent.lock().unwrap().push((rest.into(), None));
                            "257 made".into()
                        }
                        "DELE" | "RMD" => {
                            let mut all = sent.lock().unwrap();
                            let full = word == "RMD" && all.iter().any(|(p, _)| p.starts_with(&format!("{rest}/")));
                            let before = all.len();
                            all.retain(|(p, b)| full || p != rest || b.is_none() != (word == "RMD"));
                            if all.len() < before { "250 gone" } else { "550 no" }.into()
                        }
                        "RNFR" => {
                            from = rest.into();
                            "350 and to what".into()
                        }
                        "RNTO" => {
                            sent.lock().unwrap().iter_mut().filter(|(p, _)| *p == from).for_each(|(p, _)| *p = rest.into());
                            "250 done".into()
                        }
                        "TYPE" => "200 fine".into(),
                        "QUIT" => "221 bye".into(),
                        _ => "500 not known".into(),
                    };
                    _ = out.write_all(format!("{answer}\r\n").as_bytes());
                }
            });
        }
    });
    port
}

fn servers(root: &str) {
    use kept::ftp;
    let port = ftp_server(0);
    let home = ftp::typed(&format!("ftp://me:secret@127.0.0.1:{port}/")).unwrap();
    check!(home == format!("ftp://me@127.0.0.1:{port}"));
    check!(ftp::typed(&format!(" FTP://me@127.0.0.1:{port}/تصاميم/deeper/ ")).unwrap() == format!("ftp://me@127.0.0.1:{port}\\تصاميم\\deeper"));
    check!(ftp::plain("a%40b%3Ac") == "a@b:c" && ftp::plain("100%") == "100%" && ftp::plain("5%zz%4") == "5%zz%4");
    check!(ftp::typed("C:\\Work").is_none() && ftp::typed("ftp://").is_none() && ftp::typed("ftp://a b").is_none());
    check!(parent(&join(&home, "تصاميم")) == home && parent(&home).is_empty() && leaf(&home) == home);
    let found = ftp::list(&home).unwrap();
    check!(found.len() == 2 && found[0].name == "تصاميم" && found[0].folder && found[1].name == "read me.txt" && !found[1].folder && found[1].size == 5);
    check!(found[1].modified == 134_117_966_450_000_000); // 2 January 2026, 03:04:05
    let inside = ftp::list(&join(&home, "تصاميم")).unwrap();
    check!(inside.len() == 1 && inside[0].name == "شعار.txt" && inside[0].size == 19 && inside[0].modified > 0);
    check!(ftp::list(&join(&home, "not here")).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound));
    // Without the password the server says no, and a server that is not there is said to be out of reach.
    check!(ftp::list(&format!("ftp://you@127.0.0.1:{port}")).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied));
    check!(ftp::list("ftp://127.0.0.1:1").is_err_and(|e| e.kind() == std::io::ErrorKind::NotConnected));
    // A file and a whole folder come out, Arabic names and all.
    let to = join(root, "from the server");
    make(&to);
    let made = ftp::take(&[join(&home, "read me.txt"), join(&home, "تصاميم")], &to, || true).unwrap();
    check!(made == [join(&to, "read me.txt"), join(&to, "تصاميم")]);
    check!(read(&join(&to, "read me.txt")) == "hello" && read(&join(&to, "تصاميم\\شعار.txt")) == "شعار من الخادم");
    check!(ftp::take(&[join(&home, "gone.txt")], &to, || true).is_err());
    // As a job, the way the window asks for it.
    let d = jobs::run(Job { kind: Kind::Take, paths: vec![join(&home, "read me.txt")], folder: join(root, "taken"), ..Default::default() });
    check!(!d.stopped && d.made == [join(root, "taken\\read me.txt")]);
    // And in: a file whose name is taken there gets a number, a whole folder goes with all that is in it.
    let mine = join(root, "to the server");
    std::fs::create_dir_all(join(&mine, "صور\\deep")).unwrap();
    write(&join(&mine, "read me.txt"), "mine");
    write(&join(&mine, "صور\\deep\\one.txt"), "one");
    let job = |kind, paths: Vec<String>, folder: &str, name: &str| jobs::run(Job { kind, paths, folder: folder.into(), names: vec![name.into()], ..Default::default() });
    let d = job(Kind::Copy, vec![join(&mine, "read me.txt"), join(&mine, "صور")], &home, "");
    check!(!d.stopped && d.made == [join(&home, "read me (2).txt"), join(&home, "صور")]);
    let back = join(root, "and back");
    make(&back);
    check!(ftp::take(&d.made, &back, || true).is_ok() && read(&join(&back, "read me (2).txt")) == "mine" && read(&join(&back, "صور\\deep\\one.txt")) == "one");
    let d = job(Kind::NewFolder, vec![], &home, "صور");
    check!(!d.stopped && d.made == [join(&home, "صور (2)")]);
    check!(job(Kind::Rename, vec![join(&home, "صور (2)")], "", "read me.txt").stopped); // that name is taken
    let d = job(Kind::Rename, vec![join(&home, "صور (2)")], "", "empty");
    check!(!d.stopped && ftp::list(&join(&home, "empty")).is_ok_and(|l| l.is_empty()));
    let d = job(Kind::Destroy, vec![join(&home, "صور"), join(&home, "empty"), join(&home, "read me (2).txt")], "", "");
    check!(!d.stopped && ftp::list(&home).unwrap().len() == 2);
    check!(job(Kind::Copy, vec![join(&home, "read me.txt")], &home, "").stopped);
    // An older server, which only has the listing made for people.
    let old = ftp::typed(&format!("ftp://old:secret@127.0.0.1:{port}")).unwrap();
    let found = ftp::list(&old).unwrap();
    check!(found.len() == 3 && found[0].name == "تصاميم" && found[0].folder && found[1].name == "read me.txt" && found[1].size == 5 && found[2].name == "link");
    check!(found[0].modified == 134_109_216_000_000_000 && found[1].modified > 0); // 23 December 2025
    let found = ftp::list(&join(&old, "تصاميم")).unwrap();
    check!(found.len() == 2 && found[0].name == "شعار.txt" && found[0].size == 19 && found[1].name == "deeper" && found[1].folder);
}

/// SVG files: colours from a style sheet, letters, and what is none.
fn drawings() {
    let begun = ticks();
    let page = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><style>.a{fill:#c25b2a}</style><rect class="a" width="50" height="100"/><text x="100" y="70" font-size="60" font-family="Georgia">D ق</text></svg>"##;
    let p = kept::drawing::draw(page.as_bytes(), 400);
    println!("a drawing with letters took {} ms", ticks() - begun);
    check!(p.as_ref().is_some_and(|p| (p.width, p.height) == (400, 200) && p.dimensions == "200 x 100" && p.pixels[..4] == [0x2A, 0x5B, 0xC2, 255]));
    let dark = |from: usize, to: usize| p.as_ref().map_or(0, |p| p.pixels.chunks(4).enumerate().filter(|(i, c)| (from..to).contains(&(i % 400)) && c[1] < 80).count());
    check!(dark(200, 290) > 300);
    check!(dark(300, 400) > 100);
    check!(kept::drawing::draw(b"<svg", 400).is_none() && kept::drawing::draw(b"", 400).is_none());
}

fn office(root: &str) {
    use kept::office;
    check!(office::is("Offer.DOCX") && office::is("a.xlsx") && !office::is("a.doc"));
    let page = r#"<?xml version="1.0"?><w:document><w:body><w:p><w:r><w:t xml:space="preserve">Fish &amp; </w:t></w:r><w:r><w:t>chips</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>أول</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>&#1579;&#x627;ن</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/></w:body></w:document>"#;
    let words = office::paragraphs(page);
    check!(words.starts_with("Fish & chips\n") && words.contains("أول") && words.contains("ثان"));
    // A text box stands there twice, once for old programs; and where the tab key goes is no tab.
    let page_box = r#"<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr><w:r><w:t>a</w:t><w:tab/><w:t>b</w:t></w:r><mc:AlternateContent><mc:Choice><w:t>box</w:t></mc:Choice><mc:Fallback><w:t>box</w:t></mc:Fallback></mc:AlternateContent></w:p>"#;
    check!(office::paragraphs(page_box) == "a    bbox\n");
    let sheet = r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>1</v></c><c r="C1"><v>12.5</v></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>here</t></is></c></row></sheetData></worksheet>"#;
    let strings = "<sst><si><t>zero</t></si><si><r><t>o</t></r><r><t>ne</t></r></si></sst>";
    check!(office::rows(sheet, strings) == "one  |    |  12.5\nhere\n");
    // Whole files, as Office packs them.
    let f = join(root, "office");
    for (folder, file, text) in [("word", "document.xml", page), ("xl", "sharedStrings.xml", strings), ("xl\\worksheets", "sheet1.xml", sheet), ("ppt\\slides", "slide10.xml", "<a:p><a:t>ten</a:t></a:p>"), ("ppt\\slides", "slide2.xml", "<a:p><a:t>two</a:t></a:p>")] {
        std::fs::create_dir_all(join(&f, folder)).unwrap();
        write(&join(&join(&f, folder), file), text);
    }
    for (inside, name) in [("word", "a.docx"), ("xl", "a.xlsx"), ("ppt", "a.pptx")] {
        kept::archive::zip(&[join(&f, inside)], &join(&f, name), || true).unwrap();
    }
    check!(office::text(&join(&f, "a.docx")).is_some_and(|t| t == words));
    check!(office::text(&join(&f, "a.xlsx")).is_some_and(|t| t.starts_with("one")));
    check!(office::text(&join(&f, "a.pptx")).is_some_and(|t| t == "2\ntwo\n\n10\nten\n"));
    write(&join(&f, "broken.docx"), "xxxx");
    check!(office::text(&join(&f, "broken.docx")).is_none());
}

fn phone(root: &str) {
    use std::io::{Read, Write};
    let f = join(root, "phone");
    make(&f);
    make(&join(&f, "in"));
    make(&join(&f, "مجلد"));
    write(&join(&f, "شعار final.txt"), &"logo ".repeat(5000));
    write(&join(&f, "مجلد\\inside.txt"), "inside");
    let offered = vec![join(&f, "شعار final.txt"), join(&f, "مجلد")];
    let share = kept::share::start(offered.clone(), join(&f, "in"), false).unwrap();
    println!("share: {}", share.address);
    let rest = share.address.strip_prefix("http://").unwrap();
    let (host, word) = rest.split_once('/').unwrap();
    let port: u16 = host.rsplit(':').next().unwrap().parse().unwrap();
    let ask = |head: String, body: &[u8]| -> (String, Vec<u8>) {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(body).unwrap();
        let mut all = Vec::new();
        _ = s.read_to_end(&mut all);
        let at = all.windows(4).position(|w| w == b"\r\n\r\n").map_or(all.len(), |i| i + 4);
        (String::from_utf8_lossy(&all[..at]).into_owned(), all[at..].to_vec())
    };
    let get = |path: &str| ask(format!("GET /{path} HTTP/1.1\r\nHost: x\r\n\r\n"), b"");
    let (head, body) = get(word);
    let text = String::from_utf8_lossy(&body).into_owned();
    check!(head.starts_with("HTTP/1.1 200") && text.contains("شعار final.txt") && text.contains("مجلد") && text.contains("href=\"f/1\""));
    // Without the word from the code there is nothing, not even the page.
    check!(get("").0.starts_with("HTTP/1.1 404") && get("wrong/f/0").0.starts_with("HTTP/1.1 404") && get(&format!("{word}f/9")).0.starts_with("HTTP/1.1 404"));
    let (head, body) = get(&format!("{word}f/0"));
    check!(head.starts_with("HTTP/1.1 200") && head.contains("filename*=UTF-8''%D8%B4") && body == read(&offered[0]).as_bytes());
    // A folder comes as a ZIP that unpacks to the same.
    let (head, body) = get(&format!("{word}f/1"));
    let zip = join(&f, "got.zip");
    std::fs::write(&zip, &body).unwrap();
    check!(head.contains(".zip") && kept::archive::unzip(&zip, &join(&f, "got"), || true).is_ok() && read(&join(&f, "got\\مجلد\\inside.txt")) == "inside");
    check!(share.told.taken.load(std::sync::atomic::Ordering::Relaxed) == 2);
    // The phone sends a photo, twice, and one with a name that tries to leave the folder.
    let put = |name: &str, body: &[u8]| ask(format!("PUT /{word}up/{name} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n", body.len()), body).0;
    check!(put("%D8%B5%D9%88%D8%B1%D8%A9%201.jpg", b"photo").starts_with("HTTP/1.1 200") && put("%D8%B5%D9%88%D8%B1%D8%A9%201.jpg", b"again").starts_with("HTTP/1.1 200"));
    check!(read(&join(&f, "in\\صورة 1.jpg")) == "photo" && read(&join(&f, "in\\صورة 1 (2).jpg")) == "again");
    check!(put("..%2F..%2Fescape.txt", b"x").starts_with("HTTP/1.1 200") && exists(&join(&f, "in\\escape.txt")) && !exists(&join(&f, "escape.txt")) && !exists(&join(root, "escape.txt")));
    check!(share.told.arrived.lock().unwrap().len() == 3);
    check!(kept::share::clean_name("a/b\\c:d?.txt. ") == "c_d_.txt" && kept::share::clean_name("..") == "file");
    // A link is downloaded: here from the same little server. The name comes from what the site says.
    use kept::download::{fetch, link, name_for};
    make(&join(&f, "down"));
    let mut heard = (0u64, 0u64);
    let got = fetch(&format!("{}f/0", share.address), &join(&f, "down"), |done, all| { heard = (done, all); true });
    println!("download: {got:?} {heard:?}");
    check!(got.as_deref().ok() == Some(join(&f, "down\\شعار final.txt").as_str()) && read(&join(&f, "down\\شعار final.txt")) == read(&offered[0]) && heard == (25000, 25000));
    let again = fetch(&format!("{}f/0", share.address), &join(&f, "down"), |_, _| true);
    check!(again.as_deref().ok() == Some(join(&f, "down\\شعار final (2).txt").as_str()));
    let missing = fetch(&format!("{}f/9", share.address), &join(&f, "down"), |_, _| true);
    let stopped = fetch(&format!("{}f/0", share.address), &join(&f, "down"), |_, _| false);
    println!("download errors: {missing:?} {stopped:?}");
    check!(missing.is_err_and(|e| e.to_string().contains("404")) && stopped.is_err_and(|e| e.kind() == std::io::ErrorKind::Interrupted));
    check!(std::fs::read_dir(join(&f, "down")).unwrap().count() == 2); // no half files left
    let page = job(Kind::Download, &[], &join(&f, "down"), &[&share.address]);
    println!("download job: {:?} {}", page.made, page.note);
    check!(page.made.len() == 1 && page.made[0].ends_with(".html") && !page.stopped && page.note.starts_with("Downloaded ") && page.undo.len() == 1);
    check!(link(" https://example.com/a.png \r\n").as_deref() == Some("https://example.com/a.png") && link("C:\\Work").is_none() && link("https://a.b/c d").is_none() && link("see https://a.b/c").is_none());
    check!(name_for("attachment; filename=\"Brand Kit.zip\"", "https://x.y/dl?id=4", "") == "Brand Kit.zip" && name_for("", "https://x.y/files/%D8%B4%D8%B9%D8%A7%D8%B1.svg?v=2", "") == "شعار.svg");
    check!(name_for("", "https://x.y/", "text/html; charset=utf-8") == "download.html" && name_for("", "https://x.y/report", "application/pdf") == "report.pdf" && name_for("attachment; filename=\"..\\..\\evil.exe\"", "", "") == "evil.exe");
    // Closing the card ends it.
    drop(share);
    std::thread::sleep(std::time::Duration::from_millis(300));
    check!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
}

fn own_keys() {
    use kept::keys::*;
    check!(combination("Ctrl+Shift+N") == Some(CONTROL | SHIFT | 0x4E) && combination(" alt + 1 ") == Some(ALT | 0x31) && combination("F9") == Some(0x78) && combination("Delete") == Some(0x2E));
    check!(combination("Ctrl") .is_none() && combination("A+B").is_none() && combination("F99").is_none() && combination("Ctrl+Plus").is_none());
    let found = read("# a note\r\nCtrl+Shift+D = side by side\r\nF9 = open: \"C:\\Work\\Clients\"\r\nF8 = Fly away\r\nnonsense\r\n");
    check!(found == [(CONTROL | SHIFT | 0x44, "Side by side".to_string()), (0x78, "Open: C:\\Work\\Clients".to_string())]);
    // What Kept writes into a new file turns nothing on, and every action in it is one that is known.
    check!(read(&first_text()).is_empty() && read(&first_text().replace("# ", "")).len() == 3);
    check!(ACTIONS.iter().all(|a| read(&format!("F2 = {a}")).len() == 1));
}

fn names() {
    let kinds = |words: &str| patterns(words).map(|p| p.join(" "));
    check!(kinds("JPEG (*.JPG;*.JPEG)").as_deref() == Some("*.jpg *.jpeg") && kinds("All files (*.*)").as_deref() == Some("") && kinds("PNG picture").is_none());
    check!(kinds("All readable (*.ai, *.pdf, ...)").is_none() && kinds("*.tar.gz").as_deref() == Some("*.tar.gz"));
    let only = patterns("Drawing (*.AI;scan?.pdf)").unwrap();
    check!(fits("Poster.ai", &only) && fits("Scan1.PDF", &only) && !fits("Poster.pdf", &only) && !fits("Poster.ai.bak", &only) && fits("anything", &[]));
    check!(patterned("Poster ##", "old", 7).as_deref() == Some("Poster 07") && patterned("* final", "logo", 1).as_deref() == Some("logo final"));
    check!(patterned("#-*-###", "a", 12).as_deref() == Some("12-a-012") && patterned("plain", "a", 1).is_none());
    check!(join("C:\\", "a") == "C:\\a" && join("C:\\a", "b") == "C:\\a\\b");
    check!(parent("C:\\a\\b") == "C:\\a" && parent("C:\\a") == "C:\\" && parent("C:\\").is_empty());
    check!(parent("\\\\server\\share\\a") == "\\\\server\\share" && parent("\\\\server\\share") == "\\\\server" && parent("\\\\server") == kept::net::NETWORK);
    check!(leaf("C:\\a\\b.txt") == "b.txt" && leaf("C:\\") == "C:\\");
    check!(extension("Poster.PNG") == ".png" && extension(".gitignore").is_empty() && extension("v1. final").is_empty());
    check!(stem("a.b.psd") == "a.b");
    check!(inside("C:\\Work\\a", "c:\\work") && inside("C:\\Work", "C:\\Work\\") && inside("C:\\Work", "C:\\") && !inside("C:\\Workshop", "C:\\Work"));
    check!(!good_name("a/b") && !good_name("a.") && !good_name("") && good_name("شعار.ai"));
    let found = |name: &str, query: &str| matches(&fold(name), &words(query));
    check!(found("résumé.txt", "resume") && found("resume.txt", "Résumé") && found("Mu\u{0308}nchen.pdf", "münchen") && found("STRASSE.png", "straße") && found("Łódź ø æ.jpg", "lodz o ae"));
    check!(found("شعار1.png", "شعا?1.png") && found("é1.png", "?1.png") && !found("شعار.png", "شعار?.png") && found("عميل شعار.png", "*شعا?.png"));
    check!(found("Final Logo v2.ai", "LOGO final") && !found("Final Logo v2.ai", "logo v3") && found("Poster.png", "*.png"));
    check!(found("أحمد", "احمد")); // with and without hamza
    check!(words("   ").is_empty());
    check!(update::newer("1.0.1", "1.0.0") && update::newer("0.10.0", "0.9.0") && !update::newer("1.0.0", "1.0.0"));
    check!(update::newer("0.1.0-test.10", "0.1.0-test.9") && update::newer("0.1.0", "0.1.0-test.9") && !update::newer("0.1.0-test.9", "0.1.0") && !update::newer("", "0.1.0"));
    check!(update::newer("0.2.0-test.1", "0.1.0-test.7")); // from the first version of Kept to this one
    check!(update::sha256(b"abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

fn listing(root: &str) {
    let f = join(root, "list");
    make(&f);
    make(&join(&f, "Zoo"));
    for (name, text) in [("Invoice 10.txt", "1234567890"), ("Invoice 2.txt", "12"), ("صور.txt", "x"), ("secret.txt", "x")] {
        write(&join(&f, name), text);
    }
    unsafe { _ = windows::Win32::Storage::FileSystem::SetFileAttributesW(&h(&join(&f, "secret.txt")), windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN) }
    let list = |path: &str, hidden: bool| {
        let mut items = Vec::new();
        let error = read_folder(path, hidden, &mut items);
        (error, items)
    };
    let order = |items: &Vec<Item>| items.iter().map(|i| i.name.clone()).collect::<Vec<_>>().join(",");
    let (error, mut items) = list(&f, false);
    check!(error == 0 && items.len() == 4);
    sort_items(&mut items, Sort::Name, false);
    check!(order(&items) == "Zoo,Invoice 2.txt,Invoice 10.txt,صور.txt");
    sort_items(&mut items, Sort::Name, true);
    check!(order(&items) == "Zoo,صور.txt,Invoice 10.txt,Invoice 2.txt");
    sort_items(&mut items, Sort::Size, true);
    check!(order(&items).starts_with("Zoo,Invoice 10.txt,Invoice 2.txt"));
    check!(items[1].size == 10 && items[1].modified > 0 && !items[1].kind.is_empty());
    check!(list(&f, true).1.len() == 5);
    check!(list(&join(root, "nothing here"), false).0 == ERROR_PATH_NOT_FOUND.0);

    let mut deep = f.clone();
    for _ in 0..8 {
        deep = join(&deep, &"d".repeat(50));
        make(&deep);
    }
    write(&join(&deep, "end.txt"), "far down");
    check!(deep.len() > 400 && list(&deep, false).1.len() == 1);

    let resolve = |typed: &str, at: &str| shell::resolve(typed, at).unwrap_or_default();
    check!(same_path(&resolve(&format!(" \"{f}\\\" "), ""), &f));
    check!(resolve("zoo", &f) == join(&f, "Zoo") && same_path(&resolve("..", &f), root));
    check!(resolve("no such thing", &f).is_empty() && !resolve("%WINDIR%", &f).is_empty() && resolve("c:", &f) == "C:\\");
    check!(resolve(&format!("{f}\\zOO"), "") == join(&f, "Zoo"));
}

fn settings() {
    let mut s = Settings::load();
    s.tabs = vec!["C:\\Windows".into(), String::new()];
    s.pins = vec!["C:\\Users".into()];
    s.colors.insert(key("C:\\Work"), 0xEE8B3A);
    s.theme.kit.chose("Mac", None, Some(true), false);
    s.theme.font = "Georgia".into();
    s.theme.text = 1.1;
    s.remember("C:\\Work", View { icons: 96, sort: Sort::Size, down: true, group: 2 });
    s.save();
    let t = Settings::load();
    check!(t.tabs == s.tabs && t.pins == s.pins && t.colors == s.colors && t.theme == s.theme);
    check!(t.view_for("c:\\work") == View { icons: 96, sort: Sort::Size, down: true, group: 2 } && t.view_for("C:\\Other") == View::default());
    // A colour and a tag go with a folder that gets a new name, and with what is inside it.
    let mut c = Settings::load();
    c.colors.insert(key("C:\\Work\\Old\\Deep"), 0x57B26A);
    c.tags.insert(key("C:\\Work\\Old\\Poster.png"), (5, "C:\\Work\\Old\\Poster.png".into()));
    c.tags.insert(key("C:\\Work\\Older"), (2, "C:\\Work\\Older".into()));
    check!(c.carry("C:\\Work\\Old", "C:\\Work\\New Name") && !c.carry("C:\\Work\\Nothing", "C:\\Work\\Else"));
    check!(c.colors.get(&key("C:\\Work\\New Name\\Deep")) == Some(&0x57B26A) && !c.colors.contains_key(&key("C:\\Work\\Old\\Deep")));
    check!(c.tags.get(&key("C:\\Work\\New Name\\Poster.png")) == Some(&(5, "C:\\Work\\New Name\\Poster.png".to_string())));
    check!(c.tags.contains_key(&key("C:\\Work\\Older")) && c.carry("C:\\Work", "D:\\Moved") && c.colors.get(&key("D:\\Moved")) == Some(&0xEE8B3A));
}

fn links(root: &str) {
    let exe = own_path();
    let text = format!("name = My tool\nprogram={exe}\nplace=Mine|{root}\nplace=Gone|C:\\no such\nbutton=Go|now\nfile=Open|.PNG .jpg|\"%1\"\nfile=Any|*|x\npage=Shrink|.png|https://example.com\npage=Bad|.png|C:\\evil.exe\nfuture=1");
    let t = tools::parse(&text).unwrap();
    check!(t.name == "My tool" && t.places == [("Mine".to_string(), root.to_string())] && t.actions.len() == 4);
    let labels = |paths: &[&str]| {
        let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        tools::lines(std::slice::from_ref(&t), &paths, 1000).1.iter().map(|a| a.label.clone()).collect::<Vec<_>>().join(",")
    };
    check!(labels(&[]) == "Go" && labels(&["C:\\a.png"]) == "Open,Any,Shrink" && labels(&["C:\\a.png", "C:\\b.jpg"]) == "Open,Any" && labels(&["C:\\a.txt"]) == "Any");
    check!(tools::parse("name=Gone\nprogram=C:\\no\\such.exe\nbutton=Go|now").is_none() && tools::parse("").is_none());
    check!(tools::all().iter().any(|t| t.name == "Kashkool"));
}

/// A picture of `w` by `h` in one colour, with a square of another in a corner, saved by Windows itself.
fn pictures(root: &str) {
    use kept::convert;
    let f = join(root, "pictures");
    make(&f);
    let mut data = Vec::new();
    for y in 0..40 {
        for x in 0..60 {
            data.extend(if x < 10 && y < 10 { [0, 0, 255, 255] } else if x >= 50 { [0, 0, 0, 0] } else { [200, 120, 30, 255] }); // BGRA: red corner, see-through edge, blue
        }
    }
    let first = convert::Pixels { width: 60, height: 40, data, dpi: 96. };
    let png = join(&f, "شعار one.png");
    check!(first.save(&png).is_ok());
    let back = convert::read(&png);
    check!(back.as_ref().is_ok_and(|p| p.width == 60 && p.height == 40 && p.data == first.data && p.see_through()));
    for kind in [".jpg", ".webp", ".png"] {
        let to = join(&f, &format!("out{kind}"));
        let made = convert::picture(&png, &to);
        let p = convert::read(&to);
        let near = |a: &[u8], b: [u8; 4]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) < 14);
        check(made.is_ok() && p.as_ref().is_ok_and(|p| p.width == 60 && near(&p.data[4 * (60 * 20 + 30)..][..4], [200, 120, 30, 255]) && near(&p.data[..4], [0, 0, 255, 255])), kind, line!());
        // Where it was see-through, a JPG is white and the others stay see-through.
        check(p.is_ok_and(|p| if kind == ".jpg" { near(&p.data[4 * 55..][..4], [255, 255, 255, 255]) } else { p.data[4 * 55 + 3] == 0 }), kind, line!());
        check!(convert::picture(&png, &to).is_err() && exists(&to)); // never over a file that is there
    }
    let text = join(&f, "not a picture.png");
    write(&text, "hello");
    check!(convert::picture(&text, &join(&f, "never.jpg")).is_err() && !exists(&join(&f, "never.jpg")));
    let d = job(Kind::Convert, &[&png, &text], "", &[".jpg"]);
    check!(d.made == [join(&f, "شعار one.jpg")] && d.undo.len() == 1 && d.stopped && d.note.contains("not a picture.png"));
    let d2 = job(Kind::Convert, &[&png], "", &[".jpg"]);
    check!(d2.made == [join(&f, "شعار one (2).jpg")] && !d2.stopped);
    back_all(&[&d, &d2]);
    check!(!exists(&d.made[0]) && !exists(&d2.made[0]) && exists(&png));
    let d = job(Kind::Convert, &[&png, &text, &join(&f, "out.jpg")], "", &[".pdf"]);
    let pdf = std::fs::read(join(&f, "Pictures.pdf")).unwrap_or_default();
    let has = |what: &str| pdf.windows(what.len()).filter(|w| *w == what.as_bytes()).count();
    check!(d.made.len() == 1 && has("/Count 2") == 1 && has("/DCTDecode") == 2);
    check!(has("/MediaBox[0 0 45.00 30.00]") == 2);
    check!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
    // The table at the end points at the start of every object.
    let table = String::from_utf8_lossy(&pdf[pdf.len() - 400..]).to_string();
    let starts: Vec<usize> = table.lines().filter(|l| l.ends_with(" 00000 n ")).map(|l| l[..10].parse().unwrap()).collect();
    check!(starts.len() == 8 && starts.iter().enumerate().all(|(i, &at)| pdf[at..].starts_with(format!("{} 0 obj", i + 1).as_bytes())));
    let c = convert::colors(&first.data);
    check!(c.len() == 2 && c[0] == 0x1E78C8 && c[1] == 0xFF0000);
}
/// A RAR with Arabic names, written here byte by byte (nothing packed, as RAR 5 keeps it), and the text of its one file.
fn small_rar() -> (Vec<u8>, &'static str) {
    let sum = |bytes: &[u8]| {
        let mut c = flate2::Crc::new();
        c.update(bytes);
        c.sum()
    };
    let block = |rar: &mut Vec<u8>, body: &[u8], data: &[u8]| {
        let mut sized = vec![body.len() as u8]; // every block here is shorter than 128 bytes
        sized.extend(body);
        rar.extend(sum(&sized).to_le_bytes());
        rar.extend(sized);
        rar.extend(data);
    };
    let mut rar = vec![0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x01, 0x00];
    block(&mut rar, &[1, 0, 0], &[]);
    let folder_name = "مجلد عربي";
    let mut body = vec![2, 0, 1, 0, 0x10, 0, 0, folder_name.len() as u8];
    body.extend(folder_name.as_bytes());
    block(&mut rar, &body, &[]);
    let (file_name, text) = (format!("{folder_name}/ملف.txt"), "مرحبا من داخل الملف");
    let mut body = vec![2, 2, text.len() as u8, 4, text.len() as u8, 0x20];
    body.extend(sum(text.as_bytes()).to_le_bytes());
    body.extend([0, 0, file_name.len() as u8]);
    body.extend(file_name.as_bytes());
    block(&mut rar, &body, text.as_bytes());
    block(&mut rar, &[5, 0, 0], &[]);
    (rar, text)
}

fn archives(root: &str) {
    use kept::archive;
    let f = join(root, "pack");
    make(&f);
    let (folder, single) = (join(&f, "عميل Brand"), join(&f, "alone.txt"));
    make(&folder);
    make(&join(&folder, "empty"));
    make(&join(&folder, "deep"));
    write(&join(&folder, "شعار.txt"), &"logo ".repeat(4000));
    write(&join(&folder, "deep\\nothing.txt"), "");
    write(&join(&folder, "deep\\photo.jpg"), "already packed");
    write(&single, "one");
    let same = |a: &str, b: &str| {
        ["شعار.txt", "deep\\nothing.txt", "deep\\photo.jpg"].iter().all(|n| exists(&join(b, n)) && read(&join(a, n)) == read(&join(b, n))) && is_folder(&join(b, "empty"))
    };
    // Kept packs and unpacks again.
    let d = job(Kind::Pack, &[&folder, &single], "", &[".zip"]);
    let zip = join(&f, "pack.zip");
    check!(d.made == [zip.clone()] && !d.stopped && d.note == "Made pack.zip");
    // What has no path of its own, such as a phone on a cable, is read and copied by Windows. A ZIP stands in for one.
    println!("windows lists a place");
    let shown = kept::device::list(&zip).unwrap_or_default();
    println!("windows listed {:?}", shown.iter().map(|e| (e.name.clone(), e.folder, e.size, e.path.len())).collect::<Vec<_>>());
    let alone = shown.iter().find(|e| e.name == "alone.txt").cloned().unwrap_or_default();
    check!(shown.len() == 2 && !alone.folder && alone.size == 3 && shown.iter().any(|e| e.folder));
    // Its address is not what it is found by: that is how places in a device are reached whose address Windows cannot read.
    check!(kept::device::name(&alone.path) == "alone.txt" && kept::device::item(&alone.path).is_ok());
    check!(kept::device::walk(&zip, &shown.iter().find(|e| e.folder).map_or(String::new(), |e| join(&e.path, "deep\\photo.jpg"))).is_some());
    check!(kept::device::walk(&zip, &join(&zip, "no such\\photo.jpg")).is_none());
    let out = join(&f, "from windows");
    make(&out);
    let got = if alone.path.is_empty() { Ok(Vec::new()) } else { kept::device::take(&[alone.path.clone()], &out, || true) };
    println!("windows copied: {:?}", got.as_ref().map_err(|e| e.to_string()));
    check!(got.as_ref().is_ok_and(|g| g.len() == 1 && g[0].ends_with("alone.txt")) && read(&join(&out, "alone.txt")) == "one");
    let phone = format!("{}\\\\\\?\\usb#vid_1#{{6ac27878}}", kept::device::PC);
    check!(kept::device::is(&phone) && parent(&phone).is_empty() && parent(&format!("{phone}\\SID-1\\o2")) == format!("{phone}\\SID-1") && parent(&format!("{phone}\\SID-1")) == phone);
    check!(!kept::device::is("C:\\a") && !kept::device::is(kept::device::PC) && !kept::device::is("::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}"));
    println!("devices plugged in: {}", kept::device::plugged().len());
    let size = std::fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
    check!(size > 300 && size < 2000); // 20,000 letters that repeat pack well
    println!("zip: {:?}, {size} bytes", archive::count(&zip));
    check!(archive::count(&zip).ok() == Some(7));
    let u = job(Kind::Unpack, &[&zip], "", &[]);
    let out = join(&f, "pack");
    println!("unzip: {:?} {}", u.made, u.note);
    check!(u.made == [out.clone()] && !u.stopped && same(&folder, &join(&out, "عميل Brand")) && read(&join(&out, "alone.txt")) == "one");
    // The file keeps its date, as near as a ZIP can say it.
    let time = |p: &str| std::fs::metadata(long(p).to_string_lossy()).and_then(|m| m.modified()).unwrap();
    let apart = time(&join(&out, "alone.txt")).duration_since(time(&single)).map_or_else(|e| e.duration(), |d| d);
    check!(apart.as_secs() <= 2);
    // A second time makes a second one, and Ctrl+Z takes both away again.
    let d2 = job(Kind::Pack, &[&folder, &single], "", &[".zip"]);
    let u2 = job(Kind::Unpack, &[&zip], "", &[]);
    check!(d2.made == [join(&f, "pack (2).zip")] && u2.made == [join(&f, "pack (2)")]);
    back_all(&[&u2, &d2, &u]);
    check!(!exists(&out) && !exists(&d2.made[0]) && !exists(&u2.made[0]) && exists(&zip) && exists(&folder));
    let one = job(Kind::Pack, &[&folder], "", &[".zip"]);
    check!(one.made == [join(&f, "عميل Brand.zip")]);
    // A ZIP opens like a folder: its list, a folder in it, and files brought out of it.
    let z = &one.made[0];
    check!(archive::inside(z) == Some((z.clone(), String::new())) && archive::inside(&join(z, "عميل Brand\\deep")) == Some((z.clone(), "عميل Brand/deep".into())));
    check!(archive::inside(&folder).is_none() && archive::inside(&join(&f, "no.zip\\x")).is_none());
    let names = |within: &str| archive::list(z, within).map(|l| { let mut n: Vec<String> = l.iter().map(|i| format!("{}{}{}", i.name, if i.folder { "/" } else { "" }, if i.folder { 0 } else { i.size })).collect(); n.sort(); n });
    println!("in the zip: {:?} {:?}", names(""), names("عميل Brand"));
    check!(names("").ok() == Some(vec!["عميل Brand/0".to_string()]));
    check!(names("عميل brand").ok() == Some(vec!["deep/0".to_string(), "empty/0".into(), "شعار.txt20000".into()]));
    check!(names("عميل Brand/deep").ok() == Some(vec!["nothing.txt0".to_string(), "photo.jpg14".into()]) && names("nowhere").is_err());
    let deep = |within: &str| archive::all_below(z, within).map(|l| { let mut n: Vec<String> = l.iter().map(|i| format!("{}{}", i.name, if i.folder { "/" } else { "" })).collect(); n.sort(); n });
    println!("below: {:?}", deep(""));
    check!(deep("عميل Brand").ok() == Some(vec!["deep/".to_string(), "deep\\nothing.txt".into(), "deep\\photo.jpg".into(), "empty/".into(), "شعار.txt".into()]) && deep("").is_ok_and(|l| l.len() == 6));
    check!(archive::list(z, "عميل Brand").is_ok_and(|l| l.iter().all(|i| i.folder || i.modified > 130_000_000_000_000_000)));
    let out = join(&f, "taken");
    let t = job(Kind::Take, &[&join(z, "عميل Brand\\شعار.txt"), &join(z, "عميل Brand\\deep")], &out, &["copy"]);
    println!("taken: {:?} {}", t.made, t.note);
    check!(t.made == [join(&out, "شعار.txt"), join(&out, "deep")] && !t.stopped && t.undo.is_empty());
    check!(read(&t.made[0]) == read(&join(&folder, "شعار.txt")) && read(&join(&out, "deep\\photo.jpg")) == "already packed" && exists(&join(&out, "deep\\nothing.txt")) && !exists(&join(&out, "empty")));
    let all = job(Kind::Take, &[&join(z, "عميل Brand")], &join(&f, "taken whole"), &["copy"]);
    check!(all.made == [join(&f, "taken whole\\عميل Brand")] && same(&folder, &all.made[0]));
    // A 7z opens like a folder too.
    let s7 = job(Kind::Pack, &[&folder], "", &[".7z"]);
    let z7 = &s7.made[0];
    check!(archive::opens(z7) && archive::opens(z) && !archive::opens(&folder) && archive::inside(&join(z7, "عميل Brand\\deep")) == Some((z7.clone(), "عميل Brand/deep".into())));
    let names7 = |within: &str| archive::list(z7, within).map(|l| { let mut n: Vec<String> = l.iter().map(|i| format!("{}{}{}", i.name, if i.folder { "/" } else { "" }, if i.folder { 0 } else { i.size })).collect(); n.sort(); n });
    println!("in the 7z: {:?} {:?}", names7(""), names7("عميل Brand"));
    check!(names7("").ok() == Some(vec!["عميل Brand/0".to_string()]) && names7("عميل Brand/deep").ok() == Some(vec!["nothing.txt0".to_string(), "photo.jpg14".into()]));
    let out7 = join(&f, "taken from 7z");
    let t7 = job(Kind::Take, &[&join(z7, "عميل Brand\\شعار.txt"), &join(z7, "عميل Brand\\deep")], &out7, &["copy"]);
    println!("taken from the 7z: {:?} {}", t7.made, t7.note);
    check!(t7.made == [join(&out7, "شعار.txt"), join(&out7, "deep")] && !t7.stopped);
    check!(read(&t7.made[0]) == read(&join(&folder, "شعار.txt")) && read(&join(&out7, "deep\\photo.jpg")) == "already packed" && exists(&join(&out7, "deep\\nothing.txt")));
    back_all(&[&s7]);
    // Windows reads what Kept packed, and Kept reads what Windows packed. Its tar.exe gives up on Arabic names, so plain ones here.
    let tar = |args: &[&str]| std::process::Command::new("C:\\Windows\\System32\\tar.exe").args(args).status().is_ok_and(|s| s.success());
    let plain = join(&f, "plain");
    make(&plain);
    make(&join(&plain, "inner"));
    write(&join(&plain, "inner\\words.txt"), &"words ".repeat(3000));
    write(&join(&plain, "top.txt"), "top");
    let p = job(Kind::Pack, &[&plain], "", &[".zip"]);
    let theirs = join(&f, "by windows");
    make(&theirs);
    check!(p.made == [join(&f, "plain.zip")] && tar(&["-xf", &p.made[0], "-C", &theirs]));
    check!(read(&join(&theirs, "plain\\inner\\words.txt")) == read(&join(&plain, "inner\\words.txt")) && read(&join(&theirs, "plain\\top.txt")) == "top");
    let made = join(&f, "made by windows.zip");
    check!(tar(&["-a", "-cf", &made, "-C", &f, "plain"]));
    let u = job(Kind::Unpack, &[&made], "", &[]);
    check!(u.made == [join(&f, "made by windows")] && read(&join(&u.made[0], "plain\\inner\\words.txt")) == read(&join(&plain, "inner\\words.txt")));
    let seven = job(Kind::Pack, &[&plain], "", &[".7z"]);
    let theirs7 = join(&f, "7z by windows");
    make(&theirs7);
    check!(seven.made == [join(&f, "plain.7z")] && tar(&["-xf", &seven.made[0], "-C", &theirs7]) && read(&join(&theirs7, "plain\\inner\\words.txt")) == read(&join(&plain, "inner\\words.txt")));
    // 7z, by Kept itself both ways.
    let s = job(Kind::Pack, &[&folder, &single], "", &[".7z"]);
    println!("7z: {:?} {}", s.made, s.note);
    check!(s.made == [join(&f, "pack.7z")] && !s.stopped);
    let u = job(Kind::Unpack, &[&join(&f, "pack.7z")], "", &[]);
    println!("7z back: {:?} {}", u.made, u.note);
    check!(u.made.len() == 1 && same(&folder, &join(&u.made[0], "عميل Brand")) && read(&join(&u.made[0], "alone.txt")) == "one");
    // A ZIP that wants to write outside its folder is not unpacked at all, and a file that is no archive leaves nothing behind.
    let name = b"../escaped.txt";
    let mut evil = Vec::new();
    let head = |sig: u32, out: &mut Vec<u8>| {
        out.extend(sig.to_le_bytes());
        if sig == 0x0201_4b50 {
            out.extend(20u16.to_le_bytes());
        }
        out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        out.extend(0x8587_d865u32.to_le_bytes()); // the sum of "hi"... wrong on purpose is fine too: it never gets that far
        out.extend(2u32.to_le_bytes());
        out.extend(2u32.to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes());
    };
    head(0x0403_4b50, &mut evil);
    evil.extend(name);
    evil.extend(b"hi");
    let list_at = evil.len() as u32;
    head(0x0201_4b50, &mut evil);
    evil.extend([0u8; 14]);
    evil.extend(name);
    let list_size = evil.len() as u32 - list_at;
    evil.extend(0x0605_4b50u32.to_le_bytes());
    evil.extend([0, 0, 0, 0, 1, 0, 1, 0]);
    evil.extend(list_size.to_le_bytes());
    evil.extend(list_at.to_le_bytes());
    evil.extend(0u16.to_le_bytes());
    let bad = join(&f, "evil.zip");
    std::fs::write(&bad, &evil).unwrap();
    check!(archive::count(&bad).ok() == Some(1));
    let u = job(Kind::Unpack, &[&bad], "", &[]);
    check!(u.made.is_empty() && u.stopped && u.note.contains("outside") && !exists(&join(&f, "escaped.txt")) && !exists(&join(&f, "evil")));
    let not = join(&f, "not one.zip");
    write(&not, "this is only text");
    let u = job(Kind::Unpack, &[&not], "", &[]);
    check!(u.made.is_empty() && u.stopped && !exists(&join(&f, "not one")));
    // A RAR with Arabic names, written here byte by byte (nothing packed, as RAR 5 keeps it): Kept reads it itself.
    let (rar, text) = small_rar();
    let arabic = join(&f, "أرشيف.rar");
    std::fs::write(&arabic, &rar).unwrap();
    let u = job(Kind::Unpack, &[&arabic], "", &[]);
    check!(u.made == [join(&f, "أرشيف")] && !u.stopped);
    check!(read(&join(&f, "أرشيف\\مجلد عربي\\ملف.txt")) == text);
    // And it opens like a folder: its lines, and a file or a folder out of it.
    check!(archive::reads(&arabic) && archive::inside(&join(&arabic, "مجلد عربي")) == Some((arabic.clone(), "مجلد عربي".to_string())));
    let top = archive::list(&arabic, "").unwrap();
    check!(top.len() == 1 && top[0].name == "مجلد عربي" && top[0].folder);
    let below = archive::list(&arabic, "مجلد عربي").unwrap();
    check!(below.len() == 1 && below[0].name == "ملف.txt" && !below[0].folder && below[0].size == text.len() as u64);
    check!(archive::list(&arabic, "nothing").is_err() && archive::count_taken(&arabic, &["مجلد عربي".to_string()]) == 2);
    let out = join(&f, "out of the rar");
    make(&out);
    let made = archive::take(&arabic, &["مجلد عربي/ملف.txt".to_string()], &out, || true).unwrap();
    check!(made == [join(&out, "ملف.txt")] && read(&made[0]) == text);
    let made = archive::take(&arabic, &["مجلد عربي".to_string()], &join(&f, "أرشيف"), || true);
    check!(made.is_err()); // it is there already from the unpacking: nothing is written over
    // One that is cut off in the middle leaves nothing behind.
    let cut = join(&f, "cut.rar");
    std::fs::write(&cut, &rar[..rar.len() - 30]).unwrap();
    let u = job(Kind::Unpack, &[&cut], "", &[]);
    check!(u.made.is_empty() && u.stopped && !exists(&join(&f, "cut")));
    // What came from the internet keeps the note that says so, also out of an archive.
    let marked = |p: &str| std::fs::read_to_string(format!("{p}:Zone.Identifier")).unwrap_or_default();
    let web = join(&f, "from the web.zip");
    std::fs::copy(&p.made[0], &web).unwrap();
    std::fs::write(format!("{web}:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    let u = job(Kind::Unpack, &[&web], "", &[]);
    check!(u.made.len() == 1 && marked(&join(&u.made[0], "plain\\top.txt")).contains("ZoneId=3") && read(&join(&u.made[0], "plain\\top.txt")) == "top");
    let near = time(&join(&u.made[0], "plain\\top.txt")).duration_since(time(&join(&plain, "top.txt"))).map_or_else(|e| e.duration(), |d| d);
    check!(near.as_secs() <= 2 && marked(&join(&plain, "top.txt")).is_empty());
    // A single packed file, and a tar inside of one: the folder has the plain name.
    let gz = join(&f, "prices.csv.gz");
    let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
    std::io::Write::write_all(&mut packer, "coffee;12\n".repeat(500).as_bytes()).unwrap();
    std::fs::write(&gz, packer.finish().unwrap()).unwrap();
    let u = job(Kind::Unpack, &[&gz], "", &[]);
    println!("gz: {:?} {}", u.made, u.note);
    check!(!u.stopped && u.made == [join(&f, "prices.csv")] && read(&join(&u.made[0], "prices.csv")) == "coffee;12\n".repeat(500));
    let tgz = join(&f, "shop.tar.gz");
    check!(tar(&["-czf", &tgz, "-C", &f, "plain"]));
    let u = job(Kind::Unpack, &[&tgz], "", &[]);
    println!("tar.gz: {:?} {}", u.made, u.note);
    check!(u.made == [join(&f, "shop")] && read(&join(&u.made[0], "plain\\top.txt")) == "top");
    // A damaged one between two good ones: those come out all the same.
    let u = job(Kind::Unpack, &[&not, &web], "", &[]);
    check!(u.made.len() == 1 && u.stopped && u.note.starts_with("not one.zip: this is not a ZIP"));
    // A file nobody may read right now is named, and there is no ZIP that silently misses it.
    let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 0).open(join(&plain, "top.txt")).unwrap();
    let d = job(Kind::Pack, &[&plain], "", &[".zip"]);
    drop(held);
    println!("held: {}", d.note);
    check!(d.stopped && d.made.is_empty() && d.note.contains("top.txt") && !d.note.contains("os error"));
    check!(archive::clean("10:30 menu?.txt") == Some("10_30 menu_.txt".into()));
    locked(&join(&f, "locked"));
}

/// Archives locked with a password, each made by the program it comes from: the lock is seen, a wrong password is
/// refused and forgotten, the right one opens it.
fn locked(f: &str) {
    use kept::archive;
    make(f);
    let all: [(&str, &str, bool, &[u8]); 6] = [
        ("old.zip", "dune26", false, include_bytes!("locked/old.zip")),
        ("new.zip", "dune26", false, include_bytes!("locked/new.zip")),
        ("data.rar", "dune26", false, include_bytes!("locked/data.rar")),
        ("names.rar", "كلمة1", true, include_bytes!("locked/names.rar")),
        ("data.7z", "dune26", false, include_bytes!("locked/data.7z")),
        ("names.7z", "كلمة1", true, include_bytes!("locked/names.7z")),
    ];
    for (name, word, hidden, bytes) in all {
        println!("locked: {name}");
        let path = join(f, name);
        std::fs::write(&path, bytes).unwrap();
        check!(archive::opens(&path) && archive::needs_word(&path));
        // The names are readable without the password, unless they are locked too.
        check!(archive::list(&path, "Coffee").map_or_else(|e| hidden && e.kind() == std::io::ErrorKind::PermissionDenied, |l| !hidden && l.len() == 2));
        let u = job(Kind::Unpack, &[&path], "", &[]);
        check!(u.locked.as_deref() == Some(&path[..]) && u.made.is_empty());
        check!(!archive::try_word(&path, "wrong") && archive::needs_word(&path));
        check!(archive::try_word(&path, word) && !archive::needs_word(&path));
        check!(archive::list(&path, "Coffee").is_ok_and(|l| l.len() == 2 && l.iter().any(|i| i.name == "ملف.txt" && i.size == 3)));
        let u = job(Kind::Unpack, &[&path], "", &[]);
        println!("  {:?} {}", u.made, u.note);
        check!(u.locked.is_none() && u.made.len() == 1 && read(&join(&u.made[0], "Coffee\\ملف.txt")) == "one" && read(&join(&u.made[0], "Coffee\\menu.txt")).len() == 7600);
        let out = join(f, &format!("out of {name}"));
        make(&out);
        let made = archive::take(&path, &["Coffee/menu.txt".to_string()], &out, || true);
        check!(made.is_ok_and(|m| m.len() == 1 && read(&m[0]).starts_with("DUNE filter")));
    }
}

fn sizes(root: &str) {
    let f = join(root, "sizes");
    make(&f);
    make(&join(&f, "in"));
    make(&join(&f, "in\\deeper"));
    write(&join(&f, "a.txt"), &"a".repeat(1000));
    write(&join(&f, "in\\b.txt"), &"b".repeat(2000));
    write(&join(&f, "in\\deeper\\ج.txt"), &"c".repeat(4000));
    let going = Arc::new(AtomicBool::new(false));
    check!(folder_size(&f, &mut Vec::new(), &going) == Some(7000) && folder_size(&join(&f, "in"), &mut Vec::new(), &going) == Some(6000));
    check!(folder_size(&join(&f, "in\\deeper\\nothing"), &mut Vec::new(), &going) == Some(0));
    check!(folder_size(&f, &mut Vec::new(), &Arc::new(AtomicBool::new(true))).is_none());
    // The same bytes twice, also under another name and deeper down. The same size alone is not enough.
    write(&join(&f, "in\\copy of a.txt"), &"a".repeat(1000));
    write(&join(&f, "in\\same size.txt"), &"z".repeat(1000));
    write(&join(&f, "big one.bin"), &"0123456789".repeat(20000));
    write(&join(&f, "in\\deeper\\big two.bin"), &"0123456789".repeat(20000));
    write(&join(&f, "big other.bin"), &("0123456789".repeat(19999) + "012345678X"));
    let found = duplicates(&f, false, &going);
    check!(found == [vec![join(&f, "big one.bin"), join(&f, "in\\deeper\\big two.bin")], vec![join(&f, "a.txt"), join(&f, "in\\copy of a.txt")]]);
    // Two folders side by side: one file only here, one only there, one changed, one the same in both.
    let (one, two) = (join(&f, "one"), join(&f, "two"));
    for side in [&one, &two] {
        make(side);
        make(&join(side, "sub"));
        write(&join(side, "same.txt"), "the same");
        write(&join(side, "sub\\مشترك.txt"), "shared");
    }
    write(&join(&one, "only here.txt"), "1");
    write(&join(&two, "sub\\only there.txt"), "2");
    write(&join(&one, "changed.txt"), "short");
    write(&join(&two, "changed.txt"), "much longer");
    let mut found = differences(&one, &two, false, &going);
    found.sort();
    let mut wanted = vec![join(&one, "changed.txt"), join(&one, "only here.txt"), join(&two, "changed.txt"), join(&two, "sub\\only there.txt")];
    wanted.sort();
    check!(found == wanted);
    check!(differences(&one, &one, false, &going).is_empty());
}

fn sounds(root: &str) {
    let f = join(root, "sound");
    make(&f);
    // One second of a tone, as a WAV file.
    let (rate, channels) = (44100u32, 2u16);
    let mut wav = Vec::new();
    let data = rate * channels as u32 * 2;
    wav.extend(b"RIFF");
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(channels.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * channels as u32 * 2).to_le_bytes());
    wav.extend((channels * 2).to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data.to_le_bytes());
    for i in 0..rate {
        let v = ((i as f32 * 440. * 6.2832 / rate as f32).sin() * 12000.) as i16;
        wav.extend(v.to_le_bytes());
        wav.extend(v.to_le_bytes());
    }
    let tone = join(&f, "نغمة tone.wav");
    std::fs::write(long(&tone).to_string_lossy(), &wav).unwrap();
    let size = |p: &str| std::fs::metadata(long(p).to_string_lossy()).map(|m| m.len()).unwrap_or(0);
    let d = job(Kind::Sound, &[&tone], "", &[]);
    let made = join(&f, "نغمة tone.m4a");
    println!("sound: {:?} {} {} bytes", d.made, d.note, size(&made));
    check!(d.made == [made.clone()] && !d.stopped && size(&made) > 2000 && size(&made) < 60000);
    let head = std::fs::read(long(&made).to_string_lossy()).unwrap_or_default();
    check!(head.len() > 12 && &head[4..8] == b"ftyp");
    // From a file that holds this kind of sound already, it is moved over as it is.
    let d2 = job(Kind::Sound, &[&made], "", &[]);
    let again = join(&f, "نغمة tone (2).m4a");
    println!("sound again: {:?} {} {} bytes", d2.made, d2.note, size(&again));
    check!(d2.made == [again.clone()] && size(&again) > 2000);
    let not = join(&f, "not a video.mp4");
    write(&not, "only text");
    let d3 = job(Kind::Sound, &[&not], "", &[]);
    check!(d3.made.is_empty() && d3.stopped && d3.note.contains("not a video.mp4") && !exists(&join(&f, "not a video.m4a")));
    back_all(&[&d2, &d]);
    check!(!exists(&made) && !exists(&again) && exists(&tone));
}
fn back_all(done: &[&Done]) {
    done.iter().for_each(|d| _ = back(d));
}

fn work(root: &str) {
    let (a, b, c) = (join(root, "a"), join(root, "b"), join(root, "c"));
    [&a, &b, &c].iter().for_each(|f| make(f));
    let file = join(&a, "one.txt");
    let there = join(&b, "one.txt");
    write(&file, "one");

    let d = job(Kind::Copy, &[&file], &b, &[]);
    check!(d.result.is_ok() && read(&there) == "one" && read(&file) == "one" && d.made.len() == 1 && d.undo.len() == 1);
    back(&d);
    check!(!exists(&there) && read(&file) == "one");

    let d = job(Kind::Copy, &[&file], &a, &[]); // next to itself
    check!(d.made.len() == 1 && d.made[0] != file && read(&d.made[0]) == "one");
    back(&d);
    check!(read(&file) == "one" && !exists(&d.made[0]));

    let d = job(Kind::Move, &[&file], &b, &[]);
    check!(!exists(&file) && read(&there) == "one");
    back(&d);
    check!(read(&file) == "one" && !exists(&there));

    let d = job(Kind::Rename, &[&file], "", &["two.txt"]);
    check!(!exists(&file) && read(&join(&a, "two.txt")) == "one");
    back(&d);
    check!(read(&file) == "one" && !exists(&join(&a, "two.txt")));
    let d = job(Kind::Rename, &[&file], "", &["ONE.txt"]); // only the capitals
    let mut items = Vec::new();
    read_folder(&a, false, &mut items);
    check!(items.len() == 1 && items[0].name == "ONE.txt" && d.undo.len() == 1);
    back(&d);

    let d = job(Kind::Recycle, &[&file], "", &[]);
    check!(!exists(&file) && d.undo.len() == 1 && matches!(d.undo[0], Step::Restore { .. }));
    back(&d);
    check!(read(&file) == "one");

    let full = join(&a, "folder");
    make(&full);
    write(&join(&full, "inside.txt"), "inside");
    let d = job(Kind::Recycle, &[&full, &file], "", &[]);
    check!(!exists(&full) && !exists(&file) && d.undo.len() == 2);
    back(&d);
    check!(read(&join(&full, "inside.txt")) == "inside" && read(&file) == "one");

    // The Recycle Bin as Kept shows it: what was deleted is found there with its place and size, comes back from
    // there, and can be deleted for good.
    use kept::bin;
    let arabic = join(&a, "محذوف.txt");
    write(&arabic, "to the bin");
    job(Kind::Recycle, &[&full, &arabic], "", &[]);
    let gone = bin::find(&[(arabic.clone(), 0), (full.clone(), 0)]);
    check!(gone.len() == 2 && same_path(&gone[0].from, &arabic) && gone[0].size == 10 && !gone[0].folder && gone[0].deleted > 0 && gone[1].folder);
    check!(bin::list().iter().any(|g| same_path(&g.from, &arabic)) && bin::is(bin::BIN) && !bin::is(&a));
    write(&arabic, "a newer one"); // its place is taken by now: the restored one gets a number
    let back_at = bin::restore(&gone).unwrap();
    check!(back_at.len() == 2 && read(&back_at[0]) == "to the bin" && back_at[0] != arabic && read(&arabic) == "a newer one" && read(&join(&full, "inside.txt")) == "inside");
    check!(bin::find(&[(arabic.clone(), 0), (full.clone(), 0)]).is_empty());
    job(Kind::Recycle, &[&full, &back_at[0]], "", &[]);
    let gone = bin::find(&[(back_at[0].clone(), 0), (full.clone(), 0)]);
    let kept_at: Vec<String> = gone.iter().map(|g| g.kept.clone()).collect();
    check!(gone.len() == 2 && bin::destroy(&gone).is_ok() && !kept_at.iter().any(|k| exists(k)) && bin::find(&[(full.clone(), 0)]).is_empty() && !exists(&full));
    // Two files of the same name and place in the bin: the time each was deleted tells them apart.
    let twice = join(&a, "twice.txt");
    write(&twice, "older");
    job(Kind::Recycle, &[&twice], "", &[]);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    write(&twice, "the newer one");
    job(Kind::Recycle, &[&twice], "", &[]);
    let both: Vec<bin::Gone> = bin::list().into_iter().filter(|g| same_path(&g.from, &twice)).collect();
    println!("twice in the bin: {:?}", both.iter().map(|g| (g.deleted, g.size)).collect::<Vec<_>>());
    check!(both.len() == 2 && both[0].deleted > both[1].deleted && both[0].size == 13 && both[1].size == 5);
    let older = bin::find(&[(twice.clone(), both[1].deleted)]);
    check!(older.len() == 1 && older[0].size == 5 && bin::destroy(&older).is_ok());
    let left: Vec<bin::Gone> = bin::list().into_iter().filter(|g| same_path(&g.from, &twice)).collect();
    check!(left.len() == 1 && left[0].size == 13 && bin::restore(&left).is_ok_and(|b| b.len() == 1 && read(&b[0]) == "the newer one"));
    make(&full);
    write(&join(&full, "inside.txt"), "inside");

    let d = job(Kind::NewFolder, &[], &b, &["New folder"]);
    let e = job(Kind::NewFolder, &[], &b, &["New folder"]);
    check!(exists(&join(&b, "New folder")) && e.made.len() == 1 && e.made[0] != join(&b, "New folder"));
    back(&e);
    back(&d);
    check!(!exists(&join(&b, "New folder")) && !exists(&e.made[0]));
    // An empty text file is made the same way, and a second one gets a name of its own.
    let n = job(Kind::NewFolder, &[], &b, &["New text file.txt", "file"]);
    let n2 = job(Kind::NewFolder, &[], &b, &["New text file.txt", "file"]);
    println!("new files: {:?} {:?}", n.made, n2.made);
    check!(n.made == [join(&b, "New text file.txt")] && !is_folder(&n.made[0]) && read(&n.made[0]).is_empty() && n2.made.len() == 1 && n2.made[0] != n.made[0]);
    back(&n2);
    back(&n);
    check!(!exists(&join(&b, "New text file.txt")));

    // Copying into a folder that is there already: undoing must not take the older files away.
    let older = join(&b, "folder");
    make(&older);
    write(&join(&older, "older.txt"), "older");
    let d = job(Kind::Copy, &[&full], &b, &[]);
    check!(read(&join(&older, "inside.txt")) == "inside" && read(&join(&older, "older.txt")) == "older" && d.undo.is_empty());
    let d = job(Kind::Move, &[&full], &b, &[]);
    check!(d.undo.is_empty() && read(&join(&older, "older.txt")) == "older");

    // A folder with files inside counts as one thing to undo.
    make(&full);
    write(&join(&full, "x.txt"), "x");
    let d = job(Kind::Copy, &[&full], &c, &[]);
    check!(d.undo.len() == 1);
    back(&d);
    check!(!exists(&join(&c, "folder")) && read(&join(&full, "x.txt")) == "x");

    // Many files go the fast way.
    let many = join(&a, "many");
    make(&many);
    make(&join(&many, "صور"));
    make(&join(&many, "empty"));
    (0..200).for_each(|i| write(&join(&many, &format!("{}{i}.txt", if i % 2 == 0 { "صور\\" } else { "" })), &i.to_string()));
    let d = job(Kind::Copy, &[&many, &file], &c, &[]);
    let there = join(&c, "many");
    check!(d.result.is_ok() && !d.stopped && d.made.len() == 2 && d.undo.len() == 2);
    check!(read(&join(&there, "صور\\198.txt")) == "198" && read(&join(&there, "199.txt")) == "199" && is_folder(&join(&there, "empty")));
    let d2 = job(Kind::Copy, &[&many], &c, &[]); // there already: Windows merges, and nothing is offered to undo
    check!(d2.undo.is_empty() && read(&join(&there, "199.txt")) == "199");
    back(&d);
    check!(!exists(&there) && !exists(&join(&c, "one.txt")) && read(&join(&many, "199.txt")) == "199" && read(&file) == "one");
    check!(kept::copy::fast(&Job { kind: Kind::Copy, paths: vec![many.clone()], folder: many.clone(), ..Default::default() }, None).is_none()); // into itself

    let d = job(Kind::Destroy, &[&file], "", &[]);
    check!(!exists(&file) && d.undo.is_empty());
    let d = job(Kind::Copy, &[&file], &b, &[]); // gone
    check!(d.result.is_err() && d.stopped);
}

/// The way it is done with Kept's own window. Nobody is asked here: a question counts as closed.
fn ours(kind: Kind, paths: &[&str], folder: &str, names: &[&str], undo: &[Step]) -> Done {
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
    let ticket = Arc::new(kept::panel::begin("test".into()));
    kept::work::run_with(Job { kind, paths: own(paths), folder: folder.into(), names: own(names), undo: undo.to_vec(), ..Default::default() }, &ticket)
}

fn own_work(root: &str) {
    let undone = |d: &Done| ours(Kind::Undo, &[], "", &[], &d.undo);
    let f = join(root, "own work");
    make(&f);
    let at = |name: &str| join(&f, name);
    // Names that go round: each file keeps its own words, nothing is asked, and Ctrl+Z turns them back.
    for n in 1..=3 {
        write(&at(&format!("Poster {n}.txt")), &n.to_string());
    }
    let all = [at("Poster 1.txt"), at("Poster 2.txt"), at("Poster 3.txt")];
    let paths: Vec<&str> = all.iter().map(String::as_str).collect();
    let told = || all.iter().map(|p| read(p)).collect::<Vec<_>>().join(",");
    let d = ours(Kind::Rename, &paths, "", &["Poster 2.txt", "Poster 3.txt", "Poster 1.txt"], &[]);
    println!("round: {} {:?} {:?}", told(), d.stopped, d.result);
    check!(!d.stopped && told() == "3,1,2" && d.made == [all[1].clone(), all[2].clone(), all[0].clone()] && d.undo.len() == 3);
    let u = undone(&d);
    println!("and back: {} {:?} {:?}", told(), u.stopped, u.result);
    check!(!u.stopped && told() == "1,2,3");
    // One of them cannot be renamed: all keep their names.
    let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 0).open(&all[2]).unwrap();
    let d = ours(Kind::Rename, &paths, "", &["Poster 2.txt", "Poster 3.txt", "Poster 1.txt"], &[]);
    drop(held);
    println!("held: {} {:?} {:?}", told(), d.stopped, d.result);
    check!(d.stopped && d.result.is_err() && told() == "1,2,3" && std::fs::read_dir(&f).unwrap().count() == 3);
    // Somebody else's file in the way stays, and the new one gets a number.
    write(&at("Poster 4.txt"), "other");
    let d = ours(Kind::Rename, &paths, "", &["Poster 2.txt", "Poster 3.txt", "Poster 4.txt"], &[]);
    println!("in the way: {:?}", d.made);
    check!(read(&at("Poster 4.txt")) == "other" && read(&all[1]) == "1" && read(&all[2]) == "2" && d.made.len() == 3 && read(&d.made[2]) == "3" && !exists(&all[0]));
    undone(&d);
    check!(told() == "1,2,3" && read(&at("Poster 4.txt")) == "other");

    // A folder that goes into one of the same name: Ctrl+Z takes out what came, and leaves what was there.
    let (from, to) = (at("from"), at("to"));
    let fill = || {
        [&from, &to, &join(&from, "Menu"), &join(&to, "Menu"), &join(&from, "Menu\\Prints")].iter().for_each(|p| make(p));
        write(&join(&from, "Menu\\new.txt"), "new");
        write(&join(&from, "Menu\\Prints\\card.txt"), "card");
        write(&join(&to, "Menu\\old.txt"), "old");
    };
    fill();
    let menu = join(&from, "Menu");
    let d = ours(Kind::Copy, &[&menu], &to, &[], &[]);
    check!(read(&join(&to, "Menu\\new.txt")) == "new" && read(&join(&to, "Menu\\Prints\\card.txt")) == "card" && d.made == [join(&to, "Menu")]);
    println!("copied into: {:?}", d.undo);
    undone(&d);
    check!(!exists(&join(&to, "Menu\\new.txt")) && !exists(&join(&to, "Menu\\Prints")) && read(&join(&to, "Menu\\old.txt")) == "old" && read(&join(&menu, "new.txt")) == "new");
    let d = ours(Kind::Move, &[&menu], &to, &[], &[]);
    check!(read(&join(&to, "Menu\\new.txt")) == "new" && read(&join(&to, "Menu\\Prints\\card.txt")) == "card" && !exists(&menu));
    let u = undone(&d);
    println!("moved back: {:?} {:?}", u.stopped, u.made);
    check!(!u.stopped && read(&join(&menu, "new.txt")) == "new" && read(&join(&menu, "Prints\\card.txt")) == "card" && read(&join(&to, "Menu\\old.txt")) == "old" && !exists(&join(&to, "Menu\\new.txt")));

    // A name from a Mac or Linux with a dot at its end: the file without the dot is another one and stays as it is.
    let (dotted, plain) = (at("Plan."), at("Plan"));
    std::fs::write(format!("\\\\?\\{dotted}"), "dotted").unwrap();
    write(&plain, "plain");
    check!(read(&dotted) == "dotted" && read(&plain) == "plain");
    let d = ours(Kind::Recycle, &[&dotted], "", &[], &[]);
    println!("dotted: {:?} {:?} {}", d.stopped, d.made, read(&plain));
    check!(d.stopped && read(&plain) == "plain" && read(&dotted) == "dotted");
    let d = ours(Kind::Rename, &[&dotted], "", &["Plan 2"], &[]);
    check!(!d.stopped && read(&at("Plan 2")) == "dotted" && read(&plain) == "plain" && !exists(&dotted));

    // A path too long for Windows' own parts can still get a shorter name.
    let mut deep = f.clone();
    while deep.len() < 250 {
        deep = join(&deep, "a folder with a rather long name");
        make(&deep);
    }
    let far = join(&deep, "a file that lies very deep.txt");
    write(&far, "deep");
    let d = ours(Kind::Rename, &[&far], "", &["short.txt"], &[]);
    println!("deep: {} letters, {:?} {:?}", far.len(), d.stopped, d.result);
    check!(!d.stopped && read(&join(&deep, "short.txt")) == "deep" && !exists(&far));

    // Only for reading: goes for good too.
    let locked = at("locked.txt");
    write(&locked, "x");
    let mut marks = std::fs::metadata(&locked).unwrap().permissions();
    marks.set_readonly(true);
    std::fs::set_permissions(&locked, marks).unwrap();
    check!(kept::base::erase(&locked).is_ok() && !exists(&locked) && kept::base::erase(&locked).is_err());

    // Colours, pins and spots when two swap their names.
    let mut s = Settings::load();
    s.colors = [(key(&from), 1), (key(&to), 2)].into();
    s.pins = vec![from.clone(), join(&to, "Menu")];
    check!(s.carry_all(&[(from.clone(), to.clone()), (to.clone(), from.clone())]) && s.colors[&key(&to)] == 1 && s.colors[&key(&from)] == 2 && s.pins == [to.clone(), join(&from, "Menu")]);
    kept::spots::set(&f, &[("from".into(), (10., 20.)), ("to".into(), (30., 40.))]);
    kept::spots::set(&from, &[("Menu".into(), (5., 6.))]);
    kept::spots::carry(&[(from.clone(), to.clone()), (to.clone(), from.clone())]);
    check!(kept::spots::get(&f, "to") == Some((10., 20.)) && kept::spots::get(&f, "from") == Some((30., 40.)) && kept::spots::get(&to, "Menu") == Some((5., 6.)) && kept::spots::get(&from, "Menu").is_none());
    check!(kept::jobs::why_not("CON.txt") != kept::jobs::why_not("a?b"));
}

const LISTED: u32 = WM_APP + 1;
const CHANGED: u32 = WM_APP + 2;

extern "system" fn ear(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        LISTED => HEARD.with_borrow_mut(|heard| heard.push(*unsafe { take::<Listing>(l) })),
        CHANGED => CHANGES.set(CHANGES.get() + 1),
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

fn pump(seconds: u64, until: impl Fn() -> bool) -> bool {
    let end = ticks() + seconds * 1000;
    while !until() && ticks() < end {
        let mut m = MSG::default();
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    until()
}

fn listener() -> Win {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(ear), hInstance: instance, lpszClassName: w!("KeptTestEar"), ..Default::default() });
        Win::of(CreateWindowExW(Default::default(), w!("KeptTestEar"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance), None).unwrap())
    }
}

fn search(ear: Win, serial: u32, path: &str, query: &str) -> Vec<Item> {
    HEARD.with_borrow_mut(|h| h.clear());
    search_in_background(ear, LISTED, 1, serial, path.into(), query.into(), false, Arc::new(AtomicBool::new(false)));
    check(pump(20, || HEARD.with_borrow(|h| h.last().is_some_and(|l| l.done))), "the search ends", line!());
    let mut all = Vec::new();
    for mut l in HEARD.take() {
        check(l.serial == serial && l.search, "the answer belongs to the question", line!());
        if !l.more {
            all.clear();
        }
        all.append(&mut l.items);
    }
    all
}

fn background(root: &str) {
    let sizes: Vec<String> = [0, 1, 2, 3, 10, 11, 99, 100, 103, 1023].map(kept::base::arabic_bytes).into();
    check!(sizes == ["0 بايت", "بايت واحد", "بايتان", "3 بايتات", "10 بايتات", "11 بايتًا", "99 بايتًا", "100 بايت", "103 بايتات", "1023 بايتًا"]);
    let ear = listener();
    let f = join(root, "search");
    for below in ["", "\\Clients", "\\Clients\\Logo"] {
        make(&format!("{f}{below}"));
    }
    write(&join(&f, "Clients\\Logo\\poster final.txt"), "x");
    write(&join(&f, "poster.txt"), "x");
    let all = search(ear, 7, &f, "poster");
    check!(all.len() == 2 && all[0].name == "poster.txt" && all[1].place == "Clients\\Logo");

    let mut watcher = Watcher::default();
    watcher.start(ear, CHANGED, 3, &f);
    std::thread::sleep(std::time::Duration::from_millis(200));
    write(&join(&f, "new.txt"), "x");
    check!(pump(5, || CHANGES.get() > 0));
    watcher.stop();

    // The list of the whole PC, and that it notices what is new and what is gone.
    let odd = format!("quixotic {} شعار", std::process::id());
    write(&join(&f, &format!("{odd}.txt")), "x");
    unsafe { std::env::set_var("KEPT_DISKS", root) }
    index::switch(true);
    let started = ticks();
    let ready = pump(20, || index::state().1);
    println!("{} names in {} ms", index::state().0, ticks() - started);
    check!(ready && index::state().0 > 10);
    let seek = |query: &str, under: &str| index::find(&words(query), under, 100);
    check!(seek(&odd, "") == [join(&f, &format!("{odd}.txt"))]);
    check!(seek("poster", &f).len() == 2 && seek("poster", &join(&f, "Clients")).len() == 1);
    let all = search(ear, 8, "", &odd);
    check!(all.len() == 1 && join(&all[0].place, &all[0].name) == join(&f, &format!("{odd}.txt")));
    let all = search(ear, 9, &f, "poster");
    check!(all.len() == 2 && all.iter().any(|i| i.place == "Clients\\Logo") && all.iter().any(|i| i.place.is_empty()));
    write(&join(&f, "zebrafish 77.txt"), "x");
    check!(pump(15, || !seek("zebrafish 77", "").is_empty()));
    _ = std::fs::rename(join(&f, "Clients"), join(&f, "Customers"));
    check!(pump(15, || seek("poster final", "") == [join(&f, "Customers\\Logo\\poster final.txt")]));
    _ = std::fs::remove_file(join(&f, "zebrafish 77.txt"));
    check!(pump(15, || seek("zebrafish 77", "").is_empty()));
    // Hundreds of numbered files that fit equally well: the first sixty are 1 to 60, and the long answer goes on from there.
    let cups = join(&f, "cups");
    make(&cups);
    (1..=600).rev().for_each(|i| write(&join(&cups, &format!("Dune cup {i}.txt")), "x"));
    check!(pump(20, || index::find(&words("dune cup"), &f, 1000).len() == 600));
    let counted = |found: Vec<String>, many: usize| found.len() == many && found.iter().enumerate().all(|(i, p)| p.ends_with(&format!("cup {}.txt", i + 1)));
    check!(counted(index::find(&words("dune cup"), &f, 60), 60) && counted(index::find(&words("dune cup"), "", 60), 60));
    let all = search(ear, 10, &f, "dune cup");
    check!(all.len() == 600 && all.iter().enumerate().all(|(i, a)| a.name.ends_with(&format!("cup {}.txt", i + 1))));
    // Nothing found on the whole PC: what was found before does not stay.
    HEARD.with_borrow_mut(|h| h.clear());
    search_in_background(ear, LISTED, 1, 11, String::new(), "no such cup anywhere".into(), false, Arc::new(AtomicBool::new(false)));
    check!(pump(20, || HEARD.with_borrow(|h| h.last().is_some_and(|l| l.done && !l.more && l.items.is_empty()))));
    index::finish();
    check!(exists(&join(&kept::settings::folder(), "names.bin")));
    index::switch(false);

    check!(std::fs::remove_dir(join(&f, "Customers\\Logo")).is_err()); // not empty
    check!(job(Kind::Destroy, &[&f], "", &[]).result.is_ok() && !exists(&f)); // nothing holds on to it

    let g = join(root, "clip");
    make(&g);
    let file = join(&g, "ا.txt");
    write(&file, "x");
    check!(shell::put_files(std::slice::from_ref(&file), true));
    let held = shell::clipboard_files();
    check!(held.is_some_and(|(_, paths, cut)| paths == [file] && cut));
    check!(shell::clipboard_is_ours() && shell::clipboard_has_files());
    check!(shell::put_text("text") && shell::clipboard_text() == "text" && !shell::clipboard_is_ours());
}

/// Prints times in milliseconds. The best of a few, as other programs run too.
fn speed(folder: &str) {
    let best = |n: usize, work: &mut dyn FnMut()| {
        (0..n)
            .map(|_| {
                let t = std::time::Instant::now();
                work();
                t.elapsed().as_secs_f64() * 1000.
            })
            .fold(f64::MAX, f64::min)
    };
    let mut count = 0;
    let time = best(5, &mut || {
        let mut items = Vec::new();
        read_folder(folder, false, &mut items);
        sort_items(&mut items, Sort::Name, false);
        count = items.len();
    });
    println!("read and sort {count} files: {time:.0} ms");
    let small = join(parent(folder), "many small");
    make(&small);
    (0..10000).for_each(|i| write(&join(&small, &format!("{i}.txt")), &"x".repeat(4000)));
    for round in 0..3 {
        for fast in [true, false] {
            let to = join(parent(folder), &format!("to {round} {fast}"));
            make(&to);
            let t = std::time::Instant::now();
            if fast {
                job(Kind::Copy, &[&small], &to, &[]);
            } else {
                jobs::run_with_windows(Job { kind: Kind::Copy, paths: vec![small.clone()], folder: to.clone(), quiet: true, ..Default::default() });
            }
            println!("copy 10,000 small files, {}: {:.1} s, {} arrived", if fast { "Kept" } else { "Windows" }, t.elapsed().as_secs_f64(), std::fs::read_dir(join(&to, "many small")).map_or(0, |d| d.count()));
        }
    }
    let started = std::time::Instant::now();
    index::switch(true);
    while !index::state().1 && started.elapsed().as_secs() < 240 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    println!("list the whole PC: {} names in {:.1} s", index::state().0, started.elapsed().as_secs_f64());
    for query in ["notepad", "file 9999", "*.dll", "a"] {
        let mut found = 0;
        let time = best(5, &mut || found = index::find(&words(query), "", 3000).len());
        println!("search the whole PC for \"{query}\": {time:.1} ms, {found} shown");
    }
    index::switch(false);
}

/// Packing 22 files of about 1 GB together, as Bashar did: how long with one core and with all, and that nothing is lost.
fn packing_speed(root: &str) {
    let f = join(root, "packing");
    make(&f);
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let words: Vec<String> = (0..4000).map(|i| format!("layer{} ", i * 7919 % 100_003)).collect();
    let mut paths = Vec::new();
    for i in 0..22 {
        // Half like a design file (text that repeats, as layers and settings do), half like pixels that barely pack.
        let mut data = Vec::with_capacity(46 << 20);
        while data.len() < 45 << 20 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            if seed % 4 < 2 {
                data.extend(words[(seed >> 8) as usize % words.len()].as_bytes());
            } else {
                data.extend(((seed >> 16) & 0x0F0F_0F0F_0F0F_0F0F).to_le_bytes());
            }
        }
        let path = join(&f, &format!("ملف {i}.psd"));
        std::fs::write(&path, &data).unwrap();
        paths.push(path);
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let size = |p: &str| std::fs::metadata(p).map_or(0, |m| m.len()) >> 20;
    let timed = |name: &str, work: &dyn Fn(&str) -> std::io::Result<()>| {
        let to = join(&f, name);
        let start = std::time::Instant::now();
        let done = work(&to);
        let took = start.elapsed().as_secs_f64();
        println!("PACKING {name}: {took:.1} s, {} MB, {}", size(&to), if done.is_ok() { "fine" } else { "FAILED" });
        (to, took, done.is_ok())
    };
    println!("PACKING 22 files, {} MB together, {cores} cores", paths.iter().map(|p| size(p)).sum::<u64>());
    let (_, one, ok) = timed("one.zip", &|to| kept::archive::zip_with(&paths, to, 1, || true));
    check!(ok);
    let (zip, all, ok) = timed("all.zip", &|to| kept::archive::zip(&paths, to, || true));
    check!(ok && (cores < 2 || all < one));
    // What comes out again is the same, byte for byte, by Kept and by Windows' own tar.
    let out = join(&f, "out");
    check!(kept::archive::unzip(&zip, &out, || true).is_ok());
    check!(paths.iter().enumerate().all(|(i, p)| std::fs::read(p).unwrap() == std::fs::read(join(&out, &format!("ملف {i}.psd"))).unwrap()));
    // And Windows' own reader unpacks every file of it in full.
    let script = "Add-Type -AssemblyName System.IO.Compression.FileSystem; $z = [IO.Compression.ZipFile]::OpenRead($env:KEPT_ZIP); $n = 0; $all = 0; foreach ($e in $z.Entries) { $s = $e.Open(); $m = New-Object IO.MemoryStream; $s.CopyTo($m); $all += $m.Length; $n++; $s.Close() }; \"$n $all\"";
    let told = std::process::Command::new("powershell").args(["-NoProfile", "-Command", script]).env("KEPT_ZIP", &zip).output().map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    println!("PACKING Windows unpacks: {told}");
    let whole: u64 = paths.iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum();
    check!(told == format!("22 {whole}"));
    _ = std::fs::remove_dir_all(&out);
    let few: Vec<String> = paths[..3].to_vec();
    let (_, one7, ok) = timed("one.7z", &|to| kept::archive::seven_with(&few, to, 1, || true));
    check!(ok);
    let (seven, all7, ok) = timed("all.7z", &|to| kept::archive::seven(&few, to, || true));
    check!(ok && (cores < 2 || all7 < one7));
    check!(kept::archive::unpack(&seven, &out, || true).is_ok() && std::fs::read(&few[2]).unwrap() == std::fs::read(join(&out, "ملف 2.psd")).unwrap());
    _ = std::fs::remove_dir_all(&f);
}

fn heard(file: &str, class: &str) {
    use windows::Win32::Foundation::*;
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    static TO: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
    TO.set((file.to_string(), class.to_string())).unwrap();
    extern "system" fn hear(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, when: u32) {
        let (file, class) = TO.get().unwrap();
        unsafe {
            let mut name = [0u16; 64];
            let n = GetClassNameW(h, &mut name) as usize;
            // What happens to a window that is gone again has no kind any more.
            if object != 0 || &String::from_utf16_lossy(&name[..n]) != class {
                return;
            }
            let mut process = 0;
            GetWindowThreadProcessId(h, Some(&mut process));
            use std::io::Write;
            if let Ok(mut to) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
                _ = writeln!(to, "{when} heard {} event {event:#x} {:?} of {process} shown {} parent {:?}", ticks(), h.0, IsWindowVisible(h).as_bool(), GetAncestor(h, GA_PARENT).0);
            }
        }
    }
    unsafe {
        SetWinEventHook(1, 0x80FF, None, Some(hear), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
}

fn seen(file: &str, class: &str) {
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Dwm::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    extern "system" fn each(h: HWND, all: LPARAM) -> BOOL {
        unsafe { (*(all.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut known = std::collections::HashMap::<isize, (std::time::Instant, bool, f32)>::new();
    let begun = std::time::Instant::now();
    let mut said = String::from("looking\n");
    std::fs::write(file, &said).unwrap();
    loop {
        let mut all: Vec<HWND> = Vec::new();
        unsafe { _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
        let before = said.len();
        for h in all {
            unsafe {
                let mut name = [0u16; 64];
                let n = GetClassNameW(h, &mut name) as usize;
                if String::from_utf16_lossy(&name[..n]) != class {
                    continue;
                }
                let (mut r, mut alpha, mut how, mut cloaked) = (RECT::default(), 255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0), 0u32);
                _ = GetWindowRect(h, &mut r);
                if GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize != 0 {
                    _ = GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut how));
                }
                _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
                let there = IsWindowVisible(h).as_bool() && r.left > -20000 && r.right > r.left && alpha != 0 && cloaked == 0;
                let now = std::time::Instant::now();
                let one = known.entry(h.0 as isize).or_insert((now, false, 0.));
                if there != one.1 {
                    if !there {
                        one.2 += now.duration_since(one.0).as_secs_f32() * 1000.;
                    }
                    said += &format!("{} {:?} {} {}x{} seen {:.1} ms so far\n", begun.elapsed().as_millis(), h.0, if there { "SHOWS" } else { "gone" }, r.right - r.left, r.bottom - r.top, one.2);
                    *one = (now, there, one.2);
                }
            }
        }
        if said.len() != before {
            std::fs::write(file, &said).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// A Save window with a tick box, two round buttons, a field and a list of its own. What comes back is what the
/// program would save with: read at the moment Save is pressed, as programs do, and once more afterwards.
/// `beside`: the folder of the file being saved, as a program gives it to its Save window.
fn asks(beside: Option<&str>) -> String {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    static AT_SAVE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    fn answers(dialog: &IFileDialog) -> Result<String> {
        unsafe {
            let own: IFileDialogCustomize = dialog.cast()?;
            let field = PWSTR(own.GetEditBoxText(103)?).to_string()?;
            Ok(format!("tick={} round={} field={field} list={}", own.GetCheckButtonState(101)?.as_bool(), own.GetSelectedControlItem(102)?, own.GetSelectedControlItem(104)?))
        }
    }
    #[implement(IFileDialogEvents)]
    struct Hears;
    impl IFileDialogEvents_Impl for Hears_Impl {
        fn OnFileOk(&self, dialog: Ref<'_, IFileDialog>) -> Result<()> {
            if let Some(dialog) = dialog.as_ref() {
                *AT_SAVE.lock().unwrap() = answers(dialog).unwrap_or_else(|e| format!("unreadable: {e}"));
            }
            Ok(())
        }
        fn OnFolderChanging(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<()> {
            Ok(())
        }
        fn OnFolderChange(&self, _: Ref<'_, IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnSelectionChange(&self, _: Ref<'_, IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnShareViolation(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<FDE_SHAREVIOLATION_RESPONSE> {
            Ok(FDESVR_DEFAULT)
        }
        fn OnTypeChange(&self, _: Ref<'_, IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnOverwrite(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<FDE_OVERWRITE_RESPONSE> {
            Ok(FDEOR_DEFAULT)
        }
    }
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run = || -> Result<String> {
            let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL)?;
            let own: IFileDialogCustomize = dialog.cast()?;
            own.AddCheckButton(101, w!("Use artboards"), false)?;
            own.AddRadioButtonList(102)?;
            own.AddControlItem(102, 1, w!("All"))?;
            own.AddControlItem(102, 2, w!("Range"))?;
            own.SetSelectedControlItem(102, 1)?;
            own.AddText(105, w!("Suffix:"))?;
            own.AddEditBox(103, w!("first"))?;
            own.AddText(106, w!("Quality:"))?;
            own.AddComboBox(104)?;
            own.AddControlItem(104, 1, w!("Low"))?;
            own.AddControlItem(104, 2, w!("Medium"))?;
            own.AddControlItem(104, 3, w!("High"))?;
            own.SetSelectedControlItem(104, 1)?;
            dialog.SetFileTypes(&[windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC { pszName: w!("PNG picture"), pszSpec: w!("*.png") }, windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC { pszName: w!("JPEG picture"), pszSpec: w!("*.jpg") }])?;
            dialog.SetDefaultExtension(w!("png"))?;
            dialog.SetFileName(w!("drawing.png"))?;
            if let Some(folder) = beside {
                let place: IShellItem = SHCreateItemFromParsingName(&windows::core::HSTRING::from(folder), None)?;
                dialog.SetFolder(&place)?;
            }
            dialog.SetOkButtonLabel(w!("Export"))?;
            let hears: IFileDialogEvents = Hears.into();
            dialog.Advise(&hears)?;
            dialog.Show(None)?;
            let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?.to_string()?;
            Ok(format!("{} path={path} kind={} afterwards: {}", AT_SAVE.lock().unwrap(), dialog.GetFileTypeIndex()?, answers(&dialog.cast()?).unwrap_or_else(|e| format!("unreadable: {e}"))))
        };
        run().unwrap_or_else(|e| format!("closed: {e}"))
    }
}

/// A Save window as programs for design build it: parts of their own put straight into it, which answer a moment
/// later. "All" and "Range" are two round buttons Windows does not know to belong together: the program itself clears
/// the other one, 400 ms after the press (or never, when `stuck`). The field counts only for "Range", the tick box
/// "Use artboards" greys a second pair of round buttons, and "Suffix" is there only for pictures. Comes back with
/// what the program knows when Save is pressed.
fn options(folder: &str, stuck: bool) -> String {
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Ole::IOleWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::*;
    static SAID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    static HEARD: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    static STUCK: AtomicBool = AtomicBool::new(false);
    STUCK.store(stuck, std::sync::atomic::Ordering::Relaxed);
    fn written(h: HWND) -> String {
        let mut text = [0u16; 100];
        let n = unsafe { GetWindowTextW(h, &mut text) };
        String::from_utf16_lossy(&text[..n as usize])
    }
    fn marked(h: HWND, id: i32) -> bool {
        unsafe { SendDlgItemMessageW(h, id, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1 }
    }
    unsafe extern "system" fn hears(h: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        unsafe {
            let (id, code) = ((w.0 & 0xFFFF) as i32, w.0 >> 16);
            if message == WM_COMMAND && code == 0 && matches!(id, 3001 | 3002) {
                _ = SendDlgItemMessageW(h, id, BM_SETCHECK, WPARAM(1), LPARAM(0));
                if !STUCK.load(std::sync::atomic::Ordering::Relaxed) {
                    SetTimer(Some(h), 7000 + (6003 - id) as usize, 400, None);
                }
            }
            if message == WM_COMMAND && id == 3003 && code == EN_KILLFOCUS as usize {
                *HEARD.lock().unwrap() = written(GetDlgItem(Some(h), 3003).unwrap_or_default());
            }
            if message == WM_TIMER && (10001..=10002).contains(&w.0) {
                _ = KillTimer(Some(h), w.0);
                _ = SendDlgItemMessageW(h, w.0 as i32 - 7000, BM_SETCHECK, WPARAM(0), LPARAM(0));
                _ = EnableWindow(GetDlgItem(Some(h), 3003).unwrap_or_default(), w.0 == 10001);
                return LRESULT(0);
            }
            DefSubclassProc(h, message, w, l)
        }
    }
    #[implement(IFileDialogEvents, IFileDialogControlEvents)]
    struct Hears;
    impl IFileDialogEvents_Impl for Hears_Impl {
        fn OnFileOk(&self, dialog: Ref<'_, IFileDialog>) -> Result<()> {
            if let Some(dialog) = dialog.as_ref() {
                unsafe {
                    let h = dialog.cast::<IOleWindow>()?.GetWindow()?;
                    let own: IFileDialogCustomize = dialog.cast()?;
                    let field = GetDlgItem(Some(h), 3003).unwrap_or_default();
                    *SAID.lock().unwrap() = format!(
                        "all={} range={} field={} heard={} suffix={} artboards={} for={}",
                        marked(h, 3001), marked(h, 3002), written(field), HEARD.lock().unwrap(), marked(h, 3004), own.GetCheckButtonState(101)?.as_bool(), own.GetSelectedControlItem(107)?
                    );
                }
            }
            Ok(())
        }
        fn OnFolderChanging(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<()> {
            Ok(())
        }
        fn OnFolderChange(&self, dialog: Ref<'_, IFileDialog>) -> Result<()> {
            let Some(dialog) = dialog.as_ref() else { return Ok(()) };
            unsafe {
                let h = dialog.cast::<IOleWindow>()?.GetWindow()?;
                if GetDlgItem(Some(h), 3001).is_ok() {
                    return Ok(());
                }
                _ = SetWindowSubclass(h, Some(hears), 1, 0);
                let shown = WS_CHILD | WS_VISIBLE | WS_TABSTOP;
                for (class, words, style, id, x, wide) in [
                    (w!("Button"), w!("All"), shown | WS_GROUP | WINDOW_STYLE(BS_RADIOBUTTON as u32), 3001, 10, 50),
                    (w!("Button"), w!("Range:"), shown | WS_GROUP | WINDOW_STYLE(BS_RADIOBUTTON as u32), 3002, 70, 60),
                    (w!("Edit"), w!("1-9"), shown | WS_BORDER | WS_DISABLED, 3003, 140, 60),
                    (w!("Button"), w!("Suffix"), WS_CHILD | WS_TABSTOP | WS_GROUP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32), 3004, 210, 70),
                ] {
                    CreateWindowExW(WINDOW_EX_STYLE(0), class, words, style, x, 4, wide, 20, Some(h), Some(HMENU(id as *mut _)), None, None)?;
                }
                _ = SendDlgItemMessageW(h, 3001, BM_SETCHECK, WPARAM(1), LPARAM(0));
            }
            Ok(())
        }
        fn OnSelectionChange(&self, _: Ref<'_, IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnShareViolation(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<FDE_SHAREVIOLATION_RESPONSE> {
            Ok(FDESVR_DEFAULT)
        }
        fn OnTypeChange(&self, dialog: Ref<'_, IFileDialog>) -> Result<()> {
            if let Some(dialog) = dialog.as_ref() {
                unsafe {
                    let h = dialog.cast::<IOleWindow>()?.GetWindow()?;
                    let pictures = dialog.GetFileTypeIndex()? == 2;
                    _ = ShowWindow(GetDlgItem(Some(h), 3004).unwrap_or_default(), if pictures { SW_SHOWNA } else { SW_HIDE });
                }
            }
            Ok(())
        }
        fn OnOverwrite(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<FDE_OVERWRITE_RESPONSE> {
            Ok(FDEOR_DEFAULT)
        }
    }
    impl IFileDialogControlEvents_Impl for Hears_Impl {
        fn OnItemSelected(&self, _: Ref<'_, IFileDialogCustomize>, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn OnButtonClicked(&self, _: Ref<'_, IFileDialogCustomize>, _: u32) -> Result<()> {
            Ok(())
        }
        fn OnCheckButtonToggled(&self, own: Ref<'_, IFileDialogCustomize>, id: u32, on: BOOL) -> Result<()> {
            if let Some(own) = own.as_ref().filter(|_| id == 101) {
                unsafe { own.SetControlState(107, if on.as_bool() { CDCS_ENABLEDVISIBLE } else { CDCS_VISIBLE })? };
            }
            Ok(())
        }
        fn OnControlActivating(&self, _: Ref<'_, IFileDialogCustomize>, _: u32) -> Result<()> {
            Ok(())
        }
    }
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run = || -> Result<String> {
            let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL)?;
            let own: IFileDialogCustomize = dialog.cast()?;
            own.AddCheckButton(101, w!("Use artboards"), true)?;
            own.AddRadioButtonList(107)?;
            own.AddControlItem(107, 1, w!("Screen"))?;
            own.AddControlItem(107, 2, w!("Print"))?;
            own.SetSelectedControlItem(107, 1)?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Drawing (*.AI)"), pszSpec: w!("*.ai") }, COMDLG_FILTERSPEC { pszName: w!("Pictures (*.PNG;*.JPG)"), pszSpec: w!("*.png;*.jpg") }, COMDLG_FILTERSPEC { pszName: w!("All files (*.*)"), pszSpec: w!("*.*") }])?;
            dialog.SetDefaultExtension(w!("ai"))?;
            dialog.SetFileName(w!("poster.ai"))?;
            dialog.SetTitle(w!("Export"))?;
            dialog.SetFolder(&SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(folder), None)?)?;
            dialog.SetOkButtonLabel(w!("Export"))?;
            let hears: IFileDialogEvents = Hears.into();
            dialog.Advise(&hears)?;
            dialog.Show(None)?;
            Ok(format!("{} kind={} path={}", SAID.lock().unwrap(), dialog.GetFileTypeIndex()?, dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?.to_string()?))
        };
        run().unwrap_or_else(|e| format!("closed: {e}"))
    }
}

/// An Open window for several pictures, or one for a folder: what it was given, in the order it came.
fn opens(folder: &str, folders: bool) -> String {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::*;
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run = || -> Result<String> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
            dialog.SetOptions(dialog.GetOptions()? | if folders { FOS_PICKFOLDERS } else { FOS_ALLOWMULTISELECT })?;
            if !folders {
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures (*.PNG;*.JPG)"), pszSpec: w!("*.png;*.jpg") }])?;
            }
            dialog.SetTitle(if folders { w!("Where to keep it") } else { w!("Place") })?;
            dialog.SetFolder(&SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(folder), None)?)?;
            dialog.Show(None)?;
            let all = dialog.GetResults()?;
            let mut out = Vec::new();
            for i in 0..all.GetCount()? {
                out.push(all.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?.to_string()?);
            }
            Ok(format!("{} [{}]", out.len(), out.join("|")))
        };
        run().unwrap_or_else(|e| format!("closed: {e}"))
    }
}

fn plain() {
    use windows::Win32::Graphics::Gdi::{COLOR_WINDOWTEXT, HBRUSH};
    unsafe extern "system" fn hears(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if message == WM_DESTROY {
                PostQuitMessage(0);
            }
            DefWindowProcW(h, message, w, l)
        }
    }
    unsafe {
        let class = WNDCLASSW { lpszClassName: w!("PlainWindow"), lpfnWndProc: Some(hears), hbrBackground: HBRUSH((COLOR_WINDOWTEXT.0 + 1) as *mut _), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!("Plain"), WS_OVERLAPPEDWINDOW, 150, 100, 660, 440, None, None, None, None).unwrap();
        _ = ShowWindow(h, SW_SHOWNORMAL);
        _ = ShowWindow(h, SW_SHOWNORMAL); // the first follows what the starting program wished, hidden
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

fn main() {
    let given: Vec<String> = std::env::args().skip(1).collect();
    if given.first().is_some_and(|w| w == "update") {
        let (what, version) = update::update_from(&given[1..2], &given[2], &given[3]);
        println!("{} {version}", what as i32);
        return;
    }
    if given.first().is_some_and(|w| w == "rar") {
        std::fs::write(&given[1], small_rar().0).unwrap();
        return;
    }
    // A program with a Save window full of options of its own, as programs for design have them:
    // `tests.exe asks <file>` shows it and writes into the file what it was answered.
    if given.first().is_some_and(|w| w == "asks") {
        std::fs::write(&given[1], asks(given.get(2).map(|f| f.as_str()))).unwrap();
        return;
    }
    // `options` or `stuck`, `several`, `folder`: other windows of the kind, with the folder they begin in.
    if given.len() == 3 && matches!(given[0].as_str(), "options" | "stuck" | "several" | "folder") {
        let said = match given[0].as_str() {
            "several" | "folder" => opens(&given[2], given[0] == "folder"),
            kind => options(&given[2], kind == "stuck"),
        };
        std::fs::write(&given[1], said).unwrap();
        return;
    }
    // What a person can see of Windows' own file windows: `tests.exe seen <file> <class>` writes a line for every
    // window of that kind, with how long it stood on the screen. It looks until it is ended.
    if given.first().is_some_and(|w| w == "seen") {
        return seen(&given[1], &given[2]);
    }
    // Everything Windows says about windows of a kind, for finding out how one comes to be: `tests.exe heard <file> <class>`.
    if given.first().is_some_and(|w| w == "heard") {
        return heard(&given[1], &given[2]);
    }
    // A window with nothing in it but one colour, to compare with: `tests.exe plain`.
    if given.first().is_some_and(|w| w == "plain") {
        return plain();
    }
    // The small server alone, for the checks that look at the window: `tests.exe ftp 2121`.
    if given.first().is_some_and(|w| w == "ftp") {
        ftp_server(given[1].parse().unwrap());
        std::thread::sleep(std::time::Duration::from_secs(120));
        return;
    }
    let root = join(&std::fs::canonicalize(std::env::temp_dir()).unwrap().to_string_lossy().replace("\\\\?\\", ""), &format!("kept-tests-{}", std::process::id()));
    make(&root);
    // Never the settings of the person who runs this.
    unsafe { std::env::set_var("KEPT_FOLDER", join(&root, "own")) }
    unsafe { _ = windows::Win32::System::Ole::OleInitialize(None) }
    if given.first().is_some_and(|w| w == "speed") {
        speed(&given[1]);
        _ = std::fs::remove_dir_all(&root);
        return;
    }
    println!("names");
    names();
    own_keys();
    phone(&root);
    servers(&root);
    drawings();
    office(&root);
    println!("packing");
    packing_speed(&root);
    println!("listing");
    listing(&root);
    println!("settings");
    settings();
    links(&root);
    println!("pictures");
    pictures(&root);
    archives(&root);
    sounds(&root);
    sizes(&root);
    println!("jobs");
    work(&root);
    println!("own work");
    own_work(&root);
    println!("background");
    background(&root);
    job(Kind::Destroy, &[&root], "", &[]);
    println!("{} passed, {} failed", PASSED.get(), FAILED.get());
    std::process::exit(if FAILED.get() > 0 { 1 } else { 0 });
}
