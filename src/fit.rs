//! A garment that came from Ferret Fit (the avatar creator), as it arrived. Kept with the
//! project, so that a later version of it can take its place without losing the work done here:
//! what is still as it arrived follows Ferret Fit, what was changed here stays.

use crate::drawn::{Curve, CurveState, Tag, CORNER};
use crate::io::ProjectData;
use crate::mesh::{add, dot, len, scale, sub, Mesh, V3};
use crate::pattern::Fabric;
use crate::surface::{Surf, SurfPt};
use crate::unfold::V2;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

#[derive(Clone)]
pub struct Fit {
    /// the client's name
    pub who: String,
    /// the Ferret Fit project, to open it there again
    pub doc: String,
    /// polygons of the uncut model that are not part of it; they come first
    pub other: usize,
    /// where it stands: added to every place that comes from Ferret Fit
    pub at: V3,
    /// its model as it arrived, where it stands in this project
    pub mesh: Arc<Mesh>,
    pub pieces: Vec<Piece>,
    /// its own seams, on `mesh`
    pub seams: Vec<(String, Curve)>,
    pub fabrics: Vec<Fabric>,
}

/// One piece as Ferret Fit cut it.
#[derive(Clone)]
pub struct Piece {
    /// the same in every version
    pub key: String,
    /// its polygons on the model
    pub first: usize,
    pub count: usize,
    /// None: closed all around, it has no flat shape
    pub lies: Option<Lies>,
}

/// How a piece arrived on the fabric.
#[derive(Clone)]
pub struct Lies {
    pub name: String,
    /// key of its fabric
    pub fabric: String,
    pub angle: f64,
    pub dir: Option<f64>,
    pub mirror: bool,
    pub grain3: Option<V3>,
    /// its middle, from the corner of the fabric
    pub at: V2,
}

/// Whether a fabric is one of the fur palette of Ferret Fit.
pub fn is_fur(key: &str) -> bool {
    key.starts_with("fur/")
}

/// Whether a piece or a fabric is part of the filling, not of the garment.
pub fn is_filling(key: &str) -> bool {
    key.starts_with("filling/")
}

impl Fit {
    /// The piece a polygon of `mesh` belongs to.
    pub fn piece_of(&self, poly: usize) -> Option<usize> {
        self.pieces.iter().position(|p| (p.first..p.first + p.count).contains(&poly))
    }

    /// With the parts of an older version that `hold` names put before its own.
    pub fn after(&self, old: &Fit, hold: &dyn Fn(&str) -> bool) -> Fit {
        let held = |p: usize| old.piece_of(p).is_some_and(|k| hold(&old.pieces[k].key));
        let (m, at, _) = part(&old.mesh, held);
        let mut f = self.clone();
        if m.polys.is_empty() {
            return f;
        }
        let (n, t, was, is) = (m.polys.len(), m.tris.len(), tri_starts(&old.mesh), tri_starts(&m));
        f.pieces.iter_mut().for_each(|p| p.first += n);
        f.seams.iter_mut().flat_map(|s| &mut s.1.pts).for_each(|p| p.tri += t);
        let pieces = old.pieces.iter().filter(|p| hold(&p.key)).map(|p| Piece { first: at.get(p.first).copied().flatten().unwrap_or(0), ..p.clone() });
        f.pieces.splice(0..0, pieces.collect::<Vec<_>>());
        let seams = old.seams.iter().filter_map(|(key, c)| Some((key.clone(), renumber(c, &old.mesh, &at, &was, &is)?)));
        f.seams.splice(0..0, seams.collect::<Vec<_>>());
        f.fabrics.extend(old.fabrics.iter().filter(|b| hold(&b.fit)).cloned());
        f.mesh = Arc::new(join(&m, &self.mesh));
        f
    }
}

/// A line on a part of a model (see `part`), for that part. None: it is not all there.
pub fn renumber(c: &Curve, old: &Mesh, at: &[Option<usize>], was: &[usize], is: &[usize]) -> Option<Curve> {
    let mut c = c.clone();
    for p in c.pts.iter_mut() {
        let poly = *old.tri_poly.get(p.tri)?;
        p.tri = p.tri - was[poly] + is[at[poly]?];
    }
    Some(c)
}

