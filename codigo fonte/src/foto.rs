//! Conferência visual: desenha cada tela em arquivo, sem fotografar a área de
//! trabalho. Uso: cargo run --features foto -- --config <arquivo de teste>

use crate::alarm::{Alarm, State};
use crate::alert::{self, Line};
use crate::app::{with_app, App};
use crate::gfx::{Canvas, Gfx};
use crate::market::{chain_name, contract, long_address, Fiat};
use crate::settings::{self, Tab};
use crate::taskbar::Side;
use crate::lang::{self, Lang};
use crate::view::{quantize, render, Bar, Row, View};
use std::path::Path;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostQuitMessage, SetTimer};

/// Presos à janela do overlay: um temporizador sem janela faz o GetMessageW
/// falhar em sequência.
pub fn schedule() {
    with_app(|a| unsafe { SetTimer(Some(a.hwnd), 90, 7000, Some(shoot)) });
}

/// BMP de 24 bits; onde há transparência, mistura com um fundo listrado.
fn save(cv: &Canvas, path: &Path, transparent: bool) {
    let (w, h) = (cv.w as usize, cv.h as usize);
    let px = unsafe { std::slice::from_raw_parts(cv.bits, w * h * 4) };
    let m = if transparent { 14 } else { 0 };
    let (ow, oh) = (w + 2 * m, h + 2 * m);
    let stride = (ow * 3).div_ceil(4) * 4;
    let mut out = vec![0u8; 54 + stride * oh];
    out[..2].copy_from_slice(b"BM");
    let size = out.len() as u32;
    out[2..6].copy_from_slice(&size.to_le_bytes());
    out[10] = 54;
    out[14] = 40;
    out[18..22].copy_from_slice(&(ow as i32).to_le_bytes());
    out[22..26].copy_from_slice(&(-(oh as i32)).to_le_bytes());
    out[26] = 1;
    out[28] = 24;
    for y in 0..oh {
        for x in 0..ow {
            // Metade clara, metade escura, como uma janela qualquer atrás.
            let back = if (x / 60 + y / 40) % 2 == 0 { 238.0 } else { 62.0 };
            let inside = x >= m && x < m + w && y >= m && y < m + h;
            for c in 0..3 {
                let v = if inside {
                    let i = ((y - m) * w + x - m) * 4;
                    let a = if transparent { px[i + 3] as f32 / 255.0 } else { 1.0 };
                    px[i + c] as f32 + back * (1.0 - a)
                } else {
                    back
                };
                out[54 + y * stride + x * 3 + c] = v.min(255.0) as u8;
            }
        }
    }
    let _ = std::fs::write(path, out);
}

/// Tamanho e pixels com transparência, para montar as imagens do README.
fn raw(cv: &Canvas, path: &Path) {
    let px = unsafe { std::slice::from_raw_parts(cv.bits, (cv.w * cv.h * 4) as usize) };
    let _ = std::fs::write(path, [&cv.w.to_le_bytes(), &cv.h.to_le_bytes(), px].concat());
}

const WIF: &str = "WIF@EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm";

const CAKE: &str = "Cake@bsc:0x0E09FaBB73Bd3Ade0a17ECC321fD13a19e81cE82";

fn lines(t: [&str; 4]) -> Vec<Line> {
    [("BTC", t[0], t[1]), (WIF, t[2], t[3])]
        .map(|(c, a, b)| Line { coin: c.into(), title: a.into(), detail: b.into() })
        .into()
}

