//! The network, shown in Kept: the computers nearby, and the shared folders of one computer (`\\name`).
//! Windows does the asking (mpr.dll, loaded when the first such place is opened). A shared folder itself,
//! `\\name\folder`, is an ordinary folder and needs nothing from here.
use crate::base::*;
use std::ffi::c_void;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PWSTR, s, w};

/// The address of Network, as Windows writes it.
pub const NETWORK: &str = "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";

/// All of the network: the list of computers.
pub fn root(path: &str) -> bool {
    path.eq_ignore_ascii_case(NETWORK)
}

/// One computer, `\\name`, without a shared folder after it.
pub fn computer(path: &str) -> bool {
    path.strip_prefix("\\\\").is_some_and(|rest| !rest.is_empty() && !rest.trim_end_matches('\\').contains('\\'))
}

pub fn is(path: &str) -> bool {
    root(path) || computer(path)
}

#[repr(C)]
struct Resource {
    scope: u32,
    kind: u32,
    display: u32,
    usage: u32,
    local: PWSTR,
    remote: PWSTR,
    comment: PWSTR,
    provider: PWSTR,
}

struct Doors {
    open: unsafe extern "system" fn(u32, u32, u32, *const Resource, *mut isize) -> u32,
    next: unsafe extern "system" fn(isize, *mut u32, *mut c_void, *mut u32) -> u32,
    close: unsafe extern "system" fn(isize) -> u32,
}

/// The window of Windows that gives a shared folder a letter of its own, or takes one away.
pub fn letters(owner: windows::Win32::Foundation::HWND, connect: bool) {
    type Ask = unsafe extern "system" fn(windows::Win32::Foundation::HWND, u32) -> u32;
    const DISK: u32 = 1;
    unsafe {
        let Ok(net) = LoadLibraryW(w!("mpr.dll")) else { return };
        if let Some(ask) = GetProcAddress(net, if connect { s!("WNetConnectionDialog") } else { s!("WNetDisconnectDialog") }) {
            std::mem::transmute::<_, Ask>(ask)(owner, DISK);
        }
    }
}

fn doors() -> Option<&'static Doors> {
    static DOORS: std::sync::OnceLock<Option<Doors>> = std::sync::OnceLock::new();
    DOORS
        .get_or_init(|| unsafe {
            let net = LoadLibraryW(w!("mpr.dll")).ok()?;
            Some(Doors { open: std::mem::transmute(GetProcAddress(net, s!("WNetOpenEnumW"))?), next: std::mem::transmute(GetProcAddress(net, s!("WNetEnumResourceW"))?), close: std::mem::transmute(GetProcAddress(net, s!("WNetCloseEnum"))?) })
        })
        .as_ref()
}

/// The computers that Windows itself shows under Network. Other things stand there too, such as printers and
/// televisions; only what opens as `\\name` is taken.
fn near() -> Vec<String> {
    use windows::Win32::UI::Shell::{BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SIGDN_DESKTOPABSOLUTEPARSING};
    let _com = crate::files::Com::start();
    let mut found = Vec::new();
    unsafe {
        let Ok(all) = SHCreateItemFromParsingName::<_, _, IShellItem>(&windows::core::HSTRING::from(NETWORK), None).and_then(|n| n.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems)) else { return found };
        let mut one = [None];
        while all.Next(&mut one, None).is_ok() {
            let Some(item) = one[0].take() else { break };
            let Ok(name) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) else { continue };
            let whole = name.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const c_void));
            if computer(&whole) {
                found.push(whole.trim_matches('\\').to_string());
            }
        }
    }
    found
}

/// The names in such a place: computers without their `\\`, shared folders without their computer. An error is the number Windows gives.
pub fn list(path: &str) -> Result<Vec<String>, u32> {
    // File Explorer's own list first: today's Windows finds the computers in a way the older question below knows nothing of.
    let mut found = if root(path) { near() } else { Vec::new() };
    let Some(d) = doors() else { return if found.is_empty() { Err(50) } else { Ok(found) } };
    unsafe {
        let mut name = wide(path.trim_end_matches('\\'));
        let about = Resource { scope: 2, kind: 1, display: 0, usage: 2, local: PWSTR::null(), remote: PWSTR(name.as_mut_ptr()), comment: PWSTR::null(), provider: PWSTR::null() };
        let mut list = 0isize;
        // The computers that are near (5), or the disks (1) that one computer shares (2: all it has).
        let opened = if root(path) { (d.open)(5, 0, 0, std::ptr::null(), &mut list) } else { (d.open)(2, 1, 0, &about, &mut list) };
        if opened != 0 {
            return if found.is_empty() { Err(opened) } else { Ok(found) };
        }
        let mut room = vec![0u64; 4096]; // 32 KB, aligned for the pointers in it
        loop {
            let (mut count, mut size) = (u32::MAX, (room.len() * 8) as u32);
            let answer = (d.next)(list, &mut count, room.as_mut_ptr() as *mut c_void, &mut size);
            if answer != 0 && answer != 234 {
                break; // 259: no more
            }
            if answer == 234 {
                room.resize((size as usize).div_ceil(8) + 1, 0);
                continue;
            }
            let lines = std::slice::from_raw_parts(room.as_ptr() as *const Resource, count as usize);
            for line in lines {
                if line.remote.is_null() {
                    continue;
                }
                let remote = line.remote.to_string().unwrap_or_default();
                // 2: a computer, 3: a shared folder.
                let wanted = if root(path) { line.display == 2 } else { line.display == 3 && line.kind != 2 };
                let short = if root(path) { remote.trim_start_matches('\\') } else { leaf(&remote) };
                if wanted && !short.is_empty() && !found.iter().any(|f: &String| f.eq_ignore_ascii_case(short)) {
                    found.push(short.to_string());
                }
            }
        }
        (d.close)(list);
    }
    Ok(found)
}
