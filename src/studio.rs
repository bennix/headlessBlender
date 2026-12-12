// Optional CPU product-shot renderer. Distances and the infinite floor use scene units.
use crate::{
    Scene,
    render::{Frame, face_normal},
};
use glam::Vec3 as V;
use std::collections::BTreeMap;
#[derive(Clone, Copy, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Finish {
    pub(crate) color: [f32; 3],
    #[serde(default)]
    pub(crate) metal: f32,
    #[serde(default)]
    pub(crate) gloss: f32,
    #[serde(default)]
    pub(crate) smooth: bool,
    #[serde(default)]
    pub(crate) emission: f32,
    /// Fraction of light transmitted through thin tinted surfaces.
    #[serde(default)]
    pub(crate) transmission: f32,
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Studio {
    /// Surface overrides keyed by object name, in linear RGB.
    materials: BTreeMap<String, Finish>,
    /// Height of the matte studio floor. Omit to disable.
    floor: Option<f32>,
    #[serde(default)]
    occlusion_samples: u32,
}
struct Tri {
    p: V,
    u: V,
    v: V,
    n: [V; 3],
    mat: usize,
}
struct Node {
    lo: V,
    hi: V,
    left: usize,
    right: usize,
    start: usize,
    end: usize,
    axis: usize,
}
#[derive(Default)]
struct Trace {
    tris: Vec<Tri>,
    nodes: Vec<Node>,
    mats: Vec<Finish>,
}
struct Hit {
    t: f32,
    i: usize,
    u: f32,
    v: f32,
}
struct Ray {
    o: V,
    d: V,
    inv: V,
}
impl Ray {
    fn new(o: V, d: V) -> Self {
        Self {
            o,
            d,
            inv: d.recip(),
        }
    }
}
impl Trace {
    fn build(&mut self, start: usize, end: usize) -> usize {
        let id = self.nodes.len();
        let slice = &mut self.tris[start..end];
        let mut lo = V::splat(f32::INFINITY);
        let mut hi = -lo;
        for t in slice.iter() {
            lo = lo.min(t.p).min(t.p + t.u).min(t.p + t.v);
            hi = hi.max(t.p).max(t.p + t.u).max(t.p + t.v);
        }
        let axis = (hi - lo).max_position();
        self.nodes.push(Node {
            lo: lo - V::splat(1e-6),
            hi: hi + V::splat(1e-6),
            left: 0,
            right: 0,
            start,
            end,
            axis,
        });
        if end - start > 6 {
            let middle = (end - start) / 2;
            let pos = |t: &Tri| 3. * t.p[axis] + t.u[axis] + t.v[axis];
            slice.select_nth_unstable_by(middle, |a, b| pos(a).total_cmp(&pos(b)));
            self.nodes[id].left = self.build(start, start + middle);
            self.nodes[id].right = self.build(start + middle, end);
        }
        id
    }
    fn visit(&self, id: usize, r: &Ray, near: f32, h: &mut Hit) {
        let b = &self.nodes[id];
        let a = (b.lo - r.o) * r.inv;
        let c = (b.hi - r.o) * r.inv;
        if a.min(c).max_element().max(near) > a.max(c).min_element().min(h.t) {
            return;
        }
        if b.left != 0 {
            let (first, last) = if r.d[b.axis] < 0. {
                (b.right, b.left)
            } else {
                (b.left, b.right)
            };
            self.visit(first, r, near, h);
            self.visit(last, r, near, h);
            return;
        }
        for i in b.start..b.end {
            let t = &self.tris[i];
            let p = r.d.cross(t.v);
            let det = t.u.dot(p);
            if det.abs() < 1e-14 {
                continue;
            }
            let s = r.o - t.p;
            let u = s.dot(p) / det;
            if !(0. ..=1.).contains(&u) {
                continue;
            }
            let q = s.cross(t.u);
            let v = r.d.dot(q) / det;
            if v < 0. || u + v > 1. {
                continue;
            }
            let d = t.v.dot(q) / det;
            if d > near && d < h.t {
                *h = Hit { t: d, i, u, v }
            }
        }
    }
    fn hit(&self, o: V, d: V, near: f32, far: f32) -> Option<Hit> {
        let mut h = Hit {
            t: far,
            i: usize::MAX,
            u: 0.,
            v: 0.,
        };
        self.visit(0, &Ray::new(o, d), near, &mut h);
        (h.i != usize::MAX).then_some(h)
    }
    fn surface(&self, h: &Hit, d: V) -> (V, Finish) {
        let t = &self.tris[h.i];
        let mut n = (t.n[0] * (1. - h.u - h.v) + t.n[1] * h.u + t.n[2] * h.v).normalize_or_zero();
        if n.dot(d) > 0. {
            n = -n
        }
        (n, self.mats[t.mat])
    }
    fn ao(&self, o: V, n: V, count: u32, range: f32, seed: u32) -> f32 {
        if count == 0 {
            return 1.;
        }
        let (a, b) = n.any_orthonormal_pair();
        let mut sum = 0.;
        let mut hash = (seed ^ (seed >> 16)).wrapping_mul(0x7feb352d);
        hash = (hash ^ (hash >> 15)).wrapping_mul(0x846ca68b);
        let phase = ((hash ^ (hash >> 16)) as f32) * 1.462918e-9;
        for i in 0..count {
            let s = (i as f32 + 0.5) / count as f32;
            let (y, x) = (phase + i as f32 * 2.3999631).sin_cos();
            let dir = (a * x + b * y) * s.sqrt() + n * (1. - s).sqrt();
            if let Some(h) = self.hit(o, dir, 0.0001, range) {
                sum += 1. - h.t / range;
            }
        }
        (1. - sum / count as f32).max(0.04)
    }
    fn shade(&self, h: &Hit, o: V, d: V, count: u32, seed: u32) -> V {
        let (n, m) = self.surface(h, d);
        let p = o + d * h.t + n * 0.00006;
        let ao = self.ao(p, n, count, 0.42, seed);
        let base = V::from_array(m.color);
        let mut diffuse = base * (lighting(n) * (1. - m.metal) * ao + m.emission);
        if m.transmission > 0. {
            let mut transmitted = V::splat(0.32);
            let mut near = 0.00012;
            for _ in 0..4 {
                let Some(next) = self.hit(o + d * h.t, d, near, 50.) else {
                    break;
                };
                let (normal, layer) = self.surface(&next, d);
                if layer.transmission == 0. {
                    transmitted =
                        V::from_array(layer.color) * (lighting(normal) * 0.54 + layer.emission);
                    break;
                }
                near = next.t + 0.0001;
                transmitted *= layer.transmission;
            }
            diffuse = diffuse.lerp(transmitted, m.transmission * (-n.dot(d)).sqrt())
        }
        if m.gloss == 0. && m.metal == 0. {
            return diffuse;
        }
        let r = d.reflect(n);
        let f0 = V::splat(0.055 * m.gloss).lerp(base, m.metal);
        let fres = f0 + (V::ONE - f0) * (1. + n.dot(d)).clamp(0., 1.).powi(5) * m.gloss;
        let env = if let Some(bounce) = self.hit(p, r, 0.0002, 30.) {
            let (nb, mb) = self.surface(&bounce, r);
            V::from_array(mb.color) * (lighting(nb) * 0.55 + mb.emission)
                + environment(r.reflect(nb), mb.gloss) * mb.metal * 0.4
        } else {
            environment(r, m.gloss)
        };
        diffuse + env * fres * ao.sqrt()
    }
}
fn lighting(n: V) -> f32 {
    0.054
        + 0.225 * (n.z + 1.)
        + 0.56 * n.dot(V::new(-0.48, -0.53, 0.70)).max(0.)
        + 0.32 * n.dot(V::new(0.75, 0.55, 0.35)).max(0.)
}
fn environment(r: V, g: f32) -> V {
    let band = |x: f32, w: f32| {
        let s = ((w - x.abs()) / (0.026 + 0.185 * (1. - g)) + 0.5).clamp(0., 1.);
        s * s * (3. - 2. * s)
    };
    let mut l = 0.026 + 0.34 * r.z.max(0.) + 0.09 * (-r.z).max(0.);
    l += band(r.z - 0.67, 0.105) * band(r.x + 0.18, 0.74) * 3.6;
    l += band(r.z - 0.22, 0.034) * band(r.y, 0.93) * 1.45;
    l += band(r.x + 0.8, 0.055) * band(r.z - 0.24, 0.52) * 2.1;
    l += band(r.z - 0.97, 0.055) * 2.5;
    l += band(r.y - 0.85, 0.13) * band(r.z - 0.3, 0.37) * 4.;
    l += band(r.z + 0.36, 0.15) * 0.34 + band(r.z - 0.41, 0.084) * band(r.x - 0.34, 0.55) * 1.34;
    V::new(0.91, 0.96, 1.08) * l
}
pub struct View {
    pub width: usize,
    pub height: usize,
    pub samples: usize,
    pub position: [f64; 3],
    pub axes: [[f64; 3]; 3],
    pub scale: [f64; 2],
    pub center: [f64; 2],
    pub clip: [f64; 2],
    pub perspective: bool,
    pub background: [f32; 3],
    pub aspect: [f64; 2],
    pub transparent: bool,
}
impl Studio {
    pub fn render(&self, scene: &Scene, frame: f64, v: View) -> Result<Frame, String> {
        if self.occlusion_samples > 128 {
            return Err("maximum occlusion_samples is 128".into());
        }
        let mut trace = Trace::default();
        for (name, m) in scene {
            let mesh = m.at_frame(frame, true)?;
            let mat = trace.mats.len();
            let finish = *self
                .materials
                .get(name)
                .ok_or_else(|| format!("missing studio material for {name}"))?;
            finish.validate(name)?;
            trace.mats.push(finish);
            let vertices: Vec<_> = mesh
                .vertices
                .iter()
                .map(|p| glam::DVec3::from_array(*p).as_vec3())
                .collect();
            let mut normals = vec![V::ZERO; vertices.len()];
            let start = trace.tris.len();
            let mut ids = Vec::new();
            for face in &mesh.faces {
                let triangles = match face.as_slice() {
                    [a, b, c] => vec![[*a, *b, *c]],
                    [a, b, c, d] => vec![[*a, *b, *c], [*a, *c, *d]],
                    _ => crate::polygon::loop_triangles(
                        &mesh.vertices,
                        face,
                        glam::DVec3::from_array(face_normal(&mesh.vertices, face)),
                    ),
                };
                for tri in triangles {
                    let [p, q, r] = tri.map(|i| vertices[i]);
                    let u = q - p;
                    let w = r - p;
                    let Some(n) = u.cross(w).try_normalize() else {
                        continue;
                    };
                    if finish.smooth {
                        for j in 0..3 {
                            let i = tri[j];
                            let a = vertices[tri[(j + 1) % 3]] - vertices[i];
                            let b = vertices[tri[(j + 2) % 3]] - vertices[i];
                            normals[i] += n * a.angle_between(b);
                        }
                        ids.push(tri);
                    }
                    trace.tris.push(Tri {
                        p,
                        u,
                        v: w,
                        n: [n; 3],
                        mat,
                    })
                }
            }
            for (t, tri) in trace.tris[start..].iter_mut().zip(ids) {
                t.n = tri.map(|i| normals[i].try_normalize().unwrap_or(t.n[0]));
            }
        }
        if trace.tris.is_empty() {
            return Err("studio requires mesh faces".into());
        }
        trace.build(0, trace.tris.len());
        let [right, up, back] = v.axes.map(|a| glam::DVec3::from_array(a).as_vec3());
        let pos = glam::DVec3::from_array(v.position).as_vec3();
        let mut pixels = vec![[0.; 3]; v.width * v.height];
        let mut alpha = vec![1.; pixels.len()];
        let count = self.occlusion_samples;
        let chunk = pixels
            .len()
            .div_ceil(std::thread::available_parallelism().map_or(1, usize::from));
        let trace = &trace;
        std::thread::scope(|scope| {
            for (j, (px, alphas)) in pixels
                .chunks_mut(chunk)
                .zip(alpha.chunks_mut(chunk))
                .enumerate()
            {
                scope.spawn(move || {
                    for (k, pixel) in px.iter_mut().enumerate() {
                        let i = j * chunk + k;
                        let x = ((i % v.width) as f64 + 0.5 - v.center[0]) / v.scale[0];
                        let y = (v.center[1] - (i / v.width) as f64 - 0.5) / v.scale[1];
                        let offset = right * x as f32 + up * y as f32;
                        let (origin, dir) = if v.perspective {
                            (pos, (offset - back).normalize())
                        } else {
                            (pos + offset, -back)
                        };
                        let cos = -dir.dot(back);
                        let [near, far] = v.clip.map(|z| z as f32 / cos);
                        let floor = self
                            .floor
                            .map(|z| (z - origin.z) / dir.z)
                            .filter(|&t| t > near && t < far);
                        let c =
                            if let Some(hit) = trace.hit(origin, dir, near, floor.unwrap_or(far)) {
                                trace.shade(&hit, origin, dir, count, i as u32)
                            } else if let Some(t) = floor {
                                alphas[k] = 2.;
                                let p = origin + t * dir;
                                let b = &trace.nodes[0];
                                let delta = p - p.clamp(b.lo, b.hi);
                                let shade = if delta.length_squared() > 3.24 {
                                    1.
                                } else {
                                    trace.ao(p, V::Z, count, 1.8, i as u32).powf(1.65)
                                };
                                let radius = (p - (b.lo + b.hi) * 0.5).length_squared();
                                V::from_array(v.background)
                                    * shade
                                    * (0.24 + 0.84 / (1. + 0.055 * radius))
                            } else if v.transparent {
                                alphas[k] = 0.;
                                V::ZERO
                            } else {
                                V::from_array(v.background)
                                    * if self.floor.is_some() { 0.24 } else { 1. }
                            };
                        *pixel = c.to_array();
                    }
                });
            }
        });
        // Filter only floor samples, without blurring object silhouettes.
        if self.floor.is_some() {
            let radius = (v.width / 360).clamp(2, 12);
            for stride in [1, v.width] {
                let prev = pixels.clone();
                for (i, c) in pixels.iter_mut().enumerate() {
                    if alpha[i] != 2. {
                        continue;
                    }
                    let col = if stride == 1 {
                        i % v.width
                    } else {
                        i / v.width
                    };
                    let limit = if stride == 1 { v.width } else { v.height };
                    let mut sum = V::ZERO;
                    let mut weight = 0.;
                    for j in col.saturating_sub(radius)..=(col + radius).min(limit - 1) {
                        let k = i + j * stride - col * stride;
                        if alpha[k] != 2. {
                            continue;
                        }
                        let w = (1 + radius - j.abs_diff(col)) as f32;
                        sum += V::from_array(prev[k]) * w;
                        weight += w;
                    }
                    *c = (sum / weight).to_array();
                }
            }
            for a in &mut alpha {
                *a = f32::min(*a, 1.)
            }
        }
        Ok(Frame {
            width: v.width,
            height: v.height,
            pixel_aspect: v.aspect,
            pixels,
            alpha: v.transparent.then_some(alpha),
            color_space: "scene_linear",
        }
        .resolve(v.samples))
    }
}

impl Finish {
    pub(crate) fn validate(self, name: &str) -> Result<(), String> {
        if !(0. ..=1.).contains(&self.gloss)
            || !(0. ..=1.).contains(&self.metal)
            || self.color.iter().any(|&x| x < 0.)
            || self.emission < 0.
            || !(0. ..=1.).contains(&self.transmission)
        {
            return Err(format!("invalid studio finish for {name}"));
        }
        Ok(())
    }
}
