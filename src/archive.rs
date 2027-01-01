//! Packing and unpacking. ZIP files are written and read here, 7z and RAR by their own readers. The other kinds (tar
//! and the like, and a RAR its reader does not know) go through the tar.exe that comes with Windows, which is only
//! started when one of them is used.

use crate::base::*;
use crate::copy::{Heed, halt, halted};
use crate::locks;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};

/// What can be unpacked.
pub const KINDS: [&str; 10] = [".zip", ".7z", ".rar", ".tar", ".gz", ".tgz", ".bz2", ".xz", ".zst", ".cab"];
/// These are packed already, so they go in as they are, which is much faster.
const PACKED: [&str; 22] = [
    ".jpg", ".jpeg", ".png", ".webp", ".gif", ".heic", ".mp4", ".mov", ".mkv", ".avi", ".webm", ".mp3", ".m4a", ".aac", ".ogg", ".flac", ".zip", ".7z", ".rar", ".gz", ".docx",
    ".pptx",
];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FileTimeToLocalFileTime(from: *const u64, to: *mut u64) -> i32;
    fn LocalFileTimeToFileTime(from: *const u64, to: *mut u64) -> i32;
    fn FileTimeToDosDateTime(from: *const u64, date: *mut u16, time: *mut u16) -> i32;
    fn DosDateTimeToFileTime(date: u16, time: u16, to: *mut u64) -> i32;
    fn MultiByteToWideChar(page: u32, flags: u32, from: *const u8, len: i32, to: *mut u16, room: i32) -> i32;
}

pub fn open_path(path: &str) -> String {
    long(path).to_string_lossy()
}

fn other(text: &str) -> io::Error {
    io::Error::other(text.to_string())
}

/// Said when a ZIP uses something only tar.exe may know.
fn unknown() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "packed in a way Kept does not read")
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "stopped")
}

/// The date and time the way a ZIP keeps them: local, two seconds apart.
fn dos_time(modified: u64) -> (u16, u16) {
    let (mut local, mut date, mut time) = (0u64, 0u16, 0u16);
    unsafe {
        if FileTimeToLocalFileTime(&modified, &mut local) == 0 || FileTimeToDosDateTime(&local, &mut date, &mut time) == 0 {
            return (0x21, 0); // the first day a ZIP knows
        }
    }
    (date, time)
}

fn file_time(date: u16, time: u16) -> Option<std::time::SystemTime> {
    let (mut local, mut utc) = (0u64, 0u64);
    unsafe {
        if DosDateTimeToFileTime(date, time, &mut local) == 0 || LocalFileTimeToFileTime(&local, &mut utc) == 0 {
            return None;
        }
    }
    let since = utc.checked_sub(116_444_736_000_000_000)?;
    Some(std::time::UNIX_EPOCH + std::time::Duration::from_nanos(since * 100))
}

struct Entry {
    /// With `/` between the parts, and one at the end of a folder.
    name: String,
    method: u16,
    date: u16,
    time: u16,
    crc: u32,
    packed: u64,
    size: u64,
    at: u64,
    attributes: u32,
    flags: u16,
    /// Locked the newer way: how strong the lock is.
    aes: Option<u8>,
}

/// Every file and folder below `paths`, with the name it gets in the ZIP. Links are left out.
/// Something that cannot be read is an error: a packed folder that misses a file without a word could cost that file.
fn gather(paths: &[String]) -> io::Result<Vec<(String, String, std::fs::Metadata)>> {
    fn walk(path: &str, name: &str, out: &mut Vec<(String, String, std::fs::Metadata)>) -> io::Result<()> {
        let data = std::fs::symlink_metadata(open_path(path)).map_err(|e| at(path, e))?;
        if data.file_type().is_symlink() {
            return Ok(());
        }
        if data.is_dir() {
            out.push((path.to_string(), format!("{name}/"), data));
            let mut names = Vec::new();
            for one in std::fs::read_dir(open_path(path)).map_err(|e| at(path, e))? {
                names.push(one.map_err(|e| at(path, e))?.file_name().to_string_lossy().into_owned());
            }
            names.sort_by_key(|n| n.to_lowercase());
            for n in names {
                walk(&join(path, &n), &format!("{name}/{n}"), out)?;
            }
        } else {
            out.push((path.to_string(), name.to_string(), data));
        }
        Ok(())
    }
    let mut out = Vec::new();
    for p in paths {
        walk(p, leaf(p), &mut out)?;
    }
    Ok(out)
}

/// The same error, with the name of the file it is about.
fn at(path: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{}: {}", leaf(path), fault(&e)))
}

/// What Windows notes at a file that came from the internet, so that it asks before such a program is started.
fn origin(archive: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("{}:Zone.Identifier", open_path(archive))).ok().filter(|b| b.len() < 65536)
}

/// A new file for something out of an archive. The note goes along, as with Windows' own unpacking.
fn fresh(path: &str, note: &Option<Vec<u8>>) -> io::Result<BufWriter<File>> {
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(open_path(path))?;
    if let Some(note) = note {
        _ = std::fs::write(format!("{}:Zone.Identifier", open_path(path)), note);
    }
    Ok(BufWriter::with_capacity(1 << 18, file))
}

/// How many files and folders packing these will go through.
pub fn count_files(paths: &[String]) -> usize {
    gather(paths).map_or(1, |all| all.len())
}

struct Counted<W: Write> {
    to: W,
    count: u64,
}

impl<W: Write> Write for Counted<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = self.to.write(bytes)?;
        self.count += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

const BIG: u64 = 0xFFFF_FFFF;

/// Packs `paths` into the new file `to`. `each` is told after every file and answers whether to go on.
/// When it stops or fails, nothing stays behind.
pub fn zip(paths: &[String], to: &str, each: impl FnMut() -> bool) -> io::Result<()> {
    zip_with(paths, to, cores().min(12), each)
}

/// As `zip`, with this many processor cores at work on a large file.
pub fn zip_with(paths: &[String], to: &str, threads: usize, mut each: impl FnMut() -> bool) -> io::Result<()> {
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(open_path(to))?;
    let done = write_zip(paths, to, file, threads, &mut each).map_err(halt);
    if done.is_err() {
        _ = std::fs::remove_file(open_path(to));
    }
    done
}

/// How much of a file is packed in one go, by one core.
const PIECE: usize = 1 << 20;

/// One piece packed by itself. Pieces end on a whole byte, so they can be put one after the other and are still one stream.
fn pack_piece(data: &[u8], last: bool) -> Vec<u8> {
    let mut packer = flate2::Compress::new(flate2::Compression::new(6), false);
    let mut out = Vec::with_capacity(data.len() / 2 + 1024);
    let flush = if last { flate2::FlushCompress::Finish } else { flate2::FlushCompress::Sync };
    loop {
        let taken = packer.total_in() as usize;
        let status = packer.compress_vec(&data[taken..], &mut out, flush);
        let all_in = packer.total_in() as usize == data.len();
        match status {
            Ok(flate2::Status::StreamEnd) => break,
            Ok(_) if !last && all_in && out.len() < out.capacity() => break, // room was left, so nothing waits inside
            Ok(_) => out.reserve(out.capacity().max(4096)),
            Err(_) => break,
        }
    }
    out
}

