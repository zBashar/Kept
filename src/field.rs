//! One line of text that can be edited: the address bar, the search box and renaming. Handles English and Arabic.
use crate::base::ticks;
use crate::look::*;
use crate::shell;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime;

/// Text is kept as UTF-16, because that is how DirectWrite counts.
#[derive(Default)]
pub struct Field {
    units: Vec<u16>,
    pub caret: usize,
    pub anchor: usize,
    font: Option<Font>,
    scroll: std::cell::Cell<f32>,
    touched: u64,
    shown: std::cell::Cell<Rect>,
    /// The words before each change, for Ctrl+Z, and those taken back, for Ctrl+Y. With each: caret and anchor.
    past: Vec<(Vec<u16>, usize, usize)>,
    undone: Vec<(Vec<u16>, usize, usize)>,
    /// Letters typed one after the other are taken back together.
    typing: bool,
    /// A password: dots are shown in place of the letters, and it is not copied out.
    pub secret: bool,
}

pub fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}

/// Sits on the letter before it, so the caret never stops between them.
fn mark(c: u16) -> bool {
    matches!(c, 0x0300..=0x036F | 0x064B..=0x065F | 0x0670 | 0xDC00..=0xDFFF)
}
fn letter(c: u16) -> bool {
    char::from_u32(c as u32).is_none_or(|c| c.is_alphanumeric()) || mark(c)
}

