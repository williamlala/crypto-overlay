//! Idioma da interface. Cada texto traz as três versões no lugar em que é
//! usado: nenhuma pode faltar, e não há tabela de chaves para manter.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Es,
    Pt,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Lang {
    pub const ALL: [(Lang, &'static str); 3] =
        [(Lang::En, "English"), (Lang::Es, "Español"), (Lang::Pt, "Português")];

    pub fn code(self) -> &'static str {
        ["en", "es", "pt"][self as usize]
    }

    /// Aceita o código ou o nome, com ou sem região: "pt", "pt-BR", "Português".
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_lowercase();
        Self::ALL.iter().map(|l| l.0).find(|l| s.starts_with(l.code())).or(match s.as_str() {
            "español" => Some(Lang::Es),
            "português" => Some(Lang::Pt),
            _ => None,
        })
    }
}

pub fn set(l: Lang) {
    CURRENT.store(l as u8, Relaxed);
}

pub fn t(en: &'static str, es: &'static str, pt: &'static str) -> &'static str {
    match CURRENT.load(Relaxed) {
        1 => es,
        2 => pt,
        _ => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codes_and_names() {
        for (text, want) in [("en", Lang::En), ("English", Lang::En), ("es", Lang::Es), ("español", Lang::Es),
            ("pt-BR", Lang::Pt), (" PT ", Lang::Pt), ("Português", Lang::Pt)]
        {
            assert_eq!(Lang::parse(text).unwrap_or(Lang::En), want, "{text}");
        }
        assert_eq!(Lang::parse(""), None);
        assert_eq!(Lang::parse("xx"), None);
    }
}
