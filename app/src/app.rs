use crate::field::{Event, Field, Sort};
use crate::link::{self, Place, Shoot, Want, all_threads};
use crate::icons::{Icons, icon};
use crate::render::{self, Job, Orbit, Shot, Work};
use crate::save::{self, Settings};
use balancer_core::project::{EXT, Project};
use crate::hands::{self, Answer, Ask};
use crate::scene::{Along, EDGE, Pop, Scene, Show, TIER_COLORS};
use balancer_core::{Graph, Kind, TIERS, parts, fmt};
use balancer_core::layout::{DESIGNERS, Design, Item, Options};
use balancer_core::log::{self, Meter};
use balancer_core::edit;
use balancer_core::pool::{ENDLESS, Search, State, layout_error};
#[cfg(not(target_family = "wasm"))]
use balancer_core::pool::{chosen, use_threads};
#[cfg(target_family = "wasm")]
use crate::link::{chosen, use_threads};
use futures::StreamExt;
use glam::Vec3;
use gpui::{prelude::*, *};
use futures::channel::mpsc::UnboundedSender;
use std::sync::Arc;
use std::time::Duration;
use web_time::Instant;

const ISLAND: u32 = 0x1a1c20f2; const EDGES: u32 = 0xffffff17; const LIT: u32 = 0x2b2e34; const DEEP: u32 = 0x101114; const TEXT: u32 = 0xe8eaed; const SOFT: u32 = 0x9ba1a9; const ACCENT: u32 = 0xfa9549; const ON_ACCENT: u32 = 0x1d1207; const GOOD: u32 = 0x4fcf86;
const LAYERS: [(i32, &str); 6] = [(23, "No limit"), (2, "4 m"), (4, "8 m"), (6, "12 m"), (8, "16 m"), (12, "24 m")];
const EXAMPLES: [(&str, usize, usize); 7] = [("1 to 9", 1, 9), ("3 to 3", 3, 3), ("4 to 4", 4, 4), ("4 to 6", 4, 6), ("8 to 8", 8, 8), ("16 to 16", 16, 16), ("20 to 14", 20, 14)];
actions!(balancer, [Next, Previous, Close]);

#[derive(Clone, Copy, PartialEq)]
enum Menu { Examples, Space, Height }
#[derive(Clone, Copy, PartialEq)]
enum Mode { Look, Move, Build }
struct Hold { nodes: Vec<usize>, from: Vec3, by: [f64; 2], turn: u8, asked: u64, got: Option<Answer>, dropped: bool }
const KEYS: [(&str, [f32; 4]); 12] = [("w", [0.0, 1.0, 0.0, 0.0]), ("s", [0.0, -1.0, 0.0, 0.0]), ("a", [-1.0, 0.0, 0.0, 0.0]), ("d", [1.0, 0.0, 0.0, 0.0]), ("up", [0.0, 1.0, 0.0, 0.0]), ("down", [0.0, -1.0, 0.0, 0.0]), ("left", [-1.0, 0.0, 0.0, 0.0]), ("right", [1.0, 0.0, 0.0, 0.0]), ("pageup", [0.0, 0.0, 1.0, 0.0]), ("pagedown", [0.0, 0.0, -1.0, 0.0]), ("q", [0.0, 0.0, 0.0, 1.0]), ("e", [0.0, 0.0, 0.0, -1.0])];
struct Picture { image: Option<Arc<RenderImage>>, cam: render::Camera }

pub struct Balancer {
    log: Arc<log::Log>, meter: Meter, frames: (Instant, u32, bool),
    set: Settings, in_n: Entity<Field>, out_n: Entity<Field>, tries: Entity<Field>, _subs: Vec<Subscription>, focus: FocusHandle, scroll: ScrollHandle, menu: Option<Menu>,
    wait: Option<Task<()>>, task: Option<Task<()>>, asked: Option<Settings>, run: u64, seed: u32, began: Instant, searching: bool, graph: Option<Arc<Graph>>, search: Option<Arc<Search>>, design: Option<Arc<Design>>, fresh: bool, took: u64,
    problem: Option<String>, saved: String, title: String, steps: Vec<(f64, f64, u64)>, floors: Vec<(i32, i32, State, u32, bool)>, materials: bool,
    scene: Option<Arc<Scene>>, orbit: Orbit, goal: Orbit, homed: bool, touched: bool, area: Bounds<Pixels>, drag: Option<(Point<Pixels>, bool)>, mouse: Point<Pixels>, hover: u32, clock: f32, tick: Instant, jobs: UnboundedSender<Work>, busy: bool, stale: bool, picture: Option<Picture>, broken: Option<String>,
    mode: Mode, birth: Instant, seen: Option<(Arc<Design>, u64)>, keys: Vec<&'static str>, cores: Entity<Field>,
    hands: UnboundedSender<Ask>, hold: Option<Hold>, asks: u64, undo: Vec<Arc<Design>>, redo: Vec<Arc<Design>>, note: String,
    along: Along, cut: usize, since: f32, only: bool, playing: bool, slider: Bounds<Pixels>, sliding: bool,
    tucked: bool, more: bool, map: bool, busy_film: bool, joined: bool,
}

impl Balancer {
    pub fn new(start: crate::Start, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let set = Settings::load(); let out_n = cx.new(|cx| Field::new(Sort::Count, set.out_n.to_string(), window, cx)); let in_n = cx.new(|cx| Field::new(Sort::Count, set.in_n.to_string(), window, cx)); let tries = cx.new(|cx| { let mut f = Field::new(Sort::Big, if set.tries > 0 { set.tries.to_string() } else { String::new() }, window, cx); f.hint = "Automatic".into(); f });
        if set.threads > 0 && !chosen() { use_threads(set.threads); } let cores = cx.new(|cx| { let mut f = Field::new(Sort::Count, if set.threads > 0 { set.threads.to_string() } else { String::new() }, window, cx); f.hint = "Automatic".into(); f });
        let subs = vec![cx.subscribe(&cores, |b, _, _, cx| { let n = (b.cores.read(cx).number() as usize).min(1024); if n != b.set.threads { b.set.threads = n; use_threads(n); b.set.store(); if b.searching { b.effort(cx); } } }), cx.subscribe(&in_n, |b, _, e, cx| b.edited(e, cx)), cx.subscribe(&out_n, |b, _, e, cx| b.edited(e, cx)), cx.subscribe(&tries, |b, _, _, cx| { let n = b.tries.read(cx).number() as u32; if n != b.set.tries { b.set.tries = n; b.effort(cx); } }),
            cx.observe_window_activation(window, |b, window, _| if !window.is_window_active() { b.keys.clear(); })];
        let (jobs, mut shots) = render::start();
        cx.spawn_in(window, async move |this, cx| while let Some(s) = shots.next().await { if this.update_in(cx, |b, window, cx| b.arrived(s, window, cx)).is_err() { break; } }).detach();
        let (hands, mut answers) = hands::start(); cx.spawn(async move |this, cx| while let Some(a) = answers.next().await { if this.update(cx, |b, cx| b.answered(a, cx)).is_err() { break; } }).detach();
        cx.spawn(async move |this, cx| { link::about().await; let _ = this.update(cx, |_, cx| cx.notify()); }).detach();
        let now = Instant::now(); let o = Orbit { target: Vec3::ZERO, yaw: 0.0, pitch: 0.8, dist: 3000.0 };
        let mut b = Balancer { log: Arc::new(start.log), meter: Meter::new(), frames: (now, 0, false), set, in_n, out_n, tries, _subs: subs, focus: cx.focus_handle(), scroll: ScrollHandle::new(), menu: None, wait: None, task: None, asked: None, run: 0, seed: 1, began: now, searching: false, graph: None, search: None, design: None, fresh: false, took: 0,
            problem: None, saved: String::new(), title: String::new(), steps: vec![], floors: vec![], materials: false, scene: None, orbit: o, goal: o, homed: false, touched: false, area: Bounds::default(), drag: None, mouse: Point::default(), hover: 0, clock: 0.0, tick: now, jobs, busy: false, stale: false, picture: None, broken: None,
            mode: Mode::Look, birth: now, seen: None, keys: vec![], cores, hands, hold: None, asks: 0, undo: vec![], redo: vec![], note: String::new(), along: Along::Up, cut: 0, since: 0.0, only: false, playing: false, slider: Bounds::default(), sliding: false,
            tucked: false, more: false, map: false, busy_film: false, joined: false };
        match start.file { Some(f) => { b.changed(0, cx); b.open_file(&f, cx) } None if cfg!(target_family = "wasm") => b.join(cx), None => b.changed(0, cx) } b
    }

    fn join(&mut self, cx: &mut Context<Self>) {
        self.asked = Some(self.plain()); self.title = "Connecting".into(); let me = self.run;
        self.task = Some(cx.spawn(async move |this, cx| {
            let got = link::current().await; let Ok(Some((me, run))) = this.update(cx, |b, cx| {
                let Some((r, g, run)) = got else { if b.run == me { b.asked = None; b.changed(0, cx); } return None; }; if b.run != me { link::leave(&run.search); return None; }
                b.set.take(&r); b.fill(cx); b.asked = Some(b.plain()); b.run += 1; b.graph = Some(g); b.search = Some(run.search.clone()); b.searching = true; b.joined = true; b.began = Instant::now(); cx.notify(); Some((b.run, run))
            }) else { return }; Self::watch(me, run, this, cx).await;
        }));
    }
    async fn watch(me: u64, run: link::Run, this: WeakEntity<Self>, cx: &mut AsyncApp) {
        loop {
            cx.background_executor().timer(Duration::from_millis(33)).await; let over = run.over();
            if !this.update(cx, |b, cx| { if b.run != me { return false; } let more = b.poll(over, cx); if !more && let Some(e) = run.error() { if b.design.is_some() { b.title = e; } else { b.problem = Some(e); } } more }).unwrap_or(false) { return; }
        }
    }

