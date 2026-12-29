//! The helper for the keys that open Kept from anywhere: Windows + E, and keys of one's own. It is a second, small run of
//! the same program (`Kept.exe --start`) with no window to see. When it is not running, every key is Windows' own again,
//! so nothing can be left broken. (It once also showed a Start menu of Kept's own; that was taken out.)
use crate::base::*;
use crate::settings::Settings;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS: PCWSTR = w!("KeptStart");
/// The settings changed: read them again.
const WM_READ: u32 = WM_APP + 4;
const HOTKEY: i32 = 1;
/// Marks keys pressed by a program of ours, so that this one does not answer to them.
pub const OURS: usize = 0x4B53_7472;

// ---------------------------------------------------------------- on and off, used by Kept

pub fn is_on() -> bool {
    unsafe { FindWindowW(CLASS, None).is_ok() }
}

/// Makes the helper run when the settings give it something to do, now and with every sign-in, and end when they do not.
/// It reads the settings itself, so a change is enough. Answers whether it now is as the settings say.
/// A number that stands for this version, which the helper carries on its window.
fn version_mark() -> usize {
    crate::VERSION.bytes().fold(7usize, |all, b| all.wrapping_mul(31).wrapping_add(b as usize)) | 1
}

/// Windows + E belongs to Kept when that is chosen by itself, and always while Kept stands in place of File Explorer:
/// what Windows is told about the keys is not heeded on every PC, the keys themselves are.
fn win_e(settings: &Settings) -> bool {
    settings.win_e || crate::explorer::is_on()
}

