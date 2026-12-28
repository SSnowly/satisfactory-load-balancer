//! tower IN-OUT...
use balancer_core::{layout::Options, solver::Input, tower::build}; use std::time::Instant;
fn main() { for a in std::env::args().skip(1) { let (n, m) = a.split_once('-').unwrap(); let t = Instant::now(); let d = build(&Input { ins: n.parse().unwrap(), outs: m.parse().unwrap(), ..Default::default() }, &Options::default(), usize::MAX); let ms = t.elapsed().as_millis();
    match d { Some(d) => println!("{a}: {} parts, {} belts, {} x {} m, {} levels, {}, {ms} ms", d.net.as_ref().unwrap().parts(), d.edges.len(), d.size.wide, d.size.deep, d.size.l, d.size.name.unwrap_or("TOO BIG")), None => println!("{a}: none, {ms} ms") } } }
