use crate::{Edge, Graph, Kind, Node, Rng, TIERS, Tag};

const EPS: f64 = 1e-9;

#[derive(Clone, Copy, Debug)]
pub struct Input { pub ins: usize, pub outs: usize, pub max_tier: usize, pub split2: bool, pub split3: bool, pub merge3: bool }
impl Default for Input { fn default() -> Self { Input { ins: 1, outs: 1, max_tier: 6, split2: true, split3: true, merge3: true } } }
impl Input {
    pub fn full(&self) -> usize { self.ins.min(self.outs).max(1) }
    pub fn total(&self) -> f64 { self.full() as f64 * TIERS[self.max_tier - 1] }
}

fn mergers_for(k: usize, ways: usize) -> usize { if k <= 1 { 0 } else { (k - 1).div_ceil(ways - 1) } }
#[derive(Clone, Copy, PartialEq)]
struct Line { from: usize, back: f64 }
fn load(l: Line, share: f64, full: usize, outs: usize) -> f64 { l.from.min(full) as f64 * share + l.back * full as f64 / outs as f64 }
fn pack(lines: &[Line], share: f64, full: usize, outs: usize) -> (Vec<Vec<usize>>, Vec<Line>) {
    let w = |l: &Line| load(*l, share, full, outs); let mut order: Vec<usize> = (0..lines.len()).collect(); order.sort_by(|&a, &b| w(&lines[b]).total_cmp(&w(&lines[a])));
    let (mut bins, mut sums): (Vec<Vec<usize>>, Vec<Line>) = (vec![], vec![]); let (mut at, mut was) = (0, None);
    for i in order {
        if was != Some(lines[i]) { at = 0; was = Some(lines[i]); }
        while at < sums.len() && w(&Line { from: sums[at].from + lines[i].from, back: sums[at].back + lines[i].back }) > 1.0 + EPS { at += 1; }
        if at < sums.len() { bins[at].push(i); sums[at].from += lines[i].from; sums[at].back += lines[i].back; } else { bins.push(vec![i]); sums.push(lines[i]); }
    }
    (bins, sums)
}

struct Plan { ends: usize, ways: Vec<usize>, groups: Vec<Vec<Vec<usize>>>, loops: Vec<usize>, parts: usize }
fn spare(from: usize, size: usize, outs: usize, full: usize) -> bool { from >= outs && size * full <= outs }
fn plan(inp: &Input, ends: usize, ways: &[usize], beat: usize) -> Option<Plan> {
    let (n, m, full, mw) = (inp.ins, inp.outs, inp.full(), if inp.merge3 { 3 } else { 2 });
    let (mut open, mut size) = (vec![0], ends); let (mut rounds, mut loops) = (vec![(1, 0)], vec![]);
    for w in ways { size /= w; let mut next = vec![]; let mut back = 0; for g in open { for k in 0..*w { let f = g + k * size; if spare(f, size, m, full) { loops.push((f, size)); back += 1; } else { next.push(f); } } } open = next; rounds.push((open.len(), back)); }
    loops.sort_unstable(); let loops: Vec<usize> = loops.into_iter().map(|l| l.1).collect();
    let mut lines = vec![Line { from: 1, back: 0.0 }; n]; for j in &loops { lines.push(Line { from: 0, back: *j as f64 }); } let mut share = 1.0;
    let (mut groups, mut parts) = (vec![], 0);
    for (r, (open, back)) in rounds.iter().enumerate() {
        let (bins, sums) = pack(&lines, share, full, m); parts += back * mergers_for(lines.len(), mw) + open * bins.iter().map(|b| mergers_for(b.len(), mw)).sum::<usize>();
        if let Some(w) = ways.get(r) { parts += open * bins.len(); share /= *w as f64; lines = sums.iter().map(|s| Line { from: s.from, back: s.back / *w as f64 }).collect(); } else if bins.len() != 1 { return None; }
        if parts >= beat { return None; } groups.push(bins);
    }
    Some(Plan { ends, ways: ways.to_vec(), groups, loops, parts })
}
fn orders(twos: usize, threes: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    if out.len() >= 160 { return; } if twos + threes == 0 { out.push(cur.clone()); return; }
    if threes > 0 { cur.push(3); orders(twos, threes - 1, cur, out); cur.pop(); } if twos > 0 { cur.push(2); orders(twos - 1, threes, cur, out); cur.pop(); }
}

