//! Regras de preço sem nenhuma dependência de rede ou de tela.

use crate::json::{Json, R};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fiat {
    Usd,
    Brl,
    Eur,
    Btc,
}

impl Fiat {
    pub const ALL: [Fiat; 4] = [Fiat::Usd, Fiat::Brl, Fiat::Eur, Fiat::Btc];

    pub fn code(self) -> &'static str {
        match self {
            Fiat::Usd => "USD",
            Fiat::Brl => "BRL",
            Fiat::Eur => "EUR",
            Fiat::Btc => "BTC",
        }
    }

    pub fn sign(self) -> &'static str {
        match self {
            Fiat::Usd => "$",
            Fiat::Brl => "R$",
            Fiat::Eur => "€",
            Fiat::Btc => "₿",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.code().eq_ignore_ascii_case(s.trim()))
    }

    /// Par da Binance que converte de USDT para esta moeda.
    fn pair(self) -> Option<&'static str> {
        match self {
            Fiat::Usd => None,
            Fiat::Brl => Some("USDTBRL"),
            Fiat::Eur => Some("EURUSDT"),
            Fiat::Btc => Some("BTCUSDT"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ticker {
    pub symbol: String,
    pub last: f64,
    pub open: f64,
    pub volume: f64,
}

/// Preço agora e há 24 horas, este quando a fonte informa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub last: f64,
    pub open: Option<f64>,
}

impl Pair {
    pub const ONE: Pair = Pair { last: 1.0, open: Some(1.0) };

    /// Aplica uma cotação: preço e variação percentual na outra moeda.
    pub fn at(self, rate: Pair) -> (f64, Option<f64>) {
        let price = self.last * rate.last;
        let open = self.open.zip(rate.open).map(|(a, b)| a * b).filter(|o| *o > 0.0);
        (price, open.map(|o| (price / o - 1.0) * 100.0))
    }
}

/// Preço em dólar de uma moeda, pela chave dela.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub key: String,
    pub usd: Option<Pair>,
}

pub type Rates = Vec<(Fiat, Pair)>;

#[derive(Clone, Debug)]
pub struct CatalogItem {
    pub coin: String,
    pub price: f64,
    pub change: f64,
}

/// Token encontrado na busca.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub coin: String,
    pub name: String,
    pub price: Option<f64>,
    pub change: Option<f64>,
    pub liquidity: f64,
    /// Só a Jupiter diz se um token é verificado.
    pub verified: Option<bool>,
}

pub const SOLANA: &str = "solana";

/// Redes mais usadas: código na DexScreener, código na GeckoTerminal e nome.
/// As que não estão aqui funcionam também, com o código delas como nome.
const CHAINS: &[(&str, &str, &str)] = &[
    (SOLANA, "solana", "Solana"),
    ("ethereum", "eth", "Ethereum"),
    ("bsc", "bsc", "BNB Chain"),
    ("base", "base", "Base"),
    ("robinhood", "robinhood", "Robinhood Chain"),
    ("arbitrum", "arbitrum", "Arbitrum"),
    ("polygon", "polygon_pos", "Polygon"),
    ("avalanche", "avax", "Avalanche"),
    ("optimism", "optimism", "Optimism"),
    ("tron", "tron", "Tron"),
    ("ton", "ton", "TON"),
    ("sui", "sui-network", "Sui"),
    ("hyperevm", "hyperevm", "HyperEVM"),
    ("worldchain", "world-chain", "World Chain"),
    ("pulsechain", "pulsechain", "PulseChain"),
    ("cronos", "cro", "Cronos"),
    ("fantom", "ftm", "Fantom"),
    ("zksync", "zksync", "zkSync"),
    ("megaeth", "megaeth", "MegaETH"),
    ("xrpl", "xrpl", "XRPL"),
];

/// Nome da rede para mostrar na tela.
pub fn chain_name(id: &str) -> String {
    match CHAINS.iter().find(|c| c.0 == id) {
        Some(c) => c.2.to_owned(),
        None => id.chars().take(1).flat_map(char::to_uppercase).chain(id.chars().skip(1)).collect(),
    }
}

/// Código da rede na GeckoTerminal.
pub fn gecko_id(id: &str) -> &str {
    CHAINS.iter().find(|c| c.0 == id).map_or(id, |c| c.1)
}