/// Artes em inglês, no dobro do tamanho.
fn art(app: &App, dir: &Path) {
    let g = &app.gfx;
    let mut v = sample(app);
    for (r, p) in v.rows.iter_mut().zip(["59.87", "49,312.40", "1,581.06"]) {
        r.price = p.into();
        r.change = r.change.take().map(|c| (c.0.replace(',', "."), c.1));
    }
    for t in &app.themes {
        for inline in [false, true] {
            let v = View { theme: t.clone(), inline, ..v.clone() };
            if let Ok(cv) = render(g, &v, 2.0, 1500.0) {
                raw(&cv, &dir.join(format!("{}-{}.rgba", t.id, if inline { "inline" } else { "vertical" })));
            }
        }
    }
    let mut ring = v.clone();
    ring.rows[1].ringing = true;
    if let Ok(cv) = render(g, &ring, 2.0, 1500.0) {
        raw(&cv, &dir.join("ringing.rgba"));
    }
    let mut ca = v.clone();
    for (r, (coin, price)) in ca.rows[1..].iter_mut().zip([(WIF, "0.1098"), (CAKE, "1.49")]) {
        (r.coin, r.price) = (coin.into(), price.into());
        r.contract = contract(coin).map(|(c, a)| (chain_name(c), long_address(a)));
    }
    if let Ok(cv) = render(g, &ca, 2.0, 1500.0) {
        raw(&cv, &dir.join("contract.rgba"));
    }
    for (name, i, compact) in [("bar-dark", 0, false), ("bar-light", 1, false), ("bar-compact", 0, true)] {
        let v = View { theme: app.themes[i].clone(), icons: !compact, chart: !compact, ..v.clone() };
        let bar = Bar::new(g, &v, 48.0, 900.0);
        if let Ok(cv) = bar.and_then(|b| b.draw(g, &v, 2.0, ((b.need * 2.0).ceil() as i32, 96), Side::Left, &[], false)) {
            raw(&cv, &dir.join(format!("{name}.rgba")));
        }
    }
    let l = lines(["BTC rose to $ 49,000.00", "Now $ 49,312.40 · 14:32", "WIF fell to $ 0.11", "Now $ 0.1098 · 14:32"]);
    for (i, n) in [(0, 1), (1, 2)] {
        if let Ok(cv) = alert::render(g, &l[..n], &app.themes[i], 2.0, true) {
            raw(&cv, &dir.join(format!("alert-{n}.rgba")));
        }
    }
}

fn sample(app: &App) -> View {
    let wave = |k: f32, up: f32| {
        let v: Vec<f32> = (0..48).map(|i| (i as f32 * k).sin() * 6.0 + (i as f32 * 0.9).cos() * 2.0 + i as f32 * up).collect();
        quantize(&v, None)
    };
    let row = |coin: &str, price: &str, change: Option<(&str, i8)>, spark: Vec<u8>| Row {
        coin: coin.into(),
        sign: "$",
        price: price.into(),
        change: change.map(|c| (c.0.into(), c.1)),
        spark,
        trend: change.map_or(0, |c| c.1),
        ringing: false,
        contract: None,
    };
    View {
        rows: vec![
            row("SOL", "60,29", Some(("−0,95%", -1)), wave(0.31, -0.2)),
            row("BTC", "49.459,91", Some(("+0,09%", 1)), wave(0.22, 0.1)),
            row("ETH", "1.580,00", Some(("+0,35%", 1)), wave(0.4, 0.3)),
        ],
        inline: false,
        icons: true,
        chart: true,
        stale: false,
        message: None,
        opacity: 100,
        click_through: false,
        theme: app.themes[0].clone(),
    }
}

