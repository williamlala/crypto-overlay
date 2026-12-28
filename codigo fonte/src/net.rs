//! Rede em uma única thread que dorme até receber um pedido. A sessão WinHTTP
//! fica aberta: a conexão TLS é reaproveitada em vez de refeita a cada consulta.

use crate::lang::t;
use crate::market::{self, CatalogItem, Fiat, Quote, Rates, Ticker, Token};
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const BINANCE: &str = "data-api.binance.vision";
const COINBASE: &str = "api.coinbase.com";
const JUPITER: &str = "api.jup.ag";
const RAYDIUM: &str = "api-v3.raydium.io";
const DEX: &str = "api.dexscreener.com";
const GECKO: &str = "api.geckoterminal.com";
const MAX_BODY: usize = 4 * 1024 * 1024;
/// Validade dos preços da DexScreener.
const FRESH: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Binance,
    Coinbase,
}

pub enum Request {
    Quotes { coins: Vec<String>, fiats: Vec<Fiat>, timeout_ms: u32 },
    /// Preço de tokens, pela chave deles.
    Tokens(Vec<String>),
    History(String),
    Catalog,
    /// Busca de tokens por nome, símbolo ou endereço, na Solana ou nas outras
    /// redes.
    Search { query: String, others: bool },
}

pub enum Event {
    Quotes { source: Source, quotes: Vec<Quote>, rates: Rates },
    QuotesFailed(String),
    Tokens(Vec<Quote>),
    TokensFailed(String),
    History { coin: String, closes: Vec<f32> },
    /// `busy`: a fonte pediu uma pausa, vale tentar logo depois dela.
    HistoryFailed { coin: String, busy: bool },
    Catalog(Option<Vec<CatalogItem>>),
    Found { query: String, others: bool, tokens: Option<Vec<Token>> },
}

pub struct Net {
    tx: Sender<Request>,
    inbox: Arc<Mutex<Vec<Event>>>,
}

impl Net {
    pub fn start(hwnd: HWND, msg: u32) -> std::io::Result<Self> {
        let (tx, rx) = channel();
        let inbox = Arc::new(Mutex::new(Vec::new()));
        let shared = inbox.clone();
        let target = hwnd.0 as usize;
        std::thread::Builder::new().name("rede".into()).stack_size(256 * 1024).spawn(move || {
            let mut worker = Worker::new();
            serve(&mut worker, rx, |e| {
                if let Ok(mut q) = shared.lock() {
                    q.push(e);
                }
                let _ = unsafe {
                    PostMessageW(Some(HWND(target as *mut c_void)), msg, WPARAM(0), LPARAM(0))
                };
            });
        })?;
        Ok(Self { tx, inbox })
    }

    pub fn send(&self, r: Request) {
        let _ = self.tx.send(r);
    }

    pub fn drain(&self) -> Vec<Event> {
        self.inbox.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
    }
}

fn serve(w: &mut Worker, rx: Receiver<Request>, emit: impl Fn(Event)) {
    while let Ok(req) = rx.recv() {
        emit(match req {
            Request::Quotes { coins, fiats, timeout_ms } => {
                w.http.timeout_ms = timeout_ms;
                match w.quotes(&coins, &fiats) {
                    Ok((source, quotes, rates)) => Event::Quotes { source, quotes, rates },
                    Err(e) => Event::QuotesFailed(e),
                }
            }
            Request::Tokens(keys) => match w.tokens(&keys) {
                Ok(quotes) => Event::Tokens(quotes),
                Err(e) => Event::TokensFailed(e.text),
            },
            Request::Search { query, others } => {
                let tokens = w.search(&query, others);
                Event::Found { query, others, tokens }
            }
            Request::History(coin) => match w.history(&coin) {
                Some(closes) => Event::History { coin, closes },
                None => {
                    let busy = w.holds.iter().any(|h| h.0 == GECKO);
                    Event::HistoryFailed { coin, busy }
                }
            },
            Request::Catalog => Event::Catalog(w.catalog()),
        });
        // A lista completa passa de 380 KB; não vale segurar isso parado.
        w.body.clear();
        w.body.shrink_to(16 * 1024);
    }
}

