//! The Recycle Bin, shown in Kept like a folder. Windows keeps a deleted file on its own disk as two files in
//! `X:\$Recycle.Bin\<the person>`: `$R…` is the file itself, `$I…` beside it says where it came from, how large it was
//! and when it was deleted. Kept reads those notes, and restoring is moving the file back.
use crate::base::*;
use std::io;

/// The address of the Recycle Bin, as Windows writes it.
pub const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

pub fn is(path: &str) -> bool {
    path.eq_ignore_ascii_case(BIN)
}

/// One deleted file or folder.
#[derive(Clone, Debug)]
pub struct Gone {
    /// Where it was, with its name.
    pub from: String,
    pub size: u64,
    /// When it was deleted, as Windows counts time.
    pub deleted: u64,
    pub folder: bool,
    /// Where it lies now.
    pub kept: String,
}

impl Gone {
    /// The note Windows keeps beside it.
    fn note(&self) -> String {
        let name = leaf(&self.kept);
        join(parent(&self.kept), &format!("$I{}", &name[2..]))
    }
}

/// What one note says: size, time, and the path it came from.
fn read_note(bytes: &[u8]) -> Option<(u64, u64, String)> {
    let number = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    let (version, size, deleted) = (number(0)?, number(8)?, number(16)?);
    let text = match version {
        1 => bytes.get(24..)?,
        2 => {
            let length = u32::from_le_bytes(bytes.get(24..28)?.try_into().ok()?) as usize;
            bytes.get(28..(28 + length * 2).min(bytes.len()))?
        }
        _ => return None,
    };
    let units: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    let from = String::from_utf16_lossy(&units);
    (from.len() > 3).then_some((size, deleted, from))
}

/// Everything in the Recycle Bin of the person at this PC, on every disk.
pub fn list() -> Vec<Gone> {
    let mut found = Vec::new();
    let disks = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
    for letter in (0..26u8).filter(|i| disks & (1 << i) != 0) {
        let bins = format!("{}:\\$Recycle.Bin", (b'A' + letter) as char);
        // One folder for each person. Only one's own can be read, so the others fall away by themselves.
        let Ok(people) = std::fs::read_dir(&bins) else { continue };
        for person in people.flatten() {
            let Ok(notes) = std::fs::read_dir(person.path()) else { continue };
            for note in notes.flatten() {
                let name = note.file_name().to_string_lossy().to_string();
                if !name.starts_with("$I") || name.len() < 3 {
                    continue;
                }
                let folder = person.path().to_string_lossy().to_string();
                let kept = join(&folder, &format!("$R{}", &name[2..]));
                let Some(about) = std::fs::metadata(&kept).ok() else { continue };
                let Some((size, deleted, from)) = std::fs::read(note.path()).ok().and_then(|b| read_note(&b)) else { continue };
                found.push(Gone { from, size, deleted, folder: about.is_dir(), kept });
            }
        }
    }
    found.sort_by(|a, b| b.deleted.cmp(&a.deleted));
    found
}

/// Those of the bin that came from these places and were deleted at these times, so that of two with the same
/// name the one meant is found. A time of 0 is "not known": then the one deleted last.
pub fn find(from: &[(String, u64)]) -> Vec<Gone> {
    let mut all = list();
    let mut found = Vec::new();
    for (path, deleted) in from {
        if let Some(at) = all.iter().position(|g| same_path(&g.from, path) && (*deleted == 0 || g.deleted == *deleted)) {
            found.push(all.remove(at));
        }
    }
    found
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHUpdateRecycleBinIcon();
}

/// The picture of the bin on the desktop, full or empty, follows.
fn tell_windows() {
    unsafe { SHUpdateRecycleBinIcon() }
}

/// Puts them back where they were. Where something with that name is there by now, the restored one gets a number.
/// Answers where each one is now.
pub fn restore(what: &[Gone]) -> io::Result<Vec<String>> {
    let mut back = Vec::new();
    let mut failed = None;
    for gone in what {
        let folder = parent(&gone.from);
        let name = leaf(&gone.from);
        let (stem, extension) = if gone.folder { (name, "") } else { (stem(name), extension_of(name)) };
        let one = || -> io::Result<String> {
            std::fs::create_dir_all(crate::archive::open_path(folder))?;
            let to = free_name(folder, stem, extension);
            std::fs::rename(crate::archive::open_path(&gone.kept), crate::archive::open_path(&to))?;
            _ = std::fs::remove_file(gone.note());
            Ok(to)
        };
        match one() {
            Ok(to) => back.push(to),
            Err(e) => failed = Some(e),
        }
    }
    tell_windows();
    match failed {
        Some(e) if back.is_empty() => Err(e),
        _ => Ok(back),
    }
}

/// Deletes them for good. This cannot be taken back: ask before calling it.
pub fn destroy(what: &[Gone]) -> io::Result<()> {
    let mut failed = None;
    for gone in what {
        let path = crate::archive::open_path(&gone.kept);
        let done = if gone.folder { std::fs::remove_dir_all(&path) } else { erase(&gone.kept).map_err(io::Error::from) };
        match done {
            Ok(()) => _ = std::fs::remove_file(gone.note()),
            Err(e) => failed = Some(e),
        }
    }
    tell_windows();
    failed.map_or(Ok(()), Err)
}
