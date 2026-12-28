pub mod parts;
pub mod check;
pub mod layout;
pub mod log;
pub mod pool;
pub mod project;
pub mod wire;
pub mod solver;
pub mod edit;
pub mod tower;
pub mod squeeze;

use serde::{Deserialize, Serialize};

pub const TIERS: [f64; 6] = [60.0, 120.0, 270.0, 480.0, 780.0, 1200.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Kind { In, Out, Split, Merge, Smart }
impl Kind {
    pub fn is_pin(self) -> bool { matches!(self, Kind::In | Kind::Out) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Tag { #[default] None, Take, Rest }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node { pub kind: Kind, pub rate: f64, pub label: String }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edge { pub from: usize, pub to: usize, pub rate: f64, pub tag: Tag, pub looped: bool, pub tier: u8 }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Graph {
    pub nodes: Vec<Node>, pub edges: Vec<Edge>, pub total: f64, pub belts: usize,
}
impl Graph {
    pub fn parts(&self) -> usize { self.nodes.iter().filter(|n| !n.kind.is_pin()).count() }
}

#[derive(Clone)]
pub struct Rng(u32);
impl Rng {
    pub fn new(seed: u32) -> Self { Rng(seed) }
    #[inline] pub fn u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let s = self.0;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        t ^ (t >> 14)
    }
    #[inline] pub fn f(&mut self) -> f64 { self.u32() as f64 / 4294967296.0 }
    #[inline] pub fn below(&mut self, n: usize) -> usize { ((self.u32() as u64 * n as u64) >> 32) as usize }
}

pub fn fmt(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
