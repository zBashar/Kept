//! The look: colours, sizes, fonts and icons. Without a theme all of it comes from the person's Windows. Nothing else in the
//! program names a colour or a size, so a theme can change every one of them.
use crate::base::*;
use crate::pictures::Picture;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

pub type Color = D2D1_COLOR_F;
pub type Dot = Vector2;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Rect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

pub const fn rect(l: f32, t: f32, r: f32, b: f32) -> Rect {
    Rect { l, t, r, b }
}
pub const fn dot(x: f32, y: f32) -> Dot {
    Vector2 { x, y }
}

impl Rect {
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn has(&self, p: Dot) -> bool {
        p.x >= self.l && p.x < self.r && p.y >= self.t && p.y < self.b
    }
    pub fn inset(&self, x: f32, y: f32) -> Rect {
        rect(self.l + x, self.t + y, self.r - x, self.b - y)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.l, top: self.t, right: self.r, bottom: self.b }
    }
}

pub const fn rgb(c: u32, a: f32) -> Color {
    D2D1_COLOR_F { r: (c >> 16 & 255) as f32 / 255., g: (c >> 8 & 255) as f32 / 255., b: (c & 255) as f32 / 255., a }
}
/// The colour as one number, without how see-through it is.
pub fn number(c: Color) -> u32 {
    let part = |v: f32| (v * 255.).round() as u32;
    part(c.r) << 16 | part(c.g) << 8 | part(c.b)
}
pub fn fade(c: Color, a: f32) -> Color {
    Color { a: c.a * a, ..c }
}
pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}
/// The same colour further round the wheel of colours, by so many degrees.
pub fn turned(c: Color, degrees: f32) -> Color {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let spread = max - min;
    let mut hue = if spread < 0.0001 {
        210. // grey has no place on the wheel: begin at a calm blue
    } else if max == c.r {
        60. * ((c.g - c.b) / spread).rem_euclid(6.)
    } else if max == c.g {
        60. * ((c.b - c.r) / spread + 2.)
    } else {
        60. * ((c.r - c.g) / spread + 4.)
    };
    hue = (hue + degrees).rem_euclid(360.);
    // Kept lively enough to show through glass, whatever went in.
    let (strong, light) = ((spread / max.max(0.0001)).max(0.55), max.max(0.75));
    let part = |n: f32| {
        let k = (n + hue / 60.).rem_euclid(6.);
        light - light * strong * k.min(4. - k).clamp(0., 1.)
    };
    Color { r: part(5.), g: part(3.), b: part(1.), a: c.a }
}

/// What someone chose. The style itself is the one all Kashkool programs share: the same names, the same looks.
#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    /// The style, its colour, and dark or light.
    pub kit: crate::kit::Own,
    /// Which folder Kept draws: 0 soft, 1 flat, 2 line, 3 glass, 4 the one of Windows.
    pub folder: usize,
    /// Empty: the font of Windows.
    pub font: String,
    /// 1 is the size Windows uses.
    pub text: f32,
    /// 0 tight, 1 normal, 2 roomy.
    pub room: usize,
}
impl Default for Theme {
    fn default() -> Self {
        Theme { kit: Default::default(), folder: 0, font: String::new(), text: 1., room: 1 }
    }
}

impl Theme {
    /// A style, a colour, or dark and light chosen here in Kept: it keeps them, whatever the other programs do,
    /// until one of them is made universal.
    pub fn choose(&mut self, look: Option<&str>, colour: Option<Option<u32>>, dark: Option<Option<bool>>) {
        let (colour, dark) = (colour.unwrap_or(self.kit.colour), dark.unwrap_or(self.kit.dark));
        match look {
            Some(look) => self.kit.chose(look, colour, dark, false),
            // A style someone made stays the one that is worn.
            None => self.kit.tuned(colour, dark, false),
        }
    }

    /// All of a look from before, also one that someone made.
    pub fn choose_whole(&mut self, was: &crate::kit::Own) {
        match was.worn() {
            Some(made) => {
                self.kit.chose_made(made, false);
                self.kit.tuned(was.colour, was.dark, false);
            }
            None => self.kit.chose(&was.look, was.colour, was.dark, false),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Look {
    pub dark: bool,
    pub contrast: bool,
    /// Windows draws its Mica material behind the window.
    pub glass: bool,
    /// The style of liquid glass (`lens.rs`): the window is one sheet, and nothing of glass lies on it.
    pub lens: bool,
    /// The glass shows what is behind the window, not only the wallpaper.
    pub near: bool,
    /// Glass like a drop of water: panels one sees through, with a bright rim and a shine on top.
    pub liquid: bool,
    /// The glass style: bars and side are glass, the files lie on a solid sheet.
    pub frost: bool,
    /// Kept paints soft colours behind the glass itself, where Windows gives it nothing to see through.
    pub aurora: f32,
    /// Frosted: a little grain lies on the glass. 0: none.
    pub grain: f32,
    /// Windows 7: a frame of glossy glass around a solid page.
    pub aero: bool,
    /// Nothing behind but the sharp picture: every row and group lies on a strip of film of its own.
    pub bare: bool,
    /// Nothing is blurred behind: in Clear, and where someone made a style so.
    pub sharp: bool,
    /// Colours of its own take the place of the glass where Windows shows nothing through.
    pub veils: bool,
    /// Titles in capitals.
    pub capitals: bool,
    /// Edge to edge, monospace, words and signs in place of icons.
    pub linux: bool,
    /// Grid paper, a strong line around everything, and a hard shadow.
    pub kashkool: bool,
    /// What the window is cleared with before anything is drawn. See-through on glass.
    pub clear: Color,
    /// How strong the shine on the bars is. 0: none.
    pub gloss: f32,
    pub mac: bool,
    pub base: Color,
    /// The solid colour of the sheet the files lie on, for where glass cannot be.
    pub sheet: Color,
    pub bar: Color,
    pub side: Color,
    pub panel: Color,
    pub panel_line: Color,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub hover: Color,
    pub press: Color,
    pub selected: Color,
    pub selected_hover: Color,
    /// The words on what is chosen.
    pub on_selected: Color,
    /// A short upright line in the style's colour stands beside what is chosen.
    pub mark: bool,
    /// The bar with the tabs, where it is set apart, and the words on it.
    pub title: Color,
    pub on_title: Color,
    /// Every second row; the lines of the grid paper; the film under a row. Unseen where a style has none.
    pub stripe: Color,
    pub grid: Color,
    pub film: Color,
    pub accent: Color,
    /// The thin line around a button in the style's colour, and that colour for words and thin icons.
    pub accent_edge: Color,
    pub accent_text: Color,
    pub on_accent: Color,
    pub field: Color,
    pub field_line: Color,
    pub line: Color,
    /// Lines that only keep groups apart. On liquid glass room does that, and they are not drawn.
    pub split: Color,
    pub scrim: Color,
    pub card: Color,
    pub danger: Color,
    pub warn: Color,

    // Sizes, in units that Windows scales with the screen.
    pub row: f32,
    pub place: f32,
    pub radius: f32,
    pub panel_radius: f32,
    /// How thick the line around a panel is.
    pub edge: f32,
    /// The space between two rows.
    pub gap: f32,
    /// How a panel arrives and leaves, in seconds; the size it starts from, how far it comes, and how calmly it settles.
    pub open: f32,
    pub close: f32,
    pub from: f32,
    pub slide: f32,
    pub damping: f32,
}

pub const TITLE: f32 = 42.;
pub const TAB: f32 = 240.;
pub const TAB_LEAST: f32 = 96.;
pub const CAPTION: f32 = 46.;
pub const NAV: f32 = 48.;
pub const TOOLS: f32 = 44.;
pub const STATUS: f32 = 28.;
pub const HEADER: f32 = 32.;
pub const BUTTON: f32 = 32.;

fn registry(key: PCWSTR, name: PCWSTR, otherwise: u32) -> u32 {
    let (mut value, mut size) = (0u32, 4u32);
    let got = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut value as *mut _ as *mut _), Some(&mut size)) };
    if got == ERROR_SUCCESS { value } else { otherwise }
}

