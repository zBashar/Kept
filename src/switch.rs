//! The switch that makes folders open in Kept instead of File Explorer. Everything it changes belongs to the signed-in person
//! only, needs no administrator, and is taken back completely when it is turned off. Windows' own explorer stays as it is.
//! Used by Kept and by the small opener, which can turn it off when Kept itself is gone.
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

const OWN: &str = "Software\\Kept";
/// What opens when a folder or a disk is opened, in Windows itself and in any program.
const FOLDERS: [&str; 2] = ["Software\\Classes\\Directory\\shell", "Software\\Classes\\Drive\\shell"];
/// What Windows + E opens.
const NEW_WINDOW: &str = "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const START: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// So it can also be turned off in Settings > Apps, even without Kept.
const LISTED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\KeptSwitch";
/// Where that line was up to version 1.0.2. The name now belongs to the installed program, if Kept was installed.
const LISTED_BEFORE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Kept";

/// The line of the switch from an older version goes. A line the installer wrote under the same name stays.
fn remove_line_before() -> bool {
    match read(LISTED_BEFORE, "UninstallString") {
        Some(command) if command.contains("--off") => {
            remove(LISTED_BEFORE);
            false
        }
        Some(_) => true, // installed: removing Kept there turns the switch off as well
        None => false,
    }
}

pub fn read(key: &str, name: &str) -> Option<String> {
    let mut value = [0u16; 2048];
    let mut size = 4096;
    let got = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(value.as_mut_ptr() as *mut _), Some(&mut size)) };
    (got == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&value[..(size as usize / 2).saturating_sub(1)]))
}

/// The same from the part of the registry that belongs to the whole PC.
pub fn read_machine(key: &str, name: &str) -> Option<String> {
    let mut value = [0u16; 256];
    let mut size = 512;
    let got = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(value.as_mut_ptr() as *mut _), Some(&mut size)) };
    (got == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&value[..(size as usize / 2).saturating_sub(1)]))
}

fn write(key: &str, name: &str, value: &str) -> bool {
    let units: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(units.as_ptr() as *const _), units.len() as u32 * 2) == ERROR_SUCCESS }
}

fn remove(key: &str) {
    unsafe { _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) }
}
fn remove_value(key: &str, name: &str) {
    unsafe { _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) }
}
/// Only when nothing is in it.
fn remove_empty(key: &str) {
    let mut parts = key;
    while parts.matches('\\').count() > 1 {
        unsafe {
            let mut opened = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(parts), None, KEY_READ, &mut opened) != ERROR_SUCCESS {
                return;
            }
            let (mut keys, mut values) = (1, 1);
            _ = RegQueryInfoKeyW(opened, None, None, None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None);
            _ = RegCloseKey(opened);
            if keys + values > 0 {
                return;
            }
            _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(parts));
        }
        parts = &parts[..parts.rfind('\\').unwrap()];
    }
}

/// A number that Windows keeps for the signed-in person.
pub fn number(key: &str, name: &str) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let got = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut value as *mut _ as *mut _), Some(&mut size)) };
    (got == ERROR_SUCCESS).then_some(value)
}

/// What Windows starts when the person signs in, by a name of ours. None takes it away again.
pub fn start_with_windows(name: &str, command: Option<&str>) {
    match command {
        Some(command) => _ = write(START, name, command),
        None => remove_value(START, name),
    }
}

/// Asked by the task at the sign-in, which is long before Windows gets to what stands under "Run": whether that value
/// would start the program in this very file. The value stays the switch, and so does the list of Windows itself
/// (Settings > Apps > Startup, Task Manager), whose no is an odd first number.
pub fn wanted_at_sign_in(name: &str, program: &str) -> bool {
    let mut mark = [0u8; 64];
    let mut size = mark.len() as u32;
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
    let said = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, &HSTRING::from(name), RRF_RT_REG_BINARY, None, Some(mark.as_mut_ptr() as *mut _), Some(&mut size)) } == ERROR_SUCCESS;
    read(START, name).is_some_and(|v| v.to_lowercase().contains(&program.to_lowercase())) && !(said && size > 0 && mark[0] & 1 == 1)
}

/// Where Kept is, while the switch is on.
pub fn program() -> Option<String> {
    read(OWN, "Program").filter(|p| !p.is_empty())
}

/// False: Windows did not allow it, and nothing was changed.
pub fn on(program: &str, opener: &str) -> bool {
    let first = self::program().is_none();
    let mut ok = write(OWN, "Program", program);
    for (i, key) in FOLDERS.iter().enumerate() {
        // Another program may have done the same. It gets its place back afterwards.
        if first && let Some(before) = read(key, "").filter(|b| !b.is_empty() && b != "kept") {
            ok &= write(OWN, &format!("Before{i}"), &before);
        }
        ok &= write(&format!("{key}\\kept"), "", "Open in Kept") && write(&format!("{key}\\kept\\command"), "", &format!("\"{opener}\" \"%1\""));
        ok &= write(key, "", "kept");
    }
    let command = format!("{NEW_WINDOW}\\shell\\opennewwindow\\command");
    ok &= write(&command, "", &format!("\"{opener}\" --window")) && write(&command, "DelegateExecute", "");
    ok &= write(START, "Kept", &format!("\"{program}\" --wait"));
    if remove_line_before() {
        remove(LISTED);
    } else {
        write(LISTED, "DisplayName", "Kept in place of File Explorer");
        write(LISTED, "DisplayIcon", program);
        write(LISTED, "Publisher", "Bashar");
        write(LISTED, "UninstallString", &format!("\"{opener}\" --off"));
    }
    if !ok {
        off();
        return false;
    }
    tell();
    true
}

pub fn off() -> bool {
    for (i, key) in FOLDERS.iter().enumerate() {
        match read(OWN, &format!("Before{i}")) {
            Some(before) => _ = write(key, "", &before),
            None if read(key, "").as_deref() == Some("kept") => remove_value(key, ""),
            None => {}
        }
        remove(&format!("{key}\\kept"));
        remove_empty(key);
    }
    remove(NEW_WINDOW);
    remove_value(START, "Kept");
    remove(LISTED);
    remove_line_before();
    remove(OWN);
    tell();
    program().is_none()
}

fn tell() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}
