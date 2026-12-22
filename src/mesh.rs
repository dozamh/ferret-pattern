//! Polygon mesh with edge topology, OBJ loading and built-in sample objects.
//! World space is Z-up (like Blender); lengths are stored in centimetres.

use std::collections::HashMap;

pub type V3 = [f64; 3];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn norm(a: V3) -> V3 {
    let l = len(a);
    if l > 1e-300 {
        scale(a, 1.0 / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Length units offered for models and patterns. Internal unit is the centimetre.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    Mm,
    Cm,
    M,
    In,
}

impl Unit {
    pub const ALL: [Unit; 4] = [Unit::Mm, Unit::Cm, Unit::M, Unit::In];
    pub fn to_cm(self) -> f64 {
        match self {
            Unit::Mm => 0.1,
            Unit::Cm => 1.0,
            Unit::M => 100.0,
            Unit::In => 2.54,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Unit::Mm => "mm",
            Unit::Cm => "cm",
            Unit::M => "m",
            Unit::In => "in",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Unit::Mm => "Millimeters",
            Unit::Cm => "Centimeters",
            Unit::M => "Meters",
            Unit::In => "Inches",
        }
    }
}

#[derive(Clone)]
pub struct Mesh {
    pub name: String,
    pub pos: Vec<V3>,
    pub polys: Vec<Vec<usize>>,
    pub tris: Vec<[usize; 3]>,
    pub tri_poly: Vec<usize>,
    pub edges: Vec<[usize; 2]>,
    /// true for a real polygon edge, false for a triangulation diagonal
    pub edge_real: Vec<bool>,
    pub edge_tris: Vec<Vec<usize>>,
    pub edge_map: HashMap<(usize, usize), usize>,
    /// real edges around each vertex
    pub vert_edges: Vec<Vec<usize>>,
    pub poly_edges: Vec<Vec<usize>>,
    pub edge_polys: Vec<Vec<usize>>,
    pub tri_normal: Vec<V3>,
    pub tri_area: Vec<f64>,
}

fn key(a: usize, b: usize) -> (usize, usize) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

impl Mesh {
    pub fn build(name: &str, pos: Vec<V3>, polys_in: Vec<Vec<usize>>) -> Mesh {
        let mut polys = Vec::new();
        for p in polys_in {
            let mut q: Vec<usize> = Vec::with_capacity(p.len());
            for &v in &p {
                if v < pos.len() && q.last() != Some(&v) && !q.contains(&v) {
                    q.push(v);
                }
            }
            if q.len() >= 3 {
                polys.push(q);
            }
        }
        let mut tris = Vec::new();
        let mut tri_poly = Vec::new();
        for (pi, p) in polys.iter().enumerate() {
            for k in 1..p.len() - 1 {
                tris.push([p[0], p[k], p[k + 1]]);
                tri_poly.push(pi);
            }
        }
        let mut edge_map: HashMap<(usize, usize), usize> = HashMap::new();
        let mut edges = Vec::new();
        let mut edge_tris: Vec<Vec<usize>> = Vec::new();
        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let kk = key(t[k], t[(k + 1) % 3]);
                let id = *edge_map.entry(kk).or_insert_with(|| {
                    edges.push([kk.0, kk.1]);
                    edge_tris.push(Vec::new());
                    edges.len() - 1
                });
                edge_tris[id].push(ti);
            }
        }
        let mut edge_real = vec![false; edges.len()];
        let mut poly_edges = Vec::with_capacity(polys.len());
        let mut edge_polys = vec![Vec::new(); edges.len()];
        for (pi, p) in polys.iter().enumerate() {
            let mut pe = Vec::new();
            for k in 0..p.len() {
                if let Some(&id) = edge_map.get(&key(p[k], p[(k + 1) % p.len()])) {
                    edge_real[id] = true;
                    pe.push(id);
                    edge_polys[id].push(pi);
                }
            }
            poly_edges.push(pe);
        }
        let mut vert_edges = vec![Vec::new(); pos.len()];
        for (i, e) in edges.iter().enumerate() {
            if edge_real[i] {
                vert_edges[e[0]].push(i);
                vert_edges[e[1]].push(i);
            }
        }
        let mut tri_normal = Vec::with_capacity(tris.len());
        let mut tri_area = Vec::with_capacity(tris.len());
        for t in &tris {
            let c = cross(sub(pos[t[1]], pos[t[0]]), sub(pos[t[2]], pos[t[0]]));
            tri_area.push(len(c) * 0.5);
            tri_normal.push(norm(c));
        }
        Mesh {
            name: name.to_string(),
            pos,
            polys,
            tris,
            tri_poly,
            edges,
            edge_real,
            edge_tris,
            edge_map,
            vert_edges,
            poly_edges,
            edge_polys,
            tri_normal,
            tri_area,
        }
    }

    pub fn edge_id(&self, a: usize, b: usize) -> Option<usize> {
        self.edge_map.get(&key(a, b)).copied()
    }

    pub fn edge_len(&self, e: usize) -> f64 {
        let [a, b] = self.edges[e];
        len(sub(self.pos[a], self.pos[b]))
    }

    /// One level of subdivision: every polygon of n sides becomes n quads. `smooth` uses the
    /// Catmull-Clark rules (open borders stay on their curve); otherwise the shape is kept as
    /// is (simple split). The old points keep their numbers; returns the new mesh and the new
    /// point made on each old polygon edge (sorted point pair -> point).
    pub fn subdivide(&self, smooth: bool) -> (Mesh, HashMap<(usize, usize), usize>) {
        let n = self.pos.len();
        let mut pos = self.pos.clone();
        // polygons around each polygon edge
        let mut edge_faces: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (pi, p) in self.polys.iter().enumerate() {
            for k in 0..p.len() {
                edge_faces.entry(key(p[k], p[(k + 1) % p.len()])).or_default().push(pi);
            }
        }
        let face_pt: Vec<V3> = self
            .polys
            .iter()
            .map(|p| scale(p.iter().fold([0.0; 3], |a, &v| add(a, self.pos[v])), 1.0 / p.len() as f64))
            .collect();
        // edge points, numbered in a fixed order
        let mut keys: Vec<(usize, usize)> = edge_faces.keys().copied().collect();
        keys.sort();
        let mut edge_pt: HashMap<(usize, usize), usize> = HashMap::new();
        for &(a, b) in &keys {
            let mid = scale(add(self.pos[a], self.pos[b]), 0.5);
            let fs = &edge_faces[&(a, b)];
            let p = if smooth && fs.len() == 2 {
                scale(add(add(self.pos[a], self.pos[b]), add(face_pt[fs[0]], face_pt[fs[1]])), 0.25)
            } else {
                mid
            };
            edge_pt.insert((a, b), pos.len());
            pos.push(p);
        }
        let face_base = pos.len();
        pos.extend(face_pt.iter().copied());
        if smooth {
            // move the old points
            let mut nb_faces: Vec<Vec<usize>> = vec![Vec::new(); n];
            for (pi, p) in self.polys.iter().enumerate() {
                for &v in p {
                    nb_faces[v].push(pi);
                }
            }
            let mut nb_edges: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
            for &(a, b) in &keys {
                nb_edges[a].push((a, b));
                nb_edges[b].push((a, b));
            }
            for v in 0..n {
                let es = &nb_edges[v];
                if es.is_empty() {
                    continue;
                }
                let border: Vec<&(usize, usize)> = es.iter().filter(|e| edge_faces[e].len() == 1).collect();
                let p = self.pos[v];
                pos[v] = if border.len() == 2 {
                    let o = |e: &(usize, usize)| if e.0 == v { e.1 } else { e.0 };
                    add(scale(p, 0.75), scale(add(self.pos[o(border[0])], self.pos[o(border[1])]), 0.125))
                } else if border.is_empty() && es.len() == nb_faces[v].len() {
                    let k = es.len() as f64;
                    let f = scale(nb_faces[v].iter().fold([0.0; 3], |a, &fi| add(a, face_pt[fi])), 1.0 / k);
                    let r = scale(es.iter().fold([0.0; 3], |a, &(x, y)| add(a, scale(add(self.pos[x], self.pos[y]), 0.5))), 1.0 / k);
                    scale(add(add(f, scale(r, 2.0)), scale(p, k - 3.0)), 1.0 / k)
                } else {
                    p // corners and odd spots stay put
                };
            }
        }
        let mut polys = Vec::new();
        for (pi, p) in self.polys.iter().enumerate() {
            let m = p.len();
            for k in 0..m {
                let prev = p[(k + m - 1) % m];
                let next = p[(k + 1) % m];
                polys.push(vec![p[k], edge_pt[&key(p[k], next)], face_base + pi, edge_pt[&key(prev, p[k])]]);
            }
        }
        (Mesh::build(&self.name, pos, polys), edge_pt)
    }

    /// The same mesh with every point scaled about the point c.
    pub fn scaled(&self, s: V3, c: V3) -> Mesh {
        let pos = self.pos.iter().map(|p| [c[0] + (p[0] - c[0]) * s[0], c[1] + (p[1] - c[1]) * s[1], c[2] + (p[2] - c[2]) * s[2]]).collect();
        Mesh::build(&self.name, pos, self.polys.clone())
    }

    pub fn bounds(&self) -> (V3, V3) {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in &self.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if self.pos.is_empty() {
            return ([0.0; 3], [0.0; 3]);
        }
        (lo, hi)
    }

    pub fn total_area(&self) -> f64 {
        self.tri_area.iter().sum()
    }

    /// Dihedral angle in degrees between the two faces of an edge (0 = flat).
    pub fn edge_angle(&self, e: usize) -> f64 {
        let ps = &self.edge_polys[e];
        if ps.len() != 2 {
            return 0.0;
        }
        let n0 = self.poly_normal(ps[0]);
        let n1 = self.poly_normal(ps[1]);
        dot(n0, n1).clamp(-1.0, 1.0).acos().to_degrees()
    }

    pub fn poly_normal(&self, p: usize) -> V3 {
        let poly = &self.polys[p];
        let mut n = [0.0; 3];
        for k in 0..poly.len() {
            let a = self.pos[poly[k]];
            let b = self.pos[poly[(k + 1) % poly.len()]];
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        norm(n)
    }
}

/// Parse a Wavefront OBJ. OBJ files carry no unit, so `unit` says what one file unit is.
/// OBJ is Y-up; it is turned Z-up the way Blender's importer does (x, -z, y).
pub fn load_obj(text: &str, name: &str, unit: Unit) -> Result<Mesh, String> {
    let s = unit.to_cm();
    let mut pos = Vec::new();
    let mut polys = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => {
                let v: Vec<f64> = it.take(3).filter_map(|x| x.parse().ok()).collect();
                if v.len() == 3 {
                    pos.push([v[0] * s, -v[2] * s, v[1] * s]);
                }
            }
            Some("f") => {
                let mut p = Vec::new();
                for tok in it {
                    let first = tok.split('/').next().unwrap_or("");
                    if let Ok(i) = first.parse::<i64>() {
                        let idx = if i < 0 { pos.len() as i64 + i } else { i - 1 };
                        if idx >= 0 {
                            p.push(idx as usize);
                        }
                    }
                }
                if p.len() >= 3 {
                    polys.push(p);
                }
            }
            _ => {}
        }
    }
    if polys.is_empty() {
        return Err("No faces found in this file".into());
    }
    Ok(Mesh::build(name, pos, polys))
}

