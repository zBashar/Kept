//! Keys and mouse.
use crate::app::*;
use crate::words::{tr, trf};
use crate::base::*;
use crate::field::down;
use crate::files::Sort;
use crate::look::*;
use crate::shell;
use crate::window::*;
use windows::Win32::UI::Controls::TTM_POP;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

impl Window {
    // ------------------------------------------------------------ selecting

    pub fn select_none(&mut self) {
        self.tab_mut().items.iter_mut().for_each(|i| i.selected = false);
        self.redraw();
    }
    pub fn select_all(&mut self) {
        self.tab_mut().items.iter_mut().for_each(|i| i.selected = true);
        self.redraw();
    }
    /// What was selected is not any more, and the rest is.
    pub fn select_others(&mut self) {
        self.tab_mut().items.iter_mut().for_each(|i| i.selected = !i.selected);
        self.redraw();
    }
    /// A copy of each selected file beside it, as "name - Copy".
    pub fn duplicate(&mut self) {
        let t = self.tab();
        let (folder, paths) = (t.path.clone(), t.selected());
        if folder.is_empty() || paths.is_empty() || !t.query.is_empty() || t.drives() || self.only_reading() || self.only_here() {
            return;
        }
        self.start(crate::jobs::Job { kind: crate::jobs::Kind::Copy, paths, folder, ..Default::default() });
    }

    pub fn select_only(&mut self, index: usize) {
        self.select_none();
        let t = self.tab_mut();
        if let Some(item) = t.items.get_mut(index) {
            item.selected = true;
            (t.focus, t.anchor) = (Some(index), Some(index));
        }
    }

    fn select_to(&mut self, index: usize, add: bool) {
        if !add {
            self.select_none();
        }
        let t = self.tab_mut();
        let anchor = *t.anchor.get_or_insert(t.focus.unwrap_or(0));
        let last = t.items.len().saturating_sub(1);
        t.items[anchor.min(index)..=anchor.max(index).min(last)].iter_mut().for_each(|i| i.selected = true);
        t.focus = Some(index);
        self.redraw();
    }

    fn move_to(&mut self, index: isize) {
        let count = self.tab().items.len();
        if count == 0 {
            return;
        }
        let index = index.clamp(0, count as isize - 1) as usize;
        if down(VK_SHIFT) {
            self.select_to(index, down(VK_CONTROL));
        } else if down(VK_CONTROL) {
            self.tab_mut().focus = Some(index);
        } else {
            self.select_only(index);
        }
        self.reveal(index);
    }

    pub fn index_at(&self, p: Dot) -> Option<usize> {
        let t = self.tab();
        let g = self.grid(t);
        let (x, y) = if g.aside { (p.x - g.area.l - g.left + t.scroll, p.y - g.area.t - g.top) } else { (p.x - g.area.l - g.left, p.y - g.area.t - g.top + t.scroll) };
        if g.free && g.area.has(p) {
            // What was put by hand lies on top.
            if let Some(i) = (0..t.items.len()).rev().find(|&i| g.spot(t, i).is_some() && g.place(t, i).has(p)) {
                return Some(i);
            }
        }
        if !g.area.has(p) {
            return None;
        }
        g.index_at(t, x, y).filter(|&index| g.spot(t, index).is_none())
    }

    pub fn scroll_by(&mut self, amount: f32) {
        self.tab_mut().scroll_to += amount;
        if self.hot.hot == Hot::List {
            self.hot.index = usize::MAX;
        }
        self.redraw();
    }

    // ------------------------------------------------------------ keys

    pub fn copy_path(&mut self) {
        let t = self.tab();
        let paths = t.selected();
        let text = if paths.is_empty() { t.path.clone() } else { paths.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join("\r\n") };
        if !text.is_empty() && shell::put_text(&text) {
            self.say(tr("Path copied"), true);
        }
    }

    /// One of the actions that keys.rs lists, by its name.
    pub fn act(&mut self, action: &str) {
        if self.field == Some(Which::Rename) {
            self.end_rename(true);
        }
        match action {
            "New folder" => self.new_folder(),
            "New tab" => self.add_tab("", true),
            "Close tab" => self.close_tab(self.current),
            "Copy" => self.copy_files(false),
            "Cut" => self.copy_files(true),
            "Paste" => self.paste_files(),
            "Delete" => self.delete_files(false),
            "Rename" => self.rename_selected(),
            "Select all" => self.select_all(),
            "Select the others" => self.select_others(),
            "Duplicate" => self.duplicate(),
            "New text file" => self.new_file(),
            "Undo" => self.undo(),
            "Refresh" => self.load(self.current, true),
            "Go up" => self.go_up(),
            "Go back" => self.step(true),
            "Go forward" => self.step(false),
            "Search" => self.edit_search(),
            "Address" => self.edit_address(),
            "Preview" => self.toggle_preview(),
            "Details" => self.set_view(0),
            "Columns" => self.set_view(-1),
            "Small icons" => self.set_view(crate::paint::SMALL),
            "List" => self.set_view(crate::paint::LIST),
            "Gallery" => self.set_view(crate::paint::GALLERY),
            "Large icons" => self.set_view(176),
            "Side by side" => self.beside(),
            "Copy path" => self.copy_path(),
            "Send to phone" => {
                let paths = if self.tab().drives() { Vec::new() } else { self.tab().selected() };
                self.share(paths);
            }
            "Terminal" | "Folder sizes" | "Hidden files" => self.menu_action(action),
            _ => {
                let Some(path) = action.strip_prefix("Open: ").map(str::to_string) else { return };
                if is_folder(&path) {
                    self.go(&path);
                } else if exists(&path) {
                    self.later(move |h| shell::open_file(h, &path));
                } else {
                    self.say(&trf("{} is not there", &[&path]), false);
                }
            }
        }
        self.redraw();
    }