/// Uma moeda da Binance é o código dela ("BTC"). Um token é símbolo e contrato:
/// "WIF@EKpQ…" na Solana, "CAKE@bsc:0x0E09…" nas outras redes. O símbolo
/// qualquer um pode copiar, o contrato não. Devolve rede e endereço.
pub fn contract(coin: &str) -> Option<(&str, &str)> {
    coin.split_once('@').map(|c| split_key(c.1))
}

fn split_key(key: &str) -> (&str, &str) {
    key.split_once(':').unwrap_or((SOLANA, key))
}

pub fn is_token(coin: &str) -> bool {
    coin.contains('@')
}

/// O que identifica a moeda: rede e endereço do token, ou o código.
pub fn key(coin: &str) -> &str {
    coin.split_once('@').map_or(coin, |c| c.1)
}

/// O nome curto que aparece na tela.
pub fn label(coin: &str) -> &str {
    coin.split_once('@').map_or(coin, |c| c.0)
}

/// Endereço da Solana: 32 bytes em base58.
pub fn is_mint(s: &str) -> bool {
    (32..=44).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() && !b"0OIl".contains(&b))
}

/// Cada rede tem o seu formato. Aqui só se garante que cabe numa URL e no
/// arquivo de configuração.
fn is_address(chain: &str, s: &str) -> bool {
    if chain == SOLANA {
        return is_mint(s);
    }
    (3..=130).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-:.".contains(&b))
}

/// Endereço "0x…" vale com qualquer mistura de maiúsculas; os outros, não.
fn same_address(a: &str, b: &str) -> bool {
    a == b || a.starts_with("0x") && a.eq_ignore_ascii_case(b)
}

/// "EKpQ…zcjm" ou "0x0E09…cE82", para distinguir tokens de mesmo nome.
pub fn short_address(s: &str) -> String {
    cut(s, if s.starts_with("0x") { 6 } else { 4 }, 4)
}

/// O endereço inteiro. Só os que passam de uma linha perdem o meio.
pub fn long_address(s: &str) -> String {
    if s.len() <= 48 { s.to_owned() } else { cut(s, 24, 20) }
}

fn cut(s: &str, head: usize, tail: usize) -> String {
    if !s.is_ascii() || s.len() <= head + tail + 1 {
        return s.to_owned();
    }
    format!("{}…{}", &s[..head], &s[s.len() - tail..])
}

/// Nomes de token são escritos por desconhecidos: sai o que não é visível, o
/// que inverte a leitura e o que quebraria o arquivo de configuração.
fn clean_text(raw: &str, max: usize) -> String {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}');
    let s: String = raw.chars().filter(|c| !hidden(*c) && !",|@=;[]\"".contains(*c)).collect();
    s.trim().chars().take(max).collect::<String>().trim_end().to_owned()
}

pub fn token_coin(symbol: &str, chain: &str, address: &str) -> Option<String> {
    let known = (2..=24).contains(&chain.len()) && chain.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !known || !is_address(chain, address) {
        return None;
    }
    let symbol = clean_text(symbol.trim().trim_start_matches('$'), 12);
    let symbol = if symbol.is_empty() { address.get(..4)?.to_owned() } else { symbol };
    Some(if chain == SOLANA { format!("{symbol}@{address}") } else { format!("{symbol}@{chain}:{address}") })
}

/// Código só com letras e números ASCII, porque vai para dentro da URL, ou
/// token no formato símbolo@endereço ou símbolo@rede:endereço.
pub fn clean_coin(raw: &str) -> Option<String> {
    if let Some((symbol, key)) = raw.split_once('@') {
        let (chain, address) = split_key(key.trim());
        return token_coin(symbol, chain, address);
    }
    let c = raw.trim().to_ascii_uppercase();
    let ok = (1..=15).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric());
    ok.then_some(c)
}

pub fn pair_of(coin: &str) -> Option<String> {
    (coin != "USDT").then(|| format!("{coin}USDT"))
}