fn system(index: SYS_COLOR_INDEX) -> Color {
    let c = unsafe { GetSysColor(index) };
    rgb((c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255), 1.)
}

fn windows_accent(dark: bool) -> Color {
    // Windows keeps the accent colour in eight shades. Its own apps use a lighter one on dark and a darker one on light.
    let mut shades = [0u8; 32];
    let mut size = 32u32;
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent");
    let got = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("AccentPalette"), RRF_RT_REG_BINARY, None, Some(shades.as_mut_ptr() as *mut _), Some(&mut size)) };
    if got != ERROR_SUCCESS || size != 32 {
        return if dark { rgb(0x60CDFF, 1.) } else { rgb(0x005FB8, 1.) };
    }
    let c = &shades[if dark { 4 } else { 16 }..];
    rgb((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32, 1.)
}

impl Look {
    /// The colours the style of liquid glass is drawn with. None in every other style.
    pub fn tints(&self, theme: &Theme) -> Option<crate::kit::Tints> {
        let accent = |c: Color| ((c.r * 255.).round() as u32) << 16 | ((c.g * 255.).round() as u32) << 8 | (c.b * 255.).round() as u32;
        self.lens.then(|| crate::kit::tints(&theme.kit, self.dark, (accent(windows_accent(false)), accent(windows_accent(true))), self.glass))
    }

