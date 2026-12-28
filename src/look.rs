//! The look: colours, sizes, fonts and icons. Without a theme all of it comes from the person's Windows. Nothing else in the
//! program names a colour or a size, so a theme can change every one of them.
use crate::base::*;
use crate::pictures::Picture;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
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
fn mix(a: Color, b: Color, much: f32) -> Color {
    let m = |x: f32, y: f32| x + (y - x) * much;
    Color { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: m(a.a, b.a) }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Style {
    #[default]
    Windows,
    Mac,
    /// The house style of Kashkool: square corners and plain lines.
    Kashkool,
    /// Glass and a shine on the bars, as Windows 7 and Vista had, with today's shapes.
    Aero,
    /// Glass for the bars and the side, a calm solid sheet for the files, and one thin light line between them.
    Glass,
}

/// What someone chose. The default is Windows as it is.
#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub style: Style,
    /// None: as Windows is set.
    pub dark: Option<bool>,
    /// 0: the colours of Windows, else a place in PALETTES.
    pub palette: usize,
    pub accent: Option<u32>,
    /// What is behind the window: 0 as the colours say, 1 plain, 2 Mica (the wallpaper, blurred far), 3 glass (what is behind, blurred), 4 clear glass (the same with less tint).
    pub back: usize,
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
        Theme { style: Style::Windows, dark: None, palette: 0, accent: None, back: 0, folder: 0, font: String::new(), text: 1., room: 1 }
    }
}

/// Name, then the window and the panel in light, then in dark, then the accent in light and dark.
pub const PALETTES: [(&str, [u32; 6]); 12] = [
    ("Windows", [0xF3F3F3, 0xFBFBFB, 0x202020, 0x272727, 0, 0]),
    ("Graphite", [0xE9EAEC, 0xF6F7F8, 0x1A1B1E, 0x222327, 0x4B5563, 0xA9B1BD]),
    ("Sand", [0xF1EADF, 0xFAF6EF, 0x25201A, 0x2E2820, 0xA8672A, 0xE0A66A]),
    ("Rose", [0xF7E9EC, 0xFDF6F7, 0x27191D, 0x312025, 0xBE3A5F, 0xF58CA8]),
    ("Forest", [0xE6EEE7, 0xF5F9F5, 0x16201A, 0x1D2A22, 0x2E7D4F, 0x7CCB98]),
    ("Ocean", [0xE3EDF3, 0xF4F9FC, 0x121E27, 0x182833, 0x0E6E96, 0x6CC4E8]),
    ("Lavender", [0xECE9F6, 0xF8F6FD, 0x1E1A2B, 0x272238, 0x6B4FC8, 0xB5A0F5]),
    ("Midnight", [0xDFE4F0, 0xF2F5FB, 0x0B0F1C, 0x121829, 0x3457D5, 0x86A3FF]),
    ("Black", [0xFFFFFF, 0xFFFFFF, 0x000000, 0x0B0B0B, 0x1F1F1F, 0xE6E6E6]),
    ("Kashkool", [0xD8D8D3, 0xE6E6E1, 0x070707, 0x141414, 0xD97757, 0x6EE81C]),
    ("Aero", [0xD6E6F5, 0xF4F9FE, 0x13212F, 0x1B2C3D, 0x1F74D1, 0x7FBDF7]),
    ("Vista", [0xD3DEE2, 0xF2F6F7, 0x0C1316, 0x152024, 0x12898A, 0x5FD8CC]),
];

