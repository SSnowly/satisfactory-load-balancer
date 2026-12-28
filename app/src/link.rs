use crate::film;
use crate::hands::Ask;
use crate::render::{Orbit, Work};
use crate::scene::{Scene, Show};
use balancer_core::{Graph, layout::Design, log::Log, pool::Search, project::{Project, Request}};
use futures::channel::mpsc::UnboundedSender;
use std::{future::Future, sync::Arc, time::Duration};

pub struct Want { pub request: Request, pub graph: Option<Arc<Graph>>, pub from: Option<Arc<Design>>, pub tries: Option<u32>, pub seed: u32, #[cfg_attr(target_family = "wasm", allow(dead_code))] pub log: Arc<Log> }
pub struct Shoot { pub jobs: UnboundedSender<Work>, pub scene: Arc<Scene>, pub show: Show, pub view: Orbit, pub clock: f32, pub turning: bool }
impl Shoot { async fn make(self) -> Result<Vec<u8>, String> { if self.turning { film::turning(&self.jobs, &self.scene, self.show, &self.view, balancer_core::pool::threads()).await } else { film::picture(&self.jobs, &self.scene, self.show, &self.view, self.clock).await } } }
pub type Picked = Result<Option<(String, Result<Project, String>)>, String>;

#[cfg(not(target_family = "wasm"))]
pub use native::*;
#[cfg(target_family = "wasm")]
pub use web::*;

#[cfg(not(target_family = "wasm"))]
mod native {
    use super::*;
    use balancer_core::{edit::Mover, log, pool::Limits, project, solver::solve};
    use gpui::{App, AsyncApp, PathPromptOptions};
    use std::path::PathBuf;

