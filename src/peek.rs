//! What a file looks like before it is opened: at the side of the list, and large with the space bar.
//! Only the file itself shows. Its details come with the small "i".
use crate::app::*;
use crate::base::*;
use crate::files::*;
use crate::look::*;
use crate::window::*;
use crate::words::tr;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed},
};

/// Files that are read as words.
const WORDS: [&str; 40] = [
    ".txt", ".md", ".json", ".xml", ".csv", ".log", ".ini", ".css", ".js", ".ts", ".jsx", ".tsx", ".html", ".htm", ".rs", ".py", ".c", ".h", ".cpp", ".cs", ".java", ".go", ".php", ".rb", ".sh", ".yml", ".yaml", ".toml", ".bat", ".cmd",
    ".ps1", ".srt", ".vtt", ".sql", ".cfg", ".conf", ".gitignore", ".env", ".tex", ".rtf",
];

/// A text file that is previewed: all of it, cut into lines that fit the room. A thread reads and cuts it.
#[derive(Default)]
pub struct Words {
    pub key: String,
    pub lines: Vec<String>,
    /// How many letters fit in a line, for which `lines` was cut. 0: nothing has come yet.
    pub fit: usize,
    /// What was asked for last.
    pub asked: usize,
    pub scroll: f32,
    pub cut: bool,
}

/// What the threads have read, each with the file it is of and how many letters fit in its lines.
static READ: Mutex<Vec<(String, usize, Vec<String>)>> = Mutex::new(Vec::new());

/// A text file, whatever way its letters are stored. Up to 8 MB of it, which is far more than anyone scrolls through.
pub fn words_of(path: &str) -> String {
    use std::io::Read;
    let mut data = Vec::new();
    if let Ok(file) = std::fs::File::open(crate::archive::open_path(path)) {
        _ = file.take(8 << 20).read_to_end(&mut data);
    }
    letters_of(&data).replace('\t', "    ").replace('\r', "")
}

/// The letters behind these bytes. Older files, and very many subtitles, are stored in the letters of one language only.
pub fn letters_of(data: &[u8]) -> String {
    use windows::Win32::Globalization::{MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
    let wide = |order: fn([u8; 2]) -> u16| String::from_utf16_lossy(&data[2..].chunks_exact(2).map(|p| order([p[0], p[1]])).collect::<Vec<u16>>());
    if data.starts_with(&[0xFF, 0xFE]) {
        return wide(u16::from_le_bytes);
    }
    if data.starts_with(&[0xFE, 0xFF]) {
        return wide(u16::from_be_bytes);
    }
    let data = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    let broken = match std::str::from_utf8(data) {
        Ok(text) => return text.into(),
        // Only the last letter is cut in two, as not all of a long file was read.
        Err(e) if e.error_len().is_none() => 0,
        Err(_) => data.utf8_chunks().filter(|c| !c.invalid().is_empty()).count(),
    };
    let high = data.iter().filter(|b| **b >= 0x80).count();
    if broken * 4 < high {
        return String::from_utf8_lossy(data).into_owned(); // UTF-8 with a fault here and there
    }
    // Words made mostly of such letters are Arabic; a few among plain ones are those this PC is set to.
    let plain = data.iter().filter(|b| b.is_ascii_alphabetic()).count();
    let page = if data.iter().filter(|b| **b >= 0xC0).count() * 10 > plain * 3 { 1256 } else { 0 };
    let mut out = vec![0u16; data.len()];
    let n = unsafe { MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), data, Some(&mut out)) };
    String::from_utf16_lossy(&out[..n.max(0) as usize])
}

/// Whether the large look has a thin bar with the name above what it shows, or a card that says the name itself.
pub(crate) fn has_bar(path: &str, item: &Item, w: &Window) -> bool {
    let name = item.name.as_str();
    !item.folder() && (is_pdf(name) || is_words(name) || crate::layout::shows(name) || w.shows_font(path, item) || w.shows_setup(path, item))
}

pub fn is_words(name: &str) -> bool {
    crate::office::is(name) || WORDS.contains(&extension(name).as_str())
}

/// Cuts a text into lines of at most `fit` letters, at a space where there is one.
pub fn lines_of(all: &str, fit: usize) -> Vec<String> {
    let fit = fit.max(8);
    let mut lines = Vec::new();
    for line in all.split('\n') {
        let letters: Vec<char> = line.chars().collect();
        if letters.len() <= fit {
            lines.push(line.to_string());
            continue;
        }
        let mut from = 0;
        while from < letters.len() {
            let mut to = (from + fit).min(letters.len());
            if to < letters.len()
                && let Some(space) = letters[from..to].iter().rposition(|c| *c == ' ').filter(|s| *s > fit / 2)
            {
                to = from + space + 1;
            }
            lines.push(letters[from..to].iter().collect());
            from = to;
        }
    }
    lines
}

