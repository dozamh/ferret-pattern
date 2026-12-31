//! How the flat foam pieces go together. Every two edges that are glued have a letter, and along
//! them numbered marks that meet: A1 on one edge belongs to A1 on the other. The letters follow the
//! order of the work: one part after the other, in each part its darts first.

use crate::body::Body;
use crate::field::par_map;
use crate::flat::Flat;
use crate::garment::{EdgeRef, Garment, Panel};
use crate::geom::*;
use crate::render::Camera;
use std::collections::{HashMap, HashSet};

type P2 = [f64; 2];

/// A place on the edge of a flat piece.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub panel: usize,
    pub at: P2,
    /// straight into the piece
    pub inward: P2,
    /// where its text goes
    pub text: P2,
}

/// Two edges that are glued together, or the two sides of a dart.
pub struct Join {
    pub letter: String,
    pub color: [u8; 3],
    pub dart: bool,
    /// number of the seam in the garment
    pub seam: usize,
    pub len: f32,
    /// the pieces on both sides
    pub panels: [usize; 2],
    /// "at the back", "on top"
    pub place: &'static str,
    /// mark 1, 2, 3 … on both edges
    pub marks: Vec<[Spot; 2]>,
    /// room for a big letter beside the middle of each edge
    pub big: [Option<P2>; 2],
    /// just above the filling: places along the join from its middle outwards, and the way out
    pub over: Vec<(V3, V3)>,
}

/// Pieces that end up as one part.
pub struct Part {
    pub name: String,
    pub joins: Vec<usize>,
}

#[derive(Default)]
pub struct Assembly {
    /// In the order of the work.
    pub joins: Vec<Join>,
    pub parts: Vec<Part>,
    /// Middles of the edges that stay open.
    pub open: Vec<Spot>,
    /// Where each piece's name goes.
    pub names: Vec<P2>,
}

/// Marks lie this far apart (cm).
const STEP: f32 = 5.0;
/// Height of a mark's text (cm).
const TEXT: f64 = 0.6;

const COLORS: [[u8; 3]; 8] = [[0xc6, 0x28, 0x28], [0x15, 0x57, 0xb0], [0x2e, 0x7d, 0x32], [0x7b, 0x1f, 0xa2], [0xb8, 0x4a, 0x00], [0x00, 0x69, 0x6e], [0xad, 0x14, 0x57], [0x4e, 0x34, 0x2e]];

/// A, B … Z, AA, AB … without I and O, which look like 1 and 0.
pub fn letters(mut i: usize) -> String {
    const ABC: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    let mut s = String::new();
    loop {
        s.insert(0, ABC[i % ABC.len()] as char);
        if i < ABC.len() {
            return s;
        }
        i = i / ABC.len() - 1;
    }
}

/// Whether a point lies inside a closed line.
pub fn within(rim: &[P2], q: P2) -> bool {
    (0..rim.len()).map(|i| (rim[i], rim[(i + 1) % rim.len()])).filter(|(a, b)| (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1])).count() % 2 == 1
}

/// Distance from a closed line, with lengths across counted `wide` times.
pub fn gap(rim: &[P2], q: P2, wide: f64) -> f64 {
    (0..rim.len())
        .map(|i| {
            let (a, b) = (rim[i], rim[(i + 1) % rim.len()]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let k = (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
            ((q[0] - a[0] - d[0] * k) * wide).hypot(q[1] - a[1] - d[1] * k)
        })
        .fold(f64::MAX, f64::min)
}

/// The place inside a border that is farthest from it, for the name.
fn roomiest(rim: &[P2]) -> P2 {
    let of = |k: usize| rim.iter().fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q[k]), a.1.max(q[k])));
    let (x, y) = (of(0), of(1));
    (0..24 * 24)
        .map(|i| [x.0 + (x.1 - x.0) * ((i % 24) as f64 + 0.5) / 24.0, y.0 + (y.1 - y.0) * ((i / 24) as f64 + 0.5) / 24.0])
        .filter(|q| within(rim, *q))
        // a name is wider than high
        .max_by(|a, b| gap(rim, *a, 0.6).total_cmp(&gap(rim, *b, 0.6)))
        .unwrap_or(rim[0])
}

