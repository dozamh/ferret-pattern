//! Islands, automatic cuts, flattening (conformal start + length-keeping optimize),
//! real-space scaling and stretch measurement. See MECHANICS.md for the sources.

use crate::solve;
use crate::mesh::{self, Mesh, V3};
use std::collections::{BinaryHeap, HashMap, VecDeque};

pub type V2 = [f64; 2];

#[derive(Clone)]
pub struct Island {
    pub tris: Vec<usize>,
    pub corner: Vec<[usize; 3]>,
    pub vert_global: Vec<usize>,
    /// flattened coordinates, centimetres, centred on the origin
    pub uv: Vec<V2>,
    pub area3d: f64,
    /// boundary half-edges (local a, local b, global edge); material on the left
    pub bedges: Vec<(usize, usize, usize)>,
    pub loops: Vec<Vec<usize>>,
    pub euler: i64,
    // placement on the fabric
    pub angle: f64,
    pub offset: V2,
    pub mirror: bool,
    pub stretch: Vec<f64>,
    /// user name of the piece ("" = "Piece n")
    pub name: String,
    /// user colour of the piece
    pub color: Option<[u8; 3]>,
    /// fixed piece direction on the fabric in degrees (None = automatic)
    pub dir: Option<f64>,
    /// index into the project's fabric list (its colour and seam allowance are copied below)
    pub fabric: usize,
    /// seam allowance of this piece's fabric, cm (None = the layout default)
    pub allow: Option<f64>,
    /// boundary half-edges (local a, local b) that are relief seams, sorted, and their own
    /// seam allowance
    pub relief: Vec<(usize, usize)>,
    pub relief_allow: f64,
    /// packing leaves this piece where it is
    pub pin: bool,
    /// placement (angle, offset) of the paper copy, when its fabric shows one
    pub paper: Option<(f64, V2)>,
    /// the fabric grain as a direction on the model (set with the Grain tool); the piece's
    /// direction on the fabric follows it every time the piece is unwrapped again
    pub grain3: Option<V3>,
    /// where on the model that direction was drawn: it is read there, not over the whole piece
    pub grain_at: Option<V3>,
    /// the person set the grain of this piece. Until then it has an automatic direction for the
    /// layout, and no grain line is shown or printed
    pub grain: bool,
    /// a piece from a photo: it has no triangles on the model (`tris` and `vert_global` are empty).
    /// These come after the pieces of the model in the list.
    pub scan: Option<Box<crate::scan::Scan>>,
}

impl Island {
    /// The triangle of the piece (local number) nearest to a place on the model, and the weights
    /// of its corners there. `None`: the middle of the piece.
    pub fn spot(&self, m: &Mesh, at: Option<V3>) -> Option<(usize, [f64; 3])> {
        let at = at.unwrap_or_else(|| {
            let (mut c, mut w) = ([0.0; 3], 0.0);
            for &t in &self.tris {
                let tc = m.tris[t].iter().fold([0.0; 3], |s, &v| mesh::add(s, mesh::scale(m.pos[v], 1.0 / 3.0)));
                c = mesh::add(c, mesh::scale(tc, m.tri_area[t]));
                w += m.tri_area[t];
            }
            mesh::scale(c, 1.0 / w.max(1e-30))
        });
        let mut best: Option<(f64, usize, [f64; 3])> = None;
        for (lt, &t) in self.tris.iter().enumerate() {
            let p = m.tris[t].map(|v| m.pos[v]);
            let w = crate::surface::closest_bary(at, p[0], p[1], p[2]);
            let q = (0..3).fold([0.0; 3], |s, k| mesh::add(s, mesh::scale(p[k], w[k])));
            let d = mesh::len(mesh::sub(q, at));
            if best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, lt, w));
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// Piece angle (degrees) that makes the surface direction `g` run up the fabric (+Y). It is
    /// read around `at`: far from there, on a piece that wraps around the model, the same
    /// direction in space runs another way on the fabric.
    pub fn angle_for_grain(&self, m: &Mesh, g: V3, at: Option<V3>) -> Option<f64> {
        self.angle_for(m, at, &|_| Some(g))
    }

    /// Direction on the surface of triangle lt of the piece that runs up the fabric.
    pub fn up_on(&self, m: &Mesh, lt: usize) -> Option<V3> {
        let c = self.corner.get(lt)?;
        let w = c.map(|v| self.world_uv(v));
        let e1 = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let e2 = [w[2][0] - w[0][0], w[2][1] - w[0][1]];
        let det = e1[0] * e2[1] - e1[1] * e2[0];
        if det.abs() < 1e-12 {
            return None;
        }
        let (a, b) = (-e2[0] / det, e1[0] / det);
        let tv = m.tris.get(*self.tris.get(lt)?)?;
        let p0 = m.pos[tv[0]];
        let d = mesh::add(mesh::scale(mesh::sub(m.pos[tv[1]], p0), a), mesh::scale(mesh::sub(m.pos[tv[2]], p0), b));
        (mesh::len(d) > 1e-12).then(|| mesh::norm(d))
    }

    /// A place of the model as this piece has it: how far it is from the piece.
    pub fn gap_to(&self, m: &Mesh, at: V3) -> f64 {
        let Some((lt, w)) = self.spot(m, Some(at)) else { return f64::MAX };
        mesh::len(mesh::sub(self.on_model(m, lt, w), at))
    }

    pub fn on_model(&self, m: &Mesh, lt: usize, w: [f64; 3]) -> V3 {
        let tv = m.tris[self.tris[lt]];
        (0..3).fold([0.0; 3], |s, k| mesh::add(s, mesh::scale(m.pos[tv[k]], w[k])))
    }

    /// The same for a direction that differs from triangle to triangle: `dir` gives it for each
    /// triangle of the model.
    pub fn angle_for(&self, m: &Mesh, at: Option<V3>, dir: &dyn Fn(usize) -> Option<V3>) -> Option<f64> {
        let near = match at {
            Some(_) => {
                let (lt, w) = self.spot(m, at)?;
                let p = m.tris[self.tris[lt]].map(|v| m.pos[v]);
                Some(((0..3).fold([0.0; 3], |s, k| mesh::add(s, mesh::scale(p[k], w[k]))), lt))
            }
            None => None,
        };
        let r = (self.area3d.max(0.0).sqrt() * 0.06).max(1e-9);
        let mut sum = [0.0f64; 2];
        for (lt, &t) in self.tris.iter().enumerate() {
            let Some(g) = dir(t) else { continue };
            let c = self.corner[lt];
            let tv = m.tris[t];
            let p0 = m.pos[tv[0]];
            let e1 = mesh::sub(m.pos[tv[1]], p0);
            let e2 = mesh::sub(m.pos[tv[2]], p0);
            // g in the triangle plane as a mix of its two edges
            let (d11, d12, d22) = (mesh::dot(e1, e1), mesh::dot(e1, e2), mesh::dot(e2, e2));
            let (g1, g2) = (mesh::dot(g, e1), mesh::dot(g, e2));
            let den = d11 * d22 - d12 * d12;
            if den.abs() < 1e-18 {
                continue;
            }
            let a = (d22 * g1 - d12 * g2) / den;
            let b = (d11 * g2 - d12 * g1) / den;
            // the same mix of the flat edges (mirror applied, rotation not)
            let fl = |i: usize| {
                let p = self.uv[c[i]];
                [if self.mirror { -p[0] } else { p[0] }, p[1]]
            };
            let (q0, q1, q2) = (fl(0), fl(1), fl(2));
            let v = [a * (q1[0] - q0[0]) + b * (q2[0] - q0[0]), a * (q1[1] - q0[1]) + b * (q2[1] - q0[1])];
            let l = v[0].hypot(v[1]);
            if l < 1e-12 {
                continue;
            }
            let mut w = m.tri_area[t];
            if let Some((at, lt0)) = near {
                let tc = tv.iter().fold([0.0; 3], |s, &v| mesh::add(s, mesh::scale(m.pos[v], 1.0 / 3.0)));
                let d = mesh::len(mesh::sub(tc, at)) / r;
                w *= if lt == lt0 { 1.0 } else { (-d * d).exp() * mesh::dot(m.tri_normal[t], m.tri_normal[self.tris[lt0]]).max(0.0) };
            }
            sum[0] += v[0] / l * w;
            sum[1] += v[1] / l * w;
        }
        if sum[0].hypot(sum[1]) < 1e-12 {
            return None;
        }
        Some((90.0 - sum[1].atan2(sum[0]).to_degrees()).rem_euclid(360.0))
    }

