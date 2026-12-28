//! Janela de configurações. Só existe enquanto está aberta: ao fechar, bitmap,
//! lista de moedas e controles são liberados. Cada mudança vale na hora.

use crate::alarm::{Alarm, State, MAX_ALARMS, TONES};
use crate::app::{now_ms, profile_label, windows_uses_light, with_app, App};
use crate::config::{INTERVALS, MAX_COINS, MAX_PROFILES};
use crate::format::{self, Locale};
use crate::gfx::{color, Canvas, Gfx, Rect, REGULAR, SEMIBOLD};
use crate::lang::{t, Lang};
use crate::market::{chain_name, contract, is_token, key, label, long_address, short_address, CatalogItem, Fiat, Token, SOLANA};
use crate::net::Source;
use crate::taskbar::Side;
use crate::theme::{coin, Theme, AUTO};
use crate::view::{draw_coin, draw_logo};
use std::cell::Cell;
use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::{EM_SETCUEBANNER, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("CryptoOverlay.Settings.v3");
const W: f32 = 780.0;
const H: f32 = 652.0;
const SIDE: f32 = 188.0;
const X0: f32 = SIDE + 26.0;
const CW: f32 = W - X0 - 26.0;
/// Altura das linhas com título e explicação.
const LINE: f32 = 54.0;
/// Espera depois da última tecla antes de procurar tokens.
const T_SEARCH: usize = 1;
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("CryptoOverlay");

thread_local! {
    // Pincel, texto e fundo do campo de busca, pedidos pelo Windows a qualquer hora.
    static EDIT_COLORS: Cell<(HBRUSH, COLORREF, COLORREF)> = const { Cell::new((HBRUSH(std::ptr::null_mut()), COLORREF(0), COLORREF(0))) };
    static EDIT_PROC: Cell<isize> = const { Cell::new(0) };
}

const CONTACT: &[(&str, &str)] = &[("Telegram", "@william0607a")];
/// Nome, endereço e moeda, para o logo.
const WALLETS: &[(&str, &str, &str)] = &[
    ("Bitcoin", "bc1qs4r3fpdmahvcm6pxd2r7ctn077ndxzqgn8ntvd", "BTC"),
    ("Ethereum", "0xaB91d332f687D03EA45537A8c0fB0BcfedDf0fB1", "ETH"),
    ("Solana", "CudVniUfVT5xtihXrDAa7wSr8m9wj416aeLTzD4MweKG", "SOL"),
    ("BNB (BEP-20)", "0xaB91d332f687D03EA45537A8c0fB0BcfedDf0fB1", "BNB"),
    ("Tron (TRX)", "TV1YHohhftEayTmh1L63t5kCUqXgWt58K4", "TRX"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Coins,
    Basic,
    Look,
    Behavior,
    Alarm,
    Profiles,
    About,
}

impl Tab {
    fn list(advanced: bool) -> &'static [Tab] {
        if advanced {
            &[Tab::Coins, Tab::Look, Tab::Behavior, Tab::Alarm, Tab::Profiles, Tab::About]
        } else {
            &[Tab::Coins, Tab::Basic, Tab::Alarm, Tab::About]
        }
    }

    /// A aba equivalente no outro modo, quando esta não existe nele.
    fn fit(self, advanced: bool) -> Tab {
        match self {
            t if Tab::list(advanced).contains(&t) => t,
            _ if advanced => Tab::Look,
            _ => Tab::Basic,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tab::Coins => t("Coins", "Monedas", "Moedas"),
            Tab::Basic => t("Settings", "Ajustes", "Ajustes"),
            Tab::Look => t("Appearance", "Apariencia", "Aparência"),
            Tab::Behavior => t("Behavior", "Comportamiento", "Comportamento"),
            Tab::Alarm => t("Alarm", "Alarma", "Alarme"),
            Tab::Profiles => t("Profiles", "Perfiles", "Perfis"),
            Tab::About => t("About and support", "Información y apoyo", "Sobre e apoio"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Slider {
    Opacity,
    Scale,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Switch {
    Icons,
    Chart,
    Change,
    Locked,
    Shadow,
    OnlyTray,
    AutoStart,
    Sound,
    Visual,
}

#[derive(Clone, PartialEq, Debug)]
enum Act {
    Tab(Tab),
    Advanced(bool),
    /// Pede a troca de perfil; `SwitchTo` confirma.
    Profile(String),
    SwitchTo(String),
    Cancel,
    NewProfile,
    Rename(String),
    NameDone,
    Delete(String),
    Fiat(Fiat),
    Up(String),
    Down(String),
    Toggle(String),
    Remove(String),
    Inline(bool),
    Theme(String),
    Slide(Slider),
    Switch(Switch),
    Short(bool),
    Locale(Locale),
    Interval(u32),
    Language(Lang),
    Taskbar(Option<Side>),
    Scroll(usize),
    /// Nome da linha e texto: ETH e BNB têm o mesmo endereço.
    Copy(&'static str, &'static str),
    Retry,
    Search,
    /// Mostra a lista inteira de uma das buscas de token.
    More(usize),
    AlarmCoin(String),
    AlarmAdd,
    AlarmToggle(usize),
    AlarmDelete(usize),
    Tone(usize),
    AlarmTest,
    OpenIni,
    ResetPlace,
}

struct Hit {
    r: Rect,
    act: Act,
}

/// Contrato de um token, para a dica da linha dele.
struct Note {
    r: Rect,
    coin: String,
    extra: Vec<String>,
}

struct Palette {
    bg: u32,
    side: u32,
    card: u32,
    border: u32,
    text: u32,
    muted: u32,
    accent: u32,
    field: u32,
    up: u32,
    down: u32,
    ink: u32,
}

const LIGHT: Palette = Palette {
    bg: 0xF6F7F9, side: 0xECEEF2, card: 0xFFFFFF, border: 0xDFE3EA, text: 0x171A21, muted: 0x5F687A,
    accent: 0x1F6FEB, field: 0xFFFFFF, up: 0x07875A, down: 0xD1293D, ink: 0x000000,
};
const DARK: Palette = Palette {
    bg: 0x1B1D23, side: 0x15171C, card: 0x24272F, border: 0x343843, text: 0xF2F4F8, muted: 0x9DA6B8,
    accent: 0x3B82F6, field: 0x15171C, up: 0x34D399, down: 0xFB7185, ink: 0xFFFFFF,
};

pub struct Settings {
    hwnd: HWND,
    edit: HWND,
    font: HFONT,
    tab: Tab,
    scale: f32,
    canvas: Option<Canvas>,
    hits: Vec<Hit>,
    hot: Option<Act>,
    focus: Option<Act>,
    show_focus: bool,
    drag: Option<Act>,
    grab: f32,
    scroll: [f32; 2],
    scroll_max: [f32; 2],
    lists: [Rect; 2],
    query: String,
    /// Linha e perfil que está recebendo nome no campo de texto.
    naming: Option<(usize, String)>,
    draft: String,
    /// Troca ou exclusão de perfil à espera do segundo clique.
    confirm: Option<Act>,
    /// Moeda e valor do alarme que está sendo criado.
    alarm_coin: Option<String>,
    price: String,
    copied: Option<&'static str>,
    auto_start: bool,
    first_match: Option<String>,
    /// Buscas de token com a lista inteira à mostra.
    more: [bool; 2],
    /// Linhas de token na tela e o que a dica de cada uma diz.
    notes: Vec<Note>,
    mouse: Option<(f32, f32)>,
    light: bool,
}

impl Drop for Settings {
    fn drop(&mut self) {
        let (brush, ..) = EDIT_COLORS.replace(Default::default());
        unsafe {
            let _ = DeleteObject(self.font.into());
            let _ = DeleteObject(brush.into());
        }
    }
}

fn bgr(c: u32) -> COLORREF {
    COLORREF((c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF)
}

pub fn open(app: &mut App, tab: Tab) {
    let tab = tab.fit(app.cfg.advanced);
    if let Some(s) = &mut app.settings {
        s.set_tab(tab);
        unsafe {
            let _ = ShowWindow(s.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(s.hwnd);
        }
        return;
    }
    match create(tab) {
        Ok(s) => {
            app.settings_opened();
            let hwnd = s.hwnd;
            app.settings = Some(Box::new(s));
            app.request_catalog();
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
        }
        Err(e) => app.last_error = format!("{}: {}", t("settings", "ajustes", "configurações"), e.message()),
    }
}

fn create(tab: Tab) -> Result<Settings> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let icon = LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class); // repetir o registro falha sem consequência

        // Abre no monitor do cursor, que é onde a pessoa acabou de clicar.
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let (mut dpi, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        // Tela pequena com escala alta: encolhe para caber inteira.
        let fit = ((work.right - work.left) as f32 / (W + 20.0)).min((work.bottom - work.top) as f32 / (H + 44.0));
        let scale = (dpi as f32 / 96.0).min(fit);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: (W * scale) as i32, bottom: (H * scale) as i32 };
        let _ = AdjustWindowRectExForDpi(&mut r, style, false, WS_EX_APPWINDOW, dpi);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASS,
            w!("Crypto Overlay"),
            style,
            work.left + (work.right - work.left - w) / 2,
            work.top + (work.bottom - work.top - h) / 2,
            w,
            h,
            None,
            None,
            Some(inst),
            None,
        )?;
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            None,
            WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            10,
            10,
            Some(hwnd),
            None,
            Some(inst),
            None,
        )?;
        let height = -(14.0 * scale).round() as i32;
        let font = CreateFontW(
            height, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
        );
        SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
        EDIT_PROC.set(SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize));

        let mut s = Settings {
            hwnd,
            edit,
            font,
            tab,
            scale,
            canvas: None,
            hits: vec![],
            hot: None,
            focus: None,
            show_focus: false,
            drag: None,
            grab: 0.0,
            scroll: [0.0; 2],
            scroll_max: [0.0; 2],
            lists: [Rect::default(); 2],
            query: String::new(),
            naming: None,
            draft: String::new(),
            confirm: None,
            alarm_coin: None,
            price: String::new(),
            copied: None,
            auto_start: auto_start(),
            first_match: None,
            more: [false; 2],
            notes: vec![],
            mouse: None,
            light: true,
        };
        s.apply_system_theme();
        s.apply_language();
        s.set_tab(tab);
        Ok(s)
    }
}

impl Settings {
    pub fn invalidate(&self) {
        let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
    }

    fn palette(&self) -> &'static Palette {
        if self.light { &LIGHT } else { &DARK }
    }

    fn apply_system_theme(&mut self) {
        self.light = windows_uses_light();
        let p = self.palette();
        let dark = BOOL::from(!self.light);
        unsafe {
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
            let brush = CreateSolidBrush(bgr(p.field));
            let (old, ..) = EDIT_COLORS.replace((brush, bgr(p.text), bgr(p.field)));
            let _ = DeleteObject(old.into());
            let _ = InvalidateRect(Some(self.edit), None, true);
        }
        self.invalidate();
    }

    /// Os textos desenhados mudam sozinhos; estes dois pertencem ao Windows.
    pub fn apply_language(&self) {
        let title = t("Crypto Overlay: settings", "Crypto Overlay: ajustes", "Crypto Overlay: configurações");
        let cue = HSTRING::from(match self.field() {
            Some(Field::Name(_)) => t("Profile name", "Nombre del perfil", "Nome do perfil"),
            Some(Field::Price) => t("Value", "Valor", "Valor"),
            _ => t("Name, code or contract (CA)", "Nombre, código o contrato (CA)", "Nome, código ou contrato (CA)"),
        });
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &HSTRING::from(title));
            SendMessageW(self.edit, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cue.as_ptr() as isize)));
        }
        self.invalidate();
    }

    fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.copied = None;
        self.confirm = None;
        self.hot = None;
        self.naming = None;
        self.scroll = [0.0; 2];
        self.place_edit();
    }

    pub fn mode_changed(&mut self, advanced: bool) {
        self.set_tab(self.tab.fit(advanced));
    }

    /// O que o campo de texto está recebendo.
    fn field(&self) -> Option<Field> {
        match (&self.naming, self.tab) {
            (Some((i, _)), _) => Some(Field::Name(*i)),
            (None, Tab::Alarm) => Some(Field::Price),
            (None, Tab::Coins) => Some(Field::Search),
            _ => None,
        }
    }

    /// O mesmo campo serve à busca, ao nome do perfil e ao valor do alarme. O
    /// aviso de mudança que a troca de texto provoca chega com o estado em uso e
    /// é descartado.
    fn place_edit(&mut self) {
        let px = |v: f32| (v * self.scale).round() as i32;
        let field = self.field();
        let (f, pad, text, limit) = match field {
            Some(Field::Name(i)) => (name_box(i), 11.0, &self.draft, 24),
            Some(Field::Price) => (price_box(), 11.0, &self.price, 24),
            _ => (search_box(), 32.0, &self.query, 140),
        };
        let shown = field.is_some();
        unsafe {
            SendMessageW(self.edit, 0x00C5 /* EM_LIMITTEXT */, Some(WPARAM(limit)), Some(LPARAM(0)));
            let _ = SetWindowTextW(self.edit, &HSTRING::from(text));
            let _ = SetWindowPos(
                self.edit,
                None,
                px(f.x + pad),
                px(f.y + 8.0),
                px(f.w - pad - 10.0),
                px(20.0),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.edit, if shown { SW_SHOWNA } else { SW_HIDE });
            if self.naming.is_some() {
                let _ = SetFocus(Some(self.edit));
                SendMessageW(self.edit, 0x00B1 /* EM_SETSEL */, Some(WPARAM(0)), Some(LPARAM(-1)));
            } else if !shown && GetFocus() == self.edit {
                let _ = SetFocus(Some(self.hwnd));
            }
        }
        self.apply_language();
    }

    /// Linha de token sob o mouse.
    fn note_at(&self) -> Option<usize> {
        let (x, y) = self.mouse?;
        self.notes.iter().position(|n| n.r.has(x, y))
    }

    fn hit(&self, x: f32, y: f32) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.r.has(x, y))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Name(usize),
    Price,
    Search,
}