    /// The answer to an address that was typed.
    pub fn address_found(&mut self, typed: &str, path: Option<(String, bool)>) {
        // Something else was done in the meantime: then it stays that way.
        if self.field != Some(Which::Address) || self.address.text() != typed {
            return;
        }
        match path {
            None => {
                self.say(&trf("Can't find \"{}\"", &[typed]), false);
                self.address.select_all();
            }
            Some((path, folder)) => {
                self.notice.clear();
                self.focus(None);
                if folder {
                    self.go(&path);
                } else {
                    self.go(parent(&path));
                    self.tab_mut().pick = vec![path];
                }
            }
        }
        self.redraw();
    }

    pub fn clear_search(&mut self) {
        self.search.set("", false);
        self.search_changed();
    }

    pub fn rename_selected(&mut self) {
        let t = self.tab();
        let which = t.focus.filter(|&f| t.items.get(f).is_some_and(|i| i.selected)).or_else(|| t.items.iter().position(|i| i.selected));
        if let Some(index) = which {
            self.start_rename(index);
        }
    }

    /// True: it was for us.
    pub fn key(&mut self, key: VIRTUAL_KEY) -> bool {
        let (control, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
        // The person's own shortcuts come first. While typing, only those with Ctrl or Alt, so that letters stay letters.
        if !matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU) && (control || alt || self.field.is_none()) {
            let keys = key.0 as u32 | if control { crate::keys::CONTROL } else { 0 } | if shift { crate::keys::SHIFT } else { 0 } | if alt { crate::keys::ALT } else { 0 };
            if let Some(action) = crate::keys::action(keys) {
                self.act(&action);
                return true;
            }
        }
        if self.pick.as_ref().is_some_and(|p| p.save) && key == VIRTUAL_KEY(0x53) && down(VK_CONTROL) {
            self.answer_save();
            return true;
        }
        if self.pick.is_some() && key == VK_ESCAPE && self.field.is_none() && !self.looking && self.sheet.is_none() {
            self.answer_pick(None);
            return true;
        }
        if self.sheet.is_some() && self.field.is_none() && self.sheet_key(key) {
            return true;
        }
        if self.sharing.is_some() {
            if matches!(key, VK_ESCAPE | VK_RETURN) {
                self.end_share();
            }
            return !matches!(key, VK_SHIFT | VK_CONTROL | VK_MENU);
        }
        if self.asking.is_some() && self.field != Some(Which::Key) {
            match key {
                VK_ESCAPE => self.end_ask(),
                VK_RETURN => self.unlock(),
                _ => {}
            }
            return key == VK_ESCAPE || key == VK_RETURN || control || alt || matches!(key.0, 0x21..=0x2E | 0x70..=0x7B);
        }
        // On a locked PDF letters and numbers are its password, and `char` takes them.
        let word = !control && !alt && matches!(key.0, 0x30..=0x5A | 0x60..=0x6F | 0xBA..=0xE2) && (self.locked() || self.takes_sample());
        if self.looking && !matches!(self.field, Some(Which::Key | Which::Sample)) && !word {
            // In a PDF the keys for up and down turn its pages; left and right go to the next file, as ever.
            let focus_pdf = self.tab().focus.and_then(|f| self.tab().items.get(f)).is_some_and(|i| !i.folder() && crate::peek::is_pdf(&i.name));
            let turn = match key {
                VK_DOWN | VK_NEXT => 1,
                VK_UP | VK_PRIOR => -1,
                VK_HOME => -100_000,
                VK_END => 100_000,
                _ => 0,
            };
            if focus_pdf && turn != 0 && self.pdf_turn(turn) {
                return true;
            }
            let step = match key {
                VK_RIGHT | VK_DOWN => 1,
                VK_LEFT | VK_UP => -1,
                _ => 0,
            };
            let (focus, count) = (self.tab().focus.unwrap_or(0), self.tab().items.len());
            if step != 0 && count > 0 {
                let next = (focus as isize + step).clamp(0, count as isize - 1) as usize;
                self.select_only(next);
                self.reveal(next);
                self.autoplay();
                return true;
            }
            match key {
                VK_SPACE | VK_SHIFT | VK_CONTROL | VK_MENU => return false, // the space closes it in `char`
                VK_RETURN => self.open(focus, false),
                _ => {}
            }
            if key == VK_RETURN {
                self.looking = false;
            }
            self.look_away();
            self.redraw();
            if matches!(key, VK_RETURN | VK_ESCAPE) {
                return true;
            }
        }

        // These work wherever the caret is.
        if alt && !control {
            match key {
                VK_LEFT => self.step(true),
                VK_RIGHT => self.step(false),
                VK_UP => self.go_up(),
                VK_D => self.edit_address(),
                VK_P => self.toggle_preview(),
                VK_RETURN => {
                    let mut paths = self.tab().selected();
                    if paths.is_empty() && !self.tab().path.is_empty() {
                        paths.push(self.tab().path.clone());
                    }
                    if !paths.is_empty() {
                        self.later(move |h| shell::properties(h, &paths));
                    }
                }
                _ => return false, // Alt+F4 and the window menu
            }
            return true;
        }
        if control && !alt {
            let used = match key {
                VK_T if shift => {
                    if let Some(path) = self.closed.pop() {
                        self.add_tab(&path, true);
                    }
                    true
                }
                VK_T => {
                    self.add_tab("", true);
                    true
                }
                VK_E if shift => {
                    self.beside();
                    true
                }
                VK_W => {
                    self.close_tab(self.current);
                    true
                }
                VK_PRIOR | VK_NEXT if shift => {
                    self.move_tab(key == VK_NEXT);
                    true
                }
                VK_TAB => {
                    let all = self.tabs.len();
                    self.show((self.current + if shift { all - 1 } else { 1 }) % all);
                    true
                }
                // Ctrl+1 to Ctrl+8: that tab. Ctrl+9: the last one, as browsers have it.
                k if !shift && (VK_1.0..=VK_9.0).contains(&k.0) => {
                    let wanted = if k == VK_9 { self.tabs.len() - 1 } else { (k.0 - VK_1.0) as usize };
                    if wanted < self.tabs.len() {
                        self.show(wanted);
                    }
                    true
                }
                VK_OEM_COMMA => {
                    self.toggle_sheet();
                    true
                }
                VK_L => {
                    self.edit_address();
                    true
                }
                VK_F | VK_E => {
                    if shift {
                        self.set_scope(true);
                    }
                    self.edit_search();
                    true
                }
                VK_N if shift => {
                    self.new_folder();
                    true
                }
                VK_N => {
                    let path = self.tab().path.clone();
                    self.later(move |_| _ = Window::create(vec![(path, None)]));
                    true
                }
                _ => false,
            };
            if used {
                return true;
            }
        }
        match key {
            VK_F3 => {
                self.edit_search();
                return true;
            }
            VK_F4 | VK_F6 => {
                self.edit_address();
                return true;
            }
            VK_F5 => {
                self.reload();
                return true;
            }
            VK_R if control && !alt && !shift => {
                self.reload();
                return true;
            }
            _ => {}
        }
        if key == VK_TAB && !control && !alt && self.tab_key(shift) {
            return true;
        }
        if self.field.is_none() && !control && !alt && self.sheet.is_none() && self.ring_key(key, shift) {
            return true;
        }
        if self.field.is_some() {
            return self.field_key(key);
        }
        // With the settings in front the files behind them are not meant: Delete or Ctrl+X must not reach them.
        if self.sheet.is_some() && !self.sheet_out && !self.on_files {
            return control || matches!(key.0, 0x20..=0x2E | 0x70..=0x7B | 0x0D | 0x08);
        }
        self.list_key(key, control, shift)
    }

