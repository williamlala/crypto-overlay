//! O overlay em si: mede o conteúdo, decide o tamanho da janela e desenha.

use crate::gfx::{color, Canvas, Gfx, Rect, Text, REGULAR, SEMIBOLD};
use crate::market::label;
use crate::taskbar::Side;
use crate::theme::{coin, mix, Theme};
use windows::core::Result;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Row {
    pub coin: String,
    pub sign: &'static str,
    pub price: String,
    /// Texto e direção (-1, 0, 1).
    pub change: Option<(String, i8)>,
    /// Altura de 0 a `LEVELS`, já quantizada: variação invisível não redesenha.
    pub spark: Vec<u8>,
    pub trend: i8,
    /// O alarme desta moeda está tocando.
    pub ringing: bool,
    /// Rede e endereço de um token, enquanto o mouse está no overlay.
    pub contract: Option<(String, String)>,
}

pub const LEVELS: f32 = 40.0;

/// Tudo que aparece na tela. Se dois `View` são iguais, não há o que desenhar.
#[derive(Clone, PartialEq, Debug)]
pub struct View {
    pub rows: Vec<Row>,
    pub inline: bool,
    pub icons: bool,
    pub chart: bool,
    pub stale: bool,
    pub message: Option<&'static str>,
    pub opacity: i32,
    pub click_through: bool,
    pub theme: Theme,
}

pub fn quantize(closes: &[f32], live: Option<f32>) -> Vec<u8> {
    let mut pts = closes.to_vec();
    if let (Some(last), Some(v)) = (pts.last_mut(), live) {
        *last = v;
    }
    let (lo, hi) = pts.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    let span = hi - lo;
    pts.iter()
        .map(|v| if span > 0.0 { ((v - lo) / span * LEVELS).round() as u8 } else { LEVELS as u8 / 2 })
        .collect()
}

/// Fundo atrás de uma moeda cujo alarme está tocando.
const RINGING: u32 = 0xF5A524;