    pub fn read(theme: &Theme) -> Look {
        let themes = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let mut high = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        let asked = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, high.cbSize, Some(&mut high as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.is_ok();
        let contrast = asked && high.dwFlags.contains(HCF_HIGHCONTRASTON);
        let windows_dark = registry(themes, w!("AppsUseLightTheme"), 1) == 0;
        let transparent = registry(themes, w!("EnableTransparency"), 1) != 0;
        let hex = |c: Color| ((c.r * 255.).round() as u32) << 16 | ((c.g * 255.).round() as u32) << 8 | (c.b * 255.).round() as u32;
        // Every colour of the style comes from the shared list, so that it is the same one in every program.
        let t = crate::kit::tints(&theme.kit, windows_dark, (hex(windows_accent(false)), hex(windows_accent(true))), transparent && !contrast);
        let style = theme.kit.style();
        let c = |x: crate::kit::Tint| rgb(x.rgb, x.a);
        let (dark, glass) = (t.dark, t.glass);
        let lens = t.back == 8 && !contrast;
        use crate::kit::Shape;
        let is = |shape: Shape| t.shape == shape && !contrast;
        let (aero, bare, frosted) = (is(Shape::Aero), is(Shape::Clear), is(Shape::Frosted));
        let near = glass && !bare;
        // Aero's page is glass too, denser than the frame around it.
        let made = theme.kit.worn().is_some() && !contrast;
        let glassy = if (aero || made) && glass { c(t.page) } else { rgb(t.under(), 1.) };
        let white = |d: f32, l: f32| rgb(0xFFFFFF, if dark { d } else { l });
        let (none, base, page) = (rgb(0, 0.), rgb(t.base, 1.), rgb(t.under(), 1.));
        // On these the window is one sheet, and what lies on it is only a shade or a light.
        let frost = lens || bare || frosted;
        let mut look = Look {
            dark,
            contrast,
            glass,
            lens,
            near,
            liquid: false,
            clear: if !glass { if aero { rgb(t.ground, 1.) } else { base } } else if lens { c(crate::lens::flat(&t)) } else { c(t.pane) },
            frost,
            // Colours of Kept's own only where Windows shows nothing through.
            aurora: if frosted && !glass && !made { 1. } else { 0. },
            veils: frosted && !made,
            sharp: bare || made && glass && !lens && t.blur == 0,
            capitals: style.capitals && !contrast,
            grain: if frosted || made && !lens { style.grain } else { 0. },
            aero,
            bare,
            linux: is(Shape::Linux),
            kashkool: is(Shape::Kashkool),
            gloss: t.gloss,
            // Only the Mac style moves the buttons of the window.
            mac: t.shape == Shape::Mac,
            base,
            sheet: rgb(t.sheet, 1.),
            bar: match t.shape {
                Shape::Windows | Shape::Kashkool => glassy,
                Shape::Mac => if glass { white(0.07, 0.3) } else { rgb(t.sheet, 1.) },
                Shape::Aero => white(0.07, 0.3),
                Shape::Frosted => white(0.03, 0.15),
                Shape::Clear => c(t.film),
                Shape::Linux | Shape::Liquid => none,
            },
            side: match t.shape {
                Shape::Mac => white(0.04, 0.5),
                Shape::Aero | Shape::Kashkool => glassy,
                _ => none,
            },
            // The files lie on the same glass, only a shade calmer so that names stay easy to read.
            panel: match t.shape {
                Shape::Liquid => c(t.card),
                Shape::Frosted => if dark { rgb(0, 0.14) } else { rgb(0xFFFFFF, 0.35) },
                Shape::Clear => if glass { none } else { rgb(t.sheet, 1.) },
                _ => glassy,
            },
            panel_line: if lens { none } else { c(t.panel_line) },
            text: c(t.text),
            dim: c(t.dim),
            faint: c(t.faint),
            hover: c(t.hover),
            press: c(t.press),
            line: c(t.line),
            split: if lens || frosted { none } else { c(t.line) },
            field: c(t.field),
            field_line: c(t.field_line),
            scrim: c(t.scrim),
            // What lies above the files (a preview, a sheet of settings) is solid, so that it reads.
            card: match t.shape {
                Shape::Aero | Shape::Kashkool => page,
                Shape::Windows if !dark => page,
                _ => rgb(t.ground, 1.),
            },
            danger: rgb(t.danger, 1.),
            warn: rgb(t.warn, 1.),
            accent: rgb(t.accent, 1.),
            on_accent: rgb(t.on_accent, 1.),
            accent_edge: rgb(t.accent_edge, 1.),
            accent_text: rgb(t.accent_text, 1.),
            selected: c(t.selected),
            selected_hover: c(t.selected_hover),
            on_selected: rgb(t.on_selected, if t.selected.a > 0.9 { 1. } else { t.text.a }),
            mark: t.mark,
            title: c(t.title),
            on_title: rgb(t.on_title, 1.),
            stripe: c(t.stripe),
            grid: c(t.grid),
            film: c(t.film),
            row: [26., 32., 38.][theme.room.min(2)] + (theme.text - 1.).max(0.) * 14. + if bare { 4. } else { 0. },
            place: [28., 32., 37.][theme.room.min(2)] + (theme.text - 1.).max(0.) * 14. + if bare { 4. } else { 0. },
            // A row of Kept is a third lower than the big rows the corners were made for.
            radius: t.radius.min(14.),
            panel_radius: t.panel_radius.min(22.),
            edge: style.edge.max(1.),
            gap: style.gap,
            open: style.motion.open as f32 / 1000.,
            close: style.motion.close as f32 / 1000.,
            from: style.motion.from,
            slide: style.motion.slide,
            damping: style.motion.damping,
        };
        if contrast {
            let (back, front) = (system(COLOR_WINDOW), system(COLOR_WINDOWTEXT));
            for c in [&mut look.base, &mut look.bar, &mut look.side, &mut look.panel, &mut look.field, &mut look.card] {
                *c = back;
            }
            for c in [&mut look.text, &mut look.dim, &mut look.panel_line, &mut look.field_line, &mut look.line, &mut look.split, &mut look.danger, &mut look.warn] {
                *c = front;
            }
            look.faint = system(COLOR_GRAYTEXT);
            look.accent = system(COLOR_HIGHLIGHT);
            look.on_accent = system(COLOR_HIGHLIGHTTEXT);
            look.hover = alpha(look.accent, 0.25);
            look.press = alpha(look.accent, 0.4);
            look.selected = look.accent;
            look.selected_hover = look.accent;
            look.on_selected = look.on_accent;
            (look.accent_text, look.accent_edge, look.on_title) = (look.accent, front, front);
            (look.title, look.stripe, look.grid, look.film, look.clear) = (rgb(0, 0.), rgb(0, 0.), rgb(0, 0.), rgb(0, 0.), back);
            (look.gloss, look.grain, look.aurora) = (0., 0., 0.);
        }
        look
    }

    /// The words on a row, chosen or not.
    pub fn ink(&self, chosen: bool) -> Color {
        if chosen { self.on_selected } else { self.text }
    }
    /// The quieter ones.
    pub fn soft_ink(&self, chosen: bool) -> Color {
        if chosen { fade(self.on_selected, 0.85) } else { self.dim }
    }
    /// A title: in capitals where the style writes them so.
    pub fn titled(&self, words: &str) -> String {
        if self.capitals { words.to_uppercase() } else { words.to_string() }
    }
    /// The corners of a small round thing: a pill, a switch. Square where the style is.
    pub fn round(&self, much: f32) -> f32 {
        if self.radius < 1. { 0. } else { much }
    }

    /// Without Mica the panels have to stand out by themselves.
    pub fn solid(&mut self) {
        if self.glass {
            self.glass = false;
            self.near = false;
            self.liquid = false;
            self.clear = self.base;
            if self.aero {
                self.clear = self.sheet;
            } else if self.veils {
                self.aurora = 1.;
            } else if self.bare {
                self.panel = self.sheet;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Font {
    Body,
    Strong,
    Small,
    Title,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Codes in "Segoe Fluent Icons" (Windows 11), the same in "Segoe MDL2 Assets" (Windows 10).
pub mod glyph {
    pub const BACK: u16 = 0xE72B;
    pub const FORWARD: u16 = 0xE72A;
    pub const UP: u16 = 0xE74A;
    pub const REFRESH: u16 = 0xE72C;
    pub const SEARCH: u16 = 0xE721;
    pub const CLOSE: u16 = 0xE711;
    pub const ADD: u16 = 0xE710;
    pub const CUT: u16 = 0xE8C6;
    pub const COPY: u16 = 0xE8C8;
    pub const PASTE: u16 = 0xE77F;
    pub const RENAME: u16 = 0xE8AC;
    pub const DELETE: u16 = 0xE74D;
    pub const SORT: u16 = 0xE8CB;
    pub const GRID: u16 = 0xF0E2;
    pub const MORE: u16 = 0xE712;
    pub const TOOLS: u16 = 0xE71D;
    pub const PANE: u16 = 0xE8A0;
    pub const CHEVRON_RIGHT: u16 = 0xE76C;
    pub const CHEVRON_DOWN: u16 = 0xE70D;
    pub const CHEVRON_UP: u16 = 0xE70E;
    pub const MINIMIZE: u16 = 0xE921;
    pub const MAXIMIZE: u16 = 0xE922;
    pub const RESTORE: u16 = 0xE923;
    pub const CLOSE_WINDOW: u16 = 0xE8BB;
    pub const LIST: u16 = 0xEA37;
    pub const PIN: u16 = 0xE718;
    pub const CHECK: u16 = 0xE73E;
    pub const INSTALL: u16 = 0xE896;
    pub const SETTINGS: u16 = 0xE713;
    pub const PLAY: u16 = 0xE768;
    pub const PAUSE: u16 = 0xE769;

    /// What a terminal writes in its place.
    pub fn sign(glyph: u16) -> Option<&'static str> {
        Some(match glyph {
            BACK => "<",
            FORWARD | CHEVRON_RIGHT => ">",
            UP | CHEVRON_UP => "^",
            CHEVRON_DOWN => "v",
            REFRESH => "R",
            SEARCH => "/",
            CLOSE | CLOSE_WINDOW => "x",
            ADD | MAXIMIZE => "+",
            RESTORE => "=",
            MINIMIZE => "_",
            CUT => "cut",
            COPY => "cp",
            PASTE => "put",
            RENAME => "mv",
            DELETE => "rm",
            SORT => "s:",
            GRID => "v:",
            MORE => "...",
            TOOLS => "$",
            PANE => "[|",
            LIST => "ls",
            PIN => "*",
            CHECK => "x",
            INSTALL => "+",
            SETTINGS => "cfg",
            PLAY => ">",
            PAUSE => "||",
            _ => return None,
        })
    }
}

// ---------------------------------------------------------------- drawing

#[path = "glass.rs"]
mod glass;

struct Composed {
    swap: RefCell<IDXGISwapChain1>,
    /// The pictures are new and not on the screen yet: until they hold the first one, the old ones stay there.
    fresh: Cell<bool>,
    /// The layer that shows them, and those with the pictures before: they stay below until the new ones have surely
    /// come, as the screen may take them up a frame late. Several, when the size grows twice in that time.
    layer: RefCell<Option<IDCompositionVisual>>,
    old: RefCell<Vec<IDCompositionVisual>>,
    changed: Cell<std::time::Instant>,
    makes: IDXGIFactory2,
    d3d: ID3D11Device,
    /// How large its pictures are. The window may use less of them, so that they are not made anew for every size.
    room: Cell<(u32, u32)>,
    context: ID2D1DeviceContext,
    pace: IDXGIDevice1,
    shown: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

impl Composed {
    /// Puts the new pictures on the screen in place of the old ones, once the first is drawn to its end. In one step:
    /// there is no moment without the window.
    unsafe fn change(&self) -> Result<()> {
        unsafe {
            let about = D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 };
            let mut drawn: Option<ID3D11Query> = None;
            self.d3d.CreateQuery(&about, Some(&mut drawn))?;
            if let Some(drawn) = drawn {
                let context = self.d3d.GetImmediateContext()?;
                context.End(&drawn);
                context.Flush();
                let begun = std::time::Instant::now();
                let mut done = windows::core::BOOL(0);
                while !done.as_bool() && begun.elapsed().as_millis() < 100 {
                    _ = context.GetData(&drawn, Some(&mut done as *mut _ as *mut _), 4, 0);
                    std::thread::yield_now();
                }
            }
            let layer = self.shown.0.CreateVisual()?;
            layer.SetContent(&*self.swap.borrow())?;
            let before = self.layer.replace(Some(layer.clone()));
            self.shown.2.AddVisual(&layer, before.is_some(), before.as_ref())?;
            self.old.borrow_mut().extend(before);
            self.changed.set(std::time::Instant::now());
            self.shown.0.Commit()
        }
    }

    /// The layers before go.
    unsafe fn let_go(&self) -> Result<()> {
        for layer in self.old.take() {
            unsafe { self.shown.2.RemoveVisual(&layer)? };
        }
        unsafe { self.shown.0.Commit() }
    }
}

enum Surface {
    None,
    Composed(Composed),
    Plain(ID2D1HwndRenderTarget),
}

pub struct Canvas {
    /// How much larger than usual the letters are, 1 for usual and smaller ones: what has a fixed height grows with it.
    pub large: Cell<f32>,
    window: HWND,
    dpi: Cell<f32>,
    composed: Cell<bool>,
    /// Show the next frame without waiting for the screen's turn.
    hurry: Cell<bool>,
    factory: ID2D1Factory1,
    write: IDWriteFactory,
    fonts: RefCell<Vec<IDWriteTextFormat>>,
    icon_font: String,
    icons: RefCell<HashMap<i32, IDWriteTextFormat>>,
    widths: RefCell<HashMap<(Font, String), f32>>,
    /// Texts laid out before, so that a row that has not changed is not laid out again for every picture.
    laid: RefCell<HashMap<(Font, bool, bool, i32, i32, String), IDWriteTextLayout>>,
    /// The soft spots of colour made before, by their colour.
    spots: RefCell<Vec<([u32; 4], ID2D1RadialGradientBrush)>>,
    surface: RefCell<Surface>,
    target: RefCell<Option<ID2D1RenderTarget>>,
    brush: RefCell<Option<ID2D1SolidColorBrush>>,
    /// The screen driver restarted: every bitmap is worth nothing.
    pub lost: Cell<bool>,
    /// What the style of liquid glass needs.
    liquid: RefCell<glass::Glass>,
    /// Arabic: everything is drawn mirrored, in a window this wide.
    rtl: Cell<bool>,
    wide: Cell<f32>,
    /// Signs from the keyboard in place of icons.
    signs: Cell<bool>,
    /// The grain of frosted glass, made once.
    speckled: RefCell<Option<ID2D1BitmapBrush>>,
    /// Everything is drawn a little larger or smaller, or beside its place, while a panel arrives.
    shift: Cell<Matrix3x2>,
}

/// 0: not yet asked for, 1: on their way, 2: there.
static LETTERS: AtomicU8 = AtomicU8::new(0);
static WAITING: Mutex<Vec<Win>> = Mutex::new(Vec::new());

/// Letters that the font of a style does not have come from another font, and the first time in a program Windows reads
/// that font from the disk while the program waits: two to four seconds on a slow or busy PC, during which the window
/// answers nothing. So they are read ahead on a thread of their own as soon as the first window is drawn. True once they
/// are there; until then the window is drawn again when they are.
pub fn letters(window: Win) -> bool {
    if LETTERS.load(Ordering::Acquire) == 2 {
        return true;
    }
    let mut waiting = WAITING.lock().unwrap();
    if LETTERS.load(Ordering::Acquire) == 2 {
        return true;
    }
    if !waiting.contains(&window) {
        waiting.push(window);
    }
    if LETTERS.swap(1, Ordering::AcqRel) == 0 {
        std::thread::spawn(|| {
            let write = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) };
            let read = |words: &str| {
                let Ok(write) = &write else { return };
                for family in ["Segoe UI Variable Text", "Segoe UI"] {
                    for weight in [400, 500, 600, 700, 800].map(DWRITE_FONT_WEIGHT) {
                        unsafe {
                            let Ok(f) = write.CreateTextFormat(&h(family), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 14., w!("")) else { continue };
                            if let Ok(l) = write.CreateTextLayout(&words.encode_utf16().collect::<Vec<_>>(), &f, 900., 100.) {
                                _ = l.GetMetrics(&mut DWRITE_TEXT_METRICS::default());
                            }
                        }
                    }
                }
            };
            read("العربية قهوة 1");
            let waiting = {
                let mut all = WAITING.lock().unwrap();
                LETTERS.store(2, Ordering::Release);
                std::mem::take(&mut *all)
            };
            for w in waiting {
                unsafe { _ = InvalidateRect(Some(w.hwnd()), None, false) }
            }
            // And those that names of files can have.
            read("中あ한");
        });
    }
    false
}

fn installed(write: &IDWriteFactory, names: &[&str]) -> String {
    unsafe {
        let mut all = None;
        if write.GetSystemFontCollection(&mut all, false).is_ok()
            && let Some(all) = all
        {
            for n in names.iter().filter(|n| !n.is_empty()) {
                let (mut index, mut there) = (0, false.into());
                if all.FindFamilyName(&h(n), &mut index, &mut there).is_ok() && there.as_bool() {
                    return n.to_string();
                }
            }
        }
    }
    "Segoe UI".into()
}

/// How fine the screen is, as Windows says. KEPT_DPI draws everything as on a finer screen, for `tools/pictures.ps1` on
/// a machine whose screen cannot be set so.
pub fn dots(window: HWND) -> f32 {
    std::env::var("KEPT_DPI").ok().and_then(|d| d.parse::<f32>().ok()).filter(|d| (96. ..=288.).contains(d)).unwrap_or(unsafe { GetDpiForWindow(window) } as f32)
}

impl Canvas {
    pub fn new(window: HWND, theme: &Theme) -> Result<Canvas> {
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let icon_font = installed(&write, &["Segoe Fluent Icons", "Segoe MDL2 Assets"]);
            let canvas = Canvas {
                window,
                dpi: Cell::new(dots(window)),
                composed: Cell::new(true),
                hurry: Cell::new(false),
                factory,
                write,
                large: Cell::new(1.),
                fonts: RefCell::default(),
                icon_font,
                icons: RefCell::default(),
                widths: RefCell::default(),
                laid: RefCell::default(),
                spots: RefCell::default(),
                surface: RefCell::new(Surface::None),
                target: RefCell::default(),
                brush: RefCell::default(),
                lost: Cell::new(false),
                liquid: RefCell::default(),
                rtl: Cell::new(false),
                wide: Cell::new(0.),
                signs: Cell::new(false),
                speckled: RefCell::default(),
                shift: Cell::new(Matrix3x2::identity()),
            };
            canvas.set_fonts(theme)?;
            if canvas.compose().is_err() {
                canvas.composed.set(false);
                canvas.drop_all();
            }
            Ok(canvas)
        }
    }

    pub fn set_fonts(&self, theme: &Theme) -> Result<()> {
        let own = theme.font.as_str();
        self.large.set(theme.text.max(1.));
        // Every style has its own letters: how heavy they are, and whether all of them are equally wide.
        let style = theme.kit.style();
        let weight = |w: u16| DWRITE_FONT_WEIGHT(w as i32);
        // Running words of 400 stand beside strong ones of 600; Aero's titles are as light as its words.
        let (plain, strong) = (weight(style.weights[0]), weight(if style.weights[1] == style.weights[0] && style.back == 8 { 700 } else { style.weights[1].max(600) }));
        self.signs.set(style.icons == crate::kit::Icons::Words);
        let (body, small, title) = if style.mono { ("Cascadia Mono", "Cascadia Mono", "Cascadia Mono") } else { ("Segoe UI Variable Text", "Segoe UI Variable Small", "Segoe UI Variable Display") };
        let spare = if style.mono { "Consolas" } else { "Segoe UI" };
        self.icons.borrow_mut().clear();
        let make = |names: &[&str], size: f32, weight| unsafe {
            let family = installed(&self.write, names);
            let f = self.write.CreateTextFormat(&h(&family), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size * theme.text, w!(""))?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let dots = self.write.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            Result::Ok(f)
        };
        *self.fonts.borrow_mut() = vec![
            make(&[own, body, spare], crate::rules::text::BODY, plain)?,
            make(&[own, body, spare], crate::rules::text::BODY, strong)?,
            make(&[own, small, spare], crate::rules::text::SMALL, plain)?,
            make(&[own, title, spare], crate::rules::text::TITLE, strong)?,
        ];
        self.widths.borrow_mut().clear();
        self.laid.borrow_mut().clear();
        Ok(())
    }

    pub fn font_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        unsafe {
            let mut all = None;
            if self.write.GetSystemFontCollection(&mut all, false).is_err() {
                return names;
            }
            let Some(all) = all else { return names };
            for i in 0..all.GetFontFamilyCount() {
                let Ok(list) = all.GetFontFamily(i).and_then(|f| f.GetFamilyNames()) else { continue };
                let (mut at, mut there) = (0, false.into());
                if list.FindLocaleName(w!("en-us"), &mut at, &mut there).is_err() || !there.as_bool() {
                    at = 0;
                }
                let mut name = vec![0u16; list.GetStringLength(at).unwrap_or(0) as usize + 1];
                if list.GetString(at, &mut name).is_ok() {
                    names.push(text(&name));
                }
            }
        }
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    pub fn scale(&self) -> f32 {
        self.dpi.get() / 96.
    }
    /// Whether Windows puts a line, round corners and a shadow around menus and small windows. Windows 10 does not, nor
    /// any Windows without a graphics card, as over a remote desktop or in a virtual machine.
    pub fn edged(&self) -> bool {
        static NEW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let new = *NEW.get_or_init(|| crate::switch::read_machine("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "CurrentBuildNumber").and_then(|b| b.parse::<u32>().ok()).is_some_and(|b| b >= 22000));
        new && match &*self.surface.borrow() {
            Surface::Composed(c) => unsafe { c.pace.GetAdapter().and_then(|a| a.GetDesc()).is_ok_and(|d| d.VendorId != 0x1414) }, // Microsoft's own drawing
            _ => false,
        }
    }

    pub fn glass(&self) -> bool {
        self.composed.get()
    }

    fn size(&self) -> (u32, u32) {
        let mut r = RECT::default();
        unsafe { _ = GetClientRect(self.window, &mut r) }
        (r.right.max(1) as u32, r.bottom.max(1) as u32)
    }

    /// A picture that can be see-through, so that Mica shows behind it.
    fn compose(&self) -> Result<()> {
        unsafe {
            let mut d3d: Option<ID3D11Device> = None;
            for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                if D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).is_ok() {
                    break;
                }
            }
            let d3d = d3d.ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?;
            let dxgi: IDXGIDevice1 = d3d.cast()?;
            _ = dxgi.SetMaximumFrameLatency(1);
            let makes: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let context = self.factory.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let (width, height) = self.size();
            let swap = Self::pictures(&makes, &d3d, width, height)?;
            let device: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let on = device.CreateTargetForHwnd(self.window, true)?;
            let visual = device.CreateVisual()?;
            on.SetRoot(&visual)?;
            *self.target.borrow_mut() = Some(context.cast()?);
            let c = Composed { swap: RefCell::new(swap), fresh: Cell::new(true), layer: RefCell::new(None), old: RefCell::default(), changed: Cell::new(std::time::Instant::now()), makes, d3d, room: Cell::new((width, height)), context, pace: dxgi, shown: (device, on, visual) };
            self.back_buffer(&c)?;
            *self.surface.borrow_mut() = Surface::Composed(c);
        }
        Ok(())
    }

    fn pictures(makes: &IDXGIFactory2, d3d: &ID3D11Device, width: u32, height: u32) -> Result<IDXGISwapChain1> {
            let about = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3, // one on the screen, one next, and one free, so that a size never waits
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            unsafe { makes.CreateSwapChainForComposition(d3d, &about, None) }
    }

    fn back_buffer(&self, c: &Composed) -> Result<()> {
        unsafe {
            let surface: IDXGISurface = c.swap.borrow().GetBuffer(0)?;
            let dpi = self.dpi.get();
            let about = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bitmap = c.context.CreateBitmapFromDxgiSurface(&surface, Some(&about))?;
            c.context.SetTarget(&bitmap);
            c.context.SetDpi(dpi, dpi);
            c.context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); // coloured edges need a solid background
        }
        Ok(())
    }

    fn drop_all(&self) {
        self.liquid.borrow_mut().forget();
        *self.speckled.borrow_mut() = None;
        self.spots.borrow_mut().clear(); // they belong to the surface that goes
        *self.brush.borrow_mut() = None;
        *self.target.borrow_mut() = None;
        *self.surface.borrow_mut() = Surface::None;
        self.lost.set(true);
    }

    /// One frame ahead at most, so that all follows the mouse closely; more only while the size changes, where a frame
    /// that is overtaken by the next must not hold it up.
    pub fn hurry(&self, on: bool) {
        if self.hurry.replace(on) != on
            && let Surface::Composed(c) = &*self.surface.borrow()
        {
            unsafe { _ = c.pace.SetMaximumFrameLatency(if on { 3 } else { 1 }) }
        }
    }

    pub fn resize(&self) {
        self.dpi.set(dots(self.window));
        let (width, height) = self.size();
        let ok = unsafe {
            match &*self.surface.borrow() {
                Surface::Composed(c) => {
                    let (wide, high) = c.room.get();
                    // New pictures only when these are too small, or far too large.
                    let fits = width <= wide && height <= high && wide * high <= (width + 256) * (height + 256) * 3;
                    let made = fits || {
                        // Room for the next sizes too, while the window is being pulled, but no more than the screens have.
                        let most = |now: u32, was: u32, all: i32| if now > was { (now + now / 2).min(all.max(0) as u32).max(now) } else { now };
                        let room = (most(width, wide, GetSystemMetrics(SM_CXVIRTUALSCREEN)), most(height, high, GetSystemMetrics(SM_CYVIRTUALSCREEN)));
                        // New ones beside the old, never the old ones emptied: those are what the eye sees until then.
                        Self::pictures(&c.makes, &c.d3d, room.0, room.1).and_then(|swap| {
                            c.context.SetTarget(None);
                            c.swap.replace(swap);
                            c.fresh.set(true);
                            c.room.set(room);
                            self.back_buffer(c)
                        }).is_ok()
                    };
                    c.context.SetDpi(self.dpi.get(), self.dpi.get());
                    made // what is larger than the window is cut off at its edges, never scaled
                }
                Surface::Plain(p) => {
                    p.SetDpi(self.dpi.get(), self.dpi.get());
                    p.Resize(&D2D_SIZE_U { width, height }).is_ok()
                }
                Surface::None => true,
            }
        };
        if !ok {
            self.drop_all();
        }
    }

    pub fn begin(&self, back: Color) -> bool {
        if self.target.borrow().is_none() {
            let made = if self.composed.get() { self.compose() } else { self.plain() };
            if made.is_err() {
                self.drop_all();
                return false;
            }
        }
        let t = self.t();
        unsafe {
            t.BeginDraw();
            self.shift.set(Matrix3x2::identity());
            t.SetTransform(&Matrix3x2::identity());
            t.Clear(Some(&back));
        }
        true
    }

    fn plain(&self) -> Result<()> {
        let (width, height) = self.size();
        let about = D2D1_RENDER_TARGET_PROPERTIES { dpiX: self.dpi.get(), dpiY: self.dpi.get(), ..Default::default() };
        let on = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.window, pixelSize: D2D_SIZE_U { width, height }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
        let p = unsafe { self.factory.CreateHwndRenderTarget(&about, &on)? };
        *self.target.borrow_mut() = Some(p.cast()?);
        *self.surface.borrow_mut() = Surface::Plain(p);
        Ok(())
    }

    /// False: it could not be shown and has to be painted again.
    pub fn end(&self) -> bool {
        let mut ok = unsafe { self.t().EndDraw(None, None) }.is_ok();
        if let Surface::Composed(c) = &*self.surface.borrow() {
            let fresh = c.fresh.get();
            ok = ok && unsafe { c.swap.borrow().Present(if self.hurry.get() || fresh { 0 } else { 1 }, DXGI_PRESENT(0)) }.is_ok();
            if !fresh && !c.old.borrow().is_empty() && c.changed.get().elapsed().as_millis() > 50 {
                _ = unsafe { c.let_go() };
            }
            if ok && fresh {
                c.fresh.set(false);
                ok = unsafe { c.change() }.is_ok();
            }
        }
        if !ok {
            self.drop_all();
        }
        ok
    }

    /// Pictures from before still lie below the new ones: another frame is wanted soon, to take them away.
    pub fn leaving(&self) -> bool {
        matches!(&*self.surface.borrow(), Surface::Composed(c) if !c.old.borrow().is_empty())
    }

    fn t(&self) -> ID2D1RenderTarget {
        self.target.borrow().clone().expect("only between begin and end")
    }

    fn brush(&self, t: &ID2D1RenderTarget, color: Color) -> ID2D1SolidColorBrush {
        let mut slot = self.brush.borrow_mut();
        match &*slot {
            Some(b) => {
                unsafe { b.SetColor(&color) }
                b.clone()
            }
            None => {
                let b = unsafe { t.CreateSolidColorBrush(&color, None) }.expect("a brush");
                *slot = Some(b.clone());
                b
            }
        }
    }

    /// From now on everything is drawn the other way round, in a window of this width. Answers what it was.
    pub fn mirror(&self, on: bool, width: f32) -> bool {
        self.wide.set(width);
        self.rtl.replace(on)
    }
    pub fn mirrored(&self) -> bool {
        self.rtl.get()
    }
    /// Where this lands on the screen.
    pub fn flip(&self, r: Rect) -> Rect {
        if self.rtl.get() { rect(self.wide.get() - r.r, r.t, self.wide.get() - r.l, r.b) } else { r }
    }
    pub fn flip_x(&self, x: f32) -> f32 {
        if self.rtl.get() { self.wide.get() - x } else { x }
    }

    pub fn fill(&self, r: Rect, color: Color, radius: f32) {
        let r = self.flip(r);
        if radius > 0. && self.soft() && self.draw_soft(r, color, radius, None) {
            return;
        }
        let t = self.t();
        let b = self.brush(&t, color);
        unsafe {
            if radius > 0. {
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, &b);
            } else {
                t.FillRectangle(&r.d2d(), &b);
            }
        }
    }