    fn field_key(&mut self, key: VIRTUAL_KEY) -> bool {
        let which = self.field.unwrap();
        match key {
            VK_ESCAPE => {
                match which {
                    // The name has the caret from the start: Esc leaves the window, as in the one of Windows.
                    Which::Save => {
                        self.answer_pick(None);
                        return true;
                    }
                    Which::Rename => return self.end_rename(false) == (),
                    Which::Search => self.clear_search(),
                    Which::Address | Which::Extra | Which::Sample => {}
                    Which::Key if self.asking.is_some() => self.end_ask(),
                    Which::Key => self.pdf_key.set("", false),
                }
                self.focus(None);
                return true;
            }
            VK_RETURN => {
                match which {
                    Which::Rename if self.name_is_bad() => {
                        self.bad_name = true;
                        self.redraw();
                    }
                    Which::Rename => self.end_rename(true),
                    Which::Save => self.pick_button(),
                    Which::Extra | Which::Sample => self.focus(None),
                    Which::Key => self.unlock(),
                    Which::Search => {
                        self.focus(None);
                        if self.tab().chosen() == 0 {
                            self.select_only(0);
                        }
                    }
                    Which::Address => {
                        let typed = self.address.text();
                        if let Some(server) = crate::ftp::typed(&typed) {
                            self.focus(None);
                            self.go(&server);
                            return true;
                        }
                        let here = self.tab().path.clone();
                        let find = move |typed: &str| shell::resolve(typed, &here).map(|p| (p.clone(), is_folder(&p)));
                        if far(typed.trim_matches([' ', '"'])) || far(&self.tab().path) {
                            // Another computer can take long to say whether that is there. The window goes on meanwhile.
                            self.say(&trf("Looking for \"{}\"\u{2026}", &[&typed]), true);
                            let window = self.win();
                            std::thread::spawn(move || {
                                unsafe { _ = windows::Win32::System::Ole::OleInitialize(None) }
                                let path = find(&typed);
                                window.send(WM_FOUND, 0, Found { typed, path });
                            });
                        } else {
                            let path = find(&typed);
                            self.address_found(&typed, path);
                        }
                    }
                }
                return true;
            }
            // From the name of a file to open the arrows walk through the files, as if the list had been in front.
            VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR if which == Which::Save && self.pick.as_ref().is_some_and(|p| !p.save) => {
                self.focus(None);
                // What was typed so far says where among them.
                let typed = fold(self.save_name.text().trim());
                if !typed.is_empty()
                    && self.pick.as_ref().is_some_and(|p| fold(&p.named) != typed)
                    && let Some(at) = self.tab().items.iter().position(|i| fold(&i.name).starts_with(&typed))
                {
                    self.select_only(at);
                    self.reveal(at);
                    return true;
                }
                return self.list_key(key, false, down(VK_SHIFT));
            }
            VK_DOWN if which == Which::Search => {
                self.focus(None);
                self.select_only(0);
                return true;
            }
            _ => {}
        }
        let used = self.field_mut().is_some_and(|f| f.key(key));
        if used && which == Which::Search {
            self.search_changed();
        }
        self.redraw();
        used
    }

