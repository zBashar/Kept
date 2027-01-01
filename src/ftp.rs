//! An FTP server looked into like a folder: `ftp://name@server\folder`: list, open, copy out and in,
//! new folders, other names, delete.
//! Kept talks to the server itself, so that Arabic names arrive whole (the FTP part of Windows spoils them).
//! Nothing here runs until such an address is opened. A password is kept in memory only, never in a file,
//! and it is not part of the path that tabs and history remember.
use crate::archive::{Inside, open_path};
use crate::base::*;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::time::Duration;

pub fn is(path: &str) -> bool {
    path.get(..6).is_some_and(|start| start.eq_ignore_ascii_case("ftp://"))
}

static KEYS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// What was typed, `ftp://[name[:password]@]server[:port][/folder]`, as the path Kept goes by. The password is put aside.
pub fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    if !is(text) {
        return None;
    }
    let rest = &text[6..];
    let (server, within) = match rest.find(['/', '\\']) {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => (rest, ""),
    };
    let (who, host) = match server.rfind('@') {
        Some(i) => (&server[..i], &server[i + 1..]),
        None => ("", server),
    };
    let (user, password) = match who.split_once(':') {
        Some((user, password)) => (user, Some(password)),
        None => (who, None),
    };
    if host.is_empty() || !clean(host) || !clean(user) || host.contains(' ') {
        return None;
    }
    let root = if user.is_empty() { format!("ftp://{host}") } else { format!("ftp://{user}@{host}") };
    if let Some(password) = password.map(plain).filter(|p| clean(p)) {
        KEYS.lock().unwrap().get_or_insert_with(Default::default).insert(root.to_lowercase(), password);
    }
    let mut path = root;
    for part in within.split(['/', '\\']).filter(|p| !p.is_empty()) {
        path = join(&path, part);
    }
    Some(path)
}

/// "%40" in a name or a password of an address stands for "@". What is no such sign stays as it is.
pub fn plain(text: &str) -> String {
    let b = text.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let two = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().filter(|t| t.iter().all(u8::is_ascii_hexdigit));
        match two.and_then(|t| u8::from_str_radix(std::str::from_utf8(t).ok()?, 16).ok()) {
            Some(letter) => (out.push(letter), i += 3).1,
            None => (out.push(b[i]), i += 1).1,
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.into())
}

/// Nothing in it that would start a new line in the talk with the server.
fn clean(text: &str) -> bool {
    !text.chars().any(|c| (c as u32) < 32)
}

struct Place {
    root: String,
    user: String,
    host: String,
    port: u16,
    /// With `/` between the parts, none in front.
    within: String,
}

fn place(path: &str) -> io::Result<Place> {
    let bad = || io::Error::from(io::ErrorKind::NotFound);
    if !is(path) || !clean(path) {
        return Err(bad());
    }
    let rest = path[6..].trim_end_matches('\\');
    let (server, within) = rest.split_once('\\').unwrap_or((rest, ""));
    let (user, host) = server.rsplit_once('@').unwrap_or(("", server));
    let (host, port) = match host.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().map_err(|_| bad())?),
        None => (host, 21),
    };
    if host.is_empty() {
        return Err(bad());
    }
    Ok(Place { root: format!("ftp://{server}").to_lowercase(), user: user.into(), host: host.into(), port, within: within.replace('\\', "/") })
}

fn unreachable() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "the server could not be reached")
}

fn refused() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "the server did not accept the name or password")
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "stopped")
}

const PATIENCE: Duration = Duration::from_secs(20);

/// One talk with a server, signed in.
struct Talk {
    line: BufReader<TcpStream>,
    peer: IpAddr,
}

