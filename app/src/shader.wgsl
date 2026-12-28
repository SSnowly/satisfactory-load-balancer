struct Globals { view: mat4x4f, sun: mat4x4f, eye: vec4f, sun_dir: vec4f, back: vec4f, hover: u32, texel: f32, reach: f32, clock: f32, show: vec4f, pick: vec4f };
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var tex: texture_2d_array<f32>;
@group(0) @binding(2) var samp: sampler;
@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_samp: sampler_comparison;

struct In {
  @location(0) pos: vec3f, @location(1) normal: vec3f, @location(2) uv: vec2f, @location(3) layers: u32,
  @location(4) p0: vec3f, @location(5) id: u32, @location(6) p1: vec3f, @location(7) tint: vec4f,
  @location(8) t0: vec3f, @location(9) paint: vec4f, @location(10) t1: vec3f, @location(11) scale: f32,
  @location(12) born: f32, @location(13) step: f32, @location(14) belt: f32, @location(15) roll: f32,
};
struct Out { @builtin(position) clip: vec4f, @location(0) world: vec3f, @location(1) normal: vec3f, @location(2) uv: vec2f, @location(3) @interpolate(flat) layers: u32, @location(4) @interpolate(flat) tint: vec4f, @location(5) @interpolate(flat) paint: vec4f, @location(6) @interpolate(flat) id: u32, @location(7) @interpolate(flat) mark: vec2f };

