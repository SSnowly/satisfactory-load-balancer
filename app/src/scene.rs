use balancer_core::check::hermite;
use balancer_core::edit::bounds;
use balancer_core::layout::{Design, Item, V3};
use balancer_core::{Kind, TIERS};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

pub const TIER_COLORS: [u32; 6] = [0x8d99a3, 0x4f9fd8, 0x3dbb8f, 0xd9c04a, 0xe88a3c, 0xd8567a];
pub const GREEN: u32 = 0x4fcf86;
pub const ORANGE: u32 = 0xec8438;
const FICSIT: u32 = 0xfa9549;
pub const EDGE: u32 = 100_000;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct Inst { pub p0: [f32; 3], pub id: u32, pub p1: [f32; 3], pub tint: u32, pub t0: [f32; 3], pub paint: u32, pub t1: [f32; 3], pub scale: f32,
    pub born: f32, pub step: f32, pub belt: f32, pub roll: f32 }
pub fn color(c: u32, a: u32) -> u32 { (c >> 16 & 255) | (c & 0xff00) | (c & 255) << 16 | a << 24 }
pub fn rigid(p: V3, turn: u8, scale: f32, id: u32, tint: u32) -> Inst {
    let d = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][turn as usize & 3]; let p0 = p.map(|v| v as f32); let t = [d[0] * 200.0 * scale, d[1] * 200.0 * scale, 0.0];
    Inst { p0, p1: [p0[0] + t[0], p0[1] + t[1], p0[2]], t0: t, t1: t, id, tint, paint: color(FICSIT, 255), scale, born: -9.0, step: -1.0, belt: 0.0, roll: 0.0 }
}
pub struct Track { pub id: u32, pub pts: Vec<Vec3>, pub at: Vec<f32>, pub gap: f32, pub speed: f32, pub phase: f32, pub born: f32, pub step: usize }
pub struct Tag { pub at: Vec3, pub text: String, pub step: usize }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Show { pub now: f32, pub cut: Option<usize>, pub since: f32, pub only: bool, pub pick: [f32; 3],
    pub every: f32 }
impl Default for Show { fn default() -> Self { Show { now: 99.0, cut: None, since: 0.0, only: false, pick: [0.0; 3], every: 0.0 } } }
impl Show { pub fn has(&self, step: usize) -> bool { self.cut.is_none_or(|c| step == c || (step < c && !self.only)) } }
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Along { #[default] Up, Right, Back }
pub enum Pop<'a> { Nothing, All, New(&'a Design) }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step { pub splitters: usize, pub mergers: usize, pub belts: usize, pub lifts: usize, pub poles: usize, pub ends: usize }
#[derive(Clone)]
pub struct Spot { pub id: u32, pub at: Vec3, pub half: Vec3, pub step: usize }
fn same(a: Option<&Item>, b: &Item) -> bool { match (a, b) { (Some(Item::Belt { pts: a, .. }), Item::Belt { pts: b, .. }) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.p == b.p), (Some(Item::Lift { p: a, height: h, .. }), Item::Lift { p: b, height: k, .. }) => a == b && h == k, _ => false } }
#[derive(Default)]
pub struct Scene { pub meshes: Vec<(String, Vec<Inst>)>, pub tracks: Vec<Track>, pub tags: Vec<Tag>, pub boxes: Vec<Spot>, pub low: Vec3, pub high: Vec3, pub parts: usize, pub steps: Vec<Step>, pub until: f32 }