struct Worker {
    http: Http,
    body: Vec<u8>,
    invalid: HashSet<String>,
    retry_at: Option<Instant>,
    /// A espera foi pedida pela própria Binance: vale mesmo sem reserva.
    ordered: bool,
    failures: u32,
    /// Fontes de tokens que pediram uma pausa, e até quando.
    holds: Vec<(&'static str, Instant)>,
    /// Até quando valem os últimos preços das outras redes, e de quais tokens.
    fresh: Option<(Instant, Vec<String>)>,
    /// Mercado de cada token, para o gráfico.
    pools: Vec<(String, String)>,
}

impl Worker {
    fn new() -> Self {
        Self {
            http: Http::new(),
            body: Vec::new(),
            invalid: HashSet::new(),
            retry_at: None,
            ordered: false,
            failures: 0,
            holds: vec![],
            fresh: None,
            pools: vec![],
        }
    }

    fn quotes(&mut self, coins: &[String], fiats: &[Fiat]) -> Result<(Source, Vec<Quote>, Rates), String> {
        let mut problem = String::from(t("Binance on hold after a failure", "Binance en pausa tras un fallo", "Binance em pausa após falha"));
        if self.retry_at.is_none_or(|t| Instant::now() >= t) {
            match self.binance(coins, fiats) {
                Ok((q, r)) => {
                    self.retry_at = None;
                    self.failures = 0;
                    return Ok((Source::Binance, q, r));
                }
                Err(e) => {
                    let wait = e.retry_after.unwrap_or(15 << self.failures.min(4)).clamp(5, 600);
                    self.failures += 1;
                    self.ordered = e.retry_after.is_some();
                    self.retry_at = Some(Instant::now() + Duration::from_secs(wait as u64));
                    problem = e.text;
                }
            }
        }
        match self.coinbase(coins) {
            Ok((q, r)) => Ok((Source::Coinbase, q, r)),
            Err(e) => {
                // As duas falharam: provavelmente é a internet. Volta a tentar a
                // fonte principal assim que houver nova consulta, a não ser que
                // ela tenha mandado esperar: insistir aumentaria o bloqueio.
                if !self.ordered {
                    self.retry_at = None;
                }
                Err(format!("{problem}; {}", e.text))
            }
        }
    }

    fn binance(&mut self, coins: &[String], fiats: &[Fiat]) -> Result<(Vec<Quote>, Rates), Failure> {
        let symbols: Vec<String> = market::symbols_needed(coins, fiats)
            .into_iter()
            .filter(|s| !self.invalid.contains(s))
            .collect();
        let mut tickers: Vec<Ticker> = vec![];
        if !symbols.is_empty() {
            let list = symbols.iter().map(|s| format!("%22{s}%22")).collect::<Vec<_>>().join(",");
            let path = format!("/api/v3/ticker/24hr?type=MINI&symbols=%5B{list}%5D");
            match self.http.get(BINANCE, &path, &mut self.body)? {
                200 => tickers = market::parse_tickers(&self.body).map_err(|_| Failure::bad())?,
                // Um único par extinto derruba o lote inteiro: descobre qual é e
                // segue com os demais.
                400 => {
                    for s in symbols {
                        let path = format!("/api/v3/ticker/24hr?type=MINI&symbol={s}");
                        match self.http.get(BINANCE, &path, &mut self.body)? {
                            200 => tickers.extend(
                                market::parse_tickers(&self.body).map_err(|_| Failure::bad())?,
                            ),
                            400 => {
                                self.invalid.insert(s);
                            }
                            code => return Err(self.http.status_failure("Binance", code)),
                        }
                    }
                }
                code => return Err(self.http.status_failure("Binance", code)),
            }
        }
        Ok((market::quotes_from_tickers(coins, &tickers), market::rates_from_tickers(fiats, &tickers)))
    }

    fn coinbase(&mut self, coins: &[String]) -> Result<(Vec<Quote>, Rates), Failure> {
        match self.http.get(COINBASE, "/v2/exchange-rates?currency=USD", &mut self.body)? {
            200 => market::quotes_from_coinbase(coins, &self.body).map_err(|_| Failure::bad()),
            code => Err(self.http.status_failure("Coinbase", code)),
        }
    }

