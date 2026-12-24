//! The helper for the keys that open Kept from anywhere: Windows + E, and keys of one's own. It is a second, small run of
//! the same program (`Kept.exe --start`) with no window to see. When it is not running, every key is Windows' own again,
//! so nothing can be left broken. (It once also showed a Start menu of Kept's own; that was taken out.)
use crate::base::*;
use crate::settings::Settings;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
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
const OURS: usize = 0x4B53_7472;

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

static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static USED: AtomicBool = AtomicBool::new(false);
static HOME: AtomicIsize = AtomicIsize::new(0);
/// What the settings ask of the Windows key.
static WIN_E_ON: AtomicBool = AtomicBool::new(false);

/// Windows shows this every key before any program gets it. It must be quick, and it only ever holds back one thing:
/// the E of Windows + E. The Windows key alone stays with Windows.
unsafe extern "system" fn watch(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                if k.vkCode == VK_LWIN.0 as u32 || k.vkCode == VK_RWIN.0 as u32 {
                    if down {
                        if !WIN_DOWN.swap(true, Ordering::Relaxed) {
                            USED.store(false, Ordering::Relaxed);
                        }
                    } else {
                        WIN_DOWN.store(false, Ordering::Relaxed);
                    }
                } else if down && WIN_DOWN.load(Ordering::Relaxed) {
                    let first = !USED.swap(true, Ordering::Relaxed);
                    // Windows + E, and nothing else held: Kept opens, and File Explorer does not hear of it.
                    if k.vkCode == 0x45 && WIN_E_ON.load(Ordering::Relaxed) && [VK_CONTROL, VK_SHIFT, VK_MENU].iter().all(|&key| GetAsyncKeyState(key.0 as i32) >= 0) {
                        if first {
                            _ = PostMessageW(Some(HWND(HOME.load(Ordering::Relaxed) as *mut _)), WM_HOTKEY, WPARAM(HOTKEY as usize), LPARAM(0));
                        }
                        return LRESULT(1);
                    }
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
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
            WM_HOTKEY => _ = crate::shell::open_with(None, None, own_path(), "--window", ""),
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
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(watch), Some(instance), 0);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        if let Ok(hook) = hook {
            _ = UnhookWindowsHookEx(hook);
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