/// Logos com traço próprio, em coordenadas de 0 a 64.
fn draw_known(cv: &Canvas, g: &Gfx, code: &str, x: f32, y: f32, d: f32, alpha: f32) -> bool {
    let k = d / 64.0;
    let pt = |p: &(f32, f32)| (x + p.0 * k, y + p.1 * k);
    let pts = |p: &[(f32, f32)]| p.iter().map(pt).collect::<Vec<_>>();
    let disc = |rgb: u32| cv.fill(Rect::new(x, y, d, d), d / 2.0, color(rgb, alpha));
    let white = |a: f32| color(0xFFFFFF, a * alpha);
    match code {
        "BTC" => {
            disc(0xF7931A);
            // O "B" inteiro é inclinado 14 graus.
            let (sin, cos) = 14f32.to_radians().sin_cos();
            let turn = |p: &(f32, f32)| {
                let (a, b) = (p.0 - 32.0, p.1 - 32.0);
                (32.0 + a * cos - b * sin, 32.0 + a * sin + b * cos)
            };
            let draw = |p: &[(f32, f32)], w: f32| {
                cv.polyline(g, &pts(&p.iter().map(turn).collect::<Vec<_>>()), w * k, white(1.0));
            };
            for (right, top, r) in [(35.0, 17.0, 7.5), (37.0, 32.0, 8.0)] {
                let mut p = vec![(24.0, top)];
                p.extend((0..=12).map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 12.0;
                    (right + r * a.sin(), top + r - r * a.cos())
                }));
                p.extend([(24.0, top + 2.0 * r), (24.0, top)]);
                draw(&p, 5.0);
            }
            for (px, py) in [(28.0, 11.0), (35.0, 11.0), (28.0, 48.0), (35.0, 48.0)] {
                draw(&[(px, py), (px, py + 6.0)], 4.0);
            }
        }
        "ETH" => {
            disc(0x627EEA);
            for (p, a) in [
                ([(32.0, 9.0), (47.0, 33.0), (32.0, 42.0)], 1.0),
                ([(32.0, 9.0), (32.0, 42.0), (17.0, 33.0)], 0.75),
                ([(32.0, 45.0), (47.0, 36.0), (32.0, 56.0)], 1.0),
                ([(32.0, 45.0), (32.0, 56.0), (17.0, 36.0)], 0.75),
            ] {
                cv.polygon(g, &pts(&p), white(a));
            }
        }
        "SOL" => {
            disc(0x14151A);
            // Sem esta borda o disco preto some nos temas escuros.
            cv.stroke(Rect::new(x, y, d, d).inset(0.5), d / 2.0 - 0.5, 1.0, color(0x8A8F9C, 0.45 * alpha));
            for (top, forward) in [(18.0, true), (28.5, false), (39.0, true)] {
                let (a, b) = if forward { (22.0, 15.0) } else { (15.0, 22.0) };
                let bar = [(a, top), (a + 27.0, top), (b + 27.0, top + 7.0), (b, top + 7.0)];
                let (from, to) = (pt(&(15.0, top + 7.0)), pt(&(49.0, top)));
                cv.polygon_gradient(g, &pts(&bar), from, to, color(0x9945FF, alpha), color(0x14F195, alpha));
            }
        }
        "BNB" => {
            disc(0xF3BA2F);
            let bent = [(32.0, 11.0), (44.0, 23.0), (39.5, 27.5), (32.0, 20.0), (24.5, 27.5), (20.0, 23.0)];
            cv.polygon(g, &pts(&bent), white(1.0));
            cv.polygon(g, &pts(&bent.map(|p| (p.0, 64.0 - p.1))), white(1.0));
            for (cx, r) in [(32.0, 7.0), (17.5, 4.5), (46.5, 4.5)] {
                cv.polygon(g, &pts(&[(cx, 32.0 - r), (cx + r, 32.0), (cx, 32.0 + r), (cx - r, 32.0)]), white(1.0));
            }
        }
        "TRX" => {
            disc(0xEB0029);
            cv.polyline(g, &pts(&[(15.0, 17.0), (47.0, 24.0), (31.0, 50.0), (15.0, 17.0)]), 3.2 * k, white(1.0));
            cv.polyline(g, &pts(&[(15.0, 17.0), (33.0, 31.0), (31.0, 50.0)]), 2.6 * k, white(1.0));
            cv.polyline(g, &pts(&[(33.0, 31.0), (47.0, 24.0)]), 2.6 * k, white(1.0));
        }
        _ => return false,
    }
    true
}

pub fn draw_coin(cv: &Canvas, g: &Gfx, code: &str, x: f32, mid: f32, d: f32, alpha: f32) {
    if draw_known(cv, g, code, x, mid - d / 2.0, d, alpha) {
        return;
    }
    let c = coin(code);
    let r = Rect::new(x, mid - d / 2.0, d, d);
    let shade = |t: f32, to: u32| color(mix(c.color, to, t), alpha);
    cv.fill_gradient(r, d / 2.0, shade(0.18, 0xFFFFFF), shade(0.12, 0));
    let letter = label(code).chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let glyph = if c.glyph.is_empty() { &letter } else { c.glyph };
    if let Ok(t) = g.text(glyph, d * 0.62, SEMIBOLD, d * 2.0) {
        cv.text_mid(&t, x + (d - t.w) / 2.0, mid, color(0xFFFFFF, alpha));
    }
}

/// A marca do programa, igual ao ícone do executável.
pub fn draw_logo(cv: &Canvas, g: &Gfx, x: f32, mid: f32, d: f32) {
    let y = mid - d / 2.0;
    let at = |px: f32, py: f32| (x + d * px, y + d * py);
    let dot = |r: f32, rgb: u32| {
        let (cx, cy) = at(0.72, 0.31);
        cv.fill(Rect::new(cx - r * d, cy - r * d, 2.0 * r * d, 2.0 * r * d), r * d, color(rgb, 1.0));
    };
    cv.fill_gradient(Rect::new(x, y, d, d), 0.235 * d, color(0x17B897, 1.0), color(0x0B5E80, 1.0));
    let line = [at(0.17, 0.73), at(0.37, 0.51), at(0.52, 0.64), at(0.70, 0.36)];
    cv.polyline(g, &line, 0.09 * d, color(0xFFFFFF, 1.0));
    dot(0.155, 0xFFC542);
    dot(0.085, 0xE89A14);
}