impl Window {
    /// A text file on a sheet of paper: every line of it, and the wheel moves through them.
    fn paint_words(&self, path: &str, item: &Item, r: Rect) {
        let (c, look) = (&self.canvas, &self.look);
        // With the window's own number: what was read for another window is left to it.
        let own = format!("{}|", self.hwnd.0 as isize);
        let key = format!("{own}{path}|{}|{}", item.modified, item.size);
        let mut w = self.peek_words.borrow_mut();
        if w.key != key {
            *w = Words { key: key.clone(), cut: item.size > 8 << 20 && !crate::office::is(&item.name), ..Default::default() };
        }
        c.fill(r, look.field, look.radius);
        c.stroke(r, look.field_line, look.radius, 1.);
        let inner = r.inset(14., 10.);
        let fit = (inner.w() / (c.measure("abcdefghij klmnopqrst", Font::Small) / 21.) * 0.94) as usize;
        if let Ok(mut read) = READ.lock() {
            for (of, fit, lines) in read.extract_if(.., |x| x.0.starts_with(&own)) {
                // One that was cut for a width of before may come last.
                if of == key && (fit == w.asked || w.fit == 0) {
                    (w.fit, w.lines) = (fit, lines);
                }
            }
        }
        if w.asked != fit {
            // While a new one is cut for another width, the old lines stay.
            w.asked = fit;
            let (path, key, window) = (path.to_string(), key.clone(), self.win());
            std::thread::spawn(move || {
                let all = if crate::office::is(&path) { crate::office::text(&path).unwrap_or_default() } else { words_of(&path) };
                let lines = if all.trim().is_empty() { Vec::new() } else { lines_of(&all, fit) };
                if let Ok(mut read) = READ.lock() {
                    read.push((key, fit, lines));
                }
                unsafe { _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(window.hwnd()), None, false) }
            });
        }
        if w.lines.is_empty() {
            if w.fit > 0 {
                c.text_in(if crate::office::is(&item.name) && item.size > 0 { tr("No words found in this file") } else { tr("This file is empty") }, inner, Font::Small, look.faint, Align::Center, false);
            } else if item.size > 1 << 20 || far(path) {
                c.text_in(tr("Loading\u{2026}"), inner, Font::Small, look.faint, Align::Center, false);
            }
            return;
        }
        const ROW: f32 = 18.;
        let tall = w.lines.len() as f32 * ROW + if w.cut { 30. } else { 0. };
        w.scroll = w.scroll.clamp(0., (tall - inner.h()).max(0.));
        c.push(inner);
        let first = (w.scroll / ROW) as usize;
        for (i, line) in w.lines.iter().enumerate().skip(first).take((inner.h() / ROW) as usize + 2) {
            let y = inner.t + i as f32 * ROW - w.scroll;
            if !line.is_empty() {
                c.text_in(line, rect(inner.l, y, inner.r, y + ROW), Font::Small, look.text, Align::Left, false);
            }
        }
        c.pop();
        if tall > inner.h() {
            let top = r.t + 2. + w.scroll / tall * (r.h() - 4.);
            c.fill(rect(r.r - 5., top, r.r - 2., top + (r.h() - 4.) * inner.h() / tall), look.faint, 2.);
        }
        self.add(Hot::Pages, r, 0, "");
    }

    /// The file itself in this room. Answers its dimensions and colours where it is a picture.
    pub(crate) fn paint_peek(&self, path: &str, item: &Item, mut r: Rect, size: f32) -> (String, Vec<u32>) {
        if r.h() > 120. && self.shows_font(path, item) {
            self.paint_font(path, item, r);
            return Default::default();
        }
        if self.shows_setup(path, item) {
            self.paint_setup(path, item, r);
            return Default::default();
        }
        // A file that lies only in the cloud is not fetched just to be looked at.
        if !item.folder() && r.h() > 120. && !item.in_cloud() && crate::layout::shows(&item.name) {
            // Its window lies on Kept's: in the large look it leaves room for the buttons and for the small "i".
            r = if self.looking { rect(r.l, r.t + 4., r.r, r.b - 18.) } else { r };
            self.want_layout(path, r);
            if self.layout.borrow().as_ref().is_some_and(|l| l.shown(path)) {
                return Default::default();
            }
        }
        if !item.folder() && is_words(&item.name) && !item.in_cloud() {
            r = if self.looking { rect(r.l, r.t, r.r, r.b - 14.) } else { r }; // the small "i" stands below the frame
            self.paint_words(path, item, r);
            return Default::default();
        }
        // Beside the files a film or a PDF of the cloud is only shown by its picture. The space bar asks for the file itself.
        let here = !item.in_cloud() || self.looking;
        if !item.folder() && is_pdf(&item.name) && here {
            self.paint_pdf(path, item, r, size);
            return Default::default();
        }
        if !item.folder() && is_played(&item.name) && r.h() > 120. && here {
            self.paint_played(path, item, r, size);
            return Default::default();
        }
        self.paint_large(path, item, r, size)
    }

    /// The small "i" that brings the details and takes them away again.
    pub(crate) fn info_button(&self, corner: Dot, on: bool) {
        let (c, look) = (&self.canvas, &self.look);
        let warm = self.warm(Hot::Info, 0);
        let at = dot(corner.x - 14., corner.y - 14.);
        c.circle(at, 11., if on { look.accent } else { alpha(look.text, 0.06 + 0.1 * warm) });
        c.text_in("i", rect(at.x - 11., at.y - 10., at.x + 11., at.y + 10.), Font::Strong, if on { look.on_accent } else { alpha(look.text, 0.45 + 0.5 * warm) }, Align::Center, false);
        self.add(Hot::Info, rect(at.x - 13., at.y - 13., at.x + 13., at.y + 13.), 0, tr("Details"));
    }

    pub fn toggle_details(&mut self) {
        let mut a = app();
        a.settings.details = !a.settings.details;
        a.settings.save();
        drop(a);
        self.redraw();
    }
}

// ---------------------------------------------------------------- video and sound

use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, w};

/// What Windows can usually play by itself.
const PLAYED: [&str; 16] = [".mp4", ".mov", ".m4v", ".mkv", ".avi", ".wmv", ".webm", ".3gp", ".wav", ".wma", ".mp3", ".flac", ".m4a", ".aac", ".ogg", ".opus"];
const SOUND: [&str; 8] = [".wav", ".wma", ".mp3", ".flac", ".m4a", ".aac", ".ogg", ".opus"];

/// Two ways to play a file. The newer one is the one the Media Player app of Windows uses: it also knows the kinds
/// that come from the Store (Ogg, Opus and others). The older one shows a video in a window of its own.
enum Engine {
    Old(IMFPMediaPlayer),
    New(windows::Media::Playback::MediaPlayer),
}

