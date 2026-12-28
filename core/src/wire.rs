use crate::{Graph, layout::Design, pool::State, project::{Project, Request}};
use serde::{Deserialize, Serialize};

pub const HEADER: &str = "x-balancer";
#[derive(Serialize, Deserialize)]
pub struct About { pub threads: usize }
#[derive(Serialize, Deserialize)]
pub struct Wanted { pub request: Request, pub tries: Option<u32>, pub seed: u32, pub threads: usize, pub project: Option<Project> }
#[derive(Serialize, Deserialize)]
pub struct Stop { pub job: u64, pub left: bool }
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct News { pub job: u64, pub request: Option<Request>, pub graph: Option<Graph>, pub tried: u32, pub proven: bool, pub floors: Vec<(i32, i32, State, u32)>, pub best: Option<Design>, pub net: Option<Graph>, pub done: bool, pub error: Option<String> }
#[derive(Serialize, Deserialize)]
pub struct Drag { pub nodes: Vec<usize>, pub by: [f64; 2], pub turn: u8, pub long: bool }
#[derive(Serialize, Deserialize)]
pub struct Moved { pub design: Design, pub why: String }
