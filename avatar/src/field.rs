//! Signed-distance building blocks and a fast mesher for them.
//!
//! The avatar is one smooth solid: lofts (torso, neck, head, arms, legs) and small round shapes
//! (hands, feet, face, ...) melted together. `mesh_field` turns such a solid into a closed quad
//! mesh. Distances are approximate but keep the right sign, which is all the mesher needs.

use crate::geom::*;
use std::f32::consts::{PI, TAU};

/// Angular samples of a loft.
pub const NA: usize = 96;

/// Smooth union: melts two distances together over a width of about `k` cm.
#[inline]
pub fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0);
    a.min(b) - h * h / (4.0 * k)
}

/// Smooth intersection.
#[inline]
pub fn smax(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, -b, k)
}

/// atan2 good to about 0.0002 rad.
#[inline]
pub fn fast_atan2(y: f32, x: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let mx = ax.max(ay);
    if mx < 1e-12 {
        return 0.0;
    }
    let a = ax.min(ay) / mx;
    let s = a * a;
    let mut r = ((-0.046_496_475 * s + 0.159_314_22) * s - 0.327_622_76) * s * a + a;
    if ay > ax {
        r = PI * 0.5 - r;
    }
    if x < 0.0 {
        r = PI - r;
    }
    if y < 0.0 { -r } else { r }
}

/// One cross-section of a loft: a superellipse with its own extent on each side.
/// `u` is sideways (positive = outwards), `v` is towards the front.
#[derive(Clone, Copy, Debug)]
pub struct Sec {
    pub s: f32,
    pub cu: f32,
    pub cv: f32,
    pub out: f32,
    pub inn: f32,
    pub front: f32,
    pub back: f32,
    /// Squareness of the front and back halves (2 = ellipse).
    pub nf: f32,
    pub nb: f32,
}

impl Sec {
    /// Symmetric section.
    pub fn sym(s: f32, a: f32, front: f32, back: f32, cv: f32) -> Sec {
        Sec { s, cu: 0.0, cv, out: a, inn: a, front, back, nf: 2.0, nb: 2.0 }
    }
    pub fn n(mut self, nf: f32, nb: f32) -> Sec {
        self.nf = nf;
        self.nb = nb;
        self
    }
    pub fn radius(&self, th: f32) -> f32 {
        let (su, cv) = th.sin_cos();
        let a = if su >= 0.0 { self.out } else { self.inn }.max(1e-3);
        let (b, n) = if cv >= 0.0 { (self.front, self.nf) } else { (self.back, self.nb) };
        let b = b.max(1e-3);
        if (n - 2.0).abs() < 1e-3 {
            1.0 / ((su / a).powi(2) + (cv / b).powi(2)).sqrt()
        } else {
            ((su / a).abs().powf(n) + (cv / b).abs().powf(n)).powf(-1.0 / n)
        }
    }
}

/// Smooth interpolation between sections (ascending `s`).
pub fn sec_at(secs: &[Sec], s: f32) -> Sec {
    let xs: Vec<f32> = secs.iter().map(|q| q.s).collect();
    let f = |g: fn(&Sec) -> f32| -> f32 {
        let ys: Vec<f32> = secs.iter().map(g).collect();
        pchip(&xs, &ys, s)
    };
    Sec {
        s,
        cu: f(|q| q.cu),
        cv: f(|q| q.cv),
        out: f(|q| q.out),
        inn: f(|q| q.inn),
        front: f(|q| q.front),
        back: f(|q| q.back),
        nf: f(|q| q.nf),
        nb: f(|q| q.nb),
    }
}

/// A tube along a (nearly straight) axis: radius over (position along the axis, angle).
#[derive(Clone, Default)]
pub struct Loft {
    pub s0: f32,
    pub s1: f32,
    ds: f32,
    rows: usize,
    r: Vec<f32>,
    /// slope correction, so the value is close to a true distance
    k: Vec<f32>,
    cu: Vec<f32>,
    cv: Vec<f32>,
}

