//! Curves that live on the surface of a model, whatever its mesh looks like.
//!
//! * `Surf` wraps a mesh with what is needed to work on it quickly (picking, nearest point).
//! * `geodesic` joins two surface points with the straightest line that stays on the surface:
//!   a strip of triangles is found, unfolded flat, pulled tight, and re-routed around any mesh
//!   point it still bends at. It never leaves the surface, so a curve cannot break or jump to
//!   the other side of a thin body.
//! * `bezier_span` bends such a line into a smooth curve: the curve is drawn in the flat strip
//!   along the line, and every sample is walked back onto the surface.
//! * `slice` cuts all the way around the model with a plane.
//!
//! Every curve ends up as an `SPath`: points on faces, edges or mesh points, where each
//! neighbouring pair lies in one known triangle. `cut.rs` turns those into real edges.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use crate::mesh::{add, cross, dot, len, norm, scale, sub, Mesh, V3};

/// A point on a triangle of a mesh (`bary` follows the corner order of `mesh.tris[tri]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfPt {
    pub tri: usize,
    pub bary: [f64; 3],
}

/// Where a point sits on the mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Loc {
    Vert(usize),
    /// on an edge, at t from `edges[e][0]` to `edges[e][1]`
    Edge(usize, f64),
    Face(usize, [f64; 3]),
}

/// A line on the surface: consecutive points share the triangle `tris[i]`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SPath {
    pub locs: Vec<Loc>,
    pub tris: Vec<usize>,
}

/// Barycentric coordinate below which a point counts as lying on the triangle's border.
const ON_EDGE: f64 = 1e-7;

fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, scale(sub(b, a), t))
}

fn safe_div(a: f64, b: f64) -> f64 {
    let r = a / b;
    if r.is_finite() {
        r
    } else {
        0.0
    }
}

/// Barycentric coordinates made finite, non-negative and summing to 1.
fn clean_bary(b: [f64; 3]) -> [f64; 3] {
    let mut c = [0.0; 3];
    for k in 0..3 {
        c[k] = if b[k].is_finite() { b[k].max(0.0) } else { 0.0 };
    }
    let s = c[0] + c[1] + c[2];
    if s > 1e-300 {
        [c[0] / s, c[1] / s, c[2] / s]
    } else {
        [1.0 / 3.0; 3]
    }
}

fn bary_point(p: &[V3; 3], b: [f64; 3]) -> V3 {
    add(add(scale(p[0], b[0]), scale(p[1], b[1])), scale(p[2], b[2]))
}

/// Exact closest point on triangle abc to p, as barycentric coordinates (Ericson, RTCD 5.1.5).
pub fn closest_bary(p: V3, a: V3, b: V3, c: V3) -> [f64; 3] {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = safe_div(d1, d1 - d3).clamp(0.0, 1.0);
        return [1.0 - v, v, 0.0];
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = safe_div(d2, d2 - d6).clamp(0.0, 1.0);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = safe_div(d4 - d3, (d4 - d3) + (d5 - d6)).clamp(0.0, 1.0);
        return [0.0, 1.0 - w, w];
    }
    let den = va + vb + vc;
    let (v, w) = (safe_div(vb, den), safe_div(vc, den));
    clean_bary([1.0 - v - w, v, w])
}

// ------------------------------------------------------------------ the surface

/// Box tree over the triangles, for picking and nearest points.
struct Bvh {
    /// (box min, box max, first, count): count 0 = inner node, its children at first, first + 1
    nodes: Vec<(V3, V3, usize, usize)>,
    order: Vec<u32>,
}

impl Bvh {
    fn build(m: &Mesh) -> Bvh {
        let n = m.tris.len();
        let mut order: Vec<u32> = (0..n as u32).collect();
        let cen: Vec<V3> = m.tris.iter().map(|t| scale(add(add(m.pos[t[0]], m.pos[t[1]]), m.pos[t[2]]), 1.0 / 3.0)).collect();
        let bounds = |ids: &[u32]| {
            let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
            for &t in ids {
                for &v in &m.tris[t as usize] {
                    for k in 0..3 {
                        lo[k] = lo[k].min(m.pos[v][k]);
                        hi[k] = hi[k].max(m.pos[v][k]);
                    }
                }
            }
            (lo, hi)
        };
        let (lo, hi) = bounds(&order);
        let mut nodes = vec![(lo, hi, 0, n)];
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let (lo, hi, first, count) = nodes[i];
            if count <= 6 {
                continue;
            }
            let size = sub(hi, lo);
            let ax = (0..3).max_by(|&a, &b| size[a].partial_cmp(&size[b]).unwrap_or(Ordering::Equal)).unwrap_or(0);
            let half = count / 2;
            order[first..first + count].select_nth_unstable_by(half, |&a, &b| cen[a as usize][ax].partial_cmp(&cen[b as usize][ax]).unwrap_or(Ordering::Equal));
            let kid = nodes.len();
            for (f, c) in [(first, half), (first + half, count - half)] {
                let (l, h) = bounds(&order[f..f + c]);
                nodes.push((l, h, f, c));
            }
            nodes[i].2 = kid;
            nodes[i].3 = 0;
            stack.push(kid);
            stack.push(kid + 1);
        }
        Bvh { nodes, order }
    }
}

pub struct Surf {
    pub mesh: Arc<Mesh>,
    /// triangles around each point
    vt: Vec<Vec<u32>>,
    bvh: OnceLock<Bvh>,
    /// edges on an open border of the model
    pub rim: Vec<usize>,
    /// typical edge length
    pub edge: f64,
    pub diag: f64,
    /// middle of the model
    mid: V3,
}

impl Surf {
    pub fn new(mesh: Arc<Mesh>) -> Surf {
        let mut vt = vec![Vec::new(); mesh.pos.len()];
        for (t, tv) in mesh.tris.iter().enumerate() {
            for &v in tv {
                vt[v].push(t as u32);
            }
        }
        let rim = (0..mesh.edges.len()).filter(|&e| mesh.edge_tris[e].len() == 1).collect();
        let (lo, hi) = mesh.bounds();
        let edge = if mesh.tris.is_empty() { 1.0 } else { (mesh.total_area() / mesh.tris.len() as f64 * 2.3).sqrt() };
        Surf { vt, bvh: OnceLock::new(), rim, edge: edge.max(1e-9), diag: len(sub(hi, lo)).max(1e-9), mid: scale(add(lo, hi), 0.5), mesh }
    }