    /// Pergunta a uma fonte de tokens. Quem responde "muitos pedidos" fica em
    /// paz pelo tempo que pedir.
    fn ask(&mut self, host: &'static str, path: &str) -> Result<(), Failure> {
        let now = Instant::now();
        self.holds.retain(|h| h.1 > now);
        if let Some(until) = self.holds.iter().find(|h| h.0 == host).map(|h| h.1) {
            return Err(Failure { text: format!("{host}: HTTP 429"), retry_after: Some((until - now).as_secs() as u32 + 1) });
        }
        let code = self.http.get(host, path, &mut self.body)?;
        if code == 200 {
            return Ok(());
        }
        if code == 429 {
            // A GeckoTerminal responde zero, mas a conta dela é por minuto.
            let wait = self.http.retry_after.filter(|s| *s > 0).unwrap_or(30).clamp(5, 600);
            self.holds.push((host, now + Duration::from_secs(wait as u64)));
        }
        Err(self.http.status_failure(host, code))
    }

    fn tokens(&mut self, keys: &[String]) -> Result<Vec<Quote>, Failure> {
        let (others, solana): (Vec<&str>, Vec<&str>) = keys.iter().map(String::as_str).partition(|k| k.contains(':'));
        let (mut found, mut problem) = (vec![], None);
        if !solana.is_empty() {
            self.solana(&solana).map_or_else(|e| problem = Some(e), |q| found.extend(q));
        }
        if !others.is_empty() {
            self.others(&others).map_or_else(|e| problem = Some(e), |q| found.extend(q));
        }
        match problem {
            Some(p) if found.is_empty() => Err(p),
            _ => Ok(found),
        }
    }

    /// Jupiter primeiro; o que ela não souber, ou se ela falhar, a Raydium.
    fn solana(&mut self, mints: &[&str]) -> Result<Vec<Quote>, Failure> {
        let first = self
            .ask(JUPITER, &format!("/price/v3?ids={}", mints.join(",")))
            .and_then(|_| market::parse_jupiter_prices(&self.body).map_err(|_| Failure::bad()));
        let (mut found, mut problem) = match first {
            Ok(q) => (q, None),
            Err(e) => (vec![], Some(e)),
        };
        let missing: Vec<&str> = mints.iter().filter(|m| !found.iter().any(|q| q.key == **m)).copied().collect();
        if !missing.is_empty() && self.ask(RAYDIUM, &format!("/mint/price?mints={}", missing.join(","))).is_ok() {
            if let Ok(more) = market::parse_raydium_prices(&self.body) {
                problem = None;
                found.extend(more);
            }
        }
        match problem {
            Some(p) if found.is_empty() => Err(p),
            _ => Ok(found),
        }
    }

    /// As outras redes: DexScreener, com a GeckoTerminal de reserva. Os dados
    /// de lá mudam a cada 30 segundos; perguntar toda hora não traria nada.
    fn others(&mut self, keys: &[&str]) -> Result<Vec<Quote>, Failure> {
        let now = Instant::now();
        if self.fresh.as_ref().is_some_and(|(until, of)| now < *until && of == keys) {
            return Ok(vec![]);
        }
        let mut chains: Vec<&str> = keys.iter().filter_map(|k| Some(k.split_once(':')?.0)).collect();
        chains.sort_unstable();
        chains.dedup();
        let (mut found, mut problem) = (vec![], None);
        for chain in chains {
            let mine: Vec<&str> = keys.iter().filter(|k| k.split_once(':').is_some_and(|c| c.0 == chain)).copied().collect();
            let list = mine.iter().filter_map(|k| Some(k.split_once(':')?.1)).collect::<Vec<_>>().join(",");
            let first = self
                .ask(DEX, &format!("/tokens/v1/{chain}/{list}"))
                .and_then(|_| market::parse_dex(&self.body).map_err(|_| Failure::bad()));
            match first {
                Ok(all) => found.extend(market::quotes_from_dex(&mine, &all)),
                Err(e) => {
                    let net = market::gecko_id(chain);
                    let backup = self
                        .ask(GECKO, &format!("/api/v2/simple/networks/{net}/token_price/{list}?include_24hr_price_change=true"))
                        .ok()
                        .and_then(|_| market::parse_gecko_prices(&mine, &self.body).ok());
                    match backup {
                        Some(q) => found.extend(q),
                        None => problem = Some(e),
                    }
                }
            }
        }
        match problem {
            Some(p) if found.is_empty() => Err(p),
            _ => {
                self.fresh = Some((now + FRESH, keys.iter().map(|k| k.to_string()).collect()));
                Ok(found)
            }
        }
    }

