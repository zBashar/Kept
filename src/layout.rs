//! Word, Excel, PowerPoint and mail files the way they look on paper: drawn by the preview part that Office (or another
//! office program) puts into Windows, the same one File Explorer uses. It draws into a small window of its own that
//! lies on Kept's preview, and runs in a process of Windows, so that nothing of it can take Kept down. Until it is
//! there, or where no such program is installed, the words of the file stay to be read (see office.rs).

use crate::base::*;
use crate::look::{Rect, dot};
use crate::peek::note;
use crate::window::Window;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const KINDS: [&str; 28] = [
    ".doc", ".docx", ".docm", ".dot", ".dotx", ".dotm", ".rtf", ".odt", ".xls", ".xlsx", ".xlsm", ".xlsb", ".xlt", ".xltx", ".ods", ".ppt", ".pptx", ".pptm", ".pps", ".ppsx", ".pot", ".potx", ".odp", ".vsd", ".vsdx", ".msg",
    ".eml", ".ics",
];

/// The part that shows this kind of file, if one is installed. Asked once for each kind.
fn part(name: &str) -> Option<GUID> {
    static KNOWN: Mutex<Option<HashMap<String, Option<GUID>>>> = Mutex::new(None);
    let kind = extension(name);
    if !KINDS.contains(&kind.as_str()) {
        return None;
    }
    let mut known = KNOWN.lock().unwrap();
    *known.get_or_insert_default().entry(kind).or_insert_with_key(|kind| unsafe {
        let mut text = [0u16; 64];
        let mut size = text.len() as u32;
        let found = AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_SHELLEXTENSION, &h(kind), w!("{8895b1c6-b41f-4c1c-a562-0d564250836f}"), Some(PWSTR(text.as_mut_ptr())), &mut size);
        let id = found.is_ok().then(|| CLSIDFromString(PCWSTR(text.as_ptr())).ok()).flatten();
        note(&format!("layout: {kind} is shown by {id:?}"));
        id
    })
}

/// Whether Windows has a part that shows this kind of file.
pub fn shows(name: &str) -> bool {
    part(name).is_some()
}

#[derive(Default)]
struct Told {
    ready: AtomicBool,
    failed: AtomicBool,
    thread: AtomicU32,
}

pub struct Layout {
    path: String,
    screen: HWND,
    told: Arc<Told>,
    sizes: Sender<(i32, i32)>,
    placed: Cell<[i32; 4]>,
}

impl Layout {
    fn begin(owner: HWND, path: &str, size: (i32, i32)) -> Option<Layout> {
        let id = part(path)?;
        let screen = unsafe { CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("Static"), None, WS_POPUP | WS_CLIPCHILDREN, 0, 0, size.0.max(1), size.1.max(1), Some(owner), None, None, None) }.ok()?;
        let told = Arc::new(Told::default());
        let (sizes, inbox) = std::sync::mpsc::channel();
        let (file, tells, place, window) = (path.to_string(), told.clone(), screen.0 as isize, owner.0 as isize);
        std::thread::spawn(move || unsafe {
            let (place, window) = (HWND(place as *mut _), HWND(window as *mut _));
            _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            // Whoever runs through a folder with the arrow keys does not start the part for every file on the way.
            let (until, mut size) = (std::time::Instant::now() + std::time::Duration::from_millis(220), size);
            let rested = loop {
                match inbox.recv_timeout(until.saturating_duration_since(std::time::Instant::now())) {
                    Ok(newer) => size = newer,
                    Err(RecvTimeoutError::Timeout) => break true,
                    Err(RecvTimeoutError::Disconnected) => break false,
                }
            };
            if rested {
                tells.thread.store(GetCurrentThreadId(), Relaxed);
                if let Err(e) = live(&id, &file, place, window, size, &tells, &inbox) {
                    note(&format!("layout: {} could not be shown: {e}", leaf(&file)));
                    tells.failed.store(true, Relaxed);
                }
            }
            while inbox.recv().is_ok() {}
            _ = PostMessageW(Some(place), WM_CLOSE, WPARAM(0), LPARAM(0));
            CoUninitialize();
        });
        Some(Layout { path: path.into(), screen, told, sizes, placed: Default::default() })
    }

    /// It stands there: nothing needs to be painted below it.
    pub fn shown(&self, path: &str) -> bool {
        self.path == path && self.placed.get()[..2] != [0, 0] && self.told.ready.load(Relaxed)
    }

    fn place(&self, r: [i32; 4], owner: HWND) {
        let before = self.placed.get();
        if before[2..] != r[2..] {
            _ = self.sizes.send((r[2], r[3]));
            unsafe { _ = PostThreadMessageW(self.told.thread.load(Relaxed), WM_NULL, WPARAM(0), LPARAM(0)) }
        }
        if !self.told.ready.load(Relaxed) || self.told.failed.load(Relaxed) {
            self.placed.set([0, 0, r[2], r[3]]);
            return;
        }
        if before != r {
            let first = before[..2] == [0, 0];
            self.placed.set(r);
            unsafe {
                _ = SetWindowPos(self.screen, None, r[0], r[1], r[2].max(1), r[3].max(1), SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
                // Some of these parts take the keyboard as they come. It stays with the files.
                if first && GetForegroundWindow() == owner {
                    _ = SetFocus(Some(owner));
                }
            }
        }
    }
}