/// Fills `piece` from the file as far as it goes.
fn read_piece(from: &mut File, piece: &mut Vec<u8>) -> io::Result<()> {
    piece.resize(PIECE, 0);
    let mut got = 0;
    while got < PIECE {
        let n = from.read(&mut piece[got..])?;
        if n == 0 {
            break;
        }
        got += n;
    }
    piece.truncate(got);
    Ok(())
}

/// Packs a large file with several cores at once: one reads, the others each pack a piece, and the pieces are written in their
/// order. Answers the sum of the file and how long it was.
fn pack_with_many(from: &mut File, to: &mut dyn Write, threads: usize) -> io::Result<(u32, u64)> {
    use std::sync::mpsc::{channel, sync_channel};
    let (give, jobs) = sync_channel::<(usize, Vec<u8>, bool)>(threads * 2);
    let jobs = std::sync::Mutex::new(jobs);
    let (done, results) = channel::<(usize, Vec<u8>, flate2::Crc, bool)>();
    let failed: std::sync::Mutex<Option<io::Error>> = std::sync::Mutex::new(None);
    let mut sum = flate2::Crc::new();
    let mut size = 0u64;
    let mut written: io::Result<()> = Ok(());
    let enough = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let (jobs, done) = (&jobs, done.clone());
            scope.spawn(move || {
                loop {
                    let Ok((number, data, last)) = jobs.lock().unwrap().recv() else { break };
                    let mut sum = flate2::Crc::new();
                    sum.update(&data);
                    if done.send((number, pack_piece(&data, last), sum, last)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(done);
        let (failed, enough) = (&failed, &enough);
        scope.spawn(move || {
            let mut number = 0;
            let mut next = Vec::new();
            if let Err(e) = read_piece(from, &mut next) {
                *failed.lock().unwrap() = Some(e);
                return;
            }
            loop {
                // One piece ahead, to know which is the last.
                let mut after = Vec::new();
                if let Err(e) = read_piece(from, &mut after) {
                    *failed.lock().unwrap() = Some(e);
                    return; // the others see the end of the work and stop
                }
                if enough.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                let last = after.is_empty();
                if give.send((number, std::mem::replace(&mut next, after), last)).is_err() || last {
                    return;
                }
                number += 1;
            }
        });
        // Pieces come back in any order and are written in theirs.
        let mut waiting: std::collections::BTreeMap<usize, (Vec<u8>, flate2::Crc, bool)> = Default::default();
        let mut wanted = 0;
        for (number, packed, piece_sum, last) in results {
            if written.is_ok() && halted() {
                written = Err(stopped());
            }
            if written.is_err() {
                enough.store(true, std::sync::atomic::Ordering::Relaxed); // the rest need not be read any more
            }
            waiting.insert(number, (packed, piece_sum, last));
            while let Some((packed, piece_sum, _)) = waiting.remove(&wanted) {
                if written.is_ok() {
                    written = to.write_all(&packed);
                }
                size += piece_sum.amount() as u64;
                sum.combine(&piece_sum);
                wanted += 1;
            }
        }
    });
    if let Some(e) = failed.into_inner().unwrap() {
        return Err(e);
    }
    written?;
    Ok((sum.sum(), size))
}

fn write_zip(paths: &[String], to: &str, file: File, threads: usize, each: &mut dyn FnMut() -> bool) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    let mut out = BufWriter::with_capacity(1 << 20, file);
    let mut entries = Vec::new();
    let mut at = 0u64;
    let mut buffer = vec![0u8; 1 << 18];
    for (path, name, data) in gather(paths)? {
        if same_path(&path, to) {
            continue; // the ZIP itself, when its own folder is packed
        }
        let folder = data.is_dir();
        let (date, time) = dos_time(data.last_write_time());
        let size = if folder { 0 } else { data.len() };
        let wide = size >= BIG - (1 << 20); // room for a file that grows a little when packed
        let method = if folder || size == 0 || PACKED.contains(&extension(&name).as_str()) { 0u16 } else { 8 };
        let mut e = Entry { name, method, date, time, crc: 0, packed: 0, size, at, attributes: data.file_attributes(), flags: 0x800, aes: None };
        let mut head = Vec::with_capacity(64 + e.name.len());
        head.extend(0x0403_4b50u32.to_le_bytes());
        head.extend((if wide { 45u16 } else { 20 }).to_le_bytes());
        head.extend(e.flags.to_le_bytes());
        head.extend(e.method.to_le_bytes());
        head.extend(e.time.to_le_bytes());
        head.extend(e.date.to_le_bytes());
        head.extend([0u8; 12]); // the sum and the two sizes, filled in below
        head.extend((e.name.len() as u16).to_le_bytes());
        head.extend((if wide { 20u16 } else { 0 }).to_le_bytes());
        head.extend(e.name.as_bytes());
        if wide {
            head.extend(1u16.to_le_bytes());
            head.extend(16u16.to_le_bytes());
            head.extend([0u8; 16]);
        }
        if e.name.len() > 0xFFFF {
            return Err(other("a name is too long for a ZIP"));
        }
        out.write_all(&head)?;
        at += head.len() as u64;
        if !folder {
            let mut whole = File::open(open_path(&path)).map_err(|e| self::at(&path, e))?;
            let mut sum = flate2::Crc::new();
            let mut read_all = 0u64;
            let mut counted = Counted { to: &mut out, count: 0 };
            if method == 8 && threads > 1 && size > 2 * PIECE as u64 {
                let (crc, all) = pack_with_many(&mut whole, &mut counted, threads)?;
                sum = flate2::Crc::new();
                e.crc = crc;
                read_all = all;
            } else if method == 8 {
                let mut from = Heed(&mut whole);
                let mut packer = flate2::write::DeflateEncoder::new(&mut counted, flate2::Compression::new(6));
                loop {
                    let n = from.read(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    sum.update(&buffer[..n]);
                    read_all += n as u64;
                    packer.write_all(&buffer[..n])?;
                }
                packer.finish()?;
            } else {
                let mut from = Heed(&mut whole);
                loop {
                    let n = from.read(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    sum.update(&buffer[..n]);
                    read_all += n as u64;
                    counted.write_all(&buffer[..n])?;
                }
            }
            (e.crc, e.packed, e.size) = (if sum.amount() == 0 && read_all > 0 { e.crc } else { sum.sum() }, counted.count, read_all);
            if !wide && (e.packed >= BIG || e.size >= BIG) {
                return Err(other("a file grew while it was packed"));
            }
            at += e.packed;
            // Back to the head of this file, to write what is known now.
            out.seek(SeekFrom::Start(e.at + 14))?;
            out.write_all(&e.crc.to_le_bytes())?;
            if wide {
                out.write_all(&[0xFF; 8])?;
                out.seek(SeekFrom::Start(e.at + 30 + e.name.len() as u64 + 4))?;
                out.write_all(&e.size.to_le_bytes())?;
                out.write_all(&e.packed.to_le_bytes())?;
            } else {
                out.write_all(&(e.packed as u32).to_le_bytes())?;
                out.write_all(&(e.size as u32).to_le_bytes())?;
            }
            out.seek(SeekFrom::Start(at))?;
        }
        entries.push(e);
        if !each() {
            return Err(stopped());
        }
    }
    // The list at the end, which is what programs read first.
    let list_at = at;
    for e in &entries {
        let mut extra = Vec::new();
        for v in [e.size, e.packed, e.at] {
            if v >= BIG {
                extra.extend(v.to_le_bytes());
            }
        }
        let mut line = Vec::with_capacity(80 + e.name.len());
        line.extend(0x0201_4b50u32.to_le_bytes());
        line.extend(45u16.to_le_bytes());
        line.extend((if extra.is_empty() { 20u16 } else { 45 }).to_le_bytes());
        line.extend(e.flags.to_le_bytes());
        line.extend(e.method.to_le_bytes());
        line.extend(e.time.to_le_bytes());
        line.extend(e.date.to_le_bytes());
        line.extend(e.crc.to_le_bytes());
        line.extend((e.packed.min(BIG) as u32).to_le_bytes());
        line.extend((e.size.min(BIG) as u32).to_le_bytes());
        line.extend((e.name.len() as u16).to_le_bytes());
        line.extend((if extra.is_empty() { 0u16 } else { extra.len() as u16 + 4 }).to_le_bytes());
        line.extend([0u8; 6]); // no comment, first disk, nothing known about the inside
        line.extend((e.attributes & 0xFF).to_le_bytes());
        line.extend((e.at.min(BIG) as u32).to_le_bytes());
        line.extend(e.name.as_bytes());
        if !extra.is_empty() {
            line.extend(1u16.to_le_bytes());
            line.extend((extra.len() as u16).to_le_bytes());
            line.extend(extra);
        }
        out.write_all(&line)?;
        at += line.len() as u64;
    }
    let (count, list_size) = (entries.len() as u64, at - list_at);
    if count >= 0xFFFF || list_size >= BIG || list_at >= BIG {
        let mut end = Vec::new();
        end.extend(0x0606_4b50u32.to_le_bytes());
        end.extend(44u64.to_le_bytes());
        end.extend(45u16.to_le_bytes());
        end.extend(45u16.to_le_bytes());
        end.extend([0u8; 8]);
        end.extend(count.to_le_bytes());
        end.extend(count.to_le_bytes());
        end.extend(list_size.to_le_bytes());
        end.extend(list_at.to_le_bytes());
        end.extend(0x0706_4b50u32.to_le_bytes());
        end.extend(0u32.to_le_bytes());
        end.extend(at.to_le_bytes());
        end.extend(1u32.to_le_bytes());
        out.write_all(&end)?;
    }
    let mut end = Vec::new();
    end.extend(0x0605_4b50u32.to_le_bytes());
    end.extend([0u8; 4]);
    end.extend((count.min(0xFFFF) as u16).to_le_bytes());
    end.extend((count.min(0xFFFF) as u16).to_le_bytes());
    end.extend((list_size.min(BIG) as u32).to_le_bytes());
    end.extend((list_at.min(BIG) as u32).to_le_bytes());
    end.extend(0u16.to_le_bytes());
    out.write_all(&end)?;
    out.flush()
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// A name that is not marked as UTF-8: UTF-8 all the same when it reads as such, else the old DOS letters of this PC.
fn old_name(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let mut wide = vec![0u16; bytes.len()];
    let n = unsafe { MultiByteToWideChar(1, 0, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), wide.len() as i32) };
    String::from_utf16_lossy(&wide[..n.max(0) as usize])
}

fn entries(file: &mut File) -> io::Result<Vec<Entry>> {
    let bad = || other("this is not a ZIP file, or it is damaged");
    let length = file.seek(SeekFrom::End(0))?;
    let tail_at = length.saturating_sub(66_000);
    let mut tail = vec![0u8; (length - tail_at) as usize];
    file.seek(SeekFrom::Start(tail_at))?;
    file.read_exact(&mut tail)?;
    let end = (0..tail.len().saturating_sub(21)).rev().find(|&i| tail[i..i + 4] == [0x50, 0x4b, 5, 6]).ok_or_else(bad)?;
    let (mut count, mut size, mut at) = (u16_at(&tail, end + 10) as u64, u32_at(&tail, end + 12) as u64, u32_at(&tail, end + 16) as u64);
    if end >= 20 && tail[end - 20..end - 16] == [0x50, 0x4b, 6, 7] {
        let wide_at = u64_at(&tail, end - 12);
        let mut wide = [0u8; 56];
        file.seek(SeekFrom::Start(wide_at))?;
        file.read_exact(&mut wide)?;
        if wide[..4] != [0x50, 0x4b, 6, 6] {
            return Err(bad());
        }
        (count, size, at) = (u64_at(&wide, 32), u64_at(&wide, 40), u64_at(&wide, 48));
    }
    if at.checked_add(size).is_none_or(|e| e > length) || size > (1 << 31) {
        return Err(bad());
    }
    let mut list = vec![0u8; size as usize];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut list)?;
    let mut out = Vec::new();
    let mut i = 0;
    while (out.len() as u64) < count {
        if i + 46 > list.len() || list[i..i + 4] != [0x50, 0x4b, 1, 2] {
            return Err(bad());
        }
        let (name_len, extra_len, comment_len) = (u16_at(&list, i + 28) as usize, u16_at(&list, i + 30) as usize, u16_at(&list, i + 32) as usize);
        if i + 46 + name_len + extra_len + comment_len > list.len() {
            return Err(bad());
        }
        let flags = u16_at(&list, i + 8);
        let raw = &list[i + 46..i + 46 + name_len];
        let mut e = Entry {
            name: if flags & 0x800 != 0 { String::from_utf8_lossy(raw).into_owned() } else { old_name(raw) },
            method: u16_at(&list, i + 10),
            time: u16_at(&list, i + 12),
            date: u16_at(&list, i + 14),
            crc: u32_at(&list, i + 16),
            packed: u32_at(&list, i + 20) as u64,
            size: u32_at(&list, i + 24) as u64,
            attributes: u32_at(&list, i + 38),
            at: u32_at(&list, i + 42) as u64,
            flags,
            aes: None,
        };
        let extra = &list[i + 46 + name_len..i + 46 + name_len + extra_len];
        let mut x = 0;
        while x + 4 <= extra.len() {
            let (id, len) = (u16_at(extra, x), u16_at(extra, x + 2) as usize);
            let Some(body) = extra.get(x + 4..x + 4 + len) else { break };
            if id == 1 {
                let mut b = 0;
                for v in [&mut e.size, &mut e.packed, &mut e.at] {
                    if *v == BIG && b + 8 <= body.len() {
                        *v = u64_at(body, b);
                        b += 8;
                    }
                }
            } else if id == 0x9901 && len >= 7 && e.method == 99 {
                (e.aes, e.method) = (Some(body[4]), u16_at(body, 5));
            } else if id == 0x7075 && len > 5 && body[0] == 1 && flags & 0x800 == 0 {
                // The name once more in UTF-8, as Info-ZIP and others add it.
                if let Ok(name) = std::str::from_utf8(&body[5..]) {
                    e.name = name.to_string();
                }
            }
            x += 4 + len;
        }
        out.push(e);
        i += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

/// Where a name from an archive lands below the folder. None when it tries to leave the folder.
fn safe(name: &str) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        let mut clean: String = part.chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || c < ' ' { '_' } else { c }).collect();
        while clean.ends_with(['.', ' ']) {
            clean.pop();
        }
        if clean.is_empty() {
            clean.push('_');
        }
        // Names Windows keeps for devices: a file called so would be written into nothing, or into a port.
        if device_name(&clean) {
            clean.insert(0, '_');
        }
        parts.push(clean);
    }
    (!parts.is_empty()).then_some(parts)
}

/// One name from elsewhere as Windows allows it: "10:30 menu.txt" becomes "10_30 menu.txt".
pub fn clean(name: &str) -> Option<String> {
    safe(name).map(|parts| parts.join("_"))
}

/// Makes the folders a name from an archive needs below `folder`, and answers where it lands.
fn place(folder: &str, name: &str, is_folder: bool, made: &mut std::collections::HashSet<String>) -> io::Result<String> {
    let Some(parts) = safe(name) else { return Err(other("this file tries to write outside its folder, so Kept did not unpack it")) };
    let mut path = folder.to_string();
    let last = parts.len() - 1;
    for (i, part) in parts.iter().enumerate() {
        path = join(&path, part);
        if (i < last || is_folder) && made.insert(key(&path)) {
            match std::fs::create_dir(open_path(&path)) {
                Err(err) if err.kind() != io::ErrorKind::AlreadyExists => return Err(err),
                _ => {}
            }
        }
    }
    Ok(path)
}

/// How many files and folders the ZIP holds.
pub fn count(from: &str) -> io::Result<usize> {
    entries(&mut File::open(open_path(from))?).map(|e| e.len())
}

/// One file out of the ZIP, checked against its sum. `word`: the password, where it is locked.
fn pull(file: &mut File, e: &Entry, path: &str, buffer: &mut [u8], word: Option<&str>, note: &Option<Vec<u8>>) -> io::Result<()> {
    // Two files with one name in a ZIP: the later one does not replace the first.
    let mut to = fresh(path, note)?;
    pour(file, e, &mut to, buffer, word)?;
    let to = to.into_inner().map_err(|e| e.into_error())?;
    if let Some(time) = file_time(e.date, e.time) {
        _ = to.set_modified(time);
    }
    Ok(())
}

fn pour(file: &mut File, e: &Entry, to: &mut dyn Write, buffer: &mut [u8], word: Option<&str>) -> io::Result<()> {
    let mut head = [0u8; 30];
    file.seek(SeekFrom::Start(e.at))?;
    file.read_exact(&mut head)?;
    if head[..4] != [0x50, 0x4b, 3, 4] {
        return Err(other("this ZIP is damaged"));
    }
    file.seek(SeekFrom::Current(u16_at(&head, 26) as i64 + u16_at(&head, 28) as i64))?;
    let mut sum = flate2::Crc::new();
    let mut size = 0u64;
    let packed = BufReader::with_capacity(1 << 18, (&mut *file).take(e.packed));
    let open: Box<dyn Read> = if e.flags & 1 == 0 {
        Box::new(packed)
    } else {
        let word = word.ok_or_else(locks::wrong)?;
        match e.aes {
            Some(strength) => Box::new(locks::zip_new(packed, word, strength, e.packed)?),
            None => Box::new(locks::zip_old(packed, word, if e.flags & 8 != 0 { (e.time >> 8) as u8 } else { (e.crc >> 24) as u8 })?),
        }
    };
    let mut from: Box<dyn Read> = if e.method == 8 { Box::new(Heed(flate2::read::DeflateDecoder::new(open))) } else { Box::new(Heed(open)) };
    loop {
        let n = from.read(buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > e.size {
            return Err(other("this ZIP is damaged")); // also stops a file that unpacks without end
        }
        sum.update(&buffer[..n]);
        to.write_all(&buffer[..n])?;
    }
    drop(from);
    // The newer lock has a sum of its own, and may leave this one out.
    if size != e.size || sum.sum() != e.crc && !(e.aes.is_some() && e.crc == 0) {
        return Err(other("this ZIP is damaged"));
    }
    Ok(())
}

fn readable(list: &[&Entry]) -> io::Result<()> {
    if list.iter().any(|e| e.flags & 0x41 == 0x41) {
        return Err(unknown()); // a third way to lock a ZIP, which only PKWARE's own programs write
    }
    if list.iter().any(|e| !matches!(e.method, 0 | 8)) {
        return Err(unknown());
    }
    Ok(())
}

fn is_folder(e: &Entry) -> bool {
    e.name.ends_with(['/', '\\']) || e.attributes & 0x10 != 0 && e.size == 0
}

/// Unpacks a ZIP into `folder`, which this makes. `each` is told after every file and answers whether to go on.
pub fn unzip(from: &str, folder: &str, mut each: impl FnMut() -> bool) -> io::Result<()> {
    let mut file = File::open(open_path(from))?;
    let list = entries(&mut file)?;
    readable(&list.iter().collect::<Vec<_>>())?;
    let word = locks::key(from);
    std::fs::create_dir(open_path(folder))?;
    let note = origin(from);
    let mut buffer = vec![0u8; 1 << 18];
    let mut made = std::collections::HashSet::new();
    for e in &list {
        let path = place(folder, &e.name, is_folder(e), &mut made)?;
        if !is_folder(e) {
            // Two names that are one to Windows ("README" and "Readme"): the first one stays, the rest still comes out.
            match pull(&mut file, e, &path, &mut buffer, word.as_deref(), &note) {
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                other => other?,
            }
        }
        if !each() {
            return Err(stopped());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- a ZIP opened like a folder

/// `C:\Work\Logos.zip\final` is the folder `final` in a ZIP: this answers the ZIP and the place in it, with `/` between the parts.
pub fn inside(path: &str) -> Option<(String, String)> {
    let lower = path.to_ascii_lowercase();
    let mut from = 0;
    while let Some((found, long)) = [(".zip", 4), (".rar", 4), (".7z", 3)].into_iter().filter_map(|(kind, long)| lower[from..].find(kind).map(|at| (at, long))).min() {
        let end = from + found + long;
        if (end == path.len() || path[end..].starts_with('\\')) && std::fs::metadata(open_path(&path[..end])).is_ok_and(|m| m.is_file()) {
            return Some((path[..end].to_string(), path[end..].trim_matches('\\').replace('\\', "/")));
        }
        from = end;
    }
    None
}

/// One line of a folder in a ZIP.
pub struct Inside {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    /// As Windows counts time, or 0.
    pub modified: u64,
}

fn parts(name: &str) -> String {
    name.replace('\\', "/").trim_matches('/').to_string()
}

fn is_rar(path: &str) -> bool {
    extension(path) == ".rar"
}

trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

/// A RAR that is open, and the sums of its files where these are kept turned with the password.
struct Rar {
    inner: rar_reader::Archive<Box<dyn Source>>,
    sums: std::collections::HashMap<usize, (u32, [u8; 32])>,
}

/// `exact`: it is going to be unpacked, not only listed. Without its password a locked one still gives its list,
/// where the names are not locked too.
fn open_rar(path: &str, exact: bool) -> io::Result<Rar> {
    use rar_reader::{Archive, Error, Unsupported};
    // The reader's own bounds on memory and on how far a file may grow stay; only the sizes are the PC owner's business.
    let mut limits = rar_reader::Limits::default();
    (limits.max_entry_size, limits.max_total_size) = (u64::MAX, u64::MAX);
    let told = |e| match e {
        Error::Io(e) => e,
        Error::Unsupported(Unsupported::EncryptedHeaders) => locks::wrong(),
        _ => unknown(),
    };
    let file = || File::open(open_path(path)).map(|f| BufReader::with_capacity(1 << 16, f));
    // One that goes on in more files is opened by its path, so that the reader finds the others.
    let plain = Archive::open_path(open_path(path), limits.clone());
    let (locked, many) = match &plain {
        Ok(a) => (a.entries().iter().any(|e| e.encrypted), a.is_multi_volume()),
        Err(Error::Unsupported(Unsupported::EncryptedHeaders)) => (true, false),
        Err(_) => (false, false),
    };
    if locked && !many && let Some(word) = locks::key(path) {
        let mut open = locks::rar(file()?, &word, exact)?;
        let sums = std::mem::take(&mut open.sums);
        return Ok(Rar { inner: Archive::with_limits(Box::new(open) as Box<dyn Source>, limits).map_err(told)?, sums });
    }
    if many {
        return Archive::with_volumes(Box::new(file()?) as Box<dyn Source>, |n| {
            let Some(next) = rar_reader::volume_path(std::path::Path::new(path), n) else { return Ok(None) };
            Ok(match File::open(open_path(&next.to_string_lossy())) {
                Ok(f) => Some(Box::new(BufReader::with_capacity(1 << 16, f)) as Box<dyn Source>),
                Err(_) => None,
            })
        }, limits).map_err(told).map(|inner| Rar { inner, sums: Default::default() });
    }
    drop(plain.map_err(told)?);
    Ok(Rar { inner: Archive::with_limits(Box::new(file()?) as Box<dyn Source>, limits).map_err(told)?, sums: Default::default() })
}

impl Rar {
    /// Unpacks one file. The password may still turn out to be wrong here: an older RAR tells it only by the sums.
    fn extract(&mut self, index: usize, to: &mut dyn Write) -> io::Result<()> {
        struct Summed<'a>(&'a mut dyn Write, flate2::Crc);
        impl Write for Summed<'_> {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                if halted() {
                    return Err(other("stopped"));
                }
                let n = self.0.write(b)?;
                self.1.update(&b[..n]);
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.0.flush()
            }
        }
        use rar_reader::{Error, Unsupported};
        let mut to = Summed(to, flate2::Crc::new());
        self.inner.extract(index, &mut to).map_err(|e| match e {
            Error::Output(e) | Error::Io(e) => e,
            Error::Unsupported(Unsupported::EncryptedData) => locks::wrong(),
            Error::Unsupported(_) => unknown(),
            _ => other("this RAR is damaged"),
        })?;
        if locks::sum_fits(&self.sums, index, to.1.sum()) { Ok(()) } else { Err(other("this RAR is damaged")) }
    }
}

fn is_seven(path: &str) -> bool {
    extension(path) == ".7z"
}

fn open_seven(path: &str) -> io::Result<sevenz_rust2::ArchiveReader<File>> {
    let word = locks::key(path).map_or_else(sevenz_rust2::Password::empty, |w| sevenz_rust2::Password::from(w.as_str()));
    sevenz_rust2::ArchiveReader::open(open_path(path), word).map_err(seven_error)
}

/// Whether Kept can look into this archive itself: a ZIP always, a RAR or 7z when it is not too new. A locked one too:
/// Kept asks for its password.
pub fn opens(path: &str) -> bool {
    let fine = |e: io::Error| e.kind() == io::ErrorKind::PermissionDenied;
    match extension(path).as_str() {
        ".zip" => true,
        ".rar" => reads(path),
        ".7z" => open_seven(path).map_or_else(fine, |_| true),
        _ => false,
    }
}

/// Whether Kept can look into this RAR itself. One it cannot read is left to the program that opens RAR files on this PC.
pub fn reads(rar: &str) -> bool {
    open_rar(rar, false).map_or_else(|e| e.kind() == io::ErrorKind::PermissionDenied, |a| !(a.inner.is_multi_volume() && a.inner.entries().iter().any(|e| e.encrypted)))
}

/// Whether something in the archive is locked and its password has not been typed yet.
pub fn needs_word(path: &str) -> bool {
    if locks::key(path).is_some() {
        return false;
    }
    match extension(path).as_str() {
        ".zip" => File::open(open_path(path)).and_then(|mut f| entries(&mut f)).is_ok_and(|all| all.iter().any(|e| e.flags & 1 != 0)),
        ".rar" => open_rar(path, false).map_or_else(|e| e.kind() == io::ErrorKind::PermissionDenied, |a| a.inner.entries().iter().any(|e| e.encrypted)),
        ".7z" => open_seven(path).map_or_else(|e| e.kind() == io::ErrorKind::PermissionDenied, |r| (0..r.archive().files.len()).any(|i| r.archive().is_file_encrypted(i))),
        _ => false,
    }
}

/// Tries a password on the smallest locked file, and keeps it when it fits. A very long file is not read to its end:
/// a wrong password shows long before.
pub fn try_word(path: &str, word: &str) -> bool {
    struct Enough(u64);
    impl Write for Enough {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0 += b.len() as u64;
            if self.0 > 32 << 20 { Err(io::Error::from(io::ErrorKind::StorageFull)) } else { Ok(b.len()) }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let before = locks::key(path);
    locks::keep(path, Some(word));
    let mut to = Enough(0);
    let done = (|| match extension(path).as_str() {
        ".zip" => {
            let mut file = File::open(open_path(path))?;
            let all = entries(&mut file)?;
            match all.iter().filter(|e| e.flags & 1 != 0 && !is_folder(e)).min_by_key(|e| (e.size == 0, e.packed)) {
                Some(e) => readable(&[e]).and_then(|()| pour(&mut file, e, &mut to, &mut vec![0u8; 1 << 16], Some(word))),
                None => Ok(()),
            }
        }
        ".rar" => {
            let mut rar = open_rar(path, true)?;
            // In a solid one the first is the only one that can be read alone.
            let all = rar.inner.entries();
            let one = if rar.inner.is_solid() { all.iter().position(|e| e.is_file() && e.size > 0) } else { all.iter().enumerate().filter(|(_, e)| e.is_file() && e.size > 0).min_by_key(|(_, e)| e.packed_size).map(|(i, _)| i) };
            one.map_or(Ok(()), |i| rar.extract(i, &mut to))
        }
        _ => {
            let mut failed = None;
            open_seven(path)?.for_each_entries(|e, data| {
                if e.is_directory() || e.size() == 0 {
                    return Ok(true);
                }
                failed = io::copy(data, &mut to).err();
                Ok(false)
            }).map_err(seven_error)?;
            failed.map_or(Ok(()), Err)
        }
    })();
    let fits = done.is_ok() || done.is_err_and(|e| e.kind() == io::ErrorKind::StorageFull);
    if !fits {
        locks::keep(path, before.as_deref());
    }
    fits
}

/// Every line of a ZIP or RAR: its name with `/` between the parts, whether it is a folder, its size and its time.
fn lines(zip: &str) -> io::Result<Vec<(String, bool, u64, u64)>> {
    let ticks = |t: Option<std::time::SystemTime>| t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| (d.as_secs() + 11_644_473_600) * 10_000_000);
    if is_rar(zip) {
        return Ok(open_rar(zip, false)?.inner.entries().iter().filter(|e| !e.is_link()).map(|e| (parts(&e.name), e.is_dir(), e.size, ticks(e.modified.as_ref().and_then(rar_time)))).collect());
    }
    if is_seven(zip) {
        return Ok(open_seven(zip)?.archive().files.iter().map(|e| (parts(e.name()), e.is_directory(), e.size(), if e.has_last_modified_date { u64::from(e.last_modified_date()) } else { 0 })).collect());
    }
    Ok(entries(&mut File::open(open_path(zip))?)?.iter().map(|e| (parts(&e.name), is_folder(e), e.size, ticks(file_time(e.date, e.time)))).collect())
}

/// What is in the folder `within` of a ZIP or RAR. Only its list of names is read, so this is quick for a big one too.
pub fn list(zip: &str, within: &str) -> io::Result<Vec<Inside>> {
    let all = lines(zip)?;
    let start = if within.is_empty() { String::new() } else { format!("{}/", within.to_lowercase()) };
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    let mut found: Vec<Inside> = Vec::new();
    let mut missing = !within.is_empty();
    for (name, is_folder, size, time) in &all {
        if name.to_lowercase() == within.to_lowercase() {
            missing = false;
        }
        if name.len() <= start.len() || !name.is_char_boundary(start.len()) || name[..start.len()].to_lowercase() != start {
            continue;
        }
        missing = false;
        let rest = &name[start.len()..];
        let (first, deeper) = rest.split_once('/').map_or((rest, false), |(f, _)| (f, true));
        if safe(first).is_none() {
            continue;
        }
        let folder = deeper || *is_folder;
        let modified = if deeper { 0 } else { *time };
        match seen.get(&first.to_lowercase()) {
            Some(&at) => {
                if modified != 0 && found[at].folder {
                    found[at].modified = modified;
                }
            }
            None => {
                seen.insert(first.to_lowercase(), found.len());
                found.push(Inside { name: first.to_string(), folder, size: if folder { 0 } else { *size }, modified });
            }
        }
    }
    if missing {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    Ok(found)
}

/// Everything below the folder `within` of a ZIP or RAR, each with its folders in front of its name (`\\` between them).
/// Folders come too, also those the archive itself does not name.
pub fn all_below(zip: &str, within: &str) -> io::Result<Vec<Inside>> {
    let start = if within.is_empty() { String::new() } else { format!("{}/", within.replace('\\', "/").to_lowercase()) };
    let mut found: Vec<Inside> = Vec::new();
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for (name, is_folder, size, time) in lines(zip)? {
        if name.len() <= start.len() || !name.is_char_boundary(start.len()) || name[..start.len()].to_lowercase() != start {
            continue;
        }
        let parts: Vec<&str> = name[start.len()..].split('/').filter(|p| !p.is_empty()).collect();
        if parts.iter().any(|p| safe(p).is_none()) {
            continue;
        }
        for n in 1..=parts.len() {
            let (path, whole) = (parts[..n].join("\\"), n == parts.len());
            let folder = !whole || is_folder;
            match seen.get(&path.to_lowercase()) {
                Some(&at) if whole && folder => found[at].modified = time,
                Some(_) => {}
                None => {
                    seen.insert(path.to_lowercase(), found.len());
                    found.push(Inside { name: path, folder, size: if folder { 0 } else { size }, modified: if whole { time } else { 0 } });
                }
            }
        }
    }
    Ok(found)
}

/// How many files `take` would bring out.
pub fn count_taken(zip: &str, wanted: &[String]) -> usize {
    let Ok(all) = lines(zip) else { return 0 };
    all.iter().filter(|line| below(&line.0, wanted).is_some()).count()
}

/// The wanted file or folder that `name` is, or lies in.
fn below<'a>(name: &str, wanted: &'a [String]) -> Option<&'a String> {
    let lower = name.to_lowercase();
    wanted.iter().find(|w| {
        let w = w.to_lowercase();
        lower == w || lower.len() > w.len() && lower.starts_with(&w) && lower.as_bytes()[w.len()] == b'/'
    })
}

