//! Cores dos temas e identidade visual de cada moeda.

use crate::lang::t;

#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub id: String,
    pub bg: u32,
    pub bg2: u32,
    pub text: u32,
    pub muted: u32,
    pub up: u32,
    pub down: u32,
    pub dark: bool,
}

pub const AUTO: &str = "Auto";

impl Theme {
    pub fn builtin() -> Vec<Self> {
        let t = |id: &str, c: [u32; 6], dark| Self {
            id: id.into(),
            bg: c[0],
            bg2: c[1],
            text: c[2],
            muted: c[3],
            up: c[4],
            down: c[5],
            dark,
        };
        vec![
            t("Dark", [0x1B1E26, 0x12141A, 0xF4F6FA, 0x939CAF, 0x34D399, 0xFB7185], true),
            t("Light", [0xFFFFFF, 0xF4F6F9, 0x141821, 0x667085, 0x067A50, 0xC9243A], false),
            t("Blue", [0x12355B, 0x0B2342, 0xEAF4FF, 0x8FB2D6, 0x4ADEA0, 0xFF8A94], true),
            t("Black", [0x000000, 0x000000, 0xFFFFFF, 0x9A9A9A, 0x2EE6A0, 0xFF6B7A], true),
            t("Wine", [0x3B1526, 0x260C18, 0xFFEFF4, 0xC596A7, 0x5FE3A8, 0xFF93A0], true),
            t("Forest", [0x14342B, 0x0C221C, 0xEBFAF3, 0x8DB8A6, 0x5CE6A4, 0xFF9088], true),
        ]
    }

    pub fn label(&self) -> &str {
        match self.id.as_str() {
            "Dark" => t("Dark", "Oscuro", "Escuro"),
            "Light" => t("Light", "Claro", "Claro"),
            "Blue" => t("Blue", "Azul", "Azul"),
            "Black" => t("Black", "Negro", "Preto"),
            "Wine" => t("Wine", "Vino", "Vinho"),
            "Forest" => t("Forest", "Bosque", "Floresta"),
            other => other,
        }
    }

    pub fn custom(id: &str, bg: u32, text: u32) -> Self {
        let dark = luminance(bg) < 0.4;
        let (up, down) = if dark { (0x34D399, 0xFB7185) } else { (0x07875A, 0xD1293D) };
        Self {
            id: id.into(),
            bg,
            bg2: bg,
            text,
            muted: mix(bg, text, 0.62),
            up,
            down,
            dark,
        }
    }
}

fn channel(c: u32, shift: u32) -> f32 {
    (c >> shift & 0xFF) as f32 / 255.0
}

pub fn luminance(c: u32) -> f32 {
    0.2126 * channel(c, 16) + 0.7152 * channel(c, 8) + 0.0722 * channel(c, 0)
}

/// Mistura `a` e `b`; `t` é o peso de `b`.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |out, &s| {
        let v = channel(a, s) * (1.0 - t) + channel(b, s) * t;
        out | (((v * 255.0).round() as u32) << s)
    })
}

pub struct Coin {
    pub name: &'static str,
    pub color: u32,
    pub glyph: &'static str,
}