unsafe extern "system" fn shoot(hwnd: HWND, _: u32, id: usize, _: u32) {
    let _ = unsafe { KillTimer(Some(hwnd), id) };
    with_app(|app| {
        let dir = app.ini_path.with_file_name("fotos");
        let _ = std::fs::create_dir_all(&dir);
        let base = sample(app);
        let shot = |g: &Gfx, name: &str, v: &View, scale: f32| {
            if let Ok(cv) = render(g, v, scale, 1536.0 / scale) {
                save(&cv, &dir.join(format!("{name}.bmp")), true);
            }
        };
        for t in app.themes.clone() {
            for inline in [false, true] {
                let name = format!("tema-{}-{}", t.id, if inline { "linha" } else { "vertical" });
                shot(&app.gfx, &name, &View { theme: t.clone(), inline, ..base.clone() }, 1.25);
            }
        }
        for opacity in [60, 25, 0] {
            for i in [0, 1] {
                let v = View { opacity, theme: app.themes[i].clone(), ..base.clone() };
                shot(&app.gfx, &format!("opacidade-{opacity}-{i}"), &v, 1.25);
            }
        }
        let mut many = base.clone();
        for (c, p) in [("BNB", "467,10"), ("XRP", "0,8074"), ("ADA", "0,1278"), ("DOGE", "0,04923"), ("PEPE", "0,00000388"), ("USDT", "1,00"), ("LINK", "7,845"), ("LTC", "42,29"), ("ZZTOP", "1,23")] {
            many.rows.push(Row { coin: c.into(), price: p.into(), ..base.rows[1].clone() });
        }
        shot(&app.gfx, "muitas", &many, 1.25);
        shot(&app.gfx, "muitas-linha", &View { inline: true, chart: false, ..many.clone() }, 1.0);
        shot(&app.gfx, "muitas-linha-grafico", &View { inline: true, ..many.clone() }, 1.25);
        shot(&app.gfx, "simples", &View { icons: false, chart: false, ..base.clone() }, 1.0);
        shot(&app.gfx, "escala-200", &base, 2.0);
        shot(&app.gfx, "escala-075", &base, 0.75);
        shot(&app.gfx, "desatualizado", &View { stale: true, ..base.clone() }, 1.25);
        let mut off = View { stale: true, message: Some("No connection, retrying"), ..base.clone() };
        for r in &mut off.rows {
            *r = Row { coin: r.coin.clone(), price: "—".into(), ..Default::default() };
        }
        shot(&app.gfx, "sem-rede", &off, 1.25);
        shot(&app.gfx, "sem-rede-linha", &View { inline: true, ..off.clone() }, 1.25);
        let bar_at = |name: &str, v: &View, h: f32, max: f32, ground: &dyn Fn(usize) -> u32, dark: bool, hot: bool, side: Side, spare: i32| {
            let v = View { theme: app.themes[usize::from(!dark)].clone(), ..v.clone() };
            let ground: Vec<u32> = (0..(h * 1.25) as usize).map(ground).collect();
            if let Ok(cv) = Bar::new(&app.gfx, &v, h, max).and_then(|b| b.draw(&app.gfx, &v, 1.25, ((b.need * 1.25).ceil() as i32 + spare, ground.len() as i32), side, &ground, hot)) {
                save(&cv, &dir.join(format!("barra-{name}.bmp")), false);
            }
        };
        let bar = |name: &str, v: &View, h: f32, max: f32, ground: &dyn Fn(usize) -> u32, dark: bool, hot: bool| {
            bar_at(name, v, h, max, ground, dark, hot, Side::Left, 0);
        };
        let light = |y: usize| if y == 0 { 0xBEBEBE } else { 0xEEEEEE };
        let night = |y: usize| if y == 0 { 0x3A3A3A } else { 0x1C1C1C };
        let glass = |y: usize| 0x203040 + 0x010101 * (y as u32 / 4);
        bar("clara", &base, 48.0, 700.0, &light, false, false);
        bar("clara-mouse", &base, 48.0, 700.0, &light, false, true);
        bar("escura", &base, 48.0, 700.0, &night, true, false);
        bar("escura-mouse", &base, 48.0, 700.0, &night, true, true);
        bar("translucida", &base, 48.0, 700.0, &glass, true, false);
        bar("fina", &base, 32.0, 700.0, &light, false, false);
        bar("muitas", &many, 48.0, 645.0, &light, false, false);
        bar("parada", &View { stale: true, ..base.clone() }, 48.0, 700.0, &light, false, false);
        bar("sem-rede", &off, 48.0, 700.0, &night, true, false);
        let mut ring = base.clone();
        ring.rows[1].ringing = true;
        ring.rows[2].coin = WIF.into();
        bar("tocando", &ring, 48.0, 700.0, &light, false, false);
        bar_at("sobra-60", &base, 48.0, 700.0, &light, false, true, Side::Center, 60);
        bar_at("sobra-300", &base, 48.0, 700.0, &light, false, true, Side::Center, 300);
        bar_at("direita", &base, 48.0, 700.0, &night, true, true, Side::Right, 40);
        shot(&app.gfx, "tocando", &ring, 1.25);
        let mut ca = base.clone();
        for (r, coin) in ca.rows[1..].iter_mut().zip([WIF, CAKE]) {
            r.coin = coin.into();
            r.contract = contract(coin).map(|(c, a)| (chain_name(c), long_address(a)));
        }
        for (i, inline) in [(0, false), (0, true), (1, false), (1, true)] {
            let v = View { theme: app.themes[i].clone(), inline, ..ca.clone() };
            shot(&app.gfx, &format!("contrato-{i}-{inline}"), &v, 1.25);
        }
        shot(&app.gfx, "contrato-simples", &View { icons: false, chart: false, ..ca.clone() }, 1.25);
        shot(&app.gfx, "tocando-linha", &View { inline: true, ..ring.clone() }, 1.25);
        for (i, lit) in [(0, true), (0, false), (1, true), (1, false)] {
            let l = lines(["BTC subiu para R$ 250.000,00", "Agora R$ 250.012,33 · 14:32", "WIF caiu para $ 0,11", "Agora $ 0,1098 · 14:32"]);
            if let Ok(cv) = alert::render(&app.gfx, &l[..1 + i], &app.themes[i], 1.25, lit) {
                save(&cv, &dir.join(format!("aviso-{i}-{lit}.bmp")), true);
            }
        }
        let _ = std::fs::create_dir_all(dir.join("arte"));
        art(app, &dir.join("arte"));
        // A lista só é guardada com a janela criada.
        let _ = settings::snapshot(app, Tab::Coins, true, "", None);
        app.request_catalog();
        app.search_tokens("jup".into());
        app.update(|c| {
            let price = |coin: &str, v: f64, up: bool, state: State| Alarm {
                up: Some(up),
                state,
                ..Alarm::new(coin, v, Fiat::Usd, None)
            };
            c.alarms = vec![
                price("BTC", 55_000.0, true, State::On),
                price(WIF, 0.1, false, State::On),
                price("ETH", 1_500.0, false, State::Off),
                price("SOL", 60.0, false, State::Rang),
            ];
        });
    });
    unsafe { SetTimer(Some(hwnd), 91, 4500, Some(shoot_settings)) };
}

