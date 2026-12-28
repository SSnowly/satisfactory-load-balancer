//! tidy FILE [OUT]
use balancer_core::{check, edit, project::Project};
fn main() { let a: Vec<String> = std::env::args().collect(); let mut p = Project::read(std::path::Path::new(&a[1])).unwrap(); let t = std::time::Instant::now(); let n = edit::tidy(&p.design); println!("{} x {} m -> {} x {} m, {:?}, {:?}", p.design.size.wide, p.design.size.deep, n.size.wide, n.size.deep, t.elapsed(), check::rules(&n).and(check::balance(&p.graph, &n)));
    for (k, (a, b)) in p.design.nodes.iter().zip(&n.nodes).enumerate() { if (a.x, a.y, a.rot) != (b.x, b.y, b.rot) { println!("{k} {:?} {}: {} {} r{} -> {} {} r{}", a.kind, a.label, a.x, a.y, a.rot, b.x, b.y, b.rot); } } p.design = n; if let Some(o) = a.get(2) { p.write(std::path::Path::new(o)).unwrap(); } }