fn price_box() -> Rect {
    Rect::new(X0 + 84.0, 84.0 + 48.0 + 8.0, 150.0, 36.0)
}

fn search_box() -> Rect {
    Rect::new(X0 + 236.0, 142.0, CW - 236.0, 36.0)
}

// ---------- desenho ----------

/// Desenha e, no mesmo passo, registra as áreas clicáveis.
struct Ui<'a> {
    cv: &'a Canvas,
    g: &'a Gfx,
    p: &'static Palette,
    s: &'a mut Settings,
    clip: Option<Rect>,
}

impl Ui<'_> {
    fn c(&self, rgb: u32) -> D2D1_COLOR_F {
        color(rgb, 1.0)
    }

    fn put(&self, s: &str, size: f32, weight: i32, x: f32, mid: f32, max: f32, rgb: u32) -> f32 {
        match self.g.text(s, size, weight, max) {
            Ok(t) => {
                self.cv.text_mid(&t, x, mid, self.c(rgb));
                t.w
            }
            Err(_) => 0.0,
        }
    }

    fn put_right(&self, s: &str, size: f32, weight: i32, right: f32, mid: f32, rgb: u32) -> f32 {
        match self.g.text(s, size, weight, 400.0) {
            Ok(t) => {
                self.cv.text_mid(&t, right - t.w, mid, self.c(rgb));
                t.w
            }
            Err(_) => 0.0,
        }
    }

    fn put_center(&self, s: &str, size: f32, weight: i32, r: Rect, rgb: u32) {
        if let Ok(t) = self.g.text(s, size, weight, r.w) {
            self.cv.text_mid(&t, r.x + (r.w - t.w) / 2.0, r.mid(), self.c(rgb));
        }
    }

    /// Registra a área; devolve se o mouse está nela.
    fn area(&mut self, r: Rect, act: Act) -> bool {
        let mut seen = r;
        if let Some(c) = self.clip {
            let (y0, y1) = (r.y.max(c.y), r.bottom().min(c.bottom()));
            if y1 - y0 < 2.0 {
                return false;
            }
            (seen.y, seen.h) = (y0, y1 - y0);
        }
        let hot = self.s.hot.as_ref() == Some(&act);
        if self.s.show_focus && self.s.focus.as_ref() == Some(&act) {
            self.cv.stroke(r.inset(-2.0), 9.0, 2.0, self.c(self.p.accent));
        }
        self.s.hits.push(Hit { r: seen, act });
        hot
    }

    /// Registra a linha de um token, que mostra o contrato sob o mouse.
    fn note(&mut self, r: Rect, coin: &str, extra: Vec<String>) {
        let c = self.clip.unwrap_or(r);
        let (y0, y1) = (r.y.max(c.y), r.bottom().min(c.bottom()));
        self.s.notes.push(Note { r: Rect::new(r.x, y0, r.w, y1 - y0), coin: coin.to_owned(), extra });
    }

    fn hover(&self, r: Rect, radius: f32) {
        self.cv.fill(r, radius, color(self.p.ink, 0.055));
    }

    fn card(&self, r: Rect) {
        self.cv.fill(r, 10.0, self.c(self.p.card));
        self.cv.stroke(r.inset(0.5), 9.5, 1.0, self.c(self.p.border));
    }

    fn rule(&self, r: Rect, y: f32) {
        self.cv.fill(Rect::new(r.x + 1.0, y, r.w - 2.0, 1.0), 0.0, self.c(self.p.border));
    }

    fn title(&self, title: &str, sub: &str) {
        self.put(title, 21.0, SEMIBOLD, X0, 36.0, CW, self.p.text);
        self.put(sub, 13.0, REGULAR, X0, 62.0, CW, self.p.muted);
    }

    fn segments(&mut self, right: f32, mid: f32, items: &[(&str, Act, bool)]) {
        let widths: Vec<f32> =
            items.iter().map(|i| self.g.text(i.0, 12.5, SEMIBOLD, 200.0).map_or(60.0, |t| t.w) + 26.0).collect();
        self.segments_at(right - widths.iter().sum::<f32>() - 6.0, mid, &widths, items);
    }

    fn segments_at(&mut self, x: f32, mid: f32, widths: &[f32], items: &[(&str, Act, bool)]) {
        let track = Rect::new(x, mid - 16.0, widths.iter().sum::<f32>() + 6.0, 32.0);
        self.cv.fill(track, 8.0, color(self.p.ink, 0.065));
        let mut x = track.x + 3.0;
        for ((label, act, on), &w) in items.iter().zip(widths) {
            let r = Rect::new(x, track.y + 3.0, w, 26.0);
            let hot = self.area(r, act.clone());
            if *on {
                self.cv.fill(r, 6.0, self.c(self.p.accent));
            } else if hot {
                self.hover(r, 6.0);
            }
            let rgb = if *on { 0xFFFFFF } else { self.p.text };
            self.put_center(label, 12.5, if *on { SEMIBOLD } else { REGULAR }, r, rgb);
            x += w;
        }
    }

    fn switch(&mut self, row: Rect, label: &str, sub: &str, on: bool, which: Switch, enabled: bool) {
        let hot = enabled && self.area(row, Act::Switch(which));
        if hot {
            self.hover(row.inset(1.0), 9.0);
        }
        let x = row.x + 16.0;
        if sub.is_empty() {
            self.put(label, 13.5, REGULAR, x, row.mid(), row.w - 90.0, self.p.text);
        } else {
            let rgb = if enabled { self.p.text } else { self.p.muted };
            self.put(label, 13.5, REGULAR, x, row.mid() - 9.0, row.w - 90.0, rgb);
            self.put(sub, 12.0, REGULAR, x, row.mid() + 10.0, row.w - 90.0, self.p.muted);
        }
        self.toggle(row.right() - 16.0, row.mid(), on, if enabled { 1.0 } else { 0.35 });
    }

    fn toggle(&self, right: f32, mid: f32, on: bool, strength: f32) {
        let track = Rect::new(right - 40.0, mid - 11.0, 40.0, 22.0);
        if on {
            self.cv.fill(track, 11.0, color(self.p.accent, strength));
        } else {
            self.cv.stroke(track.inset(0.75), 10.25, 1.5, color(self.p.muted, strength));
        }
        let knob = if on { track.right() - 18.0 } else { track.x + 5.0 };
        let d = if on { 14.0 } else { 12.0 };
        let rgb = if on { 0xFFFFFF } else { self.p.muted };
        self.cv.fill(Rect::new(knob, track.mid() - d / 2.0, d, d), d / 2.0, color(rgb, strength));
    }

    /// Botão cheio, para a ação que confirma.
    fn strong_button(&mut self, right: f32, mid: f32, label: &str, act: Act, rgb: u32) -> f32 {
        let w = self.g.text(label, 12.5, SEMIBOLD, 300.0).map_or(80.0, |t| t.w) + 26.0;
        let r = Rect::new(right - w, mid - 16.0, w, 32.0);
        let hot = self.area(r, act);
        self.cv.fill(r, 7.0, self.c(rgb));
        if hot {
            self.cv.fill(r, 7.0, color(0xFFFFFF, 0.14));
        }
        self.put_center(label, 12.5, SEMIBOLD, r, 0xFFFFFF);
        w
    }

    fn text_field(&self, f: Rect, active: bool) {
        self.cv.fill(f, 8.0, self.c(self.p.field));
        self.cv.stroke(f.inset(0.5), 7.5, if active { 1.6 } else { 1.0 }, self.c(if active { self.p.accent } else { self.p.border }));
    }

    /// Bolinha marcada, ou um sinal de mais em volta vazia.
    fn check(&self, b: Rect, on: bool, hot: bool, plus: bool) {
        let (cx, cy) = (b.x + 10.0, b.mid());
        let c = self.c(if hot { self.p.text } else { self.p.muted });
        if on {
            self.cv.fill(b, 10.0, self.c(self.p.accent));
            self.cv.polyline(self.g, &[(cx - 4.0, cy + 0.2), (cx - 1.2, cy + 3.0), (cx + 4.2, cy - 2.8)], 1.7, self.c(0xFFFFFF));
            return;
        }
        self.cv.stroke(b.inset(0.7), 9.3, 1.3, c);
        if plus {
            self.cv.line(cx - 4.0, cy, cx + 4.0, cy, 1.5, c, self.g);
            self.cv.line(cx, cy - 4.0, cx, cy + 4.0, 1.5, c, self.g);
        }
    }

    fn slider(&mut self, row: Rect, label: &str, which: Slider, t: f32, value: &str) {
        self.put(label, 13.5, REGULAR, row.x + 16.0, row.mid(), 200.0, self.p.text);
        self.put_right(value, 12.5, SEMIBOLD, row.right() - 16.0, row.mid(), self.p.text);
        let r = slider_track(row);
        let hot = self.area(Rect::new(r.x - 9.0, row.mid() - 14.0, r.w + 18.0, 28.0), Act::Slide(which));
        let hot = hot || self.s.drag == Some(Act::Slide(which));
        self.cv.fill(r, 2.0, color(self.p.ink, 0.16));
        let x = r.x + r.w * t;
        self.cv.fill(Rect::new(r.x, r.y, r.w * t, r.h), 2.0, self.c(self.p.accent));
        let d = if hot { 9.0 } else { 8.0 };
        self.cv.fill(Rect::new(x - d, row.mid() - d, 2.0 * d, 2.0 * d), d, self.c(self.p.accent));
        self.cv.fill(Rect::new(x - 3.5, row.mid() - 3.5, 7.0, 7.0), 3.5, self.c(0xFFFFFF));
    }

    fn button(&mut self, right: f32, mid: f32, label: &str, act: Act) -> f32 {
        let w = self.g.text(label, 12.5, SEMIBOLD, 300.0).map_or(80.0, |t| t.w) + 28.0;
        let r = Rect::new(right - w, mid - 16.0, w, 32.0);
        let hot = self.area(r, act);
        self.cv.fill(r, 7.0, color(self.p.ink, if hot { 0.10 } else { 0.05 }));
        self.cv.stroke(r.inset(0.5), 6.5, 1.0, self.c(self.p.border));
        self.put_center(label, 12.5, SEMIBOLD, r, self.p.text);
        w
    }

    fn glyph_button(&mut self, r: Rect, act: Act, enabled: bool, lines: &[(f32, f32)]) {
        let hot = enabled && self.area(r, act);
        if hot {
            self.hover(r, 6.0);
        }
        let c = color(if hot { self.p.text } else { self.p.muted }, if enabled { 1.0 } else { 0.3 });
        let (cx, cy) = (r.x + r.w / 2.0, r.mid());
        for seg in lines.windows(2) {
            if seg[0].0.is_nan() || seg[1].0.is_nan() {
                continue;
            }
            let (a, b) = (seg[0], seg[1]);
            self.cv.line(cx + a.0, cy + a.1, cx + b.0, cy + b.1, 1.6, c, self.g);
        }
    }

    fn scrollbar(&mut self, which: usize, view: Rect, content: f32) {
        self.s.lists[which] = view;
        self.s.scroll_max[which] = (content - view.h).max(0.0);
        self.s.scroll[which] = self.s.scroll[which].clamp(0.0, self.s.scroll_max[which]);
        if self.s.scroll_max[which] <= 0.0 {
            return;
        }
        let r = thumb(self.s, which);
        let hot = self.area(Rect::new(r.x - 4.0, r.y, 12.0, r.h), Act::Scroll(which));
        let active = hot || self.s.drag == Some(Act::Scroll(which));
        self.cv.fill(r, 2.5, color(self.p.ink, if active { 0.42 } else { 0.22 }));
    }
}