    fn edited(&mut self, e: &Event, cx: &mut Context<Self>) {
        let done = matches!(e, Event::Done);
        let count = |f: &Entity<Field>, cx: &mut Context<Self>| f.update(cx, |f, cx| { let mut v = f.number() as usize; if done && v == 0 { v = 1; } if done { f.set(v.to_string(), cx); } f.bad = v == 0; v });
        (self.set.in_n, self.set.out_n) = (count(&self.in_n, cx), count(&self.out_n, cx)); self.changed(if done { 0 } else { 180 }, cx);
    }
    fn effort(&mut self, cx: &mut Context<Self>) {
        self.set.store(); cx.notify(); self.asked = Some(self.plain());
        self.wait = Some(cx.spawn(async move |this, cx| { cx.background_executor().timer(Duration::from_millis(700)).await; let _ = this.update(cx, |b, cx| { b.seed += 1; let d = b.finished().map(Arc::new); let new = d.is_none(); b.start(d, new, cx); }); }));
    }
    fn tries(&self) -> Option<u32> { if self.set.endless { Some(ENDLESS) } else { Some(self.set.tries).filter(|t| *t > 0) } }
    fn plain(&self) -> Settings { Settings { moving: true, by_tier: false, tries: 0, endless: false, threads: 0, ..self.set.clone() } }
    fn auto_name(&self) -> String { self.set.request().auto_name() }
    fn changed(&mut self, wait: u64, cx: &mut Context<Self>) {
        self.set.store(); cx.notify();
        let plain = self.plain(); if self.asked.as_ref() == Some(&plain) { return; }
        self.wait = Some(cx.spawn(async move |this, cx| { if wait > 0 { cx.background_executor().timer(Duration::from_millis(wait)).await; } let _ = this.update(cx, |b, cx| { b.asked = Some(plain); b.seed = 1; b.start(None, true, cx); }); }));
    }
    fn fill(&mut self, cx: &mut Context<Self>) { for (f, n) in [(&self.in_n, self.set.in_n), (&self.out_n, self.set.out_n)] { f.update(cx, |f, cx| { f.set(n.to_string(), cx); f.bad = false; }); } }
    fn example(&mut self, i: usize, cx: &mut Context<Self>) {
        let (_, n, m) = EXAMPLES[i]; (self.set.in_n, self.set.out_n) = (n, m); self.set.tier = 6; self.set.designer = None; self.set.max_layers = 23; self.fill(cx); self.changed(0, cx);
    }

    fn options(&self) -> Options { self.set.request().options() }
    fn start(&mut self, from: Option<Arc<Design>>, solve_too: bool, cx: &mut Context<Self>) {
        self.run += 1; let me = self.run; if let Some(s) = self.search.take() { link::leave(&s); } self.saved.clear(); self.began = Instant::now(); self.searching = true; let again = from.is_some();
        self.hold = None; self.undo.clear(); self.redo.clear(); self.note.clear(); if !again { self.mode = Mode::Look; self.fresh = false; self.steps.clear(); self.touched &= !solve_too; } self.title = if again { "Shrinking" } else if solve_too { "Working out the network" } else { "Finding a floor" }.into(); if !again { self.floors.clear(); }
        self.meter = Meter::new(); let want = Want { request: self.set.request(), graph: self.graph.clone().filter(|_| !solve_too), from, tries: self.tries(), seed: self.seed, log: self.log.clone() };
        self.task = Some(cx.spawn(async move |this, cx| {
            let begun = link::begin(want, cx).await;
            let Ok(Some(run)) = this.update(cx, |b, cx| {
                let (g, run) = match begun { Ok(r) => r, Err(e) => { if b.run == me { b.fail(e, cx); } return None; } }; if b.run != me { link::leave(&run.search); return None; }
                b.graph = Some(g); b.problem = None; b.search = Some(run.search.clone()); cx.notify(); Some(run)
            }) else { return };
            Self::watch(me, run, this, cx).await;
        })); cx.notify();
    }
    fn fail(&mut self, e: String, cx: &mut Context<Self>) { self.searching = false; self.search = None; self.design = None; self.fresh = false; self.floors.clear(); self.steps.clear(); self.problem = Some(e); cx.notify(); }
    fn poll(&mut self, over: bool, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.search.clone() else { return false };
        let over = over && !self.popping(); self.meter.tick(&self.log, &s, over); let b = s.board.lock().unwrap_or_else(|p| p.into_inner());
        let old: std::collections::HashMap<(i32, i32), u32> = self.floors.iter().map(|f| ((f.0, f.1), f.3)).collect(); self.floors = b.floors.iter().map(|f| (f.w, f.h, f.state, f.tries, !over && old.get(&(f.w, f.h)).is_some_and(|&t| t < f.tries))).collect();
        let (best, tried, proven) = (b.best.clone(), b.tried, b.proven); drop(b); if let Some(d) = &best && !self.seen.as_ref().is_some_and(|s| Arc::ptr_eq(&s.0, d)) { self.seen = Some((d.clone(), self.began.elapsed().as_millis() as u64)); }
        let new = !self.popping() && best.as_ref().is_some_and(|d| !self.fresh || !self.design.as_ref().is_some_and(|o| Arc::ptr_eq(o, d)));
        self.title = if best.is_some() { format!("Shrinking, {tried} tried") } else { format!("Finding a floor, {tried} tried") };
        if new && let Some(d) = &best { let ms = if std::mem::take(&mut self.joined) { 0 } else { self.seen.as_ref().map_or(0, |s| s.1) }; self.took = ms; self.steps.push((d.size.wide, d.size.deep, ms)); let old = self.design.take().filter(|_| self.fresh); self.design = best.clone(); self.fresh = true; self.saved.clear(); self.show(old.as_ref().map_or(Pop::All, |o| Pop::New(o)), cx); }
        if over { self.searching = false; if best.is_none() { let e = layout_error(&self.options()).to_string(); self.fail(e, cx); } else { self.title = if proven { format!("Nothing smaller fit, {tried} tried") } else { format!("Stopped after {tried} tries") }; } }
        cx.notify(); !over
    }
    fn settle(&mut self, cx: &mut Context<Self>) { if self.searching { if let Some(s) = &self.search { s.stop(); } } else if let Some(d) = self.finished() { self.seed += 1; self.start(Some(Arc::new(d)), false, cx); } }

    fn aspect(&self) -> f32 { let s = self.area.size; if s.height > px(1.0) { s.width / s.height } else { 1.6 } }
    fn whole(&self, s: &Scene) -> Orbit { let w = f32::from(self.area.size.width).max(900.0); let left = if self.tucked { 40.0 } else { 330.0 }; Orbit::fit(s, self.aspect(), -0.15, 0.80, glam::Vec2::new(2.0 * left / w - 1.0, if self.mode == Mode::Build { -0.5 } else { -0.74 }), glam::Vec2::new(1.0 - 2.0 * 250.0 / w, 0.78)) }
    fn show(&mut self, pop: Pop, cx: &mut Context<Self>) {
        let Some(d) = &self.design else { return }; let still = matches!(pop, Pop::Nothing); let s = Arc::new(Scene::new(d, self.set.by_tier, self.along, pop)); if !self.touched { self.goal = self.whole(&s); if !self.homed { self.orbit = self.goal; self.homed = true; } }
        if !still { self.birth = Instant::now(); } self.cut = self.cut.min(s.steps.len().saturating_sub(1)); self.scene = Some(s); self.hover = 0; self.redraw(cx);
    }
    fn popping(&self) -> bool { self.scene.as_ref().is_some_and(|s| self.birth.elapsed().as_secs_f32() < s.until) }
    fn shown(&self) -> Show {
        let mut pick = [0.0; 3]; if self.mode == Mode::Move && let Some(s) = &self.scene { let (id, red) = match &self.hold { Some(h) => (1 + h.nodes[0] as u32, h.got.as_ref().is_some_and(|g| !g.why.is_empty())), None => (self.hover, false) }; if let Some(b) = s.boxes.iter().find(|b| b.id == id) { pick = [b.at.x, b.at.y, if red { 2.0 } else { 1.0 }]; } }
        Show { every: 0.0, now: self.birth.elapsed().as_secs_f32(), cut: (self.mode == Mode::Build).then_some(self.cut), since: self.since, only: self.only, pick }
    }

