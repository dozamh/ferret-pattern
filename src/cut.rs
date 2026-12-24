//! Cutting a mesh along surface lines, exactly where they run.
//!
//! 1. Every line becomes a chain of nodes: shared points on mesh edges, plus points inside faces
//!    where the line bends, ends or meets another line.
//! 2. Every touched triangle is triangulated again with those line pieces as fixed edges
//!    (constrained Delaunay), so lines can end, cross, touch or close anywhere, also inside one
//!    single face.
//! 3. Untouched polygons are kept exactly as they were.
//!
//! Neighbouring faces always agree, because points on an edge are shared by both.
//!
//! A line that passes very close to a point uses that point instead of cutting off a sliver. Left
//! there, the point would be a dent in the line, so in the end it is moved onto the line.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::mesh::{add, cross, dot, len, norm, scale, sub, Mesh, V3};
use crate::surface::{Loc, SPath, Surf};

pub struct CutResult {
    /// the mesh, cut along every line; the points of the base mesh keep their numbers
    pub mesh: Mesh,
    /// per line: edges of `mesh` that lie on it
    pub curve_edges: Vec<Vec<usize>>,
    /// per polygon of `mesh`: the polygon of the base mesh it came from
    pub poly_parent: Vec<usize>,
}

/// Points closer to an edge's end (or to each other on an edge) than this share of its length
/// are joined, so no needle-thin triangles appear.
const SNAP: f64 = 0.02;
/// Same inside a face, as a share of the face.
const EPS: f64 = 0.012;
/// How far a line may be straightened inside one face, as a share of the face.
const FLAT: f64 = 0.0015;

type P2 = [f64; 2];