impl Talk {
    fn open(place: &Place) -> io::Result<Talk> {
        let address = (place.host.as_str(), place.port).to_socket_addrs().map_err(|_| unreachable())?.next().ok_or_else(unreachable)?;
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(10)).map_err(|_| unreachable())?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let mut talk = Talk { line: BufReader::new(stream), peer: address.ip() };
        if talk.hear()?.0 / 100 != 2 {
            return Err(unreachable());
        }
        let user = if place.user.is_empty() { "anonymous".into() } else { Some(plain(&place.user)).filter(|u| clean(u)).unwrap_or_default() };
        let password = KEYS.lock().unwrap().as_ref().and_then(|k| k.get(&place.root).cloned()).unwrap_or_else(|| if place.user.is_empty() { "anonymous@".into() } else { String::new() });
        let mut code = talk.say(&format!("USER {user}"))?.0;
        if code == 331 {
            code = talk.say(&format!("PASS {password}"))?.0;
        }
        if code / 100 != 2 {
            return Err(refused());
        }
        _ = talk.say("OPTS UTF8 ON")?; // names as they are written; a server that does not know this says no, which is fine
        talk.say("TYPE I")?;
        Ok(talk)
    }

    fn say(&mut self, line: &str) -> io::Result<(u32, String)> {
        self.line.get_mut().write_all(format!("{line}\r\n").as_bytes())?;
        self.hear()
    }

    /// The server's answer: its number and its last line. An answer may run over several lines.
    fn hear(&mut self) -> io::Result<(u32, String)> {
        let mut first: Option<String> = None;
        for _ in 0..500 {
            let mut bytes = Vec::new();
            if self.line.by_ref().take(8192).read_until(b'\n', &mut bytes)? == 0 {
                return Err(unreachable());
            }
            let text = String::from_utf8_lossy(&bytes).trim_end().to_string();
            let numbered = text.len() >= 3 && text.as_bytes()[..3].iter().all(u8::is_ascii_digit);
            match &first {
                None if !numbered => return Err(unreachable()),
                None if text.as_bytes().get(3) == Some(&b'-') => first = Some(text[..3].to_string()),
                Some(code) if !(text.starts_with(code.as_str()) && text.as_bytes().get(3) == Some(&b' ')) => {}
                _ => return Ok((text[..3].parse().unwrap_or(0), text)),
            }
        }
        Err(unreachable())
    }

    /// A second line to the server, which the listing or the file comes through. Always to the server itself,
    /// whatever address it names.
    fn data(&mut self) -> io::Result<TcpStream> {
        let (code, text) = self.say("EPSV")?;
        let port = if code == 229 {
            text.rsplit_once("|||").and_then(|(_, rest)| rest.split('|').next()?.parse::<u16>().ok())
        } else {
            let (code, text) = self.say("PASV")?;
            let numbers: Vec<u16> = text.rsplit_once('(').map(|(_, rest)| rest.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
            (code == 227 && numbers.len() >= 6 && numbers[4] < 256 && numbers[5] < 256).then(|| numbers[4] * 256 + numbers[5])
        };
        let stream = TcpStream::connect_timeout(&SocketAddr::new(self.peer, port.ok_or_else(unreachable)?), Duration::from_secs(10)).map_err(|_| unreachable())?;
        stream.set_read_timeout(Some(PATIENCE))?;
        Ok(stream)
    }

    /// What is in the folder the talk stands in.
    fn listing(&mut self) -> io::Result<Vec<Inside>> {
        let mut data = self.data()?;
        let mut facts = self.say("MLSD")?.0 / 100 == 1;
        if !facts {
            // An older server: the listing people read, which is taken apart as well as it goes.
            data = self.data()?;
            if self.say("LIST")?.0 / 100 != 1 {
                return Err(io::Error::other("the server does not show what is in this folder"));
            }
        }
        let mut bytes = Vec::new();
        data.take(64 << 20).read_to_end(&mut bytes)?;
        self.hear()?;
        let text = String::from_utf8_lossy(&bytes);
        facts &= text.lines().next().is_none_or(|l| l.contains('='));
        let mut found: Vec<Inside> = text.lines().filter_map(|l| if facts { fact_line(l) } else { list_line(l) }).collect();
        found.retain(|i| !i.name.is_empty() && i.name != "." && i.name != ".." && !i.name.contains(['/', '\\']));
        Ok(found)
    }

    /// A file or a whole folder from the server into the new `to`.
    fn fetch(&mut self, remote: &str, to: &str, each: &mut dyn FnMut() -> bool, depth: usize) -> io::Result<()> {
        if depth > 40 {
            return Err(io::Error::other("the folders on the server go too deep"));
        }
        if self.say(&format!("CWD {remote}"))?.0 / 100 == 2 {
            std::fs::create_dir(open_path(to))?;
            for inside in self.listing()? {
                // A name that Windows does not allow gets one that it does. Two that are one to Windows get a number.
                let name = if good_name(&inside.name) { inside.name.clone() } else { crate::archive::clean(&inside.name).unwrap_or_else(|| "_".into()) };
                let place = if inside.folder { free_name(to, &name, "") } else { free_name(to, stem(&name), extension_of(&name)) };
                self.fetch(&format!("{}/{}", remote.trim_end_matches('/'), inside.name), &place, each, depth + 1)?;
            }
            return Ok(());
        }
        let mut data = self.data()?;
        let (code, text) = self.say(&format!("RETR {remote}"))?;
        if code / 100 != 1 {
            return Err(if code == 550 { io::Error::from(io::ErrorKind::NotFound) } else { io::Error::other(text) });
        }
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(open_path(to))?;
        if let Err(e) = io::copy(&mut crate::copy::Heed(&mut data), &mut out) {
            drop(out);
            _ = std::fs::remove_file(open_path(to)); // half a file is none
            return Err(crate::copy::halt(e));
        }
        drop(data);
        if self.hear()?.0 / 100 != 2 {
            return Err(io::Error::other("the download broke off"));
        }
        if each() { Ok(()) } else { Err(stopped()) }
    }
}

