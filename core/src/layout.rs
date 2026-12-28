use serde::{Deserialize, Serialize};
use crate::squeeze::{Frame, Side, Stop, What, Wire};
use crate::{Graph, Kind, Rng, Tag};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use web_time::Instant;

pub const CELL: f64 = 400.0;
pub const LAYER: f64 = 200.0;
const MAX_BELT: i32 = 5450;
const MIN_LIFT: i32 = 2;
type Move = (usize, [i32; 3], u8);
pub const DX: [i32; 4] = [1, 0, -1, 0];
pub const DY: [i32; 4] = [0, 1, 0, -1];

const CELLS: f64 = 30e6;

const ROWS: f64 = 0.85;

#[derive(Clone, Copy, Debug)]
pub struct Tune { pub far: f32, pub dz: f32, pub steps: f64, pub warm: f64, pub starve: f32, pub press: f32, pub greedy: f32, pub looks: usize, pub stall: f32, pub reroute: f64, pub heat: f32 }
pub fn tune_for(nets: usize) -> Tune {
    let large = nets > 80; Tune { far: 4.0, dz: 1.2, steps: if large { 1.0 } else { 0.1 }, warm: 0.0, starve: 25.0, press: 4.0, greedy: 1.25, looks: if large { 24 } else { 16 }, stall: if large { 40.0 } else { 12.0 }, reroute: 0.2, heat: if large { 0.6 } else { 1.0 } }
}

const fn outs(k: Kind) -> &'static [u8] { match k { Kind::In | Kind::Merge => &[0], Kind::Out => &[], _ => &[0, 1, 3] } }
const fn ins(k: Kind) -> &'static [u8] { match k { Kind::In => &[], Kind::Merge => &[2, 1, 3], _ => &[2] } }
const fn mask(v: &[u8]) -> u8 { let (mut m, mut i) = (0, 0); while i < v.len() { m |= 1 << v[i]; i += 1; } m }

pub struct Net {
    kind: Vec<Kind>, edges: Vec<(usize, usize)>, adj: Vec<Vec<usize>>, n_in: Vec<i32>, n_out: Vec<i32>, pin_in: Vec<bool>, pin_out: Vec<bool>,
    parts: Vec<usize>, depth: Vec<f32>, max_depth: f32, outs: Vec<&'static [u8]>, ins: Vec<&'static [u8]>, out_mask: Vec<u8>, in_mask: Vec<u8>,
}
impl Net {
    pub fn new(g: &Graph) -> Self {
        let n = g.nodes.len(); let kind: Vec<Kind> = g.nodes.iter().map(|n| n.kind).collect(); let edges: Vec<_> = g.edges.iter().map(|e| (e.from, e.to)).collect();
        let (mut adj, mut n_in, mut n_out, mut pin_in, mut pin_out) = (vec![vec![]; n], vec![0; n], vec![0; n], vec![false; n], vec![false; n]);
        for (i, &(a, b)) in edges.iter().enumerate() { adj[a].push(i); if a != b { adj[b].push(i); } n_out[a] += 1; n_in[b] += 1; if kind[a] == Kind::In { pin_in[b] = true; } if kind[b] == Kind::Out { pin_out[a] = true; } }
        let mut depth = vec![0f32; n];
        for _ in 0..n { let mut ch = false; for e in &g.edges { if !e.looped && depth[e.to] < depth[e.from] + 1.0 && depth[e.from] < n as f32 { depth[e.to] = depth[e.from] + 1.0; ch = true; } } if !ch { break; } }
        Net { parts: (0..n).filter(|&i| !kind[i].is_pin()).collect(), max_depth: depth.iter().copied().fold(1.0, f32::max), depth, outs: kind.iter().map(|&k| outs(k)).collect(), ins: kind.iter().map(|&k| ins(k)).collect(), out_mask: kind.iter().map(|&k| mask(outs(k))).collect(), in_mask: kind.iter().map(|&k| mask(ins(k))).collect(), kind, edges, adj, n_in, n_out, pin_in, pin_out }
    }
    pub fn nets(&self) -> usize { self.edges.len() }
}

pub struct Control { pub stop: AtomicBool, pub best: AtomicU64, pub end: AtomicU64, pub t0: Instant, pub routes: AtomicU64, pub place_us: AtomicU64, pub route_us: AtomicU64, pub check_us: AtomicU64 }
impl Control {
    pub fn new() -> Self { Control { stop: AtomicBool::new(false), best: AtomicU64::new(f64::INFINITY.to_bits()), end: AtomicU64::new(u64::MAX), t0: Instant::now(), routes: AtomicU64::new(0), place_us: AtomicU64::new(0), route_us: AtomicU64::new(0), check_us: AtomicU64::new(0) } }
    pub fn ms(&self) -> u64 { self.t0.elapsed().as_millis() as u64 }
    #[inline] fn dead(&self, cost: f64) -> bool { self.stop.load(Relaxed) || f64::from_bits(self.best.load(Relaxed)) <= cost + 0.01 || self.ms() > self.end.load(Relaxed) }
}
impl Default for Control { fn default() -> Self { Self::new() } }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Spots { pub x: Vec<i32>, pub y: Vec<i32>, pub z: Vec<i32>, pub r: Vec<u8>, pub w: i32, pub h: i32 }

struct Place<'a> { n: &'a Net, k: Tune, w: i32, h: i32, l: i32, g: i32, x: Vec<i32>, y: Vec<i32>, z: Vec<i32>, r: Vec<u8>, occ: Vec<i32>, seed: u32 }
enum Start<'a> { Fresh, Shrink(&'a Spots) }

impl<'a> Place<'a> {
    #[inline] fn cell(&self, x: i32, y: i32, z: i32) -> usize { ((z * self.h + y) * self.g + x) as usize }
    #[inline] fn at(&self, n: usize) -> usize { self.cell(self.x[n], self.y[n], self.z[n]) }
    #[inline] fn emits(&self, n: usize, side: u8) -> bool { self.n.out_mask[n] >> ((side + 8 - self.r[n]) & 3) & 1 != 0 }
    #[inline] fn accepts(&self, n: usize, side: u8) -> bool { self.n.in_mask[n] >> ((side + 8 - self.r[n]) & 3) & 1 != 0 }
    fn drop(&self, x: i32, y: i32) -> i32 { (0..self.l).find(|&z| self.occ[self.cell(x, y, z)] < 0).unwrap_or(self.l) }
    fn spot_of(&self, n: usize) -> Move { (n, [self.x[n], self.y[n], self.z[n]], self.r[n]) }
    fn set(&mut self, from: &[Move], to: &[Move]) {
        for m in from { let c = self.at(m.0); self.occ[c] = -1; }
        for &(n, [x, y, z], r) in to { (self.x[n], self.y[n], self.z[n], self.r[n]) = (x, y, z, r); let c = self.at(n); self.occ[c] = n as i32; }
    }
    fn moves(&self, n: usize, x: i32, y: i32, into: Option<i32>, r: u8) -> Option<Vec<Move>> {
        let (ox, oy, oz) = (self.x[n], self.y[n], self.z[n]); let top = self.drop(x, y);
        if let Some(z) = into && z < top { let o = self.occ[self.cell(x, y, z)] as usize; return (o != n).then(|| vec![(n, [x, y, z], r), (o, [ox, oy, oz], self.r[o])]); }
        let z = if (x, y) == (ox, oy) { top - 1 } else { top }; if z >= self.l { return None; }
        let mut v = vec![(n, [x, y, z], r)]; for q in oz + 1..self.l { let o = self.occ[self.cell(ox, oy, q)]; if o < 0 { break; } v.push((o as usize, [ox, oy, q - 1], self.r[o as usize])); } Some(v)
    }
    fn worth(&self, m: &[Move]) -> f32 { m.iter().map(|m| self.local(m.0)).sum() }

