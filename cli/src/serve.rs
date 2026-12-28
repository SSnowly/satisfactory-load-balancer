use balancer_core::{Graph, edit::Mover, fmt, layout::Design, log::Log, pool::*, project::{Project, Request}, solver::solve, wire::*};
use serde::Serialize;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed}};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg(page)]
const PAGE: &[(&str, &str, &[u8])] = &[("/", "text/html; charset=utf-8", include_bytes!(concat!(env!("OUT_DIR"), "/index.html.gz"))), ("/app.js", "text/javascript", include_bytes!(concat!(env!("OUT_DIR"), "/app.js.gz"))), ("/app.wasm", "application/wasm", include_bytes!(concat!(env!("OUT_DIR"), "/app.wasm.gz"))), ("/icon.ico", "image/x-icon", include_bytes!(concat!(env!("OUT_DIR"), "/icon.ico.gz")))];
#[cfg(not(page))]
const PAGE: &[(&str, &str, &[u8])] = &[];

const LINES: usize = 128; const SEARCHES: usize = 8; const BIGGEST: usize = 64 << 20;
type Held = Mutex<Vec<(u64, Arc<Mover>)>>;
pub struct Server { log: Log, lines: AtomicUsize, next: AtomicU64, jobs: Mutex<Vec<Arc<Job>>>, held: Held, keys: RandomState }
struct Taken<'a>(&'a AtomicUsize);
impl Drop for Taken<'_> { fn drop(&mut self) { self.0.fetch_sub(1, Relaxed); } }
fn take(n: &AtomicUsize, most: usize) -> Option<Taken<'_>> { let t = (n.fetch_add(1, Relaxed), Taken(n)); (t.0 < most).then_some(t.1) }

pub fn open(host: IpAddr, port: u16, s: Arc<Server>) -> Result<JoinHandle<()>, String> {
    if PAGE.is_empty() { return Err("This balancer was built without the web page. Build the page first (cargo run --release -p page), then the balancer again.".into()); }
    let l = TcpListener::bind((host, port)).map_err(|e| format!("Couldn't use port {port}: {e}"))?; let at = l.local_addr().map_err(|e| e.to_string())?;
    eprintln!("Load balancer: http://{}:{}\nStop it with Ctrl-C.", if host.is_loopback() || host.is_unspecified() { "localhost".into() } else if host.is_ipv6() { format!("[{host}]") } else { host.to_string() }, at.port());
    if !host.is_loopback() { eprintln!("Anyone who can reach this PC on that port can use it, and its processor."); }
    if host == IpAddr::from([127, 0, 0, 1]) && let Ok(l) = TcpListener::bind(("::1", at.port())) { let s = s.clone(); std::thread::spawn(move || serve(l, s)); }
    Ok(std::thread::spawn(move || serve(l, s)))
}
impl Server { pub fn new(log: Log) -> Arc<Server> { Arc::new(Server { log, lines: AtomicUsize::new(0), next: AtomicU64::new(0), jobs: Mutex::default(), held: Held::default(), keys: RandomState::new() }) } }
fn serve(l: TcpListener, s: Arc<Server>) {
    for c in l.incoming() {
        let Ok(c) = c else { std::thread::sleep(Duration::from_millis(50)); continue }; let s = s.clone();
        let _ = std::thread::Builder::new().spawn(move || { let Some(_line) = take(&s.lines, LINES) else { return }; let _ = c.set_nodelay(true); let _ = c.set_read_timeout(Some(Duration::from_secs(15))); let _ = c.set_write_timeout(Some(Duration::from_secs(15))); let _ = answer(&s, c); });
    }
}
struct Asked { post: bool, path: String, ours: bool, body: Vec<u8> }
fn read(c: &TcpStream) -> Result<Asked, (&'static str, &'static str)> {
    let bad = ("400 Bad Request", "That isn't a request this program knows."); let mut r = BufReader::new(c); let mut head = (&mut r).take(16 << 10); let mut line = String::new(); let mut next = |line: &mut String| { line.clear(); match head.read_line(line) { Ok(n) if n > 0 && line.ends_with('\n') => Ok(()), _ => Err(bad) } };
    next(&mut line)?; let mut w = line.split(' '); let (Some(how), Some(path)) = (w.next(), w.next()) else { return Err(bad) }; let post = match how { "GET" => false, "POST" => true, _ => return Err(("405 Method Not Allowed", "Only GET and POST.")) }; let path = path.split('?').next().unwrap_or("").to_string(); let (mut ours, mut long) = (false, 0usize);
    loop { next(&mut line)?; let l = line.trim_end(); if l.is_empty() { break; } let Some((k, v)) = l.split_once(':') else { return Err(bad) }; let v = v.trim(); if k.eq_ignore_ascii_case(HEADER) { ours = v == "1"; } else if k.eq_ignore_ascii_case("content-length") { long = v.parse().map_err(|_| bad)?; } else if k.eq_ignore_ascii_case("transfer-encoding") { return Err(("411 Length Required", "Send the length.")); } }
    if long > BIGGEST { return Err(("413 Content Too Large", "This design is too big to send.")); } if long > 0 && !ours { return Err(("403 Forbidden", "Only the page itself can do that.")); } let mut body = vec![]; r.take(long as u64).read_to_end(&mut body).map_err(|_| bad)?; if body.len() < long { return Err(bad); } Ok(Asked { post, path, ours, body })
}
const SAFE: &str = "Connection: close\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-cache\r\n";
fn send(mut c: &TcpStream, state: &str, kind: &str, more: &str, body: &[u8]) -> std::io::Result<()> { c.write_all(format!("HTTP/1.1 {state}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{SAFE}{more}\r\n", body.len()).as_bytes())?; c.write_all(body)?; c.flush() }
fn say(c: &TcpStream, state: &str, text: &str) -> std::io::Result<()> { send(c, state, "text/plain; charset=utf-8", "", text.as_bytes()) }
fn json(c: &TcpStream, v: &impl Serialize) -> std::io::Result<()> { send(c, "200 OK", "application/json", "", &serde_json::to_vec(v)?) }

