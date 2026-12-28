//! How Kept draws the style Liquid. The numbers and formulas are the shared ones of `lens.rs`. A panel over Kept's
//! own content (the settings, the card for a phone) bends and blurs what lies behind it, worked out by the graphics
//! card. Behind the window itself Windows only hands out a blur, so there the glass is a tint with light on its rim.
use super::*;
use crate::kit::Tints;
use crate::lens;

/// How many steps a corner is drawn in.
const STEPS: usize = 12;

/// One sheet of glass, kept from one picture to the next while it has the same size.
struct Pane {
    key: (u32, u32, i32),
    /// What lies behind it, as it is copied out of the window for every picture.
    behind: ID2D1Bitmap,
    /// What is behind, blurred, bent at the rim and smoked.
    seen: ID2D1Image,
    /// The light on the rim and the thicker smoke at the top.
    over: ID2D1Bitmap,
    shape: ID2D1PathGeometry,
    _keep: Vec<ID2D1Effect>,
}

#[derive(Default)]
pub struct Glass {
    /// The colours of the style, while it is the one of liquid glass.
    tints: Option<Tints>,
    shapes: HashMap<(i32, i32, i32), ID2D1PathGeometry>,
    panes: Vec<Pane>,
    /// Whether a sheet has been drawn once: the graphics card gets ready for it the first time, which can be seen.
    warm: bool,
}

impl Glass {
    /// What belongs to a surface that goes.
    pub fn forget(&mut self) {
        self.panes.clear();
        self.warm = false;
    }
}

