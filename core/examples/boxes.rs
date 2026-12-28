//! boxes IN OUT SECONDS W,H,L...
use balancer_core::{layout::*, solver::*}; use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect(); let n = |i: usize| a[i].parse::<usize>().unwrap(); let g = solve(&Input { ins: n(0), outs: n(1), ..Default::default() }).unwrap(); let net = Net::new(&g);
    for b in &a[3..] { let v: Vec<i32> = b.split(',').map(|x| x.parse().unwrap()).collect(); let (tries, fits) = (AtomicU32::new(0), AtomicU32::new(0)); let best = std::sync::Mutex::new((f64::MAX, String::new())); let t = std::time::Instant::now();
        std::thread::scope(|s| for _ in 0..balancer_core::pool::threads() { s.spawn(|| { let mut sc = Scratch::default(); let ctl = Control::new(); while t.elapsed().as_secs_f64() < n(2) as f64 { let i = tries.fetch_add(1, Relaxed); if let Some(d) = attempt(&g, &net, (v[0], v[1], v[2]), true, false, i * 7919 + 1, None, false, &ctl, &mut sc) { fits.fetch_add(1, Relaxed); let mut b = best.lock().unwrap(); if d.size.cost() < b.0 { *b = (d.size.cost(), format!("{} x {} m", d.size.wide, d.size.deep)); } } } }); });
        println!("{b}: {} of {} fit, best {}", fits.load(Relaxed), tries.load(Relaxed), best.lock().unwrap().1); }
}