fn shown_speed(per_min: f32) -> f32 { 60.0 * (per_min / 60.0).powf(0.6) }
impl Scene {
    fn put(&mut self, mesh: &str, i: Inst) { match self.meshes.iter_mut().find(|m| m.0 == mesh) { Some(m) => m.1.push(i), None => self.meshes.push((mesh.into(), vec![i])) } }
    pub fn new(d: &Design, by_tier: bool, along: Along, pop: Pop) -> Scene {
        let mut s = Scene { parts: d.nodes.iter().filter(|n| !n.kind.is_pin()).count(), ..Default::default() }; let v = |p: V3| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
        let (lo, hi) = bounds(d); s.low = v(lo) - Vec3::X * 200.0; s.high = v(hi) + Vec3::X * 200.0; s.high.z = s.high.z.max(200.0);
        let pins = d.nodes.iter().filter(|n| n.kind.is_pin()).count();
        let place = |x: f64, y: f64| match along { Along::Right => x, _ => -y }; let mut rows: Vec<f64> = d.nodes.iter().map(|n| place(n.x, n.y)).collect(); rows.sort_by(f64::total_cmp); rows.dedup_by(|a, b| *a - *b < 1.0); let level = |z: f64| ((z - 100.0) / 200.0).round().max(0.0) as usize;
        let row = |x: f64, y: f64| rows.partition_point(|r| *r < place(x, y) - 0.5); let steps: Vec<usize> = d.nodes.iter().map(|n| if along == Along::Up { level(n.z) } else { row(n.x, n.y) }).collect(); let laid: Vec<usize> = d.edges.iter().map(|e| steps[e.from].max(steps[e.to])).collect();
        s.steps = vec![Step::default(); steps.iter().max().map_or(0, |m| m + 1)]; for (n, &k) in d.nodes.iter().zip(&steps) { let t = &mut s.steps[k]; match n.kind { Kind::In | Kind::Out => t.ends += 1, Kind::Merge => t.mergers += 1, _ => t.splitters += 1 } } for (e, &k) in d.edges.iter().zip(&laid) { match e.items.first() { Some(Item::Lift { .. }) => s.steps[k].lifts += 1, Some(_) => s.steps[k].belts += 1, None => {} } }
        let (wide, old) = ((hi[0] - lo[0]).max(1.0), match pop { Pop::New(o) if o.nodes.len() == d.nodes.len() && o.edges.len() == d.edges.len() => Some(o), _ => None }); let long = if matches!(pop, Pop::Nothing) { 0.0 } else if old.is_some() { 0.35 } else { (0.35 + s.parts as f32 * 0.02).min(1.3) };
        let born = |p: V3, same: bool| if long == 0.0 || same { -9.0 } else { ((p[0] - lo[0]) / wide) as f32 * long + (p[2] / 200.0) as f32 * 0.03 }; let stays = |i: usize| old.is_some_and(|o| { let (a, b) = (&o.nodes[i], &d.nodes[i]); (a.x, a.y, a.z, a.rot) == (b.x, b.y, b.z, b.rot) });
        for (i, n) in d.nodes.iter().enumerate() {
            let id = 1 + i as u32; let set = |i: Inst| Inst { born: born([n.x, n.y, n.z], stays(id as usize - 1)), step: steps[id as usize - 1] as f32, ..i };
            match n.kind {
                Kind::In | Kind::Out => { let e = n.end.unwrap(); let k = if n.kind == Kind::In { -1.0 } else { 1.0 };
                    let at = [e[0] + k * 125.0, e[1], e[2]]; s.boxes.push(Spot { id, at: v(at), half: Vec3::new(100.0, 90.0, 25.0), step: steps[i] }); s.put("arrow", set(rigid(at, 0, 0.9, id, color(if k < 0.0 { GREEN } else { ORANGE }, 255))));
                    s.tags.push(Tag { at: v(e) + Vec3::new(k as f32 * 130.0, 0.0, 55.0), text: if pins > 36 { n.label.rsplit(' ').next().unwrap_or("").into() } else { n.label.clone() }, step: steps[i] }); }
                k => { s.boxes.push(Spot { id, at: v([n.x, n.y, n.z]), half: Vec3::new(195.0, 195.0, 100.0), step: steps[i] }); s.put(match k { Kind::Split => "split", Kind::Merge => "merge", _ => "smart" }, set(rigid([n.x, n.y, n.z - 55.0], n.rot + if k == Kind::Merge { 0 } else { 2 }, 1.0, id, 0))); }
            }
        }
        for p in &d.posts { let k = if along == Along::Up { (p.z / 200.0).round() as usize } else { row(p.x + if p.x < 0.0 { -100.0 } else { 100.0 }, p.y) }.min(s.steps.len().saturating_sub(1)); if let Some(t) = s.steps.get_mut(k) { t.poles += 1; } s.put(if p.short { "pole_short" } else { "pole" }, Inst { born: born([p.x, p.y, p.z], old.is_some_and(|o| o.posts.contains(p))), step: k as f32, ..rigid([p.x, p.y, p.z], 0, 1.0, 0, 0) }); }
        for (i, e) in d.edges.iter().enumerate() {
            let id = EDGE + i as u32; let tint = if by_tier { color(TIER_COLORS[e.tier as usize - 1], 190) } else { 0 }; let mut track: Vec<Vec3> = vec![]; let Some(item) = e.items.first() else { continue };
            let full = TIERS[e.tier as usize - 1]; let speed = if e.rate > 0.001 { shown_speed(full as f32) } else { 0.0 }; let a = &d.nodes[e.from]; let first = born([a.x, a.y, a.z], old.is_some_and(|o| stays(e.from) && stays(e.to) && same(o.edges[i].items.first(), item))); let first = if first < 0.0 { first } else { first + 0.15 }; let step_no = laid[i] as f32;
            match item {
                Item::Lift { p, height, open, open_top } => {
                    let (lo, hi) = (p[2].min(p[2] + height), p[2].max(p[2] + height)); let (a, b) = if *height > 0.0 { (*open, *open_top) } else { (*open_top, *open) };
                    let mut put = |m: &str, z: f64, r: u8| { let mut i = rigid([p[0], p[1], z], r, 1.0, id, tint); i.id = id; (i.born, i.step) = (first, step_no); s.put(m, i); };
                    put("lift_bottom", lo, a); put("lift_top", hi, b); let mut z = lo; while z < hi - 1.0 { put(&format!("lift_mid{}", e.tier), z, a); z += 200.0; }
                    track.extend([v(*p), v([p[0], p[1], p[2] + height])]);
                }
                Item::Belt { pts, .. } => {
                    let mut fine: Vec<(Vec3, Vec3, f32)> = vec![];
                    for w in pts.windows(2) { let n = ((v(w[0].p) - v(w[1].p)).length() / 12.0).ceil().max(8.0) as usize; for j in if fine.is_empty() { 0 } else { 1 }..=n { let u = j as f64 / n as f64; let at = |u| v(hermite(w[0].p, w[0].leave, w[1].p, w[1].arrive, u));
                        let q = at(u); let t = (at((u + 0.002).min(1.0)) - at((u - 0.002).max(0.0))).normalize(); let run = fine.last().map_or(0.0, |l| l.2 + (q - l.0).length()); fine.push((q, t, run)); } }
                    let len = fine.last().unwrap().2; let n = (len / 200.0).round().max(1.0) as usize; let step = len / n as f32; let mut k = 0;
                    let mut at = |d: f32| { while k + 2 < fine.len() && fine[k + 1].2 < d { k += 1; } let (a, b) = (fine[k], fine[k + 1]); let u = ((d - a.2) / (b.2 - a.2).max(1e-3)).clamp(0.0, 1.0); (a.0.lerp(b.0, u), a.1.lerp(b.1, u).normalize()) };
                    let mut from = at(0.0); for j in 1..=n { let to = at(j as f32 * step); s.put(&format!("belt{}", e.tier), Inst { p0: from.0.into(), p1: to.0.into(), t0: (from.1 * step).into(), t1: (to.1 * step).into(), id, tint, paint: color(FICSIT, 255), scale: 1.0, born: if first < 0.0 { first } else { first + 0.3 * j as f32 / n as f32 }, step: step_no, belt: 1.0, roll: speed / step }); from = to; }
                    track = fine.iter().map(|f| f.0).collect();
                }
            }
            let mut at = vec![0.0]; for w in track.windows(2) { at.push(at.last().unwrap() + (w[1] - w[0]).length()); }
            s.tracks.push(Track { id, pts: track, at, gap: (full / e.rate.max(0.001) * 125.0) as f32, speed, phase: (i as f32 * 0.37).fract(), born: first + 0.45, step: laid[i] });
        }
        s.until = s.meshes.iter().flat_map(|m| &m.1).map(|i| i.born).fold(-9.0, f32::max) + 0.4; s
    }
    pub fn pick(&self, eye: Vec3, dir: Vec3, show: &Show) -> (u32, f32) {
        let (mut best, mut id) = (f32::MAX, 0);
        for q in self.boxes.iter().filter(|q| show.has(q.step)) { let (a, b) = ((q.at - q.half - eye) / dir, (q.at + q.half - eye) / dir); let (near, far) = (a.min(b).max_element(), a.max(b).min_element()); if near <= far && far > 0.0 && near < best { best = near.max(0.0); id = q.id; } }
        for t in self.tracks.iter().filter(|t| show.has(t.step)) { for w in t.pts.windows(2) {
            let (u, r) = (w[1] - w[0], w[0] - eye); let (uu, ud, ru, rd) = (u.dot(u), u.dot(dir), r.dot(u), r.dot(dir)); let k = if uu - ud * ud > 1e-3 { ((ud * rd - ru) / (uu - ud * ud)).clamp(0.0, 1.0) } else { 0.0 }; let p = w[0] + u * k; let d = (p - eye).dot(dir);
            if d > 0.0 && d - 60.0 < best && (eye + dir * d - p).length() < 75.0 { best = d - 60.0; id = t.id; }
        } }
        (id, best)
    }
    pub fn items(&self, clock: f32, show: &Show) -> Vec<Inst> {
        let mut out = vec![];
        for t in self.tracks.iter().filter(|t| t.speed > 0.0 && show.has(t.step) && show.now > t.born && (show.cut != Some(t.step) || show.now > show.since + 0.8)) {
            let (len, mut k) = (*t.at.last().unwrap(), 1); let speed = if show.every > 0.0 { (t.speed * show.every / t.gap).round().max(1.0) * t.gap / show.every } else { t.speed }; let mut d = (clock * speed + t.phase * t.gap) % t.gap;
            while d < len { while t.at[k] < d { k += 1; } let (a, b) = (t.pts[k - 1], t.pts[k]); let u = (d - t.at[k - 1]) / (t.at[k] - t.at[k - 1]).max(1e-3); let p = a.lerp(b, u); let dir = (b - a).normalize_or(Vec3::X); let m = if dir.z.abs() > 0.99 { Vec3::X } else { dir } * 200.0; let p0 = p + Vec3::Z * 9.0;
                out.push(Inst { p0: p0.into(), p1: (p0 + m).into(), t0: m.into(), t1: m.into(), id: 0, tint: color(0xaeb6bd, 128), paint: 0, scale: 1.0, born: -9.0, step: -1.0, belt: 0.0, roll: 0.0 }); d += t.gap; }
        }
        out
    }
}
