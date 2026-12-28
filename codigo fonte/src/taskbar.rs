//! Modo integrado à barra de tarefas do Windows 11.
//!
//! O Windows não oferece API para isto. O overlay entra como janela filha da
//! barra, e a janela interna que desenha os ícones ("ponte") anda o que for
//! preciso para os dois ficarem lado a lado: a própria barra reorganiza os
//! botões. Nada é injetado no Explorer, e devolver a largura original desfaz
//! tudo.

use crate::app::now_ms;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("CryptoOverlay.Bar");
/// Tempo para a barra terminar de se arrumar depois de empurrada.
const SETTLE_MS: u64 = 220;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// No canto. Os ícones da barra ficam onde o Windows os põe.
    Left,
    /// Encostado no Iniciar.
    Center,
    /// Depois do relógio.
    Right,
}

// Lidos pelo gancho e pela devolução de emergência, fora do estado do programa.
static BRIDGE: AtomicIsize = AtomicIsize::new(0);
static START: AtomicIsize = AtomicIsize::new(0);
static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static TIMER: AtomicIsize = AtomicIsize::new(0);

pub struct Dock {
    pub hwnd: HWND,
    bar: HWND,
    bridge: HWND,
    /// Janela invisível que a barra mantém na posição do botão Iniciar.
    start: Option<HWND>,
    hook: Option<HWINEVENTHOOK>,
    pub side: Side,
    /// Largura ocupada, em pixels.
    pub width: i32,
    x: i32,
    /// Largura da janela: maior que a dos preços quando sobra barra à esquerda.
    pub span: i32,
    fit: Fit,
    /// Largura guardada para o botão de Widgets, se ele estiver ligado.
    widgets: i32,
    /// Até quando esperar a barra terminar de se arrumar.
    busy: u64,
    /// Cores da barra junto à divisa, de cima para baixo.
    pub ground: Vec<u32>,
    pub hot: bool,
    /// Quando entrou na barra.
    pub since: u64,
    burst: (u64, u32),
}

fn find() -> Option<(HWND, HWND)> {
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let class = w!("Windows.UI.Composition.DesktopWindowContentBridge");
        let bridge = FindWindowExW(Some(bar), None, class, None).ok()?;
        Some((bar, bridge))
    }
}

fn client(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(h, &mut r) };
    (r.right, r.bottom)
}

/// Retângulo de uma filha nas coordenadas da barra: (x, y, largura, altura).
fn inside(bar: HWND, child: HWND) -> (i32, i32, i32, i32) {
    let mut r = RECT::default();
    let mut p = [POINT::default(); 1];
    unsafe {
        let _ = GetWindowRect(child, &mut r);
        MapWindowPoints(None, Some(bar), &mut p);
    }
    (r.left + p[0].x, r.top + p[0].y, r.right - r.left, r.bottom - r.top)
}

/// Assíncrono: um Explorer travado não pode travar o overlay junto.
fn put(h: HWND, x: i32, w: i32, height: i32, extra: SET_WINDOW_POS_FLAGS) {
    let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS | extra;
    let _ = unsafe { SetWindowPos(h, None, x, 0, w, height, flags) };
}

/// Quanto a ponte recua da borda esquerda. Só recua se faltar espaço: mover o
/// Iniciar sem precisar incomoda mais do que deixar barra vazia.
///
/// O Iniciar não anda por igual: a caixa de pesquisa vira ícone quando falta
/// largura, e os ícones param ao encostar na bandeja. Recuar a largura toda dos
/// preços sempre serve.
#[derive(Default, Clone, Copy, Debug)]
struct Fit {
    inset: i32,
    moved: bool,
    // Largura e posição do Iniciar no último encaixe aceito.
    mine: i32,
    start: i32,
}

