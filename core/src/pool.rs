use crate::layout::{Boxed, Control, DESIGNERS, Design, Net, Options, Scratch, attempt, plan_tries};
use crate::solver::Input;
use crate::{Graph, Kind, Rng};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};

static CHOSEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn use_threads(n: usize) { CHOSEN.store(n.min(1024), Relaxed); }
pub fn chosen() -> bool { CHOSEN.load(Relaxed) > 0 }
pub fn all_threads() -> usize { std::thread::available_parallelism().map_or(4, |n| n.get()) }
pub fn parse_threads(v: &str) -> Result<usize, String> { if v.eq_ignore_ascii_case("auto") { return Ok(0); } v.parse().ok().filter(|n| (1..=1024).contains(n)).ok_or(format!("--threads: \"{v}\" must be auto or 1 to 1024.")) }
pub fn threads() -> usize { if cfg!(target_family = "wasm") { return 1; } let n = CHOSEN.load(Relaxed); if n > 0 { return n; } if let Some(n) = std::env::var("BALANCER_THREADS").ok().and_then(|v| v.parse().ok()) { return std::cmp::max(n, 1); } std::thread::available_parallelism().map_or(4, |n| n.get()) }

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum State { Open, Fits, Out }
#[derive(Clone, Debug)]
pub struct Floor { pub w: i32, pub h: i32, pub cost: f64, pub tries: u32, pub state: State, boxes: Vec<Boxed> }
impl Floor {
    pub fn seen(w: i32, h: i32, tries: u32, state: State) -> Floor { Floor { w, h, cost: 0.0, tries, state, boxes: vec![] } } }
#[derive(Clone, Copy, Debug)]
pub struct Limits { pub tries: Option<u32>, pub patience: u32, pub idle: u64, pub most: u64, pub budget: u64, pub threads: usize, pub seed: u32 }
impl Default for Limits { fn default() -> Self { Limits { tries: None, patience: 100000, idle: 10000, most: 60000, budget: 45000, threads: threads(), seed: 1 } } }

pub const ENDLESS: u32 = u32::MAX;
impl Limits {
    pub fn sensible(tries: Option<u32>, belts: usize, seed: u32) -> Limits { let l = match tries { Some(n) => Limits::only_tries(n), None if belts > 80 => Limits { idle: 20000, budget: 120000, ..Default::default() }, None => Limits::default() }; Limits { seed, ..l } }
    pub fn only_tries(n: u32) -> Limits { Limits { tries: Some(n.max(1)), patience: u32::MAX, idle: u64::MAX / 4, most: u64::MAX / 4, budget: u64::MAX / 4, ..Default::default() } }
}

#[derive(Default)]
pub struct Board { pub floors: Vec<Floor>, pub best: Option<Arc<Design>>, grid: Option<Arc<Design>>, pub tried: u32, pub found: u32, pub proven: bool, pub done: bool, pub ms: u64, pub first_ms: Option<u64>, since: u32, last: u64, rung: u32, begun: u32 }
pub struct Search { pub ctl: Control, pub board: Mutex<Board> }

impl Search {
    pub fn new(start: Option<Arc<Design>>) -> Self {
        let ctl = Control::new(); let grid = start.clone().filter(|d| d.net.is_none()); if let Some(d) = &grid { ctl.best.store(d.size.grid().to_bits(), Relaxed); }
        Search { ctl, board: Mutex::new(Board { grid, best: start, ..Default::default() }) }
    }
    pub fn stop(&self) { self.ctl.stop.store(true, Relaxed); }