const HOLE: usize = usize::MAX;
struct Build<'a> { g: Graph, inp: &'a Input, plan: &'a Plan, outs: Vec<usize>, sources: Vec<usize> }
impl Build<'_> {
    fn add(&mut self, kind: Kind, label: String) -> usize { self.g.nodes.push(Node { kind, rate: 0.0, label }); self.g.nodes.len() - 1 }
    fn wire(&mut self, from: usize, to: usize) { self.g.edges.push(Edge { from, to, rate: 0.0, tag: Tag::None, looped: false, tier: self.inp.max_tier as u8 }); }
    fn merge(&mut self, mut s: std::collections::VecDeque<usize>) -> usize {
        let ways = if self.inp.merge3 { 3 } else { 2 };
        while s.len() > 1 { let take = if ways == 3 && s.len() % 2 == 0 { 2 } else { ways }; let n = self.add(Kind::Merge, String::new()); for _ in 0..take { let x = s.pop_front().unwrap(); self.wire(x, n); } s.push_back(n); }
        s[0]
    }
    fn group(&mut self, from: usize, size: usize, round: usize, lines: Vec<usize>) {
        if round > 0 && spare(from, size, self.inp.outs, self.inp.full()) { let s = self.merge(lines.into()); self.sources.push(s); return; }
        let plan = self.plan; let lines: Vec<usize> = plan.groups[round].iter().map(|b| self.merge(b.iter().map(|&i| lines[i]).collect())).collect();
        let Some(&w) = plan.ways.get(round) else { let o = self.outs[from]; self.wire(lines[0], o); return };
        let split: Vec<usize> = lines.into_iter().map(|l| { let n = self.add(Kind::Split, String::new()); self.wire(l, n); n }).collect();
        for k in 0..w { self.group(from + k * size / w, size / w, round + 1, split.clone()); }
    }
}

struct Wires { first_in: Vec<u32>, ins: Vec<u32>, first_out: Vec<u32>, outs: Vec<u32> }
impl Wires {
    fn new(g: &Graph) -> Self {
        let list = |key: &dyn Fn(&Edge) -> usize| { let mut first = vec![0u32; g.nodes.len() + 1]; for e in &g.edges { first[key(e) + 1] += 1; } for k in 0..g.nodes.len() { first[k + 1] += first[k]; } let mut at = first.clone(); let mut v = vec![0u32; g.edges.len()]; for (i, e) in g.edges.iter().enumerate() { let a = &mut at[key(e)]; v[*a as usize] = i as u32; *a += 1; } (first, v) };
        let ((first_in, ins), (first_out, outs)) = (list(&|e| e.to), list(&|e| e.from)); Wires { first_in, ins, first_out, outs }
    }
    fn feeding(&self, k: usize) -> &[u32] { &self.ins[self.first_in[k] as usize..self.first_in[k + 1] as usize] }
    fn leaving(&self, k: usize) -> &[u32] { &self.outs[self.first_out[k] as usize..self.first_out[k + 1] as usize] }
    fn flow(&self, feed: &[f64]) -> Vec<f64> {
        let mut f = vec![0.0f64; self.ins.len()]; let tiny = 1e-13 * feed.iter().sum::<f64>();
        for _ in 0..5000 { let mut d = 0.0f64; for k in 0..feed.len() { let out = self.leaving(k); if out.is_empty() { continue; } let v = (feed[k] + self.feeding(k).iter().map(|&i| f[i as usize]).sum::<f64>()) / out.len() as f64; for &i in out { d = d.max((f[i as usize] - v).abs()); f[i as usize] = v; } } if d <= tiny { break; } }
        f
    }
}
pub fn verify(g: &Graph, full: usize) -> Result<Vec<f64>, String> {
    let n = g.nodes.len(); let feeds: Vec<usize> = (0..n).filter(|&k| g.nodes[k].kind == Kind::In).collect(); let ends: Vec<usize> = (0..n).filter(|&k| g.nodes[k].kind == Kind::Out).collect(); if feeds.is_empty() || ends.is_empty() { return Err("no inputs or outputs".into()); }
    if g.edges.iter().any(|e| e.from >= n || e.to >= n) || g.edges.len() > u32::MAX as usize / 2 { return Err("a belt leads nowhere".into()); } let w = Wires::new(g);
    for (k, node) in g.nodes.iter().enumerate() { let (i, o) = (w.feeding(k).len(), w.leaving(k).len()); if !match node.kind { Kind::In => i == 0 && o == 1, Kind::Out => i == 1 && o == 0, Kind::Merge => (1..=3).contains(&i) && o == 1, _ => i == 1 && (1..=3).contains(&o) } { return Err("a part has the wrong number of belts".into()); } }
    let run = |amounts: &mut dyn FnMut(usize) -> f64| -> Result<Vec<f64>, String> { let mut feed = vec![0.0; n]; for (c, &k) in feeds.iter().enumerate() { feed[k] = amounts(c); } let each = feed.iter().sum::<f64>() / ends.len() as f64; let f = w.flow(&feed);
        if ends.iter().any(|&k| (f[w.feeding(k)[0] as usize] - each).abs() > 1e-6 * each) { return Err("the outputs aren't equal for every input".into()); } Ok(f) };
    let over = || Err("a belt gets more than it can carry when the inputs are full".to_string());
    if feeds.len() * g.edges.len() <= 3_000_000 {
        let mut most = vec![vec![]; g.edges.len()]; for c in 0..feeds.len() { for (m, x) in most.iter_mut().zip(run(&mut |i| (i == c) as u8 as f64)?) { m.push(x); } }
        for mut m in most { m.sort_by(|a, b| b.total_cmp(a)); if m.iter().take(full).sum::<f64>() > 1.0 + 1e-6 { return over(); } }
    } else { let mut r = Rng::new(77); for _ in 0..2 { run(&mut |_| r.f())?; let mut pick = vec![0.0; feeds.len()]; let mut left = full.min(feeds.len()); while left > 0 { let i = r.below(feeds.len()); if pick[i] == 0.0 { pick[i] = 1.0; left -= 1; } } if run(&mut |i| pick[i])?.iter().any(|x| *x > 1.0 + 1e-6) { return over(); } } }
    let each = g.total / feeds.len() as f64; run(&mut |_| each)
}