impl Loft {
    /// Build from sections, softened over `soft(s)` cm along the axis so no section shows as a
    /// line; `bump(s, angle)` adds centimetres of muscle, bone or groove.
    pub fn build(secs: &[Sec], ds: f32, soft: impl Fn(f32) -> f32, bump: impl Fn(f32, f32) -> f32 + Sync) -> Loft {
        let s0 = secs[0].s;
        let s1 = secs[secs.len() - 1].s;
        let rows = (((s1 - s0) / ds).ceil() as usize).max(2) + 1;
        let ds = (s1 - s0) / (rows - 1) as f32;
        let mut l = Loft { s0, s1, ds, rows, r: Vec::with_capacity(rows * NA), k: vec![1.0; rows * NA], cu: vec![], cv: vec![] };
        let raw: Vec<[f32; 8]> = (0..rows)
            .map(|i| {
                let q = sec_at(secs, s0 + ds * i as f32);
                [q.cu, q.cv, q.out, q.inn, q.front, q.back, q.nf, q.nb]
            })
            .collect();
        let eased: Vec<Sec> = (0..rows)
            .map(|i| {
                let s = s0 + ds * i as f32;
                let sg = soft(s).max(0.05) / ds;
                let reach = ((sg * 2.5) as usize).min(i).min(rows - 1 - i);
                let (mut acc, mut wt) = ([0.0f32; 8], 0.0);
                for k in i - reach..=i + reach {
                    let w = (-0.5 * ((k as f32 - i as f32) / sg).powi(2)).exp();
                    wt += w;
                    for c in 0..8 {
                        acc[c] += raw[k][c] * w;
                    }
                }
                let a = acc.map(|v| v / wt);
                Sec { s, cu: a[0], cv: a[1], out: a[2], inn: a[3], front: a[4], back: a[5], nf: a[6], nb: a[7] }
            })
            .collect();
        let radii = par_map(rows, 12, |i| -> [f32; NA] {
            let q = &eased[i];
            std::array::from_fn(|j| {
                let th = TAU * j as f32 / NA as f32;
                let tw = if th > PI { th - TAU } else { th };
                (q.radius(th) + bump(q.s, tw)).max(0.05)
            })
        });
        l.cu = eased.iter().map(|q| q.cu).collect();
        l.cv = eased.iter().map(|q| q.cv).collect();
        l.r = radii.into_iter().flatten().collect();
        l.correct();
        l
    }

    fn correct(&mut self) {
        let da = TAU / NA as f32;
        for i in 0..self.rows {
            let (a, b) = (i.saturating_sub(1), (i + 1).min(self.rows - 1));
            let span = (b - a) as f32 * self.ds;
            let (du, dv) = ((self.cu[b] - self.cu[a]) / span, (self.cv[b] - self.cv[a]) / span);
            for j in 0..NA {
                let r = self.r[i * NA + j];
                let rt = (self.r[i * NA + (j + 1) % NA] - self.r[i * NA + (j + NA - 1) % NA]) / (2.0 * da * r);
                let (sn, cs) = (da * j as f32).sin_cos();
                let rs = (self.r[b * NA + j] - self.r[a * NA + j]) / span + du * sn + dv * cs;
                self.k[i * NA + j] = 1.0 / (1.0 + rt * rt + rs * rs).sqrt();
            }
        }
    }

    /// Multiply each row's radius by `f(s)`.
    pub fn scale_rows(&mut self, f: impl Fn(f32) -> f32) {
        for i in 0..self.rows {
            let k = f(self.s0 + self.ds * i as f32);
            for v in &mut self.r[i * NA..(i + 1) * NA] {
                *v *= k;
            }
        }
        self.correct();
    }

    #[inline]
    fn row(&self, s: f32) -> (usize, f32) {
        let x = ((s - self.s0) / self.ds).clamp(0.0, (self.rows - 1) as f32);
        let i = (x as usize).min(self.rows - 2);
        (i, x - i as f32)
    }

    #[inline]
    pub fn center(&self, s: f32) -> (f32, f32) {
        let (i, t) = self.row(s);
        (lerp(self.cu[i], self.cu[i + 1], t), lerp(self.cv[i], self.cv[i + 1], t))
    }

    #[inline]
    fn sample(&self, tab: &[f32], i: usize, t: f32, th: f32) -> f32 {
        let a = (th / TAU + 1.0) * NA as f32;
        let j = a as usize;
        let f = a - j as f32;
        let (j0, j1) = (j % NA, (j + 1) % NA);
        let r0 = lerp(tab[i * NA + j0], tab[i * NA + j1], f);
        let r1 = lerp(tab[(i + 1) * NA + j0], tab[(i + 1) * NA + j1], f);
        lerp(r0, r1, t)
    }

    pub fn radius(&self, s: f32, th: f32) -> f32 {
        let (i, t) = self.row(s);
        self.sample(&self.r, i, t, th)
    }