impl Drop for Layout {
    /// It goes at once. The thread hears that nobody asks any more and lets the part go by itself.
    fn drop(&mut self) {
        unsafe {
            _ = ShowWindow(self.screen, SW_HIDE);
            _ = PostThreadMessageW(self.told.thread.load(Relaxed), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}

/// Where a key goes that was pressed inside the part and that it has no use for: back to Kept.
#[implement(IPreviewHandlerFrame)]
struct Frame(isize);

impl IPreviewHandlerFrame_Impl for Frame_Impl {
    fn GetWindowContext(&self) -> Result<PREVIEWHANDLERFRAMEINFO> {
        Ok(PREVIEWHANDLERFRAMEINFO::default())
    }

    fn TranslateAccelerator(&self, message: *const MSG) -> Result<()> {
        let m = unsafe { message.as_ref() }.ok_or(E_POINTER)?;
        if m.message == WM_KEYDOWN && matches!(VIRTUAL_KEY(m.wParam.0 as u16), VK_ESCAPE | VK_TAB | VK_F2 | VK_F5 | VK_DELETE) {
            unsafe {
                let kept = HWND(self.0 as *mut _);
                _ = SetForegroundWindow(kept);
                return PostMessageW(Some(kept), m.message, m.wParam, m.lParam);
            }
        }
        Err(S_FALSE.into())
    }
}

unsafe fn live(id: &GUID, file: &str, place: HWND, owner: HWND, size: (i32, i32), told: &Told, inbox: &Receiver<(i32, i32)>) -> Result<()> {
    unsafe {
        // In a process of Windows' own, never in this one.
        let part: IPreviewHandler = CoCreateInstance(id, None, CLSCTX_LOCAL_SERVER)?;
        let name = h(file);
        if let Ok(from) = part.cast::<IInitializeWithStream>() {
            from.Initialize(&SHCreateStreamOnFileEx(&name, (STGM_READ | STGM_SHARE_DENY_NONE).0, 0, false, None)?, STGM_READ.0)?;
        } else if let Ok(from) = part.cast::<IInitializeWithFile>() {
            from.Initialize(&name, STGM_READ.0)?;
        } else {
            let item: IShellItem = SHCreateItemFromParsingName(&name, None)?;
            part.cast::<IInitializeWithItem>()?.Initialize(&item, STGM_READ.0)?;
        }
        let site = part.cast::<windows::Win32::System::Ole::IObjectWithSite>().ok();
        if let Some(site) = &site {
            let frame: IPreviewHandlerFrame = Frame(owner.0 as isize).into();
            _ = site.SetSite(&frame);
        }
        let all = |(w, h): (i32, i32)| RECT { left: 0, top: 0, right: w.max(1), bottom: h.max(1) };
        part.SetWindow(place, &all(size))?;
        let shown = part.DoPreview();
        if shown.is_ok() {
            note(&format!("layout: {} is shown", leaf(file)));
            told.ready.store(true, Relaxed);
            _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(owner), None, false);
            // Looked at now and then as well: a message can get lost while the part is asked something.
            let timer = SetTimer(None, 0, 300, None);
            let mut m = MSG::default();
            'all: while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                _ = TranslateMessage(&m);
                DispatchMessageW(&m);
                let mut newest = None;
                loop {
                    match inbox.try_recv() {
                        Ok(size) => newest = Some(size),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => break 'all,
                    }
                }
                if let Some(size) = newest {
                    _ = part.SetRect(&all(size));
                }
            }
            _ = KillTimer(None, timer);
        }
        _ = part.Unload();
        if let Some(site) = &site {
            _ = site.SetSite(None);
        }
        shown
    }
}

impl Window {
    /// The file is to be shown in this room as it looks on paper, if a part of Windows can. Asked while painting, for
    /// each frame anew; the last one who asks gets it.
    pub(crate) fn want_layout(&self, path: &str, r: Rect) {
        let covered = self.sheet.is_some() || self.sharing.is_some() || self.asking.is_some();
        let away = self.tab().packed || beyond(path) || !self.canvas_still();
        *self.layout_want.borrow_mut() = Some((path.to_string(), r)).filter(|_| !covered && !away && r.w() > 60. && r.h() > 60.);
    }

    /// After a frame: puts the small window where it is wanted, or lets it go.
    pub(crate) fn tidy_layout(&self) {
        let want = self.layout_want.borrow_mut().take();
        let mut layout = self.layout.borrow_mut();
        let Some((path, r)) = want else {
            *layout = None;
            return;
        };
        let (a, b) = (self.to_screen(dot(r.l, r.t)), self.to_screen(dot(r.r, r.b)));
        let r = [a.x.min(b.x), a.y, (a.x - b.x).abs(), b.y - a.y];
        if layout.as_ref().is_none_or(|l| l.path != path) {
            *layout = None;
            *layout = Layout::begin(self.hwnd, &path, (r[2], r[3]));
        }
        if let Some(l) = layout.as_ref() {
            l.place(r, self.hwnd);
        }
    }
}
