#![cfg_attr(not(test), windows_subsystem = "windows")]

mod alarm;
mod alert;
mod app;
mod config;
mod format;
#[cfg(feature = "foto")]
mod foto;
mod gfx;
mod ini;
mod json;
mod lang;
mod market;
mod net;
mod settings;
mod taskbar;
mod theme;
mod view;

use std::path::PathBuf;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Uso: CryptoOverlay.exe [--config caminho\config.ini]
fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut custom = None;
    while let Some(a) = args.next() {
        if a == "--config" {
            custom = args.next().map(PathBuf::from);
        }
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    let ini = custom.clone().unwrap_or_else(|| base.join(r"CryptoOverlay\config.ini"));
    log_panics(ini.with_file_name("erro.log"));

    // Uma cópia por arquivo de configuração. Abrir de novo mostra as
    // configurações da que já está rodando, mesmo que ela esteja invisível.
    let title = match &custom {
        Some(p) => format!("Crypto Overlay {}", p.display()),
        None => "Crypto Overlay".to_owned(),
    };
    let name = title.replace(['\\', '/', ':'], "_");
    unsafe {
        let _mutex = CreateMutexW(None, false, &HSTRING::from(format!("Local\\{name}.v3")));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(app::CLASS, &HSTRING::from(&title)) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(h), app::WM_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
            }
            return;
        }

        // config.ini ao lado do programa, usado por versões bem antigas.
        let legacy = std::env::current_exe().ok().map(|p| p.with_file_name("config.ini"));
        if let Err(e) = app::start(ini, legacy.filter(|_| custom.is_none()), &title) {
            let what = lang::t("The overlay could not start.", "El overlay no pudo iniciarse.", "O overlay não conseguiu iniciar.");
            let text = HSTRING::from(format!("{what}\n\n{}", e.message()));
            MessageBoxW(None, &text, w!("Crypto Overlay"), MB_ICONERROR);
            return;
        }
        #[cfg(feature = "foto")]
        foto::schedule();

        let mut msg = MSG::default();
        let mut errors = 0;
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                0 => break,
                // -1 é erro, não pedido de saída. A pausa impede que uma falha
                // repetida ocupe um núcleo inteiro.
                -1 => {
                    errors += 1;
                    if errors > 1000 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                _ => {
                    errors = 0;
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        app::shutdown();
    }
    std::process::exit(0);
}

fn log_panics(path: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        taskbar::restore();
        let _ = std::fs::write(&path, format!("versão {}\r\n{info}\r\n", env!("CARGO_PKG_VERSION")));
    }));
}