/// `type=file;size=5;modify=20261223163500; name`
fn fact_line(line: &str) -> Option<Inside> {
    let (facts, name) = line.trim_end_matches('\r').trim_start().split_once(' ')?;
    let mut found = Inside { name: name.to_string(), folder: false, size: 0, modified: 0 };
    for fact in facts.split(';') {
        let Some((what, value)) = fact.split_once('=') else { continue };
        match what.to_ascii_lowercase().as_str() {
            "type" => match value.to_ascii_lowercase().as_str() {
                "dir" => found.folder = true,
                "cdir" | "pdir" => return None,
                _ => {}
            },
            "size" => found.size = value.parse().unwrap_or(0),
            "modify" if value.len() >= 14 && value.is_ascii() => {
                let n = |from: usize, to: usize| value[from..to].parse::<i64>().unwrap_or(0);
                found.modified = ticks(n(0, 4), n(4, 6), n(6, 8), n(8, 10), n(10, 12), n(12, 14));
            }
            _ => {}
        }
    }
    Some(found)
}

/// `drwxr-xr-x 2 owner group 4096 Dec 23 16:35 name`, or as Windows servers write: `12-23-26 04:35PM <DIR> name`.
fn list_line(line: &str) -> Option<Inside> {
    let line = line.trim_end_matches('\r');
    // The name is what stands after this many words, with its own spaces.
    let after = |words: usize| {
        let mut rest = line.trim_start();
        for _ in 0..words {
            rest = rest[rest.find(' ')?..].trim_start();
        }
        Some(rest.to_string())
    };
    let word: Vec<&str> = line.split_whitespace().collect();
    if word.len() >= 4 && word[0].len() == 8 && word[0].as_bytes()[2] == b'-' {
        let folder = word[2].eq_ignore_ascii_case("<DIR>");
        return Some(Inside { name: after(3)?, folder, size: word[2].parse().unwrap_or(0), modified: 0 });
    }
    if word.len() < 9 || word[0].len() < 10 {
        return None;
    }
    let mut name = after(8)?;
    let kind = word[0].as_bytes()[0];
    if kind == b'l' && let Some(at) = name.find(" -> ") {
        name.truncate(at);
    }
    let month = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| word[5].eq_ignore_ascii_case(m)).map_or(0, |m| m as i64 + 1);
    let day = word[6].parse::<i64>().unwrap_or(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let this_year = 1970 + now / 31_556_952;
    let mut modified = 0;
    if month > 0 && day > 0 {
        modified = match word[7].split_once(':') {
            // With a time of day and no year: within the last months.
            Some((hour, minute)) => {
                let at = |year| ticks(year, month, day, hour.parse().unwrap_or(0), minute.parse().unwrap_or(0), 0);
                if at(this_year) > ticks(1970, 1, 1, 0, 0, 0) + (now as u64 + 86_400) * 10_000_000 { at(this_year - 1) } else { at(this_year) }
            }
            None => ticks(word[7].parse().unwrap_or(0), month, day, 0, 0, 0),
        };
    }
    Some(Inside { name, folder: kind == b'd', size: word[4].parse().unwrap_or(0), modified })
}