impl Fit {
    /// Recebe onde o Iniciar está; devolve se o recuo mudou.
    fn step(&mut self, start: i32, mine: i32, widgets: i32) -> bool {
        // Os Widgets ficam na ponta: só com lugar para eles também.
        let room = start - mine - if self.inset == 0 { widgets } else { 0 };
        let aligned = start - self.inset <= 8; // ícones à esquerda, ou barra lotada
        let loosened = !self.moved && (mine < self.mine - 8 || start > self.start + 40);
        // Centralizados, cada pixel de recuo empurra os ícones meio pixel.
        let guess = (self.inset - 2 * room).clamp(0, mine);
        let next = if aligned {
            mine
        } else if room < -2 {
            if self.moved || widgets > 0 { mine } else { guess }
        } else if loosened && self.inset > 0 {
            if widgets > 0 { 0 } else { guess }
        } else {
            self.inset
        };
        let changed = next != self.inset;
        if changed {
            (self.inset, self.moved) = (next, true);
        } else if std::mem::take(&mut self.moved) {
            (self.mine, self.start) = (mine, start);
        } else {
            (self.mine, self.start) = (self.mine.max(mine), self.start.min(start));
        }
        changed
    }
}

/// Largura a guardar para o botão de Widgets na barra de altura `h`.
fn widgets_room(h: i32) -> i32 {
    let (mut v, mut len) = (1u32, 4u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let to = Some(&mut v as *mut _ as *mut _);
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("TaskbarDa"), RRF_RT_REG_DWORD, None, to, Some(&mut len)) };
    if v != 0 { h * 4 } else { 0 }
}

/// Largura nova. Cresce quando falta espaço, mas só encolhe se sobrar muito:
/// senão os ícones da barra andariam a cada mudança de preço.
pub fn settle(now: i32, need: i32, slack: i32, fresh: bool) -> i32 {
    if fresh || need > now || need < now - slack { need } else { now }
}

/// Conserta o que uma cópia encerrada à força tenha deixado para trás. Havendo
/// outra encaixada, o espaço é dela.
pub fn repair() {
    let taken = find().is_some_and(|(bar, _)| unsafe { FindWindowExW(Some(bar), None, CLASS, None) }.is_ok());
    if !taken {
        restore();
    }
}

/// Devolve a largura inteira à barra.
pub fn restore() {
    if let Some((bar, bridge)) = find() {
        let (w, h) = client(bar);
        if w > h && inside(bar, bridge) != (0, 0, w, h) {
            put(bridge, 0, w, h, SWP_NOZORDER);
        }
    }
}

impl Dock {
    /// `notify` recebe o temporizador `timer` quando a barra muda de forma.
    pub fn attach(side: Side, notify: HWND, timer: usize, proc: WNDPROC) -> Option<Self> {
        let (bar, bridge) = find()?;
        let (w, h) = client(bar);
        if w < h * 4 {
            return None; // barra em pé: não há largura para os preços
        }
        let hwnd = unsafe { create(bar, h, proc) }.ok()?;
        let start = unsafe { FindWindowExW(Some(bar), None, w!("Start"), None) }.ok();
        let settled = inside(bar, bridge) == (0, 0, w, h);
        let hook = unsafe {
            BRIDGE.store(bridge.0 as isize, Relaxed);
            START.store(start.map_or(0, |s| s.0 as isize), Relaxed);
            NOTIFY.store(notify.0 as isize, Relaxed);
            TIMER.store(timer as isize, Relaxed);
            // Restrito à linha de execução da barra: o mouse não dispara nada.
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(bridge, Some(&mut pid));
            let event = EVENT_OBJECT_LOCATIONCHANGE;
            SetWinEventHook(event, event, None, Some(moved), pid, tid, WINEVENT_OUTOFCONTEXT)
        };
        let hook = (!hook.0.is_null()).then_some(hook);
        Some(Self {
            hwnd,
            bar,
            bridge,
            start,
            hook,
            side,
            width: 0,
            x: 0,
            span: 0,
            fit: Fit::default(),
            widgets: widgets_room(h),
            busy: if settled { 0 } else { now_ms() + SETTLE_MS },
            ground: vec![],
            hot: false,
            since: now_ms(),
            burst: (0, 0),
        })
    }

    /// Largura e altura da barra em pixels, e a escala dela.
    pub fn metrics(&self) -> (i32, i32, f32) {
        let (w, h) = client(self.bar);
        (w, h, unsafe { GetDpiForWindow(self.bar) }.max(96) as f32 / 96.0)
    }

    /// O overlay está sobre um trecho vazio da barra, que aparece por trás.
    pub fn over_bar(&self) -> bool {
        self.fit.inset == 0
    }