fn answer(s: &Arc<Server>, c: TcpStream) -> std::io::Result<()> {
    let a = match read(&c) { Ok(a) => a, Err((state, text)) => return say(&c, state, text) };
    if !a.post && let Some(p) = PAGE.iter().find(|p| p.0 == a.path) { return send(&c, "200 OK", p.1, "Content-Encoding: gzip\r\n", p.2); }
    if !a.path.starts_with("/api/") { return say(&c, "404 Not Found", "There is nothing here."); } if !a.ours { return say(&c, "403 Forbidden", "Only the page itself can do that."); }
    match (a.post, a.path.as_str()) {
        (false, "/api/about") => json(&c, &About { threads: threads() }),
        (true, "/api/search") => {
            let w: Wanted = match serde_json::from_slice(&a.body) { Ok(w) => w, Err(e) => return say(&c, "400 Bad Request", &format!("That search makes no sense: {e}")) }; if let Err(e) = w.request.check() { return say(&c, "400 Bad Request", &e); }
            if s.jobs().iter().filter(|j| !j.over()).count() >= SEARCHES { return say(&c, "503 Service Unavailable", "The balancer program is busy with other searches. Try again in a moment."); }
            match begin(s, w) { Ok((j, from)) => watch(&c, &j, from), Err(e) => say(&c, "400 Bad Request", &e) }
        }
        (false, "/api/watch") => { let j = s.jobs().iter().find(|j| !matches!(j.graph.get(), Some(Err(_)))).cloned(); match j { Some(j) => watch(&c, &j, None), None => say(&c, "404 Not Found", "Nothing yet.") } }
        (true, "/api/stop") => { if let Ok(w) = serde_json::from_slice::<Stop>(&a.body) && let Some(j) = s.jobs().iter().find(|j| j.id == w.job) && !(w.left && j.kept) { j.search.stop(); } json(&c, &true) }
        (true, "/api/move") => match catch_unwind(AssertUnwindSafe(|| drag(s, &a.body))) { Ok(Ok(m)) => json(&c, &m), Ok(Err(e)) => say(&c, "400 Bad Request", &e), Err(_) => say(&c, "500 Internal Server Error", "That move went wrong.") },
        _ => say(&c, "404 Not Found", "There is nothing here."),
    }
}

