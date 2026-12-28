mod serve;
use balancer_core::{parts, fmt, layout::{Design, Item}, log::{self, Log, Meter}, pool::*, project::*, solver::solve};
use std::{net::IpAddr, path::{Path, PathBuf}, process::exit, sync::Arc, time::{Duration, Instant}};

const HELP: &str = "Satisfactory load balancer, command line version

  balancer solve --in 3 --out 4 [options]   make a design and save it to a file
  balancer improve FILE [options]                  keep shrinking a saved design
  balancer info FILE                               show what is in a saved design
  balancer bench                                   speed test: the same work on every PC
  balancer --port 8080                             the app as a web page; this PC does the searching,
                                                   also while no page is open

Design files (.balancer) open in the app with the folder button, and the app's exports work here.

  --in N            number of input belts; any amounts can be on them
  --out N           number of output belts; all get the same
  -o, --file FILE   where to save (default: a name made from the belts)
  --time SECONDS    how long to search (default 30, or no limit with --tries)
  --tries N         how many layouts to try, or infinite: goes on until you stop it with Ctrl-C
  --threads N|auto  CPU threads to use (default: auto, all of them)
  --verbose         log the CPU, threads and search speed, on screen and in balancer.log
  --log FILE        write that log to another file
  --belt 1-6        fastest belt allowed (default 6)
  --designer 1-3    must fit this blueprint designer
  --height METRES   highest allowed
  --no-split2  --no-split3  --no-merge3  --no-lifts  --no-ramps
  --name TEXT       name of the design
  --port N          a web page on this port; with solve or improve it shows that search
  --host ADDRESS    who can open that page (default: only this PC; 0.0.0.0 for everyone who can reach it)
  --force           replace files that already exist
  --quiet           print only the result
";
fn stop(e: impl std::fmt::Display) -> ! { eprintln!("{e}"); exit(1) }
struct Args { words: Vec<String>, at: usize }
impl Args {
    fn next(&mut self) -> Option<String> { self.at += 1; self.words.get(self.at - 1).cloned() }
    fn value(&mut self, key: &str) -> String { self.next().unwrap_or_else(|| stop(format!("{key} needs a value."))) }
    fn number<T: std::str::FromStr>(&mut self, key: &str) -> T { let v = self.value(key); v.parse().unwrap_or_else(|_| stop(format!("{key}: \"{v}\" isn't a number that fits here."))) }
}
fn count(key: &str, v: &str) -> Result<usize, String> { v.parse().map_err(|_| format!("{key}: \"{v}\" isn't a number of belts. The amounts on them don't matter: 3 inputs is --in 3.")) }
fn tries(v: &str) -> Result<u32, String> { if ["infinite", "inf", "unlimited"].contains(&v) { return Ok(ENDLESS); } v.parse().ok().filter(|n| *n > 0).ok_or(format!("--tries: \"{v}\" must be a number above 0, or infinite.")) }
fn describe(d: &Design) -> String {
    let belts = d.edges.iter().filter(|e| matches!(e.items[0], Item::Belt { .. })).count(); let lifts = d.edges.len() - belts; let parts = d.nodes.iter().filter(|n| !n.kind.is_pin()).count();
    format!("{parts} splitters and mergers, {belts} belts, {lifts} lifts, {} poles, {} x {} m, {}", d.posts.len(), fmt(d.size.wide), fmt(d.size.deep), d.size.name.map_or("too big for any blueprint designer".into(), |n| format!("fits the {n}")))
}
fn free(p: &Path, force: bool) { if !force && p.exists() { stop(format!("{} already exists. Add --force to replace it, or pick another name with -o.", p.display())); } }