    fn tri(&self, t: usize) -> [V3; 3] {
        let tv = self.mesh.tris[t];
        [self.mesh.pos[tv[0]], self.mesh.pos[tv[1]], self.mesh.pos[tv[2]]]
    }

    fn bvh(&self) -> &Bvh {
        self.bvh.get_or_init(|| Bvh::build(&self.mesh))
    }

    pub fn pt(&self, s: &SurfPt) -> V3 {
        if s.tri >= self.mesh.tris.len() {
            return [0.0; 3];
        }
        bary_point(&self.tri(s.tri), clean_bary(s.bary))
    }

    pub fn pos(&self, l: &Loc) -> V3 {
        match *l {
            Loc::Vert(v) => self.mesh.pos[v],
            Loc::Edge(e, t) => lerp(self.mesh.pos[self.mesh.edges[e][0]], self.mesh.pos[self.mesh.edges[e][1]], t),
            Loc::Face(t, b) => bary_point(&self.tri(t), b),
        }
    }

    /// The point as a mesh point, a point on an edge, or a point inside a face.
    pub fn loc(&self, s: &SurfPt) -> Loc {
        let b = clean_bary(s.bary);
        let tv = self.mesh.tris[s.tri];
        let small: Vec<usize> = (0..3).filter(|&k| b[k] < ON_EDGE).collect();
        if small.len() >= 2 {
            let k = (0..3).max_by(|&x, &y| b[x].partial_cmp(&b[y]).unwrap_or(Ordering::Equal)).unwrap_or(0);
            return Loc::Vert(tv[k]);
        }
        if let Some(&k) = small.first() {
            let (k1, k2) = ((k + 1) % 3, (k + 2) % 3);
            if let Some(e) = self.mesh.edge_id(tv[k1], tv[k2]) {
                let t = safe_div(b[k2], b[k1] + b[k2]);
                return Loc::Edge(e, if self.mesh.edges[e][0] == tv[k1] { t } else { 1.0 - t });
            }
        }
        Loc::Face(s.tri, b)
    }

    /// Triangles a point belongs to.
    fn tris_at(&self, l: &Loc) -> Vec<usize> {
        match *l {
            Loc::Vert(v) => self.vt[v].iter().map(|&t| t as usize).collect(),
            Loc::Edge(e, _) => self.mesh.edge_tris[e].clone(),
            Loc::Face(t, _) => vec![t],
        }
    }

    /// The point's weights on triangle t (which must hold it).
    pub fn bary_in(&self, l: &Loc, t: usize) -> [f64; 3] {
        let tv = self.mesh.tris[t];
        let mut b = [0.0; 3];
        match *l {
            Loc::Vert(v) => {
                for k in 0..3 {
                    if tv[k] == v {
                        b[k] = 1.0;
                    }
                }
            }
            Loc::Edge(e, s) => {
                let [lo, hi] = self.mesh.edges[e];
                for k in 0..3 {
                    if tv[k] == lo {
                        b[k] = 1.0 - s;
                    } else if tv[k] == hi {
                        b[k] = s;
                    }
                }
            }
            Loc::Face(_, w) => b = w,
        }
        b
    }

    pub fn surf_pt(&self, l: &Loc) -> SurfPt {
        let t = self.tris_at(l).first().copied().unwrap_or(0);
        SurfPt { tri: t, bary: self.bary_in(l, t) }
    }