const CROSS: [(f32, f32); 5] = [(-4.0, -4.0), (4.0, 4.0), (f32::NAN, 0.0), (4.0, -4.0), (-4.0, 4.0)];

fn slider_track(row: Rect) -> Rect {
    Rect::new(row.x + 190.0, row.mid() - 2.0, row.w - 190.0 - 78.0, 4.0)
}

fn thumb(s: &Settings, i: usize) -> Rect {
    let v = s.lists[i];
    let content = v.h + s.scroll_max[i];
    let h = (v.h * v.h / content).max(28.0);
    let t = if s.scroll_max[i] > 0.0 { s.scroll[i] / s.scroll_max[i] } else { 0.0 };
    Rect::new(v.right() - 8.0, v.y + (v.h - h) * t, 5.0, h)
}

fn paint(app: &mut App, hdc: HDC) {
    let Some(mut s) = app.settings.take() else { return };
    let (w, h) = ((W * s.scale).ceil() as i32, (H * s.scale).ceil() as i32);
    if s.canvas.is_none() {
        s.canvas = Canvas::new(&app.gfx, w, h, s.scale, true).ok();
    }
    if let Some(cv) = s.canvas.take() {
        let _ = draw(app, &mut s, &cv);
        let _ = unsafe { BitBlt(hdc, 0, 0, w, h, Some(cv.dc), 0, 0, SRCCOPY) };
        s.canvas = Some(cv);
    }
    app.settings = Some(s);
}

fn draw(app: &App, s: &mut Settings, cv: &Canvas) -> Result<()> {
    let p = s.palette();
    s.hits.clear();
    s.notes.clear();
    cv.begin(color(p.bg, 1.0))?;
    let tab = s.tab;
    let mut ui = Ui { cv, g: &app.gfx, p, s, clip: None };
    sidebar(&mut ui, app);
    match tab {
        Tab::Coins => coins(&mut ui, app),
        Tab::Basic => basic(&mut ui, app),
        Tab::Profiles => profiles(&mut ui, app),
        Tab::Look => look(&mut ui, app),
        Tab::Behavior => behavior(&mut ui, app),
        Tab::Alarm => alarm(&mut ui, app),
        Tab::About => about(&mut ui, app),
    }
    #[cfg(feature = "foto")]
    draw_field(&mut ui);
    contract_note(&ui);
    cv.end()
}

/// Dica com a rede e o contrato inteiro do token sob o mouse.
fn contract_note(ui: &Ui) {
    let Some(n) = ui.s.note_at().map(|i| &ui.s.notes[i]) else { return };
    let Some((chain, address)) = contract(&n.coin) else { return };
    let mut lines = vec![
        (format!("{} · {}", label(&n.coin), chain_name(chain)), 12.5, SEMIBOLD, ui.p.text),
        (long_address(address), 12.0, REGULAR, ui.p.text),
    ];
    lines.extend(n.extra.iter().map(|t| (t.clone(), 11.5, REGULAR, ui.p.muted)));
    let texts: Vec<_> = lines.iter().filter_map(|l| Some((ui.g.text(&l.0, l.1, l.2, CW - 24.0).ok()?, l.3))).collect();
    let w = texts.iter().map(|t| t.0.w).fold(0.0, f32::max) + 24.0;
    let h = 19.0 * texts.len() as f32 + 14.0;
    // Ao lado da lista, para não tapar as linhas vizinhas.
    let x = if n.r.x < search_box().x { (n.r.right() + 10.0).min(W - 10.0 - w) } else { (n.r.x - 10.0 - w).max(10.0) };
    let r = Rect::new(x, (n.r.mid() - h / 2.0).clamp(search_box().bottom() + 6.0, H - 10.0 - h), w, h);
    ui.cv.fill(r.inset(-3.0), 11.0, color(0, 0.10));
    ui.cv.fill(r.inset(-1.0), 9.0, color(0, 0.16));
    ui.cv.fill(r, 8.0, ui.c(ui.p.field));
    ui.cv.stroke(r.inset(0.5), 7.5, 1.0, ui.c(ui.p.border));
    for (i, (text, rgb)) in texts.iter().enumerate() {
        ui.cv.text_mid(text, r.x + 12.0, r.y + 7.0 + 19.0 * (i as f32 + 0.5), ui.c(*rgb));
    }
}

fn sidebar(ui: &mut Ui, app: &App) {
    ui.cv.fill(Rect::new(0.0, 0.0, SIDE, H), 0.0, ui.c(ui.p.side));
    draw_logo(ui.cv, ui.g, 18.0, 38.0, 30.0);
    ui.put("Crypto Overlay", 14.0, SEMIBOLD, 58.0, 30.0, 126.0, ui.p.text);
    ui.put(&format!("{} {}", t("version", "versión", "versão"), env!("CARGO_PKG_VERSION")), 11.5, REGULAR, 58.0, 48.0, 126.0, ui.p.muted);
    for (i, &tab) in Tab::list(app.cfg.advanced).iter().enumerate() {
        let r = Rect::new(10.0, 84.0 + 40.0 * i as f32, SIDE - 20.0, 36.0);
        let on = ui.s.tab == tab;
        let hot = ui.area(r, Act::Tab(tab));
        if on {
            ui.cv.fill(r, 8.0, color(ui.p.ink, 0.08));
            ui.cv.fill(Rect::new(r.x, r.mid() - 8.0, 3.0, 16.0), 1.5, ui.c(ui.p.accent));
        } else if hot {
            ui.hover(r, 8.0);
        }
        ui.put(tab.label(), 13.5, if on { SEMIBOLD } else { REGULAR }, r.x + 16.0, r.mid(), r.w - 20.0, ui.p.text);
    }
    let mode = |v, l| (l, Act::Advanced(v), app.cfg.advanced == v);
    let modes = [mode(false, t("Basic", "Básico", "Básico")), mode(true, t("Advanced", "Avanzado", "Avançado"))];
    ui.segments_at(10.0, H - 68.0, &[81.0, 81.0], &modes);
    let (rgb, text) = if app.stale() || app.source.is_none() && !app.last_error.is_empty() {
        (0xF5A524, t("No connection", "Sin conexión", "Sem conexão"))
    } else {
        // Só com tokens na lista, a fonte à mostra é a deles.
        let chain = |solana: bool| app.cfg.coins.iter().any(|c| contract(c).is_some_and(|c| (c.0 == SOLANA) == solana));
        match app.source {
            Some(Source::Binance) if app.cfg.coins.iter().all(|c| is_token(c)) => (ui.p.up, match (chain(true), chain(false)) {
                (true, true) => "Jupiter + DexScreener",
                (false, _) => t("DexScreener, live", "DexScreener, en vivo", "DexScreener, ao vivo"),
                _ => t("Jupiter, live", "Jupiter, en vivo", "Jupiter, ao vivo"),
            }),
            Some(Source::Binance) => (ui.p.up, t("Binance, live", "Binance, en vivo", "Binance, ao vivo")),
            Some(Source::Coinbase) => (0xF5A524, t("Backup: Coinbase", "Respaldo: Coinbase", "Reserva: Coinbase")),
            None => (ui.p.muted, t("Connecting...", "Conectando...", "Conectando...")),
        }
    };
    ui.cv.fill(Rect::new(20.0, H - 34.0, 8.0, 8.0), 4.0, ui.c(rgb));
    ui.put(text, 12.0, REGULAR, 36.0, H - 30.0, SIDE - 44.0, ui.p.muted);
}

