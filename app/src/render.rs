use crate::models::{self, Models, TEX, Vertex};
use crate::scene::{Inst, Scene, Show};
use glam::{Mat4, Vec3};
use crate::link;
use futures::{StreamExt, channel::{oneshot, mpsc::{UnboundedReceiver, UnboundedSender, unbounded}}};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;
use web_time::Instant;

pub const BACK: u32 = 0x17191d;
const SHADOW: u32 = 4096;
const WEB: bool = cfg!(target_family = "wasm");
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const FOV: f32 = 38.0;
const NEAR: f32 = 220.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera { pub eye: Vec3, pub target: Vec3 }
impl Camera {
    pub fn matrix(&self, aspect: f32) -> Mat4 { let far = (self.eye - self.target).length() * 4.0 + 20000.0; Mat4::perspective_lh(FOV.to_radians(), aspect, 30.0, far) * Mat4::look_at_lh(self.eye, self.target, Vec3::Z) }
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals { view: [f32; 16], sun: [f32; 16], eye: [f32; 4], sun_dir: [f32; 4], back: [f32; 4], hover: u32, texel: f32, reach: f32, clock: f32, show: [f32; 4], pick: [f32; 4] }
struct Target { w: u32, h: u32, color: wgpu::TextureView, depth: wgpu::TextureView, out: wgpu::Texture, out_view: wgpu::TextureView, read: wgpu::Buffer, row: u32 }

pub struct Renderer {
    front: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>, format: wgpu::TextureFormat,
    device: wgpu::Device, queue: wgpu::Queue, pub name: String, main: wgpu::RenderPipeline, shade: wgpu::RenderPipeline, globals: wgpu::Buffer, group: wgpu::BindGroup, shadow_group: wgpu::BindGroup, shadow: wgpu::TextureView,
    verts: wgpu::Buffer, index: wgpu::Buffer, models: Models, insts: Option<wgpu::Buffer>, draws: Vec<(Range<u32>, Range<u32>)>, items: Option<(wgpu::Buffer, u64)>, target: Option<Target>, center: Vec3, radius: f32, until: f32, shaded: Option<(Option<usize>, bool)>,
}
fn buffer(d: &wgpu::Device, q: &wgpu::Queue, usage: wgpu::BufferUsages, data: &[u8]) -> wgpu::Buffer { let b = d.create_buffer(&wgpu::BufferDescriptor { label: None, size: (data.len() as u64).max(64).next_multiple_of(4), usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }); if !data.is_empty() { q.write_buffer(&b, 0, data); } b }

impl Renderer {
    pub async fn new() -> Result<Renderer, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle(); desc.backends = if WEB { wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL } else { wgpu::Backends::DX12 | wgpu::Backends::VULKAN };
        #[cfg(not(target_family = "wasm"))] let (instance, near) = (wgpu::Instance::new(desc), None::<wgpu::Surface>);
        #[cfg(target_family = "wasm")] let (instance, near) = { let i = wgpu::util::new_instance_with_webgpu_detection(desc).await; let s = link::backdrop().and_then(|c| i.create_surface(wgpu::SurfaceTarget::Canvas(c)).ok()); (i, s) };
        let get = |soft: bool| instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, force_fallback_adapter: soft, compatible_surface: near.as_ref(), ..Default::default() });
        let adapter = match get(false).await { Ok(a) => Ok(a), Err(_) => get(true).await }.map_err(|e| format!("No graphics device for the 3D view: {e}"))?; let info = adapter.get_info();
        let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor { required_limits: if info.backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { wgpu::Limits { max_texture_dimension_2d: 8192, ..wgpu::Limits::default() } }.using_resolution(adapter.limits()), ..Default::default() }).await.map_err(|e| format!("The graphics device refused: {e}"))?;
        #[cfg(target_family = "wasm")] device.on_uncaptured_error(Arc::new(|e| web_sys::console::error_1(&format!("3D view: {e}").into())));
        let front = near.and_then(|s| { let c = s.get_capabilities(&adapter); use wgpu::TextureFormat::*; let f = *c.formats.iter().find(|f| matches!(f, Bgra8UnormSrgb | Rgba8UnormSrgb)).or_else(|| c.formats.iter().find(|f| matches!(f, Bgra8Unorm | Rgba8Unorm)))?; let view = f.add_srgb_suffix(); Some((s, wgpu::SurfaceConfiguration { usage: wgpu::TextureUsages::RENDER_ATTACHMENT, format: f, color_space: wgpu::SurfaceColorSpace::Auto, width: 0, height: 0, present_mode: wgpu::PresentMode::Fifo, desired_maximum_frame_latency: 2, alpha_mode: wgpu::CompositeAlphaMode::Opaque, view_formats: if view == f { vec![] } else { vec![view] } })) }); if WEB && front.is_none() { return Err("The browser has no place for the 3D view.".into()); }
        let format = front.as_ref().map_or(FORMAT, |f| f.1.format.add_srgb_suffix());
        let m = models::load(); let n = m.textures.len() as u32; let mips = 9;
        let tex = device.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: TEX, height: TEX, depth_or_array_layers: n }, mip_level_count: mips, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[], texture_binding_view_dimension: None });
        let chains: Vec<Vec<Vec<u8>>> = link::each(&m.textures, |t| { let mut all = vec![t.clone()]; let mut size = TEX as usize; for _ in 1..mips { let p = all.last().unwrap(); let half = size / 2; let mut o = Vec::with_capacity(half * half * 4); for y in 0..half { for x in 0..half { for c in 0..4 { let at = |x: usize, y: usize| p[(y * size + x) * 4 + c] as u32; o.push(((at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1) + 2) / 4) as u8); } } } all.push(o); size = half; } all });
        for (layer, c) in chains.iter().enumerate() { for (level, d) in c.iter().enumerate() { let s = TEX >> level; queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: level as u32, origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: wgpu::TextureAspect::All }, d, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(s * 4), rows_per_image: Some(s) }, wgpu::Extent3d { width: s, height: s, depth_or_array_layers: 1 }); } }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()) });
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT; let frag = wgpu::ShaderStages::FRAGMENT; let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let l0 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[entry(0, both, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }), entry(1, frag, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }), entry(2, frag, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering))] });
        let l1 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[entry(0, frag, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }), entry(1, frag, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison))] });
        let globals = buffer(&device, &queue, wgpu::BufferUsages::UNIFORM, &[0; size_of::<Globals>()]);
        let samp = device.create_sampler(&wgpu::SamplerDescriptor { address_mode_u: wgpu::AddressMode::Repeat, address_mode_v: wgpu::AddressMode::Repeat, mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, mipmap_filter: wgpu::MipmapFilterMode::Linear, anisotropy_clamp: 8, ..Default::default() });
        let cmp = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, compare: Some(wgpu::CompareFunction::LessEqual), ..Default::default() });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &l0, entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })) }, wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&samp) }] });
        let depth_tex = |w, h, samples, usage| device.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: samples, dimension: wgpu::TextureDimension::D2, format: DEPTH, usage, view_formats: &[], texture_binding_view_dimension: None }).create_view(&Default::default());
        let shadow = depth_tex(SHADOW, SHADOW, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let shadow_group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &l1, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&shadow) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&cmp) }] });
        let va = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Uint32]; let ia = wgpu::vertex_attr_array![4 => Float32x3, 5 => Uint32, 6 => Float32x3, 7 => Unorm8x4, 8 => Float32x3, 9 => Unorm8x4, 10 => Float32x3, 11 => Float32, 12 => Float32, 13 => Float32, 14 => Float32, 15 => Float32];
        let pipe = |main: bool| {
            let layouts: &[Option<&wgpu::BindGroupLayout>] = if main { &[Some(&l0), Some(&l1)] } else { &[Some(&l0)] }; let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: layouts, immediate_size: 0 });
            let buffers = [Some(wgpu::VertexBufferLayout { array_stride: size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &va }), Some(wgpu::VertexBufferLayout { array_stride: size_of::<Inst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &ia })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor { label: None, layout: Some(&layout), vertex: wgpu::VertexState { module: &shader, entry_point: Some(if main { "vs" } else { "shadow" }), compilation_options: Default::default(), buffers: &buffers }, primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::LessEqual), stencil: Default::default(), bias: if main { Default::default() } else { wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 } } }), multisample: wgpu::MultisampleState { count: if main { 4 } else { 1 }, ..Default::default() },
                fragment: main.then_some(wgpu::FragmentState { module: &shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(format.into())] }), multiview_mask: None, cache: None })
        };
        let (main, shade) = (pipe(true), pipe(false)); let verts = buffer(&device, &queue, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&m.verts)); let index = buffer(&device, &queue, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&m.index));
        Ok(Renderer { front, format, name: format!("{} ({:?})", info.name, info.backend), main, shade, globals, group, shadow_group, shadow, verts, index, models: m, insts: None, draws: vec![], items: None, target: None, center: Vec3::ZERO, radius: 1000.0, until: 0.0, shaded: None, device, queue })
    }
    pub fn set_scene(&mut self, s: &Scene) {
        let (mut all, mut draws) = (vec![], vec![]); let lod = (s.parts > 40) as usize; self.center = (s.low + s.high) / 2.0; self.radius = (s.high - s.low).length() / 2.0 + 300.0;
        for (name, list) in &s.meshes { let l = &self.models.mesh[name].lods; let a = all.len() as u32; all.extend_from_slice(list); draws.push((l[lod.min(l.len() - 1)].clone(), a..all.len() as u32)); }
        let k = self.radius * 3.0 / 200.0; let mut f = crate::scene::rigid([self.center.x as f64, self.center.y as f64, 0.0], 0, 1.0, 0, 0); f.scale = k; for v in [&mut f.t0, &mut f.t1] { v[0] *= k; } f.p1[0] = f.p0[0] + f.t0[0]; let a = all.len() as u32; all.push(f); draws.push((self.models.mesh["floor"].lods[0].clone(), a..a + 1));
        self.insts = Some(buffer(&self.device, &self.queue, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&all))); self.draws = draws; self.shaded = None; self.until = s.until;
    }
    fn resize(&mut self, w: u32, h: u32) {
        if self.target.as_ref().is_some_and(|t| t.w == w && t.h == h) { return; }
        let make = |format, samples, usage| self.device.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: samples, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[], texture_binding_view_dimension: None }); let at = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let out = make(self.format, 1, at | wgpu::TextureUsages::COPY_SRC); let row = (w * 4).next_multiple_of(256);
        self.target = Some(Target { w, h, color: make(self.format, 4, at).create_view(&Default::default()), depth: make(DEPTH, 4, at).create_view(&Default::default()), out_view: out.create_view(&Default::default()), out, read: self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: row as u64 * h as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }), row });
    }
    pub async fn draw(&mut self, w: u32, h: u32, cam: &Camera, hover: u32, items: &[Inst], show: &Show, clock: f32, back: Option<u32>) -> Result<Vec<u8>, String> {
        let (w, h) = (w.clamp(16, 8192), h.clamp(16, 8192)); self.resize(w, h); let Some(insts) = &self.insts else { return Err("nothing to draw".into()) }; let t = self.target.as_ref().unwrap();
        let front = match &mut self.front { Some((s, c)) if back.is_none() => {
            if (c.width, c.height) != (w, h) { (c.width, c.height) = (w, h); s.configure(&self.device, c); }
            match s.get_current_texture() { wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t), wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(vec![]), _ => { c.width = 0; return Ok(vec![]); } }
        } _ => None };
        let onto = front.as_ref().map(|t| t.texture.create_view(&wgpu::TextureViewDescriptor { format: Some(self.format), ..Default::default() }));
        let sun_dir = Vec3::new(-0.42, 0.34, 1.0).normalize(); let r = self.radius; let sun = Mat4::orthographic_lh(-r, r, -r, r, 1.0, r * 4.0) * Mat4::look_at_lh(self.center + sun_dir * r * 2.0, self.center, Vec3::Y);
        let lin = |c: u32| { let f = |s: u32| { let v = (c >> s & 255) as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }; [f(16), f(8), f(0), 1.0] }; let bare = back.is_some(); let clear = match back { Some(0) => [0.0; 4], Some(c) => lin(c), None => lin(BACK) }; let back = lin(BACK);
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&Globals { view: cam.matrix(w as f32 / h as f32).to_cols_array(), sun: sun.to_cols_array(), eye: cam.eye.extend(1.0).into(), sun_dir: sun_dir.extend(0.0).into(), back, hover, texel: 1.0 / SHADOW as f32, reach: r, clock, show: [show.now, show.cut.map_or(1e9, |c| c as f32), show.since, show.only as u32 as f32], pick: [show.pick[0], show.pick[1], show.every, show.pick[2]] }));
        let bytes: &[u8] = bytemuck::cast_slice(items); if !items.is_empty() { if self.items.as_ref().is_none_or(|b| b.1 < bytes.len() as u64) { let n = bytes.len() as u64 * 2; self.items = Some((self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: n, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }), n)); } self.queue.write_buffer(&self.items.as_ref().unwrap().0, 0, bytes); }
        let mut e = self.device.create_command_encoder(&Default::default());
        let key = (show.cut, show.only); let pops = show.now < self.until || (show.cut.is_some() && show.now < show.since + 1.0); let shaded = self.shaded == Some(key); self.shaded = (!pops).then_some(key);
        for main in [false, true] {
            if !main && shaded { continue; }
            let color = [Some(wgpu::RenderPassColorAttachment { view: &t.color, depth_slice: None, resolve_target: Some(onto.as_ref().unwrap_or(&t.out_view)), ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: clear[0] as f64, g: clear[1] as f64, b: clear[2] as f64, a: clear[3] as f64 }), store: wgpu::StoreOp::Discard } })];
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: if main { &color } else { &[] }, depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: if main { &t.depth } else { &self.shadow }, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: if main { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store } }), stencil_ops: None }), timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
            p.set_pipeline(if main { &self.main } else { &self.shade }); p.set_bind_group(0, &self.group, &[]); if main { p.set_bind_group(1, &self.shadow_group, &[]); }
            p.set_vertex_buffer(0, self.verts.slice(..)); p.set_index_buffer(self.index.slice(..), wgpu::IndexFormat::Uint32); p.set_vertex_buffer(1, insts.slice(..)); for (i, n) in &self.draws[..self.draws.len() - bare as usize] { p.draw_indexed(i.clone(), 0, n.clone()); }
            if main && !items.is_empty() { p.set_vertex_buffer(1, self.items.as_ref().unwrap().0.slice(..)); p.draw_indexed(self.models.mesh["item"].lods.last().unwrap().clone(), 0, 0..items.len() as u32); }
        }
        if let Some(t) = front { drop(onto); self.queue.submit([e.finish()]); self.queue.present(t); return Ok(vec![]); }
        e.copy_texture_to_buffer(t.out.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &t.read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(t.row), rows_per_image: Some(h) } }, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        self.queue.submit([e.finish()]); let (tx, mut rx) = oneshot::channel(); t.read.map_async(wgpu::MapMode::Read, .., |r| { let _ = tx.send(r); });
        while WEB { self.device.poll(wgpu::PollType::Poll).map_err(|e| e.to_string())?; let soon = std::pin::pin!(link::pause(Duration::from_millis(2))); if let futures::future::Either::Left((r, _)) = futures::future::select(&mut rx, soon).await { r.map_err(|_| "The graphics device stopped.")?.map_err(|e| e.to_string())?; break; } }
        if !WEB { self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?; }
        let mut out = Vec::with_capacity((w * h * 4) as usize); { let v = t.read.get_mapped_range(..).map_err(|e| e.to_string())?; for row in v.chunks_exact(t.row as usize) { out.extend_from_slice(&row[..(w * 4) as usize]); } } t.read.unmap(); if self.format == wgpu::TextureFormat::Rgba8UnormSrgb { for p in out.chunks_exact_mut(4) { p.swap(0, 2); } } Ok(out)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit { pub target: Vec3, pub yaw: f32, pub pitch: f32, pub dist: f32 }
