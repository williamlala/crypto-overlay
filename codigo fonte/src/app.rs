//! Janela do overlay, modos, bandeja, menu e agenda de consultas.

use crate::alarm::{self, State};
use crate::alert::{Alert, Line};
use crate::config::{self, profile_section, Config, Place, FIRST_PROFILE, MAX_COINS, MAX_PROFILES};
use crate::format::{self, Locale};
use crate::gfx::{Canvas, Gfx};
use crate::ini::Ini;
use crate::lang::{self, t};
use crate::market::{chain_name, contract, is_token, key, label, long_address, CatalogItem, Fiat, Pair, Quote, Rates, Token};
use crate::net::{Event, Net, Request, Source};
use crate::settings::{self, Settings};
use crate::taskbar::{self, Dock, Side};
use crate::theme::{luminance, Theme, AUTO};
use crate::view::{self, View};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::time::SystemTime;
use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::{RegisterPowerSettingNotification, POWERBROADCAST_SETTING};
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_HOVER, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("CryptoOverlay.v3");
const WM_TRAY: u32 = WM_APP + 1;
const WM_NET: u32 = WM_APP + 2;
pub const WM_OPEN_SETTINGS: u32 = WM_APP + 3;

const T_PRICES: usize = 1;
const T_GUARD: usize = 2;
const T_GUARD_SOON: usize = 3;
const T_TRAY_HOVER: usize = 4;
const T_TRIM: usize = 5;
const T_SCREEN: usize = 6;
const T_DOCK: usize = 7;
const T_ALARM: usize = 8;
const T_PEEK: usize = 9;

const HISTORY_MS: u64 = 15 * 60_000;
const HIDDEN_INTERVAL_MS: u32 = 60_000;
/// Com alarme ligado: overlay escondido, e tela apagada ou sessão bloqueada.
const HIDDEN_ALARM_MS: u32 = 15_000;
const PAUSED_ALARM_MS: u32 = 30_000;
/// A Jupiter aceita poucas consultas por segundo de quem não tem chave.
const TOKEN_MS: u64 = 4_500;
/// Depois disso sem notícia, o preço de um token some em vez de enganar.
const TOKEN_OLD_MS: u64 = 90_000;
const BLINK_MS: u64 = 12_000;
const SOUND_MS: u64 = 30_000;
const TRAY_ID: u32 = 1;
/// Enter ou espaço no ícone, pelo teclado.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
/// Itens de menu dos perfis, um número para cada.
const PROFILE_ID: usize = 100;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}
// Lidos dentro do procedimento da janela mesmo quando APP está em uso.
static LOCKED: AtomicBool = AtomicBool::new(false);
static HWND_OVERLAY: AtomicIsize = AtomicIsize::new(0);

/// Acesso ao estado. Mensagens reentrantes (enviadas por uma chamada feita
/// durante outro acesso) recebem None e seguem para o tratamento padrão.
pub fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

pub fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

#[derive(Clone)]
pub struct Row {
    pub coin: String,
    closes: Vec<f32>,
    history_at: Option<u64>,
}

/// Tudo que decide o desenho na barra: conteúdo, cores dela, escala, mouse e
/// largura da janela.
type DockView = (View, Vec<u32>, i32, bool, i32);

pub struct App {
    pub hwnd: HWND,
    pub gfx: Gfx,
    pub cfg: Config,
    pub themes: Vec<Theme>,
    pub ini: Ini,
    pub ini_path: PathBuf,
    ini_time: Option<SystemTime>,
    net: Net,
    rows: Vec<Row>,
    /// Último preço em dólar de cada moeda, com a hora em que chegou.
    known: Vec<(String, Pair, u64)>,
    rates: Rates,
    pub source: Option<Source>,
    pub last_ok: Option<u64>,
    pub last_error: String,
    in_flight: bool,
    again: bool,
    failures: u32,
    next_try: u64,
    token_busy: bool,
    token_next: u64,
    token_ok: Option<u64>,
    token_failures: u32,
    history_busy: bool,
    pub catalog: Vec<CatalogItem>,
    pub catalog_busy: bool,
    /// Resultado da busca na Solana e nas outras redes, com o texto que gerou
    /// cada um. Sem lista: falhou.
    pub found: [Option<(String, Option<Vec<Token>>)>; 2],
    alert: Option<Alert>,
    /// Moedas com alarme tocando e quando ele começou.
    ringing: Vec<String>,
    rang_at: u64,
    sounding: bool,
    last_view: Option<(View, f32)>,
    canvas: Option<Canvas>,
    /// Presente só enquanto o overlay está dentro da barra de tarefas.
    dock: Option<Dock>,
    dock_view: Option<DockView>,
    /// A configuração mudou: a largura na barra pode encolher à vontade.
    dock_fresh: bool,
    dragging: bool,
    tray_hover: bool,
    /// Mouse sobre o overlay solto, à espera ou já com os contratos à vista.
    near: bool,
    peek: bool,
    /// Ícone que abriu a dica, quando não foi o próprio lugar dos preços.
    hint_at: Option<RECT>,
    display_off: bool,
    session_locked: bool,
    hook: Option<HWINEVENTHOOK>,
    taskbar_created: u32,
    tray_on: bool,
    /// O menu está na tela. A janela do overlay é dona dele: escondê-la o
    /// fecharia, e subi-la o cobriria.
    menu_open: bool,
    icon: HICON,
    pub settings: Option<Box<Settings>>,
}

pub fn start(ini_path: PathBuf, legacy: Option<PathBuf>, title: &str) -> Result<()> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            CLASS,
            &HSTRING::from(title),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(inst),
            None,
        )?;
        HWND_OVERLAY.store(hwnd.0 as isize, Relaxed);
        // Continua à vista no "espiar a área de trabalho".
        let yes = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_EXCLUDED_FROM_PEEK, &yes as *const _ as *const _, 4);

        let source = if ini_path.exists() { Some(ini_path.clone()) } else { legacy.filter(|p| p.exists()) };
        let ini = source.and_then(|p| Ini::load(&p).ok()).unwrap_or_default();
        let cfg = Config::from_ini(&ini);
        lang::set(cfg.lang);
        taskbar::repair();
        let small = GetSystemMetrics(SM_CXSMICON);
        let icon = LoadImageW(Some(inst), PCWSTR(1 as _), IMAGE_ICON, small, small, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default();
        let net = Net::start(hwnd, WM_NET)
            .map_err(|e| windows::core::Error::new(E_FAIL, e.to_string()))?;

        let mut app = App {
            hwnd,
            gfx: Gfx::new()?,
            themes: config::themes(&ini),
            cfg,
            ini,
            ini_time: None,
            ini_path,
            net,
            rows: vec![],
            known: vec![],
            rates: vec![],
            source: None,
            last_ok: None,
            last_error: String::new(),
            in_flight: false,
            again: false,
            failures: 0,
            next_try: 0,
            token_busy: false,
            token_next: 0,
            token_ok: None,
            token_failures: 0,
            history_busy: false,
            catalog: vec![],
            catalog_busy: false,
            found: [None, None],
            alert: None,
            ringing: vec![],
            rang_at: 0,
            sounding: false,
            last_view: None,
            canvas: None,
            dock: None,
            dock_view: None,
            dock_fresh: true,
            dragging: false,
            tray_hover: false,
            near: false,
            peek: false,
            hint_at: None,
            display_off: false,
            session_locked: false,
            hook: None,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            tray_on: false,
            menu_open: false,
            icon,
            settings: None,
        };
        // Completa o arquivo com as chaves novas sem tocar nas que já existem.
        app.save_all();
        app.sync_rows();
        app.sync_dock();
        let _ = RegisterPowerSettingNotification(
            HANDLE(hwnd.0),
            &GUID_SESSION_DISPLAY_STATUS,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        let _ = WTSRegisterSessionNotification(hwnd, 0);
        app.request_prices();
        app.request_tokens();
        SetTimer(Some(hwnd), T_TRIM, 5000, None);
        eco(true);
        APP.with(|a| *a.borrow_mut() = Some(app));
    }
    Ok(())
}