fn coins(ui: &mut Ui, app: &App) {
    ui.title(
        t("Coins", "Monedas", "Moedas"),
        t(
            "Choose what the overlay shows, and in which currency.",
            "Elige qué muestra el overlay y en qué divisa.",
            "Escolha o que aparece no overlay e em qual dinheiro.",
        ),
    );
    ui.put(t("Show prices in", "Mostrar precios en", "Mostrar preços em"), 13.5, REGULAR, X0, 104.0, 200.0, ui.p.text);
    let labels = [(Fiat::Usd, t("Dollar", "Dólar", "Dólar")), (Fiat::Brl, "Real"), (Fiat::Eur, "Euro"), (Fiat::Btc, "Bitcoin")];
    let items: Vec<_> = labels.map(|(f, l)| (l, Act::Fiat(f), app.cfg.fiat == f)).into();
    ui.segments(X0 + CW, 104.0, &items);

    // Escolhidas, na ordem do overlay.
    let list = &app.cfg.coins;
    let head = format!("{} ({}/{MAX_COINS})", t("In the overlay", "En el overlay", "No overlay"), list.len());
    ui.put(&head, 12.5, SEMIBOLD, X0, 160.0, 210.0, ui.p.muted);
    let outer = Rect::new(X0, 188.0, 220.0, H - 188.0 - 22.0);
    ui.card(outer);
    let view = outer.inset(5.0);
    const ROW: f32 = 40.0;
    ui.scrollbar(0, view, ROW * list.len() as f32);
    ui.cv.clip(view);
    ui.clip = Some(view);
    let bar = if ui.s.scroll_max[0] > 0.0 { 10.0 } else { 0.0 };
    for (i, c) in list.iter().enumerate() {
        let r = Rect::new(view.x, view.y + ROW * i as f32 - ui.s.scroll[0], view.w - bar, ROW);
        if r.bottom() < view.y || r.y > view.bottom() {
            continue;
        }
        draw_coin(ui.cv, ui.g, c, r.x + 7.0, r.mid(), 24.0, 1.0);
        let wide = r.w - 40.0 - 82.0;
        if let Some((chain, _)) = contract(c) {
            ui.put(label(c), 13.5, SEMIBOLD, r.x + 40.0, r.mid() - 7.0, wide, ui.p.text);
            ui.put(&chain_name(chain), 10.5, REGULAR, r.x + 40.0, r.mid() + 9.0, wide, ui.p.muted);
            ui.note(r, c, vec![]);
        } else {
            ui.put(c, 13.5, SEMIBOLD, r.x + 40.0, r.mid(), wide, ui.p.text);
        }
        let b = |k: f32| Rect::new(r.right() - 26.0 * k - 2.0, r.mid() - 13.0, 26.0, 26.0);
        ui.glyph_button(b(3.0), Act::Up(c.clone()), i > 0, &[(-4.0, 2.0), (0.0, -2.0), (4.0, 2.0)]);
        ui.glyph_button(b(2.0), Act::Down(c.clone()), i + 1 < list.len(), &[(-4.0, -2.0), (0.0, 2.0), (4.0, -2.0)]);
        ui.glyph_button(b(1.0), Act::Remove(c.clone()), list.len() > 1, &CROSS);
    }
    ui.cv.unclip();
    ui.clip = None;

    // Busca e catálogo.
    let field = search_box();
    ui.text_field(field, unsafe { GetFocus() } == ui.s.edit);
    let (lx, ly) = (field.x + 17.0, field.mid() - 1.0);
    ui.cv.stroke(Rect::new(lx - 5.0, ly - 5.0, 10.0, 10.0), 5.0, 1.5, ui.c(ui.p.muted));
    ui.cv.line(lx + 4.0, ly + 4.0, lx + 7.5, ly + 7.5, 1.5, ui.c(ui.p.muted), ui.g);

    let outer = Rect::new(field.x, 188.0, field.w, H - 188.0 - 22.0);
    ui.card(outer);
    let view = outer.inset(5.0);
    let typed = ui.s.query.trim().to_owned();
    let search = typed.chars().count() >= 2;
    if app.catalog.is_empty() && !search {
        ui.s.scroll_max[1] = 0.0;
        ui.s.first_match = None;
        let line = Rect::new(view.x, view.mid() - 34.0, view.w, 20.0);
        if app.catalog_busy {
            ui.put_center(t("Loading the coin list...", "Cargando la lista de monedas...", "Carregando a lista de moedas..."), 13.0, REGULAR, line, ui.p.muted);
        } else {
            ui.put_center(t("Could not load the list.", "No se pudo cargar la lista.", "Não consegui carregar a lista."), 13.0, REGULAR, line, ui.p.muted);
            ui.button(view.x + view.w / 2.0 + 64.0, view.mid() + 10.0, t("Try again", "Reintentar", "Tentar de novo"), Act::Retry);
        }
        return;
    }
    let q = typed.to_uppercase();
    let mut found: Vec<(u8, &CatalogItem)> = app
        .catalog
        .iter()
        .filter_map(|i| {
            let rank = if q.is_empty() || i.coin == q {
                0
            } else if i.coin.starts_with(&q) {
                1
            } else if coin(&i.coin).name.to_uppercase().contains(&q) {
                2
            } else if i.coin.contains(&q) {
                3
            } else {
                return None;
            };
            Some((rank, i))
        })
        .collect();
    found.sort_by_key(|f| f.0);

    // Com algo digitado, as moedas da Binance e depois os tokens: primeiro os da
    // Solana, depois os das outras redes. De cada lista, só o começo.
    const FIRST: usize = 4;
    let mut items: Vec<Item> = vec![];
    if search && !found.is_empty() {
        items.push(Item::Head("Binance"));
    }
    items.extend(found.into_iter().map(|f| Item::Coin(f.1)));
    if search {
        let heads = [
            t("Solana tokens (Jupiter)", "Tokens de Solana (Jupiter)", "Tokens da Solana (Jupiter)"),
            t("Other networks (DexScreener)", "Otras redes (DexScreener)", "Outras redes (DexScreener)"),
        ];
        // Um endereço "0x" não é da Solana.
        for (i, head) in heads.into_iter().enumerate().skip(usize::from(typed.starts_with("0x"))) {
            items.push(Item::Head(head));
            match &app.found[i] {
                Some((of, Some(list))) if *of == typed && !list.is_empty() => {
                    let all = ui.s.more[i] || list.len() <= FIRST + 1;
                    items.extend(list.iter().take(if all { list.len() } else { FIRST }).map(Item::Token));
                    if !all {
                        items.push(Item::More(i, list.len()));
                    }
                }
                Some((of, Some(_))) if *of == typed => items.push(Item::Note(t("Nothing found here.", "Nada encontrado aquí.", "Nada encontrado aqui."))),
                Some((of, None)) if *of == typed => items.push(Item::Failed),
                _ => items.push(Item::Note(t("Searching...", "Buscando...", "Buscando..."))),
            }
        }
    } else if items.is_empty() {
        items.push(Item::Note(t("No coins found.", "No se encontró ninguna moneda.", "Nenhuma moeda encontrada.")));
    }
    ui.s.first_match = items.iter().find_map(|i| match i {
        Item::Coin(c) => Some(c.coin.clone()),
        // Fora da Solana ninguém confere os nomes: Enter só vale para o contrato.
        Item::Token(c) if c.verified.is_some() || contract(&c.coin).is_some_and(|k| k.1.eq_ignore_ascii_case(&typed)) => Some(c.coin.clone()),
        _ => None,
    });
    ui.scrollbar(1, view, items.iter().map(Item::height).sum());
    ui.cv.clip(view);
    ui.clip = Some(view);
    let bar = if ui.s.scroll_max[1] > 0.0 { 10.0 } else { 0.0 };
    let mut y = view.y - ui.s.scroll[1];
    for item in &items {
        let r = Rect::new(view.x, y, view.w - bar, item.height());
        y = r.bottom();
        if r.bottom() < view.y || r.y > view.bottom() {
            continue;
        }
        match item {
            Item::Head(text) => {
                ui.put(text, 11.5, SEMIBOLD, r.x + 8.0, r.mid() + 2.0, r.w - 16.0, ui.p.muted);
            }
            Item::Note(text) => ui.put_center(text, 13.0, REGULAR, r, ui.p.muted),
            Item::Failed => {
                ui.put(t("Could not search.", "No se pudo buscar.", "Não consegui buscar."), 13.0, REGULAR, r.x + 8.0, r.mid(), 150.0, ui.p.muted);
                ui.button(r.right() - 6.0, r.mid(), t("Try again", "Reintentar", "Tentar de novo"), Act::Search);
            }
            Item::More(i, n) => {
                if ui.area(r, Act::More(*i)) {
                    ui.hover(r, 7.0);
                }
                let text = t("Show all {}", "Mostrar los {}", "Mostrar os {}").replace("{}", &n.to_string());
                ui.put_center(&text, 12.5, SEMIBOLD, r, ui.p.accent);
            }
            Item::Coin(c) => {
                let name = coin(&c.coin).name;
                coin_row(ui, app, r, &c.coin, name, None, Some(c.price), Some(c.change));
            }
            Item::Token(c) => {
                let (chain, address) = contract(&c.coin).unwrap_or_default();
                let sub = format!("{} · {}", short_address(address), c.name);
                let sub = if chain == SOLANA { sub } else { format!("{} · {sub}", chain_name(chain)) };
                coin_row(ui, app, r, &c.coin, &sub, c.verified, c.price, c.change);
                let money = format::number(c.liquidity, 0, app.cfg.locale);
                ui.note(r, &c.coin, vec![
                    format!("{} $ {money}", t("Liquidity:", "Liquidez:", "Liquidez:")),
                    match c.verified {
                        Some(true) => t("Verified by Jupiter.", "Verificado por Jupiter.", "Verificado pela Jupiter."),
                        _ => t("Not verified: anyone can copy a name.", "Sin verificar: cualquiera puede copiar un nombre.", "Não verificado: qualquer um pode copiar um nome."),
                    }.into(),
                ]);
            }
        }
    }
    ui.cv.unclip();
    ui.clip = None;
}

