//! Archives that are locked with a password: the passwords that were typed, and the reading behind them.
//! A ZIP is read as it comes, piece by piece. A RAR is shown to the RAR reader as if it had never been locked: its
//! headers are written anew without the lock, and its data is unlocked while it is read.
//! Nothing here asks anything of Windows, so it can be tried anywhere.
use aes::cipher::{Block, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use hmac::{Hmac, Mac};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Mutex;

/// The passwords that were typed, by the path of the archive. In memory only, until Kept ends.
static KEYS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

pub fn key(path: &str) -> Option<String> {
    let path = path.to_lowercase();
    KEYS.lock().unwrap().iter().find(|k| k.0 == path).map(|k| k.1.clone())
}

/// Keeps a password, or forgets it.
pub fn keep(path: &str, word: Option<&str>) {
    let path = path.to_lowercase();
    let mut keys = KEYS.lock().unwrap();
    keys.retain(|k| k.0 != path);
    if let Some(word) = word {
        keys.push((path, word.to_string()));
    }
}

/// The archive wants a password, or another one.
pub fn wrong() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "this archive is locked with a password")
}

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "this archive is damaged")
}

fn hmac_sha1(key: &[u8]) -> Hmac<Sha1> {
    Hmac::<Sha1>::new_from_slice(key).expect("any length is a key")
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut m = Hmac::<Sha256>::new_from_slice(key).expect("any length is a key");
    m.update(data);
    m.finalize().into_bytes().into()
}

// ---------------------------------------------------------------- ZIP

/// The old lock of ZIP files. It is weak, but it is what Windows and most programs write.
struct Old<R> {
    from: R,
    keys: [u32; 3],
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}
static CRC: [u32; 256] = crc_table();

fn crc_step(crc: u32, byte: u8) -> u32 {
    CRC[((crc ^ byte as u32) & 255) as usize] ^ (crc >> 8)
}

/// The usual sum over some bytes, going on from `sum`.
fn crc32(sum: u32, bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!sum, |c, b| crc_step(c, *b))
}

impl<R> Old<R> {
    fn turn(&mut self, plain: u8) {
        self.keys[0] = crc_step(self.keys[0], plain);
        self.keys[1] = self.keys[1].wrapping_add(self.keys[0] & 255).wrapping_mul(134_775_813).wrapping_add(1);
        self.keys[2] = crc_step(self.keys[2], (self.keys[1] >> 24) as u8);
    }
    fn plain(&mut self, byte: u8) -> u8 {
        let t = (self.keys[2] | 2) & 0xFFFF;
        let plain = byte ^ (t.wrapping_mul(t ^ 1) >> 8) as u8;
        self.turn(plain);
        plain
    }
}
impl<R: Read> Read for Old<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(to)?;
        for b in &mut to[..n] {
            *b = self.plain(*b);
        }
        Ok(n)
    }
}

/// Bytes locked the old way. `check` is the byte that the first twelve must end in.
pub fn zip_old<R: Read>(from: R, word: &str, check: u8) -> io::Result<impl Read> {
    let mut old = Old { from, keys: [0x1234_5678, 0x2345_6789, 0x3456_7890] };
    word.bytes().for_each(|b| old.turn(b));
    let mut head = [0u8; 12];
    old.read_exact(&mut head)?;
    if head[11] == check { Ok(old) } else { Err(wrong()) }
}

