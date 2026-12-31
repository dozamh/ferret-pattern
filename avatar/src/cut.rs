//! Cuts a curved sheet of foam into as few flat pieces as possible: in one piece at first, then with
//! darts where it bulges, and only then in more pieces.

use crate::field::par_map;
use crate::flat::{self, Flat};
use crate::garment::*;
use std::collections::{HashMap, HashSet};

/// Most a piece may be stretched or squeezed; foam gives way more than cloth.
pub const GIVE: f32 = 0.11;
/// Most darts (or pairs of darts) in one piece.
const DARTS: usize = 3;
/// Foam that must be left between a dart and any other edge (cm), or it tears.
const NECK: f32 = 4.0;

pub struct Cut {
    /// number of the piece each face is in, without gaps
    pub labels: Vec<u8>,
    /// darts as points of the whole sheet, from the edge of a piece inwards, with their piece
    pub darts: Vec<(usize, Vec<usize>)>,
    pub strain: f32,
}

fn edge(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// Corners of a face, each once.
fn ring(f: &[u32; 4]) -> Vec<usize> {
    let mut c: Vec<usize> = Vec::with_capacity(4);
    for &i in f {
        if !c.contains(&(i as usize)) {
            c.push(i as usize);
        }
    }
    c
}

/// Give the pieces numbers without gaps, in the order in which they come.
pub fn number(labels: &mut [u8]) {
    let mut new: Vec<u8> = Vec::new();
    for o in labels {
        let at = new.iter().position(|n| n == o).unwrap_or_else(|| {
            new.push(*o);
            new.len() - 1
        });
        *o = at as u8;
    }
}

fn count(labels: &[u8]) -> usize {
    labels.iter().copied().max().map_or(0, |l| l as usize + 1)
}

/// The points of a piece in the order in which `Garment::split_panel` puts them.
fn points(p: &Panel, labels: &[u8], l: u8) -> Vec<usize> {
    if labels.iter().all(|&k| k == 0) {
        return (0..p.p.len()).collect();
    }
    let mut seen = HashSet::new();
    p.faces.iter().zip(labels).filter(|q| *q.1 == l).flat_map(|q| q.0).map(|&i| i as usize).filter(|i| seen.insert(*i)).collect()
}

/// The first way of cutting that gives good pieces, or else the best of all.
pub fn best(p: &Panel, ways: impl IntoIterator<Item = Vec<u8>>) -> Cut {
    let mut best = Cut { labels: vec![0; p.faces.len()], darts: vec![], strain: f32::MAX };
    for mut labels in ways {
        number(&mut labels);
        let n = count(&labels);
        let found = par_map(n, 1, |l| {
            let ids = points(p, &labels, l as u8);
            let to: HashMap<usize, u32> = ids.iter().enumerate().map(|(k, &i)| (i, k as u32)).collect();
            let faces = p.faces.iter().zip(&labels).filter(|q| *q.1 == l as u8).map(|q| q.0.map(|i| to[&(i as usize)])).collect();
            let q = Panel { p: ids.iter().map(|&i| p.p[i]).collect(), flow: vec![], faces, ..p.clone() };
            let (darts, strain) = darts(&q);
            (darts.into_iter().map(|d| (l, d.into_iter().map(|i| ids[i]).collect::<Vec<_>>())).collect::<Vec<_>>(), strain)
        });
        let strain = found.iter().map(|f| f.1).fold(0.0, f32::max);
        if strain < best.strain {
            best = Cut { labels, darts: found.into_iter().flat_map(|f| f.0).collect(), strain };
        }
        if best.strain < GIVE {
            break;
        }
    }
    best
}

/// The pieces of a sheet with their darts, the seams between them, and its open `edges`.
pub fn assemble(p: Panel, cut: &Cut, names: &[String], seam: &str, edges: Vec<OpenEdge>) -> Garment {
    let to: Vec<HashMap<usize, usize>> = (0..names.len()).map(|l| points(&p, &cut.labels, l as u8).into_iter().enumerate().map(|(k, i)| (i, k)).collect()).collect();
    let mut g = Garment { name: seam.into(), panels: vec![p], seams: vec![], edges, fabrics: vec![], marks: vec![] };
    let parts: Vec<_> = names.iter().enumerate().skip(1).map(|(l, n)| (l as u8, n.clone(), 0, seam.to_string())).collect();
    g.split_panel(0, &cut.labels, &parts);
    g.panels[0].name = names[0].clone();
    for (l, d) in &cut.darts {
        let path: Vec<usize> = d.iter().map(|i| to[*l][i]).collect();
        dart(&mut g, *l, &path);
    }
    g
}

/// Slit a panel along a line of points from its edge inwards. Gives the points of the other side of
/// the slit; both sides share the last one.
fn slit(p: &mut Panel, path: &[usize]) -> Vec<usize> {
    let cut: HashSet<(usize, usize)> = path.windows(2).map(|w| edge(w[0], w[1])).collect();
    let mut new = path.to_vec();
    let old: Vec<Vec<usize>> = p.faces.iter().map(ring).collect();
    let runs = |c: &[usize], a: usize, b: usize| (0..c.len()).any(|k| c[k] == a && c[(k + 1) % c.len()] == b);
    for i in 0..path.len() - 1 {
        let v = path[i];
        let around: Vec<usize> = (0..old.len()).filter(|&f| old[f].contains(&v)).collect();
        // all faces around the point on the right of the slit
        let mut side: Vec<usize> = around.iter().copied().filter(|&f| runs(&old[f], path[i + 1], v) || (i > 0 && runs(&old[f], v, path[i - 1]))).collect();
        let mut k = 0;
        while k < side.len() {
            for &f in &around {
                let joined = || old[f].iter().any(|&x| x != v && old[side[k]].contains(&x) && !cut.contains(&edge(v, x)) && old[f].len() > 2 && beside(&old[f], v, x) && beside(&old[side[k]], v, x));
                if !side.contains(&f) && joined() {
                    side.push(f);
                }
            }
            k += 1;
        }
        new[i] = p.p.len();
        p.p.push(p.p[v]);
        if let Some(&f) = p.flow.get(v) {
            p.flow.push(f);
        }
        for f in side {
            p.faces[f].iter_mut().filter(|c| **c as usize == v).for_each(|c| *c = new[i] as u32);
        }
    }
    new
}

/// Whether two corners of a face follow each other.
fn beside(c: &[usize], a: usize, b: usize) -> bool {
    (0..c.len()).any(|k| edge(c[k], c[(k + 1) % c.len()]) == edge(a, b))
}

/// A dart in a panel of a garment: a slit whose sides are sewn together. Seams and open edges that
/// pass its mouth are parted there.
fn dart(g: &mut Garment, pi: usize, path: &[usize]) {
    let was = g.panels[pi].p.len();
    let other = slit(&mut g.panels[pi], path);
    let old = |i: usize| if i < was { i } else { path[i - was] };
    let mut now: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    for f in &g.panels[pi].faces {
        let c = ring(f);
        for k in 0..c.len() {
            let (a, b) = (c[k], c[(k + 1) % c.len()]);
            now.insert((old(a), old(b)), (a, b));
            now.insert((old(b), old(a)), (b, a));
        }
    }
    let step = |e: &EdgeRef, k: usize| {
        let s = (e.idx[k], e.idx[k + 1]);
        if e.panel == pi { now.get(&s).copied().unwrap_or(s) } else { s }
    };
    // where the steps of all sides still hang together
    let runs = |sides: &[&EdgeRef]| {
        let mut out: Vec<Vec<EdgeRef>> = Vec::new();
        for k in 0..sides[0].idx.len().saturating_sub(1) {
            let steps: Vec<_> = sides.iter().map(|e| step(e, k)).collect();
            match out.last_mut() {
                Some(l) if l.iter().zip(&steps).all(|(e, s)| e.idx.last() == Some(&s.0)) => l.iter_mut().zip(&steps).for_each(|(e, s)| e.idx.push(s.1)),
                _ => out.push(sides.iter().zip(&steps).map(|(e, s)| EdgeRef { panel: e.panel, idx: vec![s.0, s.1] }).collect()),
            }
        }
        out
    };
    let mut seams = Vec::new();
    for s in &g.seams {
        for mut r in runs(&[&s.a, &s.b]) {
            let b = r.pop().unwrap();
            seams.push(Seam { name: s.name.clone(), a: r.pop().unwrap(), b });
        }
    }
    seams.push(Seam { name: "Dart".into(), a: EdgeRef { panel: pi, idx: path.to_vec() }, b: EdgeRef { panel: pi, idx: other } });
    g.seams = seams;
    for e in &mut g.edges {
        e.parts = e.parts.iter().flat_map(|p| runs(&[p])).flatten().collect();
    }
}

/// How bad a flat piece is: strain, borders of a wrong length, and pieces that lie over themselves.
fn badness(p: &Panel, f: &Flat) -> f32 {
    let n = f.rim.len();
    let ends = |i: usize| (f.rim[i], f.rim[(i + 1) % n]);
    let round: f32 = (0..n).map(ends).map(|(a, b)| (p.p[a] - p.p[b]).len()).sum();
    let flat: f64 = (0..n).map(ends).map(|(a, b)| (f.uv[a][0] - f.uv[b][0]).hypot(f.uv[a][1] - f.uv[b][1])).sum();
    let long = (flat as f32 / round.max(1.0) - 1.0).abs();
    if folds_over(f) { 1.0 } else { f.strain.max(long * 5.0) }
}

fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether the cutting line of a piece crosses itself.
pub fn folds_over(f: &Flat) -> bool {
    let n = f.rim.len();
    let at = |i: usize| f.uv[f.rim[i % n]];
    (0..n).any(|i| {
        let (a, b) = (at(i), at(i + 1));
        (i + 2..n).any(|j| {
            let (c, d) = (at(j), at(j + 1));
            let apart = (0..2).any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k]));
            !apart && (j + 1) % n != i && turn(a, b, c) * turn(a, b, d) < 0.0 && turn(c, d, a) * turn(c, d, b) < 0.0
        })
    })
}