/// A path as an address, with every unusual letter written in the way addresses want it.
fn address_of(path: &str) -> String {
    // A file of another computer: its name comes right after the two strokes.
    let mut out = String::from(if path.starts_with("\\\\") { "file:" } else { "file:///" });
    for b in path.replace('\\', "/").bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

pub fn is_played(name: &str) -> bool {
    PLAYED.contains(&extension(name).as_str())
}

/// A file that plays in the preview. Windows' own player does the work, and is only loaded when something is played.
/// It lives on a thread of its own: starting, asking and ending it can each take Windows many seconds, and the
/// window must never wait for that. The window reads what the thread last wrote down and sends it orders.
pub struct Player {
    pub path: String,
    /// Whether another way of playing is still left to try.
    pub fresh: bool,
    told: Arc<Told>,
    orders: std::sync::mpsc::Sender<Order>,
    /// Where the picture of a video goes: a small window of its own that lies on the preview.
    screen: Option<HWND>,
    placed: std::cell::Cell<[i32; 4]>,
    started: u64,
    /// The last frame of the window in which this file was still previewed.
    pub seen: std::cell::Cell<u64>,
}

/// What the player's thread last knew. Times are in tenths of a millionth of a second, as Windows counts them.
#[derive(Default)]
struct Told {
    made: AtomicU64,
    refused: AtomicBool,
    playing: AtomicBool,
    at: AtomicI64,
    length: AtomicI64,
}

enum Order {
    Play(bool),
    Seek(i64),
    Placed,
}

/// What the player of Windows says while it works: that a file cannot be played is only told this way.
#[windows::core::implement(IMFPMediaPlayerCallback)]
struct Heard(Arc<Told>);

impl IMFPMediaPlayerCallback_Impl for Heard_Impl {
    fn OnMediaPlayerEvent(&self, header: *const MFP_EVENT_HEADER) {
        let Some(h) = (unsafe { header.as_ref() }) else { return };
        note(&format!("event {} answer {:#x} state {}", h.eEventType.0, h.hrEvent.0, h.eState.0));
        if h.hrEvent.is_err() {
            self.0.refused.store(true, Relaxed);
        }
    }
}

impl Engine {
    /// The way of the Media Player app, for sounds.
    fn new(path: &str, told: &Arc<Told>) -> Option<Engine> {
        use windows::Media::{Core::MediaSource, Playback::*};
        let made = (|| -> windows::core::Result<MediaPlayer> {
            let player = MediaPlayer::new()?;
            // A preview is not a song of the PC: it stays out of the media keys and the "now playing" of Windows.
            _ = player.CommandManager().and_then(|m| m.SetIsEnabled(false));
            let heard = told.clone();
            player.MediaFailed(&windows::Foundation::TypedEventHandler::new(move |_, told: windows::core::Ref<MediaPlayerFailedEventArgs>| {
                if let Some(t) = told.as_ref() {
                    note(&format!("new way refused: {:?} {:#x}", t.Error().map(|e| e.0), t.ExtendedErrorCode().map_or(0, |c| c.0)));
                }
                heard.refused.store(true, Relaxed);
                Ok(())
            }))?;
            player.SetAutoPlay(true)?;
            let address = windows::Foundation::Uri::CreateUri(&windows::core::HSTRING::from(address_of(path)))?;
            player.SetSource(&MediaSource::CreateFromUri(&address)?)?;
            Ok(player)
        })();
        note(&format!("{path}: new way {:?}", made.as_ref().map(|_| ()).map_err(|e| e.code().0)));
        made.ok().map(Engine::New)
    }

    fn old(path: &str, screen: HWND, told: &Arc<Told>) -> Option<Engine> {
        type Create = unsafe extern "system" fn(PCWSTR, i32, u32, *mut std::ffi::c_void, HWND, *mut *mut std::ffi::c_void) -> windows::core::HRESULT;
        unsafe {
            let create: Create = std::mem::transmute(GetProcAddress(LoadLibraryW(w!("mfplay.dll")).ok()?, windows::core::s!("MFPCreateMediaPlayer"))?);
            let mut out = std::ptr::null_mut();
            let address = wide(path);
            let heard: IMFPMediaPlayerCallback = Heard(told.clone()).into();
            // 1: its news comes on any thread, because this one has no window of its own.
            let made = create(PCWSTR(address.as_ptr()), 1, 1, heard.as_raw(), screen, &mut out);
            note(&format!("{path}: {:#x}, video {}", made.0, !screen.is_invalid()));
            (made.is_ok() && !out.is_null()).then(|| Engine::Old(IMFPMediaPlayer::from_raw(out)))
        }
    }

    fn playing(&self) -> bool {
        match self {
            Engine::Old(p) => unsafe { p.GetState() }.is_ok_and(|s| s == MFP_MEDIAPLAYER_STATE_PLAYING),
            Engine::New(p) => p.PlaybackSession().and_then(|s| s.PlaybackState()).is_ok_and(|s| s == windows::Media::Playback::MediaPlaybackState::Playing),
        }
    }

    fn at(&self) -> i64 {
        match self {
            Engine::Old(p) => unsafe { p.GetPosition(&MFP_POSITIONTYPE_100NS) }.map_or(0, |v| long(&v)),
            Engine::New(p) => p.PlaybackSession().and_then(|s| s.Position()).map_or(0, |t| t.duration),
        }
    }

    fn length(&self) -> i64 {
        match self {
            Engine::Old(p) => unsafe { p.GetDuration(&MFP_POSITIONTYPE_100NS) }.map_or(0, |v| long(&v)),
            Engine::New(p) => p.PlaybackSession().and_then(|s| s.NaturalDuration()).map_or(0, |t| t.duration),
        }
    }

    fn follow(&self, order: Order) {
        match (self, order) {
            (Engine::Old(p), Order::Play(on)) => unsafe { _ = if on { p.Play() } else { p.Pause() } },
            (Engine::New(p), Order::Play(on)) => _ = if on { p.Play() } else { p.Pause() },
            (Engine::Old(p), Order::Seek(to)) => {
                let to = Long { kind: 20, unused: [0; 3], value: to, more: 0 };
                unsafe { _ = p.SetPosition(&MFP_POSITIONTYPE_100NS, &to as *const _ as *const _) }
            }
            (Engine::New(p), Order::Seek(to)) => _ = p.PlaybackSession().and_then(|s| s.SetPosition(windows::Foundation::TimeSpan { duration: to })),
            (Engine::Old(p), Order::Placed) => unsafe { _ = p.UpdateVideo() },
            (Engine::New(_), Order::Placed) => {}
        }
    }
}

/// The life of one player, on its own thread, until the window lets go of it.
fn live(path: &str, screen: HWND, older: bool, told: &Arc<Told>, orders: &std::sync::mpsc::Receiver<Order>) {
    use std::sync::mpsc::RecvTimeoutError::*;
    let made = if older { Engine::old(path, screen, told) } else { Engine::new(path, told) };
    let Some(engine) = made else {
        told.refused.store(true, Relaxed);
        return;
    };
    told.made.store(ticks(), Relaxed);
    loop {
        match orders.recv_timeout(std::time::Duration::from_millis(25)) {
            Ok(order) => engine.follow(order),
            Err(Timeout) => {
                told.length.store(engine.length(), Relaxed);
                told.at.store(engine.at(), Relaxed);
                told.playing.store(engine.playing(), Relaxed);
            }
            Err(Disconnected) => break,
        }
    }
    match &engine {
        Engine::Old(p) => unsafe { _ = p.Shutdown() },
        Engine::New(p) => _ = p.Close(),
    }
}

impl Player {
    /// A sound goes the way of the Media Player app first; a video, and a sound that way refused, the older way.
    pub(crate) fn begin(owner: HWND, path: &str, video: bool, older: bool) -> Player {
        let older = older || video;
        let screen = if video { unsafe { CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("Static"), None, WS_POPUP | WS_DISABLED, 0, 0, 16, 16, Some(owner), None, None, None) }.ok() } else { None };
        let told = Arc::new(Told::default());
        let (orders, inbox) = std::sync::mpsc::channel();
        let (file, writes, place) = (path.to_string(), told.clone(), screen.map_or(0, |s| s.0 as isize));
        std::thread::spawn(move || unsafe {
            _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let place = HWND(place as *mut _);
            live(&file, place, older, &writes, &inbox);
            // The player has let go of its picture: only now may the small window go.
            if !place.is_invalid() {
                // It goes when the window lets go of the player, not before.
                while inbox.recv().is_ok() {}
                _ = PostMessageW(Some(place), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            windows::Win32::System::Com::CoUninitialize();
        });
        Player { path: path.into(), fresh: !older, told, orders, screen, placed: Default::default(), started: ticks(), seen: Default::default() }
    }

    /// Nothing plays and nothing is known about the file, long after it was started.
    pub fn dead(&self) -> bool {
        let quiet = match self.told.made.load(Relaxed) {
            0 => ticks() - self.started > 15000,
            made => ticks().saturating_sub(made) > 5000,
        };
        self.told.refused.load(Relaxed) || (quiet && !self.playing() && self.length() <= 0.)
    }

    pub fn playing(&self) -> bool {
        self.told.playing.load(Relaxed)
    }

    pub fn toggle(&self) {
        let playing = self.playing();
        // At the end, play again from the start.
        if !playing && self.length() > 0. && self.at() >= self.length() - 0.2 {
            self.seek(0.);
        }
        // Shown at once; the thread corrects it if Windows does otherwise.
        self.told.playing.store(!playing, Relaxed);
        _ = self.orders.send(Order::Play(!playing));
    }

    /// Seconds from the start.
    pub fn at(&self) -> f64 {
        self.told.at.load(Relaxed) as f64 / 1e7
    }

    pub fn length(&self) -> f64 {
        self.told.length.load(Relaxed) as f64 / 1e7
    }

    pub fn seek(&self, seconds: f64) {
        let to = (seconds.max(0.) * 1e7) as i64;
        self.told.at.store(to, Relaxed);
        _ = self.orders.send(Order::Seek(to));
    }

    /// Puts the picture where the preview is, in dots of the screen.
    fn place(&self, r: [i32; 4]) {
        let Some(screen) = self.screen else { return };
        if self.placed.replace(r) != r {
            unsafe { _ = SetWindowPos(screen, None, r[0], r[1], r[2].max(1), r[3].max(1), SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW) }
            _ = self.orders.send(Order::Placed);
        }
    }
}

/// A value as Windows hands it over, when it is a whole number of 64 bits (kind 20).
#[repr(C)]
struct Long {
    kind: u16,
    unused: [u16; 3],
    value: i64,
    more: u64,
}

fn long<T>(value: &T) -> i64 {
    if size_of::<T>() < size_of::<Long>() {
        return 0;
    }
    let v = unsafe { &*(value as *const T as *const Long) };
    if v.kind == 20 || v.kind == 21 { v.value } else { 0 }
}

impl Drop for Player {
    /// The picture goes at once; the thread hears that nobody holds it any more and ends the player by itself.
    fn drop(&mut self) {
        if let Some(s) = self.screen {
            unsafe { _ = ShowWindow(s, SW_HIDE) }
        }
    }
}

/// On the test machine, a line for the one who reads its log.
pub fn note(text: &str) {
    use std::io::Write;
    if std::env::var_os("KEPT_QUIET").is_some()
        && let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("kept-play.txt"))
    {
        _ = writeln!(file, "{text}");
    }
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl Window {
    /// A video or a sound: its picture, and below it a bar to play, stop and move through it.
    pub(crate) fn paint_played(&self, path: &str, item: &Item, r: Rect, size: f32) {
        let (c, look) = (&self.canvas, &self.look);
        let sound = SOUND.contains(&extension(&item.name).as_str());
        if *self.unplayable.borrow() == path {
            // Nothing here can play it: say so where one looks, and offer the program that can.
            let middle = r.t + r.h() / 2.;
            c.icon(0xE7BA, rect(r.l, middle - 62., r.r, middle - 30.), 24., look.dim);
            c.text_in(&item.name, rect(r.l + 8., middle - 26., r.r - 8., middle - 6.), Font::Strong, look.text, Align::Center, false);
            c.text_in(tr("Kept cannot play this file here."), rect(r.l + 8., middle - 4., r.r - 8., middle + 16.), Font::Small, look.dim, Align::Center, false);
            let label = tr("Open in its program");
            let wide = c.measure(label, Font::Body) + 28.;
            let button = rect(r.l + (r.w() - wide) / 2., middle + 26., r.l + (r.w() + wide) / 2., middle + 56.);
            let warm = self.warm(Hot::LookOpen, 1);
            c.fill(button, look.accent, look.radius);
            c.fill(button, alpha(look.on_accent, 0.12 * warm), look.radius);
            c.text_in(label, button, Font::Body, look.on_accent, Align::Center, false);
            self.add(Hot::LookOpen, button, 1, "");
            return;
        }
        // The round "i" stands in the corner: the bar ends before it.
        let bar = rect(r.l, r.b - 36., r.r - 30., r.b);
        let name = if sound { 24. } else { 0. };
        if sound {
            c.text_in(&item.name, rect(r.l, r.t, r.r, r.t + 20.), Font::Body, look.text, Align::Center, false);
        }
        let stage = rect(r.l, r.t + name, r.r, bar.t - 8.);
        let player = self.player.borrow();
        let ours = player.as_ref().filter(|p| p.path == path);
        if let Some(p) = ours {
            p.seen.set(self.frame);
        } else if let Some(p) = player.as_ref() {
            note(&format!("another file: {} and {path}", p.path));
        }
        if sound {
            self.paint_waves(path, stage, ours.map_or(0., |p| p.at()), ours.is_some_and(|p| p.playing()));
        } else if ours.is_none() {
            self.paint_large(path, item, stage, size);
        }
        if let Some(p) = ours.filter(|_| !sound) {
            c.fill(stage, rgb(0, 1.), look.radius);
            let (a, b) = (self.to_screen(dot(stage.l, stage.t)), self.to_screen(dot(stage.r, stage.b)));
            p.place([a.x.min(b.x), a.y, (a.x - b.x).abs(), b.y - a.y]);
        }
        let (at, length, playing) = ours.map_or((0., 0., false), |p| (p.at(), p.length(), p.playing()));
        static TOLD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
        if ours.is_some() && TOLD.swap(at as u64, std::sync::atomic::Ordering::Relaxed) != at as u64 {
            note(&format!("at {at:.1} of {length:.1}, playing {playing}"));
        }
        // The bar: play or stop, how far it is, and how long it is.
        c.fill(bar, look.field, look.radius);
        let button = rect(bar.l + 2., bar.t + 2., bar.l + 34., bar.b - 2.);
        let warm = self.warm(Hot::Play, 0);
        c.fill(button, alpha(look.hover, look.hover.a * warm), look.radius);
        c.icon(if playing { 0xE769 } else { 0xE768 }, button, 15., look.accent_text);
        self.add(Hot::Play, rect(stage.l, stage.t, stage.r, bar.b), 0, "");
        let times = if ours.is_some() && length <= 0. { tr("Opening\u{2026}").to_string() } else { format!("{} / {}", clock(at), clock(length)) };
        let wide = c.measure(&times, Font::Small) + 12.;
        c.text_in(&times, rect(bar.r - wide, bar.t, bar.r - 8., bar.b), Font::Small, look.dim, Align::Right, false);
        let line = rect(bar.l + 44., bar.t + 16., bar.r - wide - 8., bar.t + 20.);
        if line.w() > 20. {
            c.fill(line, look.line, 2.);
            let part = if length > 0. { (at / length).clamp(0., 1.) as f32 } else { 0. };
            c.fill(rect(line.l, line.t, line.l + line.w() * part, line.b), look.accent, 2.);
            c.circle(dot(line.l + line.w() * part, line.t + 2.), 5. + self.warm(Hot::Seek, 0), look.accent);
            self.seek_line.set((line.l, line.r));
            self.add(Hot::Seek, rect(line.l - 6., bar.t, line.r + 6., bar.b), 0, "");
        }
        if playing {
            self.timer(T_PLAY, if sound { 33 } else { 200 });
        }
    }

    /// A sound as bars that move with it: how loud it is just now in the middle, and what was a moment ago to
    /// both sides. The loudness is read from the file itself, on another thread.
    fn paint_waves(&self, path: &str, r: Rect, at: f64, playing: bool) {
        let (c, look) = (&self.canvas, &self.look);
        let mut waves = self.waves.borrow_mut();
        if waves.0 != path {
            let levels = std::sync::Arc::new(Mutex::new(Vec::new()));
            *waves = (path.to_string(), levels.clone());
            let path = path.to_string();
            std::thread::spawn(move || {
                unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) }
                let going = || std::sync::Arc::strong_count(&levels) > 1;
                let done = crate::sound::loudness(&path, |v| levels.lock().unwrap().push(v), going);
                // A kind the older parts of Windows cannot read: the newer ones turn it into a plain sound first.
                if (done.is_err() || levels.lock().unwrap().is_empty()) && going() {
                    match plain_sound(&path) {
                        Ok(plain) => {
                            let read = crate::sound::loudness(&plain, |v| levels.lock().unwrap().push(v), going);
                            note(&format!("waves by the new way: {:?}, {} levels", read.is_ok(), levels.lock().unwrap().len()));
                            _ = std::fs::remove_file(&plain);
                        }
                        Err(e) => note(&format!("no waves: {:#x}", e.code().0)),
                    }
                }
            });
        }
        let levels = waves.1.lock().unwrap();
        let bars = ((r.w() / 9.) as usize).clamp(9, 96) | 1;
        let (wide, middle) = (r.w() / bars as f32, r.t + r.h() / 2.);
        let now = at * 20.;
        let level = |back: f64| -> f32 {
            let i = now - back;
            if i < 0. {
                return 0.;
            }
            let (a, b) = (levels.get(i as usize).copied().unwrap_or(0.), levels.get(i as usize + 1).copied().unwrap_or(0.));
            a + (b - a) * (i.fract() as f32)
        };
        for k in 0..bars {
            let away = (k as isize - bars as isize / 2).unsigned_abs() as f64;
            // What sounds now is in the middle and runs outward, getting smaller on its way.
            let fall = 1. - (away / (bars as f64 / 2. + 1.)) as f32;
            let loud = if at > 0. || playing { level(away * 0.6).powf(0.7) * (0.35 + 0.65 * fall) } else { 0. };
            let tall = (r.h() * 0.46 * loud).max(1.5);
            let x = r.l + k as f32 * wide;
            c.fill(rect(x + wide * 0.22, middle - tall, x + wide * 0.78, middle + tall), alpha(look.accent, 0.45 + 0.55 * fall), wide * 0.28);
        }
    }

    /// A press on a video or a sound: plays it, or stops it for a moment.
    pub fn play(&mut self) {
        let t = self.tab();
        let Some(item) = t.items.iter().find(|i| i.selected).or(t.focus.and_then(|f| t.items.get(f))) else { return };
        let (path, sound) = (t.path_of(item), SOUND.contains(&extension(&item.name).as_str()));
        let mut player = self.player.borrow_mut();
        match player.as_ref().filter(|p| p.path == path) {
            Some(p) => p.toggle(),
            None => {
                *player = None;
                *player = Some(Player::begin(self.hwnd, &path, !sound, false));
                if let Some(p) = player.as_ref() {
                    p.seen.set(self.frame + 1);
                }
            }
        }
        drop(player);
        self.timer(T_PLAY, 200);
        self.redraw();
    }

    /// The space-bar preview plays a video or a sound as soon as it shows.
    pub fn autoplay(&mut self) {
        let t = self.tab();
        let Some(item) = t.focus.and_then(|f| t.items.get(f)) else { return };
        let path = t.path_of(item);
        if self.looking && !item.folder() && is_played(&item.name) && *self.unplayable.borrow() != path && self.player.borrow().as_ref().is_none_or(|p| p.path != path || !p.playing()) {
            self.play();
        }
    }

    /// The space-bar preview takes the size of what it shows and stands in the middle: a picture or a video in its
    /// own shape with nothing around it, a PDF in the shape of its page, a sound in a small card. Answers the card and
    /// how much room is kept free inside its edge.
    pub(crate) fn look_card(&self, path: &str, item: &Item) -> (Rect, f32) {
        let (w, h) = (self.width, self.height);
        let around = |wide: f32, tall: f32| {
            let (wide, tall) = (wide.min(w - 16.), tall.min(h - 16.));
            rect(((w - wide) / 2.).round(), ((h - tall) / 2.).round(), ((w + wide) / 2.).round(), ((h + tall) / 2.).round())
        };
        let name = item.name.as_str();
        if item.folder() {
            return (around((w * 0.5).clamp(260., 380.), (h * 0.6).clamp(260., 380.)), 20.);
        }
        if SOUND.contains(&extension(name).as_str()) {
            return (around((w * 0.7).min(620.), (h * 0.6).min(280.)), 20.);
        }
        if self.shows_font(path, item) {
            return (around((w * 0.92).min(780.), (h * 0.94).min(720.)), 20.);
        }
        if self.shows_setup(path, item) {
            return (around((w * 0.92).min(500.), (h * 0.94).min(286.)), 20.);
        }
        if is_words(name) || crate::layout::shows(name) {
            return (around((w * 0.92).min(900.), h * 0.94), 20.);
        }
        if is_pdf(name) {
            // The shape of the first page; the others are fitted into it.
            let pdf = self.pdf.borrow();
            if pdf.failed {
                return (around(400., 320.), 20.);
            }
            let shape = pdf.shapes.first().copied().unwrap_or(1.414).clamp(0.2, 5.);
            let strip = if pdf.shapes.len() > 1 { 104. } else { 0. };
            let tall = (h * 0.94 - 34.).min((w * 0.9 - strip) * shape);
            return (around(tall / shape + strip + 8., tall + 34.), 0.);
        }
        let Some((wide, tall)) = self.size_of(path, item) else {
            return (around(360., 360.), 20.);
        };
        let played = is_played(name);
        // As large as it is, and smaller when the window has less room. A video keeps to the middle of the window.
        let room = if played { 0.62 } else { 0.86 };
        let fit = (w * room / wide).min((h * room - if played { 44. } else { 0. }) / tall).min(1.);
        let (wide, tall) = ((wide * fit).max(160.), (tall * fit).max(120.));
        (around(wide, tall + if played { 44. } else { 0. }), 0.)
    }

    /// A press on the line: go to that moment.
    pub fn seek(&mut self, x: f32) {
        let (l, r) = self.seek_line.get();
        if let Some(p) = self.player.borrow().as_ref()
            && r > l
        {
            p.seek(p.length() * ((x - l) / (r - l)).clamp(0., 1.) as f64);
        }
        self.redraw();
    }

    /// When the file is no longer previewed, it stops playing.
    pub(crate) fn tidy_player(&self) {
        let mut player = self.player.borrow_mut();
        if player.as_ref().is_some_and(|p| p.seen.get() < self.frame) {
            note(&format!("let go: seen {} frame {}", player.as_ref().map_or(0, |p| p.seen.get()), self.frame));
            *player = None;
        }
    }
}