    /// Approximate distance of the point (s along the axis, u sideways, v front).
    #[inline]
    pub fn eval(&self, s: f32, u: f32, v: f32) -> f32 {
        let (i, t) = self.row(s);
        let du = u - lerp(self.cu[i], self.cu[i + 1], t);
        let dv = v - lerp(self.cv[i], self.cv[i + 1], t);
        let rho = (du * du + dv * dv).sqrt();
        let th = fast_atan2(du, dv);
        let gap = rho - self.sample(&self.r, i, t, th);
        let mut k = self.sample(&self.k, i, t, th);
        if gap > 0.0 {
            // the slope only matters close to the surface
            k += (1.0 - k) * (gap * 0.12).min(1.0);
        }
        let d = gap * k;
        let over = (self.s0 - s).max(s - self.s1);
        if over > 0.0 { (d.max(0.0).powi(2) + over * over).sqrt() } else { d }
    }

    /// Tape measure around the section at `s` (the tape bridges hollows).
    pub fn girth(&self, s: f32) -> f32 {
        let pts: Vec<(f32, f32)> = (0..NA)
            .map(|j| {
                let th = TAU * j as f32 / NA as f32;
                let r = self.radius(s, th);
                (r * th.sin(), r * th.cos())
            })
            .collect();
        hull_len(&hull(&pts))
    }
}

/// Convex hull of 2D points, counter-clockwise.
pub fn hull(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut p = pts.to_vec();
    p.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let cr = |o: (f32, f32), a: (f32, f32), b: (f32, f32)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut h: Vec<(f32, f32)> = Vec::new();
    for pass in 0..2 {
        let start = h.len();
        let it: Box<dyn Iterator<Item = &(f32, f32)>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &q in it {
            while h.len() >= start + 2 && cr(h[h.len() - 2], h[h.len() - 1], q) <= 0.0 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    h
}

pub fn hull_len(h: &[(f32, f32)]) -> f32 {
    (0..h.len())
        .map(|i| {
            let (a, b) = (h[i], h[(i + 1) % h.len()]);
            ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
        })
        .sum()
}

#[inline]
pub fn ellipsoid(p: V3, r: V3) -> f32 {
    let q = v3(p.x / r.x, p.y / r.y, p.z / r.z);
    let k0 = q.len();
    let k1 = v3(q.x / r.x, q.y / r.y, q.z / r.z).len();
    if k1 < 1e-6 { -r.x.min(r.y).min(r.z) } else { k0 * (k0 - 1.0) / k1 }
}

/// A capsule whose radius changes from one end to the other.
#[derive(Clone, Copy, Debug)]
pub struct Cone {
    pub a: V3,
    pub b: V3,
    pub ra: f32,
    pub rb: f32,
}

impl Cone {
    #[inline]
    pub fn eval(&self, p: V3) -> f32 {
        let ba = self.b - self.a;
        let t = ((p - self.a).dot(ba) / ba.dot(ba).max(1e-6)).clamp(0.0, 1.0);
        (p - self.a - ba * t).len() - lerp(self.ra, self.rb, t)
    }
}

/// Outward direction of a field (not normalised) and its value, from four samples.
#[inline]
pub fn grad(f: &impl Fn(V3) -> f32, p: V3, e: f32) -> (V3, f32) {
    let a = f(p + v3(e, -e, -e));
    let b = f(p + v3(-e, -e, e));
    let c = f(p + v3(-e, e, -e));
    let d = f(p + v3(e, e, e));
    (v3(a - b - c + d, -a - b + c + d, -a + b - c + d) * (0.25 / e), (a + b + c + d) * 0.25)
}

/// Move a point onto the surface where the field is zero.
pub fn project(f: &impl Fn(V3) -> f32, p: V3, steps: usize, max_step: f32) -> V3 {
    let mut p = p;
    for _ in 0..steps {
        let (g, d) = grad(f, p, 0.15);
        let l2 = g.dot(g).max(0.05);
        let mut st = g * (-d / l2);
        let l = st.len();
        if l > max_step {
            st = st * (max_step / l);
        }
        p += st;
        if l < 0.01 {
            break;
        }
    }
    p
}

/// Distance from `o` along unit `dir` to where the field turns positive (starting inside).
pub fn exit_ray(f: &impl Fn(V3) -> f32, o: V3, dir: V3, step: f32, max: f32) -> f32 {
    let (mut t0, mut d0) = (0.0f32, f(o));
    if d0 >= 0.0 {
        return 0.0;
    }
    let mut t = 0.0;
    while t < max {
        t += (-d0 * 0.8).max(step);
        let d = f(o + dir * t);
        if d >= 0.0 {
            let (mut a, mut b, mut da, mut db) = (t0, t, d0, d);
            for _ in 0..6 {
                let m = (a + (b - a) * (-da / (db - da).max(1e-6))).clamp(a + (b - a) * 0.1, a + (b - a) * 0.9);
                let dm = f(o + dir * m);
                if dm.abs() < 2e-3 {
                    return m;
                }
                if dm < 0.0 {
                    a = m;
                    da = dm;
                } else {
                    b = m;
                    db = dm;
                }
            }
            return (a + b) * 0.5;
        }
        t0 = t;
        d0 = d;
    }
    max
}

pub fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 24)
}

