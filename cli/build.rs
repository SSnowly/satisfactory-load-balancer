use std::{env, fs, path::Path};
fn main() {
    println!("cargo::rustc-check-cfg=cfg(page)"); let from = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../target/page"); let to = env::var("OUT_DIR").unwrap(); let files = ["index.html", "app.js", "app.wasm", "icon.ico"].map(|f| format!("{f}.gz"));
    for f in &files { println!("cargo::rerun-if-changed={}", from.join(f).display()); }
    if files.iter().all(|f| fs::copy(from.join(f), Path::new(&to).join(f)).is_ok()) { println!("cargo::rustc-cfg=page"); }
}