/// Writes a sound as a plain WAV file among the passing files, with the parts of Windows the Media Player app uses.
fn plain_sound(path: &str) -> windows::core::Result<String> {
    use windows::Media::{MediaProperties::*, Transcoding::MediaTranscoder};
    use windows::Storage::StorageFile;
    use windows::core::HSTRING;
    let folder = std::env::temp_dir().join("Kept");
    _ = std::fs::create_dir_all(&folder);
    let name = format!("waves-{}-{}.wav", std::process::id(), ticks());
    let whole = folder.join(&name).to_string_lossy().into_owned();
    _ = std::fs::write(&whole, []);
    let from = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let to = StorageFile::GetFileFromPathAsync(&HSTRING::from(whole.as_str()))?.join()?;
    let ready = MediaTranscoder::new()?.PrepareFileTranscodeAsync(&from, &to, &MediaEncodingProfile::CreateWav(AudioEncodingQuality::Low)?)?.join()?;
    if !ready.CanTranscode()? {
        _ = std::fs::remove_file(&whole);
        return Err(windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)));
    }
    ready.TranscodeAsync()?.join()?;
    Ok(whole)
}

// ---------------------------------------------------------------- PDF

use std::sync::Mutex;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

/// The pages of the PDF that is previewed. Every page has its place from the start; its picture is drawn when it
/// comes into view, and only the ones near are kept.
/// Whether a PDF says of itself that it is behind a password: the word stands near its end, or near its start.
pub(crate) fn says_locked(path: &str) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(crate::archive::open_path(path)) else { return false };
    let has = |bytes: &[u8]| bytes.windows(8).any(|w| w == b"/Encrypt");
    let mut part = vec![0u8; 64 << 10];
    let read = file.read(&mut part).unwrap_or(0);
    if has(&part[..read]) {
        return true;
    }
    let long = file.metadata().map_or(0, |m| m.len());
    _ = file.seek(SeekFrom::Start(long.saturating_sub(64 << 10)));
    let read = file.read(&mut part).unwrap_or(0);
    has(&part[..read])
}