    /// First face hit by a ray, with its distance.
    pub fn ray(&self, o: V3, d: V3) -> Option<(f64, SurfPt)> {
        if self.mesh.tris.is_empty() {
            return None;
        }
        let b = self.bvh();
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let enter = |lo: &V3, hi: &V3| -> f64 {
            let (mut a, mut z) = (0.0f64, f64::INFINITY);
            for k in 0..3 {
                let (mut x, mut y) = ((lo[k] - o[k]) * inv[k], (hi[k] - o[k]) * inv[k]);
                if x.is_nan() || y.is_nan() {
                    continue;
                }
                if x > y {
                    std::mem::swap(&mut x, &mut y);
                }
                a = a.max(x);
                z = z.min(y);
            }
            if a <= z * (1.0 + 1e-12) + 1e-12 {
                a
            } else {
                f64::INFINITY
            }
        };
        let mut best: Option<(f64, SurfPt)> = None;
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let (lo, hi, first, count) = &b.nodes[i];
            let far = best.map(|b| b.0).unwrap_or(f64::INFINITY);
            let near = enter(lo, hi);
            if near >= far || near.is_infinite() {
                continue;
            }
            if *count == 0 {
                stack.push(*first);
                stack.push(*first + 1);
                continue;
            }
            for &t in &b.order[*first..*first + *count] {
                let p = self.tri(t as usize);
                let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
                let h = cross(d, e2);
                let det = dot(e1, h);
                if det.abs() < 1e-300 {
                    continue;
                }
                let s = sub(o, p[0]);
                let u = dot(s, h) / det;
                let q = cross(s, e1);
                let v = dot(d, q) / det;
                let at = dot(e2, q) / det;
                if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 || !(at > 0.0) {
                    continue;
                }
                if best.map(|b| at < b.0).unwrap_or(true) {
                    best = Some((at, SurfPt { tri: t as usize, bary: clean_bary([1.0 - u - v, u, v]) }));
                }
            }
        }
        best
    }

    /// Nearest point on the surface.
    pub fn closest(&self, p: V3) -> SurfPt {
        let mut best = (f64::INFINITY, SurfPt { tri: 0, bary: [1.0 / 3.0; 3] });
        if self.mesh.tris.is_empty() || !p.iter().all(|x| x.is_finite()) {
            return best.1;
        }
        let b = self.bvh();
        let gap = |i: usize| {
            let (lo, hi, _, _) = &b.nodes[i];
            (0..3).map(|k| (lo[k] - p[k]).max(p[k] - hi[k]).max(0.0).powi(2)).sum::<f64>()
        };
        let mut stack = vec![(gap(0), 0usize)];
        while let Some((d, i)) = stack.pop() {
            if d >= best.0 {
                continue;
            }
            let (_, _, first, count) = b.nodes[i];
            if count == 0 {
                let (a, z) = ((gap(first), first), (gap(first + 1), first + 1));
                // the nearer box is looked at first
                if a.0 < z.0 {
                    stack.push(z);
                    stack.push(a);
                } else {
                    stack.push(a);
                    stack.push(z);
                }
                continue;
            }
            for &t in &b.order[first..first + count] {
                let tp = self.tri(t as usize);
                let w = closest_bary(p, tp[0], tp[1], tp[2]);
                let q = sub(bary_point(&tp, w), p);
                let d = dot(q, q);
                if d < best.0 {
                    best = (d, SurfPt { tri: t as usize, bary: w });
                }
            }
        }
        best.1
    }

    /// The triangle on the other side of edge e, when exactly two meet there.
    fn over(&self, e: usize, t: usize) -> Option<usize> {
        let et = &self.mesh.edge_tris[e];
        if et.len() != 2 {
            return None;
        }
        Some(if et[0] == t { et[1] } else { et[0] })
    }

    fn tri_edge(&self, t: usize, k: usize) -> usize {
        let tv = self.mesh.tris[t];
        self.mesh.edge_id(tv[k], tv[(k + 1) % 3]).unwrap_or(0)
    }

    fn shared_edge(&self, a: usize, b: usize) -> Option<usize> {
        (0..3).map(|k| self.tri_edge(a, k)).find(|&e| self.mesh.edge_tris[e].contains(&b))
    }

    // -------------------------------------------------------------- straight lines

    /// Straightest line on the surface between two points. None when they are not connected.
    pub fn geodesic(&self, a: Loc, b: Loc) -> Option<SPath> {
        self.geodesic_in(a, b, &|_| true, &|_| true)
    }

    /// Same, staying on the allowed faces and crossing only the allowed edges.
    pub fn geodesic_in(&self, a: Loc, b: Loc, face_ok: &dyn Fn(usize) -> bool, edge_ok: &dyn Fn(usize) -> bool) -> Option<SPath> {
        let m = &self.mesh;
        let (sa, sb) = (self.tris_at(&a), self.tris_at(&b));
        if let Some(&t) = sa.iter().find(|t| sb.contains(t) && face_ok(**t)) {
            return Some(SPath { locs: vec![a, b], tris: vec![t] });
        }
        let (pa, pb) = (self.pos(&a), self.pos(&b));
        let cen = |t: usize| {
            let p = self.tri(t);
            scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0)
        };
        // a strip of triangles from a to b (A*)
        let mut seen: HashMap<usize, (f64, usize)> = HashMap::new();
        let mut heap = BinaryHeap::new();
        for &t in sa.iter().filter(|&&t| face_ok(t)) {
            let c = cen(t);
            let g = len(sub(c, pa));
            seen.insert(t, (g, usize::MAX));
            heap.push(Item(g + len(sub(c, pb)), g, t));
        }
        let mut goal = None;
        while let Some(Item(_, g, t)) = heap.pop() {
            if g > seen[&t].0 {
                continue;
            }
            if sb.contains(&t) {
                goal = Some(t);
                break;
            }
            let c = cen(t);
            for k in 0..3 {
                let e = self.tri_edge(t, k);
                let Some(o) = self.over(e, t).filter(|&o| edge_ok(e) && face_ok(o)) else { continue };
                let co = cen(o);
                let g2 = g + len(sub(co, c));
                if seen.get(&o).map(|s| g2 < s.0).unwrap_or(true) {
                    seen.insert(o, (g2, t));
                    heap.push(Item(g2 + len(sub(co, pb)), g2, o));
                }
            }
        }
        let mut t = goal?;
        let mut strip = vec![t];
        while seen[&t].1 != usize::MAX {
            t = seen[&t].1;
            strip.push(t);
        }
        strip.reverse();
        // pull it tight, then go around the points it bends at
        let mut best = self.tighten(&a, &b, &strip)?;
        let mut dead: HashSet<usize> = HashSet::new();
        for _ in 0..600 {
            let open: Vec<(usize, usize)> = best.bends.iter().copied().filter(|b| !dead.contains(&b.0)).collect();
            if open.is_empty() {
                break;
            }
            // all bends at once while that helps, else one by one
            let mut st = strip.clone();
            let mut limit = usize::MAX;
            let mut n = 0;
            for &(v, at) in open.iter().rev() {
                if let Some((i0, i1, fan)) = self.around(&st, v, at, face_ok, edge_ok) {
                    if i1 < limit {
                        st.splice(i0 + 1..i1, fan);
                        limit = i0;
                        n += 1;
                    }
                } else {
                    dead.insert(v);
                }
            }
            if n > 0 {
                if let Some(r) = self.tighten(&a, &b, &st).filter(|r| r.len < best.len * (1.0 - 1e-10)) {
                    best = r;
                    strip = st;
                    continue;
                }
            }
            let mut better = false;
            for &(v, at) in &open {
                if dead.contains(&v) {
                    continue;
                }
                if let Some((i0, i1, fan)) = self.around(&strip, v, at, face_ok, edge_ok).filter(|_| n > 1) {
                    let mut st = strip.clone();
                    st.splice(i0 + 1..i1, fan);
                    if let Some(r) = self.tighten(&a, &b, &st).filter(|r| r.len < best.len * (1.0 - 1e-10)) {
                        best = r;
                        strip = st;
                        better = true;
                        break;
                    }
                }
                dead.insert(v);
            }
            if better {
                dead.clear();
            }
        }
        let _ = m;
        Some(best.path)
    }

    /// The faces on the other side of point v, to replace strip[i0 + 1 .. i1]. `at` is a strip
    /// position whose face touches v.
    fn around(&self, strip: &[usize], v: usize, at: usize, face_ok: &dyn Fn(usize) -> bool, edge_ok: &dyn Fn(usize) -> bool) -> Option<(usize, usize, Vec<usize>)> {
        let has = |t: usize| self.mesh.tris[t].contains(&v);
        let at = (at.saturating_sub(1)..(at + 2).min(strip.len())).find(|&i| has(strip[i]))?;
        let (mut i0, mut i1) = (at, at);
        while i0 > 0 && has(strip[i0 - 1]) {
            i0 -= 1;
        }
        while i1 + 1 < strip.len() && has(strip[i1 + 1]) {
            i1 += 1;
        }
        if i1 == i0 {
            return None;
        }
        let exit = self.shared_edge(strip[i0], strip[i0 + 1])?;
        let spoke = |t: usize, not: usize| (0..3).map(|k| self.tri_edge(t, k)).find(|&e| e != not && self.mesh.edges[e].contains(&v));
        let mut fan = Vec::new();
        let mut t = strip[i0];
        let mut e = spoke(t, exit)?;
        for _ in 0..=self.vt[v].len() {
            let o = self.over(e, t).filter(|&o| edge_ok(e) && face_ok(o))?;
            if o == strip[i1] {
                return Some((i0, i1, fan));
            }
            fan.push(o);
            t = o;
            e = spoke(t, e)?;
        }
        None
    }

    /// Shortest line from a to b inside a strip of triangles (unfolded flat, funnel algorithm).
    fn tighten(&self, a: &Loc, b: &Loc, strip: &[usize]) -> Option<Tight> {
        type P = [f64; 2];
        let m = &self.mesh;
        let n = strip.len();
        let at2 = |c: &[P; 3], w: [f64; 3]| -> P { [c[0][0] * w[0] + c[1][0] * w[1] + c[2][0] * w[2], c[0][1] * w[0] + c[1][1] * w[1] + c[2][1] * w[2]] };
        let p = self.tri(strip[0]);
        let l = len(sub(p[1], p[0])).max(1e-300);
        let x = dot(sub(p[2], p[0]), sub(p[1], p[0])) / l;
        let y = (dot(sub(p[2], p[0]), sub(p[2], p[0])) - x * x).max(0.0).sqrt();
        let mut c: [P; 3] = [[0.0, 0.0], [l, 0.0], [x, y]];
        let a2 = at2(&c, self.bary_in(a, strip[0]));
        // portals: (left, right, left point, right point, edge)
        let mut por: Vec<(P, P, usize, usize, usize)> = vec![(a2, a2, usize::MAX, usize::MAX, usize::MAX)];
        for i in 1..n {
            let (t0, t1) = (strip[i - 1], strip[i]);
            let e = self.shared_edge(t0, t1)?;
            let [u, v] = m.edges[e];
            let (tv0, tv1) = (m.tris[t0], m.tris[t1]);
            let (mut u2, mut v2, mut o2) = ([0.0; 2], [0.0; 2], [0.0; 2]);
            for k in 0..3 {
                if tv0[k] == u {
                    u2 = c[k];
                } else if tv0[k] == v {
                    v2 = c[k];
                } else {
                    o2 = c[k];
                }
            }
            let d = [v2[0] - u2[0], v2[1] - u2[1]];
            let dl = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-300);
            let d = [d[0] / dl, d[1] / dl];
            let mut s = [-d[1], d[0]];
            if s[0] * (o2[0] - u2[0]) + s[1] * (o2[1] - u2[1]) > 0.0 {
                s = [-s[0], -s[1]];
            }
            // s x (v - u) > 0: v is on the left when walking along s
            if s[0] * d[1] - s[1] * d[0] > 0.0 {
                por.push((v2, u2, v, u, e));
            } else {
                por.push((u2, v2, u, v, e));
            }
            let w = *tv1.iter().find(|&&q| q != u && q != v)?;
            let uw = sub(m.pos[w], m.pos[u]);
            let uv = norm(sub(m.pos[v], m.pos[u]));
            let al = dot(uw, uv);
            let h = (dot(uw, uw) - al * al).max(0.0).sqrt();
            let w2 = [u2[0] + d[0] * al + s[0] * h, u2[1] + d[1] * al + s[1] * h];
            c = std::array::from_fn(|k| if tv1[k] == u { u2 } else if tv1[k] == v { v2 } else { w2 });
        }
        let b2 = at2(&c, self.bary_in(b, strip[n - 1]));
        por.push((b2, b2, usize::MAX, usize::MAX, usize::MAX));

        let crs = |o: P, p: P, q: P| (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0]);
        // corners of the tight line: (position, portal, mesh point)
        let mut cor: Vec<(P, usize, usize)> = vec![(a2, 0, usize::MAX)];
        let (mut apex, mut lf, mut rt) = (a2, a2, a2);
        let (mut li, mut ri) = (0usize, 0usize);
        let mut i = 1;
        let mut guard = 0;
        while i < por.len() {
            guard += 1;
            if guard > 40 * por.len() + 1000 {
                return None;
            }
            let (ln, rn, ..) = por[i];
            if crs(apex, rt, rn) >= 0.0 {
                if apex == rt || crs(apex, lf, rn) < 0.0 {
                    rt = rn;
                    ri = i;
                } else {
                    cor.push((lf, li, por[li].2));
                    apex = lf;
                    rt = lf;
                    ri = li;
                    i = li + 1;
                    continue;
                }
            }
            if crs(apex, lf, ln) <= 0.0 {
                if apex == lf || crs(apex, rt, ln) > 0.0 {
                    lf = ln;
                    li = i;
                } else {
                    cor.push((rt, ri, por[ri].3));
                    apex = rt;
                    lf = rt;
                    li = ri;
                    i = ri + 1;
                    continue;
                }
            }
            i += 1;
        }
        cor.push((b2, por.len() - 1, usize::MAX));
        let d2 = |a: P, b: P| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        let total = cor.windows(2).map(|w| d2(w[0].0, w[1].0)).sum();
        // where the line crosses every portal
        let mut locs = vec![*a];
        let mut tris = Vec::new();
        let mut seg = 0;
        for i in 1..=n {
            while seg + 2 < cor.len() && cor[seg + 1].1 < i {
                seg += 1;
            }
            let l = if i == n {
                *b
            } else {
                let (p, q) = (cor[seg].0, cor[seg + 1].0);
                let (l2, r2, vl, vr, e) = por[i];
                let (dl, dr) = (crs(p, q, l2), crs(p, q, r2));
                // share of the way from the left end to the right end
                let t = if cor[seg + 1].1 == i {
                    if cor[seg + 1].2 == vl { 0.0 } else { 1.0 }
                } else if cor[seg].2 != usize::MAX && (cor[seg].2 == vl || cor[seg].2 == vr) {
                    if cor[seg].2 == vl { 0.0 } else { 1.0 }
                } else {
                    safe_div(dl, dl - dr).clamp(0.0, 1.0)
                };
                if t < 1e-9 {
                    Loc::Vert(vl)
                } else if t > 1.0 - 1e-9 {
                    Loc::Vert(vr)
                } else {
                    Loc::Edge(e, if m.edges[e][0] == vl { t } else { 1.0 - t })
                }
            };
            if same_loc(&l, locs.last().unwrap()) {
                if i == n && locs.len() > 1 {
                    *locs.last_mut().unwrap() = l;
                }
                continue;
            }
            locs.push(l);
            tris.push(strip[i - 1]);
        }
        let bends = cor[1..cor.len() - 1].iter().filter(|c| c.2 != usize::MAX).map(|c| (c.2, c.1)).collect();
        Some(Tight { len: total, path: SPath { locs, tris }, bends })
    }

    /// Walk straight ahead on the surface from a point of triangle `tri`, for `dist`. Stops at
    /// an open border.
    pub fn trace(&self, tri: usize, bary: [f64; 3], dir: V3, dist: f64) -> SurfPt {
        let m = &self.mesh;
        let (mut t, mut l, mut d, mut left) = (tri, clean_bary(bary), dir, dist);
        let mut from: Option<usize> = None;
        for _ in 0..20_000 {
            let p = self.tri(t);
            let nn = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let a2 = len(nn);
            if !(a2 > 1e-300) || !(left > 0.0) {
                break;
            }
            let nu = scale(nn, 1.0 / a2);
            d = sub(d, scale(nu, dot(d, nu)));
            if len(d) < 1e-300 {
                break;
            }
            d = norm(d);
            let dl: [f64; 3] = std::array::from_fn(|k| dot(cross(nu, sub(p[(k + 2) % 3], p[(k + 1) % 3])), d) / a2);
            let mut out: Option<(f64, usize)> = None;
            for k in 0..3 {
                if Some(k) == from || dl[k] >= -1e-15 {
                    continue;
                }
                let s = l[k] / -dl[k];
                if out.is_none_or(|o| s < o.0) {
                    out = Some((s, k));
                }
            }
            let Some((s, k)) = out else { break };
            if s >= left {
                l = clean_bary([l[0] + dl[0] * left, l[1] + dl[1] * left, l[2] + dl[2] * left]);
                break;
            }
            left -= s;
            let mut nl = [l[0] + dl[0] * s, l[1] + dl[1] * s, l[2] + dl[2] * s];
            nl[k] = 0.0;
            l = clean_bary(nl);
            let e = self.tri_edge(t, (k + 1) % 3);
            let Some(o) = self.over(e, t) else { break };
            // keep going straight as if the two faces lay flat
            let tv = m.tris[t];
            let (va, vb) = (tv[(k + 1) % 3], tv[(k + 2) % 3]);
            let ax = norm(sub(m.pos[vb], m.pos[va]));
            let along = dot(d, ax);
            let up = (1.0 - along * along).max(0.0).sqrt();
            let ov = m.tris[o];
            let ko = (0..3).find(|&j| ov[j] != va && ov[j] != vb).unwrap_or(0);
            let w = sub(m.pos[ov[ko]], m.pos[va]);
            let inn = norm(sub(w, scale(ax, dot(w, ax))));
            d = add(scale(ax, along), scale(inn, up));
            let mut nb = [0.0; 3];
            for j in 0..3 {
                if ov[j] == va {
                    nb[j] = l[(k + 1) % 3];
                } else if ov[j] == vb {
                    nb[j] = l[(k + 2) % 3];
                }
            }
            t = o;
            l = nb;
            from = Some(ko);
        }
        SurfPt { tri: t, bary: l }
    }

    pub fn path_pos(&self, p: &SPath) -> Vec<V3> {
        p.locs.iter().map(|l| self.pos(l)).collect()
    }

    /// Direction and sideways direction of leg i of a line, in the plane of its face.
    fn frame(&self, p: &SPath, i: usize) -> (V3, V3) {
        let d = norm(sub(self.pos(&p.locs[i + 1]), self.pos(&p.locs[i])));
        (d, norm(cross(self.mesh.tri_normal[p.tris[i]], d)))
    }

    /// Frames at the start and at the end of a line.
    pub fn end_frames(&self, p: &SPath) -> Option<[(V3, V3, V3); 2]> {
        if p.tris.is_empty() {
            return None;
        }
        let last = p.tris.len() - 1;
        let f = |i: usize| {
            let (d, s) = self.frame(p, i);
            (d, s, self.mesh.tri_normal[p.tris[i]])
        };
        Some([f(0), f(last)])
    }

    /// A smooth curve between the ends of the straight line `g`. The handles are given along and
    /// beside the line: `o` from its start, `i` from its end.
    pub fn bezier_span(&self, g: &SPath, o: [f64; 2], i: [f64; 2]) -> SPath {
        let ps = self.path_pos(g);
        let mut acc = vec![0.0];
        for w in ps.windows(2) {
            acc.push(acc.last().unwrap() + len(sub(w[1], w[0])));
        }
        let total = *acc.last().unwrap();
        if g.tris.is_empty() || o[1].abs().max(i[1].abs()) < 1e-6 * total {
            return g.clone();
        }
        let n = ((total / (self.edge * 0.7)).ceil() as usize).clamp(12, 48);
        let mut out = SPath { locs: vec![g.locs[0]], tris: Vec::new() };
        let mut leg = 0;
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let next = if k == n {
                *g.locs.last().unwrap()
            } else {
                let u = 1.0 - t;
                let (b, c, d) = (3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                let s = b * o[0] + c * (total + i[0]) + d * total;
                let h = b * o[1] + c * i[1];
                let sp = if s <= 0.0 || s >= total {
                    let (lg, at, ds) = if s <= 0.0 { (0, 0, s) } else { (g.tris.len() - 1, g.locs.len() - 1, s - total) };
                    let (dir, side) = self.frame(g, lg);
                    self.trace(g.tris[lg], self.bary_in(&g.locs[at], g.tris[lg]), add(scale(dir, ds), scale(side, h)), (ds * ds + h * h).sqrt())
                } else {
                    while leg > 0 && acc[leg] > s {
                        leg -= 1;
                    }
                    while leg + 1 < g.tris.len() && acc[leg + 1] < s {
                        leg += 1;
                    }
                    let f = safe_div(s - acc[leg], acc[leg + 1] - acc[leg]).clamp(0.0, 1.0);
                    let (ba, bb) = (self.bary_in(&g.locs[leg], g.tris[leg]), self.bary_in(&g.locs[leg + 1], g.tris[leg]));
                    let w = std::array::from_fn(|j| ba[j] + (bb[j] - ba[j]) * f);
                    let (_, side) = self.frame(g, leg);
                    self.trace(g.tris[leg], w, scale(side, h.signum()), h.abs())
                };
                self.loc(&sp)
            };
            let from = *out.locs.last().unwrap();
            if same_loc(&from, &next) {
                continue;
            }
            match self.geodesic(from, next) {
                Some(p) => out.join(p),
                None => return g.clone(),
            }
        }
        out
    }

    /// The line where a plane cuts the surface, going all the way around from a starting face.
    /// Returns the line and whether it closed on itself.
    pub fn slice(&self, start: usize, o: V3, n: V3) -> Option<(SPath, bool)> {
        let m = &self.mesh;
        // points exactly on the plane count as just above it, so every face is crossed cleanly
        let side = |v: usize| {
            let d = dot(sub(m.pos[v], o), n);
            if d.abs() < self.diag * 1e-9 {
                self.diag * 1e-9
            } else {
                d
            }
        };
        let hits = |t: usize| -> Vec<usize> {
            (0..3).map(|k| self.tri_edge(t, k)).filter(|&e| side(m.edges[e][0]) * side(m.edges[e][1]) < 0.0).collect()
        };
        let at = |e: usize| {
            let (a, b) = (side(m.edges[e][0]), side(m.edges[e][1]));
            Loc::Edge(e, (a / (a - b)).clamp(1e-6, 1.0 - 1e-6))
        };
        let h = hits(start);
        if h.len() != 2 {
            return None;
        }
        let run = |first: usize| -> (Vec<Loc>, Vec<usize>, bool) {
            let (mut locs, mut tris) = (vec![at(first)], Vec::new());
            let (mut e, mut t) = (first, start);
            for _ in 0..m.tris.len() + 1 {
                let Some(o) = self.over(e, t) else { return (locs, tris, false) };
                tris.push(o);
                let Some(&x) = hits(o).iter().find(|&&x| x != e) else { return (locs, tris, false) };
                locs.push(at(x));
                if o == start || (x == first) {
                    return (locs, tris, true);
                }
                e = x;
                t = o;
                if self.over(e, t) == Some(start) {
                    // back at the first face: close through it
                    tris.push(start);
                    locs.push(at(first));
                    return (locs, tris, true);
                }
            }
            (locs, tris, false)
        };
        let (l1, t1, closed) = run(h[0]);
        if closed {
            return Some((SPath { locs: l1, tris: t1 }, true));
        }
        let (l2, t2, _) = run(h[1]);
        let mut locs: Vec<Loc> = l1.into_iter().rev().collect();
        let mut tris: Vec<usize> = t1.into_iter().rev().collect();
        tris.push(start);
        locs.extend(l2);
        tris.extend(t2);
        tris.truncate(locs.len() - 1);
        Some((SPath { locs, tris }, false))
    }
}