enum Aes {
    Small(aes::Aes128),
    Middle(aes::Aes192),
    Large(aes::Aes256),
}
impl Aes {
    fn new(key: &[u8]) -> Aes {
        match key.len() {
            16 => Aes::Small(aes::Aes128::new_from_slice(key).expect("16")),
            24 => Aes::Middle(aes::Aes192::new_from_slice(key).expect("24")),
            _ => Aes::Large(aes::Aes256::new_from_slice(key).expect("32")),
        }
    }
    fn lock(&self, block: &mut [u8; 16]) {
        let mut b: Block<aes::Aes128> = (*block).into();
        match self {
            Aes::Small(a) => a.encrypt_block(&mut b),
            Aes::Middle(a) => a.encrypt_block(&mut b),
            Aes::Large(a) => a.encrypt_block(&mut b),
        }
        *block = b.into();
    }
    fn unlock(&self, block: &mut [u8; 16]) {
        let mut b: Block<aes::Aes128> = (*block).into();
        match self {
            Aes::Small(a) => a.decrypt_block(&mut b),
            Aes::Middle(a) => a.decrypt_block(&mut b),
            Aes::Large(a) => a.decrypt_block(&mut b),
        }
        *block = b.into();
    }
    /// Unlocks whole blocks that hang together; `before` is the locked block in front of them.
    fn unlock_chain(&self, data: &mut [u8], mut before: [u8; 16]) {
        for piece in data.as_chunks_mut::<16>().0 {
            let locked = *piece;
            self.unlock(piece);
            piece.iter_mut().zip(before).for_each(|(p, b)| *p ^= b);
            before = locked;
        }
    }
}

/// The new lock of ZIP files, as WinZip, 7-Zip and WinRAR write it.
struct New<R> {
    from: R,
    left: u64,
    aes: Aes,
    count: u128,
    pad: [u8; 16],
    used: usize,
    sum: Option<Hmac<Sha1>>,
}
impl<R: Read> Read for New<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let room = to.len().min(self.left.min(1 << 30) as usize);
        let n = self.from.read(&mut to[..room])?;
        if n == 0 && room > 0 {
            return Err(damaged());
        }
        self.left -= n as u64;
        if let Some(sum) = &mut self.sum {
            sum.update(&to[..n]);
        }
        for b in &mut to[..n] {
            if self.used == 16 {
                self.count += 1;
                self.pad = self.count.to_le_bytes();
                self.aes.lock(&mut self.pad);
                self.used = 0;
            }
            *b ^= self.pad[self.used];
            self.used += 1;
        }
        // Behind the last byte stands a sum over all that was locked.
        if self.left == 0
            && let Some(sum) = self.sum.take()
        {
            let mut there = [0u8; 10];
            self.from.read_exact(&mut there)?;
            if sum.finalize().into_bytes()[..10] != there {
                return Err(damaged());
            }
        }
        Ok(n)
    }
}

/// Bytes locked the new way. `strength` is 1, 2 or 3; `packed` counts everything, the lock's own bytes too.
pub fn zip_new<R: Read>(mut from: R, word: &str, strength: u8, packed: u64) -> io::Result<impl Read> {
    let long = 8 + 8 * strength.clamp(1, 3) as usize;
    let mut head = vec![0u8; long / 2 + 2];
    from.read_exact(&mut head)?;
    let left = packed.checked_sub(head.len() as u64 + 10).ok_or_else(damaged)?;
    let mut keys = Vec::new();
    let mut part = 1u32;
    while keys.len() < 2 * long + 2 {
        let mut mac = hmac_sha1(word.as_bytes());
        mac.update(&head[..long / 2]);
        mac.update(&part.to_be_bytes());
        let mut u: [u8; 20] = mac.finalize().into_bytes().into();
        let mut all = u;
        for _ in 1..1000 {
            let mut mac = hmac_sha1(word.as_bytes());
            mac.update(&u);
            u = mac.finalize().into_bytes().into();
            all.iter_mut().zip(u).for_each(|(a, b)| *a ^= b);
        }
        keys.extend_from_slice(&all);
        part += 1;
    }
    if keys[2 * long..2 * long + 2] != head[long / 2..] {
        return Err(wrong());
    }
    Ok(New { from, left, aes: Aes::new(&keys[..long]), count: 0, pad: [0; 16], used: 16, sum: Some(hmac_sha1(&keys[long..2 * long])) })
}

// ---------------------------------------------------------------- RAR

/// A stretch of the unlocked archive.
enum Piece {
    /// Written anew here.
    Here(Vec<u8>),
    /// As it stands in the file, from this place.
    There(u64),
    /// Locked in the file, from this place: with which key, and what stands before its first block.
    Locked(u64, usize, [u8; 16]),
}

