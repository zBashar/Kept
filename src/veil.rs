//! Windows of other programs that Kept is about to take the place of are made see-through before they first show.
//! Hiding them once they are there is too late: the screen has then already drawn them for a moment.
//! A window that turns out not to be Kept's to take gets its look back at once. Each carries a mark while it is
//! veiled, so that whatever Kept did not get to clear is cleared the next time Kept starts or is switched off.
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const MARK: PCWSTR = w!("KeptVeil");

/// Makes a window wholly see-through. It waits until the window's own program listens, so it needs a thread of its own.
pub fn on(h: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
        // A window that is see-through by its own doing keeps its own way.
        if style & WS_EX_LAYERED.0 as isize != 0 {
            _ = RemovePropW(h, MARK);
            return;
        }
        mark(h);
        SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
        if is_on(h) {
            _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
        }
        // Taken off again by another thread in the middle of it: then nothing of it may stay.
        if !is_on(h) {
            clear(h);
        }
    }
}

/// Says that a window is about to be veiled.
pub fn mark(h: HWND) {
    unsafe { _ = SetPropW(h, MARK, Some(HANDLE(1 as *mut _))) }
}

pub fn is_on(h: HWND) -> bool {
    unsafe { !GetPropW(h, MARK).is_invalid() }
}

/// Gives a window its look back.
pub fn off(h: HWND) {
    unsafe {
        if is_on(h) {
            _ = RemovePropW(h, MARK);
            clear(h);
        }
    }
}

fn clear(h: HWND) {
    unsafe {
        _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize));
    }
}

/// Every window that still carries the mark gets its look back.
pub fn off_everywhere() {
    extern "system" fn each(h: HWND, _: LPARAM) -> BOOL {
        off(h);
        true.into()
    }
    unsafe { _ = EnumWindows(Some(each), LPARAM(0)) }
}