/// EcoQoS: o Windows usa os núcleos econômicos e o relógio baixo.
fn eco(on: bool) {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
    };
    unsafe {
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const _,
            size_of_val(&state) as u32,
        );
    }
}

impl App {
    // ---------- configuração ----------

    pub fn update(&mut self, change: impl FnOnce(&mut Config)) {
        self.update_live(change, true);
    }

    /// `save` falso serve ao arrasto dos controles deslizantes: aplica na hora
    /// e deixa a gravação para quando o botão for solto.
    pub fn update_live(&mut self, change: impl FnOnce(&mut Config), save: bool) {
        let old = self.cfg.clone();
        change(&mut self.cfg);
        if self.cfg != old {
            self.apply(&old);
        }
        if save {
            self.save_all();
        }
    }

    fn apply(&mut self, old: &Config) {
        let new = self.cfg.clone();
        lang::set(new.lang);
        self.dock_fresh = true;
        if new.coins != old.coins || new.fiat != old.fiat || new.alarms != old.alarms {
            self.sync_rows();
            (self.next_try, self.token_next) = (0, 0);
            self.request_prices();
            self.request_tokens();
        }
        if new.interval_ms != old.interval_ms || new.alarms != old.alarms {
            self.arm_prices();
        }
        if new.shadow != old.shadow || new.locked != old.locked {
            self.apply_styles();
        }
        if !new.alarm_sound && std::mem::take(&mut self.sounding) {
            alarm::silence();
        }
        if new.taskbar != old.taskbar {
            self.tray_hover = false;
            self.sync_dock();
        } else if new.only_tray != old.only_tray {
            self.tray_hover = false;
            self.arm_prices();
            self.apply_visibility();
            self.apply_guard();
        }
        self.redraw();
        self.apply_tray();
        if let Some(s) = &mut self.settings {
            if new.advanced != old.advanced {
                s.mode_changed(new.advanced);
            }
            if new.lang != old.lang {
                s.apply_language();
            }
        }
        self.request_history();
        self.refresh_settings();
    }

    pub fn save_all(&mut self) {
        self.save_with(|_, _| {});
    }

    /// Relê o arquivo antes de gravar para não desfazer edições feitas à mão.
    /// O que `edit` fizer entra na mesma gravação.
    fn save_with(&mut self, edit: impl FnOnce(&mut Config, &mut Ini)) {
        if let Ok(disk) = Ini::load(&self.ini_path) {
            self.ini = disk;
        }
        let before = self.ini.clone();
        edit(&mut self.cfg, &mut self.ini);
        self.cfg.write(&mut self.ini);
        if self.ini != before || !self.ini_path.exists() {
            if let Err(e) = self.ini.save(&self.ini_path) {
                self.last_error = format!("{}: {e}", t("settings not saved", "ajustes no guardados", "configuração não salva"));
            }
        }
        self.ini_time = modified(&self.ini_path);
    }

    fn reload_if_edited(&mut self) {
        let time = modified(&self.ini_path);
        if time.is_none() || time == self.ini_time {
            return;
        }
        self.ini_time = time;
        let Ok(ini) = Ini::load(&self.ini_path) else { return };
        let old = self.cfg.clone();
        self.cfg = Config::from_ini(&ini);
        // Trocar o nome em uso à mão gravaria um perfil por cima do outro.
        (self.cfg.profile, self.cfg.profiles) = (old.profile.clone(), old.profiles.clone());
        self.themes = config::themes(&ini);
        self.ini = ini;
        self.last_view = None;
        self.apply(&old);
    }

    pub fn theme(&self) -> Theme {
        let id = if self.cfg.theme.eq_ignore_ascii_case(AUTO) {
            if windows_uses_light() { "Light" } else { "Dark" }
        } else {
            self.cfg.theme.as_str()
        };
        self.themes.iter().find(|t| t.id.eq_ignore_ascii_case(id)).unwrap_or(&self.themes[0]).clone()
    }

    pub fn toggle_coin(&mut self, coin: &str) {
        self.update(|c| {
            if let Some(i) = c.coins.iter().position(|x| key(x) == key(coin)) {
                if c.coins.len() > 1 {
                    c.coins.remove(i);
                }
            } else if c.coins.len() < MAX_COINS {
                c.coins.push(coin.to_owned());
            }
        });
    }

    // ---------- perfis ----------

    /// Guarda o perfil em uso e passa para outro.
    pub fn switch_profile(&mut self, name: &str) {
        if name == self.cfg.profile || !self.cfg.profiles.iter().any(|p| p == name) {
            return;
        }
        let old = self.cfg.clone();
        self.save_with(|cfg, ini| {
            *cfg = old.stored(ini, name);
            old.stash(ini, &old.profile);
            ini.remove(&profile_section(name));
        });
        self.apply(&old);
    }

    /// Começa como cópia do atual, já em uso.
    pub fn new_profile(&mut self) -> Option<String> {
        let n = self.cfg.profiles.len();
        if n >= MAX_PROFILES {
            return None;
        }
        let word = t("Profile", "Perfil", "Perfil");
        let free = |i| Some(format!("{word} {i}")).filter(|s| self.cfg.free_name(s, None).as_ref() == Some(s));
        let name = (n + 1..=2 * MAX_PROFILES).find_map(free)?;
        self.save_with(|cfg, ini| {
            cfg.stash(ini, &cfg.profile);
            cfg.profiles.push(name.clone());
            cfg.profile = name.clone();
        });
        self.refresh_settings();
        Some(name)
    }

    pub fn rename_profile(&mut self, from: &str, to: &str) {
        let Some(new) = self.cfg.free_name(to, Some(from)) else { return };
        if new == from || to.trim() == profile_label(from) {
            return;
        }
        self.save_with(|cfg, ini| {
            let Some(p) = cfg.profiles.iter_mut().find(|p| *p == from) else { return };
            *p = new.clone();
            if cfg.profile == from {
                cfg.profile = new;
            } else {
                let kept = cfg.stored(ini, from);
                ini.remove(&profile_section(from));
                kept.stash(ini, &new);
            }
        });
        self.refresh_settings();
    }

    pub fn delete_profile(&mut self, name: &str) {
        let Some(i) = self.cfg.profiles.iter().position(|p| p == name) else { return };
        if self.cfg.profiles.len() < 2 {
            return;
        }
        if self.cfg.profile == name {
            let next = self.cfg.profiles[if i > 0 { i - 1 } else { 1 }].clone();
            self.switch_profile(&next);
        }
        self.save_with(|cfg, ini| {
            cfg.profiles.retain(|p| p != name);
            ini.remove(&profile_section(name));
        });
        self.refresh_settings();
    }

    // ---------- preços ----------

    fn sync_rows(&mut self) {
        let mut old = std::mem::take(&mut self.rows);
        self.rows = self
            .cfg
            .coins
            .iter()
            .map(|c| match old.iter().position(|r| r.coin == *c) {
                Some(i) => old.swap_remove(i),
                None => Row { coin: c.clone(), closes: vec![], history_at: None },
            })
            .collect();
    }

    fn paused(&self) -> bool {
        self.display_off || self.session_locked
    }

    fn visible(&self) -> bool {
        !(self.cfg.only_tray || self.dock.is_some()) || self.tray_hover
    }

    /// Há alarme ligado: os preços precisam continuar chegando.
    fn armed(&self) -> bool {
        self.cfg.alarms.iter().any(|a| a.state == State::On)
    }

    fn arm_prices(&self) {
        unsafe {
            let armed = self.armed();
            if self.paused() && !armed {
                let _ = KillTimer(Some(self.hwnd), T_PRICES);
                return;
            }
            let mut every = self.cfg.interval_ms;
            if self.paused() {
                every = every.max(PAUSED_ALARM_MS);
            } else if !self.visible() && self.dock.is_none() {
                every = every.max(if armed { HIDDEN_ALARM_MS } else { HIDDEN_INTERVAL_MS });
            }
            // A folga deixa o Windows juntar este despertar com outros.
            let slack = (every / 5).clamp(100, 1500);
            SetCoalescableTimer(Some(self.hwnd), T_PRICES, every, None, slack);
        }
    }

