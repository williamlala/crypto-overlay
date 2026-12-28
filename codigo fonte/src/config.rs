//! Preferências em %AppData%\CryptoOverlay\config.ini, com as mesmas chaves da
//! versão AutoHotkey mais as novas. Valor inválido volta ao padrão.

use crate::alarm::{Alarm, MAX_ALARMS, TONES};
use crate::format::Locale;
use crate::ini::Ini;
use crate::lang::Lang;
use crate::market::{clean_coin, key, Fiat};
use crate::taskbar::Side;
use crate::theme::Theme;

pub const MAX_COINS: usize = 15;
pub const MAX_PROFILES: usize = 8;
pub const FIRST_PROFILE: &str = "Default";
const NAME_LEN: usize = 24;
pub const INTERVALS: [(u32, &str); 5] =
    [(2000, "2 s"), (5000, "5 s"), (10000, "10 s"), (30000, "30 s"), (60000, "1 min")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub lang: Lang,
    /// Interface completa. Desligada, só o essencial aparece.
    pub advanced: bool,
    pub profiles: Vec<String>,
    /// O perfil em uso. As preferências dele são as seções normais do arquivo;
    /// as dos outros ficam guardadas em [Profile_<nome>].
    pub profile: String,
    /// Lado da barra de tarefas em que o overlay fica integrado.
    pub taskbar: Option<Side>,
    pub coins: Vec<String>,
    pub fiat: Fiat,
    pub inline: bool,
    pub locked: bool,
    pub shadow: bool,
    pub only_tray: bool,
    pub theme: String,
    /// Opacidade do fundo, de 0 a 100.
    pub opacity: i32,
    /// Tamanho em porcentagem, além da escala do Windows.
    pub scale: i32,
    pub icons: bool,
    pub chart: bool,
    pub change: bool,
    pub short: bool,
    pub locale: Locale,
    pub interval_ms: u32,
    pub timeout_ms: u32,
    pub normal: Option<Place>,
    pub inline_place: Option<Place>,
    /// Valem em qualquer perfil, estejam as moedas à vista ou não.
    pub alarms: Vec<Alarm>,
    pub alarm_sound: bool,
    pub alarm_visual: bool,
    pub alarm_tone: usize,
}