// ---------------------------------------------------------------- samples

struct Builder {
    pos: Vec<V3>,
    polys: Vec<Vec<usize>>,
    map: HashMap<(i64, i64, i64), usize>,
}

impl Builder {
    fn new() -> Self {
        Builder {
            pos: Vec::new(),
            polys: Vec::new(),
            map: HashMap::new(),
        }
    }
    fn v(&mut self, p: V3) -> usize {
        let k = (
            (p[0] * 1000.0).round() as i64,
            (p[1] * 1000.0).round() as i64,
            (p[2] * 1000.0).round() as i64,
        );
        if let Some(&i) = self.map.get(&k) {
            return i;
        }
        self.pos.push(p);
        self.map.insert(k, self.pos.len() - 1);
        self.pos.len() - 1
    }
    /// A grid of quads spanning origin + u*[0,1] + v*[0,1]; normal = u x v.
    fn grid(&mut self, o: V3, u: V3, v: V3, nu: usize, nv: usize) {
        let mut ids = vec![vec![0; nv + 1]; nu + 1];
        for i in 0..=nu {
            for j in 0..=nv {
                let p = add(
                    o,
                    add(
                        scale(u, i as f64 / nu as f64),
                        scale(v, j as f64 / nv as f64),
                    ),
                );
                ids[i][j] = self.v(p);
            }
        }
        for i in 0..nu {
            for j in 0..nv {
                self.polys.push(vec![
                    ids[i][j],
                    ids[i + 1][j],
                    ids[i + 1][j + 1],
                    ids[i][j + 1],
                ]);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sample {
    Beanie,
    ToteBag,
    Sleeve,
    Pillow,
}

impl Sample {
    pub const ALL: [Sample; 4] = [
        Sample::Beanie,
        Sample::ToteBag,
        Sample::Sleeve,
        Sample::Pillow,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Sample::Beanie => "Beanie (6 panels + band)",
            Sample::ToteBag => "Tote bag (front, back, gusset)",
            Sample::Sleeve => "Sleeve (no seams yet)",
            Sample::Pillow => "Box pillow (no seams yet)",
        }
    }
}

/// Returns the mesh and the edges that should start as seams.
pub fn sample(which: Sample) -> (Mesh, Vec<usize>) {
    match which {
        Sample::Beanie => beanie(),
        Sample::ToteBag => tote(),
        Sample::Sleeve => sleeve(),
        Sample::Pillow => pillow(),
    }
}

fn beanie() -> (Mesh, Vec<usize>) {
    // head circumference 56 cm -> radius ~8.9 cm; crown is a hemisphere, band is 7 cm tall
    let r = 56.0 / (2.0 * std::f64::consts::PI);
    let seg = 24;
    let rings = 8;
    let band = 7.0;
    let mut b = Builder::new();
    let ring_pt = |lat: f64, s: usize| -> V3 {
        let a = s as f64 / seg as f64 * std::f64::consts::TAU;
        let rr = r * lat.cos();
        [rr * a.cos(), rr * a.sin(), band + r * lat.sin()]
    };
    let mut grid = vec![vec![0usize; seg]; rings];
    for i in 0..rings {
        let lat = i as f64 / rings as f64 * std::f64::consts::FRAC_PI_2;
        for s in 0..seg {
            grid[i][s] = b.v(ring_pt(lat, s));
        }
    }
    let pole = b.v([0.0, 0.0, band + r]);
    for i in 0..rings - 1 {
        for s in 0..seg {
            let s1 = (s + 1) % seg;
            b.polys.push(vec![
                grid[i][s],
                grid[i][s1],
                grid[i + 1][s1],
                grid[i + 1][s],
            ]);
        }
    }
    for s in 0..seg {
        b.polys.push(vec![
            grid[rings - 1][s],
            grid[rings - 1][(s + 1) % seg],
            pole,
        ]);
    }
    // band (open at the bottom)
    let band_rows = 3;
    let mut bring = vec![vec![0usize; seg]; band_rows + 1];
    for j in 0..=band_rows {
        let z = band * (1.0 - j as f64 / band_rows as f64);
        for s in 0..seg {
            let a = s as f64 / seg as f64 * std::f64::consts::TAU;
            bring[j][s] = b.v([r * a.cos(), r * a.sin(), z]);
        }
    }
    for j in 0..band_rows {
        for s in 0..seg {
            let s1 = (s + 1) % seg;
            b.polys.push(vec![
                bring[j + 1][s],
                bring[j + 1][s1],
                bring[j][s1],
                bring[j][s],
            ]);
        }
    }
    let mesh = Mesh::build("Beanie", b.pos, b.polys);
    let mut seams = Vec::new();
    // 6 meridians from the band seam up to the pole
    for m in 0..6 {
        let s = m * 4;
        for i in 0..rings - 1 {
            seams.extend(mesh.edge_id(grid[i][s], grid[i + 1][s]));
        }
        seams.extend(mesh.edge_id(grid[rings - 1][s], pole));
    }
    // crown / band seam
    for s in 0..seg {
        seams.extend(mesh.edge_id(grid[0][s], grid[0][(s + 1) % seg]));
    }
    // band back seam
    for j in 0..band_rows {
        seams.extend(mesh.edge_id(bring[j][0], bring[j + 1][0]));
    }
    (mesh, seams)
}

fn tote() -> (Mesh, Vec<usize>) {
    let (w, h, d) = (40.0, 35.0, 12.0);
    let (nw, nh, nd) = (8, 7, 3);
    let mut b = Builder::new();
    let x0 = -w / 2.0;
    let y0 = -d / 2.0;
    // front (y = y0), normal -Y: u = +X, v = +Z gives X x Z = -Y
    b.grid([x0, y0, 0.0], [w, 0.0, 0.0], [0.0, 0.0, h], nw, nh);
    // back (y = -y0), normal +Y: u = +Z, v = +X
    b.grid([x0, -y0, 0.0], [0.0, 0.0, h], [w, 0.0, 0.0], nh, nw);
    // left (x = x0), normal -X: u = +Z, v = +Y
    b.grid([x0, y0, 0.0], [0.0, 0.0, h], [0.0, d, 0.0], nh, nd);
    // right (x = -x0), normal +X: u = +Y, v = +Z
    b.grid([-x0, y0, 0.0], [0.0, d, 0.0], [0.0, 0.0, h], nd, nh);
    // bottom (z = 0), normal -Z: u = +Y, v = +X
    b.grid([x0, y0, 0.0], [0.0, d, 0.0], [w, 0.0, 0.0], nd, nw);
    let mesh = Mesh::build("Tote bag", b.pos, b.polys);
    // seams: every edge on the front and back outline that is shared with the gusset
    let mut seams = Vec::new();
    for e in 0..mesh.edges.len() {
        if !mesh.edge_real[e] || mesh.edge_tris[e].len() != 2 {
            continue;
        }
        let ps = &mesh.edge_polys[e];
        if ps.len() != 2 {
            continue;
        }
        let n0 = mesh.poly_normal(ps[0]);
        let n1 = mesh.poly_normal(ps[1]);
        let is_fb = |n: V3| n[1].abs() > 0.9;
        if is_fb(n0) != is_fb(n1) {
            seams.push(e);
        }
    }
    (mesh, seams)
}

fn sleeve() -> (Mesh, Vec<usize>) {
    let seg = 24;
    let rows = 10;
    let length = 55.0;
    let (c_top, c_wrist) = (36.0, 22.0); // circumferences in cm
    let mut b = Builder::new();
    let mut ring = vec![vec![0usize; seg]; rows + 1];
    for j in 0..=rows {
        let t = j as f64 / rows as f64;
        let r = (c_top + (c_wrist - c_top) * t) / std::f64::consts::TAU;
        for s in 0..seg {
            let a = s as f64 / seg as f64 * std::f64::consts::TAU;
            ring[j][s] = b.v([r * a.cos(), -length * t, r * a.sin()]);
        }
    }
    for j in 0..rows {
        for s in 0..seg {
            let s1 = (s + 1) % seg;
            b.polys.push(vec![
                ring[j][s],
                ring[j][s1],
                ring[j + 1][s1],
                ring[j + 1][s],
            ]);
        }
    }
    (Mesh::build("Sleeve", b.pos, b.polys), Vec::new())
}

fn pillow() -> (Mesh, Vec<usize>) {
    let (w, h) = (45.0, 12.0);
    let n = 6;
    let nh = 2;
    let mut b = Builder::new();
    let a = -w / 2.0;
    b.grid([a, a, h], [w, 0.0, 0.0], [0.0, w, 0.0], n, n); // top +Z
    b.grid([a, a, 0.0], [0.0, w, 0.0], [w, 0.0, 0.0], n, n); // bottom -Z
    b.grid([a, a, 0.0], [w, 0.0, 0.0], [0.0, 0.0, h], n, nh); // -Y
    b.grid([a, -a, 0.0], [0.0, 0.0, h], [w, 0.0, 0.0], nh, n); // +Y
    b.grid([a, a, 0.0], [0.0, 0.0, h], [0.0, w, 0.0], nh, n); // -X
    b.grid([-a, a, 0.0], [0.0, w, 0.0], [0.0, 0.0, h], n, nh); // +X
    (Mesh::build("Box pillow", b.pos, b.polys), Vec::new())
}

/// For each vertex, its mirror image across the model's centre plane on `axis` (0 = X, 1 = Y, 2 = Z),
/// found by position. Vertices without a twin get None.
pub fn mirror_map(m: &Mesh, axis: usize) -> Vec<Option<usize>> {
    let (lo, hi) = m.bounds();
    let c = (lo[axis] + hi[axis]) * 0.5;
    let diag = len(sub(hi, lo)).max(1e-9);
    let tol = diag * 2e-3;
    let cell = tol * 2.0;
    let key = |p: V3| ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64, (p[2] / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, &p) in m.pos.iter().enumerate() {
        grid.entry(key(p)).or_default().push(i);
    }
    m.pos
        .iter()
        .map(|&p| {
            let mut q = p;
            q[axis] = 2.0 * c - p[axis];
            let k = key(q);
            let mut best: Option<(f64, usize)> = None;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(v) = grid.get(&(k.0 + dx, k.1 + dy, k.2 + dz)) {
                            for &j in v {
                                let d = len(sub(m.pos[j], q));
                                if d <= tol && best.map(|b| d < b.0).unwrap_or(true) {
                                    best = Some((d, j));
                                }
                            }
                        }
                    }
                }
            }
            best.map(|b| b.1)
        })
        .collect()
}
