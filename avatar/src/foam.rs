//! The filling: the space between the body and the padded shape, divided into parts. Each part is
//! made twice: as a closed solid to print, and as flat pieces of sheet foam to cut and glue.
//!
//! A part is a net of rays from inside the body. Every ray knows where the filling begins (on the
//! skin) and ends (under the suit). The net is cut where the filling gets too thin; its points
//! nearest to the cut are moved onto it, so the border is a smooth line and not a staircase.

use crate::body::*;
use crate::field::{QuadMesh, exit_ray, par_map};
use crate::cut::{self, Cut};
use crate::flat;
use crate::garment::*;
use crate::geom::*;
use crate::marks::Assembly;
use crate::paws::{self, Shod};
use crate::project::{Cuts, FOAM, LINER, Lay, lay_all};
use crate::suit::{Chest, Filling, Form, Make, SuitParams, Zone};
use crate::tail::{self, Core};
use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

/// Smaller scraps than this (square cm) are left out.
const SCRAP: f32 = 30.0;
/// Left and right parts keep this far from the mirror plane, and parts end this far from the line
/// they share (cm).
const APART: f32 = 0.1;
/// Slits narrower than this (cm) are closed.
const SLIT: f32 = 1.2;

/// A closed part of the filling.
#[derive(Clone)]
pub struct Solid {
    pub name: String,
    /// what fills a tail or a foot paw, not a pad
    pub tail: bool,
    pub paw: bool,
    /// the outside, then the inside, then the border between them; of a tail the outside and its base
    pub mesh: QuadMesh,
    /// faces on the outside, and just as many on the inside
    faces: usize,
    pub litres: f32,
    /// thickest place (cm)
    pub thick: f32,
    /// width, height and depth (cm)
    pub size: V3,
    /// Which way is up when it is printed, if that is not the way it is worn.
    pub stand: Option<V3>,
}

/// A place on a part that is turned so that `up` is on top.
pub fn upright(p: V3, up: V3) -> V3 {
    let y = up.norm();
    let x = if y.x.abs() < 0.9 { v3(1.0, 0.0, 0.0) } else { v3(0.0, 0.0, 1.0) };
    let x = (x - y * x.dot(y)).norm();
    v3(p.dot(x), p.dot(y), p.dot(x.cross(y)))
}

impl Solid {
    /// Any closed mesh as a part.
    pub fn closed(name: &str, mut mesh: QuadMesh) -> Solid {
        mesh.nrm = normals(&mesh.pos, &mesh.quads);
        let (lo, hi) = bounds(&mesh.pos);
        let size = hi - lo;
        Solid { name: name.into(), tail: false, paw: true, faces: mesh.quads.len(), litres: litres(&mesh), thick: size.x.min(size.y).min(size.z), size, stand: None, mesh }
    }
    /// Printed with the side `up` on top.
    pub fn standing(mut self, up: V3) -> Solid {
        self.stand = Some(up);
        let (lo, hi) = bounds(&self.mesh.pos.iter().map(|p| upright(*p, up)).collect::<Vec<_>>());
        self.size = hi - lo;
        self
    }
    /// The same part, or its mirror image, with another name.
    pub fn side(&self, name: &str, mirror: bool) -> Solid {
        let mut s = Solid { name: name.into(), ..self.clone() };
        if mirror {
            s.mesh.pos.iter_mut().chain(&mut s.mesh.nrm).for_each(|p| *p = p.mirror_x());
            s.mesh.quads.iter_mut().for_each(|q| q.reverse());
            s.stand = s.stand.map(|v| v.mirror_x());
        }
        s
    }
    /// Under the suit.
    pub fn is_pad(&self) -> bool {
        !self.tail && !self.paw
    }
}

#[derive(Default)]
pub struct Padding {
    /// Left and right are parts of their own.
    pub solids: Vec<Solid>,
    /// The same from sheets of foam.
    pub foam: Cuts,
    /// What lies between the padding and the body: fabric to sew, and thin shells to print.
    pub liner: Cuts,
    pub shells: Vec<Solid>,
}

impl Padding {
    /// Under the suit, without the tail.
    pub fn litres(&self) -> f32 {
        self.solids.iter().filter(|c| c.is_pad()).fold(0.0, |s, c| s + c.litres)
    }
    /// All parts in one mesh for the picture, with an edge along the borders.
    pub fn view(&self) -> QuadMesh {
        let mut out = QuadMesh::default();
        for s in &self.solids {
            let (outside, rest) = s.mesh.quads.split_at(s.faces);
            let (inside, border) = rest.split_at(s.faces.min(rest.len()));
            for quads in [outside, inside, border] {
                let n = out.pos.len() as u32;
                out.pos.extend(&s.mesh.pos);
                out.nrm.extend(normals(&s.mesh.pos, quads));
                out.quads.extend(quads.iter().map(|q| q.map(|i| i + n)));
            }
        }
        out
    }
}

/// Parts in one mesh, each in a tone of its own; left and right have the same. `hot` stands out.
pub fn colored(parts: &[Solid], hot: Option<&str>) -> Mesh {
    const TONES: [[f32; 3]; 6] = [[0.93, 0.80, 0.52], [0.62, 0.76, 0.88], [0.90, 0.66, 0.58], [0.66, 0.82, 0.62], [0.80, 0.70, 0.90], [0.86, 0.84, 0.74]];
    let bare = |n: &str| n.trim_end_matches(" L").trim_end_matches(" R").to_string();
    let mut names: Vec<String> = Vec::new();
    let mut out = Mesh::default();
    for s in parts {
        let name = bare(&s.name);
        let k = names.iter().position(|n| *n == name).unwrap_or_else(|| {
            names.push(name.clone());
            names.len() - 1
        });
        let tone = if hot.is_some_and(|h| bare(h) == name) { [1.0, 0.63, 0.0] } else { TONES[k % TONES.len()] };
        let one = Padding { solids: vec![s.clone()], ..Default::default() }.view().to_mesh(|_| tone);
        let n = out.pos.len() as u32;
        out.pos.extend(one.pos);
        out.nrm.extend(one.nrm);
        out.col.extend(one.col);
        out.tris.extend(one.tris.iter().map(|t| t.map(|i| i + n)));
    }
    out
}

// ---------------------------------------------------------------- the net

type Ray<'a> = Box<dyn Fn(f32, f32) -> (V3, V3) + Sync + 'a>;
type Limit<'a> = Box<dyn Fn(V3) -> f32 + Sync + 'a>;
type Ring<'a> = Box<dyn Fn(f32, f32) -> f32 + Sync + 'a>;

/// Where a part lies: rays in `u` (along, 0..1) and `v` (around, 0..1).
struct Chart<'a> {
    name: String,
    zone: Zone,
    ray: Ray<'a>,
    /// size along and around (cm), to choose how many rays
    size: (f32, f32),
    kind: Kind,
    /// parts of the body and of the padded shape it lies on
    skin: u32,
    form: u32,
    /// how far a point is from places this part keeps away from
    limit: Limit<'a>,
    /// where a sleeve must be closed all around, however thin it gets
    ring: Ring<'a>,
    /// down the body
    down: V3,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// around a limb; `v` = 0 is on the inside
    Sleeve,
    /// left half of a part that lies across the centre line; `v` = 0 is on it
    Centred,
    /// on one side only
    Patch,
}

/// One ray of a net.
#[derive(Clone, Copy, Default)]
struct Site {
    inn: V3,
    out: V3,
    /// filling here, less the least there must be; the net is cut at 0
    more: f32,
    /// distance to everything else that ends the part
    keep: f32,
    /// a hole here may be closed
    room: bool,
}

/// The least a part may be: the gap to the skin and the thinnest wall, and whether sleeves close.
#[derive(Clone, Copy)]
struct Least {
    gap: f32,
    wall: f32,
    ring: bool,
    slit: bool,
}