/// From here on a page that has not come yet says that it is on its way, in milliseconds.
const SLOW: u64 = 600;

#[derive(Default)]
pub struct Pdf {
    /// Which file, and when it was last changed.
    pub key: String,
    /// For each page, how tall it is for one unit of width.
    pub shapes: Vec<f32>,
    pub pages: std::collections::HashMap<u32, ID2D1Bitmap>,
    /// Small pictures of the pages, for the strip beside them.
    pub thumbs: std::collections::HashMap<u32, ID2D1Bitmap>,
    /// Where each page starts, as last drawn, and which page is in the middle now (from 1).
    pub tops: Vec<f32>,
    pub at: usize,
    pub asked: std::collections::HashSet<u32>,
    /// While this is here, somebody waits for what the thread draws.
    here: std::sync::Arc<()>,
    /// The thread that holds the file open draws the pages asked for here. It ends when this is gone.
    pub ask: Option<std::sync::mpsc::Sender<u32>>,
    pub scroll: f32,
    /// The page that is on its way to the middle (from 0), after a turn of the wheel or a key.
    pub aim: Option<usize>,
    /// The page to stand on as soon as its place is known: the one that was read at another size.
    pub stand: Option<usize>,
    pub failed: bool,
    /// When it was opened. What takes longer than a moment says so.
    since: u64,
    /// Why it could not be read: behind a password, or not.
    pub locked: bool,
}

