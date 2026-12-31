//! Links with other tools. Each tool is one small text file in %LOCALAPPDATA%\Kept\tools, which it can put there itself when it
//! is installed. docs/tools.md describes the lines. Snipt, Typt, Dockt and Kashkool are known already, without a file.
use crate::base::*;
use crate::words::tr;
use crate::settings::{folder, known_folder};
use crate::shell::{self, Line, line};
use crate::switch;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::WindowsProgramming::GetPrivateProfileStringW;
use windows::Win32::UI::Shell::*;
use windows::core::PCWSTR;

#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    /// Starts the program with these words. %1 is the file.
    Run(String),
    /// Copies the files and opens this page, where Ctrl+V puts them in.
    Page(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub label: String,
    /// The kinds of files it is for. Empty: it needs no file.
    pub kinds: Vec<String>,
    pub does: Does,
    pub program: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tool {
    pub name: String,
    pub program: String,
    /// Name and path, for the sidebar.
    pub places: Vec<(String, String)>,
    pub actions: Vec<Action>,
}

pub(crate) fn filled(text: &str) -> String {
    let mut out = [0u16; 4096];
    let n = unsafe { ExpandEnvironmentStringsW(&h(text), Some(&mut out)) } as usize;
    if n > 0 && n <= out.len() { crate::base::text(&out) } else { text.into() }
}

/// None when its program is not on this PC.
pub fn parse(text: &str) -> Option<Tool> {
    let mut t = Tool::default();
    for (key, value) in text.lines().filter_map(|l| l.trim().split_once('=')) {
        let parts: Vec<&str> = value.split('|').map(str::trim).collect();
        let kinds = |s: &str| s.split_whitespace().map(|k| k.to_lowercase()).collect::<Vec<_>>();
        match (key.trim(), &parts[..]) {
            ("name", [name]) => t.name = name.to_string(),
            ("program", [path]) => t.program = filled(path),
            ("place", [name, path]) => t.places.push((name.to_string(), filled(path))),
            ("button", [label, words]) => t.actions.push(Action { label: label.to_string(), kinds: Vec::new(), does: Does::Run(words.to_string()), program: String::new() }),
            ("file", [label, k, words]) => t.actions.push(Action { label: label.to_string(), kinds: kinds(k), does: Does::Run(words.to_string()), program: String::new() }),
            // Only real web pages, so that a file can't start something else this way.
            ("page", [label, k, address]) if address.starts_with("https://") => t.actions.push(Action { label: label.to_string(), kinds: kinds(k), does: Does::Page(address.to_string()), program: String::new() }),
            _ => {}
        }
    }
    let program = t.program.clone();
    t.actions.iter_mut().for_each(|a| a.program = program.clone());
    t.places.retain(|p| is_folder(&p.1));
    let runs = t.actions.iter().any(|a| matches!(a.does, Does::Run(_)));
    (!t.name.is_empty() && (!runs || exists(&t.program))).then_some(t)
}

fn snipt() -> Option<String> {
    let file = h(&join(&known_folder(&FOLDERID_RoamingAppData), "Snipt\\snipt.ini"));
    let read = |name: &str| {
        let mut value = [0u16; 1024];
        unsafe { GetPrivateProfileStringW(windows::core::w!("snipt"), &h(name), PCWSTR::null(), Some(&mut value), &file) };
        text(&value)
    };
    let program = read("exe");
    if program.is_empty() {
        return None;
    }
    let mut pictures = read("folder");
    if pictures.is_empty() {
        pictures = join(&known_folder(&FOLDERID_Pictures), "Snipt");
    }
    Some(format!(
        "name=Snipt\nprogram={program}\nplace=Snipt|{pictures}\nbutton=Capture an area|area\nbutton=Capture the whole screen|screen\nbutton=Capture a long page|page\n\
         button=Record a video|video\nbutton=Copy text from the screen|text\nbutton=Pick a colour|colour\nbutton=Recent captures|recent"
    ))
}

/// Where the program of the window of this class was started from.
fn running(class: &str) -> Option<String> {
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
    unsafe {
        let bar = FindWindowW(&h(class), None).ok()?;
        let mut id = 0;
        GetWindowThreadProcessId(bar, Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let mut path = [0u16; 1024];
        let mut size = path.len() as u32;
        let got = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(path.as_mut_ptr()), &mut size);
        _ = windows::Win32::Foundation::CloseHandle(process);
        got.ok().map(|_| String::from_utf16_lossy(&path[..size as usize]))
    }
}

/// The program of a tool that starts with Windows: it says there where it is.
fn at_start(names: &[&str], class: &str, note: &str) -> Option<String> {
    let run = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    let from_start = names.iter().find_map(|n| switch::read(run, n)).and_then(|s| s.trim_start_matches('"').split('"').next().map(str::to_string)).filter(|p| exists(p));
    // Not everyone lets it start with Windows. Then it is found while it runs, and remembered for the times it does not.
    let note = join(&folder(), note);
    match from_start.or_else(|| running(class)) {
        Some(found) => {
            if std::fs::read_to_string(&note).ok().as_deref() != Some(found.as_str()) {
                _ = std::fs::write(&note, &found);
            }
            Some(found)
        }
        None => std::fs::read_to_string(&note).ok().filter(|p| exists(p)),
    }
}

fn typt() -> Option<String> {
    let program = at_start(&["Typt", "Kashkool"], "KashkoolBar", "typt.txt")?; // its window kept the first name of the tool
    Some(format!("name=Typt\nprogram={program}\nbutton=Open the bar|\nbutton=Settings|settings"))
}

/// Whether this version of Dockt opens its search and its settings when asked. Test versions up to 404 would only start again.
fn asked_with_words(version: &str) -> bool {
    match version.split_once("-test.") {
        Some((_, number)) => number.parse::<u32>().is_ok_and(|n| n > 404),
        None => !version.is_empty() && !version.starts_with("0."),
    }
}

fn dockt() -> Option<String> {
    let program = at_start(&["Dockt"], "Dockt", "dockt.txt")?;
    asked_with_words(&crate::setups::version_of(&program)).then(|| format!("name=Dockt\nprogram={program}\nbutton=Search|--search\nbutton=Settings|--settings"))
}

const KASHKOOL: &str = "name=Kashkool
page=Open Kashkool||https://astonishing-rugelach-2c60c1.netlify.app/
page=Compress|.png .jpg .jpeg .webp|https://astonishing-rugelach-2c60c1.netlify.app/compress-image
page=Remove the background|.png .jpg .jpeg .webp|https://astonishing-rugelach-2c60c1.netlify.app/remove-background
page=Upscale with AI|.png .jpg .jpeg .webp|https://astonishing-rugelach-2c60c1.netlify.app/ai-image-upscaler
page=Turn into a vector|.png .jpg .jpeg .webp|https://astonishing-rugelach-2c60c1.netlify.app/image-vectorizer
page=Edit|.png .jpg .jpeg .webp|https://astonishing-rugelach-2c60c1.netlify.app/image-editor
page=Convert|.png .jpg .jpeg .webp|https://astonishing-rugelach-2c60c1.netlify.app/convert-image
page=Resize|.png .jpg .jpeg .webp|https://astonishing-rugelach-2c60c1.netlify.app/resize-image";

/// All tools on this PC. The files are few and small, so they are read whenever a menu needs them.
pub fn all() -> Vec<Tool> {
    let mut tools: Vec<Tool> = Vec::new();
    if let Ok(files) = std::fs::read_dir(join(&folder(), "tools")) {
        let mut files: Vec<_> = files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
        files.sort();
        tools.extend(files.iter().take(50).filter_map(|p| std::fs::read(p).ok()).filter_map(|b| parse(String::from_utf8_lossy(&b).trim_start_matches('\u{FEFF}'))));
    }
    for text in [snipt(), typt(), dockt(), Some(KASHKOOL.into())].into_iter().flatten() {
        if let Some(tool) = parse(&text)
            && !tools.iter().any(|t| t.name == tool.name)
        {
            tools.push(tool); // its own file wins
        }
    }
    tools
}

/// Menu lines for the selected files, or for none, and what each does. The first line is `first`.
pub fn lines(tools: &[Tool], paths: &[String], first: u32) -> (Vec<Line>, Vec<Action>) {
    let (mut out, mut actions) = (Vec::new(), Vec::new());
    let kinds: Vec<String> = paths.iter().map(|p| extension(p)).collect();
    for tool in tools {
        let fits = |a: &&Action| if paths.is_empty() { a.kinds.is_empty() } else { !a.kinds.is_empty() && kinds.iter().all(|k| a.kinds.iter().any(|w| w == k || w == "*")) };
        let mut below = Vec::new();
        for a in tool.actions.iter().filter(fits) {
            below.push(line(first + actions.len() as u32, &crate::words::said(&a.label)));
            actions.push(a.clone());
        }
        if !below.is_empty() {
            out.push(Line { text: tool.name.clone(), logo: tool.name.clone(), below, ..Default::default() });
        }
    }
    (out, actions)
}

/// What to tell the person afterwards, and whether it worked.
pub fn act(window: HWND, action: &Action, paths: &[String]) -> Option<(&'static str, bool)> {
    match &action.does {
        Does::Run(words) => {
            let started = if words.contains("%1") {
                paths.iter().take(30).all(|p| shell::open_with(None, None, &action.program, &words.replace("%1", p), parent(&action.program)))
            } else {
                shell::open_with(None, None, &action.program, words, parent(&action.program))
            };
            if started && words.contains("%1") && paths.len() > 30 {
                return Some((tr("The tool was started for the first 30 files."), true));
            }
            (!started).then_some((tr("The tool could not be started."), false))
        }
        Does::Page(address) => {
            if paths.is_empty() {
                shell::open_with(Some(window), None, address, "", "");
                return None;
            }
            if !shell::put_files(paths, false) {
                return Some((tr("The clipboard is in use by another program. Try again."), false));
            }
            shell::open_with(Some(window), None, address, "", "");
            Some((tr("Copied. Press Ctrl+V on the page to put it in."), true))
        }
    }
}