/// A day and time, taken as world time, the way Windows counts it. 0 when it is no real date.
fn ticks(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> u64 {
    if !(1601..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return 0;
    }
    let y = year - i64::from(month <= 2);
    let (era, of_era) = (y.div_euclid(400), y.rem_euclid(400));
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    ((days * 86_400 + hour * 3600 + minute * 60 + second + 11_644_473_600) as u64) * 10_000_000
}

impl Talk {
    /// Goes into this folder, given from the top of the server, and answers what is in it.
    fn look(&mut self, folder: &str) -> io::Result<Vec<Inside>> {
        if self.say(&format!("CWD {folder}"))?.0 / 100 != 2 {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        self.listing()
    }

    /// One order that changes something. A server that says no gives its reason.
    fn change(&mut self, line: &str) -> io::Result<()> {
        let (code, text) = self.say(line)?;
        if matches!(code / 100, 2 | 3) { Ok(()) } else { Err(io::Error::new(io::ErrorKind::PermissionDenied, text)) }
    }

    /// A file or a whole folder of this PC to the server, under a name that is still free there.
    fn send(&mut self, from: &str, remote: &str, each: &mut dyn FnMut() -> bool, depth: usize) -> io::Result<()> {
        if depth > 40 {
            return Err(io::Error::other("the folders go too deep"));
        }
        if std::fs::metadata(open_path(from))?.is_dir() {
            self.change(&format!("MKD {remote}"))?;
            for inside in std::fs::read_dir(open_path(from))? {
                let name = inside?.file_name().to_string_lossy().into_owned();
                self.send(&join(from, &name), &format!("{remote}/{name}"), each, depth + 1)?;
            }
            return Ok(());
        }
        let mut file = std::fs::File::open(open_path(from))?;
        let mut data = self.data()?;
        data.set_write_timeout(Some(PATIENCE))?;
        let (code, text) = self.say(&format!("STOR {remote}"))?;
        if code / 100 != 1 {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, text));
        }
        if let Err(e) = io::copy(&mut crate::copy::Heed(&mut file), &mut data) {
            drop(data);
            if crate::copy::halted() {
                // Half a file is none: it does not stay on the server.
                _ = self.hear();
                _ = self.say(&format!("DELE {remote}"));
            }
            return Err(crate::copy::halt(e));
        }
        drop(data); // that was all of it
        if self.hear()?.0 / 100 != 2 {
            return Err(io::Error::other("the upload broke off"));
        }
        if each() { Ok(()) } else { Err(stopped()) }
    }

    /// `folder` is what the listing said, so that a link to a folder is taken away itself and not what it leads to.
    fn remove(&mut self, remote: &str, folder: bool, depth: usize) -> io::Result<()> {
        if !folder {
            return self.change(&format!("DELE {remote}"));
        }
        if depth > 40 {
            return Err(io::Error::other("the folders on the server go too deep"));
        }
        for inside in self.look(remote)? {
            self.remove(&format!("{remote}/{}", inside.name), inside.folder, depth + 1)?;
        }
        _ = self.say("CWD /")?; // some servers keep the folder one stands in
        self.change(&format!("RMD {remote}"))
    }
}

/// The folder from the top of the server, without a stroke at the end: empty for the top itself.
fn from_top(place: &Place) -> String {
    if place.within.is_empty() { String::new() } else { format!("/{}", place.within) }
}