    /// Outline first, holes after it, for a piece that is flat now but not one simple shape.
    pub fn sort_loops(&mut self) {
        if self.loops.len() > 1 {
            let area = |l: &Vec<usize>| (0..l.len()).map(|i| (self.uv[l[i]], self.uv[l[(i + 1) % l.len()]])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs();
            let mut l: Vec<(f64, Vec<usize>)> = std::mem::take(&mut self.loops).into_iter().map(|l| (area(&l), l)).collect();
            l.sort_by(|a, b| b.0.total_cmp(&a.0));
            self.loops = l.into_iter().map(|x| x.1).collect();
        }
    }

    pub fn is_disk(&self) -> bool {
        self.euler == 1 && self.loops.len() == 1
    }

    /// One flat shape, perhaps with loose slits in it: a slit runs along each of its edges twice,
    /// once per side, and does not keep a piece from lying flat the way an open end does.
    pub fn lies_flat(&self) -> bool {
        let slit = |l: &Vec<usize>| {
            let mut e: Vec<(usize, usize)> = (0..l.len()).map(|i| (self.vert_global[l[i]], self.vert_global[l[(i + 1) % l.len()]])).map(|(a, b)| (a.min(b), a.max(b))).collect();
            e.sort_unstable();
            e.chunks(2).all(|p| p.len() == 2 && p[0] == p[1])
        };
        let slits = self.loops.iter().filter(|l| slit(l)).count();
        self.is_disk() || self.loops.len() == slits + 1 && self.euler + slits as i64 == 1
    }

    pub fn world(&self, p: V2) -> V2 {
        let x = if self.mirror { -p[0] } else { p[0] };
        let (s, c) = self.angle.sin_cos();
        [
            c * x - s * p[1] + self.offset[0],
            s * x + c * p[1] + self.offset[1],
        ]
    }

    pub fn world_uv(&self, i: usize) -> V2 {
        self.world(self.uv[i])
    }

    pub fn uv_area(&self) -> f64 {
        let mut a = 0.0;
        for c in &self.corner {
            a += tri_area2(self.uv[c[0]], self.uv[c[1]], self.uv[c[2]]);
        }
        a
    }

    pub fn perimeter(&self) -> f64 {
        self.bedges
            .iter()
            .map(|&(a, b, _)| dist2(self.uv[a], self.uv[b]))
            .sum()
    }

    pub fn bbox_world(&self) -> (V2, V2) {
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        for i in 0..self.uv.len() {
            let p = self.world_uv(i);
            lo[0] = lo[0].min(p[0]);
            lo[1] = lo[1].min(p[1]);
            hi[0] = hi[0].max(p[0]);
            hi[1] = hi[1].max(p[1]);
        }
        (lo, hi)
    }
}

pub fn tri_area2(a: V2, b: V2, c: V2) -> f64 {
    0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
}
pub fn dist2(a: V2, b: V2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

struct Uf(Vec<usize>);
impl Uf {
    fn new(n: usize) -> Self {
        Uf((0..n).collect())
    }
    fn find(&mut self, x: usize) -> usize {
        let mut r = x;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut y = x;
        while self.0[y] != r {
            let n = self.0[y];
            self.0[y] = r;
            y = n;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) -> bool {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.0[ra] = rb;
            true
        } else {
            false
        }
    }
}

/// An edge can be crossed inside an island when exactly two triangles share it and it is no seam.
fn crossable(m: &Mesh, seams: &[bool], e: usize) -> bool {
    m.edge_tris[e].len() == 2 && !(m.edge_real[e] && seams[e])
}

/// Split the mesh into islands along seams and open borders (topology only, no flattening).
pub fn build_islands(m: &Mesh, seams: &[bool]) -> Vec<Island> {
    let nt = m.tris.len();
    let mut uf = Uf::new(nt);
    for e in 0..m.edges.len() {
        if crossable(m, seams, e) {
            uf.union(m.edge_tris[e][0], m.edge_tris[e][1]);
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for t in 0..nt {
        groups.entry(uf.find(t)).or_default().push(t);
    }
    let mut keys: Vec<usize> = groups.keys().copied().collect();
    keys.sort_by_key(|k| groups[k][0]);
    keys.into_iter()
        .map(|k| island_from_tris(m, seams, groups.remove(&k).unwrap()))
        .collect()
}

fn island_from_tris(m: &Mesh, seams: &[bool], tris: Vec<usize>) -> Island {
    let local_of: HashMap<usize, usize> = tris.iter().enumerate().map(|(i, &t)| (t, i)).collect();
    let n = tris.len();
    // corners: union across crossable edges so vertices split where seams run
    let mut uf = Uf::new(n * 3);
    let corner_of = |lt: usize, v: usize| -> usize {
        let t = m.tris[tris[lt]];
        let k = t.iter().position(|&x| x == v).unwrap();
        lt * 3 + k
    };
    for (lt, &t) in tris.iter().enumerate() {
        let tv = m.tris[t];
        for k in 0..3 {
            let (a, b) = (tv[k], tv[(k + 1) % 3]);
            let e = m.edge_id(a, b).unwrap();
            if !crossable(m, seams, e) {
                continue;
            }
            let other = if m.edge_tris[e][0] == t {
                m.edge_tris[e][1]
            } else {
                m.edge_tris[e][0]
            };
            if let Some(&lo) = local_of.get(&other) {
                if lo > lt {
                    uf.union(corner_of(lt, a), corner_of(lo, a));
                    uf.union(corner_of(lt, b), corner_of(lo, b));
                }
            }
        }
    }
    let mut root_idx: HashMap<usize, usize> = HashMap::new();
    let mut vert_global = Vec::new();
    let mut corner = Vec::with_capacity(n);
    for (lt, &t) in tris.iter().enumerate() {
        let tv = m.tris[t];
        let mut c = [0; 3];
        for k in 0..3 {
            let r = uf.find(lt * 3 + k);
            let id = *root_idx.entry(r).or_insert_with(|| {
                vert_global.push(tv[k]);
                vert_global.len() - 1
            });
            c[k] = id;
        }
        corner.push(c);
    }
    // boundary half-edges
    let mut half: HashMap<(usize, usize), usize> = HashMap::new();
    for (lt, c) in corner.iter().enumerate() {
        let tv = m.tris[tris[lt]];
        for k in 0..3 {
            let e = m.edge_id(tv[k], tv[(k + 1) % 3]).unwrap();
            half.insert((c[k], c[(k + 1) % 3]), e);
        }
    }
    let mut bedges = Vec::new();
    let mut uniq = std::collections::HashSet::new();
    for (&(a, b), &e) in &half {
        uniq.insert(if a < b { (a, b) } else { (b, a) });
        if !half.contains_key(&(b, a)) {
            bedges.push((a, b, e));
        }
    }
    bedges.sort();
    let euler = vert_global.len() as i64 - uniq.len() as i64 + n as i64;
    let loops = trace_loops(&bedges);
    let area3d = tris.iter().map(|&t| m.tri_area[t]).sum();
    Island {
        uv: vec![[0.0, 0.0]; vert_global.len()],
        stretch: vec![1.0; n],
        tris,
        corner,
        vert_global,
        area3d,
        bedges,
        loops,
        euler,
        angle: 0.0,
        offset: [0.0, 0.0],
        mirror: false,
        name: String::new(),
        color: None,
        dir: None,
        fabric: 0,
        allow: None,
        relief: Vec::new(),
        relief_allow: 0.0,
        pin: false,
        paper: None,
        grain3: None,
        grain_at: None,
        grain: false,
        scan: None,
    }
}

fn trace_loops(bedges: &[(usize, usize, usize)]) -> Vec<Vec<usize>> {
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(a, b, _) in bedges {
        next.entry(a).or_default().push(b);
    }
    let mut used: std::collections::HashSet<(usize, usize)> = Default::default();
    let mut loops = Vec::new();
    for &(a, b, _) in bedges {
        if used.contains(&(a, b)) {
            continue;
        }
        let mut lp = vec![a];
        used.insert((a, b));
        let mut cur = b;
        let mut guard = 0;
        while cur != a && guard < bedges.len() + 2 {
            lp.push(cur);
            let nx = next
                .get(&cur)
                .and_then(|v| v.iter().find(|&&n| !used.contains(&(cur, n))).copied());
            match nx {
                Some(n) => {
                    used.insert((cur, n));
                    cur = n;
                }
                None => break,
            }
            guard += 1;
        }
        loops.push(lp);
    }
    loops
}

// ------------------------------------------------------------------ automatic cuts

/// Interior real edges of an island as a local graph: adjacency (neighbour, global edge, length).
fn local_graph(m: &Mesh, isl: &Island, interior_only: bool) -> Vec<Vec<(usize, usize, f64)>> {
    let mut adj = vec![Vec::new(); isl.vert_global.len()];
    let bset: std::collections::HashSet<(usize, usize)> = isl
        .bedges
        .iter()
        .flat_map(|&(a, b, _)| [(a, b), (b, a)])
        .collect();
    let mut seen = std::collections::HashSet::new();
    for (lt, c) in isl.corner.iter().enumerate() {
        let tv = m.tris[isl.tris[lt]];
        for k in 0..3 {
            let (a, b) = (c[k], c[(k + 1) % 3]);
            let e = m.edge_id(tv[k], tv[(k + 1) % 3]).unwrap();
            if !m.edge_real[e] {
                continue;
            }
            if interior_only && bset.contains(&(a, b)) {
                continue;
            }
            let kk = if a < b { (a, b) } else { (b, a) };
            if !seen.insert(kk) {
                continue;
            }
            let l = m.edge_len(e);
            adj[a].push((b, e, l));
            adj[b].push((a, e, l));
        }
    }
    adj
}

#[derive(PartialEq)]
struct St(f64, usize);
impl Eq for St {}
impl PartialOrd for St {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for St {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.partial_cmp(&self.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    }
}

/// Multi-source Dijkstra; returns (dist, prev (vertex, edge)).
fn dijkstra(
    adj: &[Vec<(usize, usize, f64)>],
    src: &[usize],
) -> (Vec<f64>, Vec<Option<(usize, usize)>>) {
    let mut d = vec![f64::INFINITY; adj.len()];
    let mut prev = vec![None; adj.len()];
    let mut h = BinaryHeap::new();
    for &s in src {
        d[s] = 0.0;
        h.push(St(0.0, s));
    }
    while let Some(St(dv, v)) = h.pop() {
        if dv > d[v] {
            continue;
        }
        for &(w, e, l) in &adj[v] {
            let nd = dv + l;
            if nd < d[w] {
                d[w] = nd;
                prev[w] = Some((v, e));
                h.push(St(nd, w));
            }
        }
    }
    (d, prev)
}

fn path_edges(prev: &[Option<(usize, usize)>], mut v: usize) -> Vec<usize> {
    let mut out = Vec::new();
    while let Some((p, e)) = prev[v] {
        out.push(e);
        v = p;
    }
    out
}

/// Add seams until every island can lie flat as one piece. Returns how many edges were added.
pub fn ensure_flat_pieces(m: &Mesh, seams: &mut [bool]) -> usize {
    let mut added = 0;
    for _round in 0..8 {
        let islands = build_islands(m, seams);
        let mut changed = false;
        for isl in &islands {
            if isl.lies_flat() {
                continue;
            }
            let new = cut_island(m, isl);
            for e in new {
                if !seams[e] {
                    seams[e] = true;
                    added += 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    added
}

fn cut_island(m: &Mesh, isl: &Island) -> Vec<usize> {
    let nb = isl.loops.len();
    let adj_in = local_graph(m, isl, true);
    if nb == 0 {
        // closed: cut between the two farthest points
        let (d0, _) = dijkstra(&adj_in, &[0]);
        let p = argmax(&d0);
        let (d1, prev) = dijkstra(&adj_in, &[p]);
        let q = argmax(&d1);
        let mut path = path_edges(&prev, q);
        if path.is_empty() {
            if let Some(&(_, e, _)) = adj_in[p].first() {
                path.push(e);
            }
        }
        return path;
    }
    if nb == 2 && isl.euler == 0 {
        // tube: shortest line joining the two open ends
        let (d, prev) = dijkstra(&adj_in, &isl.loops[0]);
        let target = isl.loops[1]
            .iter()
            .copied()
            .min_by(|&a, &b| d[a].partial_cmp(&d[b]).unwrap());
        if let Some(t) = target {
            if d[t].is_finite() {
                return path_edges(&prev, t);
            }
        }
    }
    general_cut(m, isl)
}

fn argmax(d: &[f64]) -> usize {
    let mut best = 0;
    for i in 0..d.len() {
        if d[i].is_finite() && (!d[best].is_finite() || d[i] > d[best]) {
            best = i;
        }
    }
    best
}

/// Cut graph: everything not crossed by a spanning tree of the faces, with dangling branches pruned.
fn general_cut(m: &Mesh, isl: &Island) -> Vec<usize> {
    let n = isl.tris.len();
    let local_of: HashMap<usize, usize> =
        isl.tris.iter().enumerate().map(|(i, &t)| (t, i)).collect();
    // dual edges: (weight, tri a, tri b, local va, local vb, global e)
    let mut dual = Vec::new();
    for (lt, c) in isl.corner.iter().enumerate() {
        let t = isl.tris[lt];
        let tv = m.tris[t];
        for k in 0..3 {
            let e = m.edge_id(tv[k], tv[(k + 1) % 3]).unwrap();
            if m.edge_tris[e].len() != 2 {
                continue;
            }
            let other = if m.edge_tris[e][0] == t {
                m.edge_tris[e][1]
            } else {
                m.edge_tris[e][0]
            };
            if let Some(&lo) = local_of.get(&other) {
                if lo > lt && crossable_local(isl, c[k], c[(k + 1) % 3]) {
                    let w = if m.edge_real[e] {
                        1.0 / (1e-9 + m.edge_len(e))
                    } else {
                        -1.0
                    };
                    dual.push((w, lt, lo, c[k], c[(k + 1) % 3], e));
                }
            }
        }
    }
    dual.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let mut uf = Uf::new(n);
    let mut cut: Vec<(usize, usize, usize)> = Vec::new();
    for &(_, a, b, va, vb, e) in &dual {
        if !uf.union(a, b) {
            cut.push((va, vb, e));
        }
    }
    for &(a, b, e) in &isl.bedges {
        cut.push((a, b, e));
    }
    // prune leaves
    let nv = isl.vert_global.len();
    let mut deg = vec![0usize; nv];
    let mut alive = vec![true; cut.len()];
    let mut inc: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for (i, &(a, b, _)) in cut.iter().enumerate() {
        deg[a] += 1;
        deg[b] += 1;
        inc[a].push(i);
        inc[b].push(i);
    }
    let mut q: VecDeque<usize> = (0..nv).filter(|&v| deg[v] == 1).collect();
    while let Some(v) = q.pop_front() {
        if deg[v] != 1 {
            continue;
        }
        if let Some(&ci) = inc[v].iter().find(|&&ci| alive[ci]) {
            alive[ci] = false;
            let (a, b, _) = cut[ci];
            deg[a] -= 1;
            deg[b] -= 1;
            let o = if a == v { b } else { a };
            if deg[o] == 1 {
                q.push_back(o);
            }
        }
    }
    let bset: std::collections::HashSet<usize> = isl.bedges.iter().map(|b| b.2).collect();
    cut.iter()
        .zip(alive.iter())
        .filter(|(c, &al)| al && m.edge_real[c.2] && !bset.contains(&c.2))
        .map(|(c, _)| c.2)
        .collect()
}

fn crossable_local(isl: &Island, a: usize, b: usize) -> bool {
    !isl.bedges
        .iter()
        .any(|&(x, y, _)| (x == a && y == b) || (x == b && y == a))
}

// ------------------------------------------------------------------ flattening

/// Per-triangle local 2D frame of the 3D triangle (q0 = origin, q1 on +x, q2 above).
fn local_frame(p: [V3; 3]) -> [V2; 3] {
    let e1 = mesh::sub(p[1], p[0]);
    let e2 = mesh::sub(p[2], p[0]);
    let l1 = mesh::len(e1).max(1e-12);
    let x = mesh::scale(e1, 1.0 / l1);
    let nrm = mesh::cross(e1, e2);
    let y = mesh::norm(mesh::cross(nrm, x));
    [
        [0.0, 0.0],
        [l1, 0.0],
        [mesh::dot(e2, x), mesh::dot(e2, y).max(1e-12)],
    ]
}

struct Sparse {
    rows: Vec<Vec<(usize, f64)>>,
    rhs: Vec<f64>,
    ncols: usize,
}

impl Sparse {
    fn at_a_x(&self, x: &[f64], out: &mut [f64]) {
        out.iter_mut().for_each(|v| *v = 0.0);
        for r in &self.rows {
            let mut s = 0.0;
            for &(c, v) in r {
                s += v * x[c];
            }
            for &(c, v) in r {
                out[c] += v * s;
            }
        }
    }
    fn at_b(&self) -> Vec<f64> {
        let mut out = vec![0.0; self.ncols];
        for (r, &b) in self.rows.iter().zip(&self.rhs) {
            for &(c, v) in r {
                out[c] += v * b;
            }
        }
        out
    }
    fn diag(&self) -> Vec<f64> {
        let mut d = vec![0.0; self.ncols];
        for r in &self.rows {
            for &(c, v) in r {
                d[c] += v * v;
            }
        }
        d
    }
}

/// Preconditioned conjugate gradient for an SPD operator.
fn pcg(
    apply: &dyn Fn(&[f64], &mut [f64]),
    b: &[f64],
    diag: &[f64],
    x: &mut [f64],
    iters: usize,
    tol: f64,
) {
    let n = b.len();
    let mut r = vec![0.0; n];
    let mut ax = vec![0.0; n];
    apply(x, &mut ax);
    for i in 0..n {
        r[i] = b[i] - ax[i];
    }
    let inv: Vec<f64> = diag
        .iter()
        .map(|&d| if d.abs() > 1e-30 { 1.0 / d } else { 1.0 })
        .collect();
    let mut z: Vec<f64> = (0..n).map(|i| r[i] * inv[i]).collect();
    let mut p = z.clone();
    let mut rz: f64 = (0..n).map(|i| r[i] * z[i]).sum();
    let bn: f64 = b.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-30);
    let mut ap = vec![0.0; n];
    for _ in 0..iters {
        let rn: f64 = r.iter().map(|v| v * v).sum::<f64>().sqrt();
        if rn / bn < tol {
            break;
        }
        apply(&p, &mut ap);
        let pap: f64 = (0..n).map(|i| p[i] * ap[i]).sum();
        if pap.abs() < 1e-300 {
            break;
        }
        let alpha = rz / pap;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }
        for i in 0..n {
            z[i] = r[i] * inv[i];
        }
        let rz2: f64 = (0..n).map(|i| r[i] * z[i]).sum();
        let beta = rz2 / rz.max(1e-300);
        rz = rz2;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
    }
}

/// Conformal (angle-keeping) flattening with two pinned boundary points.
fn conformal(m: &Mesh, isl: &Island, frames: &[[V2; 3]]) -> Vec<V2> {
    let nv = isl.vert_global.len();
    let p3 = |i: usize| m.pos[isl.vert_global[i]];
    // pins: two far apart boundary points
    let bverts: Vec<usize> = isl.loops.iter().flatten().copied().collect();
    let cand = if bverts.is_empty() {
        (0..nv).collect::<Vec<_>>()
    } else {
        bverts
    };
    let a0 = cand[0];
    let far = |from: usize| -> usize {
        *cand
            .iter()
            .max_by(|&&x, &&y| {
                mesh::len(mesh::sub(p3(x), p3(from)))
                    .partial_cmp(&mesh::len(mesh::sub(p3(y), p3(from))))
                    .unwrap()
            })
            .unwrap()
    };
    let pa = far(a0);
    let pb = far(pa);
    let pb = if pb == pa { (pa + 1) % nv.max(1) } else { pb };
    let d = mesh::len(mesh::sub(p3(pa), p3(pb))).max(1e-6);
    let mut pinned: HashMap<usize, V2> = HashMap::new();
    pinned.insert(pa, [0.0, 0.0]);
    pinned.insert(pb, [d, 0.0]);
    // unknown numbering
    let mut col = vec![usize::MAX; nv];
    let mut nfree = 0;
    for v in 0..nv {
        if !pinned.contains_key(&v) {
            col[v] = nfree;
            nfree += 1;
        }
    }
    let ncols = nfree * 2;
    let mut sp = Sparse {
        rows: Vec::new(),
        rhs: Vec::new(),
        ncols,
    };
    for (lt, c) in isl.corner.iter().enumerate() {
        let q = frames[lt];
        let area = tri_area2(q[0], q[1], q[2]).max(1e-12);
        let w = area.sqrt();
        // gradient of each hat function: perp(q_{j+2} - q_{j+1}) / (2A)
        let mut gx = [0.0; 3];
        let mut gy = [0.0; 3];
        for j in 0..3 {
            let e = [
                q[(j + 2) % 3][0] - q[(j + 1) % 3][0],
                q[(j + 2) % 3][1] - q[(j + 1) % 3][1],
            ];
            gx[j] = -e[1] / (2.0 * area);
            gy[j] = e[0] / (2.0 * area);
        }
        // Cauchy-Riemann: u_x - v_y = 0 ; u_y + v_x = 0
        for row_kind in 0..2 {
            let mut row = Vec::new();
            let mut rhs = 0.0;
            for j in 0..3 {
                let v = c[j];
                let (cu, cv) = if row_kind == 0 {
                    (gx[j], -gy[j])
                } else {
                    (gy[j], gx[j])
                };
                let (cu, cv) = (cu * w, cv * w);
                if let Some(pv) = pinned.get(&v) {
                    rhs -= cu * pv[0] + cv * pv[1];
                } else {
                    row.push((col[v] * 2, cu));
                    row.push((col[v] * 2 + 1, cv));
                }
            }
            sp.rows.push(row);
            sp.rhs.push(rhs);
        }
    }
    let b = sp.at_b();
    let diag = sp.diag();
    // start from a projection on the best-fit plane for faster convergence
    let mut x = vec![0.0; ncols];
    for v in 0..nv {
        if col[v] != usize::MAX {
            let p = mesh::sub(p3(v), p3(pa));
            let dir = mesh::norm(mesh::sub(p3(pb), p3(pa)));
            x[col[v] * 2] = mesh::dot(p, dir);
        }
    }
    // unknowns in the order of their points, both coordinates together
    let mut nb = vec![Vec::new(); nfree];
    for c in &isl.corner {
        for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
            if col[a] != usize::MAX && col[b] != usize::MAX {
                nb[col[a]].push(col[b]);
                nb[col[b]].push(col[a]);
            }
        }
    }
    let perm = solve::order(&nb).into_iter().flat_map(|v| [v * 2, v * 2 + 1]).collect();
    let mut off = Vec::with_capacity(sp.rows.len() * 15);
    for r in &sp.rows {
        for (k, &(i, a)) in r.iter().enumerate() {
            off.extend(r[k + 1..].iter().map(|&(j, b)| (i, j, a * b)));
        }
    }
    match solve::Ldl::new(&diag, &off, perm) {
        Some(f) => {
            x = b;
            f.solve(&mut x);
        }
        None => pcg(&|xx, out| sp.at_a_x(xx, out), &b, &diag, &mut x, 4000, 1e-9),
    }
    let mut uv = vec![[0.0, 0.0]; nv];
    for v in 0..nv {
        uv[v] = match pinned.get(&v) {
            Some(p) => *p,
            None => [x[col[v] * 2], x[col[v] * 2 + 1]],
        };
    }
    // keep the right side of the fabric facing up
    let mut sa = 0.0;
    for c in &isl.corner {
        sa += tri_area2(uv[c[0]], uv[c[1]], uv[c[2]]);
    }
    if sa < 0.0 {
        for p in uv.iter_mut() {
            p[1] = -p[1];
        }
    }
    uv
}

/// The part of the length-keeping system that stays the same from pass to pass.
struct Passes {
    pin: usize,
    lap: Vec<Vec<(usize, f64)>>,
    diag: Vec<f64>,
    direct: Option<solve::Ldl>,
}

impl Passes {
    fn new(isl: &Island, cots: &[[f64; 3]], pin: usize) -> Passes {
        let nv = isl.uv.len();
        let mut lap: Vec<Vec<(usize, f64)>> = vec![Vec::new(); nv];
        let mut diag = vec![0.0; nv];
        let mut off = Vec::with_capacity(cots.len() * 3);
        for (c, ct) in isl.corner.iter().zip(cots) {
            for k in 0..3 {
                let (i, j, w) = (c[(k + 1) % 3], c[(k + 2) % 3], ct[k]);
                diag[i] += w;
                diag[j] += w;
                lap[i].push((j, -w));
                lap[j].push((i, -w));
                if i != pin && j != pin {
                    off.push((i, j, -w));
                }
            }
        }
        if let Some(d) = diag.get_mut(pin) {
            *d = 1.0;
        }
        let nb: Vec<Vec<usize>> = lap.iter().map(|l| l.iter().map(|x| x.0).collect()).collect();
        let direct = solve::Ldl::new(&diag, &off, solve::order(&nb));
        Passes { pin, lap, diag, direct }
    }
}

/// One length-keeping optimize pass (local rotations, then a global solve).
fn optimize_pass(isl: &mut Island, frames: &[[V2; 3]], cots: &[[f64; 3]], sys: &Passes) {
    let (pin, lap, diag) = (sys.pin, &sys.lap, &sys.diag);
    let nv = isl.uv.len();
    let mut rots = Vec::with_capacity(isl.corner.len());
    for (lt, c) in isl.corner.iter().enumerate() {
        let q = frames[lt];
        let mut s = [[0.0; 2]; 2];
        for k in 0..3 {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            let w = cots[lt][k];
            let du = [
                isl.uv[c[i]][0] - isl.uv[c[j]][0],
                isl.uv[c[i]][1] - isl.uv[c[j]][1],
            ];
            let dq = [q[i][0] - q[j][0], q[i][1] - q[j][1]];
            for r in 0..2 {
                for cc in 0..2 {
                    s[r][cc] += w * du[r] * dq[cc];
                }
            }
        }
        let th = (s[1][0] - s[0][1]).atan2(s[0][0] + s[1][1]);
        rots.push(th.sin_cos());
    }
    // right-hand side
    let mut bx = vec![0.0; nv];
    let mut by = vec![0.0; nv];
    for (lt, c) in isl.corner.iter().enumerate() {
        let q = frames[lt];
        let (sn, cs) = rots[lt];
        for k in 0..3 {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            let w = cots[lt][k];
            let (vi, vj) = (c[i], c[j]);
            let dq = [q[i][0] - q[j][0], q[i][1] - q[j][1]];
            let rq = [cs * dq[0] - sn * dq[1], sn * dq[0] + cs * dq[1]];
            bx[vi] += w * rq[0];
            by[vi] += w * rq[1];
            bx[vj] -= w * rq[0];
            by[vj] -= w * rq[1];
        }
    }
    let pinv = isl.uv[pin];
    // pinned vertex: identity row
    let apply = |x: &[f64], out: &mut [f64]| {
        for v in 0..nv {
            if v == pin {
                out[v] = x[v];
                continue;
            }
            let mut s = diag[v] * x[v];
            for &(w2, val) in &lap[v] {
                if w2 != pin {
                    s += val * x[w2];
                }
            }
            out[v] = s;
        }
    };
    for (b, comp) in [(&mut bx, 0usize), (&mut by, 1usize)] {
        // move the pinned value to the right-hand side
        for v in 0..nv {
            if v == pin {
                continue;
            }
            for &(w2, val) in &lap[v] {
                if w2 == pin {
                    b[v] -= val * pinv[comp];
                }
            }
        }
        b[pin] = pinv[comp];
        let x = match &sys.direct {
            Some(f) => {
                f.solve(b);
                std::mem::take(b)
            }
            None => {
                let mut x: Vec<f64> = isl.uv.iter().map(|p| p[comp]).collect();
                pcg(&apply, b, diag, &mut x, 400, 1e-8);
                x
            }
        };
        for v in 0..nv {
            isl.uv[v][comp] = x[v];
        }
    }
}

pub struct FlatParams {
    pub iterations: usize,
    /// 0 = keep angles only, 1 = keep lengths (default 1.0)
    pub mix: f64,
}

fn frames_and_cots(m: &Mesh, isl: &Island) -> (Vec<[V2; 3]>, Vec<[f64; 3]>) {
    let mut frames = Vec::with_capacity(isl.corner.len());
    let mut cots = Vec::with_capacity(isl.corner.len());
    for &t in &isl.tris {
        let tv = m.tris[t];
        let q = local_frame([m.pos[tv[0]], m.pos[tv[1]], m.pos[tv[2]]]);
        let mut ct = [0.0; 3];
        for k in 0..3 {
            let a = q[k];
            let b = q[(k + 1) % 3];
            let c = q[(k + 2) % 3];
            let u = [b[0] - a[0], b[1] - a[1]];
            let v = [c[0] - a[0], c[1] - a[1]];
            let crs = (u[0] * v[1] - u[1] * v[0]).abs().max(1e-12);
            let cot = (u[0] * v[0] + u[1] * v[1]) / crs;
            ct[k] = (0.5 * cot).clamp(1e-3, 1e3);
        }
        frames.push(q);
        cots.push(ct);
    }
    (frames, cots)
}

/// A first flat shape for a piece with holes (a sleeve, a body with open legs): its longest
/// border on a circle, everything else inside it, each hole kept open. Nothing folds over.
fn spread(m: &Mesh, isl: &Island, cots: &[[f64; 3]]) -> Vec<V2> {
    let nv = isl.uv.len();
    let p3 = |i: usize| m.pos[isl.vert_global[i]];
    let len = |l: &Vec<usize>| (0..l.len()).map(|i| mesh::len(mesh::sub(p3(l[i]), p3(l[(i + 1) % l.len()])))).sum::<f64>();
    let o = (0..isl.loops.len()).max_by(|&a, &b| len(&isl.loops[a]).total_cmp(&len(&isl.loops[b]))).unwrap_or(0);
    let mut fixed: Vec<Option<V2>> = vec![None; nv];
    let (rim, total) = (&isl.loops[o], len(&isl.loops[o]).max(1e-12));
    let mut at = 0.0;
    for i in 0..rim.len() {
        let a = at / total * std::f64::consts::TAU;
        fixed[rim[i]] = Some([total / std::f64::consts::TAU * a.cos(), total / std::f64::consts::TAU * a.sin()]);
        at += mesh::len(mesh::sub(p3(rim[i]), p3(rim[(i + 1) % rim.len()])));
    }
    // links between points; a point in the middle of each hole holds its border apart
    let mut links: Vec<(usize, usize, f64)> = Vec::with_capacity(isl.corner.len() * 3);
    for (c, w) in isl.corner.iter().zip(cots) {
        (0..3).for_each(|k| links.push((c[(k + 1) % 3], c[(k + 2) % 3], w[k])));
    }
    let mut n = nv;
    for (_, l) in isl.loops.iter().enumerate().filter(|x| x.0 != o) {
        l.iter().for_each(|&v| links.push((v, n, 0.5)));
        fixed.push(None);
        n += 1;
    }
    let mut col = vec![usize::MAX; n];
    let mut free = 0;
    for v in 0..n {
        if fixed[v].is_none() {
            col[v] = free;
            free += 1;
        }
    }
    let (mut diag, mut off, mut b) = (vec![1e-12; free], Vec::new(), [vec![0.0; free], vec![0.0; free]]);
    let mut nb = vec![Vec::new(); free];
    for &(i, j, w) in &links {
        for (i, j) in [(i, j), (j, i)] {
            if col[i] == usize::MAX {
                continue;
            }
            diag[col[i]] += w;
            match fixed[j] {
                Some(p) => (0..2).for_each(|k| b[k][col[i]] += w * p[k]),
                None => {
                    nb[col[i]].push(col[j]);
                    if i < j {
                        off.push((col[i], col[j], -w));
                    }
                }
            }
        }
    }
    let direct = solve::Ldl::new(&diag, &off, solve::order(&nb));
    let x = b.map(|mut b| match &direct {
        Some(f) => {
            f.solve(&mut b);
            b
        }
        None => {
            let mut x = vec![0.0; free];
            let apply = |x: &[f64], out: &mut [f64]| {
                (0..free).for_each(|i| out[i] = diag[i] * x[i]);
                for &(i, j, w) in &off {
                    out[i] += w * x[j];
                    out[j] += w * x[i];
                }
            };
            pcg(&apply, &b, &diag, &mut x, 2000, 1e-9);
            x
        }
    });
    (0..nv).map(|v| fixed[v].unwrap_or_else(|| [x[0][col[v]], x[1][col[v]]])).collect()
}

/// Length-keeping passes for a piece with holes: each goes only as far as nothing folds over.
fn relax(isl: &mut Island, frames: &[[V2; 3]], cots: &[[f64; 3]], sys: &Passes, passes: usize) {
    let folds = |isl: &Island| isl.corner.iter().filter(|c| tri_area2(isl.uv[c[0]], isl.uv[c[1]], isl.uv[c[2]]) <= 0.0).count();
    let start = folds(isl);
    for _ in 0..passes {
        let from = isl.uv.clone();
        optimize_pass(isl, frames, cots, sys);
        let to = std::mem::replace(&mut isl.uv, from.clone());
        let mut t = 1.0;
        loop {
            for i in 0..to.len() {
                isl.uv[i] = [from[i][0] + (to[i][0] - from[i][0]) * t, from[i][1] + (to[i][1] - from[i][1]) * t];
            }
            if folds(isl) <= start {
                break;
            }
            t *= 0.5;
            if t < 0.02 {
                isl.uv = from;
                return;
            }
        }
    }
}

/// Flatten one island in place: conformal start, optimize passes, then real-space area scaling.
pub fn flatten(m: &Mesh, isl: &mut Island, p: &FlatParams) {
    if isl.tris.is_empty() {
        return;
    }
    let (frames, cots) = frames_and_cots(m, isl);
    let holes = !isl.lies_flat();
    let conf = if holes { spread(m, isl, &cots) } else { conformal(m, isl, &frames) };
    isl.uv = conf.clone();
    scale_to_3d_area(isl);
    let conf_scaled = isl.uv.clone();
    if p.iterations > 0 && p.mix > 0.0 {
        let pin = isl
            .loops
            .first()
            .and_then(|l| l.first())
            .copied()
            .unwrap_or(0);
        let sys = Passes::new(isl, &cots, pin);
        if holes {
            relax(isl, &frames, &cots, &sys, p.iterations);
        } else {
            (0..p.iterations).for_each(|_| optimize_pass(isl, &frames, &cots, &sys));
        }
        if p.mix < 1.0 {
            for i in 0..isl.uv.len() {
                for k in 0..2 {
                    isl.uv[i][k] = conf_scaled[i][k] * (1.0 - p.mix) + isl.uv[i][k] * p.mix;
                }
            }
        }
        scale_to_3d_area(isl);
    }
    isl.sort_loops();
    center(isl);
    orient_upright(m, isl);
    measure_stretch(m, isl);
}

/// Turn the piece so the model's up direction (+Z, else +Y) points up on the pattern:
/// the grain line then follows the height of the object, as when cutting garments.
fn orient_upright(m: &Mesh, isl: &mut Island) {
    let grad = |axis: usize| -> V2 {
        let mut g = [0.0, 0.0];
        for (lt, c) in isl.corner.iter().enumerate() {
            let tv = m.tris[isl.tris[lt]];
            let u = [isl.uv[c[0]], isl.uv[c[1]], isl.uv[c[2]]];
            let h = [m.pos[tv[0]][axis], m.pos[tv[1]][axis], m.pos[tv[2]][axis]];
            let a2 = 2.0 * tri_area2(u[0], u[1], u[2]);
            if a2.abs() < 1e-12 {
                continue;
            }
            // gradient of a linear function over a 2D triangle, weighted by area
            let mut gx = 0.0;
            let mut gy = 0.0;
            for j in 0..3 {
                let p1 = u[(j + 1) % 3];
                let p2 = u[(j + 2) % 3];
                gx += h[j] * (p1[1] - p2[1]);
                gy += h[j] * (p2[0] - p1[0]);
            }
            let area = a2.abs() * 0.5;
            g[0] += gx / a2 * area;
            g[1] += gy / a2 * area;
        }
        g
    };
    let mut g = grad(2);
    let total = isl.area3d.max(1e-12);
    if (g[0] * g[0] + g[1] * g[1]).sqrt() / total < 0.2 {
        g = grad(1);
    }
    if (g[0] * g[0] + g[1] * g[1]).sqrt() < 1e-9 {
        return;
    }
    // rotate so g -> +y
    let ang = std::f64::consts::FRAC_PI_2 - g[1].atan2(g[0]);
    let (s, c) = ang.sin_cos();
    for p in isl.uv.iter_mut() {
        *p = [c * p[0] - s * p[1], s * p[0] + c * p[1]];
    }
}

/// Extra optimize passes on an already flat island (keeps its placement).
pub fn optimize(m: &Mesh, isl: &mut Island, iterations: usize) {
    if isl.tris.is_empty() {
        return;
    }
    let (frames, cots) = frames_and_cots(m, isl);
    let pin = isl
        .loops
        .first()
        .and_then(|l| l.first())
        .copied()
        .unwrap_or(0);
    let sys = Passes::new(isl, &cots, pin);
    if !isl.lies_flat() {
        relax(isl, &frames, &cots, &sys, iterations);
    } else {
        (0..iterations).for_each(|_| optimize_pass(isl, &frames, &cots, &sys));
    }
    scale_to_3d_area(isl);
    center(isl);
    measure_stretch(m, isl);
}

/// Real space: s_i = sqrt(A3D_i / Auv_i) so each piece has its true surface area.
fn scale_to_3d_area(isl: &mut Island) {
    // a piece that folds over itself counts every face
    let a = if isl.is_disk() { isl.uv_area().abs() } else { isl.corner.iter().map(|c| tri_area2(isl.uv[c[0]], isl.uv[c[1]], isl.uv[c[2]]).abs()).sum() };
    if a < 1e-12 {
        return;
    }
    let s = (isl.area3d / a).sqrt();
    for p in isl.uv.iter_mut() {
        p[0] *= s;
        p[1] *= s;
    }
}

fn center(isl: &mut Island) {
    let n = isl.uv.len().max(1) as f64;
    let mut c = [0.0, 0.0];
    for p in &isl.uv {
        c[0] += p[0];
        c[1] += p[1];
    }
    c = [c[0] / n, c[1] / n];
    for p in isl.uv.iter_mut() {
        p[0] -= c[0];
        p[1] -= c[1];
    }
}

/// Per triangle: the dominant length change (1 = exact, <1 squeezed, >1 stretched).
pub fn measure_stretch(m: &Mesh, isl: &mut Island) {
    isl.stretch = isl
        .tris
        .iter()
        .zip(&isl.corner)
        .map(|(&t, c)| {
            let tv = m.tris[t];
            let q = local_frame([m.pos[tv[0]], m.pos[tv[1]], m.pos[tv[2]]]);
            let u = [isl.uv[c[0]], isl.uv[c[1]], isl.uv[c[2]]];
            let (s1, s2) = singular_values(q, u);
            if (s1 - 1.0).abs() >= (1.0 - s2).abs() {
                s1
            } else {
                s2
            }
        })
        .collect();
}

fn singular_values(q: [V2; 3], u: [V2; 3]) -> (f64, f64) {
    let eq = [
        [q[1][0] - q[0][0], q[2][0] - q[0][0]],
        [q[1][1] - q[0][1], q[2][1] - q[0][1]],
    ];
    let eu = [
        [u[1][0] - u[0][0], u[2][0] - u[0][0]],
        [u[1][1] - u[0][1], u[2][1] - u[0][1]],
    ];
    let det = eq[0][0] * eq[1][1] - eq[0][1] * eq[1][0];
    if det.abs() < 1e-14 {
        return (1.0, 1.0);
    }
    let inv = [
        [eq[1][1] / det, -eq[0][1] / det],
        [-eq[1][0] / det, eq[0][0] / det],
    ];
    let mut j = [[0.0; 2]; 2];
    for r in 0..2 {
        for c in 0..2 {
            j[r][c] = eu[r][0] * inv[0][c] + eu[r][1] * inv[1][c];
        }
    }
    let a = j[0][0] * j[0][0] + j[1][0] * j[1][0];
    let b = j[0][0] * j[0][1] + j[1][0] * j[1][1];
    let d = j[0][1] * j[0][1] + j[1][1] * j[1][1];
    let tr = a + d;
    let disc = ((a - d) * (a - d) + 4.0 * b * b).sqrt();
    let l1 = ((tr + disc) * 0.5).max(0.0).sqrt();
    let l2 = ((tr - disc) * 0.5).max(0.0).sqrt();
    (l1, l2)
}

/// Stretch colour map: min 0 -> red, neutral 1 -> grey, max 4 -> blue,
/// with the viewport saturation 0.95.
pub fn stretch_color(v: f64) -> [f32; 3] {
    const MIN: f64 = 0.0;
    const NEUTRAL: f64 = 1.0;
    const MAX: f64 = 4.0;
    const SAT: f64 = 0.95;
    let neutral = [0.5, 0.5, 0.5];
    // fabric tolerances are tight, so the display gain makes a 20% change reach the end colour
    // on both sides (tuned for fabric)
    const FULL_AT: f64 = 0.20;
    let (target, t) = if v < NEUTRAL {
        (
            [1.0, 0.0, 0.0],
            ((NEUTRAL - v) / (NEUTRAL - MIN)) * ((NEUTRAL - MIN) / FULL_AT),
        )
    } else {
        (
            [0.0, 0.0, 1.0],
            ((v - NEUTRAL) / (MAX - NEUTRAL)) * ((MAX - NEUTRAL) / FULL_AT),
        )
    };
    let t = t.clamp(0.0, 1.0) * SAT;
    let mut out = [0.0f32; 3];
    for k in 0..3 {
        out[k] = (neutral[k] + (target[k] - neutral[k]) * t) as f32;
    }
    out
}

#[cfg(test)]
mod grain_tests {
    use super::*;
    use crate::surface::tests::sphere;

    /// A tall strip over the top of a ball, from the front to the back.
    fn strap() -> (Mesh, Island) {
        let m = sphere(48, 32);
        let hi = m.bounds().1[0];
        let on = |t: usize| {
            let p = &m.polys[m.tri_poly[t]];
            let c = p.iter().fold([0.0; 3], |s, &v| mesh::add(s, mesh::scale(m.pos[v], 1.0 / p.len() as f64)));
            c[0].abs() < hi * 0.45 && c[2] > -0.55 * hi
        };
        let seams: Vec<bool> = m.edge_tris.iter().map(|t| t.len() == 2 && on(t[0]) != on(t[1])).collect();
        let mut isl = build_islands(&m, &seams).into_iter().find(|i| on(i.tris[0])).unwrap();
        assert!(isl.is_disk());
        flatten(&m, &mut isl, &FlatParams { iterations: 60, mix: 1.0 });
        (m, isl)
    }

    #[test]
    fn grain_is_read_where_it_was_drawn() {
        let (m, isl) = strap();
        let r = m.bounds().1[0];
        // "up" at the front runs towards the back over the top: at the back it is the other way
        let s = 0.5f64.sqrt() * r;
        let front = isl.angle_for_grain(&m, [0.0, s, s], Some([0.0, -s, s])).unwrap();
        let back = isl.angle_for_grain(&m, [0.0, -s, s], Some([0.0, s, s])).unwrap();
        let d = (front - back).rem_euclid(360.0);
        assert!((d - 180.0).abs() < 4.0, "{front} {back}");
        // and it runs along the strip, whichever way that lies on the fabric
        let mut turned = isl.clone();
        turned.angle = front.to_radians();
        let (lo, hi) = turned.bbox_world();
        assert!(hi[1] - lo[1] > 1.5 * (hi[0] - lo[0]), "{lo:?} {hi:?}");
    }

    #[test]
    fn pieces_cut_from_a_long_one_keep_its_grain() {
        let (m, mut whole) = strap();
        let r = m.bounds().1[0];
        let s = 0.5f64.sqrt() * r;
        // slanted grain, drawn at the front
        let at = [0.0, -s, s];
        whole.angle = whole.angle_for_grain(&m, [0.4 * r, 0.5 * s, 0.5 * s], Some(at)).unwrap().to_radians();
        let mut up = vec![None; m.tris.len()];
        for (lt, &t) in whole.tris.iter().enumerate() {
            up[t] = whole.up_on(&m, lt);
        }
        // cut in two over the top
        let back = |t: usize| m.tris[t].iter().map(|&v| m.pos[v][1]).sum::<f64>() > 0.0;
        let on: std::collections::HashSet<usize> = whole.tris.iter().copied().collect();
        let side = |t: usize| (on.contains(&t), back(t));
        let seams: Vec<bool> = m.edge_tris.iter().map(|t| t.len() == 2 && side(t[0]) != side(t[1])).collect();
        let halves: Vec<Island> = build_islands(&m, &seams).into_iter().filter(|i| on.contains(&i.tris[0])).collect();
        assert_eq!(halves.len(), 2);
        for mut h in halves {
            flatten(&m, &mut h, &FlatParams { iterations: 60, mix: 1.0 });
            h.angle = h.angle_for(&m, None, &|t| up[t]).unwrap().to_radians();
            assert_eq!(h.gap_to(&m, at) < 0.05 * r, !back(h.tris[0]));
            // the fabric runs the same way over the model as before the cut
            let (mut sum, mut n) = (0.0, 0.0);
            for (lt, &t) in h.tris.iter().enumerate() {
                sum += mesh::dot(h.up_on(&m, lt).unwrap(), up[t].unwrap()) * m.tri_area[t];
                n += m.tri_area[t];
            }
            assert!((sum / n).acos().to_degrees() < 6.0, "{}", (sum / n).acos().to_degrees());
        }
    }

    #[test]
    fn a_sleeve_is_unwrapped_as_it_is() {
        let (m, _) = crate::mesh::sample(crate::mesh::Sample::Sleeve);
        let mut isl = build_islands(&m, &vec![false; m.edges.len()]).remove(0);
        assert_eq!(isl.loops.len(), 2);
        flatten(&m, &mut isl, &FlatParams { iterations: 20, mix: 1.0 });
        assert!(isl.uv.iter().all(|p| p[0].is_finite() && p[1].is_finite()));
        // a flat ring that does not fold over: outline first, the hole inside it
        assert!(isl.corner.iter().all(|c| tri_area2(isl.uv[c[0]], isl.uv[c[1]], isl.uv[c[2]]) > 0.0));
        let size = |l: &Vec<usize>| (0..l.len()).map(|i| tri_area2([0.0, 0.0], isl.uv[l[i]], isl.uv[l[(i + 1) % l.len()]])).sum::<f64>();
        let (out, hole) = (size(&isl.loops[0]), size(&isl.loops[1]));
        assert!(out > 0.0 && hole < 0.0 && out > -hole, "{out} {hole}");
    }

    #[test]
    fn the_center_line_goes_all_the_way_around() {
        let m = sphere(48, 32);
        for ax in 0..2 {
            let l = crate::drawn::plane_lines(&m, ax, 0.0);
            let len: f64 = l.iter().map(|[a, b]| mesh::len(mesh::sub(*b, *a))).sum();
            assert!((len / (std::f64::consts::TAU * m.bounds().1[2]) - 1.0).abs() < 0.01, "{ax}: {len}");
        }
    }
}
