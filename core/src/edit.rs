use crate::check::{Quick, Space, Spot, belts_clip, part_clips, post_clips, rules, shape};
use crate::layout::{DX, DY, Design, Item, PNode, Post};
use crate::tower::{frame, port, trace};
use crate::Kind;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, atomic::{AtomicUsize, Ordering::Relaxed}};
use std::time::Duration;
use web_time::Instant;

pub fn stack(d: &Design, k: usize) -> Vec<usize> { let a = &d.nodes[k]; (0..d.nodes.len()).filter(|&i| { let b = &d.nodes[i]; a.kind.is_pin() == b.kind.is_pin() && (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0 }).collect() }
fn levels(d: &Design) -> usize { d.nodes.iter().map(|n| ((n.z - 100.0) / 200.0).round() as usize + 1).max().unwrap_or(1) }
pub fn bounds(d: &Design) -> ([f64; 3], [f64; 3]) {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]); let mut add = |p: [f64; 3], r: f64| for k in 0..3 { let r = if k == 2 { 100.0 } else { r }; lo[k] = lo[k].min(p[k] - r); hi[k] = hi[k].max(p[k] + r); };
    for n in &d.nodes { add(n.end.unwrap_or([n.x, n.y, n.z]), 200.0); } for e in &d.edges { match e.items.first() { Some(Item::Belt { pts, .. }) => for p in pts { add(p.p, 100.0) }, Some(Item::Lift { p, height, .. }) => { add(*p, 100.0); add([p[0], p[1], p[2] + height], 100.0) } None => {} } }
    if lo[0] > hi[0] { return ([0.0; 3], [100.0; 3]); } lo[2] = 0.0; (lo, hi)
}

fn sides(n: &PNode, out: bool, now: u8) -> Vec<u8> {
    match (n.kind, out) { (Kind::In | Kind::Out | Kind::Smart, _) => vec![now], (Kind::Merge, true) => vec![n.rot], (Kind::Merge, false) => vec![(n.rot + 2) & 3, (n.rot + 1) & 3, (n.rot + 3) & 3], (_, true) => vec![n.rot, (n.rot + 1) & 3, (n.rot + 3) & 3], (_, false) => vec![(n.rot + 2) & 3] }
}
struct Try { cost: f64, da: u8, sb: u8, mid: Vec<[f64; 2]>, climb: Option<usize> }
fn tries(a: &PNode, b: &PNode, sa: &[u8], sb: &[u8], was: (u8, u8)) -> Vec<Try> {
    let mut v = vec![]; let up = (a.z - b.z).abs() > 1.0;
    for &h in sa { for &s in sb {
        let e = (s + 2) & 3; let (p, q) = (port(a, h), port(b, s)); let go = |p: [f64; 2], h: u8, k: f64| [p[0] + DX[(h & 3) as usize] as f64 * k, p[1] + DY[(h & 3) as usize] as f64 * k]; let along = |h: u8| (q[0] - p[0]) * DX[(h & 3) as usize] as f64 + (q[1] - p[1]) * DY[(h & 3) as usize] as f64;
        let (f, side) = (along(h), along(h + 1)); let p2 = [p[0], p[1]]; let mut mids: Vec<Vec<[f64; 2]>> = vec![];
        match (e + 4 - h) & 3 {
            0 => if side.abs() < 1.0 { if f > 100.0 { mids.push(vec![]); } } else if side.abs() > 399.0 { let mut u = 200.0; while u <= f - 200.0 + 0.5 { let t = go(p2, h, u); mids.push(vec![t, go(t, h + 1, side)]); u += 100.0; } },
            2 => if side.abs() > 399.0 { let from = f.max(0.0) + 200.0; for i in 0..12 { let t = go(p2, h, from + i as f64 * 100.0); mids.push(vec![t, go(t, h + 1, side)]); } },
            _ => if f > 199.0 && along(e) > 199.0 { mids.push(vec![go(p2, h, f)]) },
        }
        for (i, mid) in mids.into_iter().enumerate() {
            let mut at = p2; let mut len = 0.0; for t in mid.iter().chain([&[q[0], q[1]]]) { len += (t[0] - at[0]).abs() + (t[1] - at[1]).abs(); at = *t; }
            let cost = len + i as f64 + if (h, s) == was { 0.0 } else { 250.0 } + mid.len() as f64 * 30.0; if !up { v.push(Try { cost, da: h, sb: s, mid, climb: None }); continue; }
            for c in 0..=mid.len() { v.push(Try { cost: cost + if mid.len() == 2 && c != 1 { 60.0 } else { 0.0 }, da: h, sb: s, mid: mid.clone(), climb: Some(c) }); }
        }
    } }
    v.sort_by(|a, b| a.cost.total_cmp(&b.cost)); v
}
struct Grid(HashMap<[i32; 2], Vec<usize>, std::hash::BuildHasherDefault<Quick>>);
impl Grid {
    fn cell(x: f64, y: f64) -> [i32; 2] { [(x / 400.0).floor() as i32, (y / 400.0).floor() as i32] }
    fn new(list: impl Iterator<Item = (usize, f64, f64)>) -> Grid { let mut g: HashMap<_, Vec<usize>, _> = HashMap::default(); for (i, x, y) in list { g.entry(Self::cell(x, y)).or_default().push(i); } Grid(g) }
    fn any(&self, x: f64, y: f64, mut f: impl FnMut(usize) -> bool) -> bool { let c = Self::cell(x, y); (-1..=1).any(|i| (-1..=1).any(|j| self.0.get(&[c[0] + i, c[1] + j]).is_some_and(|v| v.iter().any(|&k| f(k))))) }
}
fn outward(k: Kind) -> f64 { if k == Kind::In { -1.0 } else { 1.0 } }
fn slide(n: &mut PNode, x: f64, y: f64) { n.x += x; n.y += y; if let Some(e) = &mut n.end { e[0] += x; e[1] += y; } }