/// Rede e contrato, numa linha pequena.
struct Contract {
    chain: Text,
    address: Text,
}

impl Contract {
    const H: f32 = 15.0;
    const GAP: f32 = 7.0;

    fn new(g: &Gfx, row: &Row) -> Result<Option<Self>> {
        const MAX: f32 = 420.0;
        let Some((chain, address)) = &row.contract else { return Ok(None) };
        Ok(Some(Self { chain: g.text(chain, 10.5, REGULAR, MAX)?, address: g.text(address, 10.5, SEMIBOLD, MAX)? }))
    }

    fn w(&self) -> f32 {
        self.chain.w + Self::GAP + self.address.w
    }
}

struct Cell {
    ticker: Text,
    sign: Text,
    price: Text,
    change: Option<Text>,
}

/// Reparte larguras em linhas que cabem em `max`, com `gap` entre itens.
fn wrap(widths: &[f32], gap: f32, max: f32) -> Vec<std::ops::Range<usize>> {
    let mut lines = vec![];
    let (mut from, mut used) = (0, 0.0);
    for (i, w) in widths.iter().enumerate() {
        if i > from && used + gap + w > max {
            lines.push(from..i);
            (from, used) = (i, *w);
        } else {
            used += if i > from { gap + w } else { *w };
        }
    }
    lines.push(from..widths.len());
    lines
}