pub enum Drawn {
    Shapes(Vec<f32>),
    Page(u32, crate::convert::Pixels),
}

/// The passwords that were typed for locked PDFs. In memory only, until Kept ends.
static KEYS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

type Waits = std::sync::Weak<()>;

/// What the threads that draw pages have ready, each with the view it is for: two windows can show the same file.
static DRAWN: Mutex<Vec<(Waits, Drawn)>> = Mutex::new(Vec::new());

fn serve_pdf(path: &str, wide: u32, view: &Waits, wanted: std::sync::mpsc::Receiver<u32>, tell: &dyn Fn()) -> windows::core::Result<()> {
    use windows::Data::Pdf::PdfPageRenderOptions;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    let word = KEYS.lock().unwrap().iter().find(|k| k.0 == path).map(|k| windows::core::HSTRING::from(&k.1));
    let document = crate::pictures::open_pdf(path, word.as_ref())?;
    let count = document.PageCount()?;
    let mut shapes = Vec::with_capacity(count as usize);
    for i in 0..count {
        let size = document.GetPage(i)?.Size()?;
        shapes.push(if size.Width > 0. { size.Height / size.Width } else { 1.4 });
    }
    DRAWN.lock().unwrap().push((view.clone(), Drawn::Shapes(shapes)));
    tell();
    let folder = format!("{}Kept", std::env::temp_dir().to_string_lossy());
    _ = std::fs::create_dir_all(&folder);
    let draw = |asked: u32| -> windows::core::Result<crate::convert::Pixels> {
        // The highest bit asks for the small picture of the page.
        let (i, small) = (asked & 0x7FFF_FFFF, asked >> 31 == 1);
        let page = document.GetPage(i)?;
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(if small { 200 } else { wide })?;
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.join()?;
        let mut bytes = vec![0u8; size as usize];
        reader.ReadBytes(&mut bytes)?;
        // Windows hands the page over as a PNG, which the reader of pictures already knows.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let temp = format!("{folder}\\page-{}-{}.png", std::process::id(), NEXT.fetch_add(1, Relaxed));
        _ = std::fs::write(&temp, &bytes);
        let read = crate::convert::read(&temp);
        _ = std::fs::remove_file(&temp);
        read
    };
    while let Ok(asked) = wanted.recv() {
        if view.strong_count() == 0 {
            break; // another file is looked at
        }
        // A page that cannot be drawn stays white; the others still come.
        if let Ok(page) = draw(asked) {
            DRAWN.lock().unwrap().push((view.clone(), Drawn::Page(asked, page)));
            tell();
        }
    }
    Ok(())
}

pub fn is_pdf(name: &str) -> bool {
    extension(name) == ".pdf"
}

/// What the large look and the preview behind it would show at two sizes over and over: the one behind leaves it be.
pub(crate) fn once(name: &str) -> bool {
    is_pdf(name) || crate::fonts::is_font(name)
}

impl Window {
    /// Whether a locked PDF stands large in front and waits for its password.
    pub(crate) fn locked(&self) -> bool {
        (self.looking || self.asking.is_some()) && self.zones.borrow().iter().any(|z| z.hot == Hot::KeyField)
    }