/// Brings files and folders out of a ZIP into `folder`, which must be there. `wanted` are places in the ZIP, as `inside` gives them.
/// Answers where each one is now.
pub fn take(zip: &str, wanted: &[String], folder: &str, each: impl FnMut() -> bool) -> io::Result<Vec<String>> {
    take_out(zip, wanted, folder, each).map_err(halt)
}

fn take_out(zip: &str, wanted: &[String], folder: &str, mut each: impl FnMut() -> bool) -> io::Result<Vec<String>> {
    let note = origin(zip);
    if is_rar(zip) {
        let mut archive = open_rar(zip, true)?;
        let mut made = std::collections::HashSet::new();
        let mut out: Vec<String> = Vec::new();
        for index in 0..archive.inner.entries().len() {
            let entry = archive.inner.entries()[index].clone();
            let name = parts(&entry.name);
            let Some(w) = below(&name, wanted).filter(|_| !entry.is_link()) else { continue };
            let keep = w.rfind('/').map_or(0, |i| i + 1);
            if !name.is_char_boundary(keep) {
                continue;
            }
            let Some(top) = safe(&w[keep..]).map(|p| join(folder, &p[0])) else { continue };
            if !out.contains(&top) {
                out.push(top);
            }
            let path = place(folder, &name[keep..], entry.is_dir(), &mut made)?;
            if entry.is_file() {
                let mut to = fresh(&path, &note)?;
                archive.extract(index, &mut to).map_err(|e| if e.kind() == io::ErrorKind::Unsupported { other("this RAR is packed or locked in a way Kept does not read. Unpack it with the program that made it.") } else { e })?;
                to.flush()?;
            }
            if !each() {
                return Err(stopped());
            }
        }
        if out.is_empty() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        return Ok(wanted.iter().filter_map(|w| safe(&w[w.rfind('/').map_or(0, |i| i + 1)..]).map(|p| join(folder, &p[0]))).filter(|top| out.contains(top)).collect());
    }
    if is_seven(zip) {
        let mut reader = open_seven(zip)?;
        let mut made = std::collections::HashSet::new();
        let mut out: Vec<String> = Vec::new();
        let mut failed: Option<io::Error> = None;
        // A 7z packs its files in one run, so the ones before the wanted one are read past, not written.
        let mut left = reader.archive().files.iter().filter(|e| below(&parts(e.name()), wanted).is_some()).count();
        let read = reader.for_each_entries(|entry, data| {
            if left == 0 {
                return Ok(false); // all that was wanted is out: the rest is not read
            }
            let name = parts(entry.name());
            let Some(w) = below(&name, wanted) else { return Ok(true) };
            left -= 1;
            let keep = w.rfind('/').map_or(0, |i| i + 1);
            if !name.is_char_boundary(keep) {
                return Ok(true);
            }
            let Some(top) = safe(&w[keep..]).map(|p| join(folder, &p[0])) else { return Ok(true) };
            if !out.contains(&top) {
                out.push(top);
            }
            let one = || -> io::Result<()> {
                let path = place(folder, &name[keep..], entry.is_directory(), &mut made)?;
                if !entry.is_directory() {
                    let mut to = fresh(&path, &note)?;
                    io::copy(&mut Heed(data), &mut to)?;
                    let to = to.into_inner().map_err(|e| e.into_error())?;
                    if entry.has_last_modified_date {
                        _ = to.set_modified(entry.last_modified_date().into());
                    }
                }
                if each() { Ok(()) } else { Err(stopped()) }
            };
            match one() {
                Ok(()) => Ok(true),
                Err(e) => {
                    failed = Some(e);
                    Err(sevenz_rust2::Error::Other("stopped".into()))
                }
            }
        });
        match (failed, read) {
            (Some(e), _) => return Err(e),
            (None, Err(e)) => return Err(seven_error(e)),
            (None, Ok(())) => {}
        }
        if out.is_empty() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        return Ok(wanted.iter().filter_map(|w| safe(&w[w.rfind('/').map_or(0, |i| i + 1)..]).map(|p| join(folder, &p[0]))).filter(|top| out.contains(top)).collect());
    }
    let mut file = File::open(open_path(zip))?;
    let all = entries(&mut file)?;
    let chosen: Vec<(&Entry, String, &String)> = all.iter().filter_map(|e| {
        let name = parts(&e.name);
        below(&name, wanted).map(|w| (e, name, w))
    }).collect();
    if chosen.is_empty() {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    readable(&chosen.iter().map(|c| c.0).collect::<Vec<_>>())?;
    let word = locks::key(zip);
    let mut buffer = vec![0u8; 1 << 18];
    let mut made = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for (e, name, w) in chosen {
        // The part of the name from the wanted one on: "a/b/c.txt" wanted as "a/b" lands as "b/c.txt".
        let keep = w.rfind('/').map_or(0, |i| i + 1);
        if !name.is_char_boundary(keep) {
            continue;
        }
        let Some(top) = safe(&w[keep..]).map(|p| join(folder, &p[0])) else { continue };
        if !out.contains(&top) {
            out.push(top);
        }
        let folder_entry = is_folder(e);
        let path = place(folder, &name[keep..], folder_entry, &mut made)?;
        if !folder_entry {
            // Two names that are one to Windows ("README" and "Readme"): the first one stays, the rest still comes out.
            match pull(&mut file, e, &path, &mut buffer, word.as_deref(), &note) {
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                other => other?,
            }
        }
        if !each() {
            return Err(stopped());
        }
    }
    // In the order they were asked for.
    let asked: Vec<String> = wanted.iter().filter_map(|w| safe(&w[w.rfind('/').map_or(0, |i| i + 1)..]).map(|p| join(folder, &p[0]))).filter(|top| out.contains(top)).collect();
    Ok(asked)
}

fn tar() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(join(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()), "System32\\tar.exe"));
    c.creation_flags(0x0800_0000); // no black window
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    c
}