/// A RAR as it would be without its lock.
pub struct Unlocked<R> {
    from: R,
    /// Where each stretch begins and how long it is.
    pieces: Vec<(u64, u64, Piece)>,
    keys: Vec<Aes>,
    at: u64,
    long: u64,
    /// For each file, by its place in the list: its sum, turned with the password, and what it was turned with.
    pub sums: HashMap<usize, (u32, [u8; 32])>,
}

impl<R: Read + Seek> Unlocked<R> {
    fn new(from: R) -> Self {
        Unlocked { from, pieces: Vec::new(), keys: Vec::new(), at: 0, long: 0, sums: HashMap::new() }
    }
    fn add(&mut self, long: u64, piece: Piece) {
        if long > 0 {
            self.pieces.push((self.long, long, piece));
            self.long += long;
        }
    }
    fn write(&mut self, bytes: Vec<u8>) {
        self.add(bytes.len() as u64, Piece::Here(bytes));
    }
    fn bytes_at(&mut self, at: u64, long: usize) -> io::Result<Vec<u8>> {
        let mut out = vec![0u8; long];
        self.from.seek(SeekFrom::Start(at))?;
        self.from.read_exact(&mut out)?;
        Ok(out)
    }
    /// A little out of the locked data at `at`, unlocked.
    fn peek(&mut self, at: u64, key: usize, first: &[u8; 16], within: u64, long: usize) -> io::Result<Vec<u8>> {
        let (block, skip) = (within / 16, (within % 16) as usize);
        let before = if block > 0 { self.bytes_at(at + block * 16 - 16, 16)?.try_into().expect("16") } else { *first };
        let mut data = self.bytes_at(at + block * 16, (skip + long).next_multiple_of(16))?;
        self.keys[key].unlock_chain(&mut data, before);
        Ok(data[skip..skip + long].to_vec())
    }
    /// How long the packed data of a RAR 5 file really is. It is filled up to whole blocks for the lock, and the
    /// reader would take the filling for more data. The data says of its last part that it is the last.
    fn exact(&mut self, at: u64, key: usize, first: &[u8; 16], packed: u64) -> io::Result<u64> {
        let mut within = 0;
        while within + 3 <= packed {
            let head = self.peek(at, key, first, within, 5.min(packed - within) as usize)?;
            let more = (head[0] >> 3 & 3) as usize + 1;
            if more > 3 || head.len() < 2 + more {
                break;
            }
            let long = head[2..2 + more].iter().rev().fold(0, |all, b| all << 8 | *b as u64);
            within += (2 + more) as u64 + long;
            if head[0] & 0x40 != 0 {
                return Ok(within.min(packed));
            }
        }
        Ok(packed)
    }
}

/// Whether the sum of an unpacked file is the one that was turned with the password. True where none was kept.
pub fn sum_fits(sums: &HashMap<usize, (u32, [u8; 32])>, file: usize, sum: u32) -> bool {
    sums.get(&file).is_none_or(|(there, with)| hmac_sha256(with, &sum.to_le_bytes()).as_chunks::<4>().0.iter().fold(0, |all, b| all ^ u32::from_le_bytes(*b)) == *there)
}

impl<R: Read + Seek> Read for Unlocked<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.long || to.is_empty() {
            return Ok(0);
        }
        let i = self.pieces.partition_point(|p| p.0 <= self.at) - 1;
        let (begin, long, piece) = &self.pieces[i];
        let within = self.at - begin;
        let room = (long - within).min(to.len() as u64) as usize;
        let n = match piece {
            Piece::Here(bytes) => {
                to[..room].copy_from_slice(&bytes[within as usize..within as usize + room]);
                room
            }
            Piece::There(at) => {
                self.from.seek(SeekFrom::Start(at + within))?;
                self.from.read(&mut to[..room])?
            }
            Piece::Locked(at, key, first) => {
                // Whole blocks are read, with the one in front of them.
                let (block, skip) = (within / 16, (within % 16) as usize);
                let want = (skip + room).div_ceil(16).min(1 << 14) * 16;
                let mut before = *first;
                let mut data = vec![0u8; want];
                if block > 0 {
                    self.from.seek(SeekFrom::Start(at + block * 16 - 16))?;
                    self.from.read_exact(&mut before)?;
                } else {
                    self.from.seek(SeekFrom::Start(*at))?;
                }
                self.from.read_exact(&mut data)?;
                self.keys[*key].unlock_chain(&mut data, before);
                let n = room.min(want - skip);
                to[..n].copy_from_slice(&data[skip..skip + n]);
                n
            }
        };
        self.at += n as u64;
        Ok(n)
    }
}

