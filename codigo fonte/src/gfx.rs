//! Direct2D por software sobre um bitmap em memória. Não acorda a placa de
//! vídeo nem carrega o driver dela, e parado não custa nada.

use std::cell::RefCell;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows_numerics::Vector2;

pub const REGULAR: i32 = 400;
pub const SEMIBOLD: i32 = 600;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn mid(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, d: f32) -> Self {
        Self::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

pub fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let c = |s: u32| (rgb >> s & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a }
}

pub struct Gfx {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    family: HSTRING,
    round: ID2D1StrokeStyle,
    formats: RefCell<Vec<((u32, i32), IDWriteTextFormat)>>,
}

pub struct Text {
    layout: IDWriteTextLayout,
    pub w: f32,
    pub h: f32,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            dw.GetSystemFontCollection(&mut fonts, false)?;
            let has = |name: PCWSTR| {
                let (mut i, mut ok) = (0, Default::default());
                fonts.as_ref().is_some_and(|f| {
                    f.FindFamilyName(name, &mut i, &mut ok).is_ok() && ok.as_bool()
                })
            };
            let modern = w!("Segoe UI Variable Text");
            let family = if has(modern) { modern } else { w!("Segoe UI") };
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Self { d2d, dw, family: family.to_hstring(), round, formats: RefCell::default() })
        }
    }

    fn format(&self, size: f32, weight: i32) -> Result<IDWriteTextFormat> {
        let key = ((size * 8.0) as u32, weight);
        if let Some((_, f)) = self.formats.borrow().iter().find(|(k, _)| *k == key) {
            return Ok(f.clone());
        }
        let f = unsafe {
            let f = self.dw.CreateTextFormat(
                &self.family,
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("pt-BR"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&trim, &sign)?;
            f
        };
        self.formats.borrow_mut().push((key, f.clone()));
        Ok(f)
    }

    /// Texto de uma linha; o que passar de `max` termina em reticências.
    pub fn text(&self, s: &str, size: f32, weight: i32, max: f32) -> Result<Text> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let layout = self.dw.CreateTextLayout(&wide, &self.format(size, weight)?, max.max(1.0), 200.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            Ok(Text { layout, w: m.width.min(max), h: m.height })
        }
    }
}