    /// Tries the password that was typed on the PDF that is shown.
    pub fn unlock(&mut self) {
        if self.asking.is_some() {
            return self.try_word();
        }
        let (word, path) = (self.pdf_key.text(), self.pdf_path.borrow().clone());
        self.focus(None);
        if word.is_empty() {
            return;
        }
        self.pdf_key.set("", false);
        {
            let mut keys = KEYS.lock().unwrap();
            keys.retain(|k| k.0 != path);
            keys.push((path, word));
        }
        *self.pdf.borrow_mut() = Pdf::default(); // it is opened anew
        self.redraw();
    }

    pub(crate) fn paint_pdf(&self, path: &str, item: &Item, r: Rect, size: f32) {
        let (c, look) = (&self.canvas, &self.look);
        // Drawn for the width it is shown at, so that it is sharp in the large look as in the narrow pane: a
        // clearly wider place asks for the pages anew.
        let wide = (((r.w() - 100.).max(300.) * self.canvas.scale() / 300.).ceil() as u32 * 300).clamp(600, 3000);
        let key = format!("{path}|{}|{}|{wide}", item.modified, item.size);
        let mut pdf = self.pdf.borrow_mut();
        if pdf.key != key {
            let (ask, wanted) = std::sync::mpsc::channel();
            let same = format!("{path}|{}|{}|", item.modified, item.size);
            let was = std::mem::take(&mut *pdf);
            *pdf = if was.key.starts_with(&same) && !was.shapes.is_empty() {
                // The same file at another size: it stays at its page, and the pages that are there stand in for the new ones.
                Pdf { key, ask: Some(ask), stand: Some(was.aim.unwrap_or(was.at.max(1) - 1)), since: ticks(), at: was.at, shapes: was.shapes, pages: was.pages, thumbs: was.thumbs, ..Default::default() }
            } else {
                Pdf { key, ask: Some(ask), since: ticks(), ..Default::default() }
            };
            let (path, hwnd, view) = (path.to_string(), self.hwnd.0 as isize, std::sync::Arc::downgrade(&pdf.here));
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(SLOW + 20));
                unsafe { _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(HWND(hwnd as *mut _)), None, false) }
            });
            std::thread::spawn(move || {
                unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) }
                let tell = || unsafe { _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(HWND(hwnd as *mut _)), None, false) };
                if serve_pdf(&path, wide, &view, wanted, &tell).is_err() {
                    DRAWN.lock().unwrap().push((view, Drawn::Shapes(Vec::new())));
                    tell();
                }
            });
        }
        {
            let mut drawn = DRAWN.lock().unwrap();
            let mine = std::sync::Arc::downgrade(&pdf.here);
            let news: Vec<_> = drawn.extract_if(.., |d| d.0.ptr_eq(&mine)).collect();
            for (_, news) in news {
                match news {
                    Drawn::Shapes(shapes) => {
                        pdf.failed |= shapes.is_empty() && pdf.shapes.is_empty();
                        if pdf.failed {
                            pdf.locked = says_locked(path);
                        }
                        if !shapes.is_empty() {
                            pdf.shapes = shapes;
                        }
                    }
                    Drawn::Page(i, p) => {
                        let picture = crate::pictures::Picture { width: p.width as i32, height: p.height as i32, pixels: p.data, ..Default::default() };
                        if let Some(bitmap) = c.bitmap(&picture) {
                            if i >> 31 == 1 { pdf.thumbs.insert(i & 0x7FFF_FFFF, bitmap) } else { pdf.pages.insert(i, bitmap) };
                        }
                    }
                }
            }
            drawn.retain(|d| d.0.strong_count() > 0); // what was drawn for a file that is no longer looked at
        }
        if pdf.shapes.is_empty() {
            let (failed, locked, slow) = (pdf.failed, pdf.locked, ticks() - pdf.since >= SLOW);
            drop(pdf);
            if !failed {
                // Until Windows has opened it: the picture of the file.
                self.paint_large(path, item, r, size);
                if slow {
                    c.text_in(tr("Loading\u{2026}"), rect(r.l + 12., r.b - 32., r.r - 12., r.b - 10.), Font::Small, look.dim, Align::Center, false);
                }
                return;
            }
            // It cannot be shown: the picture of the file, small, and a plain word why.
            let middle = (r.t + r.b) / 2.;
            self.paint_large(path, item, rect(r.l, (middle - 96.).max(r.t), r.r, (middle + 16.).min(r.b)), 256.);
            let why = if locked { tr("This PDF is locked with a password") } else { tr("This PDF cannot be read") };
            c.text_in(why, rect(r.l + 12., middle + 28., r.r - 12., middle + 50.), Font::Body, look.text, Align::Center, false);
            if locked {
                *self.pdf_path.borrow_mut() = path.to_string();
                let wide = (r.w() - 24.).min(300.);
                let row = rect((r.l + r.r - wide) / 2., middle + 58., (r.l + r.r + wide) / 2., middle + 88.);
                let label = tr("Open");
                let go = rect(row.r - c.measure(label, Font::Body) - 28., row.t, row.r, row.b);
                let field = rect(row.l, row.t, go.l - 6., row.b);
                let typing = self.field == Some(Which::Key);
                self.text_box(field, typing, self.hot.hot == Hot::KeyField);
                self.add(Hot::KeyField, field, 0, "");
                self.pdf_key.draw(c, look, rect(field.l + 12., field.t + 1., field.r - 8., field.b - 1.), typing && self.active, tr("Password"));
                let warm = self.warm(Hot::Unlock, 0);
                c.fill(go, look.accent, look.radius);
                c.fill(go, alpha(look.on_accent, 0.12 * warm), look.radius);
                c.text_in(label, go, Font::Body, look.on_accent, Align::Center, false);
                self.add(Hot::Unlock, go, 0, "");
                if KEYS.lock().unwrap().iter().any(|k| k.0 == path) {
                    c.text_in(tr("That is not the password"), rect(r.l + 12., row.b + 6., r.r - 12., row.b + 26.), Font::Small, look.warn, Align::Center, false);
                }
                return;
            }
            let then = tr("The file may be damaged or incomplete");
            c.text_in(then, rect(r.l + 12., middle + 50., r.r - 12., middle + 70.), Font::Small, look.dim, Align::Center, false);
            return;
        }
        // With room for it, a strip of small pages stands at the side: a press on one goes to that page.
        let all = r;
        let strip = if pdf.shapes.len() > 1 && r.w() > 460. { 104. } else { 0. };
        let r = rect(r.l + strip, r.t, r.r, r.b);
        if strip > 0. {
            let side = rect(all.l, all.t, all.l + strip - 6., all.b);
            c.push(side);
            let small = strip - 30.;
            let tops: Vec<f32> = pdf.shapes.iter().scan(8f32, |sum, s| { let top = *sum; *sum += small * s + 22.; Some(top) }).collect();
            let now = pdf.at.max(1) - 1;
            let whole = tops.last().map_or(0., |t| t + small * pdf.shapes[pdf.shapes.len() - 1] + 22.);
            let scroll = (tops.get(now).copied().unwrap_or(0.) - side.h() / 2. + 40.).clamp(0., (whole - side.h()).max(0.));
            for (i, shape) in pdf.shapes.clone().iter().enumerate() {
                let top = side.t + tops[i] - scroll;
                if top > side.b || top + small * shape + 22. < side.t {
                    continue;
                }
                let place = rect(side.l + 12., top, side.l + 12. + small, top + small * shape);
                match pdf.thumbs.get(&(i as u32)) {
                    Some(page) => c.image(page, place, 1.),
                    None => {
                        c.fill(place, rgb(0xFFFFFF, 1.), 0.);
                        if pdf.asked.insert(i as u32 | 1 << 31)
                            && let Some(ask) = &pdf.ask
                        {
                            _ = ask.send(i as u32 | 1 << 31);
                        }
                    }
                }
                c.stroke(place.inset(-1., -1.), if i == now { look.accent } else { look.field_line }, 2., if i == now { 2. } else { 1. });
                c.text_in(&(i + 1).to_string(), rect(place.l, place.b + 2., place.r, place.b + 18.), Font::Small, if i == now { look.text } else { look.faint }, Align::Center, false);
                self.add(Hot::Leaf, rect(side.l, top - 4., side.r, place.b + 18.), i, "");
            }
            c.pop();
        }
        c.push(r);
        let wide = r.w() - 8.;
        // Each page has room of its own, at least as tall as what is in sight, and stands in its middle: a page
        // that has arrived is alone there, with nothing of its neighbours above or below.
        let room = |s: &f32| (wide * s).max(r.h()) + 10.;
        pdf.tops = pdf.shapes.iter().scan(0f32, |sum, s| { let top = *sum; *sum += room(s); Some(top) }).collect();
        let tall: f32 = pdf.shapes.iter().map(room).sum::<f32>() - 10.;
        if let Some(page) = pdf.stand.take() {
            pdf.scroll = pdf.tops.get(page).copied().unwrap_or(0.);
        }
        // A page on its way comes to the middle: quick at first, soft at the end, and at once without animations.
        if let Some(page) = pdf.aim {
            let to = pdf.tops.get(page).copied().unwrap_or(0.).clamp(0., (tall - r.h()).max(0.));
            if (to - pdf.scroll).abs() < 0.6 || !self.lively {
                (pdf.scroll, pdf.aim) = (to, None);
            } else {
                pdf.scroll += (to - pdf.scroll) * (1. - (-self.step.get() * 4.6 / crate::rules::motion::PANEL).exp());
                self.moving.set(true);
            }
        }
        pdf.scroll = pdf.scroll.clamp(0., (tall - r.h()).max(0.));
        let mut slot = r.t - pdf.scroll;
        let mut near = Vec::new();
        for (i, shape) in pdf.shapes.clone().iter().enumerate() {
            let (i, page_tall) = (i as u32, wide * shape);
            let y = (slot + (room(shape) - 10. - page_tall) / 2.).round();
            if y + page_tall > r.t - r.h() && y < r.b + r.h() {
                near.push(i);
            }
            if y + page_tall > r.t && y < r.b {
                let place = rect(r.l, y, r.l + wide, y + page_tall);
                match pdf.pages.get(&i) {
                    Some(page) => c.image(page, place, 1.),
                    None => {
                        c.fill(place, rgb(0xFFFFFF, 1.), 0.);
                        if ticks() - pdf.since >= SLOW {
                            let (top, end) = (place.t.max(r.t), place.b.min(r.b));
                            c.text_in(tr("Loading\u{2026}"), rect(place.l, (top + end) / 2. - 11., place.r, (top + end) / 2. + 11.), Font::Small, rgb(0x6B6B6B, 1.), Align::Center, false);
                        }
                    }
                }
                c.stroke(place, look.field_line, 0., 1.);
            }
            slot += room(shape);
        }
        // The pages in view and one screen around them are drawn. Those far away give their room back.
        for i in &near {
            if pdf.asked.insert(*i) {
                if let Some(ask) = &pdf.ask {
                    _ = ask.send(*i);
                }
            }
        }
        if pdf.pages.len() > 24 {
            pdf.pages.retain(|i, _| near.contains(i));
            let kept: Vec<u32> = pdf.pages.keys().copied().collect();
            pdf.asked.retain(|i| i >> 31 == 1 || kept.contains(i) || near.contains(i));
        }
        c.pop();
        pdf.at = pdf.shapes.iter().scan(0f32, |sum, s| { *sum += room(s); Some(*sum) }).position(|end| end > pdf.scroll + r.h() / 2.).unwrap_or(0) + 1;
        if tall > r.h() {
            let top = r.t + pdf.scroll / tall * r.h();
            c.fill(rect(r.r - 4., top, r.r - 1., top + r.h() * r.h() / tall), look.faint, 2.);
            if !self.looking {
                let words = format!("{} / {}", pdf.at, pdf.shapes.len());
                let w = c.measure(&words, Font::Small) + 16.;
                let tag = rect(r.l + 8., r.b - 30., r.l + 8. + w, r.b - 8.);
                c.fill(tag, rgb(0, 0.55), 11.);
                c.text_in(&words, tag, Font::Small, rgb(0xFFFFFF, 1.), Align::Center, false);
            }
        }
        self.add(Hot::Pages, r, 0, "");
    }

    /// A press on a small page: that page comes to the top.
    pub fn pdf_go(&mut self, page: usize) {
        let mut pdf = self.pdf.borrow_mut();
        if page < pdf.shapes.len() {
            pdf.aim = Some(page);
        }
        drop(pdf);
        self.redraw();
    }

    /// One page on or back; the first and the last stay where they are. False when no PDF is shown.
    pub fn pdf_turn(&mut self, by: isize) -> bool {
        let mut pdf = self.pdf.borrow_mut();
        if pdf.shapes.is_empty() {
            return false;
        }
        let now = pdf.aim.unwrap_or(pdf.at.max(1) - 1) as isize;
        pdf.aim = Some((now + by).clamp(0, pdf.shapes.len() as isize - 1) as usize);
        drop(pdf);
        self.redraw();
        true
    }

    /// For the bar above a PDF: which page of how many, once that is known.
    pub(crate) fn pdf_count(&self) -> String {
        let pdf = self.pdf.borrow();
        if pdf.shapes.is_empty() { String::new() } else { format!("{} / {}", pdf.at.max(1), pdf.shapes.len()) }
    }

    pub fn scroll_pdf(&mut self, by: f32) {
        if self.scroll_font(by) {
            return;
        }
        // A PDF goes by whole pages, a text by lines.
        if self.pdf_turn(if by > 0. { 1 } else { -1 }) {
            return;
        }
        self.peek_words.borrow_mut().scroll += by;
        self.redraw();
    }
}