/// Runs it to the end, looking now and then whether to stop.
fn run(mut c: std::process::Command, mut going: impl FnMut() -> bool) -> io::Result<()> {
    let mut child = c.spawn().map_err(|_| other("this needs the tar.exe of Windows 10 or 11, which is not on this PC"))?;
    let mut errors = child.stderr.take();
    let said = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(e) = &mut errors {
            _ = e.read_to_string(&mut text);
        }
        text
    });
    loop {
        if let Some(status) = child.try_wait()? {
            let text = said.join().unwrap_or_default();
            return if status.success() { Ok(()) } else { Err(other(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Windows could not read this file").trim())) };
        }
        if !going() {
            _ = child.kill();
            _ = child.wait();
            return Err(stopped());
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

fn seven_error(e: sevenz_rust2::Error) -> io::Error {
    match e {
        sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_) => locks::wrong(),
        _ => other("this 7z is damaged, or packed in a way Kept does not read"),
    }
}

/// Unpacks a 7z into `folder`, which this makes.
fn unseven(from: &str, folder: &str, each: &mut dyn FnMut() -> bool) -> io::Result<()> {
    let mut reader = open_seven(from)?;
    std::fs::create_dir(open_path(folder))?;
    let note = origin(from);
    let mut made = std::collections::HashSet::new();
    let mut failed: Option<io::Error> = None;
    let read = reader.for_each_entries(|entry, data| {
        if failed.is_some() {
            return Ok(false);
        }
        let one = || -> io::Result<()> {
            let path = place(folder, entry.name(), entry.is_directory(), &mut made)?;
            if !entry.is_directory() && !exists(&path) {
                let mut to = fresh(&path, &note)?;
                io::copy(&mut Heed(data), &mut to)?;
                let to = to.into_inner().map_err(|e| e.into_error())?;
                if entry.has_last_modified_date {
                    _ = to.set_modified(entry.last_modified_date().into());
                }
            }
            if each() { Ok(()) } else { Err(stopped()) }
        };
        match one() {
            Ok(()) => Ok(true),
            Err(e) => {
                failed = Some(e);
                Ok(false)
            }
        }
    });
    match (failed, read) {
        (Some(e), _) => Err(e),
        (None, Err(e)) => Err(seven_error(e)),
        (None, Ok(())) => Ok(()),
    }
}

/// How many files and folders an archive holds, where that can be told quickly.
pub fn count_in(from: &str) -> usize {
    match extension(from).as_str() {
        ".zip" => count(from).unwrap_or(1),
        ".7z" => open_seven(from).map_or(1, |r| r.archive().files.len()),
        _ => 1,
    }
}

/// Unpacks a RAR into `folder`, which this makes. What this reader does not know is said as "not read", so that
/// Windows' own tar.exe gets a try at it.
fn unrar(from: &str, folder: &str, each: &mut dyn FnMut() -> bool) -> io::Result<()> {
    let mut archive = open_rar(from, true)?;
    std::fs::create_dir(open_path(folder))?;
    let note = origin(from);
    let mut made = std::collections::HashSet::new();
    for index in 0..archive.inner.entries().len() {
        let entry = archive.inner.entries()[index].clone();
        if entry.is_link() {
            continue; // never followed, never made
        }
        let path = place(folder, &entry.name, entry.is_dir(), &mut made)?;
        // Two names that are one to Windows: the first one stays.
        if entry.is_file() && !exists(&path) {
            let mut to = fresh(&path, &note)?;
            archive.extract(index, &mut to)?;
            let to = to.into_inner().map_err(|e| e.into_error())?;
            if let Some(when) = entry.modified.as_ref().and_then(rar_time) {
                _ = to.set_modified(when);
            }
        }
        if !each() {
            return Err(stopped());
        }
    }
    Ok(())
}

/// The time a RAR keeps for a file. Older ones keep the time of the clock on the wall, without saying where.
fn rar_time(t: &rar_reader::DateTime) -> Option<std::time::SystemTime> {
    // Days since 1970, by the usual count over 400-year rounds.
    let (y, m) = (i64::from(t.year) - i64::from(t.month <= 2), i64::from(t.month));
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(t.day) - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    let seconds = days * 86_400 + i64::from(t.hour) * 3600 + i64::from(t.minute) * 60 + i64::from(t.second);
    let mut ticks = u64::try_from(seconds + 11_644_473_600).ok()? * 10_000_000 + u64::from(t.nanosecond / 100);
    if !t.utc {
        let local = ticks;
        if unsafe { LocalFileTimeToFileTime(&local, &mut ticks) } == 0 {
            return None;
        }
    }
    let since = ticks.checked_sub(116_444_736_000_000_000)?;
    Some(std::time::UNIX_EPOCH + std::time::Duration::new(since / 10_000_000, (since % 10_000_000) as u32 * 100))
}

/// One file that is only packed, without a list of names, as `backup.sql.gz`: it comes out under the name without the ending.
/// "Not read" when a whole tar is in there.
fn ungz(from: &str, folder: &str, going: &mut dyn FnMut() -> bool) -> io::Result<()> {
    let mut packed = flate2::read::MultiGzDecoder::new(BufReader::with_capacity(1 << 18, File::open(open_path(from))?));
    let bad = |_| other("this file is damaged");
    let mut start = Vec::new();
    packed.by_ref().take(512).read_to_end(&mut start).map_err(bad)?;
    if extension(from) != ".gz" || start.get(257..262) == Some(b"ustar") || extension(stem(leaf(from))) == ".tar" {
        return Err(unknown());
    }
    std::fs::create_dir(open_path(folder))?;
    let name = safe(stem(leaf(from))).map_or("file".to_string(), |p| p.join("_"));
    let mut to = fresh(&join(folder, &name), &origin(from))?;
    to.write_all(&start)?;
    let mut buffer = vec![0u8; 1 << 18];
    loop {
        let n = packed.read(&mut buffer).map_err(bad)?;
        if n == 0 {
            return to.flush();
        }
        to.write_all(&buffer[..n])?;
        if !going() {
            return Err(stopped());
        }
    }
}

/// Unpacks any kind into the new `folder`. Nothing stays behind when it fails. `each` is asked after every file of a ZIP or 7z, and now and then for the others.
pub fn unpack(from: &str, folder: &str, mut each: impl FnMut() -> bool) -> io::Result<()> {
    let mut done = match extension(from).as_str() {
        ".zip" => unzip(from, folder, &mut each),
        ".7z" => unseven(from, folder, &mut each),
        ".rar" => unrar(from, folder, &mut each),
        ".gz" => ungz(from, folder, &mut each),
        _ => Err(unknown()),
    };
    if done.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::Unsupported) {
        _ = std::fs::remove_dir_all(open_path(folder));
        done = std::fs::create_dir(open_path(folder)).and_then(|()| {
            let mut c = tar();
            c.arg("-xf").arg(from).arg("-C").arg(folder);
            run(c, || each())
        });
    }
    done = done.map_err(halt);
    if done.is_err() && exists(folder) {
        _ = std::fs::remove_dir_all(open_path(folder)); // only what was just made here
    }
    done
}

/// Packs into the new 7z file `to`. When it stops or fails, nothing stays behind.
pub fn seven(paths: &[String], to: &str, each: impl FnMut() -> bool) -> io::Result<()> {
    seven_with(paths, to, cores().min(8), each)
}

/// As `seven`, with this many processor cores at work.
pub fn seven_with(paths: &[String], to: &str, threads: usize, mut each: impl FnMut() -> bool) -> io::Result<()> {
    let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(open_path(to))?;
    let work = || -> io::Result<()> {
        let mut out = sevenz_rust2::ArchiveWriter::new(file).map_err(seven_error)?;
        if threads > 1 {
            // A large file is cut into parts of 16 MB, each packed by its own core.
            out.set_content_methods(vec![sevenz_rust2::encoder_options::Lzma2Options::from_level_mt(6, threads as u32, 16 << 20).into()]);
        }
        for (path, name, data) in gather(paths)? {
            if same_path(&path, to) {
                continue;
            }
            let entry = sevenz_rust2::ArchiveEntry::from_path(open_path(&path), name.trim_end_matches('/').to_string());
            let from = if data.is_dir() { None } else { Some(Heed(File::open(open_path(&path)).map_err(|e| self::at(&path, e))?)) };
            out.push_archive_entry(entry, from).map_err(|e| other(&e.to_string()))?;
            if !each() {
                return Err(stopped());
            }
        }
        out.finish().map(|_| ())
    };
    let done = work().map_err(halt);
    if done.is_err() {
        _ = std::fs::remove_file(open_path(to));
    }
    done
}