#[derive(Clone, Copy, Default)]
pub struct Look {
    pub dark: bool,
    pub contrast: bool,
    /// Windows draws its Mica material behind the window.
    pub glass: bool,
    /// The glass shows what is behind the window, not only the wallpaper.
    pub near: bool,
    /// Glass like a drop of water: panels one sees through, with a bright rim and a shine on top.
    pub liquid: bool,
    /// The glass style: bars and side are glass, the files lie on a solid sheet.
    pub frost: bool,
    /// Kept paints soft colours behind the glass itself, where Windows gives it nothing to see through.
    pub aurora: f32,
    /// The place one is in, as a bright pill with dark words. Unseen (alpha 0) in the other styles.
    pub pill: Color,
    /// What the window is cleared with before anything is drawn. See-through on glass.
    pub clear: Color,
    /// How strong the shine on the bars is. 0: none.
    pub gloss: f32,
    pub mac: bool,
    pub base: Color,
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
    pub accent: Color,
    pub on_accent: Color,
    pub field: Color,
    pub field_line: Color,
    pub line: Color,
    pub scrim: Color,
    pub card: Color,
    pub danger: Color,
    pub warn: Color,

    // Sizes, in units that Windows scales with the screen.
    pub row: f32,
    pub place: f32,
    pub radius: f32,
    pub panel_radius: f32,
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
    pub fn read(theme: &Theme) -> Look {
        let themes = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let mut high = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        let asked = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, high.cbSize, Some(&mut high as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.is_ok();
        let contrast = asked && high.dwFlags.contains(HCF_HIGHCONTRASTON);
        let windows_dark = registry(themes, w!("AppsUseLightTheme"), 1) == 0;
        let dark = theme.dark.unwrap_or(windows_dark);
        let transparent = registry(themes, w!("EnableTransparency"), 1) != 0;
        // Mica takes its colour from the wallpaper, so a palette of one's own is painted instead.
        let glass = transparent && !contrast && match theme.back { 0 => theme.palette == 0, 1 => false, _ => true };
        let frost = theme.style == Style::Glass && !contrast;
        // The glass style is glass by itself, whatever colours are chosen.
        let glass = glass || (frost && transparent && theme.back != 1);
        let near = glass && (theme.back >= 3 || frost);
        let clearer = theme.back == 4;
        let (kashkool, aero) = (theme.style == Style::Kashkool, theme.style == Style::Aero);
        let mac = theme.style == Style::Mac;
        let (_, p) = PALETTES[theme.palette.min(PALETTES.len() - 1)];

        let accent = match (theme.accent, theme.palette) {
            (Some(c), _) => rgb(c, 1.),
            (None, 0) => windows_accent(dark),
            _ => rgb(p[if dark { 5 } else { 4 }], 1.),
        };
        let bright = accent.r * 0.299 + accent.g * 0.587 + accent.b * 0.114;
        let ink = if dark { 0xFFFFFF } else { 0x000000 };
        let i = |a: f32| rgb(ink, a);
        let (base, panel) = if dark { (rgb(p[2], 1.), rgb(p[3], 1.)) } else { (rgb(p[0], 1.), rgb(p[1], 1.)) };
        let mut look = Look {
            dark,
            contrast,
            glass,
            near,
            liquid: near && !kashkool,
            // The colours of Windows leave the material as it is. Colours of one's own tint it.
            clear: if !glass { base } else if theme.palette == 0 { rgb(0, 0.) } else { alpha(base, if clearer { 0.04 } else if near { 0.1 } else { 0.3 }) },
            frost,
            aurora: 0.,
            pill: rgb(0, 0.),
            gloss: if !aero { 0. } else if dark { 0.07 } else { 0.5 },
            mac,
            base,
            bar: if dark { rgb(0xFFFFFF, 0.055) } else { rgb(0xFFFFFF, if mac { 0.45 } else { 0.7 }) },
            side: if dark { rgb(0xFFFFFF, 0.04) } else { rgb(0xFFFFFF, 0.5) },
            panel: match (glass, dark) {
                (true, _) if theme.palette != 0 => alpha(panel, if clearer { 0.12 } else if near { 0.22 } else { 0.42 }),
                (true, true) if near => rgb(0xFFFFFF, if clearer { 0.035 } else { 0.06 }),
                (true, false) if near => rgb(0xFFFFFF, if clearer { 0.16 } else { 0.28 }),
                (true, true) => rgb(0x3A3A3A, 0.3),
                (true, false) => rgb(0xFFFFFF, 0.5),
                _ => panel,
            },
            panel_line: rgb(0, if dark { 0.1 } else { 0.058 }),
            text: i(if dark { 1. } else { 0.894 }),
            dim: i(if dark { 0.786 } else { 0.606 }),
            faint: i(if dark { 0.5 } else { 0.446 }),
            hover: i(if dark { 0.06 } else { 0.04 }),
            press: i(if dark { 0.035 } else { 0.025 }),
            line: i(if dark { 0.084 } else { 0.08 }),
            field: rgb(0xFFFFFF, if dark { 0.06 } else { 0.7 }),
            field_line: i(if dark { 0.09 } else { 0.08 }),
            scrim: rgb(0, if dark { 0.55 } else { 0.35 }),
            card: if dark { mix(panel, rgb(0xFFFFFF, 1.), 0.03) } else { rgb(0xFFFFFF, 1.) },
            danger: rgb(if dark { 0xFF99A4 } else { 0xC42B1C }, 1.),
            warn: rgb(if dark { 0xFCE100 } else { 0x9D5D00 }, 1.),
            accent,
            on_accent: rgb(if bright > 0.55 { 0 } else { 0xFFFFFF }, 1.),
            selected: alpha(accent, if dark { 0.2 } else { 0.14 }),
            selected_hover: alpha(accent, if dark { 0.28 } else { 0.2 }),
            row: [26., 32., 38.][theme.room.min(2)] + (theme.text - 1.).max(0.) * 14.,
            place: [28., 32., 37.][theme.room.min(2)] + (theme.text - 1.).max(0.) * 14.,
            radius: if kashkool { 0. } else if frost || mac { crate::rules::corner::CARD } else { crate::rules::corner::CONTROL },
            panel_radius: if kashkool { 0. } else if frost || mac { crate::rules::corner::SHEET } else { crate::rules::corner::CARD },
        };
        if frost {
            // The whole window is one sheet of glass under a calm tint without a colour of its own: every colour in it
            // is one that really lies behind the window.
            let tint = if !glass {
                if dark { mix(rgb(0x101114, 1.), base, 0.35) } else { mix(rgb(0xF6F7FA, 1.), base, 0.35) }
            } else if dark {
                rgb(0x121212, 1.)
            } else {
                rgb(0xF4F4F4, 1.)
            };
            look.base = tint;
            look.clear = if glass { alpha(tint, if clearer { 0.3 } else { 0.55 }) } else { tint };
            // Colours of Kept's own only where Windows shows nothing through.
            look.aurora = if glass { 0. } else { 1. };
            look.bar = rgb(0xFFFFFF, if dark { 0.015 } else { 0.1 });
            look.side = rgb(0xFFFFFF, 0.);
            // The files lie on the same glass, only a shade calmer so that names stay easy to read.
            look.panel = if glass {
                if dark { rgb(0x000000, if clearer { 0.1 } else { 0.18 }) } else { rgb(0xFFFFFF, if clearer { 0.2 } else { 0.35 }) }
            } else if dark {
                alpha(mix(rgb(0x111214, 1.), panel, 0.3), 0.93)
            } else {
                alpha(mix(rgb(0xFFFFFF, 1.), panel, 0.3), 0.9)
            };
            look.panel_line = if dark { rgb(0xFFFFFF, 0.13) } else { rgb(0xFFFFFF, 0.85) };
            look.line = if dark { rgb(0xFFFFFF, 0.1) } else { rgb(0, 0.07) };
            look.field = rgb(0xFFFFFF, if dark { 0.08 } else { 0.5 });
            look.field_line = if dark { rgb(0xFFFFFF, 0.12) } else { rgb(0, 0.07) };
            look.hover = if dark { rgb(0xFFFFFF, 0.08) } else { rgb(0, 0.05) };
            look.press = if dark { rgb(0xFFFFFF, 0.05) } else { rgb(0, 0.03) };
            look.liquid = false;
        }
        if kashkool {
            // One strong line around everything, and the accent where the mouse is.
            look.line = i(0.55);
            look.panel_line = i(0.85);
            look.field_line = i(0.85);
            look.hover = alpha(accent, 0.22);
            look.press = alpha(accent, 0.34);
            look.selected = alpha(accent, if dark { 0.3 } else { 0.4 });
            look.selected_hover = alpha(accent, if dark { 0.4 } else { 0.5 });
        }
        if look.liquid {
            look.bar = rgb(0xFFFFFF, if dark { 0.04 } else { 0.22 });
            look.side = rgb(0xFFFFFF, if dark { 0.05 } else { 0.24 });
            look.field = rgb(0xFFFFFF, if dark { 0.07 } else { 0.4 });
            look.panel_line = rgb(0xFFFFFF, if dark { 0.2 } else { 0.75 });
            look.radius = look.radius.max(9.);
            look.panel_radius = look.panel_radius.max(18.);
            look.gloss = look.gloss.max(if dark { 0.05 } else { 0.3 });
        }
        if aero {
            look.panel_line = alpha(accent, 0.35);
            look.selected = alpha(accent, if dark { 0.3 } else { 0.22 });
            look.selected_hover = alpha(accent, if dark { 0.38 } else { 0.3 });
        }
        if contrast {
            let (back, front) = (system(COLOR_WINDOW), system(COLOR_WINDOWTEXT));
            for c in [&mut look.base, &mut look.bar, &mut look.side, &mut look.panel, &mut look.field, &mut look.card] {
                *c = back;
            }
            for c in [&mut look.text, &mut look.dim, &mut look.panel_line, &mut look.field_line, &mut look.line, &mut look.danger, &mut look.warn] {
                *c = front;
            }
            look.faint = system(COLOR_GRAYTEXT);
            look.accent = system(COLOR_HIGHLIGHT);
            look.on_accent = system(COLOR_HIGHLIGHTTEXT);
            look.hover = alpha(look.accent, 0.25);
            look.press = alpha(look.accent, 0.4);
            look.selected = alpha(look.accent, 0.45);
            look.selected_hover = alpha(look.accent, 0.6);
        }
        if !contrast {
            // What is selected is grey in every look and with every colour: lighter on dark, darker on light. The
            // accent colour is for switches, main buttons and small signs.
            look.selected = i(if dark { 0.15 } else { 0.1 });
            look.selected_hover = i(if dark { 0.21 } else { 0.15 });
            if kashkool {
                look.hover = i(if dark { 0.1 } else { 0.07 });
                look.press = i(if dark { 0.16 } else { 0.12 });
            }
        }
        look
    }

    /// Without Mica the panels have to stand out by themselves.
    pub fn solid(&mut self) {
        if self.glass {
            self.glass = false;
            self.near = false;
            self.liquid = false;
            self.clear = self.base;
            if self.frost {
                self.aurora = 1.;
                self.panel = if self.dark { rgb(0x15161A, 0.93) } else { rgb(0xFFFFFF, 0.9) };
            } else {
                self.panel = rgb(PALETTES[0].1[if self.dark { 3 } else { 1 }], 1.);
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
    pub const SETTINGS: u16 = 0xE713;
}

// ---------------------------------------------------------------- drawing

struct Composed {
    swap: IDXGISwapChain1,
    context: ID2D1DeviceContext,
    _keep: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

enum Surface {
    None,
    Composed(Composed),
    Plain(ID2D1HwndRenderTarget),
}

pub struct Canvas {
    window: HWND,
    dpi: Cell<f32>,
    composed: Cell<bool>,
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
    /// Arabic: everything is drawn mirrored, in a window this wide.
    rtl: Cell<bool>,
    wide: Cell<f32>,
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

/// How fine the screen is, as Windows says. Only on the branch for pictures: KEPT_DPI draws everything larger,
/// as a finer screen would, where the machine that takes the pictures cannot be set so.
fn dots(window: HWND) -> f32 {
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
                factory,
                write,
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
                rtl: Cell::new(false),
                wide: Cell::new(0.),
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
            make(&[own, "Segoe UI Variable Text"], crate::rules::text::BODY, DWRITE_FONT_WEIGHT_NORMAL)?,
            make(&[own, "Segoe UI Variable Text"], crate::rules::text::BODY, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            make(&[own, "Segoe UI Variable Small"], crate::rules::text::SMALL, DWRITE_FONT_WEIGHT_NORMAL)?,
            make(&[own, "Segoe UI Variable Display"], crate::rules::text::TITLE, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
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
            let about = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = makes.CreateSwapChainForComposition(&d3d, &about, None)?;
            let device: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let on = device.CreateTargetForHwnd(self.window, true)?;
            let visual = device.CreateVisual()?;
            visual.SetContent(&swap)?;
            on.SetRoot(&visual)?;
            device.Commit()?;
            *self.target.borrow_mut() = Some(context.cast()?);
            let c = Composed { swap, context, _keep: (device, on, visual) };
            self.back_buffer(&c)?;
            *self.surface.borrow_mut() = Surface::Composed(c);
        }
        Ok(())
    }

    fn back_buffer(&self, c: &Composed) -> Result<()> {
        unsafe {
            let surface: IDXGISurface = c.swap.GetBuffer(0)?;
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
        self.spots.borrow_mut().clear(); // they belong to the surface that goes
        *self.brush.borrow_mut() = None;
        *self.target.borrow_mut() = None;
        *self.surface.borrow_mut() = Surface::None;
        self.lost.set(true);
    }

    pub fn resize(&self) {
        self.dpi.set(dots(self.window));
        let (width, height) = self.size();
        let ok = unsafe {
            match &*self.surface.borrow() {
                Surface::Composed(c) => {
                    c.context.SetTarget(None);
                    c.swap.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, Default::default()).and_then(|_| self.back_buffer(c)).is_ok()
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
            ok = ok && unsafe { c.swap.Present(1, DXGI_PRESENT(0)) }.is_ok();
        }
        if !ok {
            self.drop_all();
        }
        ok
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

    pub fn draw(&self, layout: &IDWriteTextLayout, at: Dot, color: Color) {
        let t = self.t();
        let b = self.brush(&t, color);
        unsafe { t.DrawTextLayout(at, layout, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
    }

    pub fn text_in(&self, text: &str, r: Rect, font: Font, color: Color, align: Align, wrap: bool) {
        if text.is_empty() || r.w() <= 0. {
            return;
        }
        let r = self.flip(r);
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

    pub fn text(&self, text: &str, r: Rect, font: Font, color: Color) {
        self.text_in(text, r, font, color, Align::Left, false);
    }

    /// In the middle of the box.
    pub fn icon(&self, glyph: u16, r: Rect, size: f32, color: Color) {
        let mut icons = self.icons.borrow_mut();
        let format = icons.entry((size * 4.) as i32).or_insert_with(|| unsafe {
            let f = self.write.CreateTextFormat(&h(&self.icon_font), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("")).expect("a font");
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
                t.SetTransform(&Matrix3x2 { m11: -1., m12: 0., m21: 0., m22: 1., m31: r.l + r.r, m32: 0. });
            }
            t.DrawText(&[glyph], &*format, &r.d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            if turn {
                t.SetTransform(&Matrix3x2::identity());
            }
        }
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
        unsafe { self.t().SetTransform(&Matrix3x2 { m11: size, m12: 0., m21: 0., m22: size, m31: to.l - from.l * size, m32: to.t - from.t * size }) }
    }
    pub fn unzoom(&self) {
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
