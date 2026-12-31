//! Fur preview: short bent hairs growing out of the panels that are cut from fur fabric.

use crate::field::par_map;
use crate::garment::Garment;
use crate::geom::*;
use crate::render::Strand;

fn hash(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}

/// Hairs of one fabric on a patch of faces, `dense` per cm².
fn grow(faces: &[[u32; 4]], pos: &[V3], nrm: &[V3], flow: &(impl Fn(usize) -> V3 + Sync), color: [f32; 3], pile: f32, dense: f32, seed: u32) -> Vec<Strand> {
    par_map(faces.len(), 64, |fi| {
        let q = faces[fi].map(|i| i as usize);
        let (v, nr, fl) = (q.map(|i| pos[i]), q.map(|i| nrm[i]), q.map(flow));
        let a = (v[2] - v[0]).cross(v[3] - v[1]).len() * 0.5;
        let seed = seed << 22 ^ (fi as u32) << 6;
        let want = a * dense;
        let n = want as usize + usize::from(hash(seed ^ 0x5bd1) < want.fract());
        (0..n.min(60))
            .map(|k| {
                let h = |j: u32| hash(seed.wrapping_add(k as u32 * 7 + j).wrapping_mul(0x9e37_79b1));
                let (s, t) = (h(0), h(1));
                let mix = |c: &[V3; 4]| c[0].lerp(c[1], s).lerp(c[3].lerp(c[2], s), t);
                let (o, n) = (mix(&v), mix(&nr).norm());
                let mut f = mix(&fl);
                f = (f - n * f.dot(n)).norm();
                let side = n.cross(f) * ((h(2) - 0.5) * 0.7);
                let len = pile * (0.75 + 0.45 * h(3));
                let mid = o + (n * 0.62 + f * 0.62 + side * 0.6).norm() * (len * 0.45);
                // the pile lies down: the tips are not much further out than the middle
                let tip = mid + (n * 0.20 + f + side).norm() * (len * 0.55);
                let l = 0.86 + 0.30 * h(4);
                Strand { p: [o, mid, tip], n, root: color.map(|c| c * 0.85), tip: color.map(|c| (c * l + 0.03).min(1.0)) }
            })
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect()
}

/// Hairs for a garment. `view` is its mesh from `Garment::view_mesh` (panels one after another);
/// `most` limits how many hairs there are in total.
pub fn strands(g: &Garment, view: &Mesh, most: usize) -> Vec<Strand> {
    let furry = |pi: usize| g.fabrics[g.panels[pi].fabric].pile > 0.05 && !g.panels[pi].flow.is_empty();
    let area: f32 = (0..g.panels.len()).filter(|&i| furry(i)).map(|i| g.panels[i].area()).sum();
    let dense = (most as f32 / area.max(1.0)).min(8.0);
    let mut out = Vec::new();
    let mut base = 0;
    for (pi, p) in g.panels.iter().enumerate() {
        let here = base..base + p.p.len();
        base = here.end;
        if furry(pi) {
            let f = &g.fabrics[p.fabric];
            // none grows under what is sewn on top
            let mut under: Vec<u32> = g.marks.iter().filter(|m| m.panel == pi).flat_map(|m| &m.under).copied().collect();
            under.sort_unstable();
            let faces: Vec<[u32; 4]> = p.faces.iter().enumerate().filter(|q| under.binary_search(&(q.0 as u32)).is_err()).map(|q| *q.1).collect();
            out.extend(grow(&faces, &view.pos[here.clone()], &view.nrm[here], &|i| p.flow[i], f.color, f.pile, dense, pi as u32));
        }
    }
    out
}