    fn edge_cost(&self, e: usize) -> f32 {
        let (a, b) = self.n.edges[e]; let (pin_a, pin_b) = (self.n.kind[a] == Kind::In, self.n.kind[b] == Kind::Out);
        if pin_a && pin_b { return 0.0; }
        #[inline] fn far(d: f32) -> f32 { d + 3.0 * (d - 9.0).max(0.0) }
        if pin_a { return far((self.x[b] - 1) as f32) + if self.accepts(b, 2) { 0.0 } else if self.accepts(b, 1) || self.accepts(b, 3) { 1.5 } else { 30.0 }; }
        if pin_b { return far((self.w - self.x[a]) as f32) + if self.emits(a, 0) { 0.0 } else if self.emits(a, 1) || self.emits(a, 3) { 1.5 } else { 30.0 }; }
        let (dx, dy, dz) = (self.x[b] - self.x[a], self.y[b] - self.y[a], (self.z[b] - self.z[a]).abs()); let h = dx.abs() + dy.abs();
        if h == 1 && dz == 0 { let d = if dx > 0 { 0 } else if dx < 0 { 2 } else if dy > 0 { 1 } else { 3 }; if self.emits(a, d) && self.accepts(b, d + 2) { return 0.0; } }
        let mut best = (30 + h) as f32;
        for &o in self.n.outs[a] { let d = (o + self.r[a]) as usize & 3; for &i in self.n.ins[b] {
            let s = (i + self.r[b]) as usize & 3; let (vx, vy) = (dx + DX[s] - DX[d], dy + DY[s] - DY[d]);
            let (f, l) = (vx * DX[d] + vy * DY[d], vx * -DY[d] + vy * DX[d]);
            let c = match (s + 6 - d) & 3 { 2 if l != 0 => (f.abs() + l.abs()) as f32 + 1.0, _ if f < 0 => continue, 0 => (f + l.abs() + (l != 0) as i32) as f32, 1 if l >= 0 => (f + l) as f32 + 0.5, 3 if l <= 0 => (f - l) as f32 + 0.5, _ => continue };
            best = best.min(c + 2.0 * ((dz + 1) as f32 - c).max(0.0));
        } }
        far(best) + 1.0 + self.k.dz * dz as f32
    }
    fn port_ok(&self, n: usize, side: u8) -> bool {
        let (x, y) = (self.x[n] + DX[side as usize], self.y[n] + DY[side as usize]);
        if y < 0 || y >= self.h || x < 0 || x >= self.g { return false; }
        if x == 0 { return self.n.pin_in[n] && self.accepts(n, side); }
        if x == self.g - 1 { return self.n.pin_out[n] && self.emits(n, side); }
        let o = self.occ[self.cell(x, y, self.z[n])]; if o < 0 { return true; } let o = o as usize;
        self.n.adj[n].iter().any(|&i| { let (a, b) = self.n.edges[i]; (a == n && b == o && self.accepts(o, side + 2)) || (b == n && a == o && self.emits(o, side + 2)) })
    }
    fn starved(&self, n: usize) -> f32 {
        let c = |v: &[u8]| v.iter().filter(|&&r| self.port_ok(n, (r + self.r[n]) & 3)).count() as i32;
        let (a, b) = (c(self.n.ins[n]), c(self.n.outs[n]));
        self.k.starve * ((self.n.n_in[n] - a).max(0) + (self.n.n_out[n] - b).max(0)) as f32
    }
    fn crowd(&self, n: usize) -> f32 {
        let (x, y, z) = (self.x[n], self.y[n], self.z[n]); let mut c = self.starved(n); let ok = |x: i32, y: i32| y >= 0 && y < self.h && x >= 0 && x < self.g;
        for d in 0..4 { let (a, b) = (x + DX[d], y + DY[d]); if ok(a, b) { let o = self.occ[self.cell(a, b, z)]; if o >= 0 { c += self.starved(o as usize); } } }
        for (dx, dy) in [(2, 0), (-2, 0), (0, 2), (0, -2), (1, 1), (1, -1), (-1, 1), (-1, -1)] { let (a, b) = (x + dx, y + dy); if ok(a, b) && self.occ[self.cell(a, b, z)] >= 0 { c += self.k.far; } }
        c
    }
    fn local(&self, n: usize) -> f32 { self.crowd(n) * 1.5 + self.n.adj[n].iter().map(|&i| self.edge_cost(i)).sum::<f32>() }

    fn rows(&mut self, r: &mut Rng) -> bool {
        let n = self.n; let mut order = n.parts.clone(); for i in (1..order.len()).rev() { order.swap(i, r.below(i + 1)); } order.sort_by(|&a, &b| n.depth[a].total_cmp(&n.depth[b]));
        let stages: Vec<&[usize]> = order.chunk_by(|&a, &b| n.depth[a] == n.depth[b]).collect(); let last = stages.len() as i32 - 1; if last < 0 || self.w <= last { return false; }
        for (k, s) in stages.iter().enumerate() {
            let x = 1 + if last == 0 { (self.w - 1) / 2 } else { (k as i32 * (self.w - 1) + last / 2) / last }; let stacks = (s.len() as i32 + self.l - 1) / self.l; if stacks > self.h { self.occ.fill(-1); return false; }
            for (j, &i) in s.iter().enumerate() { let y = ((2 * (j as i32 % stacks) + 1) * self.h) / (2 * stacks); (self.x[i], self.y[i], self.z[i], self.r[i]) = (x, y, j as i32 / stacks, 0); let c = self.at(i); self.occ[c] = i as i32; }
        }
        true
    }

