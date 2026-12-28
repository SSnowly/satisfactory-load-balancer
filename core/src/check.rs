use crate::layout::{DX, DY, Design, Item, PNode, Post, V3};
use crate::{Graph, Kind};
use std::collections::{HashMap, HashSet};

type R = Result<(), String>;
fn key(p: V3) -> [i32; 3] { p.map(|v| v.round() as i32) }
fn dist(a: V3, b: V3) -> f64 { (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt() }
pub fn hermite(a: V3, ta: V3, b: V3, tb: V3, u: f64) -> V3 {
    let (u2, u3) = (u * u, u * u * u); let h = [2.0 * u3 - 3.0 * u2 + 1.0, u3 - 2.0 * u2 + u, -2.0 * u3 + 3.0 * u2, u3 - u2];
    [0, 1, 2].map(|k| h[0] * a[k] + h[1] * ta[k] + h[2] * b[k] + h[3] * tb[k])
}

pub fn rules(d: &Design) -> R {
    let parts: Vec<(usize, &PNode)> = d.nodes.iter().enumerate().filter(|(_, n)| !n.kind.is_pin()).collect(); let fail = |s: String| Err(s);
    let mut used = HashSet::new();
    for e in &d.edges {
        let [it] = &e.items[..] else { return fail(format!("joint on the way: {} pieces", e.items.len())) }; let (a, b) = (&d.nodes[e.from], &d.nodes[e.to]);
        for (id, n, side, out) in [(e.from, a, e.da, true), (e.to, b, e.sb, false)] { if n.kind.is_pin() { continue; }
            let rel = (side + 4 - n.rot) & 3; let is_out = match n.kind { Kind::Merge => rel == 0, _ => rel != 2 }; if is_out != out { return fail("belt on the wrong kind of port".into()); }
            if !used.insert((id, side)) { return fail("two belts on one port".into()); } }
        let port = |n: &PNode, s: u8, k: f64| n.end.unwrap_or([n.x + DX[s as usize] as f64 * k, n.y + DY[s as usize] as f64 * k, n.z]);
        match it {
            Item::Belt { pts, .. } => { if dist(pts[0].p, port(a, e.da, 100.0)) > 1.0 || dist(pts[pts.len() - 1].p, port(b, e.sb, 100.0)) > 1.0 { return fail("belt misses its port".into()); }
                let (s, t) = (pts[0].leave, pts[pts.len() - 1].arrive); let dir = |t: V3, side: u8, k: f64| (t[0] * DX[side as usize] as f64 + t[1] * DY[side as usize] as f64) * k > 0.99 * (t[0] * t[0] + t[1] * t[1]).sqrt();
                if !(a.end.is_some() || dir(s, e.da, 1.0)) || !(b.end.is_some() || dir(t, e.sb, -1.0)) { return fail("belt enters a port at an angle".into()); } }
            Item::Lift { p, height, open, open_top } => { if a.end.is_some() || b.end.is_some() || dist(*p, port(a, e.da, 400.0)) > 1.0 || dist([p[0], p[1], p[2] + height], port(b, e.sb, 400.0)) > 1.0 || *open != (e.da + 2) & 3 || *open_top != (e.sb + 2) & 3 { return fail("lift misses its port".into()); } }
        }
    }
    let solid: HashSet<[i32; 3]> = d.posts.iter().filter(|p| !p.short).map(|p| key([p.x, p.y, p.z])).collect(); let short: HashSet<[i32; 3]> = d.posts.iter().filter(|p| p.short).map(|p| key([p.x, p.y, p.z])).collect();
    let at: HashSet<[i32; 3]> = parts.iter().map(|(_, n)| key([n.x, n.y, n.z])).collect(); if at.len() != parts.len() { return fail("two parts in one place".into()); }
    for (_, n) in &parts { if n.z < 99.0 { return fail("part under the floor".into()); } if n.z > 101.0 && !at.contains(&key([n.x, n.y, n.z - 200.0])) { return fail("part not on the floor or on another part".into()); } }
    for p in &d.posts { if p.z > 0.0 && (p.short || (!solid.contains(&key([p.x, p.y, p.z - 200.0])) && !at.contains(&key([p.x, p.y, p.z - 100.0])))) { return fail("floating pole".into()); } }
    for n in &d.nodes { if let Some(e) = n.end {
        let s = if n.kind == Kind::In { -1.0 } else { 1.0 }; if parts.iter().any(|(_, m)| s * e[0] < s * m.x + 299.0) { return fail("belt end in among the parts".into()); }
        if !solid.contains(&key([e[0], e[1], e[2] - 300.0])) && !short.contains(&key([e[0], e[1], e[2] - 100.0])) { return fail("belt end in mid-air".into()); }
    } }
    let mut space = Space::default(); let mut pts = vec![]; for (i, e) in d.edges.iter().enumerate() { let v = shape(i, &e.items[0])?; space.add(&v); pts.extend(v); }
    let mut order: Vec<&PNode> = parts.iter().map(|p| p.1).collect(); order.sort_by(|a, b| a.x.total_cmp(&b.x));
    for (i, a) in order.iter().enumerate() { for b in order[i + 1..].iter().take_while(|b| b.x - a.x < 399.0) { if (a.x - b.x).abs() < 399.0 && (a.y - b.y).abs() < 399.0 && (a.z - b.z).abs() < 199.0 { return fail("parts overlap".into()); } } }
    let clip = |v: &[Spot]| v.iter().find(|a| space.near(a.1, 190.0, 100.0, &mut |b| b.0 > a.0 && belts_clip(d, a, b))).map(|a| key(a.1));
    let bad = if pts.len() < 20000 || crate::pool::threads() == 1 { clip(&pts) } else { let n = crate::pool::threads().clamp(1, 12); std::thread::scope(|s| { let h: Vec<_> = pts.chunks(pts.len().div_ceil(n)).map(|c| s.spawn(|| clip(c))).collect(); h.into_iter().find_map(|h| h.join().unwrap()) }) };
    if let Some(at) = bad { return fail(format!("belts clip at {at:?}")); }
    for &(id, n) in &parts { if space.near([n.x, n.y, n.z], 290.0, 120.0, &mut |q| part_clips(d, id, q)) { return fail("belt clips a part".into()); } }
    for p in &d.posts {
        if space.near([p.x, p.y, p.z + 40.0], 195.0, 60.0, &mut |q| post_clips(p, q)) { return fail("belt clips a pole".into()); }
        if parts.iter().any(|(_, n)| (n.x - p.x).abs() < 249.0 && (n.y - p.y).abs() < 299.0 && p.z < n.z + 99.0 && p.z + 200.0 > n.z - 99.0) { return fail("pole clips a part".into()); }
    }
    Ok(())
}
pub(crate) type Spot = (usize, V3, [f64; 2]);
#[derive(Default)]
pub(crate) struct Space { grid: HashMap<[i32; 3], Vec<Spot>, std::hash::BuildHasherDefault<Quick>> }
#[derive(Default)]
pub(crate) struct Quick(u64);
impl std::hash::Hasher for Quick {
    fn finish(&self) -> u64 { self.0 ^ self.0 >> 29 }
    fn write(&mut self, b: &[u8]) { for c in b.chunks(4) { let mut v = [0; 4]; v[..c.len()].copy_from_slice(c); self.write_i32(i32::from_le_bytes(v)); } }
    fn write_usize(&mut self, v: usize) { self.write_i32(v as i32); }
    fn write_i32(&mut self, v: i32) { self.0 = (self.0.rotate_left(23) ^ v as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15); }
}
impl Space {
    fn cell(p: V3) -> [i32; 3] { p.map(|v| (v / 200.0).floor() as i32) }
    pub fn add(&mut self, v: &[Spot]) { for q in v { self.grid.entry(Self::cell(q.1)).or_default().push(*q); } }
    pub fn near(&self, p: V3, flat: f64, up: f64, f: &mut dyn FnMut(&Spot) -> bool) -> bool { let (a, b) = (Self::cell([p[0] - flat, p[1] - flat, p[2] - up]), Self::cell([p[0] + flat, p[1] + flat, p[2] + up])); for x in a[0]..=b[0] { for y in a[1]..=b[1] { for z in a[2]..=b[2] { if let Some(v) = self.grid.get(&[x, y, z]) { for q in v { if f(q) { return true; } } } } } } false }
}
pub(crate) fn belts_clip(d: &Design, &(i, p, u): &Spot, &(j, q, v): &Spot) -> bool {
    if (q[2] - p[2]).abs() >= 100.0 || (q[0] - p[0]).hypot(q[1] - p[1]) >= 190.0 { return false; }
    let same = (u[0] * v[0] + u[1] * v[1]).abs() > 0.995; if same && ((q[0] - p[0]) * u[0] + (q[1] - p[1]) * u[1]).abs() >= 30.0 { return false; }
    if (q[0] - p[0]).hypot(q[1] - p[1]) < 130.0 { return true; } let (a, b) = (&d.edges[i], &d.edges[j]);
    ![a.from, a.to].iter().any(|k| (*k == b.from || *k == b.to) && d.nodes[*k].end.is_none() && [p, q].iter().all(|v| (v[0] - d.nodes[*k].x).abs() <= 201.0 && (v[1] - d.nodes[*k].y).abs() <= 201.0))
}
pub(crate) fn part_clips(d: &Design, id: usize, &(j, q, _): &Spot) -> bool {
    let (n, e) = (&d.nodes[id], &d.edges[j]); let (x, y, z) = ((q[0] - n.x).abs(), (q[1] - n.y).abs(), (q[2] - n.z).abs()); if e.from != id && e.to != id { x < 290.0 && y < 290.0 && z < 120.0 } else { x < 199.0 && y < 199.0 && z < 100.0 && x.min(y) > 1.0 }
}
pub(crate) fn post_clips(p: &Post, (_, q, _): &Spot) -> bool { (q[0] - p.x).abs() < 60.0 && (q[1] - p.y).abs() < 195.0 && q[2] > p.z - 20.0 && q[2] < p.z + 95.0 }
pub(crate) fn shape(i: usize, it: &Item) -> Result<Vec<Spot>, String> {
    let mut pts: Vec<Spot> = vec![]; let fail = |s: String| Err(s);
    match it {
        Item::Lift { p, height, .. } => { let h = height.abs(); if !(400.0..=4800.0).contains(&h) { return fail(format!("lift height {h}")); } let mut z = height.min(0.0); while z <= height.max(0.0) { pts.push((i, [p[0], p[1], p[2] + z], [0.0; 2])); z += 50.0; } }
        Item::Belt { pts: q, .. } => {
            if q.windows(2).map(|w| dist(w[0].p, w[1].p)).sum::<f64>() > 5600.0 { return fail("belt too long".into()); }
            let (mut bends, mut ramps, mut was) = (0, 0, 0);
            for w in q.windows(2) { let cross = w[0].leave[0] * w[1].arrive[1] - w[0].leave[1] * w[1].arrive[0]; let up = (w[1].p[2] - w[0].p[2]).round() as i32; let up = up.signum();
                if cross.abs() > 1.0 { bends += 1;  } if up != 0 && up != was { ramps += 1; } was = up; }
            if bends > 2 || ramps > 1 { return fail(format!("{bends} turns and {ramps} ramps in one belt")); }
            let (mut len, mut prev, mut dir, mut last) = (0.0, None::<V3>, None::<f64>, 0.0);
            for w in q.windows(2) { let n = ((dist(w[0].p, w[1].p) / 25.0).ceil() as usize).max(8); for j in 0..=n {
                let p = hermite(w[0].p, w[0].leave, w[1].p, w[1].arrive, j as f64 / n as f64);
                if let Some(o) = prev { let v = [p[0] - o[0], p[1] - o[1], p[2] - o[2]]; let flat = v[0].hypot(v[1]); let step = flat.hypot(v[2]); if step < 0.1 { continue; } len += step;
                    let slope = v[2].abs().atan2(flat).to_degrees(); let yaw = v[1].atan2(v[0]); if slope > 35.0 { return fail(format!("slope {slope:.1}")); }
                    if let Some(d) = dir { let mut t = (yaw - d as f64).abs(); if t > std::f64::consts::PI { t = std::f64::consts::TAU - t; } if t > 0.01 { let r = (flat + last) / 2.0 / t; if r < 170.0 { return fail(format!("turn radius {r:.0} cm")); } if slope > 1.0 && j > 1 { return fail("climbs while turning".into()); } } }
                    dir = Some(yaw); last = flat; }
                prev = Some(p); pts.push((i, p, dir.map_or([0.0; 2], |d| [d.cos(), d.sin()])));
            } }
            if !(100.02..=5600.0).contains(&len) { return fail(format!("belt length {len:.0}")); }
        }
    }
    Ok(pts)
}

pub fn balance(g: &Graph, d: &Design) -> R {
    if d.nodes.len() != g.nodes.len() || d.edges.len() != g.edges.len() || d.nodes.iter().zip(&g.nodes).any(|(a, b)| a.kind != b.kind) { return Err("network differs".into()); }
    let mut h = g.clone(); for (e, p) in h.edges.iter_mut().zip(&d.edges) { (e.from, e.to, e.tag) = (p.from, p.to, p.tag); }
    let top = d.edges.iter().map(|e| e.tier).max(); if d.edges.iter().any(|e| Some(e.tier) != top) { return Err("belt too slow".into()); }
    crate::solver::verify(&h, h.belts).map(|_| ())
}
