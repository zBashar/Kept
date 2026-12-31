//! What lies under Kept's window. In Clear one looks straight through the window: over the desktop that is the style,
//! over another window its words would run through the names of the files. So there Kept gets a ground of its own.

use crate::look::{Color, Look, alpha};
use crate::paint::SLIDE_UNDER;
use crate::window::{T_UNDER, Window};
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::*;

/// How much of the ground lies over what is behind: the same in all Kashkool programs.
const GROUND: f32 = 0.94;
/// How often Kept looks, in milliseconds.
const EVERY: u32 = 250;

/// Where a window is seen, without the unseen border Windows adds.
fn place(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut c_void, size_of::<RECT>() as u32).is_err() {
            _ = GetWindowRect(h, &mut r);
        }
    }
    r
}

/// Is it a window one sees and works in: not the desktop, nor what a program lays on it or keeps out of sight?
fn real(h: HWND) -> bool {
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || style & WS_EX_TRANSPARENT.0 != 0 {
            return false;
        }
        let mut name = [0u16; 32];
        let n = GetClassNameW(h, &mut name).max(0) as usize;
        let name = String::from_utf16_lossy(&name[..n]);
        // Small windows of tools do not count, but the cards Dockt lays on the desktop have words on them.
        if style & WS_EX_TOOLWINDOW.0 != 0 && name != "DocktDesk" {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut c_void, 4).is_ok() && cloaked != 0 {
            return false;
        }
        let (mut full, mut how) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        if style & WS_EX_LAYERED.0 != 0 && GetLayeredWindowAttributes(h, None, Some(&mut full), Some(&mut how)).is_ok() && how.contains(LWA_ALPHA) && full == 0 {
            return false;
        }
        !matches!(name.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

/// Does another window lie under this one?
fn covered(h: HWND) -> bool {
    let own = place(h);
    let mut next = h;
    // The list can change while it is read, so it ends by itself.
    for _ in 0..2000 {
        next = match unsafe { GetWindow(next, GW_HWNDNEXT) } {
            Ok(n) if !n.is_invalid() => n,
            _ => return false,
        };
        if real(next) {
            let r = place(next);
            if r.right.min(own.right) - r.left.max(own.left) > 8 && r.bottom.min(own.bottom) - r.top.max(own.top) > 8 {
                return true;
            }
        }
    }
    false
}

impl Look {
    /// Is what lies behind the window seen sharply, so that its words would run through ours?
    fn through(&self) -> bool {
        self.glass && self.sharp
    }
}

impl Window {
    /// Another window came under this one, or went.
    pub(crate) fn look_under(&mut self) {
        if !self.look.through() || unsafe { IsIconic(self.hwnd) }.as_bool() {
            self.stop_timer(T_UNDER);
            self.under = None;
            return;
        }
        let now = Some(covered(self.hwnd));
        if self.under != now {
            self.under = now;
            self.redraw();
        }
    }

    /// What the window is cleared with. The ground comes and goes softly.
    pub(crate) fn ground(&mut self) -> Color {
        let clear = self.look.clear;
        if !self.look.through() {
            return clear;
        }
        if self.under.is_none() {
            self.under = Some(covered(self.hwnd));
            self.put_slide(SLIDE_UNDER, if self.under == Some(true) { 1. } else { 0. });
            self.timer(T_UNDER, EVERY);
        }
        let to = if self.under == Some(true) { 1. } else { 0. };
        let much = GROUND * self.glide(SLIDE_UNDER, to, to, 0.18);
        if much <= 0. {
            return clear;
        }
        alpha(self.look.card, clear.a + (1. - clear.a) * much)
    }
}