/// Lengths along an edge of a panel, from its first point.
fn along(p: &Panel, e: &EdgeRef) -> Vec<f32> {
    let mut far = vec![0.0f32];
    for w in e.idx.windows(2) {
        far.push(far[far.len() - 1] + (p.p[w[1]] - p.p[w[0]]).len());
    }
    far
}

fn side(name: &str) -> &str {
    if name.ends_with(" L") { "L" } else if name.ends_with(" R") { "R" } else { "" }
}

impl Assembly {
    /// `sheet` is the thickness of the foam.
    pub fn new(g: &Garment, flats: &[Option<Flat>], sheet: f32) -> Assembly {
        let n = g.panels.len();
        if n == 0 || flats.iter().any(|f| f.as_ref().is_none_or(|f| f.rim.len() < 3)) {
            return Assembly::default();
        }
        let flats: Vec<&Flat> = flats.iter().flatten().collect();
        let rims: Vec<Vec<P2>> = flats.iter().map(|f| f.rim.iter().map(|&i| f.uv[i]).collect()).collect();
        // which pieces end up together
        let mut part: Vec<usize> = (0..n).collect();
        for s in &g.seams {
            let (a, b) = (part[s.a.panel], part[s.b.panel]);
            part.iter_mut().filter(|p| **p == a.max(b)).for_each(|p| *p = a.min(b));
        }
        let mut out = Assembly { names: rims.iter().map(|r| roomiest(r)).collect(), ..Default::default() };
        let normals: Vec<Vec<V3>> = g.panels.iter().map(outward).collect();
        let ahead: Vec<HashMap<usize, usize>> = flats.iter().map(|f| f.rim.iter().copied().zip(f.rim.iter().copied().cycle().skip(1)).collect()).collect();
        // texts already on each piece
        let mut taken: Vec<Vec<P2>> = out.names.iter().zip(&g.panels).zip(&rims).map(|((&q, p), rim)| {
            // small pieces have a smaller name
            let letter = 0.42f64.min(gap(rim, q, 1.0) * 0.06);
            let n = (p.name.len() as f64 * letter / 1.2).ceil() as i32;
            (-n..=n).map(|i| [q[0] + 1.2 * i as f64, q[1]]).collect()
        }).collect();
        // on an edge, `want` cm from its first point
        let spot = |e: &EdgeRef, far: &[f32], want: f32| {
            let f = flats[e.panel];
            let i = far.windows(2).position(|w| w[1] >= want).unwrap_or(far.len() - 2);
            let k = ((want - far[i]) / (far[i + 1] - far[i]).max(1e-4)).clamp(0.0, 1.0) as f64;
            let (a, b) = (f.uv[e.idx[i]], f.uv[e.idx[i + 1]]);
            let at = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
            // square to the edge around it, not only to one short step of it
            let near = |by: f32| e.idx.iter().zip(far).filter(|q| (*q.1 - want) * by > 0.0).min_by(|a, b| (a.1 - want - by).abs().total_cmp(&(b.1 - want - by).abs())).map_or(at, |q| f.uv[*q.0]);
            let (p, q) = (near(-1.2), near(1.2));
            let d = [q[0] - p[0], q[1] - p[1]];
            let l = d[0].hypot(d[1]).max(1e-9);
            // the piece lies on the left of its border, which runs counter-clockwise
            let s = if ahead[e.panel].get(&e.idx[i]) == Some(&e.idx[i + 1]) { 1.0 / l } else { -1.0 / l };
            Spot { panel: e.panel, at, inward: [-d[1] * s, d[0] * s], text: at }
        };
        let step = |s: &Spot, by: f64| [s.at[0] + s.inward[0] * by, s.at[1] + s.inward[1] * by];
        // the nearest free place for a text inside the piece, or beside it where it is too narrow
        let write = |s: &mut Spot, taken: &mut Vec<Vec<P2>>| {
            let rim = &rims[s.panel];
            let free = |q: P2, room: f64| within(rim, q) && gap(rim, q, 0.6) > room && taken[s.panel].iter().all(|t| ((q[0] - t[0]) * 0.55).hypot(q[1] - t[1]) > TEXT * 1.1);
            let deep = [1.45, 1.15, 1.9, 2.5];
            s.text = deep.iter().map(|&d| step(s, d)).find(|&q| free(q, TEXT * 0.6)).unwrap_or_else(|| step(s, -0.9));
            taken[s.panel].push(s.text);
        };

        let mut roots = part.clone();
        roots.sort_unstable();
        roots.dedup();
        for root in roots {
            let panels: Vec<usize> = (0..n).filter(|&p| part[p] == root).collect();
            let (mut lo, mut hi) = (v3(f32::MAX, f32::MAX, f32::MAX), v3(f32::MIN, f32::MIN, f32::MIN));
            for p in panels.iter().flat_map(|&p| &g.panels[p].p) {
                lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
                hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
            }
            // darts, then pieces of one side, then left and right, and the lid on the end last
            let mut seams: Vec<usize> = (0..g.seams.len()).filter(|&k| part[g.seams[k].a.panel] == root).collect();
            let len = |k: usize| along(&g.panels[g.seams[k].a.panel], &g.seams[k].a).last().copied().unwrap_or(0.0);
            let turn = |k: usize| {
                let s = &g.seams[k];
                let (a, b) = (side(&g.panels[s.a.panel].name), side(&g.panels[s.b.panel].name));
                if s.a.panel == s.b.panel { 0 } else if a.is_empty() != b.is_empty() { 3 } else if a != b { 2 } else { 1 }
            };
            seams.sort_by(|&a, &b| turn(a).cmp(&turn(b)).then(len(b).total_cmp(&len(a))).then(a.cmp(&b)));
            let first = out.joins.len();
            for k in seams {
                let s = &g.seams[k];
                let (mut a, mut b) = (s.a.clone(), s.b.clone());
                let at = |i: usize| g.panels[a.panel].p[a.idx[i]];
                let dart = a.panel == b.panel;
                // mark 1 is at the top; a dart begins at its mouth, and a tail at its base
                if !dart && !s.name.starts_with("Tail") && at(0).y < at(a.idx.len() - 1).y {
                    a.idx.reverse();
                    b.idx.reverse();
                }
                let far = along(&g.panels[a.panel], &a);
                let long = far[far.len() - 1];
                let count = (long / STEP).round().max(if dart || long > 4.0 { 2.0 } else { 1.0 }) as usize;
                let mut marks: Vec<[Spot; 2]> = (0..count).map(|m| long * (m as f32 + 0.5) / count as f32).map(|w| [spot(&a, &far, w), spot(&b, &far, w)]).collect();
                marks.iter_mut().flatten().for_each(|s| write(s, &mut taken));
                let mid = a.idx.iter().zip(&b.idx).map(|(&i, &j)| (g.panels[a.panel].p[i] + g.panels[b.panel].p[j]) * 0.5).fold(V3::default(), |s, p| s + p) * (1.0 / a.idx.len() as f32);
                let over = {
                    let mut order: Vec<usize> = (0..a.idx.len()).collect();
                    order.sort_by_key(|&i| i.abs_diff(a.idx.len() / 2));
                    order.retain(|i| i.abs_diff(a.idx.len() / 2).is_multiple_of((a.idx.len() / 9).max(1)));
                    order.into_iter().map(|i| {
                        let way = (normals[a.panel][a.idx[i]] + normals[b.panel][b.idx[i]]).norm();
                        ((g.panels[a.panel].p[a.idx[i]] + g.panels[b.panel].p[b.idx[i]]) * 0.5 + way * (sheet * 0.5 + 0.4), way)
                    }).collect()
                };
                let i = out.joins.len();
                out.joins.push(Join { letter: letters(i), color: COLORS[i % COLORS.len()], dart, seam: k, len: long, panels: [a.panel, b.panel], place: place(&s.name, side(&g.panels[a.panel].name), mid, lo, hi), marks, big: [None; 2], over });
            }
            out.parts.push(Part { name: together(&panels.iter().map(|&p| g.panels[p].name.as_str()).collect::<Vec<_>>()), joins: (first..out.joins.len()).collect() });
        }
        // big letters where there is still room
        for j in &mut out.joins {
            for (e, big) in j.big.iter_mut().enumerate() {
                let near = |m: usize| m.abs_diff(j.marks.len() / 2);
                let mut order: Vec<usize> = (0..j.marks.len()).collect();
                order.sort_by_key(|&m| near(m));
                *big = order.iter().flat_map(|&m| [3.4, 2.9, 4.2].map(|d| (m, d))).find_map(|(m, d)| {
                    let s = &j.marks[m][e];
                    let q = step(s, d);
                    (within(&rims[s.panel], q) && gap(&rims[s.panel], q, 1.0) > 1.2 && taken[s.panel].iter().all(|t| ((q[0] - t[0]) * 0.7).hypot(q[1] - t[1]) > 1.35)).then_some(q)
                });
                if let Some(q) = *big {
                    taken[j.panels[e]].push(q);
                }
            }
        }
        // what is left of each border stays open
        let glued: HashSet<(usize, usize, usize)> = g.seams.iter().flat_map(|s| [&s.a, &s.b]).flat_map(|e| e.idx.windows(2).map(|w| (e.panel, w[0].min(w[1]), w[0].max(w[1])))).collect();
        for (panel, f) in flats.iter().enumerate() {
            let m = f.rim.len();
            let free = |i: usize| {
                let (a, b) = (f.rim[i % m], f.rim[(i + 1) % m]);
                !glued.contains(&(panel, a.min(b), a.max(b)))
            };
            let from = (0..m).find(|&i| !free(i)).map_or(0, |i| i + 1);
            let mut i = from;
            while i < from + m {
                let n = (i..from + m).take_while(|&k| free(k)).count();
                if n > 0 {
                    let e = EdgeRef { panel, idx: (i..=i + n).map(|k| f.rim[k % m]).collect() };
                    let far = along(&g.panels[panel], &e);
                    if far[n] > 4.0 {
                        let mut s = spot(&e, &far, far[n] * 0.5);
                        write(&mut s, &mut taken);
                        out.open.push(s);
                    }
                }
                i += n + 1;
            }
        }
        out
    }

