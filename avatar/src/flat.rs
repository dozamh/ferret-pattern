//! Unfolds a panel into its flat pattern piece, keeping lengths as well as possible
//! ("as rigid as possible"), and lays pieces out on a roll of fabric.

use crate::field::par_map;
use crate::garment::Panel;
use crate::geom::{V3, v3};
use std::collections::HashMap;
use std::f64::consts::TAU;

type P2 = [f64; 2];

/// A pattern piece on the table. The pile (or, without one, the way down the body) runs along +y.
#[derive(Clone, Default)]
pub struct Flat {
    /// One point per panel point (cm), from (0, 0).
    pub uv: Vec<P2>,
    /// The cutting line, as panel points in order.
    pub rim: Vec<usize>,
    pub size: (f32, f32),
    /// Mean direction of the pile on the body.
    pub grain: V3,
    /// How much the cloth is stretched or squeezed to take its shape, at the worst tenth of it.
    pub strain: f32,
}

/// Triangles of a face the way Ferret Pattern cuts it: a fan from the first corner.
pub fn fan(corners: &[usize]) -> impl Iterator<Item = [usize; 3]> + '_ {
    (1..corners.len().saturating_sub(1)).map(|k| [corners[0], corners[k], corners[k + 1]])
}

/// All panels of a garment. A right half that mirrors the left one gets exactly the same piece,
/// turned over.
pub fn unfold_all(panels: &[Panel]) -> Vec<Option<Flat>> {
    let twin: Vec<Option<(usize, Vec<usize>)>> = panels
        .iter()
        .map(|p| {
            let name = format!("{} L", p.name.strip_suffix(" R")?);
            let j = panels.iter().position(|q| q.name == name)?;
            Some((j, mirror_of(p, &panels[j])?))
        })
        .collect();
    let mut out = par_map(panels.len(), 1, |i| if twin[i].is_none() { unfold(&panels[i]) } else { None });
    for (i, t) in twin.iter().enumerate() {
        if let Some((j, point)) = t {
            out[i] = out[*j].as_ref().map(|f| f.turned_over(point));
        }
    }
    out
}

/// If `p` mirrors `q`, the point of `q` for each point of `p`.
fn mirror_of(p: &Panel, q: &Panel) -> Option<Vec<usize>> {
    if p.p.len() != q.p.len() || p.faces.len() != q.faces.len() {
        return None;
    }
    mirrored_copy(p, q).or_else(|| mirrored_net(p, q))
}

/// Halves of one round net: the same points on the other side, in any order.
fn mirrored_net(p: &Panel, q: &Panel) -> Option<Vec<usize>> {
    let to: Vec<usize> = p
        .p
        .iter()
        .map(|a| {
            let gap = |j: &usize| (v3(-q.p[*j].x, q.p[*j].y, q.p[*j].z) - *a).len();
            (0..q.p.len()).min_by(|i, j| gap(i).total_cmp(&gap(j))).filter(|j| gap(j) < 0.02)
        })
        .collect::<Option<_>>()?;
    let mut all = to.clone();
    all.sort();
    all.dedup();
    (all.len() == to.len()).then_some(to)
}

/// Mirroring a panel keeps the order of the faces and reverses their corners.
fn mirrored_copy(p: &Panel, q: &Panel) -> Option<Vec<usize>> {
    let mut to = vec![usize::MAX; p.p.len()];
    for (f, g) in p.faces.iter().zip(&q.faces) {
        for k in 0..4 {
            let (i, j) = (f[k] as usize, g[3 - k] as usize);
            let m = q.p[j];
            if (to[i] != usize::MAX && to[i] != j) || (v3(-m.x, m.y, m.z) - p.p[i]).len() > 0.02 {
                return None;
            }
            to[i] = j;
        }
    }
    // points without a face do not matter
    to.iter_mut().for_each(|t| *t = if *t == usize::MAX { 0 } else { *t });
    Some(to)
}

/// None if the panel is not a plain sheet with one edge around it.
pub fn unfold(p: &Panel) -> Option<Flat> {
    unfold_to(p, 400, 0.01, 0.002)
}

