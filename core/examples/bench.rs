//! bench [most seconds each] [IN-OUT ...], "parts" first prints only the networks
use balancer_core::{layout::{Item, Options}, pool::*, solver::*, *}; use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect(); let only = a.first().is_some_and(|x| x == "parts"); let secs = a.first().and_then(|x| x.parse::<f64>().ok()).unwrap_or(3.0); let pair = |s: &str| { let (a, b) = s.split_once('-').unwrap(); (a.parse().unwrap(), b.parse().unwrap()) };
    let mut list: Vec<(usize, usize)> = a.iter().skip(1).map(|s| pair(s)).collect(); if list.is_empty() { list = ["1-2", "1-3", "1-5", "1-9", "2-2", "2-3", "3-2", "3-3", "4-4", "2-8", "6-2", "5-5", "6-6", "8-8", "11-11", "13-15", "20-20", "50-50"].map(pair).to_vec(); }
    for (ins, outs) in list { let t = Instant::now(); let env = |k: &str| std::env::var_os(k).is_none(); let g = solve(&Input { ins, outs, merge3: env("NO_MERGE3"), split3: env("NO_SPLIT3"), ..Default::default() }).unwrap(); let ms = t.elapsed().as_secs_f64() * 1e3; print!("{ins}-{outs}: {} parts, {} belts, {} loops, solved in {ms:.0} ms", g.parts(), g.edges.len(), g.edges.iter().filter(|e| e.looped).count()); if only { println!(); continue; }
        let s = Search::new(None); let o = Options::default(); let d = s.run(&g, &o, &Limits { idle: u64::MAX / 2, patience: u32::MAX, most: (secs * 1000.0) as u64, budget: (14000.0) as u64, ..Default::default() }); let b = s.board.lock().unwrap();
        println!(" | {}, {} tries, {} fitted", d.map_or("NO LAYOUT".into(), |d| { check::rules(&d).and_then(|_| check::balance(&g, &d)).unwrap();
            format!("{} x {} m, {} high, {} lifts, {}, first after {} ms", d.size.wide, d.size.deep, d.size.l, d.edges.iter().filter(|e| matches!(e.items[0], Item::Lift { .. })).count(), d.size.name.unwrap_or("TOO BIG"), b.first_ms.unwrap_or(0)) }), b.tried, b.found); }
    println!("{} layouts thrown away by the rule check", BROKEN.load(std::sync::atomic::Ordering::Relaxed));
}
