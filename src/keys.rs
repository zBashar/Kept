//! Shortcuts of one's own. They are lines in keys.txt next to the settings, such as `Ctrl+Shift+N = New folder`,
//! and come before the built-in ones. The file is read again when it has changed.
use crate::base::*;
use std::cell::RefCell;
use std::time::{Instant, SystemTime};

/// What a shortcut can do, besides `Open: <a folder or file>`.
pub const ACTIONS: [&str; 30] = [
    "New folder", "New tab", "Close tab", "Copy", "Cut", "Paste", "Delete", "Rename", "Select all", "Select the others", "Duplicate", "New text file", "Undo", "Refresh", "Go up", "Go back", "Go forward", "Search", "Address",
    "Preview", "Details", "Columns", "Gallery", "Large icons", "Side by side", "Terminal", "Copy path", "Folder sizes", "Hidden files", "Send to phone",
];

pub const CONTROL: u32 = 1 << 16;
pub const SHIFT: u32 = 2 << 16;
pub const ALT: u32 = 4 << 16;

/// `Ctrl+Shift+N` as one number: the key of Windows, with the keys held along in the high part.
pub fn combination(text: &str) -> Option<u32> {
    let mut all = 0;
    let mut key = None;
    for part in text.split('+').map(|p| p.trim().to_lowercase()) {
        let code = match part.as_str() {
            "ctrl" | "control" => { all |= CONTROL; continue }
            "shift" => { all |= SHIFT; continue }
            "alt" => { all |= ALT; continue }
            "space" => 0x20,
            "enter" | "return" => 0x0D,
            "tab" => 0x09,
            "backspace" => 0x08,
            "delete" | "del" => 0x2E,
            "insert" => 0x2D,
            "home" => 0x24,
            "end" => 0x23,
            "pageup" => 0x21,
            "pagedown" => 0x22,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => p.as_bytes()[0].to_ascii_uppercase() as u32,
            p if p.starts_with('f') => match p[1..].parse::<u32>() {
                Ok(n @ 1..=24) => 0x6F + n,
                _ => return None,
            },
            _ => return None,
        };
        if key.replace(code).is_some() {
            return None; // two keys that are not held along
        }
    }
    key.map(|k| all | k)
}

/// Every line that says something: the keys and the action as written, the action's spelling set right.
pub fn read(text: &str) -> Vec<(u32, String)> {
    let mut found = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let Some((keys, action)) = line.split_once('=') else { continue };
        let (Some(keys), action) = (combination(keys), action.trim()) else { continue };
        let known = ACTIONS.iter().find(|a| a.eq_ignore_ascii_case(action)).map(|a| a.to_string());
        let open = action.get(..5).filter(|s| s.eq_ignore_ascii_case("open:")).map(|_| format!("Open: {}", action[5..].trim().trim_matches('"')));
        if let Some(action) = known.or(open) {
            found.push((keys, action));
        }
    }
    found
}

pub fn file() -> String {
    join(&crate::settings::folder(), "keys.txt")
}

/// What the file says when Kept makes it.
pub fn first_text() -> String {
    let mut text = String::from(
        "# Your own shortcuts for Kept. One on each line: the keys, then =, then what they do.\r\n# Save this file and go back to Kept: they work at once. They win over Kept's own shortcuts.\r\n# A line that starts with # does nothing. Take the # away to turn a line on.\r\n#\r\n# Ctrl+Shift+D = Side by side\r\n# F9 = Open: C:\\Users\r\n# Alt+1 = Columns\r\n#\r\n# Keys: Ctrl, Shift, Alt, the letters and numbers, F1 to F12, Space, Enter, Tab, Delete, Home, End, PageUp, PageDown, Left, Right, Up, Down.\r\n#\r\n# What they can do:\r\n#   Open: a folder or a file, with its whole path\r\n",
    );
    for action in ACTIONS {
        text.push_str(&format!("#   {action}\r\n"));
    }
    text
}

struct Known {
    looked: Option<Instant>,
    changed: Option<SystemTime>,
    keys: Vec<(u32, String)>,
}

thread_local! {
    static KNOWN: RefCell<Known> = const { RefCell::new(Known { looked: None, changed: None, keys: Vec::new() }) };
}

/// What these keys do, if the person gave them something to do. Looks at the file at most once a second.
pub fn action(keys: u32) -> Option<String> {
    KNOWN.with_borrow_mut(|k| {
        if k.looked.is_none_or(|t| t.elapsed().as_millis() > 1000) {
            k.looked = Some(Instant::now());
            let changed = std::fs::metadata(file()).and_then(|m| m.modified()).ok();
            if changed != k.changed {
                k.changed = changed;
                k.keys = std::fs::read(file()).map_or(Vec::new(), |b| read(&String::from_utf8_lossy(&b)));
            }
        }
        k.keys.iter().find(|(c, _)| *c == keys).map(|(_, a)| a.clone())
    })
}