/// `exact` is how well each round is solved, `done` the movement (cm) at which it stops.
pub fn unfold_to(p: &Panel, rounds: usize, exact: f64, done: f64) -> Option<Flat> {
    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(p.faces.len() * 2);
    for f in &p.faces {
        let mut c: Vec<usize> = Vec::with_capacity(4);
        for &i in f {
            if !c.contains(&(i as usize)) {
                c.push(i as usize);
            }
        }
        tris.extend(fan(&c));
    }
    let n = p.p.len();
    let rim = rim(&tris)?;

    // every triangle on its own in the plane, and how strongly its edges pull
    let own: Vec<[P2; 3]> = tris
        .iter()
        .map(|t| {
            let (a, b) = (p.p[t[1]] - p.p[t[0]], p.p[t[2]] - p.p[t[0]]);
            let l = a.len().max(1e-4);
            let x = a.dot(b) / l;
            [[0.0; 2], [l as f64, 0.0], [x as f64, (b.dot(b) - x * x).max(0.0).sqrt() as f64]]
        })
        .collect();
    let cot: Vec<[f64; 3]> = own
        .iter()
        .map(|q| {
            std::array::from_fn(|k| {
                // the corner opposite of edge k
                let (o, a, b) = (q[(k + 2) % 3], q[k], q[(k + 1) % 3]);
                let (u, v) = (sub(a, o), sub(b, o));
                let cross = (u[0] * v[1] - u[1] * v[0]).abs().max(1e-3);
                ((u[0] * v[0] + u[1] * v[1]) / cross).clamp(0.05, 8.0) * 0.5
            })
        })
        .collect();
    let mut rows: Vec<HashMap<usize, f64>> = vec![HashMap::new(); n];
    for (t, w) in tris.iter().zip(&cot) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *rows[a].entry(b).or_default() += w[k];
            *rows[b].entry(a).or_default() += w[k];
        }
    }
    // seams are sewn edge to edge: the cutting line keeps its length, the inside gives
    let edge: Vec<(usize, usize, f64)> = (0..rim.len())
        .map(|i| (rim[i], rim[(i + 1) % rim.len()]))
        .map(|(a, b)| (a, b, (p.p[b] - p.p[a]).len() as f64))
        .collect();
    for &(a, b, _) in &edge {
        *rows[a].entry(b).or_default() += FIRM;
        *rows[b].entry(a).or_default() += FIRM;
    }
    let rows: Vec<Vec<(usize, f64)>> = rows
        .into_iter()
        .map(|r| {
            let mut r: Vec<_> = r.into_iter().collect();
            r.sort_by_key(|e| e.0);
            r
        })
        .collect();

    // start: the edge on a circle, everything else at rest inside. That never folds over
    let mut uv = vec![[0.0f64; 2]; n];
    let mut fixed = vec![false; n];
    let around: f64 = edge.iter().map(|e| e.2).sum();
    let mut s = 0.0;
    for &(v, _, l) in &edge {
        let a = s / around * TAU;
        uv[v] = [a.cos() * around / TAU, a.sin() * around / TAU];
        fixed[v] = true;
        s += l;
    }
    solve(&rows, &vec![[0.0; 2]; n], &mut uv, Some(&fixed), 400, 1e-7);

    // then turn: every triangle takes its own best rotation, the points follow. Long bent pieces
    // straighten out slowly, so each round starts a little ahead in the direction of the last one
    let mut last = uv.clone();
    let mut speed = 1.0f64;
    let mut still = 0;
    for _ in 0..rounds {
        let next = (1.0 + (1.0 + 4.0 * speed * speed).sqrt()) * 0.5;
        let ahead = (speed - 1.0) / next;
        speed = next;
        let from: Vec<P2> = uv.iter().zip(&last).map(|(a, b)| [a[0] + ahead * (a[0] - b[0]), a[1] + ahead * (a[1] - b[1])]).collect();
        let mut rhs = vec![[0.0f64; 2]; n];
        for ((t, q), w) in tris.iter().zip(&own).zip(&cot) {
            let (mut c, mut s) = (0.0, 0.0);
            for k in 0..3 {
                let (e, f) = (sub(from[t[(k + 1) % 3]], from[t[k]]), sub(q[(k + 1) % 3], q[k]));
                c += w[k] * (e[0] * f[0] + e[1] * f[1]);
                s += w[k] * (e[1] * f[0] - e[0] * f[1]);
            }
            let l = c.hypot(s).max(1e-12);
            let (c, s) = (c / l, s / l);
            for k in 0..3 {
                let f = sub(q[(k + 1) % 3], q[k]);
                let r = [(c * f[0] - s * f[1]) * w[k], (s * f[0] + c * f[1]) * w[k]];
                let (a, b) = (t[k], t[(k + 1) % 3]);
                rhs[a] = sub(rhs[a], r);
                rhs[b] = [rhs[b][0] + r[0], rhs[b][1] + r[1]];
            }
        }
        for &(a, b, l) in &edge {
            let e = sub(from[b], from[a]);
            let k = FIRM * l / e[0].hypot(e[1]).max(1e-9);
            rhs[a] = [rhs[a][0] - e[0] * k, rhs[a][1] - e[1] * k];
            rhs[b] = [rhs[b][0] + e[0] * k, rhs[b][1] + e[1] * k];
        }
        last = std::mem::replace(&mut uv, from.clone());
        solve(&rows, &rhs, &mut uv, None, 60, exact);
        let (mut back, mut moved) = (0.0, 0.0f64);
        for ((a, b), f) in uv.iter().zip(&last).zip(&from) {
            for k in 0..2 {
                back += (f[k] - a[k]) * (a[k] - b[k]);
                moved = moved.max((a[k] - b[k]).abs());
            }
        }
        if back > 0.0 {
            // too far ahead: slow down
            speed = 1.0;
        }
        still = if moved < done { still + 1 } else { 0 };
        if still == 4 {
            break;
        }
    }

    // turn the piece so that its pile runs up the roll
    let along = |i: usize| p.flow.get(i).copied().unwrap_or(v3(0.0, -1.0, 0.0));
    let (mut g, mut grain) = ([0.0f64; 2], V3::default());
    let mut strain: Vec<(f64, f64)> = Vec::with_capacity(tris.len());
    for (t, q) in tris.iter().zip(&own) {
        let area = q[1][0] * q[2][1] * 0.5;
        if area < 1e-4 {
            continue;
        }
        let (e1, e2) = (p.p[t[1]] - p.p[t[0]], p.p[t[2]] - p.p[t[0]]);
        let (u1, u2) = (sub(uv[t[1]], uv[t[0]]), sub(uv[t[2]], uv[t[0]]));
        let f = along(t[0]) + along(t[1]) + along(t[2]);
        let x = e1.norm();
        let y = (e2 - x * e2.dot(x)).norm();
        // from the triangle's own plane to the flat piece
        let c0 = [u1[0] / q[1][0], u1[1] / q[1][0]];
        let c1 = [(u2[0] - c0[0] * q[2][0]) / q[2][1], (u2[1] - c0[1] * q[2][0]) / q[2][1]];
        let (fx, fy) = (f.dot(x) as f64, f.dot(y) as f64);
        let d = [c0[0] * fx + c1[0] * fy, c0[1] * fx + c1[1] * fy];
        let l = d[0].hypot(d[1]);
        if l > 1e-6 {
            g = [g[0] + d[0] / l * area, g[1] + d[1] / l * area];
            grain += (x * fx as f32 + y * fy as f32).norm() * area as f32;
        }
        let (h, k) = ((c0[0] + c1[1]).hypot(c0[1] - c1[0]) * 0.5, (c0[0] - c1[1]).hypot(c0[1] + c1[0]) * 0.5);
        strain.push(((h + k - 1.0).abs().max((h - k - 1.0).abs()), area));
    }
    let l = g[0].hypot(g[1]).max(1e-9);
    let (c, s) = (g[1] / l, g[0] / l);
    for q in &mut uv {
        *q = [c * q[0] - s * q[1], s * q[0] + c * q[1]];
    }
    let low = |k: usize| rim.iter().map(|&i| uv[i][k]).fold(f64::MAX, f64::min);
    let lo = [low(0), low(1)];
    for q in &mut uv {
        *q = sub(*q, lo);
    }
    let high = |k: usize| rim.iter().map(|&i| uv[i][k]).fold(0.0, f64::max) as f32;
    strain.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut left = strain.iter().map(|s| s.1).sum::<f64>() * 0.1;
    let worst = strain.iter().find(|s| {
        left -= s.1;
        left <= 0.0
    });
    let f = Flat { size: (high(0), high(1)), grain: grain.norm(), strain: worst.map_or(0.0, |s| s.0) as f32, uv, rim };
    f.uv.iter().all(|q| q[0].is_finite() && q[1].is_finite()).then_some(f)
}

