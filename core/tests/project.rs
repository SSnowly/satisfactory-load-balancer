use balancer_core::{parts, pool::*, project::*, solver::solve};
fn made(in_n: usize, out_n: usize) -> Project {
    let r = Request { in_n, out_n, ..Default::default() }; let g = solve(&r.input()).unwrap();
    let d = Search::new(None).run(&g, &r.options(), &Limits { patience: 30, idle: 1000, most: 1000, threads: 2, ..Default::default() }).unwrap(); Project::new("Test “1”".into(), r, g, (*d).clone())
}
#[test]
fn comes_back_the_same() {
    for p in [made(1, 9), made(2, 3), made(4, 4)] {
        let q = Project::parse(&p.to_bytes()).unwrap(); assert_eq!(q.to_bytes(), p.to_bytes()); assert_eq!(q.request, p.request); assert_eq!(q.design.size.name, p.design.size.name); assert_eq!(q.design.size.rank, p.design.size.rank);
        assert_eq!(parts::costs(&p.design), parts::costs(&q.design));
        let d = Search::new(Some(std::sync::Arc::new(q.design.clone()))).run(&q.graph, &q.request.options(), &Limits { patience: 50, idle: 500, most: 500, threads: 2, ..Default::default() }).unwrap(); assert!(d.size.cost() <= p.design.size.cost());
    }
}
#[test]
fn damaged_files_are_refused() {
    let p = made(1, 3); let good = p.to_bytes(); let text = String::from_utf8(good.clone()).unwrap();
    for bad in ["", "{}", "[]", "null", "{\"format\":\"other\",\"version\":1}", "{\"format\":\"satisfactory-balancer\",\"version\":1}"] { assert!(Project::parse(bad.as_bytes()).is_err()); }
    assert!(Project::parse(text.replace("\"version\":3", "\"version\":4").as_bytes()).unwrap_err().contains("newer")); for cut in (0..good.len()).step_by(97) { assert!(Project::parse(&good[..cut]).is_err()); }
    let b = text.as_bytes(); let (mut i, mut tried) = (0, 0); while i < b.len() { if b[i].is_ascii_digit() { let j = (i..b.len()).find(|&j| !b[j].is_ascii_digit()).unwrap(); for new in ["9", "999999999", "-5", "0"] { let t = format!("{}{new}{}", &text[..i], &text[j..]); if let Ok(q) = Project::parse(t.as_bytes()) { balancer_core::check::rules(&q.design).unwrap(); parts::costs(&q.design); } tried += 1; } i = j; } else { i += 1; } } assert!(tried > 500);
}
