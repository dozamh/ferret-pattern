//! Seams and markings: curves lying on the model's surface, not bound to its edges.
//!
//! The uncut model is kept (`base`). A curve is a short list of points on it; between them it
//! runs along the surface, smooth through soft points and turning at corner points. The model
//! shown and unfolded is the base cut exactly along every curve (`build`), so a seam is a real
//! cut wherever it runs, and a marking is a line that does not cut.

use crate::cut;
use crate::mesh::{self, Mesh, V3};
use crate::surface::{Loc, SPath, Surf, SurfPt};
use crate::unfold;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CurveRole {
    /// cuts the model into pieces
    Seam,
    /// a line on a piece, not a cut
    Marking,
}

/// What a seam is for. Every kind cuts the fabric.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tag {
    #[default]
    Plain,
    /// a design line: eyes, patches, colour changes. Can be shown on its own
    Marking,
    /// lets a piece lie flat (a dart, a gusset cut); has its own seam allowance
    Relief,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    /// control points on the base model
    pub pts: Vec<SurfPt>,
    pub closed: bool,
    pub role: CurveRole,
    /// what the whole line is for (Plain when its parts differ)
    pub tag: Tag,
    /// per span its own tag, when they are not all the same (else empty)
    pub parts: Vec<Tag>,
    /// a line and its mirror twin share a group: they are edited and deleted together
    pub group: u32,
    /// markings only: colour the part of the piece the line closes off
    pub color: Option<[u8; 3]>,
    /// how the line passes each point (missing = smooth, automatic)
    pub handles: Vec<Handle>,
}

/// How the line passes a point.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum HMode {
    /// smoothly: its two handles stay in line
    #[default]
    Soft,
    /// it may turn a corner there: each handle moves on its own
    Free,
}

/// Handles of one point: offsets (in, out) from it. Without handles a soft point is shaped
/// automatically and a free point is a sharp corner.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Handle {
    pub mode: HMode,
    pub set: Option<(V3, V3)>,
}

pub const CORNER: Handle = Handle { mode: HMode::Free, set: None };

impl Curve {
    pub fn new(role: CurveRole, group: u32) -> Curve {
        Curve { pts: Vec::new(), closed: false, role, tag: Tag::Plain, parts: Vec::new(), group, color: None, handles: Vec::new() }
    }
    pub fn tag_of(&self, span: usize) -> Tag {
        self.parts.get(span).copied().unwrap_or(self.tag)
    }
    pub fn has_tag(&self, t: Tag) -> bool {
        if self.parts.is_empty() { self.tag == t } else { self.parts.contains(&t) }
    }
    /// One tag for the whole line.
    pub fn set_tag(&mut self, t: Tag) {
        self.tag = t;
        self.parts.clear();
    }
    pub fn set_part(&mut self, span: usize, t: Tag) {
        self.spread();
        if let Some(x) = self.parts.get_mut(span) {
            *x = t;
        }
        self.settle();
    }
    /// A tag for every span, also when they are all the same.
    fn spread(&mut self) {
        let last = self.parts.last().copied().unwrap_or(self.tag);
        self.parts.resize(self.spans(), last);
    }
    /// After the points changed: one tag for each span, or a single one when they agree.
    pub fn settle(&mut self) {
        if self.parts.is_empty() {
            return;
        }
        self.spread();
        let t = self.parts.first().copied().unwrap_or(self.tag);
        if self.parts.iter().all(|x| *x == t) {
            self.set_tag(t);
        } else {
            self.tag = Tag::Plain;
        }
    }
    /// Put a point in at place k: the span it lies on becomes two with the same tag.
    pub fn insert(&mut self, k: usize, pt: SurfPt, h: Handle) {
        self.fit_handles();
        self.pts.insert(k, pt);
        self.handles.insert(k, h);
        if let Some(&t) = self.parts.get(k.saturating_sub(1)) {
            self.parts.insert(k, t);
        }
    }
    /// Take point k out: the two spans there become one.
    pub fn remove(&mut self, k: usize) {
        self.fit_handles();
        self.pts.remove(k);
        self.handles.remove(k);
        if !self.parts.is_empty() {
            self.parts.remove(k.min(self.parts.len() - 1));
        }
        self.settle();
    }
    /// An end was put on the other end: take that end out and close the line.
    pub fn remove_end(&mut self, k: usize) {
        self.fit_handles();
        self.pts.remove(k);
        self.handles.remove(k);
        // the first span now comes last
        if k == 0 && !self.parts.is_empty() {
            self.parts.rotate_left(1);
        }
        self.closed = true;
        self.settle();
    }
    /// Go on with line b, which starts where this one ends; `h` is how the line passes there.
    pub fn append(&mut self, mut b: Curve, h: Handle) {
        self.fit_handles();
        b.fit_handles();
        self.spread();
        b.spread();
        *self.handles.last_mut().unwrap() = h;
        self.pts.extend_from_slice(&b.pts[1..]);
        self.handles.extend_from_slice(&b.handles[1..]);
        self.parts.append(&mut b.parts);
        self.settle();
    }
    /// Make a loop of a line whose two ends are on the same place; `h` is how it passes there.
    pub fn close_ends(&mut self, h: Handle) {
        self.fit_handles();
        self.pts.pop();
        self.handles.pop();
        self.handles[0] = h;
        self.closed = true;
        self.settle();
    }
    /// The parts of this line when it is cut at the points `at` and the spans `gone` are taken
    /// out, in order. Every part keeps its shape. `p` is the line as laid out.
    pub fn split(&self, p: &CurvePath, at: &[usize], gone: &[usize]) -> Vec<Curve> {
        let (n, spans) = (self.pts.len(), self.spans());
        // a loop is walked from a place where it is cut
        let first = if self.closed { at.iter().copied().chain(gone.iter().map(|g| (g + 1) % n)).min().unwrap_or(0) } else { 0 };
        let mut out: Vec<Curve> = Vec::new();
        let mut open = false;
        for i in (0..spans).map(|i| if self.closed { (first + i) % n } else { i }) {
            if gone.contains(&i) {
                open = false;
                continue;
            }
            let j = (i + 1) % n;
            // an end keeps the handles the line had there
            let end = |k: usize| if self.handle(k) == CORNER || (!self.closed && (k == 0 || k + 1 == n)) { self.handle(k) } else { Handle { mode: HMode::Soft, set: Some(p.ends[k]) } };
            if !open || at.contains(&i) {
                let c = Curve { pts: vec![self.pts[i]], closed: false, handles: vec![end(i)], parts: Vec::new(), ..self.clone() };
                out.push(c);
                open = true;
            }
            let c = out.last_mut().unwrap();
            c.pts.push(self.pts[j]);
            c.handles.push(self.handle(j));
            c.parts.push(self.tag_of(i));
            if at.contains(&j) || gone.contains(&j) || (self.closed && j == first) {
                *c.handles.last_mut().unwrap() = end(j);
            }
        }
        out.iter_mut().for_each(|c| c.settle());
        out
    }
    pub fn handle(&self, i: usize) -> Handle {
        self.handles.get(i).copied().unwrap_or_default()
    }
    pub fn fit_handles(&mut self) {
        self.handles.resize(self.pts.len(), Handle::default());
    }
    pub fn spans(&self) -> usize {
        if self.closed {
            self.pts.len()
        } else {
            self.pts.len().saturating_sub(1)
        }
    }
    /// The same line, drawn the other way.
    pub fn reverse(&mut self) {
        self.fit_handles();
        self.pts.reverse();
        self.handles.reverse();
        self.parts.reverse();
        if self.closed && !self.parts.is_empty() {
            self.parts.rotate_left(1);
        }
        for h in self.handles.iter_mut() {
            h.set = h.set.map(|(a, b)| (b, a));
        }
    }
    /// Fewest points this line can have.
    pub fn min_pts(&self) -> usize {
        if self.closed { 3 } else { 2 }
    }
}

/// A curve laid out on the surface.
#[derive(Clone, Debug)]
pub struct CurvePath {
    pub path: SPath,
    /// where each control point sits in `path.locs` (a closed curve ends with its first point again)
    pub at: Vec<usize>,
    /// (in, out) handle of each control point as used, along the surface at the point
    pub ends: Vec<(V3, V3)>,
}

