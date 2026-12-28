use balancer_core::layout::*; use balancer_core::solver::*; use balancer_core::*;
use serde_json::Value;
fn dir(n: &str) -> String { format!("{}/tests/golden/{n}", env!("CARGO_MANIFEST_DIR")) }
fn v3(v: &Value) -> V3 { [0, 1, 2].map(|i| v[i].as_f64().unwrap()) }
fn design(v: &Value) -> Design {
    let u = |v: &Value| v.as_u64().unwrap() as u8;
    Design {
        nodes: v["nodes"].as_array().unwrap().iter().map(|n| PNode { kind: match n["type"].as_str().unwrap() { "in" => Kind::In, "out" => Kind::Out, "split" => Kind::Split, "merge" => Kind::Merge, _ => Kind::Smart }, rate: n["rate"].as_f64().unwrap_or(0.0), label: String::new(), x: n["x"].as_f64().unwrap(), y: n["y"].as_f64().unwrap(), z: n["z"].as_f64().unwrap(), rot: u(&n["rot"]), end: n.get("end").map(v3) }).collect(),
        edges: v["edges"].as_array().unwrap().iter().map(|e| PEdge { from: u(&e["from"]) as usize, to: u(&e["to"]) as usize, rate: e["rate"].as_f64().unwrap(), tag: match e["tag"].as_str() { Some("rest") => Tag::Rest, Some("take") => Tag::Take, _ => Tag::None }, looped: false, tier: u(&e["tier"]), da: u(&e["da"]), sb: u(&e["sb"]), items: e["items"].as_array().unwrap().iter().map(|i| if i["kind"] == "lift" { Item::Lift { p: v3(&i["p"]), height: i["height"].as_f64().unwrap(), open: u(&i["open"]), open_top: u(&i["openTop"]) } } else { Item::Belt { len: i["len"].as_f64().unwrap(), pts: i["pts"].as_array().unwrap().iter().map(|p| Point { p: v3(&p["p"]), arrive: v3(&p["arrive"]), leave: v3(&p["leave"]) }).collect() } }).collect() }).collect(),
        posts: v["posts"].as_array().unwrap().iter().map(|p| Post { x: p["x"].as_f64().unwrap(), y: p["y"].as_f64().unwrap(), z: p["z"].as_f64().unwrap(), short: false }).collect(),
        size: Size { dim: v["size"]["dim"].as_i64().unwrap() as i32, ..Default::default() }, net: None, spots: Default::default(),
    }
}
#[test]
fn costs_match() {
    for n in ["belts", "lifts", "smart"] {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(dir(&format!("{n}.json"))).unwrap()).unwrap(); let mut a: Vec<(String, i32)> = parts::costs(&design(&v["design"])).into_iter().map(|c| (c.0.into(), c.1)).collect();
        let c = &v["costs"]; let mut b: Vec<(String, i32)> = match c { Value::Object(m) => m.iter().map(|(k, n)| (k.clone(), n.as_i64().unwrap() as i32)).collect(), _ => c.as_array().unwrap().iter().map(|x| (x[0].as_str().unwrap().into(), x[1].as_i64().unwrap() as i32)).collect() }; a.sort(); b.sort(); assert_eq!(a, b, "{n}");
    }
}
const SIZES: [usize; 16] = [1, 2, 3, 4, 5, 6, 7, 9, 11, 13, 16, 23, 31, 42, 50, 60];
#[test]
fn any_number_to_any_number() {
    for ins in SIZES { for outs in SIZES { { let i = Input { ins, outs, ..Default::default() }; let g = solve(&i).unwrap_or_else(|e| panic!("{ins} to {outs}: {e}")); assert_eq!(g.belts, ins.min(outs));
        let out: Vec<f64> = g.nodes.iter().filter(|n| n.kind == Kind::Out).map(|n| n.rate).collect(); assert_eq!(out.len(), outs); assert!(out.iter().all(|o| (o - i.total() / outs as f64).abs() < 0.01)); assert!(g.edges.iter().all(|e| e.tier == 6 && e.rate <= 1200.01)); } } }
    for (split2, split3, merge3) in [(true, false, false), (false, true, false), (true, true, false), (false, true, true)] { for ins in [1, 2, 5, 11] { for outs in [2, 5, 7, 12] { { solve(&Input { ins, outs, split2, split3, merge3, max_tier: 3 }).unwrap(); } } } }
    for bad in [Input { ins: 0, ..Default::default() }, Input { outs: 0, ..Default::default() }, Input { outs: 2, split2: false, split3: false, ..Default::default() }] { assert!(solve(&bad).is_err()); }
}
#[test]
fn large_networks() {
    for (ins, outs) in [(200, 300), (300, 300), (1, 5000), (4000, 3), (1000, 700)] { let i = Input { ins, outs, ..Default::default() }; let g = solve(&i).unwrap_or_else(|e| panic!("{ins} to {outs}: {e}")); assert!(g.nodes.iter().filter(|n| n.kind == Kind::Out).all(|n| (n.rate - i.total() / outs as f64).abs() < 0.01)); }
}
#[test]
fn uneven_amounts_come_out_equal() {
    for (ins, outs) in [(1, 5), (3, 4), (4, 7), (11, 11)] { let g = solve(&Input { ins, outs, ..Default::default() }).unwrap(); let n = g.nodes.len(); let mut r = Rng::new(5);
        for _ in 0..3 { let mut feed: Vec<usize> = (0..ins).map(|_| r.below(6) * 4000).collect(); feed[0] += 40000; let total: usize = feed.iter().sum(); let mut turn = vec![0; n]; let mut got = vec![0usize; n]; let out: Vec<Vec<usize>> = (0..n).map(|k| g.edges.iter().filter(|e| e.from == k).map(|e| e.to).collect()).collect();
            for (k, c) in feed.iter().enumerate() { for _ in 0..*c { let mut at = k; while !out[at].is_empty() { let t = turn[at] % out[at].len(); turn[at] += 1; at = out[at][t]; } got[at] += 1; } }
            for (k, node) in g.nodes.iter().enumerate() { if node.kind == Kind::Out { let (a, b) = (got[k] as f64, total as f64 / outs as f64); assert!((a - b).abs() < b * 0.01, "{ins} to {outs}: {a} instead of {b}"); } } } }
}
fn full_speed(g: &Graph, what: &str, warm: usize, ticks: usize) {
    let n = g.nodes.len(); const ROOM: usize = 12; let (ins, outs) = (g.nodes.iter().filter(|n| n.kind == Kind::In).count(), g.nodes.iter().filter(|n| n.kind == Kind::Out).count()); let mut held = vec![0usize; g.edges.len()]; let mut turn = vec![0usize; n]; let (mut into, mut out) = (vec![0usize; n], vec![0usize; n]);
    let mut src = vec![vec![]; n]; let mut dst = vec![vec![]; n]; for (i, e) in g.edges.iter().enumerate() { dst[e.from].push(i); src[e.to].push(i); }
    for t in 0..ticks { let before = held.clone(); let count = t >= warm;
        for k in 0..n { let free = |i: &usize| before[*i] < ROOM; match g.nodes[k].kind {
            Kind::In => if free(&dst[k][0]) { held[dst[k][0]] += 1; if count { into[k] += 1; } },
            Kind::Out => if before[src[k][0]] > 0 { held[src[k][0]] -= 1; if count { out[k] += 1; } },
            Kind::Merge => if free(&dst[k][0]) && let Some(j) = (0..src[k].len()).map(|j| (turn[k] + j) % src[k].len()).find(|&j| before[src[k][j]] > 0) { held[src[k][j]] -= 1; held[dst[k][0]] += 1; turn[k] = j + 1; },
            _ => if before[src[k][0]] > 0 && let Some(j) = (0..dst[k].len()).map(|j| (turn[k] + j) % dst[k].len()).find(|&j| free(&dst[k][j])) { held[src[k][0]] -= 1; held[dst[k][j]] += 1; turn[k] = j + 1; } } } }
    let all = (ticks - warm) as f64; let share = (ins as f64 / outs as f64).min(1.0);
    for (k, x) in g.nodes.iter().enumerate() { if x.kind == Kind::In && ins <= outs { assert!(into[k] as f64 > all * 0.99, "{what}: an input runs at {:.1}%", into[k] as f64 / all * 100.0); } if x.kind == Kind::Out { assert!((out[k] as f64 / all - share).abs() < 0.01, "{what}: an output runs at {:.1}% instead of {:.1}%", out[k] as f64 / all * 100.0, share * 100.0); } }
}
#[test]
fn nothing_slows_down_at_full_speed() { for ins in 1..=6 { for outs in 1..=7 { full_speed(&solve(&Input { ins, outs, ..Default::default() }).unwrap(), &format!("{ins} to {outs}"), 30000, 60000); } } }
fn tower_of(ins: usize, outs: usize) {
    let i = Input { ins, outs, ..Default::default() }; let what = format!("tower {ins} to {outs}"); let d = tower::build(&i, &Options::default(), usize::MAX).unwrap_or_else(|| panic!("no {what}")); let g = d.net.as_deref().unwrap(); check::rules(&d).and_then(|_| check::balance(g, &d)).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(g.nodes.iter().filter(|n| n.kind == Kind::In).count(), ins); assert_eq!(g.nodes.iter().filter(|n| n.kind == Kind::Out).count(), outs);
    let most = d.nodes.iter().map(|n| ((n.z - 100.0) / 200.0).round() as i32).max().unwrap(); for n in d.nodes.iter().filter(|n| !n.kind.is_pin()) { assert!(n.z < 101.0 || d.nodes.iter().any(|m| !m.kind.is_pin() && (m.x - n.x).abs() < 1.0 && (m.y - n.y).abs() < 1.0 && (n.z - m.z - 200.0).abs() < 1.0), "{what}: something floats"); } assert!(most < 23);
    for e in &d.edges { assert!(e.rate > 0.0 && e.rate <= TIERS[e.tier as usize - 1] * 1.000001, "{what}: a belt shows {} per min", e.rate); } let sum: f64 = d.nodes.iter().filter(|n| n.kind == Kind::Out).map(|n| n.rate).sum(); assert!((sum - i.total()).abs() < 0.01 * sum, "{what}: {sum} per min comes out");
    let warm = 20000.max(g.nodes.len() * 60); full_speed(g, &what, warm, warm + 12000);
}
fn towers(part: usize) { for ins in 1..=14 { for outs in 1..=14 { if (ins, outs) != (1, 1) && (ins * 14 + outs) % 3 == part { tower_of(ins, outs); } } } }
#[test] fn towers_small_1() { towers(0) }
#[test] fn towers_small_2() { towers(1) }
#[test] fn towers_small_3() { towers(2) }
#[test] fn towers_middle() { for (a, b) in [(15, 15), (16, 16), (17, 17), (18, 18), (19, 19), (23, 23), (20, 14), (14, 20), (17, 31), (39, 35), (27, 20)] { tower_of(a, b); } }
#[test] fn towers_huge() { for (a, b) in [(100, 100), (200, 200)] { let i = Input { ins: a, outs: b, ..Default::default() }; let d = tower::build(&i, &Options::default(), usize::MAX).unwrap(); let g = d.net.as_deref().unwrap(); check::rules(&d).unwrap(); check::balance(g, &d).unwrap(); } }
#[test] fn towers_big() { for (a, b) in [(36, 36), (50, 30), (50, 50), (64, 64), (60, 14), (37, 37)] { tower_of(a, b); } }
#[test] fn towers_lopsided() { for (a, b) in [(1, 24), (1, 100), (3, 80), (5, 40), (40, 5), (100, 1), (2, 17)] { tower_of(a, b); } for k in 0..3 { let d = tower::build(&Input { ins: 8, outs: 8, ..Default::default() }, &Options { designer: Some(k), ..Default::default() }, usize::MAX).unwrap(); assert!(d.size.wide.max(d.size.deep) <= DESIGNERS[k].m); } }
#[test]
fn layouts_keep_every_rule() {
    for (ins, outs, ramps, lifts) in [(1, 1, true, true), (1, 2, true, true), (1, 9, true, false), (2, 3, true, true), (1, 3, false, false), (4, 4, true, true), (1, 5, true, true), (2, 8, true, true), (3, 3, true, true)] {
        let g = solve(&Input { ins, outs, ..Default::default() }).unwrap(); let d = pool::Search::new(None).run(&g, &Options { ramps, lifts, ..Default::default() }, &pool::Limits { patience: 60, most: 700, ..Default::default() }).unwrap_or_else(|| panic!("{ins} to {outs}: no layout"));
        check::rules(&d).and_then(|_| check::balance(d.network(&g), &d)).unwrap_or_else(|e| panic!("{ins} to {outs}: {e}")); assert!(d.posts.iter().all(|p| !d.nodes.iter().any(|n| !n.kind.is_pin() && (n.x - p.x).abs() < 1.0 && (n.y - p.y).abs() < 1.0)));
    }
    assert_eq!(pool::BROKEN.load(std::sync::atomic::Ordering::Relaxed), 0);
}
#[test]
fn four_to_four_as_small_as_by_hand() {
    let g = solve(&Input { ins: 4, outs: 4, ..Default::default() }).unwrap(); let d = pool::Search::new(None).run(&g, &Options::default(), &pool::Limits { most: 12000, ..Default::default() }).unwrap();
    assert!(d.size.wide * d.size.deep <= 280.0, "{} x {}", d.size.wide, d.size.deep); check::rules(&d).and_then(|_| check::balance(d.network(&g), &d)).unwrap();
}
#[test]
fn tries_are_counted() {
    let g = solve(&Input { ins: 2, outs: 3, ..Default::default() }).unwrap(); let s = pool::Search::new(None); s.run(&g, &Options::default(), &pool::Limits::only_tries(150)); assert_eq!(s.board.lock().unwrap().tried, 150);
    let s = pool::Search::new(None); std::thread::scope(|t| { t.spawn(|| s.run(&g, &Options::default(), &pool::Limits::only_tries(pool::ENDLESS))); std::thread::sleep(std::time::Duration::from_millis(3000)); for _ in 0..600 { if s.board.lock().unwrap().tried > 400 { break; } std::thread::sleep(std::time::Duration::from_millis(100)); } let b = s.board.lock().unwrap(); assert!(!b.done && b.tried > 400, "{}", b.tried); drop(b); s.stop(); });
}
#[test]
fn broken_layouts_are_caught() {
    let g = solve(&Input { ins: 4, outs: 4, ..Default::default() }).unwrap(); let d = pool::Search::new(None).run(&g, &Options::default(), &pool::Limits { patience: 30, most: 500, ..Default::default() }).unwrap(); let d = (*d).clone();
    check::rules(&d).unwrap(); let part = d.nodes.iter().position(|n| !n.kind.is_pin()).unwrap(); let bad = |what: &str, f: &dyn Fn(&mut Design)| { let mut c = d.clone(); f(&mut c); assert!(check::rules(&c).is_err(), "missed: {what}"); };
    bad("no poles", &|c| c.posts.clear()); bad("part moved", &|c| c.nodes[part].x += 400.0); bad("part lifted", &|c| c.nodes[part].z += 200.0); bad("part turned", &|c| c.nodes[part].rot ^= 1); bad("joint", &|c| { let i = c.edges[0].items[0].clone(); c.edges[0].items.push(i); });
    bad("belt bent off", &|c| if let Item::Belt { pts, .. } = &mut c.edges[0].items[0] { pts.last_mut().unwrap().p[1] += 100.0; }); bad("shared port", &|c| { let e = c.edges.iter().find(|e| e.from == part).unwrap().clone(); c.edges.push(e); });
    bad("two in one spot", &|c| { let n = c.nodes[part].clone(); let o = c.nodes.iter().rposition(|n| !n.kind.is_pin()).unwrap(); (c.nodes[o].x, c.nodes[o].y, c.nodes[o].z) = (n.x, n.y, n.z); });
    let alone = |z: f64, poles: bool, under: bool| { let mut c = Design::default(); let n = PNode { kind: Kind::Split, rate: 0.0, label: String::new(), x: 0.0, y: 0.0, z, rot: 0, end: None }; if under { c.nodes.push(PNode { z: z - 200.0, ..n.clone() }); } c.nodes.push(n); if poles { c.posts.push(Post { x: 0.0, y: 0.0, z: z - 300.0, short: false }); } check::rules(&c) };
    assert!(alone(100.0, false, false).is_ok() && alone(300.0, false, true).is_ok()); assert!(alone(300.0, false, false).is_err()); assert!(alone(300.0, true, false).unwrap_err().contains("not on the floor"));
    let c = &mut d.clone(); c.edges[0].tier = 1; assert!(check::balance(&g, c).is_err()); let mut c = d.clone(); let o: Vec<usize> = (0..c.edges.len()).filter(|&i| c.nodes[c.edges[i].to].kind == Kind::Out).collect(); let first = c.edges[0].to; c.edges[o[0]].from = first; assert!(check::balance(&g, &c).is_err());
}