    /// Moedas a consultar, da Binance ou de token: as do overlay e as que têm
    /// alarme ligado. Sem repetição, pela chave.
    fn wanted(&self, tokens: bool) -> Vec<String> {
        let alarms = self.cfg.alarms.iter().filter(|a| a.state == State::On).map(|a| &a.coin);
        let mut out: Vec<String> = vec![];
        for c in self.cfg.coins.iter().chain(alarms).filter(|c| is_token(c) == tokens) {
            if !out.iter().any(|x| x == key(c)) {
                out.push(key(c).to_owned());
            }
        }
        out
    }

    pub fn request_prices(&mut self) {
        if self.in_flight {
            self.again = true;
            return;
        }
        let mut fiats = vec![self.cfg.fiat];
        for a in &self.cfg.alarms {
            if a.state == State::On && !fiats.contains(&a.fiat) {
                fiats.push(a.fiat);
            }
        }
        self.in_flight = true;
        self.net.send(Request::Quotes { coins: self.wanted(false), fiats, timeout_ms: self.cfg.timeout_ms });
    }

    fn request_tokens(&mut self) {
        let now = now_ms();
        if self.token_busy || now < self.token_next {
            return;
        }
        let tokens = self.wanted(true);
        if !tokens.is_empty() {
            self.token_busy = true;
            self.token_next = now + TOKEN_MS;
            self.net.send(Request::Tokens(tokens));
        }
    }

    /// Preço e variação de uma moeda no dinheiro pedido.
    pub fn value(&self, coin: &str, fiat: Fiat) -> Option<(f64, Option<f64>)> {
        let (_, usd, at) = self.known.iter().find(|k| k.0 == key(coin))?;
        if is_token(coin) && now_ms() - at > TOKEN_OLD_MS.max(self.cfg.interval_ms as u64 * 3) {
            return None;
        }
        let rate = if fiat == Fiat::Usd { Pair::ONE } else { self.rates.iter().find(|r| r.0 == fiat)?.1 };
        Some(usd.at(rate))
    }

    fn learn(&mut self, quotes: Vec<Quote>) {
        let now = now_ms();
        for q in quotes {
            self.known.retain(|k| k.0 != q.key);
            if let Some(usd) = q.usd {
                self.known.push((q.key, usd, now));
            }
        }
    }

    fn request_history(&mut self) {
        if !self.cfg.chart || self.history_busy || self.paused() {
            return;
        }
        let now = now_ms();
        let binance = self.source == Some(Source::Binance);
        let due = |r: &&mut Row| (binance || is_token(&r.coin)) && r.history_at.is_none_or(|t| now >= t);
        if let Some(r) = self.rows.iter_mut().find(due) {
            r.history_at = Some(now + HISTORY_MS);
            self.history_busy = true;
            self.net.send(Request::History(r.coin.clone()));
        }
    }

    /// Procura tokens pelo texto da busca das configurações. Um endereço "0x"
    /// não existe na Solana.
    pub fn search_tokens(&mut self, query: String) {
        for i in usize::from(query.starts_with("0x"))..2 {
            // O que já respondeu fica; só o que falhou é pedido de novo.
            if !self.found[i].as_ref().is_some_and(|f| f.0 == query && f.1.is_some()) {
                self.found[i] = None;
                self.net.send(Request::Search { query: query.clone(), others: i == 1 });
            }
        }
        self.refresh_settings();
    }

    pub fn request_catalog(&mut self) {
        if !self.catalog_busy {
            self.catalog_busy = true;
            self.net.send(Request::Catalog);
        }
    }

    fn tick(&mut self) {
        self.reload_if_edited();
        if self.in_flight {
            // Se o aviso da rede se perdeu, a resposta ainda está na fila.
            self.on_net();
        }
        if now_ms() >= self.next_try {
            self.request_prices();
        }
        self.request_tokens();
        if self.paused() {
            return; // só os alarmes estão acordados
        }
        if !self.tray_on {
            self.apply_tray(); // o Explorer podia não estar pronto na abertura
        }
        self.check_dock();
        self.redraw();
    }

    fn on_net(&mut self) {
        for e in self.net.drain() {
            match e {
                Event::Quotes { source, quotes, rates } => {
                    self.in_flight = false;
                    self.learn(quotes);
                    self.rates = rates;
                    self.source = Some(source);
                    self.last_ok = Some(now_ms());
                    self.failures = 0;
                    // A reserva devolve a tabela inteira: 15 s bastam.
                    self.next_try = if source == Source::Coinbase { now_ms() + 15_000 } else { 0 };
                }
                Event::Tokens(quotes) => {
                    self.token_busy = false;
                    self.learn(quotes);
                    self.token_ok = Some(now_ms());
                    self.token_failures = 0;
                }
                Event::TokensFailed(why) => {
                    self.token_busy = false;
                    self.last_error = why;
                    self.token_next = now_ms() + 15_000;
                    self.token_failures += 1;
                }
                Event::Found { query, others, tokens } => {
                    if self.settings.is_some() {
                        self.found[usize::from(others)] = Some((query, tokens));
                    }
                }
                Event::QuotesFailed(why) => {
                    self.in_flight = false;
                    self.last_error = why;
                    self.next_try = now_ms() + (2000u64 << self.failures.min(5)).min(60_000);
                    self.failures += 1;
                }
                Event::History { coin, closes } => {
                    self.history_busy = false;
                    if let Some(r) = self.rows.iter_mut().find(|r| r.coin == coin) {
                        r.closes = closes;
                    }
                }
                Event::HistoryFailed { coin, busy } => {
                    self.history_busy = false;
                    if let Some(r) = self.rows.iter_mut().find(|r| r.coin == coin) {
                        r.history_at = Some(now_ms() + if busy && is_token(&coin) { 40_000 } else { 120_000 });
                    }
                }
                Event::Catalog(list) => {
                    self.catalog_busy = false;
                    // Resposta que chega com a janela já fechada não fica na memória.
                    if self.settings.is_some() {
                        self.catalog = list.unwrap_or_default();
                    }
                }
            }
        }
        if !self.in_flight && std::mem::take(&mut self.again) {
            self.request_prices();
        }
        self.request_history();
        self.check_alarms();
        self.redraw();
        self.refresh_settings();
    }

    pub fn stale(&self) -> bool {
        let limit = (self.cfg.interval_ms as u64 * 3).max(15_000);
        let old = |failures: u32, ok: Option<u64>| failures > 0 && ok.is_none_or(|t| now_ms() - t > limit);
        let has = |tokens: bool| self.cfg.coins.iter().any(|c| is_token(c) == tokens);
        (has(false) || self.cfg.fiat != Fiat::Usd) && old(self.failures, self.last_ok)
            || has(true) && old(self.token_failures, self.token_ok)
    }

    // ---------- alarmes ----------

    fn check_alarms(&mut self) {
        if !self.armed() {
            return;
        }
        let mut alarms = self.cfg.alarms.clone();
        let mut fired = vec![];
        for a in &mut alarms {
            if let Some((price, _)) = self.value(&a.coin, a.fiat) {
                if a.check(price) {
                    fired.push(self.alert_line(a, price));
                }
            }
        }
        if alarms != self.cfg.alarms {
            self.cfg.alarms = alarms;
            self.save_all();
        }
        if !fired.is_empty() {
            self.arm_prices();
            self.sound_alarm(fired);
        }
    }