    fn list_key(&mut self, key: VIRTUAL_KEY, control: bool, shift: bool) -> bool {
        let t = self.tab();
        let g = self.grid(t);
        let (columns, count) = (g.columns as isize, t.items.len() as isize);
        let page = if g.compact && g.aside {
            ((g.seen() / g.width) as isize - 1).max(1) * g.rows as isize
        } else if g.gallery { (g.seen() / g.width) as isize - 1 } else { ((g.area.h() / g.height) as isize - 1) * columns }.max(1);
        let focus = t.focus.map_or(-1, |f| f as isize);
        if control {
            let used = match (key, shift) {
                (VK_C, true) => self.copy_path(),
                (VK_1, true) => self.set_view(256),
                (VK_2, true) => self.set_view(176),
                (VK_3, true) => self.set_view(96),
                (VK_4, true) => self.set_view(crate::paint::SMALL),
                (VK_5, true) => self.set_view(crate::paint::LIST),
                (VK_6, true) => self.set_view(0),
                (VK_7, true) => self.set_view(-1),
                (VK_8, true) => self.set_view(crate::paint::GALLERY),
                (VK_A, false) => self.select_all(),
                (VK_I, false) => self.select_others(),
                (VK_D, false) => self.duplicate(),
                (VK_C, false) => self.copy_files(false),
                (VK_X, false) => self.copy_files(true),
                // A copied path is meant for the name.
                (VK_V, false) if self.pick.is_some() && !shell::clipboard_has_files() => {
                    self.focus(Some(Which::Save));
                    self.save_name.select_all();
                    self.save_name.paste();
                    self.redraw();
                }
                (VK_V, false) => self.paste_files(),
                (VK_INSERT, false) => self.copy_files(false),
                // The folder opens in a tab of its own.
                (VK_RETURN, false) if self.pick.is_none() && t.focus.is_some_and(|f| t.items.get(f).is_some_and(|i| i.selected)) && t.chosen() == 1 => {
                    let focus = t.focus.unwrap_or(0);
                    self.open(focus, true)
                }
                (VK_Z, false) => self.undo(),
                (VK_Y, false) | (VK_Z, true) => self.redo(),
                (VK_SPACE, false) => {
                    let t = self.tab_mut();
                    if let Some(item) = t.focus.and_then(|f| t.items.get_mut(f)) {
                        item.selected = !item.selected;
                        t.anchor = t.focus;
                    }
                    self.redraw();
                }
                _ => return self.move_key(key, shift, focus, columns, count, page),
            };
            _ = used;
            return true;
        }
        self.move_key(key, shift, focus, columns, count, page)
    }

    fn move_key(&mut self, key: VIRTUAL_KEY, shift: bool, focus: isize, columns: isize, count: isize, page: isize) -> bool {
        match key {
            // With groups the rows do not line up by counting: the file straight above or below is looked for.
            VK_UP | VK_DOWN if !self.tab().groups.is_empty() && focus >= 0 => {
                let t = self.tab();
                let g = self.grid(t);
                let (column, down) = g.cell(t, focus as usize);
                let x = (column as f32 + 0.5) * g.width;
                let mut y = down + if key == VK_UP { -1. } else { g.height + 1. };
                let mut to = focus;
                // Over a title, and over the end of a short last row.
                for _ in 0..3 {
                    if let Some(i) = g.index_at(t, x, y).or_else(|| g.index_at(t, 1., y).map(|first| (first + g.columns - 1).min(t.items.len() - 1)).filter(|_| key == VK_DOWN)) {
                        to = i as isize;
                        break;
                    }
                    y += if key == VK_UP { -crate::paint::GROUP_HEAD } else { crate::paint::GROUP_HEAD };
                }
                self.move_to(to)
            }
            VK_UP if self.tab().list() => self.move_to((focus - 1).max(0)),
            VK_DOWN if self.tab().list() => self.move_to((focus + 1).min(count - 1)),
            // To the next column, and from beside a shorter last one to its end.
            VK_LEFT | VK_RIGHT if self.tab().list() => {
                let rows = self.grid(self.tab()).rows as isize;
                self.move_to(if focus < 0 {
                    0
                } else if key == VK_LEFT {
                    if focus < rows { focus } else { focus - rows }
                } else if focus + rows < count {
                    focus + rows
                } else if focus / rows < (count - 1) / rows {
                    count - 1
                } else {
                    focus
                })
            }
            VK_UP | VK_DOWN if self.tab().gallery() => {
                self.pdf_turn(if key == VK_UP { -1 } else { 1 });
            }
            VK_UP => self.move_to(if focus < 0 { 0 } else if focus < columns { focus } else { focus - columns }),
            VK_DOWN => self.move_to(if focus < 0 {
                0
            } else if focus + columns < count {
                focus + columns
            } else if columns > 1 && focus / columns < (count - 1) / columns {
                count - 1
            } else {
                focus
            }),
            VK_LEFT if columns > 1 => self.move_to(focus - 1),
            VK_RIGHT if columns > 1 => self.move_to(focus + 1),
            VK_LEFT if self.tab().view.icons == -1 => self.go_up(),
            VK_RIGHT if self.tab().view.icons == -1 => {
                if self.tab().focus.is_some_and(|f| self.tab().items[f].folder()) {
                    self.open_selected();
                }
            }
            VK_LEFT | VK_RIGHT => {}
            VK_HOME => self.move_to(0),
            VK_END => self.move_to(count - 1),
            VK_PRIOR => self.move_to(focus - page),
            VK_NEXT => self.move_to(focus + page),
            VK_RETURN => self.open_selected(),
            VK_BACK => self.step(true),
            VK_F2 => self.rename_selected(),
            VK_DELETE => self.delete_files(shift),
            VK_INSERT if shift => self.paste_files(),
            VK_ESCAPE => {
                if !self.cut.is_empty() && shell::clipboard_is_ours() {
                    // What was cut stays where it is, as in File Explorer.
                    self.cut.clear();
                    unsafe { _ = windows::Win32::System::Ole::OleSetClipboard(None) }
                    self.redraw();
                } else if self.tab().query.is_empty() {
                    self.select_none();
                } else {
                    self.clear_search();
                }
            }
            VK_APPS => self.menu_key(),
            VK_F10 if shift => self.menu_key(),
            _ => return false,
        }
        true
    }