/// Read what Ferret Fit wrote besides the project itself, and whether the garment and the
/// filling were sent. `lies` of the pieces are filled in when they are laid out here.
pub fn sent(text: &str, p: &ProjectData, cs: &CurveState) -> Option<(Fit, [bool; 2])> {
    let mut parts = [true; 2];
    let mut f = Fit { who: String::new(), doc: String::new(), other: 0, at: [0.0; 3], mesh: Arc::new(p.mesh.clone()), pieces: Vec::new(), seams: Vec::new(), fabrics: p.fabrics.clone() };
    let mut any = false;
    for line in text.lines() {
        let (head, rest) = line.split_once(' ').unwrap_or((line, ""));
        match head {
            "sent" => {
                f.who = rest.to_string();
                any = true;
            }
            "sentdoc" => f.doc = rest.to_string(),
            "sentparts" => rest.split(' ').zip(&mut parts).for_each(|(x, p)| *p = x != "0"),
            "sentpiece" => {
                let t: Vec<&str> = rest.splitn(3, ' ').collect();
                if let (&[a, b, key], true) = (&t[..], any) {
                    let (first, count) = (a.parse().ok()?, b.parse().ok()?);
                    if usize::checked_add(first, count)? > p.mesh.polys.len() {
                        return None;
                    }
                    f.pieces.push(Piece { key: key.to_string(), first, count, lies: None });
                }
            }
            "sentseam" => {
                let (i, key) = rest.split_once(' ')?;
                f.seams.push((key.to_string(), cs.curves.get(i.parse::<usize>().ok()?)?.clone()));
            }
            _ => {}
        }
    }
    (any && f.seams.len() == cs.curves.len()).then_some((f, parts))
}

// ------------------------------------------------------------------ in the project file

pub fn save_text(f: &Fit, base: &Mesh) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "fit {} {} {} {} {}", f.other, f.at[0], f.at[1], f.at[2], f.who);
    let _ = writeln!(s, "fitdoc {}", f.doc);
    // the model is only written when the one in the project is not the same any more
    let now = base.polys.get(f.other..).unwrap_or_default();
    let same = |a: &Vec<usize>, b: &Vec<usize>| a.len() == b.len() && a.iter().zip(b).all(|(&v, &w)| base.pos[v] == f.mesh.pos[w]);
    if now.len() != f.mesh.polys.len() || !now.iter().zip(&f.mesh.polys).all(|(a, b)| same(a, b)) {
        for p in &f.mesh.pos {
            let _ = writeln!(s, "fitv {} {} {}", p[0], p[1], p[2]);
        }
        for p in &f.mesh.polys {
            let _ = writeln!(s, "fitf {}", p.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" "));
        }
    }
    for p in &f.pieces {
        let _ = writeln!(s, "fitpiece {} {} {}", p.first, p.count, p.key);
        if let Some(l) = &p.lies {
            let dir = l.dir.map_or("-".into(), |d| d.to_string());
            let g = l.grain3.map_or("- - -".into(), |g| format!("{} {} {}", g[0], g[1], g[2]));
            let _ = writeln!(s, "fitlies {} {dir} {} {} {} {g} {}\t{}", l.angle, l.at[0], l.at[1], l.mirror as u8, l.fabric, l.name.replace(['\n', '\t'], " "));
        }
    }
    for (key, c) in &f.seams {
        // 0 and 1: seams; 2 and 3: lines that are only marked
        let marked = 2 * (c.role == crate::drawn::CurveRole::Marking) as u8;
        let _ = writeln!(s, "fitseam {} {key}", c.closed as u8 + marked);
        for p in &c.pts {
            let _ = writeln!(s, "fitpt {} {} {} {}", p.tri, p.bary[0], p.bary[1], p.bary[2]);
        }
    }
    for b in &f.fabrics {
        let c = b.color;
        let _ = writeln!(s, "fitfab {} {} {} {} {} {} {} {} {} {}\t{}", c[0], c[1], c[2], b.allowance, b.length, b.pile.length, b.pile.density, b.pile.structure, b.pile.bend, b.fit, b.name.replace(['\n', '\t'], " "));
    }
    s
}