enum Item<'a> {
    Head(&'static str),
    Note(&'static str),
    Failed,
    More(usize, usize),
    Coin(&'a CatalogItem),
    Token(&'a Token),
}

impl Item<'_> {
    fn height(&self) -> f32 {
        match self {
            Item::Head(_) => 28.0,
            Item::More(..) => 34.0,
            _ => 48.0,
        }
    }
}

/// Uma linha da busca. `verified` só existe para tokens da Solana: das outras
/// redes ninguém diz.
#[allow(clippy::too_many_arguments)]
fn coin_row(ui: &mut Ui, app: &App, r: Rect, id: &str, sub: &str, verified: Option<bool>, price: Option<f64>, change: Option<f64>) {
    let on = app.cfg.coins.iter().any(|c| key(c) == key(id));
    let hot = ui.area(r, Act::Toggle(id.to_owned()));
    if hot {
        ui.hover(r, 7.0);
    }
    draw_coin(ui.cv, ui.g, id, r.x + 8.0, r.mid(), 28.0, 1.0);
    let x = r.x + 46.0;
    let right = r.right() - 38.0;
    let price = price.map_or("—".into(), |v| format!("$ {}", format::price(v, false, app.cfg.locale)));
    let price_w = ui.put_right(&price, 12.5, REGULAR, right, r.mid() - 8.0, ui.p.text);
    let mut change_w = 0.0;
    if let Some(v) = change {
        let (text, d) = format::change(v, app.cfg.locale);
        let rgb = [ui.p.down, ui.p.muted, ui.p.up][(d + 1) as usize];
        change_w = ui.put_right(&text, 11.5, REGULAR, right, r.mid() + 9.0, rgb);
    }
    let room = right - x - 8.0;
    if sub.is_empty() {
        ui.put(label(id), 13.5, SEMIBOLD, x, r.mid(), room - price_w, ui.p.text);
    } else {
        let mark = if verified.is_some() { 20.0 } else { 0.0 };
        let w = ui.put(label(id), 13.5, SEMIBOLD, x, r.mid() - 8.0, room - price_w - mark, ui.p.text);
        ui.put(sub, 11.5, REGULAR, x, r.mid() + 9.0, room - change_w, ui.p.muted);
        let (cx, cy) = (x + w + 12.0, r.mid() - 7.5);
        let dot = Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0);
        match verified {
            Some(true) => {
                ui.cv.fill(dot, 6.0, ui.c(ui.p.up));
                ui.cv.polyline(ui.g, &[(cx - 2.6, cy + 0.2), (cx - 0.7, cy + 2.0), (cx + 2.8, cy - 1.8)], 1.3, ui.c(ui.p.card));
            }
            Some(false) => {
                ui.cv.fill(dot, 6.0, ui.c(0xF5A524));
                ui.cv.line(cx, cy - 3.0, cx, cy + 0.6, 1.5, ui.c(0x3A2500), ui.g);
                ui.cv.line(cx, cy + 3.0, cx, cy + 3.0, 1.6, ui.c(0x3A2500), ui.g);
            }
            None => {}
        }
    }
    ui.check(Rect::new(r.right() - 29.0, r.mid() - 10.0, 20.0, 20.0), on, hot, true);
}

fn swatch(ui: &mut Ui, r: Rect, themes: [&Theme; 2], on: bool) {
    let box_ = Rect::new(r.x, r.y, r.w, 40.0);
    ui.cv.fill_gradient(box_, 8.0, ui.c(themes[0].bg), ui.c(themes[0].bg2));
    if themes[0].id != themes[1].id {
        // Automático: metade de cada, cortado no meio.
        ui.cv.clip(Rect::new(box_.x + box_.w / 2.0, box_.y, box_.w / 2.0, box_.h));
        ui.cv.fill_gradient(box_, 8.0, ui.c(themes[1].bg), ui.c(themes[1].bg2));
        ui.cv.unclip();
    }
    let mid = box_.mid();
    ui.put("Aa", 12.5, SEMIBOLD, box_.x + 9.0, mid, 40.0, themes[0].text);
    for (i, rgb) in [themes[1].up, themes[1].down].into_iter().enumerate() {
        ui.cv.fill(Rect::new(box_.right() - 22.0 + 8.0 * i as f32, mid - 3.0, 6.0, 6.0), 3.0, ui.c(rgb));
    }
    if on {
        ui.cv.stroke(box_.inset(-2.0), 10.0, 2.0, ui.c(ui.p.accent));
    } else {
        ui.cv.stroke(box_.inset(0.5), 7.5, 1.0, ui.c(ui.p.border));
    }
}

fn theme_row(ui: &mut Ui, app: &App, y: f32) {
    let c = &app.cfg;
    ui.put(t("Theme", "Tema", "Tema"), 13.5, REGULAR, X0 + 16.0, y + 19.0, 200.0, ui.p.text);
    let find = |id: &str| app.themes.iter().find(|t| t.id == id).unwrap_or(&app.themes[0]);
    let mut options: Vec<(String, String, [&Theme; 2])> =
        app.themes.iter().map(|t| (t.id.clone(), t.label().to_owned(), [t, t])).collect();
    options.insert(0, (AUTO.into(), t("Automatic", "Automático", "Automático").into(), [find("Light"), find("Dark")]));
    let gap = 9.0;
    let n = options.len() as f32;
    let w = ((CW - 32.0 - gap * (n - 1.0)) / n).clamp(30.0, 84.0);
    for (i, (id, label, pair)) in options.into_iter().enumerate() {
        let r = Rect::new(X0 + 16.0 + (w + gap) * i as f32, y + 36.0, w, 60.0);
        let on = c.theme.eq_ignore_ascii_case(&id);
        let hot = ui.area(r, Act::Theme(id));
        swatch(ui, r, pair, on);
        let rgb = if on || hot { ui.p.text } else { ui.p.muted };
        ui.put_center(&label, 11.0, if on { SEMIBOLD } else { REGULAR }, Rect::new(r.x - 4.0, r.y + 43.0, r.w + 8.0, 16.0), rgb);
    }
}

fn size_row(ui: &mut Ui, app: &App, y: f32) {
    let c = &app.cfg;
    ui.slider(Rect::new(X0, y, CW, 46.0), t("Size", "Tamaño", "Tamanho"), Slider::Scale, (c.scale - 75) as f32 / 125.0, &format!("{}%", c.scale));
}

fn taskbar_row(ui: &mut Ui, app: &App, y: f32) {
    let c = &app.cfg;
    let mid = y + LINE / 2.0;
    let label = t("Inside the taskbar", "Dentro de la barra de tareas", "Dentro da barra de tarefas");
    ui.put(label, 13.5, REGULAR, X0 + 16.0, mid - 9.0, 260.0, ui.p.text);
    let sub = match c.taskbar {
        Some(Side::Left) => t("In the corner. Your apps stay in place.", "En la esquina. Tus apps no se mueven.", "No canto. Os programas ficam no lugar."),
        Some(Side::Center) => t("Right next to the Start button.", "Justo al lado del botón Inicio.", "Encostado no botão Iniciar."),
        Some(Side::Right) => t("After the clock.", "Después del reloj.", "Depois do relógio."),
        None => t("Gets its own space in it.", "Ocupa su propio espacio en ella.", "Ocupa um espaço próprio nela."),
    };
    ui.put(sub, 12.0, REGULAR, X0 + 16.0, mid + 10.0, 252.0, ui.p.muted);
    let side = |s, l| (l, Act::Taskbar(s), c.taskbar == s);
    let sides = [
        side(None, t("Off", "No", "Não")),
        side(Some(Side::Left), t("Left", "Izquierda", "Esquerda")),
        side(Some(Side::Center), t("Center", "Centro", "Centro")),
        side(Some(Side::Right), t("Right", "Derecha", "Direita")),
    ];
    ui.segments(X0 + CW - 12.0, mid, &sides);
}

fn ghost_row(ui: &mut Ui, app: &App, y: f32) {
    let label = t("Click-through", "Atravesar clics", "Atravessar cliques");
    let sub = t(
        "The mouse ignores the prices, also in the taskbar. Use the tray icon.",
        "El ratón ignora los precios, también en la barra. Usa el icono de la bandeja.",
        "O mouse ignora os preços, também na barra. Use o ícone da bandeja.",
    );
    ui.switch(Rect::new(X0, y, CW, LINE), label, sub, app.cfg.shadow, Switch::Shadow, true);
}

fn start_row(ui: &mut Ui, y: f32) {
    let label = t("Start with Windows", "Iniciar con Windows", "Iniciar com o Windows");
    let sub = t("Opens when you sign in.", "Se abre al iniciar sesión.", "Abre junto com a sua sessão.");
    ui.switch(Rect::new(X0, y, CW, LINE), label, sub, ui.s.auto_start, Switch::AutoStart, true);
}

fn language_row(ui: &mut Ui, app: &App, mid: f32) {
    let c = &app.cfg;
    ui.put(t("Language", "Idioma", "Idioma"), 13.5, REGULAR, X0 + 16.0, mid, 200.0, ui.p.text);
    let items: Vec<_> = Lang::ALL.map(|(l, name)| (name, Act::Language(l), c.lang == l)).into();
    ui.segments(X0 + CW - 12.0, mid, &items);
}

/// Modo básico: uma aba só, com o que quase todo mundo ajusta.
fn basic(ui: &mut Ui, app: &App) {
    ui.title(
        t("Settings", "Ajustes", "Ajustes"),
        t(
            "The essentials. Switch to Advanced for everything else.",
            "Lo esencial. Cambia a Avanzado para ver todo lo demás.",
            "O essencial. Mude para Avançado para ver todo o resto.",
        ),
    );
    let card = Rect::new(X0, 84.0, CW, 2.0 * LINE + 104.0 + 46.0);
    ui.card(card);
    taskbar_row(ui, app, card.y);
    ghost_row(ui, app, card.y + LINE);
    ui.rule(card, card.y + LINE);
    theme_row(ui, app, card.y + 2.0 * LINE);
    ui.rule(card, card.y + 2.0 * LINE);
    size_row(ui, app, card.y + 2.0 * LINE + 104.0);
    ui.rule(card, card.y + 2.0 * LINE + 104.0);
    let card = Rect::new(X0, card.bottom() + 12.0, CW, LINE + 52.0);
    ui.card(card);
    start_row(ui, card.y);
    ui.rule(card, card.y + LINE);
    language_row(ui, app, card.y + LINE + 26.0);
}

const PENCIL: [(f32, f32); 6] = [(-5.0, 5.0), (-4.0, 1.4), (2.4, -5.0), (5.0, -2.4), (-1.4, 4.0), (-5.0, 5.0)];

fn name_box(i: usize) -> Rect {
    Rect::new(X0 + 44.0, 84.0 + 60.0 * i as f32 + 12.0, 280.0, 36.0)
}

fn profiles(ui: &mut Ui, app: &App) {
    let c = &app.cfg;
    ui.title(
        t("Profiles", "Perfiles", "Perfis"),
        t(
            "Each one keeps its own coins, look and position. Changes go to the one in use.",
            "Cada uno guarda sus monedas, apariencia y posición. Los cambios van al que está en uso.",
            "Cada um guarda moedas, aparência e posição. O que você muda fica no perfil em uso.",
        ),
    );
    let n = c.profiles.len();
    if n < MAX_PROFILES {
        ui.button(X0 + CW, 34.0, t("New profile", "Nuevo perfil", "Novo perfil"), Act::NewProfile);
    }
    let card = Rect::new(X0, 84.0, CW, 60.0 * n as f32);
    ui.card(card);
    for (i, name) in c.profiles.iter().enumerate() {
        let r = Rect::new(X0, card.y + 60.0 * i as f32, CW, 60.0);
        if i > 0 {
            ui.rule(card, r.y);
        }
        let on = *name == c.profile;
        let naming = ui.s.naming.as_ref().is_some_and(|(_, who)| who == name);
        let hot = !naming && ui.area(r, Act::Profile(name.clone()));
        if hot && !on {
            ui.hover(r.inset(1.0), 9.0);
        }
        ui.check(Rect::new(r.x + 14.0, r.mid() - 10.0, 20.0, 20.0), on, hot, false);
        if naming {
            let f = name_box(i);
            ui.text_field(f, true);
            ui.button(r.right() - 12.0, r.mid(), "OK", Act::NameDone);
            continue;
        }
        let own = if on { None } else { Some(c.stored(&app.ini, name)) };
        let own = own.as_ref().unwrap_or(c);
        let place = match own.taskbar {
            Some(Side::Left) => t("taskbar, left", "barra de tareas, izquierda", "barra de tarefas, esquerda"),
            Some(Side::Center) => t("taskbar, center", "barra de tareas, centro", "barra de tarefas, centro"),
            Some(Side::Right) => t("taskbar, right", "barra de tareas, derecha", "barra de tarefas, direita"),
            None if own.only_tray => t("tray icon only", "solo en la bandeja", "somente na bandeja"),
            None => t("floating", "flotante", "solto na tela"),
        };
        const SHOWN: usize = 5;
        let mut coins = own.coins.iter().take(SHOWN).map(|c| label(c)).collect::<Vec<_>>().join(", ");
        if own.coins.len() > SHOWN {
            coins += &format!(" +{}", own.coins.len() - SHOWN);
        }
        let x = r.x + 46.0;
        let mut right = r.right() - 12.0;
        ui.put(profile_label(name), 13.5, SEMIBOLD, x, r.mid() - 10.0, 280.0, ui.p.text);
        if ui.s.confirm == Some(Act::Profile(name.clone())) {
            let ask = t("Switch to this profile?", "¿Cambiar a este perfil?", "Mudar para este perfil?");
            ui.put(ask, 12.0, REGULAR, x, r.mid() + 10.0, 280.0, ui.p.text);
            right -= ui.strong_button(right, r.mid(), t("Switch", "Cambiar", "Mudar"), Act::SwitchTo(name.clone()), ui.p.accent) + 8.0;
            ui.button(right, r.mid(), t("Cancel", "Cancelar", "Cancelar"), Act::Cancel);
            continue;
        }
        ui.put(&format!("{coins} · {} · {place}", own.fiat.code()), 12.0, REGULAR, x, r.mid() + 10.0, CW - 46.0 - 110.0, ui.p.muted);
        if ui.s.confirm == Some(Act::Delete(name.clone())) {
            let ask = t("Delete?", "¿Borrar?", "Excluir?");
            right -= ui.strong_button(right, r.mid(), ask, Act::Delete(name.clone()), 0xD1293D) + 6.0;
        } else if n > 1 {
            ui.glyph_button(Rect::new(right - 30.0, r.mid() - 15.0, 30.0, 30.0), Act::Delete(name.clone()), true, &CROSS);
            right -= 34.0;
        }
        ui.glyph_button(Rect::new(right - 30.0, r.mid() - 15.0, 30.0, 30.0), Act::Rename(name.clone()), true, &PENCIL);
    }
}

fn look(ui: &mut Ui, app: &App) {
    let c = &app.cfg;
    ui.title(
        t("Appearance", "Apariencia", "Aparência"),
        t(
            "The overlay changes as you adjust.",
            "El overlay cambia al instante con cada ajuste.",
            "O overlay muda na hora, junto com cada ajuste.",
        ),
    );
    let card = Rect::new(X0, 84.0, CW, 48.0 + 104.0 + 46.0 + 46.0);
    ui.card(card);
    let mut y = card.y;
    ui.put(t("Layout", "Formato", "Formato"), 13.5, REGULAR, X0 + 16.0, y + 24.0, 200.0, ui.p.text);
    ui.segments(card.right() - 12.0, y + 24.0, &[("Vertical", Act::Inline(false), !c.inline), (t("Inline", "En línea", "Em linha"), Act::Inline(true), c.inline)]);
    y += 48.0;
    ui.rule(card, y);
    theme_row(ui, app, y);
    y += 104.0;
    ui.rule(card, y);
    ui.slider(Rect::new(X0, y, CW, 46.0), t("Background opacity", "Opacidad del fondo", "Opacidade do fundo"), Slider::Opacity, c.opacity as f32 / 100.0, &format!("{}%", c.opacity));
    y += 46.0;
    ui.rule(card, y);
    size_row(ui, app, y);

    let card = Rect::new(X0, card.bottom() + 12.0, CW, 42.0 * 3.0);
    ui.card(card);
    let rows = [
        (t("Coin icons", "Iconos de las monedas", "Ícones das moedas"), c.icons, Switch::Icons),
        (t("Last 24 hours chart", "Gráfico de las últimas 24 horas", "Gráfico das últimas 24 horas"), c.chart, Switch::Chart),
        (t("24-hour change", "Variación en 24 horas", "Variação em 24 horas"), c.change, Switch::Change),
    ];
    for (i, (label, on, which)) in rows.into_iter().enumerate() {
        let r = Rect::new(X0, card.y + 42.0 * i as f32, CW, 42.0);
        ui.switch(r, label, "", on, which, true);
        if i > 0 {
            ui.rule(card, r.y);
        }
    }
    let card = Rect::new(X0, card.bottom() + 12.0, CW, 92.0);
    ui.card(card);
    ui.put(t("Prices", "Precios", "Preços"), 13.5, REGULAR, X0 + 16.0, card.y + 23.0, 200.0, ui.p.text);
    let sample = |short| format::price(49459.91, short, c.locale);
    ui.segments(card.right() - 12.0, card.y + 23.0, &[(&sample(false), Act::Short(false), !c.short), (&sample(true), Act::Short(true), c.short)]);
    ui.rule(card, card.y + 46.0);
    ui.put(t("Numbers", "Números", "Números"), 13.5, REGULAR, X0 + 16.0, card.y + 69.0, 200.0, ui.p.text);
    ui.segments(card.right() - 12.0, card.y + 69.0, &[("1.234,56", Act::Locale(Locale::Br), c.locale == Locale::Br), ("1,234.56", Act::Locale(Locale::Us), c.locale == Locale::Us)]);
}

fn behavior(ui: &mut Ui, app: &App) {
    let c = &app.cfg;
    ui.title(
        t("Behavior", "Comportamiento", "Comportamento"),
        t("How the overlay acts on the screen.", "Cómo se comporta el overlay en la pantalla.", "Como o overlay se porta na tela."),
    );
    // Dentro da barra, os ajustes do overlay solto não têm efeito.
    let loose = c.taskbar.is_none();
    let rows = [
        (
            t("Lock position", "Bloquear posición", "Travar posição"),
            t("Prevents accidental dragging.", "Evita arrastrarlo sin querer.", "Impede arrastar sem querer."),
            c.locked,
            Switch::Locked,
            loose,
        ),
        (
            t("Tray icon only", "Solo en la bandeja", "Somente na bandeja"),
            t(
                "Shows up when you hover the icon, like a tooltip.",
                "Aparece al pasar el ratón por el icono, como una ayuda emergente.",
                "Aparece ao passar o mouse no ícone, como uma dica.",
            ),
            c.only_tray,
            Switch::OnlyTray,
            loose,
        ),
    ];
    let card = Rect::new(X0, 84.0, CW, LINE * (rows.len() + 3) as f32);
    ui.card(card);
    taskbar_row(ui, app, card.y);
    ghost_row(ui, app, card.y + LINE);
    ui.rule(card, card.y + LINE);
    for (i, (label, sub, on, which, enabled)) in rows.into_iter().enumerate() {
        let r = Rect::new(X0, card.y + LINE * (i + 2) as f32, CW, LINE);
        ui.switch(r, label, sub, on, which, enabled);
        ui.rule(card, r.y);
    }
    start_row(ui, card.bottom() - LINE);
    ui.rule(card, card.bottom() - LINE);
    let card = Rect::new(X0, card.bottom() + 12.0, CW, 156.0);
    ui.card(card);
    ui.rule(card, card.y + 104.0);
    language_row(ui, app, card.y + 130.0);
    ui.put(t("Update every", "Actualizar cada", "Atualizar a cada"), 13.5, REGULAR, X0 + 16.0, card.y + 26.0, 200.0, ui.p.text);
    let items: Vec<_> = INTERVALS.map(|(ms, l)| (l, Act::Interval(ms), c.interval_ms == ms)).into();
    ui.segments(card.right() - 12.0, card.y + 26.0, &items);
    ui.rule(card, card.y + 52.0);
    let mid = card.y + 78.0;
    ui.put(t("Manual settings", "Ajustes manuales", "Ajustes manuais"), 13.5, REGULAR, X0 + 16.0, mid, 200.0, ui.p.text);
    let w = ui.button(card.right() - 12.0, mid, t("Open config.ini", "Abrir config.ini", "Abrir config.ini"), Act::OpenIni);
    ui.button(card.right() - 20.0 - w, mid, t("Back to the corner", "Volver a la esquina", "Voltar ao canto da tela"), Act::ResetPlace);
}

fn alarm(ui: &mut Ui, app: &App) {
    let c = &app.cfg;
    ui.title(
        t("Alarm", "Alarma", "Alarme"),
        t(
            "Rings when a coin reaches the price you set, in any profile.",
            "Suena cuando una moneda llega al precio que elijas, en cualquier perfil.",
            "Toca quando a moeda chega ao preço que você escolher, em qualquer perfil.",
        ),
    );
    ui.button(X0 + CW, 34.0, t("Test", "Probar", "Testar"), Act::AlarmTest);
    let money = |v: f64, f: Fiat| format!("{} {}", f.sign(), format::price(v, false, c.locale));

    // Novo alarme.
    let card = Rect::new(X0, 84.0, CW, 48.0 + 52.0 + 32.0);
    ui.card(card);
    ui.put(t("Coin", "Moneda", "Moeda"), 13.5, REGULAR, X0 + 16.0, card.y + 25.0, 64.0, ui.p.text);
    let chosen = alarm_coin(ui.s, app);
    for (i, id) in c.coins.iter().enumerate() {
        let b = Rect::new(X0 + 82.0 + 30.0 * i as f32, card.y + 10.0, 30.0, 30.0);
        let hot = ui.area(b, Act::AlarmCoin(id.clone()));
        let on = *id == chosen;
        draw_coin(ui.cv, ui.g, id, b.x + 4.0, b.mid(), 22.0, if on || hot { 1.0 } else { 0.55 });
        if on {
            ui.cv.stroke(b.inset(1.0), 14.0, 2.0, ui.c(ui.p.accent));
        }
    }
    let f = price_box();
    ui.put(t("Price", "Precio", "Preço"), 13.5, REGULAR, X0 + 16.0, f.mid(), 64.0, ui.p.text);
    ui.text_field(f, unsafe { GetFocus() } == ui.s.edit);
    let now = app.value(&chosen, c.fiat).map(|v| v.0);
    let current = now.map_or("—".into(), |v| money(v, c.fiat));
    let current = format!("{} {}: {current}", label(&chosen), t("now", "ahora", "agora"));
    ui.put(&current, 13.0, REGULAR, f.right() + 14.0, f.mid(), 190.0, ui.p.muted);
    let full = c.alarms.len() >= MAX_ALARMS;
    let value = format::parse(&ui.s.price, c.locale);
    let label_add = t("Add", "Añadir", "Adicionar");
    if value.is_some() && !full {
        ui.strong_button(card.right() - 12.0, f.mid(), label_add, Act::AlarmAdd, ui.p.accent);
    } else {
        ui.button(card.right() - 12.0, f.mid(), label_add, Act::AlarmAdd);
    }
    // Mostra como o valor foi entendido antes de criar: "50.000" pode ser dois.
    let (hint, rgb) = match value {
        _ if full => (t("Remove one to add another.", "Quita una para añadir otra.", "Remova um para adicionar outro.").to_owned(), ui.p.muted),
        Some(v) => {
            let a = Alarm::new(&chosen, v, c.fiat, now);
            let away = now.map_or(String::new(), |n| format!(" ({})", format::change((v / n - 1.0) * 100.0, c.locale).0));
            (format!("{} {}{away}", way(&a, true), money(v, c.fiat)), ui.p.text)
        }
        None if ui.s.price.trim().is_empty() => {
            let text = t("Type the value in {}, such as 50000, 50k or 0.05.", "Escribe el valor en {}, como 50000, 50k o 0,05.", "Digite o valor em {}, como 50000, 50k ou 0,05.");
            (text.replace("{}", c.fiat.code()), ui.p.muted)
        }
        None => (t("This is not a valid value.", "Este valor no es válido.", "Este valor não é válido.").to_owned(), ui.p.down),
    };
    ui.put(&hint, 12.0, REGULAR, f.x, card.bottom() - 19.0, CW - 100.0, rgb);

    // Como avisa.
    let how = Rect::new(X0, H - 22.0 - 2.0 * LINE, CW, 2.0 * LINE);
    ui.card(how);
    let row = Rect::new(X0, how.y, CW, LINE);
    let sub = t("Repeats for 30 seconds.", "Se repite durante 30 segundos.", "Repete por 30 segundos.");
    ui.switch(row, t("Sound", "Sonido", "Som"), sub, c.alarm_sound, Switch::Sound, true);
    let names = ["1", "2", "3", "4"];
    let tones: Vec<_> = (0..TONES.len()).map(|i| (names[i], Act::Tone(i), c.alarm_tone == i)).collect();
    ui.segments(row.right() - 72.0, row.mid(), &tones);
    let row = Rect::new(X0, how.y + LINE, CW, LINE);
    let sub = t(
        "A card in the corner until you click it. The coin is highlighted.",
        "Una tarjeta en la esquina hasta que hagas clic. La moneda se resalta.",
        "Um cartão no canto até você clicar. A moeda fica destacada.",
    );
    ui.switch(row, t("On the screen", "En la pantalla", "Na tela"), sub, c.alarm_visual, Switch::Visual, true);
    ui.rule(how, row.y);

    // Os que já existem.
    let outer = Rect::new(X0, card.bottom() + 12.0, CW, how.y - card.bottom() - 24.0);
    ui.card(outer);
    let view = outer.inset(5.0);
    const ROW: f32 = 50.0;
    ui.scrollbar(0, view, ROW * c.alarms.len() as f32);
    if c.alarms.is_empty() {
        ui.put_center(t("No alarms yet.", "Todavía no hay alarmas.", "Nenhum alarme ainda."), 13.0, REGULAR, view, ui.p.muted);
        return;
    }
    ui.cv.clip(view);
    ui.clip = Some(view);
    let bar = if ui.s.scroll_max[0] > 0.0 { 10.0 } else { 0.0 };
    for (i, a) in c.alarms.iter().enumerate() {
        let r = Rect::new(view.x, view.y + ROW * i as f32 - ui.s.scroll[0], view.w - bar, ROW);
        if r.bottom() < view.y || r.y > view.bottom() {
            continue;
        }
        let on = a.state == State::On;
        if ui.area(r, Act::AlarmToggle(i)) {
            ui.hover(r, 7.0);
        }
        draw_coin(ui.cv, ui.g, &a.coin, r.x + 10.0, r.mid(), 26.0, if on { 1.0 } else { 0.5 });
        let rgb = if on { ui.p.text } else { ui.p.muted };
        ui.put(&format!("{} {}", way(a, false), money(a.target, a.fiat)), 13.5, SEMIBOLD, r.x + 48.0, r.mid() - 9.0, 340.0, rgb);
        let detail = match a.state {
            State::Rang => t("Already rang. Turn it on to use it again.", "Ya sonó. Actívala para usarla otra vez.", "Já tocou. Ligue para usar de novo.").to_owned(),
            State::Off => t("Off", "Desactivada", "Desligado").to_owned(),
            State::On => match app.value(&a.coin, a.fiat) {
                Some((v, _)) => format!("{} {} ({})", t("Now", "Ahora", "Agora"), money(v, a.fiat), format::change((a.target / v - 1.0) * 100.0, c.locale).0),
                None => t("Waiting for the price", "Esperando el precio", "Aguardando o preço").to_owned(),
            },
        };
        ui.put(&detail, 12.0, REGULAR, r.x + 48.0, r.mid() + 10.0, 340.0, ui.p.muted);
        ui.glyph_button(Rect::new(r.right() - 34.0, r.mid() - 14.0, 28.0, 28.0), Act::AlarmDelete(i), true, &CROSS);
        ui.toggle(r.right() - 44.0, r.mid(), on, 1.0);
    }
    ui.cv.unclip();
    ui.clip = None;
}

/// "BTC rises to", ou a frase inteira antes de criar.
fn way(a: &Alarm, rings: bool) -> String {
    let how = match a.up {
        Some(true) => t("rises to", "sube a", "sobe para"),
        Some(false) => t("falls to", "cae a", "cai para"),
        None => t("reaches", "llega a", "chega a"),
    };
    let start = if rings { t("Rings when ", "Suena cuando ", "Toca quando ") } else { "" };
    format!("{start}{} {how}", label(&a.coin))
}

/// Moeda escolhida para o próximo alarme, se ela ainda estiver no overlay.
fn alarm_coin(s: &Settings, app: &App) -> String {
    let kept = s.alarm_coin.as_ref().filter(|c| app.cfg.coins.contains(c));
    kept.unwrap_or(&app.cfg.coins[0]).clone()
}

fn add_alarm(app: &mut App) {
    let Some(s) = &app.settings else { return };
    let coin = alarm_coin(s, app);
    let Some(target) = format::parse(&s.price, app.cfg.locale) else { return };
    if app.cfg.alarms.len() >= MAX_ALARMS {
        return;
    }
    let fiat = app.cfg.fiat;
    let new = Alarm::new(&coin, target, fiat, app.value(&coin, fiat).map(|v| v.0));
    if let Some(s) = &mut app.settings {
        s.price.clear();
        s.place_edit();
    }
    app.update(|c| {
        c.alarms.retain(|a| (key(&a.coin), a.target, a.fiat) != (key(&new.coin), new.target, new.fiat));
        c.alarms.insert(0, new);
    });
}

/// Procura os tokens do que está digitado, onde ainda não foi procurado.
fn search_tokens(app: &mut App) {
    let Some(s) = app.settings.as_ref().filter(|s| s.tab == Tab::Coins) else { return };
    let q = s.query.trim().to_owned();
    if q.chars().count() >= 2 {
        app.search_tokens(q);
    }
}

fn about(ui: &mut Ui, app: &App) {
    ui.title(
        t("About and support", "Información y apoyo", "Sobre e apoio"),
        t(
            "Thank you for using this project. Click an item to copy it.",
            "Gracias por usar este proyecto. Haz clic en un elemento para copiarlo.",
            "Obrigado por usar este projeto. Clique em um item para copiar.",
        ),
    );
    let wallets = t(
        "Donation wallets (send each coin only on its own network)",
        "Carteras para donar (envía cada moneda solo por su propia red)",
        "Carteiras para doação (envie cada moeda somente pela própria rede)",
    );
    let contact: Vec<_> = CONTACT.iter().map(|&(l, v)| (l, v, "")).collect();
    let groups = [(t("Contact", "Contacto", "Contato"), contact.as_slice()), (wallets, WALLETS)];
    let mut y = 88.0;
    for (title, rows) in groups {
        ui.put(title, 12.5, SEMIBOLD, X0, y + 6.0, CW, ui.p.muted);
        let card = Rect::new(X0, y + 22.0, CW, 42.0 * rows.len() as f32);
        ui.card(card);
        for (i, &(label, value, logo)) in rows.iter().enumerate() {
            let r = Rect::new(X0, card.y + 42.0 * i as f32, CW, 42.0);
            if ui.area(r, Act::Copy(label, value)) {
                ui.hover(r.inset(1.0), 9.0);
            }
            if i > 0 {
                ui.rule(card, r.y);
            }
            let mut x = X0 + 16.0;
            if !logo.is_empty() {
                draw_coin(ui.cv, ui.g, logo, X0 + 12.0, r.mid(), 26.0, 1.0);
                x = X0 + 48.0;
            }
            ui.put(label, 13.5, REGULAR, x, r.mid(), 92.0, ui.p.text);
            let copied = ui.s.copied == Some(label);
            ui.put(value, 12.5, REGULAR, X0 + 142.0, r.mid(), CW - 142.0 - 66.0, ui.p.text);
            let (t, rgb) = if copied { (t("Copied", "Copiado", "Copiado"), ui.p.up) } else { (t("Copy", "Copiar", "Copiar"), ui.p.accent) };
            ui.put_right(t, 12.5, SEMIBOLD, r.right() - 16.0, r.mid(), rgb);
        }
        y = card.bottom() + 16.0;
    }
    ui.put(t("Data", "Datos", "Dados"), 12.5, SEMIBOLD, X0, y + 6.0, CW, ui.p.muted);
    let card = Rect::new(X0, y + 22.0, CW, 38.0 * 3.0);
    ui.card(card);
    let when = match app.last_ok {
        Some(at) => match (now_ms() - at) / 1000 {
            0..2 => t("updated just now", "actualizado ahora", "atualizado agora").into(),
            s => t("updated {} s ago", "actualizado hace {} s", "atualizado há {} s").replace("{}", &s.to_string()),
        },
        None if app.last_error.is_empty() => t("waiting for the first response", "esperando la primera respuesta", "aguardando a primeira resposta").into(),
        None => app.last_error.clone(),
    };
    let source = match app.source {
        Some(Source::Coinbase) => t("Coinbase (backup)", "Coinbase (respaldo)", "Coinbase (reserva)"),
        _ => "Binance",
    };
    let prices = format!("{source}, {when}");
    let rows = [
        (t("Prices", "Precios", "Preços"), prices.as_str()),
        ("Tokens", "Jupiter, Raydium, DexScreener, GeckoTerminal"),
        (
            t("Conversion", "Conversión", "Conversão"),
            t("Real and euro use the USDT rate on Binance.", "Real y euro usan la cotización de USDT en Binance.", "Real e euro usam a cotação do USDT na Binance."),
        ),
    ];
    for (i, (label, text)) in rows.into_iter().enumerate() {
        let mid = card.y + 38.0 * i as f32 + 19.0;
        if i > 0 {
            ui.rule(card, mid - 19.0);
        }
        ui.put(label, 13.5, REGULAR, X0 + 16.0, mid, 110.0, ui.p.text);
        ui.put(text, 12.5, REGULAR, X0 + 142.0, mid, CW - 158.0, ui.p.text);
    }
}

// ---------- ações ----------

fn swap(v: &mut [String], coin: &str, step: isize) {
    if let Some(i) = v.iter().position(|c| c == coin) {
        if let Some(j) = i.checked_add_signed(step).filter(|j| *j < v.len()) {
            v.swap(i, j);
        }
    }
}

/// Abre o campo de texto sobre o nome do perfil.
fn start_naming(app: &mut App, name: String) {
    let Some(i) = app.cfg.profiles.iter().position(|p| *p == name) else { return };
    if let Some(s) = &mut app.settings {
        s.draft = profile_label(&name).to_owned();
        s.naming = Some((i, name));
        s.place_edit();
    }
}

fn end_naming(app: &mut App, keep: bool) {
    let Some(s) = &mut app.settings else { return };
    let Some((_, name)) = s.naming.take() else { return };
    let new = std::mem::take(&mut s.draft);
    s.place_edit();
    if keep {
        app.rename_profile(&name, &new);
    }
}

fn run(app: &mut App, act: Act) {
    let confirmed = app.settings.as_mut().and_then(|s| s.confirm.take());
    match act {
        Act::Advanced(v) => app.update(|c| c.advanced = v),
        Act::Profile(name) => {
            if let Some(s) = app.settings.as_mut().filter(|_| name != app.cfg.profile) {
                s.confirm = Some(Act::Profile(name));
            }
        }
        Act::SwitchTo(name) => app.switch_profile(&name),
        Act::Cancel => {}
        Act::NewProfile => {
            if let Some(name) = app.new_profile() {
                start_naming(app, name);
            }
        }
        Act::Rename(name) => start_naming(app, name),
        Act::NameDone => end_naming(app, true),
        Act::Delete(name) if confirmed == Some(Act::Delete(name.clone())) => app.delete_profile(&name),
        Act::Delete(name) => {
            if let Some(s) = &mut app.settings {
                s.confirm = Some(Act::Delete(name));
            }
        }
        Act::AlarmCoin(id) => {
            if let Some(s) = &mut app.settings {
                s.alarm_coin = Some(id);
                let _ = unsafe { SetFocus(Some(s.edit)) };
            }
        }
        Act::AlarmAdd => add_alarm(app),
        Act::AlarmToggle(i) => {
            let Some(a) = app.cfg.alarms.get(i) else { return };
            let price = app.value(&a.coin, a.fiat).map(|v| v.0);
            app.update(|c| {
                let a = &mut c.alarms[i];
                if a.state == State::On { a.state = State::Off } else { a.rearm(price) }
            });
        }
        Act::AlarmDelete(i) => app.update(|c| {
            if i < c.alarms.len() {
                c.alarms.remove(i);
            }
        }),
        Act::Tone(i) => {
            app.update(|c| (c.alarm_tone, c.alarm_sound) = (i, true));
            app.test_alarm();
        }
        Act::AlarmTest => app.test_alarm(),
        Act::Search => search_tokens(app),
        Act::More(i) => {
            if let Some(s) = &mut app.settings {
                s.more[i] = true;
                s.invalidate();
            }
        }
        Act::Tab(t) => {
            if let Some(s) = &mut app.settings {
                s.set_tab(t);
            }
        }
        Act::Fiat(f) => app.update(|c| c.fiat = f),
        Act::Up(coin) => app.update(|c| swap(&mut c.coins, &coin, -1)),
        Act::Down(coin) => app.update(|c| swap(&mut c.coins, &coin, 1)),
        Act::Toggle(coin) | Act::Remove(coin) => app.toggle_coin(&coin),
        Act::Inline(v) => app.update(|c| c.inline = v),
        Act::Theme(id) => app.update(|c| c.theme = id),
        Act::Short(v) => app.update(|c| c.short = v),
        Act::Locale(v) => app.update(|c| c.locale = v),
        Act::Interval(v) => app.update(|c| c.interval_ms = v),
        Act::Language(v) => app.update(|c| c.lang = v),
        Act::Taskbar(v) => app.update(|c| c.taskbar = v),
        Act::Switch(Switch::AutoStart) => {
            let on = !auto_start();
            set_auto_start(on);
            if let Some(s) = &mut app.settings {
                s.auto_start = auto_start();
            }
        }
        Act::Switch(which) => app.update(|c| {
            let v = match which {
                Switch::Icons => &mut c.icons,
                Switch::Chart => &mut c.chart,
                Switch::Change => &mut c.change,
                Switch::Locked => &mut c.locked,
                Switch::Shadow => &mut c.shadow,
                Switch::OnlyTray => &mut c.only_tray,
                Switch::Sound => &mut c.alarm_sound,
                Switch::Visual | Switch::AutoStart => &mut c.alarm_visual,
            };
            *v = !*v;
            // Um alarme que não toca nem aparece não avisa ninguém.
            if !c.alarm_sound && !c.alarm_visual {
                (c.alarm_sound, c.alarm_visual) = (which == Switch::Visual, which == Switch::Sound);
            }
        }),
        Act::Copy(label, text) => {
            if let Some(s) = &mut app.settings {
                s.copied = copy(s.hwnd, text).then_some(label);
            }
        }
        Act::Retry => app.request_catalog(),
        Act::OpenIni => app.open_ini(),
        Act::ResetPlace => app.reset_place(),
        Act::Slide(_) | Act::Scroll(_) => {}
    }
    if let Some(s) = &app.settings {
        s.invalidate();
    }
}

fn slide(app: &mut App, which: Slider, value: i32, save: bool) {
    app.update_live(
        |c| match which {
            Slider::Opacity => c.opacity = value.clamp(0, 100),
            Slider::Scale => c.scale = value.clamp(75, 200),
        },
        save,
    );
}

fn slide_to(app: &mut App, which: Slider, x: f32) {
    let track = slider_track(Rect::new(X0, 0.0, CW, 46.0));
    let t = ((x - track.x) / track.w).clamp(0.0, 1.0);
    let value = match which {
        Slider::Opacity => (t * 100.0).round() as i32,
        Slider::Scale => 75 + (t * 25.0).round() as i32 * 5,
    };
    slide(app, which, value, false);
}

fn auto_start() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

fn set_auto_start(on: bool) {
    unsafe {
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
        } else if let Ok(exe) = std::env::current_exe() {
            let line: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
            let bytes = (line.len() * 2) as u32;
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, Some(line.as_ptr() as _), bytes);
        }
    }
}