    fn switch(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode == mode { return; } if mode != Mode::Look && let Some(s) = &self.search { link::leave(s); } self.hold = None; self.note.clear(); self.playing = false; self.mode = mode;
        if mode == Mode::Build { self.cut = 0; self.since = self.birth.elapsed().as_secs_f32(); } self.show(Pop::Nothing, cx); cx.notify();
    }
    fn finished(&self) -> Option<Design> { let mut d = (**self.design.as_ref().filter(|_| self.fresh)?).clone(); if !self.undo.is_empty() { edit::settle(&mut d); } Some(d) }
    fn grab(&mut self, id: u32, at: Vec3) -> bool {
        let Some(d) = self.design.as_ref().filter(|_| self.fresh && !self.searching && id > 0 && id < EDGE) else { return false }; let nodes = edit::stack(d, id as usize - 1); if nodes.is_empty() { return false; }
        self.hold = Some(Hold { nodes, from: at, by: [0.0; 2], turn: 0, asked: 0, got: None, dropped: false }); self.note.clear(); true
    }
    fn ask(&mut self, long: bool) {
        let (Some(h), Some(d)) = (&mut self.hold, &self.design) else { return }; self.asks += 1; h.asked = self.asks;
        let Some(graph) = self.graph.clone() else { return }; let _ = self.hands.unbounded_send(Ask { request: self.set.request(), graph, design: d.clone(), nodes: h.nodes.clone(), by: h.by, turn: h.turn, number: self.asks, long, by_tier: self.set.by_tier });
    }
    fn answered(&mut self, a: Answer, cx: &mut Context<Self>) {
        let Some(h) = &mut self.hold else { return }; let latest = a.number == h.asked; let (bad, long) = (!a.why.is_empty(), a.long); if a.number < h.asked && h.dropped { return; }
        self.scene = Some(a.scene.clone()); h.got = Some(a); if latest { if bad && !long { self.ask(true); } else if h.dropped { self.drop_it(cx); } } self.redraw(cx); cx.notify();
    }
    fn turn_it(&mut self, cx: &mut Context<Self>) {
        if self.hold.is_none() { let id = self.hover; if !self.grab(id, Vec3::ZERO) { return; } if let Some(h) = &mut self.hold { h.dropped = true; } }
        let Some(h) = &mut self.hold else { return }; h.turn = (h.turn + 1) & 3; if h.turn == 0 && h.by == [0.0; 2] { self.cancel(cx); } else { self.ask(false); }
    }
    fn drop_it(&mut self, cx: &mut Context<Self>) {
        let Some(h) = &mut self.hold else { return }; if h.asked == 0 { return self.cancel(cx); } h.dropped = true; let Some(g) = h.got.as_ref().filter(|g| g.number == h.asked && (g.why.is_empty() || g.long)) else { return };
        if !g.why.is_empty() { self.note = if h.by == [0.0; 2] { "There is no room to turn it here.".into() } else { format!("{} Moved it back.", g.why) }; return self.cancel(cx); }
        let new = g.design.clone(); self.hold = None; if let Some(old) = self.design.replace(new) { self.undo.push(old); } self.redo.clear(); self.changed_by_hand(cx);
    }
    fn cancel(&mut self, cx: &mut Context<Self>) { self.hold = None; self.touched = true; self.show(Pop::Nothing, cx); cx.notify(); }
    fn changed_by_hand(&mut self, cx: &mut Context<Self>) { self.saved.clear(); self.took = 0; self.title = if self.undo.is_empty() { "Your design" } else { "Changed by hand" }.into(); self.touched = true; self.show(Pop::Nothing, cx); cx.notify(); }
    fn step_back(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.hold.is_some() || self.searching { return; } let (from, to) = if forward { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) }; let Some(d) = from.pop() else { return }; if let Some(old) = self.design.replace(d) { to.push(old); } self.note.clear(); self.changed_by_hand(cx);
    }

    fn steps(&self) -> usize { self.scene.as_ref().map_or(0, |s| s.steps.len()) }
    fn to_step(&mut self, k: usize, cx: &mut Context<Self>) { let k = k.min(self.steps().saturating_sub(1)); if k != self.cut { if k > self.cut { self.since = self.birth.elapsed().as_secs_f32(); } else { self.since = -9.0; } self.cut = k; self.hover = 0; self.redraw(cx); cx.notify(); } }
    fn play(&mut self, cx: &mut Context<Self>) { self.playing = !self.playing; if self.playing { if self.cut + 1 >= self.steps() { self.cut = 0; } self.since = self.birth.elapsed().as_secs_f32(); } self.redraw(cx); cx.notify(); }
    fn slide_to(&mut self, x: Pixels, cx: &mut Context<Self>) { let n = self.steps(); if n < 2 || self.slider.size.width < px(1.0) { return; } let k = ((x - self.slider.left()) / self.slider.size.width).clamp(0.0, 1.0) * (n - 1) as f32; self.playing = false; self.to_step(k.round() as usize, cx); }
    fn key(&mut self, e: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) { return; } let k = e.keystroke.key.as_str(); let m = e.keystroke.modifiers;
        if m.control { match k { "z" if m.shift => self.step_back(true, cx), "z" => self.step_back(false, cx), "y" => self.step_back(true, cx), _ => {} } return; }
        if self.mode == Mode::Build { match k { "right" | "up" => return self.to_step(self.cut + 1, cx), "left" | "down" => return self.to_step(self.cut.saturating_sub(1), cx), "space" if !e.is_held => return self.play(cx), _ => {} } }
        match k { "r" if self.mode == Mode::Move && !e.is_held => self.turn_it(cx), "h" | "home" => { self.home(); self.redraw(cx); }, "f" => self.visit(self.mouse, cx), "escape" if self.hold.is_some() => self.cancel(cx), _ => if let Some(k) = KEYS.iter().find(|x| x.0 == k) && !self.keys.contains(&k.0) { self.keys.push(k.0); self.tick = Instant::now(); self.redraw(cx); } }
    }
    fn redraw(&mut self, _: &mut Context<Self>) { self.stale = true; self.send(false); }
    fn send(&mut self, idle: bool) {
        if self.busy || self.broken.is_some() || !(self.stale || self.set.moving) || self.area.size.width < px(20.0) { return; } let Some(scene) = &self.scene.clone() else { return };
        let dt = self.tick.elapsed().as_secs_f32().min(0.1); self.tick = Instant::now(); if self.set.moving { self.clock += dt; } self.stale = false; let show = self.shown();
        if self.playing && show.now > self.since + 1.3 { if self.cut + 1 < scene.steps.len() { self.cut += 1; self.since = show.now; } else { self.playing = false; } } let show = self.shown(); if show.now < scene.until || (show.cut.is_some() && show.now < show.since + 1.0) || self.playing { self.stale = true; }
        if !self.keys.is_empty() { let mut by = [0.0f32; 4]; for k in KEYS.iter().filter(|k| self.keys.contains(&k.0)) { for i in 0..4 { by[i] += k.1[i] * dt; } } let most = self.farthest(); for o in [&mut self.orbit, &mut self.goal] { o.yaw += by[3] * 1.6; o.walk(scene, Vec3::new(by[0], by[1], by[2]) * 0.9, most); } self.touched = true; self.stale = true; }
        if !self.orbit.near(&self.goal) { self.orbit = self.orbit.toward(&self.goal, 1.0 - (-dt * 9.0).exp()); self.stale = true; } else { self.orbit = self.goal; }
        let (w, h) = (f32::from(self.area.size.width) * self.scale(), f32::from(self.area.size.height) * self.scale());
        let gap = Duration::from_millis(if idle { 16 } else { 6 }); self.busy = self.jobs.unbounded_send(Work::View(Job { scene: scene.clone(), w: w as u32, h: h as u32, cam: self.orbit.camera(), hover: self.hover, clock: self.clock, moving: self.set.moving, show, gap })).is_ok();
    }
    fn scale(&self) -> f32 { SCALE.with(|s| s.get()) }
    fn arrived(&mut self, s: Result<Shot, String>, window: &mut Window, cx: &mut Context<Self>) {
        self.frames.1 += 1; if self.frames.0.elapsed().as_secs() >= 10 { let (t, n, named) = self.frames; if !named && let Some(c) = render::CARD.get() { self.log.line(format!("graphics card: {c}")); }
            self.log.line(format!("3D view: {:.0} frames/s at {} x {}, {}", n as f32 / t.elapsed().as_secs_f32(), f32::from(self.area.size.width) as u32, f32::from(self.area.size.height) as u32, if window.is_window_active() { "in use" } else { "in the background" })); self.frames = (Instant::now(), 0, true); }
        self.busy = false; let s = match s { Ok(s) => s, Err(e) => { self.broken = Some(e); return cx.notify(); } }; let image = if s.bytes.is_empty() { None } else { let Some(buf) = image::RgbaImage::from_raw(s.w, s.h, s.bytes) else { return }; Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)]))) };
        let (still, cut) = (image.is_none() && !self.popping() && self.picture.as_ref().is_some_and(|p| p.cam == s.cam), (self.cut, self.playing)); if let Some(old) = self.picture.replace(Picture { image, cam: s.cam }).and_then(|p| p.image) { let _ = window.drop_image(old); }
        self.send(!window.is_window_active()); if !still || cut != (self.cut, self.playing) { cx.notify(); }
    }
    fn spot(&self, p: Point<Pixels>) -> (f32, f32) { let s = self.area.size; ((p.x - self.area.left()) / s.width * 2.0 - 1.0, 1.0 - (p.y - self.area.top()) / s.height * 2.0) }
    fn ray(&self, p: Point<Pixels>) -> (Vec3, Vec3) { let (x, y) = self.spot(p); self.orbit.ray(x, y, self.aspect()) }
    fn farthest(&self) -> f32 { self.scene.as_ref().map_or(20000.0, |s| self.whole(s).dist * 2.5) }
    fn under(&self, p: Point<Pixels>) -> Option<(u32, Vec3)> { let s = self.scene.as_ref()?; let show = self.shown(); let (x, y) = self.spot(p); let (eye, dir) = self.ray(p); Some((s.pick(eye, dir, &show).0, self.orbit.hit(s, &show, x, y, self.aspect()))) }
    fn visit(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((id, at)) = self.under(p) else { return }; if id != 0 { self.touched = true; let at = self.scene.as_ref().and_then(|s| s.boxes.iter().find(|b| b.id == id)).map_or(at, |b| b.at); self.goal.target = at; self.goal.dist = self.goal.dist.min(1600.0); } else { self.home(); } self.redraw(cx); cx.notify();
    }
    fn home(&mut self) { self.touched = false; if let Some(s) = &self.scene { self.goal = self.whole(s); self.orbit.yaw = self.goal.yaw + (self.orbit.yaw - self.goal.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI; } }
    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.mouse = e.position;
        if self.sliding { if e.pressed_button.is_none() { self.sliding = false; } else { return self.slide_to(e.position.x, cx); } }
        if self.hold.as_ref().is_some_and(|h| !h.dropped) {
            if e.pressed_button.is_none() { return self.drop_it(cx); } let (eye, dir) = self.ray(e.position); let Some(h) = &mut self.hold else { return }; if dir.z > -0.02 { return; }
            let p = eye + dir * ((h.from.z - eye.z) / dir.z); let by = [p.x - h.from.x, p.y - h.from.y].map(|v| ((v / 100.0).round() * 100.0).clamp(-20000.0, 20000.0) as f64); if by != h.by { h.by = by; self.ask(false); cx.notify(); } return;
        }
        if let Some((last, pan)) = self.drag {
            if e.pressed_button.is_none() { self.drag = None; return; }
            let (dx, dy) = (f32::from(e.position.x - last.x), f32::from(e.position.y - last.y)); self.drag = Some((e.position, pan)); let Some(s) = self.scene.clone() else { return }; let (most, h) = (self.farthest(), f32::from(self.area.size.height)); self.touched |= dx != 0.0 || dy != 0.0;
            for o in [&mut self.orbit, &mut self.goal] { if pan { o.slide(&s, dx, dy, h, most) } else { o.turn(&s, dx, dy, most) } }
            self.hover = 0; self.redraw(cx); cx.notify(); return;
        }
        let id = match &self.scene { Some(s) if self.fresh && self.area.contains(&e.position) => { let (eye, dir) = self.ray(e.position); s.pick(eye, dir, &self.shown()).0 } _ => 0 };
        if id != self.hover { self.hover = id; self.redraw(cx); } if id != 0 || self.hover != 0 { cx.notify(); }
    }
    fn zoom(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(40.0)); let y = f32::from(if d.y == px(0.0) { d.x } else { d.y }).clamp(-400.0, 400.0); let Some(s) = self.scene.clone() else { return }; if y == 0.0 { return; }
        let Some((_, at)) = self.under(e.position) else { return }; let most = self.farthest(); self.goal.zoom(&s, at, (-y * 0.0028).exp(), most); self.touched = true; self.redraw(cx); cx.notify();
    }

    fn film(&mut self, turning: bool, cx: &mut Context<Self>) {
        if self.busy_film || !self.fresh { return; } let Some(scene) = self.scene.clone() else { return }; let ask = link::ask_place(save::safe(&self.auto_name()), if turning { "gif" } else { "png" }, cx);
        cx.spawn(async move |this, cx| {
            let Some(f) = Self::place(ask.await, &this, cx) else { return };
            let Ok(s) = this.update(cx, |b, cx| { b.busy_film = true; b.saved = if turning { "Making the GIF…" } else { "Making the picture…" }.into(); cx.notify(); Shoot { jobs: b.jobs.clone(), scene, show: b.shown(), view: b.orbit, clock: b.clock, turning } }) else { return };
            let done = link::shoot(s, cx).await.and_then(|b| f.write(&b)); let _ = this.update(cx, |b, cx| { b.busy_film = false; b.saved = match done { Ok(()) => format!("Saved {}.", f.name()), Err(e) => e }; cx.notify(); });
        }).detach();
    }
    fn place(r: Result<Option<Place>, String>, this: &WeakEntity<Self>, cx: &mut AsyncApp) -> Option<Place> { r.unwrap_or_else(|e| { let _ = this.update(cx, |b, cx| { b.saved = e; cx.notify(); }); None }) }
    fn give(&mut self, cx: &mut Context<Self>) {
        let (Some(d), Some(g)) = (self.finished(), self.graph.clone()) else { return }; let p = Project::new(self.auto_name(), self.set.request(), (*g).clone(), d); let ask = link::ask_place(save::safe(&self.auto_name()), EXT, cx);
        cx.spawn(async move |this, cx| { let Some(f) = Self::place(ask.await, &this, cx) else { return }; let _ = this.update(cx, |b, cx| { b.saved = match f.write(&p.to_bytes()) { Ok(()) => format!("Exported to {}.", f.name()), Err(e) => e }; cx.notify(); }); }).detach();
    }
    fn ask_file(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let ask = link::ask_design(cx); cx.spawn(async move |this, cx| { let r = ask.await; let _ = this.update(cx, |b, cx| match r { Ok(Some((name, p))) => b.opened(&name, p, cx), Ok(None) => {} Err(e) => { b.saved = e; cx.notify(); } }); }).detach();
    }
    pub fn open_file(&mut self, f: &std::path::Path, cx: &mut Context<Self>) { self.opened(&f.file_name().unwrap_or_default().to_string_lossy(), Project::read(f), cx); }
    fn opened(&mut self, name: &str, p: Result<Project, String>, cx: &mut Context<Self>) {
        let p = match p { Ok(p) => p, Err(e) => { self.saved = e; return cx.notify(); } };
        if let Some(s) = self.search.take() { link::leave(&s); } self.run += 1; self.wait = None; self.task = None; self.searching = false; self.set.take(&p.request); self.fill(cx);
        self.asked = Some(self.plain()); self.changed(0, cx);
        self.graph = Some(Arc::new(p.graph)); self.design = Some(Arc::new(p.design)); self.fresh = true; self.problem = None; self.steps.clear(); self.floors.clear(); self.took = 0; self.title = "Imported design".into(); self.saved = format!("Imported {name}."); self.touched = false; self.mode = Mode::Look; self.hold = None; self.undo.clear(); self.redo.clear(); self.show(Pop::All, cx); cx.notify();
    }
}
thread_local! { static SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) }; }

