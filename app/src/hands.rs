use crate::link;
use crate::scene::{Along, Pop, Scene};
use balancer_core::{Graph, layout::Design, project::Request};
use futures::{StreamExt, channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded}};
use std::sync::Arc;

#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
pub struct Ask { pub request: Request, pub graph: Arc<Graph>, pub design: Arc<Design>, pub nodes: Vec<usize>, pub by: [f64; 2], pub turn: u8, pub number: u64, pub long: bool, pub by_tier: bool }
pub struct Answer { pub number: u64, pub long: bool, pub design: Arc<Design>, pub scene: Arc<Scene>, pub why: String }
pub fn start() -> (UnboundedSender<Ask>, UnboundedReceiver<Answer>) {
    let (tx, mut asks) = unbounded::<Ask>(); let (out, rx) = unbounded();
    link::apart(move || async move {
        let mut hands = link::Hands::default();
        while let Some(mut a) = asks.next().await {
            while let Ok(b) = asks.try_recv() { a = b; }
            let (d, why) = hands.place(&a).await; let scene = Arc::new(Scene::new(&d, a.by_tier, Along::Up, Pop::Nothing));
            if out.unbounded_send(Answer { number: a.number, long: a.long, design: Arc::new(d), scene, why }).is_err() { return; }
        }
    });
    (tx, rx)
}