    fn menu_key(&mut self) {
        let t = self.tab();
        let g = self.grid(t);
        // With everything selected no single file need have the focus: then the first selected one stands for them.
        let on = t.focus.filter(|&f| t.items.get(f).is_some_and(|i| i.selected)).or_else(|| t.items.iter().position(|i| i.selected));
        let r = on.map_or(g.area, |f| g.place(t, f));
        let at = self.to_screen(dot(r.l + 60., (r.t + 20.).clamp(g.area.t, g.area.b)));
        self.files_menu(at, on.is_some());
    }

    pub fn char(&mut self, unit: u16) {
        if let Some(which) = self.field {
            if which == Which::Rename && unit >= 32 {
                // With several selected a star stands for the name each of them has.
                let pattern = unit == '*' as u16 && self.tab().chosen() > 1;
                self.bad_name = !pattern && "\\/:*?\"<>|".encode_utf16().any(|c| c == unit);
                if self.bad_name {
                    return self.redraw();
                }
            }
            if self.field_mut().is_some_and(|f| f.char(unit)) && which == Which::Search {
                self.search_changed();
            }
            self.redraw();
            return;
        }
        if self.ring.is_some() {
            if unit <= 32 || (self.sheet.is_some() && !self.sheet_out) {
                return; // the space presses what has the ring
            }
            self.ring = None; // letters look for a file
        }
        // A locked PDF stands large in front: what is typed can only be its password.
        if unit > 32 && self.locked() {
            self.focus(Some(Which::Key));
            self.pdf_key.char(unit);
            self.redraw();
            return;
        }
        // In the look at a font it is what the font shall write.
        if unit > 32 && self.takes_sample() {
            self.focus(Some(Which::Sample));
            self.sample.char(unit);
            self.redraw();
            return;
        }
        if self.sheet.is_some() && !self.sheet_out && !self.on_files {
            return;
        }
        let now = ticks();
        if now - self.typed_at > 1000 {
            self.typed.clear();
        }
        // A space that goes on with no name here is not part of one: it opens the look at once, right after typing too.
        if unit == 32 && !self.typed.is_empty() {
            let more = fold(&format!("{} ", self.typed));
            if !self.tab().items.iter().any(|i| fold(&i.name).starts_with(&more)) {
                self.typed.clear();
            }
        }
        if unit == 32 && (self.typed.is_empty() || self.looking) {
            let t = self.tab();
            if let Some(focus) = t.focus.filter(|_| !down(VK_CONTROL) && !t.drives()) {
                if self.tab().chosen() == 0 {
                    self.select_only(focus);
                }
                if self.looking && !self.look_out {
                    self.look_out = true;
                } else {
                    (self.looking, self.look_out) = (true, false);
                }
                self.autoplay();
                self.redraw();
            }
            return;
        }
        let Some(letter) = char::from_u32(unit as u32).filter(|c| !c.is_control()) else { return };
        self.typed_at = now;
        self.typed.push(letter);
        // Typing jumps to the next name that starts with it. The same letter again goes on to the one after.
        let again = self.typed.chars().count() > 1 && self.typed.chars().all(|c| Some(c) == self.typed.chars().next());
        let want = fold(if again { &self.typed[..letter.len_utf8()] } else { &self.typed });
        let first = again || self.typed.chars().count() == 1;
        let t = self.tab();
        let (count, from) = (t.items.len(), t.focus.unwrap_or(0) + usize::from(first && t.focus.is_some()));
        if let Some(at) = (0..count).map(|i| (from + i) % count).find(|&i| fold(&t.items[i].name).starts_with(&want)) {
            self.select_only(at);
            self.reveal(at);
        } else if self.pick.as_ref().is_some_and(|p| !p.save) {
            // No file here begins like that: a program waits for a name, and it is being typed.
            let begun = std::mem::take(&mut self.typed);
            self.save_name.set(&begun, false);
            self.focus(Some(Which::Save));
        }
    }

    // ------------------------------------------------------------ the mouse

    pub fn hover(&mut self, at: Dot) {
        self.mouse = at;
        let mut z = self.zone_at(at);
        if z.hot == Hot::List {
            z.index = self.index_at(at).unwrap_or(usize::MAX);
        }
        if z.hot == self.hot.hot && z.index == self.hot.index {
            return;
        }
        if z.tip != self.hot.tip {
            unsafe { SendMessageW(self.tips, TTM_POP, None, None) };
        }
        self.hot = z;
        self.redraw();
    }

    /// The mouse belongs to everyone again.
    pub fn release(&mut self) {
        self.pressed_zone = Zone::default();
        self.hold = Hold::None;
        self.settle_tab();
        self.keep_wheel();
        self.stop_timer(T_MARQUEE);
        self.redraw();
    }
    fn end_capture(&mut self) {
        unsafe { _ = ReleaseCapture() }
        self.release();
    }

