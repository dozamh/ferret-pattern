//! Fur preview: strands along the grain, lit by ambient light only. There is no lamp: depth comes
//! from the pile itself (dark roots, light tips), from tufts of slightly different tone, and from
//! the folds of the model, which let in less light.

use super::*;
use crate::mesh::{add, cross, dot, len, norm, scale, sub, V3};

/// What the strands need to know about the model as a whole.
pub(super) struct Fur {
    /// strands per cm² at 100% density
    per_area: f64,
    /// strand width, px
    width: f32,
    basis: crate::view3d::Basis,
    /// light reaching each vertex, 0..1
    light: Arc<Vec<f32>>,
}

/// Cheap repeatable random numbers, 0..1.
fn rnd(a: u64, b: u64, c: u64) -> f64 {
    let mut x = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ c.wrapping_mul(0x1656_67B1_9E37_79F9);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// Smooth noise in space, -1..1: strands close together get nearly the same value.
fn noise(p: V3, seed: u64) -> f64 {
    let c = p.map(f64::floor);
    let f = [0, 1, 2].map(|k| {
        let t = p[k] - c[k];
        t * t * (3.0 - 2.0 * t)
    });
    let mut s = 0.0;
    for i in 0..8u64 {
        let o = [i & 1, i >> 1 & 1, i >> 2 & 1];
        let w: f64 = (0..3).map(|k| if o[k] == 1 { f[k] } else { 1.0 - f[k] }).product();
        let h = [0, 1, 2].map(|k| (c[k] as i64 + o[k] as i64) as u64);
        s += w * rnd(h[0], h[1], h[2] ^ seed << 40);
    }
    s * 2.0 - 1.0
}

/// How much of the sky each vertex sees, 0..1.
fn open_sky(s: &Surf) -> Vec<f32> {
    let m = &s.mesh;
    let n = m.pos.len();
    let mut nor = vec![[0.0; 3]; n];
    let mut near: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (t, tv) in m.tris.iter().enumerate() {
        for k in 0..3 {
            nor[tv[k]] = add(nor[tv[k]], scale(m.tri_normal[t], m.tri_area[t]));
            near[tv[k]].push(tv[(k + 1) % 3]);
        }
    }
    let rays = (600_000 / n.max(1)).clamp(8, 40);
    let reach = s.diag * 0.3;
    let one = |v: usize| -> f32 {
        if len(nor[v]) < 1e-12 {
            return 1.0;
        }
        let z = norm(nor[v]);
        let x = norm(cross(z, if z[0].abs() < 0.7 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let y = cross(z, x);
        let o = add(m.pos[v], scale(z, s.diag * 1e-3));
        let turn = rnd(v as u64, 5, 9) * std::f64::consts::TAU;
        let dark: f64 = (0..rays)
            .map(|i| {
                // even spread over the half sphere, more towards the normal
                let r2 = (i as f64 + 0.5) / rays as f64;
                let a = i as f64 * 2.399_963 + turn;
                let r = r2.sqrt();
                let d = add(scale(z, (1.0 - r2).sqrt()), add(scale(x, r * a.cos()), scale(y, r * a.sin())));
                s.ray(o, d).map(|h| (1.0 - h.0 / reach).max(0.0)).unwrap_or(0.0)
            })
            .sum();
        (1.0 - dark / rays as f64) as f32
    };
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).clamp(1, 8);
    let mut out = vec![1.0f32; n];
    let part = n.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (i, o) in out.chunks_mut(part).enumerate() {
            let one = &one;
            sc.spawn(move || o.iter_mut().enumerate().for_each(|(k, x)| *x = one(i * part + k)));
        }
    });
    // even out the grain of the few rays
    for _ in 0..2 {
        out = (0..n)
            .map(|v| {
                let l = &near[v];
                if l.is_empty() { out[v] } else { 0.4 * out[v] + 0.6 * l.iter().map(|&u| out[u]).sum::<f32>() / l.len() as f32 }
            })
            .collect();
    }
    out
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

impl App {
    /// Ambient light at the vertices of the cut model. Worked out once per model; a new cut only
    /// looks its new points up.
    fn fur_light(&self) -> Arc<Vec<f32>> {
        let mut c = self.fur_cache.borrow_mut();
        if !c.0.as_ref().is_some_and(|x| Arc::ptr_eq(&x.0, &self.surf.mesh)) {
            c.0 = Some((self.surf.mesh.clone(), Arc::new(open_sky(&self.surf))));
            c.1 = None;
        }
        if !c.1.as_ref().is_some_and(|x| Arc::ptr_eq(&x.0, &self.mesh)) {
            let base = c.0.as_ref().unwrap().1.clone();
            let l = if Arc::ptr_eq(&self.mesh, &self.surf.mesh) {
                base
            } else {
                let at = |p: &V3| {
                    let q = self.surf.closest(*p);
                    let tv = self.surf.mesh.tris[q.tri];
                    (0..3).map(|k| base[tv[k]] * q.bary[k] as f32).sum::<f32>()
                };
                Arc::new(self.mesh.pos.iter().map(at).collect())
            };
            c.1 = Some((self.mesh.clone(), l));
        }
        c.1.as_ref().unwrap().1.clone()
    }

    fn fur_fabric(&self, t: usize) -> Option<&Fabric> {
        let k = self.tri_island.get(t).and_then(|x| self.islands.get(x.0)).map(|i| i.fabric).unwrap_or(0);
        self.fabrics.get(k.min(self.fabrics.len().saturating_sub(1)))
    }

    /// Ready to draw strands; None when no fabric has a pile.
    pub(super) fn fur(&self, rect: Rect) -> Option<Fur> {
        let m = &self.mesh;
        if !self.show_fur || m.tris.is_empty() {
            return None;
        }
        let furry: f64 = (0..m.tris.len()).filter(|&t| self.fur_fabric(t).is_some_and(|f| f.pile.length > 0.0)).map(|t| m.tri_area[t]).sum();
        if furry <= 0.0 {
            return None;
        }
        let per_area = FUR_BUDGET / furry;
        let gap = (1.0 / per_area).sqrt() / self.px(rect).max(1e-9);
        Some(Fur { per_area, width: (gap as f32 * 0.45).clamp(1.1, 4.0), basis: self.cam.basis(), light: self.fur_light() })
    }

    /// Brightness of the fabric under the strands, at the corners of a triangle.
    pub(super) fn fur_ground(&self, f: &Fur, t: usize) -> [f32; 3] {
        let k = if self.fur_fabric(t).is_some_and(|x| x.pile.length > 0.0) { 0.5 } else { 0.95 };
        self.mesh.tris[t].map(|v| k * (0.25 + 0.75 * f.light.get(v).copied().unwrap_or(1.0)))
    }

    /// Strands of one triangle, over what is already in `out`. `tint` colours a brightness the way
    /// the piece is coloured (fabric, stretch, picked…).
    pub(super) fn fur_strands(&self, f: &Fur, out: &mut egui::Mesh, rect: Rect, t: usize, cn: &[[f32; 3]; 3], tint: &dyn Fn(f32) -> Color32) {
        let m = &self.mesh;
        let Some(pile) = self.fur_fabric(t).map(|f| f.pile).filter(|p| p.length > 0.0) else { return };
        let want = m.tri_area[t] * f.per_area * pile.density / 100.0;
        let count = want.floor() as u64 + (rnd(t as u64, 0, 7) < want.fract()) as u64;
        if count == 0 {
            return;
        }
        let tv = m.tris[t];
        let p = tv.map(|v| m.pos[v]);
        let l = tv.map(|v| f.light.get(v).copied().unwrap_or(1.0));
        let g = self.grain_dir(t).unwrap_or([0.0; 3]);
        // fur is never perfectly combed
        let s = 0.15 + 0.85 * pile.structure / 100.0;
        // tufts are about as wide as half the pile is long
        let tuft = 1.0 / (pile.length * 0.55).max(self.surf.diag * 0.008);
        for k in 0..count {
            let r = |c: u64| rnd(t as u64, k, c);
            let (mut u, mut v) = (r(1), r(2));
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            let root = add(p[0], add(scale(sub(p[1], p[0]), u), scale(sub(p[2], p[0]), v)));
            let light = l[0] * (1.0 - u - v) as f32 + l[1] * u as f32 + l[2] * v as f32;
            // the surface is seen as round, not as flat faces
            let n = norm([0, 1, 2].map(|x| cn[0][x] as f64 * (1.0 - u - v) + cn[1][x] as f64 * u + cn[2][x] as f64 * v));
            let q = scale(root, tuft);
            let lean3 = [noise(q, 1), noise(q, 2), noise(q, 3)];
            let jit = [r(4) - 0.5, r(5) - 0.5, r(6) - 0.5];
            let wob = add(scale(jit, 0.5 * s), scale(lean3, 0.9 * s));
            let lean = |deg: f64| {
                let b = deg.to_radians();
                norm(add(add(scale(n, b.cos()), scale(g, b.sin())), wob))
            };
            let length = pile.length * (0.8 + 0.4 * r(3));
            let (d1, d2) = (lean(pile.bend * 0.5), lean(pile.bend));
            let mid = add(root, scale(d1, length * 0.5));
            let tip = add(mid, scale(d2, length * 0.5));
            let at = |x: V3| self.cam.project(&f.basis, rect, x).map(|s| s.0);
            let (Some(a), Some(b), Some(c)) = (at(root), at(mid), at(tip)) else { continue };
            // seen from above one looks down between the strands; seen from the side, at the tips
            let side = 1.0 - dot(d2, f.basis.f).abs() as f32;
            let tone = 1.0 + 0.3 * noise(scale(q, 0.8), 4) as f32 + 0.34 * (r(8) as f32 - 0.5);
            let k = (0.25 + 0.75 * light) * tone;
            let cols = [tint(0.34 * k), tint((0.6 + 0.12 * side) * k), mix(tint((0.92 + 0.2 * side) * k), Color32::WHITE, 0.05 + 0.08 * side * light)];
            let w = f.width;
            let widths = [w, w * 0.9, w * 0.35];
            let d = c - a;
            if d.length() < 0.01 {
                continue;
            }
            let across = Vec2::new(-d.y, d.x).normalized() * 0.5;
            let i = out.vertices.len() as u32;
            for ((q, col), w) in [a, b, c].into_iter().zip(cols).zip(widths) {
                out.colored_vertex(q + across * w, col);
                out.colored_vertex(q - across * w, col);
            }
            for j in [0, 2] {
                out.add_triangle(i + j, i + j + 1, i + j + 2);
                out.add_triangle(i + j + 1, i + j + 3, i + j + 2);
            }
        }
    }
}