fn key(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}
fn crs(o: P2, a: P2, b: P2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}
fn dist(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}
/// Distance from q to segment ab, and where along it.
fn seg(q: P2, a: P2, b: P2) -> (f64, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 { (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (dist(q, [a[0] + d[0] * t, a[1] + d[1] * t]), t)
}
/// Faces are handled as an equal-sided triangle, so thin faces are as safe as good ones.
fn flat(b: [f64; 3]) -> P2 {
    [b[1] + 0.5 * b[2], b[2] * 0.866_025_403_784_438_6]
}

struct Cutter<'a> {
    s: &'a Surf,
    base: &'a Mesh,
    pos: Vec<V3>,
    edge_pts: HashMap<usize, Vec<(f64, usize)>>,
    /// points inside each face: (weights, node)
    inner: HashMap<usize, Vec<([f64; 3], usize)>>,
    /// line pieces inside each face: (node, node, line)
    segs: HashMap<usize, Vec<(usize, usize, usize)>>,
    /// line pieces along mesh edges: (edge, node, node, line)
    along: Vec<(usize, usize, usize, usize)>,
    /// per node: the lines through it, with the part of the line (first, last point) it stands for
    uses: HashMap<usize, Vec<(usize, usize, usize)>>,
}

impl Cutter<'_> {
    fn edge_node(&mut self, e: usize, t: f64) -> usize {
        let [lo, hi] = self.base.edges[e];
        if !(t >= SNAP) {
            return lo;
        }
        if t > 1.0 - SNAP {
            return hi;
        }
        let list = self.edge_pts.entry(e).or_default();
        if let Some(&(_, v)) = list.iter().find(|(u, _)| (u - t).abs() < SNAP) {
            return v;
        }
        let v = self.pos.len();
        self.pos.push(add(scale(self.pos[lo], 1.0 - t), scale(self.pos[hi], t)));
        list.push((t, v));
        v
    }

    /// Node for a point of face t: on its border when it is very close to it.
    fn face_node(&mut self, t: usize, b: [f64; 3]) -> usize {
        let tv = self.base.tris[t];
        if let Some(k) = (0..3).find(|&k| b[k] > 1.0 - SNAP) {
            return tv[k];
        }
        let k = (0..3).min_by(|&x, &y| b[x].total_cmp(&b[y])).unwrap();
        if b[k] < SNAP {
            let (va, vb) = (tv[(k + 1) % 3], tv[(k + 2) % 3]);
            if let Some(e) = self.base.edge_id(va, vb) {
                let u = b[(k + 2) % 3] / (b[(k + 1) % 3] + b[(k + 2) % 3]);
                return self.edge_node(e, if self.base.edges[e][0] == va { u } else { 1.0 - u });
            }
        }
        let q = flat(b);
        let list = self.inner.entry(t).or_default();
        if let Some(&(_, v)) = list.iter().find(|(w, _)| dist(flat(*w), q) < EPS) {
            return v;
        }
        let v = self.pos.len();
        list.push((b, v));
        let p = self.base.tris[t].map(|i| self.base.pos[i]);
        self.pos.push(add(add(scale(p[0], b[0]), scale(p[1], b[1])), scale(p[2], b[2])));
        v
    }

    /// The mesh edge both nodes lie on, if any.
    fn common_edge(&self, t: usize, a: usize, b: usize) -> Option<usize> {
        let tv = self.base.tris[t];
        (0..3).filter_map(|k| self.base.edge_id(tv[k], tv[(k + 1) % 3])).find(|e| {
            let on = |v: usize| self.base.edges[*e].contains(&v) || self.edge_pts.get(e).is_some_and(|l| l.iter().any(|p| p.1 == v));
            on(a) && on(b)
        })
    }

    fn add_line(&mut self, id: usize, p: &SPath) {
        let n = p.tris.len();
        if n == 0 {
            return;
        }
        let inside = |l: &Loc| matches!(l, Loc::Face(..));
        let mut i = 0;
        let mut last = usize::MAX;
        while i < n {
            // a run of legs inside one face, from border to border (or to an end of the line)
            let t = p.tris[i];
            let mut j = i + 1;
            while j < n && p.tris[j] == t && inside(&p.locs[j]) {
                j += 1;
            }
            let w: Vec<[f64; 3]> = (i..=j).map(|k| self.s.bary_in(&p.locs[k], t)).collect();
            let q: Vec<P2> = w.iter().map(|b| flat(*b)).collect();
            let mut keep = vec![false; q.len()];
            keep[0] = true;
            keep[q.len() - 1] = true;
            let mut stack = vec![(0, q.len() - 1)];
            while let Some((a, b)) = stack.pop() {
                let far = (a + 1..b).map(|k| (seg(q[k], q[a], q[b]).0, k)).max_by(|x, y| x.0.total_cmp(&y.0));
                if let Some((d, k)) = far.filter(|f| f.0 > FLAT) {
                    let _ = d;
                    keep[k] = true;
                    stack.push((a, k));
                    stack.push((k, b));
                }
            }
            let ids: Vec<usize> = (0..q.len())
                .filter(|&k| keep[k])
                .map(|k| {
                    let v = match p.locs[i + k] {
                        Loc::Vert(v) => v,
                        Loc::Edge(e, u) => self.edge_node(e, u),
                        Loc::Face(..) => self.face_node(t, w[k]),
                    };
                    let l = self.uses.entry(v).or_default();
                    match l.last_mut().filter(|_| last == v) {
                        Some(u) => u.2 = i + k,
                        None => l.push((id, i + k, i + k)),
                    }
                    last = v;
                    v
                })
                .collect();
            for x in ids.windows(2).filter(|x| x[0] != x[1]) {
                self.segs.entry(t).or_default().push((x[0], x[1], id));
            }
            i = j;
        }
    }

    /// Line `id` also goes through node v, on its way from node a to node b.
    fn use_between(&mut self, v: usize, id: usize, a: usize, b: usize) {
        let of = |n: usize| self.uses.get(&n).into_iter().flatten().filter(move |u| u.0 == id).map(|u| (u.1, u.2));
        // (a line may come through the same node twice: the two places closest together count)
        let part = of(a).flat_map(|x| of(b).map(move |y| if x.0 <= y.0 { (x.1, y.0) } else { (y.1, x.0) })).min_by_key(|r| r.1.saturating_sub(r.0));
        if let Some((lo, hi)) = part {
            let l = self.uses.entry(v).or_default();
            if !l.contains(&(id, lo, hi.max(lo))) {
                l.push((id, lo, hi.max(lo)));
            }
        }
    }

    /// Position of every node of face t in the flat triangle.
    fn nodes(&self, t: usize) -> HashMap<usize, P2> {
        let tv = self.base.tris[t];
        let c = [flat([1.0, 0.0, 0.0]), flat([0.0, 1.0, 0.0]), flat([0.0, 0.0, 1.0])];
        let mut out: HashMap<usize, P2> = (0..3).map(|k| (tv[k], c[k])).collect();
        for k in 0..3 {
            let Some(e) = self.base.edge_id(tv[k], tv[(k + 1) % 3]) else { continue };
            let (a, b) = if self.base.edges[e][0] == tv[k] { (c[k], c[(k + 1) % 3]) } else { (c[(k + 1) % 3], c[k]) };
            for &(u, v) in self.edge_pts.get(&e).into_iter().flatten() {
                out.insert(v, [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]);
            }
        }
        for &(w, v) in self.inner.get(&t).into_iter().flatten() {
            out.insert(v, flat(w));
        }
        out
    }

    /// Split the line pieces of face t at every node they touch and wherever they cross.
    fn arrange(&mut self, t: usize) -> (HashMap<usize, P2>, HashMap<(usize, usize), Vec<usize>>) {
        let mut at = self.nodes(t);
        let mut todo: VecDeque<(usize, usize, usize)> = self.segs.remove(&t).unwrap_or_default().into();
        let mut done: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        let mut guard = 0;
        'next: while let Some((a, b, id)) = todo.pop_front() {
            guard += 1;
            if a == b || guard > 200_000 {
                continue;
            }
            if let Some(l) = done.get_mut(&key(a, b)) {
                if !l.contains(&id) {
                    l.push(id);
                }
                continue;
            }
            let (pa, pb) = (at[&a], at[&b]);
            // the nearest point in the way (ties by number, so the result never depends on luck)
            let hit = at
                .iter()
                // (both halves must get shorter, or two close points would send it back and forth)
                .filter(|(&v, &q)| v != a && v != b && dist(q, pa).max(dist(q, pb)) < dist(pa, pb))
                .map(|(&v, &q)| (seg(q, pa, pb), v))
                .filter(|((d, u), _)| *d < EPS && *u > 0.0 && *u < 1.0)
                // (a point beside an end is passed by: going through it would be a step sideways)
                .filter(|((d, u), _)| u.min(1.0 - u) * dist(pa, pb) > 3.0 * d)
                .min_by(|x, y| x.0 .0.total_cmp(&y.0 .0).then(x.1.cmp(&y.1)));
            if let Some((_, v)) = hit {
                self.use_between(v, id, a, b);
                todo.push_front((v, b, id));
                todo.push_front((a, v, id));
                continue;
            }
            let mut order: Vec<(usize, usize)> = done.keys().copied().collect();
            order.sort_unstable();
            for (c, d) in order {
                if c == a || c == b || d == a || d == b {
                    continue;
                }
                let (pc, pd) = (at[&c], at[&d]);
                let (s1, s2) = (crs(pa, pb, pc), crs(pa, pb, pd));
                let (s3, s4) = (crs(pc, pd, pa), crs(pc, pd, pb));
                if s1 * s2 < 0.0 && s3 * s4 < 0.0 {
                    let u = s3 / (s3 - s4);
                    let q = [pa[0] + (pb[0] - pa[0]) * u, pa[1] + (pb[1] - pa[1]) * u];
                    let b2 = q[1] / 0.866_025_403_784_438_6;
                    let b1 = q[0] - 0.5 * b2;
                    let w = [1.0 - b1 - b2, b1, b2];
                    let p = self.base.tris[t].map(|i| self.base.pos[i]);
                    let v = self.pos.len();
                    self.pos.push(add(add(scale(p[0], w[0]), scale(p[1], w[1])), scale(p[2], w[2])));
                    at.insert(v, q);
                    let ids = done.remove(&(c, d)).unwrap_or_default();
                    self.use_between(v, id, a, b);
                    for i in ids {
                        self.use_between(v, i, c, d);
                        todo.push_back((c, v, i));
                        todo.push_back((v, d, i));
                    }
                    // pieces placed earlier that pass right by the new point go through it too
                    let mut near: Vec<(usize, usize)> = done.keys().copied().filter(|&(c, d)| seg(q, at[&c], at[&d]).0 < EPS && c != v && d != v).collect();
                    near.sort_unstable();
                    for (c, d) in near {
                        for i in done.remove(&(c, d)).unwrap_or_default() {
                            todo.push_back((c, d, i));
                        }
                    }
                    todo.push_front((v, b, id));
                    todo.push_front((a, v, id));
                    continue 'next;
                }
            }
            done.insert(key(a, b), vec![id]);
        }
        (at, done)
    }

    /// Triangulate face t with the given nodes and fixed edges.
    fn triangulate(&self, t: usize, at: &HashMap<usize, P2>, fixed: &HashSet<(usize, usize)>) -> Vec<[usize; 3]> {
        let tv = self.base.tris[t];
        let mut tris: Vec<[usize; 3]> = vec![tv];
        let mut border: HashSet<usize> = tv.into_iter().collect();
        for k in 0..3 {
            let Some(e) = self.base.edge_id(tv[k], tv[(k + 1) % 3]) else { continue };
            let ch = self.chain(e);
            let ch: Vec<usize> = if ch[0] == tv[k] { ch } else { ch.into_iter().rev().collect() };
            for w in 1..ch.len() - 1 {
                // the remaining border piece ch[w - 1] .. corner is split at ch[w]
                let (a, b, v) = (ch[w - 1], tv[(k + 1) % 3], ch[w]);
                border.insert(v);
                if let Some(i) = find(&tris, a, b) {
                    let c = opposite(&tris[i], a, b);
                    tris[i] = [a, v, c];
                    tris.push([v, b, c]);
                }
            }
        }
        let mut inner: Vec<usize> = at.keys().copied().filter(|v| !border.contains(v)).collect();
        inner.sort_unstable();
        for v in inner {
            let q = at[&v];
            let depth = |tr: &[usize; 3]| (0..3).map(|k| crs(at[&tr[k]], at[&tr[(k + 1) % 3]], q) / dist(at[&tr[k]], at[&tr[(k + 1) % 3]]).max(1e-300)).fold(f64::MAX, f64::min);
            let Some(i) = (0..tris.len()).max_by(|&x, &y| depth(&tris[x]).total_cmp(&depth(&tris[y]))) else { continue };
            let tr = tris[i];
            let k = (0..3)
                .min_by(|&x, &y| {
                    let h = |k: usize| crs(at[&tr[k]], at[&tr[(k + 1) % 3]], q) / dist(at[&tr[k]], at[&tr[(k + 1) % 3]]).max(1e-300);
                    h(x).total_cmp(&h(y))
                })
                .unwrap();
            let (a, b, c) = (tr[k], tr[(k + 1) % 3], tr[(k + 2) % 3]);
            let near = crs(at[&a], at[&b], q) / dist(at[&a], at[&b]).max(1e-300) < 1e-7;
            if let Some(j) = find(&tris, b, a).filter(|_| near) {
                // on an edge between two triangles
                let d = opposite(&tris[j], b, a);
                tris[i] = [a, v, c];
                tris[j] = [b, v, d];
                tris.push([v, b, c]);
                tris.push([v, a, d]);
            } else {
                tris[i] = [a, b, v];
                tris.push([b, c, v]);
                tris.push([c, a, v]);
            }
        }
        let convex = |a: usize, b: usize, c: usize, d: usize| {
            // edge ab with c on its left and d on its right: may it become cd?
            crs(at[&c], at[&d], at[&b]) > 1e-9 && crs(at[&d], at[&c], at[&a]) > 1e-9
        };
        let flip = |tris: &mut Vec<[usize; 3]>, a: usize, b: usize| -> Option<(usize, usize)> {
            let (i, j) = (find(tris, a, b)?, find(tris, b, a)?);
            let (c, d) = (opposite(&tris[i], a, b), opposite(&tris[j], b, a));
            if !convex(a, b, c, d) {
                return None;
            }
            tris[i] = [c, d, b];
            tris[j] = [d, c, a];
            Some((c, d))
        };
        // force the line pieces in by turning the edges that cross them
        let mut need: Vec<(usize, usize)> = fixed.iter().copied().collect();
        need.sort_unstable();
        for &(u, v) in &need {
            let crosses = |a: usize, b: usize| {
                a != u && a != v && b != u && b != v && crs(at[&u], at[&v], at[&a]) * crs(at[&u], at[&v], at[&b]) < 0.0 && crs(at[&a], at[&b], at[&u]) * crs(at[&a], at[&b], at[&v]) < 0.0
            };
            let mut q: VecDeque<(usize, usize)> = VecDeque::new();
            for tr in &tris {
                for k in 0..3 {
                    let (a, b) = (tr[k], tr[(k + 1) % 3]);
                    if a < b && crosses(a, b) {
                        q.push_back((a, b));
                    }
                }
            }
            let mut left = 60 + 40 * q.len() * q.len().max(1);
            while let Some((a, b)) = q.pop_front() {
                if left == 0 {
                    break;
                }
                left -= 1;
                match flip(&mut tris, a, b) {
                    Some((c, d)) => {
                        if crosses(c, d) {
                            q.push_back((c, d));
                        }
                    }
                    None => q.push_back((a, b)),
                }
            }
        }
        #[cfg(test)]
        for &(u, v) in &need {
            assert!(find(&tris, u, v).is_some() || find(&tris, v, u).is_some(), "line piece {u}-{v} missing in face {t}: {at:?} {need:?}");
        }
        // rounder triangles, judged on the real shape
        let ang = |a: usize, o: usize, b: usize| {
            let (x, y) = (sub(self.pos[a], self.pos[o]), sub(self.pos[b], self.pos[o]));
            len(cross(x, y)).atan2(dot(x, y))
        };
        for _ in 0..12 {
            let mut any = false;
            let edges: Vec<(usize, usize)> = tris.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).filter(|&(a, b)| a < b && !fixed.contains(&(a, b))).collect();
            for (a, b) in edges {
                let (Some(i), Some(j)) = (find(&tris, a, b), find(&tris, b, a)) else { continue };
                let (c, d) = (opposite(&tris[i], a, b), opposite(&tris[j], b, a));
                if ang(a, c, b) + ang(a, d, b) > std::f64::consts::PI + 1e-6 && flip(&mut tris, a, b).is_some() {
                    any = true;
                }
            }
            if !any {
                break;
            }
        }
        tris
    }

    /// Where every point that a line was drawn to belongs: on that line, or where its lines meet.
    fn targets(&self, lines: &[SPath]) -> Vec<(usize, V3)> {
        let base = self.base;
        let paths: Vec<Vec<V3>> = lines.iter().map(|p| self.s.path_pos(p)).collect();
        // the open border next to a point of the base mesh or on an edge
        let mut rim: HashMap<usize, Vec<V3>> = HashMap::new();
        for (e, _) in base.edge_tris.iter().enumerate().filter(|(_, t)| t.len() == 1) {
            let [lo, hi] = base.edges[e];
            let d = norm(sub(base.pos[hi], base.pos[lo]));
            rim.entry(lo).or_default().push(d);
            rim.entry(hi).or_default().push(scale(d, -1.0));
            for (_, v) in self.edge_pts.get(&e).into_iter().flatten() {
                rim.entry(*v).or_default().extend([d, scale(d, -1.0)]);
            }
        }
        let mut out = Vec::new();
        for (&v, l) in &self.uses {
            let q = self.pos[v];
            // per line: the nearest place on it, and the line's direction there (none at a loose end)
            let mut near: Vec<(usize, f64, V3, Option<V3>)> = Vec::new();
            for &(id, a, b) in l {
                let ps = &paths[id];
                let last = ps.len() - 1;
                let loops = len(sub(ps[0], ps[last])) < 1e-9 * self.s.diag;
                // (one place alone is kept as it is, so points never change their order on the line)
                let one = a == b;
                let b = b.min(last);
                for k in if one { a.min(last - 1)..a.min(last - 1) + 1 } else { a..b } {
                    let x = sub(ps[k + 1], ps[k]);
                    let l2 = dot(x, x);
                    if !(l2 > 0.0) {
                        continue;
                    }
                    let t = if one { (a - k) as f64 } else { (dot(sub(q, ps[k]), x) / l2).clamp(0.0, 1.0) };
                    let c = add(ps[k], scale(x, t));
                    let d = len(sub(q, c));
                    let end = !loops && ((k == 0 && t == 0.0) || (k + 1 == last && t == 1.0));
                    let new = (id, d, c, (!end).then(|| scale(x, 1.0 / l2.sqrt())));
                    match near.iter_mut().find(|n| n.0 == id) {
                        Some(n) if d < n.1 => *n = new,
                        Some(_) => {}
                        None => near.push(new),
                    }
                }
            }
            if near.iter().all(|n| n.1 < 1e-9 * self.s.diag) {
                continue;
            }
            near.sort_by_key(|n| n.0);
            let mean = scale(near.iter().fold([0.0; 3], |s, n| add(s, n.2)), 1.0 / near.len() as f64);
            let far = near.iter().map(|n| n.1).fold(0.0, f64::max);
            // the place nearest to all of its lines
            let mut to = mean;
            if near.len() > 1 {
                let mut a = [[0.0; 3]; 3];
                let mut r = [0.0; 3];
                for i in 0..3 {
                    a[i][i] = 0.01;
                    for (_, _, c, d) in &near {
                        for j in 0..3 {
                            let w = if i == j { 1.0 } else { 0.0 } - d.map_or(0.0, |d| d[i] * d[j]);
                            a[i][j] += w;
                            r[i] += w * (c[j] - mean[j]);
                        }
                    }
                }
                let det = dot(a[0], cross(a[1], a[2]));
                let x = scale(add(add(scale(cross(a[1], a[2]), r[0]), scale(cross(a[2], a[0]), r[1])), scale(cross(a[0], a[1]), r[2])), 1.0 / det);
                // (lines that hardly cross would meet far away)
                if len(sub(add(mean, x), q)) < 2.0 * far {
                    to = add(mean, x);
                }
            }
            let mut by = sub(to, q);
            if let Some(r) = rim.get(&v) {
                // the open border keeps its shape: a point on it only slides along it
                if r.len() != 2 || dot(r[0], r[1]) > -0.82 {
                    continue;
                }
                let d = if dot(by, r[0]) > dot(by, r[1]) { r[0] } else { r[1] };
                by = scale(d, dot(by, d));
            }
            out.push((v, by));
        }
        out.sort_unstable_by_key(|m| m.0);
        out
    }

    /// Nodes along a mesh edge from its first to its second end.
    fn chain(&self, e: usize) -> Vec<usize> {
        let [lo, hi] = self.base.edges[e];
        let mut l = self.edge_pts.get(&e).cloned().unwrap_or_default();
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        std::iter::once(lo).chain(l.into_iter().map(|x| x.1)).chain(std::iter::once(hi)).collect()
    }
}

