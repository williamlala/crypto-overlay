//! Leitor JSON sequencial, sem alocar árvore: a lista completa da Binance tem
//! quase 400 KB e só interessam quatro campos de cada item.

use std::borrow::Cow;

pub struct Json<'a> {
    b: &'a [u8],
    i: usize,
}

pub type R<T> = Result<T, ()>;

impl<'a> Json<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, i: 0 }
    }

    pub fn peek(&mut self) -> Option<u8> {
        while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.i += 1;
        }
        self.b.get(self.i).copied()
    }

    fn eat(&mut self, c: u8) -> R<()> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(())
        }
    }

    pub fn obj(&mut self, mut f: impl FnMut(&str, &mut Self) -> R<()>) -> R<()> {
        self.eat(b'{')?;
        if self.eat(b'}').is_ok() {
            return Ok(());
        }
        loop {
            let key = self.str()?;
            self.eat(b':')?;
            f(&key, self)?;
            if self.eat(b',').is_err() {
                return self.eat(b'}');
            }
        }
    }

    pub fn arr(&mut self, mut f: impl FnMut(&mut Self) -> R<()>) -> R<()> {
        self.eat(b'[')?;
        if self.eat(b']').is_ok() {
            return Ok(());
        }
        loop {
            f(self)?;
            if self.eat(b',').is_err() {
                return self.eat(b']');
            }
        }
    }

    pub fn str(&mut self) -> R<Cow<'a, str>> {
        self.eat(b'"')?;
        let start = self.i;
        let mut escaped = false;
        loop {
            match self.b.get(self.i) {
                Some(b'"') => break,
                Some(b'\\') => {
                    escaped = true;
                    self.i += 2;
                }
                Some(c) if *c >= 0x20 => self.i += 1,
                _ => return Err(()),
            }
        }
        let raw = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| ())?;
        self.i += 1;
        Ok(if escaped { Cow::Owned(unescape(raw)?) } else { Cow::Borrowed(raw) })
    }

    /// Aceita número puro ou número entre aspas (formato usado pelas corretoras).
    pub fn num(&mut self) -> R<f64> {
        if self.peek() == Some(b'"') {
            return finite(self.str()?.parse().map_err(|_| ())?);
        }
        let start = self.i;
        while matches!(self.b.get(self.i), Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')) {
            self.i += 1;
        }
        let raw = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| ())?;
        finite(raw.parse().map_err(|_| ())?)
    }

    /// Número, ou nada quando vem null.
    pub fn maybe_num(&mut self) -> R<Option<f64>> {
        if self.peek() == Some(b'n') {
            return self.skip().map(|_| None);
        }
        self.num().map(Some)
    }

    /// Texto, vazio quando vem null.
    pub fn maybe_str(&mut self) -> R<String> {
        if self.peek() == Some(b'n') {
            return self.skip().map(|_| String::new());
        }
        self.str().map(Cow::into_owned)
    }

    pub fn is_true(&mut self) -> R<bool> {
        let yes = self.peek() == Some(b't');
        self.skip().map(|_| yes)
    }

    pub fn skip(&mut self) -> R<()> {
        let mut depth = 0u32;
        loop {
            match self.peek().ok_or(())? {
                b'"' => {
                    self.str()?;
                }
                b'{' | b'[' => {
                    depth += 1;
                    self.i += 1;
                }
                b'}' | b']' if depth > 0 => {
                    depth -= 1;
                    self.i += 1;
                }
                b',' | b':' if depth > 0 => {
                    self.i += 1;
                    continue;
                }
                b'}' | b']' | b',' | b':' => return Err(()),
                _ => {
                    let start = self.i;
                    while matches!(self.b.get(self.i), Some(c) if c.is_ascii_alphanumeric()
                        || matches!(c, b'-' | b'+' | b'.'))
                    {
                        self.i += 1;
                    }
                    if self.i == start {
                        return Err(());
                    }
                }
            }
            if depth == 0 {
                return Ok(());
            }
        }
    }
}

fn finite(v: f64) -> R<f64> {
    if v.is_finite() { Ok(v) } else { Err(()) }
}

fn hex4(s: &str) -> R<u32> {
    let hex = s.get(..4).filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or(())?;
    u32::from_str_radix(hex, 16).map_err(|_| ())
}

fn unescape(raw: &str) -> R<String> {
    let mut out = String::with_capacity(raw.len());
    let mut it = raw.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next().ok_or(())? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' | 'f' => {}
            'u' => {
                let mut code = hex4(it.as_str())?;
                it = it.as_str()[4..].chars();
                // Emoji vem em duas metades: "\ud83d\ude00".
                if (0xD800..0xDC00).contains(&code) {
                    let low = it.as_str().strip_prefix("\\u").and_then(|s| hex4(s).ok());
                    if let Some(low) = low.filter(|l| (0xDC00..0xE000).contains(l)) {
                        code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                        it = it.as_str()[6..].chars();
                    }
                }
                out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_and_skips_unknown() {
        let mut j = Json::new(br#" [ {"a":"1.5","x":{"y":[1,2,{"z":null}]},"b":-2e3} , {} ] "#);
        let mut seen = vec![];
        j.arr(|j| {
            j.obj(|k, j| match k {
                "a" | "b" => {
                    seen.push(j.num()?);
                    Ok(())
                }
                _ => j.skip(),
            })
        })
        .unwrap();
        assert_eq!(seen, vec![1.5, -2000.0]);
    }

    #[test]
    fn rejects_broken_input() {
        for bad in ["", "[", "[1", "{\"a\"", "{\"a\":}", "[1,]", "\"abc", "\"a\\", "NaN]"] {
            let mut j = Json::new(bad.as_bytes());
            let r = match bad.as_bytes().first() {
                Some(b'{') => j.obj(|_, j| j.skip()),
                Some(b'"') => j.str().map(|_| ()),
                _ => j.arr(|j| j.num().map(|_| ())),
            };
            assert!(r.is_err(), "aceitou {bad:?}");
        }
    }

    #[test]
    fn unescapes() {
        assert_eq!(Json::new(br#""a\"b\u00e7""#).str().unwrap(), "a\"bç");
        assert_eq!(Json::new(br#""\ud83d\ude00!""#).str().unwrap(), "😀!");
        // Metade solta ou sequência cortada não derruba nada.
        assert_eq!(Json::new(br#""\ud83dx\ude00""#).str().unwrap(), "\u{FFFD}x\u{FFFD}");
        assert_eq!(Json::new(br#""\ud83d\u0041""#).str().unwrap(), "\u{FFFD}A");
        for bad in [r#""\u00""#, r#""\u+123""#, "\"\\u00é1\""] {
            assert!(Json::new(bad.as_bytes()).str().is_err(), "{bad}");
        }
    }
}
