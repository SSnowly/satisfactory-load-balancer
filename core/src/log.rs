use crate::layout::{Control, Item, Net, Scratch, attempt};
use crate::pool::Search;
use crate::solver::{Input, solve};
use crate::{Graph, fmt};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::{fs::File, io::Write, path::Path, sync::Mutex, time::Duration};
use web_time::Instant;

pub struct Log { file: Option<Mutex<File>>, echo: bool, t0: Instant }
impl Log {
    pub fn none() -> Log { Log { file: None, echo: false, t0: Instant::now() } }
    pub fn open(path: Option<&Path>, echo: bool) -> Result<Log, String> {
        let file = path.map(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).map(Mutex::new).map_err(|e| format!("Couldn't write the log {}: {e}", p.display()))).transpose()?; Ok(Log { file, echo, t0: Instant::now() })
    }
    pub fn on(&self) -> bool { self.echo || self.file.is_some() }
    pub fn line(&self, s: impl AsRef<str>) {
        if !self.on() { return; } let l = format!("{:>8.2}  {}", self.t0.elapsed().as_secs_f64(), s.as_ref()); if self.echo { eprintln!("{l}"); } if let Some(f) = &self.file { let _ = writeln!(f.lock().unwrap_or_else(|e| e.into_inner()), "{l}"); }
    }
    pub fn start(&self, what: &str, threads: usize) {
        let day = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs()); self.line(format!("==== {what} {} on {} {}, {} UTC", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, date(day)));
        self.line(format!("cpu: {}, {} threads available, using {threads}", cpu(), std::thread::available_parallelism().map_or(0, |n| n.get()))); if let Some(m) = memory() { self.line(format!("memory: {m:.1} GB")); } self.line(format!("cpu features: {}", features()));
    }
}
fn date(s: u64) -> String {
    let z = (s / 86400) as i64 + 719468; let era = z / 146097; let doe = z - era * 146097; let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); let mp = (5 * doy + 2) / 153; let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{}-{m:02}-{:02} {:02}:{:02}", yoe + era * 400 + (m <= 2) as i64, doy - (153 * mp + 2) / 5 + 1, s / 3600 % 24, s / 60 % 60)
}
#[cfg(target_arch = "x86_64")]
pub fn cpu() -> String {
    use std::arch::x86_64::__cpuid; #[allow(unused_unsafe)] let id = |n| unsafe { __cpuid(n) }; if id(0x8000_0000).eax < 0x8000_0004 { return "unknown".into(); }
    let b: Vec<u8> = (0x8000_0002..=0x8000_0004u32).flat_map(|n| { let r = id(n); [r.eax, r.ebx, r.ecx, r.edx] }).flat_map(|r| r.to_le_bytes()).take_while(|b| *b != 0).collect(); String::from_utf8_lossy(&b).split_whitespace().collect::<Vec<_>>().join(" ")
}
#[cfg(not(target_arch = "x86_64"))]
pub fn cpu() -> String { std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|t| t.lines().find(|l| l.starts_with("model name") || l.starts_with("Model")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string())).unwrap_or("unknown".into()) }
fn features() -> String {
    #[cfg(target_arch = "x86_64")]
    { let l = [("sse4.2", is_x86_feature_detected!("sse4.2")), ("avx2", is_x86_feature_detected!("avx2")), ("bmi2", is_x86_feature_detected!("bmi2")), ("avx512f", is_x86_feature_detected!("avx512f"))]; return l.iter().filter(|x| x.1).map(|x| x.0).collect::<Vec<_>>().join(" "); }
    #[cfg(not(target_arch = "x86_64"))] "unknown".into()
}
fn memory() -> Option<f64> {
    #[cfg(windows)]
    { #[repr(C)] struct M { len: u32, load: u32, total: u64, rest: [u64; 6] } #[link(name = "kernel32")] unsafe extern "system" { fn GlobalMemoryStatusEx(m: *mut M) -> i32; } let mut m = M { len: size_of::<M>() as u32, load: 0, total: 0, rest: [0; 6] }; if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 { return Some(m.total as f64 / (1u64 << 30) as f64); } None }
    #[cfg(not(windows))]
    { let t = std::fs::read_to_string("/proc/meminfo").ok()?; Some(t.lines().find(|l| l.starts_with("MemTotal"))?.split_whitespace().nth(1)?.parse::<f64>().ok()? / (1u64 << 20) as f64) }
}
pub fn network(g: &Graph, ms: f64) -> String { format!("network: {} splitters and mergers, {} belts, solved in {ms:.0} ms", g.parts(), g.edges.len()) }

#[derive(Default)]
pub struct Meter { best: f64, at: u64, tried: u32, routes: u64 }
impl Meter {
    pub fn new() -> Meter { Meter { best: f64::INFINITY, ..Default::default() } }
    pub fn tick(&mut self, log: &Log, s: &Search, over: bool) {
        if !log.on() { return; } let c = &s.ctl; let (best, tried, found, proven) = { let b = s.board.lock().unwrap_or_else(|e| e.into_inner()); (b.best.clone(), b.tried, b.found, b.proven) }; let (ms, routes) = (c.ms(), c.routes.load(Relaxed));
        if let Some(d) = &best && d.size.cost() < self.best - 0.001 { self.best = d.size.cost(); let lifts = d.edges.iter().filter(|e| matches!(e.items[0], Item::Lift { .. })).count(); log.line(format!("better: {} x {} m, {} high, {lifts} lifts, {}, at {:.2} s after {tried} tries", fmt(d.size.wide), fmt(d.size.deep), d.size.l, d.size.name.unwrap_or("too big for a designer"), ms as f64 / 1000.0)); }
        let per = |n: f64, ms: u64| n * 1000.0 / ms.max(1) as f64;
        if ms >= self.at + 2000 && !over { let dt = ms - self.at; log.line(format!("speed: {:.0} layouts/s, {:.0} belts routed/s ({tried} layouts so far)", per((tried - self.tried) as f64, dt), per((routes - self.routes) as f64, dt))); (self.at, self.tried, self.routes) = (ms, tried, routes); }
        if over {
            let (p, r, k) = (c.place_us.load(Relaxed), c.route_us.load(Relaxed), c.check_us.load(Relaxed)); let all = (p + r + k).max(1) as f64; log.line(format!("done: {tried} layouts tried, {found} fitted, {:.2} s, {}", ms as f64 / 1000.0, if best.is_none() { "nothing fits" } else if proven { "nothing smaller fit" } else { "stopped" }));
            log.line(format!("average: {:.1} layouts/s, {:.0} belts routed/s", per(tried as f64, ms), per(routes as f64, ms))); log.line(format!("time spent: placing parts {:.0}%, routing belts {:.0}%, checking rules {:.0}%", p as f64 / all * 100.0, r as f64 / all * 100.0, k as f64 / all * 100.0));
        }
    }
}

pub struct Score { pub name: &'static str, pub threads: usize, pub secs: f64, pub tries: u32, pub fitted: u32, pub routes: u64 }
pub fn bench(threads: usize, mut each: impl FnMut(&Score)) {
    for (name, ins, outs, tries, b) in [("1 to 9", 1, 9, 400u32, (5, 5, 3)), ("4 to 4", 4, 4, 400, (4, 5, 3)), ("8 to 8", 8, 8, 60, (7, 8, 5))] {
        let g = solve(&Input { ins, outs, ..Default::default() }).expect("known case"); let net = Net::new(&g);
        for th in if threads > 1 { vec![1, threads] } else { vec![1] } {
            let (next, fitted) = (AtomicU32::new(0), AtomicU32::new(0)); let ctl = Control::new(); let t = Instant::now();
            std::thread::scope(|s| for _ in 0..th { s.spawn(|| { let mut sc = Scratch::default(); loop { let i = next.fetch_add(1, Relaxed); if i >= tries { return; } if attempt(&g, &net, b, true, false, i.wrapping_mul(7919) + 1, None, false, &ctl, &mut sc).is_some() { fitted.fetch_add(1, Relaxed); } } }); });
            each(&Score { name, threads: th, secs: t.elapsed().max(Duration::from_micros(1)).as_secs_f64(), tries, fitted: fitted.load(Relaxed), routes: ctl.routes.load(Relaxed) });
        }
    }
}
#[cfg(test)]
mod tests {
    #[test] fn dates() { assert_eq!(super::date(0), "1970-01-01 00:00"); assert_eq!(super::date(951_827_640), "2000-02-29 12:34"); }
    #[test] fn knows_the_cpu() { assert!(!super::cpu().is_empty()); }
}
