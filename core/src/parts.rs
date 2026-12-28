use crate::Kind;
use crate::layout::{Design, Item};

const BELT_ITEMS: [&[&str]; 6] = [&["IronPlate"], &["IronPlateReinforced"], &["SteelPlate"], &["SteelPlateReinforced"], &["AluminumPlate"], &["FicsiteMesh", "TimeCrystal"]];

pub fn item_name(id: &str) -> &str {
    match id { "IronPlate" => "Iron Plate", "IronPlateReinforced" => "Reinforced Iron Plate", "SteelPlate" => "Steel Beam", "SteelPlateReinforced" => "Encased Industrial Beam", "AluminumPlate" => "Alclad Aluminum Sheet", "FicsiteMesh" => "Ficsite Trigon", "TimeCrystal" => "Time Crystal", "IronRod" => "Iron Rod", "CircuitBoardHighSpeed" => "AI Limiter", "Cement" => "Concrete", x => x }
}
pub fn costs(d: &Design) -> Vec<(&'static str, i32)> {
    let mut c: Vec<(&'static str, i32)> = vec![]; let mut add = |o: &[(&'static str, i32)]| for &(k, n) in o { match c.iter_mut().find(|x| x.0 == k) { Some(x) => x.1 += n, None => c.push((k, n)) } };
    for n in &d.nodes { match n.kind { Kind::Split => add(&[("IronPlate", 2), ("Cable", 2)]), Kind::Merge => add(&[("IronPlate", 2), ("IronRod", 2)]), Kind::Smart => add(&[("IronPlateReinforced", 2), ("Rotor", 2), ("CircuitBoardHighSpeed", 1)]), _ => {} } }
    for p in &d.posts { let k = if p.short { 1 } else { 2 }; add(&[("IronPlate", k), ("IronRod", k), ("Cement", k)]); }
    for e in &d.edges { for it in &e.items { let k = match it { Item::Lift { .. } => 2, Item::Belt { len, .. } => ((len / 200.0 - 0.01).ceil() as i32).max(1) }; for i in BELT_ITEMS[e.tier as usize - 1] { add(&[(i, k)]); } } }
    c
}