    /// What to do, part by part, in the order of the letters: glue foam or sew fabric.
    pub fn steps(&self, g: &Garment, sew: bool, len: impl Fn(f32) -> String) -> Vec<(String, Vec<String>)> {
        self.parts
            .iter()
            .map(|p| {
                let name = |i: usize| g.panels[i].name.as_str();
                let mut l: Vec<String> = p
                    .joins
                    .iter()
                    .map(|&j| {
                        let j = &self.joins[j];
                        let what = if j.dart { format!("{} the dart in {}", if sew { "Sew" } else { "Close" }, name(j.panels[0])) } else { format!("{} {} to {}, {}", if sew { "Sew" } else { "Glue" }, name(j.panels[0]), name(j.panels[1]), j.place) };
                        let (a, n) = (&j.letter, j.marks.len());
                        let marks = if n > 1 { format!("{a}1 on {a}1 to {a}{n} on {a}{n}") } else { format!("{a}1 on {a}1") };
                        format!("{a}: {what} ({}; {marks})", len(j.len))
                    })
                    .collect();
                if l.is_empty() {
                    l.push(format!("One piece, nothing to {}", if sew { "sew" } else { "glue" }));
                }
                if crate::paws::is_foam_toe(&p.name) {
                    l.push("Glue it to the front of the shoe, on its dotted line".into());
                }
                if p.name.contains(" layer ") {
                    l.push("Put it into the layer before it and glue the two together".into());
                }
                (p.name.clone(), l)
            })
            .collect()
    }