impl Orbit {
    pub fn around(s: &Scene, aspect: f32, pitch: f32, fill: f32) -> Orbit {
        let mid = (s.low + s.high) / 2.0; let mut rings = std::collections::BTreeMap::<i32, f32>::new();
        for i in s.meshes.iter().flat_map(|m| &m.1) { for p in [i.p0, i.p1] { let r = (p[0] - mid.x).hypot(p[1] - mid.y) + 120.0; for z in [p[2] - 100.0, p[2] + 100.0] { let e = rings.entry((z / 50.0).round() as i32).or_default(); *e = e.max(r); } } }
        let (ps, pc) = pitch.sin_cos(); let k = (FOV.to_radians() / 2.0).tan() * fill;
        let need = |z: f32| rings.iter().flat_map(|(h, r)| (0..48).map(move |a| (*h as f32 * 50.0 - z, *r, a as f32 / 48.0 * std::f32::consts::TAU))).fold(0.0f32, |m, (h, r, a)| { let (x, y) = (r * a.sin(), r * a.cos()); let near = y * pc + h * ps; m.max(x.abs() / (k * aspect) + near).max((h * pc - y * ps).abs() / k + near) });
        let (z, dist) = (0..=40).map(|i| s.low.z + (s.high.z - s.low.z) * i as f32 / 40.0).map(|z| (z, need(z))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap(); Orbit { target: Vec3::new(mid.x, mid.y, z), yaw: 0.0, pitch, dist }
    }
    pub fn camera(&self) -> Camera { let (s, c) = self.pitch.sin_cos(); Camera { eye: self.target + Vec3::new(self.yaw.sin() * c, self.yaw.cos() * c, s) * self.dist, target: self.target } }
    pub fn toward(&self, o: &Orbit, k: f32) -> Orbit { Orbit { target: self.target.lerp(o.target, k), yaw: self.yaw + (o.yaw - self.yaw) * k, pitch: self.pitch + (o.pitch - self.pitch) * k, dist: self.dist + (o.dist - self.dist) * k } }
    pub fn near(&self, o: &Orbit) -> bool { (self.target - o.target).length() < 1.0 && (self.dist - o.dist).abs() < 1.0 && (self.yaw - o.yaw).abs() + (self.pitch - o.pitch).abs() < 0.001 }
    pub fn ray(&self, x: f32, y: f32, aspect: f32) -> (Vec3, Vec3) { let c = self.camera(); let f = (c.target - c.eye).normalize(); let r = Vec3::Z.cross(f).normalize(); let u = f.cross(r); let t = (FOV.to_radians() / 2.0).tan(); (c.eye, (f + r * (x * t * aspect) + u * (y * t)).normalize()) }
    fn axes(&self) -> [Vec3; 3] { let c = self.camera(); let f = (c.target - c.eye).normalize(); let r = Vec3::Z.cross(f).normalize(); [r, f.cross(r), f] }
    pub fn hit(&self, s: &Scene, show: &Show, x: f32, y: f32, aspect: f32) -> Vec3 {
        let (eye, dir) = self.ray(x, y, aspect); let (id, far) = s.pick(eye, dir, show); if id != 0 { return eye + dir * far; }
        let edge = Vec3::new(3000.0, 3000.0, 0.0); if dir.z < -0.02 { let p = eye - dir * (eye.z / dir.z); if p.cmpge(s.low - edge - Vec3::Z).all() && p.cmple(s.high + edge).all() { return p; } } eye + dir * (self.dist / dir.dot(self.axes()[2]).max(0.2))
    }
    pub fn focus(&mut self, at: Vec3) { let (eye, f) = (self.camera().eye, self.axes()[2]); let d = (at - eye).dot(f).max(NEAR); self.target = eye + f * d; self.dist = d; }
    fn limit(&mut self, s: &Scene, most: f32) {
        let d = self.dist.clamp(NEAR * 0.5, most * 1.5); if d != self.dist { let (eye, f) = (self.camera().eye, self.axes()[2]); self.target = eye + f * d; self.dist = d; } let mid = (s.low + s.high) / 2.0; let eye = self.camera().eye; let mut to = eye; to.z = to.z.max(40.0); let off = to - mid; if off.length() > most { to = mid + off * (most / off.length()); } self.target += to - eye;
    }
    pub fn zoom(&mut self, s: &Scene, at: Vec3, k: f32, most: f32) {
        let away = (self.camera().eye - at).length().max(1.0); let k = if k < 1.0 { k.max((NEAR / away).min(1.0)) } else { k }; self.target = at + (self.target - at) * k; self.dist *= k;
        if k > 1.0 && self.dist > most * 0.5 { let mid = (s.low + s.high) / 2.0; self.target = self.target.lerp(mid, (1.0 - 1.0 / k) * 0.8); }
        self.limit(s, most); if k <= 1.0 || self.dist < most * 0.5 { return; }
        for _ in 0..4 { let [r, u, f] = self.axes(); let d = (s.low + s.high) / 2.0 - self.camera().eye; let room = 0.7 * (FOV.to_radians() / 2.0).tan() * d.dot(f).max(NEAR); let (x, y) = (d.dot(r), d.dot(u)); self.target += r * (x - x.clamp(-room, room)) + u * (y - y.clamp(-room, room)); self.limit(s, most); }
    }
    pub fn turn(&mut self, s: &Scene, dx: f32, dy: f32, most: f32) { self.yaw -= dx * 0.006; self.pitch = (self.pitch + dy * 0.006).clamp(0.03, 1.55); self.limit(s, most); }
    pub fn slide(&mut self, s: &Scene, dx: f32, dy: f32, height: f32, most: f32) { let k = 2.0 * self.dist * (FOV.to_radians() / 2.0).tan() / height.max(1.0); let [r, u, _] = self.axes(); self.target += (u * dy - r * dx) * k; self.limit(s, most); }
    pub fn walk(&mut self, s: &Scene, by: Vec3, most: f32) { let f = Vec3::new(-self.yaw.sin(), -self.yaw.cos(), 0.0); let r = Vec3::Z.cross(f); self.target += (r * by.x + f * by.y + Vec3::Z * by.z) * self.dist.max(800.0); self.limit(s, most); }
    #[cfg(not(target_family = "wasm"))]
    pub fn home(s: &Scene, aspect: f32, left: f32) -> Orbit { Orbit::fit(s, aspect, -0.15, 0.80, glam::Vec2::new(left, -0.72), glam::Vec2::new(0.90, 0.72)) }
    pub fn fit(s: &Scene, aspect: f32, yaw: f32, pitch: f32, low: glam::Vec2, high: glam::Vec2) -> Orbit {
        let mut o = Orbit { target: (s.low + s.high) / 2.0, yaw, pitch, dist: (s.high - s.low).length() * 2.0 }; let t = (FOV.to_radians() / 2.0).tan();
        for _ in 0..40 {
            let cam = o.camera(); let m = cam.matrix(aspect); let (mut a, mut b) = (glam::Vec2::MAX, glam::Vec2::MIN);
            for i in 0..8 { let p = Vec3::new(if i & 1 > 0 { s.low.x } else { s.high.x }, if i & 2 > 0 { s.low.y } else { s.high.y }, if i & 4 > 0 { s.low.z } else { s.high.z }); let c = m * p.extend(1.0); let q = glam::Vec2::new(c.x, c.y) / c.w.max(30.0); a = a.min(q); b = b.max(q); }
            let off = (a + b) / 2.0 - (low + high) / 2.0; let f = (cam.target - cam.eye).normalize(); let r = Vec3::Z.cross(f).normalize(); let u = f.cross(r);
            o.target += (r * off.x * aspect + u * off.y) * t * o.dist * 0.8; o.dist = (o.dist * ((b - a) / (high - low)).max_element().clamp(0.5, 2.0).powf(0.8)).clamp(600.0, 120000.0);
        }
        o
    }
}

pub static CARD: std::sync::OnceLock<String> = std::sync::OnceLock::new();
pub struct Job { pub scene: Arc<Scene>, pub w: u32, pub h: u32, pub cam: Camera, pub hover: u32, pub clock: f32, pub moving: bool, pub show: Show, pub gap: Duration }
pub struct Film { pub scene: Arc<Scene>, pub w: u32, pub h: u32, pub show: Show, pub back: u32, pub shots: Vec<(Camera, f32)>, pub out: UnboundedSender<Result<Vec<u8>, String>> }
pub enum Work { View(Job), Film(Film) }
pub struct Shot { pub w: u32, pub h: u32, pub cam: Camera, pub bytes: Vec<u8> }
pub fn start() -> (UnboundedSender<Work>, UnboundedReceiver<Result<Shot, String>>) {
    let (tx, mut jobs) = unbounded::<Work>(); let (out, rx) = unbounded();
    link::apart(move || async move {
        let mut r = match Renderer::new().await { Ok(r) => r, Err(e) => { let _ = out.unbounded_send(Err(e)); return; } }; let _ = CARD.set(r.name.clone()); let mut shown: Option<Arc<Scene>> = None; let mut last = Instant::now();
        while let Some(j) = jobs.next().await {
            let j = match j { Work::View(j) => j, Work::Film(f) => { r.set_scene(&f.scene); shown = None; for (cam, clock) in &f.shots { let items = f.scene.items(*clock, &f.show); let shot = r.draw(f.w, f.h, cam, 0, &items, &f.show, *clock, Some(f.back)).await; if f.out.unbounded_send(shot).is_err() { break; } } continue; } };
            link::frame(j.gap, last).await; last = Instant::now();
            if !shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, &j.scene)) { r.set_scene(&j.scene); shown = Some(j.scene.clone()); }
            let items = if j.moving { j.scene.items(j.clock, &j.show) } else { vec![] }; let shot = r.draw(j.w, j.h, &j.cam, j.hover, &items, &j.show, j.clock, None).await.map(|bytes| Shot { w: j.w, h: j.h, cam: j.cam, bytes }); if out.unbounded_send(shot).is_err() { return; }
        }
    });
    (tx, rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Spot;
    fn scene() -> Scene { let b = |id, x, y, z| Spot { id, at: Vec3::new(x, y, z), half: Vec3::new(195.0, 195.0, 100.0), step: 0 }; Scene { low: Vec3::new(-1750.0, -1400.0, 0.0), high: Vec3::new(1750.0, 1400.0, 900.0), boxes: vec![b(1, -800.0, -600.0, 100.0), b(2, 900.0, 700.0, 100.0), b(3, 0.0, 200.0, 300.0)], ..Default::default() } }
    fn on_screen(o: &Orbit, p: Vec3) -> glam::Vec2 { let c = o.camera().matrix(1.5) * p.extend(1.0); assert!(c.w > 0.0); glam::Vec2::new(c.x, c.y) / c.w }
    const ALL: Show = Show { now: 99.0, cut: None, since: 0.0, only: false, pick: [0.0; 3], every: 0.0 };
    #[test]
    fn zoom_out_and_back_in() {
        let s = scene(); let home = Orbit::home(&s, 1.5, -0.5); let most = home.dist * 2.5;
        for yaw in 0..8 { for pitch in [0.05, 0.3, 0.8, 1.54] { for (x, y) in [(0.0, 0.0), (0.7, 0.5), (-0.8, -0.6), (0.9, 0.95), (-0.9, 0.9)] {
            let mut o = Orbit { yaw: yaw as f32 * 0.8, pitch, ..home }; for _ in 0..40 { let at = o.hit(&s, &ALL, x, y, 1.5); o.zoom(&s, at, 1.3, most); } let q = on_screen(&o, (s.low + s.high) / 2.0); assert!(q.abs().max_element() < 1.0, "design lost at {q} {o:?}"); assert!(o.camera().eye.z > 39.0);
            let part = s.boxes[2].at; for _ in 0..60 { let q = on_screen(&o, part); let at = o.hit(&s, &ALL, q.x, q.y, 1.5); o.zoom(&s, at, 1.0 / 1.3, most); } assert!(o.camera().eye.distance(part) < 700.0, "stuck at {o:?}");
        } } }
    }
    #[test]
    fn spot_under_the_mouse_stays() {
        let s = scene(); let o = Orbit::home(&s, 1.5, -0.5); let most = o.dist * 2.5;
        for (x, y) in [(0.1, -0.1), (0.4, 0.2), (-0.3, -0.4)] { for k in [0.6, 1.2] { let mut z = o; let p = z.hit(&s, &ALL, x, y, 1.5); let was = on_screen(&z, p); z.zoom(&s, p, k, most); assert!((on_screen(&z, p) - was).length() < 0.01); }
            let mut m = o; let p = m.hit(&s, &ALL, x, y, 1.5); let was = on_screen(&m, p); m.focus(p); assert!((on_screen(&m, p) - was).length() < 0.001); m.slide(&s, 100.0, 60.0, 800.0, most); let to = on_screen(&m, p) - was; assert!((to - glam::Vec2::new(100.0 / 600.0, -60.0 / 400.0)).length() < 0.01, "{to}"); }
    }
    #[test]
    fn turning_keeps_the_middle() { let s = scene(); let mut o = Orbit::home(&s, 1.5, -0.5); let most = o.dist * 2.5; let p = o.hit(&s, &ALL, 0.0, 0.0, 1.5); o.focus(p); for _ in 0..50 { o.turn(&s, 13.0, -2.0, most); assert!(on_screen(&o, p).length() < 0.01); } }
    #[test]
    fn walking_goes_where_it_looks() { let s = scene(); let mut o = Orbit::home(&s, 1.5, -0.5); let was = o; o.walk(&s, Vec3::new(0.0, 0.1, 0.0), 1e5); let c = was.camera(); let f = c.target - c.eye; assert!((o.target - was.target).dot(f) > 0.0 && (o.target - was.target).z == 0.0); o = was; o.walk(&s, Vec3::X * 0.1, 1e5); assert!(on_screen(&was, o.target).x > 0.0); }
}