pub struct Mover { d: Design, nodes: Vec<usize>, pins: bool, moved: Vec<bool>, space: Space, parts: Grid, posts: Grid, ends: Vec<usize>, all_ends: Vec<usize>, belts: Vec<Vec<usize>>, low: f64, high: f64, lines: usize, cut: Vec<usize>, wide: Vec<Mover> }
fn spread(d: &Design, nodes: &[usize], by: f64) -> (Design, Vec<usize>) {
    let mut n = d.clone(); let x = d.nodes[nodes[0]].x; let off: Vec<f64> = d.nodes.iter().map(|m| if (m.x - x).abs() < 1.0 { 0.0 } else { by * (m.x - x).signum() }).collect(); for (m, o) in n.nodes.iter_mut().zip(&off) { slide(m, *o, 0.0); }
    let mut cut = vec![]; for (i, e) in n.edges.iter_mut().enumerate() { let (a, b) = (off[e.from], off[e.to]); if a != b { cut.push(i); e.items.clear(); } else { match e.items.first_mut() { Some(Item::Belt { pts, .. }) => for p in pts { p.p[0] += a; }, Some(Item::Lift { p, .. }) => p[0] += a, None => {} } } }
    let l = levels(&n); frame(&mut n, l, false); (n, cut)
}
impl Mover {
    pub fn new(d: &Design, nodes: &[usize]) -> Mover {
        let mut m = Mover::with(d.clone(), nodes, vec![]); let lifts = d.edges.iter().any(|e| matches!(e.items.first(), Some(Item::Lift { .. })));
        if !m.pins && !lifts { for by in [200.0, 400.0, 600.0] { let (n, cut) = spread(d, nodes, by); if cut.len() > 60 { break; } m.wide.push(Mover::with(n, nodes, cut)); } } m
    }
    fn with(d: Design, nodes: &[usize], cut: Vec<usize>) -> Mover { let mut moved = vec![false; d.nodes.len()]; for &k in nodes { moved[k] = true; } let pins = nodes.iter().any(|&k| d.nodes[k].kind.is_pin());
        let mut belts = vec![vec![]; d.nodes.len()]; for (i, e) in d.edges.iter().enumerate() { belts[e.from].push(i); belts[e.to].push(i); }
        let mut space = Space::default(); for s in d.edges.iter().enumerate().filter_map(|(i, e)| shape(i, e.items.first()?).ok()) { space.add(&s); }
        let still = || d.nodes.iter().enumerate().filter(|(i, n)| !n.kind.is_pin() && !moved[*i]); let parts = Grid::new(still().map(|(i, n)| (i, n.x, n.y))); let posts = Grid::new(d.posts.iter().enumerate().map(|(i, p)| (i, p.x, p.y)));
        let (low, high) = still().fold((f64::MAX, f64::MIN), |a, (_, n)| (a.0.min(n.x), a.1.max(n.x))); let all_ends: Vec<usize> = (0..d.nodes.len()).filter(|&i| d.nodes[i].kind.is_pin()).collect();
        let mut ends = vec![]; if !pins { for &k in nodes { for &i in &belts[k] { for q in [d.edges[i].from, d.edges[i].to] { if d.nodes[q].kind.is_pin() && !ends.contains(&q) { let a = &d.nodes[q]; ends.extend(all_ends.iter().copied().filter(|&j| (d.nodes[j].x - a.x).abs() < 1.0 && (d.nodes[j].y - a.y).abs() < 1.0)); } } } } }
        Mover { lines: levels(&d), nodes: nodes.to_vec(), pins, moved, space, parts, posts, ends, all_ends, belts, low, high, cut, wide: vec![], d }
    }
    pub fn place(&self, by: [f64; 2], turn: u8, time: Duration) -> Result<(Design, [f64; 2]), (Design, String)> {
        let end = Instant::now() + time; let mut by = by.map(|v| (v / 100.0).round() * 100.0); if self.pins { let n = &self.d.nodes[self.nodes[0]]; let (e, s) = (n.end.unwrap()[0], outward(n.kind)); let edge = if s < 0.0 { self.low - 300.0 } else { self.high + 300.0 }; if s * (e + by[0]) < s * edge { by[0] = edge - e; } }
        let mut near: Vec<[f64; 2]> = (-10..=10).flat_map(|x| (-10..=10).map(move |y| [x as f64, y as f64])).filter(|p| p[0].hypot(p[1]) <= 10.0).collect(); near.sort_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
        let close = near.iter().take_while(|p| p[0].hypot(p[1]) <= 4.0).count(); let list = near[..close].iter().map(|p| (*p, 0, 0)).chain((1..=self.wide.len()).flat_map(|w| near[..29].iter().map(move |p| (*p, 0, w)))).chain(if self.pins { &[][..] } else { [&[1u8, 3, 2][..], &[1, 2], &[1, 3], &[2, 3]][turn as usize & 3] }.iter().flat_map(|&t| near[..13].iter().map(move |p| (*p, t, 0)))).chain(near[close..].iter().map(|p| (*p, 0, 0))).collect::<Vec<_>>();
        let ways: &[(bool, f64)] = if self.ends.is_empty() { &[(false, 0.0)] } else { &[(true, 0.0), (false, 0.0), (false, 200.0), (true, 200.0), (false, 400.0)] }; let list: Vec<([f64; 2], u8, usize)> = list.into_iter().map(|(p, more, w)| ([by[0] + p[0] * 100.0, by[1] + p[1] * 100.0], (turn + more) & 3, w)).filter(|(p, t, _)| *t != 0 || p[0].abs() + p[1].abs() > 1.0).collect();
        let (next, best) = (AtomicUsize::new(0), Mutex::new((usize::MAX, None))); let why = Mutex::new((usize::MAX, "The belts don't fit there."));
        let work = || { let mut all: Vec<Design> = std::iter::once(self).chain(&self.wide).map(|m| m.d.clone()).collect(); let mut hard = usize::MAX; loop { let i = next.fetch_add(1, Relaxed); let Some(&(p, t, w)) = list.get(i) else { break }; if i > best.lock().unwrap().0 { break; }
            for &(follow, extra) in ways { match (if w == 0 { self } else { &self.wide[w - 1] }).at(&mut all[w], p, t, false, follow, extra, &mut hard, end) { Ok(m) => { let mut b = best.lock().unwrap(); if i < b.0 { *b = (i, Some((m, p))); } break; } Err(e) => { let mut w = why.lock().unwrap(); if i < w.0 { *w = (i, e); } } } if Instant::now() > end { return; } } } };
        std::thread::scope(|s| { for _ in 1..crate::pool::threads().clamp(1, if self.d.nodes.len() > 4000 { 4 } else { 16 }) { s.spawn(work); } work(); });
        if let Some(r) = best.into_inner().unwrap().1 { return Ok(r); } let why = why.into_inner().unwrap().1;
        let mut n = self.d.clone(); for &k in &self.nodes { let a = &mut n.nodes[k]; slide(a, by[0], by[1]); a.rot = (a.rot + if self.pins { 0 } else { turn }) & 3; for &i in &self.belts[k] { n.edges[i].items.clear(); } } if self.pins { let l = self.lines; frame(&mut n, l, false); }
        Err((n, why.into()))
    }
    fn at(&self, d: &mut Design, by: [f64; 2], turn: u8, line: bool, follow: bool, extra: f64, hard: &mut usize, end: Instant) -> Result<Design, &'static str> {
        let mut was: Vec<(usize, PNode)> = self.nodes.iter().map(|&k| (k, d.nodes[k].clone())).collect(); let turn = if self.pins { 0 } else { turn };
        for &k in &self.nodes { let a = &mut d.nodes[k]; slide(a, by[0], by[1]); a.rot = (a.rot + turn) & 3; }
        if !self.pins {
            let (low, high) = self.nodes.iter().fold((self.low, self.high), |a, &k| (a.0.min(d.nodes[k].x), a.1.max(d.nodes[k].x)));
            for &k in &self.all_ends { let hangs = self.ends.contains(&k); let n = &d.nodes[k]; let (e, s) = (n.end.unwrap()[0], outward(n.kind)); let edge = if s < 0.0 { low - 300.0 } else { high + 300.0 }; let to = if s * e < s * edge { edge } else { e } + if hangs { s * extra } else { 0.0 }; let mut y = if hangs && follow { by[1] } else { 0.0 };
                if hangs && follow && turn != 0 && let Some(&i) = self.belts[k].first() { let b = &d.edges[i]; let (q, side) = if b.from == k { (b.to, b.sb) } else { (b.from, b.da) }; let out = if s < 0.0 { 2 } else { 0 }; let side = (side + turn) & 3; if self.moved[q] { y = d.nodes[q].y - n.y + if side == out { 0.0 } else if side == 3 { -400.0 } else { 400.0 }; } }
                if to != e || y != 0.0 { was.push((k, n.clone())); slide(&mut d.nodes[k], to - e, y); } }
        }
        if line { for &k in &self.nodes { for &i in &self.belts[k] { let e = &d.edges[i]; let q = if e.from == k { e.to } else { e.from }; if d.nodes[q].kind.is_pin() { let (dy, n) = (d.nodes[k].y - d.nodes[q].y, d.nodes[q].clone()); if dy.abs() > 1.0 && !was.iter().any(|w| w.0 == q) { was.push((q, n)); slide(&mut d.nodes[q], 0.0, dy); } } } } }
        let r = self.lay(d, &was, turn, hard, end); for (k, n) in was { d.nodes[k] = n; } r
    }
    fn lay(&self, dd: &mut Design, was: &[(usize, PNode)], turn: u8, hard: &mut usize, end: Instant) -> Result<Design, &'static str> {
        const FULL: &str = "The belts don't fit there."; let d = &*dd;
        if !self.pins && self.nodes.iter().any(|&k| { let a = &d.nodes[k]; self.parts.any(a.x, a.y, |i| { let b = &d.nodes[i]; (a.x - b.x).abs() < 399.0 && (a.y - b.y).abs() < 399.0 && (a.z - b.z).abs() < 199.0 }) }) { return Err("Something already stands there."); }
        let mut loose: Vec<usize> = self.cut.clone(); for (k, _) in was { for &i in &self.belts[*k] { if !loose.contains(&i) { loose.push(i); } } }
        if !self.pins { for &k in &self.nodes { let n = &d.nodes[k]; self.space.near([n.x, n.y, n.z], 290.0, 120.0, &mut |q| { if !loose.contains(&q.0) && part_clips(d, k, q) { loose.push(q.0); } false }); } }
        if loose.iter().any(|&i| matches!(d.edges[i].items.first(), Some(Item::Lift { .. }))) { return Err("A lift is attached to this. Lifts can't be moved yet."); }
        let free: HashSet<usize> = loose.iter().copied().collect(); let gone: Vec<[f64; 2]> = was.iter().filter_map(|(_, n)| n.end.map(|e| [e[0], e[1]])).collect();
        let posts: Vec<Post> = was.iter().filter_map(|(k, _)| d.nodes[*k].end).flat_map(|e| { let z = ((e[2] - 100.0) / 200.0).round() as i32; (0..z.max(1)).map(move |i| Post { x: e[0], y: e[1], z: i as f64 * 200.0, short: z == 0 }) }).collect();
        let hits = |d: &Design, q: &Spot| self.parts.any(q.1[0], q.1[1], |k| part_clips(d, k, q)) || (!self.pins && self.nodes.iter().any(|&k| part_clips(d, k, q))) || posts.iter().any(|p| post_clips(p, q)) || self.posts.any(q.1[0], q.1[1], |i| { let p = &d.posts[i]; post_clips(p, q) && !gone.iter().any(|g| (g[0] - p.x).abs() < 1.0 && (g[1] - p.y).abs() < 1.0) });
        let taken: HashSet<(usize, u8)> = loose.iter().flat_map(|&i| [d.edges[i].from, d.edges[i].to]).flat_map(|k| self.belts[k].iter().filter(|i| !free.contains(i)).map(move |&i| (k, if d.edges[i].from == k { d.edges[i].da } else { d.edges[i].sb }))).collect();
        let spin = |k: usize, s: u8| if self.moved[k] { (s + turn) & 3 } else { s };
        let mut open: Vec<(usize, Vec<Shape>)> = vec![];
        if let Some(k) = loose.iter().position(|&i| i == *hard) { loose.swap(0, k); }
        for &i in &loose {
            let e = &d.edges[i]; let (a, b) = (&d.nodes[e.from], &d.nodes[e.to]); let now = (spin(e.from, e.da), spin(e.to, e.sb)); let free_port = |k: usize, s: &u8| d.nodes[k].kind.is_pin() || !taken.contains(&(k, *s)); let mut sa = sides(a, true, now.0); sa.retain(|s| free_port(e.from, s)); let mut sb = sides(b, false, now.1); sb.retain(|s| free_port(e.to, s));
            let v: Vec<Shape> = tries(a, b, &sa, &sb, now).into_iter().filter_map(|t| { let item = trace(port(a, t.da), &t.mid, port(b, t.sb), t.climb)?; let s = shape(i, &item).ok()?;
                if s.iter().any(|q| hits(d, q)) || s.iter().any(|q| self.space.near(q.1, 190.0, 100.0, &mut |o| !free.contains(&o.0) && belts_clip(d, q, o))) { return None; }
                Some(Shape { da: t.da, sb: t.sb, item, size: wrap(&s), bits: s.chunks(8).map(wrap).collect(), spots: s }) }).take(24).collect();
            if v.is_empty() { *hard = i; } if v.is_empty() || Instant::now() > end { return Err(FULL); } open.push((i, v));
        }
        let mut set = Set { d, open: &open, known: HashMap::default(), left: 300, end }; let mut pick = vec![None; open.len()]; let found = set.fit(open.iter().map(|o| (0..o.1.len()).collect()).collect(), &mut pick).then(|| pick.iter().zip(&open).map(|(k, (i, v))| { let s = &v[k.unwrap()]; (*i, s.da, s.sb, vec![s.item.clone()]) }).collect::<Vec<_>>());
        let Some(done) = found else { return Err(FULL) }; let mut old = vec![]; for (i, da, sb, items) in done { let e = &mut dd.edges[i]; old.push((i, e.da, e.sb, std::mem::replace(&mut e.items, items))); (e.da, e.sb) = (da, sb); }
        let mut m = dd.clone(); for (i, da, sb, items) in old { let e = &mut dd.edges[i]; (e.da, e.sb, e.items) = (da, sb, items); }
        frame(&mut m, self.lines, false); if rules(&m).is_ok() { Ok(m) } else { Err(FULL) }
    }
}
struct Shape { da: u8, sb: u8, item: Item, spots: Vec<Spot>, size: Box3, bits: Vec<Box3> }
type Box3 = ([f64; 3], [f64; 3]);
fn wrap(s: &[Spot]) -> Box3 { let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]); for q in s { for k in 0..3 { lo[k] = lo[k].min(q.1[k]); hi[k] = hi[k].max(q.1[k]); } } (lo, hi) }
fn close(a: &Box3, b: &Box3) -> bool { (0..3).all(|k| a.0[k] < b.1[k] + 190.0 && b.0[k] < a.1[k] + 190.0) }
struct Set<'a> { d: &'a Design, open: &'a [(usize, Vec<Shape>)], known: HashMap<[usize; 4], bool, std::hash::BuildHasherDefault<Quick>>, left: usize, end: Instant }
impl Set<'_> {
    fn clash(&mut self, i: usize, p: usize, j: usize, q: usize) -> bool {
        if i > j { return self.clash(j, q, i, p); }
        let (d, open) = (self.d, self.open); *self.known.entry([i, p, j, q]).or_insert_with(|| { let ((e, a), (f, b)) = (&open[i], &open[j]); let (a, b, e, f) = (&a[p], &b[q], &d.edges[*e], &d.edges[*f]);
            for (x, y) in [((e.from, a.da), (f.from, b.da)), ((e.to, a.sb), (f.to, b.sb)), ((e.from, a.da), (f.to, b.sb)), ((e.to, a.sb), (f.from, b.da))] { if x == y && !d.nodes[x.0].kind.is_pin() { return true; } }
            close(&a.size, &b.size) && a.spots.chunks(8).zip(&a.bits).any(|(s, w)| close(w, &b.size) && b.spots.chunks(8).zip(&b.bits).any(|(t, v)| close(w, v) && s.iter().any(|x| t.iter().any(|y| belts_clip(d, x, y))))) })
    }
    fn fit(&mut self, left: Vec<Vec<usize>>, pick: &mut Vec<Option<usize>>) -> bool {
        let Some(i) = (0..left.len()).filter(|&i| pick[i].is_none()).min_by_key(|&i| left[i].len()) else { return true };
        for &k in &left[i] { if self.left == 0 || Instant::now() > self.end { return false; } self.left -= 1; pick[i] = Some(k); let mut next = left.clone();
            if (0..left.len()).all(|j| pick[j].is_some() || { next[j].retain(|&q| !self.clash(i, k, j, q)); !next[j].is_empty() }) && self.fit(next, pick) { return true; } pick[i] = None; }
        false
    }
}
fn length(d: &Design) -> f64 { d.edges.iter().map(|e| match e.items.first() { Some(Item::Belt { pts, .. }) => pts.windows(2).map(|w| (0..3).map(|k| (w[0].p[k] - w[1].p[k]).powi(2)).sum::<f64>().sqrt()).sum(), Some(Item::Lift { height, .. }) => height.abs(), None => 0.0 }).sum() }
pub fn better(a: &Design, b: &Design) -> bool { let (p, q) = (a.size.cost(), b.size.cost()); p < q - 0.01 || (p < q + 0.01 && length(a) < length(b) - 1.0) }
pub fn tidy(d: &Design) -> Design {
    let mut best = d.clone(); if d.nodes.len() > 150 || d.net.is_some() { return best; } let far = Instant::now() + Duration::from_secs(20); let mut cost = (d.size.cost(), length(d));
    for _ in 0..6 {
        let mut better = false;
        for k in 0..best.nodes.len() {
            let pin = best.nodes[k].kind.is_pin(); let all = stack(&best, k); let mut sets = vec![(vec![k], true)]; if all[0] == k && all.len() > 1 { sets.push((all, false)); }
            for (set, single) in sets { let m = Mover::with(best.clone(), &set, vec![]); let mut hard = usize::MAX; let mut now = best.clone();
                let list: Vec<([f64; 2], u8, bool)> = if pin { let mut v = vec![]; for x in [100.0, 200.0, 300.0, 400.0] { v.push(([x * -outward(best.nodes[k].kind), 0.0], 0, false)); } for y in [100.0, 200.0, 400.0] { v.extend([([0.0, y], 0, false), ([0.0, -y], 0, false)]); } v }
                    else if single { (0..4).flat_map(|t| [([0.0; 2], t, true), ([0.0; 2], t, false)]).filter(|x| x.1 > 0 || x.2).collect() } else { [100.0, 300.0].iter().flat_map(|&s| [([s, 0.0], 0, false), ([-s, 0.0], 0, false), ([0.0, s], 0, false), ([0.0, -s], 0, false)]).collect() };
                let mut top: Option<(f64, f64, Design)> = None;
                for (by, turn, line) in list { for follow in if m.ends.is_empty() || line { &[false][..] } else { &[true, false] } { if let Ok(mut n) = m.at(&mut now, by, turn, line, *follow, 0.0, &mut hard, far) { let l = m.lines; frame(&mut n, l, true); let c = (n.size.cost(), length(&n)); let (a, b) = top.as_ref().map_or(cost, |t| (t.0, t.1)); if c.0 < a - 0.01 || (c.0 < a + 0.01 && c.1 < b - 1.0) { top = Some((c.0, c.1, n)); } } } }
                if let Some((a, b, n)) = top { cost = (a, b); best = n; better = true; }
            }
        }
        if !better { break; }
    }
    best.spots = d.spots.clone(); (best.size.w, best.size.h) = (d.size.w, d.size.h); if rules(&best).is_ok() { best } else { d.clone() }
}
pub fn settle(d: &mut Design) { let l = levels(d); frame(d, l, true); }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, layout::Options, solver::Input, tower};
    #[test]
    fn moving_keeps_every_rule() {
        for (a, b, least) in [(2, 2, 0.95), (4, 4, 0.9), (6, 4, 0.9), (3, 8, 0.9), (8, 8, 0.8)] {
            let d = tower::build(&Input { ins: a, outs: b, ..Default::default() }, &Options::default(), usize::MAX).unwrap(); let g = d.net.clone().unwrap(); let (mut good, mut all) = (0, 0); let mut seen = HashSet::new();
            for k in 0..d.nodes.len() { let s = stack(&d, k); if !seen.insert(s[0]) { continue; } let m = Mover::new(&d, &s);
                for by in [[100.0, 0.0], [-100.0, 0.0], [0.0, 200.0], [0.0, -400.0], [300.0, 300.0], [-900.0, 1200.0]] { all += 1;
                    match m.place(by, 0, Duration::from_secs(2)) { Ok((mut n, at)) => { good += 1; assert!((n.nodes[k].x - d.nodes[k].x - at[0]).abs() < 1.0 && (n.nodes[k].y - d.nodes[k].y - at[1]).abs() < 1.0); check::rules(&n).unwrap(); check::balance(&g, &n).unwrap(); settle(&mut n); check::rules(&n).unwrap(); let (lo, hi) = bounds(&n); assert!((lo[0] + hi[0]).abs() < 400.0); } Err((n, why)) => assert!(!why.is_empty() && n.nodes.len() == d.nodes.len()) } } }
            println!("{a} to {b}: {good} of {all} moves work"); assert!(good as f64 >= all as f64 * least, "{a} to {b}: only {good} of {all}");
        }
    }
    #[test]
    fn there_and_back() { let d = tower::build(&Input { ins: 4, outs: 4, ..Default::default() }, &Options::default(), usize::MAX).unwrap(); let k = d.nodes.iter().position(|n| n.kind.is_pin()).unwrap(); let s = stack(&d, k); assert_eq!(s.len(), 4); let t = Duration::from_secs(1); let (far, at) = Mover::new(&d, &s).place([-500.0, 0.0], 0, t).unwrap(); assert_eq!(at, [-500.0, 0.0]); let (back, _) = Mover::new(&far, &s).place([500.0, 0.0], 0, t).unwrap(); assert_eq!(back.nodes[k].x, d.nodes[k].x); assert_eq!(back.size.wide, d.size.wide); }
}