    /// Procura na Solana (Jupiter) ou nas outras redes (DexScreener).
    fn search(&mut self, query: &str, others: bool) -> Option<Vec<Token>> {
        let text: String = query.bytes().map(|b| match b {
            b if b.is_ascii_alphanumeric() => (b as char).to_string(),
            b => format!("%{b:02X}"),
        }).collect();
        if others {
            self.ask(DEX, &format!("/latest/dex/search?q={text}")).ok()?;
            return market::parse_dex(&self.body).ok().map(|l| market::dex_matches(l, query));
        }
        self.ask(JUPITER, &format!("/tokens/v2/search?query={text}")).ok()?;
        market::parse_tokens(&self.body).ok()
    }

    /// Gráfico de um token: descobre o mercado principal dele e lê 24 horas.
    fn token_history(&mut self, coin: &str) -> Option<Vec<f32>> {
        let (chain, address) = market::contract(coin)?;
        let (net, id) = (market::gecko_id(chain), market::key(coin));
        let pool = match self.pools.iter().find(|p| p.0 == id) {
            Some(p) => p.1.clone(),
            None => {
                self.ask(GECKO, &format!("/api/v2/networks/{net}/tokens/{address}/pools?page=1")).ok()?;
                let pool = market::parse_pool(&self.body).ok()?;
                self.pools.push((id.to_owned(), pool.clone()));
                pool
            }
        };
        self.ask(GECKO, &format!("/api/v2/networks/{net}/pools/{pool}/ohlcv/hour?aggregate=1&limit=24&currency=usd&token={address}")).ok()?;
        market::parse_pool_closes(&self.body).ok()
    }

    fn history(&mut self, coin: &str) -> Option<Vec<f32>> {
        if market::is_token(coin) {
            return self.token_history(coin);
        }
        let pair = market::pair_of(coin).unwrap_or_else(|| "USDTBRL".into());
        if self.invalid.contains(&pair) {
            return None;
        }
        let path = format!("/api/v3/klines?symbol={pair}&interval=30m&limit=48");
        match self.http.get(BINANCE, &path, &mut self.body) {
            Ok(200) => market::parse_closes(&self.body).ok(),
            _ => None,
        }
    }

    fn catalog(&mut self) -> Option<Vec<CatalogItem>> {
        let path = "/api/v3/ticker/24hr?type=MINI&symbolStatus=TRADING";
        match self.http.get(BINANCE, path, &mut self.body) {
            Ok(200) => market::parse_catalog(&self.body).ok(),
            _ => None,
        }
    }
}

struct Failure {
    text: String,
    retry_after: Option<u32>,
}

impl Failure {
    fn bad() -> Self {
        Self { text: t("invalid response", "respuesta no válida", "resposta inválida").into(), retry_after: None }
    }
}

impl From<windows::core::Error> for Failure {
    fn from(e: windows::core::Error) -> Self {
        Self { text: format!("{} ({})", t("no connection", "sin conexión", "sem conexão"), e.code().0 & 0xFFFF), retry_after: None }
    }
}

type Handle = *mut c_void;

struct Http {
    session: Handle,
    hosts: Vec<(&'static str, Handle)>,
    timeout_ms: u32,
    retry_after: Option<u32>,
}

/// Fecha o pedido em qualquer saída da função.
struct Closer(Handle);

impl Drop for Closer {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

impl Http {
    fn new() -> Self {
        Self { session: std::ptr::null_mut(), hosts: vec![], timeout_ms: 3500, retry_after: None }
    }