impl Flat {
    /// The line to cut along: the border of the piece, or `wide` cm outside it.
    pub fn cut_line(&self, wide: f32) -> Vec<P2> {
        let rim: Vec<P2> = self.rim.iter().map(|&i| self.uv[i]).collect();
        if wide > 0.0 { grow(&rim, wide as f64) } else { rim }
    }

    /// The piece for the mirrored panel; `point` gives this piece's point for each of its points.
    fn turned_over(&self, point: &[usize]) -> Flat {
        let mut back = vec![0; self.uv.len()];
        point.iter().enumerate().for_each(|(i, &j)| back[j] = i);
        Flat {
            uv: point.iter().map(|&j| [self.size.0 as f64 - self.uv[j][0], self.uv[j][1]]).collect(),
            rim: self.rim.iter().rev().map(|&j| back[j]).collect(),
            grain: v3(-self.grain.x, self.grain.y, self.grain.z),
            ..*self
        }
    }

    /// The piece turned so that up on the body is up (+y), around its middle, and the angle that
    /// turns it back to the pile. Ferret Pattern keeps its pieces like this.
    pub fn upright(&self, p: &Panel) -> (Vec<P2>, f64) {
        let climb = |h: &dyn Fn(V3) -> f32| {
            let (mut g, mut all) = ([0.0f64; 2], 0.0);
            for t in p.tris() {
                let u = t.map(|i| self.uv[i]);
                let a2 = (u[1][0] - u[0][0]) * (u[2][1] - u[0][1]) - (u[1][1] - u[0][1]) * (u[2][0] - u[0][0]);
                all += a2.abs();
                if a2.abs() > 1e-9 {
                    for j in 0..3 {
                        let (a, b, v) = (u[(j + 1) % 3], u[(j + 2) % 3], h(p.p[t[j]]) as f64 * a2.signum());
                        g = [g[0] + v * (a[1] - b[1]), g[1] + v * (b[0] - a[0])];
                    }
                }
            }
            (g, g[0].hypot(g[1]) / all.max(1e-9))
        };
        let mut g = climb(&|v| v.y);
        if g.1 < 0.2 {
            // a piece that lies level: away from the viewer is up
            g = climb(&|v| -v.z);
        }
        let l = g.0[0].hypot(g.0[1]).max(1e-9);
        let (c, s) = (g.0[1] / l, g.0[0] / l);
        let mid = [self.size.0 as f64 * 0.5, self.size.1 as f64 * 0.5];
        let turned = self.uv.iter().map(|q| sub(*q, mid)).map(|q| [c * q[0] - s * q[1], s * q[0] + c * q[1]]).collect();
        (turned, (-s.atan2(c)).rem_euclid(TAU))
    }
}

