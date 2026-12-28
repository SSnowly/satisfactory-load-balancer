use std::{fs, io::Write, path::Path, process::{Command, exit}};

fn stop(e: impl std::fmt::Display) -> ! { eprintln!("{e}"); exit(1) }
fn main() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."); let build = top.join("target/web"); let out = top.join("target/page"); let words: Vec<String> = std::env::args().skip(1).collect(); let jobs = words.iter().find(|w| w.parse::<u16>().is_ok()); let how = if words.iter().any(|w| w == "quick") { "quick" } else { "page" };
    let mut c = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into())); c.current_dir(&top).env("CARGO_TARGET_DIR", &build).args(["build", "--profile", how, "-p", "load-balancer", "--target", "wasm32-unknown-unknown"]); if let Some(j) = jobs { c.args(["-j", j]); }
    if !c.status().unwrap_or_else(|e| stop(e)).success() { stop("The page didn't build. If the wasm32-unknown-unknown target is missing: rustup target add wasm32-unknown-unknown"); }
    let raw = build.join("bindgen"); let mut b = wasm_bindgen_cli_support::Bindgen::new(); b.input_path(build.join("wasm32-unknown-unknown").join(how).join("load-balancer.wasm")).out_name("app").typescript(false);
    b.web(true).and_then(|b| b.generate(&raw)).unwrap_or_else(|e| stop(format!("{e:#}")));
    fs::create_dir_all(&out).unwrap_or_else(|e| stop(e));
    for (from, to) in [(raw.join("app_bg.wasm"), "app.wasm"), (raw.join("app.js"), "app.js"), (top.join("tools/page/index.html"), "index.html"), (top.join("assets/icon.ico"), "icon.ico")] {
        let b = fs::read(&from).unwrap_or_else(|e| stop(format!("{}: {e}", from.display()))); let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::best()); z.write_all(&b).unwrap(); let z = z.finish().unwrap();
        println!("{to}: {} KB, {} KB packed", b.len() / 1024, z.len() / 1024); fs::write(out.join(format!("{to}.gz")), z).unwrap_or_else(|e| stop(e));
    }
}