    fn status_failure(&self, who: &str, code: u32) -> Failure {
        Failure { text: format!("{who}: HTTP {code}"), retry_after: self.retry_after }
    }

    fn connection(&mut self, host: &'static str) -> windows::core::Result<Handle> {
        unsafe {
            if self.session.is_null() {
                self.session = WinHttpOpen(
                    w!("CryptoOverlay/3"),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    0,
                );
                if self.session.is_null() {
                    return Err(windows::core::Error::from_thread());
                }
                // gzip | deflate
                let flags = 3u32.to_ne_bytes();
                let _ = WinHttpSetOption(Some(self.session), WINHTTP_OPTION_DECOMPRESSION, Some(&flags));
            }
            if let Some((_, h)) = self.hosts.iter().find(|(n, _)| *n == host) {
                return Ok(*h);
            }
            let h = WinHttpConnect(self.session, &HSTRING::from(host), 443, 0);
            if h.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            self.hosts.push((host, h));
            Ok(h)
        }
    }

    fn get(&mut self, host: &'static str, path: &str, body: &mut Vec<u8>) -> windows::core::Result<u32> {
        let first = self.try_get(host, path, body);
        match &first {
            // Conexão guardada que o servidor já tinha fechado (comum ao voltar
            // da suspensão): vale uma segunda tentativa imediata.
            Err(e) if matches!(e.code().0 & 0xFFFF, 12030 | 12032 | 12152) => {
                self.try_get(host, path, body)
            }
            _ => first,
        }
    }