struct Lines<'a>(&'a TcpStream);
impl Lines<'_> {
    fn start(mut c: &TcpStream) -> std::io::Result<Lines<'_>> { c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\n{SAFE}\r\n").as_bytes())?; Ok(Lines(c)) }
    fn put(&mut self, mut b: Vec<u8>) -> std::io::Result<()> { b.push(b'\n'); let mut all = format!("{:x}\r\n", b.len()).into_bytes(); all.extend(b); all.extend(b"\r\n"); self.0.write_all(&all) }
    fn news(&mut self, n: &News) -> std::io::Result<()> { self.put(serde_json::to_vec(n)?) }
    fn end(mut self, n: &News) -> std::io::Result<()> { self.news(n)?; self.0.write_all(b"0\r\n\r\n") }
}
pub struct Job { id: u64, request: Request, graph: OnceLock<Result<Arc<Graph>, String>>, search: Arc<Search>, over: AtomicBool, kept: bool }
impl Server {
    pub fn add(&self, request: Request, graph: Arc<Graph>, search: Arc<Search>) -> Arc<Job> { let j = self.job(request, search, true); let _ = j.graph.set(Ok(graph)); j }
    fn job(&self, request: Request, search: Arc<Search>, kept: bool) -> Arc<Job> {
        let j = Arc::new(Job { id: self.next.fetch_add(1, Relaxed) + 1, request, graph: OnceLock::new(), search, over: AtomicBool::new(false), kept }); let mut l = self.jobs(); l.insert(0, j.clone());
        let mut old = 0; l.retain(|j| { if j.over() { old += 1; } !j.over() || old <= 4 }); j
    }
    fn jobs(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Job>>> { self.jobs.lock().unwrap_or_else(|e| e.into_inner()) }
}
impl Job { pub fn done(&self) { self.over.store(true, Relaxed); } fn over(&self) -> bool { self.over.load(Relaxed) } }
fn begin(srv: &Arc<Server>, w: Wanted) -> Result<(Arc<Job>, Option<Arc<Design>>), String> {
    let old = match w.project { Some(p) => { let p = serde_json::to_vec(&p).map_err(|e| e.to_string()).and_then(|b| Project::parse(&b))?; if p.request != w.request { return Err("The design is for other belts.".into()); } Some((Arc::new(p.graph), Arc::new(p.design))) } None => None };
    let from = old.as_ref().map(|o| o.1.clone()); let j = srv.job(w.request, Arc::new(Search::new(from.clone())), false); let (srv, job) = (srv.clone(), j.clone());
    std::thread::spawn(move || {
        let wrong = || "Working out the network went wrong.".to_string(); let (inp, o, t) = (job.request.input(), job.request.options(), Instant::now());
        let g = job.graph.get_or_init(|| match old { Some(o) => Ok(o.0), None => catch_unwind(|| solve(&inp).map(Arc::new)).unwrap_or_else(|_| Err(wrong())) });
        if let Ok(g) = g && !job.search.ctl.stop.load(Relaxed) { let lim = Limits { threads: if w.threads == 0 { threads() } else { w.threads.min(threads()) }, ..Limits::sensible(w.tries.map(|t| t.max(1)), g.edges.len(), w.seed) }; let _ = catch_unwind(AssertUnwindSafe(|| job.search.run(g, &o, &lim))); }
        job.done(); if srv.log.on() { let b = job.search.board.lock().unwrap_or_else(|e| e.into_inner()); srv.log.line(format!("web: {} to {}, {} tries in {:.1} s, {}", job.request.in_n, job.request.out_n, b.tried, t.elapsed().as_secs_f64(), b.best.as_ref().map_or("nothing found".into(), |d| format!("{} x {} m", fmt(d.size.wide), fmt(d.size.deep))))); }
    });
    Ok((j, from))
}
fn watch(c: &TcpStream, j: &Job, mut told: Option<Arc<Design>>) -> std::io::Result<()> {
    let mut out = Lines::start(c)?; out.news(&News { job: j.id, request: Some(j.request.clone()), ..Default::default() })?;
    let g = loop { if let Some(g) = j.graph.get() { break g; } std::thread::sleep(Duration::from_millis(20)); out.put(vec![])?; };
    let g = match g { Ok(g) => g, Err(e) => return out.end(&News { error: Some(e.clone()), done: true, ..Default::default() }) }; out.news(&News { graph: Some((**g).clone()), ..Default::default() })?; let mut tried = u32::MAX;
    loop {
        let over = j.over(); let (mut n, new) = { let b = j.search.board.lock().unwrap_or_else(|e| e.into_inner()); let new = b.best.clone().filter(|d| !told.as_ref().is_some_and(|t| Arc::ptr_eq(t, d))); (News { tried: b.tried, proven: b.proven, floors: if b.tried != tried || over { b.floors.iter().map(|f| (f.w, f.h, f.state, f.tries)).collect() } else { vec![] }, done: over, ..Default::default() }, new) }; tried = n.tried;
        if let Some(d) = new { n.net = d.net.as_deref().cloned(); n.best = Some((*d).clone()); told = Some(d); } if over { return out.end(&n); } out.news(&n)?;
        let wait = Instant::now(); while !j.over() && wait.elapsed() < Duration::from_millis(80) { std::thread::sleep(Duration::from_millis(5)); }
    }
}
fn drag(s: &Server, body: &[u8]) -> Result<Moved, String> {
    let cut = body.iter().position(|b| *b == b'\n').ok_or("No design.")?; let d: Drag = serde_json::from_slice(&body[..cut]).map_err(|e| e.to_string())?; if d.turn > 3 || d.by.iter().any(|v| !v.is_finite() || v.abs() > 20000.0) { return Err("That is too far.".into()); }
    let mut h = s.keys.build_hasher(); h.write(&body[cut..]); for n in &d.nodes { h.write_usize(*n); } let key = h.finish(); let held = || s.held.lock().unwrap_or_else(|e| e.into_inner());
    let old = held().iter().find(|m| m.0 == key).map(|m| m.1.clone()); let m = match old { Some(m) => m, None => { let p = Project::parse_draft(&body[cut + 1..])?; if d.nodes.is_empty() || d.nodes.iter().any(|n| *n >= p.design.nodes.len()) { return Err("There is no such part.".into()); } let m = Arc::new(Mover::new(&p.design, &d.nodes)); let mut l = held(); l.insert(0, (key, m.clone())); l.truncate(8); m } };
    let (design, why) = match m.place(d.by, d.turn, Duration::from_millis(if d.long { 1500 } else { 200 })) { Ok((d, _)) => (d, String::new()), Err(e) => e }; Ok(Moved { design, why })
}

#[cfg(test)]
mod tests {
    use super::*;
    use balancer_core::project::Request;
    fn open() -> (Arc<Server>, u16) { let l = TcpListener::bind("127.0.0.1:0").unwrap(); let p = l.local_addr().unwrap().port(); let s = Server::new(Log::none()); let t = s.clone(); std::thread::spawn(move || serve(l, t)); (s, p) }
    fn ask(port: u16, how: &str, more: &str, body: &[u8]) -> TcpStream { let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap(); c.set_read_timeout(Some(Duration::from_secs(20))).unwrap(); c.write_all(format!("{how} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n{more}\r\n", body.len()).as_bytes()).unwrap(); c.write_all(body).unwrap(); c }
    fn all(mut c: TcpStream) -> (String, Vec<u8>) { let mut v = vec![]; let _ = c.read_to_end(&mut v); let i = v.windows(4).position(|w| w == b"\r\n\r\n").unwrap(); (String::from_utf8(v[..i].to_vec()).unwrap(), v[i + 4..].to_vec()) }
    fn news(mut b: &[u8]) -> Vec<News> { let mut o = vec![]; loop { let i = b.iter().position(|c| *c == b'\r').unwrap(); let n = usize::from_str_radix(std::str::from_utf8(&b[..i]).unwrap(), 16).unwrap(); if n == 0 { return o; } let l = &b[i + 2..i + 2 + n]; if n > 1 { o.push(serde_json::from_slice(l).unwrap()); } b = &b[i + 4 + n..]; } }
    const OURS: &str = "X-Balancer: 1\r\n";
    fn wanted(tries: Option<u32>, project: Option<Project>) -> Vec<u8> { serde_json::to_vec(&Wanted { request: Request { in_n: 3, out_n: 4, ..Default::default() }, tries, seed: 1, threads: 2, project }).unwrap() }