/// Desenha `v` e devolve o bitmap no tamanho exato do conteúdo. `max_w` é a
/// largura do monitor, em unidades lógicas.
pub fn render(g: &Gfx, v: &View, scale: f32, max_w: f32) -> Result<Canvas> {
    const MAX: f32 = 400.0;
    let (ticker_size, price_size, change_size) = if v.inline { (12.0, 13.5, 11.5) } else { (13.0, 14.0, 11.5) };
    let cells = v
        .rows
        .iter()
        .map(|r| {
            Ok(Cell {
                ticker: g.text(label(&r.coin), ticker_size, SEMIBOLD, MAX)?,
                sign: g.text(r.sign, price_size - 2.5, REGULAR, MAX)?,
                price: g.text(&r.price, price_size, SEMIBOLD, MAX)?,
                change: r.change.as_ref().map(|c| g.text(&c.0, change_size, SEMIBOLD, MAX)).transpose()?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let message = v.message.map(|m| g.text(m, 12.0, REGULAR, MAX)).transpose()?;
    let contracts = v.rows.iter().map(|r| Contract::new(g, r)).collect::<Result<Vec<_>>>()?;

    let t = &v.theme;
    let dim = if v.stale { 0.55 } else { 1.0 };
    let halo = (v.opacity < 45).then(|| color(if t.dark { 0x000000 } else { 0xFFFFFF }, 0.24));
    let main = color(t.text, dim);
    let soft = if halo.is_some() { color(mix(t.muted, t.text, 0.5), dim) } else { color(t.muted, dim) };
    let tone = |d: i8| match d {
        1 => t.up,
        -1 => t.down,
        _ => t.muted,
    };

    let max = |f: &dyn Fn(&Cell) -> f32| cells.iter().map(f).fold(0.0, f32::max);
    let has_chart = v.chart && v.rows.iter().any(|r| r.spark.len() > 1);
    let price_w = |c: &Cell| c.sign.w + 3.0 + c.price.w;

    let start = |w: f32, h: f32, radius: f32| -> Result<Canvas> {
        // Pixel inteiro: borda nítida e sem faixa transparente na lateral.
        let (pw, ph) = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
        let cv = Canvas::new(g, pw.max(1), ph.max(1), scale, false)?;
        cv.begin(color(0, 0.0))?;
        let r = Rect::new(0.0, 0.0, pw as f32 / scale, ph as f32 / scale);
        // Alfa mínimo de 1/255 mantém a área clicável quando o fundo some.
        let a = (v.opacity as f32 / 100.0).max(if v.click_through { 0.0 } else { 0.006 });
        cv.fill_gradient(r, radius, color(t.bg, a), color(t.bg2, a));
        let edge = if t.dark { 0xFFFFFF } else { 0x000000 };
        cv.stroke(r.inset(0.5), radius - 0.5, 1.0, color(edge, 0.12 * a));
        Ok(cv)
    };
    let spark = |cv: &Canvas, row: &Row, r: Rect| sparkline(cv, g, row, r, tone(row.trend), dim);
    let contract = |cv: &Canvas, c: &Contract, x: f32, mid: f32| {
        cv.text_halo(&c.chain, x, mid, soft, halo);
        cv.text_halo(&c.address, x + c.chain.w + Contract::GAP, mid, main, halo);
    };
    let alert = |cv: &Canvas, x: f32, y: f32| {
        if v.stale {
            cv.fill(Rect::new(x - 3.0, y - 3.0, 6.0, 6.0), 3.0, color(0xF5A524, 1.0));
        }
    };

    if v.inline {
        const H: f32 = 34.0;
        const PAD: f32 = 12.0;
        const GAP: f32 = 25.0;
        let width = |c: &Cell| {
            let icon = if v.icons { 18.0 + 7.0 } else { 0.0 };
            let chart = if has_chart { 40.0 + 9.0 } else { 0.0 };
            icon + c.ticker.w + 7.0 + chart + price_w(c) + c.change.as_ref().map_or(0.0, |t| t.w + 7.0)
        };
        // Muitas moedas não cabem numa faixa só: continua na linha de baixo.
        let mut widths: Vec<f32> = cells.iter().map(&width).collect();
        widths.extend(message.as_ref().map(|m| m.w));
        let lines = wrap(&widths, GAP, max_w - 2.0 * PAD - 16.0);
        let line_w = |r: &std::ops::Range<usize>| widths[r.clone()].iter().sum::<f32>() + GAP * (r.len() - 1) as f32;
        let content = lines.iter().map(line_w).fold(0.0, f32::max);
        let step = H - 6.0;
        // Os contratos vão embaixo, cada um com o nome da moeda.
        let notes: Vec<_> = cells.iter().zip(&contracts).filter_map(|(c, k)| Some((&c.ticker, k.as_ref()?))).collect();
        let content = notes.iter().map(|(t, k)| t.w + 7.0 + k.w()).fold(content, f32::max);
        let notes_h = if notes.is_empty() { 0.0 } else { Contract::H * notes.len() as f32 + 3.0 };
        let full_w = content + 2.0 * PAD;
        let prices_h = H + step * (lines.len() - 1) as f32;
        let cv = start(full_w, prices_h + notes_h, 10.0)?;
        for (i, (ticker, k)) in notes.iter().enumerate() {
            let mid = prices_h - 4.0 + Contract::H * (i as f32 + 0.5);
            cv.text_halo(ticker, PAD, mid, soft, halo);
            contract(&cv, k, PAD + ticker.w + 7.0, mid);
        }
        for (n, line) in lines.iter().enumerate() {
            let mid = H / 2.0 + step * n as f32;
            let mut x = PAD;
            for i in line.clone() {
                if i > line.start {
                    cv.fill(Rect::new(x - GAP / 2.0, mid - 8.0, 1.0, 16.0), 0.0, color(t.text, 0.14));
                }
                let next = x + widths[i] + GAP;
                if v.rows.get(i).is_some_and(|r| r.ringing) {
                    cv.fill(Rect::new(x - 7.0, mid - 12.0, widths[i] + 14.0, 24.0), 7.0, color(RINGING, 0.34));
                }
                let (Some(c), Some(row)) = (cells.get(i), v.rows.get(i)) else {
                    if let Some(m) = &message {
                        cv.text_halo(m, x, mid, soft, halo);
                    }
                    break;
                };
                if v.icons {
                    draw_coin(&cv, g, &row.coin, x, mid, 18.0, dim);
                    x += 25.0;
                }
                cv.text_halo(&c.ticker, x, mid, soft, halo);
                x += c.ticker.w + 7.0;
                if has_chart {
                    spark(&cv, row, Rect::new(x, mid - 7.0, 40.0, 13.0));
                    x += 49.0;
                }
                cv.text_halo(&c.sign, x, mid, soft, halo);
                cv.text_halo(&c.price, x + c.sign.w + 3.0, mid, main, halo);
                x += price_w(c) + 7.0;
                if let (Some(ch), Some((_, d))) = (&c.change, &row.change) {
                    cv.text_halo(ch, x, mid, color(tone(*d), dim), halo);
                }
                x = next;
            }
        }
        alert(&cv, full_w - 7.0, 7.0);
        cv.end()?;
        return Ok(cv);
    }

    const ROW: f32 = 29.0;
    const PAD_X: f32 = 12.0;
    const PAD_Y: f32 = 6.0;
    let icon_w = if v.icons { 20.0 + 9.0 } else { 0.0 };
    let ticker_w = max(&|c| c.ticker.w);
    let chart_w = if has_chart { 50.0 } else { 0.0 };
    let prices_w = max(&price_w);
    let change_w = max(&|c| c.change.as_ref().map_or(0.0, |t| t.w + 12.0));
    let gap = |w: f32, g: f32| if w > 0.0 { w + g } else { 0.0 };
    let content = icon_w + ticker_w + gap(chart_w, 13.0) + 14.0 + prices_w + gap(change_w, 10.0);
    let content = content.max(message.as_ref().map_or(0.0, |m| m.w));
    let content = contracts.iter().flatten().map(|k| icon_w + k.w()).fold(content, f32::max);
    let extra = |i: usize| Contract::H * contracts[..i].iter().flatten().count() as f32;
    let msg_h = if message.is_some() { 21.0 } else { 0.0 };
    let (w, h) = (content + 2.0 * PAD_X, ROW * cells.len() as f32 + extra(cells.len()) + 2.0 * PAD_Y + msg_h);
    let cv = start(w, h, 12.0)?;
    let right = w - PAD_X;
    for (i, (c, row)) in cells.iter().zip(&v.rows).enumerate() {
        let top = PAD_Y + ROW * i as f32 + extra(i);
        let mid = top + ROW / 2.0;
        if i > 0 && v.opacity >= 20 {
            cv.fill(Rect::new(PAD_X, top, content, 1.0), 0.0, color(t.text, 0.06));
        }
        if row.ringing {
            cv.fill(Rect::new(PAD_X - 7.0, top + 1.0, content + 14.0, ROW - 2.0), 7.0, color(RINGING, 0.34));
        }
        if let Some(k) = &contracts[i] {
            contract(&cv, k, PAD_X + icon_w, top + ROW + Contract::H / 2.0 - 4.0);
        }
        let mut x = PAD_X;
        if v.icons {
            draw_coin(&cv, g, &row.coin, x, mid, 20.0, dim);
            x += icon_w;
        }
        cv.text_halo(&c.ticker, x, mid, main, halo);
        if has_chart {
            spark(&cv, row, Rect::new(x + ticker_w + 13.0, mid - 7.0, chart_w, 14.0));
        }
        let price_right = right - gap(change_w, 10.0);
        let price_left = price_right - c.price.w;
        cv.text_halo(&c.sign, price_left - 3.0 - c.sign.w, mid, soft, halo);
        cv.text_halo(&c.price, price_left, mid, main, halo);
        if let (Some(ch), Some((_, d))) = (&c.change, &row.change) {
            let pill = Rect::new(right - change_w, mid - 9.0, change_w, 18.0);
            cv.fill(pill, 5.0, color(tone(*d), 0.15 * (v.opacity as f32 / 100.0).max(0.4)));
            cv.text_halo(ch, pill.right() - 6.0 - ch.w, mid, color(tone(*d), dim), halo);
        }
    }
    if let Some(m) = &message {
        cv.text_halo(m, PAD_X, h - PAD_Y - msg_h / 2.0 + 1.0, soft, halo);
    }
    alert(&cv, w - 7.0, 7.0);
    cv.end()?;
    Ok(cv)
}

/// O mesmo conteúdo no formato da barra de tarefas: duas linhas por moeda, sem
/// moldura, sobre as cores da própria barra.
pub struct Bar {
    cells: Vec<(Cell, f32)>,
    chart: bool,
    two: bool,
    h: f32,
    /// Largura necessária, em unidades lógicas.
    pub need: f32,
}

impl Bar {
    /// Margem do lado de fora e do lado dos ícones da barra, que já têm a sua.
    const PAD: (f32, f32) = (12.0, 6.0);
    /// Quanto cada moeda pode se afastar da anterior para preencher uma sobra.
    const SPREAD: f32 = 24.0;
    const GAP: f32 = 18.0;
    const CHART: f32 = 34.0;

    /// Não cabendo em `max`, sai primeiro o gráfico e depois as últimas moedas;
    /// a dica que abre com o mouse continua mostrando todas.
    pub fn new(g: &Gfx, v: &View, h: f32, max: f32) -> Result<Self> {
        const MAX: f32 = 300.0;
        let two = h >= 40.0;
        let mut cells = vec![];
        for r in &v.rows {
            let c = Cell {
                ticker: g.text(label(&r.coin), 11.0, SEMIBOLD, MAX)?,
                sign: g.text(r.sign, 10.5, REGULAR, MAX)?,
                price: g.text(&r.price, 13.0, SEMIBOLD, MAX)?,
                change: r.change.as_ref().map(|c| g.text(&c.0, 11.0, SEMIBOLD, MAX)).transpose()?,
            };
            let change = c.change.as_ref().map_or(0.0, |t| t.w + 6.0);
            let price = c.sign.w + 3.0 + c.price.w;
            let text = if two { price.max(c.ticker.w + change) } else { c.ticker.w + 6.0 + price + change };
            let w = text + if v.icons { Self::icon(two) + 8.0 } else { 0.0 };
            cells.push((c, w));
        }
        let has_chart = v.chart && v.rows.iter().any(|r| r.spark.len() > 1);
        let total = |cells: &[(Cell, f32)], chart: bool| {
            let extra = if chart { Self::CHART + 8.0 } else { 0.0 };
            let n = cells.len() as f32;
            cells.iter().map(|c| c.1 + extra).sum::<f32>() + Self::GAP * (n - 1.0).max(0.0) + Self::PAD.0 + Self::PAD.1
        };
        let chart = has_chart && total(&cells, true) <= max;
        while cells.len() > 1 && total(&cells, chart) > max {
            cells.pop();
        }
        Ok(Self { need: total(&cells, chart), cells, chart, two, h })
    }

    fn icon(two: bool) -> f32 {
        if two { 22.0 } else { 16.0 }
    }

    /// `px` é o tamanho da janela. `ground` tem uma cor por linha da barra;
    /// vazio quando ela já aparece por trás.
    pub fn draw(&self, g: &Gfx, v: &View, scale: f32, px: (i32, i32), side: Side, ground: &[u32], hot: bool) -> Result<Canvas> {
        let w = px.0.max(1);
        let cv = Canvas::new(g, w, px.1.max(1), scale, false)?;
        // Alfa 1 de 255: não se vê, mas o mouse encontra a janela.
        cv.begin(color(if v.theme.dark { 0 } else { 0xFFFFFF }, 1.0 / 255.0))?;
        let full = w as f32 / scale;
        let mut from = 0;
        for i in 1..=ground.len() {
            if i == ground.len() || ground[i] != ground[from] {
                let strip = Rect::new(0.0, from as f32 / scale, full, (i - from) as f32 / scale);
                cv.fill(strip, 0.0, color(ground[from], 1.0));
                from = i;
            }
        }
        let t = &v.theme;
        // A sobra se divide entre as moedas; o que passar disso fica na ponta.
        let spare = (full - self.need).max(0.0);
        let n = self.cells.len().max(1) as f32;
        let spread = (spare / n).min(Self::SPREAD);
        let left = match side {
            Side::Left => Self::PAD.0,
            Side::Center => Self::PAD.0 + spread + spare - spread * n,
            Side::Right => Self::PAD.1,
        };
        if hot {
            let end = left + self.need - Self::PAD.0 - Self::PAD.1 + spread * (n - 1.0);
            let r = Rect::new(left - 6.0, 4.0, end - left + 12.0, self.h - 8.0);
            cv.fill(r, 5.0, color(0xFFFFFF, if t.dark { 0.08 } else { 0.70 }));
        }
        let dim = if v.stale { 0.55 } else { 1.0 };
        let (main, soft) = (color(t.text, dim), color(mix(t.muted, t.text, 0.35), dim));
        let tone = |d: i8| match d {
            1 => t.up,
            -1 => t.down,
            _ => t.muted,
        };
        let mid = self.h / 2.0;
        let mut x = left;
        for ((c, cell_w), row) in self.cells.iter().zip(&v.rows) {
            let mut at = x;
            if row.ringing {
                let chart = if self.chart { Self::CHART + 8.0 } else { 0.0 };
                cv.fill(Rect::new(x - 6.0, 4.0, cell_w + chart + 12.0, self.h - 8.0), 5.0, color(RINGING, 0.38));
            }
            if v.icons {
                let d = Self::icon(self.two);
                draw_coin(&cv, g, &row.coin, at, mid, d, dim);
                at += d + 8.0;
            }
            let end = x + cell_w;
            let (top, low) = if self.two { (mid - 8.0, mid + 7.5) } else { (mid, mid) };
            cv.text_mid(&c.ticker, at, top, soft);
            if let (Some(ch), Some((_, d))) = (&c.change, &row.change) {
                let left = if self.two { at + c.ticker.w + 6.0 } else { end - ch.w };
                cv.text_mid(ch, left, top, color(tone(*d), dim));
            }
            let left = if self.two { at } else { at + c.ticker.w + 6.0 };
            cv.text_mid(&c.sign, left, low, soft);
            cv.text_mid(&c.price, left + c.sign.w + 3.0, low, main);
            x = end;
            if self.chart {
                let r = Rect::new(x + 8.0, mid - 8.0, Self::CHART, 15.0);
                sparkline(&cv, g, row, r, tone(row.trend), dim);
                x = r.right();
            }
            x += Self::GAP + spread;
        }
        if v.stale {
            cv.fill(Rect::new(full - 12.0, 7.0, 6.0, 6.0), 3.0, color(0xF5A524, 1.0));
        }
        cv.end()?;
        Ok(cv)
    }
}

fn sparkline(cv: &Canvas, g: &Gfx, row: &Row, r: Rect, rgb: u32, alpha: f32) {
    if row.spark.len() > 1 {
        let step = r.w / (row.spark.len() - 1) as f32;
        let y = |v: u8| r.bottom() - r.h * v as f32 / LEVELS;
        let pts: Vec<_> = row.spark.iter().enumerate().map(|(i, &v)| (r.x + step * i as f32, y(v))).collect();
        cv.sparkline(g, &pts, r.bottom() + 3.0, rgb, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_without_losing_items() {
        assert_eq!(wrap(&[10.0, 10.0, 10.0], 5.0, 100.0), [0..3]);
        assert_eq!(wrap(&[10.0, 10.0, 10.0], 5.0, 25.0), [0..2, 2..3]);
        // Item maior que a tela fica sozinho, sem laço infinito.
        assert_eq!(wrap(&[50.0, 60.0], 5.0, 20.0), [0..1, 1..2]);
        assert_eq!(wrap(&[], 5.0, 20.0), [0..0]);
    }

    #[test]
    fn quantizes_and_applies_live_price() {
        assert_eq!(quantize(&[1.0, 2.0, 3.0], None), [0, 20, 40]);
        assert_eq!(quantize(&[1.0, 2.0, 3.0], Some(1.0)), [0, 40, 0]);
        assert_eq!(quantize(&[5.0, 5.0], None), [20, 20]);
        assert!(quantize(&[], Some(1.0)).is_empty());
    }
}
