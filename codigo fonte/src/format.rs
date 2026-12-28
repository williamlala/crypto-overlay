//! Texto de preço e variação, nos formatos brasileiro e americano.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Locale {
    Br,
    Us,
}

pub fn number(v: f64, decimals: usize, loc: Locale) -> String {
    let text = format!("{:.*}", decimals, v.abs());
    let (int, dec) = text.split_once('.').unwrap_or((&text, ""));
    let (group, point) = if loc == Locale::Br { ('.', ',') } else { (',', '.') };
    let mut out = String::with_capacity(text.len() + 6);
    if v < 0.0 && text.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push('−');
    }
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    if !dec.is_empty() {
        out.push(point);
        out.push_str(dec);
    }
    out
}

/// Casas decimais: centavos a partir de 1; abaixo disso, 4 algarismos
/// significativos, para PEPE e SHIB não virarem "0,00".
fn decimals(v: f64) -> usize {
    if v >= 1.0 || v <= 0.0 {
        return 2;
    }
    let zeros = (-v.log10()).ceil() as usize - 1;
    (zeros + 4).min(10)
}

pub fn price(v: f64, short: bool, loc: Locale) -> String {
    if short {
        for (limit, unit) in [(1e9, "B"), (1e6, "M"), (1e3, "K")] {
            // 999.999 arredondaria para "1.000,00K": já é "1,00M".
            if v >= limit * 0.999_995 {
                return number(v / limit, 2, loc) + unit;
            }
        }
    }
    let text = number(v, decimals(v), loc);
    if v >= 1.0 || v <= 0.0 {
        return text;
    }
    // 0,5700 vira 0,57, mas nunca menos que duas casas.
    let min = 4;
    let kept = text.trim_end_matches('0').len().max(min);
    text[..kept].to_owned()
}

/// Texto e sinal (-1, 0, 1), já considerando o arredondamento.
pub fn change(v: f64, loc: Locale) -> (String, i8) {
    let rounded = (v * 100.0).round() / 100.0;
    let sign = if rounded > 0.0 { 1 } else if rounded < 0.0 { -1 } else { 0 };
    let plus = if sign > 0 { "+" } else { "" };
    (format!("{plus}{}%", number(rounded, 2, loc)), sign)
}

/// Valor digitado, em qualquer dos dois formatos: "50.000", "50,000.00",
/// "0,05", "50k". Um separador só, seguido de três dígitos, é dúvida: vale o
/// formato escolhido, menos em "0.123", que só pode ser decimal.
pub fn parse(text: &str, loc: Locale) -> Option<f64> {
    let t: String = text.chars().filter(|c| !c.is_whitespace() && !"$R€₿".contains(*c)).collect();
    let t = t.to_ascii_lowercase();
    let (t, unit) = match t.chars().last()? {
        'k' => (&t[..t.len() - 1], 1e3),
        'm' => (&t[..t.len() - 1], 1e6),
        _ => (t.as_str(), 1.0),
    };
    if !t.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',') {
        return None;
    }
    let count = |c: char| t.matches(c).count();
    let point = match (count('.'), count(',')) {
        (0, 0) => None,
        // Com os dois, o decimal é o último e só pode aparecer uma vez.
        (a, b) if a > 0 && b > 0 => {
            let i = t.rfind(['.', ','])?;
            if count(t.as_bytes()[i] as char) > 1 {
                return None;
            }
            Some(i)
        }
        (1, 0) | (0, 1) => t.find(['.', ',']).filter(|&i| {
            let group = if loc == Locale::Br { b'.' } else { b',' };
            let grouped = t.len() - i == 4 && (1..=3).contains(&i) && !t.starts_with('0');
            t.as_bytes()[i] != group || !grouped
        }),
        _ => None,
    };
    let digits = |s: &str| s.replace(['.', ','], "");
    let (int, dec) = point.map_or((t, ""), |i| (&t[..i], &t[i + 1..]));
    let v: f64 = format!("{}.{}", digits(int), dec).parse().ok()?;
    Some(v * unit).filter(|v| *v > 0.0 && *v < 1e15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_typed_values() {
        for (text, br, us) in [
            ("50000", 50000.0, 50000.0),
            ("50.000", 50000.0, 50.0),
            ("50,000", 50.0, 50000.0),
            ("50.000,25", 50000.25, 50000.25),
            ("$ 50,000.25", 50000.25, 50000.25),
            ("1.234.567", 1234567.0, 1234567.0),
            ("0,05", 0.05, 0.05),
            ("0.05", 0.05, 0.05),
            ("0.123", 0.123, 0.123),
            ("0,00000388", 0.00000388, 0.00000388),
            ("49.5k", 49500.0, 49500.0),
            ("1,2M", 1.2e6, 1.2e6),
            ("60.", 60.0, 60.0),
            (",5", 0.5, 0.5),
        ] {
            assert_eq!((parse(text, Locale::Br), parse(text, Locale::Us)), (Some(br), Some(us)), "{text}");
        }
        for bad in ["", " ", "abc", "0", "-5", "1.2.3,4,5", "k", ".", "1e5", "99999999999999999"] {
            assert_eq!(parse(bad, Locale::Us), None, "{bad}");
        }
    }

    #[test]
    fn prices() {
        let br = |v| price(v, false, Locale::Br);
        assert_eq!(br(49459.91), "49.459,91");
        assert_eq!(br(1234567.0), "1.234.567,00");
        assert_eq!(br(999.999), "1.000,00");
        assert_eq!(br(60.29), "60,29");
        assert_eq!(br(1.0), "1,00");
        assert_eq!(br(0.57), "0,57");
        assert_eq!(br(0.5), "0,50");
        assert_eq!(br(0.1), "0,10");
        assert_eq!(br(0.04923), "0,04923");
        assert_eq!(br(0.00000388), "0,00000388");
        assert_eq!(br(0.0), "0,00");
        assert_eq!(price(49459.91, false, Locale::Us), "49,459.91");
    }

    #[test]
    fn short_prices() {
        assert_eq!(price(49459.91, true, Locale::Br), "49,46K");
        assert_eq!(price(2.5e6, true, Locale::Us), "2.50M");
        assert_eq!(price(999_999.0, true, Locale::Us), "1.00M");
        assert_eq!(price(999_990.0, true, Locale::Us), "999.99K");
        assert_eq!(price(999.999, true, Locale::Us), "1.00K");
        assert_eq!(price(60.29, true, Locale::Br), "60,29");
    }

    #[test]
    fn changes() {
        assert_eq!(change(1.234, Locale::Br), ("+1,23%".into(), 1));
        assert_eq!(change(-0.956, Locale::Br), ("−0,96%".into(), -1));
        assert_eq!(change(-0.001, Locale::Br), ("0,00%".into(), 0));
    }
}
