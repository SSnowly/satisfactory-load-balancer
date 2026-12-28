//! trades SECONDS ROWS... prints core/src/trades.txt
//! Each line: rows, then per step the swaps as row:level:level.
use balancer_core::Rng;
type Swap = (u8, u8, u8);
fn play(goal: &[Vec<u8>], cap0: i32, odd: usize, keep: bool) -> (i64, Vec<Vec<Swap>>) {
    let n = goal.len(); let mut g = goal.to_vec(); let mut left: i64 = g.iter().enumerate().map(|(i, v)| v.iter().map(|x| (*x as i64 - i as i64).abs()).sum::<i64>()).sum(); let mut cost = 0; let mut steps = vec![]; let mut idle = 0; let mut cap = cap0; let mut t = odd; let mut list: Vec<(i32, u8, u8)> = vec![];
    while left > 0 { let mut most = 0; let mut step = vec![]; let mut a = t % 2; t += 1;
        while a + 1 < n { list.clear(); for x in 0..n { let up = g[a][x] as i32 - a as i32; if up <= 0 { continue; } for y in (x as i32 - cap).max(0)..=(x as i32 + cap).min(n as i32 - 1) { let down = a as i32 + 1 - g[a + 1][y as usize] as i32; if y != x as i32 && down > 0 { list.push((-(up + down) * 16 + (y - x as i32).abs(), x as u8, y as u8)); } } }
            list.sort_unstable(); let (mut used, mut sum) = (0u32, 0); let mut took: Vec<(u8, u8)> = vec![]; for &(_, x, y) in &list { let m = 1 << x | 1 << y; if used & m != 0 || took.iter().any(|t| (t.0 < x) != (t.1 < y)) { continue; } used |= m; took.push((x, y)); let (gx, gy) = (g[a][x as usize], g[a + 1][y as usize]); g[a][x as usize] = gy; g[a + 1][y as usize] = gx; sum += 2; most = most.max((x as i32 - y as i32).abs()); if keep { step.push((a as u8, x, y)); } }
            left -= sum; a += 2; }
        if most == 0 { idle += 1; if !(steps.is_empty() && cost == 0) { cost += 4; if keep { steps.push(vec![]); } } if idle > 1 { cap += 1; if cap > n as i32 + 1 { return (cost + left * 40 + 500, steps); } } } else { idle = 0; cap = cap0; cost += 4 + 3 * most as i64; if keep { steps.push(step); } } if cost > 3000 { return (cost + left * 40, steps); } }
    (cost, steps)
}
fn pattern(n: usize, secs: f64) -> (i64, Vec<Vec<Swap>>) {
    let h = n / 2; let mut best = (i64::MAX, vec![]); let t0 = std::time::Instant::now(); let mut r = Rng::new(n as u32);
    while t0.elapsed().as_secs_f64() < secs {
        let kind = |r: &mut Rng| -> Vec<Vec<usize>> { let t = r.below(3); let shift = r.below(h); (0..h).map(|k| (0..h).map(|i| match t { 0 if h.is_power_of_two() => i ^ k, 1 => (i + k) % h, _ => (k + shift + h - i) % h }).collect()).collect() };
        let q = [kind(&mut r), kind(&mut r), kind(&mut r), kind(&mut r)]; let mut order: Vec<usize> = (0..h).collect(); for i in (1..h).rev() { order.swap(i, r.below(i + 1)); } let mut order2 = order.clone(); for i in (1..h).rev() { order2.swap(i, r.below(i + 1)); }
        let near: Vec<Vec<usize>> = (0..h).map(|k| (0..n).map(|i| if i < h { q[0][order[k]][i] } else { h + q[1][order2[k]][i - h] }).collect()).collect(); let far: Vec<Vec<usize>> = (0..h).map(|k| (0..n).map(|i| if i < h { h + q[2][order[k]][i] } else { q[3][order2[k]][i - h] }).collect()).collect();
        let odd = r.below(2); let mut steps: Vec<Vec<Swap>> = vec![]; let mut most = 0;
        let mut near_left: Vec<usize> = (0..h).collect();
        for (k, f) in far.iter().enumerate() {
            let mut pick: Option<(usize, usize, Vec<Vec<Swap>>)> = None; for (at, &nk) in near_left.iter().enumerate() { for side in 0..2 { let mut a = [f.clone(), near[nk].clone()]; let mut run = vec![]; let mut t = odd; while a.iter().any(|v| v.windows(2).any(|w| w[0] > w[1])) { let mut step = vec![]; let mut c = t % 2; t += 1; while c + 1 < n { for (m, v) in a.iter_mut().enumerate() { if v[c] > v[c + 1] { v.swap(c, c + 1); let x = 2 * k + (c + side + m) % 2; step.push((c as u8, x as u8, (x ^ 1) as u8)); break; } } c += 2; } run.push(step); if run.len() > 3 * n { break; } }
                if pick.as_ref().is_none_or(|p| run.len() < p.1) { pick = Some((at, run.len(), run)); } } }
            let (at, len, run) = pick.unwrap(); near_left.remove(at); most = most.max(len); while steps.len() < len { steps.push(vec![]); } for (s, r) in steps.iter_mut().zip(run) { s.extend(r); }
        }
        while steps.first().is_some_and(|s| s.is_empty()) { steps.remove(0); } let c = steps.iter().map(|s| if s.is_empty() { 4 } else { 7 }).sum::<i64>(); if c < best.0 { for s in &mut steps { s.sort_unstable(); } best = (c, steps); }
    }
    best
}
fn main() {
    let a: Vec<usize> = std::env::args().skip(1).map(|x| x.parse().unwrap()).collect(); let secs = a[0] as f64;
    let out: Vec<_> = std::thread::scope(|s| a[1..].iter().map(|&n| s.spawn(move || { let mut best: (i64, Vec<Vec<Swap>>) = (i64::MAX, vec![]); let t0 = std::time::Instant::now(); let mut seed = 1;
        while t0.elapsed().as_secs_f64() < secs && !(n == 2 && seed > 50) { seed += 1; let mut r = Rng::new(seed * 77 + n as u32); let cap = 1 + r.below(if n > 4 { 2 } else { n - 1 }) as i32; let odd = r.below(2);
            let mut goal: Vec<Vec<u8>> = (0..n).map(|i| (0..n).map(|z| if seed % 2 == 0 { ((i + z) % n) as u8 } else { ((n * 2 - 1 - i - z) % n) as u8 }).collect()).collect(); if seed % 4 > 0 {
                let mut k: Vec<usize> = (0..n).collect(); if seed % 4 == 1 { for i in (1..n).rev() { k.swap(i, r.below(i + 1)); } } else { let half = n.div_ceil(2); k = (0..n).map(|z| if z % 2 == 0 { z / 2 } else { half + z / 2 }).collect(); }
                goal = (0..n).map(|i| (0..n).map(|z| if seed % 4 == 3 { ((k[z % n] + 2 * n - i) % n) as u8 } else { ((i + k[z % n]) % n) as u8 }).collect()).collect(); }
            if seed % 12 == 0 { for v in &mut goal { for i in (1..n).rev() { v.swap(i, r.below(i + 1)); } } }
            let mut at = play(&goal, cap, odd, false).0; let rounds = (secs / 8.0).max(0.2); let t1 = std::time::Instant::now(); let mut heat = 12.0; let mut k = 0u32;
            while { k += 1; if k % 64 == 0 { heat = 12.0 * (1.0 - t1.elapsed().as_secs_f64() / rounds); } heat > 0.0 } { let i = r.below(n); let (x, y) = (r.below(n), r.below(n)); if x == y { continue; } if k % 8 == 0 { let was = goal.clone(); let j = if k % 16 == 0 { n } else { i + 1 + r.below(n - i) }; for v in &mut goal[if j == n { 0 } else { i }..j] { v.swap(x, y); } let c = play(&goal, cap, odd, false).0; if c <= at || r.f() < ((at - c) as f64 / heat.max(0.05)).exp() { at = c; if c < best.0 { best = play(&goal, cap, odd, true); } } else { goal = was; } continue; } goal[i].swap(x, y); let c = play(&goal, cap, odd, false).0; if c <= at || r.f() < ((at - c) as f64 / heat.max(0.05)).exp() { at = c; } else { goal[i].swap(x, y); } if c < best.0 { goal[i].swap(0, 0); let p = play(&if at == c { goal.clone() } else { let mut g = goal.clone(); g[i].swap(x, y); g }, cap, odd, true); if p.0 == c && c < 3000 { best = p; } } if n == 2 { break; } } }
        if n % 2 == 0 { let p = pattern(n, secs / 3.0); if p.0 < best.0 { best = p; } } (n, best) })).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
    for (n, (c, steps)) in out { eprintln!("{n} rows: {} steps, {c} m", steps.len()); println!("{n} {}", steps.iter().map(|s| s.iter().map(|(a, x, y)| format!("{a}:{x}:{y}")).collect::<Vec<_>>().join(",")).map(|s| if s.is_empty() { "-".into() } else { s }).collect::<Vec<String>>().join(" ")); }
}