struct Tip(SharedString);
impl Render for Tip { fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div().pt(px(6.0)).child(div().font_family("Barlow UI").text_size(px(14.0)).text_color(rgb(TEXT)).bg(rgb(0x0d0e10)).border_1().border_color(rgba(EDGES)).rounded(px(6.0)).px(px(9.0)).py(px(4.0)).child(self.0.clone())) } }
fn says(d: Stateful<Div>, text: &'static str) -> Stateful<Div> { d.tooltip(move |_, cx| cx.new(|_| Tip(text.into())).into()) }
fn island() -> Div { div().bg(rgba(ISLAND)).border_1().border_color(rgba(EDGES)).rounded(px(12.0)).shadow_lg().occlude() }
fn focusable(d: Stateful<Div>) -> Stateful<Div> { d.tab_index(0).cursor_pointer().focus_visible(|s| s.border_color(rgb(ACCENT))) }
fn button(id: impl Into<ElementId>, pic: Option<&'static str>, text: &'static str) -> Stateful<Div> {
    focusable(div().id(id)).flex().items_center().justify_center().gap(px(7.0)).h(px(32.0)).map(|d| if text.is_empty() { d.w(px(32.0)) } else { d.px(px(11.0)) }).flex_none().border_1().border_color(transparent_black()).rounded(px(8.0)).font_weight(FontWeight::MEDIUM).whitespace_nowrap().hover(|s| s.bg(rgb(LIT)))
        .children(pic.map(|p| icon(p, 18.0).text_color(rgb(TEXT)))).when(!text.is_empty(), |d| d.child(text))
}
fn off(d: Stateful<Div>, can: bool) -> Stateful<Div> { d.when(!can, |d| d.opacity(0.35).cursor_default()) }
fn switch(id: &'static str, pic: &'static str, tip: &'static str, on: bool) -> Stateful<Div> { says(focusable(div().id(id)).flex().items_center().justify_center().size(px(32.0)).flex_none().border_1().border_color(transparent_black()).rounded(px(8.0)).map(|d| if on { d.bg(rgb(LIT)) } else { d.hover(|s| s.bg(rgb(LIT))) }).child(icon(pic, 18.0).text_color(rgb(if on { ACCENT } else { SOFT }))), tip) }
fn check(id: &'static str, text: &'static str, on: bool) -> Stateful<Div> {
    let mark = div().size(px(17.0)).flex_none().flex().items_center().justify_center().border_1().rounded(px(5.0)).map(|d| if on { d.bg(rgb(ACCENT)).border_color(rgb(ACCENT)).child(icon("check", 13.0).text_color(rgb(ON_ACCENT))) } else { d.bg(rgb(DEEP)).border_color(rgba(0xffffff30)) });
    focusable(div().id(id)).border_1().border_color(transparent_black()).rounded(px(5.0)).flex().items_center().gap(px(8.0)).child(mark).child(text)
}
fn port(color: u32) -> impl IntoElement { canvas(|_, _, _| {}, move |b, _, w, _| { let mut p = PathBuilder::fill(); p.move_to(b.origin); p.line_to(point(b.right(), b.center().y)); p.line_to(b.bottom_left()); p.close(); if let Ok(p) = p.build() { w.paint_path(p, rgb(color)); } }).w(px(10.0)).h(px(12.0)) }
fn line() -> Div { div().h(px(1.0)).flex_none().bg(rgba(EDGES)) }
fn field(label: &'static str, what: impl IntoElement) -> Div { div().flex().items_center().gap(px(8.0)).child(div().w(px(84.0)).flex_none().text_color(rgb(SOFT)).child(label)).child(div().flex_1().min_w_0().child(what)) }

impl Balancer {
    fn select(&self, menu: Menu, id: &'static str, shown: String, list: Vec<(String, bool)>, up: bool, pick: fn(&mut Self, usize, &mut Window, &mut Context<Self>), cx: &mut Context<Self>) -> Div {
        let open = self.menu == Some(menu);
        div().relative().w_full().child(focusable(div().id(id)).flex().items_center().justify_between().gap(px(6.0)).h(px(32.0)).pl(px(10.0)).pr(px(8.0)).bg(rgb(DEEP)).border_1().border_color(rgba(EDGES)).rounded(px(8.0)).hover(|s| s.bg(rgb(LIT))).child(div().min_w_0().truncate().child(shown)).child(icon("caret-down", 13.0).text_color(rgb(SOFT)))
            .on_click(cx.listener(move |b, _, _, cx| { b.menu = if b.menu == Some(menu) { None } else { Some(menu) }; cx.notify(); })))
            .when(open, |d| d.child(deferred(div().id((id, 1usize)).absolute().right_0().w_full().map(|d| if up { d.bottom(px(36.0)) } else { d.top(px(36.0)) }).min_w(px(150.0)).max_h(px(300.0)).overflow_y_scroll().occlude().bg(rgb(0x202227)).border_1().border_color(rgba(0xffffff24)).rounded(px(10.0)).shadow_lg().p(px(4.0))
                .on_mouse_down_out(cx.listener(|b, _, _, cx| { b.menu = None; cx.stop_propagation(); cx.notify(); }))
                .children(list.into_iter().enumerate().map(|(i, (t, on))| focusable(div().id((id, i + 2))).flex().items_center().justify_between().gap(px(6.0)).border_1().border_color(transparent_black()).rounded(px(6.0)).px(px(8.0)).py(px(4.0)).hover(|s| s.bg(rgb(0x33363d))).child(div().min_w_0().truncate().child(t)).when(on, |d| d.child(icon("check", 14.0).text_color(rgb(ACCENT))))
                    .on_click(cx.listener(move |b, _, w, cx| { b.menu = None; pick(b, i, w, cx); cx.notify(); }))))).with_priority(1)))
    }
    fn toggle(&self, id: &'static str, text: &'static str, get: fn(&mut Settings) -> &mut bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = *get(&mut self.set.clone()); check(id, text, on).w(px(132.0)).on_click(cx.listener(move |b, _, _, cx| { let v = get(&mut b.set); *v = !*v; b.changed(0, cx); }))
    }
    fn form(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (each, all) = self.set.request().most(); let count = |f: &Entity<Field>, name: &'static str, c: u32| div().flex_1().flex().flex_col().gap(px(5.0)).child(div().flex().items_center().gap(px(7.0)).child(port(c)).child(name)).child(f.clone());
        let tiers: Vec<_> = TIERS.iter().enumerate().map(|(i, c)| { let on = self.set.tier == i + 1; says(focusable(div().id(("tier", i))).flex_1().h(px(28.0)).flex().items_center().justify_center().border_1().border_color(transparent_black()).rounded(px(6.0)).font_weight(FontWeight::MEDIUM), ["60 a minute", "120 a minute", "270 a minute", "480 a minute", "780 a minute", "1200 a minute"][i])
            .map(|d| if on { d.bg(rgb(ACCENT)).text_color(rgb(ON_ACCENT)) } else { d.hover(|s| s.bg(rgb(LIT))) }).child(format!("{}", i + 1)).on_click(cx.listener(move |b, _, _, cx| { b.set.tier = i + 1; b.edited(&Event::Edit, cx); })).when(*c < 0.0, |d| d) }).collect();
        let examples = self.select(Menu::Examples, "examples", "Examples".into(), EXAMPLES.iter().map(|e| (e.0.into(), false)).collect(), false, |b, i, _, cx| b.example(i, cx), cx);
        let space = |d: Option<usize>| d.map_or("Smallest that fits".to_string(), |i| format!("Fits a {}", DESIGNERS[i].name)); let designer = self.set.designer;
        let space = self.select(Menu::Space, "space", space(designer), std::iter::once(None).chain((0..DESIGNERS.len()).map(Some)).map(|d| (space(d), d == designer)).collect(), false, |b, i, _, cx| { b.set.designer = i.checked_sub(1); b.changed(0, cx); }, cx);
        let high = self.set.max_layers; let height = self.select(Menu::Height, "height", LAYERS.iter().find(|l| l.0 == high).map_or("No limit", |l| l.1).into(), LAYERS.iter().map(|l| (l.1.into(), l.0 == high)).collect(), false, |b, i, _, cx| { b.set.max_layers = LAYERS[i].0; b.changed(0, cx); }, cx);
        let endless = check("endless", "No limit", self.set.endless).flex_none().on_click(cx.listener(|b, _, _, cx| { b.set.endless = !b.set.endless; b.effort(cx); })); let ok = self.set.in_n > 0 && self.set.out_n > 0;
        let rate = |a: &'static str, v: f64| div().flex().justify_between().child(div().text_color(rgb(SOFT)).child(a)).child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{}/min", fmt(v))));
        island().flex().flex_col().min_h_0().child(div().flex().items_center().gap(px(8.0)).px(px(14.0)).h(px(48.0)).flex_none().child(div().flex_1().text_size(px(19.0)).font_weight(FontWeight::SEMIBOLD).child(if self.tucked { format!("{} to {}", self.set.in_n, self.set.out_n) } else { "Load balancer".into() }))
                .when(!self.tucked, |d| d.child(div().w(px(104.0)).child(examples)))
                .child(says(button("tuck", Some(if self.tucked { "caret-down" } else { "caret-up" }), ""), "Fold or unfold").on_click(cx.listener(|b, _, _, cx| { b.tucked = !b.tucked; b.menu = None; if !b.touched && let Some(s) = b.scene.clone() { b.goal = b.whole(&s); b.redraw(cx); } cx.notify(); }))))
            .when(!self.tucked, |d| d.child(div().id("form").min_h_0().overflow_y_scroll().track_scroll(&self.scroll).px(px(14.0)).pb(px(14.0)).flex().flex_col().gap(px(11.0))
                .child(div().flex().gap(px(12.0)).child(count(&self.in_n, "Inputs", 0x35c17a)).child(count(&self.out_n, "Outputs", 0xec8438)))
                .child(div().flex().flex_col().gap(px(5.0)).child(div().text_color(rgb(SOFT)).child("Fastest belt (Mk.)")).child(div().flex().p(px(2.0)).gap(px(1.0)).bg(rgb(DEEP)).border_1().border_color(rgba(EDGES)).rounded(px(8.0)).children(tiers)))
                .when(ok, |d| d.child(div().flex().flex_col().gap(px(1.0)).child(rate("Most per output", each)).child(rate("Most in total", all))))
                .when(self.set.in_n > self.set.out_n, |d| d.child(div().text_color(rgb(SOFT)).text_size(px(14.0)).line_height(px(19.0)).child("More inputs than outputs, so not every input can be full at once.")))
                .child(line())
                .child(focusable(div().id("more")).flex().items_center().gap(px(8.0)).border_1().border_color(transparent_black()).rounded(px(6.0)).child(icon("sliders-horizontal", 17.0).text_color(rgb(SOFT))).child(div().flex_1().child("Options")).child(icon(if self.more { "caret-up" } else { "caret-down" }, 13.0).text_color(rgb(SOFT))).on_click(cx.listener(|b, _, _, cx| { b.more = !b.more; b.menu = None; cx.notify(); })))
                .when(self.more, |d| d.child(div().flex().flex_wrap().gap_y(px(7.0)).child(self.toggle("split2", "2-way splits", |s| &mut s.split2, cx)).child(self.toggle("split3", "3-way splits", |s| &mut s.split3, cx)).child(self.toggle("merge3", "3-way merges", |s| &mut s.merge3, cx)).child(self.toggle("ramps", "Belt ramps", |s| &mut s.ramps, cx)).child(self.toggle("lifts", "Lifts if needed", |s| &mut s.lifts, cx)))
                    .child(field("Space", space)).child(field("Max height", height)).child(field("Most tries", div().flex().items_center().gap(px(8.0)).child(div().flex_1().min_w_0().when(self.set.endless, |d| d.opacity(0.45)).child(self.tries.clone())).child(endless)))
                    .child(field("Threads", div().flex().items_center().gap(px(8.0)).child(div().flex_1().min_w_0().child(self.cores.clone())).child(div().w(px(78.0)).flex_none().text_color(rgb(SOFT)).child(format!("of {}", all_threads()))))))))
    }
    fn result(&self, d: &Design, cx: &mut Context<Self>) -> impl IntoElement {
        let say = |n: usize, one: &str| (n > 0).then(|| format!("{n} {one}{}", if n > 1 { "s" } else { "" })); let count = |k| d.nodes.iter().filter(|n| n.kind == k).count(); let items = || d.edges.iter().flat_map(|e| &e.items); let belts = items().filter(|i| matches!(i, Item::Belt { .. })).count();
        let list: Vec<_> = [say(count(Kind::Split), "splitter"), say(count(Kind::Smart), "smart splitter"), say(count(Kind::Merge), "merger"), say(belts, "belt"), say(items().count() - belts, "lift"), say(d.posts.len(), "pole")].into_iter().flatten().collect();
        let top = d.nodes.iter().map(|n| n.z).chain(items().flat_map(|i| match i { Item::Belt { pts, .. } => pts.iter().map(|p| p.p[2]).collect(), Item::Lift { p, height, .. } => vec![p[2].max(p[2] + height)] })).fold(0.0, f64::max);
        let small = |id: &'static str, pic: &'static str, tip: &'static str| says(button(id, Some(pic), "").flex_1(), tip); let gold = |d: Stateful<Div>| d.bg(rgb(ACCENT)).text_color(rgb(ON_ACCENT)).hover(|s| s.bg(rgb(0xffab6b)));
        island().flex().flex_col().gap(px(9.0)).p(px(14.0))
            .child(div().child(div().text_size(px(21.0)).line_height(px(25.0)).font_weight(FontWeight::SEMIBOLD).child(format!("{} × {} m", fmt(d.size.wide), fmt(d.size.deep)))).child(div().text_color(rgb(SOFT)).child(format!("{} m tall{}", (top / 100.0 + 1.0).ceil(), if self.took > 0 { format!(", found in {:.1} s", self.took as f64 / 1000.0) } else { String::new() })))
                .child(match d.size.name { Some(n) => div().text_color(rgb(GOOD)).child(format!("Fits the {n}")), None => div().text_color(rgb(0xffb37a)).text_size(px(14.0)).line_height(px(18.0)).child("Too big for any blueprint designer") }))
            .child(focusable(div().id("materials")).flex().items_center().gap(px(8.0)).border_1().border_color(transparent_black()).rounded(px(6.0)).child(icon("package", 17.0).text_color(rgb(SOFT))).child(div().flex_1().child("Parts")).child(icon(if self.materials { "caret-up" } else { "caret-down" }, 13.0).text_color(rgb(SOFT))).on_click(cx.listener(|b, _, _, cx| { b.materials = !b.materials; cx.notify(); })))
            .when(self.materials, |e| { let mut costs = parts::costs(d); costs.sort_by(|a, b| b.1.cmp(&a.1)); e.child(div().text_color(rgb(SOFT)).child(list.join(", "))).child(div().children(costs.into_iter().map(|(k, v)| div().flex().justify_between().gap(px(12.0)).child(parts::item_name(k).to_string()).child(div().font_weight(FontWeight::SEMIBOLD).child(v.to_string()))))) })
            .child(line())
            .child(gold(button("make", Some("stack"), "Build it")).on_click(cx.listener(|b, _, w, cx| { w.focus(&b.focus, cx); b.switch(Mode::Build, cx); })))
            .child(div().flex().gap(px(2.0)).child(small("give", "file-arrow-down", "Export the design, to open it here again later").on_click(cx.listener(|b, _, _, cx| b.give(cx)))).child(self.import_button(cx))
                .child(off(small("picture", "camera", "Save a picture, without the floor").on_click(cx.listener(|b, _, _, cx| b.film(false, cx))), !self.busy_film)).child(off(small("gif", "gif", "Save a GIF that turns around").on_click(cx.listener(|b, _, _, cx| b.film(true, cx))), !self.busy_film)))
    }
    fn import_button(&self, cx: &mut Context<Self>) -> Stateful<Div> { says(button("import", Some("folder-open"), "").flex_1(), "Open a design").on_click(cx.listener(|b, _, w, cx| b.ask_file(w, cx))) }
    fn map(&self) -> impl IntoElement {
        let best = self.design.as_ref().filter(|_| self.fresh).map(|d| (d.size.w, d.size.h)); let list = self.floors.clone();
        canvas(|_, _, _| {}, move |b, _, w, _| { w.paint_quad(fill(b, rgb(DEEP))); let n = list.iter().filter(|f| f.3 > 0).map(|f| f.0.max(f.1)).max().unwrap_or(0).max(12); let u = b.size.width / n as f32;
            for (x, y, state, tries, busy) in list { if x > n || y > n || x < 1 || y < 1 { continue; } let c = if best == Some((x, y)) { 0x6ff0a5 } else { match state { State::Fits => 0x3f8f63, State::Out => 0x59636e, _ if busy => 0xe8a33c, _ if tries > 0 => 0x6b5634, _ => 0x2f3740 } };
                w.paint_quad(fill(Bounds::new(point(b.left() + u * (x - 1) as f32 + px(0.5), b.top() + u * (y - 1) as f32 + px(0.5)), size(u - px(1.0), u - px(1.0))), rgb(c))); } }).size(px(204.0))
    }
    fn search_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let key = |c: u32, t: &'static str| div().flex().items_center().gap(px(4.0)).child(div().size(px(9.0)).rounded(px(2.0)).bg(rgb(c))).child(t); let n = self.steps.len(); let can = self.fresh && self.design.is_some(); let has = !self.floors.is_empty();
        island().px(px(12.0)).py(px(8.0)).text_size(px(14.0)).line_height(px(19.0))
            .child(div().flex().items_center().gap(px(8.0)).min_h(px(30.0)).child(icon(if self.searching { "magnifying-glass" } else { "check" }, 17.0).text_color(rgb(if self.searching { ACCENT } else { GOOD }))).child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(self.title.clone()))
                .when(can, |d| d.child(says(button("settle", Some(if self.searching { "stop" } else { "magnifying-glass" }), ""), if self.searching { "Stop and use this one" } else { "Look for a smaller one" }).on_click(cx.listener(|b, _, _, cx| b.settle(cx)))))
                .when(has, |d| d.child(says(button("map", Some(if self.map { "caret-down" } else { "caret-up" }), ""), "What has been tried").on_click(cx.listener(|b, _, _, cx| { b.map = !b.map; cx.notify(); })))))
            .when(has && self.map, |d| d.child(div().mt(px(6.0)).flex().justify_center().child(self.map())).child(div().mt(px(6.0)).flex().justify_center().gap(px(10.0)).text_size(px(13.0)).text_color(rgb(SOFT)).child(key(0xe8a33c, "trying")).child(key(0x59636e, "ruled out")).child(key(0x3f8f63, "fits")).child(key(0x6ff0a5, "best")))
                .child(div().mt(px(6.0)).children(self.steps.iter().enumerate().skip(n.saturating_sub(5)).map(|(i, (w, h, ms))| div().flex().justify_between().map(|d| if i + 1 == n { d.font_weight(FontWeight::SEMIBOLD) } else { d.text_color(rgb(SOFT)) }).child(format!("{} × {} m", fmt(*w), fmt(*h))).child(format!("{:.1} s", *ms as f64 / 1000.0))))))
    }
    fn tip(&self) -> Option<AnyElement> {
        let d = self.design.as_ref().filter(|_| self.fresh && self.hover != 0 && self.drag.is_none() && self.hold.is_none())?; let sum = |f: &dyn Fn(&balancer_core::layout::PEdge) -> bool| d.edges.iter().filter(|e| f(e)).map(|e| fmt(e.rate)).collect::<Vec<_>>().join(" + ");
        let (title, lines) = if self.hover >= EDGE { let e = d.edges.get((self.hover - EDGE) as usize)?; let kind = if matches!(e.items[0], Item::Lift { .. }) { "lift" } else { "belt" }; let mut l = vec![format!("Mk.{} {kind}, {:.0}% full at most", e.tier, e.rate / TIERS[e.tier as usize - 1] * 100.0)]; if e.looped { l.push("Loops back to the start".into()); } (format!("Up to {}/min", fmt(e.rate)), l) }
            else { let i = self.hover as usize - 1; let n = d.nodes.get(i)?; (match n.kind { Kind::Split => "Splitter", Kind::Merge => "Merger", Kind::In | Kind::Out => return Some(self.tip_box(n.label.clone(), vec![format!("Up to {}/min", fmt(n.rate))])), _ => "Smart splitter" }.into(), vec![format!("In, at most: {}", sum(&|e| e.to == i)), format!("Out, at most: {}", sum(&|e| e.from == i))]) };
        Some(self.tip_box(title, lines))
    }
    fn tip_box(&self, title: String, lines: Vec<String>) -> AnyElement {
        deferred(anchored().position(self.mouse + point(px(16.0), px(16.0))).snap_to_window_with_margin(px(8.0)).child(div().bg(rgb(0x0d0e10)).border_1().border_color(rgba(EDGES)).text_color(rgb(TEXT)).px(px(10.0)).py(px(6.0)).rounded(px(8.0)).whitespace_nowrap().child(div().font_weight(FontWeight::SEMIBOLD).child(title)).children(lines))).into_any_element()
    }
    fn tags(&self) -> Vec<AnyElement> {
        let (Some(p), Some(s)) = (&self.picture, &self.scene) else { return vec![] }; let m = p.cam.matrix(self.aspect()); let show = self.shown(); let many = s.tags.len() > 36; let (w, h) = (f32::from(self.area.size.width), f32::from(self.area.size.height));
        let mut list: Vec<_> = s.tags.iter().filter(|t| show.has(t.step)).filter_map(|t| { let c = m * t.at.extend(1.0); if c.w < 30.0 { return None; } let (x, y) = ((c.x / c.w * 0.5 + 0.5) * w, (0.5 - c.y / c.w * 0.5) * h); (x > -80.0 && y > -20.0 && x < w + 80.0 && y < h + 20.0).then_some((c.w, x, y, t)) }).collect();
        list.sort_by(|a, b| a.0.total_cmp(&b.0)); let mut used: Vec<[f32; 4]> = vec![]; let size = if many { 12.0 } else { 14.0 }; let mut out = vec![];
        for (_, x, y, t) in list {
            let short = t.text.rsplit(' ').next().unwrap_or("").to_string();
            for text in [t.text.clone(), short] {
                let half = text.chars().count() as f32 * size * 0.235 + 7.0; let b = [x - half, y - 20.0, x + half, y - 1.0]; if used.iter().any(|u| b[0] < u[2] && b[2] > u[0] && b[1] < u[3] && b[3] > u[1]) { continue; }
                used.push(b); out.push(div().absolute().left(px(x - 80.0)).top(px(y - 20.0)).w(px(160.0)).flex().justify_center().child(div().px(px(5.0)).rounded(px(4.0)).bg(rgba(0x121316c0)).whitespace_nowrap().font_weight(FontWeight::SEMIBOLD).text_size(px(size)).line_height(px(size + 4.0)).child(text)).into_any_element()); break;
            }
        }
        out
    }
    fn hint(&self) -> String {
        if self.mode == Mode::Look { return "Drag to turn, right-drag to move, scroll to zoom, WASD to walk".into(); }
        if self.searching { return "One moment, finishing the search".into(); }
        match &self.hold { Some(h) => match &h.got { Some(g) if !g.why.is_empty() => if g.long { g.why.clone() } else { "Looking for a spot nearby".into() }, _ => "It goes to the nearest spot where all belts fit. R turns it, Esc puts it back".into() }, None if !self.note.is_empty() => self.note.clone(), None => "Drag a part to move its whole stack. R turns it, Ctrl+Z undoes. Drag the floor to turn the view".into() }
    }
    fn modes(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let one = |id: &'static str, pic: &'static str, text: &'static str, m: Mode, cx: &mut Context<Self>| { let on = self.mode == m; focusable(div().id(id)).px(px(13.0)).h(px(32.0)).flex().items_center().gap(px(7.0)).border_1().border_color(transparent_black()).rounded(px(8.0)).font_weight(FontWeight::MEDIUM).map(|d| if on { d.bg(rgb(LIT)) } else { d.text_color(rgb(SOFT)).hover(|s| s.text_color(rgb(TEXT))) }).child(icon(pic, 18.0).text_color(rgb(if on { ACCENT } else { SOFT }))).child(text).on_click(cx.listener(move |b, _, w, cx| { w.focus(&b.focus, cx); b.switch(m, cx); })) };
        let turn = |id: &'static str, pic: &'static str, tip: &'static str, can: bool, forward: bool, cx: &mut Context<Self>| off(says(button(id, Some(pic), ""), tip), can).on_click(cx.listener(move |b, _, w, cx| { w.focus(&b.focus, cx); b.step_back(forward, cx); }));
        div().relative().child(island().flex().gap(px(2.0)).p(px(4.0)).child(one("look", "eye", "Look", Mode::Look, cx)).child(one("move", "arrows-out-cardinal", "Move", Mode::Move, cx)).child(one("build", "stack", "Build", Mode::Build, cx)))
            .when(self.mode == Mode::Move, |d| d.child(island().absolute().top_0().left(relative(1.0)).ml(px(8.0)).flex().gap(px(2.0)).p(px(4.0)).child(turn("undo", "arrow-counter-clockwise", "Undo (Ctrl+Z)", !self.undo.is_empty(), false, cx)).child(turn("redo", "arrow-clockwise", "Redo (Ctrl+Y)", !self.redo.is_empty(), true, cx))))
    }
    fn build_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity(); let n = self.steps(); let k = self.cut.min(n.saturating_sub(1)); let s = self.scene.as_ref().and_then(|s| s.steps.get(k).copied()).unwrap_or_default(); let say = |n: usize, one: &str| (n > 0).then(|| format!("{n} {one}{}", if n > 1 { "s" } else { "" }));
        let needs: Vec<_> = [say(s.splitters, "splitter"), say(s.mergers, "merger"), say(s.poles, "pole"), say(s.belts, "belt"), say(s.lifts, "lift")].into_iter().flatten().collect(); let word = if self.along == Along::Up { "Level" } else { "Row" };
        let way = |id: &'static str, text: &'static str, a: Along, cx: &mut Context<Self>| { let on = self.along == a; focusable(div().id(id)).px(px(10.0)).h(px(26.0)).flex().items_center().border_1().border_color(transparent_black()).rounded(px(6.0)).text_size(px(14.0)).map(|d| if on { d.bg(rgb(LIT)) } else { d.text_color(rgb(SOFT)).hover(|s| s.text_color(rgb(TEXT))) }).child(text)
            .on_click(cx.listener(move |b, _, w, cx| { w.focus(&b.focus, cx); b.along = a; b.cut = 0; b.playing = false; b.touched = true; b.show(Pop::Nothing, cx); b.since = b.birth.elapsed().as_secs_f32(); cx.notify(); })) };
        let go = |id: &'static str, pic: &'static str, tip: &'static str, by: isize, can: bool, cx: &mut Context<Self>| off(says(button(id, Some(pic), ""), tip), can).on_click(cx.listener(move |b, _, w, cx| { w.focus(&b.focus, cx); b.playing = false; let k = b.cut.saturating_add_signed(by); b.to_step(k, cx); }));
        let at = if n > 1 { k as f32 / (n - 1) as f32 } else { 1.0 };
        let slider = div().id("slider").flex_1().h(px(32.0)).cursor_pointer().child(canvas(move |b, _, cx| { me.update(cx, |v, _| v.slider = Bounds::new(point(b.left() + px(8.0), b.top()), size(b.size.width - px(16.0), b.size.height))); }, move |b, _, w, _| {
            let (l, wide, y) = (b.left() + px(8.0), b.size.width - px(16.0), b.center().y); let bar = |w: &mut Window, to: Pixels, c: u32| w.paint_quad(fill(Bounds::new(point(l, y - px(2.0)), size(to, px(4.0))), rgb(c)).corner_radii(px(2.0))); bar(w, wide, 0x3a3e45); bar(w, wide * at, ACCENT);
            if n > 1 && n <= 60 { for i in 0..n { let x = l + wide * (i as f32 / (n - 1) as f32); w.paint_quad(fill(Bounds::new(point(x - px(1.0), y - px(5.0)), size(px(2.0), px(10.0))), rgb(if i <= k { ACCENT } else { 0x4a4f57 }))); } }
            w.paint_quad(fill(Bounds::new(point(l + wide * at - px(8.0), y - px(8.0)), size(px(16.0), px(16.0))), rgb(0xf4f5f5)).corner_radii(px(8.0))); }).size_full())
            .on_mouse_down(MouseButton::Left, cx.listener(|b, e: &MouseDownEvent, w, cx| { w.focus(&b.focus, cx); cx.stop_propagation(); b.sliding = true; b.slide_to(e.position.x, cx); }));
        island().w_full().max_w(px(620.0)).px(px(14.0)).py(px(10.0)).flex().flex_col().gap(px(6.0))
            .child(div().flex().items_center().justify_between().gap(px(12.0)).child(div().flex().gap(px(2.0)).child(way("up", "Bottom to top", Along::Up, cx)).child(way("right", "Left to right", Along::Right, cx)).child(way("back", "Front to back", Along::Back, cx)))
                .child(check("only", "Only this step", self.only).text_size(px(14.0)).on_click(cx.listener(|b, _, w, cx| { w.focus(&b.focus, cx); b.only = !b.only; b.redraw(cx); cx.notify(); }))))
            .child(div().flex().items_center().gap(px(4.0)).child(button("play", Some(if self.playing { "pause" } else { "play" }), "").on_click(cx.listener(|b, _, w, cx| { w.focus(&b.focus, cx); b.play(cx); }))).child(slider).child(go("before", "caret-left", "Step back", -1, k > 0, cx)).child(go("after", "caret-right", "Next step", 1, k + 1 < n, cx)))
            .child(div().flex().gap(px(10.0)).items_baseline().child(div().flex_none().text_size(px(17.0)).font_weight(FontWeight::SEMIBOLD).child(format!("{word} {} of {n}", k + 1))).child(div().text_color(rgb(SOFT)).child(if needs.is_empty() { "Only belt ends, nothing to build".into() } else { needs.join(", ") })))
    }
    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        island().flex().gap(px(2.0)).p(px(4.0))
            .child(switch("moving", "package", "Moving items", self.set.moving).on_click(cx.listener(|b, _, _, cx| { b.set.moving = !b.set.moving; b.set.store(); b.redraw(cx); cx.notify(); })))
            .child(switch("tiers", "palette", "Colour by belt speed", self.set.by_tier).on_click(cx.listener(|b, _, _, cx| { b.set.by_tier = !b.set.by_tier; b.set.store(); let keep = b.touched; b.touched = true; b.show(Pop::Nothing, cx); b.touched = keep; cx.notify(); })))
            .child(says(button("another", Some("shuffle"), ""), "Try another layout").on_click(cx.listener(|b, _, _, cx| if b.graph.is_some() && b.problem.is_none() { b.seed += 1; b.start(None, false, cx); })))
            .child(says(button("reset", Some("corners-out"), ""), "Show everything (H)").on_click(cx.listener(|b, _, _, cx| { b.home(); b.redraw(cx); cx.notify(); })))
    }
    fn screen(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity(); let image = self.picture.as_ref().and_then(|p| p.image.clone()); let late = !self.fresh && (self.problem.is_some() || self.began.elapsed() > Duration::from_millis(200));
        let screen = canvas(move |b, w, cx| { SCALE.with(|s| s.set(w.scale_factor())); me.update(cx, |v, cx| if v.area != b { let old = v.area.size; v.area = b; if old != b.size { if !v.touched && let Some(s) = &v.scene { v.goal = v.whole(s); if old.width < px(20.0) { v.orbit = v.goal; } } v.redraw(cx); } }); },
            move |b, _, w, _| if let Some(i) = image { let _ = w.paint_image(b, b, Corners::default(), i, 0, false); }).size_full();
        let hold = |pan: bool| cx.listener(move |b: &mut Self, e: &MouseDownEvent, w, cx| { w.focus(&b.focus, cx); if b.hold.is_some() { return; } if !pan && e.click_count == 2 && b.mode != Mode::Move { return b.visit(e.position, cx); }
            let Some((id, at)) = b.under(e.position) else { return }; if !pan && b.mode == Mode::Move && b.grab(id, at) { b.hover = 0; b.redraw(cx); return cx.notify(); }
            let at = if pan { at } else { b.scene.as_ref().map_or(at, |s| b.orbit.hit(s, &b.shown(), 0.0, 0.0, b.aspect())) }; b.orbit.focus(at); b.goal = b.orbit; b.drag = Some((e.position, pan)); b.hover = 0; cx.notify(); }); let (left, right, middle) = (hold(false), hold(true), hold(true));
        div().id("screen").absolute().size_full().when(late, |d| d.opacity(0.45)).cursor(if self.drag.is_some() || self.hold.is_some() { CursorStyle::ClosedHand } else if self.mode == Mode::Move && (self.hover == 0 || self.hover >= EDGE) { CursorStyle::Arrow } else { CursorStyle::OpenHand }).child(screen)
            .on_mouse_down(MouseButton::Left, left).on_mouse_down(MouseButton::Right, right).on_mouse_down(MouseButton::Middle, middle).on_scroll(cx.listener(|b, e, _, cx| b.zoom(e, cx)))
    }
}
impl Render for Balancer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = self.screen(cx).into_any_element(); let form = self.form(cx).into_any_element(); let design = self.design.clone().filter(|_| self.fresh); let by_tier = self.set.by_tier; let pill = |t: String| island().rounded(px(9.0)).px(px(12.0)).py(px(5.0)).text_size(px(14.0)).text_color(rgb(SOFT)).child(t);
        div().relative().size_full().overflow_hidden().when(cfg!(not(target_family = "wasm")), |d| d.bg(rgb(render::BACK))).font_family("Barlow UI").text_color(rgb(TEXT)).text_size(px(15.0)).line_height(px(21.0)).track_focus(&self.focus).key_context("Balancer")
            .on_action(cx.listener(|_, _: &Next, w, cx| w.focus_next(cx))).on_action(cx.listener(|_, _: &Previous, w, cx| w.focus_prev(cx))).on_action(cx.listener(|b, _: &Close, _, cx| { b.menu = None; if b.hold.is_some() { b.cancel(cx); } cx.notify(); }))
            .on_drop(cx.listener(|b, f: &ExternalPaths, _, cx| if let Some(f) = f.paths().first() { b.open_file(&f.clone(), cx) }))
            .on_mouse_move(cx.listener(|b, e, _, cx| b.moved(e, cx))).on_mouse_up(MouseButton::Left, cx.listener(|b, _, _, cx| { b.sliding = false; if b.hold.as_ref().is_some_and(|h| !h.dropped) { b.drop_it(cx); cx.notify(); } if b.drag.take().is_some() { cx.notify(); } }))
            .on_key_down(cx.listener(|b, e, w, cx| b.key(e, w, cx))).on_key_up(cx.listener(|b, e: &KeyUpEvent, _, _| b.keys.retain(|k| *k != e.keystroke.key)))
            .on_mouse_up(MouseButton::Right, cx.listener(|b, _, _, _| b.drag = None)).on_mouse_up(MouseButton::Middle, cx.listener(|b, _, _, _| b.drag = None))
            .child(screen).when(self.fresh, |d| d.children(self.tags()))
            .child(div().absolute().left(px(12.0)).top(px(12.0)).bottom(px(12.0)).w(if self.tucked { px(200.0) } else { px(300.0) }).flex().flex_col().justify_between().gap(px(10.0)).child(form).when(self.search.is_some() || self.fresh || self.searching, |d| d.child(div().flex_none().w(px(300.0)).child(self.search_box(cx)))))
            .when(self.fresh, |d| d.child(div().absolute().top(px(12.0)).left(px(324.0)).right(px(272.0)).flex().justify_center().child(self.modes(cx))))
            .child(div().absolute().right(px(12.0)).top(px(12.0)).w(px(248.0)).flex().flex_col().gap(px(10.0)).map(|d| match &design { Some(x) => d.child(self.result(x, cx)), None => d.child(div().flex().justify_end().child(island().p(px(4.0)).child(self.import_button(cx)))) }).when(!self.saved.is_empty(), |d| d.child(pill(self.saved.clone()))))
            .child(div().absolute().left(px(324.0)).right(px(12.0)).bottom(px(12.0)).flex().flex_col().items_end().gap(px(10.0))
                .when(by_tier, |d| d.child(island().px(px(12.0)).py(px(5.0)).flex().gap(px(12.0)).text_size(px(14.0)).children(TIER_COLORS.iter().enumerate().map(|(i, c)| div().flex().items_center().gap(px(6.0)).child(div().size(px(10.0)).rounded(px(3.0)).bg(rgb(*c))).child(format!("Mk.{}", i + 1))))))
                .when(self.fresh && self.mode == Mode::Build, |d| d.child(div().w_full().flex().justify_center().child(self.build_bar(cx))))
                .child(div().w_full().flex().items_end().justify_end().gap(px(10.0)).when(self.fresh && (self.mode == Mode::Move || (self.mode == Mode::Look && !self.touched)), |d| d.child(div().flex_1().min_w_0().flex().justify_center().child(pill(self.hint())))).child(div().flex_none().child(self.tools(cx)))))
            .children(self.tip()).when_some(self.problem.clone().or(self.broken.clone()), |d, p| d.child(div().absolute().size_full().flex().items_center().justify_center().child(island().w(px(420.0)).max_w(relative(0.84)).px(px(22.0)).py(px(18.0)).text_size(px(17.0)).line_height(px(24.0)).child(p))))
    }
}
pub fn open(start: crate::Start) {
    #[cfg(not(target_family = "wasm"))] let app = gpui_platform::application();
    #[cfg(target_family = "wasm")] let app = gpui_platform::single_threaded_web();
    app.with_assets(Icons).run(|cx: &mut App| {
        let fonts: [&'static [u8]; 3] = [include_bytes!("../../assets/fonts/BarlowSemiCondensed-400.ttf"), include_bytes!("../../assets/fonts/BarlowSemiCondensed-500.ttf"), include_bytes!("../../assets/fonts/BarlowSemiCondensed-600.ttf")]; let _ = cx.text_system().add_fonts(fonts.into_iter().map(std::borrow::Cow::Borrowed).collect());
        crate::field::bind_keys(cx); cx.bind_keys([KeyBinding::new("tab", Next, None), KeyBinding::new("shift-tab", Previous, None), KeyBinding::new("escape", Close, None)]);
        cx.on_window_closed(|cx, _| cx.quit()).detach(); let quiet = std::env::var_os("BALANCER_QUIET").is_some();
        let o = WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.0), px(900.0)), cx))), titlebar: Some(TitlebarOptions { title: Some("Satisfactory load balancer".into()), ..Default::default() }), focus: !quiet, window_min_size: Some(size(px(980.0), px(640.0))), inactive_frame_interval: None, window_background: if cfg!(target_family = "wasm") { WindowBackgroundAppearance::Transparent } else { WindowBackgroundAppearance::Opaque }, app_id: Some("satisfactory-load-balancer".into()), ..Default::default() };
        cx.open_window(o, |window, cx| cx.new(|cx| Balancer::new(start, window, cx))).detach(); if !quiet { cx.activate(true); }
    });
   
}
