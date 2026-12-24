//! Tight packing of flat shapes on a strip of fabric (nesting). The shapes are the real cut
//! lines, so pieces slide into each other's curves, notches and holes. A first layout drops every
//! piece into the highest free place; then the strip is made a little shorter again and again,
//! and the pieces that no longer fit push each other around until nothing overlaps.
//!
//! Positions are in strip coordinates: x runs 0..width, y runs down the fabric from 0.
//!
//! This is Ferret Pattern's own packing, copied from its `nest.rs`, so both programs lay pieces out
//! the same way and need the same fabric.
#![allow(dead_code)]

use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

type V2 = [f64; 2];

/// Space always left between two cut lines, cm: they look like they touch, but never cross.
pub const HAIR: f64 = 0.02;
/// How far the outline used for packing may stand off the real one, cm.
const TOL: f64 = 0.03;
/// Most corners an outline keeps for packing.
const MAX_PTS: usize = 160;

/// Turn (radians) about the shape's own origin, then move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub a: f64,
    pub at: V2,
}

/// Directions a piece may take.
#[derive(Clone, Debug)]
pub enum Turns {
    Only(Vec<f64>),
    Free,
}

/// How long to look for a better layout. No time: only the first layout.
pub struct Effort<'a> {
    pub time: Duration,
    pub stop: &'a AtomicBool,
    /// told about every shorter length found, cm
    pub note: &'a (dyn Fn(f64) + Sync),
}

static NEVER: AtomicBool = AtomicBool::new(false);

impl Effort<'_> {
    pub fn quick() -> Effort<'static> {
        Effort { time: Duration::ZERO, stop: &NEVER, note: &|_| {} }
    }
}

/// A shape ready for packing.
#[derive(Clone)]
pub struct Shape {
    pts: Vec<V2>,
    edges: Vec<(u16, u16)>,
    /// corners of the convex hull of the real cut line: how much room it takes
    hull: Vec<V2>,
    /// circles that fill the shape: how deep two shapes are in each other
    discs: Vec<(V2, f64)>,
    turns: Turns,
    /// how far the packing outline may stand out of the hull
    pad: f64,
    size: f64,
    weight: f64,
    area: f64,
}

/// A shape turned to an angle.
#[derive(Clone)]
struct Turned {
    a: f64,
    pts: Vec<V2>,
    discs: Vec<(V2, f64)>,
    lo: V2,
    hi: V2,
}

#[derive(Clone)]
struct Spot {
    t: Turned,
    at: V2,
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n.saturating_sub(1))
    }
    /// -1..1
    fn both(&mut self) -> f64 {
        self.next() * 2.0 - 1.0
    }
}

fn cross(o: V2, a: V2, b: V2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn dist(a: V2, b: V2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

pub fn signed_area(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() * 0.5
}

fn seg_dist(p: V2, a: V2, b: V2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0] * d[0] + d[1] * d[1];
    let t = if l > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}

fn segs_cross(a: V2, b: V2, c: V2, d: V2) -> bool {
    (cross(a, b, c) > 0.0) != (cross(a, b, d) > 0.0) && (cross(c, d, a) > 0.0) != (cross(c, d, b) > 0.0)
}

/// Fewer corners for a loop with its material on the left. The material only ever grows, and by
/// no more than `tol`, so shapes that fit with the simple outline also fit with the real one.
fn simplify(lp: &[V2], tol: f64) -> Vec<V2> {
    let mut p: Vec<(V2, f64)> = Vec::with_capacity(lp.len());
    for &q in lp {
        if p.last().is_none_or(|l| dist(l.0, q) > 1e-6) {
            p.push((q, 0.0));
        }
    }
    while p.len() > 1 && dist(p[0].0, p[p.len() - 1].0) <= 1e-6 {
        p.pop();
    }
    while p.len() > 4 {
        let n = p.len();
        // (error, corner, what replaces the side after it; None: drop the corner)
        let mut best: Option<(f64, usize, Option<V2>)> = None;
        let mut offer = |e: f64, i: usize, q: Option<V2>| {
            if e <= tol && best.is_none_or(|b| e < b.0) {
                best = Some((e, i, q));
            }
        };
        for i in 0..n {
            let (o, a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n], p[(i + 2) % n]);
            let turn = cross(o.0, a.0, b.0);
            if turn <= 0.0 {
                // a corner that goes in: filling it adds material
                offer(seg_dist(a.0, o.0, b.0) + o.1.max(a.1).max(b.1), i, None);
            } else if cross(a.0, b.0, c.0) > 0.0 {
                // a side between two corners that go out: its neighbours meet a little further out
                let (u, v) = ([a.0[0] - o.0[0], a.0[1] - o.0[1]], [b.0[0] - c.0[0], b.0[1] - c.0[1]]);
                let den = u[0] * v[1] - u[1] * v[0];
                if den.abs() > 1e-12 {
                    let w = [b.0[0] - a.0[0], b.0[1] - a.0[1]];
                    let t = (w[0] * v[1] - w[1] * v[0]) / den;
                    let q = [a.0[0] + u[0] * t, a.0[1] + u[1] * t];
                    if t >= 0.0 {
                        offer(seg_dist(q, a.0, b.0) + a.1.max(b.1), i, Some(q));
                    }
                }
            }
        }
        let Some((e, i, q)) = best else { break };
        match q {
            None => {
                p.remove(i);
                let m = p.len();
                p[(i + m - 1) % m].1 = e;
            }
            Some(q) => {
                let j = (i + 1) % n;
                p[i] = (q, e);
                p.remove(j);
            }
        }
    }
    p.into_iter().map(|x| x.0).collect()
}