    #[test]
    fn search_carry_on_and_move() {
        let (_, p) = open(); let (h, b) = all(ask(p, "POST /api/search", OURS, &wanted(Some(60), None))); assert!(h.starts_with("HTTP/1.1 200"), "{h}"); let n = news(&b);
        let g = n[1].graph.clone().unwrap(); assert!(n.last().unwrap().done && n.last().unwrap().error.is_none()); assert!(n.iter().any(|n| !n.floors.is_empty())); let last = n.iter().rev().find(|n| n.best.is_some()).unwrap(); let mut d = last.best.clone().unwrap(); d.net = last.net.clone().map(Arc::new);
        let made = Project::new(String::new(), Request { in_n: 3, out_n: 4, ..Default::default() }, g, d); let bytes = made.to_bytes(); let made = Project::parse(&bytes).unwrap();
        let n = news(&all(ask(p, "POST /api/search", OURS, &wanted(Some(30), Some(made.clone())))).1); assert_eq!(n[0].request.as_ref().unwrap().out_n, 4); assert!(n.last().unwrap().error.is_none()); for b in n.iter().filter_map(|n| n.best.as_ref()) { assert!(balancer_core::edit::better(b, &made.design)); }
        let k = made.design.nodes.iter().position(|n| !n.kind.is_pin()).unwrap(); let mut bad = made.clone(); bad.design.nodes[k].x += 700.0; assert!(all(ask(p, "POST /api/search", OURS, &wanted(Some(30), Some(bad)))).0.starts_with("HTTP/1.1 400"));
        let nodes = balancer_core::edit::stack(&made.design, k); let drag = |nodes: Vec<usize>| { let mut b = serde_json::to_vec(&Drag { nodes, by: [0.0, 0.0], turn: 0, long: false }).unwrap(); b.push(b'\n'); b.extend(&bytes); all(ask(p, "POST /api/move", OURS, &b)) };
        let (h, b) = drag(nodes); assert!(h.starts_with("HTTP/1.1 200"), "{h}"); let m: Moved = serde_json::from_slice(&b).unwrap(); assert_eq!(m.why, ""); assert_eq!(m.design.nodes.len(), made.design.nodes.len()); assert!(drag(vec![99999]).0.starts_with("HTTP/1.1 400"));
    }
    #[test]
    fn strangers_and_nonsense() {
        let (_, p) = open(); for (how, more, body, state) in [("GET /api/about", "", "", "403"), ("GET /api/about", OURS, "", "200"), ("POST /api/search", "", "{}", "403"), ("POST /api/search", OURS, "{}", "400"), ("POST /api/move", OURS, "x\ny", "400"), ("GET /../Cargo.toml", "", "", "404"), ("PUT /", "", "", "405"), ("NONSENSE /", "", "", "405"), ("GET", "Broken\r\n", "", "400")] { let h = all(ask(p, how, more, body.as_bytes())).0; assert!(h.starts_with(&format!("HTTP/1.1 {state}")), "{how}: {h}"); }
        let mut c = TcpStream::connect(("127.0.0.1", p)).unwrap(); c.write_all(format!("POST /api/move HTTP/1.1\r\n{OURS}Content-Length: 99999999999\r\n\r\n").as_bytes()).unwrap(); assert!(all(c).0.starts_with("HTTP/1.1 413"));
    }
    #[test]
    fn goes_on_without_a_page() {
        let (s, p) = open(); assert!(all(ask(p, "GET /api/watch", OURS, b"")).0.starts_with("HTTP/1.1 404")); let mut b = [0; 4000]; let mut c = ask(p, "POST /api/search", OURS, &wanted(Some(ENDLESS), None)); for _ in 0..3 { assert!(c.read(&mut b).unwrap() > 0); } drop(c);
        let tried = || s.jobs()[0].search.board.lock().unwrap().tried; std::thread::sleep(Duration::from_millis(300)); let was = tried(); let t = Instant::now(); while tried() < was + 20 { assert!(t.elapsed() < Duration::from_secs(20), "it stopped"); std::thread::sleep(Duration::from_millis(20)); } assert!(!s.jobs()[0].over());
        let c = ask(p, "GET /api/watch", OURS, b""); std::thread::sleep(Duration::from_millis(200)); let id = s.jobs()[0].id; all(ask(p, "POST /api/stop", OURS, &serde_json::to_vec(&Stop { job: id, left: true }).unwrap())); let n = news(&all(c).1); assert_eq!(n[0].job, id); assert!(n.iter().any(|n| n.best.is_some())); assert!(n.last().unwrap().done);
        let k = s.add(Request { in_n: 3, out_n: 4, ..Default::default() }, Arc::new(n[1].graph.clone().unwrap()), Arc::new(Search::new(None))); let stop = |left| { all(ask(p, "POST /api/stop", OURS, &serde_json::to_vec(&Stop { job: k.id, left }).unwrap())); k.search.ctl.stop.load(Relaxed) }; assert!(!stop(true)); assert!(stop(false));
    }
}