/// A line `d` outside a closed one (counter-clockwise), round at its corners. It never comes nearer
/// than `d`, so it goes past narrow darts and notches.
pub fn grow(rim: &[P2], d: f64) -> Vec<P2> {
    let n = rim.len();
    let side = |i: usize| (rim[i % n], rim[(i + 1) % n]);
    let way = |i: usize| {
        let (a, b) = side(i);
        let (u, l) = (sub(b, a), (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9));
        ([u[1] / l, -u[0] / l], l)
    };
    let mut out: Vec<P2> = Vec::with_capacity(n * 2);
    for i in 0..n {
        let ((m, l), (next, _)) = (way(i), way(i + 1));
        let (a, b) = side(i);
        let steps = (l / 0.4).ceil().max(1.0);
        for k in 0..=steps as usize {
            let t = k as f64 / steps;
            out.push([a[0] + (b[0] - a[0]) * t + m[0] * d, a[1] + (b[1] - a[1]) * t + m[1] * d]);
        }
        // around a corner that points out
        let turn = (m[0] * next[1] - m[1] * next[0]).atan2(m[0] * next[0] + m[1] * next[1]);
        let steps = (turn / 0.3).ceil().max(1.0);
        for k in 1..steps as usize {
            let (s, c) = (turn * k as f64 / steps).sin_cos();
            out.push([b[0] + (m[0] * c - m[1] * s) * d, b[1] + (m[0] * s + m[1] * c) * d]);
        }
    }
    let far = |q: &P2| {
        (0..n).all(|i| {
            let (a, b) = side(i);
            let e = sub(b, a);
            let k = (((q[0] - a[0]) * e[0] + (q[1] - a[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-12)).clamp(0.0, 1.0);
            (q[0] - a[0] - e[0] * k).hypot(q[1] - a[1] - e[1] * k) > d * 0.997
        })
    };
    out.retain(far);
    // points nearly on top of each other, or going back for a moment, would draw spikes
    out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.12);
    loop {
        let n = out.len();
        let back = |i: usize| {
            let (a, b) = (sub(out[i], out[(i + n - 1) % n]), sub(out[(i + 1) % n], out[i]));
            a[0] * b[0] + a[1] * b[1] < -0.7 * (a[0].hypot(a[1]) * b[0].hypot(b[1])) && a[0].hypot(a[1]).min(b[0].hypot(b[1])) < 0.6
        };
        let Some(i) = (0..n).find(|&i| n > 3 && back(i)) else { break };
        out.remove(i);
    }
    out
}

/// How firmly the cutting line keeps its length, against 0.3 to 1 for an edge inside.
const FIRM: f64 = 12.0;

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// The edge of a sheet as one loop, counter-clockwise.
fn rim(tris: &[[usize; 3]]) -> Option<Vec<usize>> {
    let half: std::collections::HashSet<(usize, usize)> = tris.iter().flat_map(|t| (0..3).map(move |k| (t[k], t[(k + 1) % 3]))).collect();
    let mut next = HashMap::new();
    for &(a, b) in &half {
        if !half.contains(&(b, a)) && next.insert(a, b).is_some() {
            return None;
        }
    }
    let start = *next.keys().min()?;
    let mut out = vec![start];
    let mut v = next[&start];
    while v != start {
        out.push(v);
        if out.len() > next.len() {
            return None;
        }
        v = *next.get(&v)?;
    }
    (out.len() == next.len()).then_some(out)
}

/// Conjugate gradients for "every point is the weighted mean of its neighbours, plus `rhs`".
fn solve(rows: &[Vec<(usize, f64)>], rhs: &[P2], x: &mut [P2], fixed: Option<&[bool]>, most: usize, exact: f64) {
    let n = rows.len();
    let free = |i: usize| !rows[i].is_empty() && fixed.is_none_or(|f| !f[i]);
    let diag: Vec<f64> = rows.iter().map(|r| r.iter().map(|e| e.1).sum::<f64>().max(1e-9)).collect();
    let mul = |v: &[P2], i: usize| {
        let mut o = [diag[i] * v[i][0], diag[i] * v[i][1]];
        for &(j, w) in &rows[i] {
            o = [o[0] - w * v[j][0], o[1] - w * v[j][1]];
        }
        o
    };
    let mut r: Vec<P2> = (0..n).map(|i| if free(i) { sub(rhs[i], mul(x, i)) } else { [0.0; 2] }).collect();
    let mut d: Vec<P2> = (0..n).map(|i| [r[i][0] / diag[i], r[i][1] / diag[i]]).collect();
    let dot = |r: &[P2]| r.iter().zip(&diag).fold([0.0; 2], |a: P2, (q, w)| [a[0] + q[0] * q[0] / w, a[1] + q[1] * q[1] / w]);
    let mut rr = dot(&r);
    let goal = [rr[0] * exact * exact + 1e-18, rr[1] * exact * exact + 1e-18];
    let mut ad = vec![[0.0; 2]; n];
    for _ in 0..most {
        if rr[0] <= goal[0] && rr[1] <= goal[1] {
            break;
        }
        let mut da = [1e-300; 2];
        for i in 0..n {
            ad[i] = if free(i) { mul(&d, i) } else { [0.0; 2] };
            da = [da[0] + d[i][0] * ad[i][0], da[1] + d[i][1] * ad[i][1]];
        }
        let a = [rr[0] / da[0], rr[1] / da[1]];
        for i in 0..n {
            for k in 0..2 {
                x[i][k] += a[k] * d[i][k];
                r[i][k] -= a[k] * ad[i][k];
            }
        }
        let new = dot(&r);
        let b = [new[0] / rr[0].max(1e-300), new[1] / rr[1].max(1e-300)];
        rr = new;
        for i in 0..n {
            for k in 0..2 {
                d[i][k] = r[i][k] / diag[i] + b[k] * d[i][k];
            }
        }
    }
}

/// Places pieces (across, along) side by side on a roll without turning them. Gives the corner of
/// each piece and the length of roll used (cm). A piece wider than the roll is counted in strips.
pub fn lay_out(pieces: &[(f32, f32)], roll: f32) -> (Vec<(f32, f32)>, f32) {
    let wide = roll.max(1.0) as usize;
    let mut used = vec![0f32; wide];
    let mut at = vec![(0.0, 0.0); pieces.len()];
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|&a, &b| pieces[b].1.total_cmp(&pieces[a].1));
    for i in order {
        let (w, l) = pieces[i];
        let strips = (w / roll).ceil().max(1.0);
        let w = ((w.ceil() as usize).max(1)).min(wide);
        let top = |x: usize| used[x..x + w].iter().copied().fold(0.0, f32::max);
        let x = (0..=wide - w).min_by(|&a, &b| top(a).total_cmp(&top(b))).unwrap_or(0);
        at[i] = (x as f32, top(x));
        let y = top(x) + l * strips;
        used[x..x + w].fill(y);
    }
    (at, used.into_iter().fold(0.0, f32::max))
}
