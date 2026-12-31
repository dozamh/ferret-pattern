//! Cloth around a rounded shape: the surface of a field, cut along smooth lines into pattern pieces.
//! Every line is where a second field is zero. The net gets points exactly on it, so a seam is a
//! smooth curve and not a staircase, and both of its sides share the same points.

use crate::field::{QuadMesh, grad, mesh_field, par_map, project, touches};
use crate::garment::{EdgeRef, Garment, Mark, OpenEdge, Panel, Seam, chains};
use crate::geom::*;
use std::collections::{BTreeMap, HashMap};

/// Faces that are cut away.
pub const GONE: u8 = 255;

/// A face of the net: its corners (a triangle repeats the last), the piece it is on, and what lies
/// on top of it there (0 = nothing).
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub c: [u32; 4],
    pub on: u8,
    pub top: u8,
}

#[derive(Clone, Default)]
pub struct Shell {
    pub p: Vec<V3>,
    pub f: Vec<Face>,
    /// points on a line that is already there
    tied: Vec<bool>,
    /// where the cloth is cut open: the name of each opening, and its line
    slits: Vec<(String, Vec<Edge>)>,
}

type Edge = (u32, u32);

fn edge(a: u32, b: u32) -> Edge {
    (a.min(b), a.max(b))
}

/// Corners of a face, each once.
fn ring(c: &[u32; 4]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::with_capacity(6);
    for i in c {
        if !out.contains(i) {
            out.push(*i);
        }
    }
    out
}

fn steps(c: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    (0..c.len()).map(|k| (c[k], c[(k + 1) % c.len()]))
}

