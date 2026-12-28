use crate::layout::{DESIGNERS, DX, DY, Design, Item, Options, PEdge, PNode, Post, Seg, Size, Spots, Trace, V3};
use crate::solver::{Input, verify};
use crate::{Edge, Graph, Kind, Node, Tag, check};
use std::sync::Arc;

type P = [i32; 2];
type Rect = [i32; 4];
fn go(p: P, h: u8, k: i32) -> P { [p[0] + DX[(h & 3) as usize] * k, p[1] + DY[(h & 3) as usize] * k] }
fn along(p: P, q: P, h: u8) -> i32 { (q[0] - p[0]) * DX[(h & 3) as usize] + (q[1] - p[1]) * DY[(h & 3) as usize] }
fn rect(a: P, b: P, r: P) -> Rect { [a[0].min(b[0]) - r[0], a[1].min(b[1]) - r[1], a[0].max(b[0]) + r[0], a[1].max(b[1]) + r[1]] }
fn hit(a: &Rect, b: &Rect) -> bool { a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] }

type Trade = Vec<Vec<(usize, usize)>>;
#[derive(Clone)]
enum Part {
    Round { ways: usize, keep: usize, d: usize },
    Trade(Arc<Vec<Trade>>),
    Fan(usize),
    Gather(usize),
}
fn climb(t: &Trade) -> i32 { t.iter().flat_map(|r| r.iter().enumerate().map(|(z, x)| z.abs_diff(x.1))).max().unwrap_or(0) as i32 }
impl Part {
    fn half(&self) -> i32 { match self { Part::Round { ways: 3, .. } => 7, Part::Round { .. } => 5, _ => 2 } }
    fn stops(&self) -> Vec<i32> { match self { Part::Round { ways, d, .. } => vec![0, 4 + 3 * ((ways - 1) * d) as i32], Part::Fan(_) | Part::Gather(_) => vec![0], Part::Trade(t) => { let mut v = vec![0]; for s in t.iter() { v.push(v[v.len() - 1] + 4 + 3 * climb(s)); } v } } }
    fn length(&self) -> i32 { *self.stops().last().unwrap() }
}
#[derive(Clone)]
struct Spec { rows: Vec<(usize, i32)>, high: usize, parts: Vec<Part>, loops: usize, lines: (usize, usize) }
impl Spec {
    fn off(&self, k: usize, i: usize) -> i32 { let (n, gap) = self.rows[k]; (2 * i as i32 - n as i32 + 1) * gap / 2 }
    fn edge(&self, k: usize) -> i32 { self.off(k, self.rows[k].0 - 1) }
    fn half(&self, k: usize) -> i32 { self.edge(k).max(self.edge(k + 1)) + self.parts[k].half() }
    fn spot(&self, k: usize, c: P, h: u8, i: usize) -> P { go(c, h + 1, self.off(k, i)) }
    fn links(&self) -> Vec<Vec<(usize, usize, usize)>> {
        let (a, b) = (self.rows[0].0, self.rows[self.parts.len()].0); if self.loops == 0 { return vec![vec![]]; }
        if a == b { let (fill, ends) = (divide(self.lines.0, a), divide(self.lines.1, a)); let mut left = self.loops; let mut v = vec![]; for i in (0..a).rev() { let n = left.min(fill[i]).min(ends[i]); if n > 0 { v.push((i, i, n)); left -= n; } } return vec![v]; }
        vec![vec![(0, 0, self.loops)], vec![(b - 1, a - 1, self.loops)], vec![(0, a - 1, self.loops)], vec![(b - 1, 0, self.loops)]]
    }
}
const REACH: i32 = 54;
pub const MOST: usize = 324;
impl Spec { fn show(&self) -> String { self.parts.iter().map(|p| match p { Part::Round { ways, keep, d } => format!("{ways}/{keep}@{d}"), Part::Fan(w) => format!("F{w}"), Part::Gather(w) => format!("G{w}"), Part::Trade(t) => format!("T{:?}", t.iter().map(climb).collect::<Vec<_>>()) }).collect::<Vec<_>>().join(" ") } }
fn long(v: &[P]) -> i32 { v.windows(2).map(|w| (w[0][0] - w[1][0]).abs() + (w[0][1] - w[1][1]).abs()).sum() }
fn way(a: P, b: P) -> u8 { if b[0] > a[0] { 0 } else if b[0] < a[0] { 2 } else if b[1] > a[1] { 1 } else { 3 } }
fn stopovers(path: Vec<P>) -> Vec<Vec<P>> {
    if long(&path) <= REACH { return vec![path]; } let i = (0..path.len() - 1).max_by_key(|&i| long(&path[i..i + 2])).unwrap(); let (a, b) = (path[i], path[i + 1]); let m = go(a, way(a, b), long(&[a, b]) / 2);
    let mut one = path[..=i].to_vec(); one.push(m); let mut two = vec![m]; two.extend(&path[i + 1..]); let mut v = stopovers(one); v.extend(stopovers(two)); v
}

fn bends(p: P, h: u8, q: P, e: u8, a: i32, b: i32) -> Option<Vec<P>> {
    let (f, side) = (along(p, q, h), along(p, q, h + 1));
    match (e + 4 - h) & 3 { 0 => (side == 0 && f > 0).then(Vec::new), 2 => { if side.abs() < 4 { return None; } let u = a.max(f + b); let t = go(p, h, u); Some(vec![t, go(t, h + 1, side)]) }, _ => (f >= a && along(p, q, e) >= b).then(|| vec![go(p, h, f)]) }
}
fn lanes(p: P, mid: &[P], q: P) -> Vec<Rect> { let mut v = vec![]; let mut at = p; for &t in mid.iter().chain([&q]) { v.push(rect(at, t, [1, 1])); at = t; } v }
fn between(p: P, h: u8, mid: &[P], q: P, e: u8) -> Vec<Rect> { let (a, b) = (go(p, h, 3), go(q, e, -3)); if mid.is_empty() && along(a, b, h) <= 0 { return vec![]; } lanes(a, mid, b) }