impl Chart<'_> {
    fn at(&self, form: &Form, u: f32, v: f32, l: Least) -> Site {
        let (o, d) = (self.ray)(u, v);
        let skin = |p: V3| form.body.parts(p, self.skin);
        if skin(o) > -0.1 {
            return Site { inn: o, out: o, more: -1.0, keep: -1.0, room: false };
        }
        let t_in = exit_ray(&|p| skin(p) - l.gap, o, d, 0.5, 60.0);
        // the body is a little fuller where an arm or a hand begins
        let whole = |p: V3| form.body.dist(p);
        let t_in = t_in + exit_ray(&|p| whole(p) - l.gap, o + d * t_in, d, 0.2, 1.4);
        let t_min = t_in + exit_ray(&|p| skin(p).min(whole(p)) - l.gap - l.wall, o + d * t_in, d, 0.2, 3.0);
        // the other half of the body begins at the mirror plane
        let plane = if self.kind != Kind::Centred && d.x < -1e-3 { ((o.x - APART) / -d.x).max(0.0) } else { f32::MAX };
        // in small steps, or the ray jumps over the narrow gap between the legs
        let t_out = t_in + exit_ray(&|p| form.dist(p, self.form).max(if plane < f32::MAX { APART - p.x } else { f32::MIN }) * 0.7, o + d * t_in, d, 0.12, 60.0);
        let p = o + d * t_out;
        let mut more = skin(p).min(whole(p)) - l.gap - l.wall;
        if l.ring {
            more = more.max((self.ring)(u, v));
        }
        let room = ((plane - t_min) * 0.7).min(9.0);
        let own = form.owns(self.zone, p) - APART;
        let inn = o + d * t_in.min(plane);
        let keep = own.min((self.limit)(p)).min((self.limit)(inn));
        Site { inn, out: o + d * t_out.max(t_min).min(plane), more: more.min(room), keep, room: room > 0.0 }
    }
}

/// The part of a net that is filled, as an open surface with an inner and an outer point each.
struct Skin {
    inn: Vec<V3>,
    out: Vec<V3>,
    faces: Vec<[u32; 4]>,
    /// row and column of each face as shares of the net; columns of a mirrored half are negative
    at: Vec<(f32, f32)>,
    /// goes all the way around a limb
    round: bool,
    /// touches the centre line, so left and right are one
    whole: bool,
}

/// Cut a net where the filling is `deep` cm deep.
fn cut_out(chart: &Chart, sites: &[Site], rows: usize, cols: usize, wrap: bool, deep: f32) -> Option<Skin> {
    let mid = chart.kind == Kind::Centred;
    let id = |r: usize, c: usize| r * cols + c % cols;
    let n = rows * cols;
    // two reasons to end, each with its own scale
    let mut ends: Vec<[f32; 2]> = sites.iter().map(|s| [s.more - deep, s.keep].map(|x| if x.abs() < 1e-4 { -1e-4 } else { x.clamp(-6.0, 30.0) })).collect();
    let mut m: Vec<f32> = ends.iter().map(|e| e[0].min(e[1])).collect();
    let beside = |i: usize| {
        let (r, c) = (i / cols, i % cols);
        let left = if c > 0 { Some(i - 1) } else if wrap { Some(i + cols - 1) } else { None };
        let right = if c + 1 < cols { Some(i + 1) } else if wrap { Some(i + 1 - cols) } else { None };
        [(r > 0).then(|| i.wrapping_sub(cols)), (r + 1 < rows).then_some(i + cols), left, right]
    };
    // groups of neighbouring points on the same side of the cut
    let groups = |m: &[f32]| {
        let mut g = vec![usize::MAX; n];
        let mut lists: Vec<Vec<usize>> = Vec::new();
        for s in 0..n {
            if g[s] != usize::MAX {
                continue;
            }
            g[s] = lists.len();
            let mut list = vec![s];
            let mut k = 0;
            while k < list.len() {
                for j in beside(list[k]).into_iter().flatten() {
                    if g[j] == usize::MAX && (m[j] > 0.0) == (m[s] > 0.0) {
                        g[j] = lists.len();
                        list.push(j);
                    }
                }
                k += 1;
            }
            lists.push(list);
        }
        lists
    };
    // slits too narrow to be of use, such as between two breasts
    for r in 0..rows {
        let row = r * cols..(r + 1) * cols;
        let mut from = mid.then_some(row.start);
        for i in row {
            if m[i] <= 0.0 {
                continue;
            }
            if let Some(a) = from.filter(|&a| a + 1 < i || m[a] <= 0.0) {
                let centre = m[a] <= 0.0;
                let wide = if centre { 2.0 * sites[i].out.x } else { (sites[i].out - sites[a].out).len() };
                let gap = a + usize::from(!centre)..i;
                if wide < SLIT && gap.clone().all(|k| sites[k].room) {
                    for k in gap {
                        m[k] = 0.3;
                        ends[k] = [0.3; 2];
                    }
                }
            }
            from = Some(i);
        }
    }
    let bare = groups(&m);
    for list in &bare {
        let open = |&i: &usize| i < cols || i >= n - cols || (!wrap && (i % cols == cols - 1 || (i % cols == 0 && !mid)));
        // close holes
        if m[list[0]] <= 0.0 && !list.iter().any(open) && list.iter().all(|&i| sites[i].room) {
            for &i in list {
                m[i] = 0.3;
                ends[i] = [0.3; 2];
            }
        }
    }
    let cell = chart.size.0 * chart.size.1 / n as f32;
    let mut parts: Vec<Vec<usize>> = groups(&m).into_iter().filter(|l| m[l[0]] > 0.0).collect();
    parts.sort_by_key(|l| std::cmp::Reverse(l.len()));
    if parts.first().is_none_or(|l| (l.len() as f32) * cell < SCRAP) {
        return None;
    }
    for i in parts.iter().skip(1).flatten() {
        m[*i] = -0.5;
        ends[*i] = [-0.5; 2];
    }
    // move the nearer end of every edge that crosses the cut onto it
    let mut near = vec![(f32::MAX, 0usize); n];
    for i in 0..n {
        for (k, j) in beside(i).into_iter().enumerate().filter_map(|(k, j)| j.map(|j| (k, j))) {
            if m[i] > 0.0 && m[j] <= 0.0 {
                let t = (0..2).filter(|&k| ends[j][k] <= 0.0).map(|k| ends[i][k] / (ends[i][k] - ends[j][k])).fold(1.0, f32::min);
                // points on the centre line stay there
                let held = |i: usize| mid && k >= 2 && i % cols == 0;
                let first = if held(i) { false } else if held(j) { true } else { t < 0.5 };
                let (a, b, t) = if first { (i, j, t) } else { (j, i, 1.0 - t) };
                if t < near[a].0 {
                    near[a] = (t, b);
                }
            }
        }
    }
    let on: Vec<bool> = near.iter().map(|q| q.0 < f32::MAX).collect();
    let moved = |get: fn(&Site) -> V3| -> Vec<V3> { (0..n).map(|i| if on[i] { get(&sites[i]).lerp(get(&sites[near[i].1]), near[i].0) } else { get(&sites[i]) }).collect() };
    let (inn, out) = (moved(|s| s.inn), moved(|s| s.out));
    let mut faces: Vec<[u32; 4]> = Vec::new();
    let mut at = Vec::new();
    for r in 0..rows - 1 {
        for c in 0..if wrap { cols } else { cols - 1 } {
            let q = [id(r, c), id(r, c + 1), id(r + 1, c + 1), id(r + 1, c)];
            let used: Vec<usize> = q.into_iter().filter(|&i| on[i] || m[i] > 0.0).collect();
            let inside = used.iter().filter(|&&i| !on[i]).count();
            let sure = inside > 0 || used.iter().map(|&i| m[i]).sum::<f32>() > 0.0;
            let f = match used[..] {
                [a, b, c, d] if sure => [a, b, c, d],
                [a, b, c] if inside > 0 => [a, b, c, c],
                _ => continue,
            };
            faces.push(f.map(|i| i as u32));
            at.push(((r as f32 + 0.5) / (rows - 1) as f32, (c as f32 + 0.5) / if wrap { cols } else { cols - 1 } as f32));
        }
    }
    // the outside looks away from the body
    let vote: f32 = faces.iter().map(|f| f.map(|i| i as usize)).map(|q| (out[q[2]] - out[q[0]]).cross(out[q[3]] - out[q[1]]).dot(out[q[0]] - inn[q[0]])).sum();
    if vote < 0.0 {
        faces.iter_mut().for_each(turn);
    }
    // only what hangs together by more than a corner
    let same = beside_of(&faces);
    let mut group = vec![usize::MAX; faces.len()];
    let mut best = (0, 0);
    for k in 0..faces.len() {
        if group[k] != usize::MAX {
            continue;
        }
        group[k] = k;
        let mut list = vec![k];
        let mut i = 0;
        while i < list.len() {
            for &j in &same[list[i]] {
                if group[j] == usize::MAX {
                    group[j] = k;
                    list.push(j);
                }
            }
            i += 1;
        }
        best = best.max((list.len(), k));
    }
    let mut keep = group.iter().map(|&g| g == best.1);
    faces.retain(|_| keep.next().unwrap());
    let mut keep = group.iter().map(|&g| g == best.1);
    at.retain(|_| keep.next().unwrap());
    let round = wrap && (0..rows).any(|r| (0..cols).all(|c| m[id(r, c)] > 0.0));
    let whole = mid && faces.iter().any(|f| corners(f).iter().filter(|&&i| i as usize % cols == 0).count() > 1);
    let mut s = Skin { inn, out, faces, at, round, whole };
    if mid && !whole {
        // left and right are parts of their own
        s.inn.iter_mut().chain(&mut s.out).for_each(|p| p.x = p.x.max(APART));
    }
    if whole {
        // points on the centre line are shared by both halves
        s.inn.extend(s.inn.clone().iter().map(|p| p.mirror_x()));
        s.out.extend(s.out.clone().iter().map(|p| p.mirror_x()));
        for k in 0..s.faces.len() {
            let mut f = s.faces[k].map(|i| if i as usize % cols == 0 { i } else { i + n as u32 });
            turn(&mut f);
            s.faces.push(f);
            s.at.push((s.at[k].0, -s.at[k].1));
        }
    }
    s.tidy();
    Some(s)
}