pub fn symbols_needed(coins: &[String], fiats: &[Fiat]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(coins.len() + fiats.len());
    let rates = fiats.iter().filter_map(|f| f.pair().map(str::to_owned));
    for s in coins.iter().filter_map(|c| pair_of(c)).chain(rates) {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

fn ticker(j: &mut Json) -> R<Ticker> {
    let mut t = Ticker { symbol: String::new(), last: 0.0, open: 0.0, volume: 0.0 };
    j.obj(|k, j| {
        match k {
            "symbol" => t.symbol = j.str()?.into_owned(),
            "lastPrice" => t.last = j.num()?,
            "openPrice" => t.open = j.num()?,
            "quoteVolume" => t.volume = j.num()?,
            _ => j.skip()?,
        }
        Ok(())
    })?;
    if t.symbol.is_empty() { Err(()) } else { Ok(t) }
}

/// Resposta de /ticker/24hr: lista (vários símbolos) ou objeto (um só).
pub fn parse_tickers(body: &[u8]) -> R<Vec<Ticker>> {
    let mut j = Json::new(body);
    let mut out = vec![];
    if j.peek() == Some(b'{') {
        out.push(ticker(&mut j)?);
    } else {
        j.arr(|j| {
            out.push(ticker(j)?);
            Ok(())
        })?;
    }
    Ok(out)
}

fn find(t: &[Ticker], symbol: &str) -> Option<Pair> {
    let t = t.iter().find(|t| t.symbol == symbol && t.last > 0.0)?;
    Some(Pair { last: t.last, open: Some(t.open).filter(|o| *o > 0.0) })
}

pub fn quotes_from_tickers(coins: &[String], t: &[Ticker]) -> Vec<Quote> {
    let usd = |c: &String| pair_of(c).map_or(Some(Pair::ONE), |p| find(t, &p));
    coins.iter().map(|c| Quote { key: c.clone(), usd: usd(c) }).collect()
}

/// Quanto 1 dólar vale em cada moeda pedida.
pub fn rates_from_tickers(fiats: &[Fiat], t: &[Ticker]) -> Rates {
    let rate = |f: Fiat| match f.pair() {
        None => Some(Pair::ONE),
        Some(p) if f == Fiat::Brl => find(t, p),
        Some(p) => find(t, p).map(|p| Pair { last: 1.0 / p.last, open: p.open.map(|o| 1.0 / o) }),
    };
    fiats.iter().filter_map(|&f| Some((f, rate(f)?))).collect()
}

/// Fonte reserva: a tabela da Coinbase diz quanto 1 dólar compra de cada ativo.
pub fn quotes_from_coinbase(coins: &[String], body: &[u8]) -> R<(Vec<Quote>, Rates)> {
    let mut quotes: Vec<Quote> = coins.iter().map(|c| Quote { key: c.clone(), usd: None }).collect();
    let mut rates: Rates = vec![(Fiat::Usd, Pair::ONE)];
    let mut any = false;
    Json::new(body).obj(|k, j| {
        if k != "data" {
            return j.skip();
        }
        j.obj(|k, j| {
            if k != "rates" {
                return j.skip();
            }
            j.obj(|k, j| {
                let wanted = quotes.iter_mut().find(|q| q.key == k);
                let fiat = Fiat::parse(k).filter(|f| *f != Fiat::Usd);
                if wanted.is_none() && fiat.is_none() {
                    return j.skip();
                }
                let v = j.num()?;
                if v > 0.0 {
                    any = true;
                    if let Some(f) = fiat {
                        rates.push((f, Pair { last: v, open: None }));
                    }
                    if let Some(q) = wanted {
                        q.usd = Some(Pair { last: 1.0 / v, open: None });
                    }
                }
                Ok(())
            })
        })
    })?;
    if any { Ok((quotes, rates)) } else { Err(()) }
}

/// Preço de agora e variação em 24 horas, por cento.
fn with_change(last: f64, change: Option<f64>) -> Pair {
    Pair { last, open: change.filter(|c| *c > -100.0).map(|c| last / (1.0 + c / 100.0)) }
}

/// Resposta de /price/v3 da Jupiter. Token sem negócio recente não vem.
pub fn parse_jupiter_prices(body: &[u8]) -> R<Vec<Quote>> {
    let mut out = vec![];
    Json::new(body).obj(|mint, j| {
        let (mut usd, mut change) = (None, None);
        j.obj(|k, j| {
            match k {
                "usdPrice" => usd = j.maybe_num()?,
                "priceChange24h" => change = j.maybe_num()?,
                _ => j.skip()?,
            }
            Ok(())
        })?;
        if let Some(last) = usd.filter(|v| *v > 0.0) {
            out.push(Quote { key: mint.to_owned(), usd: Some(with_change(last, change)) });
        }
        Ok(())
    })?;
    Ok(out)
}

/// Resposta de /mint/price da Raydium: só o preço, ou null.
pub fn parse_raydium_prices(body: &[u8]) -> R<Vec<Quote>> {
    let mut out = vec![];
    Json::new(body).obj(|k, j| {
        if k != "data" {
            return j.skip();
        }
        j.obj(|mint, j| {
            if let Some(last) = j.maybe_num()?.filter(|v| *v > 0.0) {
                out.push(Quote { key: mint.to_owned(), usd: Some(Pair { last, open: None }) });
            }
            Ok(())
        })
    })?;
    Ok(out)
}

/// Resposta de /tokens/v2/search da Jupiter, na ordem dela.
pub fn parse_tokens(body: &[u8]) -> R<Vec<Token>> {
    let mut out: Vec<Token> = vec![];
    Json::new(body).arr(|j| {
        let (mut mint, mut symbol, mut name) = (String::new(), String::new(), String::new());
        let (mut price, mut change, mut liquidity, mut verified) = (None, None, None, false);
        j.obj(|k, j| {
            match k {
                "id" => mint = j.maybe_str()?,
                "symbol" => symbol = j.maybe_str()?,
                "name" => name = j.maybe_str()?,
                "usdPrice" => price = j.maybe_num()?,
                "liquidity" => liquidity = j.maybe_num()?,
                "isVerified" => verified = j.is_true()?,
                "stats24h" if j.peek() == Some(b'{') => j.obj(|k, j| {
                    if k == "priceChange" {
                        change = j.maybe_num()?;
                        return Ok(());
                    }
                    j.skip()
                })?,
                _ => j.skip()?,
            }
            Ok(())
        })?;
        if let Some(coin) = token_coin(&symbol, SOLANA, &mint) {
            let name = clean_text(&name, 40);
            let price = price.filter(|p| *p > 0.0);
            out.push(Token { coin, name, price, change, liquidity: liquidity.unwrap_or(0.0), verified: Some(verified) });
        }
        Ok(())
    })?;
    Ok(out)
}

/// Um mercado da DexScreener. O preço e a variação são do token base.
fn dex_pair(j: &mut Json) -> R<Option<Token>> {
    let (mut chain, mut address, mut symbol, mut name) = (String::new(), String::new(), String::new(), String::new());
    let (mut price, mut change, mut liquidity) = (None, None, None);
    j.obj(|k, j| {
        match k {
            "chainId" => chain = j.maybe_str()?,
            "priceUsd" => price = j.maybe_num()?,
            "baseToken" | "priceChange" | "liquidity" if j.peek() == Some(b'{') => {
                let of = k.to_owned();
                j.obj(|k, j| {
                    match (of.as_str(), k) {
                        ("baseToken", "address") => address = j.maybe_str()?,
                        ("baseToken", "symbol") => symbol = j.maybe_str()?,
                        ("baseToken", "name") => name = j.maybe_str()?,
                        ("priceChange", "h24") => change = j.maybe_num()?,
                        ("liquidity", "usd") => liquidity = j.maybe_num()?,
                        _ => j.skip()?,
                    }
                    Ok(())
                })?;
            }
            _ => j.skip()?,
        }
        Ok(())
    })?;
    let Some(coin) = token_coin(&symbol, &chain, &address) else { return Ok(None) };
    let price = price.filter(|p| *p > 0.0);
    Ok(Some(Token { coin, name: clean_text(&name, 40), price, change, liquidity: liquidity.unwrap_or(0.0), verified: None }))
}

/// Resposta da DexScreener: a lista de mercados, solta (/tokens) ou dentro de
/// "pairs" (/search). De cada token fica o mercado com mais liquidez, e a lista
/// sai dele para o que tem menos.
pub fn parse_dex(body: &[u8]) -> R<Vec<Token>> {
    let mut all: Vec<Token> = vec![];
    let mut read = |j: &mut Json| j.arr(|j| { all.extend(dex_pair(j)?); Ok(()) });
    let mut j = Json::new(body);
    if j.peek() == Some(b'[') {
        read(&mut j)?;
    } else {
        j.obj(|k, j| if k == "pairs" && j.peek() == Some(b'[') { read(j) } else { j.skip() })?;
    }
    all.sort_by(|a, b| b.liquidity.total_cmp(&a.liquidity));
    let mut out: Vec<Token> = vec![];
    for t in all {
        if !out.iter().any(|o| key(&o.coin) == key(&t.coin)) {
            out.push(t);
        }
    }
    Ok(out)
}

/// O que interessa de uma busca por `query`: a Solana já vem da Jupiter, e um
/// mercado também aparece quando o procurado é só a moeda de troca dele.
pub fn dex_matches(mut found: Vec<Token>, query: &str) -> Vec<Token> {
    const MAX: usize = 25;
    let q = query.trim().to_lowercase();
    found.retain(|t| contract(&t.coin).is_some_and(|c| c.0 != SOLANA));
    let has = |t: &Token| t.coin.to_lowercase().contains(&q) || t.name.to_lowercase().contains(&q);
    if found.iter().any(has) {
        found.retain(has);
    }
    found.truncate(MAX);
    found
}

/// Cotação dos contratos pedidos (rede:endereço) a partir dos mercados.
pub fn quotes_from_dex(keys: &[&str], found: &[Token]) -> Vec<Quote> {
    let one = |k: &&str| {
        let (chain, address) = split_key(k);
        let same = |t: &&Token| contract(&t.coin).is_some_and(|c| c.0 == chain && same_address(address, c.1));
        let t = found.iter().filter(|t| t.price.is_some()).find(same)?;
        Some(Quote { key: k.to_string(), usd: Some(with_change(t.price?, t.change)) })
    };
    keys.iter().filter_map(one).collect()
}

/// Resposta de /simple/networks/…/token_price da GeckoTerminal, a reserva.
pub fn parse_gecko_prices(keys: &[&str], body: &[u8]) -> R<Vec<Quote>> {
    let (mut prices, mut changes) = (vec![], vec![]);
    Json::new(body).obj(|k, j| {
        if k != "data" {
            return j.skip();
        }
        j.obj(|k, j| {
            if k != "attributes" {
                return j.skip();
            }
            j.obj(|k, j| {
                let to: &mut Vec<(String, f64)> = match k {
                    "token_prices" => &mut prices,
                    "h24_price_change_percentage" => &mut changes,
                    _ => return j.skip(),
                };
                j.obj(|address, j| {
                    to.extend(j.maybe_num()?.map(|v| (address.to_owned(), v)));
                    Ok(())
                })
            })
        })
    })?;
    let pick = |from: &[(String, f64)], k: &str| from.iter().find(|p| same_address(split_key(k).1, &p.0)).map(|p| p.1);
    let one = |k: &&str| {
        let last = pick(&prices, k).filter(|v| *v > 0.0)?;
        Some(Quote { key: k.to_string(), usd: Some(with_change(last, pick(&changes, k))) })
    };
    Ok(keys.iter().filter_map(one).collect())
}

/// O mercado mais movimentado de um token, na GeckoTerminal.
pub fn parse_pool(body: &[u8]) -> R<String> {
    let mut found = String::new();
    Json::new(body).obj(|k, j| {
        if k != "data" {
            return j.skip();
        }
        j.arr(|j| {
            j.obj(|k, j| {
                if k != "attributes" || !found.is_empty() {
                    return j.skip();
                }
                j.obj(|k, j| {
                    if k == "address" {
                        found = j.maybe_str()?;
                        return Ok(());
                    }
                    j.skip()
                })
            })
        })
    })?;
    if is_address("", &found) { Ok(found) } else { Err(()) }
}

/// Fechamentos da GeckoTerminal, que vêm do mais novo para o mais antigo.
pub fn parse_pool_closes(body: &[u8]) -> R<Vec<f32>> {
    let mut out = vec![];
    Json::new(body).obj(|k, j| {
        if k != "data" {
            return j.skip();
        }
        j.obj(|k, j| {
            if k != "attributes" {
                return j.skip();
            }
            j.obj(|k, j| if k == "ohlcv_list" { closes(j, &mut out) } else { j.skip() })
        })
    })?;
    out.reverse();
    if out.len() < 2 { Err(()) } else { Ok(out) }
}

/// Quinta coluna de cada linha: o fechamento, tanto na Binance quanto lá.
fn closes(j: &mut Json, out: &mut Vec<f32>) -> R<()> {
    j.arr(|j| {
        let mut col = 0;
        j.arr(|j| {
            if col == 4 {
                out.push(j.num()? as f32);
            } else {
                j.skip()?;
            }
            col += 1;
            Ok(())
        })
    })
}

/// Fechamentos de /klines.
pub fn parse_closes(body: &[u8]) -> R<Vec<f32>> {
    let mut out = vec![];
    closes(&mut Json::new(body), &mut out)?;
    if out.len() < 2 { Err(()) } else { Ok(out) }
}

/// Todos os pares em USDT ativos, do mais negociado para o menos.
pub fn parse_catalog(body: &[u8]) -> R<Vec<CatalogItem>> {
    let mut all: Vec<(f64, CatalogItem)> = vec![];
    Json::new(body).arr(|j| {
        let t = ticker(j)?;
        if let Some(coin) = t.symbol.strip_suffix("USDT") {
            if t.last > 0.0 && clean_coin(coin).as_deref() == Some(coin) {
                let change = if t.open > 0.0 { (t.last / t.open - 1.0) * 100.0 } else { 0.0 };
                all.push((t.volume, CatalogItem { coin: coin.to_owned(), price: t.last, change }));
            }
        }
        Ok(())
    })?;
    if all.is_empty() {
        return Err(());
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<CatalogItem> = all.into_iter().map(|(_, c)| c).collect();
    // O próprio USDT não tem par contra si mesmo, mas é o "dólar" de quem vê em real.
    out.insert(0, CatalogItem { coin: "USDT".into(), price: 1.0, change: 0.0 });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(c: &[&str]) -> Vec<String> {
        c.iter().map(|s| s.to_string()).collect()
    }

    const BODY: &[u8] = br#"[{"symbol":"BTCUSDT","openPrice":"50000.0","lastPrice":"49000.0","quoteVolume":"5","count":1},
        {"symbol":"USDTBRL","openPrice":"5.0","lastPrice":"5.5","quoteVolume":"1"},
        {"symbol":"EURUSDT","openPrice":"1.0","lastPrice":"1.25","quoteVolume":"9"},
        {"symbol":"DEADUSDT","openPrice":"0","lastPrice":"0.00000000","quoteVolume":"0"}]"#;

    #[test]
    fn asks_each_pair_once() {
        assert_eq!(symbols_needed(&v(&["BTC", "USDT", "BTC"]), &[Fiat::Btc]), ["BTCUSDT"]);
        assert_eq!(symbols_needed(&v(&["USDT"]), &[Fiat::Brl, Fiat::Usd]), ["USDTBRL"]);
        assert!(symbols_needed(&v(&["USDT"]), &[Fiat::Usd]).is_empty());
    }

    #[test]
    fn converts_price_and_change() {
        let t = parse_tickers(BODY).unwrap();
        let rates = rates_from_tickers(&Fiat::ALL, &t);
        let q = quotes_from_tickers(&v(&["BTC", "USDT", "DEAD"]), &t);
        let at = |i: usize, f: Fiat| q[i].usd.unwrap().at(rates.iter().find(|r| r.0 == f).unwrap().1);
        assert_eq!(at(0, Fiat::Brl).0, 269500.0);
        assert!((at(0, Fiat::Brl).1.unwrap() - 7.8).abs() < 1e-9);
        assert_eq!(at(1, Fiat::Brl).0, 5.5);
        assert_eq!(q[2].usd, None);
        assert!((at(0, Fiat::Eur).0 - 39200.0).abs() < 1e-6);
        assert!((at(0, Fiat::Btc).0 - 1.0).abs() < 1e-12 && at(0, Fiat::Btc).1.unwrap().abs() < 1e-9);
        // Sem a cotação do real, nada em real: melhor do que um preço errado.
        assert!(rates_from_tickers(&[Fiat::Brl], &[]).is_empty());
    }

    #[test]
    fn single_object_and_errors() {
        assert_eq!(parse_tickers(br#"{"symbol":"A","lastPrice":"1","openPrice":"1"}"#).unwrap().len(), 1);
        assert!(parse_tickers(br#"{"code":-1121,"msg":"Invalid symbol."}"#).is_err());
        assert!(parse_tickers(b"<html>").is_err());
    }

    #[test]
    fn coinbase_backup() {
        let body = br#"{"data":{"currency":"USD","rates":{"BTC":"0.00002","BRL":"5.5","X":"a"}}}"#;
        let (q, rates) = quotes_from_coinbase(&v(&["BTC", "NADA"]), body).unwrap();
        let brl = rates.iter().find(|r| r.0 == Fiat::Brl).unwrap().1;
        assert!((q[0].usd.unwrap().at(brl).0 - 275000.0).abs() < 1e-6);
        assert_eq!((q[0].usd.unwrap().at(brl).1, q[1].usd), (None, None));
        assert!(rates.iter().any(|r| r.0 == Fiat::Btc) && !rates.iter().any(|r| r.0 == Fiat::Eur));
        assert!(quotes_from_coinbase(&v(&["ZZZ"]), b"{\"data\":{\"rates\":{}}}").is_err());
    }

    const WIF: &str = "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm";

    #[test]
    fn solana_prices_from_both_sources() {
        let j = format!(r#"{{"{WIF}":{{"liquidity":3.4,"usdPrice":0.11,"decimals":6,"priceChange24h":10}},"A":{{"usdPrice":null}},"B":{{"usdPrice":2,"priceChange24h":null}}}}"#);
        let q = parse_jupiter_prices(j.as_bytes()).unwrap();
        assert_eq!((q.len(), q[0].key.as_str(), q[1].usd), (2, WIF, Some(Pair { last: 2.0, open: None })));
        assert!((q[0].usd.unwrap().at(Pair::ONE).1.unwrap() - 10.0).abs() < 1e-9);
        assert!(parse_jupiter_prices(b"{}").unwrap().is_empty());
        let r = format!(r#"{{"id":"x","success":true,"data":{{"{WIF}":"0.112","So1":null}}}}"#);
        let q = parse_raydium_prices(r.as_bytes()).unwrap();
        assert_eq!((q.len(), q[0].usd.unwrap().last), (1, 0.112));
    }

    #[test]
    fn solana_search_survives_hostile_names() {
        let j = format!(r#"[{{"id":"{WIF}","name":"dog\u202ewif,hat|","symbol":"$WIF","usdPrice":0.1,"liquidity":9,"isVerified":true,"stats5m":{{"priceChange":1}},"stats24h":{{"priceChange":-4.5,"x":[]}},"tags":["a"]}},
            {{"id":"{WIF}","name":null,"symbol":"@@","stats24h":null,"isVerified":null}},{{"id":"curto","symbol":"X"}}]"#);
        let t = parse_tokens(j.as_bytes()).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].coin.as_str(), t[0].name.as_str()), (format!("WIF@{WIF}").as_str(), "dogwifhat"));
        assert_eq!((t[0].change, t[0].verified, t[1].verified, t[1].price), (Some(-4.5), Some(true), Some(false), None));
        assert_eq!(label(&t[1].coin), "EKpQ");
    }

    #[test]
    fn solana_chart() {
        let p = format!(r#"{{"data":[{{"id":"a","attributes":{{"name":"X","address":"{WIF}"}}}},{{"attributes":{{"address":"outro"}}}}]}}"#);
        assert_eq!(parse_pool(p.as_bytes()).unwrap(), WIF);
        assert!(parse_pool(br#"{"data":[]}"#).is_err());
        let c = br#"{"data":{"id":"x","attributes":{"ohlcv_list":[[3,1,1,1,30,9],[2,1,1,1,20,9],[1,1,1,1,10,9]]}},"meta":{}}"#;
        assert_eq!(parse_pool_closes(c).unwrap(), [10.0, 20.0, 30.0]);
    }

    #[test]
    fn tokens_are_known_by_address() {
        let coin = clean_coin(&format!(" $wif @{WIF} ")).unwrap();
        assert_eq!(coin, format!("wif@{WIF}"));
        assert_eq!((label(&coin), key(&coin), contract("BTC"), key("BTC")), ("wif", WIF, None, "BTC"));
        assert_eq!((contract(&coin), short_address(WIF).as_str()), (Some((SOLANA, WIF)), "EKpQ…zcjm"));
        for bad in ["WIF@", "WIF@abc", "WIF@EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcj0", "@", "A@bsc:", "A@:0x12", "A@b/c:0x1234", "A@bsc:0x1 2", "A@bsc:0x12/..", "A@bsc:0x12?q"] {
            assert_eq!(clean_coin(bad), None, "{bad}");
        }
        let cake = clean_coin(&format!("Cake@bsc:{CAKE}")).unwrap();
        assert_eq!((contract(&cake), label(&cake)), (Some(("bsc", CAKE)), "Cake"));
        assert_eq!((short_address(CAKE).as_str(), long_address(CAKE).as_str()), ("0x0E09…cE82", CAKE));
        // Na Sui o próprio endereço tem dois-pontos.
        let sui = clean_coin("SUI@sui:0x2::sui::SUI").unwrap();
        assert_eq!(contract(&sui), Some(("sui", "0x2::sui::SUI")));
        assert_eq!(long_address(&"a".repeat(80)).chars().count(), 45);
        assert_eq!((chain_name("robinhood").as_str(), chain_name("novarede").as_str(), gecko_id("sui"), gecko_id("ink")), ("Robinhood Chain", "Novarede", "sui-network", "ink"));
    }

    const CAKE: &str = "0x0E09FaBB73Bd3Ade0a17ECC321fD13a19e81cE82";

    fn dex(chain: &str, address: &str, symbol: &str, price: &str, liquidity: &str) -> String {
        format!(r#"{{"chainId":"{chain}","url":"https://x/y","labels":["v3"],"baseToken":{{"address":"{address}","name":"{symbol} token","symbol":"{symbol}"}},
            "quoteToken":{{"address":"0xbb","name":"cake pool","symbol":"WBNB"}},"priceUsd":{price},"txns":{{"h24":{{"buys":1}}}},"priceChange":{{"h1":9,"h24":-20}},"liquidity":{liquidity}}}"#)
    }

    #[test]
    fn other_chains_from_dexscreener() {
        let pairs = [
            dex("bsc", CAKE, "Cake", "\"1.40\"", "{\"usd\":10,\"base\":1}"),
            dex("bsc", CAKE, "Cake", "\"1.50\"", "{\"usd\":900.5}"),
            dex("robinhood", "0x00aa", "CAKE", "null", "null"),
            dex("solana", WIF, "cake", "\"3\"", "{\"usd\":99999}"),
            dex("base", "0x00bb", "OTHER", "\"7\"", "{\"usd\":50}"),
            dex("base", "../x", "CAKE", "\"7\"", "{\"usd\":50}"),
        ].join(",");
        let all = parse_dex(format!(r#"{{"schemaVersion":"1.0.0","pairs":[{pairs}]}}"#).as_bytes()).unwrap();
        assert_eq!(all, parse_dex(format!("[{pairs}]").as_bytes()).unwrap());
        assert_eq!(all.len(), 4);
        let seen: Vec<_> = dex_matches(all.clone(), " CAKE").into_iter().map(|t| (t.coin, t.price, t.verified)).collect();
        assert_eq!(seen, [(format!("Cake@bsc:{CAKE}"), Some(1.5), None), ("CAKE@robinhood:0x00aa".into(), None, None)]);
        assert_eq!(dex_matches(all.clone(), &CAKE.to_lowercase()).len(), 1);
        // Preço pedido em minúsculas, o mesmo endereço em outra rede e um sem preço.
        let (low, other) = (format!("bsc:{}", CAKE.to_lowercase()), format!("base:{CAKE}"));
        let q = quotes_from_dex(&[&low, &other, "robinhood:0x00aa"], &all);
        assert_eq!((q.len(), &q[0].key), (1, &low));
        assert!((q[0].usd.unwrap().at(Pair::ONE).1.unwrap() + 20.0).abs() < 1e-9);
        for empty in [&b"[]"[..], br#"{"pairs":[]}"#, br#"{"schemaVersion":"1","pairs":null}"#] {
            assert!(parse_dex(empty).unwrap().is_empty());
        }
        assert!(parse_dex(b"<html>").is_err());
    }

    #[test]
    fn other_chains_backup() {
        let low = CAKE.to_lowercase();
        let body = format!(r#"{{"data":{{"id":"x","type":"simple_token_price","attributes":{{"token_prices":{{"{low}":"1.49","0xdead":null}},"h24_price_change_percentage":{{"{low}":"-1.85"}}}}}}}}"#);
        let key = format!("bsc:{CAKE}");
        let q = parse_gecko_prices(&[&key, "bsc:0xdead"], body.as_bytes()).unwrap();
        assert_eq!((q.len(), &q[0].key, q[0].usd.unwrap().last), (1, &key, 1.49));
        assert!((q[0].usd.unwrap().at(Pair::ONE).1.unwrap() + 1.85).abs() < 1e-9);
    }

    #[test]
    fn closes_and_catalog() {
        let k = br#"[[1,"1","2","0.5","1.5","9",2,"3",4,"5","6","0"],[1,"1","2","0.5","1.75","9",2,"3",4,"5","6","0"]]"#;
        assert_eq!(parse_closes(k).unwrap(), [1.5, 1.75]);
        assert!(parse_closes(b"[]").is_err());
        let c = parse_catalog(BODY).unwrap();
        assert_eq!(c.iter().map(|c| c.coin.as_str()).collect::<Vec<_>>(), ["USDT", "EUR", "BTC"]);
    }

    #[test]
    fn coin_names_are_url_safe() {
        assert_eq!(clean_coin(" sol "), Some("SOL".into()));
        for bad in ["", "A&B", "BTC\"", "ÇA", "ABCDEFGHIJKLMNOP"] {
            assert_eq!(clean_coin(bad), None);
        }
    }
}