    fn alert_line(&self, a: &alarm::Alarm, price: f64) -> Line {
        let money = |v: f64| format!("{} {}", a.fiat.sign(), format::price(v, false, self.cfg.locale));
        let how = if a.up == Some(true) { t("rose to", "subió a", "subiu para") } else { t("fell to", "cayó a", "caiu para") };
        let clock = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        Line {
            coin: a.coin.clone(),
            title: format!("{} {how} {}", label(&a.coin), money(a.target)),
            detail: format!("{} {} · {:02}:{:02}", t("Now", "Ahora", "Agora"), money(price), clock.wHour, clock.wMinute),
        }
    }

    fn sound_alarm(&mut self, lines: Vec<Line>) {
        self.rang_at = now_ms();
        if self.cfg.alarm_sound {
            alarm::ring(self.cfg.alarm_tone);
            self.sounding = true;
        }
        if self.cfg.alarm_visual {
            self.ringing.extend(lines.iter().map(|l| key(&l.coin).to_owned()));
            if self.alert.is_none() {
                self.alert = Alert::new().ok();
            }
            if let Some(a) = &mut self.alert {
                lines.into_iter().for_each(|l| a.push(l));
            }
        }
        unsafe { SetTimer(Some(self.hwnd), T_ALARM, 450, None) };
        self.alarm_tick();
        self.redraw();
        self.refresh_settings();
    }

    /// Mostra e toca um exemplo, com a primeira moeda do overlay.
    pub fn test_alarm(&mut self) {
        let coin = self.cfg.coins[0].clone();
        let price = self.value(&coin, self.cfg.fiat).map_or(1.0, |v| v.0);
        let sample = alarm::Alarm { up: Some(true), ..alarm::Alarm::new(&coin, price, self.cfg.fiat, None) };
        let line = self.alert_line(&sample, price);
        self.dismiss_alert();
        self.sound_alarm(vec![line]);
    }