    /// Where the letters of the joins go on a picture of the filling: number of the join and place
    /// in the picture, only for those the camera can see past the filling and the `body`.
    pub fn tags(&self, g: &Garment, body: Option<&Body>, cam: &Camera, size: (f32, f32), apart: f32) -> Vec<(usize, (f32, f32))> {
        let mut out: Vec<(usize, (f32, f32))> = Vec::new();
        for (j, l) in self.seen(g, body, cam.basis().0).into_iter().enumerate() {
            let on: Vec<_> = l.into_iter().filter_map(|p| cam.on_screen(p, size)).filter(|q| q.0 > 0.0 && q.1 > 0.0 && q.0 < size.0 && q.1 < size.1).collect();
            let near = |q: &(f32, f32)| out.iter().map(|(_, o)| (o.0 - q.0).hypot(o.1 - q.1)).fold(f32::MAX, f32::min);
            // side by side where all places are taken
            let beside = on.first().map(|q| (1..8).map(|k| (q.0 + apart * k as f32, q.1)).find(|q| near(q) >= apart).unwrap_or(*q));
            out.extend(on.iter().find(|q| near(q) >= apart).copied().or(beside).map(|q| (j, q)));
        }
        out
    }

    /// The places of each join that `eye` can see, those near its middle first.
    fn seen(&self, g: &Garment, body: Option<&Body>, eye: V3) -> Vec<Vec<V3>> {
        let behind = |b: &Body, p: V3| {
            let way = (eye - p).norm();
            let mut t = 0.0;
            while t < 90.0 {
                let d = b.dist(p + way * t);
                if d < -0.3 {
                    return true;
                }
                t += d.max(0.8);
            }
            false
        };
        let tris: Vec<[V3; 3]> = g.panels.iter().flat_map(|p| p.faces.iter().flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]].map(|t| t.map(|i| p.p[i as usize])))).collect();
        par_map(self.joins.len(), 1, |j| {
            self.joins[j].over.iter().filter(|(p, way)| way.dot((eye - *p).norm()) > 0.2 && !tris.iter().any(|t| hit(*p, eye - *p, t)) && !body.is_some_and(|b| behind(b, *p))).map(|q| q.0).collect()
        })
    }
}