    pub fn press(&mut self, at: Dot, twice: bool) {
        unsafe { _ = SetFocus(Some(self.hwnd)) }
        self.ring = None;
        self.hover(at);
        let hot = self.hot;
        self.pressed = at;
        (self.hold, self.single, self.leaves) = (Hold::None, false, false);
        let stays = match hot.hot {
            Hot::RenameField | Hot::KeyField | Hot::SampleField => true,
            Hot::Address => self.field == Some(Which::Address),
            Hot::Search | Hot::SearchClear => self.field == Some(Which::Search),
            Hot::Scope => true,
            Hot::Pick => (hot.index == 2 && self.field == Some(Which::Save)) || (hot.index >= 10 && self.field == Some(Which::Extra) && self.extra_at == hot.index - 10),
            _ => false,
        };
        if self.field.is_some() && !stays {
            self.focus(None);
        }
        unsafe { SetCapture(self.hwnd) };
        self.pressed_zone = hot;
        match hot.hot {
            Hot::List | Hot::Place | Hot::Crumb | Hot::Tab => self.on_files = true,
            Hot::Set | Hot::Gear => self.on_files = false,
            _ => {}
        }
        match hot.hot {
            Hot::Tab => {
                self.show(hot.index);
                (self.hold, self.grab) = (Hold::Tab, at.x - hot.area.l);
            }
            Hot::Address if self.field != Some(Which::Address) => self.edit_address(),
            Hot::Pick if hot.index >= 10 && self.extra_is_field(hot.index - 10) => {
                self.extra_edit(hot.index - 10);
                let canvas = &self.canvas;
                self.extra_text.press(canvas, at, down(VK_SHIFT));
                if twice {
                    self.extra_text.select_word();
                } else {
                    self.hold = Hold::Text;
                }
            }
            Hot::Pick if hot.index == 2 => {
                if self.field != Some(Which::Save) {
                    self.focus(Some(Which::Save));
                }
                let canvas = &self.canvas;
                self.save_name.press(canvas, at, down(VK_SHIFT));
                if twice {
                    self.save_name.select_word();
                } else {
                    self.hold = Hold::Text;
                }
            }
            Hot::Axis => {
                self.hold = Hold::Axis;
                self.slide_font(hot.index, hot.area, at.x);
            }
            Hot::SampleField => {
                if self.field != Some(Which::Sample) {
                    self.focus(Some(Which::Sample));
                }
                self.sample.press(&self.canvas, at, down(VK_SHIFT));
                if twice {
                    self.sample.select_word();
                } else {
                    self.hold = Hold::Text;
                }
            }
            Hot::KeyField => {
                if self.field != Some(Which::Key) {
                    self.focus(Some(Which::Key));
                }
                self.pdf_key.press(&self.canvas, at, down(VK_SHIFT));
                self.hold = Hold::Text;
            }
            Hot::Address | Hot::RenameField | Hot::Search => {
                if hot.hot == Hot::Search && self.field != Some(Which::Search) {
                    self.edit_search();
                }
                let canvas = &self.canvas;
                let field = match self.field {
                    Some(Which::Address) => &mut self.address,
                    Some(Which::Search) => &mut self.search,
                    Some(Which::Rename) => &mut self.rename,
                    Some(Which::Save) | Some(Which::Extra) | Some(Which::Key) | Some(Which::Sample) | None => return,
                };
                field.press(canvas, at, down(VK_SHIFT));
                if twice {
                    field.select_word();
                } else {
                    self.hold = Hold::Text;
                }
            }
            Hot::Place if self.places[hot.index].quick => (self.hold, self.grab) = (Hold::Place, at.y),
            Hot::PlaceEdge => (self.hold, self.grab) = (Hold::Sidebar, at.x - self.sidebar),
            Hot::PaneEdge => (self.hold, self.grab) = (Hold::Pane, at.x + self.pane_wide()),
            Hot::ColumnEdge => (self.hold, self.grab) = (Hold::Column, at.x + app().settings.columns[hot.index] * self.canvas.large.get()),
            Hot::Scroll => {
                (self.hold, self.grab, self.jumped) = (Hold::Scroll, if self.tab().aside() { at.x } else { at.y }, false);
                self.marquee.t = self.tab().scroll;
                self.drag(at);
            }
            Hot::Set if matches!(hot.index, crate::sheet::WHEEL | crate::sheet::SHADE) => {
                self.hold = Hold::Wheel;
                self.turn_wheel(hot.index, at);
            }
            Hot::List => self.press_list(at, twice),
            Hot::Stage if twice => {
                self.end_capture();
                self.open(hot.index, false);
            }
            Hot::Above => self.press_above(hot.index),
            _ => {}
        }
        self.redraw();
    }

    fn press_list(&mut self, at: Dot, twice: bool) {
        let index = self.index_at(at);
        self.pressed_index = index;
        let (control, shift) = (down(VK_CONTROL), down(VK_SHIFT));
        let t = self.tab();
        let g = self.grid(t);
        if !g.area.has(at) {
            return;
        }
        if let Some(index) = index.filter(|_| twice && !control && !shift) {
            self.end_capture();
            self.select_only(index);
            self.open(index, false);
            return;
        }
        // Pressing on a name or on something selected drags it. Pressing beside it draws a selection box.
        let on_name = index.is_some_and(|i| {
            let item = &t.items[i];
            if !g.details || item.selected {
                return true;
            }
            let name = g.name(g.place(t, i));
            at.x < name.r.min(name.l + self.canvas.measure(&item.name, Font::Body) + 8.)
        });
        self.hold = if on_name { Hold::Item } else { Hold::Marquee };
        match index {
            Some(i) if shift => self.select_to(i, control),
            Some(i) => {
                let t = self.tab_mut();
                if control && t.items[i].selected {
                    // Taken out when it is let go: held and moved, it is copied with the others.
                    (t.focus, t.anchor) = (Some(i), Some(i));
                    self.leaves = true;
                } else if control {
                    t.items[i].selected = true;
                    (t.focus, t.anchor) = (Some(i), Some(i));
                } else if t.items[i].selected {
                    t.focus = Some(i);
                    self.single = true;
                } else {
                    self.select_only(i);
                }
            }
            None if !control && !shift => self.select_none(),
            None => {}
        }
        if self.hold == Hold::Marquee && g.gallery {
            self.hold = Hold::None; // one row has nothing to draw a box around
        }
        if self.hold == Hold::Marquee {
            let t = self.tab();
            let (x, y) = if g.aside { (at.x - g.area.l + t.scroll, at.y - g.area.t) } else { (at.x - g.area.l, at.y - g.area.t + t.scroll) };
            self.before = if control || shift { t.items.iter().enumerate().filter(|(_, i)| i.selected).map(|(i, _)| i).collect() } else { Default::default() };
            self.marquee = rect(x, y, x, y);
        }
    }