    /// Pisca no começo e para o som depois de um tempo. O cartão fica.
    fn alarm_tick(&mut self) {
        let age = now_ms() - self.rang_at;
        if self.sounding && age >= SOUND_MS {
            alarm::silence();
            self.sounding = false;
        }
        let blinking = age < BLINK_MS;
        if let Some(a) = &self.alert {
            if blinking || age < BLINK_MS + 1000 {
                let monitor = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY) };
                let mut own = RECT::default();
                let _ = unsafe { GetWindowRect(self.hwnd, &mut own) };
                let (_, dpi) = self.home_monitor();
                let own = Some(own).filter(|_| self.visible());
                let lit = blinking && age / 450 % 2 == 0;
                a.show(&self.gfx, &self.theme(), dpi as f32 / 96.0, lit, monitor_info(monitor).rcWork, own);
            }
        }
        if !self.sounding && age >= BLINK_MS + 1000 {
            let _ = unsafe { KillTimer(Some(self.hwnd), T_ALARM) };
        }
    }

    pub fn is_ringing(&self) -> bool {
        self.sounding || self.alert.is_some()
    }

    pub fn dismiss_alert(&mut self) {
        let _ = unsafe { KillTimer(Some(self.hwnd), T_ALARM) };
        if std::mem::take(&mut self.sounding) {
            alarm::silence();
        }
        self.alert = None;
        self.ringing.clear();
        self.redraw();
        self.refresh_settings();
    }

    // ---------- desenho ----------

    fn build_view(&self) -> View {
        let c = &self.cfg;
        let peek = self.peek || self.tray_hover;
        let rows = self
            .rows
            .iter()
            .map(|r| {
                let value = self.value(&r.coin, c.fiat);
                let day = value.and_then(|v| v.1);
                let change = if c.change { day.map(|v| format::change(v, c.locale)) } else { None };
                // O histórico vem em dólar; em outra moeda só a forma interessa.
                let live = self.value(&r.coin, Fiat::Usd).filter(|_| c.fiat == Fiat::Usd).map(|v| v.0 as f32);
                let spark = view::quantize(&r.closes, live);
                let trend = match (day, spark.first(), spark.last()) {
                    (Some(v), ..) => format::change(v, Locale::Br).1,
                    (None, Some(a), Some(b)) => (*b as i8 - *a as i8).signum(),
                    _ => 0,
                };
                view::Row {
                    coin: r.coin.clone(),
                    sign: if value.is_some() { c.fiat.sign() } else { "" },
                    price: value.map_or("—".into(), |v| format::price(v.0, c.short, c.locale)),
                    change,
                    spark: if c.chart { spark } else { vec![] },
                    trend,
                    ringing: self.ringing.iter().any(|k| k == key(&r.coin)),
                    contract: contract(&r.coin).filter(|_| peek).map(|(c, a)| (chain_name(c), long_address(a))),
                }
            })
            .collect();
        let no_data = self.rows.iter().all(|r| self.value(&r.coin, c.fiat).is_none());
        View {
            rows,
            inline: c.inline && self.dock.is_none(),
            icons: c.icons,
            chart: c.chart,
            stale: self.stale(),
            message: (no_data && self.failures + self.token_failures > 0).then(|| t("No connection, retrying", "Sin conexión, reintentando", "Sem conexão, tentando de novo")),
            opacity: c.opacity,
            click_through: c.shadow || self.dock.is_some(),
            theme: self.theme(),
        }
    }

    /// Só desenha quando algo visível mudou.
    pub fn redraw(&mut self) {
        self.redraw_dock();
        if self.dragging || !self.visible() || self.paused() {
            return;
        }
        let (monitor, dpi) = self.home_monitor();
        let scale = dpi as f32 / 96.0 * self.cfg.scale as f32 / 100.0;
        let key = (self.build_view(), scale);
        if self.last_view.as_ref() != Some(&key) || self.canvas.is_none() {
            match view::render(&self.gfx, &key.0, scale, (monitor.right - monitor.left) as f32 / scale) {
                Ok(cv) => {
                    self.canvas = Some(cv);
                    self.last_view = Some(key);
                }
                Err(e) => {
                    self.last_error = format!("Direct2D: {}", e.message());
                    return;
                }
            }
        } else if self.placed() {
            return;
        }
        self.present(monitor);
    }

    /// Entra na barra, sai dela ou troca de lado, conforme a configuração. Sem
    /// barra compatível, o overlay continua flutuando.
    fn sync_dock(&mut self) {
        self.dock_view = None;
        self.dock_fresh = true;
        self.dock = None;
        if let Some(side) = self.cfg.taskbar {
            self.dock = Dock::attach(side, self.hwnd, T_DOCK, Some(dock_proc));
        }
        self.last_view = None;
        self.apply_styles();
        self.redraw();
        self.apply_visibility();
        self.apply_tray();
        self.apply_guard();
        self.arm_prices();
    }

    fn check_dock(&mut self) {
        let fine = self.dock.as_mut().is_some_and(Dock::check);
        if fine {
            if let Some(d) = &mut self.dock {
                d.sample();
            }
        } else if self.cfg.taskbar.is_some() {
            self.sync_dock();
        }
    }

    fn redraw_dock(&mut self) {
        if self.dock.is_none() || self.paused() {
            return;
        }
        let mut v = self.build_view();
        let Some(d) = &mut self.dock else { return };
        let (bar_w, bar_h, scale) = d.metrics();
        if d.ground.len() != bar_h as usize {
            d.sample();
        }
        if d.ground.len() != bar_h as usize {
            let plain = if uses_light(w!("SystemUsesLightTheme")) { 0xEEEEEE } else { 0x1C1C1C };
            d.ground = vec![plain; bar_h.max(1) as usize];
        }
        // Na abertura, espera preços e gráficos para ocupar o lugar de uma vez:
        // cada mudança de largura faria os ícones da barra andarem.
        let bare = v.rows.iter().any(|r| r.sign.is_empty()) || (v.chart && v.rows.iter().all(|r| r.spark.len() < 2));
        let left = (d.since + 4000).saturating_sub(now_ms());
        if d.width == 0 && bare && v.message.is_none() && left > 0 {
            unsafe { SetTimer(Some(self.hwnd), T_DOCK, left as u32 + 20, None) };
            return;
        }
        // Os contratos só cabem no cartão.
        v.rows.iter_mut().for_each(|r| r.contract = None);
        // As letras seguem a cor da barra, não o tema do overlay.
        let dark = luminance(d.ground[d.ground.len() / 2]) < 0.5;
        let id = if dark { "Dark" } else { "Light" };
        v.theme = Theme::builtin().into_iter().find(|t| t.id == id).unwrap_or(v.theme);
        v.message = None;
        let ground = |d: &Dock| if d.over_bar() { vec![] } else { d.ground.clone() };
        let mut key = (v, ground(d), (scale * 96.0) as i32, d.hot, d.span);
        if self.dock_view.as_ref() == Some(&key) && !self.dock_fresh {
            return;
        }
        let done = view::Bar::new(&self.gfx, &key.0, bar_h as f32 / scale, bar_w as f32 / scale * 0.42).and_then(|b| {
            let px = |v: f32| (v * scale).ceil() as i32;
            d.width = taskbar::settle(d.width, px(b.need), px(36.0), self.dock_fresh);
            d.plan();
            (key.1, key.4) = (ground(d), d.span);
            b.draw(&self.gfx, &key.0, scale, (d.span, bar_h), d.side, &key.1, d.hot)
        });
        match done {
            Ok(cv) => {
                blit(d.hwnd, &cv, None);
                d.place();
                self.dock_fresh = false;
                self.dock_view = Some(key);
            }
            Err(e) => self.last_error = format!("Direct2D: {}", e.message()),
        }
    }

    fn placed(&self) -> bool {
        let mut r = RECT::default();
        let Some(cv) = &self.canvas else { return false };
        let _ = unsafe { GetWindowRect(self.hwnd, &mut r) };
        let (monitor, _) = self.home_monitor();
        let at = self.position(monitor, cv.w, cv.h);
        (r.left, r.top, r.right - r.left, r.bottom - r.top) == (at.x, at.y, cv.w, cv.h)
    }

    fn present(&mut self, monitor: RECT) {
        let Some(cv) = &self.canvas else { return };
        let at = self.position(monitor, cv.w, cv.h);
        blit(self.hwnd, cv, Some(POINT { x: at.x, y: at.y }));
    }

    /// Monitor em que a posição salva cai (o mais próximo, se ele sumiu) e DPI.
    fn home_monitor(&self) -> (RECT, u32) {
        unsafe {
            if let Some(d) = &self.dock {
                let info = monitor_info(MonitorFromWindow(d.hwnd, MONITOR_DEFAULTTOPRIMARY));
                return (info.rcMonitor, (d.metrics().2 * 96.0) as u32);
            }
            let monitor = match self.cfg.place() {
                Some(p) => {
                    let r = RECT { left: p.x, top: p.y, right: p.x + p.w, bottom: p.y + p.h };
                    MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST)
                }
                None => MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
            };
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let info = monitor_info(monitor);
            (if self.cfg.place().is_some() { info.rcMonitor } else { info.rcWork }, dx)
        }
    }

    fn position(&self, m: RECT, w: i32, h: i32) -> Place {
        if let Some(d) = &self.dock {
            return beside(self.hint_at.unwrap_or(d.rect()), m, w, h);
        }
        anchor(self.cfg.place(), (m.left, m.top, m.right, m.bottom), w, h)
    }

    // ---------- modos ----------

    fn apply_styles(&self) {
        LOCKED.store(self.cfg.locked, Relaxed);
        if let Some(d) = &self.dock {
            d.ghost(self.cfg.shadow);
        }
        unsafe {
            let old = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            let new = if self.cfg.shadow || self.dock.is_some() { old | bit } else { old & !bit };
            if new != old {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new);
            }
        }
    }

    fn apply_visibility(&mut self) {
        if self.visible() {
            self.redraw();
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            self.raise();
        } else {
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }

    fn raise(&self) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let _ = unsafe { SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
    }

    /// Solto na tela, o overlay fica sempre acima da barra: um gancho só para
    /// troca de janela em primeiro plano e uma conferência lenta.
    fn apply_guard(&mut self) {
        unsafe {
            if !self.cfg.only_tray && self.dock.is_none() && !self.paused() {
                if self.hook.is_none() {
                    let h = SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        None,
                        Some(on_foreground),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    );
                    self.hook = (!h.0.is_null()).then_some(h);
                }
                SetCoalescableTimer(Some(self.hwnd), T_GUARD, 2000, None, 500);
                self.guard();
            } else {
                if let Some(h) = self.hook.take() {
                    let _ = UnhookWinEvent(h);
                }
                let _ = KillTimer(Some(self.hwnd), T_GUARD);
                let _ = KillTimer(Some(self.hwnd), T_GUARD_SOON);
            }
        }
    }

    /// Só reposiciona se uma barra de tarefas do mesmo monitor estiver na frente.
    fn guard(&self) {
        if self.dock.is_some() || self.menu_open || !self.visible() || self.paused() {
            return;
        }
        unsafe {
            if !IsWindowVisible(self.hwnd).as_bool() || IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.raise();
                return;
            }
            let mine = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut cur = self.hwnd;
            for _ in 0..500 {
                match GetWindow(cur, GW_HWNDPREV) {
                    Ok(h) if !h.0.is_null() => cur = h,
                    _ => break,
                }
                let mut name = [0u16; 32];
                let n = GetClassNameW(cur, &mut name) as usize;
                let name = String::from_utf16_lossy(&name[..n]);
                if (name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd")
                    && MonitorFromWindow(cur, MONITOR_DEFAULTTONEAREST) == mine
                {
                    self.raise();
                    return;
                }
            }
        }
    }

    // ---------- bandeja ----------

    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        if !self.cfg.only_tray && self.dock.is_none() {
            // Com o overlay fora da vista, a dica do ícone é ele próprio.
            d.uFlags |= NIF_SHOWTIP;
        }
        for (to, from) in d.szTip.iter_mut().zip("Crypto Overlay".encode_utf16()) {
            *to = from;
        }
        d
    }

    /// O ícone está sempre na bandeja: é o caminho que funciona em todo modo.
    fn apply_tray(&mut self) {
        let mut d = self.tray_data();
        unsafe {
            if self.tray_on {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
                return;
            }
            // O aviso de barra nova também chega numa troca de escala, com o
            // ícone ainda lá: aí não dá para adicionar, só atualizar.
            self.tray_on = Shell_NotifyIconW(NIM_ADD, &d).as_bool() || Shell_NotifyIconW(NIM_MODIFY, &d).as_bool();
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
        }
    }

    fn tray_rect(&self) -> Option<RECT> {
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ID,
            ..Default::default()
        };
        // Pergunta ao Explorer só quando há mesmo um ícone nosso lá.
        if self.tray_on { unsafe { Shell_NotifyIconGetRect(&id) }.ok() } else { None }
    }

    /// Mostra o overlay completo como dica, junto ao ícone ou aos preços.
    fn tray_enter(&mut self, from_icon: bool) {
        if self.menu_open {
            return;
        }
        if self.visible() {
            return self.peek_enter();
        }
        self.hint_at = if from_icon { self.tray_rect() } else { None };
        self.tray_hover = true;
        self.apply_visibility();
        self.arm_prices();
        if self.last_ok.is_none_or(|t| now_ms() - t > self.cfg.interval_ms as u64) {
            self.request_prices();
        }
        unsafe { SetTimer(Some(self.hwnd), T_TRAY_HOVER, 250, None) };
    }

    /// Roda apenas enquanto o overlay está aberto pela bandeja.
    fn tray_watch(&mut self) {
        let mut p = POINT::default();
        let over = unsafe {
            let _ = GetCursorPos(&mut p);
            let mut own = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut own);
            let own = match &self.dock {
                _ if self.cfg.shadow => RECT::default(),
                Some(d) => d.rect(),
                None => own,
            };
            PtInRect(&self.tray_rect().unwrap_or_default(), p).as_bool() || PtInRect(&own, p).as_bool()
        };
        if !over {
            self.hover_ended();
        }
    }

    /// O mouse chegou ao overlay solto, ou ao ícone dele: se ficar, aparecem os
    /// contratos dos tokens.
    fn peek_enter(&mut self) {
        if self.near || self.dragging || self.menu_open || self.dock.is_some() || !self.cfg.coins.iter().any(|c| is_token(c)) {
            return;
        }
        self.near = true;
        unsafe { SetTimer(Some(self.hwnd), T_PEEK, 300, None) };
    }

    /// Roda apenas enquanto o mouse está sobre o overlay solto.
    fn peek_watch(&mut self) {
        if self.dragging {
            return;
        }
        let (mut p, mut own) = (POINT::default(), RECT::default());
        let over = unsafe {
            let _ = GetCursorPos(&mut p);
            let _ = GetWindowRect(self.hwnd, &mut own);
            let own = !self.cfg.shadow && PtInRect(&own, p).as_bool();
            own || PtInRect(&self.tray_rect().unwrap_or_default(), p).as_bool()
        };
        let over = over && self.dock.is_none() && !self.menu_open;
        if !over {
            let _ = unsafe { KillTimer(Some(self.hwnd), T_PEEK) };
            self.near = false;
        }
        if self.peek != over {
            self.peek = over;
            self.redraw();
        }
    }

    fn hover_ended(&mut self) {
        let _ = unsafe { KillTimer(Some(self.hwnd), T_TRAY_HOVER) };
        if std::mem::take(&mut self.tray_hover) {
            self.apply_visibility();
            self.arm_prices();
        }
    }

    fn dock_hot(&mut self, on: bool) {
        if let Some(d) = &mut self.dock {
            if d.hot != on {
                d.hot = on;
                self.redraw_dock();
            }
        }
        if !on {
            self.hover_ended();
        }
    }

    // ---------- menu ----------

    fn build_menu(&self) -> Result<HMENU> {
        let c = &self.cfg;
        let on = |v: bool| if v { t("On", "Sí", "Ligado") } else { t("Off", "No", "Desligado") };
        let current = self.theme();
        let auto = c.theme.eq_ignore_ascii_case(AUTO);
        let theme = if auto { t("Automatic", "Automático", "Automático") } else { current.label() };
        let side = match c.taskbar {
            None => on(false),
            Some(Side::Left) => t("Left", "Izquierda", "Esquerda"),
            Some(Side::Center) => t("Center", "Centro", "Centro"),
            Some(Side::Right) => t("Right", "Derecha", "Direita"),
        };
        // Dentro da barra, o que só vale para o overlay solto fica apagado.
        let loose = if self.dock.is_some() { MF_GRAYED } else { MF_STRING };
        // No modo básico só entra o essencial, mais o que estiver ligado e
        // deixaria a pessoa sem saída.
        let full = c.advanced;
        unsafe {
            let m = CreatePopupMenu()?;
            let put = |m: HMENU, how, id: usize, text: String| AppendMenuW(m, how, id, &HSTRING::from(text));
            let add = |m, id, text| put(m, MF_STRING, id, text);
            if self.is_ringing() {
                add(m, 28, format!("🔕 {}", t("Stop the alarm", "Detener la alarma", "Parar o alarme")))?;
                AppendMenuW(m, MF_SEPARATOR, 0, None)?;
            }
            add(m, 10, format!("🪙 {}...", t("Coins and appearance", "Monedas y apariencia", "Moedas e aparência")))?;
            add(m, 19, format!("🧩 {}: {side}", t("Inside the taskbar", "Dentro de la barra de tareas", "Dentro da barra de tarefas")))?;
            add(m, 27, format!("🔔 {}...", t("Alarm", "Alarma", "Alarme")))?;
            if full || c.profiles.len() > 1 {
                let list = CreatePopupMenu()?;
                for (i, name) in c.profiles.iter().enumerate() {
                    let how = if *name == c.profile { MF_CHECKED } else { MF_STRING };
                    put(list, how, PROFILE_ID + i, profile_label(name).replace('&', "&&"))?;
                }
                if full {
                    AppendMenuW(list, MF_SEPARATOR, 0, None)?;
                    add(list, 26, t("Manage profiles...", "Administrar perfiles...", "Gerenciar perfis...").into())?;
                }
                let title = format!("👤 {}: {}", t("Profile", "Perfil", "Perfil"), profile_label(&c.profile).replace('&', "&&"));
                put(m, MF_POPUP, list.0 as usize, title)?;
            }
            AppendMenuW(m, MF_SEPARATOR, 0, None)?;
            if full || c.locked {
                let lock = if c.locked { t("🔒 Unlock", "🔒 Desbloquear", "🔒 Destravar") } else { t("🔓 Lock", "🔓 Bloquear", "🔓 Travar") };
                put(m, loose, 11, lock.into())?;
            }
            add(m, 12, format!("🎨 {} ({theme})", t("Change theme", "Cambiar tema", "Mudar tema")))?;
            if full {
                put(m, loose, 13, format!("📏 {}: {}", t("Inline mode", "Modo en línea", "Modo em linha"), on(c.inline)))?;
            }
            if full || c.shadow {
                put(m, MF_STRING, 14, format!("👻 {}: {}", t("Click-through", "Atravesar clics", "Atravessar cliques"), on(c.shadow)))?;
            }
            if full {
                add(m, 15, format!("🔳 {}: {}%", t("Transparency", "Transparencia", "Transparência"), 100 - c.opacity))?;
            }
            if full || c.only_tray {
                put(m, loose, 16, format!("🧲 {}: {}", t("Tray icon only", "Solo en la bandeja", "Somente na bandeja"), on(c.only_tray)))?;
            }
            add(m, 17, format!("❌ {}", t("Exit", "Salir", "Sair")))?;
            add(m, 18, format!("💸 {}...", t("Donate", "Donar", "Doar")))?;
            if !full {
                return Ok(m);
            }
            let more = CreatePopupMenu()?;
            let style = if c.short { t("Short", "Abreviado", "Abreviado") } else { t("Full", "Completo", "Completo") };
            add(more, 21, format!("💵 {}: {style}", t("Prices", "Precios", "Preços")))?;
            let numbers = if c.locale == Locale::Br { "1.234,56" } else { "1,234.56" };
            add(more, 22, format!("🌎 {}: {numbers}", t("Numbers", "Números", "Números")))?;
            add(more, 25, format!("💱 {}: {}", t("Prices in", "Precios en", "Preços em"), c.fiat.code()))?;
            AppendMenuW(more, MF_SEPARATOR, 0, None)?;
            add(more, 23, format!("🔄 {}", t("Update now", "Actualizar ahora", "Atualizar agora")))?;
            add(more, 24, format!("📝 {} config.ini", t("Open", "Abrir", "Abrir")))?;
            let title = format!("⚙️ {}...", t("More options", "Más opciones", "Mais opções"));
            put(m, MF_POPUP, more.0 as usize, title)?;
            Ok(m)
        }
    }

    fn command(&mut self, id: i32) {
        match id {
            10 => settings::open(self, settings::Tab::Coins),
            11 => self.update(|c| c.locked = !c.locked),
            12 => {
                let mut ids: Vec<String> = self.themes.iter().map(|t| t.id.clone()).collect();
                ids.push(AUTO.into());
                let i = ids.iter().position(|t| t.eq_ignore_ascii_case(&self.cfg.theme)).unwrap_or(0);
                let next = ids.swap_remove((i + 1) % ids.len());
                self.update(|c| c.theme = next);
            }
            13 => self.update(|c| c.inline = !c.inline),
            14 => self.update(|c| c.shadow = !c.shadow),
            15 => self.update(|c| c.opacity = if c.opacity <= 0 { 100 } else { (c.opacity - 1) / 25 * 25 }),
            16 => self.update(|c| c.only_tray = !c.only_tray),
            17 => unsafe { PostQuitMessage(0) },
            18 => settings::open(self, settings::Tab::About),
            19 => self.update(|c| {
                c.taskbar = match c.taskbar {
                    None => Some(Side::Left),
                    Some(Side::Left) => Some(Side::Center),
                    Some(Side::Center) => Some(Side::Right),
                    Some(Side::Right) => None,
                }
            }),
            21 => self.update(|c| c.short = !c.short),
            22 => self.update(|c| c.locale = if c.locale == Locale::Br { Locale::Us } else { Locale::Br }),
            23 => {
                (self.next_try, self.token_next) = (0, 0);
                self.request_prices();
                self.request_tokens();
            }
            24 => self.open_ini(),
            25 => self.update(|c| {
                let all = crate::market::Fiat::ALL;
                let i = all.iter().position(|f| *f == c.fiat).unwrap_or(0);
                c.fiat = all[(i + 1) % all.len()];
            }),
            26 => settings::open(self, settings::Tab::Profiles),
            27 => settings::open(self, settings::Tab::Alarm),
            28 => self.dismiss_alert(),
            _ => {
                if let Some(name) = self.profile_of(id) {
                    self.switch_profile(&name);
                }
            }
        }
    }

    /// O perfil que um item do menu escolhe, se não for o que já está em uso.
    fn profile_of(&self, id: i32) -> Option<String> {
        let i = usize::try_from(id).ok()?.checked_sub(PROFILE_ID)?;
        self.cfg.profiles.get(i).filter(|p| **p != self.cfg.profile).cloned()
    }

    /// As mudanças entram sozinhas na consulta seguinte à gravação.
    pub fn open_ini(&mut self) {
        self.save_all();
        let _ = std::process::Command::new("notepad.exe").arg(&self.ini_path).spawn();
    }

    pub fn reset_place(&mut self) {
        self.update(|c| (c.normal, c.inline_place) = (None, None));
    }

    fn drag_ended(&mut self) {
        self.dragging = false;
        let mut r = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() {
            let p = Place { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
            self.update(|c| c.set_place(p));
        }
        self.redraw();
        self.guard();
    }

    fn refresh_settings(&self) {
        if let Some(s) = &self.settings {
            s.invalidate();
        }
    }

    pub fn settings_closed(&mut self) {
        self.settings = None;
        self.catalog = vec![];
        self.found = [None, None];
        eco(true);
        unsafe { SetTimer(Some(self.hwnd), T_TRIM, 1500, None) };
    }

    pub fn settings_opened(&self) {
        eco(false);
    }

    fn shutdown(&mut self) {
        if self.sounding {
            alarm::silence();
        }
        self.alert = None;
        self.dock = None; // devolve o espaço à barra
        if let Some(h) = self.hook.take() {
            let _ = unsafe { UnhookWinEvent(h) };
        }
        if self.tray_on {
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.tray_data()) };
        }
    }
}