/// `base` is the uncut model of the same file.
pub fn load_text(text: &str, base: &Mesh) -> Option<Fit> {
    let mut f: Option<Fit> = None;
    let (mut pos, mut polys) = (Vec::new(), Vec::new());
    for line in text.lines() {
        let (head, rest) = line.split_once(' ').unwrap_or((line, ""));
        if head == "fit" {
            let t: Vec<&str> = rest.splitn(5, ' ').collect();
            let n = |k: usize| t.get(k).and_then(|x| x.parse::<f64>().ok());
            f = Some(Fit { who: t.get(4).copied().unwrap_or("").into(), doc: String::new(), other: t[0].parse().ok()?, at: [n(1)?, n(2)?, n(3)?], mesh: Arc::new(Mesh::build("", vec![], vec![])), pieces: vec![], seams: vec![], fabrics: vec![] });
            continue;
        }
        let Some(f) = f.as_mut().filter(|_| head.starts_with("fit")) else { continue };
        let nums: Vec<f64> = if head == "fitdoc" { vec![] } else { rest.split_whitespace().map_while(|x| x.parse().ok()).collect() };
        match head {
            "fitdoc" => f.doc = rest.to_string(),
            "fitv" if nums.len() == 3 => pos.push([nums[0], nums[1], nums[2]]),
            "fitf" => polys.push(nums.iter().map(|&x| x as usize).collect::<Vec<_>>()),
            "fitpiece" => {
                let t: Vec<&str> = rest.splitn(3, ' ').collect();
                let &[a, b, key] = &t[..] else { return None };
                f.pieces.push(Piece { key: key.into(), first: a.parse().ok()?, count: b.parse().ok()?, lies: None });
            }
            "fitlies" => {
                let t: Vec<&str> = rest.splitn(9, ' ').collect();
                let n = |k: usize| t.get(k).and_then(|x| x.parse::<f64>().ok());
                let (fabric, name) = t.get(8)?.split_once('\t')?;
                let grain3 = n(5).zip(n(6)).zip(n(7)).map(|((a, b), c)| [a, b, c]);
                f.pieces.last_mut()?.lies = Some(Lies { name: name.into(), fabric: fabric.into(), angle: n(0)?, dir: n(1), at: [n(2)?, n(3)?], mirror: t[4] == "1", grain3 });
            }
            "fitseam" => {
                let (closed, key) = rest.split_once(' ')?;
                let kind: u8 = closed.parse().ok()?;
                let mut c = Curve::new(if kind > 1 { crate::drawn::CurveRole::Marking } else { crate::drawn::CurveRole::Seam }, 0);
                c.closed = kind % 2 == 1;
                f.seams.push((key.into(), c));
            }
            "fitpt" if nums.len() == 4 => {
                let c = &mut f.seams.last_mut()?.1;
                c.pts.push(SurfPt { tri: nums[0] as usize, bary: [nums[1], nums[2], nums[3]] });
                c.handles.push(CORNER);
            }
            "fitfab" => {
                let t: Vec<&str> = rest.splitn(10, ' ').collect();
                let n: Vec<f64> = t.iter().take(9).filter_map(|x| x.parse().ok()).collect();
                let (&[r, g, b, allow, length, p0, p1, p2, p3], Some((key, name))) = (&n[..], t.get(9).and_then(|k| k.split_once('\t'))) else { return None };
                let mut x = Fabric::new(name, [r as u8, g as u8, b as u8], allow);
                (x.length, x.fit) = (length, key.into());
                x.pile = crate::pattern::Pile { length: p0, density: p1, structure: p2, bend: p3 };
                f.fabrics.push(x);
            }
            _ => {}
        }
    }
    let mut f = f?;
    f.mesh = Arc::new(if polys.is_empty() { part(base, |p| p >= f.other).0 } else { Mesh::build(&base.name, pos, polys) });
    // nothing in the file may point outside the model
    let (np, nt) = (f.mesh.polys.len(), f.mesh.tris.len());
    let ok = f.other <= base.polys.len() && f.pieces.iter().all(|p| p.first.checked_add(p.count).is_some_and(|e| e <= np)) && f.seams.iter().all(|s| !s.1.pts.is_empty() && s.1.pts.iter().all(|p| p.tri < nt));
    ok.then_some(f)
}

// ------------------------------------------------------------------ parts of a model