/// Run `f` over 0..n on all cores, keeping the order of the results.
pub fn par_map<T: Send>(n: usize, chunk: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let nt = threads().min(n.div_ceil(chunk.max(1))).max(1);
    if nt == 1 {
        return (0..n).map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut parts: Vec<(usize, Vec<T>)> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..nt)
            .map(|_| {
                sc.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let a = next.fetch_add(chunk, std::sync::atomic::Ordering::Relaxed);
                        if a >= n {
                            return out;
                        }
                        out.push((a, (a..(a + chunk).min(n)).map(&f).collect::<Vec<T>>()));
                    }
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    parts.sort_by_key(|p| p.0);
    parts.into_iter().flat_map(|p| p.1).collect()
}

const B: usize = 8;
const S: usize = B + 1;
const NONE: u16 = u16::MAX;

/// The edges of a cell by their corners; corner i lies at bits 0, 1 and 2 of i.
const CELL_EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
/// The corners of a cell's faces, going around.
const CELL_FACES: [[usize; 4]; 6] = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];

/// Number of the edge that starts at corner `i` and runs along axis `ax`.
fn edge_no(i: usize, ax: u8) -> usize {
    match ax {
        0 => i >> 1,
        1 => 4 + (i & 1) + (i >> 2) * 2,
        _ => 8 + i,
    }
}

/// Which sheet of the surface crosses each edge of a cell, and how many sheets there are. Two
/// fingers close together run through the same cell; each gets a point of its own.
fn sheets(c: &[f32; 8]) -> ([u8; 12], usize) {
    let cut = |i: usize, j: usize| (c[i] < 0.0) != (c[j] < 0.0);
    let no = |i: usize, j: usize| CELL_EDGES.iter().position(|&e| e == (i.min(j), i.max(j))).unwrap();
    let mut s: [u8; 12] = std::array::from_fn(|i| i as u8);
    let mut join = |a: usize, b: usize| {
        let (x, y) = (s[a], s[b]);
        s.iter_mut().filter(|v| **v == y).for_each(|v| *v = x);
    };
    for f in CELL_FACES {
        let edge = |k: usize| (f[k % 4], f[(k + 1) % 4]);
        let on: Vec<usize> = (0..4).filter(|&k| cut(edge(k).0, edge(k).1)).collect();
        if let [a, b] = on[..] {
            join(no(edge(a).0, edge(a).1), no(edge(b).0, edge(b).1));
        } else if on.len() == 4 {
            // around each inner corner, so what is solid stays apart
            for k in (0..4).filter(|&k| c[f[k]] < 0.0) {
                let (a, b) = (edge(k + 3), edge(k));
                join(no(a.0, a.1), no(b.0, b.1));
            }
        }
    }
    let mut names: Vec<u8> = Vec::new();
    for (k, e) in CELL_EDGES.iter().enumerate() {
        if cut(e.0, e.1) && !names.contains(&s[k]) {
            names.push(s[k]);
        }
    }
    (s.map(|v| names.iter().position(|&n| n == v).unwrap_or(0) as u8), names.len())
}

struct Block {
    /// first point of each cell
    vid: Vec<u16>,
    /// cells with more than one point, in order, and which point belongs to each edge
    more: Vec<(u16, [u8; 12])>,
    pos: Vec<V3>,
    nrm: Vec<V3>,
    /// (axis, cell x, y, z in the block, outward along +axis)
    edges: Vec<(u8, u8, u8, u8, bool)>,
}