/// Libera tudo ainda com o processo inteiro de pé. Deixar para o destrutor da
/// thread derruba o programa na saída: o Direct2D já não encontra os seus timers.
pub fn shutdown() {
    let app = APP.with(|a| a.take());
    if let Some(mut app) = app {
        app.shutdown();
        app.settings = None;
        app.canvas = None;
        unsafe {
            let _ = DestroyWindow(app.hwnd);
        }
    }
}

/// Mostra o desenho numa janela em camadas. Sem `at`, ela fica onde está.
pub fn blit(hwnd: HWND, cv: &Canvas, at: Option<POINT>) {
    let blend = BLENDFUNCTION { SourceConstantAlpha: 255, AlphaFormat: 1, ..Default::default() };
    let _ = unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            at.as_ref().map(|p| p as *const _),
            Some(&SIZE { cx: cv.w, cy: cv.h }),
            Some(cv.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    };
}

/// Lugar da dica: rente à barra de tarefas, alinhada ao overlay dentro dela.
fn beside(bar: RECT, m: RECT, w: i32, h: i32) -> Place {
    let gap = (bar.bottom - bar.top) / 6;
    let near_left = bar.left + bar.right < m.left + m.right;
    let x = if near_left { bar.left + gap } else { bar.right - gap - w };
    let y = if bar.top * 2 > m.top + m.bottom { bar.top - gap - h } else { bar.bottom + gap };
    Place { x: x.min(m.right - w).max(m.left), y: y.min(m.bottom - h).max(m.top), w, h }
}