    /// Sem mouse: cliques e dicas passam direto para a barra.
    pub fn ghost(&self, on: bool) {
        unsafe {
            let _ = EnableWindow(self.hwnd, !on);
            let old = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            let new = if on { old | bit } else { old & !bit };
            if new != old {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new);
            }
        }
    }

    /// Decide o encaixe a partir de onde os ícones estão agora.
    pub fn plan(&mut self) {
        if self.side == Side::Right {
            self.fit.inset = self.width;
            (self.x, self.span) = (client(self.bar).0 - self.width, self.width);
            return;
        }
        let now = now_ms();
        if now >= self.busy {
            // A barra guarda o Iniciar em coordenadas da ponte.
            let start = self.start.map_or(0, |s| inside(self.bar, s).0) + self.fit.inset;
            let changed = self.fit.step(start, self.width, self.widgets);
            if changed {
                self.busy = now + SETTLE_MS;
            }
            (self.x, self.span) = if changed || self.widgets > 0 && self.fit.inset != 0 {
                (0, self.width)
            } else if self.fit.inset == 0 {
                let x = if self.side == Side::Left { self.widgets } else { start - self.width };
                (x.max(0), self.width)
            } else {
                // A janela vai até o Iniciar; os preços se espalham na sobra.
                (0, start.max(self.width))
            };
        }
        self.span = self.span.max(self.width);
        if now < self.busy {
            let (notify, timer) = (NOTIFY.load(Relaxed), TIMER.load(Relaxed));
            unsafe { SetTimer(Some(HWND(notify as *mut _)), timer as usize, SETTLE_MS as u32 + 20, None) };
        }
    }

    /// Leva as janelas ao lugar planejado. Devolve se precisou mexer na barra.
    pub fn place(&self) -> bool {
        let (w, h) = client(self.bar);
        let inset = self.fit.inset;
        let from = if self.side == Side::Right { 0 } else { inset };
        let off = inside(self.bar, self.bridge) != (from, 0, w - inset, h);
        if off {
            put(self.bridge, from, w - inset, h, SWP_NOZORDER);
        }
        let shown = unsafe { IsWindowVisible(self.hwnd) }.as_bool();
        if !shown || inside(self.bar, self.hwnd) != (self.x, 0, self.span, h) {
            put(self.hwnd, self.x, self.span, h, SWP_SHOWWINDOW);
        }
        off
    }

    /// Refaz o encaixe se a barra o desfez. Falso: é preciso entrar de novo.
    pub fn check(&mut self) -> bool {
        let alive = |h| unsafe { IsWindow(Some(h)) }.as_bool();
        let (w, h) = client(self.bar);
        if !alive(self.hwnd) || !alive(self.bridge) || w < h * 4 {
            return false;
        }
        // Se a barra insistir em outra forma, não entra em cabo de guerra.
        let now = now_ms();
        if now - self.burst.0 > 10_000 {
            self.burst = (now, 0);
        }
        self.widgets = widgets_room(h); // o botão pode ter sido ligado agora
        if self.width > 0 && self.burst.1 < 12 {
            self.plan();
            if self.place() {
                self.burst.1 += 1;
            }
        }
        true
    }

    /// Onde os preços estão na tela.
    pub fn rect(&self) -> RECT {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.hwnd, &mut r) };
        if self.side == Side::Center {
            r.left = r.left.max(r.right - self.width);
        }
        r
    }

    /// Lê as cores de uma coluna da barra, rente ao overlay, para o fundo dele
    /// continuar o dela. Coberta por outra janela, mantém as atuais.
    pub fn sample(&mut self) {
        if now_ms() < self.busy {
            return; // ícones a caminho: a coluna pode pegar um deles
        }
        let (w, h) = client(self.bar);
        let left = self.side != Side::Right && !self.over_bar();
        let x = if left || self.x < 2 { self.x + self.span + 1 } else { self.x - 2 };
        let mut p = [POINT { x: x.clamp(0, w - 1), y: 0 }];
        unsafe {
            MapWindowPoints(Some(self.bar), None, &mut p);
            let p = p[0];
            let free = [2, h / 2, h - 2].iter().all(|dy| {
                GetAncestor(WindowFromPoint(POINT { x: p.x, y: p.y + dy }), GA_ROOT) == self.bar
            });
            if h <= 0 || !free {
                return;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 1,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) else { return };
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bmp.into());
            if BitBlt(dc, 0, 0, 1, h, Some(screen), p.x, p.y, SRCCOPY).is_ok() {
                let px = std::slice::from_raw_parts(bits as *const u32, h as usize);
                self.ground = px.iter().map(|c| c & 0xFF_FFFF).collect();
            }
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            let _ = DeleteObject(bmp.into());
        }
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        BRIDGE.store(0, Relaxed);
        unsafe {
            if let Some(h) = self.hook.take() {
                let _ = UnhookWinEvent(h);
            }
            let _ = DestroyWindow(self.hwnd);
        }
        restore();
    }
}