    fn try_get(&mut self, host: &'static str, path: &str, body: &mut Vec<u8>) -> windows::core::Result<u32> {
        body.clear();
        self.retry_after = None;
        let conn = self.connection(host)?;
        unsafe {
            let req = WinHttpOpenRequest(
                conn,
                w!("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            );
            if req.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            let req = Closer(req);
            let t = self.timeout_ms as i32;
            WinHttpSetTimeouts(req.0, t.max(5000), t.max(5000), t, t)?;
            let _ = WinHttpSetOption(
                Some(req.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&WINHTTP_DISABLE_COOKIES.to_ne_bytes()),
            );
            WinHttpSendRequest(req.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(req.0, std::ptr::null_mut())?;
            let status = header_number(req.0, WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
            if status == 429 || status == 418 {
                self.retry_after = header_number(req.0, WINHTTP_QUERY_RETRY_AFTER);
            }
            // Lê até o fim mesmo em erro: só assim a conexão volta para o reuso.
            let mut chunk = [0u8; 8192];
            loop {
                let mut n = 0;
                WinHttpReadData(req.0, chunk.as_mut_ptr() as _, chunk.len() as u32, &mut n)?;
                if n == 0 {
                    return Ok(status);
                }
                if body.len() + n as usize > MAX_BODY {
                    body.clear();
                    return Ok(0);
                }
                body.extend_from_slice(&chunk[..n as usize]);
            }
        }
    }
}

unsafe fn header_number(req: Handle, what: u32) -> Option<u32> {
    let mut v = 0u32;
    let mut len = 4u32;
    unsafe {
        WinHttpQueryHeaders(
            req,
            what | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut v as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )
    }
    .ok()?;
    Some(v)
}

/// Consultas reais. Rodar com: cargo test -- --ignored
#[cfg(test)]
mod tests {
    use super::*;

    fn v(c: &[&str]) -> Vec<String> {
        c.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    #[ignore]
    fn live_binance_reuses_connection_and_isolates_invalid_pair() {
        let mut w = Worker::new();
        w.http.timeout_ms = 8000;
        let t = Instant::now();
        let (q, r) = w.binance(&v(&["BTC", "NAOEXISTE9", "PEPE", "USDT"]), &[Fiat::Brl]).map_err(|e| e.text).unwrap();
        eprintln!("com par inválido: {:?} {q:?}", t.elapsed());
        assert!(q[0].usd.unwrap().last > 1000.0 && q[1].usd.is_none());
        assert!(q[2].usd.is_some() && r[0].1.last > 1.0);
        assert!(w.invalid.contains("NAOEXISTE9USDT"));
        for _ in 0..3 {
            let t = Instant::now();
            assert!(w.binance(&v(&["BTC", "ETH", "SOL"]), &[Fiat::Usd]).is_ok());
            eprintln!("reuso: {:?}", t.elapsed());
        }
        assert_eq!(w.history("BTC").unwrap().len(), 48);
    }

    #[test]
    #[ignore]
    fn live_backup_and_catalog() {
        let mut w = Worker::new();
        w.http.timeout_ms = 8000;
        w.retry_at = Some(Instant::now() + Duration::from_secs(60));
        let (s, q, r) = w.quotes(&v(&["BTC", "ETH"]), &[Fiat::Brl]).unwrap();
        eprintln!("{s:?} {q:?} {r:?}");
        assert!(s == Source::Coinbase && q[0].usd.unwrap().last > 1000.0 && r.len() == 4);
        let c = w.catalog().unwrap();
        eprintln!("catálogo: {} moedas", c.len());
        assert!(c.len() > 200 && c.iter().any(|c| c.coin == "BTC"));
    }

    #[test]
    #[ignore]
    fn live_solana_tokens() {
        const WIF: &str = "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm";
        const NONE: &str = "11111111111111111111111111111112";
        let mut w = Worker::new();
        w.http.timeout_ms = 8000;
        let q = w.tokens(&v(&[WIF, NONE])).ok().unwrap();
        eprintln!("{q:?}");
        assert!(q.iter().any(|q| q.key == WIF && q.usd.is_some_and(|p| p.last > 0.0 && p.open.is_some())));
        assert!(!q.iter().any(|q| q.key == NONE));
        let found = w.search(WIF, false).unwrap();
        assert_eq!(found[0].coin, format!("WIF@{WIF}"));
        assert!(w.search("dog wif & hat", false).is_some());
        let chart = chart(&mut w, &found[0].coin);
        eprintln!("gráfico: {chart:?}");
        assert!(chart.len() > 10);
    }

    /// A GeckoTerminal atende poucas consultas por minuto: se for esse o
    /// motivo, espera a conta zerar e tenta mais uma vez.
    fn chart(w: &mut Worker, coin: &str) -> Vec<f32> {
        w.history(coin).unwrap_or_else(|| {
            assert!(w.holds.iter().any(|h| h.0 == GECKO), "sem gráfico para {coin}");
            std::thread::sleep(Duration::from_secs(62));
            w.holds.clear();
            w.history(coin).unwrap()
        })
    }

    #[test]
    #[ignore]
    fn live_other_chains() {
        const CAKE: &str = "0x0E09FaBB73Bd3Ade0a17ECC321fD13a19e81cE82";
        let mut w = Worker::new();
        w.http.timeout_ms = 8000;
        let cake = w.search(&CAKE.to_lowercase(), true).unwrap();
        assert_eq!(cake[0].coin, format!("Cake@bsc:{CAKE}"));
        assert!(w.search("zzqqxxyyw", true).unwrap().is_empty());
        let hood = w.search("robinhood", true).unwrap();
        let hood = hood.iter().find(|t| t.coin.contains("@robinhood:")).unwrap();
        eprintln!("{hood:?}");
        let keys = [&cake[0].coin, &hood.coin].map(|c| market::key(c).to_owned());
        let q = w.tokens(&keys).ok().unwrap();
        eprintln!("{q:?}");
        assert!(q.len() == 2 && q.iter().all(|q| q.usd.is_some_and(|p| p.last > 0.0)));
        // Logo em seguida não há nada novo; com a DexScreener em pausa, a reserva.
        assert!(w.tokens(&keys).ok().unwrap().is_empty());
        w.fresh = None;
        w.holds.push((DEX, Instant::now() + Duration::from_secs(60)));
        let backup = w.tokens(&keys[..1]).ok().unwrap();
        eprintln!("reserva: {backup:?}");
        assert!((backup[0].usd.unwrap().last / q.iter().find(|q| q.key == keys[0]).unwrap().usd.unwrap().last - 1.0).abs() < 0.1);
        assert!(chart(&mut w, &cake[0].coin).len() > 10);
        assert!(chart(&mut w, &hood.coin).len() > 1);
    }
}
