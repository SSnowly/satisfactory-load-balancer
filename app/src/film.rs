use crate::render::{Film, Orbit, Work};
use crate::scene::{Scene, Show};
use glam::Vec2;
use futures::{StreamExt, channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded}};
use std::sync::Arc;

const DARK: u32 = 0x17191d;
const TURN: (usize, u16, u32, u32) = (100, 5, 640, 480);

fn ask(jobs: &UnboundedSender<Work>, scene: &Arc<Scene>, show: Show, back: u32, (w, h): (u32, u32), shots: Vec<(crate::render::Camera, f32)>) -> Result<UnboundedReceiver<Result<Vec<u8>, String>>, String> {
    let (out, rx) = unbounded(); jobs.unbounded_send(Work::Film(Film { scene: scene.clone(), w, h, show, back, shots, out })).map_err(|_| "The 3D view stopped.".to_string())?; Ok(rx)
}
async fn next(rx: &mut UnboundedReceiver<Result<Vec<u8>, String>>) -> Result<Vec<u8>, String> { rx.next().await.ok_or("The 3D view stopped.")? }
pub async fn picture(jobs: &UnboundedSender<Work>, scene: &Arc<Scene>, show: Show, view: &Orbit, clock: f32) -> Result<Vec<u8>, String> {
    let (w, h) = (2560u32, 1920u32); let o = Orbit::fit(scene, w as f32 / h as f32, view.yaw, view.pitch, Vec2::splat(-0.94), Vec2::splat(0.94)); let mut b = next(&mut ask(jobs, scene, still(show), 0, (w, h), vec![(o.camera(), clock)])?).await?; clean(&mut b);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0); for (i, p) in b.chunks_exact(4).enumerate() { if p[3] > 0 { let (x, y) = (i as u32 % w, i as u32 / w); x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y); } }
    if x1 < x0 { return Err("There is nothing to take a picture of.".into()); } let m = 24; (x0, y0, x1, y1) = (x0.saturating_sub(m), y0.saturating_sub(m), (x1 + m).min(w - 1), (y1 + m).min(h - 1));
    let mut out = std::io::Cursor::new(vec![]); let i = image::RgbaImage::from_raw(w, h, b).unwrap(); image::imageops::crop_imm(&i, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image().write_to(&mut out, image::ImageFormat::Png).map_err(|e| format!("Couldn't make the picture: {e}"))?; Ok(out.into_inner())
}
fn still(s: Show) -> Show { Show { now: 1e4, since: 0.0, pick: [0.0; 3], ..s } }
fn clean(b: &mut [u8]) {
    let lin = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }; let back = |v: f32| ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0 + 0.5) as u8;
    for p in b.chunks_exact_mut(4) { p.swap(0, 2); if p[3] > 0 && p[3] < 255 { let a = p[3] as f32 / 255.0; for v in &mut p[..3] { *v = back((lin(*v) / a).min(1.0)); } } }
}
pub async fn turning(jobs: &UnboundedSender<Work>, scene: &Arc<Scene>, show: Show, view: &Orbit, threads: usize) -> Result<Vec<u8>, String> {
    let (n, wait, w, h) = TURN; let every = n as f32 * wait as f32 / 100.0; let aspect = w as f32 / h as f32; let pitch = view.pitch.clamp(0.25, 1.1); let yaw = |i: usize| view.yaw + i as f32 / n as f32 * std::f32::consts::TAU;
    let o = Orbit::around(scene, aspect, pitch, 0.96);
    let shots = (0..n).map(|i| (Orbit { yaw: yaw(i), ..o }.camera(), i as f32 / n as f32 * every)).collect(); let mut rx = ask(jobs, scene, Show { every, ..still(show) }, DARK, (w, h), shots)?;
    let mut frames = vec![]; for _ in 0..n { let mut b = next(&mut rx).await?; for p in b.chunks_exact_mut(4) { p.swap(0, 2); p[3] = 255; } frames.push(b); }
    let some: Vec<u8> = frames.iter().step_by(n / 8).flat_map(|f| f.chunks_exact(4).step_by(3).flatten().copied()).collect(); let q = color_quant::NeuQuant::new(6, 256, &some); let map = q.color_map_rgb();
    let table: Vec<u8> = (0..1u32 << 15).map(|c| { let v = |s: u32| { let v = (c >> s & 31) as u8; v << 3 | v >> 2 }; q.index_of(&[v(10), v(5), v(0), 255]) as u8 }).collect(); let look = |p: &[u8]| table[(p[0] as usize >> 3) << 10 | (p[1] as usize >> 3) << 5 | p[2] as usize >> 3];
    let pack = |c: &&[Vec<u8>]| c.iter().map(|f| { let mut g = gif::Frame { width: w as u16, height: h as u16, delay: wait, buffer: f.chunks_exact(4).map(look).collect::<Vec<u8>>().into(), ..Default::default() }; g.make_lzw_pre_encoded(); g }).collect::<Vec<_>>();
    let size = if cfg!(target_family = "wasm") { 3 } else { frames.len().div_ceil(threads.max(1)) }; let parts: Vec<&[Vec<u8>]> = frames.chunks(size).collect(); let mut done: Vec<gif::Frame> = vec![]; for p in parts.chunks(threads.max(1)) { done.extend(crate::link::each(p, pack).into_iter().flatten()); if cfg!(target_family = "wasm") { crate::link::pause(std::time::Duration::ZERO).await; } }
    let no = |e: &dyn std::fmt::Display| format!("Couldn't make the GIF: {e}"); let mut out = vec![]; let mut e = gif::Encoder::new(&mut out, w as u16, h as u16, &map).map_err(|e| no(&e))?; e.set_repeat(gif::Repeat::Infinite).map_err(|e| no(&e))?; for g in &done { e.write_lzw_pre_encoded_frame(g).map_err(|e| no(&e))?; } drop(e); Ok(out)
}