    fn run(n: &'a Net, k: Tune, (w, h, l): (i32, i32, i32), seed: u32, start: Start<'a>, ctl: &Control, cost: f64) -> Option<Place<'a>> {
        let mut rand = Rng::new(seed); let g = w + 2; let nn = n.kind.len(); let empty = || vec![-1; (g * h * l) as usize];
        if n.parts.len() as f64 > (w * h * l) as f64 * 0.75 { return None; }
        let squash = if let Start::Shrink(s) = start { Some(s) } else { None };
        let mut rows = false; let (fresh, shrink) = (squash.is_none(), squash.is_some());
        let mut p = Place { n, k, w, h, l, g, x: vec![0; nn], y: vec![0; nn], z: vec![0; nn], r: vec![0; nn], occ: empty(), seed };
        if let Some(s) = squash {
            let mut order = n.parts.clone(); order.sort_by_key(|&i| s.z[i]);
            let mut cuts = |to: i32, was: i32| { let mut v: Vec<i32> = (0..was).collect(); while v.len() as i32 > to.max(1) { v.remove(rand.below(v.len())); } let gap = (to - was).max(0); let mut at = vec![0; was as usize]; for (k, a) in at.iter_mut().enumerate() { *a = v.iter().filter(|&&c| c < k as i32).count() as i32; }
                for _ in 0..gap { let c = rand.below(was as usize + 1); for a in at.iter_mut().skip(c) { *a += 1; } } at.iter().map(|a| (*a).min(to - 1)).collect::<Vec<_>>() };
            let (fx, fy) = (cuts(w, s.w), cuts(h, s.h));
            for i in order {
                let (x, y) = (1 + fx[(s.x[i] - 1) as usize], fy[s.y[i] as usize]); let (mut spot, mut near) = (None, f64::INFINITY);
                for a in 1..=w { for b in 0..h { { let z = p.drop(a, b); if z >= l { continue; } let d = ((a - x).abs() + (b - y).abs()) as f64 + 0.7 * (z - s.z[i]).abs() as f64 + rand.f() * 0.8; if d < near { near = d; spot = Some((a, b, z)); } } } }
                let (a, b, z) = spot?; (p.x[i], p.y[i], p.z[i], p.r[i]) = (a, b, z, s.r[i]); let c = p.at(i); p.occ[c] = i as i32;
            }
        } else if fresh && rand.f() < ROWS && p.rows(&mut rand) { rows = true; } else if fresh { for &i in &n.parts {
            let tx = 1 + ((w - 1) as f32 * n.depth[i] / n.max_depth).round() as i32; let mut t = 0;
            loop {
                let x = (tx + ((rand.f() - 0.5) * (t as f64 / 6.0)).round() as i32).clamp(1, w); let y = rand.below(h as usize) as i32; let z = p.drop(x, y); t += 1;
                if z < l { (p.x[i], p.y[i], p.z[i]) = (x, y, z); let c = p.at(i); p.occ[c] = i as i32; break; }
                if t >= 5000 { return None; }
            }
        } }
        if n.parts.is_empty() { return Some(p); }
        let steps = ((6000 + n.parts.len() * 2200).min(150000.max(n.parts.len() * 400)) as f64 * k.steps * if fresh { 1.0 } else { k.warm }) as usize; if steps < 64 { return Some(p); }
        let t0 = if shrink { 0.5 + 2.0 * rand.f() } else if fresh { 6.0 } else { 1.2 }; let cool = 0.02f64.powf(64.0 / steps as f64); let mut t = t0;
        for s in 0..steps {
            if s & 63 == 0 { if s > 0 { t *= cool; } if s & 2047 == 0 && ctl.dead(cost) { return None; } }
            let i = n.parts[rand.below(n.parts.len())]; let (_, [ox, oy, _], or) = p.spot_of(i);
            if rand.f() < 0.22 { let turn = rand.below(4) as u8; if turn == or { continue; } let c0 = p.local(i); p.r[i] = turn; let d = p.local(i) - c0; if d > 0.0 && rand.f() >= (-d as f64 / t).exp() { p.r[i] = or; } continue; }
            if rows {
                let o = n.parts[rand.below(n.parts.len())]; if o == i || n.depth[o] != n.depth[i] { continue; } let (a, b) = (p.spot_of(i), p.spot_of(o)); let from = [a, b]; let to = [(i, b.1, if rand.f() < 0.5 { b.2 } else { a.2 }), (o, a.1, if rand.f() < 0.5 { a.2 } else { b.2 })];
                let c0 = p.worth(&to); p.set(&from, &to); let d = p.worth(&to) - c0; if d > 0.0 && rand.f() >= (-d as f64 / t).exp() { p.set(&to, &from); } continue;
            }
            let span = 1 + ((1.0 - s as f64 / steps as f64) * w.max(h) as f64) as i32; let mut hop = |v: i32| v + rand.below((2 * span + 1) as usize) as i32 - span; let (x, y) = (hop(ox), hop(oy));
            if x < 1 || x > w || y < 0 || y >= h { continue; }
            let into = if rand.f() < 0.3 { Some(rand.below(l as usize) as i32) } else { None }; let Some(to) = p.moves(i, x, y, into, or) else { continue }; let from: Vec<Move> = to.iter().map(|m| p.spot_of(m.0)).collect();
            let c0 = p.worth(&to); p.set(&from, &to); let d = p.worth(&to) - c0;
            if d > 0.0 && rand.f() >= (-d as f64 / t).exp() { p.set(&to, &from); }
        }
        Some(p)
    }
}

#[derive(Clone, Copy, Debug)]
struct Piece { x: i32, y: i32, z: i32, h_in: u8, h_out: u8, dz: i32, lift: bool }
#[derive(Clone, Debug)]
struct Path { pieces: Vec<Piece>, cells: Vec<u32>, in_slot: i32, out_slot: i32, pa: usize, pb: usize, long: bool }

#[derive(Default)]
pub struct Scratch { routes: u64, st: Vec<St>, tick: u32, heap: Vec<u64> }
#[derive(Clone, Copy, Default)]
struct St { dist: f32, stamp: u32, prev: i32, mv: i32 }
impl Scratch {
    fn ready(&mut self, states: usize) { if self.st.len() < states { self.st.resize(states, St::default()); } }
    fn next(&mut self) { if self.tick > u32::MAX - 4 { self.st.fill(St::default()); self.tick = 0; } self.tick += 2; self.heap.clear(); }
    #[inline] fn push(&mut self, k: f32, v: u32) {
        let e = (k.to_bits() as u64) << 32 | v as u64; let mut i = self.heap.len(); self.heap.push(e);
        while i > 0 { let q = (i - 1) / 4; if self.heap[q] <= e { break; } self.heap[i] = self.heap[q]; i = q; }
        self.heap[i] = e;
    }
    #[inline] fn pop(&mut self) -> Option<u32> {
        let top = *self.heap.first()?; let e = self.heap.pop().unwrap(); let n = self.heap.len();
        if n > 0 { let mut i = 0; loop { let c = 4 * i + 1; if c >= n { break; } let (mut m, mut v) = (c, self.heap[c]); for j in c + 1..(c + 4).min(n) { if self.heap[j] < v { m = j; v = self.heap[j]; } } if v >= e { break; } self.heap[i] = v; i = m; } self.heap[i] = e; }
        Some(top as u32)
    }
}

struct Goal { lo: [i16; 2], hi: [i16; 2], target: i32, to_out: bool, tx: i32, ty: i32, tz: i32, port: [f32; 4], found: i32, best: f32, mine: f32 }
struct Router<'a, 'b> {
    p: Place<'a>, s: &'b mut Scratch, size: usize, layer: i32, occ: Vec<i16>, hist: Vec<f32>, p_occ: Vec<i16>, p_hist: Vec<f32>, nb: Vec<i32>, cx: Vec<i16>, cy: Vec<i16>,
    paths: Vec<Option<Path>>, way: Vec<f32>, pres: f32, jam: f32, wire: f32, rand: Rng, ramps: bool, lifts: bool,
}
enum Outcome<'a> { Done(Place<'a>, Vec<Path>), Failed, Dead }
const MISSING: f32 = 4.0;
const PORT: f32 = 1.5;
const LONG: f32 = 2.0;

