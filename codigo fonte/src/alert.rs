//! Aviso visual do alarme: um cartão no canto da tela, que fica até alguém
//! clicar. Só existe enquanto há algo para avisar.

use crate::app::{blit, with_app, App};
use crate::gfx::{color, Canvas, Gfx, Rect, REGULAR, SEMIBOLD};
use crate::theme::Theme;
use crate::view::draw_coin;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("CryptoOverlay.Alert");
const AMBER: u32 = 0xF5A524;
const MAX_LINES: usize = 4;

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub coin: String,
    pub title: String,
    pub detail: String,
}

pub struct Alert {
    hwnd: HWND,
    pub lines: Vec<Line>,
}

impl Drop for Alert {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Alert {
    pub fn new() -> Result<Self> {
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: inst,
                hCursor: LoadCursorW(None, IDC_HAND)?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&class); // repetir o registro falha sem consequência
            let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(ex, CLASS, w!("Crypto Overlay"), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst), None)?;
            Ok(Self { hwnd, lines: vec![] })
        }
    }

    pub fn push(&mut self, line: Line) {
        self.lines.retain(|l| l.title != line.title);
        self.lines.insert(0, line);
        self.lines.truncate(MAX_LINES);
    }

    /// Canto inferior direito da área livre `work`. Se o overlay (`own`) já
    /// mora ali, o cartão fica acima dele.
    pub fn show(&self, g: &Gfx, theme: &Theme, scale: f32, lit: bool, work: RECT, own: Option<RECT>) {
        let Ok(cv) = render(g, &self.lines, theme, scale, lit) else { return };
        let gap = (14.0 * scale) as i32;
        let (x, mut y) = (work.right - gap - cv.w, work.bottom - gap - cv.h);
        if let Some(o) = own {
            if o.right > x && o.left < x + cv.w && o.bottom > y && o.top < y + cv.h {
                let above = o.top - gap - cv.h;
                y = if above >= work.top { above } else { o.bottom + gap };
            }
        }
        blit(self.hwnd, &cv, Some(POINT { x: x.max(work.left), y }));
        let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
    }
}

pub fn render(g: &Gfx, lines: &[Line], t: &Theme, scale: f32, lit: bool) -> Result<Canvas> {
    const ROW: f32 = 56.0;
    const MAX: f32 = 360.0;
    let texts = lines
        .iter()
        .map(|l| Ok((g.text(&l.title, 14.0, SEMIBOLD, MAX)?, g.text(&l.detail, 12.0, REGULAR, MAX)?)))
        .collect::<Result<Vec<_>>>()?;
    let hint = g.text(crate::lang::t("Click to dismiss", "Haz clic para cerrar", "Clique para dispensar"), 11.0, REGULAR, MAX)?;
    let wide = texts.iter().map(|(a, b)| a.w.max(b.w)).fold(190.0, f32::max);
    let (w, h) = (wide + 66.0 + 34.0, ROW * lines.len() as f32 + 12.0 + 24.0);
    let (pw, ph) = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
    let cv = Canvas::new(g, pw.max(1), ph.max(1), scale, false)?;
    cv.begin(color(0, 0.0))?;
    let r = Rect::new(0.0, 0.0, pw as f32 / scale, ph as f32 / scale);
    cv.fill_gradient(r, 12.0, color(t.bg, 1.0), color(t.bg2, 1.0));
    cv.fill(r, 12.0, color(AMBER, if lit { 0.16 } else { 0.05 }));
    cv.stroke(r.inset(1.0), 11.0, 2.0, color(AMBER, if lit { 1.0 } else { 0.55 }));
    for (i, (l, (title, detail))) in lines.iter().zip(&texts).enumerate() {
        let mid = 8.0 + ROW * (i as f32 + 0.5);
        if i > 0 {
            cv.fill(Rect::new(16.0, mid - ROW / 2.0, r.w - 32.0, 1.0), 0.0, color(t.text, 0.10));
        }
        draw_coin(&cv, g, &l.coin, 16.0, mid, 34.0, 1.0);
        cv.text_mid(title, 62.0, mid - 9.5, color(t.text, 1.0));
        cv.text_mid(detail, 62.0, mid + 10.5, color(t.muted, 1.0));
    }
    cv.text_mid(&hint, 62.0, r.h - 17.0, color(t.muted, 1.0));
    let (cx, cy) = (r.w - 19.0, 19.0);
    for (a, b) in [(-4.0, 4.0), (4.0, -4.0)] {
        cv.line(cx + a, cy - 4.0, cx + b, cy + 4.0, 1.5, color(t.muted, 1.0), g);
    }
    cv.end()?;
    Ok(cv)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP | WM_RBUTTONUP => {
            with_app(App::dismiss_alert);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
