use crate::layout::{DX, DY};

const HALF: i32 = 200;
pub const RAMP: i32 = 300;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What { Turn, Foot, Top }
#[derive(Clone, Copy, Debug)]
pub struct Stop { pub id: usize, pub what: What, pub h0: u8, pub h1: u8, pub z: i32 }
#[derive(Clone, Debug)]
pub struct Wire { pub a: usize, pub b: usize, pub da: u8, pub za: i32, pub mid: Vec<Stop> }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side { Part, In, Out }
#[derive(Clone, Debug, Default)]
pub struct Frame { pub at: Vec<[i32; 2]>, pub ends: Vec<(usize, Side, i32)>, pub wires: Vec<Wire> }

#[derive(Clone, Copy, PartialEq)]
enum Of { Part, Belt, Pole }
#[derive(Clone, Copy)]
struct Shape { of: Of, lo: [(usize, i32); 2], hi: [(usize, i32); 2], z: (i32, i32), wire: usize, own: [usize; 2], tip: bool }
const NONE: usize = usize::MAX;

fn dir(h: u8) -> [i32; 2] { [DX[h as usize], DY[h as usize]] }
fn find(up: &mut [usize], mut i: usize) -> usize { while up[i] != i { up[i] = up[up[i]]; i = up[i]; } i }