    pub fn drag(&mut self, at: Dot) {
        self.mouse = at;
        let g = self.grid(self.tab());
        let moved = (at.x - self.pressed.x).abs() > 4. || (at.y - self.pressed.y).abs() > 4.;
        let most = (g.all - g.seen()).max(0.);
        match self.hold {
            Hold::Text => {
                let canvas = &self.canvas;
                match self.field {
                    Some(Which::Address) => self.address.drag(canvas, at),
                    Some(Which::Search) => self.search.drag(canvas, at),
                    Some(Which::Rename) => self.rename.drag(canvas, at),
                    Some(Which::Save) => self.save_name.drag(canvas, at),
                    Some(Which::Extra) => self.extra_text.drag(canvas, at),
                    Some(Which::Key) => self.pdf_key.drag(canvas, at),
                    Some(Which::Sample) => self.sample.drag(canvas, at),
                    None => {}
                }
            }
            Hold::Axis => self.slide_font(self.pressed_zone.index, self.pressed_zone.area, at.x),
            Hold::Place => {
                if (at.y - self.grab).abs() > 6. || self.slot.is_some() {
                    self.slot = self.slot_at(at.y, false);
                }
            }
            Hold::Sidebar => self.sidebar = (at.x - self.grab).clamp(140., 480f32.min(self.width * 0.5)),
            Hold::Pane => self.pane = (self.grab - at.x).clamp(200., 640f32.min(self.width * 0.5)),
            Hold::Column => app().settings.columns[self.pressed_zone.index] = ((self.grab - at.x) / self.canvas.large.get()).clamp(60., 400.),
            Hold::Scroll => {
                let (start, room, size) = g.thumb();
                let (room, all, now) = (room.max(1.), most.max(1.), if g.aside { at.x } else { at.y });
                let thumb = start + room * self.marquee.t / all;
                if !self.jumped {
                    self.jumped = true;
                    if self.grab < thumb || self.grab > thumb + size {
                        self.marquee.t = ((self.grab - start - size / 2.) / room * all).clamp(0., all); // pressed beside it: it jumps there
                    }
                }
                let to = (self.marquee.t + (now - self.grab) / room * all).clamp(0., all);
                let t = self.tab_mut();
                (t.scroll, t.scroll_to) = (to, to);
            }
            Hold::Item => {
                if moved && !self.tab().drives() {
                    self.end_capture();
                    self.drag_out();
                    return;
                }
            }
            Hold::Marquee => {
                if !moved && self.marquee.l == self.marquee.r {
                    return;
                }
                self.timer(T_MARQUEE, 16);
                let t = self.tab_mut();
                let over = if g.aside { (at.x - g.area.r + 12.).max(0.) - (g.area.l + 12. - at.x).max(0.) } else { (at.y - g.area.b + 12.).max(0.) - (g.area.t + 12. - at.y).max(0.) };
                if over != 0. {
                    t.scroll = (t.scroll + over * 0.4).clamp(0., most);
                    t.scroll_to = t.scroll;
                }
                let scroll = t.scroll;
                self.marquee.r = at.x.clamp(g.area.l, g.area.r) - g.area.l + if g.aside { scroll } else { 0. };
                self.marquee.b = at.y.clamp(g.area.t, g.area.b) - g.area.t + if g.aside { 0. } else { scroll };
                self.select_in_marquee();
            }
            Hold::Tab => return self.drag_tab(at),
            Hold::Wheel => return self.turn_wheel(self.pressed_zone.index, at),
            Hold::None => {
                let z = self.zone_at(at);
                let now = if z.hot == self.pressed_zone.hot && z.index == self.pressed_zone.index { z } else { Zone::default() };
                if self.hot.hot != now.hot {
                    self.hot = now;
                    self.redraw();
                }
                return;
            }
        }
        self.redraw();
    }

    fn select_in_marquee(&mut self) {
        let g = self.grid(self.tab());
        let m = self.marquee;
        let (l, r, a, b) = (m.l.min(m.r), m.l.max(m.r), m.t.min(m.b), m.t.max(m.b));
        let toggles = down(VK_CONTROL);
        let before = std::mem::take(&mut self.before);
        let loose: Vec<Option<(f32, f32)>> = if g.free {
            let placed = crate::spots::of(&self.tab().path);
            if placed.is_empty() { Vec::new() } else { self.tab().items.iter().map(|i| placed.get(&i.name).copied()).collect() }
        } else {
            Vec::new()
        };
        let cells: Vec<(usize, f32)> = { let t = self.tab(); (0..t.items.len()).map(|i| g.cell(t, i)).collect() };
        let t = self.tab_mut();
        for (i, item) in t.items.iter_mut().enumerate() {
            let (x, y) = loose.get(i).copied().flatten().unwrap_or((g.left + cells[i].0 as f32 * g.width, g.top + cells[i].1));
            let inside = x + 4. < r && x + g.width - 4. > l && y + 4. < b && y + g.height - 4. > a;
            let was = !before.is_empty() && before.contains(&i);
            item.selected = if toggles { inside != was } else { inside || was };
            if inside {
                t.focus = Some(i);
            }
        }
        self.before = before;
    }

    pub fn let_go(&mut self, at: Dot) {
        let (was, held, alone, index) = (self.pressed_zone, self.hold, self.single, self.pressed_index);
        self.end_capture();
        if held == Hold::Tab {
            self.settle_tab();
        }
        if held == Hold::Item
            && std::mem::take(&mut self.leaves)
            && let Some(i) = index
            && self.index_at(at) == index
            && let Some(item) = self.tab_mut().items.get_mut(i)
        {
            item.selected = false;
        }
        if held == Hold::Item
            && alone
            && let Some(i) = index
            && self.index_at(at) == index
        {
            self.select_only(i);
        }
        if matches!(held, Hold::Sidebar | Hold::Pane | Hold::Column) {
            let mut a = app();
            (a.settings.sidebar, a.settings.pane) = (self.sidebar, self.pane);
            a.settings.save();
        }
        if held == Hold::Place
            && let Some(slot) = self.slot.take()
        {
            let path = self.places[was.index].path.clone();
            if slot != was.index && slot != was.index + 1 {
                self.place_into(&[path], slot);
            }
            return self.redraw();
        }
        self.hover(at);
        let z = self.zone_at(at);
        if matches!(held, Hold::None | Hold::Place) && z.hot == was.hot && z.index == was.index {
            self.click(z);
        }
        self.redraw();
    }