    fn input(g: &Graph, o: &Options) -> Option<Input> { let count = |k: Kind| g.nodes.iter().filter(|n| n.kind == k).count(); Some(Input { ins: count(Kind::In), outs: count(Kind::Out), max_tier: g.edges.first()?.tier as usize, split2: o.split2, split3: o.split3, merge3: o.merge3 }) }
    pub fn run(&self, g: &Graph, o: &Options, lim: &Limits) -> Option<Arc<Design>> {
        let net = Net::new(g); let nets = net.nets();
        {
            let mut b = self.board.lock().unwrap(); let mut floors: Vec<Floor> = vec![];
            for t in plan_tries(g, o) { let cost = t.rank - 0.2 * t.l as f64; match floors.iter_mut().find(|f| f.w == t.w && f.h == t.h) { Some(f) => { f.boxes.push(t); f.cost = f.cost.min(cost); } None => floors.push(Floor { w: t.w, h: t.h, cost, tries: 0, state: State::Open, boxes: vec![t] }) } }
            floors.sort_by(|a, b| a.cost.total_cmp(&b.cost)); b.floors = floors;
            self.ctl.end.store(self.ctl.ms() + if b.best.is_some() { lim.most } else { lim.budget }, Relaxed);
        }
        let start = self.ctl.ms();
        let old = self.board.lock().unwrap().best.clone(); if let Some(d) = old { let n = crate::edit::tidy(&d); let mut b = self.board.lock().unwrap(); if crate::edit::better(&n, &d) { b.best = Some(Arc::new(n)); b.last = self.ctl.ms(); } }
        if let Some(i) = Self::input(g, o) && let Some(d) = crate::tower::build(&i, o, usize::MAX) { let mut b = self.board.lock().unwrap(); if b.best.as_ref().is_none_or(|x| d.size.cost() < x.size.cost() - 0.01) { b.first_ms.get_or_insert(self.ctl.ms()); b.best = Some(d); b.last = self.ctl.ms(); } }
        let hopeless = lim.tries.is_none() && nets > if self.board.lock().unwrap().best.is_some() { 250 } else { 600 };
        std::thread::scope(|s| for id in 0..if hopeless { 0 } else { lim.threads.max(1) } { let net = &net; s.spawn(move || {
            self.worker(g, net, nets, o, lim, start, Rng::new(lim.seed.wrapping_mul(9176).wrapping_add(id as u32 * 7919 + 3)));
        }); });
        let mut b = self.board.lock().unwrap(); b.done = true; b.ms = self.ctl.ms(); b.best.clone()
    }

