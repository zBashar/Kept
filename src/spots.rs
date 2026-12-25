//! Files put where one likes, as on a Mac: in the views with large icons a file can be dragged to any spot of its
//! folder and stays there. "Clean up" puts a folder back in rows.
//!
//! Kept in the text file `spots.txt`, one line for each file: the folder, the name, and how far right and down.

use crate::base::*;
use std::cell::RefCell;
use std::collections::HashMap;

pub type Folder = HashMap<String, (f32, f32)>;

thread_local! {
    static ALL: RefCell<Option<HashMap<String, Folder>>> = const { RefCell::new(None) };
}

fn file() -> String {
    join(&crate::settings::folder(), "spots.txt")
}

fn with<T>(act: impl FnOnce(&mut HashMap<String, Folder>) -> T) -> T {
    ALL.with(|all| {
        let mut all = all.borrow_mut();
        let map = all.get_or_insert_with(|| {
            let mut map: HashMap<String, Folder> = HashMap::new();
            for line in std::fs::read_to_string(file()).unwrap_or_default().lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                if let [folder, name, x, y] = parts[..]
                    && let (Ok(x), Ok(y)) = (x.parse(), y.parse())
                {
                    map.entry(folder.to_string()).or_default().insert(name.to_string(), (x, y));
                }
            }
            map
        });
        act(map)
    })
}

fn save(map: &HashMap<String, Folder>) {
    let mut text = String::new();
    for (folder, spots) in map {
        for (name, (x, y)) in spots {
            text += &format!("{folder}\t{name}\t{x:.0}\t{y:.0}\n");
        }
    }
    _ = std::fs::write(file(), text);
}

/// Whether anything in this folder has a spot of its own.
pub fn any(folder: &str) -> bool {
    with(|map| map.get(&key(folder)).is_some_and(|f| !f.is_empty()))
}

/// Everything in this folder that has a spot of its own.
pub fn of(folder: &str) -> Folder {
    with(|map| map.get(&key(folder)).cloned().unwrap_or_default())
}

pub fn get(folder: &str, name: &str) -> Option<(f32, f32)> {
    with(|map| map.get(&key(folder))?.get(name).copied())
}

/// How far down the lowest one is.
pub fn lowest(folder: &str) -> f32 {
    with(|map| map.get(&key(folder)).map_or(0., |f| f.values().fold(0f32, |low, s| low.max(s.1))))
}

pub fn set(folder: &str, spots: &[(String, (f32, f32))]) {
    with(|map| {
        let f = map.entry(key(folder)).or_default();
        for (name, spot) in spots {
            f.insert(name.clone(), *spot);
        }
        save(map);
    });
}

/// Everything in the folder goes back into rows.
pub fn clear(folder: &str) {
    with(|map| {
        if map.remove(&key(folder)).is_some() {
            save(map);
        }
    });
}