impl<'a, 'b> Router<'a, 'b> {
    fn new(p: Place<'a>, s: &'b mut Scratch, ramps: bool, lifts: bool) -> Self {
        let (g, h, size) = (p.g, p.h, (p.g * p.h * p.l) as usize); s.ready(size * 64); let nn = p.n.kind.len(); let ne = p.n.edges.len();
        let (mut nb, mut cx, mut cy) = (vec![-1; size * 4], vec![0; size], vec![0; size]);
        for c in 0..size as i32 { let (x, y) = (c % g, c / g % h); cx[c as usize] = x as i16; cy[c as usize] = y as i16; for d in 0..4 { let (a, b) = (x + DX[d], y + DY[d]); if a >= 0 && a < g && b >= 0 && b < h { nb[c as usize * 4 + d] = c + DX[d] + DY[d] * g; } } }
        let rand = Rng::new(p.seed + 5);
        Router { layer: g * h, size, occ: vec![0; size], hist: vec![0.0; size], p_occ: vec![0; nn * 4], p_hist: vec![0.0; nn * 4], nb, cx, cy, paths: vec![None; ne], way: vec![1.0; ne], pres: 0.6, jam: 0.0, wire: 0.0, rand, ramps, lifts, p, s }
    }
    #[inline] fn price(&self, c: usize, mine: f32) -> f32 { (1.0 + self.hist[c] * mine) * (1.0 + self.pres * mine * self.occ[c] as f32) }
    #[inline] fn slot(&self, c: usize, mine: f32) -> f32 { self.price(c, mine) + 0.1 * (c as i32 / self.layer) as f32 }
    #[inline] fn port(&self, q: usize) -> f32 { (1.0 + self.p_hist[q]) * (1.0 + self.pres * 3.0 * self.p_occ[q] as f32) }
    #[inline(always)]
    fn relax(&mut self, g: &mut Goal, cell: i32, hd: u8, k: f32, from: i32, mv: i16, turns: u8, climb: u8) {
        let c = cell as usize; let col = self.cx[c] as i32; let last = self.p.g - 1;
        if cell == g.target || (g.to_out && hd == 0 && col == last) {
            let t = k + if g.to_out { self.slot(c, g.mine) } else { g.port[hd as usize] };
            if t < g.best { g.best = t; g.found = cell * 64 + hd as i32 * 16; let f = &mut self.s.st[g.found as usize]; f.prev = from; f.mv = mv as i32; }
            return;
        }
        if self.p.occ[c] >= 0 || col == 0 || col == last || self.cx[c] < g.lo[0] || self.cx[c] > g.hi[0] || self.cy[c] < g.lo[1] || self.cy[c] > g.hi[1] { return; }
        let h = if g.to_out { if match turns { 3 => hd != 0, 1 | 2 => hd == 2, _ => false } { return; } (last - 1 - col) as f32 } else {
            let (dx, dy, dz) = (g.tx - col, g.ty - self.cy[c] as i32, g.tz - cell / self.layer); let d = hd as usize; let far = dx.abs() + dy.abs();
            if from >= 0 || !self.lifts {
                if dz != 0 && (climb == 3 || (climb == 1 && dz < 0) || (climb == 2 && dz > 0) || !self.ramps || dz.abs() > far) { return; }
                let (f, l) = (dx * DX[d] + dy * DY[d], dx * -DY[d] + dy * DX[d]); let can = |t: usize| g.port[(d + t) & 3] < f32::INFINITY;
                let straight = f >= 1 && can(0); let (left, right) = (l > 0 && f >= 0 && can(1), l < 0 && f >= 0 && can(3));
                if !match turns { 3 => straight && l == 0, 1 | 2 => (straight && l == 0) || left || right, _ => straight || left || right || (l != 0 && can(2)) } { return; }
            }
            (far - 1).max(0) as f32 + 1.3 * dz.abs() as f32 };
        if k + h >= g.best { return; }
        let s = c * 64 + hd as usize * 16 + turns as usize * 4 + climb as usize;
        let tick = self.s.tick; let q = &mut self.s.st[s]; if q.stamp >= tick && q.dist <= k { return; }
        *q = St { dist: k, stamp: tick, prev: from, mv: mv as i32 };
        self.s.push(k + self.p.k.greedy * h, s as u32);
    }
    fn route_one(&mut self, i: usize) -> Option<Path> {
        self.s.routes += 1;
        let (a, b) = self.p.n.edges[i]; let (from_in, to_out) = (self.p.n.kind[a] == Kind::In, self.p.n.kind[b] == Kind::Out); let mine = self.way[i];
        let m = if self.rand.f() < 0.1 { 99 } else { 2 + self.rand.below(3) as i32 }; let (x0, x1) = (if from_in { 0 } else { self.p.x[a] }, if to_out { self.p.g - 1 } else { self.p.x[b] });
        let (y0, y1) = if from_in { (self.p.y[b], self.p.y[b]) } else if to_out { (self.p.y[a], self.p.y[a]) } else { (self.p.y[a], self.p.y[b]) }; let y = if from_in && to_out { [0, self.p.h] } else { [y0.min(y1) - m, y0.max(y1) + m] };
        let mut g = Goal { lo: [(x0.min(x1) - m) as i16, y[0] as i16], hi: [(x0.max(x1) + m) as i16, y[1] as i16], target: if to_out { -1 } else { self.p.at(b) as i32 }, to_out, tx: self.p.x[b], ty: self.p.y[b], tz: self.p.z[b], port: [f32::INFINITY; 4], found: -1, best: f32::INFINITY, mine };
        if !to_out { for &r in self.p.n.ins[b] { let side = (r + self.p.r[b]) as usize & 3; g.port[(side + 2) & 3] = self.port(b * 4 + side); } }
        let reach = |n: usize, side: usize, q: &Self| { let c = q.nb[q.p.at(n) * 4 + side]; c >= 0 && (q.p.occ[c as usize] < 0 || q.p.occ[c as usize] as usize == if n == a { b } else { a }) };
        if !to_out && !self.p.n.ins[b].iter().any(|&r| reach(b, (r + self.p.r[b]) as usize & 3, self)) { return None; }
        if !from_in && !self.p.n.outs[a].iter().any(|&r| reach(a, (r + self.p.r[a]) as usize & 3, self)) { return None; }
        self.s.next();
        if from_in { for c in (0..self.size as i32).step_by(self.p.g as usize) { let k = self.slot(c as usize, mine); self.relax(&mut g, c + 1, 0, k, -1000 - c, 0, 0, 0); } }
        else { let at = self.p.at(a); for &r in self.p.n.outs[a] { let d = (r + self.p.r[a]) & 3; let c = self.nb[at * 4 + d as usize]; if c >= 0 { let k = self.port(a * 4 + d as usize); self.relax(&mut g, c, d, k, -1 - d as i32, 0, 0, 0); } } }
        let l = self.p.l;
        while let Some(s) = self.s.pop() {
            let su = s as usize; let q = &mut self.s.st[su]; if q.stamp > self.s.tick { continue; } q.stamp = self.s.tick + 1; let q = *q;
            let (c, hd, turns, climb, k) = (su / 64, (s >> 4 & 3) as u8, (s >> 2 & 3) as u8, (s & 3) as u8, q.dist);
            if k >= g.best { break; }
            let s = s as i32; let here = k + self.price(c, mine); let flat = if climb > 0 { 3 } else { 0 };
            let f = self.nb[c * 4 + hd as usize]; if f >= 0 { self.relax(&mut g, f, hd, here, s, 1, turns, flat); }
            if turns != 3 { for t in [1u8, 3] {
                let side = if t == 1 { 1 } else { 2 };
                let d = (hd + t) & 3; let nc = self.nb[c * 4 + d as usize]; if nc >= 0 { self.relax(&mut g, nc, d, here + 0.4, s, 1, if turns > 0 { 3 } else { side }, flat); }
            } }
            let lz = c as i32 / self.layer;
            if self.ramps { for (up, way) in [(1, 1u8), (-1, 2)] {
                if (climb > 0 && climb != way) || lz + up < 0 || lz + up >= l { continue; }
                let c2 = (c as i32 + up * self.layer) as usize; if self.p.occ[c2] >= 0 { continue; }
                let nc = self.nb[c2 * 4 + hd as usize]; if nc >= 0 { let k = here + self.price(c2, mine) + 0.3; self.relax(&mut g, nc, hd, k, s, if up > 0 { 2 } else { 3 }, turns, way); }
            } }
            if self.lifts && q.prev < 0 && !from_in && !to_out { for up in [1, -1] {
                let (mut acc, mut j) = (here + 9.0, 1);
                while lz + up * j >= 0 && lz + up * j < l && j <= 24 {
                    let c2 = (c as i32 + up * j * self.layer) as usize; if self.p.occ[c2] >= 0 { break; }
                    acc += self.price(c2, mine) * 0.7;
                    if j >= MIN_LIFT { for d in 0..4u8 { if self.nb[c2 * 4 + d as usize] == g.target { let t = g.target; self.relax(&mut g, t, d, acc, s, (64 + j * up) as i16, 0, 0); } } }
                    j += 1;
                }
            } }
        }
        if g.found < 0 { return None; }
        let (mut pieces, mut cells) = (vec![], vec![]); let head = |s: i32| (s >> 4 & 3) as u8; let mut s = g.found; let pb = b * 4 + (head(s) as usize + 2) % 4; let mut len = 300;
        while self.s.st[s as usize].prev >= 0 {
            let q = self.s.st[s as usize].prev; let (c, mv) = (q / 64, self.s.st[s as usize].mv); let lift = mv >= 32; let dz = match mv { 2 => 1, 3 => -1, m if m >= 32 => m - 64, _ => 0 };
            let pc = Piece { x: self.cx[c as usize] as i32, y: self.cy[c as usize] as i32, z: c / self.layer, h_in: head(q), h_out: head(s), dz, lift };
            len += if lift { 0 } else if pc.h_in != pc.h_out { 314 } else if dz != 0 { 450 } else { 400 }; pieces.push(pc);
            for j in 0..=dz.abs() { cells.push((c + dz.signum() * j * self.layer) as u32); }
            s = q;
        }
        pieces.reverse(); let end = self.s.st[s as usize].prev; let in_slot = if from_in { -1000 - end } else { -1 }; let out_slot = if to_out { g.found / 64 } else { -1 };
        for c in [in_slot, out_slot] { if c >= 0 { cells.push(c as u32); } }
        Some(Path { pieces, cells, in_slot, out_slot, pa: if from_in { a * 4 } else { a * 4 + (-1 - end) as usize }, pb, long: len > MAX_BELT })
    }
    fn take(&mut self, i: usize) -> Option<Path> {
        let p = self.paths[i].take(); let Some(q) = &p else { self.jam -= MISSING; return p };
        for &c in &q.cells { let o = &mut self.occ[c as usize]; if *o > 1 { self.jam -= 1.0; } *o -= 1; }
        for e in [q.pa, q.pb] { let o = &mut self.p_occ[e]; if *o > 1 { self.jam -= PORT; } *o -= 1; }
        if q.long { self.jam -= LONG; } self.wire -= q.cells.len() as f32; p
    }
    fn put(&mut self, i: usize, p: Option<Path>) {
        match &p { None => self.jam += MISSING, Some(q) => {
            for &c in &q.cells { let o = &mut self.occ[c as usize]; if *o > 0 { self.jam += 1.0; } *o += 1; }
            for e in [q.pa, q.pb] { let o = &mut self.p_occ[e]; if *o > 0 { self.jam += PORT; } *o += 1; }
            if q.long { self.jam += LONG; self.way[i] = (self.way[i] * 0.6).max(0.05); } self.wire += q.cells.len() as f32; } }
        self.paths[i] = p;
    }
    fn score(&self) -> f32 { self.jam + 0.02 * self.wire }

