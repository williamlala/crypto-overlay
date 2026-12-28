@echo off
rem Compila o Crypto Overlay e deixa o CryptoOverlay.exe na pasta releases.
rem   compilar.bat         compila; se o overlay estiver aberto, pergunta se pode trocar
rem   compilar.bat auto    sem perguntas e sem pausa; nunca fecha o overlay aberto
setlocal
chcp 65001 >nul
cd /d "%~dp0..\codigo fonte" || goto falhou
title Compilando o Crypto Overlay
for %%i in ("%~dp0..\releases") do set "SAIDA=%%~fi"
set "EXE=CryptoOverlay.exe"
set "ANTIGO=CryptoOverlay.antigo.exe"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%~dp0target"

rem O instalador do Rust põe o cargo aqui, mas só os terminais abertos depois o encontram.
where cargo >nul 2>nul || set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
where cargo >nul 2>nul
if errorlevel 1 (
    echo.
    echo  O Rust não está instalado. Instale por https://rustup.rs e rode de novo.
    goto falhou
)
if not exist "%ProgramFiles(x86)%\Windows Kits\10\bin\*" (
    echo.
    echo  Falta o Windows SDK. No instalador do Visual Studio Build Tools, marque
    echo  "Desenvolvimento para desktop com C++":
    echo  https://visualstudio.microsoft.com/visual-cpp-build-tools/
    goto falhou
)

rem Sem isto o seu nome de usuário do Windows fica gravado dentro do programa.
if not defined RUSTFLAGS if "%USERPROFILE: =%"=="%USERPROFILE%" set "RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=~"

echo.
echo  Compilando. A primeira vez leva alguns minutos.
echo.
cargo build --release --locked
if errorlevel 1 goto falhou
set "NOVO=%CARGO_TARGET_DIR%\release\%EXE%"
if not exist "%NOVO%" (
    echo  Não achei o programa compilado em "%NOVO%".
    goto falhou
)

if not exist "%SAIDA%\" mkdir "%SAIDA%"
cd /d "%SAIDA%" || goto falhou
if exist "%ANTIGO%" del "%ANTIGO%" >nul 2>nul
if not exist "%EXE%" goto copiar
rem Abrir para escrita falha quando o programa está rodando.
2>nul (>>"%EXE%" (call )) && goto copiar
if /i "%~1"=="auto" goto renomear
echo.
choice /c SN /n /m " O overlay está aberto. Fechar e abrir a versão nova? [S/N] "
if errorlevel 2 goto renomear

rem Sem /F o overlay fecha por conta própria e devolve o espaço da barra de tarefas.
rem Só o da pasta releases: outras cópias abertas ficam como estão.
set "ALVO=%SAIDA%\%EXE%"
for /f %%p in ('powershell -NoProfile -Command "Get-Process CryptoOverlay -ErrorAction SilentlyContinue | Where-Object Path -eq $env:ALVO | ForEach-Object Id"') do taskkill /pid %%p >nul 2>nul
for /l %%i in (1,1,10) do (
    2>nul (>>"%EXE%" (call )) && goto trocar
    ping -n 2 127.0.0.1 >nul
)
echo  Ele não fechou. Vou deixar a versão nova pronta mesmo assim.

:renomear
rem O Windows não deixa apagar um programa aberto, mas deixa mudar o nome dele.
ren "%EXE%" "%ANTIGO%" >nul 2>nul
if errorlevel 1 (
    echo  Não consegui trocar o %EXE%. Feche o overlay e rode de novo.
    goto falhou
)
copy /y "%NOVO%" "%EXE%" >nul || goto falhou
echo.
echo  Pronto: %SAIDA%\%EXE%
echo  O overlay aberto continua na versão antiga. Feche e abra de novo para usar a nova.
goto fim

:trocar
copy /y "%NOVO%" "%EXE%" >nul || goto falhou
start "" "%SAIDA%\%EXE%"
echo.
echo  Pronto. A versão nova já está aberta.
goto fim

:copiar
copy /y "%NOVO%" "%EXE%" >nul || goto falhou
echo.
echo  Pronto: %SAIDA%\%EXE%

:fim
echo.
if /i not "%~1"=="auto" pause
exit /b 0

:falhou
echo.
echo  Não foi possível concluir. O motivo está acima.
echo.
if /i not "%~1"=="auto" pause
exit /b 1
