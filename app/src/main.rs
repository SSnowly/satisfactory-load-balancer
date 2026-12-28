#![windows_subsystem = "windows"]
mod app;
mod field;
mod hands;
mod icons;
mod link;
mod film;
mod models;
mod render;
mod save;
mod scene;
use balancer_core::log::Log;
#[cfg(not(target_family = "wasm"))]
use balancer_core::{layout::Options, pool::*, solver::*};

#[cfg(target_family = "wasm")]
fn main() { gpui_platform::web_init(); app::open(Start { file: None, log: Log::none() }); }
#[cfg(not(target_family = "wasm"))]
fn main() {
    velopack::VelopackApp::build().run();
    update();
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).is_some_and(|x| x == "--render") { picture(&a[2..]); } else { app::open(args(&a[1..])); }
}
#[cfg(not(target_family = "wasm"))]
fn update() {
    std::thread::spawn(|| -> Result<(), velopack::Error> {
        let source = velopack::sources::HttpSource::new("https://github.com/SSnowly/satisfactory-load-balancer/releases/latest/download/");
        let updates = velopack::UpdateManager::new(source, None, None)?;
        if let velopack::UpdateCheck::UpdateAvailable(u) = updates.check_for_updates()? { updates.download_updates(&u, None)?; }
        Ok(())
    });
}
pub struct Start { pub file: Option<std::path::PathBuf>, pub log: Log }
#[cfg(not(target_family = "wasm"))]
fn args(a: &[String]) -> Start {
    let (mut file, mut logs, mut verbose, mut wrong, mut i) = (None, None, false, vec![], a.iter());
    while let Some(k) = i.next() { match k.as_str() {
        "--verbose" | "-v" => verbose = true, "--log" => logs = i.next().map(std::path::PathBuf::from),
        "--threads" => match parse_threads(i.next().map_or("", |s| s)) { Ok(n) => use_threads(n), Err(e) => wrong.push(e) },
        f if !f.starts_with('-') && file.is_none() => file = Some(std::path::PathBuf::from(f)), f => wrong.push(format!("unknown option {f}")),
    } }
    let log = match logs { Some(p) => Log::open(Some(&p), false), None if verbose => { let near = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("balancer.log"))); near.ok_or(String::new()).and_then(|p| Log::open(Some(&p), false)).or_else(|_| Log::open(save::folder().map(|f| f.join("balancer.log")).as_deref(), false)) } None => Ok(Log::none()) }.unwrap_or_else(|_| Log::none());
    log.start("app", threads()); for w in wrong { log.line(w); } Start { file, log }
}
#[cfg(not(target_family = "wasm"))]
fn picture(a: &[String]) {
    let (n, m) = a[1].split_once('x').unwrap(); let g = solve(&Input { ins: n.parse().unwrap(), outs: m.parse().unwrap(), ..Default::default() }).unwrap(); let secs: f64 = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(1.0);
    let lifts = a.iter().any(|x| x == "lifts"); let d = Search::new(None).run(&g, &Options { ramps: !lifts, ..Default::default() }, &Limits { most: (secs * 1000.0) as u64, ..Default::default() }).expect("no layout");
    if a[0].ends_with(".gif") || a.iter().any(|x| x == "bare") {
        let s = std::sync::Arc::new(scene::Scene::new(&d, false, scene::Along::Up, scene::Pop::Nothing)); let (jobs, _shots) = render::start(); let o = render::Orbit::home(&s, 1.6, -0.9); let f = std::path::Path::new(&a[0]); let t = std::time::Instant::now();
        let r = pollster::block_on(async { if a[0].ends_with(".gif") { film::turning(&jobs, &s, Default::default(), &o, threads()).await } else { film::picture(&jobs, &s, Default::default(), &o, 3.0).await } }).and_then(|b| std::fs::write(f, b).map_err(|e| e.to_string())); println!("{r:?} in {:?}", t.elapsed()); return;
    }
    let t = std::time::Instant::now(); let mut r = pollster::block_on(render::Renderer::new()).unwrap(); println!("{} ready in {:?}", r.name, t.elapsed()); let s = scene::Scene::new(&d, a.iter().any(|x| x == "tiers"), scene::Along::Up, scene::Pop::Nothing); let show = scene::Show { cut: a.iter().find_map(|x| x.strip_prefix("step=")?.parse().ok()), ..Default::default() }; r.set_scene(&s);
    let (w, h) = (1600, 1000); let mut o = render::Orbit::home(&s, w as f32 / h as f32, -0.9); if a.iter().any(|x| x == "close") { o.dist *= 0.45; } let c = o.camera(); let items = s.items(3.0, &show); let mut draw = || pollster::block_on(r.draw(w, h, &c, 0, &items, &show, 3.0, None)).unwrap(); let mut b = draw();
    let t = std::time::Instant::now(); for _ in 0..20 { draw(); } println!("{:?} per frame, {} items", t.elapsed() / 20, items.len());
    for p in b.chunks_exact_mut(4) { p.swap(0, 2); } image::save_buffer(&a[0], &b, w, h, image::ColorType::Rgba8).unwrap();
}