/// O primeiro perfil tem nome fixo no arquivo e aparece no idioma escolhido.
pub fn profile_label(name: &str) -> &str {
    if name == FIRST_PROFILE { t("Default", "Predeterminado", "Padrão") } else { name }
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn monitor_info(m: HMONITOR) -> MONITORINFO {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(m, &mut info) };
    info
}

/// Encaixa um conteúdo `w`×`h` na posição salva. A borda mais próxima do canto
/// do monitor fica parada: o overlay cresce para dentro da tela.
fn anchor(saved: Option<Place>, m: (i32, i32, i32, i32), w: i32, h: i32) -> Place {
    let (left, top, right, bottom) = m;
    let axis = |pos: i32, len: i32, new: i32, lo: i32, hi: i32| {
        let far = (pos + len / 2) * 2 > lo + hi;
        let at = if far { pos + len - new } else { pos };
        at.min(hi - new).max(lo)
    };
    match saved {
        Some(p) => Place { x: axis(p.x, p.w, w, left, right), y: axis(p.y, p.h, h, top, bottom), w, h },
        None => Place { x: right - w - 24, y: bottom - h - 24, w, h },
    }
}

/// Ímã das bordas durante o arrasto.
fn snap(r: &mut RECT, areas: &[RECT], reach: i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    for a in areas {
        if (r.left - a.left).abs() <= reach {
            r.left = a.left;
        } else if (r.right - a.right).abs() <= reach {
            r.left = a.right - w;
        }
        if (r.top - a.top).abs() <= reach {
            r.top = a.top;
        } else if (r.bottom - a.bottom).abs() <= reach {
            r.top = a.bottom - h;
        }
        r.right = r.left + w;
        r.bottom = r.top + h;
    }
}

pub fn windows_uses_light() -> bool {
    uses_light(w!("AppsUseLightTheme"))
}

fn uses_light(value: PCWSTR) -> bool {
    let (mut v, mut len) = (1u32, 4u32);
    let _ = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut _ as *mut _),
            Some(&mut len),
        )
    };
    v != 0
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    // A barra sobe logo depois do evento; espera um instante e confere uma vez.
    let hwnd = HWND(HWND_OVERLAY.load(Relaxed) as *mut _);
    unsafe { SetTimer(Some(hwnd), T_GUARD_SOON, 70, None) };
}