fn place(v: In) -> array<vec3f, 2> {
  let u = v.pos.x / 200.0; let u2 = u * u; let u3 = u2 * u;
  let c = (2.0 * u3 - 3.0 * u2 + 1.0) * v.p0 + (u3 - 2.0 * u2 + u) * v.t0 + (3.0 * u2 - 2.0 * u3) * v.p1 + (u3 - u2) * v.t1;
  let t = normalize((6.0 * u2 - 6.0 * u) * v.p0 + (3.0 * u2 - 4.0 * u + 1.0) * v.t0 + (6.0 * u - 6.0 * u2) * v.p1 + (3.0 * u2 - 2.0 * u) * v.t1);
  let side = normalize(vec3f(-t.y, t.x, 0.0)); let up = cross(t, side);
  return array<vec3f, 2>(c + (side * v.pos.y + up * v.pos.z) * v.scale, t * v.normal.x + side * v.normal.y + up * v.normal.z);
}
fn pop(t: f32) -> f32 { if (t <= 0.0) { return 0.0; } let x = min(t / 0.36, 1.0) - 1.0; return 1.0 + 2.7 * x * x * x + 1.7 * x * x; }
fn grown(v: In) -> f32 {
  if (v.step < 0.0) { return 1.0; } if (v.step > g.show.y + 0.5 || (g.show.w > 0.5 && v.step < g.show.y - 0.5)) { return 0.0; }
  var s = pop(g.show.x - v.born);
  if (abs(v.step - g.show.y) < 0.5) { s = min(s, pop(g.show.x - g.show.z - fract(dot(v.p0, vec3f(0.0131, 0.0173, 0.0111))) * 0.25 - v.belt * 0.25)); }
  return s;
}
fn stand(v: In) -> array<vec3f, 2> {
  var p = place(v); let s = grown(v); if (s == 1.0) { return p; }
  if (v.belt > 0.5) { let u = v.pos.x / 200.0; let u2 = u * u; let u3 = u2 * u; let c = (2.0 * u3 - 3.0 * u2 + 1.0) * v.p0 + (u3 - 2.0 * u2 + u) * v.t0 + (3.0 * u2 - 2.0 * u3) * v.p1 + (u3 - u2) * v.t1; p[0] = mix(c, p[0], s); }
  else { p[0] = mix(v.p0, p[0], s) + vec3f(0.0, 0.0, max(1.0 - s, 0.0) * 160.0 * step(0.001, s)); }
  return p;
}
const AWAY = vec4f(2.0, 2.0, 2.0, 1.0);
@vertex fn shadow(v: In) -> @builtin(position) vec4f { if (grown(v) <= 0.0) { return AWAY; } return g.sun * vec4f(stand(v)[0], 1.0); }
@vertex fn vs(v: In) -> Out {
  let p = stand(v); var o: Out; o.world = p[0]; o.normal = p[1]; o.clip = select(g.view * vec4f(p[0], 1.0), AWAY, grown(v) <= 0.0);
  o.uv = v.uv; o.layers = v.layers; o.tint = v.tint; o.paint = v.paint; o.id = v.id;
  if ((v.layers >> 24u) == 1u) { let r = select(v.roll, max(round(v.roll * g.pick.z), 1.0) / max(g.pick.z, 0.001), g.pick.z > 0.0 && v.roll > 0.0); o.uv.y -= fract(r * g.clock); }
  o.mark = vec2f(0.0); if (g.pick.w > 0.5 && v.belt < 0.5 && v.step >= 0.0 && v.id != 0u && distance(v.p0.xy, g.pick.xy) < 1.0) { o.mark.x = g.pick.w; }
  if (g.show.w < 0.5 && g.show.y < 1e8 && v.step >= 0.0 && v.step < g.show.y - 0.5) { o.mark.y = 1.0; }
  return o;
}
fn lin(c: vec3f) -> vec3f { return pow(c, vec3f(2.2)); }
fn sun_light(p: vec3f, n: vec3f) -> f32 {
  let q = g.sun * vec4f(p + n * 5.0, 1.0); let uv = q.xy * vec2f(0.5, -0.5) + 0.5; var s = 0.0;
  for (var x = -1; x <= 1; x++) { for (var y = -1; y <= 1; y++) { s += textureSampleCompareLevel(shadow_map, shadow_samp, uv + vec2f(f32(x), f32(y)) * g.texel, q.z); } }
  return select(s / 9.0, 1.0, any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)));
}
fn sky(d: vec3f, rough: f32) -> vec3f {
  let k = smoothstep(-0.35 - rough, 0.55 + rough, d.z); let glow = pow(max(dot(d, g.sun_dir.xyz), 0.0), mix(60.0, 3.0, rough)) * mix(1.6, 0.35, rough);
  return mix(vec3f(0.10, 0.12, 0.15), vec3f(0.62, 0.72, 0.84), k) + vec3f(1.0, 0.92, 0.8) * glow;
}
fn line(v: f32, w: f32, step: f32, width: f32) -> f32 { let d = abs(fract(v / step + 0.5) - 0.5) * step; return 1.0 - smoothstep(width, width + w * 1.5, d); }
@fragment fn fs(v: Out) -> @location(0) vec4f {
  let fine_by = fwidth(v.world.xy);
  let a = v.layers & 255u; let r = (v.layers >> 8u) & 255u; let m = (v.layers >> 16u) & 255u;
  let tc = textureSample(tex, samp, v.uv, i32(min(a, 253u))); let tr = textureSample(tex, samp, v.uv, i32(min(r, 253u))); let tm = textureSample(tex, samp, v.uv, i32(min(m, 253u)));
  var n = normalize(v.normal); let to_eye = normalize(g.eye.xyz - v.world); if (dot(n, to_eye) < -0.15) { n = -n; }
  var base = lin(v.tint.rgb) * 0.8; var metal = select(0.0, 0.75, v.tint.a < 0.9); var rough = select(0.6, 0.38, v.tint.a < 0.9); var glow = 0.0; var ao = 1.0;
  if (a == 255u && v.paint.a > 0.5 && v.id >= 100000u) {
    base = mix(vec3f(0.016, 0.017, 0.020), lin(v.tint.rgb) * 0.4, v.tint.a); metal = 0.0; rough = 0.55;
  }
  if (a < 254u) {
    base = lin(tc.rgb); metal = 0.0; rough = 0.6; if (m != 255u) { ao = tm.r; base = mix(base, base * lin(v.paint.rgb) * 1.35, tm.g); }
    if (r != 255u) { metal = tr.r; rough = clamp(tr.g, 0.12, 1.0); glow = tr.b; }
    base = mix(base, lin(v.tint.rgb) * (0.35 + dot(base, vec3f(0.6))), v.tint.a);
  }
  var fade = 0.0;
  if (a == 254u) {
    let p = v.world.xy; base = vec3f(0.0115, 0.0130, 0.0155); metal = 0.0; rough = 0.9;
    let fine = max(line(p.x, fine_by.x, 400.0, 1.0), line(p.y, fine_by.y, 400.0, 1.0)); let slab = max(line(p.x, fine_by.x, 800.0, 3.0), line(p.y, fine_by.y, 800.0, 3.0));
    base = mix(base, base * 1.3, fine * 0.7); base = mix(base, base * 0.35, slab);
    fade = smoothstep(g.reach, g.reach * 2.4, length(p));
  }
  let l = g.sun_dir.xyz; let h = normalize(l + to_eye); let nl = max(dot(n, l), 0.0); let nv = max(dot(n, to_eye), 0.001); let nh = max(dot(n, h), 0.0);
  let f0 = mix(vec3f(0.04), base, metal); let a2 = pow(rough, 4.0); let dd = nh * nh * (a2 - 1.0) + 1.0; let k = (rough + 1.0) * (rough + 1.0) / 8.0;
  let spec = a2 / (3.1416 * dd * dd) / (4.0 * (nl * (1.0 - k) + k) * (nv * (1.0 - k) + k)); let fr = f0 + (1.0 - f0) * pow(1.0 - max(dot(h, to_eye), 0.0), 5.0);
  let lit = sun_light(v.world, n) * nl; let diffuse = base * (1.0 - metal);
  var c = (diffuse / 3.1416 + fr * min(spec, 3.0)) * lit * vec3f(1.0, 0.94, 0.86) * 4.2;
  let ambient = mix(vec3f(0.24, 0.26, 0.29), vec3f(0.70, 0.78, 0.88), n.z * 0.5 + 0.5);
  let fe = f0 + (max(vec3f(1.0 - rough), f0) - f0) * pow(1.0 - nv, 5.0);
  c += (diffuse * ambient * 0.95 + fe * sky(reflect(-to_eye, n), rough) * 0.9) * mix(1.0, ao, 0.85);
  c += base * glow * 3.0;
  if (g.hover != 0u && v.id == g.hover) { c = c * 1.25 + vec3f(0.05, 0.16, 0.30) * (0.6 + pow(1.0 - nv, 2.0)); }
  if (v.mark.x > 0.5) { let to = select(vec3f(0.05, 0.16, 0.30), vec3f(0.42, 0.03, 0.02), v.mark.x > 1.5); c = c * select(1.25, 0.7, v.mark.x > 1.5) + to * (0.6 + pow(1.0 - nv, 2.0)); }
  c = clamp(c * (2.51 * c + 0.03) / (c * (2.43 * c + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
  c = mix(c, vec3f(dot(c, vec3f(0.3, 0.5, 0.2))) * 0.35 + g.back.rgb * 0.6, v.mark.y * 0.72);
  return vec4f(mix(c, g.back.rgb, fade), 1.0);
}