impl Config {
    pub fn from_ini(ini: &Ini) -> Self {
        let text = |s: &str, k: &str| ini.get(s, k).map(str::to_owned);
        let int = |s: &str, k: &str| ini.get(s, k).and_then(|v| v.parse::<i64>().ok());
        let flag = |s: &str, k: &str, d: bool| match ini.get(s, k) {
            Some(v) if !v.is_empty() => {
                ["1", "true", "yes", "on"].iter().any(|t| v.eq_ignore_ascii_case(t))
            }
            _ => d,
        };
        let place = |s: &str| {
            let at = |k| int(s, k).filter(|v| v.abs() <= 100_000).map(|v| v as i32);
            let size = |k| int(s, k).filter(|v| (1..=8000).contains(v)).map(|v| v as i32);
            Some(Place { x: at("X")?, y: at("Y")?, w: size("Width")?, h: size("Height")? })
        };

        let mut coins: Vec<String> = vec![];
        for c in text("Coins", "List").unwrap_or_default().split(',').filter_map(clean_coin) {
            if !coins.iter().any(|x| key(x) == key(&c)) && coins.len() < MAX_COINS {
                coins.push(c);
            }
        }
        if coins.is_empty() {
            coins = ["SOL", "BTC", "ETH"].map(str::to_owned).to_vec();
        }

        let mut profiles: Vec<String> = vec![];
        for n in text("Profiles", "Names").unwrap_or_default().split(',').filter_map(clean_name) {
            if !has_name(&profiles, &n) && profiles.len() < MAX_PROFILES {
                profiles.push(n);
            }
        }
        let current = text("Profiles", "Current").and_then(|n| clean_name(&n));
        let profile = match current {
            Some(n) => profiles.iter().find(|p| same_name(p, &n)).cloned().unwrap_or(n),
            None => profiles.first().cloned().unwrap_or(FIRST_PROFILE.into()),
        };
        if !profiles.contains(&profile) {
            profiles.insert(0, profile.clone());
        }

        // Transparência da versão antiga: índice numa lista de 0 a 255.
        let old_opacity = || {
            let levels = text("Overlay", "TransparencyLevels")?;
            let i = int("Overlay", "TransparencyIndex")?.checked_sub(1)?;
            let v = levels.split(',').nth(usize::try_from(i).ok()?)?.trim().parse::<i64>().ok()?;
            Some(v.clamp(0, 255) * 100 / 255)
        };
        let opacity = int("Overlay", "BackgroundOpacity").or_else(old_opacity).unwrap_or(100);

        Self {
            lang: text("Interface", "Language").and_then(|v| Lang::parse(&v)).unwrap_or(Lang::En),
            advanced: text("Interface", "Mode").is_some_and(|v| v.eq_ignore_ascii_case("Advanced")),
            profiles,
            profile,
            taskbar: match text("Modes", "Taskbar").unwrap_or_default().to_lowercase().as_str() {
                "left" => Some(Side::Left),
                "center" => Some(Side::Center),
                "right" => Some(Side::Right),
                _ => None,
            },
            coins,
            fiat: text("Coins", "Quote").and_then(|v| Fiat::parse(&v)).unwrap_or(Fiat::Usd),
            inline: flag("Overlay", "InlineMode", false),
            locked: flag("Modes", "Locked", false),
            shadow: flag("Modes", "Shadow", false),
            only_tray: flag("Modes", "OnlyTray", false),
            theme: text("Themes", "CurrentTheme").filter(|t| !t.is_empty()).unwrap_or("Dark".into()),
            opacity: opacity.clamp(0, 100) as i32,
            scale: int("Overlay", "Scale").unwrap_or(100).clamp(75, 200) as i32,
            icons: flag("Show", "Icons", true),
            chart: flag("Show", "Chart", true),
            change: flag("Show", "Change", true),
            short: text("PriceFormat", "Style").is_some_and(|v| v.eq_ignore_ascii_case("Abreviado")),
            locale: match text("PriceFormat", "Locale") {
                Some(v) if v.eq_ignore_ascii_case("BR") => Locale::Br,
                _ => Locale::Us,
            },
            interval_ms: int("Network", "UpdateIntervalMs").unwrap_or(5000).clamp(1000, 3_600_000) as u32,
            timeout_ms: int("Network", "TimeoutMs").unwrap_or(3500).clamp(1000, 60_000) as u32,
            normal: place("Overlay_Normal"),
            inline_place: place("Overlay_Inline"),
            alarms: text("Alarm", "List").unwrap_or_default().split(',').filter_map(Alarm::read).take(MAX_ALARMS).collect(),
            alarm_sound: flag("Alarm", "Sound", true),
            alarm_visual: flag("Alarm", "Visual", true),
            alarm_tone: int("Alarm", "Tone").and_then(|v| usize::try_from(v).ok()).filter(|v| *v < TONES.len()).unwrap_or(0),
        }
    }

    /// O que vale para o programa inteiro, qualquer que seja o perfil.
    fn global(&self) -> Vec<(&'static str, &'static str, String)> {
        let b = |v: bool| if v { "1" } else { "0" }.to_owned();
        vec![
            ("Interface", "Language", self.lang.code().to_owned()),
            ("Interface", "Mode", if self.advanced { "Advanced" } else { "Basic" }.to_owned()),
            ("Profiles", "Names", self.profiles.join(",")),
            ("Profiles", "Current", self.profile.clone()),
            ("Network", "TimeoutMs", self.timeout_ms.to_string()),
            ("Alarm", "Sound", b(self.alarm_sound)),
            ("Alarm", "Visual", b(self.alarm_visual)),
            ("Alarm", "Tone", self.alarm_tone.to_string()),
            ("Alarm", "List", self.alarms.iter().map(Alarm::write).collect::<Vec<_>>().join(",")),
        ]
    }