impl Surf {
    /// Whether a place lies on the middle plane of the model across axis `k`.
    pub fn on_middle(&self, q: V3, k: usize) -> bool {
        (q[k] - self.mid[k]).abs() < self.diag * 1e-6
    }

    /// The line between two points on a middle plane of the model, lying exactly in that plane.
    /// None when they are not both on one.
    pub fn along_middle(&self, a: &SurfPt, b: &SurfPt) -> Option<SPath> {
        let (pa, pb) = (self.pt(a), self.pt(b));
        let near = self.diag * 1e-6;
        let ax = (0..3).find(|&k| self.on_middle(pa, k) && self.on_middle(pb, k))?;
        let mut o = [0.0; 3];
        o[ax] = self.mid[ax];
        let mut n = [0.0; 3];
        n[ax] = 1.0;
        let (la, lb) = (self.loc(a), self.loc(b));
        let mut best: Option<(f64, SPath)> = None;
        for t in self.tris_at(&la) {
            let Some((line, closed)) = self.slice(t, o, n) else { continue };
            let ps = self.path_pos(&line);
            // nearest leg to a place: (distance, leg)
            let on = |q: V3| -> (f64, usize) {
                ps.windows(2)
                    .enumerate()
                    .map(|(i, w)| {
                        let d = sub(w[1], w[0]);
                        let f = safe_div(dot(sub(q, w[0]), d), dot(d, d)).clamp(0.0, 1.0);
                        (len(sub(q, lerp(w[0], w[1], f))), i)
                    })
                    .min_by(|x, y| x.0.total_cmp(&y.0))
                    .unwrap_or((f64::MAX, 0))
            };
            let ((da, ia), (db, ib)) = (on(pa), on(pb));
            if da.max(db) > self.diag * 1e-4 {
                continue;
            }
            // points strictly between the two places, one way and the other
            let m = line.locs.len() - closed as usize;
            let mut ways: Vec<Vec<usize>> = Vec::new();
            if ia <= ib {
                ways.push((ia + 1..=ib).collect());
                if closed {
                    ways.push((ib + 1..m).chain(0..=ia).rev().collect::<Vec<_>>());
                }
            } else {
                ways.push((ib + 1..=ia).rev().collect());
                if closed {
                    ways.push((ia + 1..m).chain(0..=ib).collect());
                }
            }
            for w in ways {
                let mut locs = vec![la];
                for i in w {
                    let l = match line.locs[i] {
                        // on a mesh point, or a hair beside it
                        Loc::Edge(e, t) if t < 1e-4 => Loc::Vert(self.mesh.edges[e][0]),
                        Loc::Edge(e, t) if t > 1.0 - 1e-4 => Loc::Vert(self.mesh.edges[e][1]),
                        l => l,
                    };
                    let q = self.pos(&l);
                    if len(sub(q, pa)) > near && len(sub(q, pb)) > near && !same_loc(locs.last().unwrap(), &l) {
                        locs.push(l);
                    }
                }
                locs.push(lb);
                let l: f64 = locs.windows(2).map(|w| len(sub(self.pos(&w[1]), self.pos(&w[0])))).sum();
                if best.as_ref().is_some_and(|b| b.0 <= l) {
                    continue;
                }
                let mut out = SPath { locs: vec![la], tris: Vec::new() };
                let ok = locs.windows(2).all(|w| self.geodesic(w[0], w[1]).map(|g| out.join(g)).is_some());
                if ok {
                    best = Some((l, out));
                }
            }
        }
        best.map(|b| b.1)
    }
}