/// Lines across a net that go straight on from its edge, and how much it bulges at each point.
struct Lines {
    paths: Vec<Vec<usize>>,
    rim: Vec<usize>,
    bulge: Vec<f32>,
    /// the same point on the other side, in a piece that is the same left and right
    twin: Option<Vec<usize>>,
}

impl Lines {
    fn new(p: &Panel) -> Lines {
        let n = p.p.len();
        let mut of: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (k, f) in p.faces.iter().enumerate() {
            let c = ring(f);
            for i in 0..c.len() {
                of.entry(edge(c[i], c[(i + 1) % c.len()])).or_default().push(k);
            }
        }
        let mut next = vec![Vec::new(); n];
        let mut rim = vec![false; n];
        for (&(a, b), f) in &of {
            next[a].push(b);
            next[b].push(a);
            if f.len() == 1 {
                rim[a] = true;
                rim[b] = true;
            }
        }
        next.iter_mut().for_each(|l| l.sort_unstable());
        let mut bulge = vec![std::f32::consts::TAU; n];
        for t in p.tris() {
            for k in 0..3 {
                let (u, v) = (p.p[t[(k + 1) % 3]] - p.p[t[k]], p.p[t[(k + 2) % 3]] - p.p[t[k]]);
                bulge[t[k]] -= u.norm().dot(v.norm()).clamp(-1.0, 1.0).acos();
            }
        }
        (0..n).filter(|&i| rim[i]).for_each(|i| bulge[i] = 0.0);
        let mut paths = Vec::new();
        for r in (0..n).filter(|&i| rim[i]) {
            for &v in next[r].iter().filter(|&&v| of[&edge(r, v)].len() == 2 && !rim[v]) {
                let mut l = vec![r, v];
                loop {
                    let (a, b) = (l[l.len() - 2], l[l.len() - 1]);
                    // straight on is the edge that shares no face with the last one
                    let on: Vec<usize> = next[b].iter().copied().filter(|&c| c != a && !of[&edge(b, c)].iter().any(|f| of[&edge(a, b)].contains(f))).collect();
                    match on[..] {
                        [c] if next[b].len() == 4 && !rim[c] && !l.contains(&c) => l.push(c),
                        _ => break,
                    }
                }
                paths.push(l);
            }
        }
        let both = p.p.iter().any(|q| q.x > 0.5) && p.p.iter().any(|q| q.x < -0.5);
        let twin = both.then(|| {
            p.p.iter()
                .map(|q| {
                    let gap = |j: &usize| (p.p[*j].mirror_x() - *q).len();
                    (0..n).min_by(|i, j| gap(i).total_cmp(&gap(j))).filter(|j| gap(j) < 0.05)
                })
                .collect::<Option<Vec<_>>>()
        });
        Lines { paths, rim: (0..n).filter(|&i| rim[i]).collect(), bulge, twin: twin.flatten() }
    }
}