/// Lay a curve out on the surface. None when two of its points are on parts of the model that
/// do not touch each other.
pub fn curve_path(s: &Surf, c: &Curve) -> Option<CurvePath> {
    let n = c.pts.len();
    let locs: Vec<Loc> = c.pts.iter().map(|p| s.loc(p)).collect();
    let spans = c.spans();
    let mut legs = Vec::with_capacity(spans);
    for i in 0..spans {
        let j = (i + 1) % n;
        let g = s.geodesic(locs[i], locs[j])?;
        // two corners on the center of the model: straight along the center, also where the
        // shortest way would pass beside a nose or a brow
        let mid = if c.handle(i) == CORNER && c.handle(j) == CORNER { s.along_middle(&c.pts[i], &c.pts[j]) } else { None };
        legs.push(mid.filter(|m| path_len(s, m) < 3.0 * path_len(s, &g)).unwrap_or(g));
    }
    let lens: Vec<f64> = legs.iter().map(|g| path_len(s, g)).collect();
    let frames: Vec<_> = legs.iter().map(|g| s.end_frames(g)).collect();
    // automatic handles of smooth points: (in, out) along and beside the straight legs
    let mut auto: Vec<Option<([f64; 2], [f64; 2])>> = vec![None; n];
    for (k, a) in auto.iter_mut().enumerate() {
        if c.handle(k) != Handle::default() || (!c.closed && (k == 0 || k + 1 == n)) {
            continue;
        }
        let (i, o) = ((k + spans - 1) % spans, k);
        let (Some(fi), Some(fo)) = (&frames[i], &frames[o]) else { continue };
        let (la, lb) = (lens[i], lens[o]);
        let (ui, uo) = (fi[1].0, fo[0].0);
        let nn = mesh::norm(mesh::add(fi[1].2, fo[0].2));
        let th = mesh::dot(mesh::cross(ui, uo), nn).atan2(mesh::dot(ui, uo));
        // the line leans towards the nearer neighbour; handles as long as on a round arc
        let al = th * la / (la + lb);
        let (h, g) = (la * arc(al.cos()), lb * arc((al - th).cos()));
        *a = Some(([-h * al.cos(), -h * al.sin()], [g * (al - th).cos(), g * (al - th).sin()]));
    }
    let mut ends = vec![([0.0; 3], [0.0; 3]); n];
    let mut out = SPath { locs: vec![locs[0]], tris: Vec::new() };
    let mut at = vec![0];
    for i in 0..spans {
        let j = (i + 1) % n;
        if let Some(f) = &frames[i] {
            let l = lens[i];
            // a handle set by hand, turned into the plane of the straight leg with its length kept
            let own = |v: V3, d: V3, sd: V3| {
                let q = [mesh::dot(v, d), mesh::dot(v, sd)];
                let ql = (q[0] * q[0] + q[1] * q[1]).sqrt();
                let k = if ql > 1e-12 { mesh::len(v) / ql } else { 0.0 };
                [q[0] * k, q[1] * k]
            };
            // a corner at the end of a curve that stops on the center: it arrives square to the
            // center, so it runs straight on into its mirror image
            let square = |k: usize, other: usize, f: &(V3, V3, V3), way: f64| -> Option<[f64; 2]> {
                if c.closed || (k != 0 && k + 1 != n) || c.handle(k) != CORNER || c.handle(other) == CORNER {
                    return None;
                }
                let ax = (0..3).find(|&x| s.on_middle(s.pt(&c.pts[k]), x))?;
                let q = [f.0[ax], f.1[ax]];
                let ql = q[0].hypot(q[1]);
                (ql > 0.3 && q[0].abs() > 0.3 * ql).then(|| q.map(|x| x / ql * q[0].signum() * way * l / 3.0))
            };
            let o = c.handle(i).set.map(|h| own(h.1, f[0].0, f[0].1)).or(auto[i].map(|a| a.1)).or_else(|| square(i, j, &f[0], 1.0));
            let e = c.handle(j).set.map(|h| own(h.0, f[1].0, f[1].1)).or(auto[j].map(|a| a.0)).or_else(|| square(j, i, &f[1], -1.0));
            // corners and loose ends have no handle: the line leaves them towards the other handle
            let (o, e) = match (o, e) {
                (Some(o), Some(e)) => (o, e),
                (None, Some(e)) => ([(l + 1.5 * e[0]) * 2.0 / 3.0, e[1]], e),
                (Some(o), None) => (o, [(1.5 * o[0] - l) * 2.0 / 3.0, o[1]]),
                (None, None) => ([l / 3.0, 0.0], [-l / 3.0, 0.0]),
            };
            let v = |q: [f64; 2], f: &(V3, V3, V3)| mesh::add(mesh::scale(f.0, q[0]), mesh::scale(f.1, q[1]));
            ends[i].1 = v(o, &f[0]);
            ends[j].0 = v(e, &f[1]);
            out.join(s.bezier_span(&legs[i], o, e));
        }
        at.push(out.locs.len() - 1);
    }
    Some(CurvePath { path: out, at, ends })
}

/// Handle length, as a share of the straight distance, that makes a round arc when the line
/// leaves at an angle with this cosine.
fn arc(cos: f64) -> f64 {
    (2.0 / (3.0 * (1.0 + cos))).min(0.55)
}

pub fn path_len(s: &Surf, p: &SPath) -> f64 {
    p.locs.windows(2).map(|w| mesh::len(mesh::sub(s.pos(&w[1]), s.pos(&w[0])))).sum()
}

/// A place on a curve: control span and how far along it (share of its length).
pub type OnCurve = (usize, f64);