    pub fn apart<F: Future<Output = ()>>(f: impl FnOnce() -> F + Send + 'static) { std::thread::spawn(move || pollster::block_on(f())); }
    pub async fn pause(t: Duration) { std::thread::sleep(t); }
    pub async fn frame(gap: Duration, last: web_time::Instant) { if let Some(wait) = gap.checked_sub(last.elapsed()) { pause(wait).await; } }
    pub fn each<T: Sync, R: Send>(all: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> { std::thread::scope(|s| { let h: Vec<_> = all.iter().map(|x| s.spawn(|| f(x))).collect(); h.into_iter().map(|h| h.join().unwrap()).collect() }) }

    pub struct Run { pub search: Arc<Search>, thread: std::thread::JoinHandle<()> }
    impl Run { pub fn over(&self) -> bool { self.thread.is_finished() } pub fn error(&self) -> Option<String> { None } }
    pub async fn current() -> Option<(Request, Arc<Graph>, Run)> { None }
    pub fn leave(s: &Search) { s.stop(); }
    pub async fn begin(w: Want, cx: &AsyncApp) -> Result<(Arc<Graph>, Run), String> {
        w.request.check()?; let (inp, log) = (w.request.input(), w.log); let g = match w.graph { Some(g) => g, None => cx.background_executor().spawn(async move { let t = web_time::Instant::now(); let g = solve(&inp).map(Arc::new); log.line(match &g { Ok(g) => log::network(g, t.elapsed().as_secs_f64() * 1e3), Err(e) => e.clone() }); g }).await? };
        let search = Arc::new(Search::new(w.from)); let (s, h, o) = (search.clone(), g.clone(), w.request.options()); let lim = Limits::sensible(w.tries, g.edges.len(), w.seed); Ok((g, Run { search, thread: std::thread::spawn(move || { s.run(&h, &o, &lim); }) }))
    }

    #[derive(Default)]
    pub struct Hands { held: Option<(Arc<Design>, Vec<usize>, Mover)> }
    impl Hands {
        pub async fn place(&mut self, a: &Ask) -> (Design, String) {
            if !self.held.as_ref().is_some_and(|h| Arc::ptr_eq(&h.0, &a.design) && h.1 == a.nodes) { self.held = Some((a.design.clone(), a.nodes.clone(), Mover::new(&a.design, &a.nodes))); }
            match self.held.as_ref().unwrap().2.place(a.by, a.turn, Duration::from_millis(if a.long { 1500 } else { 200 })) { Ok((d, _)) => (d, String::new()), Err(e) => e }
        }
    }

    pub fn all_threads() -> usize { balancer_core::pool::all_threads() }
    pub async fn about() {}
    pub async fn shoot(s: Shoot, cx: &AsyncApp) -> Result<Vec<u8>, String> { cx.background_executor().spawn(s.make()).await }

    pub struct Place(PathBuf);
    impl Place {
        pub fn name(&self) -> String { self.0.file_name().unwrap_or_default().to_string_lossy().into_owned() }
        pub fn write(&self, bytes: &[u8]) -> Result<(), String> { project::save(&self.0, bytes) }
    }
    fn downloads() -> PathBuf { std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")).filter(|p| p.is_dir()).unwrap_or_else(std::env::temp_dir) }
    fn no(e: impl std::fmt::Display) -> String { format!("Couldn't open the file window: {e}") }
    pub fn ask_place(name: String, end: &'static str, cx: &mut App) -> impl Future<Output = Result<Option<Place>, String>> + use<> {
        let ask = cx.prompt_for_new_path(&downloads(), Some(&format!("{name}.{end}")));
        async move { match ask.await { Ok(Ok(Some(f))) => Ok(Some(Place(if f.extension().is_some_and(|e| e.eq_ignore_ascii_case(end)) { f } else { format!("{}.{end}", f.display()).into() }))), Ok(Err(e)) => Err(no(e)), _ => Ok(None) } }
    }
    pub fn ask_design(cx: &mut App) -> impl Future<Output = Picked> + use<> {
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import design".into()) });
        async move { match ask.await { Ok(Ok(Some(f))) => Ok(f.first().map(|f| (f.file_name().unwrap_or_default().to_string_lossy().into_owned(), Project::read(f)))), Ok(Err(e)) => Err(no(e)), _ => Ok(None) } }
    }
}

#[cfg(target_family = "wasm")]
mod web {
    use super::*;
    use balancer_core::{pool::Floor, project::EXT, wire::*};
    use futures::channel::oneshot;
    use gpui::{App, AsyncApp};
    use std::{cell::{Cell, RefCell}, rc::Rc, sync::atomic::{AtomicUsize, Ordering::Relaxed}};
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use wasm_bindgen_futures::{JsFuture, spawn_local};

    const GONE: &str = "Lost the connection to the balancer program. Is it still running?";
    fn window() -> web_sys::Window { web_sys::window().unwrap() }
    fn document() -> web_sys::Document { window().document().unwrap() }

    pub fn apart<F: Future<Output = ()> + 'static>(f: impl FnOnce() -> F + 'static) { spawn_local(f()); }
    pub async fn pause(t: Duration) { let p = js_sys::Promise::new(&mut |done, _| { let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(&done, t.as_millis() as i32); }); let _ = JsFuture::from(p).await; }
    pub async fn frame(_: Duration, _: web_time::Instant) { let p = js_sys::Promise::new(&mut |done, _| { let _ = window().request_animation_frame(&done); }); let _ = JsFuture::from(p).await; }
    pub fn backdrop() -> Option<web_sys::HtmlCanvasElement> { let c: web_sys::HtmlCanvasElement = document().create_element("canvas").ok()?.dyn_into().ok()?; c.set_attribute("style", "position: fixed; inset: 0; width: 100%; height: 100%; z-index: -1; pointer-events: none").ok()?; document().body()?.append_child(&c).ok()?; Some(c) }
    pub fn each<T, R>(all: &[T], f: impl Fn(&T) -> R) -> Vec<R> { all.iter().map(f).collect() }

    struct Call { stop: web_sys::AbortController, answer: web_sys::Response }
    impl Drop for Call { fn drop(&mut self) { self.stop.abort(); } }
    async fn call(path: &str, body: Option<&[u8]>) -> Result<Call, String> {
        let lost = |_: JsValue| GONE.to_string(); let stop = web_sys::AbortController::new().map_err(lost)?; let o = web_sys::RequestInit::new(); o.set_signal(Some(&stop.signal())); let h = web_sys::Headers::new().map_err(lost)?; h.set(HEADER, "1").map_err(lost)?; o.set_headers(&h);
        if let Some(b) = body { o.set_method("POST"); o.set_body(&js_sys::Uint8Array::from(b)); }
        let answer: web_sys::Response = JsFuture::from(window().fetch_with_str_and_init(path, &o)).await.map_err(lost)?.unchecked_into(); let c = Call { stop, answer };
        if c.answer.ok() { Ok(c) } else { Err(match c.answer.text() { Ok(t) => JsFuture::from(t).await.ok().and_then(|t| t.as_string()).filter(|t| !t.is_empty()), Err(_) => None }.unwrap_or(GONE.into())) }
    }
    async fn bytes(b: Result<js_sys::Promise, JsValue>) -> Option<Vec<u8>> { Some(js_sys::Uint8Array::new(&JsFuture::from(b.ok()?).await.ok()?).to_vec()) }
    async fn whole<T: serde::de::DeserializeOwned>(path: &str, body: Option<&[u8]>) -> Result<T, String> { let c = call(path, body).await?; let b = bytes(c.answer.array_buffer().map(|p| p.unchecked_into())).await.ok_or(GONE)?; serde_json::from_slice(&b).map_err(|_| GONE.into()) }

    pub struct Run { pub search: Arc<Search>, over: Rc<Cell<bool>>, error: Rc<RefCell<Option<String>>> }
    impl Run { pub fn over(&self) -> bool { self.over.get() } pub fn error(&self) -> Option<String> { self.error.borrow().clone() } }
    struct Guard(Option<Arc<Search>>);
    impl Drop for Guard { fn drop(&mut self) { if let Some(s) = &self.0 { s.stop(); } } }
    fn project(request: &Request, graph: &Graph, d: &Design) -> Project { Project::new(String::new(), request.clone(), graph.clone(), d.clone()) }
    pub async fn begin(w: Want, _: &AsyncApp) -> Result<(Arc<Graph>, Run), String> {
        let project = w.graph.as_ref().zip(w.from.as_ref()).map(|(g, d)| project(&w.request, g, d)); let search = Arc::new(Search::new(w.from)); let mut guard = Guard(Some(search.clone())); let (over, error) = (Rc::new(Cell::new(false)), Rc::new(RefCell::new(None)));
        let body = serde_json::to_vec(&Wanted { request: w.request, tries: w.tries, seed: w.seed, threads: CHOSEN.load(Relaxed), project }).unwrap();
        let (_, g) = listen(&search, Some(body), &over, &error).await?; guard.0 = None; Ok((g, Run { search, over, error }))
    }
    pub async fn current() -> Option<(Request, Arc<Graph>, Run)> { let search = Arc::new(Search::new(None)); let (over, error) = Default::default(); let (r, g) = listen(&search, None, &over, &error).await.ok()?; Some((r, g, Run { search, over, error })) }
    thread_local! { static LEFT: RefCell<Vec<*const Search>> = const { RefCell::new(vec![]) }; }
    pub fn leave(s: &Search) { LEFT.with(|l| l.borrow_mut().push(s)); s.stop(); }
    async fn listen(s: &Arc<Search>, body: Option<Vec<u8>>, over: &Rc<Cell<bool>>, error: &Rc<RefCell<Option<String>>>) -> Result<(Request, Arc<Graph>), String> {
        let (tx, rx) = oneshot::channel(); let (s, o, e) = (s.clone(), over.clone(), error.clone()); spawn_local(async move { let mut tx = Some(tx); if let Err(why) = follow(&s, body.as_deref(), &mut tx).await { match tx { Some(tx) => { let _ = tx.send(Err(why)); } None => *e.borrow_mut() = Some(why) } } LEFT.with(|l| l.borrow_mut().retain(|l| *l != Arc::as_ptr(&s))); o.set(true); });
        rx.await.map_err(|_| GONE.to_string())?
    }
    async fn follow(s: &Search, body: Option<&[u8]>, ready: &mut Option<oneshot::Sender<Result<(Request, Arc<Graph>), String>>>) -> Result<(), String> {
        let c = call(if body.is_some() { "api/search" } else { "api/watch" }, body).await?; let read: web_sys::ReadableStreamDefaultReader = c.answer.body().ok_or(GONE)?.get_reader().unchecked_into(); let mut rest: Vec<u8> = vec![]; let (mut job, mut request) = (0, None);
        loop {
            if s.ctl.stop.load(Relaxed) && job > 0 { let left = LEFT.with(|l| l.borrow().contains(&(s as *const Search))); let _ = call("api/stop", Some(&serde_json::to_vec(&Stop { job, left }).unwrap())).await; return Ok(()); }
            let part = JsFuture::from(read.read()).await.map_err(|_| GONE)?; let get = |k: &str| js_sys::Reflect::get(&part, &k.into()).unwrap_or(JsValue::UNDEFINED); if get("done").is_truthy() { return Err(GONE.into()); } let from = rest.len(); rest.extend(js_sys::Uint8Array::new(&get("value")).to_vec());
            let Some(end) = rest[from..].iter().rposition(|b| *b == b'\n') else { continue }; let left = rest.split_off(from + end + 1);
            for line in rest.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
                let n: News = serde_json::from_slice(line).map_err(|_| GONE)?; if let Some(e) = n.error { return Err(e); }
                if n.request.is_some() { (job, request) = (n.job, n.request); continue; }
                if let Some(g) = n.graph { if let Some(tx) = ready.take() { let _ = tx.send(Ok((request.take().ok_or(GONE)?, Arc::new(g)))); } continue; }
                let mut b = s.board.lock().unwrap(); b.tried = n.tried; b.proven = n.proven; if !n.floors.is_empty() { b.floors = n.floors.iter().map(|f| Floor::seen(f.0, f.1, f.3, f.2)).collect(); }
                if let Some(mut d) = n.best { d.net = n.net.map(Arc::new); b.best = Some(Arc::new(d)); } if n.done { return Ok(()); }
            }
            rest = left;
        }
    }

    #[derive(Default)]
    pub struct Hands {}
    impl Hands {
        pub async fn place(&mut self, a: &Ask) -> (Design, String) {
            let mut body = serde_json::to_vec(&Drag { nodes: a.nodes.clone(), by: a.by, turn: a.turn, long: a.long }).unwrap(); body.push(b'\n'); body.extend(project(&a.request, &a.graph, &a.design).to_bytes());
            match whole::<Moved>("api/move", Some(&body)).await { Ok(mut m) => { m.design.net = a.design.net.clone(); (m.design, m.why) } Err(e) => ((*a.design).clone(), e) }
        }
    }

    static CHOSEN: AtomicUsize = AtomicUsize::new(0);
    static ALL: AtomicUsize = AtomicUsize::new(0);
    pub fn all_threads() -> usize { ALL.load(Relaxed) }
    pub fn use_threads(n: usize) { CHOSEN.store(n, Relaxed); }
    pub fn chosen() -> bool { false }
    pub async fn about() { if let Ok(a) = whole::<About>("api/about", None).await { ALL.store(a.threads, Relaxed); } }
    pub async fn shoot(s: Shoot, _: &AsyncApp) -> Result<Vec<u8>, String> { s.make().await }

    pub struct Place(String);
    impl Place {
        pub fn name(&self) -> String { self.0.clone() }
        pub fn write(&self, bytes: &[u8]) -> Result<(), String> {
            let go = || -> Result<(), JsValue> { let blob = web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&js_sys::Uint8Array::from(bytes)))?; let url = web_sys::Url::create_object_url_with_blob(&blob)?; let a: web_sys::HtmlAnchorElement = document().create_element("a")?.unchecked_into(); a.set_href(&url); a.set_download(&self.0); a.click();
                let free = Closure::once_into_js(move || { let _ = web_sys::Url::revoke_object_url(&url); }); window().set_timeout_with_callback_and_timeout_and_arguments_0(free.unchecked_ref(), 60000)?; Ok(()) };
            go().map_err(|_| "The browser didn't allow the download.".into())
        }
    }
    pub fn ask_place(name: String, end: &'static str, _: &mut App) -> impl Future<Output = Result<Option<Place>, String>> + use<> { async move { Ok(Some(Place(format!("{name}.{end}")))) } }
    pub fn ask_design(_: &mut App) -> impl Future<Output = Picked> + use<> {
        let (tx, rx) = oneshot::channel::<Option<web_sys::File>>(); let input: web_sys::HtmlInputElement = document().create_element("input").unwrap().unchecked_into(); input.set_type("file"); input.set_accept(&format!(".{EXT}"));
        let (tx, i) = (Rc::new(Cell::new(Some(tx))), input.clone()); let picked = Closure::<dyn FnMut()>::new(move || if let Some(tx) = tx.take() { let _ = tx.send(i.files().and_then(|f| f.get(0))); });
        let _ = input.add_event_listener_with_callback("change", picked.as_ref().unchecked_ref()); let _ = input.add_event_listener_with_callback("cancel", picked.as_ref().unchecked_ref()); input.click();
        async move { let _keep = picked; let Ok(Some(f)) = rx.await else { return Ok(None) }; let b = bytes(Ok(f.array_buffer().unchecked_into())).await.ok_or("Couldn't read the file.")?; Ok(Some((f.name(), Project::parse(&b)))) }
    }
    pub fn stored() -> Option<Vec<u8>> { window().local_storage().ok()??.get_item("settings").ok()?.map(String::into_bytes) }
    pub fn store(b: &[u8]) { if let Ok(Some(s)) = window().local_storage() { let _ = s.set_item("settings", &String::from_utf8_lossy(b)); } }
}
