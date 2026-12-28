use crate::tower::MOST;
use crate::layout::{DESIGNERS, Design, Item, Options};
use crate::solver::Input;
use crate::{Graph, TIERS, check, fmt};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

pub const EXT: &str = "balancer";
const FORMAT: &str = "satisfactory-balancer";

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Request { pub in_n: usize, pub out_n: usize, pub tier: usize, pub designer: Option<usize>, pub max_layers: i32, pub split2: bool, pub split3: bool, pub merge3: bool, pub lifts: bool, pub ramps: bool }
impl Default for Request { fn default() -> Self { Request { in_n: 1, out_n: 1, tier: 6, designer: None, max_layers: 23, split2: true, split3: true, merge3: true, lifts: true, ramps: true } } }
impl Request {
    pub fn input(&self) -> Input { Input { ins: self.in_n, outs: self.out_n, max_tier: self.tier, split2: self.split2, split3: self.split3, merge3: self.merge3 } }
    pub fn options(&self) -> Options { Options { designer: self.designer, max_layers: self.max_layers, ramps: self.ramps, lifts: self.lifts, split2: self.split2, split3: self.split3, merge3: self.merge3 } }
    pub fn most(&self) -> (f64, f64) { let t = self.input().total(); (t / self.out_n.max(1) as f64, t) }
    pub fn auto_name(&self) -> String { format!("Balancer {} to {}, Mk.{}", self.in_n, self.out_n, self.tier) }
    pub fn description(&self) -> String { let (each, all) = self.most(); format!("{} in, {} out, any amounts\nUp to {} per min per output, {} per min in total", self.in_n, self.out_n, fmt(each), fmt(all)) }
    pub fn check(&self) -> Result<(), String> {
        if self.in_n == 0 { return Err("It needs at least 1 input.".into()); } if self.out_n == 0 { return Err("It needs at least 1 output.".into()); } if self.in_n.max(self.out_n) > MOST { return Err(format!("The largest size this can make is {MOST} belts in or out.")); } if self.tier == 0 || self.tier > TIERS.len() { return Err("The fastest belt must be Mk.1 to Mk.6.".into()); }
        if self.designer.is_some_and(|d| d >= DESIGNERS.len()) || !(1..=23).contains(&self.max_layers) { return Err("The size limits are out of range.".into()); } Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Project { format: String, version: u32, pub name: String, pub request: Request, pub graph: Graph, pub design: Design }
impl Project {
    pub fn new(name: String, request: Request, graph: Graph, mut design: Design) -> Self { let graph = design.net.take().map_or(graph, |g| (*g).clone()); Project { format: FORMAT.into(), version: 3, name, request, graph, design } }
    pub fn to_bytes(&self) -> Vec<u8> { serde_json::to_vec(self).expect("plain data") }
    pub fn parse(b: &[u8]) -> Result<Project, String> {
        #[derive(Deserialize)] struct Head { format: String, version: u32 }
        let h: Head = serde_json::from_slice(b).map_err(|_| "This isn't a balancer design file.")?; if h.format != FORMAT { return Err("This isn't a balancer design file.".into()); }
        if h.version < 3 { return Err("This file is from before every balancer ran at full speed. Make the design again.".into()); } if h.version > 3 { return Err("This file was made by a newer version of the tool.".into()); }
        let p: Project = serde_json::from_slice(b).map_err(|e| format!("The file is damaged: {e}"))?; p.request.check()?; p.sound().map_err(|e| format!("The file is damaged: {e}"))?; Ok(p)
    }
    pub fn parse_draft(b: &[u8]) -> Result<Project, String> { let p: Project = serde_json::from_slice(b).map_err(|e| format!("The design is damaged: {e}"))?; p.request.check()?; p.shaped().map_err(|e| format!("The design is damaged: {e}"))?; Ok(p) }
    fn shaped(&self) -> Result<(), String> {
        let (g, d) = (&self.graph, &self.design); let n = d.nodes.len(); let ok = |v: &[f64]| v.iter().all(|x| x.is_finite() && x.abs() < 1e9); let no = |s: &str| Err(s.to_string());
        if n == 0 || g.nodes.len() != n || g.edges.len() != d.edges.len() { return no("the parts don't add up"); }
        if g.nodes.iter().zip(&d.nodes).any(|(a, b)| a.kind != b.kind || (a.rate - b.rate).abs() > 0.01) || g.edges.iter().zip(&d.edges).any(|(a, b)| (a.from, a.to, a.tier) != (b.from, b.to, b.tier)) { return no("the network and the layout differ"); }
        for e in &d.edges {
            if e.from >= n || e.to >= n || !(1..=6).contains(&e.tier) || e.da > 3 || e.sb > 3 || e.items.len() != 1 || !ok(&[e.rate]) { return no("a belt leads nowhere"); }
            match &e.items[0] { Item::Belt { pts, len } => if pts.len() < 2 || pts.len() > 1000 || !ok(&[*len]) || pts.iter().any(|p| !ok(&p.p) || !ok(&p.arrive) || !ok(&p.leave)) { return no("a belt has no shape"); }, Item::Lift { p, height, open, open_top } => if !ok(p) || !ok(&[*height]) || *open > 3 || *open_top > 3 { return no("a lift has no shape"); } }
        }
        if d.nodes.iter().any(|x| x.rot > 3 || !ok(&[x.x, x.y, x.z, x.rate]) || x.kind.is_pin() != x.end.is_some() || x.end.is_some_and(|e| !ok(&e))) || d.posts.iter().any(|p| !ok(&[p.x, p.y, p.z])) { return no("a part has no place"); } Ok(())
    }
    fn sound(&self) -> Result<(), String> {
        self.shaped()?; let (g, d) = (&self.graph, &self.design); let n = d.nodes.len(); let no = |s: &str| Err(s.to_string());
        let s = &d.spots; if [s.x.len(), s.y.len(), s.z.len(), s.r.len()] != [n; 4] || s.w != d.size.w || s.h != d.size.h || s.w < 1 || s.h < 1 || s.w as usize > 64 + 8 * n || s.h as usize > 64 + 8 * n || (0..n).any(|i| s.r[i] > 3 || !(0..=s.w + 1).contains(&s.x[i]) || !(0..s.h).contains(&s.y[i]) || !(0..=32).contains(&s.z[i])) { return no("the floor plan is off"); }
        let (feeds, outs) = (self.request.in_n, g.nodes.iter().filter(|x| x.kind == crate::Kind::Out).count()); if g.nodes.iter().filter(|x| x.kind == crate::Kind::In).count() != feeds || outs != self.request.out_n { return no("the inputs and outputs differ"); } if g.belts != self.request.input().full() || (g.total - self.request.input().total()).abs() > 0.01 { return no("the speed differs"); }
        check::rules(d)?; check::balance(g, d)?; if d.edges.iter().any(|e| e.tier as usize != self.request.tier) { return no("a belt has the wrong speed"); } Ok(())
    }
    pub fn read(p: &Path) -> Result<Project, String> {
        let m = fs::metadata(p).map_err(|e| format!("Couldn't open {}: {e}", p.display()))?; if m.len() > 8 << 30 { return Err("This isn't a balancer design file.".into()); } Project::parse(&fs::read(p).map_err(|e| format!("Couldn't open {}: {e}", p.display()))?)
    }
    pub fn write(&self, p: &Path) -> Result<(), String> { save(p, &self.to_bytes()) }
}
pub fn save(p: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut t = p.as_os_str().to_owned(); t.push(".tmp"); fs::write(&t, bytes).and_then(|_| fs::rename(&t, p)).map_err(|e| { let _ = fs::remove_file(&t); format!("Couldn't save {}: {e}", p.display()) })
}
