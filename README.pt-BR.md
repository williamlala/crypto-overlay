# Crypto Overlay

[English](README.md) · **Português**

Preços de criptomoedas ao vivo dentro da barra de tarefas do Windows 11, ou em um cartão pequeno sempre à vista. Um único arquivo de 0,7 MB, sem instalação.

![Crypto Overlay na barra de tarefas, com as configurações abertas](extras/imagens/hero.png)

## Recursos

- **Dentro da barra de tarefas.** Os preços ganham um espaço próprio ao lado dos programas, sem cobrir nada.
- **Moedas da Binance e tokens de várias redes:** Solana, BNB Chain, Ethereum, Base, Robinhood Chain e outras. Busca por nome, código ou contrato (CA).
- **Contrato à vista.** Pare o mouse e veja o CA inteiro de cada token.
- **Alarmes de preço**, com som e um cartão na tela.
- **Consumo mínimo.** Menos de 0,5% de um núcleo da CPU e cerca de 13 MB de memória.
- Gráfico e variação de 24 horas, seis temas, perfis e preços em dólar, real, euro ou bitcoin.
- Inglês, espanhol e português.

## Como usar

1. Baixe o `CryptoOverlay.exe` na página de Releases ou [compile você mesmo](#compilar).
2. Execute. **Dois cliques** nos preços abrem as configurações, e o **botão direito** abre o menu.
3. Arraste para onde quiser ou ligue **Dentro da barra de tarefas** nas configurações.

O programa abre em inglês. O idioma fica em **Settings → Language**.

O Windows pode mostrar um aviso do SmartScreen, porque o arquivo não tem assinatura digital paga.

O ícone na bandeja está sempre lá. Com **Atravessar cliques** ligado, o mouse ignora os preços, inclusive na barra, e é pelo ícone que você chega ao menu.

## Dentro da barra de tarefas

![As três posições na barra de tarefas](extras/imagens/taskbar.png)

- **Esquerda:** no canto.
- **Centro:** encostado no botão Iniciar.
- **Direita:** depois do relógio.

Em Esquerda e Centro, o Iniciar e os programas ficam onde o Windows os põe. Eles só se afastam se faltar espaço para os preços.

Pare o mouse sobre os preços para ver o cartão completo. O overlay ocupa até 42% da barra. Se não couber, sai primeiro o gráfico e depois as últimas moedas, que continuam no cartão. Ao fechar o programa, o espaço é devolvido.

O Windows 11 não tem um recurso oficial para isso. O overlay move a própria janela da barra, sem injetar nada no Explorer, mas uma atualização do Windows pode exigir ajuste. Funciona no monitor principal. No Windows 10, ou com a barra na vertical, o overlay continua flutuando.

Se o programa for encerrado à força, o espaço pode ficar vazio até você abri-lo de novo ou reiniciar o Explorer.

## Alarmes

![Criando um alarme e o cartão que aparece quando ele toca](extras/imagens/alarm.png)

Escolha a moeda, digite um preço como `50000`, `50k` ou `0,05` e aperte Enter. O alarme descobre sozinho se o preço precisa subir ou cair. Cada um toca uma vez, e a chave liga de novo.

Eles funcionam em qualquer perfil, mesmo com o overlay escondido. O programa precisa estar aberto e o computador, acordado.

## Tokens

![Busca de tokens e o contrato mostrado ao parar o mouse](extras/imagens/tokens.png)

Digite um nome ou cole o contrato (CA) na busca. Se o nome não trouxer o token certo, use o contrato: ele sempre leva ao token exato.

**Qualquer pessoa pode criar um token com nome famoso, então confira o contrato.** Ele aparece inteiro quando você para o mouse sobre os preços, sobre o ícone na bandeja ou sobre o token nas configurações.

Na Solana, a marca verde indica token verificado pela Jupiter e a laranja, que não é. Nas outras redes ninguém faz essa verificação. A liquidez, mostrada na busca, ajuda a reconhecer cópias.

## Temas e configurações

![Os seis temas e o formato em linha](extras/imagens/themes.png)

![Configurações nos modos avançado e básico](extras/imagens/settings.png)

O modo **básico** mostra só o essencial e o **avançado** mostra tudo. Cada **perfil** guarda as próprias moedas, aparência e posição.

Tudo fica em `%AppData%\CryptoOverlay\config.ini`. Mudanças feitas à mão entram com o programa aberto. Dá para criar um tema próprio ali:

```ini
[Themes]
AvailableThemes=Dark,Light,Blue,Meu
CurrentTheme=Meu

[Theme_Meu]
BgColor=0xFF101820
TextColor=0xFFFFE9C7
```

## De onde vêm os dados

| Dado | Fonte | Reserva |
|---|---|---|
| Moedas | Binance | Coinbase, sem a variação de 24 horas |
| Tokens da Solana | Jupiter | Raydium, sem a variação de 24 horas |
| Tokens das outras redes | DexScreener | GeckoTerminal |
| Gráficos dos tokens | GeckoTerminal | |

Todas são públicas e não pedem chave nem conta. O programa envia só as moedas consultadas. Os preços das outras redes mudam a cada 30 segundos, mais ou menos. A GeckoTerminal atende poucas consultas por minuto: com muitos tokens, os gráficos levam alguns minutos para aparecer.

Real e euro usam a cotação do USDT na Binance, que pode diferir um pouco do câmbio oficial.

Os preços são informativos e podem atrasar ou falhar. Não dependa só deles para negociar.

## Compilar

Você precisa do [Rust](https://rustup.rs) e do Visual Studio Build Tools com **Desenvolvimento para desktop com C++**, que inclui o Windows SDK. Depois, rode o `compilacao\compilar.bat`: o programa fica na pasta `releases`.

| Pasta | O que tem nela |
|---|---|
| `codigo fonte` | Código do programa |
| `compilacao` | `compilar.bat` e os arquivos da compilação |
| `releases` | `CryptoOverlay.exe`, depois de compilar |
| `extras` | Imagens desta página |

Para usar o `cargo` direto, comece pela pasta do código:

```powershell
cd "codigo fonte"
cargo build --release
```

| Comando | O que faz |
|---|---|
| `cargo test` | Roda os testes |
| `cargo test -- --ignored` | Consulta as APIs de verdade |
| `cargo run --features foto -- --config teste\config.ini` | Desenha todas as telas em imagens, em `teste\fotos` |

Ao enviar uma tag como `v1.0.0`, o GitHub Actions compila o programa e publica a versão.

## Apoie o projeto

Envie cada moeda somente pela própria rede.

| Moeda | Endereço |
|---|---|
| Bitcoin | `bc1qs4r3fpdmahvcm6pxd2r7ctn077ndxzqgn8ntvd` |
| Ethereum | `0xaB91d332f687D03EA45537A8c0fB0BcfedDf0fB1` |
| Solana | `CudVniUfVT5xtihXrDAa7wSr8m9wj416aeLTzD4MweKG` |
| BNB (BEP-20) | `0xaB91d332f687D03EA45537A8c0fB0BcfedDf0fB1` |
| Tron (TRX) | `TV1YHohhftEayTmh1L63t5kCUqXgWt58K4` |

## Licença

[MIT](LICENSE)