    /// O que cada perfil guarda.
    fn entries(&self) -> Vec<(&'static str, &'static str, String)> {
        let b = |v: bool| if v { "1".to_owned() } else { "0".to_owned() };
        let side = match self.taskbar {
            Some(Side::Left) => "Left",
            Some(Side::Center) => "Center",
            Some(Side::Right) => "Right",
            None => "Off",
        };
        let mut out = vec![
            ("Coins", "List", self.coins.join(",")),
            ("Coins", "Quote", self.fiat.code().to_owned()),
            ("Overlay", "InlineMode", b(self.inline)),
            ("Overlay", "BackgroundOpacity", self.opacity.to_string()),
            ("Overlay", "Scale", self.scale.to_string()),
            ("Show", "Icons", b(self.icons)),
            ("Show", "Chart", b(self.chart)),
            ("Show", "Change", b(self.change)),
            ("Modes", "Locked", b(self.locked)),
            ("Modes", "Shadow", b(self.shadow)),
            ("Modes", "OnlyTray", b(self.only_tray)),
            ("Modes", "Taskbar", side.to_owned()),
            ("Themes", "CurrentTheme", self.theme.clone()),
            ("PriceFormat", "Style", if self.short { "Abreviado" } else { "Completo" }.to_owned()),
            ("PriceFormat", "Locale", if self.locale == Locale::Br { "BR" } else { "US" }.to_owned()),
            ("Network", "UpdateIntervalMs", self.interval_ms.to_string()),
        ];
        for (section, place) in self.places() {
            if let Some(p) = place {
                out.push((section, "X", p.x.to_string()));
                out.push((section, "Y", p.y.to_string()));
                out.push((section, "Width", p.w.to_string()));
                out.push((section, "Height", p.h.to_string()));
            }
        }
        out
    }