/// The triangle with the directed edge a -> b.
fn find(tris: &[[usize; 3]], a: usize, b: usize) -> Option<usize> {
    tris.iter().position(|t| (0..3).any(|k| t[k] == a && t[(k + 1) % 3] == b))
}
fn opposite(t: &[usize; 3], a: usize, b: usize) -> usize {
    *t.iter().find(|&&v| v != a && v != b).unwrap_or(&t[0])
}

/// Move points onto their lines. Triangles that would turn over get their free edges turned; if
/// that does not help, the points around them move less far.
fn settle(base: &Mesh, pos: &mut [V3], polys: &mut [Vec<usize>], parent: &[usize], fixed: &HashSet<(usize, usize)>, moves: &[(usize, V3)]) {
    let mut by: HashMap<usize, V3> = moves.iter().copied().collect();
    if by.is_empty() {
        return;
    }
    let hit: Vec<usize> = (0..polys.len()).filter(|&p| polys[p].iter().any(|v| by.contains_key(v))).collect();
    let near: HashSet<usize> = hit.iter().map(|&p| parent[p]).collect();
    // whole polygons around the cut faces cannot change their edges, but must not fold either
    let whole: Vec<([usize; 3], V3)> = hit
        .iter()
        .filter(|&&p| polys[p].len() > 3)
        .flat_map(|&p| (0..polys[p].len()).map(move |k| (p, k)))
        .map(|(p, k)| {
            let l = &polys[p];
            let t = [l[(k + l.len() - 1) % l.len()], l[k], l[(k + 1) % l.len()]];
            (t, cross(sub(pos[t[1]], pos[t[0]]), sub(pos[t[2]], pos[t[0]])))
        })
        .collect();
    let own: Vec<usize> = (0..polys.len()).filter(|&p| polys[p].len() == 3 && near.contains(&parent[p])).collect();
    let tris: Vec<([usize; 3], V3)> = own
        .iter()
        .map(|&p| {
            let t = [polys[p][0], polys[p][1], polys[p][2]];
            (t, base.poly_normal(parent[p]))
        })
        .collect();
    for round in 0..8 {
        let at = |v: usize| by.get(&v).map_or(pos[v], |d| add(pos[v], *d));
        // height over the longest side; below zero when it is turned over
        let good = |t: &[usize; 3], n: V3| {
            let p = t.map(at);
            let l = (0..3).map(|k| len(sub(p[(k + 1) % 3], p[k]))).fold(0.0, f64::max);
            let m = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            // (a sliver tilts far when one of its points is moved)
            let h = dot(m, n) / (l * l).max(1e-300);
            if h > 0.25 * len(m) / (l * l).max(1e-300) { h } else { h.min(0.0) }
        };
        const LOW: f64 = 0.0004;
        let mut now = tris.clone();
        let mut side: HashMap<(usize, usize), usize> = HashMap::new();
        for (i, (t, _)) in now.iter().enumerate() {
            for k in 0..3 {
                side.insert((t[k], t[(k + 1) % 3]), i);
            }
        }
        for _ in 0..20 {
            let mut any = false;
            for i in 0..now.len() {
                let (t, n) = now[i];
                let q = good(&t, n);
                if q >= LOW {
                    continue;
                }
                let best = (0..3)
                    .filter_map(|k| {
                        let (a, b) = (t[k], t[(k + 1) % 3]);
                        let j = *side.get(&(b, a)).filter(|&&j| !fixed.contains(&key(a, b)) && dot(n, now[j].1) > 0.85)?;
                        let (c, d) = (opposite(&t, a, b), opposite(&now[j].0, a, b));
                        if c == d || side.contains_key(&(c, d)) || side.contains_key(&(d, c)) {
                            return None;
                        }
                        let (x, y) = ([c, d, b], [d, c, a]);
                        let g = good(&x, n).min(good(&y, now[j].1));
                        (g > q.min(good(&now[j].0, now[j].1)) + 1e-9).then_some((g, j, x, y))
                    })
                    .max_by(|x, y| x.0.total_cmp(&y.0));
                if let Some((_, j, x, y)) = best {
                    for (i, new) in [(i, x), (j, y)] {
                        for k in 0..3 {
                            side.remove(&(now[i].0[k], now[i].0[(k + 1) % 3]));
                        }
                        now[i].0 = new;
                    }
                    for i in [i, j] {
                        for k in 0..3 {
                            side.insert((now[i].0[k], now[i].0[(k + 1) % 3]), i);
                        }
                    }
                    any = true;
                }
            }
            if !any {
                break;
            }
        }
        let mut bad: Vec<usize> = Vec::new();
        for (t, n) in &whole {
            let m = cross(sub(at(t[1]), at(t[0])), sub(at(t[2]), at(t[0])));
            if dot(m, *n) < 0.3 * len(m) * len(*n) {
                bad.extend(t);
            }
        }
        for (t, n) in &now {
            if good(t, *n) < LOW {
                bad.extend(t);
            }
        }
        bad.retain(|v| by.contains_key(v));
        if bad.is_empty() || by.is_empty() {
            for (&p, (t, _)) in own.iter().zip(&now) {
                polys[p] = t.to_vec();
            }
            break;
        }
        bad.sort_unstable();
        bad.dedup();
        for v in bad {
            if round < 4 {
                by.entry(v).and_modify(|d| *d = scale(*d, 0.5));
            } else {
                by.remove(&v);
            }
        }
        if round == 7 {
            return;
        }
    }
    for (v, d) in by {
        pos[v] = add(pos[v], d);
    }
}

