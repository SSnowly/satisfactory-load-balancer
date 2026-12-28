use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::ops::Range;

pub const NONE: u32 = 255;
pub const FLOOR: u32 = 254;
const RUNS: u32 = 1 << 24;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex { pub pos: [f32; 3], pub normal: [f32; 3], pub uv: [f32; 2], pub layers: u32 }
#[derive(Clone, Default)]
pub struct Mesh { pub lods: Vec<Range<u32>> }
pub struct Models { pub verts: Vec<Vertex>, pub index: Vec<u32>, pub mesh: HashMap<String, Mesh>, pub textures: Vec<Vec<u8>> }
pub const TEX: u32 = 512;

pub fn load() -> Models {
    let d: &[u8] = include_bytes!("../../assets/models.bin"); let mut at = 4; assert_eq!(&d[..4], b"SBM1");
    let int = |n: &mut usize| { let v = i32::from_le_bytes(d[*n..*n + 4].try_into().unwrap()); *n += 4; v };
    let count = int(&mut at); let mut png = vec![];
    for _ in 0..count { let n = int(&mut at) as usize; at += n; let n = int(&mut at) as usize; png.push(&d[at..at + n]); at += n; }
    let textures = crate::link::each(&png, |b| { let i = image::load_from_memory(b).unwrap().to_rgba8(); if i.dimensions() == (TEX, TEX) { i } else { image::imageops::resize(&i, TEX, TEX, image::imageops::FilterType::Triangle) }.into_raw() });
    let mut m = Models { verts: vec![], index: vec![], mesh: HashMap::new(), textures };
    for _ in 0..int(&mut at) {
        let n = int(&mut at) as usize; let name = String::from_utf8(d[at..at + n].to_vec()).unwrap(); at += n; let mut mesh = Mesh::default();
        for _ in 0..int(&mut at) {
            let n = int(&mut at) as usize; let src: Vec<[f32; 8]> = d[at..at + n * 32].chunks_exact(32).map(|b| bytemuck::pod_read_unaligned(b)).collect(); at += n * 32; let first = m.index.len() as u32;
            for _ in 0..int(&mut at) {
                let t: Vec<u32> = (0..3).map(|_| { let v = int(&mut at); if v < 0 { NONE } else { v as u32 } }).collect(); let layers = if name == "item" { NONE | NONE << 8 | NONE << 16 } else { t[0] | t[1] << 8 | t[2] << 16 }; let mut map: HashMap<u32, u32> = HashMap::new();
                for _ in 0..int(&mut at) { let i = int(&mut at) as u32; let k = *map.entry(i).or_insert_with(|| { let v = src[i as usize]; let runs = name.starts_with("belt") && t[0] != NONE && v[6] > 0.49 && v[1].abs() < 78.0 && v[2].abs() < 1.0 && v[5] > 0.9; m.verts.push(Vertex { pos: [v[0], v[1], v[2]], normal: [v[3], v[4], v[5]], uv: [v[6], v[7]], layers: if runs { layers | RUNS } else { layers } }); m.verts.len() as u32 - 1 }); m.index.push(k); }
            }
            mesh.lods.push(first..m.index.len() as u32);
        }
        m.mesh.insert(name, mesh);
    }
    let flat = NONE | NONE << 8 | NONE << 16;
    let s = [[100.0f32, 0.0], [-20.0, 95.0], [-20.0, 38.0], [-100.0, 38.0], [-100.0, -38.0], [-20.0, -38.0], [-20.0, -95.0]]; let mut tris = vec![];
    for t in [[0, 1, 6], [2, 3, 4], [2, 4, 5]] { for i in t { tris.push(([s[i][0], s[i][1], 6.0], [0.0, 0.0, 1.0])); } }
    for i in 0..7 { let (a, b) = (s[i], s[(i + 1) % 7]); let n = [b[1] - a[1], a[0] - b[0]]; let l = -n[0].hypot(n[1]); let n = [n[0] / l, n[1] / l, 0.0]; for (p, z) in [(a, 0.0), (b, 0.0), (a, 6.0), (a, 6.0), (b, 0.0), (b, 6.0)] { tris.push(([p[0], p[1], z], n)); } }
    m.add("arrow", &tris, flat);
    let c = [[-1.0f32, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]; let f: Vec<_> = [0, 1, 2, 0, 2, 3].iter().map(|&i| ([c[i][0] * 200.0, c[i][1] * 200.0, 0.0], [0.0, 0.0, 1.0])).collect(); m.add("floor", &f, FLOOR | NONE << 8 | NONE << 16);
    m
}
impl Models {
    fn add(&mut self, name: &str, tris: &[([f32; 3], [f32; 3])], layers: u32) {
        let first = self.index.len() as u32; for (pos, normal) in tris { self.index.push(self.verts.len() as u32); self.verts.push(Vertex { pos: *pos, normal: *normal, uv: [0.0; 2], layers }); }
        self.mesh.insert(name.into(), Mesh { lods: vec![first..self.index.len() as u32] });
    }
}