    pub fn stroke(&self, r: Rect, color: Color, radius: f32, width: f32) {
        let r = self.flip(r);
        if radius > 0. && self.soft() && self.draw_soft(r.inset(width / 2., width / 2.), color, crate::lens::inner(radius, width / 2.), Some(width)) {
            return;
        }
        let t = self.t();
        let b = self.brush(&t, color);
        let rect = r.inset(width / 2., width / 2.).d2d();
        unsafe {
            if radius > 0. {
                t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }, &b, width, None);
            } else {
                t.DrawRectangle(&rect, &b, width, None);
            }
        }
    }

    /// The light on a pane of liquid glass: a shine that fades down from the top, a bright rim inside and a soft
    /// dark one outside.
    pub fn sheen(&self, r: Rect, radius: f32, dark: bool) {
        let high = (r.h() * 0.3).min(70.);
        let part = if dark { 0.014 } else { 0.05 };
        for k in 0..5 {
            self.push(rect(r.l, r.t, r.r, r.t + high * (5 - k) as f32 / 5.));
            self.fill(r, rgb(0xFFFFFF, part), radius);
            self.pop();
        }
        self.stroke(r, rgb(0, if dark { 0.35 } else { 0.1 }), radius, 1.);
        self.stroke(r.inset(1., 1.), rgb(0xFFFFFF, if dark { 0.16 } else { 0.7 }), (radius - 1.).max(0.), 1.);
    }

    /// A soft spot of colour that fades to nothing at its rim.
    pub fn spot(&self, at: Dot, radius: f32, color: Color) {
        let at = dot(self.flip_x(at.x), at.y);
        let t = self.t();
        let key = [color.r.to_bits(), color.g.to_bits(), color.b.to_bits(), color.a.to_bits()];
        let mut spots = self.spots.borrow_mut();
        let found = spots.iter().position(|s| s.0 == key);
        let brush = match found {
            Some(i) => spots[i].1.clone(),
            None => unsafe {
                let stops = [D2D1_GRADIENT_STOP { position: 0., color }, D2D1_GRADIENT_STOP { position: 0.55, color: fade(color, 0.45) }, D2D1_GRADIENT_STOP { position: 1., color: fade(color, 0.) }];
                let Ok(stops) = t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
                let about = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: at, gradientOriginOffset: dot(0., 0.), radiusX: radius, radiusY: radius };
                let Ok(brush) = t.CreateRadialGradientBrush(&about, None, &stops) else { return };
                if spots.len() >= 64 {
                    spots.clear();
                }
                spots.push((key, brush.clone()));
                brush
            },
        };
        unsafe {
            brush.SetCenter(at);
            brush.SetRadiusX(radius);
            brush.SetRadiusY(radius);
            t.FillRectangle(&D2D_RECT_F { left: at.x - radius, top: at.y - radius, right: at.x + radius, bottom: at.y + radius }, &brush);
        }
    }

    /// Soft colours behind glass, for where Windows shows nothing through it: the accent and its two neighbours.
    pub fn aurora(&self, width: f32, height: f32, accent: Color, dark: bool, strength: f32) {
        let much = if dark { 0.5 } else { 0.55 } * strength;
        let size = width.max(height);
        self.spot(dot(width * 0.05, height * 0.1), size * 0.55, alpha(turned(accent, 0.), much));
        self.spot(dot(width * 0.1, height * 1.02), size * 0.5, alpha(turned(accent, 70.), much * 0.9));
        self.spot(dot(width * 0.95, 0.), size * 0.6, alpha(turned(accent, -55.), much * 0.8));
        self.spot(dot(width * 0.9, height), size * 0.45, alpha(turned(accent, 150.), much * 0.5));
    }

    pub fn line(&self, from: Dot, to: Dot, color: Color, width: f32) {
        let (from, to) = (dot(self.flip_x(from.x), from.y), dot(self.flip_x(to.x), to.y));
        let t = self.t();
        let b = self.brush(&t, color);
        unsafe { t.DrawLine(from, to, &b, width, None) }
    }

    pub fn circle(&self, at: Dot, radius: f32, color: Color) {
        let at = dot(self.flip_x(at.x), at.y);
        let t = self.t();
        let b = self.brush(&t, color);
        unsafe { t.FillEllipse(&D2D1_ELLIPSE { point: at, radiusX: radius, radiusY: radius }, &b) }
    }

    pub fn ring(&self, at: Dot, radius: f32, color: Color, width: f32) {
        let at = dot(self.flip_x(at.x), at.y);
        let t = self.t();
        let b = self.brush(&t, color);
        unsafe { t.DrawEllipse(&D2D1_ELLIPSE { point: at, radiusX: radius, radiusY: radius }, &b, width, None) }
    }

    pub fn layout(&self, text: &str, font: Font, width: f32, height: f32) -> Option<IDWriteTextLayout> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let fonts = self.fonts.borrow();
        unsafe { self.write.CreateTextLayout(&units, &fonts[font as usize], width.max(0.), height.max(0.)).ok() }
    }

    /// How tall a text is when it is wrapped into this width.
    pub fn tall(&self, text: &str, font: Font, width: f32) -> f32 {
        let Some(layout) = self.layout(text, font, width, 4000.) else { return 0. };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            _ = layout.GetMetrics(&mut m);
        }
        m.height.ceil()
    }

    pub(crate) fn write(&self) -> &IDWriteFactory {
        &self.write
    }

    pub fn draw(&self, layout: &IDWriteTextLayout, at: Dot, color: Color) {
        let t = self.t();
        let b = self.brush(&t, color);
        unsafe { t.DrawTextLayout(at, layout, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
    }

    pub fn text_in(&self, text: &str, r: Rect, font: Font, color: Color, align: Align, wrap: bool) {
        if text.is_empty() || r.w() <= 0. {
            return;
        }
        let mut r = self.flip(r);
        // With larger letters a line needs more than the room it was given: it grows from its middle, so that no letter
        // loses its foot.
        let line = 1.45 * self.large.get() * if font == Font::Title { crate::rules::text::TITLE } else if font == Font::Small { crate::rules::text::SMALL } else { crate::rules::text::BODY };
        if !wrap && self.large.get() > 1. && r.h() < line {
            let more = (line - r.h()) / 2.;
            (r.t, r.b) = (r.t - more, r.b + more);
        }
        // In Arabic the window is mirrored, so what was on the left is on the right. A text without any Arabic in it,
        // such as an English file name or a size, is still written from left to right.
        let mirrored = self.rtl.get();
        let arabic = mirrored && text.chars().any(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFC}'));
        let align = match align {
            Align::Left if mirrored && !arabic => Align::Right,
            Align::Right if mirrored && !arabic => Align::Left,
            other => other,
        };
        // Sizes are kept to a 64th of a unit: while scrolling, the same row comes out a hair different each time.
        let (w, h) = ((r.w() * 64.).round(), (r.h() * 64.).round());
        let key = (font, wrap, arabic, w as i32, h as i32, text.to_string());
        let cached = self.laid.borrow().get(&key).cloned();
        let layout = match cached {
            Some(l) => l,
            None => {
                let Some(l) = self.layout(text, font, w / 64., h / 64.) else { return };
                if arabic {
                    unsafe { _ = l.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT) }
                }
                let mut laid = self.laid.borrow_mut();
                if laid.len() > 3000 {
                    laid.clear();
                }
                laid.insert(key, l.clone());
                l
            }
        };
        let t = self.t();
        let b = self.brush(&t, color);
        unsafe {
            _ = layout.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            if wrap {
                _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK); // a word longer than the line is broken too
                _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            }
            t.DrawTextLayout(dot(r.l, r.t), &layout, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }

    /// Letters in a size of their own in the little picture of a style. Their place counts from the left also in Arabic.
    pub fn letters(&self, text: &str, r: Rect, l: &crate::little::Letters) {
        let r = self.flip(r);
        let family = installed(&self.write, if l.mono { &["Cascadia Mono", "Consolas"] } else { &["Segoe UI"] });
        unsafe {
            let Ok(f) = self.write.CreateTextFormat(&h(&family), None, if l.mono { DWRITE_FONT_WEIGHT_NORMAL } else { DWRITE_FONT_WEIGHT_SEMI_BOLD }, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, l.size, w!("")) else { return };
            let words: Vec<u16> = text.encode_utf16().collect();
            let Ok(layout) = self.write.CreateTextLayout(&words, &f, 200., 100.) else { return };
            let (mut lines, mut count) = ([DWRITE_LINE_METRICS::default()], 0);
            _ = layout.GetLineMetrics(Some(&mut lines), &mut count);
            self.draw(&layout, dot(r.l + l.x, r.t + l.y - lines[0].baseline), rgb(l.ink, 1.));
        }
    }

    pub fn text(&self, text: &str, r: Rect, font: Font, color: Color) {
        self.text_in(text, r, font, color, Align::Left, false);
    }

    /// The grain of frosted glass over the whole window. A speck lies on one dot of the screen and stays there.
    pub fn grain(&self, r: Rect, much: f32) {
        let t = self.t();
        let mut kept = self.speckled.borrow_mut();
        if kept.is_none() {
            let mut pixels = Vec::with_capacity(256 * 256 * 4);
            for y in 0..256 {
                for x in 0..256 {
                    let v = crate::kit::grain(x, y, much);
                    let (light, thick) = (if v > 0 { v as u8 } else { 0 }, v.unsigned_abs() as u8);
                    pixels.extend([light, light, light, thick]);
                }
            }
            let made = self.bitmap(&Picture { width: 256, height: 256, pixels, ..Default::default() });
            let about = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
            *kept = made.and_then(|b| unsafe { t.CreateBitmapBrush(&b, Some(&about), None).ok() });
        }
        if let Some(brush) = &*kept {
            unsafe {
                brush.SetTransform(&Matrix3x2 { m11: 1. / self.scale(), m12: 0., m21: 0., m22: 1. / self.scale(), m31: 0., m32: 0. });
                t.FillRectangle(&r.d2d(), brush);
            }
        }
    }

    /// Grid paper: thin lines this far apart.
    pub fn grid(&self, r: Rect, step: f32, color: Color) {
        let line = 1. / self.scale();
        for i in 1..(r.w() / step) as usize + 1 {
            let x = r.l + i as f32 * step;
            self.fill(rect(x, r.t, x + line, r.b), color, 0.);
        }
        for i in 1..(r.h() / step) as usize + 1 {
            let y = r.t + i as f32 * step;
            self.fill(rect(r.l, y, r.r, y + line), color, 0.);
        }
    }

    /// In the middle of the box.
    pub fn icon(&self, glyph: u16, r: Rect, size: f32, color: Color) {
        if self.signs.get()
            && let Some(sign) = glyph::sign(glyph)
        {
            let turned = self.rtl.get() && matches!(glyph, glyph::BACK | glyph::FORWARD | glyph::CHEVRON_RIGHT);
            let sign = if !turned { sign } else if sign == "<" { ">" } else { "<" };
            return self.text_in(sign, r.inset(-4., 0.), if size < 14. { Font::Small } else { Font::Body }, color, Align::Center, false);
        }
        let mut icons = self.icons.borrow_mut();
        let format = icons.entry((size * 4.) as i32).or_insert_with(|| unsafe {
            let f = self.write.CreateTextFormat(&h(&self.icon_font), None, if self.soft() { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL }, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("")).expect("a font");
            _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            f
        });
        let t = self.t();
        let b = self.brush(&t, color);
        let r = self.flip(r);
        // Arrows that point along the reading direction point the other way in Arabic.
        let turn = self.rtl.get() && matches!(glyph, glyph::BACK | glyph::FORWARD | glyph::CHEVRON_RIGHT);
        unsafe {
            if turn {
                t.SetTransform(&(Matrix3x2 { m11: -1., m12: 0., m21: 0., m22: 1., m31: r.l + r.r, m32: 0. } * self.shift.get()));
            }
            t.DrawText(&[glyph], &*format, &r.d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            if turn {
                t.SetTransform(&self.shift.get());
            }
        }
    }

    /// The cup of tea, in the middle of the box: the picture that all the tools share (24 by 24, lines of 1.75).
    pub fn tea(&self, r: Rect, size: f32, color: Color) {
        let r = self.flip(r);
        let k = size / 24.;
        let (left, top) = ((r.l + r.r - size) / 2., (r.t + r.b - size) / 2.);
        let at = |x: f32, y: f32| dot(left + x * k, top + y * k);
        let draw = || -> Result<()> {
            let t = self.t();
            let b = self.brush(&t, color);
            unsafe {
                let factory = t.GetFactory()?;
                let round = D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.,
                    ..Default::default()
                };
                let round = factory.CreateStrokeStyle(&round, None)?;
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                let arc = |x: f32, y: f32, radius: f32, long: D2D1_ARC_SIZE| {
                    let size = D2D_SIZE_F { width: radius * k, height: radius * k };
                    sink.AddArc(&D2D1_ARC_SEGMENT { point: at(x, y), size, rotationAngle: 0., sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: long });
                };
                // The cup with its handle.
                sink.BeginFigure(at(16., 8.), D2D1_FIGURE_BEGIN_HOLLOW);
                arc(17., 9., 1., D2D1_ARC_SIZE_SMALL);
                sink.AddLine(at(17., 17.));
                arc(13., 21., 4., D2D1_ARC_SIZE_SMALL);
                sink.AddLine(at(7., 21.));
                arc(3., 17., 4., D2D1_ARC_SIZE_SMALL);
                sink.AddLine(at(3., 9.));
                arc(4., 8., 1., D2D1_ARC_SIZE_SMALL);
                sink.AddLine(at(18., 8.));
                arc(18., 16., 4., D2D1_ARC_SIZE_LARGE);
                sink.AddLine(at(17., 16.));
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                // Steam, the thread, and the tea bag.
                for (x, y, down) in [(7., 2., 5.), (13., 2., 5.), (10., 8., 11.5)] {
                    sink.BeginFigure(at(x, y), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(at(x, down));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                sink.BeginFigure(at(8.25, 11.5), D2D1_FIGURE_BEGIN_HOLLOW);
                for (x, y) in [(11.75, 11.5), (11.75, 15.5), (8.25, 15.5)] {
                    sink.AddLine(at(x, y));
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                t.DrawGeometry(&path, &b, if self.soft() { crate::lens::STROKE } else { 1.75 } * k, &round);
            }
            Ok(())
        };
        _ = draw();
    }

    /// A picture in the middle of the box, dot for dot: never stretched, never between two dots of the screen.
    pub fn exact(&self, p: &Picture, r: Rect) {
        let Some(bitmap) = self.bitmap(p) else { return };
        let (r, scale) = (self.flip(r), self.scale());
        let (width, height) = (p.width as f32 / scale, p.height as f32 / scale);
        let on = |v: f32| (v * scale).round() / scale;
        let (x, y) = (on((r.l + r.r - width) / 2.), on((r.t + r.b - height) / 2.));
        unsafe { self.t().DrawBitmap(&bitmap, Some(&rect(x, y, x + width, y + height).d2d()), 1., D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) }
    }

    pub fn image(&self, bitmap: &ID2D1Bitmap, r: Rect, opacity: f32) {
        let r = self.flip(r);
        unsafe { self.t().DrawBitmap(bitmap, Some(&r.d2d()), opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) }
    }

    pub fn push(&self, clip: Rect) {
        let clip = self.flip(clip);
        unsafe { self.t().PushAxisAlignedClip(&clip.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) }
    }
    pub fn pop(&self) {
        unsafe { self.t().PopAxisAlignedClip() }
    }
    /// What is drawn until `unveil` shows only this much: 0 not at all, 1 fully.
    pub fn veil(&self, clip: Rect, much: f32) {
        let clip = self.flip(clip);
        let about = D2D1_LAYER_PARAMETERS { contentBounds: clip.d2d(), maskTransform: Matrix3x2::identity(), opacity: much, ..Default::default() };
        unsafe { self.t().PushLayer(&about, None) }
    }
    /// What is drawn from now on is drawn `size` times as large, and what would be at `from` lands at `to`.
    pub fn zoom(&self, from: Dot, to: Dot, size: f32) {
        let (from, to) = (self.flip(rect(from.x, from.y, from.x, from.y)), self.flip(rect(to.x, to.y, to.x, to.y)));
        self.shift.set(Matrix3x2 { m11: size, m12: 0., m21: 0., m22: size, m31: to.l - from.l * size, m32: to.t - from.t * size });
        unsafe { self.t().SetTransform(&self.shift.get()) }
    }
    pub fn unzoom(&self) {
        self.shift.set(Matrix3x2::identity());
        unsafe { self.t().SetTransform(&Matrix3x2::identity()) }
    }
    pub fn unveil(&self) {
        unsafe { self.t().PopLayer() }
    }

    pub fn measure(&self, text: &str, font: Font) -> f32 {
        if let Some(&w) = self.widths.borrow().get(&(font, text.to_string())) {
            return w;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        if let Some(layout) = self.layout(text, font, 10000., 100.) {
            unsafe { _ = layout.GetMetrics(&mut m) }
        }
        let mut widths = self.widths.borrow_mut();
        if widths.len() > 4000 {
            widths.clear();
        }
        // A hair more than measured: a box exactly as wide as its words cuts the last letters off now and then,
        // because the words are set anew, on whole pixels, when they are drawn.
        let wide = m.widthIncludingTrailingWhitespace.ceil() + 1.;
        widths.insert((font, text.to_string()), wide);
        wide
    }

    pub fn bitmap(&self, p: &Picture) -> Option<ID2D1Bitmap> {
        let target = self.target.borrow();
        let t = target.as_ref()?;
        if p.pixels.is_empty() {
            return None;
        }
        let about = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96. };
        unsafe { t.CreateBitmap(D2D_SIZE_U { width: p.width as u32, height: p.height as u32 }, Some(p.pixels.as_ptr() as *const _), p.width as u32 * 4, &about).ok() }
    }
}

/// The tags a file or folder can carry. They are kept by Kept and show only in Kept.
pub const TAGS: [(&str, u32); 7] = [("Red", 0xE5484D), ("Orange", 0xF08C2E), ("Yellow", 0xE9B824), ("Green", 0x46A758), ("Blue", 0x3E8BF0), ("Purple", 0x9A63D9), ("Grey", 0x8B8D98)];
