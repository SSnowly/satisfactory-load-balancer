//! moves [-v] IN-OUT...
use balancer_core::{edit, layout::Options, solver::Input, tower};
fn main() {
    let v = std::env::args().any(|a| a == "-v");
    for a in std::env::args().skip(1).filter(|a| a != "-v") { let (i, o) = a.split_once('-').unwrap(); let d = tower::build(&Input { ins: i.parse().unwrap(), outs: o.parse().unwrap(), ..Default::default() }, &Options::default(), usize::MAX).unwrap();
        if v { for (k, n) in d.nodes.iter().enumerate() { println!("{k} {:?} {} {} {} r{} {:?}", n.kind, n.x, n.y, n.z, n.rot, n.end); } for (k, e) in d.edges.iter().enumerate() { println!("  {k}: {} -> {} da{} sb{}", e.from, e.to, e.da, e.sb); } }
        let mut seen = std::collections::HashSet::new(); let mut why = std::collections::BTreeMap::<String, usize>::new(); let mut most = 0.0f64;
        for k in 0..d.nodes.len() { let s = edit::stack(&d, k); if !seen.insert(s[0]) || seen.len() > 60 { continue; } let m = edit::Mover::new(&d, &s);
            for by in [[100.0, 0.0], [-100.0, 0.0], [0.0, 200.0], [0.0, -400.0], [300.0, 300.0], [-900.0, 1200.0]] { let t = std::time::Instant::now(); let r = m.place(by, 0, std::time::Duration::from_millis(std::env::var("MS").ok().and_then(|v| v.parse().ok()).unwrap_or(400))); most = most.max(t.elapsed().as_secs_f64() * 1e3); let w = r.map_or_else(|e| e.1, |(_, at)| if at == by { "exact".into() } else if v { format!("at {at:?}") } else { "close by".into() }); if v { println!("{k} {:?} {by:?}: {w}", d.nodes[k].kind); } *why.entry(format!("{}{w}", if d.nodes[k].kind.is_pin() { "ends: " } else { "" })).or_default() += 1; }
            if !d.nodes[k].kind.is_pin() { let r = m.place([0.0; 2], 1, std::time::Duration::from_millis(1500)); *why.entry(if r.is_ok() { "turned" } else { "NOT turned" }.into()).or_default() += 1; } }
        println!("{a}: {why:?}, slowest {most:.0} ms"); }
}