pub struct Canvas {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    #[cfg_attr(not(feature = "foto"), allow(dead_code))]
    pub bits: *mut u8,
    /// Tamanho em pixels.
    pub w: i32,
    pub h: i32,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Canvas {
    /// `scale` converte as medidas lógicas do desenho em pixels.
    pub fn new(gfx: &Gfx, w: i32, h: i32, scale: f32, opaque: bool) -> Result<Self> {
        unsafe {
            let alpha = if opaque { D2D1_ALPHA_MODE_IGNORE } else { D2D1_ALPHA_MODE_PREMULTIPLIED };
            let rt = gfx.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: alpha },
                dpiX: 96.0 * scale,
                dpiY: 96.0 * scale,
                ..Default::default()
            })?;
            let brush = rt.CreateSolidColorBrush(&color(0, 1.0), None)?;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bmp.into());
            Ok(Self { dc, bmp, old, bits: bits as *mut u8, w, h, rt, brush })
        }
    }

    pub fn begin(&self, clear: D2D1_COLOR_F) -> Result<()> {
        unsafe {
            self.rt.BindDC(self.dc, &RECT { left: 0, top: 0, right: self.w, bottom: self.h })?;
            self.rt.BeginDraw();
            self.rt.Clear(Some(&clear));
        }
        Ok(())
    }

    pub fn end(&self) -> Result<()> {
        unsafe { self.rt.EndDraw(None, None) }
    }

    fn paint(&self, c: D2D1_COLOR_F) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&c);
        }
        &self.brush
    }

    pub fn fill(&self, r: Rect, radius: f32, c: D2D1_COLOR_F) {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe {
            self.rt.FillRoundedRectangle(&shape, self.paint(c));
        }
    }

    pub fn stroke(&self, r: Rect, radius: f32, width: f32, c: D2D1_COLOR_F) {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe {
            self.rt.DrawRoundedRectangle(&shape, self.paint(c), width, None);
        }
    }

    fn vertical(&self, y0: f32, y1: f32, a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> Result<ID2D1LinearGradientBrush> {
        self.gradient((0.0, y0), (0.0, y1), a, b)
    }

    fn gradient(&self, from: (f32, f32), to: (f32, f32), a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> Result<ID2D1LinearGradientBrush> {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: a },
                D2D1_GRADIENT_STOP { position: 1.0, color: b },
            ];
            let stops = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { x: from.0, y: from.1 },
                endPoint: Vector2 { x: to.0, y: to.1 },
            };
            self.rt.CreateLinearGradientBrush(&axis, None, &stops)
        }
    }

    pub fn fill_gradient(&self, r: Rect, radius: f32, top: D2D1_COLOR_F, bottom: D2D1_COLOR_F) {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        if let Ok(b) = self.vertical(r.y, r.bottom(), top, bottom) {
            unsafe {
                self.rt.FillRoundedRectangle(&shape, &b);
            }
        }
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: D2D1_COLOR_F, g: &Gfx) {
        let (a, b) = (Vector2 { x: x0, y: y0 }, Vector2 { x: x1, y: y1 });
        unsafe {
            self.rt.DrawLine(a, b, self.paint(c), width, &g.round);
        }
    }

    fn path(&self, g: &Gfx, pts: &[(f32, f32)], closed: bool) -> Result<ID2D1PathGeometry> {
        unsafe {
            let p = g.d2d.CreatePathGeometry()?;
            let sink = p.Open()?;
            let begin = if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW };
            sink.BeginFigure(Vector2 { x: pts[0].0, y: pts[0].1 }, begin);
            for &(x, y) in &pts[1..] {
                sink.AddLine(Vector2 { x, y });
            }
            sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            sink.Close()?;
            Ok(p)
        }
    }

    pub fn polygon(&self, g: &Gfx, pts: &[(f32, f32)], c: D2D1_COLOR_F) {
        if let Ok(p) = self.path(g, pts, true) {
            unsafe {
                self.rt.FillGeometry(&p, self.paint(c), None);
            }
        }
    }

    /// Polígono com degradê do ponto `from` ao ponto `to`.
    pub fn polygon_gradient(&self, g: &Gfx, pts: &[(f32, f32)], from: (f32, f32), to: (f32, f32), a: D2D1_COLOR_F, b: D2D1_COLOR_F) {
        if let (Ok(p), Ok(b)) = (self.path(g, pts, true), self.gradient(from, to, a, b)) {
            unsafe {
                self.rt.FillGeometry(&p, &b, None);
            }
        }
    }

    pub fn polyline(&self, g: &Gfx, pts: &[(f32, f32)], width: f32, c: D2D1_COLOR_F) {
        if let Ok(p) = self.path(g, pts, false) {
            unsafe {
                self.rt.DrawGeometry(&p, self.paint(c), width, &g.round);
            }
        }
    }

    /// Linha com área sombreada que some em direção à base.
    pub fn sparkline(&self, g: &Gfx, pts: &[(f32, f32)], base: f32, rgb: u32, alpha: f32) {
        let top = pts.iter().fold(base, |m, p| m.min(p.1));
        let mut area = pts.to_vec();
        area.push((pts[pts.len() - 1].0, base));
        area.push((pts[0].0, base));
        if let (Ok(p), Ok(b)) = (
            self.path(g, &area, true),
            self.vertical(top, base, color(rgb, 0.30 * alpha), color(rgb, 0.0)),
        ) {
            unsafe {
                self.rt.FillGeometry(&p, &b, None);
            }
        }
        self.polyline(g, pts, 1.4, color(rgb, alpha));
    }

    pub fn text(&self, t: &Text, x: f32, y: f32, c: D2D1_COLOR_F) {
        unsafe {
            let at = Vector2 { x, y };
            self.rt.DrawTextLayout(at, &t.layout, self.paint(c), D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }

    pub fn text_mid(&self, t: &Text, x: f32, mid: f32, c: D2D1_COLOR_F) {
        self.text(t, x, mid - t.h / 2.0, c);
    }

    /// Texto com contorno suave, para continuar legível sem fundo.
    pub fn text_halo(&self, t: &Text, x: f32, mid: f32, c: D2D1_COLOR_F, halo: Option<D2D1_COLOR_F>) {
        if let Some(h) = halo {
            for (dx, dy) in
                [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-0.7, -0.7), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7)]
            {
                self.text_mid(t, x + dx, mid + dy, h);
            }
        }
        self.text_mid(t, x, mid, c);
    }

    pub fn clip(&self, r: Rect) {
        unsafe {
            self.rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    pub fn unclip(&self) {
        unsafe {
            self.rt.PopAxisAlignedClip();
        }
    }
}
