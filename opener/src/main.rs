//! Windows starts this for every folder that is opened while Kept takes the place of File Explorer. It passes the folder on to
//! the Kept that is running, or starts it. If Kept can't answer or is gone, the folder opens in File Explorer as always.
//!   opener.exe "C:\folder"
//!   opener.exe --window      Windows + E
//!   opener.exe --off         back to File Explorer for good
#![windows_subsystem = "windows"]

#[path = "../../src/switch.rs"]
#[allow(dead_code)]
mod switch;

use std::os::windows::process::CommandExt;
use std::process::{Command, exit};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::Sleep;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

fn running() -> Option<HWND> {
    unsafe { FindWindowW(w!("KeptHome"), PCWSTR::null()).ok() }
}

fn hand_over(home: HWND, window: bool, path: &str) -> bool {
    let request: Vec<u16> = format!("{}\n{path}", if window { "window" } else { "tab" }).encode_utf16().collect();
    let data = COPYDATASTRUCT { dwData: 1, cbData: request.len() as u32 * 2, lpData: request.as_ptr() as *mut _ };
    let (mut answer, mut process) = (0, 0);
    unsafe {
        GetWindowThreadProcessId(home, Some(&mut process));
        _ = AllowSetForegroundWindow(process); // it may come to the front
        SendMessageTimeoutW(home, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut answer));
    }
    answer == 1
}

fn main() {
    // As it was written, because a disk arrives as "C:\" and its last quote would be read as part of the name.
    let mut path = std::env::args_os().nth(1).unwrap_or_default().to_string_lossy().trim_matches('"').to_string();
    if path == "--off" {
        switch::off();
        // The helper that catches Windows + E reads again what is wanted, and ends.
        unsafe {
            if let Ok(helper) = FindWindowW(w!("KeptStart"), PCWSTR::null()) {
                _ = PostMessageW(Some(helper), WM_APP + 4, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    let window = path == "--window";
    if window {
        path.clear();
    } else if path.ends_with(':') {
        path.push('\\');
    }

    if running().is_some_and(|home| hand_over(home, window, &path)) {
        return;
    }
    match switch::program() {
        Some(program) if std::path::Path::new(&program).exists() => {
            // It only gets ready. The folder follows as soon as it listens, so it is never opened twice.
            if let Ok(mut kept) = Command::new(&program).arg("--wait").spawn() {
                for _ in 0..200 {
                    if let Some(home) = running() {
                        let asked = std::time::Instant::now();
                        if hand_over(home, window, &path) {
                            return;
                        }
                        // Refused at once: that was a Kept on its way out, and the new one follows. A long silence
                        // is one that is stuck, and it may still take the folder later: it is not asked again.
                        if asked.elapsed().as_millis() > 500 {
                            break;
                        }
                    }
                    if kept.try_wait().is_ok_and(|s| s.is_some()) && running().is_none() {
                        break;
                    }
                    unsafe { Sleep(25) }
                }
            }
        }
        _ => _ = switch::off(), // Kept was deleted: put everything back
    }
    let mut explorer = Command::new("explorer.exe");
    if !path.is_empty() {
        explorer.raw_arg(format!("\"{path}\""));
    }
    exit(if explorer.spawn().is_ok() { 0 } else { 1 });
}