fn free(name: &str, folder: bool, there: &[Inside]) -> String {
    let (start, end) = if folder { (name, "") } else { (stem(name), extension_of(name)) };
    let taken = |name: &str| there.iter().any(|i| i.name.eq_ignore_ascii_case(name));
    let mut free = name.to_string();
    let mut n = 2;
    while taken(&free) {
        free = numbered(start, n, end);
        n += 1;
    }
    free
}

/// Copies files and folders of this PC into a folder on a server. What has a name already in use there gets a number.
pub fn put(paths: &[String], folder: &str, mut each: impl FnMut() -> bool) -> io::Result<Vec<String>> {
    let to = place(folder)?;
    let mut talk = Talk::open(&to)?;
    let top = from_top(&to);
    let mut there = talk.look(&format!("{top}/"))?;
    let mut made = Vec::new();
    for path in paths {
        let is_dir = is_folder(path);
        let name = free(leaf(path), is_dir, &there);
        talk.send(path, &format!("{top}/{name}"), &mut each, 0)?;
        made.push(join(folder, &name));
        there.push(Inside { name, folder: is_dir, size: 0, modified: 0 });
    }
    _ = talk.say("QUIT");
    Ok(made)
}

pub fn new_folder(folder: &str, name: &str) -> io::Result<String> {
    let to = place(folder)?;
    let mut talk = Talk::open(&to)?;
    let top = from_top(&to);
    let name = free(name, true, &talk.look(&format!("{top}/"))?);
    talk.change(&format!("MKD {top}/{name}"))?;
    _ = talk.say("QUIT");
    Ok(join(folder, &name))
}

pub fn rename(path: &str, name: &str) -> io::Result<String> {
    if !good_name(name) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let (folder, was) = (parent(path), leaf(path));
    let to = place(folder)?;
    let mut talk = Talk::open(&to)?;
    let top = from_top(&to);
    // Many servers would write over the other file without a word.
    if talk.look(&format!("{top}/"))?.iter().any(|i| i.name == name) {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    talk.change(&format!("RNFR {top}/{was}"))?;
    talk.change(&format!("RNTO {top}/{name}"))?;
    _ = talk.say("QUIT");
    Ok(join(folder, name))
}

/// Deletes for good: a server has no Recycle Bin.
pub fn remove(paths: &[String], mut each: impl FnMut() -> bool) -> io::Result<()> {
    let Some(first) = paths.first() else { return Ok(()) };
    let mut talk = Talk::open(&place(first)?)?;
    for path in paths {
        let at = place(parent(path))?;
        if place(path)?.within.is_empty() {
            continue;
        }
        let top = from_top(&at);
        let there = talk.look(&format!("{top}/"))?;
        let one = there.iter().find(|i| i.name == leaf(path)).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        talk.remove(&format!("{top}/{}", one.name), one.folder, 0)?;
        if !each() {
            return Err(stopped());
        }
    }
    _ = talk.say("QUIT");
    Ok(())
}

/// What is in the folder at `path` on its server.
pub fn list(path: &str) -> io::Result<Vec<Inside>> {
    let place = place(path)?;
    let mut talk = Talk::open(&place)?;
    if talk.say(&format!("CWD /{}", place.within))?.0 / 100 != 2 {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    let found = talk.listing()?;
    _ = talk.say("QUIT");
    Ok(found)
}

/// Brings these files and folders from their server into `folder`. Answers with what was made there.
pub fn take(paths: &[String], folder: &str, mut each: impl FnMut() -> bool) -> io::Result<Vec<String>> {
    let Some(first) = paths.first() else { return Ok(Vec::new()) };
    let mut talk = Talk::open(&place(first)?)?;
    let mut made = Vec::new();
    for path in paths {
        let (from, name) = (place(path)?, leaf(path));
        if from.within.is_empty() {
            continue;
        }
        let name = if good_name(name) { name.to_string() } else { crate::archive::clean(name).unwrap_or_else(|| "_".into()) };
        let to = join(folder, &name);
        talk.fetch(&format!("/{}", from.within), &to, &mut each, 0)?;
        made.push(to);
    }
    _ = talk.say("QUIT");
    Ok(made)
}