/// The corner on the right below, from its right end to its lower one: each point from the middle of the shape, and
/// which way is out there.
fn corner(w: f32, h: f32, r: f32) -> Vec<(f32, f32, f32, f32)> {
    let half = w.min(h) / 2.;
    // the corner's box, as `lens::edge` has it
    let c = (r.min(half) * 1.840_9).min(half);
    if c < 0.01 {
        return vec![(w / 2., h / 2., 1., 0.), (w / 2., h / 2., 0., 1.)];
    }
    (0..=STEPS)
        .map(|i| {
            let (dy, dx) = (i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
            let (x, y) = (w / 2. - c, h / 2. - c);
            let (mut near, mut far) = (0., c * 1.5);
            for _ in 0..14 {
                let at = (near + far) / 2.;
                if lens::edge(x + dx * at, y + dy * at, w, h, r).0 < 0. { near = at } else { far = at }
            }
            let (px, py) = (x + dx * near, y + dy * near);
            let (_, nx, ny) = lens::edge(px, py, w, h, r);
            (px, py, nx, ny)
        })
        .collect()
}

/// All the way round, clockwise from the right end of the upper right corner's lower neighbour.
fn round(w: f32, h: f32, r: f32) -> Vec<(f32, f32, f32, f32)> {
    let one = corner(w, h, r);
    let turned = |sx: f32, sy: f32, back: bool| {
        let mut part: Vec<_> = one.iter().map(|&(x, y, nx, ny)| (x * sx, y * sy, nx * sx, ny * sy)).collect();
        if back {
            part.reverse();
        }
        part
    };
    [turned(1., 1., false), turned(-1., 1., true), turned(-1., -1., false), turned(1., -1., true)].concat()
}

fn set(effect: &ID2D1Effect, which: u32, kind: D2D1_PROPERTY_TYPE, value: &[u8]) -> Result<()> {
    unsafe { effect.SetValue(which, kind, value) }
}
fn bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

impl Canvas {
    /// The colours of liquid glass, or none in every other style. Answers whether words and icons change their weight.
    pub fn set_glass(&self, tints: Option<Tints>) -> bool {
        let changed = self.liquid.borrow().tints.is_some() != tints.is_some();
        *self.liquid.borrow_mut() = Glass { tints, ..Default::default() };
        changed
    }
    pub(super) fn soft(&self) -> bool {
        self.liquid.borrow().tints.is_some()
    }

    /// A shape of this size with soft corners, its upper left corner at 0.
    fn shape(&self, w: f32, h: f32, r: f32) -> Option<ID2D1PathGeometry> {
        let key = ((w * 16.).round() as i32, (h * 16.).round() as i32, (r * 16.).round() as i32);
        if let Some(found) = self.liquid.borrow().shapes.get(&key) {
            return Some(found.clone());
        }
        let made = (|| unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let points: Vec<Dot> = round(w, h, r).into_iter().map(|p| dot(p.0 + w / 2., p.1 + h / 2.)).collect();
            sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&points[1..]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Result::Ok(path.cast::<ID2D1PathGeometry>()?)
        })()
        .ok()?;
        let shapes = &mut self.liquid.borrow_mut().shapes;
        if shapes.len() > 400 {
            shapes.clear();
        }
        shapes.insert(key, made.clone());
        Some(made)
    }

    /// Fills the shape, or draws its edge in this width. The place is where it lands on the screen.
    pub(super) fn draw_soft(&self, r: Rect, color: Color, radius: f32, width: Option<f32>) -> bool {
        if r.w() <= 0. || r.h() <= 0. {
            return true;
        }
        let Some(shape) = self.shape(r.w(), r.h(), radius) else { return false };
        let t = self.t();
        let b = self.brush(&t, color);
        unsafe {
            let mut was = Matrix3x2::identity();
            t.GetTransform(&mut was);
            t.SetTransform(&(Matrix3x2::translation(r.l, r.t) * was));
            match width {
                None => t.FillGeometry(&shape, &b, None),
                Some(width) => t.DrawGeometry(&shape, &b, width, None),
            }
            t.SetTransform(&was);
        }
        true
    }

    /// The light that runs along the edge of the window's glass: strong towards the light above, faint at the sides.
    pub fn rim(&self, r: Rect, radius: f32, dark: bool) {
        let line = (1. / self.scale()).max(0.5);
        let inner = r.inset(line / 2., line / 2.);
        let (x, y) = ((r.l + r.r) / 2., (r.t + r.b) / 2.);
        let points = round(inner.w(), inner.h(), radius);
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            let much = (lens::light(a.2, a.3, dark) + lens::light(b.2, b.3, dark)) / 2.;
            // The picture is turned round in Arabic, the light is not.
            let side = if self.mirrored() { -1. } else { 1. };
            self.line(dot(x + a.0 * side, y + a.1), dot(x + b.0 * side, y + b.1), rgb(0xFFFFFF, much), line);
        }
    }

    /// Whether the first sheet of glass is still to be drawn.
    pub fn cold(&self) -> bool {
        let glass = self.liquid.borrow();
        !glass.warm && glass.tints.is_some_and(|t| t.glass)
    }
    /// Draws a sheet that nobody sees, so that the first real one comes without a wait. Before anything else is drawn.
    pub fn warm_up(&self, r: Rect, radius: f32, back: Color) {
        self.pane(r, radius);
        self.liquid.borrow_mut().warm = true;
        unsafe { self.t().Clear(Some(&back)) }
    }

    /// What is drawn until `whole` stays within the shape with soft corners. False: nothing is cut.
    pub fn within(&self, r: Rect, radius: f32) -> bool {
        if !self.soft() {
            return false;
        }
        let r = self.flip(r);
        let Some(shape) = self.shape(r.w(), r.h(), radius).and_then(|s| s.cast::<ID2D1Geometry>().ok()) else { return false };
        let cut = D2D1_LAYER_PARAMETERS {
            contentBounds: r.d2d(),
            geometricMask: std::mem::ManuallyDrop::new(Some(shape)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::translation(r.l, r.t),
            opacity: 1.,
            ..Default::default()
        };
        unsafe { self.t().PushLayer(&cut, None) }
        _ = std::mem::ManuallyDrop::into_inner(cut.geometricMask);
        true
    }
    pub fn whole(&self) {
        unsafe { self.t().PopLayer() }
    }

    /// A sheet of glass over what Kept has drawn so far. False: it cannot be drawn here, and a solid one has to do.
    pub fn pane(&self, r: Rect, radius: f32) -> bool {
        let Some(tints) = self.liquid.borrow().tints.filter(|t| t.glass) else { return false };
        let surface = self.surface.borrow();
        let Surface::Composed(on) = &*surface else { return false };
        self.draw_pane(&on.context, self.flip(r), radius, &tints).is_ok()
    }

    fn draw_pane(&self, c: &ID2D1DeviceContext, r: Rect, radius: f32, tints: &Tints) -> Result<()> {
        let scale = self.scale();
        let (left, top) = ((r.l * scale).round(), (r.t * scale).round());
        let (w, h) = ((r.w() * scale).round().max(1.) as u32, (r.h() * scale).round().max(1.) as u32);
        let key = (w, h, (radius * scale * 16.) as i32);
        let mut liquid = self.liquid.borrow_mut();
        let at = match liquid.panes.iter().position(|p| p.key == key) {
            Some(at) => at,
            None => {
                let made = self.make_pane(c, key, radius * scale, scale, tints)?;
                if liquid.panes.len() >= 3 {
                    liquid.panes.remove(0);
                }
                liquid.panes.push(made);
                liquid.panes.len() - 1
            }
        };
        let pane = &liquid.panes[at];
        // Only what is inside the window can be copied: while a sheet slides in, a part of it is still outside.
        let (wide, high) = self.size();
        let (l, t) = (left.max(0.) as u32, top.max(0.) as u32);
        let (right, below) = (((left + w as f32).max(0.) as u32).min(wide), ((top + h as f32).max(0.) as u32).min(high));
        if right <= l || below <= t {
            return Ok(());
        }
        let place = Matrix3x2::translation(left, top);
        unsafe {
            let target: ID2D1RenderTarget = c.cast()?;
            pane.behind.CopyFromRenderTarget(Some(&D2D_POINT_2U { x: (l as f32 - left) as u32, y: (t as f32 - top) as u32 }), &target, Some(&D2D_RECT_U { left: l, top: t, right, bottom: below }))?;
            // From here on in dots of the screen.
            let mut was = Matrix3x2::identity();
            c.GetTransform(&mut was);
            c.SetDpi(96., 96.);
            c.SetTransform(&place);
            // The sheet takes the place of what is below it: laid over it, the sharp words would show through.
            let brush = c.CreateSolidColorBrush(&rgb(0, 0.), None)?;
            c.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            c.FillGeometry(&pane.shape, &brush, None);
            c.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            let all = D2D_RECT_F { left: 0., top: 0., right: w as f32, bottom: h as f32 };
            let cut = D2D1_LAYER_PARAMETERS {
                contentBounds: all,
                geometricMask: std::mem::ManuallyDrop::new(Some(pane.shape.cast()?)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.,
                ..Default::default()
            };
            let inside: &ID2D1RenderTarget = &target;
            inside.PushLayer(&cut, None);
            _ = std::mem::ManuallyDrop::into_inner(cut.geometricMask);
            c.DrawImage(&pane.seen, None, Some(&all), D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            inside.DrawBitmap(&pane.over, Some(&all), 1., D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            inside.PopLayer();
            c.SetDpi(self.dpi.get(), self.dpi.get());
            c.SetTransform(&was);
        }
        Ok(())
    }

    fn make_pane(&self, c: &ID2D1DeviceContext, key: (u32, u32, i32), round: f32, scale: f32, tints: &Tints) -> Result<Pane> {
        let (w, h) = (key.0 as usize, key.1 as usize);
        let (fw, fh) = (w as f32, h as f32);
        let side = if tints.dark { 0 } else { 1 };
        let (rim, line) = (lens::RIM * scale, scale.max(1.));
        let reach = 2. * lens::BEND * scale;
        let smoke = [tints.pane.rgb & 255, tints.pane.rgb >> 8 & 255, tints.pane.rgb >> 16 & 255].map(|v| v as f32 / 255.);
        let byte = |v: f32| (v * 255.).round().clamp(0., 255.) as u8;
        // For every dot: where the picture is taken from, how sharp it is there, and what light lies on it.
        let (mut map, mut mask, mut over) = (vec![0u8; w * h * 4], vec![0u8; w * h * 4], vec![0u8; w * h * 4]);
        for y in 0..h {
            let more = lens::feather(y as f32 / fh, lens::SMOKE, 0., 0., lens::FALL, lens::STEEP);
            for x in 0..w {
                let i = (y * w + x) * 4;
                let inside = x.min(w - 1 - x).min(y).min(h - 1 - y) as f32;
                let (d, nx, ny) = if inside > rim + round { (-inside, 0., 0.) } else { lens::edge(x as f32 + 0.5 - fw / 2., y as f32 + 0.5 - fh / 2., fw, fh, round) };
                let deep = (-d).max(0.);
                let (mut dx, mut dy) = (0., 0.);
                let mut light = 0.;
                if deep < rim {
                    let much = lens::bend(deep, scale);
                    (dx, dy) = (-nx * much, -ny * much);
                    let near = 1. - deep / rim;
                    mask[i..i + 4].fill(byte(lens::CRISP * near * near * (3. - 2. * near)));
                    let shine = if deep < rim * 0.5 { lens::GLOW[side] * (1. - deep / (rim * 0.5)).powi(2) } else { 0. };
                    let edge = if deep < line + 1. { lens::light(nx, ny, tints.dark) * (line + 0.5 - deep).clamp(0., 1.) } else { 0. };
                    light = 1. - (1. - shine) * (1. - edge);
                }
                let ring = if deep < line { lens::RING[side] * (line - deep).clamp(0., 1.) } else { 0. };
                map[i + 2] = byte(0.5 + dx / reach);
                map[i + 1] = byte(0.5 + dy / reach);
                map[i + 3] = 255;
                // Smoke, then light, then shade, as one see-through colour.
                for k in 0..3 {
                    over[i + k] = byte((smoke[k] * more * (1. - light) + light) * (1. - ring));
                }
                over[i + 3] = byte(1. - (1. - more) * (1. - light) * (1. - ring));
            }
        }
        unsafe {
            let target: ID2D1RenderTarget = c.cast()?;
            let about = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96. };
            let size = D2D_SIZE_U { width: key.0, height: key.1 };
            let bitmap = |from: &[u8]| target.CreateBitmap(size, Some(from.as_ptr() as *const _), key.0 * 4, &about);
            let behind = bitmap(&vec![0u8; w * h * 4])?;
            let (map, mask, over) = (bitmap(&map)?, bitmap(&mask)?, bitmap(&over)?);

            // `lens::soften` runs a box over the picture twice; this is the same width as one soft curve.
            let soften = |reach: f32| -> Result<ID2D1Effect> {
                let e = c.CreateEffect(&CLSID_D2D1GaussianBlur)?;
                e.SetInput(0, &behind, true);
                set(&e, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &bytes(&[reach * scale * 0.86]))?;
                set(&e, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_ne_bytes())?;
                Ok(e)
            };
            let (blur, clear) = (soften(lens::SOFT)?, soften(lens::EDGE)?);
            let bent = |what: &ID2D1Image| -> Result<ID2D1Effect> {
                let e = c.CreateEffect(&CLSID_D2D1DisplacementMap)?;
                e.SetInput(0, what, true);
                e.SetInput(1, &map, true);
                set(&e, D2D1_DISPLACEMENTMAP_PROP_SCALE.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &bytes(&[reach]))?;
                set(&e, D2D1_DISPLACEMENTMAP_PROP_X_CHANNEL_SELECT.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_CHANNEL_SELECTOR_R.0 as u32).to_ne_bytes())?;
                set(&e, D2D1_DISPLACEMENTMAP_PROP_Y_CHANNEL_SELECT.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_CHANNEL_SELECTOR_G.0 as u32).to_ne_bytes())?;
                Ok(e)
            };
            let sharp = bent(&clear.GetOutput()?)?;
            let calm = bent(&blur.GetOutput()?)?;
            let join = |below: &ID2D1Image, above: &ID2D1Image, how: D2D1_COMPOSITE_MODE| -> Result<ID2D1Effect> {
                let e = c.CreateEffect(&CLSID_D2D1Composite)?;
                e.SetInput(0, below, true);
                e.SetInput(1, above, true);
                set(&e, D2D1_COMPOSITE_PROP_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(how.0 as u32).to_ne_bytes())?;
                Ok(e)
            };
            let edge = join(&sharp.GetOutput()?, &mask.cast()?, D2D1_COMPOSITE_MODE_DESTINATION_IN)?;
            let whole = join(&calm.GetOutput()?, &edge.GetOutput()?, D2D1_COMPOSITE_MODE_SOURCE_OVER)?;
            let vivid = c.CreateEffect(&CLSID_D2D1ColorMatrix)?;
            vivid.SetInput(0, &whole.GetOutput()?, true);
            let grey = [0.299, 0.587, 0.114];
            let mut matrix = [0f32; 20];
            for (from, part) in grey.iter().enumerate() {
                for to in 0..3 {
                    matrix[from * 4 + to] = part * (1. - lens::VIVID) + if from == to { lens::VIVID } else { 0. };
                }
            }
            matrix[15] = 1.;
            set(&vivid, D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, &bytes(&matrix))?;
            set(&vivid, D2D1_COLORMATRIX_PROP_CLAMP_OUTPUT.0 as u32, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_ne_bytes())?;
            // How bright it is behind, as how see-through the smoke is: the brighter, the thicker, for our words to read.
            let mut bright = [0f32; 20];
            (bright[3], bright[7], bright[11]) = (0.2126, 0.7152, 0.0722);
            let mut colour = [0f32; 20];
            colour[15] = 1.;
            (colour[16], colour[17], colour[18]) = (smoke[2], smoke[1], smoke[0]);
            let recolour = |from: &ID2D1Image, by: &[f32; 20]| -> Result<ID2D1Effect> {
                let e = c.CreateEffect(&CLSID_D2D1ColorMatrix)?;
                e.SetInput(0, from, true);
                set(&e, D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, &bytes(by))?;
                set(&e, D2D1_COLORMATRIX_PROP_CLAMP_OUTPUT.0 as u32, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_ne_bytes())?;
                Ok(e)
            };
            let bright = recolour(&blur.GetOutput()?, &bright)?;
            let thick = c.CreateEffect(&CLSID_D2D1TableTransfer)?;
            thick.SetInput(0, &bright.GetOutput()?, true);
            set(&thick, D2D1_TABLETRANSFER_PROP_ALPHA_TABLE.0 as u32, D2D1_PROPERTY_TYPE_BLOB, &bytes(&lens::veils(tints)[..256]))?;
            let veil = recolour(&thick.GetOutput()?, &colour)?;
            let smoked = join(&vivid.GetOutput()?, &veil.GetOutput()?, D2D1_COMPOSITE_MODE_SOURCE_OVER)?;
            let shape = self.factory.CreatePathGeometry()?;
            let sink = shape.Open()?;
            let points: Vec<Dot> = self::round(fw, fh, round).into_iter().map(|p| dot(p.0 + fw / 2., p.1 + fh / 2.)).collect();
            sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&points[1..]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(Pane { key, behind, seen: smoked.GetOutput()?, over, shape: shape.cast()?, _keep: vec![blur, clear, sharp, calm, edge, whole, vivid, bright, thick, veil, smoked] })
        }
    }
}