fn hull(pts: &[V2]) -> Vec<V2> {
    let mut p = pts.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let mut h: Vec<V2> = Vec::new();
    for pass in 0..2 {
        let base = h.len();
        let it: Box<dyn Iterator<Item = &V2>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &q in it {
            while h.len() >= base + 2 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 1e-9 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    h
}

fn inside(pts: &[V2], edges: &[(u16, u16)], p: V2) -> bool {
    let mut odd = false;
    for &(i, j) in edges {
        let (a, b) = (pts[i as usize], pts[j as usize]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

impl Shape {
    /// `loops`: cut line first, then holes, material on the left. `gap`: space to keep around it.
    pub fn new(loops: &[Vec<V2>], gap: f64, turns: Turns) -> Shape {
        let c = gap.max(HAIR) * 0.5;
        let mut pts: Vec<V2> = Vec::new();
        let mut edges = Vec::new();
        let mut pad = 1.5 * c + TOL;
        for (k, lp) in loops.iter().enumerate() {
            let wide = offset_loop(lp, &vec![c; lp.len()]);
            let mut tol = TOL;
            let mut s = simplify(&wide, tol);
            while s.len() > if k == 0 { MAX_PTS } else { 40 } {
                tol *= 1.6;
                s = simplify(&wide, tol);
            }
            if k == 0 {
                pad = 1.5 * c + tol;
            } else if pts.len() + s.len() > 250 || signed_area(&s) >= -1.0 {
                continue; // too small to lay a piece in
            }
            let b = pts.len();
            let n = s.len();
            edges.extend((0..n).map(|i| ((b + i) as u16, (b + (i + 1) % n) as u16)));
            pts.extend(s);
        }
        let hull = hull(loops.first().map(|l| &l[..]).unwrap_or(&[]));
        let hull_area = signed_area(&hull).abs().max(1e-6);
        let mut size = 0.0f64;
        for (i, a) in hull.iter().enumerate() {
            for b in &hull[i + 1..] {
                size = size.max(dist(*a, *b));
            }
        }
        let area = edges.iter().map(|&(i, j)| pts[i as usize][0] * pts[j as usize][1] - pts[j as usize][0] * pts[i as usize][1]).sum::<f64>() * 0.5;
        let mut s = Shape { discs: Vec::new(), pts, edges, hull, turns, pad, size: size.max(1e-3), weight: hull_area.sqrt(), area: area.abs() };
        s.fill_discs();
        s
    }

    /// The same shape with far fewer corners, a little bigger: quicker to search with.
    fn rough(&self) -> Shape {
        let mut s = self.clone();
        (s.pts, s.edges) = (Vec::new(), Vec::new());
        let tol = (self.size * 0.006).clamp(TOL, 0.25);
        let mut at = 0;
        while at < self.pts.len() {
            // each loop's last side goes back to its start
            let n = self.edges[at..].iter().position(|e| e.1 as usize == at).map_or(self.pts.len() - at, |k| k + 1);
            let lp = simplify(&self.pts[at..at + n], tol);
            let b = s.pts.len();
            s.edges.extend((0..lp.len()).map(|i| ((b + i) as u16, (b + (i + 1) % lp.len()) as u16)));
            s.pts.extend(lp);
            at += n;
        }
        s.pad += tol;
        // (a long shape needs more circles to be covered from end to end)
        let long = (self.size / (2.0 * self.discs[0].1).max(1e-3)).ceil() as usize;
        s.discs.truncate(long.max(9));
        s
    }

    /// Fill the shape with circles, the biggest first.
    fn fill_discs(&mut self) {
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        for p in &self.pts {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        let (w, h) = ((hi[0] - lo[0]).max(1e-6), (hi[1] - lo[1]).max(1e-6));
        // about 1500 places to try, at least 5 across a thin shape
        let step = (w * h / 1500.0).sqrt().min(w.min(h) / 5.0).max(w.max(h) / 300.0);
        let (nx, ny) = ((w / step).ceil() as usize, (h / step).ceil() as usize);
        let mut room: Vec<(V2, f64)> = Vec::new();
        for iy in 0..ny {
            for ix in 0..nx {
                let p = [lo[0] + (ix as f64 + 0.5) * w / nx as f64, lo[1] + (iy as f64 + 0.5) * h / ny as f64];
                if inside(&self.pts, &self.edges, p) {
                    let d = self.edges.iter().map(|&(i, j)| seg_dist(p, self.pts[i as usize], self.pts[j as usize])).fold(f64::MAX, f64::min);
                    room.push((p, d));
                }
            }
        }
        let mut filled = 0.0;
        while self.discs.len() < 14 && filled < self.area * 0.88 {
            let Some(&(p, r)) = room.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
            if r <= self.discs.first().map_or(0.0, |d| d.1 * 0.08) {
                break;
            }
            self.discs.push((p, r));
            filled += r * r * std::f64::consts::PI;
            for q in room.iter_mut() {
                q.1 = q.1.min(dist(q.0, p) - r);
            }
        }
        if self.discs.is_empty() {
            // thinner than the grid: a point in its middle
            let n = self.pts.len().max(1) as f64;
            let c = self.pts.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
            self.discs.push((c, 0.0));
        }
    }

    fn turned(&self, a: f64) -> Turned {
        let (s, c) = a.sin_cos();
        let r = |p: V2| [c * p[0] - s * p[1], s * p[0] + c * p[1]];
        let (lo, hi) = self.span(a);
        Turned { a, pts: self.pts.iter().map(|&p| r(p)).collect(), discs: self.discs.iter().map(|&(p, d)| (r(p), d)).collect(), lo, hi }
    }

    /// Box of the real cut line at an angle.
    fn span(&self, a: f64) -> (V2, V2) {
        let (s, c) = a.sin_cos();
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        for p in &self.hull {
            let q = [c * p[0] - s * p[1], s * p[0] + c * p[1]];
            lo = [lo[0].min(q[0]), lo[1].min(q[1])];
            hi = [hi[0].max(q[0]), hi[1].max(q[1])];
        }
        (lo, hi)
    }

    /// Angles that lay a side of the hull flat: the flattest first.
    fn flat_angles(&self) -> Vec<f64> {
        let n = self.hull.len();
        let mut v: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let (a, b) = (self.hull[i], self.hull[(i + 1) % n]);
                let t = -(b[1] - a[1]).atan2(b[0] - a[0]);
                let (lo, hi) = self.span(t);
                ((hi[0] - lo[0]) * (hi[1] - lo[1]), t)
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|x| x.1).collect()
    }

    /// Angles worth trying for the first layout.
    fn angles(&self) -> Vec<f64> {
        match &self.turns {
            Turns::Only(v) => v.clone(),
            Turns::Free => {
                let t = self.flat_angles().first().copied().unwrap_or(0.0);
                (0..4).map(|k| t + k as f64 * FRAC_PI_2).chain((0..4).map(|k| t + (k as f64 + 0.5) * FRAC_PI_2)).collect()
            }
        }
    }

    /// Whether the shape can lie across a strip of this width in some allowed direction.
    pub fn fits(&self, w: f64) -> bool {
        self.lowest(w).is_some()
    }

    /// The least length of strip it can take.
    fn lowest(&self, w: f64) -> Option<f64> {
        let many;
        let a: &[f64] = match &self.turns {
            Turns::Only(v) => v,
            Turns::Free => {
                many = self.flat_angles().into_iter().flat_map(|t| [t, t + FRAC_PI_2]).chain((0..180).map(|d| (d as f64).to_radians())).collect::<Vec<_>>();
                &many
            }
        };
        a.iter().map(|&t| self.span(t)).filter(|(lo, hi)| hi[0] - lo[0] <= w + 1e-6).map(|(lo, hi)| hi[1] - lo[1]).min_by(|a, b| a.total_cmp(b))
    }
}

/// How deep two placed shapes are in each other; 0 when they are free of each other.
fn overlap(p: &Shape, t: &Turned, x: V2, q: &Shape, u: &Turned, y: V2) -> f64 {
    let d = [y[0] - x[0], y[1] - x[1]];
    let pad = p.pad + q.pad;
    let lo = [t.lo[0].max(u.lo[0] + d[0]) - pad, t.lo[1].max(u.lo[1] + d[1]) - pad];
    let hi = [t.hi[0].min(u.hi[0] + d[0]) + pad, t.hi[1].min(u.hi[1] + d[1]) + pad];
    if lo[0] >= hi[0] || lo[1] >= hi[1] {
        return 0.0;
    }
    let e = 0.01 * p.size.max(q.size);
    let (mut sum, mut deep) = (0.0, false);
    for &(a, ra) in &t.discs {
        for &(b, rb) in &u.discs {
            let s = ra + rb - ((b[0] + d[0] - a[0]).powi(2) + (b[1] + d[1] - a[1]).powi(2)).sqrt();
            deep |= s > 1e-9;
            sum += if s >= e { s } else { e * e / (2.0 * e - s) } * ra.min(rb).max(1e-3);
        }
    }
    if !deep && !lines_meet(p, t, q, u, d, lo, hi) {
        let (a, b) = (t.pts[0], u.pts[0]);
        if !inside(&u.pts, &q.edges, [a[0] - d[0], a[1] - d[1]]) && !inside(&t.pts, &p.edges, [b[0] + d[0], b[1] + d[1]]) {
            return 0.0;
        }
    }
    sum.sqrt() * (p.weight * q.weight).sqrt()
}

/// Whether the outlines cross, looking only inside the box both share.
fn lines_meet(p: &Shape, t: &Turned, q: &Shape, u: &Turned, d: V2, lo: V2, hi: V2) -> bool {
    let near = |a: V2, b: V2| a[0].min(b[0]) <= hi[0] && a[0].max(b[0]) >= lo[0] && a[1].min(b[1]) <= hi[1] && a[1].max(b[1]) >= lo[1];
    let mut list = [([0.0; 2], [0.0; 2]); 256];
    let mut n = 0;
    for &(i, j) in &q.edges {
        let (a, b) = (u.pts[i as usize], u.pts[j as usize]);
        let (a, b) = ([a[0] + d[0], a[1] + d[1]], [b[0] + d[0], b[1] + d[1]]);
        if near(a, b) && n < list.len() {
            list[n] = (a, b);
            n += 1;
        }
    }
    if n == 0 {
        return false;
    }
    p.edges.iter().any(|&(i, j)| {
        let (a, b) = (t.pts[i as usize], t.pts[j as usize]);
        near(a, b)
            && list[..n].iter().any(|&(c, e)| {
                a[0].min(b[0]) <= c[0].max(e[0]) && c[0].min(e[0]) <= a[0].max(b[0]) && a[1].min(b[1]) <= c[1].max(e[1]) && c[1].min(e[1]) <= a[1].max(b[1]) && segs_cross(a, b, c, e)
            })
    })
}

/// Shapes being laid out: the first `moving` ones may move, the others stay.
struct Table<'a> {
    shapes: &'a [Shape],
    moving: usize,
    w: f64,
    /// no layout can be shorter
    floor: f64,
}

type Layout = Vec<Option<Spot>>;

impl Table<'_> {
    fn free(&self, l: &Layout, i: usize, t: &Turned, at: V2) -> bool {
        l.iter().enumerate().all(|(j, s)| j == i || s.as_ref().is_none_or(|s| overlap(&self.shapes[i], t, at, &self.shapes[j], &s.t, s.at) == 0.0))
    }

    fn length(l: &Layout) -> f64 {
        l.iter().flatten().map(|s| s.at[1] + s.t.hi[1]).fold(0.0, f64::max)
    }

    /// None when shape `i` is free there, else how far to go right to get past what it hits.
    fn blocked(&self, l: &Layout, i: usize, t: &Turned, at: V2) -> Option<f64> {
        let mut far: Option<f64> = None;
        for (j, s) in l.iter().enumerate() {
            let Some(s) = s.as_ref().filter(|_| j != i) else { continue };
            if overlap(&self.shapes[i], t, at, &self.shapes[j], &s.t, s.at) == 0.0 {
                continue;
            }
            let f = far.get_or_insert(0.0);
            let d = [s.at[0] - at[0], s.at[1] - at[1]];
            for &(a, ra) in &t.discs {
                for &(b, rb) in &s.t.discs {
                    let (dx, dy, r) = (b[0] + d[0] - a[0], b[1] + d[1] - a[1], ra + rb);
                    if dx * dx + dy * dy < r * r {
                        *f = f.max(dx + (r * r - dy * dy).sqrt());
                    }
                }
            }
        }
        far
    }

    /// Push a free shape up the strip and to the left until it touches something.
    fn slide(&self, l: &Layout, i: usize, t: &Turned, mut at: V2) -> V2 {
        let r = std::f64::consts::FRAC_1_SQRT_2;
        for _ in 0..8 {
            let was = at;
            for d in [[0.0, -1.0], [-r, -r], [r, -r], [-1.0, 0.0]] {
                let mut step = 6.0;
                while step > 0.004 {
                    let to = [at[0] + d[0] * step, at[1] + d[1] * step];
                    let ok = to[0] + t.lo[0] >= 0.0 && to[0] + t.hi[0] <= self.w + 1e-9 && to[1] + t.lo[1] >= 0.0;
                    if ok && self.free(l, i, t, to) {
                        at = to;
                    } else {
                        step *= 0.5;
                    }
                }
            }
            if dist(was, at) < 0.01 {
                break;
            }
        }
        at
    }

    /// Lay shape `i` in the highest free place.
    fn drop_in(&self, l: &mut Layout, i: usize) {
        let p = &self.shapes[i];
        let end = Self::length(l);
        let mut best: Option<(f64, Spot)> = None;
        for a in p.angles() {
            let t = p.turned(a);
            let (bw, bh) = (t.hi[0] - t.lo[0], t.hi[1] - t.lo[1]);
            if bw > self.w + 1e-6 {
                continue;
            }
            let step = (bw.min(bh) / 10.0).clamp(0.25, 3.0);
            let (x0, x1) = (-t.lo[0], (self.w - t.hi[0]).max(-t.lo[0]));
            let mut y = -t.lo[1];
            loop {
                if best.as_ref().is_some_and(|b| y + t.hi[1] >= b.0 + step) {
                    break;
                }
                let mut x = x0;
                let hit = loop {
                    match self.blocked(l, i, &t, [x, y]) {
                        None => break Some([x, y]),
                        Some(_) if x >= x1 => break None,
                        Some(d) => x = (x + d.max(step)).min(x1),
                    }
                };
                if let Some(at) = hit {
                    let at = self.slide(l, i, &t, at);
                    let key = at[1] + t.hi[1] + 1e-3 * (at[0] + t.lo[0]);
                    if best.as_ref().is_none_or(|b| key < b.0) {
                        best = Some((key, Spot { t, at }));
                    }
                    break;
                }
                y += step;
                if y + t.lo[1] > end + 2.0 * p.pad + 2.0 * step {
                    break; // below everything: cannot happen unless a shape is broken
                }
            }
        }
        l[i] = Some(best.map(|b| b.1).unwrap_or_else(|| {
            let t = p.turned(p.angles().first().copied().unwrap_or(0.0));
            let at = [-t.lo[0], end + 2.0 * p.pad + 0.1 - t.lo[1]];
            Spot { t, at }
        }));
    }

    fn first(&self, still: &Layout, order: &[usize]) -> Layout {
        let mut l = still.clone();
        for &i in order {
            self.drop_in(&mut l, i);
        }
        l
    }

    /// Slide every piece up and left, the highest first.
    fn settle(&self, l: &mut Layout) {
        let mut order: Vec<usize> = (0..self.moving).collect();
        let top = |l: &Layout, i: usize| l[i].as_ref().map_or(0.0, |s| s.at[1] + s.t.lo[1]);
        order.sort_by(|&a, &b| top(l, a).total_cmp(&top(l, b)));
        for i in order {
            if let Some(s) = l[i].take() {
                let at = self.slide(l, i, &s.t, s.at);
                l[i] = Some(Spot { t: s.t, at });
            }
        }
    }

    fn clamp(&self, t: &Turned, at: V2, len: f64) -> V2 {
        let c = |v: f64, lo: f64, hi: f64| if hi >= lo { v.clamp(lo, hi) } else { lo };
        [c(at[0], -t.lo[0], self.w - t.hi[0]), c(at[1], -t.lo[1], len - t.hi[1])]
    }

    /// Get rid of all overlaps inside a strip `len` long. True when it worked, else the layout is
    /// the nearest miss. `patience`: rounds without progress before it gives up.
    fn separate(&self, l: &mut [Spot], len: f64, rng: &mut Rng, patience: usize, over: &dyn Fn() -> bool) -> bool {
        let n = l.len();
        let cost = |l: &[Spot], w: &[f64], i: usize, t: &Turned, at: V2, limit: f64| {
            let mut s = 0.0;
            for (j, o) in l.iter().enumerate() {
                if j != i {
                    s += w[i * n + j] * overlap(&self.shapes[i], t, at, &self.shapes[j], &o.t, o.at);
                    if s > limit {
                        return f64::MAX;
                    }
                }
            }
            s
        };
        for (i, s) in l.iter_mut().enumerate().take(self.moving) {
            if s.t.hi[1] - s.t.lo[1] > len + 1e-9 {
                // too tall this way now: the direction that fits best
                let a = self.shapes[i].flat_angles().into_iter().flat_map(|t| [t, t + FRAC_PI_2]).find(|&a| {
                    let (lo, hi) = self.shapes[i].span(a);
                    hi[0] - lo[0] <= self.w && hi[1] - lo[1] <= len
                });
                match (&self.shapes[i].turns, a) {
                    (Turns::Free, Some(a)) => s.t = self.shapes[i].turned(a),
                    _ => return false,
                }
            }
            s.at = self.clamp(&s.t, s.at, len);
        }
        let mut wt = vec![1.0f64; n * n];
        let mut loss = vec![0.0f64; n * n];
        for i in 0..n {
            for j in i + 1..n {
                let v = if i >= self.moving { 0.0 } else { overlap(&self.shapes[i], &l[i].t, l[i].at, &self.shapes[j], &l[j].t, l[j].at) };
                loss[i * n + j] = v;
                loss[j * n + i] = v;
            }
        }
        let (mut best, mut stuck) = (f64::MAX, 0);
        let mut near = l.to_vec();
        loop {
            let mut todo: Vec<usize> = (0..self.moving).filter(|&i| loss[i * n..(i + 1) * n].iter().any(|&v| v > 0.0)).collect();
            if todo.is_empty() {
                return true;
            }
            for k in (1..todo.len()).rev() {
                todo.swap(k, rng.below(k + 1));
            }
            for i in todo {
                if over() {
                    return false;
                }
                if loss[i * n..(i + 1) * n].iter().all(|&v| v == 0.0) {
                    continue;
                }
                let p = &self.shapes[i];
                let now = cost(l, &wt, i, &l[i].t, l[i].at, f64::MAX);
                // places near where it is and all over the strip; the best two are refined
                let mut top: Vec<(f64, Spot)> = vec![(now, l[i].clone())];
                for k in 0..24 {
                    let close = k < 6;
                    let a = match &p.turns {
                        Turns::Only(v) => v[rng.below(v.len())],
                        Turns::Free if close => l[i].t.a + if k % 2 == 0 { 0.0 } else { rng.both() * 0.25 },
                        Turns::Free => match k % 4 {
                            0 => l[i].t.a,
                            1 => l[i].t.a + (1 + rng.below(3)) as f64 * FRAC_PI_2,
                            _ => rng.next() * TAU,
                        },
                    };
                    let t = if a == l[i].t.a { l[i].t.clone() } else { p.turned(a) };
                    if t.hi[0] - t.lo[0] > self.w || t.hi[1] - t.lo[1] > len {
                        continue;
                    }
                    let at = if close {
                        let r = 0.2 * p.size;
                        self.clamp(&t, [l[i].at[0] + rng.both() * r, l[i].at[1] + rng.both() * r], len)
                    } else {
                        [-t.lo[0] + rng.next() * (self.w - t.hi[0] + t.lo[0]), -t.lo[1] + rng.next() * (len - t.hi[1] + t.lo[1])]
                    };
                    let limit = if top.len() < 2 { f64::MAX } else { top[1].0 };
                    let c = cost(l, &wt, i, &t, at, limit);
                    if c < limit {
                        let k = top.partition_point(|x| x.0 <= c);
                        top.insert(k, (c, Spot { t, at }));
                        top.truncate(2);
                    }
                }
                let mut won: Option<(f64, Spot)> = None;
                for (c, s) in top {
                    let (mut c, mut s) = (c, s);
                    let mut step = [p.size * 0.03, p.size * 0.03, 0.05];
                    while c > 0.0 && (step[0].max(step[1]) > 0.008 || step[2] > 0.0015 && matches!(p.turns, Turns::Free)) {
                        let kind = rng.below(if matches!(p.turns, Turns::Free) { 5 } else { 4 });
                        let mut better = false;
                        for sg in [1.0, -1.0] {
                            let d = match kind {
                                0 => [step[0], 0.0],
                                1 => [0.0, step[1]],
                                2 => [step[0], step[1]],
                                3 => [step[0], -step[1]],
                                _ => [0.0, 0.0],
                            };
                            let turned;
                            let mut at = [s.at[0] + sg * d[0], s.at[1] + sg * d[1]];
                            let t = if kind == 4 {
                                turned = p.turned(s.t.a + sg * step[2]);
                                if turned.hi[0] - turned.lo[0] > self.w || turned.hi[1] - turned.lo[1] > len {
                                    continue;
                                }
                                // turn about its middle, not about its origin
                                let m = |t: &Turned, k: usize| (t.lo[k] + t.hi[k]) * 0.5;
                                at = [at[0] + m(&s.t, 0) - m(&turned, 0), at[1] + m(&s.t, 1) - m(&turned, 1)];
                                &turned
                            } else {
                                &s.t
                            };
                            let at = self.clamp(t, at, len);
                            let v = cost(l, &wt, i, t, at, c);
                            if v < c {
                                let t = if kind == 4 { Some(t.clone()) } else { None };
                                c = v;
                                s.at = at;
                                if let Some(t) = t {
                                    s.t = t;
                                }
                                better = true;
                                break;
                            }
                        }
                        let f = if better { 1.15 } else { 0.55 };
                        match kind {
                            0 => step[0] *= f,
                            1 => step[1] *= f,
                            4 => step[2] *= f,
                            _ => {
                                step[0] *= f.sqrt();
                                step[1] *= f.sqrt();
                            }
                        }
                    }
                    if won.as_ref().is_none_or(|w| c < w.0) {
                        won = Some((c, s));
                    }
                    if c == 0.0 {
                        break;
                    }
                }
                if let Some((c, s)) = won {
                    if c < now {
                        l[i] = s;
                        for j in (0..n).filter(|&j| j != i) {
                            let v = overlap(p, &l[i].t, l[i].at, &self.shapes[j], &l[j].t, l[j].at);
                            loss[i * n + j] = v;
                            loss[j * n + i] = v;
                        }
                    }
                }
            }
            let total: f64 = loss.iter().sum();
            if total < best {
                stuck = if total < best * 0.98 { 0 } else { stuck + 1 };
                best = total;
                near.clone_from_slice(l);
            } else {
                stuck += 1;
                if stuck > patience {
                    l.clone_from_slice(&near);
                    return false;
                }
            }
            // pairs that stay in each other weigh more and more
            let most = loss.iter().copied().fold(1e-12, f64::max);
            for (w, v) in wt.iter_mut().zip(&loss) {
                *w = if *v > 0.0 { *w * (1.05 + 0.25 * v / most) } else { (*w * 0.98).max(1.0) };
            }
        }
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).saturating_sub(2).clamp(1, 12)
}

/// Layouts with the pieces laid in different orders, the shortest first.
fn firsts(tb: &Table, still: &Layout, many: bool) -> Vec<(f64, Layout)> {
    let m = tb.moving;
    let box_of = |i: usize| {
        let (lo, hi) = tb.shapes[i].span(tb.shapes[i].angles()[0]);
        [hi[0] - lo[0], hi[1] - lo[1]]
    };
    let boxes: Vec<V2> = (0..m).map(box_of).collect();
    let keys: [&dyn Fn(usize) -> f64; 5] = [&|i| tb.shapes[i].area, &|i| boxes[i][1], &|i| boxes[i][0], &|i| tb.shapes[i].size, &|i| boxes[i][0] * boxes[i][1]];
    let mut orders: Vec<Vec<usize>> = Vec::new();
    for key in keys {
        let mut o: Vec<usize> = (0..m).collect();
        o.sort_by(|&a, &b| key(b).total_cmp(&key(a)));
        if !orders.contains(&o) {
            orders.push(o);
        }
    }
    if many {
        let mut rng = Rng::new(7);
        for _ in 0..7 {
            let mut o: Vec<(f64, usize)> = (0..m).map(|i| (tb.shapes[i].area * (0.5 + rng.next()), i)).collect();
            o.sort_by(|a, b| b.0.total_cmp(&a.0));
            orders.push(o.into_iter().map(|x| x.1).collect());
        }
    }
    let mut out: Vec<(f64, Layout)> = Vec::new();
    for part in orders.chunks(threads()) {
        std::thread::scope(|sc| {
            let hs: Vec<_> = part.iter().map(|o| sc.spawn(move || tb.first(still, o))).collect();
            out.extend(hs.into_iter().filter_map(|h| h.join().ok()).map(|l| (Table::length(&l), l)));
        });
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn table<'a>(all: &'a [Shape], moving: usize, w: f64, still: &[Pose]) -> (Table<'a>, Layout) {
    let mut l: Layout = vec![None; moving];
    l.extend(still.iter().zip(&all[moving..]).map(|(p, s)| Some(Spot { t: s.turned(p.a), at: p.at })));
    let area: f64 = all.iter().map(|s| s.area).sum();
    let floor = all[..moving].iter().filter_map(|s| s.lowest(w)).fold(Table::length(&l), f64::max);
    // (a still piece may hang over the side: then the area says nothing)
    let floor = if moving == all.len() { floor.max(area / (w + HAIR) * 0.97) } else { floor };
    (Table { shapes: all, moving, w, floor }, l)
}

fn poses(l: &Layout, moving: usize) -> Vec<Pose> {
    l[..moving].iter().flatten().map(|s| Pose { a: s.t.a, at: s.at }).collect()
}

fn full(l: &Layout) -> Vec<Spot> {
    l.iter().flatten().cloned().collect()
}

/// Take length out of a layout at some place across the strip.
fn shorten(l: &mut [Spot], moving: usize, goal: f64, rng: &mut Rng) {
    let old = l.iter().map(|s| s.at[1] + s.t.hi[1]).fold(0.0, f64::max);
    let cut = rng.next() * old;
    for s in l[..moving].iter_mut() {
        if s.at[1] + (s.t.lo[1] + s.t.hi[1]) * 0.5 > cut {
            s.at[1] -= old - goal;
        }
    }
}

/// Shake a layout: two pieces trade places.
fn trade(l: &mut [Spot], moving: usize, rng: &mut Rng) {
    let (a, b) = (rng.below(moving), rng.below(moving));
    let mid = |s: &Spot| [s.at[0] + (s.t.lo[0] + s.t.hi[0]) * 0.5, s.at[1] + (s.t.lo[1] + s.t.hi[1]) * 0.5];
    let (ma, mb) = (mid(&l[a]), mid(&l[b]));
    let d = [mb[0] - ma[0], mb[1] - ma[1]];
    if a != b {
        l[a].at = [l[a].at[0] + d[0], l[a].at[1] + d[1]];
        l[b].at = [l[b].at[0] - d[0], l[b].at[1] - d[1]];
    }
}

/// Lay `shapes` on a strip `w` wide around the `still` ones, taking as little length as possible.
/// `from`: where they lie now, used as one of the starts. Every shape must fit across the strip.
pub fn pack(shapes: &[Shape], still: &[(Shape, Pose)], w: f64, from: Option<&[Pose]>, eff: &Effort) -> Vec<Pose> {
    let m = shapes.len();
    if m == 0 {
        return Vec::new();
    }
    let all: Vec<Shape> = shapes.iter().chain(still.iter().map(|s| &s.0)).cloned().collect();
    let at: Vec<Pose> = still.iter().map(|s| s.1).collect();
    let (tb, base) = table(&all, m, w, &at);
    let hard = !eff.time.is_zero();
    let t0 = Instant::now();
    let mut starts = firsts(&tb, &base, hard);
    if !hard {
        return poses(&starts[0].1, m);
    }
    // the layout the person has now, when it is tighter
    if let Some(from) = from {
        let mut l: Vec<Spot> = from.iter().zip(shapes).map(|(p, s)| Spot { t: s.turned(p.a), at: p.at }).collect();
        l.extend(base.iter().flatten().cloned());
        let len = l.iter().map(|s| s.at[1] + s.t.hi[1]).fold(0.0, f64::max);
        let until = t0.elapsed() + eff.time / 6;
        if len < starts[0].0 && tb.separate(&mut l, len, &mut Rng::new(3), 60, &|| t0.elapsed() > until || eff.stop.load(Ordering::Relaxed)) {
            starts.insert(0, (len, l.into_iter().map(Some).collect()));
        }
    }
    (eff.note)(starts[0].0);
    // (length, layout, when it was found)
    let rough: Vec<Shape> = all.iter().map(|s| s.rough()).collect();
    let rb = Table { shapes: &rough, moving: m, w, floor: tb.floor };
    let best = Mutex::new((starts[0].0, starts[0].1.clone(), t0.elapsed()));
    let done = AtomicBool::new(false);
    let over = || {
        if done.load(Ordering::Relaxed) || eff.stop.load(Ordering::Relaxed) {
            return true;
        }
        t0.elapsed() > eff.time
    };
    std::thread::scope(|sc| {
        for k in 0..threads() {
            let (tb, rb, best, over, done, eff, starts, t0) = (&tb, &rb, &best, &over, &done, &eff, &starts, &t0);
            sc.spawn(move || {
                let mut rng = Rng::new(11 + 97 * k as u64);
                let len_of = |l: &[Spot]| l.iter().map(|s| s.at[1] + s.t.hi[1]).fold(0.0, f64::max);
                // one try: the layout becomes `goal` long, or stays the nearest miss
                let attempt = |l: &mut Vec<Spot>, goal: f64, exact: bool, patience: usize, rng: &mut Rng| -> Option<f64> {
                    let with = if exact { tb } else { rb };
                    for (s, p) in l.iter_mut().zip(with.shapes) {
                        s.t = p.turned(s.t.a);
                    }
                    let ok = with.separate(l, goal, rng, patience, over);
                    for (s, p) in l.iter_mut().zip(tb.shapes) {
                        s.t = p.turned(s.t.a);
                    }
                    if !ok {
                        return None;
                    }
                    let mut n: Layout = l.drain(..).map(Some).collect();
                    tb.settle(&mut n);
                    *l = full(&n);
                    let got = Table::length(&n);
                    let mut b = best.lock().unwrap();
                    if got < b.0 - 1e-6 {
                        *b = (got, n, if got < b.0 - 0.01 { t0.elapsed() } else { b.2 });
                        (eff.note)(got);
                    }
                    Some(got)
                };
                let stop = |found: Duration, len: f64| {
                    if len <= tb.floor + 0.02 || t0.elapsed() > found + eff.time.mul_f64(0.5) {
                        done.store(true, Ordering::Relaxed);
                    }
                };
                // each thread goes its own way first
                let mut own = full(&starts[k % starts.len()].1);
                let mut own_len = len_of(&own);
                let mut l = own.clone();
                let (mut rate, mut fails) = ([0.04, 0.025, 0.015, 0.03][k % 4], 0);
                while !over() && t0.elapsed() < eff.time.mul_f64(0.65) {
                    let (len, found) = {
                        let b = best.lock().unwrap();
                        (b.0, b.2)
                    };
                    stop(found, len);
                    let goal = (own_len * (1.0 - rate)).max(tb.floor);
                    if fails == 0 {
                        shorten(&mut l, tb.moving, goal, &mut rng);
                    } else {
                        trade(&mut l, tb.moving, &mut rng);
                    }
                    if let Some(got) = attempt(&mut l, goal, false, 200, &mut rng) {
                        (own, own_len, fails) = (l.clone(), got.min(own_len), 0);
                        continue;
                    }
                    fails += 1;
                    if fails == 5 {
                        (l, fails) = (own.clone(), 0);
                        rate = (rate * 0.5).max(0.004);
                        if own_len > len * 1.02 {
                            // far behind: go on from the best one
                            own = full(&best.lock().unwrap().1);
                            (l, own_len, rate) = (own.clone(), len, 0.02);
                        }
                    }
                }
                // then all squeeze the best one
                let base_rate = [0.01, 0.005, 0.0025, 0.0012][k % 4];
                let (mut rate, mut fails) = (base_rate, 0);
                while !over() {
                    let (len, mut l, found) = {
                        let b = best.lock().unwrap();
                        (b.0, full(&b.1), b.2)
                    };
                    stop(found, len);
                    let goal = (len * (1.0 - rate)).max(tb.floor);
                    shorten(&mut l, tb.moving, goal, &mut rng);
                    if fails > 1 && rng.next() < 0.5 {
                        trade(&mut l, tb.moving, &mut rng);
                    }
                    if attempt(&mut l, goal, true, 100, &mut rng).is_some() {
                        fails = 0;
                    } else {
                        fails += 1;
                        rate = if fails % 6 == 0 { base_rate } else { (rate * 0.6).max(0.0004) };
                    }
                }
            });
        }
    });
    let (_, mut l, _) = best.into_inner().unwrap();
    tb.settle(&mut l);
    poses(&l, m)
}

/// Lay `shapes` inside a rectangle, around the `still` ones. None when it did not work out in time.
pub fn fit(shapes: &[Shape], still: &[(Shape, Pose)], w: f64, len: f64, eff: &Effort) -> Option<Vec<Pose>> {
    let m = shapes.len();
    let all: Vec<Shape> = shapes.iter().chain(still.iter().map(|s| &s.0)).cloned().collect();
    let at: Vec<Pose> = still.iter().map(|s| s.1).collect();
    let (tb, base) = table(&all, m, w, &at);
    if tb.floor > len + 1e-6 || shapes.iter().any(|s| !s.fits(w)) {
        return None;
    }
    let t0 = Instant::now();
    let starts = firsts(&tb, &base, true);
    if starts[0].0 <= len {
        return Some(poses(&starts[0].1, m));
    }
    let found: Mutex<Option<Layout>> = Mutex::new(None);
    let done = AtomicBool::new(false);
    let over = || done.load(Ordering::Relaxed) || eff.stop.load(Ordering::Relaxed) || t0.elapsed() > eff.time;
    std::thread::scope(|sc| {
        for k in 0..threads() {
            let (tb, found, over, done, starts) = (&tb, &found, &over, &done, &starts);
            sc.spawn(move || {
                let mut rng = Rng::new(5 + 131 * k as u64);
                let mut n = k;
                while !over() {
                    let (old, l) = &starts[n % starts.len()];
                    let mut l = full(l);
                    // squeeze the whole layout into the rectangle
                    for s in l[..tb.moving].iter_mut() {
                        s.at[1] *= len / old;
                    }
                    if tb.separate(&mut l, len, &mut rng, 200, over) {
                        *found.lock().unwrap() = Some(l.into_iter().map(Some).collect());
                        done.store(true, Ordering::Relaxed);
                    }
                    n += 1;
                }
            });
        }
    });
    let mut l = found.into_inner().unwrap()?;
    tb.settle(&mut l);
    Some(poses(&l, m))
}

/// Offset a closed loop outward (material on the left, so outward is the right side).
/// Sharp outside corners are bevelled so the cut line never shoots far out. `ds[i]`: distance for
/// the side from point i to the next one.
fn offset_loop(pts: &[V2], ds: &[f64]) -> Vec<V2> {
    let n = pts.len();
    if n < 3 || ds.iter().all(|d| *d <= 0.0) {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(n + 8);
    for i in 0..n {
        let p0 = pts[(i + n - 1) % n];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % n];
        let n0 = right_normal(p0, p1);
        let n1 = right_normal(p1, p2);
        let (d0, d) = (ds[(i + n - 1) % n].max(0.0), ds[i].max(0.0));
        if (d0 - d).abs() > 1e-9 {
            // the allowance changes here: where the two cut lines meet, or a step between them
            let det = n0[0] * n1[1] - n0[1] * n1[0];
            let x = [(d0 * n1[1] - d * n0[1]) / det, (n0[0] * d - n1[0] * d0) / det];
            if det.abs() > 0.3 && x[0].hypot(x[1]) < 1.6 * d0.max(d) {
                out.push([p1[0] + x[0], p1[1] + x[1]]);
            } else {
                out.push([p1[0] + n0[0] * d0, p1[1] + n0[1] * d0]);
                out.push([p1[0] + n1[0] * d, p1[1] + n1[1] * d]);
            }
            continue;
        }
        let mut m = [n0[0] + n1[0], n0[1] + n1[1]];
        let ml = (m[0] * m[0] + m[1] * m[1]).sqrt();
        if ml < 1e-9 {
            m = n1;
        } else {
            m = [m[0] / ml, m[1] / ml];
        }
        let cosv = m[0] * n1[0] + m[1] * n1[1];
        if cosv < 0.7 {
            // bevel: two points, each at exactly d
            out.push([p1[0] + n0[0] * d, p1[1] + n0[1] * d]);
            out.push([p1[0] + n1[0] * d, p1[1] + n1[1] * d]);
        } else {
            out.push([p1[0] + m[0] * d / cosv, p1[1] + m[1] * d / cosv]);
        }
    }
    out
}

fn right_normal(a: V2, b: V2) -> V2 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l = (dx * dx + dy * dy).sqrt().max(1e-12);
    [dy / l, -dx / l]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effort(ms: u64) -> Effort<'static> {
        Effort { time: Duration::from_millis(ms), stop: &NEVER, note: &|_| {} }
    }

    /// Smooth lobed outlines, like the flat pieces of a fur suit.
    fn blobs(n: usize) -> Vec<Vec<V2>> {
        let mut r = Rng::new(42);
        (0..n)
            .map(|_| {
                let (a, b, lobes, deep, ph) = (6.0 + 14.0 * r.next(), 5.0 + 9.0 * r.next(), 2 + r.below(4), 0.1 + 0.3 * r.next(), r.next() * TAU);
                (0..120)
                    .map(|k| {
                        let t = k as f64 / 120.0 * TAU;
                        let q = 1.0 + deep * (lobes as f64 * t + ph).sin();
                        [a * q * t.cos(), b * q * t.sin()]
                    })
                    .collect()
            })
            .collect()
    }

    /// A 100 x 60 rectangle cut into pieces along wavy lines: a layout without waste exists.
    fn jigsaw(nx: usize, ny: usize) -> Vec<Vec<Vec<V2>>> {
        let (w, h) = (100.0 / nx as f64, 60.0 / ny as f64);
        let r = std::cell::RefCell::new(Rng::new(9));
        let node: Vec<Vec<V2>> = (0..=ny)
            .map(|j| {
                (0..=nx)
                    .map(|i| {
                        let mut r = r.borrow_mut();
                        let (a, b) = (r.both() * 0.25 * w, r.both() * 0.25 * h);
                        [i as f64 * w + if i % nx == 0 { 0.0 } else { a }, j as f64 * h + if j % ny == 0 { 0.0 } else { b }]
                    })
                    .collect()
            })
            .collect();
        let line = |a: V2, b: V2, edge: bool| -> Vec<V2> {
            let bow = if edge { 0.0 } else { r.borrow_mut().both() * 0.22 };
            (0..12)
                .map(|k| {
                    let t = k as f64 / 12.0;
                    let s = bow * (t * TAU * 0.5).sin();
                    [a[0] + (b[0] - a[0]) * t - (b[1] - a[1]) * s, a[1] + (b[1] - a[1]) * t + (b[0] - a[0]) * s]
                })
                .collect()
        };
        let back = |v: &Vec<V2>, end: V2| -> Vec<V2> { std::iter::once(end).chain(v[1..].iter().rev().copied()).collect() };
        let hz: Vec<Vec<Vec<V2>>> = (0..=ny).map(|j| (0..nx).map(|i| line(node[j][i], node[j][i + 1], j % ny == 0)).collect()).collect();
        let vt: Vec<Vec<Vec<V2>>> = (0..ny).map(|j| (0..=nx).map(|i| line(node[j][i], node[j + 1][i], i % nx == 0)).collect()).collect();
        (0..ny)
            .flat_map(|j| (0..nx).map(move |i| (i, j)))
            .map(|(i, j)| {
                let mut p = hz[j][i].clone();
                p.extend(&vt[j][i + 1]);
                p.extend(back(&hz[j + 1][i], node[j + 1][i + 1]));
                p.extend(back(&vt[j][i], node[j + 1][i]));
                vec![p]
            })
            .collect()
    }

    #[test]
    #[ignore = "a long look at how tight it gets"]
    fn how_tight() {
        let ms: u64 = std::env::var("NEST_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(5000);
        let lobes: Vec<Vec<Vec<V2>>> = blobs(24).into_iter().map(|b| vec![b]).collect();
        for (name, p, w) in [("lobes", lobes, 120.0), ("jigsaw 12", jigsaw(4, 3), 100.1), ("jigsaw 30", jigsaw(6, 5), 100.1)] {
            let area: f64 = p.iter().map(|l| signed_area(&l[0])).sum();
            for free in [false, true] {
                let (a, b) = (run(&p, w, free, 0), run(&p, w, free, ms));
                eprintln!("{name} free={free}: first {a:.1} ({:.0}%), then {b:.1} ({:.0}%)", area / a / w * 100.0, area / b / w * 100.0);
            }
        }
    }

    /// Lay them out, check them with their full outlines, and give the length they take.
    fn run(pieces: &[Vec<Vec<V2>>], w: f64, free: bool, ms: u64) -> f64 {
        let shapes: Vec<Shape> = pieces.iter().map(|l| Shape::new(l, 0.0, if free { Turns::Free } else { Turns::Only(vec![0.0]) })).collect();
        let to = pack(&shapes, &[], w, None, &effort(ms));
        let put: Vec<Vec<Vec<V2>>> = pieces
            .iter()
            .zip(&to)
            .map(|(l, p)| {
                let (s, c) = p.a.sin_cos();
                l.iter().map(|l| l.iter().map(|q| [c * q[0] - s * q[1] + p.at[0], s * q[0] + c * q[1] + p.at[1]]).collect()).collect()
            })
            .collect();
        for (i, a) in put.iter().enumerate() {
            for q in &a[0] {
                assert!(q[0] >= -1e-6 && q[0] <= w + 1e-6 && q[1] >= -1e-6, "{q:?}");
            }
            for b in &put[i + 1..] {
                let ring = |l: &[Vec<V2>]| l.iter().flat_map(|l| (0..l.len()).map(move |k| (l[k], l[(k + 1) % l.len()]))).collect::<Vec<_>>();
                let (ea, eb) = (ring(a), ring(b));
                assert!(!ea.iter().any(|x| eb.iter().any(|y| segs_cross(x.0, x.1, y.0, y.1))));
            }
        }
        put.iter().flat_map(|l| l[0].iter()).map(|p| p[1]).fold(0.0, f64::max)
    }

    #[test]
    fn simple_outlines_hold_the_real_ones() {
        for b in blobs(30) {
            let s = simplify(&b, TOL);
            assert!(s.len() < b.len());
            let e: Vec<(u16, u16)> = (0..s.len()).map(|i| (i as u16, ((i + 1) % s.len()) as u16)).collect();
            for p in &b {
                let d = e.iter().map(|&(i, j)| seg_dist(*p, s[i as usize], s[j as usize])).fold(f64::MAX, f64::min);
                assert!(inside(&s, &e, *p) || d < 1e-9);
            }
            assert!(signed_area(&s) - signed_area(&b) < 1.5 * TOL * 80.0);
        }
    }

    #[test]
    fn triangles_lie_head_to_tail() {
        // eight triangles 10 wide and 10 high on 45 cm: two rows as boxes, one row when they turn
        let t = vec![vec![[0.0, 0.0], [10.0, 0.0], [5.0, 10.0]]];
        let l = run(&vec![t; 8], 45.3, true, 1500);
        eprintln!("triangles {l:.2}");
        assert!(l < 10.3, "{l}");
    }

    #[test]
    fn notched_pieces_fill_each_other() {
        // an L and its other half make a square, without turning
        let a = vec![vec![[0.0, 0.0], [20.0, 0.0], [20.0, 6.0], [6.0, 6.0], [6.0, 20.0], [0.0, 20.0]]];
        let b = vec![vec![[0.0, 0.0], [13.8, 0.0], [13.8, 13.8], [0.0, 13.8]]];
        let l = run(&[a, b], 20.1, false, 800);
        eprintln!("notch {l:.2}");
        assert!(l < 20.2, "{l}");
    }

    #[test]
    fn small_pieces_go_in_holes() {
        let sq = |r: f64| vec![[-r, -r], [r, -r], [r, r], [-r, r]];
        let mut hole = sq(10.0);
        hole.reverse();
        let l = run(&[vec![sq(15.0), hole], vec![sq(8.0)]], 31.0, false, 0);
        eprintln!("hole {l:.2}");
        assert!(l < 30.01, "{l}");
    }

    #[test]
    fn curvy_pieces_lie_tight() {
        let p: Vec<Vec<Vec<V2>>> = blobs(24).into_iter().map(|b| vec![b]).collect();
        let area: f64 = p.iter().map(|l| signed_area(&l[0])).sum();
        for free in [false, true] {
            let t = Instant::now();
            let first = run(&p, 120.0, free, 0);
            let quick = t.elapsed();
            let last = run(&p, 120.0, free, 1500);
            eprintln!("free={free}: {first:.1} cm in {quick:.0?}, then {last:.1} cm");
            assert!(last <= first && area / last / 120.0 > 0.68);
        }
    }
}