/// (código, nome, cor, símbolo). Símbolo vazio usa a primeira letra.
const COINS: &[(&str, &str, u32, &str)] = &[
    ("BTC", "Bitcoin", 0xF7931A, "₿"),
    ("ETH", "Ethereum", 0x627EEA, "Ξ"),
    ("SOL", "Solana", 0x8A4DFF, ""),
    ("USDT", "Tether", 0x26A17B, "₮"),
    ("USDC", "USD Coin", 0x2775CA, "$"),
    ("EUR", "Euro", 0x2F5FD0, "€"),
    ("BNB", "BNB", 0xE0A800, ""),
    ("XRP", "XRP", 0x3C4654, "X"),
    ("ADA", "Cardano", 0x2A5ADA, "₳"),
    ("DOGE", "Dogecoin", 0xB59A30, "Ð"),
    ("TRX", "TRON", 0xE5132B, "T"),
    ("LTC", "Litecoin", 0x5A7FB8, "Ł"),
    ("AVAX", "Avalanche", 0xE84142, "A"),
    ("DOT", "Polkadot", 0xE6007A, "●"),
    ("LINK", "Chainlink", 0x2A5ADA, "⬡"),
    ("SHIB", "Shiba Inu", 0xE8590C, "S"),
    ("PEPE", "Pepe", 0x3E9A3A, "P"),
    ("UNI", "Uniswap", 0xE6007A, "U"),
    ("ATOM", "Cosmos", 0x4A4F78, "A"),
    ("XLM", "Stellar", 0x3B4252, "✦"),
    ("BCH", "Bitcoin Cash", 0x0AC18E, "₿"),
    ("NEAR", "NEAR Protocol", 0x2F3640, "N"),
    ("ICP", "Internet Computer", 0x7A3FB5, "∞"),
    ("FIL", "Filecoin", 0x0090FF, "ƒ"),
    ("APT", "Aptos", 0x2F3640, "A"),
    ("ARB", "Arbitrum", 0x2D74DA, "A"),
    ("OP", "Optimism", 0xFF0420, "O"),
    ("POL", "Polygon", 0x7B3FE4, "P"),
    ("SUI", "Sui", 0x3E8FE0, "S"),
    ("AAVE", "Aave", 0x8A63B0, "A"),
    ("INJ", "Injective", 0x1D9BD8, "I"),
    ("HBAR", "Hedera", 0x3B4252, "ℏ"),
    ("ALGO", "Algorand", 0x3B4252, "A"),
    ("ETC", "Ethereum Classic", 0x2E8B57, "Ξ"),
    ("ZEC", "Zcash", 0xC98A0A, "Z"),
    ("XTZ", "Tezos", 0x2C7DF7, "T"),
    ("RENDER", "Render", 0xCF1F1F, "R"),
    ("TAO", "Bittensor", 0x3B4252, "τ"),
    ("FET", "Fetch.ai", 0x4A3FB5, "F"),
    ("WLD", "Worldcoin", 0x3B4252, "W"),
    ("TIA", "Celestia", 0x7B2BF9, "T"),
    ("SEI", "Sei", 0x9E1F19, "S"),
    ("BONK", "Bonk", 0xE8730C, "B"),
    ("WIF", "dogwifhat", 0xA9745B, "W"),
    ("FLOKI", "Floki", 0xC98A0A, "F"),
    ("JUP", "Jupiter", 0x1F9E8F, "J"),
    ("ENA", "Ethena", 0x3B4252, "E"),
    ("ONDO", "Ondo", 0x2C5BD0, "O"),
    ("CRV", "Curve", 0x3A6BC9, "C"),
    ("LDO", "Lido", 0xE0705F, "L"),
    ("MKR", "Maker", 0x1AAB9B, "M"),
    ("SAND", "The Sandbox", 0x0A9BD8, "S"),
    ("MANA", "Decentraland", 0xE0453A, "M"),
    ("AXS", "Axie Infinity", 0x0B6CE0, "A"),
    ("CHZ", "Chiliz", 0xCD0124, "C"),
    ("GALA", "Gala", 0x3B4252, "G"),
    ("PAXG", "PAX Gold", 0xB8962E, "Au"),
    ("TRUMP", "Official Trump", 0xB8962E, "T"),
    ("HYPE", "Hyperliquid", 0x1F9E83, "H"),
    ("FDUSD", "First Digital USD", 0x3B4252, "$"),
];

pub fn coin(code: &str) -> Coin {
    // Token: a cor vem do endereço. Nome e cor oficiais num símbolo copiado
    // fariam um golpe parecer legítimo.
    if let Some((_, address)) = crate::market::contract(code) {
        return tint(address);
    }
    if let Some(c) = COINS.iter().find(|c| c.0 == code) {
        return Coin { name: c.1, color: c.2, glyph: c.3 };
    }
    tint(code)
}

/// Cor estável derivada do texto, com brilho que aceita letra branca.
pub fn tint(code: &str) -> Coin {
    const PALETTE: [u32; 8] =
        [0x4F6BD8, 0x0E8F7E, 0xB5532A, 0x8A4DB8, 0x2F7FB8, 0xA8781A, 0xB83B5E, 0x5B7A2E];
    let hash = code.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    Coin { name: "", color: PALETTE[hash as usize % PALETTE.len()], glyph: "" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: u32, b: u32) -> f32 {
        let lin = |c: u32| {
            let f = |s| {
                let v = channel(c, s);
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0) + 0.05
        };
        let (a, b) = (lin(a), lin(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn builtin_themes_are_readable() {
        for t in Theme::builtin() {
            for bg in [t.bg, t.bg2] {
                assert!(contrast(t.text, bg) >= 7.0, "{} texto", t.id);
                for (n, c) in [("muted", t.muted), ("up", t.up), ("down", t.down)] {
                    assert!(contrast(c, bg) >= 4.4, "{} {n}: {}", t.id, contrast(c, bg));
                }
            }
        }
    }

    #[test]
    fn coins_have_no_duplicates() {
        for (i, c) in COINS.iter().enumerate() {
            assert!(COINS[i + 1..].iter().all(|o| o.0 != c.0), "{}", c.0);
        }
    }
}