/// The other side up; a triangle keeps its last corner twice.
fn turn(f: &mut [u32; 4]) {
    *f = if f[2] == f[3] { [f[0], f[2], f[1], f[1]] } else { [f[0], f[3], f[2], f[1]] };
}

fn corners(f: &[u32; 4]) -> &[u32] {
    if f[2] == f[3] { &f[..3] } else { &f[..] }
}

/// The faces beside each face.
fn beside_of(faces: &[[u32; 4]]) -> Vec<Vec<usize>> {
    let mut edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (k, f) in faces.iter().enumerate() {
        let c = corners(f);
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            edge.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    let mut beside = vec![Vec::new(); faces.len()];
    for l in edge.values() {
        if let [a, b] = l[..] {
            beside[a].push(b);
            beside[b].push(a);
        }
    }
    beside.iter_mut().for_each(|b| b.sort_unstable());
    beside
}

/// Edges of a net that have a face on one side only, in the direction of that face.
fn rim_of(faces: &[[u32; 4]]) -> Vec<(u32, u32)> {
    let mut e: HashMap<(u32, u32), u32> = HashMap::new();
    let each = |f: &[u32; 4]| {
        let c = corners(f).to_vec();
        (0..c.len()).map(move |k| (c[k], c[(k + 1) % c.len()])).collect::<Vec<_>>()
    };
    for (a, b) in faces.iter().flat_map(each) {
        *e.entry((a.min(b), a.max(b))).or_default() += 1;
    }
    faces.iter().flat_map(each).filter(|&(a, b)| e[&(a.min(b), a.max(b))] == 1).collect()
}

impl Skin {
    /// Points used by faces only, a point of its own for each group of faces that only touch
    /// there, and an even border.
    fn tidy(&mut self) {
        let mut around: HashMap<u32, Vec<usize>> = HashMap::new();
        for (k, f) in self.faces.iter().enumerate() {
            corners(f).iter().for_each(|&i| around.entry(i).or_default().push(k));
        }
        let (mut inn, mut out) = (Vec::new(), Vec::new());
        let old = self.faces.clone();
        let mut keys: Vec<u32> = around.keys().copied().collect();
        keys.sort_unstable();
        for i in keys {
            let mut left = around[&i].clone();
            while let Some(k) = left.pop() {
                let mut fan = vec![k];
                let mut j = 0;
                while j < fan.len() {
                    let a = corners(&old[fan[j]]).to_vec();
                    left.retain(|&q| {
                        // two faces lie side by side when they share another point as well
                        let joined = corners(&old[q]).iter().filter(|c| a.contains(c)).count() > 1;
                        if joined {
                            fan.push(q);
                        }
                        !joined
                    });
                    j += 1;
                }
                for q in fan {
                    for (c, o) in self.faces[q].iter_mut().zip(old[q]) {
                        if o == i {
                            *c = inn.len() as u32;
                        }
                    }
                }
                inn.push(self.inn[i as usize]);
                out.push(self.out[i as usize]);
            }
        }
        (self.inn, self.out) = (inn, out);
        let mut next: Vec<Vec<u32>> = vec![Vec::new(); self.inn.len()];
        for (a, b) in rim_of(&self.faces) {
            next[a as usize].push(b);
            next[b as usize].push(a);
        }
        for _ in 0..3 {
            for p in [&mut self.inn, &mut self.out] {
                let was = p.clone();
                for (i, n) in next.iter().enumerate() {
                    if let [a, b] = n[..] {
                        let mid = (was[a as usize] + was[b as usize]) * 0.5;
                        // corners of the net stay
                        if (was[a as usize] - was[i]).norm().dot((was[b as usize] - was[i]).norm()) < -0.3 {
                            p[i] = was[i].lerp(mid, 0.5);
                        }
                    }
                }
            }
        }
    }

    /// Smooth the places where the closed part would cut through itself.
    fn mend(&mut self) {
        let n = self.out.len();
        let mut next: Vec<Vec<u32>> = vec![Vec::new(); n];
        for f in &self.faces {
            let c = corners(f);
            for k in 0..c.len() {
                let (a, b) = (c[k], c[(k + 1) % c.len()]);
                next[a as usize].push(b);
                next[b as usize].push(a);
            }
        }
        let mut rim: Vec<u32> = rim_of(&self.faces).into_iter().map(|e| e.0).collect();
        rim.sort_unstable();
        rim.dedup();
        for round in 0..24 {
            let m = self.solid();
            let mut bad: Vec<usize> = crossings(&m.pos, &m.quads).into_iter().flatten().flatten().map(|i| i as usize).map(|i| if i < 2 * n { i % n } else { rim[i - 2 * n] as usize }).collect();
            if bad.is_empty() {
                break;
            }
            // where that does not help, a wider place is smoothed
            for _ in 0..1 + round / 5 {
                bad.extend(bad.clone().iter().flat_map(|&i| next[i].iter().map(|&j| j as usize)));
                bad.sort_unstable();
                bad.dedup();
            }
            for p in [&mut self.inn, &mut self.out] {
                let was = p.clone();
                for &i in &bad {
                    // the border's points only move along it, as long as that is enough
                    let on = round < 12 && rim.binary_search(&(i as u32)).is_ok();
                    let l: Vec<V3> = next[i].iter().filter(|j| !on || rim.binary_search(j).is_ok()).map(|&j| was[j as usize]).collect();
                    let mid = l.iter().fold(V3::default(), |s, &q| s + q) * (1.0 / l.len().max(1) as f32);
                    p[i] = was[i].lerp(mid, 0.5);
                }
            }
        }
    }

    fn area(&self) -> f32 {
        self.faces.iter().map(|f| f.map(|i| self.out[i as usize])).map(|v| (v[2] - v[0]).cross(v[3] - v[1]).len() * 0.5).sum()
    }

    /// Both surfaces and a rounded border between them.
    fn solid(&self) -> QuadMesh {
        let n = self.out.len() as u32;
        let mut pos: Vec<V3> = self.out.iter().chain(&self.inn).copied().collect();
        let mut quads = self.faces.clone();
        quads.extend(self.faces.iter().map(|f| {
            let mut f = f.map(|i| i + n);
            turn(&mut f);
            f
        }));
        let rim = rim_of(&self.faces);
        // away from the part, along its surface
        let mut away: HashMap<u32, V3> = HashMap::new();
        for &(a, b) in &rim {
            let (p, q) = (self.out[a as usize], self.out[b as usize]);
            let up = (p - self.inn[a as usize] + q - self.inn[b as usize]).norm();
            let w = (q - p).cross(up);
            for i in [a, b] {
                *away.entry(i).or_default() += w;
            }
        }
        let mut order: Vec<u32> = away.keys().copied().collect();
        order.sort_unstable();
        let beside: HashSet<(u32, u32)> = rim.iter().copied().collect();
        let mut ring: HashMap<u32, u32> = HashMap::new();
        for i in order {
            let (o, k) = (self.out[i as usize], self.inn[i as usize]);
            // not into the border across a narrow place
            let across = away.keys().filter(|&&j| j != i && !beside.contains(&(i, j)) && !beside.contains(&(j, i))).map(|&j| (self.out[j as usize] - o).len().min((self.inn[j as usize] - k).len())).fold(f32::MAX, f32::min);
            let mut p = (o + k) * 0.5 + away[&i].norm() * ((o - k).len() * 0.22).min(0.14).min(across * 0.3);
            // left and right parts stay on their side
            if o.x >= APART * 0.9 && k.x >= APART * 0.9 {
                p.x = p.x.max(APART * 0.6);
            }
            ring.insert(i, pos.len() as u32);
            pos.push(p);
        }
        for &(a, b) in &rim {
            let (x, y) = (ring[&a], ring[&b]);
            quads.push([b, a, x, y]);
            quads.push([y, x, a + n, b + n]);
        }
        QuadMesh { pos, nrm: vec![], quads }
    }
}

fn normals(pos: &[V3], quads: &[[u32; 4]]) -> Vec<V3> {
    let mut nrm = vec![V3::default(); pos.len()];
    for f in quads {
        let v = f.map(|i| pos[i as usize]);
        let w = (v[2] - v[0]).cross(v[3] - v[1]);
        f.iter().for_each(|&i| nrm[i as usize] += w);
    }
    nrm.iter_mut().for_each(|v| *v = v.norm());
    nrm
}

/// Pairs of triangles without a common point that cut each other, as numbers of points.
pub fn crossings(pos: &[V3], quads: &[[u32; 4]]) -> Vec<[[u32; 3]; 2]> {
    const CELL: f32 = 1.2;
    let tris: Vec<[u32; 3]> = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).collect();
    let boxes: Vec<[[f32; 3]; 2]> = tris
        .iter()
        .map(|t| {
            let v = t.map(|i| pos[i as usize]).map(|p| [p.x, p.y, p.z]);
            [std::array::from_fn(|k| v[0][k].min(v[1][k]).min(v[2][k])), std::array::from_fn(|k| v[0][k].max(v[1][k]).max(v[2][k]))]
        })
        .collect();
    let cell = |x: f32| (x / CELL).floor() as i32;
    let mut cells: Vec<([i32; 3], u32)> = Vec::with_capacity(tris.len() * 4);
    for (k, [lo, hi]) in boxes.iter().enumerate() {
        for x in cell(lo[0])..=cell(hi[0]) {
            for y in cell(lo[1])..=cell(hi[1]) {
                for z in cell(lo[2])..=cell(hi[2]) {
                    cells.push(([x, y, z], k as u32));
                }
            }
        }
    }
    cells.sort_unstable();
    let volume = |a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| {
        let [u, v, w] = [b, c, d].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
        u[0] * (v[1] * w[2] - v[2] * w[1]) + u[1] * (v[2] * w[0] - v[0] * w[2]) + u[2] * (v[0] * w[1] - v[1] * w[0])
    };
    // an edge of one goes through the other
    let stabs = |s: [[f64; 3]; 3], t: [[f64; 3]; 3]| {
        let side = s.map(|p| volume(t[0], t[1], t[2], p));
        (0..3).any(|k| {
            let j = (k + 1) % 3;
            side[k] * side[j] < 0.0 && {
                let around = [0, 1, 2].map(|i| volume(s[k], s[j], t[i], t[(i + 1) % 3]));
                around.iter().all(|x| *x > 0.0) || around.iter().all(|x| *x < 0.0)
            }
        })
    };
    let mut hit = Vec::new();
    for l in cells.chunk_by(|a, b| a.0 == b.0) {
        for (n, &(_, a)) in l.iter().enumerate() {
            let (s, p) = (tris[a as usize], boxes[a as usize]);
            for &(_, b) in &l[..n] {
                let (t, q) = (tris[b as usize], boxes[b as usize]);
                if (0..3).all(|k| p[0][k] <= q[1][k] && q[0][k] <= p[1][k]) && !s.iter().any(|i| t.contains(i)) {
                    let (v, w) = (s.map(|i| pos[i as usize].to64()), t.map(|i| pos[i as usize].to64()));
                    if stabs(v, w) || stabs(w, v) {
                        hit.push([s, t]);
                    }
                }
            }
        }
    }
    hit
}