pub fn solve(inp: &Input) -> Result<Graph, String> {
    let (n, m) = (inp.ins, inp.outs); if n == 0 { return Err("It needs at least 1 input.".into()); } if m == 0 { return Err("It needs at least 1 output.".into()); }
    if m > 1 && !inp.split2 && !inp.split3 { return Err("Turn on 2-way or 3-way splits, otherwise nothing can be divided.".into()); }
    let mut kinds = vec![]; for a in 0..63u32 { for b in 0..40u32 { let Some(k) = 2usize.checked_pow(a).and_then(|x| x.checked_mul(3usize.checked_pow(b)?)) else { break }; if k >= m && k <= m.saturating_mul(3) && (a == 0 || inp.split2) && (b == 0 || inp.split3) { kinds.push((k, a as usize, b as usize)); } } } kinds.sort_unstable(); let huge = n + m > 1000; if huge { kinds.truncate(3); }
    let search = |inp: &Input| { let mut best: Option<Plan> = None;
    for &(k, a, b) in &kinds { let mut list = vec![]; orders(a, b, &mut vec![], &mut list); if huge { list = vec![[vec![3; b], vec![2; a]].concat(), [vec![2; a], vec![3; b]].concat()]; } for w in list { if let Some(p) = plan(inp, k, &w, best.as_ref().map_or(usize::MAX, |b| b.parts)) { best = Some(p); } } } best };
    let mut chosen = *inp; let mut best = search(inp);
    if best.as_ref().is_none_or(|b| b.parts > 24) && inp.full() >= 3 && inp.merge3 { let two = Input { merge3: false, ..*inp }; if let Some(p) = search(&two) && best.as_ref().is_none_or(|b| p.parts as f64 <= b.parts as f64 * 1.6) { best = Some(p); chosen = two; } }
    let inp = &chosen; let plan = best.ok_or("No design fits these parts. Allow both split types.")?;
    let mut b = Build { g: Graph::default(), inp, plan: &plan, outs: vec![], sources: vec![] }; let mut lines: Vec<usize> = (1..=n).map(|i| b.add(Kind::In, format!("Input {i}"))).collect(); b.outs = (1..=m).map(|i| b.add(Kind::Out, format!("Output {i}"))).collect();
    lines.extend((0..plan.loops.len()).map(|i| HOLE - i)); b.group(0, plan.ends, 0, lines);
    let (mut g, sources) = (b.g, b.sources); for e in &mut g.edges { if e.from > HOLE - sources.len() - 1 { e.from = sources[HOLE - e.from]; e.looped = true; } }
    g.total = inp.total(); g.belts = inp.full(); if g.parts() != plan.parts { return Err("Internal check failed: wrong number of parts.".into()); }
    let f = verify(&g, inp.full()).map_err(|e| format!("Internal check failed: {e}."))?; for x in &mut g.nodes { x.rate = 0.0; }
    for (e, x) in g.edges.iter_mut().zip(f) { e.rate = x; g.nodes[e.to].rate += x; } let each = g.total / n as f64; for x in &mut g.nodes { if x.kind == Kind::In { x.rate = each; } }
    Ok(g)
}