/// Closed quad mesh of the surface f = 0 inside the box, with cells of size `h`.
/// `parts(centre, radius)` says whether a block can hold surface and which parts matter there.
/// Whether a surface may pass through a block with centre `c` (value `d` there) and corner radius
/// `r`. Distances are only approximate where a shape closes quickly, so near misses are looked at
/// from the block's corners too.
pub fn touches(f: &impl Fn(V3) -> f32, c: V3, r: f32, d: f32) -> bool {
    if d.abs() < r * 1.5 {
        return true;
    }
    let s = r / 3f32.sqrt();
    d.abs() < r * 4.0 && (0..8).any(|i| f(c + v3(if i & 1 == 0 { -s } else { s }, if i & 2 == 0 { -s } else { s }, if i & 4 == 0 { -s } else { s })).abs() < r * 0.8)
}

pub fn mesh_field(lo: V3, hi: V3, h: f32, f: &(impl Fn(V3, u32) -> f32 + Sync), parts: &(impl Fn(V3, f32) -> Option<u32> + Sync)) -> QuadMesh {
    let bs = h * B as f32;
    let n = |a: f32, b: f32| ((b - a) / bs).ceil().max(1.0) as usize;
    let (nx, ny, nz) = (n(lo.x, hi.x), n(lo.y, hi.y), n(lo.z, hi.z));
    // a small offset keeps samples off the exact symmetry plane
    let lo = lo + v3(h * 0.013, h * 0.017, h * 0.011);
    let rad = bs * 0.5 * 3f32.sqrt();
    let masks = par_map(nx * ny * nz, 64, |i| {
        let c = lo + v3((i % nx) as f32 + 0.5, (i / nx % ny) as f32 + 0.5, (i / nx / ny) as f32 + 0.5) * bs;
        parts(c, rad)
    });
    let active: Vec<usize> = (0..masks.len()).filter(|&i| masks[i].is_some()).collect();
    let blocks: Vec<Block> = par_map(active.len(), 8, |ai| {
        let i = active[ai];
        let m = masks[i].unwrap_or(u32::MAX);
        block(lo, [i % nx * B, i / nx % ny * B, i / nx / ny * B], h, &|p| f(p, m))
    });
    let mut slot = vec![u32::MAX; nx * ny * nz];
    let mut off = Vec::with_capacity(blocks.len());
    let mut total = 0u32;
    for (ai, b) in blocks.iter().enumerate() {
        slot[active[ai]] = ai as u32;
        off.push(total);
        total += b.pos.len() as u32;
    }
    // the point of a cell for an edge along `ax` that starts at (ex, ey, ez)
    let find = |(x, y, z): (isize, isize, isize), ax: u8, (ex, ey, ez): (isize, isize, isize)| -> Option<u32> {
        let corner = ((ex - x) | (ey - y) << 1 | (ez - z) << 2) as usize;
        if x < 0 || y < 0 || z < 0 {
            return None;
        }
        let (x, y, z) = (x as usize, y as usize, z as usize);
        let (bx, by, bz) = (x / B, y / B, z / B);
        if bx >= nx || by >= ny || bz >= nz {
            return None;
        }
        let s = slot[(bz * ny + by) * nx + bx];
        if s == u32::MAX {
            return None;
        }
        let (b, cell) = (&blocks[s as usize], ((z % B) * B + y % B) * B + x % B);
        let v = b.vid[cell];
        let sheet = b.more.binary_search_by_key(&(cell as u16), |m| m.0).map_or(0, |k| b.more[k].1[edge_no(corner, ax)]);
        if v == NONE { None } else { Some(off[s as usize] + v as u32 + sheet as u32) }
    };
    let quads: Vec<[u32; 4]> = par_map(blocks.len(), 32, |ai| {
        let i = active[ai];
        let (ox, oy, oz) = ((i % nx * B) as isize, (i / nx % ny * B) as isize, (i / nx / ny * B) as isize);
        let mut out = Vec::new();
        for &(ax, x, y, z, up) in &blocks[ai].edges {
            let (x, y, z) = (ox + x as isize, oy + y as isize, oz + z as isize);
            let c = match ax {
                0 => [(x, y - 1, z - 1), (x, y, z - 1), (x, y, z), (x, y - 1, z)],
                1 => [(x - 1, y, z - 1), (x - 1, y, z), (x, y, z), (x, y, z - 1)],
                _ => [(x - 1, y - 1, z), (x, y - 1, z), (x, y, z), (x - 1, y, z)],
            };
            if let [Some(a), Some(b), Some(c2), Some(d)] = c.map(|q| find(q, ax, (x, y, z))) {
                out.push(if up { [a, b, c2, d] } else { [d, c2, b, a] });
            }
        }
        out
    })
    .into_iter()
    .flatten()
    .collect();
    let mut m = QuadMesh { pos: Vec::with_capacity(total as usize), nrm: Vec::with_capacity(total as usize), quads };
    for b in blocks {
        m.pos.extend(b.pos);
        m.nrm.extend(b.nrm);
    }
    m
}