/// Points of two meshes where they cut each other.
pub fn touching(a: &QuadMesh, b: &QuadMesh) -> [Vec<u32>; 2] {
    let ((la, ha), (lb, hb)) = (bounds(&a.pos), bounds(&b.pos));
    let (lo, hi) = (v3(la.x.max(lb.x), la.y.max(lb.y), la.z.max(lb.z)), v3(ha.x.min(hb.x), ha.y.min(hb.y), ha.z.min(hb.z)));
    if lo.x > hi.x || lo.y > hi.y || lo.z > hi.z {
        return [vec![], vec![]];
    }
    let near = |m: &QuadMesh, first: u32| {
        let on = |f: &&[u32; 4]| {
            let (l, h) = bounds(&f.map(|i| m.pos[i as usize]));
            l.x <= hi.x && h.x >= lo.x && l.y <= hi.y && h.y >= lo.y && l.z <= hi.z && h.z >= lo.z
        };
        m.quads.iter().filter(on).map(|f| f.map(|i| i + first)).collect::<Vec<_>>()
    };
    let n = a.pos.len() as u32;
    let mut quads = near(a, 0);
    quads.extend(near(b, n));
    let pos: Vec<V3> = a.pos.iter().chain(&b.pos).copied().collect();
    let mut out = [vec![], vec![]];
    for t in crossings(&pos, &quads).into_iter().filter(|h| (h[0][0] < n) != (h[1][0] < n)).flatten() {
        let side = usize::from(t[0] >= n);
        out[side].extend(t.map(|i| i - n * side as u32));
    }
    out.iter_mut().for_each(|l| {
        l.sort_unstable();
        l.dedup();
    });
    out
}

/// Take a little off two parts where they would cut into each other.
fn part(solids: &mut [Solid]) {
    for i in 0..solids.len() {
        for j in i + 1..solids.len() {
            let mut changed = false;
            for _ in 0..12 {
                let hit = touching(&solids[i].mesh, &solids[j].mesh);
                if hit[0].is_empty() && hit[1].is_empty() {
                    break;
                }
                changed = true;
                for (k, l) in [i, j].into_iter().zip(hit) {
                    let m = &mut solids[k].mesh;
                    let nrm = normals(&m.pos, &m.quads);
                    // the points around them follow half as far
                    let l: HashSet<u32> = l.into_iter().collect();
                    let round: HashSet<u32> = m.quads.iter().filter(|f| f.iter().any(|i| l.contains(i))).flatten().copied().filter(|i| !l.contains(i)).collect();
                    for (l, by) in [(l, 0.08), (round, 0.04)] {
                        l.into_iter().for_each(|i| m.pos[i as usize] = m.pos[i as usize] - nrm[i as usize] * by);
                    }
                }
            }
            for s in [i, j].into_iter().filter(|_| changed) {
                let s = &mut solids[s];
                let (lo, hi) = bounds(&s.mesh.pos);
                (s.litres, s.size) = (litres(&s.mesh), hi - lo);
            }
        }
    }
}

