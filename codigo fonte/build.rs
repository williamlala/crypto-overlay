//! Embute ícone, manifesto e versão com o rc.exe do próprio Windows SDK.

use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    let base = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found: Vec<PathBuf> = std::fs::read_dir(base)
        .ok()?
        .flatten()
        .map(|d| d.path().join(r"x64\rc.exe"))
        .filter(|p| p.exists())
        .collect();
    found.sort();
    found.pop()
}

fn main() {
    println!("cargo:rerun-if-changed=recursos");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.res");
    let rc = find_rc().expect("rc.exe não encontrado: instale o Windows SDK");
    let done = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg("app.rc")
        .current_dir("recursos")
        .status()
        .expect("falha ao executar o rc.exe");
    assert!(done.success(), "rc.exe recusou recursos/app.rc");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