impl CurvePath {
    /// Nearest place of the curve to a 3D point: (distance, place, surface point).
    pub fn nearest(&self, s: &Surf, q: V3) -> Option<(f64, OnCurve, SurfPt)> {
        let mut best: Option<(f64, usize, f64)> = None;
        let ps = s.path_pos(&self.path);
        for (i, w) in ps.windows(2).enumerate() {
            let d = mesh::sub(w[1], w[0]);
            let l2 = mesh::dot(d, d);
            let f = if l2 > 0.0 { (mesh::dot(mesh::sub(q, w[0]), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let e = mesh::len(mesh::sub(q, mesh::add(w[0], mesh::scale(d, f))));
            if best.map(|b| e < b.0).unwrap_or(true) {
                best = Some((e, i, f));
            }
        }
        let (d, i, f) = best?;
        Some((d, self.place(&ps, i, f), s.leg_point(&self.path, i, f)))
    }

    /// Place of the point part f along leg i.
    pub fn place(&self, ps: &[V3], i: usize, f: f64) -> OnCurve {
        let sp = (0..self.at.len().saturating_sub(1)).find(|&k| i < self.at[k + 1]).unwrap_or(0);
        let l = |a: usize, b: usize| ps[a..=b].windows(2).map(|w| mesh::len(mesh::sub(w[1], w[0]))).sum::<f64>();
        let all = l(self.at[sp], self.at[sp + 1]);
        let here = l(self.at[sp], i) + mesh::len(mesh::sub(ps[i + 1], ps[i])) * f;
        (sp, if all > 0.0 { here / all } else { 0.0 })
    }

    /// The points of the line on one span, from share a to share b of it.
    pub fn stretch(&self, s: &Surf, sp: usize, a: f64, b: f64) -> Vec<V3> {
        let (Some(&i), Some(&j)) = (self.at.get(sp), self.at.get(sp + 1)) else { return Vec::new() };
        let ps: Vec<V3> = self.path.locs[i..=j].iter().map(|l| s.pos(l)).collect();
        let mut acc = vec![0.0];
        for w in ps.windows(2) {
            acc.push(acc.last().unwrap() + mesh::len(mesh::sub(w[1], w[0])));
        }
        let all = *acc.last().unwrap();
        let (la, lb) = (a * all, b * all);
        let on = |l: f64| -> V3 {
            let k = (1..ps.len()).find(|&k| acc[k] >= l).unwrap_or(ps.len() - 1).max(1);
            let d = acc[k] - acc[k - 1];
            let f = if d > 0.0 { ((l - acc[k - 1]) / d).clamp(0.0, 1.0) } else { 0.0 };
            mesh::add(mesh::scale(ps[k - 1], 1.0 - f), mesh::scale(ps[k], f))
        };
        if ps.len() < 2 {
            return ps;
        }
        let mut out = vec![on(la)];
        out.extend((0..ps.len()).filter(|&k| acc[k] > la && acc[k] < lb).map(|k| ps[k]));
        out.push(on(lb));
        out
    }

    /// Surface point at a place of the curve.
    pub fn point(&self, s: &Surf, (sp, f): OnCurve) -> Option<SurfPt> {
        let (a, b) = (*self.at.get(sp)?, *self.at.get(sp + 1)?);
        if a == b {
            return self.path.locs.get(a).map(|l| s.surf_pt(l));
        }
        let ps = s.path_pos(&self.path);
        let seg = |i: usize| mesh::len(mesh::sub(ps[i + 1], ps[i]));
        let mut left = (a..b).map(seg).sum::<f64>() * f;
        for i in a..b {
            let l = seg(i);
            if left <= l || i + 1 == b {
                return Some(s.leg_point(&self.path, i, if l > 0.0 { (left / l).clamp(0.0, 1.0) } else { 0.0 }));
            }
            left -= l;
        }
        None
    }
}

/// Where line a meets line b, as places on a: crossings, ends of b that lie on a (within
/// `touch`) and, where both run along each other, the two ends of that stretch.
pub fn meetings(s: &Surf, a: &CurvePath, b: &CurvePath, touch: f64) -> Vec<OnCurve> {
    let (pa, pb) = (s.path_pos(&a.path), s.path_pos(&b.path));
    let eps = s.diag * 1e-6;
    let span = |p: &[V3]| {
        (0..3).fold(([0.0; 3], [0.0; 3]), |(mut lo, mut hi), k| {
            lo[k] = p.iter().map(|q| q[k]).fold(f64::MAX, f64::min) - eps;
            hi[k] = p.iter().map(|q| q[k]).fold(f64::MIN, f64::max) + eps;
            (lo, hi)
        })
    };
    let apart = |x: &(V3, V3), y: &(V3, V3)| (0..3).any(|k| x.0[k] > y.1[k] || y.0[k] > x.1[k]);
    let all = span(&pa);
    let legs: Vec<_> = pa.windows(2).map(span).collect();
    let mut acc = vec![0.0];
    for w in pa.windows(2) {
        acc.push(acc.last().unwrap() + mesh::len(mesh::sub(w[1], w[0])));
    }
    let mut hits: Vec<(f64, usize, f64)> = Vec::new();
    for v in pb.windows(2) {
        let bv = span(v);
        if apart(&bv, &all) {
            continue;
        }
        for i in (0..legs.len()).filter(|&i| !apart(&bv, &legs[i])) {
            if let Some(f) = seg_meet(pa[i], pa[i + 1], v[0], v[1], eps) {
                hits.push((acc[i] + (acc[i + 1] - acc[i]) * f, i, f));
            }
        }
    }
    for q in [pb.first(), pb.last()].into_iter().flatten() {
        let near = (0..legs.len()).map(|i| (seg_near(*q, pa[i], pa[i + 1]), i)).min_by(|x, y| x.0 .0.total_cmp(&y.0 .0));
        if let Some(((_, f), i)) = near.filter(|n| n.0 .0 < touch) {
            hits.push((acc[i] + (acc[i + 1] - acc[i]) * f, i, f));
        }
    }
    hits.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out = Vec::new();
    let mut k = 0;
    while k < hits.len() {
        let mut e = k;
        while e + 1 < hits.len() && hits[e + 1].0 - hits[e].0 < 2.0 * touch {
            e += 1;
        }
        out.push(a.place(&pa, hits[k].1, hits[k].2));
        if hits[e].0 - hits[k].0 > 4.0 * touch {
            out.push(a.place(&pa, hits[e].1, hits[e].2));
        }
        k = e + 1;
    }
    out
}

/// Distance from q to segment ab, and where along it.
fn seg_near(q: V3, a: V3, b: V3) -> (f64, f64) {
    let d = mesh::sub(b, a);
    let l2 = mesh::dot(d, d);
    let t = if l2 > 0.0 { (mesh::dot(mesh::sub(q, a), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (mesh::len(mesh::sub(q, mesh::add(a, mesh::scale(d, t)))), t)
}

/// Where along ab it comes within `eps` of cd.
fn seg_meet(a: V3, b: V3, c: V3, d: V3, eps: f64) -> Option<f64> {
    let (u, v, w) = (mesh::sub(b, a), mesh::sub(d, c), mesh::sub(a, c));
    let (uu, uv, vv, uw, vw) = (mesh::dot(u, u), mesh::dot(u, v), mesh::dot(v, v), mesh::dot(u, w), mesh::dot(v, w));
    let den = uu * vv - uv * uv;
    if den > 1e-12 * uu * vv {
        let (f, g) = ((uv * vw - vv * uw) / den, (uu * vw - uv * uw) / den);
        if (0.0..=1.0).contains(&f) && (0.0..=1.0).contains(&g) {
            let gap = mesh::sub(mesh::add(a, mesh::scale(u, f)), mesh::add(c, mesh::scale(v, g)));
            return (mesh::len(gap) < eps).then_some(f);
        }
    }
    // side by side, or meeting at an end of one of them
    if seg_near(a, c, d).0 < eps {
        return Some(0.0);
    }
    if seg_near(b, c, d).0 < eps {
        return Some(1.0);
    }
    [c, d].into_iter().map(|q| seg_near(q, a, b)).find(|n| n.0 < eps).map(|n| n.1)
}

/// Add a point to a curve at a place of it without changing its shape. `p` is the line as laid
/// out. Returns the number of the point.
pub fn insert_exact(s: &Surf, c: &mut Curve, p: &CurvePath, (sp, f): OnCurve) -> Option<usize> {
    let pt = p.point(s, (sp, f))?;
    let n = c.pts.len();
    let j = (sp + 1) % n;
    let (o, e) = (p.ends[sp].1, p.ends[j].0);
    let line = p.stretch(s, sp, 0.0, 1.0);
    // straight: a corner keeps both halves straight
    if c.handle(sp) == CORNER && c.handle(j) == CORNER {
        c.insert(sp + 1, pt, CORNER);
        return Some(sp + 1);
    }
    // the same span in the flat, to find how far along its handles the place is
    let l = path_len(s, &s.geodesic(s.loc(&c.pts[sp]), s.loc(&c.pts[j]))?);
    let ax = |v: V3, d: V3| {
        let x = mesh::dot(v, mesh::norm(d)).clamp(-mesh::len(v), mesh::len(v));
        [x, (mesh::dot(v, v) - x * x).max(0.0).sqrt()]
    };
    let g = s.geodesic(s.loc(&c.pts[sp]), s.loc(&c.pts[j]))?;
    let fr = s.end_frames(&g)?;
    let (mut a, mut b) = (ax(o, fr[0].0), ax(e, fr[1].0));
    a[1] *= mesh::dot(o, fr[0].1).signum();
    b[1] *= mesh::dot(e, fr[1].1).signum();
    let q = [[0.0, 0.0], a, [l + b[0], b[1]], [l, 0.0]];
    let mix = |x: [f64; 2], y: [f64; 2], t: f64| [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t];
    let cast = |t: f64| {
        let (x, y, z) = (mix(q[0], q[1], t), mix(q[1], q[2], t), mix(q[2], q[3], t));
        let (xy, yz) = (mix(x, y, t), mix(y, z, t));
        (xy, mix(xy, yz, t), yz)
    };
    let gap = |x: [f64; 2], y: [f64; 2]| (x[0] - y[0]).hypot(x[1] - y[1]);
    let mut acc = vec![0.0];
    for k in 0..256 {
        acc.push(acc[k] + gap(cast(k as f64 / 256.0).1, cast((k + 1) as f64 / 256.0).1));
    }
    let want = acc[256] * f;
    let k = (0..256).find(|&k| acc[k + 1] >= want).unwrap_or(255);
    let t = (k as f64 + if acc[k + 1] > acc[k] { (want - acc[k]) / (acc[k + 1] - acc[k]) } else { 0.0 }) / 256.0;
    let (x, m, y) = cast(t);
    // which way the line runs there, on the surface
    let mut run = 0.0;
    let all: f64 = line.windows(2).map(|w| mesh::len(mesh::sub(w[1], w[0]))).sum();
    let dir = line.windows(2).find(|w| {
        run += mesh::len(mesh::sub(w[1], w[0]));
        run >= all * f
    }).or(line.windows(2).last()).map(|w| mesh::norm(mesh::sub(w[1], w[0])))?;
    let new = Handle { mode: HMode::Soft, set: Some((mesh::scale(dir, -gap(x, m)), mesh::scale(dir, gap(y, m)))) };
    c.fit_handles();
    // the handles towards the new point get shorter; ends and corners without any keep it so
    let free = |c: &Curve, k: usize| c.handle(k) == CORNER || (!c.closed && (k == 0 || k + 1 == n) && c.handle(k).set.is_none());
    if !free(c, sp) {
        c.handles[sp].set = Some((p.ends[sp].0, mesh::scale(o, t)));
    }
    if !free(c, j) {
        c.handles[j].set = Some((mesh::scale(e, 1.0 - t), p.ends[j].1));
    }
    c.insert(sp + 1, pt, new);
    Some(sp + 1)
}

// ------------------------------------------------------------------ dense line -> curve

/// Turn a dense line on the surface into a curve with few points. `corner` is the turn (degrees)
/// that counts as a corner, looked at over the length `win`; the curve stays within `tol`.
pub fn fit(s: &Surf, pts: &[SurfPt], closed: bool, tol: f64, corner: f64, win: f64, role: CurveRole, group: u32) -> Curve {
    fit_through(s, pts, &[], closed, tol, corner, win, role, group)
}

/// The same, always keeping the points `must` (places in `pts`): where other lines meet this one.
#[allow(clippy::too_many_arguments)]
fn fit_through(s: &Surf, pts: &[SurfPt], must: &[usize], closed: bool, tol: f64, corner: f64, win: f64, role: CurveRole, group: u32) -> Curve {
    let mut c = Curve::new(role, group);
    // points that are not on top of each other
    let mut sp: Vec<SurfPt> = Vec::new();
    let mut p: Vec<V3> = Vec::new();
    let mut pin: Vec<usize> = Vec::new();
    for (i, q) in pts.iter().enumerate() {
        let v = s.pt(q);
        if must.contains(&i) {
            pin.push(p.len());
        }
        if p.last().map(|l| mesh::len(mesh::sub(v, *l)) > s.diag * 1e-6).unwrap_or(true) {
            p.push(v);
            sp.push(*q);
        }
    }
    if closed && p.len() > 3 && mesh::len(mesh::sub(p[0], p[p.len() - 1])) < s.diag * 1e-6 {
        p.pop();
        sp.pop();
    }
    let closed = closed && p.len() >= 3;
    let n = p.len();
    if n < 2 {
        c.pts = sp;
        return c;
    }
    // turn at every point, between the places `win` before and after it
    let step = |i: usize, d: isize| -> Option<usize> {
        let j = i as isize + d;
        if closed { Some(j.rem_euclid(n as isize) as usize) } else { (j >= 0 && j < n as isize).then_some(j as usize) }
    };
    let reach = |i: usize, d: isize| -> Option<V3> {
        let (mut j, mut l) = (i, 0.0);
        for _ in 0..n {
            let Some(k) = step(j, d) else { break };
            l += mesh::len(mesh::sub(p[k], p[j]));
            j = k;
            if l >= win {
                break;
            }
        }
        (j != i).then(|| mesh::norm(mesh::scale(mesh::sub(p[j], p[i]), d as f64)))
    };
    let turn: Vec<f64> = (0..n)
        .map(|i| match (reach(i, -1), reach(i, 1)) {
            (Some(a), Some(b)) => mesh::dot(a, b).clamp(-1.0, 1.0).acos().to_degrees(),
            _ => 0.0,
        })
        .collect();
    let mut is_corner = vec![false; n];
    for i in 0..n {
        if turn[i] < corner {
            continue;
        }
        // only the sharpest place of each bend
        let mut top = true;
        for d in [-1isize, 1] {
            let (mut j, mut l) = (i, 0.0);
            while let Some(k) = step(j, d) {
                l += mesh::len(mesh::sub(p[k], p[j]));
                if l > win || k == i {
                    break;
                }
                if turn[k] > turn[i] || (turn[k] == turn[i] && k < i) {
                    top = false;
                }
                j = k;
            }
        }
        is_corner[i] = top;
    }
    let mut keep: Vec<usize> = (0..n).filter(|&i| is_corner[i] || pin.contains(&i)).collect();
    if closed {
        for i in [0, n / 3, 2 * n / 3] {
            if keep.len() < 3 && !keep.contains(&i) {
                keep.push(i);
            }
        }
    } else {
        keep.extend([0, n - 1]);
    }
    keep.sort_unstable();
    keep.dedup();
    // add the point where the curve is farthest from the line until it follows it
    while keep.len() < 60 {
        let mut worst: Option<(f64, usize)> = None;
        let k = keep.len();
        for a in 0..if closed { k } else { k - 1 } {
            let (i, j) = (keep[a], keep[(a + 1) % k]);
            let inside = (j + n - i) % n;
            if inside < 2 {
                continue;
            }
            let near = |x: isize| if closed { Some(keep[x.rem_euclid(k as isize) as usize]) } else { usize::try_from(x).ok().and_then(|x| keep.get(x).copied()) };
            let bez = span3(near(a as isize - 1).map(|x| p[x]).filter(|_| !is_corner[i]), p[i], p[j], near(a as isize + 2).map(|x| p[x]).filter(|_| !is_corner[j]));
            for q in 1..inside {
                let q = (i + q) % n;
                let d = bez.windows(2).map(|w| seg_dist(p[q], w[0], w[1])).fold(f64::MAX, f64::min);
                if worst.map(|w| d > w.0).unwrap_or(true) {
                    worst = Some((d, q));
                }
            }
        }
        match worst {
            Some((d, q)) if d > tol && !keep.contains(&q) => {
                keep.push(q);
                keep.sort_unstable();
            }
            _ => break,
        }
    }
    c.closed = closed;
    c.pts = keep.iter().map(|&i| sp[i]).collect();
    c.handles = keep.iter().map(|&i| if is_corner[i] { CORNER } else { Handle::default() }).collect();
    c
}

fn seg_dist(q: V3, a: V3, b: V3) -> f64 {
    let d = mesh::sub(b, a);
    let l2 = mesh::dot(d, d);
    let t = if l2 > 0.0 { (mesh::dot(mesh::sub(q, a), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    mesh::len(mesh::sub(q, mesh::add(a, mesh::scale(d, t))))
}

/// The same span shape as `curve_path`, in free space: quick enough to try many points.
fn span3(prev: Option<V3>, a: V3, b: V3, next: Option<V3>) -> Vec<V3> {
    let tan = |p: V3, q: V3, r: V3| {
        let (la, lb) = (mesh::len(mesh::sub(q, p)).max(1e-12), mesh::len(mesh::sub(r, q)).max(1e-12));
        let (u, v) = (mesh::scale(mesh::sub(q, p), 1.0 / la), mesh::scale(mesh::sub(r, q), 1.0 / lb));
        let t = mesh::norm(mesh::add(mesh::scale(u, lb), mesh::scale(v, la)));
        (mesh::scale(t, la * arc(mesh::dot(t, u))), mesh::scale(t, lb * arc(mesh::dot(t, v))))
    };
    let o = prev.map(|p| mesh::add(a, tan(p, a, b).1));
    let e = next.map(|r| mesh::sub(b, tan(a, b, r).0));
    let mix = |x: V3, y: V3, t: f64| mesh::add(mesh::scale(x, 1.0 - t), mesh::scale(y, t));
    let (o, e) = match (o, e) {
        (Some(o), Some(e)) => (o, e),
        (None, Some(e)) => (mix(a, mix(b, e, 1.5), 2.0 / 3.0), e),
        (Some(o), None) => (o, mix(b, mix(a, o, 1.5), 2.0 / 3.0)),
        (None, None) => (mix(a, b, 1.0 / 3.0), mix(a, b, 2.0 / 3.0)),
    };
    (0..=16)
        .map(|k| {
            let t = k as f64 / 16.0;
            let (x, y, z) = (mix(a, o, t), mix(o, e, t), mix(e, b, t));
            mix(mix(x, y, t), mix(y, z, t), t)
        })
        .collect()
}

/// Runs of mesh edges as curves (seams of old projects and samples, suggested seams).
/// `min_len` drops shorter runs.
pub fn from_edges(s: &Surf, edges: &[usize], min_len: f64, group: &mut u32) -> Vec<Curve> {
    let m = &s.mesh;
    let mut nb: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for &e in edges {
        let [a, b] = m.edges[e];
        nb.entry(a).or_default().push((e, b));
        nb.entry(b).or_default().push((e, a));
    }
    // at every point the edges that run on into each other: lines go straight through crossings
    let mut next: HashMap<(usize, usize), usize> = HashMap::new();
    for (&v, l) in &nb {
        let dir = |w: usize| mesh::norm(mesh::sub(m.pos[w], m.pos[v]));
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for (i, a) in l.iter().enumerate() {
            for b in &l[i + 1..] {
                pairs.push((mesh::dot(dir(a.1), dir(b.1)), a.0.min(b.0), a.0.max(b.0)));
            }
        }
        pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
        for (c, a, b) in pairs {
            if (c < -0.82 || l.len() == 2) && !next.contains_key(&(v, a)) && !next.contains_key(&(v, b)) {
                next.insert((v, a), b);
                next.insert((v, b), a);
            }
        }
    }
    // from the ends of lines first; what is left are loops
    let mut starts: Vec<(usize, usize)> = nb.iter().flat_map(|(&v, l)| l.iter().map(move |x| (v, x.0))).collect();
    starts.sort_by_key(|k| (next.contains_key(k), *k));
    let mut used: HashSet<usize> = HashSet::new();
    let mut out = Vec::new();
    for (v0, e0) in starts {
        if !used.contains(&e0) {
            let mut line = vec![v0];
            let (mut v, mut e) = (v0, e0);
            loop {
                used.insert(e);
                v = if m.edges[e][0] == v { m.edges[e][1] } else { m.edges[e][0] };
                line.push(v);
                match next.get(&(v, e)) {
                    Some(&x) if !used.contains(&x) => e = x,
                    _ => break,
                }
            }
            let l: f64 = line.windows(2).map(|w| mesh::len(mesh::sub(m.pos[w[1]], m.pos[w[0]]))).sum();
            if l < min_len {
                continue;
            }
            let closed = line.len() > 3 && line[0] == *line.last().unwrap();
            let pts: Vec<SurfPt> = line.iter().map(|&v| s.surf_pt(&Loc::Vert(v))).collect();
            let must: Vec<usize> = (0..line.len()).filter(|&i| nb[&line[i]].len() > 2).collect();
            out.push(fit_through(s, &pts, &must, closed, s.diag * 0.003, 42.0, s.diag * 0.01, CurveRole::Seam, *group));
            *group += 1;
        }
    }
    out
}

// ------------------------------------------------------------------ the cut model

/// A line the app added by itself so a piece can lie flat (a ring, a tube, a closed ball).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opening {
    /// its edges on the shown model
    pub edges: Vec<usize>,
    /// its ends, on the base model
    pub ends: Vec<SurfPt>,
}

pub struct Built {
    pub mesh: Mesh,
    pub seams: Vec<bool>,
    pub mark: Vec<bool>,
    pub curve_edges: Vec<Vec<usize>>,
    pub edge_tags: Vec<Vec<Tag>>,
    pub poly_base: Vec<usize>,
    pub openings: Vec<Opening>,
}

/// Cut the base along every curve. `open`: the person asked for opening seams, so pieces that
/// cannot lie flat are opened too. Otherwise nothing is cut but the lines drawn.
pub fn build(s: &Surf, curves: &[Curve], paths: &[Option<Arc<CurvePath>>], open: bool) -> Built {
    let empty = SPath { locs: Vec::new(), tris: Vec::new() };
    // a line whose parts have different tags is cut part by part: (curve, tag) of each
    let mut of: Vec<(usize, Tag)> = Vec::new();
    let mut lines: Vec<SPath> = Vec::new();
    for (ci, (c, p)) in curves.iter().zip(paths).enumerate() {
        let Some(p) = p.as_ref().filter(|_| !c.parts.is_empty()) else {
            of.push((ci, c.tag));
            lines.push(p.as_ref().map(|p| p.path.clone()).unwrap_or_else(|| empty.clone()));
            continue;
        };
        let mut i = 0;
        while i < c.spans() {
            let j = (i..c.spans()).find(|&j| c.tag_of(j) != c.tag_of(i)).unwrap_or(c.spans());
            let (a, b) = (p.at[i], p.at[j]);
            of.push((ci, c.tag_of(i)));
            lines.push(SPath { locs: p.path.locs[a..=b].to_vec(), tris: p.path.tris[a..b].to_vec() });
            i = j;
        }
    }
    let r = cut::cut_mesh(s, &lines);
    let (mut m, mut lists, mut parent) = (r.mesh, r.curve_edges, r.poly_parent);
    let flags = |m: &Mesh, lists: &[Vec<usize>], role: CurveRole| {
        let mut f = vec![false; m.edges.len()];
        for (o, l) in of.iter().zip(lists) {
            if curves[o.0].role == role {
                l.iter().for_each(|&e| f[e] = true);
            }
        }
        f
    };
    let mut seams = flags(&m, &lists, CurveRole::Seam);
    // lines added by the app: their edges as point pairs, which stay valid when cutting on
    let mut opened: Vec<Vec<(usize, usize)>> = Vec::new();
    let pairs = |m: &Mesh, l: &[usize]| l.iter().map(|&e| (m.edges[e][0], m.edges[e][1])).collect::<Vec<_>>();
    if open {
        for _ in 0..12 {
            let isl = unfold::build_islands(&m, &seams);
            if isl.iter().all(|i| i.lies_flat()) {
                break;
            }
            let ms = Surf::new(Arc::new(m));
            let new: Vec<SPath> = isl.iter().filter(|i| !i.lies_flat()).filter_map(|i| opening(&ms, &seams, i)).collect();
            if new.is_empty() {
                m = Arc::try_unwrap(ms.mesh).unwrap_or_else(|a| (*a).clone());
                break;
            }
            let r = cut::cut_mesh(&ms, &new);
            // points keep their numbers and these lines never cross a seam, so seams carry over
            for l in lists.iter_mut() {
                let mut c = Vec::with_capacity(l.len());
                for (a, b) in pairs(&ms.mesh, l) {
                    carry(&ms.mesh, &r.mesh, a, b, &mut c);
                }
                *l = c;
            }
            let mut old = Vec::new();
            for o in &opened {
                let mut c = Vec::new();
                o.iter().for_each(|&(a, b)| carry(&ms.mesh, &r.mesh, a, b, &mut c));
                old.push(pairs(&r.mesh, &c));
            }
            opened = old;
            opened.extend(r.curve_edges.iter().filter(|l| !l.is_empty()).map(|l| pairs(&r.mesh, l)));
            parent = r.poly_parent.iter().map(|&p| parent[p]).collect();
            m = r.mesh;
            seams = flags(&m, &lists, CurveRole::Seam);
            for &(a, b) in opened.iter().flatten() {
                if let Some(e) = m.edge_id(a, b) {
                    seams[e] = true;
                }
            }
        }
        // whatever is left (odd geometry) is opened along the mesh
        let before = seams.clone();
        if unfold::ensure_flat_pieces(&m, &mut seams) > 0 {
            let more: Vec<usize> = (0..seams.len()).filter(|&e| seams[e] && !before[e]).collect();
            opened.push(pairs(&m, &more));
        }
    }
    let openings = opened
        .into_iter()
        .map(|o| {
            let mut deg: HashMap<usize, usize> = HashMap::new();
            for &(a, b) in &o {
                *deg.entry(a).or_default() += 1;
                *deg.entry(b).or_default() += 1;
            }
            let mut ends: Vec<usize> = deg.into_iter().filter(|d| d.1 == 1).map(|d| d.0).collect();
            ends.sort_unstable();
            Opening { ends: ends.into_iter().map(|v| s.closest(m.pos[v])).collect(), edges: o.into_iter().filter_map(|(a, b)| m.edge_id(a, b)).collect() }
        })
        .collect();
    let mark = flags(&m, &lists, CurveRole::Marking);
    let (mut curve_edges, mut edge_tags) = (vec![Vec::new(); curves.len()], vec![Vec::new(); curves.len()]);
    for (&(ci, t), l) in of.iter().zip(&lists) {
        for &e in l {
            if curves[ci].parts.is_empty() || !curve_edges[ci].contains(&e) {
                curve_edges[ci].push(e);
                if !curves[ci].parts.is_empty() {
                    edge_tags[ci].push(t);
                }
            }
        }
    }
    Built { seams, mark, curve_edges, edge_tags, poly_base: parent, openings, mesh: m }
}

/// Edge a-b of `old` as edges of `new`, which may have been cut into parts.
fn carry(old: &Mesh, new: &Mesh, a: usize, b: usize, out: &mut Vec<usize>) {
    if let Some(e) = new.edge_id(a, b) {
        out.push(e);
        return;
    }
    // walk along the straight line from a to b over the new points on it
    let (pa, pb) = (old.pos[a], old.pos[b]);
    let l = mesh::len(mesh::sub(pb, pa));
    let mut v = a;
    for _ in 0..200 {
        let next = new.vert_edges[v]
            .iter()
            .map(|&e| (e, if new.edges[e][0] == v { new.edges[e][1] } else { new.edges[e][0] }))
            .filter(|&(_, w)| {
                let d = mesh::sub(new.pos[w], new.pos[v]);
                mesh::dot(d, mesh::sub(pb, pa)) > 0.0 && seg_dist(new.pos[w], pa, pb) < 1e-9 * l.max(1e-30)
            })
            .min_by(|x, y| new.edge_len(x.0).total_cmp(&new.edge_len(y.0)));
        let Some((e, w)) = next else { return };
        out.push(e);
        if w == b {
            return;
        }
        v = w;
    }
}

/// A straight line that opens a piece: between two of its borders, or across a closed one.
fn opening(s: &Surf, seams: &[bool], isl: &unfold::Island) -> Option<SPath> {
    let m = &s.mesh;
    let inside: HashSet<usize> = isl.tris.iter().copied().collect();
    let ok = |t: usize| inside.contains(&t);
    let free = |e: usize| !seams[e];
    let mut nb: HashMap<usize, Vec<(usize, f64)>> = HashMap::new();
    for &t in &isl.tris {
        for k in 0..3 {
            let (a, b) = (m.tris[t][k], m.tris[t][(k + 1) % 3]);
            let l = mesh::len(mesh::sub(m.pos[b], m.pos[a]));
            nb.entry(a).or_default().push((b, l));
            nb.entry(b).or_default().push((a, l));
        }
    }
    let far = |from: &[usize]| -> HashMap<usize, (f64, usize)> {
        let mut d: HashMap<usize, (f64, usize)> = from.iter().map(|&v| (v, (0.0, v))).collect();
        let mut h: std::collections::BinaryHeap<(std::cmp::Reverse<u64>, usize)> = from.iter().map(|&v| (std::cmp::Reverse(0), v)).collect();
        while let Some((std::cmp::Reverse(k), v)) = h.pop() {
            let dv = d[&v].0;
            if f64::from_bits(k) > dv {
                continue;
            }
            for &(w, l) in &nb[&v] {
                let n = dv + l;
                if d.get(&w).map(|x| n < x.0).unwrap_or(true) {
                    d.insert(w, (n, v));
                    h.push((std::cmp::Reverse(n.to_bits()), w));
                }
            }
        }
        d
    };
    let loops: Vec<HashSet<usize>> = isl.loops.iter().map(|l| l.iter().map(|&i| isl.vert_global[i]).collect()).collect();
    if loops.is_empty() {
        let first = *isl.vert_global.first()?;
        let end = |d: &HashMap<usize, (f64, usize)>| d.iter().max_by(|a, b| a.1 .0.total_cmp(&b.1 .0).then(b.0.cmp(a.0))).map(|x| *x.0);
        let a = end(&far(&[first]))?;
        let b = end(&far(&[a]))?;
        return s.geodesic_in(Loc::Vert(a), Loc::Vert(b), &ok, &free).filter(|p| !p.tris.is_empty());
    }
    if loops.len() < 2 {
        // a handle: no straight line opens it
        return None;
    }
    let mut from: Vec<usize> = loops[0].iter().copied().collect();
    from.sort_unstable();
    let d = far(&from);
    let mut ends: Vec<usize> = loops[1..].iter().flatten().copied().filter(|v| !loops[0].contains(v)).collect();
    ends.sort_unstable();
    let b = ends.into_iter().filter(|v| d.contains_key(v)).min_by(|x, y| d[x].0.total_cmp(&d[y].0))?;
    let mut a = b;
    while d[&a].1 != a {
        a = d[&a].1;
    }
    let p = s.geodesic_in(Loc::Vert(a), Loc::Vert(b), &ok, &free)?;
    // only the part between the two borders, in case it runs along one of them
    let on = |l: &Loc, set: &dyn Fn(usize) -> bool| matches!(l, Loc::Vert(v) if set(*v));
    let j = (0..p.locs.len()).find(|&i| on(&p.locs[i], &|v| loops[1..].iter().any(|l| l.contains(&v))))?;
    let i = (0..=j).rev().find(|&i| on(&p.locs[i], &|v| loops[0].contains(&v)))?;
    (i < j).then(|| SPath { locs: p.locs[i..=j].to_vec(), tris: p.tris[i..j].to_vec() })
}

#[derive(Clone, Default)]
pub struct CurveState {
    /// the uncut model
    pub base: Option<Arc<Mesh>>,
    pub curves: Vec<Curve>,
    /// per polygon of the shown model: the base polygon it came from
    pub poly_base: Vec<usize>,
    /// per edge of the shown model: on a marking
    pub mark: Vec<bool>,
    /// per curve: its edges on the shown model
    pub curve_edges: Vec<Vec<usize>>,
    /// per curve whose parts have different tags: the tag of each of its edges (else empty)
    pub edge_tags: Vec<Vec<Tag>>,
    /// lines added so every piece lies flat
    pub openings: Vec<Opening>,
    /// per polygon: colour of a marking region it lies in
    pub region: Vec<Option<[u8; 3]>>,
    pub next_group: u32,
    /// opening seams are added where a piece cannot lie flat (only when asked for)
    pub open_anyway: bool,
}

impl CurveState {
    /// Every edge of the shown model on a seam, with the tag of that part of the seam.
    pub fn seam_tags(&self) -> impl Iterator<Item = (usize, Tag)> + '_ {
        self.curves.iter().enumerate().filter(|x| x.1.role == CurveRole::Seam).flat_map(move |(ci, c)| {
            let own = self.edge_tags.get(ci).filter(|_| !c.parts.is_empty());
            self.curve_edges.get(ci).into_iter().flatten().enumerate().map(move |(i, &e)| (e, own.and_then(|o| o.get(i)).copied().unwrap_or(c.tag)))
        })
    }
}

/// Where the plane at `mid` along axis `ax` cuts the surface, as short straight parts.
pub fn plane_lines(m: &Mesh, ax: usize, mid: f64) -> Vec<[V3; 2]> {
    let (lo, hi) = m.bounds();
    let eps = mesh::len(mesh::sub(hi, lo)) * 1e-7;
    let mut out = Vec::new();
    let mut flat: HashSet<usize> = HashSet::new();
    for tv in &m.tris {
        let d = tv.map(|v| {
            let x = m.pos[v][ax] - mid;
            if x.abs() < eps { 0.0 } else { x }
        });
        let on = d.iter().filter(|x| **x == 0.0).count();
        if on == 3 {
            continue;
        }
        let mut pts: Vec<V3> = Vec::new();
        for k in 0..3 {
            let (i, j) = (k, (k + 1) % 3);
            if d[i] == 0.0 {
                pts.push(m.pos[tv[i]]);
            }
            if d[i] * d[j] < 0.0 {
                let f = d[i] / (d[i] - d[j]);
                pts.push(mesh::add(m.pos[tv[i]], mesh::scale(mesh::sub(m.pos[tv[j]], m.pos[tv[i]]), f)));
            }
        }
        if let [a, b] = pts[..] {
            // an edge that lies on the plane belongs to two triangles: once is enough
            if on == 2 {
                let k = (0..3).find(|&k| d[k] != 0.0).unwrap();
                let e = m.edge_id(tv[(k + 1) % 3], tv[(k + 2) % 3]);
                if !e.is_some_and(|e| flat.insert(e)) {
                    continue;
                }
            }
            out.push([a, b]);
        }
    }
    out
}

/// Pieces the seams make.
pub fn piece_count(m: &Mesh, seams: &[bool]) -> usize {
    unfold::build_islands(m, seams).len()
}

/// Marking regions: a marking with a colour that splits its piece (closed, or ending on seams)
/// colours the smaller side. `seams` are the seams of the shown model.
pub fn regions(m: &Mesh, seams: &[bool], curves: &[Curve], curve_edges: &[Vec<usize>]) -> Vec<Option<[u8; 3]>> {
    let mut out = vec![None; m.polys.len()];
    let mut parea = vec![0.0; m.polys.len()];
    for (t, &p) in m.tri_poly.iter().enumerate() {
        parea[p] += m.tri_area[t];
    }
    for (ci, c) in curves.iter().enumerate() {
        let (Some(col), CurveRole::Marking) = (c.color, c.role) else { continue };
        let Some(edges) = curve_edges.get(ci) else { continue };
        let mut wall = vec![false; m.edges.len()];
        for (e, w) in wall.iter_mut().enumerate() {
            *w = seams.get(e).copied().unwrap_or(false);
        }
        for &e in edges {
            wall[e] = true;
        }
        // flood fill the polygons next to the line
        let mut comp = vec![usize::MAX; m.polys.len()];
        let mut areas: Vec<f64> = Vec::new();
        let mut members: Vec<Vec<usize>> = Vec::new();
        for &e in edges {
            for &start in &m.edge_polys[e] {
                if comp[start] != usize::MAX {
                    continue;
                }
                let id = areas.len();
                let mut stack = vec![start];
                comp[start] = id;
                let mut list = Vec::new();
                let mut a = 0.0;
                while let Some(p) = stack.pop() {
                    list.push(p);
                    a += parea[p];
                    for &pe in &m.poly_edges[p] {
                        if wall[pe] {
                            continue;
                        }
                        for &q in &m.edge_polys[pe] {
                            if comp[q] == usize::MAX {
                                comp[q] = id;
                                stack.push(q);
                            }
                        }
                    }
                }
                areas.push(a);
                members.push(list);
            }
        }
        if areas.len() < 2 {
            continue;
        }
        let best = (0..areas.len()).min_by(|&a, &b| areas[a].partial_cmp(&areas[b]).unwrap_or(std::cmp::Ordering::Equal)).unwrap();
        for &p in &members[best] {
            out[p] = Some(col);
        }
    }
    out
}

// ------------------------------------------------------------------ project file

fn role_name(r: CurveRole) -> &'static str {
    match r {
        CurveRole::Seam => "seam",
        CurveRole::Marking => "marking",
    }
}

fn tag_name(t: Tag) -> &'static str {
    match t {
        Tag::Plain => "plain",
        Tag::Marking => "marking",
        Tag::Relief => "relief",
    }
}

fn tag_from(s: &str) -> Tag {
    match s {
        "marking" => Tag::Marking,
        "relief" => Tag::Relief,
        _ => Tag::Plain,
    }
}

fn list(s: &mut String, tag: &str, v: impl Iterator<Item = usize>) {
    let items: Vec<String> = v.map(|x| x.to_string()).collect();
    for chunk in items.chunks(64) {
        let _ = writeln!(s, "{tag} {}", chunk.join(" "));
    }
}

/// Lines added to the project file for the drawn lines (empty when there are none).
pub fn save_text(cs: &CurveState) -> String {
    let mut s = String::new();
    let Some(base) = &cs.base else { return s };
    let _ = writeln!(s, "drawn {} {}", cs.next_group, cs.open_anyway as u8);
    // 2: every seam of the file is a curve or an opening line; 3: cut without dents
    let _ = writeln!(s, "dver 3");
    for p in &base.pos {
        let _ = writeln!(s, "bv {} {} {}", p[0], p[1], p[2]);
    }
    for f in &base.polys {
        let v: Vec<String> = f.iter().map(|i| i.to_string()).collect();
        let _ = writeln!(s, "bf {}", v.join(" "));
    }
    for c in &cs.curves {
        let col = c.color.map(|c| format!(" {} {} {}", c[0], c[1], c[2])).unwrap_or_default();
        let _ = writeln!(s, "curve {} curve {} {}{}", role_name(c.role), c.closed as u8, c.group, col);
        if c.tag != Tag::Plain {
            let _ = writeln!(s, "ctag {}", tag_name(c.tag));
        }
        if !c.parts.is_empty() {
            let _ = writeln!(s, "cparts {}", c.parts.iter().map(|t| tag_name(*t)).collect::<Vec<_>>().join(" "));
        }
        for p in &c.pts {
            let _ = writeln!(s, "cpt {} {} {} {}", p.tri, p.bary[0], p.bary[1], p.bary[2]);
        }
        for (k, h) in c.handles.iter().enumerate() {
            if h.mode == HMode::Soft && h.set.is_none() {
                continue;
            }
            let m = if h.mode == HMode::Free { "f" } else { "s" };
            match h.set {
                Some((a, b)) => {
                    let _ = writeln!(s, "chnd {k} {m} 1 {} {} {} {} {} {}", a[0], a[1], a[2], b[0], b[1], b[2]);
                }
                None => {
                    let _ = writeln!(s, "chnd {k} {m} 0");
                }
            }
        }
    }
    list(&mut s, "cpbase", cs.poly_base.iter().copied());
    list(&mut s, "cmark", (0..cs.mark.len()).filter(|&e| cs.mark[e]));
    for (ci, edges) in cs.curve_edges.iter().enumerate() {
        let _ = writeln!(s, "cedges {ci} {}", edges.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(" "));
    }
    for (ci, t) in cs.edge_tags.iter().enumerate().filter(|x| !x.1.is_empty()) {
        let _ = writeln!(s, "cetags {ci} {}", t.iter().map(|t| tag_name(*t)).collect::<Vec<_>>().join(" "));
    }
    for o in &cs.openings {
        let _ = writeln!(s, "copen {}", o.edges.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(" "));
        for p in &o.ends {
            let _ = writeln!(s, "cope {} {} {} {}", p.tri, p.bary[0], p.bary[1], p.bary[2]);
        }
    }
    s
}

/// Read the drawn lines back; `m` and `seams` are the shown model and its seams, already loaded
/// from the same file. The flag tells whether the lines have to be cut again: files of older
/// versions also kept seams along mesh edges, which become curves here.
pub fn load_text(text: &str, m: &Mesh, seams: &[bool], name: &str) -> (CurveState, bool) {
    // (what Ferret Fit sends runs along its mesh edges: there are no dents to take out)
    let sent = text.lines().any(|l| l == "fromfit" || l.starts_with("sentpiece "));
    let mut cs = CurveState::default();
    let mut pos: Vec<V3> = Vec::new();
    let mut polys: Vec<Vec<usize>> = Vec::new();
    let mut any = false;
    let mut ver = 1;
    let mut mark = Vec::new();
    let mut cut = Vec::new();
    let mut straight: Vec<bool> = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(tag) = it.next() else { continue };
        let rest: Vec<&str> = it.collect();
        let nums = || rest.iter().filter_map(|x| x.parse::<f64>().ok()).collect::<Vec<f64>>();
        let ints = || rest.iter().filter_map(|x| x.parse::<usize>().ok()).collect::<Vec<usize>>();
        match tag {
            "drawn" => {
                any = true;
                cs.next_group = rest.first().and_then(|x| x.parse().ok()).unwrap_or(0);
                cs.open_anyway = rest.get(1) == Some(&"1");
            }
            "dver" => ver = rest.first().and_then(|x| x.parse().ok()).unwrap_or(1),
            "bv" => {
                let v = nums();
                if v.len() == 3 {
                    pos.push([v[0], v[1], v[2]]);
                }
            }
            "bf" => polys.push(ints()),
            "curve" if rest.len() >= 4 => {
                let role = if rest[0] == "seam" { CurveRole::Seam } else { CurveRole::Marking };
                // old straight and freehand lines run straight from point to point
                straight.push(rest[1] != "curve");
                let col: Vec<u8> = rest[4..].iter().filter_map(|x| x.parse().ok()).collect();
                cs.curves.push(Curve {
                    pts: Vec::new(),
                    closed: rest[2] == "1",
                    role,
                    tag: Tag::Plain,
                    parts: Vec::new(),
                    group: rest[3].parse().unwrap_or(0),
                    color: if col.len() == 3 { Some([col[0], col[1], col[2]]) } else { None },
                    handles: Vec::new(),
                });
            }
            "ctag" => {
                if let Some(c) = cs.curves.last_mut() {
                    c.tag = rest.first().map(|t| tag_from(t)).unwrap_or_default();
                }
            }
            "cparts" => {
                if let Some(c) = cs.curves.last_mut() {
                    c.parts = rest.iter().map(|t| tag_from(t)).collect();
                }
            }
            "cetags" => {
                if let Some(ci) = rest.first().and_then(|x| x.parse::<usize>().ok()).filter(|&ci| ci < cs.curves.len()) {
                    if cs.edge_tags.len() <= ci {
                        cs.edge_tags.resize(ci + 1, Vec::new());
                    }
                    cs.edge_tags[ci] = rest[1..].iter().map(|t| tag_from(t)).collect();
                }
            }
            "cpt" => {
                let v = nums();
                if let (Some(c), true) = (cs.curves.last_mut(), v.len() == 4) {
                    c.pts.push(SurfPt { tri: v[0] as usize, bary: [v[1], v[2], v[3]] });
                }
            }
            "chnd" if rest.len() >= 3 => {
                if let (Some(c), Ok(k)) = (cs.curves.last_mut(), rest[0].parse::<usize>()) {
                    if k < 100_000 {
                        if c.handles.len() <= k {
                            c.handles.resize(k + 1, Handle::default());
                        }
                        let v: Vec<f64> = rest[3..].iter().filter_map(|x| x.parse().ok()).collect();
                        c.handles[k] = Handle {
                            mode: if rest[1] == "f" { HMode::Free } else { HMode::Soft },
                            set: if rest[2] == "1" && v.len() == 6 { Some(([v[0], v[1], v[2]], [v[3], v[4], v[5]])) } else { None },
                        };
                    }
                }
            }
            "cpbase" => cs.poly_base.extend(ints()),
            "cmark" => mark.extend(ints()),
            "ccut" => cut.extend(ints()),
            "cedges" => {
                let v = ints();
                if let Some((&ci, rest)) = v.split_first() {
                    if cs.curve_edges.len() <= ci {
                        cs.curve_edges.resize(ci + 1, Vec::new());
                    }
                    cs.curve_edges[ci] = rest.to_vec();
                }
            }
            "copen" => cs.openings.push(Opening { edges: ints().into_iter().filter(|&e| e < m.edges.len()).collect(), ends: Vec::new() }),
            "cope" => {
                let v = nums();
                if let (Some(o), true) = (cs.openings.last_mut(), v.len() == 4) {
                    o.ends.push(SurfPt { tri: v[0] as usize, bary: [v[1], v[2], v[3]] });
                }
            }
            _ => {}
        }
    }
    let base = if any && !pos.is_empty() { Mesh::build(name, pos, polys) } else { m.clone() };
    if !any {
        cs = CurveState::default();
        straight.clear();
    }
    // nothing in the file may point outside the model
    let nt = base.tris.len();
    let mut n = 0;
    cs.curves.retain_mut(|c| {
        let old = std::mem::take(&mut c.pts);
        let h = std::mem::take(&mut c.handles);
        for (k, p) in old.into_iter().enumerate() {
            if p.tri < nt && p.bary.iter().all(|x| x.is_finite()) {
                c.pts.push(p);
                let mut x = h.get(k).copied().unwrap_or_default();
                if straight[n] {
                    x = CORNER;
                } else if ver < 2 && x == CORNER {
                    x = Handle::default();
                }
                c.handles.push(x);
            }
        }
        n += 1;
        c.settle();
        c.pts.len() >= c.min_pts()
    });
    // older files got their openings without asking: they keep them, and the switch shows it
    cs.open_anyway |= !cs.openings.is_empty();
    cs.base = Some(Arc::new(base));
    if ver < 2 {
        let s = Surf::new(Arc::new(m.clone()));
        let b = Surf::new(cs.base.clone().unwrap());
        let drawn: HashSet<usize> = cut.into_iter().collect();
        let left: Vec<usize> = (0..seams.len()).filter(|e| seams[*e] && !drawn.contains(e)).collect();
        cs.next_group = cs.next_group.max(cs.curves.iter().map(|c| c.group + 1).max().unwrap_or(0));
        let mut new = from_edges(&s, &left, 0.0, &mut cs.next_group);
        for c in new.iter_mut() {
            for p in c.pts.iter_mut() {
                *p = b.closest(s.pt(p));
            }
        }
        cs.curves.append(&mut new);
        cs.poly_base = (0..m.polys.len()).map(|p| {
            let t = m.tri_poly.iter().position(|&x| x == p).unwrap_or(0);
            let c = m.tris.get(t).map(|t| mesh::scale(mesh::add(mesh::add(m.pos[t[0]], m.pos[t[1]]), m.pos[t[2]]), 1.0 / 3.0)).unwrap_or_default();
            b.mesh.tri_poly.get(b.closest(c).tri).copied().unwrap_or(0)
        }).collect();
        cs.curve_edges = vec![Vec::new(); cs.curves.len()];
        cs.mark = vec![false; m.edges.len()];
        let again = !cs.curves.is_empty();
        return (cs, again);
    }
    let ne = m.edges.len();
    cs.mark = vec![false; ne];
    for e in mark.into_iter().filter(|&e| e < ne) {
        cs.mark[e] = true;
    }
    for l in cs.curve_edges.iter_mut() {
        l.retain(|&e| e < ne);
    }
    cs.edge_tags.resize(cs.curves.len(), Vec::new());
    let odd = cs.poly_base.len() != m.polys.len()
        || cs.curve_edges.len() != cs.curves.len()
        || (0..cs.curves.len()).any(|i| !cs.curves[i].parts.is_empty() && cs.edge_tags[i].len() != cs.curve_edges[i].len());
    if odd {
        cs.poly_base = (0..m.polys.len()).collect();
    }
    cs.curve_edges.resize(cs.curves.len(), Vec::new());
    // (older versions left small dents in the lines: a new cut takes them out)
    let again = odd || (ver < 3 && !sent && !cs.curves.is_empty());
    (cs, again)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{sample, Sample};
    use crate::surface::tests::{cube, grid, sphere};
    use std::f64::consts::TAU;

    fn ring(s: &Surf, c: V3, u: usize, v: usize, r: f64, n: usize, role: CurveRole) -> Curve {
        let mut out = Curve::new(role, 0);
        out.closed = true;
        out.pts = (0..n)
            .map(|k| {
                let a = TAU * k as f64 / n as f64;
                let mut q = c;
                q[u] += r * a.cos();
                q[v] += r * a.sin();
                s.closest(q)
            })
            .collect();
        out
    }
    fn paths(s: &Surf, c: &[Curve]) -> Vec<Option<Arc<CurvePath>>> {
        c.iter().map(|c| curve_path(s, c).map(Arc::new)).collect()
    }
    fn pieces(b: &Built) -> Vec<unfold::Island> {
        unfold::build_islands(&b.mesh, &b.seams)
    }

    #[test]
    fn a_smooth_ring_of_points_is_round() {
        let s = Surf::new(Arc::new(grid(8)));
        let c = ring(&s, [4.0, 4.0, 0.0], 0, 1, 2.5, 6, CurveRole::Seam);
        let p = curve_path(&s, &c).unwrap();
        for q in s.path_pos(&p.path) {
            let r = mesh::len(mesh::sub(q, [4.0, 4.0, 0.0]));
            assert!((r - 2.5).abs() < 0.06, "{r}");
        }
        // corners instead: a hexagon with straight sides
        let mut h = c.clone();
        h.handles = vec![CORNER; 6];
        assert!((path_len(&s, &curve_path(&s, &h).unwrap().path) - 15.0).abs() < 1e-6);
    }

    #[test]
    fn a_closed_loop_always_makes_a_piece() {
        for (m, c, r) in [(cube(6), [0.2, 0.1, 1.0], 0.5), (sphere(24, 16), [0.0, 0.0, 1.0], 0.6), (cube(1), [0.2, 0.1, 1.0], 0.3)] {
            let s = Surf::new(Arc::new(m));
            let cs = [ring(&s, c, 0, 1, r, 5, CurveRole::Seam)];
            let b = build(&s, &cs, &paths(&s, &cs), false);
            let isl = pieces(&b);
            assert_eq!(isl.len(), 2);
            assert!(isl.iter().all(|i| i.is_disk()) && b.openings.is_empty());
        }
    }

    #[test]
    fn tubes_and_closed_shapes_are_opened_with_straight_lines() {
        // a cylinder with a ring seam: two tubes, each opened by one straight line
        let (m, _) = sample(Sample::Sleeve);
        let s = Surf::new(Arc::new(m));
        let (lo, hi) = s.mesh.bounds();
        let mid = mesh::scale(mesh::add(lo, hi), 0.5);
        let st = s.closest([hi[0] + 5.0, mid[1] + 0.7, mid[2]]);
        let (p, closed) = s.slice(st.tri, s.pt(&st), [0.0, 1.0, 0.0]).unwrap();
        assert!(closed);
        let dense: Vec<SurfPt> = p.locs.iter().map(|l| s.surf_pt(l)).collect();
        let cs = [fit(&s, &dense, true, s.diag * 0.004, 50.0, s.diag * 0.02, CurveRole::Seam, 0)];
        assert!(cs[0].pts.len() <= 10, "{} points", cs[0].pts.len());
        let b = build(&s, &cs, &paths(&s, &cs), false);
        // as drawn: nothing else is cut
        assert_eq!((pieces(&b).len(), b.openings.len()), (2, 0));
        assert!(pieces(&b).iter().all(|i| !i.is_disk() && i.loops.len() == 2));
        let b = build(&s, &cs, &paths(&s, &cs), true);
        assert_eq!((pieces(&b).len(), b.openings.len()), (2, 2));
        assert!(pieces(&b).iter().all(|i| i.is_disk()));
        // a ball without seams, unwrapped on request
        let s = Surf::new(Arc::new(sphere(16, 10)));
        let b = build(&s, &[], &[], true);
        assert!(pieces(&b).len() == 1 && pieces(&b)[0].is_disk());
    }

    #[test]
    fn a_loose_slit_keeps_a_piece_flat() {
        let (m, _) = sample(Sample::Beanie);
        let s = Surf::new(Arc::new(m));
        let (lo, hi) = s.mesh.bounds();
        let mut c = Curve::new(CurveRole::Seam, 0);
        for (x, z) in [(-0.25, 0.3), (0.0, 0.4), (0.25, 0.3)] {
            c.pts.push(s.closest([x * hi[0], lo[1] - 5.0, lo[2] + z * (hi[2] - lo[2])]));
            c.handles.push(Handle::default());
        }
        let cs = [c];
        // asked to open what cannot lie flat, it leaves this one alone
        for open in [false, true] {
            let b = build(&s, &cs, &paths(&s, &cs), open);
            let mut p = pieces(&b);
            assert_eq!((p.len(), p[0].loops.len(), b.openings.len()), (1, 2, 0));
            assert!(p[0].lies_flat() && !p[0].is_disk());
            unfold::flatten(&b.mesh, &mut p[0], &unfold::FlatParams { iterations: 20, mix: 1.0 });
            assert!(p[0].corner.iter().all(|c| {
                let [a, b, c] = c.map(|i| p[0].uv[i]);
                (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.0
            }));
        }
    }

    #[test]
    fn a_stroke_becomes_a_few_points_and_keeps_its_corners() {
        let s = Surf::new(Arc::new(grid(10)));
        // straight, a sharp corner, then an arc
        let mut d: Vec<V3> = (0..=20).map(|k| [1.0 + 0.2 * k as f64, 2.0, 0.0]).collect();
        d.extend((1..=30).map(|k| { let a = TAU * 0.25 * k as f64 / 30.0; [5.0 - 4.0 * (1.0 - a.cos()), 2.0 + 4.0 * a.sin(), 0.0] }));
        let p: Vec<SurfPt> = d.iter().map(|&q| s.closest(q)).collect();
        let c = fit(&s, &p, false, 0.05, 50.0, 0.5, CurveRole::Seam, 0);
        assert_eq!(c.handles.iter().filter(|h| **h == CORNER).count(), 1);
        assert!(c.pts.len() <= 7, "{} points", c.pts.len());
        let path = curve_path(&s, &c).unwrap();
        for &q in &d {
            assert!(path.nearest(&s, q).unwrap().0 < 0.1, "{q:?}");
        }
    }

    #[test]
    fn places_on_a_curve_go_both_ways() {
        let s = Surf::new(Arc::new(grid(8)));
        let c = ring(&s, [4.0, 4.0, 0.0], 0, 1, 2.5, 5, CurveRole::Seam);
        let p = curve_path(&s, &c).unwrap();
        for k in 0..5 {
            for f in [0.0, 0.3, 0.9] {
                let q = p.point(&s, (k, f)).unwrap();
                let (d, _, _) = p.nearest(&s, s.pt(&q)).unwrap();
                assert!(d < 1e-9);
            }
        }
        let q = s.pt(&p.point(&s, (3, 0.4)).unwrap());
        let (_, (k, f), _) = p.nearest(&s, q).unwrap();
        assert!(k == 3 && (f - 0.4).abs() < 1e-6);
    }

    #[test]
    fn sample_seams_become_curves_with_the_same_pieces() {
        for (w, n) in [(Sample::ToteBag, 0), (Sample::Beanie, 0), (Sample::Sleeve, 0), (Sample::Pillow, 0)] {
            let _ = n;
            let (m, list) = sample(w);
            let mut f = vec![false; m.edges.len()];
            list.iter().for_each(|&e| f[e] = true);
            unfold::ensure_flat_pieces(&m, &mut f);
            let want = unfold::build_islands(&m, &f).len();
            let s = Surf::new(Arc::new(m));
            let mut g = 0;
            let cs = from_edges(&s, &list, 0.0, &mut g);
            assert!(cs.len() < 20, "{:?}: {} curves", w, cs.len());
            let b = build(&s, &cs, &paths(&s, &cs), false);
            assert_eq!(pieces(&b).len(), want, "{w:?}");
        }
    }

    #[test]
    fn drawn_lines_survive_the_project_file() {
        let (m, _) = sample(Sample::ToteBag);
        let s = Surf::new(Arc::new(m));
        let (lo, hi) = s.mesh.bounds();
        let mut a = ring(&s, [(lo[0] + hi[0]) * 0.5, lo[1], (lo[2] + hi[2]) * 0.5], 0, 2, 8.0, 6, CurveRole::Marking);
        a.color = Some([200, 40, 40]);
        a.fit_handles();
        a.handles[1] = Handle { mode: HMode::Free, set: Some(([0.5, 0.0, 0.0], [0.0, 0.0, 1.0])) };
        a.handles[2] = CORNER;
        let mut b = ring(&s, [(lo[0] + hi[0]) * 0.5, hi[1], (lo[2] + hi[2]) * 0.5], 0, 2, 5.0, 4, CurveRole::Seam);
        b.group = 1;
        b.tag = Tag::Relief;
        b.fit_handles();
        let mut c = ring(&s, [(lo[0] + hi[0]) * 0.5, hi[1], (lo[2] + hi[2]) * 0.5], 0, 2, 9.0, 4, CurveRole::Seam);
        c.group = 2;
        c.tag = Tag::Marking;
        c.fit_handles();
        c.set_part(1, Tag::Relief);
        let curves = vec![a, b, c];
        let r = build(&s, &curves, &paths(&s, &curves), true);
        let reg = regions(&r.mesh, &r.seams, &curves, &r.curve_edges);
        assert!(reg.iter().any(|r| r.is_some()), "a closed marking colours its inside");
        let cs = CurveState { base: Some(s.mesh.clone()), curves, poly_base: r.poly_base, mark: r.mark, curve_edges: r.curve_edges, edge_tags: r.edge_tags, openings: r.openings, next_group: 3, ..Default::default() };
        let (back, again) = load_text(&save_text(&cs), &r.mesh, &r.seams, "Tote");
        assert!(!again);
        assert_eq!(back.curves, cs.curves);
        assert_eq!(back.mark, cs.mark);
        assert_eq!(back.poly_base, cs.poly_base);
        assert_eq!(back.openings, cs.openings);
        assert_eq!(back.base.as_ref().unwrap().polys, s.mesh.polys);
        assert_eq!(back.next_group, 3);
        // a project of the version before is cut again (its lines may have dents), but not what
        // Ferret Fit sends
        let old = save_text(&cs).replace("dver 3", "dver 2");
        assert!(load_text(&old, &r.mesh, &r.seams, "Tote").1);
        assert!(!load_text(&(old + "sentpiece 0 1 front\n"), &r.mesh, &r.seams, "Tote").1);
    }

    /// The farthest any place of line a lies from line b.
    fn off(s: &Surf, a: &CurvePath, b: &CurvePath) -> f64 {
        s.path_pos(&a.path).iter().map(|&q| b.nearest(s, q).unwrap().0).fold(0.0, f64::max)
    }

    #[test]
    fn a_part_of_a_line_has_its_own_tag() {
        let s = Surf::new(Arc::new(sphere(48, 32)));
        // a bent line over the front, and one that crosses it between two of its points
        let on = |x: f64, z: f64| s.closest([x, -(1.0 - x * x - z * z).max(0.0).sqrt(), z]);
        let mut a = Curve::new(CurveRole::Seam, 0);
        a.pts = vec![on(-0.7, 0.3), on(-0.2, -0.1), on(0.35, 0.25), on(0.7, -0.2)];
        a.fit_handles();
        let mut b = Curve::new(CurveRole::Seam, 1);
        b.pts = vec![on(0.1, 0.7), on(0.05, -0.7)];
        let p = paths(&s, &[a.clone(), b.clone()]);
        let (pa, pb) = (p[0].clone().unwrap(), p[1].clone().unwrap());
        let m = meetings(&s, &pa, &pb, s.diag * 1e-3);
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!(m[0].0, 1);
        // a point where they cross does not bend the line
        let mut c = a.clone();
        let k = insert_exact(&s, &mut c, &pa, m[0]).unwrap();
        assert_eq!((k, c.pts.len(), c.handles.len()), (2, 5, 5));
        let pc = curve_path(&s, &c).unwrap();
        let bend = off(&s, &pc, &pa).max(off(&s, &pa, &pc));
        assert!(bend < s.diag * 0.002, "{bend}");
        // from the crossing to the end: relief
        c.set_part(2, Tag::Relief);
        c.set_part(3, Tag::Relief);
        assert_eq!((c.tag, c.tag_of(1), c.tag_of(3)), (Tag::Plain, Tag::Plain, Tag::Relief));
        let all = [c.clone(), b];
        let r = build(&s, &all, &paths(&s, &all), false);
        let len = |t: Tag| (0..r.curve_edges[0].len()).filter(|&i| r.edge_tags[0][i] == t).map(|i| r.mesh.edge_len(r.curve_edges[0][i])).sum::<f64>();
        let want = |a: usize, b: usize| (a..b).map(|i| pc.stretch(&s, i, 0.0, 1.0).windows(2).map(|w| mesh::len(mesh::sub(w[1], w[0]))).sum::<f64>()).sum::<f64>();
        assert!((len(Tag::Relief) - want(2, 4)).abs() < 0.02 * want(0, 4), "{} {}", len(Tag::Relief), want(2, 4));
        assert!((len(Tag::Plain) - want(0, 2)).abs() < 0.02 * want(0, 4), "{} {}", len(Tag::Plain), want(0, 2));
        // the tag stays with its part through point edits
        let mut d = c.clone();
        d.insert(1, on(-0.5, 0.1), Handle::default());
        assert_eq!((0..5).map(|i| d.tag_of(i)).collect::<Vec<_>>(), [Tag::Plain, Tag::Plain, Tag::Plain, Tag::Relief, Tag::Relief]);
        d.remove(1);
        assert_eq!(d.parts, c.parts);
        d.reverse();
        assert_eq!(d.parts, [Tag::Relief, Tag::Relief, Tag::Plain, Tag::Plain]);
        // two lines out of one, on the same place as before
        let two = c.split(&pc, &[2], &[]);
        assert_eq!(two.iter().map(|c| (c.pts.len(), c.tag, c.parts.len())).collect::<Vec<_>>(), [(3, Tag::Plain, 0), (3, Tag::Relief, 0)]);
        for t in &two {
            let o = off(&s, &curve_path(&s, t).unwrap(), &pc);
            assert!(o < s.diag * 1e-6, "{o}");
        }
        let mut j = two[0].clone();
        j.append(two[1].clone(), c.handle(2));
        assert_eq!((j.pts.len(), &j.parts), (5, &c.parts));
        // a part taken out
        assert_eq!(c.split(&pc, &[], &[1, 2]).iter().map(|c| c.pts.len()).collect::<Vec<_>>(), [2, 2]);
    }

    #[test]
    fn a_loop_splits_and_closes_again() {
        let s = Surf::new(Arc::new(grid(8)));
        let mut c = ring(&s, [4.0, 4.0, 0.0], 0, 1, 2.5, 6, CurveRole::Seam);
        c.set_part(4, Tag::Marking);
        let p = curve_path(&s, &c).unwrap();
        let one = c.split(&p, &[2], &[]);
        assert_eq!((one.len(), one[0].pts.len(), one[0].closed), (1, 7, false));
        assert_eq!(one[0].tag_of(2), Tag::Marking);
        assert!(off(&s, &curve_path(&s, &one[0]).unwrap(), &p) < 1e-6);
        let two = c.split(&p, &[1, 4], &[]);
        assert_eq!(two.iter().map(|c| c.pts.len()).collect::<Vec<_>>(), [4, 4]);
        // a part taken out leaves one line around the rest
        let rest = c.split(&p, &[], &[4]);
        assert_eq!((rest.len(), rest[0].pts.len(), rest[0].tag), (1, 6, Tag::Plain));
        let mut again = one[0].clone();
        again.close_ends(c.handle(2));
        assert_eq!((again.pts.len(), again.tag_of(2)), (6, Tag::Marking));
        again.reverse();
        assert_eq!((0..6).filter(|&i| again.tag_of(i) == Tag::Marking).count(), 1);
        assert_eq!((again.tag_of(2), again.pts[2]), (Tag::Marking, c.pts[5]));
    }

    #[test]
    fn corners_on_the_center_are_joined_straight_along_it() {
        let mut m = sphere(24, 16);
        // a nose: the shortest way over it would pass beside it
        for p in m.pos.iter_mut() {
            let d = mesh::len(mesh::sub(*p, [0.0, -1.0, 0.0]));
            p[1] -= 0.7 * (1.0 - d / 0.5).max(0.0);
        }
        let m = Mesh::build("nose", m.pos.clone(), m.polys.clone());
        let s = Surf::new(Arc::new(m));
        let on = |z: f64| {
            let p = s.closest([0.0, -(1.0 - z * z).sqrt(), z]);
            assert!(s.pt(&p)[0].abs() < 1e-9);
            p
        };
        let mut c = Curve::new(CurveRole::Seam, 0);
        c.pts = vec![on(0.8), on(-0.8)];
        c.handles = vec![CORNER; 2];
        let p = curve_path(&s, &c).unwrap();
        assert!(s.path_pos(&p.path).iter().all(|q| q[0].abs() < 1e-9), "stays on the center");
        // one corner on the center, a smooth end beside it: it arrives square to the center
        let mut c = Curve::new(CurveRole::Seam, 0);
        c.pts = vec![s.closest([0.0, 0.0, 1.0]), s.closest([0.6, 0.6, 0.5])];
        c.handles = vec![CORNER, Handle::default()];
        let p = curve_path(&s, &c).unwrap();
        let q = s.path_pos(&p.path);
        let d = mesh::sub(q[1], q[0]);
        assert!(d[0] > 0.0 && d[1].abs() < 0.35 * d[0], "{d:?}");
    }
}