type Back = (usize, usize, usize, Vec<Vec<P>>);
struct Fold { spec: Arc<Spec>, at: Vec<(P, u8)>, hops: Vec<Vec<Vec<P>>>, pins_in: Vec<(P, Vec<P>)>, pins_out: Vec<(P, Vec<P>)>, back: Vec<Back>, rank: f64 }
struct Folder { spec: Arc<Spec>, limit: f64, best: f64, left: u32, out: Vec<Fold> }
fn spread(taken: &[Rect]) -> (i32, i32, i32, i32) { (taken.iter().map(|t| t[0]).min().unwrap(), taken.iter().map(|t| t[1]).min().unwrap(), taken.iter().map(|t| t[2]).max().unwrap(), taken.iter().map(|t| t[3]).max().unwrap()) }
impl Folder {
    fn end(&self, k: usize, at: (P, u8)) -> P { go(at.0, at.1, self.spec.parts[k].length()) }
    fn area(&self, k: usize, at: (P, u8)) -> Rect { let w = self.spec.half(k); rect(at.0, self.end(k, at), if at.1 % 2 == 0 { [2, w] } else { [w, 2] }) }
    fn join(&self, k: usize, j: usize, m: P, h: u8, s: P, e: u8, space: i32) -> Option<Vec<Vec<P>>> {
        let (sp, turn) = (&self.spec, (e + 4 - h) & 3); let left = along(m, s, h + 1) > 0; let n = sp.rows[k].0;
        (0..n).map(|i| { let rank = if turn != 2 { 0 } else if left { n - 1 - i } else { i }; let a = 4 + space * rank as i32; bends(sp.spot(k, m, h, i), h, sp.spot(j, s, e, i), e, a, a) }).collect()
    }
    fn next(&mut self, at: &mut Vec<(P, u8)>, hops: &mut Vec<Vec<Vec<P>>>, taken: &mut Vec<Rect>) {
        if self.left == 0 { return; } self.left -= 1;
        let (x0, y0, x1, y1) = spread(taken); let (w, d) = ((x1 - x0) as f64, (y1 - y0) as f64); if w.max(d) > self.limit || Size::real(self.spec.high as i32, w, d).cost() > self.best * 1.15 { return; }
        let k = at.len(); if k == self.spec.parts.len() { self.finish(at, hops, taken); return; }
        let h = at[k - 1].1; let m = self.end(k - 1, at[k - 1]); let (was, wide, far) = (self.spec.half(k - 1), self.spec.half(k), self.spec.edge(k) + 4); let plain = matches!(self.spec.parts[k - 1], Part::Fan(_)) || matches!(self.spec.parts[k], Part::Gather(_));
        let mut to = vec![(go(m, h, 4), h)]; if !plain { for t in [h + 1, h + 3] { let t = t & 3; to.push((go(m, t, was + wide), (h + 2) & 3)); to.push((go(go(m, h, far), t, far.max(was + 2)), t)); to.push((go(go(m, h, far.max(wide + 2)), t, far), t)); } }
        for (s, e) in to {
            let area = self.area(k, (s, e)); if taken.iter().any(|t| hit(t, &area)) { continue; } let Some(b) = self.join(k, k, m, h, s, e, 2) else { continue };
            if b.iter().enumerate().any(|(i, b)| { let mut v = vec![self.spec.spot(k, m, h, i)]; v.extend(b); v.push(self.spec.spot(k, s, e, i)); long(&v) > REACH }) { continue; }
            let way: Vec<Rect> = b.iter().enumerate().flat_map(|(i, b)| between(self.spec.spot(k, m, h, i), h, b, self.spec.spot(k, s, e, i), e)).collect();
            if way.iter().any(|x| hit(x, &area) || taken.iter().any(|t| hit(t, x))) { continue; }
            let n = taken.len(); taken.push(area); taken.extend(way); at.push((s, e)); hops.push(b); self.next(at, hops, taken); at.pop(); hops.pop(); taken.truncate(n);
        }
    }
    fn finish(&mut self, at: &[(P, u8)], hops: &[Vec<Vec<P>>], taken: &[Rect]) {
        let sp = self.spec.clone(); let last_k = sp.parts.len(); let (rows, exits) = (0..sp.rows[0].0, 0..sp.rows[last_k].0); let fan = matches!(sp.parts[last_k - 1], Part::Fan(_)); let ((a, ah), last) = (at[0], at[at.len() - 1]); let (z, zh) = (self.end(at.len() - 1, last), last.1); let free = |v: &[Rect]| !v.iter().any(|x| taken.iter().any(|t| hit(t, x)));
        let mut all = taken.to_vec(); let mut back: Vec<Back> = vec![]; let mut busy: Vec<(usize, Rect)> = vec![];
        if fan && zh != 0 { return; }
        if sp.loops > 0 {
            let from = if fan { go(z, zh, 4) } else { z }; let nest = if sp.rows[0].0 == sp.rows[last_k].0 { self.join(last_k, 0, from, zh, a, ah, 4) } else { None };
            let same = sp.rows[0].0 == sp.rows[last_k].0;
            let found = sp.links().into_iter().find_map(|links| {
                let ends: Vec<(P, P)> = links.iter().map(|l| (sp.spot(last_k, from, zh, l.0), sp.spot(0, a, ah, l.1))).collect();
                let mut options: Vec<Vec<Vec<P>>> = vec![]; if same { if let Some(b) = &nest { options.push(links.iter().map(|l| b[l.0].clone()).collect()); } } else if let Some(b) = bends(ends[0].0, zh, ends[0].1, ah, 4, 4) { options.push(vec![b]); }
                if zh == ah { for w in 3..sp.edge(0).max(sp.edge(last_k)) + 80 { for side in [1u8, 3] { options.push(links.iter().zip(&ends).map(|(l, &(p, q))| { let r = if !same { 0 } else if side == 1 { sp.rows[0].0 - 1 - l.0 } else { l.0 } as i32 * 4; let (t, u) = (go(p, zh, 4 + r), go(q, ah, -4 - r)); let y = go(go(from, zh, 4 + r), zh + side, w + r); let c = if zh % 2 == 0 { [u[0], y[1]] } else { [y[0], u[1]] }; vec![t, y, c, u] }).collect()); } } }
                'next: for option in options {
                    let (mut out, mut v) = (vec![], vec![]);
                    for ((&(i, j, n), &(p, q)), mid) in links.iter().zip(&ends).zip(&option) {
                        let mut path = vec![p]; path.extend(mid); path.push(q); if path.len() > 3 && path.windows(2).any(|w| long(w) < 4) { continue 'next; }
                        let (x, y) = (go(p, zh, 3), go(q, ah, -3)); let mut rects = vec![]; if !(mid.is_empty() && along(x, y, zh) <= 0) { let mut at = x; for &t in mid.iter().chain([&y]) { rects.push(rect(at, t, if way(at, t) % 2 == 0 { [i32::from(at != x) * 2, 2] } else { [2, i32::from(at != x) * 2] })); at = t; } if let Some(l) = rects.last_mut() { *l = rect(mid.last().copied().unwrap_or(x), y, if ah % 2 == 0 { [0, 2] } else { [2, 0] }); } }
                        if fan { rects.push(rect(p, p, [2, 2])); } if !free(&rects) { continue 'next; }
                        let mut runs = if mid.len() > 2 { let m = go(path[2], way(path[2], path[3]), long(&path[2..4]) / 2); let mut v = stopovers(vec![path[0], path[1], path[2], m]); v.extend(stopovers([&[m], &path[3..]].concat())); v } else { stopovers(path) };
                        if fan { runs.insert(0, vec![sp.spot(last_k, z, zh, i), p]); } v.extend(rects.into_iter().map(|x| (n, x))); out.push((i, j, n, runs));
                    }
                    let own = |start: bool, r: usize| links.iter().find(|l| (if start { l.1 } else { l.0 }) == r).map_or(0, |l| l.2);
                    let shut = |start: bool, r: usize| { let (s, h, k) = if start { (sp.spot(0, a, ah, r), ah, -1) } else { (sp.spot(last_k, z, zh, r), zh, 1) }; let x = rect(go(s, h, 3 * k), go(s, h, (9 + 4 * sp.rows[0].0 as i32) * k), if h % 2 == 0 { [0, 1] } else { [1, 0] }); v.iter().any(|(n, y): &(usize, Rect)| *n > own(start, r) && hit(&x, y)) };
                    if rows.clone().any(|r| shut(true, r)) || exits.clone().any(|r| shut(false, r)) { continue; }
                    return Some((out, v));
                } None });
            let Some((b, v)) = found else { return }; all.extend(v.iter().map(|x| x.1)); busy = v; back = b;
        }
        let clear = |v: &[(usize, Rect)], start: bool| v.iter().all(|(i, x)| { let own = back.iter().find(|b| (if start { b.1 } else { b.0 }) == *i).map_or(0, |b| b.2); !busy.iter().any(|(n, y)| *n > own && hit(x, y)) }); let plain = |v: &[(usize, Rect)]| v.iter().map(|x| x.1).collect::<Vec<_>>();
        let (x0, _, x1, _) = spread(&all); let (lo, hi) = (x0 - 1, x1 + 1); let order = |n: usize, i: usize, turn: u8| if turn == 1 { n - 1 - i } else { i } as i32; let rank = |i: usize, turn: u8| order(sp.rows[0].0, i, turn); let rank_out = |i: usize, turn: u8| order(sp.rows[last_k].0, i, turn);
        let ways = |k: i32| -> Option<Vec<(P, Vec<P>)>> { rows.clone().map(|i| { let s = sp.spot(0, a, ah, i); match ah { 0 => Some((s, vec![])), 2 => None, h => { let t = go(s, h, -k - 2 * rank(i, h)); Some((t, vec![t])) } } }).collect() };
        let Some((pins_in, lane_in)) = [4, 6, 8].iter().filter_map(|&k| ways(k)).find_map(|v| { let x = v.iter().map(|p| p.0[0] - 3).min().unwrap().min(lo); let pins: Vec<_> = v.into_iter().map(|(t, mid)| ([x, t[1]], mid)).collect(); let l: Vec<(usize, Rect)> = pins.iter().enumerate().flat_map(|(i, (p, mid))| lanes(*p, mid, go(sp.spot(0, a, ah, i), ah, -3)).into_iter().map(move |x| (i, x))).collect(); (free(&plain(&l)) && clear(&l, true)).then(|| (pins, plain(&l))) }) else { return };
        let mut ends: Vec<Vec<Vec<P>>> = vec![]; match zh { 0 => ends.push(vec![vec![]; exits.len()]), 2 => for w in 0..50 { for side in [1u8, 3] { ends.push(exits.clone().map(|i| { let m = sp.spot(last_k, z, 2, i); let r = if side == 3 { rank_out(i, 1) } else { rank_out(i, 3) }; let t = go(m, 2, 4 + 2 * r); let y = go(z, side, sp.half(at.len() - 1) + 1 + w + 2 * r); vec![t, [t[0], y[1]]] }).collect()); } }, h => for k in [4, 6, 8] { ends.push(exits.clone().map(|i| vec![go(sp.spot(last_k, z, h, i), h, k + 2 * rank_out(i, 4 - h))]).collect()); } }
        let Some((pins_out, lane_out)) = ends.into_iter().find_map(|v| { let x = v.iter().flatten().map(|t| t[0] + 3).max().unwrap_or(hi).max(hi); let pins: Vec<_> = v.into_iter().enumerate().map(|(i, mid)| ([x, mid.last().map_or(sp.spot(last_k, z, zh, i)[1], |t| t[1])], mid)).collect(); let l: Vec<(usize, Rect)> = pins.iter().enumerate().flat_map(|(i, (p, mid))| lanes(go(sp.spot(last_k, z, zh, i), zh, 3), mid, *p).into_iter().map(move |x| (i, x))).collect(); let (tagged, l) = (l.clone(), plain(&l)); (free(&l) && clear(&tagged, false) && !l.iter().any(|x| lane_in.iter().any(|y| hit(x, y)))).then_some((pins, l)) }) else { return };
        let far = |s: P, mid: &[P], e: P| { let mut v = vec![s]; v.extend(mid); v.push(e); long(&v) > REACH }; if pins_in.iter().enumerate().any(|(i, (p, m))| far(*p, m, sp.spot(0, a, ah, i))) || pins_out.iter().enumerate().any(|(i, (p, m))| far(sp.spot(last_k, z, zh, i), m, *p)) { return; }
        all.extend(lane_in); all.extend(lane_out); let (x0, y0, x1, y1) = spread(&all); let (wide, deep) = ((x1.max(pins_out[0].0[0]) - x0.min(pins_in[0].0[0])) as f64, (y1 - y0) as f64); if wide.max(deep) > self.limit { return; }
        let rank = Size::real(sp.high as i32, wide, deep).cost(); self.best = self.best.min(rank); self.out.push(Fold { spec: sp, at: at.to_vec(), hops: hops.to_vec(), pins_in, pins_out, back, rank });
    }
}

struct Made { g: Graph, d: Design, tier: u8 }
impl Made {
    fn node(&mut self, kind: Kind, label: String, p: P, z: usize, h: u8) -> usize {
        let (x, y, z) = (p[0] as f64 * 100.0, p[1] as f64 * 100.0, 100.0 + z as f64 * 200.0); let end = kind.is_pin().then_some([x, y, z]); let x = x + match kind { Kind::In => -100.0, Kind::Out => 100.0, _ => 0.0 };
        self.g.nodes.push(Node { kind, rate: 0.0, label: label.clone() }); self.d.nodes.push(PNode { kind, rate: 0.0, label, x, y, z, rot: if kind.is_pin() { 0 } else { h }, end }); self.g.nodes.len() - 1
    }
    fn belt(&mut self, from: usize, da: u8, mid: &[P], to: usize, sb: u8, looped: bool) -> Option<()> {
        let mid: Vec<[f64; 2]> = mid.iter().map(|t| t.map(|v| v as f64 * 100.0)).collect(); let item = trace(port(&self.d.nodes[from], da), &mid, port(&self.d.nodes[to], sb), None)?;
        self.g.edges.push(Edge { from, to, rate: 0.0, tag: Tag::None, looped, tier: self.tier }); self.d.edges.push(PEdge { from, to, rate: 0.0, tag: Tag::None, looped, tier: self.tier, da, sb, items: vec![item] }); Some(())
    }
}
pub(crate) fn port(n: &PNode, s: u8) -> V3 { n.end.unwrap_or([n.x + DX[s as usize] as f64 * 100.0, n.y + DY[s as usize] as f64 * 100.0, n.z]) }
pub(crate) fn trace(a: V3, mid: &[[f64; 2]], b: V3, climb: Option<usize>) -> Option<Item> {
    let up = b[2] - a[2]; let mut p: Vec<V3> = vec![a]; p.extend(mid.iter().map(|t| [t[0], t[1], a[2]])); p.push(b); let n = p.len() - 1;
    let head = |i: usize| -> u8 { let (dx, dy) = (p[i + 1][0] - p[i][0], p[i + 1][1] - p[i][1]); if dx > 1.0 { 0 } else if dx < -1.0 { 2 } else if dy > 0.0 { 1 } else { 3 } };
    let step = |q: V3, h: u8, k: f64, z: f64| [q[0] + DX[h as usize] as f64 * k, q[1] + DY[h as usize] as f64 * k, z];
    let trim = |i: usize| (if i > 0 { 200.0 } else { 100.0 }, if i + 1 < n { 200.0 } else { 100.0 }); let flat = |i: usize| (p[i + 1][0] - p[i][0]).abs() + (p[i + 1][1] - p[i][1]).abs() - trim(i).0 - trim(i).1;
    let climb = match climb { Some(i) => i, None if n == 3 => 1, None => (0..n).max_by(|&i, &j| flat(i).total_cmp(&flat(j)))? }; if up.abs() > 1.0 && flat(climb) < up.abs() * 1.5 - 1.0 { return None; }
    let mut t = Trace { segs: vec![], cur: a }; let mut z = a[2];
    for i in 0..n { let h = head(i); if i > 0 { t.to(step(p[i], h, 200.0, z), Seg::Arc, head(i - 1), h); }
        if i == climb && up.abs() > 1.0 { t.to(step(p[i], h, trim(i).0, z), Seg::Line, h, h); z = b[2]; t.to(step(p[i + 1], h, -trim(i).1, z), Seg::Ramp, h, h); }
        t.to(if i + 1 < n { step(p[i + 1], h, -200.0, z) } else { b }, Seg::Line, h, h); }
    if t.segs.is_empty() { return None; } Some(t.belt())
}

fn divide(total: usize, rows: usize) -> Vec<usize> { (0..rows).map(|i| (total + i) / rows).collect() }

type End = (usize, u8, Vec<P>);
fn make(f: &Fold, inp: &Input) -> Option<(Graph, Design)> {
    let sp = &*f.spec; let (n, m, k_last) = (inp.ins, inp.outs, sp.parts.len()); let (rows, exits) = (sp.rows[0].0, sp.rows[k_last].0); let mut b = Made { g: Graph::default(), d: Design::default(), tier: inp.max_tier as u8 };
    let (mut loops_in, mut loops_out) = (vec![0; rows], vec![0; exits]); for (i, j, n, _) in &f.back { loops_out[*i] = *n; loops_in[*j] = *n; }
    let (fill, outs) = (divide(n + sp.loops, rows), divide(m + sp.loops, exits)); if (0..rows).any(|i| fill[i] < loops_in[i] || fill[i] == 0 || fill[i] > sp.high) || (0..exits).any(|i| outs[i] < loops_out[i]) { return None; }
    let mut pins = vec![vec![]; rows]; let mut c = 0; for i in 0..rows { for z in loops_in[i]..fill[i] { c += 1; pins[i].push(b.node(Kind::In, format!("Input {c}"), f.pins_in[i].0, z, 0)); } }
    let mut ends = vec![vec![]; exits]; let mut c = 0; for i in 0..exits { for z in loops_out[i]..outs[i] { c += 1; ends[i].push(b.node(Kind::Out, format!("Output {c}"), f.pins_out[i].0, z, 0)); } }
    let mut last: Vec<Vec<End>> = vec![]; let mut first: Vec<Vec<End>> = vec![]; let mut have = fill;
    for (k, part) in sp.parts.iter().enumerate() {
        let (c, h) = f.at[k]; let (back, left, right) = ((h + 2) & 3, (h + 1) & 3, (h + 3) & 3); let stops = part.stops(); let spot = |i: usize, j: usize| go(sp.spot(k, c, h, i), h, stops[j]); let straight = |v: &[Vec<usize>], side: u8| -> Vec<Vec<End>> { v.iter().map(|r| r.iter().map(|&x| (x, side, vec![])).collect()).collect() };
        let mut enter = |b: &mut Made, to: Vec<Vec<End>>| -> Option<()> { for i in 0..to.len() { if k == 0 { for (q, &x) in pins[i].iter().enumerate() { let t = &to[i][loops_in[i] + q]; b.belt(x, 0, &[&f.pins_in[i].1[..], &t.2].concat(), t.0, t.1, false)?; } } else { for (q, x) in last[i].iter().enumerate() { let t = &to[i][q]; b.belt(x.0, x.1, &[&x.2[..], &f.hops[k - 1][i], &t.2].concat(), t.0, t.1, false)?; } } } if k == 0 { first = to; } Some(()) };
        let rows = sp.rows[k].0;
        match part {
            Part::Round { ways, keep, d } => {
                let (ways, keep, d) = (*ways, *keep, *d); let group = ways * d; let s: Vec<Vec<usize>> = (0..rows).map(|i| (0..have[i]).map(|z| b.node(Kind::Split, String::new(), spot(i, 0), z, h)).collect()).collect(); enter(&mut b, straight(&s, back))?; let mut t = vec![];
                for i in 0..rows {
                    if keep < ways && have[i] != group { return None; } have[i] = if keep < ways { keep * d } else { have[i].div_ceil(group) * group }; let r: Vec<usize> = (0..have[i]).map(|z| b.node(Kind::Merge, String::new(), spot(i, 1), z, h)).collect();
                    for (z, &x) in s[i].iter().enumerate() { let at = z / d % ways; let base = z - at * d;
                        for to in 0..keep { let y = r[base + to * d]; if to == at { b.belt(x, h, &[], y, back, false)?; continue; }
                            let up = (to + ways - at) % ways == 1 && (ways == 3 || to > at); let side = if up { left } else { right }; let lane = if to.abs_diff(at) == 1 { 4 } else { 6 };
                            b.belt(x, side, &[go(spot(i, 0), side, lane), go(spot(i, 1), side, lane)], y, side, false)?; } }
                    t.push(r);
                }
                last = straight(&t, h);
            }
            Part::Trade(steps) => {
                if have.iter().any(|x| *x != have[0] || x % rows != 0) { return None; } let gap = sp.rows[k].1; let go_to = |j: usize, i: usize, z: usize| { let (r, q) = steps[j][i][z % rows]; (r, z - z % rows + q) }; let side = |i: usize, r: usize| if r == i { h } else if r > i { left } else { right };
                let stacks: Vec<Vec<Vec<usize>>> = (0..=steps.len()).map(|j| (0..rows).map(|i| (0..have[i]).map(|z| { let rot = if j < steps.len() { side(i, go_to(j, i, z).0) } else { h }; b.node(Kind::Merge, String::new(), spot(i, j), z, rot) }).collect()).collect()).collect(); enter(&mut b, straight(&stacks[0], back))?;
                for j in 0..steps.len() { for i in 0..rows { for z in 0..have[i] { let (r, q) = go_to(j, i, z); let (x, y) = (stacks[j][i][z], stacks[j + 1][r][q]); if r == i { b.belt(x, h, &[], y, back, false)?; continue; }
                    let (s, lane) = (side(i, r), if r > i { 6 } else { gap - 4 }); b.belt(x, s, &[go(spot(i, j), s, lane), go(spot(i, j + 1), s, lane)], y, (s + 2) & 3, false)?; } } }
                last = straight(stacks.last()?, h);
            }
            Part::Fan(w) => {
                let s: Vec<Vec<usize>> = (0..rows).map(|i| (0..have[i]).map(|z| b.node(Kind::Split, String::new(), spot(i, 0), z, h)).collect()).collect(); enter(&mut b, straight(&s, back))?;
                last = (0..rows * w).map(|i| { let (from, to) = (sp.off(k, i / w), sp.off(k + 1, i)); s[i / w].iter().map(|&x| if to == from { (x, h, vec![]) } else { (x, if to > from { left } else { right }, vec![go(c, h + 1, to)]) }).collect() }).collect(); have = (0..rows * w).map(|i| have[i / w]).collect();
            }
            Part::Gather(w) => {
                if have.iter().any(|x| *x != have[0]) { return None; } let t: Vec<Vec<usize>> = (0..rows / w).map(|i| (0..have[0]).map(|z| b.node(Kind::Merge, String::new(), sp.spot(k + 1, c, h, i), z, h)).collect()).collect();
                enter(&mut b, (0..rows).map(|i| { let (from, to) = (sp.off(k, i), sp.off(k + 1, i / w)); t[i / w].iter().map(|&x| if to == from { (x, back, vec![]) } else { (x, if from > to { left } else { right }, vec![spot(i, 0)]) }).collect() }).collect())?; have.truncate(rows / w); last = straight(&t, h);
            }
        }
    }
    if (0..exits).any(|i| last[i].len() != outs[i]) { return None; }
    for i in 0..exits { for (q, &x) in ends[i].iter().enumerate() { let l = &last[i][loops_out[i] + q]; b.belt(l.0, l.1, &[&l.2[..], &f.pins_out[i].1].concat(), x, 2, false)?; } }
    for (i, j, n, runs) in &f.back { for q in 0..*n { let mut at = last[*i][q].clone(); for (r, run) in runs.iter().enumerate() { let e = run.len() - 1; let mid = [&at.2[..], &run[1..e]].concat(); if r + 1 == runs.len() { let t = &first[*j][q]; b.belt(at.0, at.1, &[&mid[..], &t.2].concat(), t.0, t.1, true)?; } else { let w = way(run[e - 1], run[e]); let x = b.node(Kind::Merge, String::new(), run[e], q, w); b.belt(at.0, at.1, &mid, x, (w + 2) & 3, true)?; at = (x, w, vec![]); } } } }
    let Made { mut g, mut d, .. } = b; g.belts = inp.full(); g.total = inp.total(); let flow = match verify(&g, g.belts) { Ok(f) => f, Err(e) => { if std::env::var_os("BALANCER_WHY").is_some() { eprintln!("tower: {e}"); } return None } };
    for ((e, p), x) in g.edges.iter_mut().zip(&mut d.edges).zip(flow) { e.rate = x; p.rate = x; }
    Some((g, d))
}
fn dress(g: &mut Graph, d: &mut Design, lines: usize) {
    frame(d, lines, true);
    for x in &mut g.nodes { x.rate = 0.0; } for e in &g.edges { g.nodes[e.to].rate += e.rate; } let ins = g.nodes.iter().filter(|n| n.kind == Kind::In).count() as f64; for (x, p) in g.nodes.iter_mut().zip(&mut d.nodes) { if x.kind == Kind::In { x.rate = g.total / ins; } p.rate = x.rate; }
}

fn trades(rows: usize) -> Option<Arc<Vec<Trade>>> {
    let line = include_str!("trades.txt").lines().find_map(|l| l.strip_prefix(&format!("{rows} ")))?;
    let steps = line.split(' ').map(|step| { let mut t: Trade = (0..rows).map(|i| (0..rows).map(|z| (i, z)).collect()).collect(); for swap in step.split(',') { let mut n = swap.split(':').filter_map(|x| x.parse::<usize>().ok()); if let (Some(a), Some(x), Some(y)) = (n.next(), n.next(), n.next()) { t[a][x] = (a + 1, y); t[a + 1][y] = (a, x); } } t }).collect(); Some(Arc::new(steps))
}

fn orders(k: usize, inp: &Input) -> Vec<Vec<usize>> { if k == 1 { return vec![vec![]]; } let mut out = vec![]; for w in [2, 3] { if k % w == 0 && (if w == 2 { inp.split2 } else { inp.split3 && inp.merge3 }) { for mut o in orders(k / w, inp) { o.insert(0, w); out.push(o); } } } out }
fn specs(inp: &Input, high: usize) -> Vec<Spec> {
    let (n, m) = (inp.ins, inp.outs); let mut out: Vec<(usize, Spec)> = vec![]; let three = inp.split3 && inp.merge3; let mut traded: std::collections::HashMap<usize, Option<Arc<Vec<Trade>>>> = Default::default();
    let mut less: Vec<(Vec<(usize, usize)>, usize, usize)> = vec![(vec![], 1, 1)]; for k in 0..4 { let mut more = vec![]; for (v, a, b) in &less { if v.len() == k { for (w, c) in [(2, 1), (3, 1), (3, 2)] { if (w == 2 && inp.split2) || (w == 3 && three) { let mut v = v.clone(); v.push((w, c)); more.push((v, a * c, b * w)); } } } } less.extend(more); }
    let mix = |order: &[usize]| { let mut d = 1; order.iter().map(|w| { let p = Part::Round { ways: *w, keep: *w, d }; d *= w; p }).collect::<Vec<_>>() };
    let mut add = |parts: Vec<Part>, rows: Vec<(usize, i32)>, high: usize, loops: usize| { let sp = Spec { rows, high, parts, loops, lines: (n + loops, m + loops) }; let area: i32 = (0..sp.parts.len()).map(|k| (sp.parts[k].length() + 4) * 2 * sp.half(k)).sum(); out.push((area as usize, sp)); };
    let wide = |parts: &[Part]| 2 * parts.iter().map(Part::half).max().unwrap_or(5).max(5);
    for tall in 1..=high { for one in orders(tall, inp) { for rows in 2..=n.max(m) + 1 {
        if tall >= n && tall * rows >= m && tall * rows - m <= tall - n { for fans in orders(rows, inp) { let mut gap = if fans[fans.len() - 1] == 2 { 8 } else { 4 }; let mut at = rows; let mut list = vec![(at, gap)]; for w in fans.iter().rev() { at /= w; gap *= *w as i32; list.push((at, gap)); }
            let mut parts = mix(&one); let k = parts.len(); parts.extend(fans.iter().map(|w| Part::Fan(*w))); let start = list[list.len() - 1]; list.extend(vec![start; k]); list.reverse(); add(parts, list, tall, tall * rows - m); } }
        if tall >= 2 && tall * rows >= n && n >= rows && tall * (rows / 3) < n { for (cut, a, b) in &less { if tall * a % b != 0 || tall * a / b < m { continue; } let loops = tall * a / b - m; if loops * 2 > tall * a / b || loops + n > tall * rows || (n + loops) / rows < loops { continue; }
            for sets in orders(rows, inp) { let mut parts = mix(&one); let mut gap = wide(&parts); let mut at = rows; let mut list = vec![(at, gap); parts.len() + 1]; for w in &sets { at /= w; gap *= *w as i32; list.push((at, gap)); parts.push(Part::Gather(*w)); }
                let mut cur = tall; let mut fine = true; for (w, c) in cut { if cur % w != 0 { fine = false; break; } parts.push(Part::Round { ways: *w, keep: *c, d: cur / w }); cur = cur / w * c; list.push((at, gap)); } if fine { add(parts, list, tall, loops); } } } }
    } } }
    for lines in n.max(2)..=(3 * n.max(m)).max(4) { let whole = orders(lines, inp); if whole.is_empty() { continue; }
        for (cut, a, b) in &less { if lines * a % b != 0 { continue; } let ends = lines * a / b; if ends < m || ends - m > lines - n || (ends - m) * 2 > ends { continue; } let loops = ends - m;
            for rows in 1..=lines / 2 { if lines % rows != 0 { continue; } let tall = lines / rows; if tall > high || (rows > 1 && (tall % rows != 0 || rows > 18)) || rows > n.min(m) { continue; } if ends % rows != 0 { continue; }
                let trade = if rows > 1 { match traded.entry(rows).or_insert_with(|| trades(rows)) { Some(t) => Some(t.clone()), None => continue } } else { None };
                for one in orders(tall, inp) { for two in orders(rows, inp) {
                    let mut parts = vec![]; let mut d = 1; for w in &one { parts.push(Part::Round { ways: *w, keep: *w, d }); d *= w; }
                    if let Some(t) = &trade { parts.push(Part::Trade(t.clone())); let mut d = 1; for w in &two { parts.push(Part::Round { ways: *w, keep: *w, d }); d *= w; } }
                    let mut cur = tall; let mut skip = 0; if rows == 1 && let (Some((w, c)), Some(Part::Round { ways, keep, .. })) = (cut.first(), parts.last_mut()) && w == ways { *keep = *c; cur = cur * c / w; skip = 1; }
                    let mut fine = true; for (w, c) in &cut[skip..] { if cur % w != 0 { fine = false; break; } parts.push(Part::Round { ways: *w, keep: *c, d: cur / w }); cur = cur / w * c; } if !fine { continue; }
                    if parts.iter().any(|p| matches!(p, Part::Round { ways, d, .. } if (ways - 1) * d > 13)) { continue; }
                    let list = vec![(rows, wide(&parts)); parts.len() + 1]; add(parts, list, tall, loops);
                } } } } }
    out.sort_by_key(|x| x.0); let least = out.first().map_or(0, |x| x.0); out.into_iter().take_while(|x| x.0 <= least * 5 / 2).take(40).map(|x| x.1).collect()
}
pub fn build(inp: &Input, o: &Options, most: usize) -> Option<Arc<Design>> {
    if !o.ramps || inp.ins == 0 || inp.outs < 1 || inp.ins.max(inp.outs) < 2 || inp.ins.max(inp.outs) > MOST { return None; } let high = o.max_layers.min(o.designer.map_or(23, |i| DESIGNERS[i].max_l)) as usize; let limit = o.designer.map_or(f64::INFINITY, |i| DESIGNERS[i].m);
    let mut folds: Vec<Fold> = vec![]; let mut best = f64::INFINITY; let list = specs(inp, high);
    for sp in list { let sp = Arc::new(sp); for h in [0, 1, 3] { let mut f = Folder { spec: sp.clone(), limit, best, left: 4000, out: vec![] }; let a = ([0, 0], h); let area = f.area(0, a); f.next(&mut vec![a], &mut vec![], &mut vec![area]); best = f.best; if std::env::var_os("BALANCER_WHY").is_some() { eprintln!("spec {}x{} [{}] loops {} h{h}: {} folds, {} left", sp.rows[0].0, sp.high, sp.show(), sp.loops, f.out.len(), f.left); } folds.append(&mut f.out); } }
   
    folds.sort_by(|a, b| a.rank.total_cmp(&b.rank)); let why = std::env::var_os("BALANCER_WHY").is_some();
    for f in folds.iter().take(300) {
        let Some((mut g, mut d)) = make(f, inp) else { if why { eprintln!("tower: {} x {} lines can't be made", f.spec.rows[0].0, f.spec.high); } continue }; if g.parts() > most { continue; }
       
        dress(&mut g, &mut d, f.spec.high); let r = check::rules(&d); let r = r.and_then(|_| check::balance(&g, &d));
        if let Err(e) = r { if why { eprintln!("tower: {} x {} [{}] gap {} loops {}, {} x {} m: {e}", f.spec.rows[0].0, f.spec.high, f.spec.show(), f.spec.rows[0].1, f.spec.loops, d.size.wide, d.size.deep); } continue; }
        if o.designer.is_some() && d.size.wide.max(d.size.deep) > limit { continue; } d.net = Some(Arc::new(g)); return Some(Arc::new(d));
    }
    None
}
pub(crate) fn frame(d: &mut Design, lines: usize, centre: bool) -> [f64; 2] {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]); let mut add = |p: [f64; 2], r: [f64; 2]| for k in 0..2 { lo[k] = lo[k].min(p[k] - r[k]); hi[k] = hi[k].max(p[k] + r[k]); };
    for n in &d.nodes { match n.end { Some(e) => add([e[0], e[1]], [50.0, 100.0]), None => add([n.x, n.y], [200.0, 200.0]) } } for e in &d.edges { if let Some(Item::Belt { pts, .. }) = e.items.first() { for w in pts.windows(2) { let (a, b) = (w[0].p, w[1].p); add([a[0], a[1]], [0.0; 2]); let s = |k: usize| if (a[1 - k] - b[1 - k]).abs() > 1.0 { 100.0 } else { 0.0 }; add([a[0], a[1]], [s(0), s(1)]); add([b[0], b[1]], [s(0), s(1)]); } } }
    let real = [0, 1].map(|k| (lo[k] + hi[k]) / 2.0); let mid = if centre { real } else { [0.0; 2] }; for n in &mut d.nodes { n.x -= mid[0]; n.y -= mid[1]; if let Some(e) = &mut n.end { e[0] -= mid[0]; e[1] -= mid[1]; } } for e in &mut d.edges { if let Some(Item::Belt { pts, .. }) = e.items.first_mut() { for p in pts { p.p[0] -= mid[0]; p.p[1] -= mid[1]; } } }
    d.posts.clear(); for n in &d.nodes { if let Some(e) = n.end { let z = ((e[2] - 100.0) / 200.0).round() as i32; let mut add = |z: i32, short: bool| { let q = Post { x: e[0], y: e[1], z: z as f64 * 200.0, short }; if !d.posts.contains(&q) { d.posts.push(q); } }; if z == 0 { add(0, true); } for k in 0..z { add(k, false); } } }
    let (wide, deep) = ((hi[0] - lo[0]) / 100.0, (hi[1] - lo[1]) / 100.0); let mut size = Size::real(lines as i32, wide, deep); (size.w, size.h) = ((wide / 4.0).ceil() as i32 + 1, (deep / 4.0).ceil() as i32 + 1);
    let c = |v: f64, r: f64, top: i32| (((v + r * 50.0) / 400.0) as i32).clamp(0, top - 1); let ns = &d.nodes; d.spots = Spots { x: ns.iter().map(|n| match n.kind { Kind::In => 0, Kind::Out => size.w + 1, _ => 1 + c(n.x, wide, size.w) }).collect(), y: ns.iter().map(|n| c(n.y, deep, size.h)).collect(), z: ns.iter().map(|n| ((n.z - 100.0) / 200.0).round() as i32).collect(), r: ns.iter().map(|n| n.rot).collect(), w: size.w, h: size.h }; d.size = size;
    mid
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trade_plans_mix_all_rows() {
        for rows in [2, 3, 4, 6, 8, 9, 12, 16, 18] {
            let t = trades(rows).unwrap(); let mut now: Vec<Vec<usize>> = (0..rows).map(|i| vec![i; rows]).collect(); let mut before: Vec<usize> = vec![];
            for step in t.iter() { let mut next = vec![vec![usize::MAX; rows]; rows]; let mut busy = vec![]; for (i, r) in step.iter().enumerate() { for (z, &(j, q)) in r.iter().enumerate() { assert!(i.abs_diff(j) <= 1 && next[j][q] == usize::MAX); next[j][q] = now[i][z]; if j == i + 1 { busy.push(i); assert!(!before.contains(&i), "{rows} rows: twice in a row"); assert!(step[j][z].0 == j || step[j][z].0 == j + 1, "{rows} rows: two belts cross at one level"); } } } now = next; before = busy; }
            for step in t.iter() { for (i, r) in step.iter().enumerate() { let up: Vec<usize> = r.iter().filter(|x| x.0 == i + 1).map(|x| x.1).collect(); let down: Vec<usize> = r.iter().filter(|x| x.0 + 1 == i).map(|x| x.1).collect(); assert!(up.is_sorted() && down.is_sorted(), "{rows} rows: ramps cross"); } }
            for mut r in now { r.sort_unstable(); assert!(r.iter().enumerate().all(|(k, x)| k == *x), "{rows} rows aren't mixed"); }
        }
    }
}