impl Field {
    pub fn password() -> Field {
        Field { secret: true, ..Default::default() }
    }
    /// What is drawn: as long as the text itself, so that every place in one is the same place in the other.
    fn seen(&self) -> String {
        if self.secret { "\u{2022}".repeat(self.len()) } else { self.text() }
    }
    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.units)
    }
    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }
    pub fn len(&self) -> usize {
        self.units.len()
    }
    pub fn set(&mut self, value: &str, select_all: bool) {
        self.units = value.encode_utf16().collect();
        self.caret = self.units.len();
        self.anchor = if select_all { 0 } else { self.caret };
        self.scroll.set(0.);
        self.past.clear();
        self.undone.clear();
        self.typing = false;
    }
    fn note(&mut self, typing: bool) {
        if !(typing && self.typing) {
            self.past.push((self.units.clone(), self.caret, self.anchor));
            if self.past.len() > 100 {
                self.past.remove(0);
            }
        }
        self.undone.clear();
        self.typing = typing;
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn undo(&mut self, back: bool) {
        let now = (self.units.clone(), self.caret, self.anchor);
        let (from, to) = if back { (&mut self.past, &mut self.undone) } else { (&mut self.undone, &mut self.past) };
        if let Some((units, caret, anchor)) = from.pop() {
            to.push(now);
            (self.units, self.caret, self.anchor) = (units, caret, anchor);
        }
        self.typing = false;
    }
    /// Some of the words are selected.
    pub fn chosen(&self) -> bool {
        self.caret != self.anchor
    }
    pub fn copy(&mut self, cut: bool) {
        let (from, to) = self.range();
        if from != to && !self.secret && shell::put_text(&String::from_utf16_lossy(&self.units[from..to])) && cut {
            self.note(false);
            self.erase();
        }
    }
    pub fn paste(&mut self) {
        let text: Vec<u16> = shell::clipboard_text().encode_utf16().collect();
        self.insert(&text);
    }
    pub fn select(&mut self, from: usize, to: usize) {
        self.anchor = from.min(self.len());
        self.caret = to.min(self.len());
    }
    pub fn select_all(&mut self) {
        self.select(0, usize::MAX);
    }
    fn range(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    fn erase(&mut self) {
        let (from, to) = self.range();
        self.units.drain(from..to);
        self.caret = from;
        self.anchor = from;
    }
    pub fn insert(&mut self, value: &[u16]) {
        self.put(value, false);
    }
    fn put(&mut self, value: &[u16], typing: bool) {
        self.touched = ticks();
        self.note(typing);
        self.erase();
        let clean: Vec<u16> = value.iter().copied().filter(|&c| c >= 32 && c != 127).collect(); // one line only
        let n = clean.len();
        self.units.splice(self.caret..self.caret, clean);
        self.caret += n;
        self.anchor = self.caret;
    }

    fn step(&self, from: usize, forward: bool, word: bool) -> usize {
        let size = self.len();
        let mut at = from;
        loop {
            if forward && at < size {
                at += 1;
            } else if !forward && at > 0 {
                at -= 1;
            }
            if at == 0 || at == size || !mark(self.units[at]) {
                break;
            }
        }
        if !word {
            return at;
        }
        let is = |i: usize| letter(self.units[i]);
        if forward {
            while at < size && is(at) {
                at += 1;
            }
            while at < size && !is(at) {
                at += 1;
            }
        } else {
            while at > 0 && !is(at) {
                at -= 1;
            }
            while at > 0 && is(at - 1) {
                at -= 1;
            }
        }
        at
    }

    fn right_to_left(&self) -> bool {
        for c in char::decode_utf16(self.units.iter().copied()).flatten() {
            if matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFC}') {
                return true;
            }
            if c.is_alphabetic() {
                return false;
            }
        }
        false
    }

    /// True: it was for this field.
    pub fn key(&mut self, key: VIRTUAL_KEY) -> bool {
        self.touched = ticks();
        let (control, shift) = (down(VK_CONTROL), down(VK_SHIFT));
        let (from, to) = self.range();
        let go = |me: &mut Field, at: usize| {
            me.caret = at;
            if !shift {
                me.anchor = at;
            }
            true
        };
        match key {
            VK_LEFT | VK_RIGHT => {
                let forward = (key == VK_RIGHT) != self.right_to_left();
                if !shift && !control && from != to {
                    return go(self, if forward { to } else { from });
                }
                let at = self.step(self.caret, forward, control);
                go(self, at)
            }
            VK_HOME => go(self, 0),
            VK_END => {
                let end = self.len();
                go(self, end)
            }
            // The older keys for cut, copy and paste, which many hands still know.
            VK_DELETE if shift && from != to => {
                self.copy(true);
                true
            }
            VK_INSERT if shift => {
                self.paste();
                true
            }
            VK_INSERT if control => {
                self.copy(false);
                true
            }
            VK_BACK | VK_DELETE => {
                self.note(false);
                if from == to {
                    self.anchor = self.step(self.caret, key == VK_DELETE, control);
                }
                self.erase();
                true
            }
            VK_A if control => {
                self.select_all();
                true
            }
            VK_V if control => {
                self.paste();
                true
            }
            VK_Z | VK_Y if control => {
                self.undo(key == VK_Z && !shift);
                true
            }
            VK_C | VK_X if control && !shift => {
                self.copy(key == VK_X);
                true
            }
            _ => false,
        }
    }

    pub fn char(&mut self, c: u16) -> bool {
        if c < 32 || c == 127 {
            return false;
        }
        self.put(&[c], c != 32);
        true
    }

    fn hit(&self, canvas: &Canvas, x: f32) -> usize {
        let shown = self.shown.get();
        let Some(layout) = canvas.layout(&self.seen(), self.font.unwrap_or(Font::Body), 100000., shown.h()) else { return 0 };
        let (mut after, mut inside, mut m) = (false.into(), false.into(), DWRITE_HIT_TEST_METRICS::default());
        unsafe { _ = layout.HitTestPoint(canvas.flip_x(x) - shown.l + self.scroll.get(), shown.h() / 2., &mut after, &mut inside, &mut m) }
        (m.textPosition as usize + if after.as_bool() { m.length as usize } else { 0 }).min(self.len())
    }
    pub fn press(&mut self, canvas: &Canvas, at: Dot, extend: bool) {
        self.touched = ticks();
        self.caret = self.hit(canvas, at.x);
        if !extend {
            self.anchor = self.caret;
        }
    }
    pub fn drag(&mut self, canvas: &Canvas, at: Dot) {
        self.caret = self.hit(canvas, at.x);
    }
    pub fn select_word(&mut self) {
        let (mut from, mut to) = (self.caret, self.caret);
        while from > 0 && letter(self.units[from - 1]) {
            from -= 1;
        }
        while to < self.len() && letter(self.units[to]) {
            to += 1;
        }
        self.select(from, to);
    }
    pub fn use_font(&mut self, font: Font) {
        self.font = Some(font);
    }

    pub fn draw(&self, canvas: &Canvas, look: &Look, r: Rect, focused: bool, hint: &str) {
        let font = self.font.unwrap_or(Font::Body);
        if self.is_empty() && !hint.is_empty() {
            canvas.text(hint, r, font, look.dim);
        }
        // The rest is drawn where the box really is, and not mirrored.
        let r = canvas.flip(r);
        let (rtl, width) = (canvas.mirrored(), canvas.flip_x(0.));
        canvas.mirror(false, width);
        self.shown.set(r);
        canvas.push(r);
        // Laid out from the left also in Arabic, so the letters stay where they are while typing.
        if let Some(layout) = canvas.layout(&self.seen(), font, 100000., r.h()) {
            let (mut x, mut y, mut m) = (0., 0., DWRITE_HIT_TEST_METRICS::default());
            unsafe { _ = layout.HitTestTextPosition(self.caret as u32, false, &mut x, &mut y, &mut m) }
            let mut scroll = self.scroll.get();
            if !focused {
                scroll = 0.;
            } else if x - scroll > r.w() - 2. {
                scroll = x - r.w() + 2.;
            } else if x < scroll {
                scroll = (x - 20.).max(0.);
            }
            self.scroll.set(scroll);
            let (middle, half) = ((r.t + r.b) / 2., 9.);
            let (from, to) = self.range();
            if focused && from != to {
                let mut parts = [DWRITE_HIT_TEST_METRICS::default(); 16];
                let mut count = 0;
                if unsafe { layout.HitTestTextRange(from as u32, (to - from) as u32, 0., 0., Some(&mut parts), &mut count) }.is_ok() {
                    for p in &parts[..count as usize] {
                        canvas.fill(rect(r.l - scroll + p.left, middle - half, r.l - scroll + p.left + p.width, middle + half), alpha(look.accent, 0.4), 0.);
                    }
                }
            }
            canvas.draw(&layout, dot(r.l - scroll, r.t), look.text);
            let blink = unsafe { GetCaretBlinkTime() } as u64;
            if focused && (blink == u32::MAX as u64 || blink == 0 || (ticks() - self.touched) / blink % 2 == 0) {
                canvas.fill(rect(r.l - scroll + x, middle - half, r.l - scroll + x + 1.2, middle + half), look.text, 0.);
            }
        }
        canvas.pop();
        canvas.mirror(rtl, width);
    }
}