    pub(crate) fn click(&mut self, z: Zone) {
        match z.hot {
            Hot::TabClose => self.close_tab(z.index),
            Hot::TabAdd => self.add_tab("", true),
            Hot::Back => self.step(true),
            Hot::Forward => self.step(false),
            Hot::Up => self.go_up(),
            Hot::Refresh => self.reload(),
            Hot::Crumb => {
                let path = self.crumbs.borrow().get(z.index).cloned();
                if let Some(path) = path {
                    self.go(&path);
                }
            }
            Hot::SearchClear => {
                self.clear_search();
                self.focus(None);
            }
            Hot::Scope => self.set_scope(z.index == 1),
            Hot::New => self.new_folder(),
            Hot::BinEmpty => self.bin_empty(),
            Hot::BinRestore => {
                let all = !self.tab().items.iter().any(|i| i.selected);
                self.bin_restore(all);
            }
            Hot::Cut => self.copy_files(true),
            Hot::Copy => self.copy_files(false),
            Hot::Paste => self.paste_files(),
            Hot::Rename => self.rename_selected(),
            Hot::Delete => self.delete_files(down(VK_SHIFT)),
            Hot::Sort => self.sort_menu(),
            Hot::View => self.view_menu(),
            Hot::Tools => self.tools_menu(),
            Hot::Tool => self.tool_menu(z.index),
            Hot::More => self.more_menu(),
            Hot::Places => self.places_menu(),
            Hot::Preview => self.toggle_preview(),
            Hot::Gear => self.toggle_sheet(),
            Hot::Info => self.toggle_details(),
            Hot::Play => self.play(),
            Hot::Pick if z.index == 2 => {}
            Hot::Pick if z.index >= 10 => self.extra_click(z.index - 10),
            Hot::Pick if z.index == 0 => self.pick_button(),
            Hot::Pick => self.answer_pick(None),
            Hot::Leaf => self.pdf_go(z.index),
            Hot::Font => self.font_pressed(z.index),
            Hot::Install => self.install_chosen(),
            Hot::Setup => self.start_setup(),
            Hot::Seek => self.seek(self.mouse.x),
            Hot::Set => self.set(z.index),
            Hot::ViewList => self.set_view(0),
            Hot::ViewGrid => self.set_view(176),
            Hot::Look => self.look_away(),
            Hot::LookOpen => {
                self.looking = false;
                self.unplayable.borrow_mut().clear();
                if let Some(focus) = self.tab().focus {
                    self.open(focus, false);
                }
            }
            Hot::Unlock => self.unlock(),
            Hot::Share => self.end_share(),
            Hot::AskNo => self.end_ask(),
            Hot::Restart => self.restart(),
            Hot::StopWork => crate::copy::stop(),
            Hot::Swatch => {
                let hex = format!("#{:06X}", z.index);
                if shell::put_text(&hex) {
                    self.say(&trf("{} copied", &[&hex]), true);
                }
            }
            Hot::Place => self.open_place(z.index),
            Hot::Column => {
                let (v, by) = (self.tab().view, Sort::from(z.index as i32));
                self.set_sort(by, if v.sort == by { !v.down } else { matches!(by, Sort::Modified | Sort::Size) }); // newest and largest first
            }
            _ => {}
        }
    }

    pub fn right_click(&mut self, at: Dot) {
        self.hover(at);
        if self.sharing.is_some() {
            return self.end_share();
        }
        if self.asking.is_some() {
            return;
        }
        if self.looking {
            self.look_away();
            return;
        }
        let screen = self.to_screen(at);
        if self.words_menu(at, screen) {
            return;
        }
        if self.field.is_some() {
            self.focus(None);
        }
        match self.hot.hot {
            Hot::Tab | Hot::TabClose => return self.tab_menu(self.hot.index, screen),
            Hot::Crumb => return self.crumb_menu(self.hot.index, screen),
            Hot::Column => return self.sort_menu_at(screen),
            _ => {}
        }
        if self.hot.hot == Hot::Place {
            return self.place_menu(self.hot.index, screen);
        }
        if !matches!(self.hot.hot, Hot::List | Hot::Stage) {
            return;
        }
        let index = if self.hot.hot == Hot::Stage { Some(self.hot.index) } else { self.index_at(at) };
        match index {
            None => self.select_none(),
            Some(i) if !self.tab().items[i].selected => self.select_only(i),
            Some(i) => self.tab_mut().focus = Some(i),
        }
        self.paint(); // the selection should be right before the menu covers it
        self.files_menu(screen, index.is_some());
    }

    pub fn middle_click(&mut self, at: Dot) {
        self.hover(at);
        match self.hot.hot {
            Hot::Tab | Hot::TabClose => self.close_tab(self.hot.index),
            Hot::Place => {
                let path = self.places[self.hot.index].path.clone();
                if !path.starts_with(':') {
                    self.add_tab(&path, false);
                }
            }
            Hot::Crumb => {
                let path = self.crumbs.borrow().get(self.hot.index).cloned();
                if let Some(path) = path {
                    self.add_tab(&path, false);
                }
            }
            Hot::List => {
                if let Some(i) = self.index_at(at).filter(|&i| self.tab().items[i].folder()) {
                    self.open(i, true);
                }
            }
            _ => {}
        }
    }
}