fn copy(hwnd: HWND, text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let done = (|| {
            EmptyClipboard()?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
            let to = GlobalLock(mem) as *mut u16;
            if to.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(13, Some(HANDLE(mem.0))) // CF_UNICODETEXT
        })();
        let _ = CloseClipboard();
        done.is_ok()
    }
}

// ---------- janela ----------

fn point(s: &Settings, lp: LPARAM) -> (f32, f32) {
    let v = lp.0 as u32;
    ((v & 0xFFFF) as i16 as f32 / s.scale, (v >> 16) as i16 as f32 / s.scale)
}

fn mouse_move(app: &mut App, lp: LPARAM) {
    let Some(s) = &mut app.settings else { return };
    let (x, y) = point(s, lp);
    match s.drag.clone() {
        Some(Act::Slide(which)) => return slide_to(app, which, x),
        Some(Act::Scroll(i)) => {
            let (v, t) = (s.lists[i], thumb(s, i));
            s.scroll[i] = ((y - s.grab - v.y) / (v.h - t.h).max(1.0)).clamp(0.0, 1.0) * s.scroll_max[i];
            return s.invalidate();
        }
        _ => {}
    }
    let hot = s.hit(x, y).map(|h| h.act.clone());
    let before = s.note_at();
    s.mouse = Some((x, y));
    if hot != s.hot || before != s.note_at() {
        s.hot = hot;
        s.invalidate();
        let mut t = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: s.hwnd,
            dwHoverTime: 0,
        };
        let _ = unsafe { TrackMouseEvent(&mut t) };
    }
}