/// Volume of a closed mesh in litres.
pub fn litres(q: &QuadMesh) -> f32 {
    let o = q.pos.first().copied().unwrap_or_default();
    q.quads
        .iter()
        .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
        .map(|t| t.map(|i| (q.pos[i as usize] - o).to64()))
        .map(|[a, b, c]| (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6000.0)
        .sum::<f64>() as f32
}

fn mirrored(q: &QuadMesh) -> QuadMesh {
    let mut quads = q.quads.clone();
    quads.iter_mut().for_each(turn);
    QuadMesh { pos: q.pos.iter().map(|p| p.mirror_x()).collect(), nrm: vec![], quads }
}

// ---------------------------------------------------------------- where the parts are

fn charts<'a>(form: &'a Form<'a>, s: &'a SuitParams) -> Vec<Chart<'a>> {
    let b = form.body;
    let lm = b.lm;
    let u = lm.height / 168.0;
    let p = s.foam();
    let legs = s.leg_pads(b);
    let on = |t: f32| t > 0.05;
    let mut out: Vec<Chart> = Vec::new();
    let full: Ring = Box::new(|_, _| 1.0);
    let never = || -> Ring<'a> { Box::new(|_, _| -1.0) };
    let anywhere = || -> Limit<'a> { Box::new(|_| 1.0) };

    // --- legs: rays from the middle of the leg, and above it from the middle of half the trunk ---
    let ray = move |y: f32, v: f32| {
        let a = TAU * v - PI * 0.5;
        let (cx, cz) = b.leg.center(y.min(lm.crotch));
        let k = smoothstep(lm.crotch - 8.0 * u, lm.crotch + 14.0 * u, y);
        let r = b.ring_at(y.max(lm.crotch + 3.0));
        (v3(lerp(cx, r.a * 0.50, k), y, lerp(cz, r.zc, k)), v3(a.sin(), 0.0, a.cos()))
    };
    // in front the thigh goes on under the knee, and behind it ends in the bend of the knee
    let knee = move |v: f32| lm.knee - 5.5 * u - 4.5 * u * (TAU * v - PI * 0.5).cos();
    let down = v3(0.0, -1.0, 0.0);
    let (hips, seat) = (on(p.hips), on(p.seat));
    if hips || seat || legs.thigh.is_some() {
        let name = match (legs.thigh.is_some(), hips, seat) {
            (true, ..) => "Thigh",
            (_, true, true) => "Hip and seat",
            (_, true, _) => "Hip",
            _ => "Seat",
        };
        let top = lm.crotch + 33.0 * u;
        let low = if legs.thigh.is_none() { lm.crotch - 26.0 * u } else { lerp(lm.ankle, lm.knee, 0.5).max(s.leg_end(b) + 0.3) };
        let joined = legs.calf.is_some();
        // (sewn to feet paws with a calf it goes on into that)
        let closed_low = joined || s.boots.is_some_and(|q| q.calf.is_some());
        let low = move |v: f32| if joined { knee(v) + 0.25 } else { low };
        let closed = legs.thigh.is_some();
        out.push(Chart {
            name: name.into(),
            zone: Zone::Thigh,
            ray: Box::new(move |k, v| ray(lerp(low(v), top, k), v)),
            size: (top - low(0.75), b.m.thigh + 14.0),
            kind: Kind::Sleeve,
            skin: LEG | TRUNK,
            form: LEG | TRUNK,
            limit: anywhere(),
            ring: Box::new(move |k, v| {
                let y = lerp(low(v), top, k);
                let below = if closed_low { 1.0 } else { (y - lm.knee - 1.0 * u) * 0.12 };
                if closed { below.min((lm.crotch - 3.0 * u - y) * 0.12) } else { -1.0 }
            }),
            down,
        });
    }
    if legs.calf.is_some() {
        let low = s.leg_end(b) + 0.3;
        out.push(Chart {
            name: "Calf".into(),
            zone: Zone::Calf,
            ray: Box::new(move |k, v| ray(lerp(low, knee(v) - 0.25, k), v)),
            size: (lm.knee - low, b.m.calf + 12.0),
            kind: Kind::Sleeve,
            skin: LEG,
            form: LEG,
            limit: anywhere(),
            ring: full,
            down,
        });
    }

    // --- arms ---
    let f = b.arm_frame;
    let al = b.arm_len;
    let arm = move |d: f32, v: f32| {
        let a = TAU * v;
        let (_, cv) = b.arm.center(d);
        (f.joint + f.dir * d + f.front * cv, f.top * -a.cos() + f.front * a.sin())
    };
    let elbow = 0.53 * al;
    let clear: fn(&'a Form<'a>) -> Limit<'a> = |form| Box::new(move |p| form.dist(p, TRUNK) - 0.2);
    let end = al - s.sleeve_short - 0.3;
    for (is, name, zone, from, to) in [(on(p.arms), "Upper arm", Zone::UpperArm, 0.02 * al, elbow - 0.2), (on(p.forearms), "Forearm", Zone::Forearm, elbow + 0.2, end)] {
        if is && to > from + 6.0 {
            out.push(Chart {
                name: name.into(),
                zone,
                ray: Box::new(move |k, v| arm(lerp(from, to, k), v)),
                size: (to - from, b.m.upper_arm + 8.0),
                kind: Kind::Sleeve,
                skin: ARM,
                form: ARM,
                limit: clear(form),
                ring: Box::new(move |k, _| (lerp(from, to, k) - 0.26 * al) * 0.12),
                down: f.dir,
            });
        }
    }

    // --- trunk: rays from its middle, which fan out upwards under the shoulders ---
    let fan = lm.shoulder - 9.0 * u;
    let trunk = move |y: f32, a: f32, front: f32, low: f32| {
        let at = y.clamp(low, fan);
        let up = ((y - at) / (14.0 * u)).clamp(-0.9, 1.2);
        let o = v3(0.0, at, b.ring_at(at).zc);
        (o, v3(a.sin() * up.cos(), up.sin(), front * a.cos() * up.cos()))
    };
    // below the neckline and clear of the arms
    let neck = b.ring_at(lm.neck);
    let limit = move || -> Limit<'a> {
        Box::new(move |p| {
            let side = smoothstep(5.0 * u, -5.0 * u, p.z - neck.zc);
            let line = lerp(lm.neck - 0.028 * lm.height, lm.neck + 0.004 * lm.height, side) - 1.5;
            (line - p.y).min(form.dist(p, ARM) - 0.2)
        })
    };
    let by = lerp(lm.hip, lm.waist, 0.62);
    for (is, name, zone, low, top, front) in [
        (on(p.belly), "Belly", Zone::Belly, (by - 25.0 * u).max(lm.crotch + 0.5), by + 25.0 * u, 1.0),
        (on(p.chest), "Chest", Zone::Chest, lm.bust - 17.0 * u, lm.bust + 24.0 * u, 1.0),
        (on(p.back), "Upper back", Zone::Back, lerp(lm.bust, lm.shoulder, 0.45) - 21.0 * u, lerp(lm.bust, lm.shoulder, 0.45) + 21.0 * u, -1.0),
    ] {
        if is {
            let wide = 0.62;
            // from the middle of the chest downwards too: a breast hangs over what is below it
            let level = if zone == Zone::Chest { lm.bust - 1.0 * u } else { 0.0 };
            out.push(Chart {
                name: name.into(),
                zone,
                ray: Box::new(move |k, v| trunk(lerp(low, top, k), PI * wide * v, front, level)),
                size: (top - low, b.ring_at(by).a * PI * wide * 1.3),
                kind: Kind::Centred,
                skin: if zone == Zone::Belly { TRUNK | LEG } else { TRUNK },
                form: if zone == Zone::Belly { TRUNK | LEG } else { TRUNK },
                limit: limit(),
                ring: never(),
                down,
            });
        }
    }
    if on(p.shoulders) {
        let n = (f.top + v3(0.4, 0.0, 0.0)).norm();
        let fore = v3(0.0, 0.0, 1.0);
        let side = fore.cross(n).norm();
        let fore = n.cross(side) * -1.0;
        // from inside the joint in all directions, as the shoulder is round
        let c = v3(b.shoulder_half - 1.0, lm.shoulder - 1.0, f.joint.z) - n * (7.0 * u);
        out.push(Chart {
            name: "Shoulder".into(),
            zone: Zone::Shoulder,
            ray: Box::new(move |k, v| (c, (n + side * ((k * 2.0 - 1.0) * 1.12).tan() + fore * ((v * 2.0 - 1.0) * 1.12).tan()).norm())),
            size: (26.0 * u, 26.0 * u),
            kind: Kind::Patch,
            skin: TRUNK | ARM,
            form: TRUNK | ARM,
            limit: Box::new(move |p| {
                let side = smoothstep(5.0 * u, -5.0 * u, p.z - neck.zc);
                lerp(lm.neck - 0.028 * lm.height, lm.neck + 0.004 * lm.height, side) - 1.0 - p.y
            }),
            ring: never(),
            down: v3(1.0, 0.0, 0.0),
        });
    }
    // a chest that is only one cushion has nothing to part it in the middle
    debug_assert!(s.chest != Chest::Rounded || out.iter().all(|c| c.zone != Zone::Chest || c.kind == Kind::Centred));
    out
}

/// All rays of a chart, about `step` cm apart.
fn sites(c: &Chart, form: &Form, step: f32, l: Least) -> (Vec<Site>, usize, usize, bool) {
    let slit = c.kind == Kind::Sleeve && l.slit;
    let wrap = c.kind == Kind::Sleeve && !slit;
    let rows = ((c.size.0 / step).round() as usize).max(8) + 1;
    // sleeves have a column on the inside, the front, the outside and the back
    let cols = if c.kind == Kind::Sleeve { ((c.size.1 / step / 4.0).round() as usize).max(4) * 4 } else { ((c.size.1 / step).round() as usize).max(8) } + usize::from(!wrap);
    let v = |k: usize| {
        let v = k as f32 / if wrap { cols } else { cols - 1 } as f32;
        // a slit is as wide as the gap between two parts
        if slit { lerp(0.15 / c.size.1, 1.0 - 0.15 / c.size.1, v) } else { v }
    };
    (par_map(rows * cols, 24, |i| c.at(form, (i / cols) as f32 / (rows - 1) as f32, v(i % cols), l)), rows, cols, wrap)
}

// ---------------------------------------------------------------- solids

