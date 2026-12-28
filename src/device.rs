//! Phones, cameras and players on a cable. They have no drive letter: Windows shows them below This PC, and only
//! Windows can read them. So Kept asks Windows for what is in them, item by item, and has Windows copy out of them.
//! Looking in and copying out only; nothing is changed on the device.
use crate::base::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, Interface};

/// This PC, as Windows writes it. A device is `<this>\\\?\usb#...`, and what is in it follows after more `\`.
pub const PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

/// What comes after This PC in the address of a device or of something in one.
fn below(path: &str) -> Option<&str> {
    let head = path.get(..PC.len())?;
    if !head.eq_ignore_ascii_case(PC) {
        return None;
    }
    path[PC.len()..].strip_prefix("\\\\\\?\\").filter(|rest| !rest.is_empty())
}

/// A device on a cable, or a folder or file in one.
pub fn is(path: &str) -> bool {
    below(path).is_some()
}

/// The folder above: for the device itself that is This PC (""). None: not a device at all.
pub fn parent(path: &str) -> Option<&str> {
    let rest = below(path)?.trim_end_matches('\\');
    Some(match rest.rfind('\\') {
        Some(cut) => &path[..path.len() - (below(path)?.len() - cut)],
        None => "",
    })
}

#[derive(Default, Clone)]
pub struct Entry {
    pub name: String,
    /// The whole address, to go on with.
    pub path: String,
    pub folder: bool,
    pub size: u64,
    pub modified: u64,
}

const SIZE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB725F130_47EF_101A_A5F1_02608C9EEBAC), pid: 12 };
const FILE_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x41CF5AE0_F75A_4806_BD87_59C7D9248EB9), pid: 100 };
const MODIFIED: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB725F130_47EF_101A_A5F1_02608C9EEBAC), pid: 14 };

/// The name with its ending, also where Windows is set to hide endings.
fn name_of(item: &IShellItem) -> Option<String> {
    unsafe {
        let whole = item.cast::<IShellItem2>().and_then(|more| more.GetString(&FILE_NAME)).map(owned).ok().filter(|n| !n.is_empty());
        whole.or_else(|| item.GetDisplayName(SIGDN_NORMALDISPLAY).map(owned).ok())
    }
}

fn entry(item: &IShellItem) -> Option<Entry> {
    unsafe {
        let name = name_of(item)?;
        let path = owned(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?);
        let folder = item.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).is_ok_and(|a| a.contains(SFGAO_FOLDER) && !a.contains(SFGAO_STREAM));
        let (mut size, mut modified) = (0, 0);
        if let Ok(more) = item.cast::<IShellItem2>() {
            if !folder {
                size = more.GetUInt64(&SIZE).unwrap_or(0);
            }
            modified = more.GetFileTime(&MODIFIED).map_or(0, |t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64);
        }
        Some(Entry { name, path, folder, size, modified })
    }
}

/// What Windows shows in this place. On a thread with COM started. Err: the number Windows gave.
pub fn list(path: &str) -> Result<Vec<Entry>, u32> {
    unsafe {
        let code = |e: windows::core::Error| e.code().0 as u32 & 0xFFFF;
        let item: IShellItem = SHCreateItemFromParsingName(&h(path), None).map_err(code)?;
        let all: IEnumShellItems = item.BindToHandler(None, &BHID_EnumItems).map_err(code)?;
        let mut out = Vec::new();
        loop {
            let mut one = [None];
            let mut got = 0;
            if all.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            out.extend(one[0].as_ref().and_then(entry));
        }
        Ok(out)
    }
}

/// The devices that are plugged in now, for the list of This PC.
pub fn plugged() -> Vec<Entry> {
    list(PC).unwrap_or_default().into_iter().filter(|e| is(&e.path)).collect()
}

/// What Windows calls this place: the name of the phone, or of a folder in it.
pub fn name(path: &str) -> String {
    unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&h(path), None).and_then(|i| i.GetDisplayName(SIGDN_NORMALDISPLAY)).map(owned).unwrap_or_default() }
}

/// Has Windows copy these out of the device into a folder on this PC, folders with all that is in them. Answers what
/// arrived. `each` is told after every one and stops the rest by answering false.
pub fn take(paths: &[String], folder: &str, mut each: impl FnMut() -> bool) -> std::io::Result<Vec<String>> {
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    let failed = |e: windows::core::Error| std::io::Error::other(e.message());
    let mut made = Vec::new();
    unsafe {
        let to: IShellItem = SHCreateItemFromParsingName(&h(folder), None).map_err(failed)?;
        for path in paths.iter().filter(|p| !p.is_empty()) {
            let from: IShellItem = SHCreateItemFromParsingName(&h(path), None).map_err(failed)?;
            let name = name_of(&from).unwrap_or_default();
            // One at a time, so that it can be stopped in between and a wrong one does not take the others with it.
            let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(failed)?;
            work.SetOperationFlags(FOF_NO_UI | FOF_NOCONFIRMMKDIR | FOF_RENAMEONCOLLISION).map_err(failed)?;
            work.CopyItem(&from, &to, None, None).map_err(failed)?;
            work.PerformOperations().map_err(failed)?;
            if work.GetAnyOperationsAborted().is_ok_and(|a| a.as_bool()) {
                return Err(std::io::Error::other("Windows did not copy it"));
            }
            made.push(join(folder, &name));
            if !each() {
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
            }
        }
    }
    Ok(made)
}

/// One change on the device, done by Windows without its own questions: Kept has asked before.
fn change(order: impl FnOnce(&IFileOperation) -> windows::core::Result<()>) -> std::io::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    let work = || unsafe {
        let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        work.SetOperationFlags(FOF_NO_UI | FOF_NOCONFIRMMKDIR | FOF_RENAMEONCOLLISION)?;
        order(&work)?;
        work.PerformOperations()?;
        Ok(work.GetAnyOperationsAborted().is_ok_and(|a| a.as_bool()))
    };
    match work() {
        Ok(false) => Ok(()),
        Ok(true) => Err(std::io::Error::other("the device did not allow it")),
        Err(e) => Err(std::io::Error::other(windows::core::Error::message(&e))),
    }
}

pub fn new_folder(folder: &str, name: &str) -> std::io::Result<()> {
    change(|work| unsafe { work.NewItem(&SHCreateItemFromParsingName::<_, _, IShellItem>(&h(folder), None)?, 0x10, &h(name), None, None) })
}

pub fn rename(path: &str, name: &str) -> std::io::Result<()> {
    change(|work| unsafe { work.RenameItem(&SHCreateItemFromParsingName::<_, _, IShellItem>(&h(path), None)?, &h(name), None) })
}

pub fn remove(paths: &[String]) -> std::io::Result<()> {
    change(|work| {
        for path in paths {
            unsafe { work.DeleteItem(&SHCreateItemFromParsingName::<_, _, IShellItem>(&h(path), None)?, None)? }
        }
        Ok(())
    })
}