    fn try_move(&mut self, moves: &[Move], extra: &[usize], t: f32) -> bool {
        let before = self.score(); let net = self.p.n; let mut log: Vec<(usize, Option<Path>)> = vec![]; let old: Vec<Move> = moves.iter().map(|m| self.p.spot_of(m.0)).collect();
        for &i in moves.iter().flat_map(|m| &net.adj[m.0]).chain(extra) { if !log.iter().any(|l| l.0 == i) { let q = self.take(i); log.push((i, q)); } }
        self.p.set(&old, moves);
        for m in moves { { let c = self.p.cell(m.1[0], m.1[1], m.1[2]); if self.occ[c] > 0 {
            for i in 0..self.paths.len() { if self.paths[i].as_ref().is_some_and(|q| q.cells.contains(&(c as u32))) { let q = self.take(i); log.push((i, q)); } } } } }
        let mut order: Vec<usize> = log.iter().map(|l| l.0).collect(); for i in (1..order.len()).rev() { order.swap(i, self.rand.below(i + 1)); }
        let limit = before - t * (self.rand.f().max(1e-9).ln() as f32); let mut routed = 0;
        while self.score() <= limit { if routed == order.len() { return true; } let i = order[routed]; let q = self.route_one(i); self.put(i, q); routed += 1; }
        for &i in &order[..routed] { self.take(i); } self.p.set(moves, &old); for (i, q) in log { self.put(i, q); }
        false
    }
    fn culprit(&mut self) -> (usize, Option<usize>) {
        let net = self.p.n; let start = self.rand.below(self.paths.len());
        if self.rand.f() < 0.85 { for k in 0..self.paths.len() { let i = (start + k) % self.paths.len(); let bad = match &self.paths[i] { None => true, Some(q) => q.long || self.p_occ[q.pa] > 1 || self.p_occ[q.pb] > 1 || q.cells.iter().any(|&c| self.occ[c as usize] > 1) };
            if bad { let (a, b) = net.edges[i]; let n = if net.kind[a].is_pin() || (!net.kind[b].is_pin() && self.rand.f() < 0.5) { b } else { a }; if !net.kind[n].is_pin() || net.parts.is_empty() { return (n, Some(i)); } } } }
        if net.parts.is_empty() { return (0, Some(start)); } (net.parts[self.rand.below(net.parts.len())], None)
    }
    fn spot(&mut self, n: usize) -> Vec<Move> {
        let (_, [ox, oy, oz], or) = self.p.spot_of(n); let (w, h) = (self.p.w, self.p.h);
        let (mut best, mut pick) = (f32::INFINITY, vec![]); let looks = 1 + self.rand.below(self.p.k.looks); let span = if self.rand.f() < 0.8 { 2 } else { w.max(h) };
        for _ in 0..looks {
            let r = self.rand.below(4) as u8;
            let to = if self.rand.f() < 0.25 { if r == or { continue; } vec![(n, [ox, oy, oz], r)] } else {
                let mut hop = |v: i32| v + self.rand.below((2 * span + 1) as usize) as i32 - span; let (x, y) = (hop(ox), hop(oy)); if x < 1 || x > w || y < 0 || y >= h { continue; }
                let into = if self.rand.f() < 0.35 { Some((oz + self.rand.below(3) as i32 - 1).max(0)) } else { None }; let Some(v) = self.p.moves(n, x, y, into, r) else { continue }; v };
            let from: Vec<Move> = to.iter().map(|m| self.p.spot_of(m.0)).collect(); let c0 = self.p.worth(&to); self.p.set(&from, &to);
            let v = self.p.worth(&to) - c0 + to.iter().map(|m| self.occ[self.p.at(m.0)] as f32 * 2.0).sum::<f32>(); self.p.set(&to, &from); if v < best { best = v; pick = to; }
        }
        pick
    }
    fn success(mut self) -> Outcome<'a> {
        let paths: Vec<Path> = self.paths.drain(..).map(|p| p.unwrap()).collect();
        for (i, q) in paths.iter().enumerate() { let (a, b) = self.p.n.edges[i]; for (n, c) in [(a, q.in_slot), (b, q.out_slot)] { if c >= 0 { let u = c as usize; (self.p.x[n], self.p.y[n], self.p.z[n]) = (self.cx[u] as i32, self.cy[u] as i32, c / self.layer); } } }
        Outcome::Done(self.p, paths)
    }
    fn run(mut self, ctl: &Control, cost: f64, t0: f32) -> Outcome<'a> {
        let k = self.p.k; let nets = self.paths.len();
        self.jam = MISSING * nets as f32; for i in 0..nets { self.take(i); let q = self.route_one(i); self.put(i, q); }
        let (mut least, mut stale) = (f32::INFINITY, 0);
        while self.jam > 0.01 && stale < 3 {
            if ctl.dead(cost) { return Outcome::Dead; }
            for i in 0..nets { let bad = match &self.paths[i] { None => true, Some(q) => q.long || self.p_occ[q.pa] > 1 || self.p_occ[q.pb] > 1 || q.cells.iter().any(|&c| self.occ[c as usize] > 1) }; if bad { self.take(i); let q = self.route_one(i); self.put(i, q); } }
            for (o, h) in self.occ.iter().zip(&mut self.hist) { if *o > 1 { *h += 0.5 * (*o - 1) as f32; } }
            if self.jam < least { least = self.jam; stale = 0; } else { stale += 1; } self.pres = (self.pres * 1.3).min(30.0);
        }
        for h in &mut self.hist { *h = h.min(2.0); }
        let (mut low, mut last, mut n) = (f32::INFINITY, 0, 0u32); let patience = ((k.stall * nets as f32) as u32).max(150);
        while self.jam > 0.01 {
            if n & 15 == 0 && ctl.dead(cost) { return Outcome::Dead; }
            if self.jam < low - 0.01 { low = self.jam; last = n; } else if n - last > patience { return Outcome::Failed; }
            n += 1; let t = t0 * (1.0 - 0.8 * ((n - last) as f32 / patience as f32));
            let (part, bad) = self.culprit(); let r = self.rand.f();
            if let Some(i) = bad && (r < k.reroute || self.p.n.parts.is_empty()) {
                let mut hit = vec![i]; if let Some(q) = &self.paths[i] { let jam: Vec<u32> = q.cells.iter().copied().filter(|&c| self.occ[c as usize] > 1).collect(); for (j, o) in self.paths.iter().enumerate() { if j != i && o.as_ref().is_some_and(|o| o.cells.iter().any(|c| jam.contains(c))) { hit.push(j); } }
                    for c in jam { self.hist[c as usize] = (self.hist[c as usize] + 0.2).min(4.0); } }
                self.try_move(&[], &hit, t);
            } else if r > 0.9 {
                let o = self.p.n.parts[self.rand.below(self.p.n.parts.len())]; if o == part { continue; }
                let at = |p: &Place, n: usize| [p.x[n], p.y[n], p.z[n]]; let (a, b) = (at(&self.p, part), at(&self.p, o)); let (ra, rb) = (self.p.r[part], self.p.r[o]); let turn = self.rand.f() < 0.5;
                self.try_move(&[(part, b, if turn { rb } else { ra }), (o, a, if turn { ra } else { rb })], &[], t);
            } else { let to = self.spot(part); if !to.is_empty() { self.try_move(&to, &[], t); } }
        }
        self.success()
    }
}