impl<R> Seek for Unlocked<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.long.checked_add_signed(by),
        };
        self.at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

const RAR4: &[u8] = b"Rar!\x1a\x07\x00";
const RAR5: &[u8] = b"Rar!\x1a\x07\x01\x00";

/// The RAR without its lock. Says `wrong` where it can tell already that the password is not the right one; for an
/// older RAR only the sums of its files tell.
/// `exact` is for unpacking: it looks through the packed data, which a mere list does not need.
pub fn rar<R: Read + Seek>(from: R, word: &str, exact: bool) -> io::Result<Unlocked<R>> {
    let mut out = Unlocked::new(from);
    let all = out.from.seek(SeekFrom::End(0))?;
    let head = out.bytes_at(0, 8.min(all) as usize)?;
    if head == RAR5 {
        rar5(&mut out, word, all, exact)?;
    } else if head.starts_with(RAR4) {
        rar4(&mut out, word, all)?;
    } else {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    Ok(out)
}

/// A number as RAR writes it: seven bits in each byte.
fn number(b: &[u8], at: &mut usize) -> io::Result<u64> {
    let mut v = 0u64;
    for k in 0..10 {
        let byte = *b.get(*at).ok_or_else(damaged)?;
        *at += 1;
        v |= ((byte & 127) as u64) << (7 * k).min(63);
        if byte & 128 == 0 {
            return Ok(v);
        }
    }
    Err(damaged())
}
fn put(to: &mut Vec<u8>, mut v: u64) {
    while v > 127 {
        to.push(v as u8 | 128);
        v >>= 7;
    }
    to.push(v as u8);
}
fn bytes<const N: usize>(b: &[u8], at: &mut usize) -> io::Result<[u8; N]> {
    let got = b.get(*at..*at + N).ok_or_else(damaged)?;
    *at += N;
    Ok(got.try_into().expect("N"))
}

/// What a RAR 5 makes of a password: the key, what sums are turned with, and eight bytes to tell whether it is right.
fn stretch5(word: &str, salt: &[u8; 16], rounds: u8) -> ([u8; 32], [u8; 32], [u8; 8]) {
    let begun = Hmac::<Sha256>::new_from_slice(word.as_bytes()).expect("any length is a key");
    let turn = |data: &[u8]| -> [u8; 32] {
        let mut m = begun.clone();
        m.update(data);
        m.finalize().into_bytes().into()
    };
    let mut first = salt.to_vec();
    first.extend_from_slice(&[0, 0, 0, 1]);
    let mut u = turn(&first);
    let mut all = u;
    let mut found = [[0u8; 32]; 3];
    for (i, more) in [(1u32 << rounds) - 1, 16, 16].into_iter().enumerate() {
        for _ in 0..more {
            u = turn(&u);
            all.iter_mut().zip(u).for_each(|(a, b)| *a ^= b);
        }
        found[i] = all;
    }
    let mut check = [0u8; 8];
    found[2].iter().enumerate().for_each(|(i, b)| check[i % 8] ^= b);
    (found[0], found[1], check)
}

fn rar5<R: Read + Seek>(out: &mut Unlocked<R>, word: &str, all: u64, exact: bool) -> io::Result<()> {
    type Stretched = ([u8; 32], [u8; 32], [u8; 8]);
    let mut known: HashMap<([u8; 16], u8), (usize, Stretched)> = HashMap::new();
    let mut stretched = |out: &mut Unlocked<R>, salt: [u8; 16], rounds: u8| -> io::Result<(usize, Stretched)> {
        if rounds > 24 {
            return Err(io::Error::from(io::ErrorKind::Unsupported)); // it would take minutes, and no program writes it
        }
        Ok(*known.entry((salt, rounds)).or_insert_with(|| {
            let made = stretch5(word, &salt, rounds);
            out.keys.push(Aes::new(&made.0));
            (out.keys.len() - 1, made)
        }))
    };
    // The eight bytes that tell, with a sum of their own behind them.
    let fits = |there: [u8; 12], check: &[u8; 8]| Sha256::digest(&there[..8])[..4] != there[8..] || there[..8] == *check;
    out.write(RAR5.to_vec());
    let mut at = 8u64;
    let mut names: Option<usize> = None; // the key of the headers, where these are locked too
    let mut files = 0usize;
    while at + 7 < all {
        // One header, as it is without its lock.
        let (head, after) = if let Some(key) = names {
            let before: [u8; 16] = out.bytes_at(at, 16)?.try_into().expect("16");
            let mut first = out.bytes_at(at + 16, 16)?;
            out.keys[key].unlock_chain(&mut first, before);
            let mut i = 4;
            let long = i as u64 + number(&first, &mut i)?;
            let long = (long + (i - 4) as u64).next_multiple_of(16);
            if long > 1 << 22 {
                return Err(wrong());
            }
            let mut head = out.bytes_at(at + 16, long as usize)?;
            out.keys[key].unlock_chain(&mut head, before);
            (head, at + 16 + long)
        } else {
            let first = out.bytes_at(at, 14.min(all - at) as usize)?;
            let mut i = 4;
            let long = number(&first, &mut i)?;
            if long > 1 << 22 {
                return Err(damaged());
            }
            (out.bytes_at(at, i + long as usize)?, at + i as u64 + long)
        };
        let mut i = 4;
        let long = number(&head, &mut i)? as usize;
        let body = head.get(i..i + long).ok_or_else(damaged)?;
        if crc32(0, &head[4..i + long]) != u32::from_le_bytes(head[..4].try_into().expect("4")) {
            return Err(if names.is_some() { wrong() } else { damaged() });
        }
        let mut i = 0;
        let (kind, mut flags) = (number(body, &mut i)?, number(body, &mut i)?);
        let extra = if flags & 1 != 0 { number(body, &mut i)? as usize } else { 0 };
        let packed = if flags & 2 != 0 { number(body, &mut i)? } else { 0 };
        let split = body.len().checked_sub(extra).filter(|s| *s >= i).ok_or_else(damaged)?;
        let (mut fields, extra) = (body[i..split].to_vec(), &body[split..]);
        at = after.checked_add(packed).ok_or_else(damaged)?;
        if kind == 4 {
            let mut i = 0;
            let (_, with) = (number(&fields, &mut i)?, number(&fields, &mut i)?);
            let [rounds] = bytes::<1>(&fields, &mut i)?;
            let salt = bytes::<16>(&fields, &mut i)?;
            let (key, made) = stretched(out, salt, rounds)?;
            if with & 1 != 0 && !fits(bytes::<12>(&fields, &mut i)?, &made.2) {
                return Err(wrong());
            }
            names = Some(key);
            continue;
        }
        if kind == 5 {
            break;
        }
        if kind != 2 {
            if kind == 1 {
                write5(out, kind, flags & !3, &fields, &[], 0);
            }
            continue; // comments, a list for quick opening and what mends an archive: none of it is needed
        }
        // A file: the record of its lock is taken out, and its data unlocked on the way.
        let mut rest = Vec::new();
        let mut lock: Option<(usize, [u8; 16])> = None;
        let mut turned: Option<[u8; 32]> = None;
        let mut i = 0;
        while i < extra.len() {
            let from = i;
            let long = number(extra, &mut i)? as usize;
            let record = extra.get(i..i + long).ok_or_else(damaged)?;
            i += long;
            let mut r = 0;
            if number(record, &mut r)? != 1 {
                rest.push(&extra[from..i]);
                continue;
            }
            let (version, with) = (number(record, &mut r)?, number(record, &mut r)?);
            if version != 0 {
                return Err(io::Error::from(io::ErrorKind::Unsupported));
            }
            let [rounds] = bytes::<1>(record, &mut r)?;
            let (salt, first) = (bytes::<16>(record, &mut r)?, bytes::<16>(record, &mut r)?);
            let (key, made) = stretched(out, salt, rounds)?;
            if with & 1 != 0 && !fits(bytes::<12>(record, &mut r)?, &made.2) {
                return Err(wrong());
            }
            lock = Some((key, first));
            turned = (with & 2 != 0).then_some(made.1);
        }
        let mut long = packed;
        if let Some((key, first)) = lock {
            if flags & 0x18 != 0 {
                return Err(io::Error::from(io::ErrorKind::Unsupported)); // it goes on in another file
            }
            let mut i = 0;
            let (how, size, _) = (number(&fields, &mut i)?, number(&fields, &mut i)?, number(&fields, &mut i)?);
            if how & 2 != 0 {
                i += 4;
            }
            let sum_at = i;
            if how & 4 != 0 {
                i += 4;
            }
            if number(&fields, &mut i)? >> 7 & 7 == 0 {
                long = size.min(packed); // not packed, only filled up to whole blocks
            } else if exact {
                long = out.exact(after, key, &first, packed)?;
            }
            if let Some(with) = turned {
                // The sums are turned with the password as well, and the reader would not know them.
                rest.retain(|r| {
                    let mut i = 0;
                    number(r, &mut i).is_ok() && number(r, &mut i).is_ok_and(|kind| kind != 2)
                });
                if how & 4 != 0 {
                    let sum = bytes::<4>(&fields, &mut sum_at.clone())?;
                    out.sums.insert(files, (u32::from_le_bytes(sum), with));
                    fields.drain(sum_at..sum_at + 4);
                    fields[0] &= !4; // the flags of a file fit in its first byte
                }
            }
            flags |= 2;
            write5(out, kind, flags & !1, &fields, &rest.concat(), long);
            out.add(long, Piece::Locked(after, key, first));
        } else {
            write5(out, kind, flags & !1, &fields, &rest.concat(), long);
            out.add(long, Piece::There(after));
        }
        files += 1;
    }
    Ok(())
}

fn write5<R: Read + Seek>(out: &mut Unlocked<R>, kind: u64, flags: u64, fields: &[u8], extra: &[u8], data: u64) {
    let mut body = Vec::new();
    put(&mut body, kind);
    put(&mut body, flags | !extra.is_empty() as u64);
    if !extra.is_empty() {
        put(&mut body, extra.len() as u64);
    }
    if flags & 2 != 0 {
        put(&mut body, data);
    }
    body.extend_from_slice(fields);
    body.extend_from_slice(extra);
    let mut head = Vec::new();
    put(&mut head, body.len() as u64);
    head.extend_from_slice(&body);
    let mut whole = crc32(0, &head).to_le_bytes().to_vec();
    whole.extend_from_slice(&head);
    out.write(whole);
}

/// What an older RAR makes of a password: the key, and what stands before the first block.
fn stretch4(word: &str, salt: &[u8]) -> ([u8; 16], [u8; 16]) {
    let mut seed: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
    seed.extend_from_slice(salt);
    let (mut sum, mut first) = (Sha1::new(), [0u8; 16]);
    for i in 0..0x40000u32 {
        sum.update(&seed);
        sum.update(&i.to_le_bytes()[..3]);
        if i % 0x4000 == 0 {
            first[(i / 0x4000) as usize] = sum.clone().finalize()[19];
        }
    }
    let end = sum.finalize();
    (std::array::from_fn(|i| end[i / 4 * 4 + 3 - i % 4]), first)
}

fn rar4<R: Read + Seek>(out: &mut Unlocked<R>, word: &str, all: u64) -> io::Result<()> {
    let mut known: HashMap<[u8; 8], (usize, [u8; 16])> = HashMap::new();
    let mut stretched = |out: &mut Unlocked<R>, salt: [u8; 8]| {
        *known.entry(salt).or_insert_with(|| {
            let (key, first) = stretch4(word, &salt);
            out.keys.push(Aes::new(&key));
            (out.keys.len() - 1, first)
        })
    };
    let two = |b: &[u8], at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
    let four = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let write = |out: &mut Unlocked<R>, mut head: Vec<u8>| {
        let long = head.len() as u16;
        head[5..7].copy_from_slice(&long.to_le_bytes());
        let sum = crc32(0, &head[2..]) as u16;
        head[..2].copy_from_slice(&sum.to_le_bytes());
        out.write(head);
    };
    out.write(RAR4.to_vec());
    let mut at = 7u64;
    let mut names = false;
    while at + 7 <= all {
        let (head, after) = if names {
            if at + 24 > all {
                break;
            }
            let (key, first) = {
                let salt = out_salt(out, at)?;
                stretched(out, salt)
            };
            let mut lead = out.bytes_at(at + 8, 16)?;
            out.keys[key].unlock_chain(&mut lead, first);
            let long = two(&lead, 5) as u64;
            if long < 7 {
                return Err(wrong());
            }
            let whole = long.next_multiple_of(16);
            let mut head = out.bytes_at(at + 8, whole as usize).map_err(|_| wrong())?;
            out.keys[key].unlock_chain(&mut head, first);
            head.truncate(long as usize);
            if crc32(0, &head[2..]) as u16 != two(&head, 0) {
                return Err(wrong());
            }
            (head, at + 8 + whole)
        } else {
            let lead = out.bytes_at(at, 7)?;
            let long = two(&lead, 5) as u64;
            if long < 7 {
                return Err(damaged());
            }
            (out.bytes_at(at, long as usize)?, at + long)
        };
        let (kind, flags) = (head[2], two(&head, 3));
        match kind {
            0x73 => {
                if head.len() < 13 {
                    return Err(damaged());
                }
                names = flags & 0x80 != 0;
                let mut head = head;
                // The lock and a comment inside the header are taken out.
                head.truncate(13);
                head[3..5].copy_from_slice(&(flags & !(0x80 | 0x02 | 0x200)).to_le_bytes());
                write(out, head);
                at = after;
            }
            0x74 | 0x7A => {
                if head.len() < 32 {
                    return Err(damaged());
                }
                let large = flags & 0x100 != 0 && head.len() >= 40;
                let high = |i| if large { (four(&head, i) as u64) << 32 } else { 0 };
                let (packed, size) = (four(&head, 7) as u64 | high(32), four(&head, 11) as u64 | high(36));
                at = after.checked_add(packed).ok_or_else(damaged)?;
                if kind == 0x7A {
                    continue;
                }
                if flags & 4 == 0 {
                    write(out, head);
                    out.add(packed, Piece::There(after));
                    continue;
                }
                let salt_at = if large { 40 } else { 32 } + two(&head, 26) as usize;
                if head[24] < 29 || flags & 0x400 == 0 || flags & 3 != 0 {
                    return Err(io::Error::from(io::ErrorKind::Unsupported)); // the lock of the 1990s, or in many parts
                }
                let salt = bytes::<8>(&head, &mut salt_at.clone())?;
                let (key, first) = stretched(out, salt);
                let long = if head[25] == 0x30 { size.min(packed) } else { packed };
                let mut head = head;
                head.drain(salt_at..salt_at + 8);
                head[3..5].copy_from_slice(&(flags & !0x404).to_le_bytes());
                head[7..11].copy_from_slice(&(long as u32).to_le_bytes());
                if large {
                    head[32..36].copy_from_slice(&((long >> 32) as u32).to_le_bytes());
                }
                write(out, head);
                out.add(long, Piece::Locked(after, key, first));
            }
            0x7B => break,
            _ => {
                let more = if flags & 0x8000 != 0 && head.len() >= 11 { four(&head, 7) as u64 } else { 0 };
                at = after + more;
            }
        }
    }
    Ok(())
}

fn out_salt<R: Read + Seek>(out: &mut Unlocked<R>, at: u64) -> io::Result<[u8; 8]> {
    Ok(out.bytes_at(at, 8)?.try_into().expect("8"))
}