fn solids(charts: &[Chart], form: &Form, s: &SuitParams, fine: bool) -> Vec<Solid> {
    let step = if fine { 0.9 } else { 2.0 };
    let f = s.filling;
    let least = Least { gap: f.gap.clamp(0.0, 2.0), wall: f.least_wall(), ring: true, slit: f.slit };
    let mut out = Vec::new();
    for c in charts {
        let (net, rows, cols, wrap) = sites(c, form, step, least);
        let Some(mut skin) = cut_out(c, &net, rows, cols, wrap, 0.0) else { continue };
        if fine {
            skin.mend();
        }
        let mesh = skin.solid();
        let (lo, hi) = bounds(&mesh.pos);
        let thick = skin.out.iter().map(|&p| form.body.parts(p, c.skin) - least.gap).fold(0.0, f32::max);
        let one = Solid { name: c.name.clone(), tail: false, paw: false, faces: skin.faces.len(), litres: litres(&mesh), thick, size: hi - lo, stand: None, mesh };
        if skin.whole {
            out.push(one);
        } else {
            let right = Solid { name: format!("{} R", c.name), mesh: mirrored(&one.mesh), ..one };
            out.push(Solid { name: format!("{} L", c.name), ..one });
            out.push(right);
        }
    }
    out
}

/// Thickness of a printed liner (cm): three lines of a usual nozzle.
const SHELL: f32 = 0.12;

/// The inside of the padding as thin shells, on the side of the body.
fn shells(charts: &[Chart], form: &Form, s: &SuitParams) -> Vec<Solid> {
    let f = s.filling;
    let least = Least { gap: f.gap.clamp(0.0, 2.0), wall: f.least_wall(), ring: true, slit: f.slit };
    let of = |c: &Chart| {
        let (net, rows, cols, wrap) = sites(c, form, 0.9, least);
        let mut skin = cut_out(c, &net, rows, cols, wrap, 0.0)?;
        // the same surface as the inside of the printed part
        skin.mend();
        let way = normals(&skin.inn, &skin.faces);
        skin.out = skin.inn.clone();
        skin.inn.iter_mut().zip(&way).for_each(|(p, n)| *p += *n * -SHELL);
        if !skin.whole {
            skin.inn.iter_mut().for_each(|p| p.x = p.x.max(APART * 0.6));
        }
        skin.mend();
        let mesh = skin.solid();
        let (lo, hi) = bounds(&mesh.pos);
        let one = Solid { name: format!("{} liner", c.name), tail: false, paw: false, faces: skin.faces.len(), litres: litres(&mesh), thick: SHELL, size: hi - lo, stand: None, mesh };
        Some(if skin.whole {
            vec![one]
        } else {
            let right = Solid { name: format!("{} R", one.name), mesh: mirrored(&one.mesh), ..one };
            vec![Solid { name: format!("{} L", one.name), ..one }, right]
        })
    };
    let mut out: Vec<Solid> = par_map(charts.len(), 1, |i| of(&charts[i])).into_iter().flatten().flatten().collect();
    part(&mut out);
    out
}

// ---------------------------------------------------------------- flat pieces

/// Ways to divide a part, from few pieces to many. Shares of the net where it is cut, along and
/// around.
fn ways(s: &Skin, mid: (f32, f32)) -> Vec<(Vec<f32>, Vec<f32>)> {
    if s.round {
        // seams in front and behind first, so the pieces have the shape of the leg from the side
        vec![(vec![], vec![0.25, 0.75]), (vec![], vec![0.25, 0.5, 0.75, 1.0]), (vec![mid.0], vec![0.25, 0.5, 0.75, 1.0])]
    } else if s.whole {
        vec![(vec![], vec![]), (vec![], vec![0.0]), (vec![mid.0], vec![0.0]), (vec![mid.0], vec![-mid.1, 0.0, mid.1]), (vec![mid.0 - 0.17, mid.0 + 0.17], vec![-mid.1, 0.0, mid.1])]
    } else {
        vec![(vec![], vec![]), (vec![], vec![mid.1]), (vec![mid.0], vec![mid.1]), (vec![mid.0], vec![mid.1 - 0.15, mid.1 + 0.15])]
    }
}

/// Number of the piece each face is in. Pieces hang together, and scraps go to a neighbour.
fn divide(s: &Skin, way: &(Vec<f32>, Vec<f32>)) -> Vec<u8> {
    let bin = |cuts: &[f32], x: f32| cuts.iter().filter(|&&c| x > c).count();
    let around = |x: f32| if s.round { bin(&way.1, x) % way.1.len().max(1) } else { bin(&way.1, x) };
    let raw: Vec<usize> = s.at.iter().map(|&(r, c)| bin(&way.0, r) * 16 + around(c)).collect();
    let beside = beside_of(&s.faces);
    let mut out = vec![u8::MAX; raw.len()];
    let mut count: Vec<usize> = Vec::new();
    for k in 0..raw.len() {
        if out[k] != u8::MAX {
            continue;
        }
        let mut list = vec![k];
        out[k] = count.len().min(200) as u8;
        let mut i = 0;
        while i < list.len() {
            for &j in &beside[list[i]] {
                if out[j] == u8::MAX && raw[j] == raw[k] {
                    out[j] = out[k];
                    list.push(j);
                }
            }
            i += 1;
        }
        count.push(list.len());
    }
    let few = (s.faces.len() / 40).max(12);
    for l in 0..count.len() {
        if count[l] < few {
            let next = (0..out.len()).filter(|&k| out[k] as usize == l).flat_map(|k| beside[k].iter().map(|&j| out[j])).filter(|&j| j as usize != l).max_by_key(|&j| count[j as usize]);
            if let Some(n) = next {
                out.iter_mut().filter(|o| **o as usize == l).for_each(|o| *o = n);
                count[n as usize] += count[l];
                count[l] = 0;
            }
        }
    }
    cut::number(&mut out);
    out
}

/// Some of the filling as flat pieces.
struct Pieces {
    /// of the left half, or of a part that lies across the middle
    half: Garment,
    /// left and right are the same, mirrored
    pair: bool,
    joins: Vec<[V3; 2]>,
}

fn pieces(c: &Chart, form: &Form, s: &SuitParams) -> Vec<Pieces> {
    let f = s.filling;
    let sheet = f.sheet.clamp(0.3, 10.0);
    // where the part is thinner than the sheet, the foam is shaved on the inside
    let least = Least { gap: f.gap.clamp(0.0, 2.0), wall: f.least_wall(), ring: true, slit: f.slit };
    let (net, rows, cols, wrap) = sites(c, form, 2.0, least);
    let mut out = Vec::new();
    for layer in 0..if f.layers { 12 } else { 1 } {
        let above = layer as f32 * sheet;
        let Some(skin) = cut_out(c, &net, rows, cols, wrap, above) else { break };
        if layer > 0 && skin.area() < 80.0 {
            break;
        }
        // the middle of the sheet, seen from the outside of the filling
        let p: Vec<V3> = skin
            .out
            .iter()
            .zip(&skin.inn)
            .map(|(&o, &i)| {
                let deep = (o - i).len();
                o.lerp(i, ((above + (deep - above).clamp(0.0, sheet) * 0.5) / deep.max(0.01)).min(1.0))
            })
            .collect();
        let panel = Panel { name: String::new(), rows: 0, cols: 0, flow: vec![c.down; p.len()], faces: skin.faces.clone(), fabric: 0, p };
        // through the fullest place
        let full = (0..skin.faces.len())
            .map(|k| (skin.faces[k].iter().map(|&i| (skin.out[i as usize] - skin.inn[i as usize]).len()).sum::<f32>(), skin.at[k]))
            .filter(|q| q.1.1 > 0.0)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map_or((0.5, 0.5), |q| (q.1.0.clamp(0.25, 0.75), q.1.1.clamp(0.2, 0.8)));
        let cut = cut::best(&panel, ways(&skin, full).iter().map(|w| divide(&skin, w)));
        let names = piece_names(c, &skin, &cut.labels, layer);
        let outside: Vec<V3> = skin.out.iter().zip(&skin.inn).map(|(&o, &i)| o + (o - i).norm() * 0.15).collect();
        let joins = if layer == 0 { joins(&skin.faces, &cut, &outside) } else { vec![] };
        out.push(Pieces { half: cut::assemble(panel, &cut, &names, &c.name, vec![]), pair: !skin.whole, joins });
    }
    out
}