/// Triangles for a small polygon, as little pointed as they can be.
fn triangles(p: &[V3], poly: &[u32]) -> Vec<[u32; 3]> {
    let at = |i: u32| p[i as usize];
    let o = at(poly[0]);
    let up = poly.windows(2).fold(V3::default(), |s, w| s + (at(w[0]) - o).cross(at(w[1]) - o)).norm();
    let good = |a: u32, b: u32, c: u32| {
        let (u, v, w) = (at(b) - at(a), at(c) - at(b), at(a) - at(c));
        u.cross(at(c) - at(a)).dot(up) / (u.dot(u) + v.dot(v) + w.dot(w)).max(1e-9)
    };
    fn best(poly: &[u32], good: &impl Fn(u32, u32, u32) -> f32) -> (f32, Vec<[u32; 3]>) {
        let n = poly.len();
        if n < 3 {
            return (f32::MAX, vec![]);
        }
        (1..n - 1)
            .map(|k| {
                let q = good(poly[0], poly[k], poly[n - 1]);
                let (a, mut l) = best(&poly[..=k], good);
                let (b, r) = best(&poly[k..], good);
                l.push([poly[0], poly[k], poly[n - 1]]);
                l.extend(r);
                (q.min(a).min(b), l)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap()
    }
    best(poly, &good).1
}

/// What the pieces, seams and edges of a net are called.
pub struct Names<'a> {
    /// name and fabric of a piece
    pub piece: &'a dyn Fn(u8) -> (String, usize),
    pub seam: &'a dyn Fn(u8, u8) -> String,
    /// an open edge, by a place on it
    pub open: &'a dyn Fn(V3) -> String,
    /// what lies on top
    pub top: &'a dyn Fn(u8) -> String,
    /// the way the pile lies
    pub flow: &'a dyn Fn(V3) -> V3,
}

impl Shell {
    /// The closed surface f = 0 inside a box, with faces of about `h` cm.
    pub fn around(f: &(impl Fn(V3) -> f32 + Sync), lo: V3, hi: V3, h: f32) -> Shell {
        let q = mesh_field(lo, hi, h, &|p, _| f(p), &|c, r| touches(f, c, r, f(c)).then_some(0));
        let mut s = Shell { slits: vec![], tied: vec![false; q.pos.len()], p: q.pos, f: q.quads.into_iter().map(|c| Face { c, on: 0, top: 0 }).collect() };
        // specks beside the shape
        s.keep_largest();
        s
    }

    fn sides(&self) -> HashMap<Edge, Vec<u32>> {
        let mut e: HashMap<Edge, Vec<u32>> = HashMap::with_capacity(self.f.len() * 2);
        for (i, f) in self.f.iter().enumerate() {
            for (a, b) in steps(&ring(&f.c)) {
                e.entry(edge(a, b)).or_default().push(i as u32);
            }
        }
        e
    }

    /// Cut the faces `on` along f = 0; `side` is told of every face where f is negative.
    pub fn cut(&mut self, on: impl Fn(&Face) -> bool, f: impl Fn(V3) -> f32 + Sync, skin: &(impl Fn(V3) -> f32 + Sync), side: impl Fn(&mut Face)) {
        let mut used = vec![false; self.p.len()];
        self.f.iter().filter(|f| on(f)).for_each(|f| f.c.iter().for_each(|&i| used[i as usize] = true));
        let mut v: Vec<f32> = par_map(self.p.len(), 256, |i| if used[i] { f(self.p[i]) } else { 1.0 });
        // a face with its corners on both sides in turn is two
        let mut more = Vec::new();
        for g in self.f.iter_mut().filter(|f| on(f)) {
            let c = g.c;
            let s = c.map(|i| v[i as usize] < 0.0);
            if c[2] != c[3] && s[0] != s[1] && s[1] != s[2] && s[2] != s[3] {
                more.push(Face { c: [c[0], c[2], c[3], c[3]], ..*g });
                g.c = [c[0], c[1], c[2], c[2]];
            }
        }
        self.f.extend(more);

        // points near the line move onto it, so no slivers come out
        let sides = self.sides();
        let line = |l: &[u32]| l.len() == 1 || l.iter().any(|&i| (self.f[i as usize].on, self.f[i as usize].top) != (self.f[l[0] as usize].on, self.f[l[0] as usize].top));
        let mut near: BTreeMap<u32, (f32, V3)> = BTreeMap::new();
        for (e, l) in &sides {
            let (a, b) = *e;
            let (va, vb) = (v[a as usize], v[b as usize]);
            if va * vb >= 0.0 || !l.iter().any(|&i| on(&self.f[i as usize])) {
                continue;
            }
            let t = va / (va - vb);
            for (i, j, t) in [(a, b, t), (b, a, 1.0 - t)] {
                let (pi, pj) = (self.p[i as usize], self.p[j as usize]);
                let to = if !self.tied[i as usize] || line(l) {
                    if t > 0.3 {
                        continue;
                    }
                    pi.lerp(pj, t)
                } else if t < 0.13 {
                    pi
                } else {
                    continue;
                };
                // the same whatever the order of the edges is
                let new = near.get(&i).is_none_or(|n| t < n.0 || (t == n.0 && to.x < n.1.x));
                if new {
                    near.insert(i, (t, to));
                }
            }
        }
        for (i, (_, to)) in near {
            let i = i as usize;
            self.p[i] = if self.tied[i] { to } else { project(skin, to, 2, 0.2) };
            (v[i], self.tied[i]) = (0.0, true);
        }

        // new points where an edge still crosses it
        let mut mid: HashMap<Edge, u32> = HashMap::new();
        let mut order: Vec<(&Edge, &Vec<u32>)> = sides.iter().collect();
        order.sort_unstable_by_key(|q| *q.0);
        for (e, l) in order {
            let (va, vb) = (v[e.0 as usize], v[e.1 as usize]);
            if va * vb < 0.0 && l.iter().any(|&i| on(&self.f[i as usize])) {
                mid.insert(*e, self.p.len() as u32);
                let q = self.p[e.0 as usize].lerp(self.p[e.1 as usize], va / (va - vb));
                self.p.push(project(skin, q, 2, 0.2));
                self.tied.push(true);
                v.push(0.0);
            }
        }
        let mut out = Vec::with_capacity(self.f.len() + mid.len() * 2);
        for g in &self.f {
            let c = ring(&g.c);
            let mut poly: Vec<u32> = Vec::with_capacity(8);
            for (a, b) in steps(&c) {
                poly.push(a);
                poly.extend(mid.get(&edge(a, b)));
            }
            let split = poly.len() > c.len();
            let whole = |g: Face, out: &mut Vec<Face>| {
                if split {
                    out.extend(triangles(&self.p, &poly).into_iter().map(|t| Face { c: [t[0], t[1], t[2], t[2]], ..g }));
                } else {
                    out.push(g);
                }
            };
            if !on(g) {
                whole(*g, &mut out);
                continue;
            }
            let sign = |i: u32| v[i as usize];
            let (neg, pos) = (poly.iter().any(|&i| sign(i) < 0.0), poly.iter().any(|&i| sign(i) > 0.0));
            if !(neg && pos) {
                let mut g = *g;
                let inside = if neg || pos { neg } else { f(poly.iter().fold(V3::default(), |s, &i| s + self.p[i as usize]) * (1.0 / poly.len() as f32)) < 0.0 };
                if inside {
                    side(&mut g);
                }
                whole(g, &mut out);
                continue;
            }
            // the side that hangs together goes from one point on the line to the other
            let n = poly.len();
            let starts = |s: f32| (0..n).filter(|&k| sign(poly[k]) * s > 0.0 && sign(poly[(k + n - 1) % n]) * s <= 0.0).collect::<Vec<_>>();
            let (sn, sp) = (starts(-1.0), starts(1.0));
            let (s, k) = if sn.len() == 1 { (-1.0, sn[0]) } else { (1.0, sp[0]) };
            let len = (0..n).take_while(|&j| sign(poly[(k + j) % n]) * s > 0.0).count();
            let one: Vec<u32> = (0..len + 2).map(|j| poly[(k + n - 1 + j) % n]).collect();
            let two: Vec<u32> = (0..n - len).map(|j| poly[(k + len + j) % n]).collect();
            for (part, below) in [(one, s < 0.0), (two, s > 0.0)] {
                let mut g = *g;
                if below {
                    side(&mut g);
                }
                if part.len() >= 3 {
                    out.extend(triangles(&self.p, &part).into_iter().map(|t| Face { c: [t[0], t[1], t[2], t[2]], ..g }));
                }
            }
        }
        self.f = out;
    }

    /// The line between the pieces `a` and `b` is an opening where `part` says so (it gets both ends
    /// of a step): nothing is cut away, only its two sides are not sewn together.
    pub fn slit(&mut self, name: String, [a, b]: [u8; 2], part: impl Fn(V3, V3) -> bool) {
        let mut on: Vec<Edge> = self
            .sides()
            .into_iter()
            .filter(|(e, l)| match l[..] {
                [x, y] => {
                    let (x, y) = (self.f[x as usize].on, self.f[y as usize].on);
                    ((x, y) == (a, b) || (y, x) == (a, b)) && part(self.p[e.0 as usize], self.p[e.1 as usize])
                }
                _ => false,
            })
            .map(|q| q.0)
            .collect();
        on.sort_unstable();
        // one line, without specks beside it
        let long = |l: &Vec<u32>| l.windows(2).map(|w| (self.p[w[0] as usize] - self.p[w[1] as usize]).len()).sum::<f32>();
        if let Some(l) = chains(on).into_iter().max_by(|a, b| long(a).total_cmp(&long(b))) {
            self.slits.push((name, l.windows(2).map(|w| edge(w[0], w[1])).collect()));
        }
    }

    /// The piece `from` is a part of `to` again. A slit between them is then a cut inside of that.
    pub fn join(&mut self, from: u8, to: u8) {
        self.f.iter_mut().filter(|f| f.on == from).for_each(|f| f.on = to);
    }

    /// Take away what is cut off.
    pub fn drop(&mut self, off: impl Fn(&Face) -> bool) {
        self.f.retain(|f| !off(f));
    }

    /// Every point on the border is on a line.
    pub fn tie(&mut self) {
        self.tied = vec![false; self.p.len()];
        for e in self.sides().into_iter().filter(|q| q.1.len() == 1) {
            (self.tied[e.0.0 as usize], self.tied[e.0.1 as usize]) = (true, true);
        }
    }

    fn area(&self, f: &Face) -> f32 {
        let v = f.c.map(|i| self.p[i as usize]);
        (v[2] - v[0]).cross(v[3] - v[1]).len() * 0.5
    }

    /// Faces that hang together and are the same in `key`: a number for each face, and how large
    /// each part is.
    fn parts(&self, sides: &HashMap<Edge, Vec<u32>>, key: impl Fn(&Face) -> u8) -> (Vec<usize>, Vec<f32>) {
        let mut no = vec![usize::MAX; self.f.len()];
        let mut size = Vec::new();
        for s in 0..self.f.len() {
            if no[s] != usize::MAX {
                continue;
            }
            let id = size.len();
            size.push(0.0);
            no[s] = id;
            let mut todo = vec![s];
            while let Some(i) = todo.pop() {
                size[id] += self.area(&self.f[i]);
                for (a, b) in steps(&ring(&self.f[i].c)) {
                    for &j in &sides[&edge(a, b)] {
                        let j = j as usize;
                        if no[j] == usize::MAX && key(&self.f[j]) == key(&self.f[i]) {
                            no[j] = id;
                            todo.push(j);
                        }
                    }
                }
            }
        }
        (no, size)
    }

    pub fn keep_largest(&mut self) {
        let (no, size) = self.parts(&self.sides(), |_| 0);
        let most = (0..size.len()).max_by(|&a, &b| size[a].total_cmp(&size[b])).unwrap_or(0);
        let mut k = 0;
        self.f.retain(|_| {
            k += 1;
            no[k - 1] == most
        });
    }

    /// Every piece in one part: scraps go to the piece they touch most.
    pub fn tidy(&mut self) {
        // what came off the rest altogether is no piece
        self.keep_largest();
        for _ in 0..12 {
            let sides = self.sides();
            let (no, size) = self.parts(&sides, |f| f.on);
            let mut most: HashMap<u8, usize> = HashMap::new();
            for (f, &n) in self.f.iter().zip(&no) {
                let m = most.entry(f.on).or_insert(n);
                if size[n] > size[*m] {
                    *m = n;
                }
            }
            let mut touch: BTreeMap<(usize, u8), f32> = BTreeMap::new();
            for (e, l) in &sides {
                if let [a, b] = l[..] {
                    let (a, b) = (a as usize, b as usize);
                    let long = (self.p[e.0 as usize] - self.p[e.1 as usize]).len();
                    for (a, b) in [(a, b), (b, a)] {
                        if self.f[a].on != self.f[b].on && most[&self.f[a].on] != no[a] {
                            *touch.entry((no[a], self.f[b].on)).or_default() += long;
                        }
                    }
                }
            }
            let mut to: HashMap<usize, (f32, u8)> = HashMap::new();
            for ((n, on), long) in touch {
                let t = to.entry(n).or_insert((long, on));
                if long > t.0 {
                    *t = (long, on);
                }
            }
            let mut changed = false;
            for (f, n) in self.f.iter_mut().zip(&no) {
                if most[&f.on] != *n {
                    f.on = to.get(n).map_or(GONE, |t| t.1);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // specks that touch nothing
        self.drop(|f| f.on == GONE);
    }

    /// Seams that run along a deep fold come out in small steps: they are drawn smooth, on the
    /// skin, and the net beside them goes along. Ends, crossings and borders stay in place.
    pub fn ease(&mut self, skin: &(impl Fn(V3) -> f32 + Sync), rounds: usize) {
        const LINE: u8 = 1;
        const STAY: u8 = 2;
        let sides = self.sides();
        let n = self.p.len();
        let mut line: Vec<Vec<u32>> = vec![vec![]; n];
        let mut all: Vec<Vec<u32>> = vec![vec![]; n];
        let mut kind = vec![0u8; n];
        let mut order: Vec<(&Edge, &Vec<u32>)> = sides.iter().collect();
        order.sort_unstable_by_key(|q| *q.0);
        for (&(a, b), l) in order {
            all[a as usize].push(b);
            all[b as usize].push(a);
            let same = matches!(l[..], [x, y] if self.f[x as usize].on == self.f[y as usize].on);
            if !same {
                line[a as usize].push(b);
                line[b as usize].push(a);
            }
            if l.len() != 2 {
                (kind[a as usize], kind[b as usize]) = (STAY, STAY);
            }
        }
        for i in 0..n {
            if kind[i] != STAY && !line[i].is_empty() {
                kind[i] = if line[i].len() == 2 { LINE } else { STAY };
            }
        }
        let mut beside: Vec<bool> = (0..n).map(|i| kind[i] == 0 && all[i].iter().any(|&j| kind[j as usize] == LINE)).collect();
        for _ in 0..2 {
            beside = (0..n).map(|i| beside[i] || kind[i] == 0 && all[i].iter().any(|&j| beside[j as usize])).collect();
        }
        let mut around: Vec<Vec<[u32; 3]>> = vec![vec![]; n];
        for f in &self.f {
            let c = ring(&f.c);
            for k in 1..c.len().saturating_sub(1) {
                let t = [c[0], c[k], c[k + 1]];
                t.iter().for_each(|&i| around[i as usize].push(t));
            }
        }
        for _ in 0..rounds {
            for i in 0..n {
                let to = if kind[i] == LINE { &line[i] } else if beside[i] { &all[i] } else { continue };
                let mid = to.iter().fold(V3::default(), |s, &j| s + self.p[j as usize]) * (1.0 / to.len() as f32);
                let new = project(skin, self.p[i].lerp(mid, 0.5), 2, 0.2);
                let up = |t: &[u32; 3], at: V3| {
                    let q = t.map(|j| if j as usize == i { at } else { self.p[j as usize] });
                    (q[1] - q[0]).cross(q[2] - q[0])
                };
                // no face may turn over or shrink to nothing
                let good = around[i].iter().all(|t| {
                    let (a, b) = (up(t, self.p[i]), up(t, new));
                    a.dot(b) > 0.25 * a.len() * b.len() && b.len() > (0.35 * a.len()).min(0.01)
                });
                if good {
                    self.p[i] = new;
                }
            }
        }
    }

    /// The seam between two pieces lies exactly in a plane: a point of it, and its normal.
    pub fn level(&mut self, on: [u8; 2], (o, n): (V3, V3), skin: &(impl Fn(V3) -> f32 + Sync)) {
        // (a piece may be cut in more, with 10 between the numbers of its parts)
        let of = |k: u8| on.iter().position(|q| k >= *q && (k - q) % 10 == 0);
        for (e, l) in self.sides() {
            let [a, b] = l[..] else { continue };
            let (Some(a), Some(b)) = (of(self.f[a as usize].on), of(self.f[b as usize].on)) else { continue };
            if a == b {
                continue;
            }
            for i in [e.0, e.1] {
                let p = &mut self.p[i as usize];
                *p = *p - n * (*p - o).dot(n);
                for _ in 0..4 {
                    let (g, d) = grad(skin, *p, 0.2);
                    let g = g - n * g.dot(n);
                    *p = *p - g * (d / g.dot(g).max(0.05)).clamp(-0.3, 0.3);
                }
            }
        }
    }

    /// Borders of the net as closed lines, running the way of their faces.
    pub fn rims(&self) -> Vec<Vec<u32>> {
        let sides = self.sides();
        let mut next: BTreeMap<u32, u32> = BTreeMap::new();
        for f in &self.f {
            for (a, b) in steps(&ring(&f.c)) {
                if sides[&edge(a, b)].len() == 1 {
                    next.insert(a, b);
                }
            }
        }
        let mut out = Vec::new();
        while let Some((&s, _)) = next.first_key_value() {
            let mut l = vec![];
            let mut i = s;
            while let Some(j) = next.remove(&i) {
                l.push(i);
                i = j;
            }
            out.push(l);
        }
        out
    }

    /// Goes on from the border `rim` to a closed line of points; gives their numbers in the net.
    /// The seams that end at the border go on to the nearest of the points.
    pub fn reach(&mut self, rim: &[u32], to: &[V3]) -> Vec<u32> {
        let (m, n) = (rim.len(), to.len());
        let first = self.p.len() as u32;
        self.p.extend(to);
        self.tied.resize(self.p.len(), true);
        let owner: HashMap<(u32, u32), Face> = self.f.iter().flat_map(|f| steps(&ring(&f.c)).map(|s| (s, *f)).collect::<Vec<_>>()).collect();
        let b = |i: usize| rim[i % m];
        let mid = |l: &mut dyn Iterator<Item = V3>, n: usize| l.fold(V3::default(), |s, p| s + p) * (1.0 / n as f32);
        let (cb, cc) = (mid(&mut rim.iter().map(|&i| self.p[i as usize]), m), mid(&mut to.iter().copied(), n));
        // both lines run around the same way
        let spin = |l: &dyn Fn(usize) -> V3, n: usize, c: V3| (0..n).fold(V3::default(), |s, i| s + (l(i) - c).cross(l((i + 1) % n) - c));
        let same = spin(&|i| self.p[rim[i] as usize], m, cb).dot(spin(&|i| to[i], n, cc)) > 0.0;
        let b0 = self.p[rim[0] as usize] - cb;
        let j0 = (0..n).min_by(|&i, &j| (to[i] - cc - b0).len().total_cmp(&(to[j] - cc - b0).len())).unwrap_or(0);
        let c = |j: usize| first + if same { (j0 + j) % n } else { (j0 + n * 2 - j % n) % n } as u32;
        let at = |i: u32| self.p[i as usize];
        let (mut i, mut j) = (0, 0);
        let mut new = Vec::new();
        while i < m || j < n {
            let (on_b, on_c) = ((at(b(i + 1)) - cb - at(c(j)) + cc).len(), (at(b(i)) - cb - at(c(j + 1)) + cc).len());
            let from = |k: usize| owner[&(b(k), b(k + 1))];
            if j == n || (i < m && on_b <= on_c) {
                new.push(Face { c: [b(i + 1), b(i), c(j), c(j)], top: 0, on: from(i).on });
                i += 1;
            } else {
                new.push(Face { c: [b(i), c(j), c(j + 1), c(j + 1)], top: 0, on: from((i + m - 1) % m).on });
                j += 1;
            }
        }
        self.f.extend(new);
        (0..n as u32).map(|j| first + j).collect()
    }

    /// A wall as thick as `wall` (cm) with the net as its outside, closed along the border.
    pub fn thicken(&self, skin: &(impl Fn(V3) -> f32 + Sync), wall: f32) -> QuadMesh {
        let n = self.p.len() as u32;
        let mut pos = self.p.clone();
        pos.extend(par_map(self.p.len(), 256, |i| self.p[i] - grad(skin, self.p[i], 0.2).0.norm() * wall));
        let mut quads: Vec<[u32; 4]> = self.f.iter().map(|f| f.c).collect();
        quads.extend(self.f.iter().map(|f| [f.c[2], f.c[1], f.c[0], if f.c[3] == f.c[2] { f.c[0] } else { f.c[3] }].map(|i| i + n)));
        let sides = self.sides();
        for f in &self.f {
            for (a, b) in steps(&ring(&f.c)) {
                if sides[&edge(a, b)].len() == 1 {
                    quads.push([b, a, a + n, b + n]);
                }
            }
        }
        QuadMesh { pos, nrm: vec![], quads }
    }

    /// Every face in four, for a piece of only a few. Its edge follows the line edge = 0.
    pub fn finer(&mut self, skin: &(impl Fn(V3) -> f32 + Sync), edge: impl Fn(V3) -> f32) {
        let mut mid: HashMap<Edge, u32> = HashMap::new();
        let sides = self.sides();
        let old = std::mem::take(&mut self.f);
        for f in old {
            let c = ring(&f.c);
            let n = c.len();
            let m: Vec<u32> = (0..n)
                .map(|k| {
                    let (a, b) = (c[k], c[(k + 1) % n]);
                    *mid.entry(self::edge(a, b)).or_insert_with(|| {
                        let mut p = (self.p[a as usize] + self.p[b as usize]) * 0.5;
                        for _ in 0..3 {
                            if sides[&self::edge(a, b)].len() == 1 {
                                let (g, e) = grad(&edge, p, 0.1);
                                p = p - g * (e / g.dot(g).max(0.1)).clamp(-0.15, 0.15);
                            }
                            let (g, e) = grad(skin, p, 0.1);
                            p = p - g * (e / g.dot(g).max(0.1)).clamp(-0.15, 0.15);
                        }
                        self.p.push(p);
                        self.tied.push(false);
                        self.p.len() as u32 - 1
                    })
                })
                .collect();
            if n == 3 {
                self.f.push(Face { c: [m[0], m[1], m[2], m[2]], ..f });
                self.f.extend((0..3).map(|k| Face { c: [c[k], m[k], m[(k + 2) % 3], m[(k + 2) % 3]], ..f }));
            } else {
                self.p.push(m.iter().fold(V3::default(), |s, &i| s + self.p[i as usize]) * (1.0 / n as f32));
                self.tied.push(false);
                let i = self.p.len() as u32 - 1;
                self.f.extend((0..n).map(|k| Face { c: [c[k], m[k], i, m[(k + n - 1) % n]], ..f }));
            }
        }
    }

    /// Move every point; `by` gets its place and the way out.
    pub fn puff(&mut self, skin: &(impl Fn(V3) -> f32 + Sync), by: impl Fn(V3) -> f32) {
        for p in &mut self.p {
            let (n, _) = grad(skin, *p, 0.3);
            *p += n.norm() * by(*p);
        }
    }

    /// The pieces with their seams, open edges and marks.
    pub fn garment(&self, n: &Names) -> Garment {
        let mut kinds: Vec<u8> = self.f.iter().map(|f| f.on).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let mut g = Garment { name: String::new(), panels: vec![], seams: vec![], edges: vec![], fabrics: vec![], marks: vec![] };
        let mut maps: Vec<HashMap<u32, usize>> = Vec::new();
        let mut at = vec![(0usize, 0u32); self.f.len()];
        for (k, &on) in kinds.iter().enumerate() {
            let mut map = HashMap::new();
            let (name, fabric) = (n.piece)(on);
            let mut q = Panel { name, rows: 0, cols: 0, p: vec![], faces: vec![], flow: vec![], fabric };
            for (fi, f) in self.f.iter().enumerate().filter(|f| f.1.on == on) {
                at[fi] = (k, q.faces.len() as u32);
                q.faces.push(f.c.map(|i| {
                    *map.entry(i).or_insert_with(|| {
                        let p = self.p[i as usize];
                        q.p.push(p);
                        q.flow.push((n.flow)(p));
                        q.p.len() - 1
                    }) as u32
                }));
            }
            g.panels.push(q);
            maps.push(map);
        }
        let mut seams: BTreeMap<(usize, usize), Vec<Edge>> = BTreeMap::new();
        let mut open: BTreeMap<(String, usize), Vec<Edge>> = BTreeMap::new();
        let mut marks: BTreeMap<(usize, u8), Vec<Edge>> = BTreeMap::new();
        let slits: HashMap<Edge, usize> = self.slits.iter().enumerate().flat_map(|(k, s)| s.1.iter().map(move |e| (*e, k))).collect();
        let mut cuts: BTreeMap<(usize, usize), Vec<Edge>> = BTreeMap::new();
        for (e, l) in self.sides() {
            let k = |i: u32| at[i as usize].0;
            if let (Some(&n), [a, b]) = (slits.get(&e), &l[..]) {
                let (a, b) = (k(*a), k(*b));
                if a == b {
                    cuts.entry((a, n)).or_default().push(e);
                } else {
                    [a, b].into_iter().for_each(|p| open.entry((self.slits[n].0.clone(), p)).or_default().push(e));
                }
                continue;
            }
            match l[..] {
                [a] => {
                    let mid = (self.p[e.0 as usize] + self.p[e.1 as usize]) * 0.5;
                    open.entry(((n.open)(mid), k(a))).or_default().push(e);
                }
                [a, b] if k(a) != k(b) => seams.entry((k(a).min(k(b)), k(a).max(k(b)))).or_default().push(e),
                _ => {}
            }
            if let [a, b] = l[..] {
                let (a, b) = (&self.f[a as usize], &self.f[b as usize]);
                // on a seam both pieces have the line up to it
                if a.top != b.top && a.on == b.on {
                    marks.entry((kinds.iter().position(|q| *q == a.on).unwrap(), a.top.max(b.top))).or_default().push(e);
                }
            }
        }
        let side = |panel: usize, l: &[u32]| EdgeRef { panel, idx: l.iter().map(|i| maps[panel][i]).collect() };
        for ((a, b), mut es) in seams {
            es.sort_unstable();
            for l in chains(es) {
                g.seams.push(Seam { name: (n.seam)(kinds[a], kinds[b]), a: side(a, &l), b: side(b, &l) });
            }
        }
        for ((name, panel), mut es) in open {
            es.sort_unstable();
            let parts = chains(es).iter().map(|l| side(panel, l)).collect::<Vec<_>>();
            match g.edges.iter_mut().find(|e| e.name == name) {
                Some(e) => e.parts.extend(parts),
                None => g.edges.push(OpenEdge { name, parts }),
            }
        }
        for ((panel, top), mut es) in marks {
            es.sort_unstable();
            let under: Vec<u32> = (0..self.f.len()).filter(|&i| at[i].0 == panel && self.f[i].top == top).map(|i| at[i].1).collect();
            for (k, l) in chains(es).iter().enumerate() {
                g.marks.push(Mark { name: (n.top)(top), panel, idx: side(panel, l).idx, under: if k == 0 { under.clone() } else { vec![] }, cut: false });
            }
        }
        for ((panel, n), mut es) in cuts {
            es.sort_unstable();
            g.marks.extend(chains(es).iter().map(|l| Mark { name: self.slits[n].0.clone(), panel, idx: side(panel, l).idx, under: vec![], cut: true }));
        }
        g
    }
}

impl Garment {
    /// Take another garment in; its fabrics join those that are the same.
    pub fn add(&mut self, o: Garment) -> usize {
        let first = self.panels.len();
        let fabric: Vec<usize> = o
            .fabrics
            .into_iter()
            .map(|f| {
                self.fabrics.iter().position(|q| *q == f).unwrap_or_else(|| {
                    self.fabrics.push(f);
                    self.fabrics.len() - 1
                })
            })
            .collect();
        self.panels.extend(o.panels.into_iter().map(|p| Panel { fabric: fabric[p.fabric], ..p }));
        let to = |e: EdgeRef| EdgeRef { panel: e.panel + first, ..e };
        self.seams.extend(o.seams.into_iter().map(|s| Seam { a: to(s.a), b: to(s.b), ..s }));
        self.edges.extend(o.edges.into_iter().map(|e| OpenEdge { parts: e.parts.into_iter().map(to).collect(), ..e }));
        self.marks.extend(o.marks.into_iter().map(|m| Mark { panel: m.panel + first, ..m }));
        first
    }

    /// A left part and its mirror image, with L and R at the end of every name.
    pub fn both_sides(&self) -> Garment {
        let named = |s: &str, sd: &str| format!("{s} {sd}");
        let mut out = Garment { panels: vec![], seams: vec![], edges: vec![], marks: vec![], ..self.clone() };
        for sd in ["L", "R"] {
            let mut g = self.clone();
            g.panels = self.panels.iter().map(|p| if sd == "L" { Panel { name: named(&p.name, sd), ..p.clone() } } else { p.mirrored(named(&p.name, sd)) }).collect();
            g.seams.iter_mut().for_each(|s| s.name = named(&s.name, sd));
            g.edges.iter_mut().for_each(|e| e.name = named(&e.name, sd));
            g.marks.iter_mut().for_each(|m| m.name = named(&m.name, sd));
            g.fabrics = self.fabrics.clone();
            out.add(g);
        }
        out
    }
}