    fn worker(&self, g: &Graph, net: &Net, nets: usize, o: &Options, lim: &Limits, start: u64, mut r: Rng) {
        let began = web_time::Instant::now(); let mut tidying = std::time::Duration::ZERO; let mut scratch = Scratch::default(); let enough = if nets <= 16 { 1000 } else if nets <= 50 { 800 } else { 400 };
        let areas: &[f64] = if nets > 80 { &[2.0, 3.0, 1.6, 4.5] } else { &[1.6, 1.2, 2.4, 0.9, 4.0] };
        loop {
            let (at, b, from, lifts, race) = {
                let mut bd = self.board.lock().unwrap(); if self.ctl.stop.load(Relaxed) || self.ctl.ms() > self.ctl.end.load(Relaxed) { return; }
                if let Some(n) = lim.tries { if n != ENDLESS && bd.begun >= n { return; } bd.begun = bd.begun.saturating_add(1); if let Some(c) = bd.grid.as_ref().map(|b| b.size.grid()) && !bd.floors.iter().any(|f| f.state == State::Open && f.cost < c - 0.01) { for f in &mut bd.floors { if f.state == State::Out && f.cost < c - 0.01 { f.state = State::Open; f.tries = 0; } } } }
                let mut race = true; let at = match bd.grid.clone() {
                    None => { let want = nets as f64 * areas[bd.rung as usize % areas.len()] * (1.0 + (bd.rung as f64 / 400.0).min(1.5)); bd.rung += 1; if bd.floors.is_empty() { return; }
                        draw(&bd.floors, |x| (-12.0 * ((x.w * x.h) as f64 / want).ln().abs()).exp() / (1 + (x.w - x.h).abs()) as f64 * if x.cost < 1e6 { 1.0 } else { 0.4 }, &mut r) }
                    Some(best) => { let c = best.size.grid(); let open: Vec<usize> = (0..bd.floors.len()).filter(|&i| bd.floors[i].state == State::Open && bd.floors[i].cost < c - 0.01).collect(); bd.proven = open.is_empty();
                        if open.is_empty() || r.f() < 0.4 { race = false; let area = (best.size.w * best.size.h) as f64; draw(&bd.floors, |x| { let k = (x.w * x.h) as f64 / area; if x.state == State::Out || !(0.7..=1.8).contains(&k) { 1e-9 } else { 1.0 / k } }, &mut r) } else {
                        let p = if nets > 16 { 3.0 } else { 1.7 }; open[((open.len() as f64 * (1.0 - r.f().powf(p) * 0.999)) as usize).min(open.len() - 1)] } }
                };
                let lifts = o.lifts && bd.best.as_ref().is_none_or(|b| b.size.name.is_none()) && (!o.ramps || (self.ctl.ms() - start) as f64 > lim.budget.min(45000) as f64 * 0.4);
                let from = if r.f() < if race { 0.8 } else { 0.4 } { if r.f() < 0.5 { bd.best.clone().filter(|b| b.net.is_none()).or(bd.grid.clone()) } else { bd.grid.clone() } } else { None }; let f = &mut bd.floors[at]; if race { f.tries += 1; }
                let k = draw(&f.boxes, |b| (-(b.ease / 3.0).ln().abs()).exp(), &mut r); (at, f.boxes[k], from, lifts, race)
            };
            let got = attempt(g, net, (b.w, b.h, b.l), o.ramps, lifts, r.u32(), from.as_ref().map(|d| &d.spots), race, &self.ctl, &mut scratch);
            let t = web_time::Instant::now(); let got = got.filter(|d| match crate::check::rules(d) { Ok(()) => true, Err(e) => { debug_assert!(false, "layout broke a rule: {e}"); BROKEN.fetch_add(1, Relaxed); false } }); self.ctl.check_us.fetch_add(t.elapsed().as_micros() as u64, Relaxed);
            let neat = got.as_ref().filter(|d| { let b = self.board.lock().unwrap(); b.best.as_ref().is_none_or(|b| d.size.cost() < b.size.cost() * if tidying * 4 < began.elapsed() { 1.1 } else { 1.0 } - 0.01) }).map(|d| { let t = web_time::Instant::now(); let n = crate::edit::tidy(d); tidying += t.elapsed(); n });
            let mut bd = self.board.lock().unwrap(); bd.tried = bd.tried.saturating_add(1); bd.ms = self.ctl.ms();
            if let Some(d) = got {
                bd.floors[at].state = State::Fits; bd.found += 1; if let Some(f) = bd.floors.iter_mut().find(|f| f.w == d.size.w && f.h == d.size.h) { f.state = State::Fits; }
                let d = Arc::new(d); let grid = d.size.grid();
                if bd.grid.as_ref().is_none_or(|b| grid < b.size.grid() - 0.01) { bd.grid = Some(d.clone()); self.ctl.best.store(grid.to_bits(), Relaxed); if bd.best.is_some() { bd.since = 0; bd.last = self.ctl.ms(); } }
                let d = neat.map_or(d, Arc::new); let c = d.size.cost();
                if o.designer.is_none_or(|i| d.size.wide.max(d.size.deep) <= DESIGNERS[i].m) && bd.best.as_ref().is_none_or(|b| c < b.size.cost() - 0.01) {
                    if bd.first_ms.is_none() { bd.first_ms = Some(self.ctl.ms()); if bd.best.is_none() && lim.tries.is_none() { self.ctl.end.store(self.ctl.ms() + lim.most, Relaxed); } }
                    bd.best = Some(d); bd.since = 0; bd.last = self.ctl.ms();
                }
            } else if race && bd.grid.is_some() && bd.floors[at].state == State::Open && bd.floors[at].tries >= enough {
                let (w, h) = (bd.floors[at].w, bd.floors[at].h); for f in &mut bd.floors { if f.state == State::Open && f.w <= w && f.h <= h { f.state = State::Out; } }
            }
            if bd.best.is_some() { bd.since += 1; if bd.since > lim.patience || self.ctl.ms() - bd.last.max(start) > if lim.tries.is_none() { lim.idle.min(2500 + 2 * bd.last.saturating_sub(start)) } else { lim.idle } { self.stop(); return; } }
        }
    }
}
pub static BROKEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn draw<T>(items: &[T], weigh: impl Fn(&T) -> f64, r: &mut Rng) -> usize {
    let w: Vec<f64> = items.iter().map(weigh).collect(); let mut x = r.f() * w.iter().sum::<f64>();
    for (i, v) in w.iter().enumerate() { x -= v; if x <= 0.0 { return i; } } w.len() - 1
}
pub fn layout_error(o: &Options) -> &'static str {
    if o.designer.is_none() { "Couldn't find a layout. Allow more tries, more height, or both ramps and lifts." } else { "Couldn't fit this in the chosen designer. Try a bigger one, more height or more tries." }
}