/// The inside of a part as pieces of lining.
fn lining(c: &Chart, form: &Form, s: &SuitParams) -> Option<Pieces> {
    let f = s.filling;
    let least = Least { gap: f.gap.clamp(0.0, 2.0), wall: f.least_wall(), ring: true, slit: f.slit };
    let (net, rows, cols, wrap) = sites(c, form, 2.0, least);
    let skin = cut_out(c, &net, rows, cols, wrap, 0.0)?;
    let panel = Panel { name: String::new(), rows: 0, cols: 0, flow: vec![c.down; skin.inn.len()], faces: skin.faces.clone(), fabric: 0, p: skin.inn.clone() };
    let cut = cut::best(&panel, ways(&skin, (0.5, 0.5)).iter().map(|w| divide(&skin, w)));
    let names: Vec<String> = piece_names(c, &skin, &cut.labels, 0).iter().map(|n| n.replacen(&c.name, &format!("{} liner", c.name), 1)).collect();
    Some(Pieces { half: cut::assemble(panel, &cut, &names, &c.name, vec![]), pair: !skin.whole, joins: vec![] })
}

/// The room a tail's lining, seams and the backing of the fur take (cm).
const LINING: f32 = 0.3;

/// The tail in flat pieces, whatever its colours are.
fn tail_pieces(core: &Core, f: &Filling) -> Vec<Pieces> {
    let sheet = f.sheet.clamp(0.3, 10.0);
    let mut out = Vec::new();
    for layer in 0..if f.layers { 12 } else { 1 } {
        let mut panel = core.half(LINING + (layer as f32 + 0.5) * sheet);
        panel.name.clear();
        let mut at = core.at();
        if layer > 0 {
            // only where there is still room inside
            let Some(on) = core.thicker(LINING + (layer as f32 + 0.6) * sheet) else { break };
            panel.faces = panel.faces[on.clone()].to_vec();
            at = at[on].to_vec();
        }
        let mut to = vec![usize::MAX; panel.p.len()];
        let mut used: Vec<usize> = panel.faces.iter().flatten().map(|&i| i as usize).collect();
        used.sort_unstable();
        used.dedup();
        used.iter().enumerate().for_each(|(k, &i)| to[i] = k);
        panel.p = used.iter().map(|&i| panel.p[i]).collect();
        panel.flow = used.iter().map(|&i| panel.flow[i]).collect();
        panel.faces.iter_mut().flatten().for_each(|i| *i = to[*i as usize] as u32);
        let [top, bottom, hind] = core.edges();
        let mut edges: Vec<OpenEdge> = [("Tail top", top), ("Tail bottom", bottom), ("Tail fin edge", hind), (BASE, (0..core.across()).collect())]
            .into_iter()
            .map(|(name, ids)| OpenEdge { name: name.into(), parts: vec![EdgeRef { panel: 0, idx: ids.into_iter().map(|i| to[i]).filter(|&i| i != usize::MAX).collect() }] })
            .collect();
        edges.retain(|e| e.parts[0].idx.len() > 1 && (layer == 0 || e.name != BASE));
        // a fin is always a piece of its own
        let way = |f: &dyn Fn(f32, f32) -> u8| at.iter().map(|&(r, c, fin)| if fin { 9 } else { f(r, c) }).collect::<Vec<u8>>();
        let half = |x: f32| u8::from(x > 0.5);
        let ways = [way(&|_, _| 0), way(&|_, c| half(c)), way(&|r, _| half(r)), way(&|r, c| half(r) * 2 + half(c)), way(&|r, c| (r * 3.0).min(2.0) as u8 * 2 + half(c))];
        let cut = cut::best(&panel, ways);
        let names = tail_names(&at, &cut.labels, layer);
        let joins = if layer == 0 {
            let near = core.half(LINING - 0.15);
            let mut l = joins(&panel.faces, &cut, &used.iter().map(|&i| near.p[i]).collect::<Vec<_>>());
            for e in core.edges() {
                l.extend(e.windows(2).map(|w| [near.p[w[0]], near.p[w[1]]]));
            }
            l
        } else {
            vec![]
        };
        out.push(Pieces { half: cut::assemble(panel, &cut, &names, "Tail", edges), pair: true, joins });
    }
    out
}

/// The open edge of a tail that a round piece closes.
const BASE: &str = "Tail base";

fn tail_names(at: &[(f32, f32, bool)], labels: &[u8], layer: usize) -> Vec<String> {
    let n = labels.iter().copied().max().map_or(0, |l| l as usize + 1);
    let mean: Vec<(f32, f32, bool)> = (0..n)
        .map(|l| {
            let on: Vec<_> = at.iter().zip(labels).filter(|q| *q.1 == l as u8).map(|q| q.0).collect();
            let k = 1.0 / on.len().max(1) as f32;
            (on.iter().map(|q| q.0).sum::<f32>() * k, on.iter().map(|q| q.1).sum::<f32>() * k, on.iter().any(|q| q.2))
        })
        .collect();
    let mut rows: Vec<f32> = Vec::new();
    for m in mean.iter().filter(|m| !m.2) {
        if rows.iter().all(|r| (r - m.0).abs() > 0.1) {
            rows.push(m.0);
        }
    }
    rows.sort_by(f32::total_cmp);
    let sides = mean.iter().any(|m| !m.2 && (m.1 - 0.5).abs() > 0.1);
    mean.iter()
        .map(|m| {
            let mut t = vec!["Tail".to_string()];
            if layer > 0 {
                t.push(format!("layer {}", layer + 1));
            }
            if m.2 {
                t.push("fin".into());
            } else {
                if rows.len() > 1 {
                    t.push(format!("part {}", rows.iter().position(|r| (r - m.0).abs() <= 0.1).unwrap_or(0) + 1));
                }
                if sides {
                    t.push(if m.1 < 0.5 { "upper" } else { "lower" }.into());
                }
            }
            t.join(" ")
        })
        .collect()
}

/// The edges between two pieces and the darts, as lines through points outside the filling.
fn joins(faces: &[[u32; 4]], cut: &Cut, outside: &[V3]) -> Vec<[V3; 2]> {
    let mut owner: HashMap<(u32, u32), u8> = HashMap::new();
    let mut out = Vec::new();
    for (f, &l) in faces.iter().zip(&cut.labels) {
        let c = corners(f);
        for k in 0..c.len() {
            let (a, b) = (c[k], c[(k + 1) % c.len()]);
            if owner.insert((a.min(b), a.max(b)), l).is_some_and(|o| o != l) {
                out.push([outside[a as usize], outside[b as usize]]);
            }
        }
    }
    out.extend(cut.darts.iter().flat_map(|d| d.1.windows(2)).map(|w| [outside[w[0]], outside[w[1]]]));
    out
}

/// The seams of finished pieces, just outside of them.
fn seam_lines(g: &Garment) -> Vec<[V3; 2]> {
    let w = g.weld();
    let nrm = normals(&w.pos, &w.faces);
    let at = |s: &Seam, i: usize| {
        let k = w.map[s.a.panel][s.a.idx[i]] as usize;
        w.pos[k] + nrm[k] * 0.9
    };
    g.seams.iter().flat_map(|s| (1..s.a.idx.len()).map(move |i| [at(s, i - 1), at(s, i)])).collect()
}

/// Names from where the pieces lie: "Thigh outside front", "Belly upper left".
fn piece_names(c: &Chart, s: &Skin, labels: &[u8], layer: usize) -> Vec<String> {
    let n = labels.iter().copied().max().map_or(0, |l| l as usize + 1);
    let mut sum = vec![(0.0f32, 0.0f32, 0.0f32, 0.0f32); n];
    for (k, &l) in labels.iter().enumerate() {
        let a = TAU * s.at[k].1;
        let q = &mut sum[l as usize];
        *q = (q.0 + 1.0, q.1 + s.at[k].0, q.2 + if s.round { a.cos() } else { s.at[k].1 }, q.3 + a.sin());
    }
    let mean: Vec<_> = sum.iter().map(|q| (q.1 / q.0, q.2 / q.0, q.3 / q.0)).collect();
    let spread = |f: fn(&(f32, f32, f32)) -> f32| mean.iter().map(f).fold(f32::MIN, f32::max) - mean.iter().map(f).fold(f32::MAX, f32::min);
    let rows = mean.iter().map(|m| m.0).sum::<f32>() / n as f32;
    let cols = mean.iter().map(|m| m.1).sum::<f32>() / n as f32;
    let arm = matches!(c.zone, Zone::UpperArm | Zone::Forearm);
    let mut used: HashMap<String, usize> = HashMap::new();
    mean.iter()
        .map(|m| {
            let mut t = vec![c.name.clone()];
            if layer > 0 {
                t.push(format!("layer {}", layer + 1));
            }
            if n > 1 {
                if spread(|m| m.0) > 0.25 {
                    t.push(if (m.0 > rows) != arm { "upper" } else { "lower" }.into());
                }
                if s.round {
                    // v = 0 is the inside of a leg and the underside of an arm
                    if spread(|m| m.1) > 0.5 {
                        t.push(match (m.1 > 0.0, arm) { (true, false) => "inside", (false, false) => "outside", (true, true) => "under", (false, true) => "top" }.into());
                    }
                    if spread(|m| m.2) > 0.5 {
                        t.push(if m.2 > 0.0 { "front" } else { "back" }.into());
                    }
                } else if s.whole {
                    if spread(|m| m.1) > 0.1 {
                        t.push(if m.1.abs() < 0.03 { "middle" } else if m.1 > 0.0 { "left" } else { "right" }.into());
                    }
                } else if spread(|m| m.1) > 0.1 {
                    // the outside of a limb has v = 0.5 in its middle, the front less, the back more
                    t.push(if m.1 > cols { "back" } else { "front" }.into());
                }
            }
            let name = t.join(" ");
            let k = used.entry(name.clone()).or_default();
            *k += 1;
            if *k > 1 { format!("{name} {k}") } else { name }
        })
        .collect()
}