fn main() {
    let mut a = Args { words: std::env::args().skip(1).collect(), at: 0 }; let Some(mut what) = a.next() else { print!("{HELP}"); return }; if matches!(what.as_str(), "-h" | "--help" | "help") { print!("{HELP}"); return; } if matches!(what.as_str(), "-V" | "--version") { println!("balancer {}", env!("CARGO_PKG_VERSION")); return; }
    if what.starts_with("--") { a.at = 0; what = "serve".into(); }
    if !matches!(what.as_str(), "serve" | "solve" | "improve" | "info" | "bench") { stop(format!("Unknown command \"{what}\". See balancer --help.")); }
    let mut r = Request { in_n: 0, out_n: 0, ..Default::default() }; let (mut from, mut to, mut name, mut time, mut most, mut force, mut quiet, mut asked, mut verbose, mut logs) = (None, None, None, None::<f64>, None::<u32>, false, false, false, false, None::<PathBuf>); let (mut port, mut host) = (None::<u16>, IpAddr::from([127, 0, 0, 1]));
    while let Some(k) = a.next() {
        if matches!(k.as_str(), "--in" | "--out" | "--belt" | "--designer" | "--height" | "--no-split2" | "--no-split3" | "--no-merge3" | "--no-lifts" | "--no-ramps") { asked = true; }
        match k.as_str() {
            "--in" => r.in_n = count(&k, &a.value(&k)).unwrap_or_else(|e| stop(e)), "--out" => r.out_n = count(&k, &a.value(&k)).unwrap_or_else(|e| stop(e)), "--tries" => most = Some(tries(&a.value(&k)).unwrap_or_else(|e| stop(e))), "-o" | "--file" => to = Some(PathBuf::from(a.value(&k))), "--name" => name = Some(a.value(&k)),
            "--time" => { let t: f64 = a.number(&k); if !(t > 0.0 && t < 1e8) { stop("--time needs a number of seconds above 0."); } time = Some(t); } "--threads" => use_threads(parse_threads(&a.value(&k)).unwrap_or_else(|e| stop(e))), "--verbose" | "-v" => verbose = true, "--log" => logs = Some(PathBuf::from(a.value(&k))), "--belt" => r.tier = a.number(&k),
            "--designer" => { let d: usize = a.number(&k); if !(1..=3).contains(&d) { stop("--designer must be 1, 2 or 3."); } r.designer = Some(d - 1); } "--height" => r.max_layers = ((a.number::<f64>(&k) / 2.0).floor() as i32).clamp(1, 23),
            "--port" => port = Some(a.number(&k)), "--host" => host = a.number(&k),
            "--no-split2" => r.split2 = false, "--no-split3" => r.split3 = false, "--no-merge3" => r.merge3 = false, "--no-lifts" => r.lifts = false, "--no-ramps" => r.ramps = false, "--force" => force = true, "--quiet" => quiet = true, "-h" | "--help" => { print!("{HELP}"); return; }
            f if !f.starts_with('-') && !matches!(what.as_str(), "solve" | "bench" | "serve") && from.is_none() => from = Some(PathBuf::from(f)), f => stop(format!("Unknown option \"{f}\". See balancer --help.")),
        }
    }
    let cores = threads(); if verbose || what == "bench" { logs.get_or_insert_with(|| "balancer.log".into()); } let log = Log::open(logs.as_deref(), verbose && !quiet).unwrap_or_else(|e| stop(e)); log.start(&format!("balancer {what}"), cores);
    if what == "serve" { let port = port.unwrap_or_else(|| stop("Which port? Use for example: balancer --port 8080")); let _ = serve::open(host, port, serve::Server::new(log)).unwrap_or_else(|e| stop(e)).join(); return; } if port.is_some() && !matches!(what.as_str(), "solve" | "improve") { stop("--port works on its own, or with solve and improve."); }
    let open = || -> (PathBuf, Project) { let f: PathBuf = from.clone().unwrap_or_else(|| stop(format!("Which file? Use: balancer {what} FILE"))); let p = Project::read(&f).unwrap_or_else(|e| stop(e)); (f, p) }; if asked && what != "solve" { stop("The rates and part choices are fixed in a saved design. Use solve to make a new one."); }
    match what.as_str() {
        "bench" => {
            if !quiet { println!("{}, {cores} threads\n{:<9} {:>7} {:>9} {:>11} {:>14}", log::cpu(), "design", "threads", "seconds", "layouts/s", "belts routed/s"); }
            let (mut one, mut all) = (0.0, 0.0); log::bench(cores, |s| { let l = format!("{:<9} {:>7} {:>9.2} {:>11.1} {:>14.0}", s.name, s.threads, s.secs, s.tries as f64 / s.secs, s.routes as f64 / s.secs); log.line(format!("bench: {l}  ({} of {} fitted)", s.fitted, s.tries)); if !verbose { println!("{l}"); } if s.threads == 1 { one += s.secs; } if s.threads == cores { all += s.secs; } });
            let l = format!("total: {one:.2} s with 1 thread, {all:.2} s with {cores}, {:.1} times faster", one / all); log.line(&l); println!("{l}\nLog: {}", logs.unwrap().display());
        }
        "info" => { let (_, p) = open(); println!("{}\n{}\n{}", p.name, p.request.description(), describe(&p.design)); let mut c = parts::costs(&p.design); c.sort_by(|a, b| b.1.cmp(&a.1)); for (k, n) in c { println!("{n:>6}  {}", parts::item_name(k)); } }
        _ => {
            let (path, name, request, graph, start) = if what == "solve" {
                r.check().unwrap_or_else(|e| stop(if r.in_n == 0 || r.out_n == 0 { format!("{e} Use for example: balancer solve --in 3 --out 4") } else { e })); let name = name.unwrap_or_else(|| r.auto_name()); let path = to.unwrap_or_else(|| PathBuf::from(format!("balancer-{}-to-{}.{EXT}", r.in_n, r.out_n))); free(&path, force);
                let t = Instant::now(); let g = solve(&r.input()).unwrap_or_else(|e| { log.line(&e); stop(e) }); log.line(log::network(&g, t.elapsed().as_secs_f64() * 1e3)); (path, name, r, g, None)
            } else { let (f, p) = open(); let path = to.inspect(|t| if *t != f { free(t, force) }).unwrap_or(f); (path, name.unwrap_or(p.name), p.request, p.graph, Some(Arc::new(p.design))) };
            let ms = time.or(most.is_none().then_some(30.0)).map_or(u64::MAX / 4, |t| (t * 1000.0) as u64); let lim = Limits { most: ms, budget: ms, threads: cores, seed: std::time::UNIX_EPOCH.elapsed().map_or(1, |d| d.subsec_nanos()), ..Limits::only_tries(most.unwrap_or(ENDLESS)) }; let s = Arc::new(Search::new(start.clone())); let page = port.map(|p| { let srv = serve::Server::new(Log::none()); let j = srv.add(request.clone(), Arc::new(graph.clone()), s.clone()); (serve::open(host, p, srv).unwrap_or_else(|e| stop(e)), j) }); let t = Instant::now(); let mut saved = start; let o = request.options();
            let keep = |d: &Arc<Design>, saved: &mut Option<Arc<Design>>| { if saved.as_ref().is_some_and(|s| Arc::ptr_eq(s, d)) { return; } Project::new(name.clone(), request.clone(), graph.clone(), (**d).clone()).write(&path).unwrap_or_else(|e| stop(e)); if !quiet && !verbose { eprintln!("{:>7.1} s  {}", t.elapsed().as_secs_f64(), describe(d)); } *saved = Some(d.clone()); };
            std::thread::scope(|sc| { let mut meter = Meter::new(); let h = sc.spawn(|| { s.run(&graph, &o, &lim); }); while !h.is_finished() { meter.tick(&log, &s, false); std::thread::sleep(Duration::from_millis(50)); let b = s.board.lock().unwrap_or_else(|e| e.into_inner()).best.clone(); if let Some(d) = b { keep(&d, &mut saved); } } meter.tick(&log, &s, true); }); if let Some(p) = &page { p.1.done(); }
            let (best, tried, proven) = { let b = s.board.lock().unwrap_or_else(|e| e.into_inner()); (b.best.clone(), b.tried, b.proven) }; let Some(d) = best else { stop(format!("{} Or give it longer with --time.", layout_error(&o))) }; keep(&d, &mut saved); if !path.exists() || what == "improve" { Project::new(name.clone(), request.clone(), graph.clone(), (*d).clone()).write(&path).unwrap_or_else(|e| stop(e)); }
            println!("{}\n{} after {tried} tries in {:.1} s\nDesign: {}", describe(&d), if proven { "Nothing smaller fit" } else { "Stopped" }, t.elapsed().as_secs_f64(), path.display()); if let Some(p) = page { println!("The page stays open. Stop it with Ctrl-C."); let _ = p.0.join(); }
        }
    }
}
#[cfg(test)]
mod tests { use super::*; #[test] fn numbers() { assert_eq!(count("--in", "12"), Ok(12)); assert!(count("--in", "120,2x60").is_err()); assert_eq!(tries("infinite"), Ok(ENDLESS)); assert_eq!(tries("500"), Ok(500)); for bad in ["0", "-1", "x"] { assert!(tries(bad).is_err()); } } }
