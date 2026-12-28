# Crypto Overlay

**English** · [Português](README.pt-BR.md)

Live crypto prices inside the Windows 11 taskbar, or in a small card that stays on top of your screen. One 0.7 MB file, nothing to install.

![Crypto Overlay in the taskbar, with the settings window open](extras/imagens/hero.png)

## Features

- **Inside the taskbar.** Prices get their own space next to your apps, instead of covering them.
- **Binance coins and tokens on many networks:** Solana, BNB Chain, Ethereum, Base, Robinhood Chain and more. Search by name, code or contract address (CA).
- **Contract at a glance.** Hover to see the full CA of each token.
- **Price alarms**, with sound and a card on the screen.
- **Tiny footprint.** Under 0.5% of one CPU core and about 13 MB of memory.
- 24-hour chart and change, six themes, profiles, and prices in dollar, real, euro or bitcoin.
- English, Spanish and Portuguese.

## Getting started

1. Download `CryptoOverlay.exe` from the Releases page, or [build it yourself](#building).
2. Run it. **Double-click** the prices to open the settings, or **right-click** for the menu.
3. Drag it wherever you like, or turn on **Inside the taskbar** in the settings.

Windows may show a SmartScreen warning because the file has no paid digital signature.

The tray icon is always there. If you turn on **Click-through**, the mouse ignores the prices, in the taskbar too, and the icon is how you reach the menu.

## Inside the taskbar

![The three positions in the taskbar](extras/imagens/taskbar.png)

- **Left:** in the corner.
- **Center:** right next to the Start button.
- **Right:** after the clock.

With Left and Center, Start and your apps stay where Windows puts them. They only move over if there isn't enough room for the prices.

Hover the prices to see the full card. The overlay takes up to 42% of the taskbar. If it doesn't fit, the chart goes first and then the last coins, which are still in the card. The space is given back when you close the program.

Windows 11 has no official way to do this. The overlay moves the taskbar's own window and injects nothing into Explorer, but a Windows update may require a fix here. It works on the main monitor. On Windows 10, or with a vertical taskbar, the overlay stays floating.

If the program is killed, the space may stay empty until you open it again or restart Explorer.

## Alarms

![Creating an alarm, and the card shown when it rings](extras/imagens/alarm.png)

Pick a coin, type a price such as `50000`, `50k` or `0.05`, and press Enter. The alarm works out by itself whether the price has to rise or fall. Each one rings once, and a switch turns it back on.

Alarms work in any profile, even with the overlay hidden. They need the program open and the computer awake.

## Tokens

![Searching for tokens, and the contract shown on hover](extras/imagens/tokens.png)

Type a name or paste the contract address (CA) in the search box. If the name doesn't bring up the right token, use the contract: it always leads to the exact one.

**Anyone can create a token with a famous name, so check the contract.** It is shown in full when you hover over the prices, the tray icon or the token in the settings.

On Solana, a green mark means the token is verified by Jupiter, and an orange one means it isn't. On other networks nobody does this check. The liquidity shown in the search helps you spot copies.

## Themes and settings

![The six themes and the inline layout](extras/imagens/themes.png)

![Settings in advanced and basic mode](extras/imagens/settings.png)

**Basic** mode shows only the essentials and **Advanced** shows everything. Each **profile** keeps its own coins, look and position.

Settings are saved in `%AppData%\CryptoOverlay\config.ini`. Manual edits are picked up while the program is running. You can add your own theme there:

```ini
[Themes]
AvailableThemes=Dark,Light,Blue,Mine
CurrentTheme=Mine

[Theme_Mine]
BgColor=0xFF101820
TextColor=0xFFFFE9C7
```

## Where the data comes from

| Data | Source | Backup |
|---|---|---|
| Coins | Binance | Coinbase, without the 24-hour change |
| Solana tokens | Jupiter | Raydium, without the 24-hour change |
| Tokens on other networks | DexScreener | GeckoTerminal |
| Token charts | GeckoTerminal | |

All of them are public and need no key or account. The program sends only the coins being looked up. Prices on other networks change about every 30 seconds. GeckoTerminal answers only a few requests per minute, so with many tokens the charts take a few minutes to show up.

Real and euro prices use the USDT rate on Binance, which can differ slightly from the official exchange rate.

Prices are for information only and may be late or wrong. Don't rely on them alone to trade.

## Building

You need [Rust](https://rustup.rs) and the Visual Studio Build Tools with **Desktop development with C++**, which includes the Windows SDK. Then run `compilacao\compilar.bat`: the program ends up in `releases`.

| Folder | What is in it |
|---|---|
| `codigo fonte` | Source code |
| `compilacao` | `compilar.bat` and the build files |
| `releases` | `CryptoOverlay.exe`, once built |
| `extras` | Images used in this page |

To use `cargo` directly, start in the source folder:

```powershell
cd "codigo fonte"
cargo build --release
```

| Command | What it does |
|---|---|
| `cargo test` | Runs the tests |
| `cargo test -- --ignored` | Queries the real APIs |
| `cargo run --features foto -- --config test\config.ini` | Draws every screen to images in `test\fotos` |

Pushing a tag such as `v1.0.0` makes GitHub Actions build the program and publish the release.

## Support the project

Send each coin only on its own network.

| Coin | Address |
|---|---|
| Bitcoin | `bc1qs4r3fpdmahvcm6pxd2r7ctn077ndxzqgn8ntvd` |
| Ethereum | `0xaB91d332f687D03EA45537A8c0fB0BcfedDf0fB1` |
| Solana | `CudVniUfVT5xtihXrDAa7wSr8m9wj416aeLTzD4MweKG` |
| BNB (BEP-20) | `0xaB91d332f687D03EA45537A8c0fB0BcfedDf0fB1` |
| Tron (TRX) | `TV1YHohhftEayTmh1L63t5kCUqXgWt58K4` |

## License

[MIT](LICENSE)