    fn places(&self) -> [(&'static str, Option<Place>); 2] {
        [("Overlay_Normal", self.normal), ("Overlay_Inline", self.inline_place)]
    }

    pub fn write(&self, ini: &mut Ini) {
        for (s, k, v) in self.global().into_iter().chain(self.entries()) {
            if ini.get(s, k) != Some(&v) {
                ini.set(s, k, &v);
            }
        }
        // Opções de versões anteriores que viraram comportamento fixo.
        ini.unset("Modes", "AboveTaskbar");
        ini.unset("Modes", "TrayAlways");
        // Sem posição escolhida, a de antes não pode voltar na próxima leitura.
        for (s, place) in self.places() {
            if place.is_none() {
                ini.remove(s);
            }
        }
    }

    /// Guarda as preferências atuais como as do perfil `name`.
    pub fn stash(&self, ini: &mut Ini, name: &str) {
        let section = profile_section(name);
        ini.remove(&section);
        for (s, k, v) in self.entries() {
            ini.set(&section, &format!("{s}.{k}"), &v);
        }
    }

    /// As preferências guardadas em `name`, com o que é global mantido.
    pub fn stored(&self, ini: &Ini, name: &str) -> Self {
        let mut own = Ini::default();
        for (key, v) in ini.section(&profile_section(name)) {
            if let Some((s, k)) = key.split_once('.') {
                own.set(s, k, v);
            }
        }
        for (s, k, v) in self.global() {
            own.set(s, k, &v);
        }
        Self { profile: name.to_owned(), ..Self::from_ini(&own) }
    }

    /// Nome livre a partir do pedido: "Casa", depois "Casa 2", "Casa 3".
    /// `except` é o próprio perfil, quando ele está sendo renomeado.
    pub fn free_name(&self, wanted: &str, except: Option<&str>) -> Option<String> {
        let base = clean_name(wanted)?;
        let others: Vec<String> = self.profiles.iter().filter(|p| Some(p.as_str()) != except).cloned().collect();
        (1..=MAX_PROFILES + 1)
            .map(|i| match i {
                1 => base.clone(),
                _ => {
                    let end = format!(" {i}");
                    let head: String = base.chars().take(NAME_LEN - end.len()).collect();
                    head.trim_end().to_owned() + &end
                }
            })
            .find(|n| !has_name(&others, n))
    }

    pub fn place(&self) -> Option<Place> {
        if self.inline { self.inline_place } else { self.normal }
    }

    pub fn set_place(&mut self, p: Place) {
        if self.inline {
            self.inline_place = Some(p);
        } else {
            self.normal = Some(p);
        }
    }
}

pub fn profile_section(name: &str) -> String {
    format!("Profile_{name}")
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn has_name(all: &[String], name: &str) -> bool {
    all.iter().any(|p| same_name(p, name))
}

/// Tira do nome o que quebraria a lista ou o cabeçalho da seção.
fn clean_name(s: &str) -> Option<String> {
    let s: String = s.chars().filter(|c| !c.is_control() && !",[]=;\"".contains(*c)).collect();
    let s: String = s.trim().chars().take(NAME_LEN).collect();
    let s = s.trim_end();
    (!s.is_empty()).then(|| s.to_owned())
}

/// Temas de fábrica mais os criados à mão em [Themes] AvailableThemes.
pub fn themes(ini: &Ini) -> Vec<Theme> {
    let color = |section: &str, key: &str| {
        let v = ini.get(section, key)?;
        let v = match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => v.parse().ok()?,
        };
        Some(v & 0xFF_FFFF)
    };
    let mut all = Theme::builtin();
    let listed = ini.get("Themes", "AvailableThemes").unwrap_or("").to_owned();
    for name in listed.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        let section = format!("Theme_{name}");
        let (Some(bg), Some(text)) = (color(&section, "BgColor"), color(&section, "TextColor")) else {
            continue;
        };
        // As cores que a versão antiga gravava sozinha não contam como escolha.
        let factory = [("Dark", 0, 0xFF_FFFF), ("Light", 0xFF_FFFF, 0), ("Blue", 0x00_3366, 0x66_CCFF)];
        if factory.iter().any(|f| f.0.eq_ignore_ascii_case(name) && (f.1, f.2) == (bg, text)) {
            continue;
        }
        let custom = Theme::custom(name, bg, text);
        match all.iter_mut().find(|t| t.id.eq_ignore_ascii_case(name)) {
            Some(t) => *t = custom,
            None => all.push(custom),
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_old_config_and_keeps_choices() {
        let old = "[Overlay]\nTransparencyLevels=255,192,128,64,0\nTransparencyIndex=3\nInlineMode=1\n\
            [Modes]\nLocked=1\n[Overlay_Normal]\nX=-300\nY=846\nWidth=195\nHeight=77\n\
            [Themes]\nAvailableThemes=Dark,Light,Blue\nCurrentTheme=Blue\n[Theme_Dark]\nBgColor=0xFF000000\n\
            TextColor=0xFFFFFFFF\n[PriceFormat]\nStyle=Abreviado\nLocale=US\n";
        let ini = Ini::parse(old);
        let c = Config::from_ini(&ini);
        assert_eq!(c.coins, ["SOL", "BTC", "ETH"]);
        assert_eq!((c.opacity, c.inline, c.locked, c.short), (50, true, true, true));
        assert_eq!(c.normal, Some(Place { x: -300, y: 846, w: 195, h: 77 }));
        assert_eq!((c.theme.as_str(), c.locale), ("Blue", Locale::Us));
        assert_eq!(themes(&ini).len(), Theme::builtin().len());
    }

    #[test]
    fn invalid_values_fall_back() {
        let ini = Ini::parse("[Coins]\nList=btc, btc,&&,\nQuote=XYZ\n[Overlay]\nScale=9999\nBackgroundOpacity=abc\n\
            [Network]\nUpdateIntervalMs=1\n[Overlay_Normal]\nX=1\nY=2\nWidth=0\nHeight=5");
        let c = Config::from_ini(&ini);
        assert_eq!(c.coins, ["BTC"]);
        assert_eq!((c.fiat, c.scale, c.opacity, c.interval_ms), (Fiat::Usd, 200, 100, 1000));
        assert_eq!(c.normal, None);
        let empty = Config::from_ini(&Ini::default());
        assert!(!empty.short && empty.chart && empty.interval_ms == 5000);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::from_ini(&Ini::default());
        c.coins = vec!["PEPE".into(), "BTC".into()];
        c.fiat = Fiat::Brl;
        c.opacity = 35;
        c.set_place(Place { x: 1, y: 2, w: 3, h: 4 });
        c.advanced = true;
        c.taskbar = Some(Side::Center);
        c.coins.push("WIF@EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm".into());
        c.alarms = vec![Alarm::new("BTC", 50000.5, Fiat::Eur, Some(1.0)), Alarm::new(&c.coins[2], 0.25, Fiat::Usd, None)];
        (c.alarm_sound, c.alarm_tone) = (false, 2);
        let mut ini = Ini::parse("[Modes]\nAboveTaskbar=1\nTrayAlways=1");
        c.write(&mut ini);
        assert_eq!((ini.get("Modes", "AboveTaskbar"), ini.get("Modes", "TrayAlways")), (None, None));
        assert_eq!(Config::from_ini(&ini), c);
        // Voltar ao canto apaga a posição do arquivo também.
        c.normal = None;
        c.write(&mut ini);
        assert_eq!(Config::from_ini(&ini), c);
    }

    #[test]
    fn profiles_keep_their_own_choices() {
        let mut ini = Ini::default();
        let mut home = Config::from_ini(&ini);
        assert_eq!((home.profile.as_str(), home.profiles.len(), home.advanced), ("Default", 1, false));
        home.profiles.push("Trabalho é".into());
        home.normal = Some(Place { x: 5, y: 6, w: 7, h: 8 });
        home.alarms = vec![Alarm::new("BTC", 9.0, Fiat::Usd, None)];
        home.stash(&mut ini, "Default");
        let work = Config {
            profile: "Trabalho é".into(),
            coins: vec!["BTC".into()],
            taskbar: Some(Side::Left),
            normal: None,
            lang: Lang::Pt,
            ..home.clone()
        };
        work.write(&mut ini);
        assert_eq!(Config::from_ini(&ini), work);
        // Voltar traz tudo de antes, menos o que é do programa inteiro.
        let back = work.stored(&ini, "Default");
        assert_eq!(back, Config { lang: Lang::Pt, ..home });
    }

    #[test]
    fn profile_names_are_safe_and_unique() {
        let ini = Ini::parse("[Profiles]\nNames=Casa,casa,[x];=,,Bolsa\nCurrent=CASA");
        let c = Config::from_ini(&ini);
        assert_eq!((c.profiles.join("|").as_str(), c.profile.as_str()), ("Casa|x|Bolsa", "Casa"));
        assert_eq!(c.free_name(" bolsa ", None).as_deref(), Some("bolsa 2"));
        assert_eq!(c.free_name("bolsa", Some("Bolsa")).as_deref(), Some("bolsa"));
        assert_eq!(c.free_name(" ,[] ", None), None);
        let long = "a".repeat(60);
        assert_eq!(c.free_name(&long, None).map(|n| n.len()), Some(NAME_LEN));
        // Nome em uso fora da lista: entra nela, em vez de tomar o lugar de outro.
        let lost = Config::from_ini(&Ini::parse("[Profiles]\nNames=A,B\nCurrent=C"));
        assert_eq!((lost.profiles.join("|").as_str(), lost.profile.as_str()), ("C|A|B", "C"));
    }

    #[test]
    fn custom_themes() {
        let ini = Ini::parse("[Themes]\nAvailableThemes=Dark,Vinho\n[Theme_Vinho]\nBgColor=0xFF400010\nTextColor=0xFFFFEEEE");
        let all = themes(&ini);
        assert!(all.last().is_some_and(|t| t.id == "Vinho" && t.bg == 0x400010));
    }
}