unsafe fn create(bar: HWND, h: i32, proc: WNDPROC) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: proc,
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class); // repetir o registro falha sem consequência
        CreateWindowExW(WS_EX_LAYERED, CLASS, None, WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 1, h, Some(bar), None, Some(inst), None)
    }
}

unsafe extern "system" fn moved(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    let h = hwnd.0 as isize;
    if h != 0 && (h == BRIDGE.load(Relaxed) || h == START.load(Relaxed)) {
        let notify = HWND(NOTIFY.load(Relaxed) as *mut _);
        unsafe { SetTimer(Some(notify), TIMER.load(Relaxed) as usize, 40, None) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Imita a barra de 1920: ícones no centro da ponte sem invadir a bandeja, e
    /// a caixa de pesquisa (222 a mais) só quando cabe com folga.
    fn start_of(inset: i32, icons: i32, search: bool) -> i32 {
        const TRAY: i32 = 1380;
        let at = |icons: i32| (inset + (1920 - inset) / 2 - icons / 2).min(TRAY - icons);
        if search && at(icons + 222) >= inset + 60 { at(icons + 222) } else { at(icons).max(inset) }
    }

    /// Repete o encaixe até parar; devolve quantas vezes a barra foi mexida.
    fn run(f: &mut Fit, icons: i32, search: bool, mine: i32, widgets: i32) -> u32 {
        for moves in 0..6 {
            if !f.step(start_of(f.inset, icons, search), mine, widgets) {
                return moves;
            }
        }
        panic!("vai e volta: ícones {icons}, pesquisa {search}, preços {mine}: {f:?}");
    }

    #[test]
    fn at_most_two_pushes_and_never_over_the_icons() {
        for search in [false, true] {
            for icons in (110..1300).step_by(27) {
                for mine in (120..806).step_by(23) {
                    for widgets in [0, 240] {
                        let mut f = Fit::default();
                        let moves = run(&mut f, icons, search, mine, widgets);
                        let covered = |f: &Fit, icons, mine| mine - start_of(f.inset, icons, search);
                        assert!(moves <= 2, "{moves} empurrões: {icons} {search} {mine}");
                        assert!(covered(&f, icons, mine) <= 2, "cobre: {icons} {search} {mine} {f:?}");
                        // Programas abrindo e fechando, moedas saindo e voltando.
                        for (icons, mine) in [(icons + 55, mine), (icons - 55, mine), (icons, 120), (icons, mine)] {
                            assert!(run(&mut f, icons, search, mine, widgets) <= 2);
                            assert!(covered(&f, icons, mine) <= 2, "cobre depois: {icons} {search} {mine} {f:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn free_space_is_used_before_pushing() {
        let mut f = Fit::default();
        assert_eq!((run(&mut f, 551, false, 584, 0), f.inset), (0, 0)); // a barra do relato
        assert_eq!((run(&mut f, 551, false, 700, 0), f.inset), (1, 30));
        assert_eq!((run(&mut f, 551, false, 500, 0), f.inset), (1, 0));
        // Ícones alinhados à esquerda: o canto é o único lugar.
        let mut f = Fit::default();
        assert!(f.step(0, 500, 0) && !f.step(500, 500, 0));
        assert_eq!(f.inset, 500);
    }

    #[test]
    fn width_only_moves_when_it_matters() {
        assert_eq!(settle(400, 410, 40, false), 410);
        assert_eq!(settle(400, 380, 40, false), 400);
        assert_eq!(settle(400, 340, 40, false), 340);
        assert_eq!(settle(400, 380, 40, true), 380);
    }
}