fn show_menu(hwnd: HWND, x: i32, y: i32) {
    let ready = with_app(|a| {
        // A dica dá lugar ao menu antes de ele abrir.
        a.hover_ended();
        let menu = a.build_menu().ok().filter(|_| !a.menu_open)?;
        a.menu_open = true;
        Some(menu)
    });
    let Some(menu) = ready.flatten() else { return };
    // Fora do acesso ao estado: o menu tem um laço de mensagens próprio.
    let id = unsafe {
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, hwnd, None).0;
        let _ = DestroyMenu(menu);
        if GetForegroundWindow() == hwnd && !before.0.is_null() {
            let _ = SetForegroundWindow(before);
        }
        id
    };
    with_app(|a| {
        a.menu_open = false;
        a.guard();
        unsafe { SetTimer(Some(a.hwnd), T_TRIM, 1500, None) };
    });
    // Trocar de perfil muda tudo de uma vez: um clique errado no menu não basta.
    if let Some(name) = with_app(|a| a.profile_of(id)).flatten() {
        let ask = t("Switch to the profile \"{}\"?", "¿Cambiar al perfil \"{}\"?", "Mudar para o perfil \"{}\"?");
        let ask = HSTRING::from(ask.replace("{}", profile_label(&name)));
        let how = MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND;
        if unsafe { MessageBoxW(None, &ask, w!("Crypto Overlay"), how) } != IDYES {
            return;
        }
    }
    with_app(|a| a.command(id));
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let cursor = || {
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        p
    };
    match msg {
        WM_NCHITTEST => return LRESULT(if LOCKED.load(Relaxed) { HTCLIENT } else { HTCAPTION } as isize),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_TIMER => {
            let one_shot = |id| {
                let _ = unsafe { KillTimer(Some(hwnd), id) };
            };
            with_app(|a| match wp.0 {
                T_PRICES => a.tick(),
                T_GUARD => a.guard(),
                T_GUARD_SOON => {
                    one_shot(T_GUARD_SOON);
                    a.guard();
                }
                T_TRAY_HOVER => a.tray_watch(),
                T_ALARM => a.alarm_tick(),
                T_PEEK => a.peek_watch(),
                T_DOCK => {
                    one_shot(T_DOCK);
                    a.check_dock();
                    a.redraw();
                }
                T_SCREEN => {
                    one_shot(T_SCREEN);
                    a.check_dock();
                    a.redraw();
                    a.guard();
                }
                T_TRIM => {
                    one_shot(T_TRIM);
                    // Páginas usadas só na abertura voltam para o sistema.
                    if a.settings.is_none() {
                        let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
                    }
                }
                _ => {}
            });
            return LRESULT(0);
        }
        WM_NET => {
            with_app(App::on_net);
            return LRESULT(0);
        }
        WM_OPEN_SETTINGS => {
            with_app(|a| settings::open(a, settings::Tab::Coins));
            return LRESULT(0);
        }
        WM_TRAY => {
            let (x, y) = ((wp.0 & 0xFFFF) as i16 as i32, (wp.0 >> 16 & 0xFFFF) as i16 as i32);
            match (lp.0 & 0xFFFF) as u32 {
                WM_CONTEXTMENU => show_menu(hwnd, x, y),
                NIN_SELECT | NIN_KEYSELECT => {
                    with_app(|a| settings::open(a, settings::Tab::Coins));
                }
                WM_MOUSEMOVE | NIN_POPUPOPEN => {
                    with_app(|a| a.tray_enter(true));
                }
                _ => {}
            }
            return LRESULT(0);
        }
        WM_RBUTTONUP | WM_NCRBUTTONUP => {
            let p = cursor();
            show_menu(hwnd, p.x, p.y);
            return LRESULT(0);
        }
        WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
            with_app(App::peek_enter);
        }
        WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => {
            with_app(|a| settings::open(a, settings::Tab::Coins));
            return LRESULT(0);
        }
        WM_ENTERSIZEMOVE => {
            with_app(|a| a.dragging = true);
        }
        WM_MOVING => {
            let r = unsafe { &mut *(lp.0 as *mut RECT) };
            let info = monitor_info(unsafe { MonitorFromRect(r, MONITOR_DEFAULTTONEAREST) });
            snap(r, &[info.rcMonitor, info.rcWork], 10);
            return LRESULT(1);
        }
        WM_EXITSIZEMOVE => {
            with_app(App::drag_ended);
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            // Chegam em rajada; a posição salva não muda, só o encaixe.
            unsafe { SetTimer(Some(hwnd), T_SCREEN, 300, None) };
            return LRESULT(0);
        }
        WM_POWERBROADCAST if wp.0 as u32 == PBT_POWERSETTINGCHANGE => {
            let s = unsafe { &*(lp.0 as *const POWERBROADCAST_SETTING) };
            if s.PowerSetting == GUID_SESSION_DISPLAY_STATUS {
                let off = s.Data[0] == 0;
                with_app(|a| a.set_pause(Some(off), None));
            }
            return LRESULT(1);
        }
        WM_WTSSESSION_CHANGE => {
            match wp.0 as u32 {
                WTS_SESSION_LOCK => with_app(|a| a.set_pause(None, Some(true))),
                WTS_SESSION_UNLOCK => with_app(|a| a.set_pause(None, Some(false))),
                _ => None,
            };
            return LRESULT(0);
        }
        WM_CLOSE | WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {
            let restarted = msg >= 0xC000 && with_app(|a| a.explorer_restarted(msg)).unwrap_or(false);
            if restarted {
                return LRESULT(0);
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// A janela dentro da barra: clique abre as configurações, botão direito o
/// menu, e parar o mouse mostra o overlay completo como dica.
unsafe extern "system" fn dock_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            let entered = with_app(|a| a.dock.as_ref().is_some_and(|d| !d.hot)) == Some(true);
            if entered {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_HOVER,
                    hwndTrack: hwnd,
                    dwHoverTime: 350,
                };
                let _ = unsafe { TrackMouseEvent(&mut t) };
                with_app(|a| a.dock_hot(true));
            }
        }
        WM_MOUSEHOVER => {
            with_app(|a| a.tray_enter(false));
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.dock_hot(false));
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                a.hover_ended();
                settings::open(a, settings::Tab::Coins);
            });
        }
        WM_RBUTTONUP => {
            with_app(App::hover_ended);
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            show_menu(HWND(HWND_OVERLAY.load(Relaxed) as *mut _), p.x, p.y);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

impl App {
    /// Tela apagada ou sessão bloqueada: ninguém está vendo, nada é consultado.
    fn set_pause(&mut self, display_off: Option<bool>, locked: Option<bool>) {
        let before = self.paused();
        self.display_off = display_off.unwrap_or(self.display_off);
        self.session_locked = locked.unwrap_or(self.session_locked);
        if self.paused() == before {
            return;
        }
        self.arm_prices();
        self.apply_guard();
        if !self.paused() {
            self.failures = 0;
            (self.next_try, self.token_next) = (0, 0);
            self.request_prices();
            self.request_tokens();
            self.redraw();
        }
    }

    fn explorer_restarted(&mut self, msg: u32) -> bool {
        if msg != self.taskbar_created {
            return false;
        }
        self.tray_on = false;
        self.sync_dock();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (i32, i32, i32, i32) = (0, 0, 1920, 1080);

    #[test]
    fn grows_away_from_the_nearest_corner() {
        let old = Some(Place { x: 1320, y: 846, w: 195, h: 77 });
        assert_eq!(anchor(old, SCREEN, 295, 120), Place { x: 1220, y: 803, w: 295, h: 120 });
        let left = Some(Place { x: 10, y: 10, w: 195, h: 77 });
        assert_eq!(anchor(left, SCREEN, 295, 120), Place { x: 10, y: 10, w: 295, h: 120 });
    }

    #[test]
    fn never_leaves_the_monitor() {
        let lost = Some(Place { x: 5000, y: -900, w: 100, h: 50 });
        assert_eq!(anchor(lost, SCREEN, 300, 100), Place { x: 1620, y: 0, w: 300, h: 100 });
        // Mais largo que a tela: prende no início, que é onde está a leitura.
        assert_eq!(anchor(lost, SCREEN, 2500, 100).x, 0);
        let second = Some(Place { x: -1900, y: 20, w: 200, h: 80 });
        assert_eq!(anchor(second, (-1920, 0, 0, 1080), 250, 80).x, -1900);
    }

    #[test]
    fn hint_opens_beside_the_taskbar() {
        let m = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let at = |l, t, r, b| {
            let p = beside(RECT { left: l, top: t, right: r, bottom: b }, m, 330, 120);
            (p.x, p.y)
        };
        assert_eq!(at(0, 1020, 500, 1080), (10, 890));
        assert_eq!(at(1420, 1020, 1920, 1080), (1580, 890));
        assert_eq!(at(0, 0, 500, 60), (10, 70));
    }

    #[test]
    fn snaps_to_edges() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let mut r = RECT { left: 1715, top: 925, right: 1915, bottom: 1025 };
        snap(&mut r, &[work], 10);
        assert_eq!((r.left, r.top, r.right, r.bottom), (1720, 932, 1920, 1032));
        let mut free = RECT { left: 500, top: 500, right: 700, bottom: 600 };
        snap(&mut free, &[work], 10);
        assert_eq!((free.left, free.top), (500, 500));
    }
}