/// The polygons for which `keep` holds, as a model of their own in the same order. With it, for
/// each polygon and each point of the old model its number in the new one.
pub fn part(m: &Mesh, keep: impl Fn(usize) -> bool) -> (Mesh, Vec<Option<usize>>, HashMap<usize, usize>) {
    let mut points: HashMap<usize, usize> = HashMap::new();
    let (mut pos, mut polys, mut at) = (Vec::new(), Vec::new(), vec![None; m.polys.len()]);
    for (p, poly) in m.polys.iter().enumerate().filter(|x| keep(x.0)) {
        at[p] = Some(polys.len());
        polys.push(
            poly.iter()
                .map(|&v| {
                    *points.entry(v).or_insert_with(|| {
                        pos.push(m.pos[v]);
                        pos.len() - 1
                    })
                })
                .collect(),
        );
    }
    (Mesh::build(&m.name, pos, polys), at, points)
}

/// Two models as one: the points and polygons of `b` follow those of `a`.
pub fn join(a: &Mesh, b: &Mesh) -> Mesh {
    let n = a.pos.len();
    let polys = a.polys.iter().cloned().chain(b.polys.iter().map(|p| p.iter().map(|v| v + n).collect())).collect();
    Mesh::build(&a.name, a.pos.iter().chain(&b.pos).copied().collect(), polys)
}

/// The first triangle of every polygon, and the number of triangles.
pub fn tri_starts(m: &Mesh) -> Vec<usize> {
    let mut out = Vec::with_capacity(m.polys.len() + 1);
    let mut n = 0;
    for p in &m.polys {
        out.push(n);
        n += p.len() - 2;
    }
    out.push(n);
    out
}

// ------------------------------------------------------------------ from one version to the next

/// Finds places of the old version on the new one: the same spot of the same piece. Where the
/// net of the piece is another one: on a seam the same share of its length, else the same place
/// in the box around the piece.
pub struct Way<'a> {
    old: &'a Fit,
    new: &'a Fit,
    pub from: Surf,
    pub to: Surf,
    /// per piece of the old version: the one it is now, and whether its net is the same
    pieces: Vec<Option<(usize, bool)>>,
    /// per seam of the old version its line, and the line it is now
    seams: Vec<Option<(Vec<V3>, Vec<V3>)>>,
    old_tris: Vec<usize>,
    new_tris: Vec<usize>,
    /// single pieces of the new version, where the net is not the same
    alone: RefCell<HashMap<usize, Surf>>,
}