fn mouse_down(app: &mut App, lp: LPARAM) {
    end_naming(app, true); // clicar fora do campo confirma o nome
    let Some(s) = &mut app.settings else { return };
    let (x, y) = point(s, lp);
    s.show_focus = false;
    unsafe {
        let _ = SetFocus(Some(s.hwnd));
    }
    let Some(act) = s.hit(x, y).map(|h| h.act.clone()) else { return s.invalidate() };
    s.focus = Some(act.clone());
    if let Act::Slide(_) | Act::Scroll(_) = act {
        if let Act::Scroll(i) = act {
            s.grab = y - thumb(s, i).y;
        }
        s.drag = Some(act.clone());
        unsafe { SetCapture(s.hwnd) };
        if let Act::Slide(which) = act {
            slide_to(app, which, x);
        }
        return;
    }
    run(app, act);
}

fn mouse_up(app: &mut App) {
    let Some(s) = &mut app.settings else { return };
    if let Some(act) = s.drag.take() {
        s.invalidate();
        let _ = unsafe { ReleaseCapture() };
        if let Act::Slide(_) = act {
            app.save_all();
        }
    }
}

fn wheel(app: &mut App, wp: WPARAM, lp: LPARAM) {
    let Some(s) = &mut app.settings else { return };
    if !matches!(s.tab, Tab::Coins | Tab::Alarm) {
        return;
    }
    let mut p = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: (lp.0 >> 16 & 0xFFFF) as i16 as i32 };
    let _ = unsafe { ScreenToClient(s.hwnd, &mut p) };
    let i = usize::from(s.tab == Tab::Coins && p.x as f32 / s.scale > search_box().x);
    let notches = (wp.0 >> 16) as i16 as f32 / 120.0;
    s.scroll[i] = (s.scroll[i] - notches * 96.0).clamp(0.0, s.scroll_max[i]);
    s.hot = None;
    s.invalidate();
}

