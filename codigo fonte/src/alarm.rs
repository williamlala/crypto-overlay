//! Alarmes de preço: a regra que decide quando tocar e o som.

use crate::market::{clean_coin, Fiat};
use windows::core::{s, w, HSTRING, PCWSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION;

pub const MAX_ALARMS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    On,
    Off,
    /// Já tocou. Só volta a valer se for ligado de novo.
    Rang,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Alarm {
    pub coin: String,
    pub target: f64,
    pub fiat: Fiat,
    /// Toca ao subir até o valor ou ao cair até ele. Sem definição enquanto
    /// não houver um preço para comparar.
    pub up: Option<bool>,
    pub state: State,
}

impl Alarm {
    pub fn new(coin: &str, target: f64, fiat: Fiat, price: Option<f64>) -> Self {
        Self { coin: coin.to_owned(), target, fiat, up: price.map(|p| target > p), state: State::On }
    }

    /// Liga de novo. O preço pode estar do outro lado do valor agora.
    pub fn rearm(&mut self, price: Option<f64>) {
        (self.state, self.up) = (State::On, price.map(|p| self.target > p));
    }

    /// Recebe o preço atual; devolve se é hora de tocar.
    pub fn check(&mut self, price: f64) -> bool {
        if self.state != State::On {
            return false;
        }
        let up = *self.up.get_or_insert(self.target > price);
        let hit = if up { price >= self.target } else { price <= self.target };
        if hit {
            self.state = State::Rang;
        }
        hit
    }

    pub fn write(&self) -> String {
        let way = match self.up {
            Some(true) => "up",
            Some(false) => "down",
            None => "",
        };
        let state = match self.state {
            State::On => "on",
            State::Off => "off",
            State::Rang => "rang",
        };
        format!("{}|{}|{}|{way}|{state}", self.coin, self.target, self.fiat.code())
    }

    pub fn read(text: &str) -> Option<Self> {
        let mut p = text.split('|').map(str::trim);
        Some(Self {
            coin: clean_coin(p.next()?)?,
            target: p.next()?.parse().ok().filter(|v: &f64| v.is_finite() && *v > 0.0)?,
            fiat: p.next().and_then(Fiat::parse).unwrap_or(Fiat::Usd),
            up: match p.next() {
                Some("up") => Some(true),
                Some("down") => Some(false),
                _ => None,
            },
            state: match p.next() {
                Some("off") => State::Off,
                Some("rang") => State::Rang,
                _ => State::On,
            },
        })
    }
}

/// Sons que já vêm com o Windows.
pub const TONES: [PCWSTR; 4] = [w!("Alarm01"), w!("Alarm03"), w!("Alarm05"), w!("Ring06")];

/// O sistema de som só é carregado quando há algo para tocar.
fn play_sound(file: PCWSTR, flags: u32) -> bool {
    type Play = unsafe extern "system" fn(PCWSTR, HMODULE, u32) -> i32;
    unsafe {
        let Ok(lib) = LoadLibraryExW(w!("winmm.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return false };
        let Some(f) = GetProcAddress(lib, s!("PlaySoundW")) else { return false };
        let f: Play = std::mem::transmute(f);
        f(file, HMODULE::default(), flags) != 0
    }
}

/// Toca em repetição, sem esperar, até `silence`.
pub fn ring(tone: usize) {
    const ASYNC: u32 = 0x1;
    const NO_DEFAULT: u32 = 0x2;
    const LOOP: u32 = 0x8;
    const FILE: u32 = 0x20000;
    let dir = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    let name = unsafe { TONES[tone % TONES.len()].to_string() }.unwrap_or_default();
    let file = HSTRING::from(format!(r"{dir}\Media\{name}.wav"));
    if !play_sound(PCWSTR(file.as_ptr()), ASYNC | NO_DEFAULT | LOOP | FILE) {
        let _ = unsafe { MessageBeep(MB_ICONEXCLAMATION) };
    }
}

pub fn silence() {
    play_sound(PCWSTR::null(), 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_once_when_the_price_arrives() {
        let mut a = Alarm::new("BTC", 100.0, Fiat::Usd, Some(90.0));
        assert_eq!(a.up, Some(true));
        assert!(!a.check(99.9) && a.check(100.0) && a.state == State::Rang);
        assert!(!a.check(200.0), "tocou de novo sem ser ligado");
        // Ligado de novo com o preço acima: agora espera a queda.
        a.rearm(Some(120.0));
        assert!(!a.check(110.0) && a.check(97.0));
        let mut off = Alarm { state: State::Off, ..Alarm::new("BTC", 1.0, Fiat::Usd, Some(0.5)) };
        assert!(!off.check(2.0));
    }

    #[test]
    fn direction_waits_for_the_first_price() {
        let mut a = Alarm::new("BTC", 100.0, Fiat::Usd, None);
        assert!(!a.check(120.0) && a.up == Some(false));
        assert!(!a.check(101.0) && a.check(99.0));
        assert!(Alarm::new("BTC", 100.0, Fiat::Usd, None).check(100.0));
    }

    #[test]
    fn survives_the_file() {
        for a in [
            Alarm::new("BTC", 50000.0, Fiat::Brl, Some(1.0)),
            Alarm { state: State::Rang, ..Alarm::new("PEPE", 0.00000388, Fiat::Usd, Some(1.0)) },
            Alarm { state: State::Off, ..Alarm::new("WIF@EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm", 1.5, Fiat::Btc, None) },
        ] {
            assert_eq!(Alarm::read(&a.write()), Some(a));
        }
        for bad in ["", "BTC", "BTC|abc", "BTC|-1|USD", "BTC|inf", "||"] {
            assert_eq!(Alarm::read(bad), None, "{bad}");
        }
    }
}