/// Cut the surface along every line.
pub fn cut_mesh(s: &Surf, lines: &[SPath]) -> CutResult {
    let base: &Mesh = &s.mesh;
    let mut cut = Cutter { s, base, pos: base.pos.clone(), edge_pts: HashMap::new(), inner: HashMap::new(), segs: HashMap::new(), along: Vec::new(), uses: HashMap::new() };
    for (id, p) in lines.iter().enumerate() {
        cut.add_line(id, p);
    }
    let mut touched: HashSet<usize> = cut.segs.keys().copied().collect();
    for (&e, l) in &cut.edge_pts {
        if !l.is_empty() {
            touched.extend(base.edge_tris[e].iter().copied());
        }
    }
    let mut faces: Vec<usize> = touched.iter().copied().collect();
    faces.sort_unstable();
    let mut pieces: HashMap<usize, (HashMap<usize, P2>, HashSet<(usize, usize)>)> = HashMap::new();
    let mut found: Vec<(usize, usize, usize)> = Vec::new();
    for &t in &faces {
        let (at, done) = cut.arrange(t);
        let mut fixed = HashSet::new();
        for ((a, b), ids) in done {
            match cut.common_edge(t, a, b) {
                Some(e) => {
                    if !base.edge_real[e] {
                        // the hidden diagonal of a polygon becomes a real edge
                        touched.extend(base.edge_tris[e].iter().copied());
                    }
                    cut.along.extend(ids.iter().map(|&i| (e, a, b, i)));
                }
                None => {
                    fixed.insert((a, b));
                    found.extend(ids.iter().map(|&i| (a, b, i)));
                }
            }
        }
        if !fixed.is_empty() || at.len() > 3 {
            pieces.insert(t, (at, fixed));
        } else if (0..3).all(|k| base.edge_real[base.edge_id(base.tris[t][k], base.tris[t][(k + 1) % 3]).unwrap_or(0)]) {
            touched.remove(&t);
        }
    }
    // faces with a line only along their own real edges stay whole
    let diag: HashSet<usize> = cut.along.iter().filter(|a| !base.edge_real[a.0]).flat_map(|a| base.edge_tris[a.0].iter().copied()).collect();
    touched.retain(|t| pieces.contains_key(t) || diag.contains(t));
    let hit: HashSet<usize> = touched.iter().map(|&t| base.tri_poly[t]).collect();

    let mut of_poly: Vec<Vec<usize>> = vec![Vec::new(); base.polys.len()];
    for (t, &p) in base.tri_poly.iter().enumerate() {
        of_poly[p].push(t);
    }
    let mut polys = Vec::with_capacity(base.polys.len());
    let mut parent = Vec::with_capacity(base.polys.len());
    for (pi, poly) in base.polys.iter().enumerate() {
        if !hit.contains(&pi) {
            polys.push(poly.clone());
            parent.push(pi);
            continue;
        }
        for &t in &of_poly[pi] {
            let list = match pieces.get(&t) {
                Some((at, fixed)) => cut.triangulate(t, at, fixed),
                None => vec![base.tris[t]],
            };
            for tr in list {
                polys.push(tr.to_vec());
                parent.push(pi);
            }
        }
    }
    let chains: Vec<(Vec<usize>, usize, usize, usize)> = cut.along.iter().map(|&(e, a, b, i)| (cut.chain(e), a, b, i)).collect();
    for (ch, a, b, i) in &chains {
        if let (Some(x), Some(y)) = (ch.iter().position(|v| v == a), ch.iter().position(|v| v == b)) {
            for &v in &ch[x.min(y)..=x.max(y)] {
                if v != *a && v != *b {
                    cut.use_between(v, *i, *a, *b);
                }
            }
        }
    }
    let moves = cut.targets(lines);
    let mut keep: HashSet<(usize, usize)> = found.iter().map(|f| key(f.0, f.1)).collect();
    keep.extend(chains.iter().flat_map(|c| c.0.windows(2).map(|w| key(w[0], w[1]))));
    settle(base, &mut cut.pos, &mut polys, &parent, &keep, &moves);
    let mesh = Mesh::build(&base.name, cut.pos, polys);
    let mut sets: Vec<Vec<usize>> = vec![Vec::new(); lines.len()];
    let mut put = |a: usize, b: usize, i: usize| {
        if let Some(e) = mesh.edge_id(a, b).filter(|&e| mesh.edge_real[e]) {
            sets[i].push(e);
        }
    };
    for (a, b, i) in found {
        put(a, b, i);
    }
    for (ch, a, b, i) in chains {
        if let (Some(x), Some(y)) = (ch.iter().position(|&v| v == a), ch.iter().position(|&v| v == b)) {
            for w in ch[x.min(y)..=x.max(y)].windows(2) {
                put(w[0], w[1], i);
            }
        }
    }
    for l in &mut sets {
        l.sort_unstable();
        l.dedup();
    }
    CutResult { mesh, curve_edges: sets, poly_parent: parent }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::tests::{cube, grid, sphere};
    use std::f64::consts::{PI, TAU};
    use std::sync::Arc;

    fn line(s: &Surf, pts: &[V3], closed: bool) -> SPath {
        let l: Vec<Loc> = pts.iter().map(|&p| s.loc(&s.closest(p))).collect();
        let mut out = SPath { locs: vec![l[0]], tris: vec![] };
        let n = l.len();
        for i in 0..if closed { n } else { n - 1 } {
            if !crate::surface::same_loc(&l[i], &l[(i + 1) % n]) {
                out.join(s.geodesic(l[i], l[(i + 1) % n]).unwrap());
            }
        }
        out
    }

    fn validate(s: &Surf, r: &CutResult) {
        let (b, m) = (&s.mesh, &r.mesh);
        assert_eq!(r.poly_parent.len(), m.polys.len());
        for (p, q) in m.pos.iter().zip(&b.pos) {
            assert!(len(sub(*p, *q)) < 0.05 * s.diag, "a point moved far");
        }
        let flat = b.tri_normal.iter().all(|n| dot(*n, b.tri_normal[0]) > 1.0 - 1e-9);
        assert!((b.total_area() - m.total_area()).abs() < if flat { 1e-6 } else { 0.02 } * b.total_area(), "area {} -> {}", b.total_area(), m.total_area());
        for (t, &a) in m.tri_area.iter().enumerate() {
            assert!(a > 1e-9 * b.total_area() / b.tris.len() as f64, "flat triangle {t} area {a}");
        }
        for (p, &q) in r.poly_parent.iter().enumerate() {
            assert!(dot(m.poly_normal(p), b.poly_normal(q)) > 0.2, "polygon {p} turned over");
        }
        // open borders keep their length: a gap between faces would add border
        let rim = |m: &Mesh| (0..m.edges.len()).filter(|&e| m.edge_tris[e].len() == 1).map(|e| m.edge_len(e)).sum::<f64>();
        assert!((rim(b) - rim(m)).abs() < 1e-3 * s.diag, "border {} -> {}", rim(b), rim(m));
        assert!(m.edge_tris.iter().all(|t| t.len() <= 2));
    }

    /// (every point of the line has two neighbours or is an end, number of ends)
    fn ends(m: &Mesh, edges: &[usize]) -> (bool, usize) {
        let mut nb: HashMap<usize, Vec<usize>> = HashMap::new();
        for &e in edges {
            let [a, b] = m.edges[e];
            nb.entry(a).or_default().push(b);
            nb.entry(b).or_default().push(a);
        }
        let Some(&st) = nb.keys().next() else { return (false, 0) };
        let mut seen = HashSet::from([st]);
        let mut stack = vec![st];
        while let Some(v) = stack.pop() {
            for &w in &nb[&v] {
                if seen.insert(w) {
                    stack.push(w);
                }
            }
        }
        (seen.len() == nb.len(), nb.values().filter(|l| l.len() == 1).count())
    }

    fn areas(m: &Mesh, lines: &[Vec<usize>]) -> Vec<f64> {
        let mut seams = vec![false; m.edges.len()];
        for &e in lines.iter().flatten() {
            seams[e] = true;
        }
        let mut a: Vec<f64> = crate::unfold::build_islands(m, &seams).iter().map(|i| i.area3d).collect();
        a.sort_by(|x, y| x.total_cmp(y));
        a
    }

    fn circle(c: V3, r: f64, n: usize) -> Vec<V3> {
        (0..n).map(|k| { let t = TAU * k as f64 / n as f64; [c[0] + r * t.cos(), c[1] + r * t.sin(), c[2]] }).collect()
    }

    #[test]
    fn nothing_drawn_changes_nothing() {
        let s = Surf::new(Arc::new(grid(4)));
        let r = cut_mesh(&s, &[]);
        assert_eq!(r.mesh.polys, s.mesh.polys);
    }

    #[test]
    fn an_open_line_ends_exactly_where_it_was_drawn() {
        let s = Surf::new(Arc::new(grid(6)));
        let (a, b) = ([1.4, 1.65, 0.0], [4.35, 3.6, 0.0]);
        let r = cut_mesh(&s, &[line(&s, &[a, b], false)]);
        validate(&s, &r);
        assert_eq!(ends(&r.mesh, &r.curve_edges[0]), (true, 2));
        for q in [a, b] {
            assert!(r.mesh.pos.iter().any(|p| len(sub(*p, q)) < 1e-9), "no point at {q:?}");
        }
        let l: f64 = r.curve_edges[0].iter().map(|&e| r.mesh.edge_len(e)).sum();
        assert!((l - len(sub(a, b))).abs() < 0.01);
        assert_eq!(areas(&r.mesh, &r.curve_edges).len(), 1);
    }

    #[test]
    fn a_loop_inside_one_single_face_cuts_a_piece() {
        // two huge triangles, the loop touches none of their edges
        let m = Mesh::build("quad", vec![[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]], vec![vec![0, 1, 2, 3]]);
        let s = Surf::new(Arc::new(m));
        let r = cut_mesh(&s, &[line(&s, &circle([7.0, 2.5, 0.0], 1.2, 24), true)]);
        validate(&s, &r);
        let a = areas(&r.mesh, &r.curve_edges);
        assert_eq!(a.len(), 2);
        assert!((a[0] - PI * 1.44).abs() < 0.1, "{a:?}");
    }

    #[test]
    fn loops_cut_pieces_on_every_shape() {
        for (m, c) in [(grid(6), [3.0, 3.0, 0.0]), (cube(4), [0.3, 0.2, 1.0]), (sphere(24, 16), [0.2, 0.1, 1.0]), (sphere(8, 5), [0.3, 0.1, 1.0])] {
            let s = Surf::new(Arc::new(m));
            for r0 in [0.05, 0.3, 0.75, 1.4] {
                let r = cut_mesh(&s, &[line(&s, &circle(c, r0, 20), true)]);
                validate(&s, &r);
                assert_eq!(ends(&r.mesh, &r.curve_edges[0]), (true, 0), "{} r {r0}", s.mesh.name);
                assert_eq!(areas(&r.mesh, &r.curve_edges).len(), 2, "{} r {r0}", s.mesh.name);
            }
        }
    }

    #[test]
    fn a_line_from_seam_to_seam_splits_the_piece() {
        let s = Surf::new(Arc::new(grid(6)));
        let a = line(&s, &[[0.0, 1.37, 0.0], [6.0, 1.81, 0.0]], false);
        let b = line(&s, &[[0.0, 4.2, 0.0], [6.0, 4.4, 0.0]], false);
        // ends placed on the two lines, away from any mesh edge
        let (p, q) = (s.leg_point(&a, a.tris.len() / 2, 0.4), s.leg_point(&b, b.tris.len() / 2, 0.6));
        let c = s.geodesic(s.loc(&p), s.loc(&q)).unwrap();
        for order in [[0, 1, 2], [2, 0, 1]] {
            let all = [a.clone(), b.clone(), c.clone()];
            let r = cut_mesh(&s, &order.map(|i| all[i].clone()));
            validate(&s, &r);
            assert_eq!(areas(&r.mesh, &r.curve_edges).len(), 4);
        }
    }

    #[test]
    fn crossing_and_figure_eight() {
        let s = Surf::new(Arc::new(grid(6)));
        let a = line(&s, &[[0.0, 2.8, 0.0], [6.0, 4.0, 0.0]], false);
        let b = line(&s, &[[2.2, 0.0, 0.0], [3.1, 6.0, 0.0]], false);
        let r = cut_mesh(&s, &[a, b]);
        validate(&s, &r);
        assert_eq!(areas(&r.mesh, &r.curve_edges).len(), 4);
        let e: Vec<V3> = (0..32).map(|k| { let t = TAU * k as f64 / 32.0; [3.3 + 2.2 * t.sin(), 2.6 + 1.6 * t.sin() * t.cos(), 0.0] }).collect();
        let r = cut_mesh(&s, &[line(&s, &e, true)]);
        validate(&s, &r);
        assert_eq!(areas(&r.mesh, &r.curve_edges).len(), 3);
    }

    #[test]
    fn a_line_along_mesh_edges_uses_them() {
        let s = Surf::new(Arc::new(grid(6)));
        let r = cut_mesh(&s, &[line(&s, &[[0.0, 3.0, 0.0], [6.0, 3.0, 0.0]], false)]);
        validate(&s, &r);
        assert_eq!(r.mesh.polys, s.mesh.polys);
        assert_eq!(areas(&r.mesh, &r.curve_edges).len(), 2);
        // along the hidden diagonals of the quads
        let r = cut_mesh(&s, &[line(&s, &[[0.0, 0.0, 0.0], [6.0, 6.0, 0.0]], false)]);
        validate(&s, &r);
        assert_eq!(areas(&r.mesh, &r.curve_edges).len(), 2);
    }

    /// How far the cut runs beside the line, and its sharpest turn (degrees) on smooth lines.
    fn dents(s: &Surf, p: &SPath, r: &CutResult, i: usize) -> (f64, f64) {
        let ps = s.path_pos(p);
        let m = &r.mesh;
        let mut nb: HashMap<usize, Vec<usize>> = HashMap::new();
        for &e in &r.curve_edges[i] {
            let [a, b] = m.edges[e];
            nb.entry(a).or_default().push(b);
            nb.entry(b).or_default().push(a);
        }
        let (mut off, mut turn) = (0.0f64, 0.0f64);
        for (&v, l) in &nb {
            let q = m.pos[v];
            let d = ps.windows(2).map(|w| {
                let x = sub(w[1], w[0]);
                let t = (dot(sub(q, w[0]), x) / dot(x, x).max(1e-300)).clamp(0.0, 1.0);
                len(sub(q, add(w[0], scale(x, t))))
            }).fold(f64::MAX, f64::min);
            off = off.max(d);
            if let [a, b] = l[..] {
                let (x, y) = (sub(q, m.pos[a]), sub(m.pos[b], q));
                turn = turn.max(len(cross(x, y)).atan2(dot(x, y)).to_degrees());
            }
        }
        (off, turn)
    }

    #[test]
    fn smooth_lines_have_no_dents() {
        let (mut n, mut bad) = (0, Vec::new());
        let ss = [grid(6), sphere(24, 16), crate::mesh::sample(crate::mesh::Sample::Beanie).0].map(|m| Surf::new(Arc::new(m)));
        for s in &ss {
            let (lo, hi) = s.mesh.bounds();
            for k in 0..200 {
                let r = s.diag * (0.05 + 0.0011 * k as f64);
                let c: V3 = std::array::from_fn(|x| lo[x] + (hi[x] - lo[x]) * if x == 2 { 1.0 } else { 0.4 + 0.00137 * k as f64 });
                let l = line(s, &circle(c, r, 60), true);
                // (lines that bend sharply themselves, or run out over the border, show nothing)
                let ps = s.path_pos(&l);
                let bend = ps.windows(3).map(|w| { let (x, y) = (sub(w[1], w[0]), sub(w[2], w[1])); len(cross(x, y)).atan2(dot(x, y)).to_degrees() }).fold(0.0, f64::max);
                if bend > 25.0 || (s.mesh.name == "grid" && c[0] + r > 5.9) {
                    continue;
                }
                let cut = cut_mesh(s, std::slice::from_ref(&l));
                validate(s, &cut);
                let d = dents(s, &l, &cut, 0);
                n += 1;
                if d.0 / s.edge > 0.004 || d.1 > 45.0 {
                    bad.push(format!("{} {k}: off {:.4} of an edge, turn {:.0}", s.mesh.name, d.0 / s.edge, d.1));
                }
            }
        }
        // (a crowded corner may still hold a point back a little)
        assert!(n > 300 && bad.len() <= 2, "{n} lines: {bad:#?}");
    }

    #[test]
    fn random_lines_never_break() {
        let seed = std::cell::Cell::new(0x2545F4914F6CDD1Du64);
        let rnd = || {
            let mut s = seed.get();
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            seed.set(s);
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let ss = [grid(5), sphere(12, 8), cube(3), cube(1), crate::mesh::sample(crate::mesh::Sample::Beanie).0].map(|m| Surf::new(Arc::new(m)));
        for it in 0..2500 {
            let s = &ss[it % ss.len()];
            let (lo, hi) = s.mesh.bounds();
            let size = sub(hi, lo);
            let rp = || -> V3 { std::array::from_fn(|k| lo[k] + size[k] * (rnd() * 1.2 - 0.1)) };
            let mut lines = Vec::new();
            let mut closed = Vec::new();
            for _ in 0..1 + (rnd() * 4.0) as usize {
                let pts: Vec<V3> = if rnd() < 0.5 {
                    (0..2 + (rnd() * 6.0) as usize).map(|_| rp()).collect()
                } else {
                    let mut p = rp();
                    let st = s.diag * (0.004 + 0.05 * rnd());
                    (0..10 + (rnd() * 40.0) as usize).map(|_| { p = std::array::from_fn(|k| p[k] + st * (rnd() - 0.4)); p }).collect()
                };
                let c = rnd() < 0.4;
let pts = if c {
                    // a loop lying flat on the surface around some place
                    let t = (rnd() * s.mesh.tris.len() as f64) as usize;
                    let [p0, p1, p2] = s.mesh.tris[t].map(|v| s.mesh.pos[v]);
                    let o = s.pt(&crate::surface::SurfPt { tri: t, bary: [0.2, 0.3, 0.5] });
                    let x = scale(sub(p1, p0), 1.0 / len(sub(p1, p0)));
                    let n = cross(x, sub(p2, p0));
                    let y = scale(cross(n, x), 1.0 / len(n));
                    let r = s.diag * (0.04 + 0.12 * rnd());
                    circle([0.0; 3], r, 12 + (rnd() * 20.0) as usize).iter().map(|q| add(o, add(scale(x, q[0]), scale(y, q[1])))).collect()
                } else {
                    pts
                };
                let mut l = line(s, &pts, c);
                if let (Some(o), true) = (lines.last(), rnd() < 0.3) {
                    // ends on the line drawn before
                    let o: &SPath = o;
                    if !o.tris.is_empty() && !c {
                        let p = s.leg_point(o, (rnd() * o.tris.len() as f64) as usize, rnd());
                        if let Some(g) = s.geodesic(*l.locs.last().unwrap(), s.loc(&p)) {
                            l.join(g);
                        }
                    }
                }
                closed.push(c);
                lines.push(l);
            }
            let r = cut_mesh(s, &lines);
            validate(s, &r);
            for (i, ce) in r.curve_edges.iter().enumerate() {
                if ce.is_empty() {
                    continue;
                }
                let (one, loose) = ends(&r.mesh, ce);
                assert!(one, "round {it}: line {i} came apart");
// a loop stays a loop; squeezed against a border or a mesh point it may keep a stub
                let stub = |e: usize| r.mesh.edges[e].iter().any(|v| ce.iter().filter(|&&x| r.mesh.edges[x].contains(v)).count() == 1);
                let open = s.mesh.edge_tris.iter().any(|t| t.len() == 1);
                assert!(!closed[i] || open || ce.iter().all(|&e| !stub(e) || r.mesh.edge_len(e) < 0.05 * s.edge), "round {it}: loop {i} has {loose} loose ends on {}", s.mesh.name);
            }
        }
    }
}