/// Whether a line from `o` along `d` goes through a triangle, before its end.
fn hit(o: V3, d: V3, t: &[V3; 3]) -> bool {
    let (e, f) = (t[1] - t[0], t[2] - t[0]);
    let h = d.cross(f);
    let k = e.dot(h);
    if k.abs() < 1e-9 {
        return false;
    }
    let s = o - t[0];
    let u = s.dot(h) / k;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = s.cross(e);
    let v = d.dot(q) / k;
    v >= 0.0 && u + v <= 1.0 && (1e-4..1.0).contains(&(f.dot(q) / k))
}

/// The way out of the filling at each point of a piece.
fn outward(p: &Panel) -> Vec<V3> {
    let mut n = vec![V3::default(); p.p.len()];
    for f in &p.faces {
        let v = f.map(|i| p.p[i as usize]);
        let w = (v[2] - v[0]).cross(v[3] - v[1]);
        f.iter().for_each(|&i| n[i as usize] += w);
    }
    n.iter().map(|v| v.norm()).collect()
}

/// Where on a part two edges meet.
fn place(seam: &str, side: &str, mid: V3, lo: V3, hi: V3) -> &'static str {
    match seam {
        "Tail top" => return "along the top",
        "Tail bottom" => return "along the underside",
        "Tail fin edge" => return "along the hind edge of the fin",
        s if s.starts_with("Tail base") => return "around the base",
        s if s.starts_with("Tail") => return "where they meet",
        _ => {}
    }
    let size = hi - lo;
    let d = mid - (lo + hi) * 0.5;
    let out = if side == "R" { -d.x } else { d.x } / size.x.max(1.0);
    let (up, front) = (d.y / size.y.max(1.0), d.z / size.z.max(1.0));
    let most = out.abs().max(up.abs()).max(front.abs());
    if most < 0.12 {
        "in the middle"
    } else if front.abs() == most {
        if front > 0.0 { "at the front" } else { "at the back" }
    } else if up.abs() == most {
        if up > 0.0 { "at the top" } else { "at the bottom" }
    } else if side.is_empty() {
        if out > 0.0 { "on the left" } else { "on the right" }
    } else if out > 0.0 {
        "on the outside"
    } else {
        "on the inside"
    }
}

/// The words the names of some pieces have in common.
fn together(names: &[&str]) -> String {
    let bare: Vec<Vec<&str>> = names.iter().map(|n| n.strip_suffix(side(n)).unwrap_or(n).split_whitespace().collect()).collect();
    let n = (0..bare[0].len()).take_while(|&k| bare.iter().all(|b| b.get(k) == Some(&bare[0][k]))).count().max(1);
    let end = side(names[0]);
    let mut s = bare[0][..n].join(" ");
    if !end.is_empty() && names.iter().all(|n| side(n) == end) {
        s = format!("{s} {end}");
    }
    s
}