pub type V3 = [f64; 3];
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Point { pub p: V3, pub arrive: V3, pub leave: V3 }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Item { Belt { pts: Vec<Point>, len: f64 }, Lift { p: V3, height: f64, open: u8, open_top: u8 } }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PNode { pub kind: Kind, pub rate: f64, pub label: String, pub x: f64, pub y: f64, pub z: f64, pub rot: u8, pub end: Option<V3> }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PEdge { pub from: usize, pub to: usize, pub rate: f64, pub tag: Tag, pub looped: bool, pub tier: u8, pub da: u8, pub sb: u8, pub items: Vec<Item> }
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Post { pub x: f64, pub y: f64, pub z: f64, pub short: bool }
#[derive(Clone, Debug, Default, Serialize)]
pub struct Size { pub w: i32, pub h: i32, pub l: i32, pub wide: f64, pub deep: f64, pub name: Option<&'static str>, pub dim: i32, pub rank: f64 }
#[derive(Deserialize)]
struct Cells { w: i32, h: i32, l: i32, #[serde(default)] wide: f64, #[serde(default)] deep: f64 }
impl<'de> Deserialize<'de> for Size { fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Size, D::Error> { let c = Cells::deserialize(d)?; let s = sized(c.w.max(1), c.h.max(1), c.l.max(1)); Ok(if c.wide > 0.0 && c.deep > 0.0 { s.measured(c.wide, c.deep) } else { s }) } }
impl Size {
    pub fn cost(&self) -> f64 { self.rank - 0.2 * self.l as f64 }
    pub fn grid(&self) -> f64 { sized(self.w, self.h, self.l).cost() }
    pub fn real(l: i32, wide: f64, deep: f64) -> Size { sized((wide / 4.0).ceil() as i32, (deep / 4.0).ceil() as i32, l).measured(wide, deep) }
    fn measured(self, wide: f64, deep: f64) -> Size { let (w, h, l) = (self.w, self.h, self.l); let f = DESIGNERS.iter().find(|d| wide.max(deep) <= d.m && l <= d.max_l);
        Size { w, h, l, wide, deep, name: f.map(|f| f.name), dim: f.map_or((wide.max(deep) / 8.0).ceil() as i32, |f| f.dim), rank: wide * deep / 16.0 * (1.0 + 0.01 * (wide - deep).abs()) + 0.2 * l as f64 + if f.is_some() { 0.0 } else { 1e6 } } }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Design { pub nodes: Vec<PNode>, pub edges: Vec<PEdge>, pub posts: Vec<Post>, pub size: Size, pub spots: Spots,
    #[serde(skip)] pub net: Option<std::sync::Arc<Graph>> }
impl Design { pub fn network<'a>(&'a self, g: &'a Graph) -> &'a Graph { self.net.as_deref().unwrap_or(g) } }

fn frame(n: &Net, p: &Place, paths: &[Path]) -> (Frame, Vec<usize>, Vec<usize>) {
    let mut f = Frame::default(); let mut seen = std::collections::HashMap::new(); let mut id = vec![0; n.kind.len()];
    for (i, k) in n.kind.iter().enumerate() {
        let (x, y, z) = (p.x[i], p.y[i], p.z[i]); id[i] = *seen.entry((x, y)).or_insert_with(|| { let (side, off) = match k { Kind::In => (Side::In, 100), Kind::Out => (Side::Out, -100), _ => (Side::Part, 0) }; f.at.push([x * 400 + off, y * 400]); f.ends.push((f.at.len() - 1, side, 0)); f.at.len() - 1 });
        let e = &mut f.ends[id[i]]; e.2 = e.2.max(z);
    }
    fn put(f: &mut Frame, mid: &mut Vec<Stop>, at: [i32; 2], what: What, h0: u8, h1: u8, z: i32) { f.at.push(at); mid.push(Stop { id: f.at.len() - 1, what, h0, h1, z }); }
    let mut lifts = vec![];
    for (i, q) in paths.iter().enumerate() {
        let (a, b) = n.edges[i]; if q.pieces.iter().any(|s| s.lift) { lifts.push(i); }
        let da = if n.kind[a] == Kind::In { 0 } else { (q.pa & 3) as u8 }; let mut mid: Vec<Stop> = vec![];
        let mut climbing = false;
        for s in &q.pieces { if s.lift { continue; } let c = [s.x * 400, s.y * 400]; let d = [DX[s.h_in as usize] * 200, DY[s.h_in as usize] * 200];
            if s.h_in != s.h_out { put(&mut f, &mut mid, c, What::Turn, s.h_in, s.h_out, s.z); climbing = false; }
            else if s.dz != 0 { if climbing { let at = f.at.len() - 1; f.at[at] = [c[0] + d[0], c[1] + d[1]]; mid.last_mut().unwrap().z = s.z + s.dz; } else { put(&mut f, &mut mid, [c[0] - d[0], c[1] - d[1]], What::Foot, s.h_in, s.h_in, s.z); put(&mut f, &mut mid, [c[0] + d[0], c[1] + d[1]], What::Top, s.h_in, s.h_in, s.z + s.dz); } climbing = true; }
            else { climbing = false; } }
        f.wires.push(Wire { a: id[a], b: id[b], da, za: p.z[a], mid });
    }
    (f, id, lifts)
}
fn geometry(g: &Graph, p: &Place, paths: &[Path], f: &Frame, id: &[usize], (w, h, l): (i32, i32, i32)) -> Design {
    let (lo, hi) = f.extent(); let mid = [0, 1].map(|k| (lo[k] + hi[k]) as f64 / 2.0); let at = |i: usize| [f.at[i][0] as f64 - mid[0], f.at[i][1] as f64 - mid[1]]; let wz = |z: i32| 100.0 + z as f64 * LAYER;
    let mut posts: Vec<Post> = vec![];
    let nodes: Vec<PNode> = g.nodes.iter().enumerate().map(|(i, n)| {
        let [x, y] = at(id[i]); let z = wz(p.z[i]); let mut q = PNode { kind: n.kind, rate: n.rate, label: n.label.clone(), x, y, z, rot: p.r[i], end: None };
        if n.kind.is_pin() {
            q.end = Some([x, y, z]); q.x -= if n.kind == Kind::In { 100.0 } else { -100.0 };
            let mut add = |z: i32, short: bool| { let q = Post { x, y, z: z as f64 * LAYER, short }; if !posts.contains(&q) { posts.push(q); } };
            if p.z[i] == 0 { add(0, true); } for k in 0..p.z[i] { add(k, false); }
        }
        q }).collect();
    let add = |a: V3, d: u8, k: f64| [a[0] + DX[d as usize] as f64 * k, a[1] + DY[d as usize] as f64 * k, a[2]];
    let edges = g.edges.iter().zip(paths).zip(&f.wires).map(|((e, q), t)| {
        let (a, b) = (&nodes[e.from], &nodes[e.to]); let (da, sb) = ((q.pa & 3) as u8, (q.pb & 3) as u8);
        let (start, end) = (a.end.unwrap_or_else(|| add([a.x, a.y, a.z], da, 100.0)), b.end.unwrap_or_else(|| add([b.x, b.y, b.z], sb, 100.0)));
        let item = if let [s] = q.pieces[..] && s.lift { Item::Lift { p: add([a.x, a.y, a.z], da, 400.0), height: s.dz as f64 * LAYER, open: (s.h_in + 2) & 3, open_top: s.h_out } } else {
            let mut tr = Trace { segs: vec![], cur: start }; let mut hd = t.da;
            for s in &t.mid { let [x, y] = at(s.id); let c = [x, y, wz(s.z)]; match s.what {
                What::Turn => { tr.to(add(c, (s.h0 + 2) & 3, 200.0), Seg::Line, s.h0, s.h0); tr.to(add(c, s.h1, 200.0), Seg::Arc, s.h0, s.h1); }
                What::Foot => tr.to(c, Seg::Line, s.h0, s.h0), What::Top => tr.to(c, Seg::Ramp, s.h0, s.h0) } hd = s.h1; }
            tr.to(end, Seg::Line, hd, hd); tr.belt()
        };
        PEdge { from: e.from, to: e.to, rate: e.rate, tag: e.tag, looped: e.looped, tier: e.tier, da, sb, items: vec![item] }
    }).collect();
    let size = sized(w, h, l).measured((hi[0] - lo[0]) as f64 / 100.0, (hi[1] - lo[1]) as f64 / 100.0);
    Design { nodes, edges, posts, size, spots: Spots { x: p.x.clone(), y: p.y.clone(), z: p.z.clone(), r: p.r.clone(), w, h }, net: None }
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Seg { Line, Arc, Ramp }
pub(crate) struct Trace { pub segs: Vec<(V3, V3, Seg, u8, u8)>, pub cur: V3 }
impl Trace {
    pub fn to(&mut self, to: V3, kind: Seg, h0: u8, h1: u8) {
        let c = self.cur; if ((to[0] - c[0]).powi(2) + (to[1] - c[1]).powi(2) + (to[2] - c[2]).powi(2)).sqrt() < 1.0 { return; }
        let sign = |v: f64| if v > 0.0 { 1 } else if v < 0.0 { -1 } else { 0 };
        match self.segs.last_mut() { Some(l) if l.2 == kind && kind != Seg::Arc && l.4 == h0 && sign(l.1[2] - l.0[2]) == sign(to[2] - c[2]) => l.1 = to, _ => self.segs.push((c, to, kind, h0, h1)) }
        self.cur = to;
    }
    pub fn belt(self) -> Item {
        let tan = |h: u8, k: f64, dz: f64| [DX[h as usize] as f64 * k, DY[h as usize] as f64 * k, dz]; let mut pts: Vec<Point> = vec![]; let mut total = 0.0;
        for (a, b, kind, h0, h1) in self.segs {
            let whole = if kind == Seg::Arc { 314.2 } else { ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() }; let n = if kind == Seg::Arc { 1 } else { (whole / 4000.0).ceil().max(1.0) as usize };
            for i in 0..n {
                let at = |t: f64| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t); let (p, q, len, dz) = (at(i as f64 / n as f64), at((i + 1) as f64 / n as f64), whole / n as f64, (b[2] - a[2]) / n as f64);
                let part = kind == Seg::Ramp && n > 1; let k = match kind { Seg::Arc => 331.4, Seg::Ramp => (len * 0.4).min((3.0 * len - 4.35 * dz.abs()) * 0.95).max(1.0),
                    Seg::Line => len };
                let (t0, t1) = if part { (tan(h0, len, dz), tan(h1, len, dz)) } else { (tan(h0, k, 0.0), tan(h1, k, 0.0)) };
                match pts.last_mut() { Some(l) => l.leave = t0, None => pts.push(Point { p, arrive: tan(h0, 1.0, 0.0), leave: t0 }) }
                pts.push(Point { p: q, arrive: t1, leave: tan(h1, 1.0, 0.0) }); total += len.hypot(dz);
            }
        }
        Item::Belt { pts, len: total }
    }
}

pub struct Designer { pub m: f64, pub cells: i32, pub max_l: i32, pub name: &'static str, pub dim: i32 }
pub const DESIGNERS: [Designer; 3] = [
    Designer { m: 32.0, cells: 8, max_l: 15, name: "Mk.1 designer", dim: 4 },
    Designer { m: 40.0, cells: 10, max_l: 19, name: "Mk.2 designer", dim: 5 },
    Designer { m: 48.0, cells: 12, max_l: 23, name: "Mk.3 designer", dim: 6 },
];
fn sized(w: i32, h: i32, l: i32) -> Size {
    let (wide, deep) = (w as f64 * 4.0 + 3.0, h as f64 * 4.0); let f = DESIGNERS.iter().find(|d| wide.max(deep) <= d.m && l <= d.max_l);
    Size { w, h, l, wide, deep, name: f.map(|f| f.name), dim: f.map_or((wide.max(deep) / 8.0).ceil() as i32, |f| f.dim), rank: wide * deep / 16.0 * (1.0 + 0.01 * (wide - deep).abs()) + 0.2 * l as f64 + if f.is_some() { 0.0 } else { 1e6 } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options { pub designer: Option<usize>, pub max_layers: i32, pub ramps: bool, pub lifts: bool, pub split2: bool, pub split3: bool, pub merge3: bool }
impl Default for Options { fn default() -> Self { Options { designer: None, max_layers: 23, ramps: true, lifts: true, split2: true, split3: true, merge3: true } } }
#[derive(Clone, Copy, Debug)]
pub struct Boxed { pub w: i32, pub h: i32, pub l: i32, pub ease: f64, pub rank: f64 }

pub fn plan_tries(g: &Graph, o: &Options) -> Vec<Boxed> {
    let count = |k: Kind| g.nodes.iter().filter(|n| n.kind == k).count() as i32; let (parts, pins) = (g.parts() as f64, count(Kind::In).max(count(Kind::Out)));
    let layers = if !o.ramps && !o.lifts { 1 } else { o.max_layers }; let need = 2.0 * parts + 1.5 * g.edges.len() as f64;
    let (limit, max_l) = o.designer.map_or((i32::MAX, layers.min(23)), |i| (DESIGNERS[i].cells * 4 / 3, layers.min(DESIGNERS[i].max_l)));
    let far = ((need * 6.0).sqrt() as i32).max(pins / max_l * 3 / 2 + 2).max(32); let mut span: Vec<i32> = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 28, 32]; while *span.last().unwrap() < far { let x = *span.last().unwrap(); span.push(x + (x / 8).max(4)); } span.retain(|x| *x <= limit);
    let make = |strict: bool| {
        let mut out = vec![];
        for &w in &span { for &h in &span { for l in 1..=max_l {
            let room = w as f64 * h as f64 * l as f64; let ease = room / need; let (long, short) = (w.max(h), w.min(h));
            if pins as i64 > h as i64 * l as i64 || room > CELLS || room < parts / 0.6 || (strict && (ease < 0.6 || long > 2 * short + 1 || l > 4 * long)) { continue; }
            let s = sized(w, h, l); out.push(Boxed { w, h, l, ease, rank: s.rank });
        } } }
        out.sort_by(|a, b| a.rank.total_cmp(&b.rank)); out
    };
    let good = make(true); if good.is_empty() { make(false) } else { good }
}

fn trim(p: &mut Place, paths: &mut [Path]) -> (i32, i32, i32) {
    let (mut w, mut h) = (p.w, p.h);
    for ax in 0..2 { let mut at = if ax == 0 { 1 } else { 0 }; loop {
        let size = if ax == 0 { w } else { h }; if at >= if ax == 0 { w + 1 } else { h } { break; }
        let of = |s: &Piece| if ax == 0 { s.x } else { s.y }; let pos = if ax == 0 { &p.x } else { &p.y };
        let plain = size > 1 && !pos.contains(&at) && paths.iter().all(|q| q.pieces.iter().all(|s| of(s) != at || (!s.lift && s.dz == 0 && s.h_in == s.h_out && s.h_in % 2 == ax)));
        if !plain { at += 1; continue; }
        for q in paths.iter_mut() { q.pieces.retain(|s| of(s) != at); for s in &mut q.pieces { let v = if ax == 0 { &mut s.x } else { &mut s.y }; if *v > at { *v -= 1; } } }
        for v in if ax == 0 { &mut p.x } else { &mut p.y } { if *v > at { *v -= 1; } }
        if ax == 0 { w -= 1; } else { h -= 1; }
    } }
    let l = 1 + p.z.iter().copied().chain(paths.iter().flat_map(|q| q.pieces.iter().map(|s| s.z + s.dz.max(0)))).max().unwrap_or(0);
    (p.w, p.h, p.l, p.g) = (w, h, l, w + 2); p.occ = vec![-1; (p.g * h * l) as usize]; for &i in &p.n.parts { let c = p.at(i); p.occ[c] = i as i32; }
    (w, h, l)
}


pub static SQUASHED: AtomicU64 = AtomicU64::new(0);
pub fn attempt(g: &Graph, net: &Net, b: (i32, i32, i32), ramps: bool, lifts: bool, seed: u32, from: Option<&Spots>, race: bool, ctl: &Control, s: &mut Scratch) -> Option<Design> {
    let k = tune_for(net.nets()); let cost = if race { sized(b.0, b.1, 0).cost() } else { f64::NEG_INFINITY };
    let t = Instant::now(); let p = Place::run(net, k, b, seed, from.map_or(Start::Fresh, Start::Shrink), ctl, cost);
    ctl.place_us.fetch_add(t.elapsed().as_micros() as u64, Relaxed); let t = Instant::now(); s.routes = 0;
    let got = Router::new(p?, s, ramps, lifts).run(ctl, cost, k.heat); ctl.route_us.fetch_add(t.elapsed().as_micros() as u64, Relaxed); ctl.routes.fetch_add(s.routes, Relaxed);
    let Outcome::Done(mut p, mut paths) = got else { return None };
    let size = trim(&mut p, &mut paths); let (f, id, lifts) = frame(net, &p, &paths);
    if lifts.is_empty() { let mut t = f.clone(); t.squeeze(); let d = geometry(g, &p, &paths, &t, &id, size); match crate::check::rules(&d) { Ok(()) => return Some(d), Err(e) => { SQUASHED.fetch_add(1, Relaxed); if std::env::var_os("BALANCER_WHY").is_some() { eprintln!("squeeze: {e}"); } } } }
    Some(geometry(g, &p, &paths, &f, &id, size))
}