pub fn sync(settings: &Settings) -> bool {
    let wanted = win_e(settings) || !settings.hotkey.is_empty();
    crate::switch::start_with_windows("KeptStart", wanted.then(|| format!("\"{}\" --start", own_path())).as_deref());
    // A helper left over from the version before an update makes room for one of this version.
    unsafe {
        if wanted
            && let Ok(window) = FindWindowW(CLASS, None)
            && GetPropW(window, w!("KeptVersion")).0 as usize != version_mark()
        {
            _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            for _ in 0..40 {
                if !is_on() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
    if wanted && !is_on() {
        crate::shell::open_with(None, None, own_path(), "--start", "");
    } else if !wanted {
        unsafe {
            if let Ok(window) = FindWindowW(CLASS, None) {
                _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
    for _ in 0..40 {
        if is_on() == wanted {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if wanted && let Ok(window) = unsafe { FindWindowW(CLASS, None) } {
        unsafe { _ = PostMessageW(Some(window), WM_READ, WPARAM(0), LPARAM(0)) }
    }
    is_on() == wanted
}

// ---------------------------------------------------------------- the Windows key

/// The E is down, so that a held key does not open window after window.
static E_DOWN: AtomicBool = AtomicBool::new(false);
/// When Windows last told of the E going down. A held key is told of again and again, at the latest a second after the
/// first time; after a longer silence it is a new press, also when the letting go was never heard of.
static E_AT: AtomicU64 = AtomicU64::new(0);
const HELD: u64 = 1300;
/// A key that Windows keeps free and no program answers to.
pub const NOTHING: u8 = 0xE8;
static HOME: AtomicIsize = AtomicIsize::new(0);
/// What the settings ask of the Windows key.
static WIN_E_ON: AtomicBool = AtomicBool::new(false);
/// The hook itself, to set it anew.
static HOOK: AtomicIsize = AtomicIsize::new(0);

/// Windows shows this every key before any program gets it. It must be quick, and it only ever holds back one thing:
/// the E of Windows + E, from Windows itself. The Windows key alone stays with Windows.
/// Nothing is remembered about the Windows key: whether it is held is asked of Windows at the moment of the E. A lock
/// of the screen, sleep or a question for the administrator swallow the letting go of a key, and what was remembered
/// would then be wrong for the first press afterwards.
unsafe extern "system" fn watch(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS && k.vkCode == 0x45 {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                if !down {
                    E_DOWN.store(false, Ordering::Relaxed);
                } else if WIN_E_ON.load(Ordering::Relaxed)
                    && (GetAsyncKeyState(VK_LWIN.0 as i32) < 0 || GetAsyncKeyState(VK_RWIN.0 as i32) < 0)
                    && [VK_CONTROL, VK_SHIFT, VK_MENU].iter().all(|&key| GetAsyncKeyState(key.0 as i32) >= 0)
                {
                    // Windows + E, and nothing else held: Kept opens, and File Explorer does not hear of it.
                    let now = ticks();
                    let silent = now.saturating_sub(E_AT.swap(now, Ordering::Relaxed)) > HELD;
                    if !E_DOWN.swap(true, Ordering::Relaxed) || silent {
                        _ = PostMessageW(Some(HWND(HOME.load(Ordering::Relaxed) as *mut _)), WM_HOTKEY, WPARAM(HOTKEY as usize), LPARAM(0));
                        // Windows does not hear of the E. Whoever lets go of the Windows key first would get Windows'
                        // own Start on top of Kept, as for the key alone. A key without a meaning in between prevents it.
                        keybd_event(NOTHING, 0, Default::default(), OURS);
                        keybd_event(NOTHING, 0, KEYEVENTF_KEYUP, OURS);
                    }
                    // Other programs that watch the keys still hear of the E: one that opens something on the
                    // Windows key alone (a search, a menu) would otherwise take this for the key alone and open
                    // it on top of Kept. Only Windows itself does not get the E.
                    CallNextHookEx(None, code, w, l);
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Sets the watching of the keys anew. Windows drops it without a word when the PC was busy for too long, as it can
/// be right after waking or unlocking.
fn watch_again() {
    unsafe {
        let old = HOOK.swap(0, Ordering::Relaxed);
        if old != 0 {
            _ = UnhookWindowsHookEx(HHOOK(old as *mut _));
        }
        E_DOWN.store(false, Ordering::Relaxed);
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        if let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(watch), Some(instance), 0) {
            HOOK.store(hook.0 as isize, Ordering::Relaxed);
        }
    }
}

/// Starts Kept away from the thread that listens to the keys. The first start after signing in can take seconds, and a
/// thread that does not answer in that time is passed over by Windows: it then missed the letting go of the E, and the
/// next Windows + E was taken for a key still held.
fn start_kept(how: &'static str) {
    std::thread::spawn(move || _ = std::process::Command::new(own_path()).arg(how).spawn());
}

/// Takes from the settings what the keys should do. With nothing to do, the helper ends.
fn read_settings(h: HWND) {
    let settings = Settings::load();
    WIN_E_ON.store(win_e(&settings), Ordering::Relaxed);
    unsafe {
        _ = UnregisterHotKey(Some(h), HOTKEY);
        if let Some(keys) = crate::keys::combination(&settings.hotkey) {
            let held = if keys & crate::keys::CONTROL != 0 { MOD_CONTROL } else { Default::default() } | if keys & crate::keys::SHIFT != 0 { MOD_SHIFT } else { Default::default() } | if keys & crate::keys::ALT != 0 { MOD_ALT } else { Default::default() };
            _ = RegisterHotKey(Some(h), HOTKEY, held | MOD_NOREPEAT, keys & 0xFFFF);
        }
        if !win_e(&settings) && settings.hotkey.is_empty() {
            _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn proc(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_READ => read_settings(h),
            // The person's own keys, or Windows + E: a window of Kept.
            WM_HOTKEY => start_kept("--window"),
            // Awake again (PBT_APMRESUMEAUTOMATIC 18, PBT_APMRESUMESUSPEND 7).
            WM_POWERBROADCAST if matches!(w.0, 7 | 18) => watch_again(),
            // A look every half minute costs nothing and covers what sends no word: unlocking, an administrator's question.
            WM_TIMER => {
                watch_again();
                // While Kept stands in place of File Explorer it has to be there, waiting without a window: only a
                // running Kept takes over what Windows opens in File Explorer directly, such as the Recycle Bin.
                if crate::explorer::is_on() && FindWindowW(crate::app::HOME, None).is_err() {
                    start_kept("--wait");
                }
            }
            WM_CLOSE => _ = DestroyWindow(h),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, message, w, l),
        }
        LRESULT(0)
    }
}

/// The whole life of `Kept.exe --start`.
pub fn run() {
    unsafe {
        let _one = CreateMutexW(None, true, w!("Kept.Start"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let about = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: CLASS, ..Default::default() };
        RegisterClassExW(&about);
        // Never shown: it is only there to be found and to be told things.
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!("Kept Start"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None) else { return };
        _ = SetPropW(hwnd, w!("KeptVersion"), Some(HANDLE(version_mark() as *mut _)));
        HOME.store(hwnd.0 as isize, Ordering::Relaxed);
        read_settings(hwnd);
        watch_again();
        SetTimer(Some(hwnd), 1, 30_000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        let hook = HOOK.swap(0, Ordering::Relaxed);
        if hook != 0 {
            _ = UnhookWindowsHookEx(HHOOK(hook as *mut _));
        }
    }
}

/// Kept once had a Start menu of its own and a clipboard history on Windows + V. Both were taken out. On a PC that had
/// them, this stops the clipboard helper (Windows + V is Windows' own again), takes its line out of what starts with
/// Windows, and removes what the two kept on the disk, the copied things among it. It does nothing where there is nothing.
pub fn clear_what_was_taken_out() {
    unsafe {
        if let Ok(window) = FindWindowW(w!("KeptClip"), None) {
            _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            for _ in 0..40 {
                if FindWindowW(w!("KeptClip"), None).is_err() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
    crate::switch::start_with_windows("KeptClip", None);
    let folder = crate::settings::folder();
    _ = std::fs::remove_dir_all(join(&folder, "clipboard"));
    _ = std::fs::remove_file(join(&folder, "start.txt"));
}