/// The tail as one closed part.
fn tail_solid(core: &Core, draft: bool) -> Solid {
    let left = core.half(LINING);
    let n = core.across();
    let disc = core.base(&left.p[..n]);
    let faces = left.faces.len() * 2;
    let right = left.mirrored("");
    let mut g = Garment { name: String::new(), panels: vec![left, right, disc], seams: vec![], edges: vec![], fabrics: vec![], marks: vec![] };
    let whole: Vec<usize> = (0..n).collect();
    let mut sew = |a: usize, ia: Vec<usize>, b: usize, ib: Vec<usize>| g.seams.push(Seam { name: String::new(), a: EdgeRef { panel: a, idx: ia }, b: EdgeRef { panel: b, idx: ib } });
    for e in core.edges() {
        sew(0, e.clone(), 1, e);
    }
    sew(2, whole.clone(), 0, whole.clone());
    sew(2, tail::disc_right(n), 1, whole);
    let w = g.weld();
    let mut mesh = QuadMesh { pos: w.pos, nrm: vec![], quads: w.faces };
    // smooth the places where a tight bend folds into itself
    let mut next: Vec<Vec<u32>> = vec![Vec::new(); mesh.pos.len()];
    for f in &mesh.quads {
        let c = corners(f);
        for k in 0..c.len() {
            next[c[k] as usize].push(c[(k + 1) % c.len()]);
        }
    }
    for _ in 0..if draft { 0 } else { 30 } {
        let mut bad: Vec<u32> = crossings(&mesh.pos, &mesh.quads).into_iter().flatten().flatten().collect();
        if bad.is_empty() {
            break;
        }
        bad.extend(bad.clone().iter().flat_map(|&i| &next[i as usize]));
        bad.sort_unstable();
        bad.dedup();
        let was = mesh.pos.clone();
        for i in bad.into_iter().map(|i| i as usize) {
            let mid = next[i].iter().fold(V3::default(), |s, &j| s + was[j as usize]) * (1.0 / next[i].len().max(1) as f32);
            mesh.pos[i] = was[i].lerp(mid, 0.5);
        }
    }
    let (lo, hi) = bounds(&mesh.pos);
    Solid { name: "Tail".into(), tail: true, paw: false, faces, litres: litres(&mesh), thick: 2.0 * core.thick(), size: hi - lo, stand: None, mesh }
}

fn bounds(p: &[V3]) -> (V3, V3) {
    p.iter().fold((v3(1e9, 1e9, 1e9), v3(-1e9, -1e9, -1e9)), |(a, b), p| (v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)), v3(b.x.max(p.x), b.y.max(p.y), b.z.max(p.z))))
}

/// The filling of a suit, of a tail and of feet paws. A draft has the solids only, and those in a
/// coarser net.
pub fn build_padding(form: &Form, s: &SuitParams, core: Option<&Core>, feet: Option<&Shod>, draft: bool) -> Padding {
    let charts = if form.is_bare() { vec![] } else { charts(form, s) };
    let mut out = Padding { solids: solids(&charts, form, s, !draft), ..Default::default() };
    out.solids.extend(core.map(|c| tail_solid(c, draft)));
    if !draft {
        part(&mut out.solids);
    }
    out.solids.extend(feet.iter().flat_map(|f| paws::fill_solids(form, f, draft)));
    if draft {
        return out;
    }
    if s.filling.liner {
        let all: Vec<Pieces> = par_map(charts.len(), 1, |i| lining(&charts[i], form, s)).into_iter().flatten().collect();
        out.liner = collect(all, None, "Liner", Fabric { name: "Liner".into(), color: LINER, pile: 0.0, sheet: 0.0 }, 0.0, Lay::CLOTH);
    }
    if s.filling.make == Make::Print {
        if s.filling.liner {
            out.shells = shells(&charts, form, s);
        }
        return out;
    }
    let mut all: Vec<Pieces> = par_map(charts.len(), 1, |i| pieces(&charts[i], form, s)).into_iter().flatten().collect();
    all.extend(core.iter().flat_map(|c| tail_pieces(c, &s.filling)));
    all.extend(feet.and_then(|f| paws::fill_pieces(form, f, s.filling.sheet.clamp(0.3, 10.0))).map(|half| Pieces { joins: seam_lines(&half), half, pair: true }));
    out.foam = collect(all, core, "Filling", Fabric { name: "Foam sheet".into(), color: FOAM, pile: 0.0, sheet: 0.0 }, s.filling.sheet, Lay::FOAM);
    out
}

/// All pieces of one material as one garment, left and right, unfolded and laid out.
fn collect(all: Vec<Pieces>, core: Option<&Core>, name: &str, fabric: Fabric, sheet: f32, lay: Lay) -> Cuts {
    let mut out = Cuts::default();
    if all.is_empty() {
        return out;
    }
    let mut g = Garment { name: name.into(), panels: vec![], seams: vec![], edges: vec![], fabrics: vec![fabric], marks: vec![] };
    for q in &all {
        let first = g.panels.len();
        let n = q.half.panels.len();
        let at = |e: &EdgeRef, side: usize| EdgeRef { panel: e.panel + first + side * n, idx: e.idx.clone() };
        for (side, sd) in if q.pair { vec![" L", " R"] } else { vec![""] }.into_iter().enumerate() {
            for p in &q.half.panels {
                let name = format!("{}{sd}", p.name);
                g.panels.push(if side == 1 { p.mirrored(name) } else { Panel { name, ..p.clone() } });
            }
            g.marks.extend(q.half.marks.iter().map(|m| Mark { name: format!("{}{sd}", m.name), panel: m.panel + first + side * n, ..m.clone() }));
            g.seams.extend(q.half.seams.iter().map(|s| Seam { name: format!("{}{sd}", s.name), a: at(&s.a, side), b: at(&s.b, side) }));
            out.joins.extend(q.joins.iter().map(|l| if side == 1 { l.map(|p| p.mirror_x()) } else { *l }));
        }
        // a tail's halves meet along its edges, and a round piece closes its base
        for e in &q.half.edges {
            if e.name != BASE {
                g.seams.extend(e.parts.iter().map(|p| Seam { name: e.name.clone(), a: at(p, 0), b: at(p, 1) }));
                continue;
            }
            let half = &q.half.panels;
            let rim: Vec<V3> = e.parts.iter().enumerate().flat_map(|(k, p)| p.idx.iter().skip(usize::from(k > 0)).map(|&i| half[p.panel].p[i])).collect();
            let Some(disc) = core.map(|c| c.base(&rim)) else { continue };
            let right = tail::disc_right(rim.len());
            let mut from = 0;
            for p in &e.parts {
                let on = from..from + p.idx.len();
                from = on.end - 1;
                let panel = g.panels.len();
                g.seams.push(Seam { name: format!("{BASE} L"), a: EdgeRef { panel, idx: on.clone().collect() }, b: at(p, 0) });
                g.seams.push(Seam { name: format!("{BASE} R"), a: EdgeRef { panel, idx: right[on].to_vec() }, b: at(p, 1) });
            }
            g.panels.push(Panel { name: BASE.into(), ..disc });
        }
    }
    out.flats = vec![flat::unfold_all(&g.panels)];
    out.assembly = Assembly::new(&g, &out.flats[0], sheet);
    out.garments = vec![g];
    out.yardage = lay_all(&out.garments, &out.flats, Some(lay));
    out
}