impl<'a> Way<'a> {
    pub fn new(old: &'a Fit, new: &'a Fit) -> Way<'a> {
        let (from, to) = (Surf::new(old.mesh.clone()), Surf::new(new.mesh.clone()));
        // the net of a piece, whatever its points are called
        let net = |f: &Fit, p: &Piece| part(&f.mesh, |q| (p.first..p.first + p.count).contains(&q)).0.polys;
        let pieces = old
            .pieces
            .iter()
            .map(|p| new.pieces.iter().position(|q| q.key == p.key).map(|k| (k, p.count == new.pieces[k].count && net(old, p) == net(new, &new.pieces[k]))))
            .collect();
        let line = |s: &Surf, c: &Curve| c.pts.iter().map(|p| s.pt(p)).collect::<Vec<_>>();
        let seams = old.seams.iter().map(|(key, c)| new.seams.iter().find(|n| n.0 == *key).map(|n| (line(&from, c), line(&to, &n.1)))).collect();
        Way { from, to, pieces, seams, old_tris: tri_starts(&old.mesh), new_tris: tri_starts(&new.mesh), alone: RefCell::default(), old, new }
    }

    /// The old piece a place lies on.
    pub fn piece_at(&self, q: V3) -> Option<usize> {
        self.old.piece_of(self.from.mesh.tri_poly.get(self.from.closest(q).tri).copied()?)
    }

    /// Where a place of the old version is now. None: that piece is gone.
    pub fn go(&self, q: V3) -> Option<SurfPt> {
        let hit = self.from.closest(q);
        let k = self.old.piece_of(self.from.mesh.tri_poly[hit.tri])?;
        if let Some((n, true)) = self.pieces[k] {
            let (was, is) = (&self.old.pieces[k], &self.new.pieces[n]);
            return Some(SurfPt { tri: hit.tri - self.old_tris[was.first] + self.new_tris[is.first], bary: hit.bary });
        }
        let near = self.from.diag * 1e-3;
        let mut best: Option<(f64, V3)> = None;
        for (a, b) in self.seams.iter().flatten() {
            if let Some((d, share)) = share_of(a, q).filter(|x| x.0 < near && best.is_none_or(|b| x.0 < b.0)) {
                best = Some((d, at_share(b, share)));
            }
        }
        if let Some((_, p)) = best {
            return Some(self.to.closest(p));
        }
        let (n, _) = self.pieces[k]?;
        let (was, is) = (&self.old.pieces[k], &self.new.pieces[n]);
        // the net is another one: the same place in the box around the piece
        let (a, b) = (bounds(&self.old.mesh, was), bounds(&self.new.mesh, is));
        let p = fit_box(self.from.pt(&hit), a, b);
        let mut alone = self.alone.borrow_mut();
        let s = alone.entry(n).or_insert_with(|| Surf::new(Arc::new(part(&self.new.mesh, |p| (is.first..is.first + is.count).contains(&p)).0)));
        let mut on = s.closest(p);
        on.tri += self.new_tris[is.first];
        Some(on)
    }

    /// An offset from a place (the handle of a line) on the new version.
    pub fn turn(&self, q: V3, v: V3) -> V3 {
        let (Some(a), Some(b)) = (self.go(q), self.go(add(q, v))) else { return v };
        // (what sticks out of the surface stays as it is)
        let flat = sub(self.from.pt(&self.from.closest(add(q, v))), self.from.pt(&self.from.closest(q)));
        let w = add(sub(self.to.pt(&b), self.to.pt(&a)), sub(v, flat));
        let r = len(w) / len(v).max(1e-9);
        if (0.4..2.5).contains(&r) { w } else { v }
    }

    /// Which seam of the old version this line still is. `now`: where the points of those seams
    /// are on the model as it is now (refined since, maybe).
    pub fn untouched(&self, c: &Curve, places: &[V3], now: &[Vec<V3>], slack: f64) -> Option<usize> {
        if c.color.is_some() || (0..c.pts.len()).any(|k| c.handle(k) != CORNER) {
            return None;
        }
        self.old.seams.iter().zip(now).position(|((_, o), at)| (o.closed, o.role) == (c.closed, c.role) && at.len() == places.len() && at.iter().zip(places).all(|(p, q)| len(sub(*p, *q)) < slack))
    }
}

/// The tags of the parts of a line, for a line with another number of parts.
pub fn respan(parts: &[Tag], n: usize) -> Vec<Tag> {
    if parts.is_empty() {
        return Vec::new();
    }
    (0..n).map(|i| parts[((i as f64 + 0.5) / n as f64 * parts.len() as f64) as usize]).collect()
}

fn bounds(m: &Mesh, p: &Piece) -> (V3, V3) {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for &v in m.polys[p.first..p.first + p.count].iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(m.pos[v][k]);
            hi[k] = hi[k].max(m.pos[v][k]);
        }
    }
    (lo, hi)
}

/// The place in box `b` that p has in box `a`.
pub fn fit_box(p: V3, a: (V3, V3), b: (V3, V3)) -> V3 {
    std::array::from_fn(|k| {
        let w = a.1[k] - a.0[k];
        if w > 1e-6 { b.0[k] + (p[k] - a.0[k]) / w * (b.1[k] - b.0[k]) } else { p[k] + b.0[k] - a.0[k] }
    })
}

/// How far a place is from a line, and which share of its length lies before the nearest spot.
fn share_of(l: &[V3], q: V3) -> Option<(f64, f64)> {
    let total: f64 = l.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
    let mut done = 0.0;
    let mut best: Option<(f64, f64)> = None;
    for w in l.windows(2) {
        let e = sub(w[1], w[0]);
        let t = (dot(sub(q, w[0]), e) / dot(e, e).max(1e-18)).clamp(0.0, 1.0);
        let d = len(sub(add(w[0], scale(e, t)), q));
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, (done + t * len(e)) / total.max(1e-9)));
        }
        done += len(e);
    }
    best
}

fn at_share(l: &[V3], share: f64) -> V3 {
    let total: f64 = l.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
    let mut left = share * total;
    for w in l.windows(2) {
        let d = len(sub(w[1], w[0]));
        if left <= d {
            return add(w[0], scale(sub(w[1], w[0]), left / d.max(1e-12)));
        }
        left -= d;
    }
    l[l.len() - 1]
}