/// Devolve true se a janela deve fechar.
fn key_down(app: &mut App, vk: u16) -> bool {
    let Some(s) = &mut app.settings else { return false };
    let pos = s.focus.as_ref().and_then(|f| s.hits.iter().position(|h| h.act == *f));
    let n = s.hits.len();
    let act = pos.map(|i| s.hits[i].act.clone());
    match VIRTUAL_KEY(vk) {
        VK_ESCAPE => return true,
        VK_TAB if n > 0 => {
            let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let next = match pos {
                Some(i) if back => i.checked_sub(1),
                Some(i) => Some(i + 1).filter(|i| *i < n),
                None => Some(if back { n - 1 } else { 0 }),
            };
            s.show_focus = true;
            match next {
                Some(i) => s.focus = Some(s.hits[i].act.clone()),
                None if s.field().is_some() => {
                    s.focus = None;
                    let _ = unsafe { SetFocus(Some(s.edit)) };
                }
                None => s.focus = Some(s.hits[if back { n - 1 } else { 0 }].act.clone()),
            }
            s.invalidate();
        }
        VK_SPACE | VK_RETURN => {
            if let Some(act) = act {
                s.show_focus = true;
                run(app, act);
            }
        }
        k @ (VK_LEFT | VK_RIGHT) => {
            if let Some(Act::Slide(which)) = act {
                let step = if k == VK_LEFT { -5 } else { 5 };
                let now = if which == Slider::Opacity { app.cfg.opacity } else { app.cfg.scale };
                slide(app, which, now + step, true);
            }
        }
        k @ (VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT) if s.tab == Tab::Coins => {
            let step = match k {
                VK_UP => -48.0,
                VK_DOWN => 48.0,
                VK_PRIOR => -336.0,
                _ => 336.0,
            };
            s.scroll[1] = (s.scroll[1] + step).clamp(0.0, s.scroll_max[1]);
            s.invalidate();
        }
        _ => {}
    }
    false
}

fn naming(app: &App) -> bool {
    app.settings.as_ref().is_some_and(|s| s.naming.is_some())
}

unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
            VK_TAB => {
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                with_app(|a| {
                    end_naming(a, true);
                    if let Some(s) = &mut a.settings {
                        s.show_focus = true;
                        let at = if back { s.hits.last() } else { s.hits.first() };
                        s.focus = at.map(|h| h.act.clone());
                        let _ = unsafe { SetFocus(Some(s.hwnd)) };
                        s.invalidate();
                    }
                });
                return LRESULT(0);
            }
            VK_ESCAPE => {
                if with_app(|a| naming(a) && { end_naming(a, false); true }) == Some(true) {
                    return LRESULT(0);
                }
                if unsafe { GetWindowTextLengthW(hwnd) } > 0 {
                    let _ = unsafe { SetWindowTextW(hwnd, None) };
                } else if let Ok(parent) = unsafe { GetParent(hwnd) } {
                    let _ = unsafe { PostMessageW(Some(parent), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
                return LRESULT(0);
            }
            VK_RETURN => {
                with_app(|a| {
                    if naming(a) {
                        return end_naming(a, true);
                    }
                    if a.settings.as_ref().is_some_and(|s| s.tab == Tab::Alarm) {
                        return run(a, Act::AlarmAdd);
                    }
                    let searching = a.settings.as_ref().filter(|s| !s.query.is_empty());
                    if let Some(coin) = searching.and_then(|s| s.first_match.clone()) {
                        run(a, Act::Toggle(coin));
                    }
                });
                return LRESULT(0);
            }
            k @ (VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT) => {
                with_app(|a| key_down(a, k.0));
                return LRESULT(0);
            }
            _ => {}
        },
        // Sem isto o campo apita em Tab, Enter e Esc.
        WM_CHAR if matches!(wp.0, 9 | 13 | 27) => return LRESULT(0),
        WM_SETFOCUS | WM_KILLFOCUS => {
            if let Ok(parent) = unsafe { GetParent(hwnd) } {
                let _ = unsafe { InvalidateRect(Some(parent), None, false) };
            }
        }
        _ => {}
    }
    let old: WNDPROC = unsafe { std::mem::transmute(EDIT_PROC.get()) };
    unsafe { CallWindowProcW(old, hwnd, msg, wp, lp) }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            with_app(|a| paint(a, hdc));
            let _ = unsafe { EndPaint(hwnd, &ps) };
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_CTLCOLOREDIT => {
            let (brush, text, bg) = EDIT_COLORS.get();
            let hdc = HDC(wp.0 as *mut _);
            unsafe {
                SetTextColor(hdc, text);
                SetBkColor(hdc, bg);
            }
            return LRESULT(brush.0 as isize);
        }
        WM_COMMAND if (wp.0 >> 16) as u32 == EN_CHANGE => {
            let mut text = [0u16; 160];
            let n = unsafe { GetWindowTextW(HWND(lp.0 as *mut _), &mut text) } as usize;
            with_app(|a| {
                if let Some(s) = &mut a.settings {
                    let text = String::from_utf16_lossy(&text[..n]);
                    match s.field() {
                        Some(Field::Name(_)) => s.draft = text,
                        Some(Field::Price) => s.price = text,
                        _ => {
                            s.query = text;
                            s.scroll[1] = 0.0;
                            s.more = [false; 2];
                            unsafe { SetTimer(Some(hwnd), T_SEARCH, 450, None) };
                        }
                    }
                    s.invalidate();
                }
            });
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == T_SEARCH => {
            let _ = unsafe { KillTimer(Some(hwnd), T_SEARCH) };
            with_app(search_tokens);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            with_app(|a| mouse_move(a, lp));
        }
        WM_MOUSELEAVE => {
            with_app(|a| {
                if let Some(s) = &mut a.settings {
                    s.hot = None;
                    s.mouse = None;
                    s.invalidate();
                }
            });
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            with_app(|a| mouse_down(a, lp));
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            with_app(mouse_up);
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            let hand = with_app(|a| {
                a.settings.as_ref().is_some_and(|s| {
                    wp.0 == s.hwnd.0 as usize && s.hot.as_ref().is_some_and(|h| !matches!(h, Act::Scroll(_)))
                })
            });
            if hand == Some(true) {
                unsafe { SetCursor(LoadCursorW(None, IDC_HAND).ok()) };
                return LRESULT(1);
            }
        }
        WM_MOUSEWHEEL => {
            with_app(|a| wheel(a, wp, lp));
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            if with_app(|a| key_down(a, wp.0 as u16)) == Some(true) {
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            return LRESULT(0);
        }
        WM_SETTINGCHANGE => {
            with_app(|a| {
                if let Some(s) = &mut a.settings {
                    if s.light != windows_uses_light() {
                        s.apply_system_theme();
                    }
                }
            });
        }
        WM_CLOSE => {
            with_app(|a| end_naming(a, true));
        }
        WM_NCDESTROY => {
            with_app(App::settings_closed);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Desenha uma aba fora da tela, com dados reais do estado. `query` vai para o
/// campo de texto da aba; "?" mantém uma pergunta aberta.
#[cfg(feature = "foto")]
pub fn snapshot(app: &mut App, tab: Tab, light: bool, query: &str, scale: Option<f32>) -> Option<Canvas> {
    if app.settings.is_none() {
        app.settings = create(tab).ok().map(Box::new);
    }
    let mut s = app.settings.take()?;
    let asked = s.confirm.take();
    s.set_tab(tab);
    let normal = s.scale;
    s.scale = scale.unwrap_or(normal);
    s.light = light;
    s.query = query.into();
    s.price = query.into();
    if query == "?" {
        s.confirm = asked;
    }
    let cv = Canvas::new(&app.gfx, (W * s.scale).ceil() as i32, (H * s.scale).ceil() as i32, s.scale, true).ok()?;
    // Duas passadas: a primeira descobre o tamanho das listas.
    let _ = draw(app, &mut s, &cv);
    let _ = draw(app, &mut s, &cv);
    s.scale = normal;
    app.settings = Some(s);
    Some(cv)
}

#[cfg(feature = "foto")]
pub fn snapshot_mouse(app: &mut App, at: Option<(f32, f32)>) {
    if let Some(s) = &mut app.settings {
        s.mouse = at;
    }
}

/// Deixa aberta a pergunta de troca para o primeiro perfil que não está em uso.
#[cfg(feature = "foto")]
pub fn snapshot_confirm(app: &mut App) {
    let other = app.cfg.profiles.iter().find(|p| **p != app.cfg.profile).cloned();
    if let (Some(s), Some(p)) = (&mut app.settings, other) {
        s.confirm = Some(Act::Profile(p));
    }
}

/// O campo de texto é uma janela do Windows e não sai no desenho.
#[cfg(feature = "foto")]
fn draw_field(ui: &mut Ui) {
    let (r, pad, text, cue) = match ui.s.field() {
        Some(Field::Price) => (price_box(), 13.0, ui.s.price.clone(), t("Value", "Valor", "Valor")),
        Some(Field::Search) => (search_box(), 34.0, ui.s.query.clone(), t("Name, code or contract (CA)", "Nombre, código o contrato (CA)", "Nome, código ou contrato (CA)")),
        _ => return,
    };
    let (text, rgb) = if text.is_empty() { (cue, ui.p.muted) } else { (text.as_str(), ui.p.text) };
    ui.put(text, 14.0, REGULAR, r.x + pad, r.mid(), r.w - pad - 10.0, rgb);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::mix;

    #[test]
    fn reorder_respects_the_ends() {
        let mut v: Vec<String> = ["A", "B", "C"].map(String::from).into();
        swap(&mut v, "A", -1);
        swap(&mut v, "C", 1);
        swap(&mut v, "X", 1);
        assert_eq!(v, ["A", "B", "C"]);
        swap(&mut v, "C", -1);
        assert_eq!(v, ["A", "C", "B"]);
    }

    #[test]
    fn every_tab_has_a_place_in_both_modes() {
        for tab in [Tab::Coins, Tab::Basic, Tab::Look, Tab::Behavior, Tab::Alarm, Tab::Profiles, Tab::About] {
            for advanced in [false, true] {
                assert!(Tab::list(advanced).contains(&tab.fit(advanced)));
            }
        }
        assert_eq!((Tab::Behavior.fit(false), Tab::Basic.fit(true)), (Tab::Basic, Tab::Look));
    }

    #[test]
    fn muted_text_stands_out_on_every_surface() {
        for p in [&LIGHT, &DARK] {
            for bg in [p.bg, p.side, p.card, mix(p.card, p.ink, 0.065)] {
                let gap = (crate::theme::luminance(p.muted) - crate::theme::luminance(bg)).abs();
                assert!(gap > 0.35, "{bg:06X}: {gap}");
            }
        }
    }
}
