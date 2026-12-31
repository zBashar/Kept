//! Bringing a window of Kept in front of the others, however Kept was asked to open.
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Somebody asked for this window, so it comes in front of the program they were at, and has the keyboard.
/// Windows gives the front only to the program that was used last or that this one started. The helper for the keys, a
/// dock, a search and a program that opens a folder are often neither, and Windows then leaves the new window behind
/// the one in use. So where the plain way is not enough, this goes on, one step at a time.
pub fn front(window: HWND) {
    unsafe {
        let there = || GetForegroundWindow() == window;
        if IsIconic(window).as_bool() {
            _ = ShowWindow(window, SW_RESTORE);
        }
        _ = SetForegroundWindow(window);
        if there() {
            return;
        }
        // A key that means nothing to any program counts as use of this one. Our own helper passes it over.
        let key = |up| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(crate::start::NOTHING as u16), dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: crate::start::OURS, ..Default::default() } } };
        SendInput(&[key(false), key(true)], size_of::<INPUT>() as i32);
        _ = SetForegroundWindow(window);
        if there() {
            return;
        }
        // Some windows hold on to the front. Together with them it is given. One that does not answer would hold up Kept too.
        let before = GetForegroundWindow();
        if !before.is_invalid() && !IsHungAppWindow(before).as_bool() {
            let (ours, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(before, None));
            if ours != theirs && AttachThreadInput(ours, theirs, true).as_bool() {
                _ = BringWindowToTop(window);
                _ = SetForegroundWindow(window);
                _ = AttachThreadInput(ours, theirs, false);
            }
        }
        if !there() {
            // A program run as administrator lets nobody else have the keyboard. The window is at least to be seen.
            for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
                _ = SetWindowPos(window, Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}