struct Tight {
    len: f64,
    path: SPath,
    /// (mesh point, strip position) where the line still bends
    bends: Vec<(usize, usize)>,
}

struct Item(f64, f64, usize);
impl PartialEq for Item {
    fn eq(&self, o: &Self) -> bool {
        self.0 == o.0
    }
}
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Item {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal)
    }
}

pub fn same_loc(a: &Loc, b: &Loc) -> bool {
    match (a, b) {
        (Loc::Vert(x), Loc::Vert(y)) => x == y,
        (Loc::Edge(e, s), Loc::Edge(f, t)) => e == f && (s - t).abs() < 1e-10,
        (Loc::Face(x, p), Loc::Face(y, q)) => x == y && (0..3).all(|k| (p[k] - q[k]).abs() < 1e-10),
        _ => false,
    }
}

impl SPath {
    /// Append a line that starts where this one ends.
    pub fn join(&mut self, p: SPath) {
        if self.locs.is_empty() {
            *self = p;
            return;
        }
        self.locs.extend(p.locs.into_iter().skip(1));
        self.tris.extend(p.tris);
    }
}

impl Surf {
    /// Point part f of the way along leg i of a line.
    pub fn leg_point(&self, p: &SPath, i: usize, f: f64) -> SurfPt {
        if p.tris.is_empty() {
            return p.locs.first().map(|l| self.surf_pt(l)).unwrap_or(SurfPt { tri: 0, bary: [1.0 / 3.0; 3] });
        }
        let i = i.min(p.tris.len() - 1);
        let t = p.tris[i];
        let (a, b) = (self.bary_in(&p.locs[i], t), self.bary_in(&p.locs[i + 1], t));
        SurfPt { tri: t, bary: clean_bary(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f)) }
    }
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::f64::consts::{PI, TAU};

    /// n x n unit quads on the XY plane, normal +Z.
    pub fn grid(n: usize) -> Mesh {
        let mut pos = Vec::new();
        for j in 0..=n {
            for i in 0..=n {
                pos.push([i as f64, j as f64, 0.0]);
            }
        }
        let id = |i: usize, j: usize| j * (n + 1) + i;
        let mut polys = Vec::new();
        for j in 0..n {
            for i in 0..n {
                polys.push(vec![id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]);
            }
        }
        Mesh::build("grid", pos, polys)
    }

    /// Cube [-1,1]^3 with n x n quads per face, outward normals.
    pub fn cube(n: usize) -> Mesh {
        let mut pos: Vec<V3> = Vec::new();
        let mut map: HashMap<(i64, i64, i64), usize> = HashMap::new();
        let mut polys = Vec::new();
        let mut v = |p: V3, pos: &mut Vec<V3>| -> usize {
            let k = ((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64, (p[2] * 1e6).round() as i64);
            *map.entry(k).or_insert_with(|| {
                pos.push(p);
                pos.len() - 1
            })
        };
        let faces: [(V3, V3, V3); 6] = [
            ([-1.0, -1.0, 1.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]),
            ([-1.0, -1.0, -1.0], [0.0, 2.0, 0.0], [2.0, 0.0, 0.0]),
            ([-1.0, -1.0, -1.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]),
            ([-1.0, 1.0, -1.0], [0.0, 0.0, 2.0], [2.0, 0.0, 0.0]),
            ([-1.0, -1.0, -1.0], [0.0, 0.0, 2.0], [0.0, 2.0, 0.0]),
            ([1.0, -1.0, -1.0], [0.0, 2.0, 0.0], [0.0, 0.0, 2.0]),
        ];
        for (o, u, w) in faces {
            let mut ids = vec![vec![0; n + 1]; n + 1];
            for i in 0..=n {
                for j in 0..=n {
                    let p = add(o, add(scale(u, i as f64 / n as f64), scale(w, j as f64 / n as f64)));
                    ids[i][j] = v(p, &mut pos);
                }
            }
            for i in 0..n {
                for j in 0..n {
                    polys.push(vec![ids[i][j], ids[i + 1][j], ids[i + 1][j + 1], ids[i][j + 1]]);
                }
            }
        }
        Mesh::build("cube", pos, polys)
    }

    /// UV sphere of radius 1, outward normals, triangle fans at the poles.
    pub fn sphere(seg: usize, rings: usize) -> Mesh {
        let mut pos = vec![[0.0, 0.0, 1.0]];
        for i in 1..rings {
            let th = PI * i as f64 / rings as f64;
            for s in 0..seg {
                let ph = TAU * s as f64 / seg as f64;
                pos.push([th.sin() * ph.cos(), th.sin() * ph.sin(), th.cos()]);
            }
        }
        pos.push([0.0, 0.0, -1.0]);
        let south = pos.len() - 1;
        let v = |i: usize, s: usize| 1 + (i - 1) * seg + s % seg;
        let mut polys = Vec::new();
        for s in 0..seg {
            polys.push(vec![0, v(1, s), v(1, s + 1)]);
        }
        for i in 1..rings - 1 {
            for s in 0..seg {
                polys.push(vec![v(i, s), v(i + 1, s), v(i + 1, s + 1), v(i, s + 1)]);
            }
        }
        for s in 0..seg {
            polys.push(vec![south, v(rings - 1, s + 1), v(rings - 1, s)]);
        }
        Mesh::build("sphere", pos, polys)
    }

    pub fn length(s: &Surf, p: &SPath) -> f64 {
        s.path_pos(p).windows(2).map(|w| len(sub(w[1], w[0]))).sum()
    }

    /// Every pair of neighbouring points must really lie in the face given for it.
    pub fn check(s: &Surf, p: &SPath) {
        assert_eq!(p.locs.len(), p.tris.len() + 1);
        for (i, &t) in p.tris.iter().enumerate() {
            for l in [&p.locs[i], &p.locs[i + 1]] {
                assert!(s.tris_at(l).contains(&t), "{l:?} is not on face {t}");
            }
        }
    }

    fn at(s: &Surf, p: V3) -> Loc {
        s.loc(&s.closest(p))
    }

    #[test]
    fn straight_on_a_flat_grid() {
        let s = Surf::new(Arc::new(grid(8)));
        let (a, b) = ([0.2, 0.3, 0.0], [7.7, 5.6, 0.0]);
        let g = s.geodesic(at(&s, a), at(&s, b)).unwrap();
        check(&s, &g);
        assert!((length(&s, &g) - len(sub(b, a))).abs() < 1e-9);
    }

    #[test]
    fn goes_around_a_cube_edge_and_a_thin_body() {
        let s = Surf::new(Arc::new(cube(4)));
        // front face to top face: unfolded it is a straight line
        let (a, b) = ([0.3, -1.0, 0.2], [-0.4, -0.1, 1.0]);
        let g = s.geodesic(at(&s, a), at(&s, b)).unwrap();
        check(&s, &g);
        let want = (0.7f64.powi(2) + (0.8 + 0.9f64).powi(2)).sqrt();
        assert!((length(&s, &g) - want).abs() < 1e-6, "{} {want}", length(&s, &g));
        // opposite faces: must go over a side, never through
        let g = s.geodesic(at(&s, [0.9, -1.0, 0.0]), at(&s, [0.9, 1.0, 0.0])).unwrap();
        check(&s, &g);
        assert!((length(&s, &g) - 2.2).abs() < 1e-6, "{}", length(&s, &g));
    }

    #[test]
    fn follows_the_great_circle_on_a_sphere() {
        let s = Surf::new(Arc::new(sphere(48, 32)));
        for (a, b) in [([1.0, 0.1, 0.4], [-0.6, 0.9, -0.3]), ([0.2, 0.1, 1.0], [0.9, -0.5, -0.8])] {
            let (a, b) = (norm(a), norm(b));
            let g = s.geodesic(at(&s, a), at(&s, b)).unwrap();
            check(&s, &g);
            let arc = dot(a, b).acos();
            let l = length(&s, &g);
            assert!(l < arc * 1.005 && l > arc * 0.98, "{l} vs {arc}");
        }
    }

    #[test]
    fn unconnected_points_have_no_line() {
        let mut g = grid(2);
        let n = g.pos.len();
        let pos: Vec<V3> = g.pos.iter().copied().chain(g.pos.iter().map(|p| add(*p, [10.0, 0.0, 0.0]))).collect();
        let polys = g.polys.iter().cloned().chain(g.polys.iter().map(|p| p.iter().map(|v| v + n).collect())).collect();
        g = Mesh::build("two", pos, polys);
        let s = Surf::new(Arc::new(g));
        assert!(s.geodesic(at(&s, [0.5, 0.5, 0.0]), at(&s, [11.0, 0.5, 0.0])).is_none());
    }

    #[test]
    fn bent_curves_stay_on_the_surface() {
        let s = Surf::new(Arc::new(sphere(32, 20)));
        let g = s.geodesic(at(&s, norm([1.0, 0.0, 0.3])), at(&s, norm([0.0, 1.0, -0.3]))).unwrap();
        let l = length(&s, &g);
        let c = s.bezier_span(&g, [l / 3.0, l / 3.0], [-l / 3.0, l / 3.0]);
        check(&s, &c);
        assert!(length(&s, &c) > l * 1.05 && length(&s, &c) < l * 1.6);
        assert!(same_loc(&c.locs[0], &g.locs[0]) && same_loc(c.locs.last().unwrap(), g.locs.last().unwrap()));
    }

    #[test]
    fn tracing_keeps_its_length_around_corners() {
        let s = Surf::new(Arc::new(cube(3)));
        let p = s.closest([0.1, -1.0, 0.0]);
        let q = s.pt(&s.trace(p.tri, p.bary, [0.0, 0.0, 1.0], 1.5));
        assert!(len(sub(q, [0.1, -0.5, 1.0])) < 1e-9, "{q:?}");
    }

    #[test]
    fn a_plane_slices_all_the_way_around() {
        let s = Surf::new(Arc::new(sphere(24, 16)));
        let st = s.closest([1.0, 0.0, 0.1]);
        let (p, closed) = s.slice(st.tri, s.pt(&st), norm([-0.1, 0.0, 1.0])).unwrap();
        assert!(closed);
        check(&s, &p);
        assert!(same_loc(&p.locs[0], p.locs.last().unwrap()));
        assert!((length(&s, &p) - TAU).abs() < 0.1, "{}", length(&s, &p));
        // an open sheet: from border to border
        let s = Surf::new(Arc::new(grid(6)));
        let st = s.closest([2.6, 2.2, 0.0]);
        let (p, closed) = s.slice(st.tri, s.pt(&st), norm([0.2, 1.0, 0.0])).unwrap();
        assert!(!closed);
        check(&s, &p);
        assert!((length(&s, &p) - 6.0 * (1.04f64).sqrt()).abs() < 1e-3, "{}", length(&s, &p));
    }

    #[test]
    fn rays_and_nearest_points() {
        let s = Surf::new(Arc::new(cube(5)));
        let (d, h) = s.ray([0.3, -5.0, 0.2], [0.0, 1.0, 0.0]).unwrap();
        assert!((d - 4.0).abs() < 1e-9 && len(sub(s.pt(&h), [0.3, -1.0, 0.2])) < 1e-9);
        assert!(s.ray([3.0, -5.0, 0.0], [0.0, 1.0, 0.0]).is_none());
        assert!(len(sub(s.pt(&s.closest([0.2, 0.1, 9.0])), [0.2, 0.1, 1.0])) < 1e-9);
    }
}