impl Frame {
    fn side(&self, id: usize) -> Option<(Side, i32)> { self.ends.iter().find(|e| e.0 == id).map(|e| (e.1, e.2)) }
    pub fn extent(&self) -> ([i32; 2], [i32; 2]) {
        let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]); let mut add = |p: [i32; 2], r: [i32; 2]| for k in 0..2 { lo[k] = lo[k].min(p[k] - r[k]); hi[k] = hi[k].max(p[k] + r[k]); };
        for &(id, s, _) in &self.ends { add(self.at[id], if s == Side::Part { [200, 200] } else { [50, 100] }); }
        for w in &self.wires { for s in &w.mid { add(self.at[s.id], [100, 100]); } } (lo, hi)
    }
    pub fn squeeze(&mut self) {
        if self.at.len() > 3000 { return; }
        let size = |f: &Frame| { let (lo, hi) = f.extent(); (hi[0] - lo[0]) as i64 * (hi[1] - lo[1]) as i64 };
        let mut best: Option<(i64, Frame)> = None;
        for first in 0..2 { let mut f = self.clone(); let mut last = i64::MAX;
            for _ in 0..6 { for k in 0..2 { if !f.pull((first + k) % 2) { return; } } let s = size(&f); if s >= last { break; } last = s; }
            let s = size(&f); if best.as_ref().is_none_or(|b| s < b.0) { best = Some((s, f)); } }
        if let Some((s, f)) = best && s <= size(self) { *self = f; }
    }
    fn shapes(&self, links: &mut dyn FnMut(usize, usize, u8, i32)) -> Vec<Shape> {
        let mut v: Vec<Shape> = self.ends.iter().map(|&(id, s, z)| Shape { of: if s == Side::Part { Of::Part } else { Of::Pole }, lo: [(id, 0); 2], hi: [(id, 0); 2], z: (0, z), wire: NONE, own: [id, NONE], tip: true }).collect();
        for (n, w) in self.wires.iter().enumerate() {
            let pin = |id: usize| self.side(id).is_some_and(|s| s.0 != Side::Part); let k = w.mid.len(); let (mut h, mut z) = (w.da, w.za);
            let end = |i: usize| if i == 0 { (w.a, pin(w.a), None) } else if i == k + 1 { (w.b, pin(w.b), None) } else { (w.mid[i - 1].id, false, Some(w.mid[i - 1].what)) };
            for i in 0..=k {
                let ((p, pa, wa), (q, pb, wb)) = (end(i), end(i + 1)); let room = |pin: bool, w: Option<What>| match w { None if pin => 0, None | Some(What::Turn) => HALF, _ => 0 }; let ramp = wa == Some(What::Foot);
                let next = if i < k { w.mid[i].z } else { z }; let need = if ramp { RAMP * (next - z).abs() } else { (room(pa, wa) + room(pb, wb)).max(100) }; links(p, q, h, need);
                let trim = |pin: bool, w: Option<What>| match w { None if !pin => 100, Some(What::Turn) => 200, _ => 0 }; let d = dir(h); let ax = (d[0] == 0) as usize; let up = d[ax] > 0; let (s, t) = ((p, d[ax] * trim(pa, wa)), (q, -d[ax] * trim(pb, wb)));
                let (mut lo, mut hi) = ([(p, 0); 2], [(p, 0); 2]); (lo[ax], hi[ax]) = if up { (s, t) } else { (t, s) };
                let mut own = [NONE; 2]; if i == 0 || (i == 1 && ramp) { own[0] = w.a; } if i == k || (i + 1 == k && ramp) { own[1] = w.b; }
                v.push(Shape { of: Of::Belt, lo, hi, z: (z.min(next), z.max(next)), wire: n, own, tip: !ramp && (i == 0 || i == k) }); z = next;
                if i < k && w.mid[i].what == What::Turn { let m = w.mid[i]; let (e, f) = (dir(m.h0), dir(m.h1)); let own = [if i == 0 { w.a } else { NONE }, if i + 1 == k { w.b } else { NONE }];
                    for (a, b) in [(-123, 15), (-59, 59), (-15, 123)] { let o = [0, 1].map(|c| (m.id, e[c] * a + f[c] * b)); v.push(Shape { of: Of::Belt, lo: o, hi: o, z: (z, z), wire: n, own, tip: false }); } h = m.h1; }
            }
        }
        v
    }
    fn pull(&mut self, ax: usize) -> bool {
        let n = self.at.len(); let other = 1 - ax; let mut same: Vec<usize> = (0..n).collect(); let mut gaps: Vec<(usize, usize, i32)> = vec![];
        let shapes = self.shapes(&mut |p, q, h, need| { let d = dir(h)[ax]; if d == 0 { let (a, b) = (find(&mut same, p), find(&mut same, q)); same[a] = b; } else if d > 0 { gaps.push((p, q, need)); } else { gaps.push((q, p, need)); } });
        if ax == 0 {
            for side in [Side::In, Side::Out] { let mut first = None; for e in self.ends.iter().filter(|e| e.1 == side) { match first { None => first = Some(e.0), Some(f) => { let (a, b) = (find(&mut same, f), find(&mut same, e.0)); same[a] = b; } } }
                if let Some(f) = first { let mut keep = |id: usize, d: i32| gaps.push(if side == Side::In { (f, id, d) } else { (id, f, d) }); for e in self.ends.iter().filter(|e| e.1 == Side::Part) { keep(e.0, 300); } for w in &self.wires { for s in &w.mid { keep(s.id, if s.what == What::Turn { 200 } else { 100 }); } } } } }
        let pos = |p: (usize, i32), k: usize| self.at[p.0][k] + p.1;
        for (i, s) in shapes.iter().enumerate() { for t in &shapes[i + 1..] {
            if s.z.1 < t.z.0 || t.z.1 < s.z.0 || (s.wire == t.wire && s.wire != NONE) { continue; } if (s.tip && t.tip || s.of != t.of) && s.own.iter().any(|o| *o != NONE && t.own.contains(o)) { continue; }
            let side = (pos(t.lo[other], other) - pos(s.hi[other], other)).max(pos(s.lo[other], other) - pos(t.hi[other], other)).max(0);
            let need = match (s.of, t.of) {
                (Of::Part, Of::Part) => if side >= 400 { continue } else { 400 },
                (Of::Belt, Of::Belt) => if side >= 195 { continue } else { ((40000 - side * side) as f64).sqrt().ceil() as i32 },
                (Of::Part, Of::Belt) | (Of::Belt, Of::Part) => if side >= 290 { continue } else { 300 },
                (Of::Pole, Of::Pole) => if ax == 0 || side >= 100 { continue } else { 200 },
                (Of::Part, Of::Pole) | (Of::Pole, Of::Part) => continue,
                _ => if side >= if ax == 0 { 195 } else { 150 } { continue } else if ax == 0 { 150 } else { 200 },
            };
            let (d1, d2) = (pos(t.lo[ax], ax) - pos(s.hi[ax], ax), pos(s.lo[ax], ax) - pos(t.hi[ax], ax));
            let (a, b, need) = if d1 >= d2 { (s.hi[ax], t.lo[ax], need.min(d1)) } else { (t.hi[ax], s.lo[ax], need.min(d2)) }; gaps.push((a.0, b.0, need + a.1 - b.1));
        } }
        let up = |v: i32| (v + 99).div_euclid(100) * 100; for g in &mut gaps { *g = (find(&mut same, g.0), find(&mut same, g.1), up(g.2)); }
        if gaps.iter().any(|g| g.0 == g.1 && g.2 > 0) { return false; } gaps.retain(|g| g.0 != g.1); gaps.sort_unstable_by_key(|g| (g.0, g.1, -g.2)); gaps.dedup_by_key(|g| (g.0, g.1)); gaps.sort_by_key(|g| self.at[g.0][ax]);
        let half = |s: &Shape| match s.of { Of::Part => 200, Of::Belt => 100, Of::Pole => if ax == 0 { 0 } else { 100 } };
        let mut low = vec![0; n]; for s in &shapes { let i = find(&mut same, s.lo[ax].0); low[i] = low[i].max(up(half(s) - s.lo[ax].1)); }
        let mut tidy = false; for _ in 0..300 { tidy = true; for &(a, b, d) in &gaps { if low[b] < low[a] + d { low[b] = low[a] + d; tidy = false; } } if tidy { break; } } if !tidy { return false; }
        let mut far = 0; for s in &shapes { far = far.max(low[find(&mut same, s.hi[ax].0)] + s.hi[ax].1 + half(s)); }
        let mut high = vec![far; n]; for s in &shapes { let i = find(&mut same, s.hi[ax].0); high[i] = high[i].min((far - half(s) - s.hi[ax].1).div_euclid(100) * 100); }
        let mut tidy = false; for _ in 0..300 { tidy = true; for &(a, b, d) in gaps.iter().rev() { if high[a] > high[b] - d { high[a] = high[b] - d; tidy = false; } } if tidy { break; } } if !tidy { return false; }
        for i in 0..n { let c = find(&mut same, i); self.at[i][ax] = ((low[c] + high[c]) / 2).div_euclid(100) * 100; } true
    }
}