/// The cells of one block, whose first sample is number `at` of the whole net.
fn block(lo: V3, at: [usize; 3], h: f32, f: &impl Fn(V3) -> f32) -> Block {
    // counted from the start of the net: two blocks that share a sample have to get the very same
    // place for it, or a surface right there opens between them
    let place = |x: usize, y: usize, z: usize| lo + v3((at[0] + x) as f32, (at[1] + y) as f32, (at[2] + z) as f32) * h;
    let mut d = vec![0f32; S * S * S];
    for z in 0..S {
        for y in 0..S {
            for x in 0..S {
                d[(z * S + y) * S + x] = f(place(x, y, z));
            }
        }
    }
    let at = |x: usize, y: usize, z: usize| d[(z * S + y) * S + x];
    let mut b = Block { vid: vec![NONE; B * B * B], more: vec![], pos: vec![], nrm: vec![], edges: vec![] };
    for z in 0..B {
        for y in 0..B {
            for x in 0..B {
                let base = at(x, y, z);
                for (ax, q) in [(0u8, at(x + 1, y, z)), (1, at(x, y + 1, z)), (2, at(x, y, z + 1))] {
                    if (base < 0.0) != (q < 0.0) {
                        b.edges.push((ax, x as u8, y as u8, z as u8, base < 0.0));
                    }
                }
                let c: [f32; 8] = std::array::from_fn(|i| at(x + (i & 1), y + (i >> 1 & 1), z + (i >> 2)));
                let neg = c.iter().filter(|v| **v < 0.0).count();
                if neg == 0 || neg == 8 {
                    continue;
                }
                // one corner alone has one sheet
                let (sheet, count) = if neg == 1 || neg == 7 { ([0; 12], 1) } else { sheets(&c) };
                let cell = (z * B + y) * B + x;
                b.vid[cell] = b.pos.len() as u16;
                if count > 1 {
                    b.more.push((cell as u16, sheet));
                }
                for s in 0..count as u8 {
                    let (mut acc, mut cnt) = (V3::default(), 0.0);
                    for (k, &(i, j)) in CELL_EDGES.iter().enumerate() {
                        if sheet[k] == s && (c[i] < 0.0) != (c[j] < 0.0) {
                            let t = c[i] / (c[i] - c[j]);
                            let q = |i: usize| v3((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32);
                            acc += q(i).lerp(q(j), t);
                            cnt += 1.0;
                        }
                    }
                    let mut p = place(x, y, z) + acc * (h / cnt);
                    let mut nrm = v3(0.0, 1.0, 0.0);
                    for _ in 0..2 {
                        let (g, v) = grad(f, p, h * 0.3);
                        let l2 = g.dot(g);
                        if l2 > 1e-4 {
                            nrm = g * (1.0 / l2.sqrt());
                            let st = (-v / l2.sqrt()).clamp(-h * 0.5, h * 0.5);
                            p += nrm * st;
                        }
                    }
                    b.pos.push(p);
                    b.nrm.push(nrm);
                }
            }
        }
    }
    b
}

#[derive(Clone, Default)]
pub struct QuadMesh {
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    pub quads: Vec<[u32; 4]>,
}

impl QuadMesh {
    pub fn to_mesh(&self, color: impl Fn(V3) -> [f32; 3]) -> Mesh {
        Mesh {
            pos: self.pos.clone(),
            nrm: self.nrm.clone(),
            col: self.pos.iter().map(|&p| color(p)).collect(),
            tris: self.quads.iter().flat_map(|q| split_quad(&self.pos, *q)).collect(),
        }
    }

    /// Edges that do not have exactly two faces (0 = closed solid).
    #[cfg(test)]
    pub fn open_edges(&self) -> usize {
        let mut e: std::collections::HashMap<(u32, u32), i32> = Default::default();
        for q in &self.quads {
            for i in 0..4 {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                if a != b {
                    *e.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
                }
            }
        }
        e.values().filter(|v| **v != 0).count()
    }
}

/// Two triangles of a quad, cut along its shorter diagonal.
pub fn split_quad(pos: &[V3], q: [u32; 4]) -> [[u32; 3]; 2] {
    let p = |i: usize| pos[q[i] as usize];
    if (p(0) - p(2)).len() <= (p(1) - p(3)).len() { [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] } else { [[q[0], q[1], q[3]], [q[1], q[2], q[3]]] }
}