unsafe extern "system" fn shoot_settings(_: HWND, _: u32, _: usize, _: u32) {
    with_app(|app| {
        let dir = app.ini_path.with_file_name("fotos");
        let art = dir.join("arte");
        let old = app.cfg.clone();
        app.update(|c| {
            c.coins = ["BTC", "ETH", "SOL", WIF, CAKE].map(String::from).into();
            c.fiat = Fiat::Usd;
        });
        for (tab, name, query, light, advanced) in [
            (Tab::Coins, "coins", "jup", false, true),
            (Tab::Coins, "coins-light", "", true, false),
            (Tab::Alarm, "alarm", "52k", false, true),
            (Tab::Look, "look", "", false, true),
            (Tab::Basic, "basic", "", true, false),
        ] {
            app.cfg.advanced = advanced;
            if let Some(cv) = settings::snapshot(app, tab, light, query, Some(1.6)) {
                raw(&cv, &art.join(format!("settings-{name}.rgba")));
            }
        }
        settings::snapshot_mouse(app, Some((600.0, 310.0)));
        if let Some(cv) = settings::snapshot(app, Tab::Coins, false, "jup", Some(1.6)) {
            raw(&cv, &art.join("settings-tokens.rgba"));
        }
        settings::snapshot_mouse(app, None);
        app.cfg.advanced = false;
        app.update(|c| (c.coins, c.fiat) = (old.coins, old.fiat));
        let tabs = [
            (Tab::Coins, "moedas-basico", false),
            (Tab::Alarm, "alarme", true),
            (Tab::Basic, "basico", false),
            (Tab::Look, "aparencia", true),
            (Tab::Behavior, "comportamento", true),
            (Tab::Profiles, "perfis", true),
            (Tab::About, "sobre", true),
        ];
        // Perfis de verdade, criados no arquivo de teste.
        for coins in [vec!["BTC"], vec!["BTC", "ETH", "SOL", "BNB", "XRP", "DOGE", "ADA"]] {
            app.new_profile();
            app.update(|c| c.coins = coins.into_iter().map(String::from).collect());
        }
        for (light, l) in [(true, Lang::En), (true, Lang::Es), (false, Lang::Pt)] {
            lang::set(l);
            for (tab, name, advanced) in tabs {
                app.cfg.advanced = advanced;
                if let Some(cv) = settings::snapshot(app, tab, light, "", None) {
                    save(&cv, &dir.join(format!("config-{name}-{}.bmp", l.code())), false);
                }
            }
        }
        for (light, q) in [(true, "jup"), (false, "jup"), (true, "zzzz")] {
            if let Some(cv) = settings::snapshot(app, Tab::Coins, light, q, None) {
                save(&cv, &dir.join(format!("config-busca-{q}-{light}.bmp")), false);
            }
        }
        for (light, y) in [(true, 340.0), (false, 540.0)] {
            settings::snapshot_mouse(app, Some((600.0, y)));
            if let Some(cv) = settings::snapshot(app, Tab::Coins, light, "jup", None) {
                save(&cv, &dir.join(format!("config-dica-{light}.bmp")), false);
            }
        }
        app.update(|c| c.coins = ["BTC", WIF, CAKE].map(String::from).into());
        settings::snapshot_mouse(app, Some((300.0, 255.0)));
        if let Some(cv) = settings::snapshot(app, Tab::Coins, false, "", None) {
            save(&cv, &dir.join("config-dica-escolhida.bmp"), false);
        }
        settings::snapshot_mouse(app, None);
        settings::snapshot_confirm(app);
        if let Some(cv) = settings::snapshot(app, Tab::Profiles, true, "?", None) {
            save(&cv, &dir.join("config-perfis-pergunta.bmp"), false);
        }
    });
    unsafe { PostQuitMessage(0) };
}
