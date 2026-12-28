//! INI mínimo que preserva comentários, ordem e chaves desconhecidas.
//! Continua legível pela versão AutoHotkey (API de perfil do Windows).

use std::path::Path;

#[derive(Default, Clone, PartialEq, Debug)]
pub struct Ini {
    lines: Vec<String>,
}

impl Ini {
    pub fn parse(text: &str) -> Self {
        Self { lines: text.lines().map(str::to_owned).collect() }
    }

    pub fn decode(bytes: &[u8]) -> Self {
        let text = if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
            let wide: Vec<u16> =
                rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&wide)
        } else {
            let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            match std::str::from_utf8(body) {
                Ok(s) => s.to_owned(),
                // Arquivo ANSI antigo: para os acentos do português, Latin-1 basta.
                Err(_) => body.iter().map(|b| *b as char).collect(),
            }
        };
        Self::parse(&text)
    }

    pub fn load(path: &Path) -> std::io::Result<Self> {
        Ok(Self::decode(&std::fs::read(path)?))
    }

    fn encode(&self) -> Vec<u8> {
        let mut text = self.lines.join("\r\n");
        text.push_str("\r\n");
        if text.is_ascii() {
            return text.into_bytes();
        }
        // UTF-16 com BOM é o único formato não ANSI que a API de perfil lê.
        let mut out = vec![0xFF, 0xFE];
        out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        out
    }

    /// Grava em arquivo temporário no mesmo volume e troca de uma vez.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        std::fs::write(&tmp, self.encode())?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    fn section_range(&self, section: &str) -> Option<(usize, usize)> {
        let is_header = |l: &str| l.trim().starts_with('[') && l.trim().ends_with(']');
        let start = self.lines.iter().position(|l| {
            let t = l.trim();
            is_header(t) && t[1..t.len() - 1].trim().eq_ignore_ascii_case(section)
        })?;
        let end = self.lines[start + 1..]
            .iter()
            .position(|l| is_header(l))
            .map_or(self.lines.len(), |p| start + 1 + p);
        Some((start + 1, end))
    }

    fn find(&self, section: &str, key: &str) -> Option<usize> {
        let (a, b) = self.section_range(section)?;
        (a..b).find(|&i| {
            let l = self.lines[i].trim_start();
            !l.starts_with(';')
                && l.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        })
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        let i = self.find(section, key)?;
        self.lines[i].split_once('=').map(|(_, v)| v.trim().trim_matches('"'))
    }

    /// Pares de uma seção, na ordem do arquivo.
    pub fn section(&self, section: &str) -> Vec<(&str, &str)> {
        let Some((a, b)) = self.section_range(section) else { return vec![] };
        self.lines[a..b]
            .iter()
            .filter(|l| !l.trim_start().starts_with(';'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim(), v.trim().trim_matches('"')))
            .collect()
    }

    pub fn unset(&mut self, section: &str, key: &str) {
        if let Some(i) = self.find(section, key) {
            self.lines.remove(i);
        }
    }

    pub fn remove(&mut self, section: &str) {
        if let Some((a, b)) = self.section_range(section) {
            self.lines.drain(a - 1..b);
        }
    }

    pub fn set(&mut self, section: &str, key: &str, value: &str) {
        let line = format!("{key}={value}");
        if let Some(i) = self.find(section, key) {
            self.lines[i] = line;
        } else if let Some((a, mut b)) = self.section_range(section) {
            while b > a && self.lines[b - 1].trim().is_empty() {
                b -= 1;
            }
            self.lines.insert(b, line);
        } else {
            self.lines.push(format!("[{section}]"));
            self.lines.push(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_unknown_lines_and_updates_in_place() {
        let mut i = Ini::parse("\r\n; meu comentario\r\n[A]\r\nx=1\r\nOutra=2\r\n\r\n[B]\r\ny=3");
        i.set("a", "X", "9");
        i.set("A", "novo", "5");
        i.set("C", "z", "7");
        assert_eq!(i.get("A", "x"), Some("9"));
        assert_eq!(i.get("B", "x"), None);
        let text = String::from_utf8(i.encode()).unwrap();
        assert!(text.contains("; meu comentario"));
        assert!(text.contains("Outra=2\r\nnovo=5\r\n\r\n[B]"));
        assert!(text.ends_with("[C]\r\nz=7\r\n"));
    }

    #[test]
    fn reads_and_removes_whole_sections() {
        let mut i = Ini::parse("[A]\nx=1\n[B]\n; nota\ny = 2\nz=\"3\"\n[C]\nw=4");
        assert_eq!(i.section("b"), [("y", "2"), ("z", "3")]);
        i.remove("B");
        i.remove("nada");
        assert_eq!(i, Ini::parse("[A]\nx=1\n[C]\nw=4"));
        assert!(i.section("B").is_empty());
    }

    #[test]
    fn decodes_ansi_utf8_and_utf16() {
        let ansi = b"[S]\r\nn=Jo\xE3o\r\n";
        assert_eq!(Ini::decode(ansi).get("S", "n"), Some("João"));
        assert_eq!(Ini::decode("\u{FEFF}[S]\nn=João".as_bytes()).get("S", "n"), Some("João"));
        let again = Ini::decode(&Ini::decode(ansi).encode());
        assert_eq!(again.get("S", "n"), Some("João"));
    }

    #[test]
    fn survives_garbage() {
        for t in ["", "[", "]", "[]", "=", "[A]\n=\n==", "sem secao=1"] {
            let mut i = Ini::parse(t);
            assert_eq!(i.get("A", "k"), None);
            i.set("A", "k", "1");
            assert_eq!(i.get("A", "k"), Some("1"), "{t:?}");
        }
    }
}