/// Darts that let a piece lie flat, and how bad it still is.
fn darts(p: &Panel) -> (Vec<Vec<usize>>, f32) {
    let first = |q: &Panel| flat::unfold(q).map_or(1.0, |f| badness(q, &f));
    let mut bad = first(p);
    if bad < GIVE {
        return (vec![], bad);
    }
    let lines = Lines::new(p);
    let long = |l: &[usize]| l.windows(2).map(|w| (p.p[w[1]] - p.p[w[0]]).len()).sum::<f32>();
    // a dart goes into the piece, not along its edge
    let clear = |l: &[usize], other: &[usize]| {
        let mut s = 0.0;
        l.windows(2).all(|w| {
            s += (p.p[w[1]] - p.p[w[0]]).len();
            other.iter().all(|&r| (p.p[r] - p.p[w[1]]).len() > (s * 0.7).min(NECK))
        })
    };
    // the most promising ones, well apart
    let mut all: Vec<(f32, Vec<usize>)> = Vec::new();
    for l in &lines.paths {
        let mut sum = 0.0;
        let best = (1..l.len()).map(|k| {
            sum += lines.bulge[l[k]];
            (sum, k)
        });
        let Some((score, k)) = best.filter(|b| long(&l[..=b.1]) > 4.0 && clear(&l[..=b.1], &lines.rim)).max_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
        if score > 0.01 {
            all.push((score, l[..=k].to_vec()));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut some: Vec<Vec<usize>> = Vec::new();
    for (_, l) in all {
        if some.len() < 14 && some.iter().all(|s| (p.p[s[0]] - p.p[l[0]]).len() > 3.5) {
            some.push(l);
        }
    }
    let mut now = p.clone();
    let mut out: Vec<Vec<usize>> = Vec::new();
    for _ in 0..DARTS {
        let used: HashSet<usize> = out.iter().flatten().copied().collect();
        let mut tries: Vec<Vec<Vec<usize>>> = Vec::new();
        for l in &some {
            for k in [l.len(), (l.len() * 2).div_ceil(3)] {
                let l = l[..k].to_vec();
                if l.len() < 2 || long(&l) < 3.5 || l.iter().any(|i| used.contains(i)) || !clear(&l, &used.iter().copied().collect::<Vec<_>>()) {
                    continue;
                }
                // the same on both sides
                let pair = match &lines.twin {
                    None => vec![l],
                    Some(t) => {
                        let m: Vec<usize> = l.iter().map(|&i| t[i]).collect();
                        if m == l {
                            vec![l]
                        } else if m.iter().any(|i| l.contains(i)) || !clear(&l, &m) {
                            continue;
                        } else {
                            vec![l, m]
                        }
                    }
                };
                tries.push(pair);
            }
        }
        let found = par_map(tries.len(), 1, |i| {
            let mut q = now.clone();
            let slits: Vec<(Vec<usize>, Vec<usize>)> = tries[i].iter().map(|l| (l.clone(), slit(&mut q, l))).collect();
            let Some(f) = flat::unfold_to(&q, 150, 0.02, 0.01) else { return 1.0 };
            // a dart that does not open is of no use, and one that would overlap cannot be cut
            let opens = slits.iter().all(|(a, b)| {
                let place = |v: usize| f.rim.iter().position(|&r| r == v).unwrap_or(0);
                let (u, v, tip) = (f.uv[a[0]], f.uv[b[0]], f.uv[a[a.len() - 1]]);
                let (i, j, n) = (place(a[0]), place(a[a.len() - 1]), f.rim.len());
                let (from, to) = if (j + n - i) % n == a.len() - 1 { (u, v) } else { (v, u) };
                turn(from, tip, to) < 0.0 && (u[0] - v[0]).hypot(u[1] - v[1]) > 0.4
            });
            if opens { badness(&q, &f) } else { 1.0 }
        });
        let Some(i) = (0..tries.len()).min_by(|&a, &b| found[a].total_cmp(&found[b])) else { break };
        if found[i] > bad * 0.93 {
            break;
        }
        for l in &tries[i] {
            slit(&mut now, l);
            out.push(l.clone());
        }
        bad = first(&now);
        if bad < GIVE {
            break;
        }
    }
    (out, bad)
}
