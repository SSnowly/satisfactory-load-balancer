pub use balancer_core::project::Request;
use serde::{Deserialize, Serialize};
#[cfg(target_family = "wasm")]
use crate::link::{store as write, stored as read};
#[cfg(not(target_family = "wasm"))]
pub use disk::*;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Settings { pub in_n: usize, pub out_n: usize, pub tries: u32, pub endless: bool, pub tier: usize, pub designer: Option<usize>, pub max_layers: i32, pub split2: bool, pub split3: bool, pub merge3: bool, pub lifts: bool, pub ramps: bool, pub moving: bool, pub by_tier: bool,
    pub threads: usize }
impl Default for Settings { fn default() -> Self { Settings { in_n: 1, out_n: 9, tries: 0, endless: false, tier: 6, designer: None, max_layers: 23, split2: true, split3: true, merge3: true, lifts: true, ramps: true, moving: true, by_tier: false, threads: 0 } } }

#[cfg(not(target_family = "wasm"))]
mod disk {
use std::{fs, path::PathBuf};
fn local() -> Option<PathBuf> { std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from) }
pub fn folder() -> Option<PathBuf> { let f = local()?.join("SatisfactoryLoadBalancer"); fs::create_dir_all(&f).ok()?; Some(f) }
fn file() -> Option<PathBuf> { std::env::var_os("BALANCER_SETTINGS").map(PathBuf::from).or_else(|| Some(folder()?.join("settings.json"))) }
pub fn read() -> Option<Vec<u8>> { fs::read(file()?).ok() }
pub fn write(b: &[u8]) { if let Some(f) = file() { let _ = f.parent().map(fs::create_dir_all); let _ = fs::write(f, b); } }
}
impl Settings {
    pub fn request(&self) -> Request { Request { in_n: self.in_n, out_n: self.out_n, tier: self.tier, designer: self.designer, max_layers: self.max_layers, split2: self.split2, split3: self.split3, merge3: self.merge3, lifts: self.lifts, ramps: self.ramps } }
    pub fn take(&mut self, r: &Request) { (self.in_n, self.out_n, self.tier, self.designer, self.max_layers) = (r.in_n, r.out_n, r.tier, r.designer, r.max_layers); (self.split2, self.split3, self.merge3, self.lifts, self.ramps) = (r.split2, r.split3, r.merge3, r.lifts, r.ramps); }
    pub fn load() -> Settings {
        let mut s: Settings = read().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        s.tier = s.tier.clamp(1, 6); s.designer = s.designer.filter(|&d| d < balancer_core::layout::DESIGNERS.len()); s
    }
    pub fn store(&self) { write(&serde_json::to_vec_pretty(self).unwrap()); }
}
pub fn safe(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect(); let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.trim_end_matches(['.', ' ']).chars().take(60).collect(); let s = s.trim_end_matches(['.', ' ']); let stem = s.split('.').next().unwrap().trim().to_uppercase();
    if s.is_empty() || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit())) { "Balancer".into() } else { s.into() }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() { for (a, b) in [("a/b:c", "a b c"), ("  x .. ", "x"), ("..\\..\\up", ".. .. up"), ("", "Balancer"), ("con", "Balancer"), ("COM1.x", "Balancer"), ("Balancer 1 to 9, 75 per min", "Balancer 1 to 9, 75 per min")] { assert_eq!(safe(a), b); } assert_eq!(safe(&"é".repeat(80)).chars().count(), 60); }
}
