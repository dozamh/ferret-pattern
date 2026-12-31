//! Drawing and editing seams and markings as curves on the model.
//!
//! Everything here works on the uncut model (`surf`); after each change `recut` cuts it along
//! all curves again and the pattern follows.

use super::*;
use crate::drawn::{self, Curve, CurvePath, CurveRole, HMode, Handle, OnCurve, Tag, CORNER};
use crate::mesh::V3;
use crate::surface::{Loc, SPath, Surf, SurfPt};
use crate::view3d;
use egui::{Align2, FontId, Shape};

/// A line being drawn.
pub(super) struct Drawing {
    pub c: Curve,
    /// freehand: the raw stroke while the mouse button is down
    pub stroke: Vec<SurfPt>,
}

/// A change made by dragging: the state before it, so every step starts from there.
pub(super) struct Edit {
    before: Snapshot,
    joins: Vec<Join>,
    /// the curves every step of the drag starts from
    start: Vec<Curve>,
    from: Pos2,
    moved: bool,
    /// the model shown is older than the curve
    stale: bool,
}

/// A point of a curve that lies on another curve and stays on it when that one changes.
#[derive(Clone, Copy)]
pub(super) struct Join {
    curve: usize,
    /// control point
    k: usize,
    host: usize,
    at: OnCurve,
    pos: V3,
}

/// Where the pen lands.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Magnet {
    None,
    /// the first point of this line: closes it
    Close,
    /// the open end of another line: the two become one line
    End,
    Point,
    Seam,
    Border,
    /// the center line of the model
    Middle,
    /// a handle running exactly along the line its point is on, or square to it
    Along,
    Square,
}

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub pt: SurfPt,
    pub q: V3,
    pub m: Magnet,
}

pub(super) const C_MARK: Color32 = Color32::from_rgb(0x3f, 0xd0, 0xe0);
pub(super) const C_RELIEF: Color32 = Color32::from_rgb(0x8c, 0xe0, 0x4a);
/// Lines that do not cut.
pub(super) const C_GUIDE: Color32 = Color32::from_rgb(0xc0, 0xb0, 0xff);
/// Screen distances (px) at which the pen snaps.
const SNAP_POINT: f32 = 14.0;
const SNAP_LINE: f32 = 12.0;
const SNAP_CENTER: f32 = 12.0;
/// The center line shows when the mouse is this close.
const SHOW_CENTER: f32 = 24.0;
const C_CENTER: Color32 = Color32::from_rgb(0x8a, 0xd0, 0xff);
/// Recutting faster than this happens live while dragging.
const LIVE_MS: f32 = 60.0;

/// A stretch of a line between two of its points, or a point and a place where another line
/// crosses it: part of one span.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Part {
    pub span: usize,
    pub from: f64,
    pub to: f64,
}

pub(super) fn tag_color(t: Tag) -> Color32 {
    match t {
        Tag::Plain => C_SEAM,
        Tag::Marking => C_MARK,
        Tag::Relief => C_RELIEF,
    }
}
pub(super) fn line_color(c: &Curve) -> Color32 {
    match (c.role, c.tag) {
        (CurveRole::Marking, _) => C_GUIDE,
        (_, t) => tag_color(t),
    }
}
fn line_name(c: &Curve) -> &'static str {
    match (c.role, c.tag) {
        (CurveRole::Marking, _) => "Guide line",
        (_, Tag::Plain) => "Seam",
        (_, Tag::Marking) => "Marking",
        (_, Tag::Relief) => "Relief seam",
    }
}

impl App {
    pub(super) fn is_draw_tool(&self) -> bool {
        self.tool == Tool::Seam
    }

    pub(super) fn set_tool(&mut self, t: Tool) {
        if self.tool != t {
            self.drawing = None;
        }
        self.tool = t;
        self.message = match t {
            Tool::Seam => match self.draw_mode {
                DrawMode::Around => "Drag a line across the model: it is cut all the way around there · Shift keeps the line straight".into(),
                DrawMode::Straight => "Drag a straight line, or click points: straight lines between them · click the first point to close".into(),
                DrawMode::Draw => "Drag to draw freehand (hold Shift: straight line), or click points for a smooth curve · click the first point to close".into(),
            },
            Tool::Grain => "Drag across a piece to set which way its grain runs".into(),
            Tool::Point => "Point at the model or at a flat piece: the same place shows in both views · click leaves the point there".into(),
            Tool::Select => String::new(),
        };
    }

    // ------------------------------------------------------------ the uncut model

    /// Use `base` as the uncut model.
    pub(super) fn set_base(&mut self, base: Arc<Mesh>) {
        self.surf = Arc::new(Surf::new(base.clone()));
        self.path_cache.borrow_mut().clear();
        self.center_cache.replace(None);
        self.layer_cache.replace(None);
        self.cs.base = Some(base);
    }

    /// A curve laid out on the surface (kept until the model changes).
    pub(super) fn path(&self, c: &Curve) -> Option<Arc<CurvePath>> {
        let mut cache = self.path_cache.borrow_mut();
        let same = |x: &Curve| x.closed == c.closed && x.pts == c.pts && x.handles == c.handles;
        if let Some(i) = cache.iter().position(|x| same(&x.0)) {
            return cache[i].1.clone();
        }
        let p = drawn::curve_path(&self.surf, c).map(Arc::new);
        if cache.len() > 600 {
            cache.drain(..300);
        }
        cache.push((c.clone(), p.clone()));
        p
    }

    pub(super) fn mirror_vec(&self, v: V3) -> V3 {
        let mut r = v;
        r[self.sym_axis] = -r[self.sym_axis];
        r
    }

    /// The same place on the other side of the model's middle.
    pub(super) fn mirror_at(&self, q: V3) -> V3 {
        let mut r = q;
        r[self.sym_axis] = 2.0 * self.mid() - r[self.sym_axis];
        r
    }

    /// Position of the mirror plane along its axis.
    fn mid(&self) -> f64 {
        let (lo, hi) = self.surf.mesh.bounds();
        (lo[self.sym_axis] + hi[self.sym_axis]) * 0.5
    }

    fn mirror_pt(&self, p: &SurfPt) -> SurfPt {
        self.surf.closest(self.mirror_at(self.surf.pt(p)))
    }

    fn mirror_handle(&self, h: &Handle) -> Handle {
        Handle { mode: h.mode, set: h.set.map(|(a, b)| (self.mirror_vec(a), self.mirror_vec(b))) }
    }

    /// Cut the model again along every curve and update the pattern. `map`: when the uncut
    /// model itself changed, the old polygon each of its polygons came from.
    pub(super) fn recut(&mut self, map: Option<&[usize]>) {
        let t0 = std::time::Instant::now();
        if self.mesh.polys.is_empty() {
            return;
        }
        let paths: Vec<_> = self.cs.curves.iter().map(|c| self.path(c)).collect();
        let b = drawn::build(&self.surf, &self.cs.curves, &paths, self.cs.open_anyway);
        // each new polygon takes the piece of the old polygon nearest to it on the same base face
        let mut old_of: HashMap<usize, Vec<usize>> = HashMap::new();
        for (p, &bp) in self.cs.poly_base.iter().enumerate() {
            old_of.entry(bp).or_default().push(p);
        }
        let centre = |m: &Mesh, p: usize| -> V3 {
            let c = m.polys[p].iter().fold([0.0; 3], |c, &v| mesh::add(c, m.pos[v]));
            mesh::scale(c, 1.0 / m.polys[p].len().max(1) as f64)
        };
        let old = self.mesh.clone();
        let parent: Vec<usize> = (0..b.mesh.polys.len())
            .map(|p| {
                let bp = b.poly_base[p];
                let bp = map.and_then(|m| m.get(bp).copied()).unwrap_or(bp);
                match old_of.get(&bp) {
                    Some(c) if c.len() == 1 => c[0],
                    Some(c) => {
                        let me = centre(&b.mesh, p);
                        let d = |a: usize| mesh::len(mesh::sub(centre(&old, a), me));
                        *c.iter().min_by(|&&x, &&y| d(x).total_cmp(&d(y))).unwrap()
                    }
                    None => bp.min(old.polys.len().saturating_sub(1)),
                }
            })
            .collect();
        self.pieces_n = drawn::piece_count(&b.mesh, &b.seams);
        self.cs.mark = b.mark;
        self.cs.poly_base = b.poly_base;
        self.cs.curve_edges = b.curve_edges;
        self.cs.edge_tags = b.edge_tags;
        self.cs.openings = b.openings;
        self.loose = self.find_loose();
        let show = self.live_unwrap || self.unfolded || self.cs.open_anyway;
        self.replace_mesh(Arc::new(b.mesh), b.seams, parent, show);
        self.refresh_regions();
        self.recut_ms = t0.elapsed().as_secs_f32() * 1000.0;
        if std::env::var("FP_TIME").is_ok() {
            eprintln!("recut {:.1} ms · {} faces · {} curves", self.recut_ms, self.mesh.polys.len(), self.cs.curves.len());
        }
    }

    pub(super) fn refresh_regions(&mut self) {
        self.cs.region = drawn::regions(&self.mesh, &self.seams, &self.cs.curves, &self.cs.curve_edges);
    }

    /// The uncut model changed (subdivided): move the curves onto it and cut it again.
    pub(super) fn rebase(&mut self, base: Arc<Mesh>, map: &[usize]) {
        let old = self.surf.clone();
        if let Some(f) = self.fit.as_mut() {
            // the polygons before the garment from Ferret Fit are more or fewer now
            let n = map.iter().filter(|&&p| p < f.other).count();
            Arc::make_mut(f).other = n;
        }
        self.set_base(base);
        let s = self.surf.clone();
        let mv = |c: &mut Curve| {
            for p in c.pts.iter_mut() {
                *p = s.closest(old.pt(p));
            }
        };
        // ends that lie on other curves lie on them again afterwards
        let joins = Self::joins_on(&old, &self.cs.curves);
        self.cs.curves.iter_mut().for_each(mv);
        if let Some(d) = self.drawing.as_mut() {
            mv(&mut d.c);
            d.stroke.clear();
        }
        self.follow(&joins, &(0..self.cs.curves.len()).collect::<Vec<_>>(), None);
        self.recut(Some(map));
    }

    /// After an undo or opening a project: what is worked out from the curves.
    pub(super) fn curves_restored(&mut self) {
        self.pieces_n = drawn::piece_count(&self.mesh, &self.seams);
        self.loose = self.find_loose();
        self.refresh_regions();
    }

    // ------------------------------------------------------------ ends that lie on other lines

    /// How close an end must be to a line to count as lying on it.
    fn touch(&self) -> f64 {
        self.surf.diag * 1e-3
    }

    pub(super) fn joins(&self) -> Vec<Join> {
        let paths: Vec<_> = self.cs.curves.iter().map(|c| self.path(c)).collect();
        Self::joins_with(&self.surf, &self.cs.curves, &paths)
    }

    fn joins_on(s: &Surf, curves: &[Curve]) -> Vec<Join> {
        let paths: Vec<_> = curves.iter().map(|c| drawn::curve_path(s, c).map(Arc::new)).collect();
        Self::joins_with(s, curves, &paths)
    }

    fn joins_with(s: &Surf, curves: &[Curve], paths: &[Option<Arc<CurvePath>>]) -> Vec<Join> {
        let tol = s.diag * 1e-3;
        let boxes: Vec<(V3, V3)> = paths
            .iter()
            .map(|p| {
                let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
                for q in p.iter().flat_map(|p| s.path_pos(&p.path)) {
                    for x in 0..3 {
                        lo[x] = lo[x].min(q[x] - tol);
                        hi[x] = hi[x].max(q[x] + tol);
                    }
                }
                (lo, hi)
            })
            .collect();
        let mut out = Vec::new();
        for (ci, c) in curves.iter().enumerate() {
            for k in 0..c.pts.len() {
                let end = !c.closed && (k == 0 || k + 1 == c.pts.len());
                let pos = s.pt(&c.pts[k]);
                for (host, p) in paths.iter().enumerate() {
                    if host == ci || (0..3).any(|x| pos[x] < boxes[host].0[x] || pos[x] > boxes[host].1[x]) {
                        continue;
                    }
                    // two points on top of each other: neither carries the other along, so they
                    // can be taken apart again
                    if !end && curves[host].pts.iter().any(|q| mesh::len(mesh::sub(s.pt(q), pos)) < tol) {
                        continue;
                    }
                    if let Some((d, at, _)) = p.as_ref().and_then(|p| p.nearest(s, pos)) {
                        if d < tol {
                            out.push(Join { curve: ci, k, host, at, pos });
                            break;
                        }
                    }
                }
            }
        }
        out
    }

    /// After the curves `moved` changed, put the ends that lay on them back on them, and so on.
    /// `keep`: a point being dragged, which stays under the mouse.
    fn follow(&mut self, joins: &[Join], moved: &[usize], keep: Option<(usize, usize)>) {
        let mut done: Vec<usize> = moved.to_vec();
        let mut front = moved.to_vec();
        let mut fixed: Vec<(usize, usize)> = keep.into_iter().collect();
        for _ in 0..8 {
            let mut next = Vec::new();
            for j in joins {
                if !front.contains(&j.host) || fixed.contains(&(j.curve, j.k)) || keep.is_some_and(|k| self.same_group(k.0, j.curve) && k.1 == j.k) {
                    continue;
                }
                let Some(p) = self.cs.curves.get(j.host).and_then(|c| self.path(c)) else { continue };
                let at = if self.cs.curves[j.host].spans() > j.at.0 { p.point(&self.surf, j.at) } else { None };
                let Some(pt) = at.or_else(|| p.nearest(&self.surf, j.pos).map(|n| n.2)) else { continue };
                fixed.push((j.curve, j.k));
                if let Some(x) = self.cs.curves.get_mut(j.curve).and_then(|c| c.pts.get_mut(j.k)) {
                    *x = pt;
                }
                if !done.contains(&j.curve) {
                    done.push(j.curve);
                    next.push(j.curve);
                }
            }
            if next.is_empty() {
                break;
            }
            front = next;
        }
    }

    /// The lines are on another version of the model: ends that lay on a line lie on it again.
    /// `now`: the number each line has now, `moved`: the lines (new numbers) to put right.
    pub(super) fn put_on_hosts(&mut self, joins: &[Join], now: &[Option<usize>], moved: &[bool]) {
        let there = |j: &Join| {
            let (curve, host) = (now[j.curve].filter(|&c| moved[c])?, now[j.host]?);
            let pos = self.surf.pt(self.cs.curves[curve].pts.get(j.k)?);
            Some(Join { curve, host, k: j.k, at: (usize::MAX - 1, 0.0), pos })
        };
        let joins: Vec<Join> = joins.iter().filter_map(there).collect();
        self.follow(&joins, &(0..self.cs.curves.len()).collect::<Vec<_>>(), None);
    }

    /// The same after points were added or removed: ends go to the nearest place of the new line.
    fn follow_near(&mut self, joins: &[Join], moved: &[usize]) {
        let j: Vec<Join> = joins.iter().map(|j| Join { at: (usize::MAX - 1, 0.0), ..*j }).collect();
        self.follow(&j, moved, None);
    }

    /// Whether a change of line a also changes line b: itself, or its mirror twin while the
    /// mirror is on.
    fn same_group(&self, a: usize, b: usize) -> bool {
        a == b || (self.sym_on && self.partner(a) == Some(b))
    }

    /// The mirror twin of a line, whether the mirror is on or not.
    fn partner(&self, a: usize) -> Option<usize> {
        let g = self.cs.curves.get(a)?.group;
        (0..self.cs.curves.len()).find(|&b| b != a && self.cs.curves[b].group == g)
    }

    fn group_of(&self, ci: usize) -> Vec<usize> {
        (0..self.cs.curves.len()).filter(|&j| self.same_group(ci, j)).collect()
    }

    /// Before line ci changes with the mirror on: make sure its twin has the same points, so the
    /// change lands on the same place there. A line on the other side that was never linked (drawn
    /// by hand, or part of the model's own seams) becomes its twin when it is its mirror image.
    fn pair_up(&mut self, ci: usize) {
        if !self.sym_on || ci >= self.cs.curves.len() {
            return;
        }
        let c = self.cs.curves[ci].clone();
        let j = match self.partner(ci) {
            Some(j) if self.cs.curves[j].pts.len() == c.pts.len() && self.cs.curves[j].closed == c.closed => return,
            Some(j) => j,
            None => {
                if self.twin_of(&c).is_none() {
                    return;
                }
                let Some(tp) = self.path(&self.mirror_curve(&c)) else { return };
                let found = (0..self.cs.curves.len()).find(|&j| {
                    let o = &self.cs.curves[j];
                    j != ci && o.role == c.role && o.closed == c.closed && self.partner(j).is_none() && self.path(o).is_some_and(|op| self.same_line(&tp, &op))
                });
                let Some(j) = found else {
                    // one line on both sides: give each point its partner on the other side
                    for _ in 0..c.pts.len() {
                        let Some(k) = self.own_mirror(ci).and_then(|m| m.iter().position(|x| x.is_none())) else { return };
                        let q = self.mirror_pt(&self.cs.curves[ci].pts[k]);
                        self.add_point(ci, q);
                    }
                    return;
                };
                j
            }
        };
        let mut t = self.mirror_curve(&c);
        t.group = c.group;
        self.cs.curves[j] = t;
        self.seat_twin(ci, j);
    }

    /// Nearest place on any line but `skip` and those it counts as one with, within `tol`.
    fn near_line(&self, q: V3, tol: f64, skip: usize) -> Option<(f64, usize, SurfPt)> {
        let mut best: Option<(f64, usize, SurfPt)> = None;
        for (j, c) in self.cs.curves.iter().enumerate() {
            if j == skip {
                continue;
            }
            if let Some((d, _, p)) = self.path(c).and_then(|p| p.nearest(&self.surf, q)) {
                if d < tol && best.is_none_or(|b| d < b.0) {
                    best = Some((d, j, p));
                }
            }
        }
        best
    }

    /// The mirrored line ends on the same things as the drawn one, even when the model is not
    /// perfectly symmetric.
    fn seat_twin(&mut self, from: usize, twin: usize) {
        if self.cs.curves[twin].closed {
            return;
        }
        let near = self.surf.diag * 0.1;
        let n = self.cs.curves[twin].pts.len();
        for k in [0, n - 1] {
            let q0 = self.surf.pt(&self.cs.curves[from].pts[k]);
            let q = self.surf.pt(&self.cs.curves[twin].pts[k]);
            let hit = if self.near_line(q0, self.touch(), from).is_some() {
                self.near_line(q, near, twin).map(|n| n.2)
            } else if self.on_rim(q0) {
                self.rim_near(q).filter(|r| r.0 < near).map(|r| r.1)
            } else {
                None
            };
            if let Some(p) = hit {
                self.cs.curves[twin].pts[k] = p;
            }
        }
    }

    fn rim_near(&self, q: V3) -> Option<(f64, SurfPt)> {
        let m = &self.surf.mesh;
        let mut best: Option<(f64, usize, f64)> = None;
        for &e in &self.surf.rim {
            let [a, b] = m.edges[e];
            let d = mesh::sub(m.pos[b], m.pos[a]);
            let l2 = mesh::dot(d, d);
            let f = if l2 > 0.0 { (mesh::dot(mesh::sub(q, m.pos[a]), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let x = mesh::len(mesh::sub(q, mesh::add(m.pos[a], mesh::scale(d, f))));
            if best.map(|b| x < b.0).unwrap_or(true) {
                best = Some((x, e, f));
            }
        }
        best.map(|(d, e, f)| (d, self.edge_point(e, f)))
    }

    fn edge_point(&self, e: usize, f: f64) -> SurfPt {
        let v = self.surf.mesh.edges[e];
        let l = if f < 1e-6 { Loc::Vert(v[0]) } else if f > 1.0 - 1e-6 { Loc::Vert(v[1]) } else { Loc::Edge(e, f) };
        self.surf.surf_pt(&l)
    }

    fn on_rim(&self, q: V3) -> bool {
        self.rim_near(q).map(|r| r.0 < self.touch()).unwrap_or(false)
    }

    /// Ends of seams that stop in the middle of a piece: they do not cut anything off.
    fn find_loose(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (ci, c) in self.cs.curves.iter().enumerate() {
            if c.role != CurveRole::Seam || c.closed || c.pts.len() < 2 {
                continue;
            }
            for k in [0, c.pts.len() - 1] {
                let q = self.surf.pt(&c.pts[k]);
                let joined = self.on_rim(q)
                    || self.cs.curves.iter().enumerate().any(|(j, o)| {
                        if o.role != CurveRole::Seam {
                            return false;
                        }
                        let Some(p) = self.path(o) else { return false };
                        if j != ci {
                            return p.nearest(&self.surf, q).map(|n| n.0 < self.touch()).unwrap_or(false);
                        }
                        // ends on itself (a loop with a tail)
                        let r = self.touch();
                        let ps = self.surf.path_pos(&p.path);
                        let n = ps.len();
                        let far = |i: usize| mesh::len(mesh::sub(ps[i], q)) > 4.0 * r;
                        let Some(i) = (if k == 0 { (0..n).find(|&i| far(i)) } else { (0..n).rev().find(|&i| far(i)) }) else { return false };
                        let w = if k == 0 { &ps[i..] } else { &ps[..=i] };
                        w.windows(2).any(|w| {
                            let d = mesh::sub(w[1], w[0]);
                            let l2 = mesh::dot(d, d).max(1e-30);
                            let f = (mesh::dot(mesh::sub(q, w[0]), d) / l2).clamp(0.0, 1.0);
                            mesh::len(mesh::sub(q, mesh::add(w[0], mesh::scale(d, f)))) < r
                        })
                    });
                if !joined {
                    out.push((ci, k));
                }
            }
        }
        out
    }

    // ------------------------------------------------------------ screen <-> surface

    pub(super) fn surface_at(&self, rect: Rect, p: Pos2) -> Option<SurfPt> {
        let (o, d) = self.cam.ray(rect, p);
        self.surf.ray(o, d).map(|h| h.1)
    }

    /// Whether a surface point can be seen (not behind another part of the model).
    pub(super) fn visible(&self, basis: &view3d::Basis, q: V3) -> bool {
        let (o, d) = self.cam.ray_to(basis, q);
        let far = mesh::len(mesh::sub(q, o));
        self.surf.ray(o, d).map(|h| h.0 > far - self.surf.diag * 0.006).unwrap_or(true)
    }

    /// Place of a drawn line under the mouse: (distance px, line, leg, share of the leg).
    fn line_at(&self, rect: Rect, p: Pos2, tol: f32, ok: &dyn Fn(usize) -> bool) -> Option<(f32, usize, usize, f64)> {
        let basis = self.cam.basis();
        let mut hits: Vec<(f32, usize, usize, f64)> = Vec::new();
        for (ci, c) in self.cs.curves.iter().enumerate().filter(|x| ok(x.0) && self.shown(x.1)) {
            let Some(cp) = self.path(c) else { continue };
            let ps = self.surf.path_pos(&cp.path);
            let scr: Vec<_> = ps.iter().map(|&q| self.cam.project(&basis, rect, q)).collect();
            for i in 0..ps.len().saturating_sub(1) {
                if !c.parts.is_empty() && !self.span_shown(c, cp.at.partition_point(|&a| a <= i).saturating_sub(1)) {
                    continue;
                }
                if let (Some(a), Some(b)) = (scr[i], scr[i + 1]) {
                    let (d, f) = view3d::seg_dist(p, a.0, b.0);
                    if d < tol {
                        hits.push((d, ci, i, f as f64));
                    }
                }
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        // the seams of a paw are over those of its lining, which are only picked beside them
        let layers = self.layers();
        let mut under = None;
        for h in hits {
            let cp = self.path(&self.cs.curves[h.1]).unwrap();
            let at = self.surf.leg_point(&cp.path, h.2, h.3);
            if !self.visible(&basis, self.surf.pt(&at)) {
                continue;
            }
            if self.surf.mesh.tri_poly.get(at.tri).and_then(|&p| layers.get(p)).is_none_or(|&n| n == 0) {
                return Some(h);
            }
            under = under.or(Some(h));
        }
        under
    }

    /// Whether a line is on show: the Seams button hides everything but markings.
    pub(super) fn shown(&self, c: &Curve) -> bool {
        self.show_seams || c.role == CurveRole::Marking || c.has_tag(Tag::Marking)
    }

    fn span_shown(&self, c: &Curve, span: usize) -> bool {
        self.show_seams || c.role == CurveRole::Marking || c.tag_of(span) == Tag::Marking
    }

    // ------------------------------------------------------------ parts of a line

    /// The stretches of line ci: from point to point, and to every place where another line
    /// crosses it or ends on it.
    pub(super) fn parts(&self, ci: usize) -> Arc<Vec<Part>> {
        if let Some((_, _, p)) = self.part_cache.borrow().as_ref().filter(|x| x.1 == ci && x.0 == self.cs.curves) {
            return p.clone();
        }
        let mut out = Vec::new();
        if let Some(cp) = self.cs.curves.get(ci).and_then(|c| self.path(c)) {
            let mut at: Vec<drawn::OnCurve> = Vec::new();
            for o in self.cs.curves.iter().enumerate().filter(|x| x.0 != ci).filter_map(|x| self.path(x.1)) {
                at.extend(drawn::meetings(&self.surf, &cp, &o, self.touch()));
            }
            at.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            for span in 0..self.cs.curves[ci].spans() {
                let l: f64 = cp.stretch(&self.surf, span, 0.0, 1.0).windows(2).map(|w| mesh::len(mesh::sub(w[1], w[0]))).sum();
                // a crossing on top of a point is that point
                let near = (2.0 * self.touch() / l.max(1e-12)).min(0.5);
                let mut from = 0.0;
                for f in at.iter().filter(|a| a.0 == span).map(|a| a.1) {
                    if f - from > near && 1.0 - f > near {
                        out.push(Part { span, from, to: f });
                        from = f;
                    }
                }
                out.push(Part { span, from, to: 1.0 });
            }
        }
        let out = Arc::new(out);
        self.part_cache.replace(Some((self.cs.curves.clone(), ci, out.clone())));
        out
    }

    /// The stretch of line ci nearest to a place.
    fn part_near(&self, ci: usize, q: V3) -> Option<Part> {
        let (_, (sp, f), _) = self.path(self.cs.curves.get(ci)?)?.nearest(&self.surf, q)?;
        self.parts(ci).iter().copied().find(|p| p.span == sp && f <= p.to)
    }

    /// The middle of a stretch: stands for it while the line changes.
    fn part_mid(&self, ci: usize, p: Part) -> Option<V3> {
        let pt = self.path(self.cs.curves.get(ci)?)?.point(&self.surf, (p.span, (p.from + p.to) * 0.5))?;
        Some(self.surf.pt(&pt))
    }

    /// The picked stretches of the picked line (empty: the whole line, or a point, is picked).
    pub(super) fn picked_parts(&self) -> &[V3] {
        if self.sel_curve == Some(self.sel_parts.0) && self.sel_point.is_none() { &self.sel_parts.1 } else { &[] }
    }

    /// The line under the mouse. Where lines cross, the picked one comes first.
    fn line_at_mine(&self, rect: Rect, p: Pos2) -> Option<(f32, usize, usize, f64)> {
        self.sel_curve.and_then(|c| self.line_at(rect, p, 6.0, &|i| i == c)).or_else(|| self.line_at(rect, p, 8.0, &|_| true))
    }

    /// Click on a line: the whole line, and once it is picked the stretch under the mouse. Shift
    /// adds stretches or takes them out.
    pub(super) fn pick_line(&mut self, rect: Rect, p: Pos2, shift: bool) -> bool {
        let Some((_, ci, leg, f)) = self.line_at_mine(rect, p) else { return false };
        let whole = self.sel_curve == Some(ci) && self.sel_point.is_none();
        let mut now: Vec<V3> = if whole { self.picked_parts().to_vec() } else { Vec::new() };
        self.sel_curve = Some(ci);
        self.sel_point = None;
        let n = self.parts(ci).len();
        let hit = self.leg_pt(ci, leg, f).and_then(|q| self.part_near(ci, self.surf.pt(&q)));
        if let (true, Some(hit)) = ((whole || shift) && n > 1, hit) {
            let i = now.iter().position(|&q| self.part_near(ci, q) == Some(hit));
            let mid = self.part_mid(ci, hit);
            match (i, shift) {
                (Some(i), true) => {
                    now.remove(i);
                }
                (Some(_), false) if now.len() == 1 => now.clear(),
                (None, true) => now.extend(mid),
                _ => now = mid.into_iter().collect(),
            }
        } else {
            now.clear();
        }
        self.message = match now.len() {
            0 if n > 1 => "Line picked · click it again to pick only the part between two points or crossings · drag it to reshape · Delete removes it".into(),
            0 => "Line picked · drag it or its points to reshape · double click adds a point · Delete removes it".into(),
            1 => "Part picked · tag it below as Marking or Relief · Shift click adds more parts · click it again for the whole line".into(),
            k => format!("{k} parts picked · tag them below as Marking or Relief · click one for that part alone"),
        };
        self.sel_parts = (ci, now);
        true
    }

    /// Add a point at a place of line ci (and on the other side with the mirror on) without
    /// changing the shape of the line. Returns its number.
    fn put_exact(&mut self, ci: usize, at: OnCurve) -> Option<usize> {
        let own = self.own_mirror(ci).is_some();
        let group = self.group_of(ci);
        let s = self.surf.clone();
        let p = self.path(self.cs.curves.get(ci)?)?;
        let k = drawn::insert_exact(&s, &mut self.cs.curves[ci], &p, at)?;
        let q = s.pt(&self.cs.curves[ci].pts[k]);
        let mq = self.mirror_at(q);
        if own {
            let p = self.path(&self.cs.curves[ci])?;
            let there = self.point_near(ci, mq).is_some_and(|k| mesh::len(mesh::sub(s.pt(&self.cs.curves[ci].pts[k]), mq)) < s.diag * 0.006);
            if !there {
                let (_, at, _) = p.nearest(&s, mq)?;
                let m = drawn::insert_exact(&s, &mut self.cs.curves[ci], &p, at)?;
                return Some(if m <= k { k + 1 } else { k });
            }
            return Some(k);
        }
        for j in group.into_iter().filter(|&j| j != ci) {
            let Some(p) = self.path(&self.cs.curves[j]) else { continue };
            let Some(m) = drawn::insert_exact(&s, &mut self.cs.curves[j], &p, at) else { continue };
            // on a line here: on that line's other side there
            if self.near_line(q, self.touch(), ci).is_some() {
                if let Some(n) = self.near_line(mq, s.diag * 0.02, j) {
                    self.cs.curves[j].pts[m] = n.2;
                }
            }
        }
        Some(k)
    }

    /// Give the stretches at the places `at` of line ci points at both ends. Returns their spans,
    /// with the ones on the other side when the line is its own mirror image.
    fn part_spans(&mut self, ci: usize, at: &[V3]) -> Vec<usize> {
        let mut at = at.to_vec();
        if self.own_mirror(ci).is_some() {
            at.extend(at.clone().into_iter().map(|q| self.mirror_at(q)));
        }
        for &q in &at {
            for _ in 0..4 {
                let Some(p) = self.part_near(ci, q) else { break };
                let end = if p.to < 1.0 { p.to } else if p.from > 0.0 { p.from } else { break };
                if self.put_exact(ci, (p.span, end)).is_none() {
                    break;
                }
            }
        }
        let mut out: Vec<usize> = at.iter().filter_map(|&q| self.part_near(ci, q)).map(|p| p.span).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Say what the picked stretches are for; the rest of the line stays as it is.
    fn tag_parts(&mut self, ci: usize, at: &[V3], tag: Tag) {
        self.push_undo();
        self.pair_up(ci);
        let joins = self.joins();
        let spans = self.part_spans(ci, at);
        let group = self.group_of(ci);
        for &j in &group {
            for &i in &spans {
                self.cs.curves[j].set_part(i, tag);
            }
        }
        self.follow_near(&joins, &group);
        self.recut(None);
        let (what, is) = if at.len() == 1 { ("This part", "is a") } else { ("These parts", "are") };
        let end = if at.len() == 1 { "" } else { "s" };
        self.message = match tag {
            Tag::Plain => format!("{what} {is} normal seam{end} again"),
            Tag::Marking => format!("{what} {is} marking{end} now · the rest of the line stays as it was"),
            Tag::Relief => format!("{what} {is} relief seam{end} now, with the relief seam allowance ({}) · the rest of the line stays as it was", self.relief_text()),
        };
    }

    fn relief_text(&self) -> String {
        self.fmt_len(self.fabrics.first().map(|f| f.relief).unwrap_or(0.0))
    }

    /// Cut line ci (and its twin) at the points `at` and take the spans `gone` out. What is left
    /// become lines of their own. Returns the numbers of the new lines, in order.
    fn break_line(&mut self, ci: usize, at: &[usize], gone: &[usize]) -> Vec<usize> {
        let own = self.own_mirror(ci).is_some();
        let group = self.group_of(ci);
        // a twin that stays as it is has no partner any more
        let first = if group.len() == 1 && self.partner(ci).is_some() { None } else { Some(self.cs.curves[ci].group) };
        let mut out = Vec::new();
        let mut empty = Vec::new();
        let base = self.cs.next_group;
        for &j in &group {
            let c = self.cs.curves[j].clone();
            let Some(p) = self.path(&c) else { continue };
            let parts = c.split(&p, at, gone);
            if parts.is_empty() {
                empty.push(j);
            }
            for (i, mut c) in parts.into_iter().enumerate() {
                c.group = first.filter(|_| i == 0).unwrap_or(base + i as u32);
                self.cs.next_group = self.cs.next_group.max(base + i as u32 + 1);
                let n = if i == 0 {
                    self.cs.curves[j] = c;
                    j
                } else {
                    self.cs.curves.push(c);
                    self.cs.curves.len() - 1
                };
                if j == ci {
                    out.push(n);
                }
            }
        }
        // the halves of a line across the center are each other's mirror image
        if own && out.iter().all(|&i| self.cs.curves[i].parts.is_empty()) {
            out.iter().for_each(|&i| self.pair_up(i));
        }
        let mut i = 0;
        self.cs.curves.retain(|_| {
            i += 1;
            !empty.contains(&(i - 1))
        });
        out
    }

    /// Take the picked stretches out of a line.
    fn delete_parts(&mut self, ci: usize, at: &[V3]) {
        self.push_undo();
        self.pair_up(ci);
        let spans = self.part_spans(ci, at);
        self.break_line(ci, &[], &spans);
        self.sel_curve = None;
        self.sel_point = None;
        self.recut(None);
        self.message = format!("{} deleted · {} piece{}{}", if at.len() == 1 { "Part" } else { "Parts" }, self.pieces_n, if self.pieces_n == 1 { "" } else { "s" }, self.not_flat());
    }

    /// The crossing (or end of another line) on line ci close to a place on it.
    fn crossing_near(&self, ci: usize, rect: Rect, at: (usize, f64)) -> Option<OnCurve> {
        let cp = self.path(self.cs.curves.get(ci)?)?;
        let basis = self.cam.basis();
        let scr = |pt: SurfPt| self.cam.project(&basis, rect, self.surf.pt(&pt)).map(|s| s.0);
        let me = scr(self.surf.leg_point(&cp.path, at.0, at.1))?;
        let d = |o: &OnCurve| cp.point(&self.surf, *o).and_then(scr).map(|s| s.distance(me)).unwrap_or(f32::MAX);
        self.parts(ci).iter().filter(|p| p.to < 1.0).map(|p| (p.span, p.to)).min_by(|a, b| d(a).total_cmp(&d(b))).filter(|o| d(o) < 14.0)
    }

    /// Make two lines out of one, at its point k or at a place `at` between its points.
    fn split_line(&mut self, ci: usize, k: Option<usize>, at: OnCurve) {
        let Some(c) = self.cs.curves.get(ci) else { return };
        let was = c.closed;
        let Some(q) = (match k {
            Some(k) => c.pts.get(k).copied(),
            None => self.path(c).and_then(|p| p.point(&self.surf, at)),
        }).map(|p| self.surf.pt(&p)) else { return };
        self.push_undo();
        self.pair_up(ci);
        let k = match k {
            Some(_) => self.point_near(ci, q),
            None => self.path(&self.cs.curves[ci]).and_then(|p| p.nearest(&self.surf, q)).and_then(|n| self.put_exact(ci, n.1)),
        };
        let Some(k) = k else { return };
        let mut cuts = vec![k];
        cuts.extend(self.own_mirror(ci).and_then(|m| m[k]).filter(|&o| o != k));
        let new = self.break_line(ci, &cuts, &[]);
        self.recut(None);
        self.sel_curve = new.last().copied();
        self.sel_point = None;
        self.message = if was && new.len() == 1 {
            "The loop is open at this point now · split it at one more place to make two lines".into()
        } else {
            format!("Split into {} lines · each one can be reshaped, tagged or deleted by itself · right click an end to join them again", new.len())
        };
    }

    /// The stretch of line ci as points on the screen side of things: its line on the model.
    fn part_line(&self, ci: usize, p: Part) -> Vec<V3> {
        self.cs.curves.get(ci).and_then(|c| self.path(c)).map(|cp| cp.stretch(&self.surf, p.span, p.from, p.to)).unwrap_or_default()
    }

    pub(super) fn curve_at(&self, rect: Rect, p: Pos2) -> Option<usize> {
        self.line_at(rect, p, 8.0, &|_| true).map(|h| h.1)
    }

    /// Opening line (added by the app) under the mouse.
    pub(super) fn opening_at(&self, rect: Rect, p: Pos2) -> Option<usize> {
        if !self.show_seams {
            return None;
        }
        let basis = self.cam.basis();
        let mut best: Option<(f32, usize)> = None;
        for (i, o) in self.cs.openings.iter().enumerate() {
            for &e in &o.edges {
                let Some(&[a, b]) = self.mesh.edges.get(e) else { continue };
                if let (Some(x), Some(y)) = (self.cam.project(&basis, rect, self.mesh.pos[a]), self.cam.project(&basis, rect, self.mesh.pos[b])) {
                    let (d, f) = view3d::seg_dist(p, x.0, y.0);
                    let q = mesh::add(mesh::scale(self.mesh.pos[a], 1.0 - f as f64), mesh::scale(self.mesh.pos[b], f as f64));
                    if d < 8.0 && best.map(|b| d < b.0).unwrap_or(true) && self.visible(&basis, q) {
                        best = Some((d, i));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Where the pen lands at screen point `p`: on the surface, pulled onto points, seams, the
    /// open border and the mirror line close by. `edit`: the point being dragged.
    pub(super) fn target(&self, rect: Rect, p: Pos2, edit: Option<(usize, usize)>, snap: bool) -> Option<Target> {
        let free = self.surface_at(rect, p).map(|pt| Target { pt, q: self.surf.pt(&pt), m: Magnet::None });
        if !snap {
            return free;
        }
        let basis = self.cam.basis();
        let scr = |q: V3| self.cam.project(&basis, rect, q).map(|s| s.0);
        let at = |pt: SurfPt, m: Magnet| Target { pt, q: self.surf.pt(&pt), m };
        // the start of this line
        let own = match (&self.drawing, edit) {
            (Some(d), _) if d.c.pts.len() >= 3 => Some(d.c.pts[0]),
            (Some(d), _) if d.stroke.len() >= 8 => Some(d.stroke[0]),
            (None, Some((ci, k))) => {
                let c = &self.cs.curves[ci];
                let n = c.pts.len();
                (!c.closed && n >= 4 && (k == 0 || k == n - 1)).then(|| c.pts[n - 1 - k])
            }
            _ => None,
        };
        if let Some(pt) = own {
            if scr(self.surf.pt(&pt)).is_some_and(|s| s.distance(p) < SNAP_POINT + 2.0) {
                return Some(at(pt, Magnet::Close));
            }
        }
        // points of other lines. Only the end of a line can become one line with another
        let end = edit.map(|(ci, k)| !self.cs.curves[ci].closed && (k == 0 || k + 1 == self.cs.curves[ci].pts.len())).unwrap_or(true);
        // lines that hang on the dragged one move with it: nothing to snap to
        let hang: Vec<usize> = match (&self.edit, edit) {
            (Some(e), Some(x)) => e.joins.iter().filter(|j| self.same_group(j.host, x.0)).map(|j| j.curve).collect(),
            _ => Vec::new(),
        };
        let other = |ci: usize| !edit.is_some_and(|e| self.same_group(e.0, ci)) && !hang.contains(&ci);
        let mut best: Option<(f32, Target)> = None;
        let take = |best: &mut Option<(f32, Target)>, d: f32, lim: f32, t: Target| {
            if d < lim && best.as_ref().map(|b| d < b.0).unwrap_or(true) && self.visible(&basis, t.q) {
                *best = Some((d, t));
            }
        };
        {
            for c in self.cs.curves.iter().enumerate().filter(|x| other(x.0)).map(|x| x.1) {
                for (k, pt) in c.pts.iter().enumerate() {
                    let open = end && !c.closed && c.role == CurveRole::Seam && (k == 0 || k + 1 == c.pts.len());
                    if let Some(s) = scr(self.surf.pt(pt)) {
                        take(&mut best, s.distance(p), SNAP_POINT, at(*pt, if open { Magnet::End } else { Magnet::Point }));
                    }
                }
            }
            if best.is_some() {
                return best.map(|b| b.1);
            }
        }
        // where seams and the border meet the center line, then the lines themselves
        let (ax, mid) = (self.sym_axis, self.mid());
        let cross = |a: V3, b: V3| -> Option<f64> {
            let (x, y) = (a[ax] - mid, b[ax] - mid);
            (x * y <= 0.0 && (x - y).abs() > 1e-12).then(|| x / (x - y))
        };
        let mut lines: Vec<(f32, f32, Target)> = Vec::new();
        {
            for c in self.cs.curves.iter().enumerate().filter(|x| other(x.0)).map(|x| x.1) {
                let Some(cp) = self.path(c) else { continue };
                let ps = self.surf.path_pos(&cp.path);
                for i in 0..ps.len().saturating_sub(1) {
                    let (Some(a), Some(b)) = (scr(ps[i]), scr(ps[i + 1])) else { continue };
                    let (d, f) = view3d::seg_dist(p, a, b);
                    if d < SNAP_POINT {
                        if let Some(x) = cross(ps[i], ps[i + 1]) {
                            let t = at(self.surf.leg_point(&cp.path, i, x), Magnet::Seam);
                            lines.push((scr(t.q).map(|s| s.distance(p)).unwrap_or(99.0), SNAP_POINT, t));
                        }
                        lines.push((d + 100.0, SNAP_LINE + 100.0, at(self.surf.leg_point(&cp.path, i, f as f64), Magnet::Seam)));
                    }
                }
            }
        }
        let m = &self.surf.mesh;
        for &e in &self.surf.rim {
            let [i, j] = m.edges[e];
            let (Some(a), Some(b)) = (scr(m.pos[i]), scr(m.pos[j])) else { continue };
            let (d, f) = view3d::seg_dist(p, a, b);
            if d < SNAP_POINT {
                if let Some(x) = cross(m.pos[i], m.pos[j]) {
                    let t = at(self.edge_point(e, x), Magnet::Border);
                    lines.push((scr(t.q).map(|s| s.distance(p)).unwrap_or(99.0), SNAP_POINT, t));
                }
                lines.push((d + 100.0, SNAP_POINT + 100.0, at(self.edge_point(e, f as f64), Magnet::Border)));
            }
        }
        for (d, lim, t) in lines {
            take(&mut best, d, lim, t);
        }
        if best.is_some() {
            return best.map(|b| b.1);
        }
        // the center line itself
        if let Some((_, q, _)) = self.center_at(rect, p, SNAP_CENTER) {
            return Some(at(self.surf.closest(q), Magnet::Middle));
        }
        free
    }

    /// The center line of the model: where its middle plane (the Mirror axis) cuts the surface.
    pub(super) fn center_line(&self) -> Arc<Vec<[V3; 2]>> {
        if let Some((ax, l)) = &*self.center_cache.borrow() {
            if *ax == self.sym_axis {
                return l.clone();
            }
        }
        let l = Arc::new(drawn::plane_lines(&self.surf.mesh, self.sym_axis, self.mid()));
        self.center_cache.replace(Some((self.sym_axis, l.clone())));
        l
    }

    /// Nearest visible place of the center line within `lim` pixels: (pixels, place, direction).
    pub(super) fn center_at(&self, rect: Rect, p: Pos2, lim: f32) -> Option<(f32, V3, V3)> {
        let basis = self.cam.basis();
        let scr = |q: V3| self.cam.project(&basis, rect, q).map(|s| s.0);
        let mut hits: Vec<(f32, V3, V3)> = Vec::new();
        for [a, b] in self.center_line().iter() {
            let (Some(x), Some(y)) = (scr(*a), scr(*b)) else { continue };
            let (d, f) = view3d::seg_dist(p, x, y);
            if d < lim {
                let e = mesh::sub(*b, *a);
                hits.push((d, mesh::add(*a, mesh::scale(e, f as f64)), mesh::norm(e)));
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        hits.into_iter().find(|h| self.visible(&basis, h.1))
    }

    /// Show the center line when the mouse is near it, brighter when the pen snaps to it.
    fn paint_center(&self, painter: &egui::Painter, rect: Rect, p: Pos2) {
        let Some((d, ..)) = self.center_at(rect, p, SHOW_CENTER) else { return };
        self.paint_center_line(painter, rect, if d < SNAP_CENTER { C_CENTER } else { C_CENTER.gamma_multiply(0.55) });
    }

    fn paint_center_line(&self, painter: &egui::Painter, rect: Rect, col: Color32) {
        let basis = self.cam.basis();
        for [a, b] in self.center_line().iter() {
            if !self.visible(&basis, mesh::scale(mesh::add(*a, *b), 0.5)) {
                continue;
            }
            if let (Some(x), Some(y)) = (self.cam.project(&basis, rect, *a), self.cam.project(&basis, rect, *b)) {
                painter.line_segment([x.0, y.0], Stroke::new(3.6, Color32::from_black_alpha(110)));
                painter.line_segment([x.0, y.0], Stroke::new(1.8, col));
            }
        }
    }

    /// World length of one screen pixel on the model.
    pub(super) fn px(&self, rect: Rect) -> f64 {
        self.cam.px_size(rect)
    }

    // ------------------------------------------------------------ drawing

    /// Drawing: a click adds a point.
    pub(super) fn pen_click(&mut self, rect: Rect, p: Pos2, mods: egui::Modifiers) {
        if self.mesh.polys.is_empty() {
            return;
        }
        if self.draw_mode == DrawMode::Around {
            self.message = "Drag a line across the model: it is cut all the way around there".into();
            return;
        }
        let Some(t) = self.target(rect, p, None, !mods.command) else {
            if self.drawing.as_ref().is_some_and(|d| d.c.pts.len() >= 2) {
                self.finish_drawing(false);
            }
            return;
        };
        if t.m == Magnet::Close {
            self.finish_drawing(true);
            return;
        }
        let basis = self.cam.basis();
        let near = self.drawing.as_ref().and_then(|d| d.c.pts.last()).and_then(|l| self.cam.project(&basis, rect, self.surf.pt(l))).is_some_and(|s| s.0.distance(p) < 5.0);
        if near {
            return;
        }
        if self.drawing.is_none() {
            self.sel_curve = None;
            self.sel_point = None;
        } else if t.m == Magnet::End {
            // it reached the end of another line: done, the two are one line now
            let d = self.drawing.as_mut().unwrap();
            d.c.pts.push(t.pt);
            d.c.handles.push(if self.draw_mode == DrawMode::Straight { CORNER } else { Handle::default() });
            self.finish_drawing(false);
            return;
        }
        let corner = mods.shift != (self.draw_mode == DrawMode::Straight);
        let d = self.drawing.get_or_insert_with(|| Drawing { c: Curve::new(CurveRole::Seam, 0), stroke: Vec::new() });
        d.c.pts.push(t.pt);
        d.c.handles.push(if corner { CORNER } else { Handle::default() });
        let joined = d.c.pts.len() >= 2 && matches!(t.m, Magnet::Seam | Magnet::Border | Magnet::Point);
        self.message = if t.m == Magnet::End {
            "Going on from the end of that line: what you draw now becomes part of it".into()
        } else if joined {
            format!("The line reaches {} · Enter or double click to finish, or keep clicking", if t.m == Magnet::Border { "the border" } else { "another line" })
        } else {
            "Click more points · double click or Enter finishes · click the first point to close · Backspace removes the last point · Esc cancels".into()
        };
    }

    /// Freehand: add to the stroke while dragging.
    pub(super) fn stroke_add(&mut self, rect: Rect, p: Pos2, snap: bool, shift: bool) {
        let first = self.drawing.is_none();
        if !first && self.stroke_straight(shift) {
            // a straight line only needs its two ends
            return;
        }
        let pt = if first { self.target(rect, p, None, snap).map(|t| t.pt) } else { self.surface_at(rect, p) };
        let Some(pt) = pt else { return };
        let basis = self.cam.basis();
        let last = self.drawing.as_ref().and_then(|d| d.stroke.last()).and_then(|l| self.cam.project(&basis, rect, self.surf.pt(l)));
        if last.is_some_and(|l| l.0.distance(p) < 4.0) {
            return;
        }
        self.drawing.get_or_insert_with(|| Drawing { c: Curve::new(CurveRole::Seam, 0), stroke: Vec::new() }).stroke.push(pt);
    }

    /// Where a drag that ends at p leaves the model: p itself while it is over the model, else the
    /// last place on the way there that is. So a line pulled past the border reaches the border.
    fn leaves_at(&self, rect: Rect, p: Pos2) -> Pos2 {
        let from = self.drawing.as_ref().and_then(|d| d.stroke.last()).and_then(|l| self.cam.project(&self.cam.basis(), rect, self.surf.pt(l)));
        let Some((from, _)) = from.filter(|_| self.surface_at(rect, p).is_none()) else { return p };
        let n = ((p - from).length() / 3.0).ceil().clamp(1.0, 400.0) as usize;
        let at = |i: usize| from + (p - from) * (i as f32 / n as f32);
        // the first gap on the way: the line does not jump over it
        let last = (1..=n).take_while(|&i| self.surface_at(rect, at(i)).is_some()).last();
        last.map(at).unwrap_or(from)
    }

    /// Whether the line being dragged is straight from its start to the mouse.
    fn stroke_straight(&self, shift: bool) -> bool {
        shift || self.draw_mode == DrawMode::Straight
    }

    /// The straight line from the start of the drag to a place on the model.
    fn straight_to(&self, to: SurfPt) -> Option<Curve> {
        let from = *self.drawing.as_ref()?.stroke.first()?;
        let mut c = Curve::new(CurveRole::Seam, 0);
        c.pts = vec![from, to];
        c.handles = vec![CORNER; 2];
        Some(c)
    }

    pub(super) fn stroke_end(&mut self, rect: Rect, p: Option<Pos2>, snap: bool, shift: bool) {
        let t = p.and_then(|p| self.target(rect, p, None, snap).or_else(|| self.target(rect, self.leaves_at(rect, p), None, snap)));
        if self.stroke_straight(shift) {
            let to = t.filter(|t| t.m != Magnet::Close).map(|t| t.pt);
            let c = to.and_then(|to| self.straight_to(to));
            self.drawing = None;
            match c.filter(|c| mesh::len(mesh::sub(self.surf.pt(&c.pts[0]), self.surf.pt(&c.pts[1]))) > self.px(rect) * 8.0) {
                Some(c) => self.add_curve(c),
                None => self.message = "Drag a longer line, and let go on the model".into(),
            }
            return;
        }
        let Some(mut d) = self.drawing.take() else { return };
        let closed = t.is_some_and(|t| t.m == Magnet::Close);
        if let Some(t) = t.filter(|t| !closed && t.m != Magnet::None) {
            d.stroke.push(t.pt);
        }
        // a stroke that runs along the center line lies exactly on it
        if snap && !closed {
            let on = |app: &App, q: &SurfPt| {
                let s = app.cam.project(&app.cam.basis(), rect, app.surf.pt(q))?.0;
                app.center_at(rect, s, SNAP_CENTER).map(|c| c.1)
            };
            let hits: Vec<Option<V3>> = d.stroke.iter().map(|q| on(self, q)).collect();
            if hits.iter().flatten().count() * 10 >= hits.len() * 9 {
                for (q, h) in d.stroke.iter_mut().zip(hits) {
                    if let Some(h) = h {
                        *q = self.surf.closest(h);
                    }
                }
            }
        }
        let px = self.px(rect);
        let len: f64 = d.stroke.windows(2).map(|w| mesh::len(mesh::sub(self.surf.pt(&w[1]), self.surf.pt(&w[0])))).sum();
        if d.stroke.len() < 2 || len < px * 12.0 {
            self.message = "Drag a longer line, or click points one by one".into();
            return;
        }
        let mut c = drawn::fit(&self.surf, &d.stroke, closed, px * 4.5, 68.0, px * 18.0, d.c.role, 0);
        if self.draw_mode == DrawMode::Straight {
            c.handles.iter_mut().for_each(|h| *h = CORNER);
        }
        self.add_curve(c);
    }

    /// Around: the line all the way around the model where the screen line a-b cuts it.
    fn around(&self, rect: Rect, a: Pos2, b: Pos2) -> Option<(SPath, bool)> {
        if a.distance(b) < 8.0 {
            return None;
        }
        let ((oa, da), (ob, db)) = (self.cam.ray(rect, a), self.cam.ray(rect, b));
        let n = if self.cam.ortho { mesh::cross(da, mesh::sub(ob, oa)) } else { mesh::cross(da, db) };
        let n = mesh::norm(n);
        // start where the line meets the model, nearest to its middle
        let hit = (0..=60).find_map(|i| {
            let f = 0.5 + if i % 2 == 0 { i as f32 } else { -(i as f32) } / 121.0;
            self.surface_at(rect, a + (b - a) * f)
        })?;
        self.surf.slice(hit.tri, self.surf.pt(&hit), n)
    }

    /// Second end of the Around line: Shift turns it in steps of 15°.
    fn around_to(from: Pos2, p: Pos2, shift: bool) -> Pos2 {
        if !shift {
            return p;
        }
        let d = p - from;
        let st = 15f32.to_radians();
        let a = (d.angle() / st).round() * st;
        from + Vec2::angled(a) * d.length()
    }

    pub(super) fn around_end(&mut self, rect: Rect, from: Pos2, p: Pos2, shift: bool) {
        let Some((path, closed)) = self.around(rect, from, Self::around_to(from, p, shift)) else {
            self.message = "Drag the line across the model".into();
            return;
        };
        let pts: Vec<SurfPt> = path.locs.iter().map(|l| self.surf.surf_pt(l)).collect();
        let c = drawn::fit(&self.surf, &pts, closed, self.surf.diag * 0.004, 50.0, self.surf.diag * 0.02, CurveRole::Seam, 0);
        self.add_curve(c);
    }

    pub(super) fn finish_drawing(&mut self, closed: bool) {
        let Some(d) = self.drawing.take() else { return };
        let mut c = d.c;
        if c.pts.len() < 2 {
            return;
        }
        c.closed = closed && c.pts.len() >= 3;
        self.add_curve(c);
    }

    /// Add a finished line (and its mirror twin) and cut the model along it.
    pub(super) fn add_curve(&mut self, mut c: Curve) {
        if self.path(&c).is_none() {
            self.message = "The line runs over parts of the model that are not connected: draw it on one part".into();
            return;
        }
        let s = self.snapshot();
        self.push_snapshot(s);
        let before = self.pieces_n;
        c.group = self.cs.next_group;
        self.cs.next_group += 1;
        c.fit_handles();
        // drawn while looking at the stretch: a seam that lets the piece lie flat there
        if c.role == CurveRole::Seam && c.tag == Tag::Plain && self.stretch_shown() {
            c.tag = Tag::Relief;
        }
        if !self.shown(&c) {
            self.show_seams = true;
        }
        let role = c.role;
        let twin = if self.sym_on { self.twin_of(&c) } else { None };
        let note = match &twin {
            Some(Some(_)) => " on both sides",
            Some(None) => " (it crosses the center, so it is not mirrored)",
            None => "",
        };
        let (ci, joined) = self.weld(c, twin.flatten(), false);
        self.recut(None);
        self.sel_curve = Some(ci);
        self.sel_point = None;
        let what = if joined > 0 {
            format!("Joined into one line{}", if self.cs.curves[ci].closed { ", closed into a loop" } else { "" })
        } else {
            format!("{} drawn{note}", line_name(&self.cs.curves[ci]))
        };
        self.report(what, role, ci, before);
    }

    /// Put a line (and its mirror twin) in. Where one of its ends meets the open end of another
    /// line the two become one line (`any`: also when their tags differ). Returns its number and how many lines it took in.
    fn weld(&mut self, c: Curve, twin: Option<Curve>, any: bool) -> (usize, usize) {
        let old = self.cs.curves.clone();
        let mut pool: Vec<Option<Curve>> = old.iter().cloned().map(Some).collect();
        let mut eaten = Vec::new();
        let (g, plain) = (c.group, (c.clone(), twin.clone()));
        let mut m = self.grow(c, &mut pool, &mut eaten, twin.as_ref(), any);
        if eaten.is_empty() || self.path(&m).is_none() {
            // nothing to join: the line as it is
            let ci = self.cs.curves.len();
            self.cs.curves.push(plain.0);
            if let Some(t) = plain.1 {
                self.cs.curves.push(t);
                self.seat_twin(ci, ci + 1);
            }
            return (ci, 0);
        }
        // the joined line keeps the number of the older one
        m.group = eaten.iter().map(|&i| old[i].group).min().unwrap_or(g);
        let partner = |i: usize| (0..old.len()).find(|&j| j != i && old[j].group == old[i].group);
        // both sides grew the same way: they stay each other's mirror image
        let pairs: Option<Vec<usize>> = eaten.iter().map(|&i| partner(i).filter(|j| !eaten.contains(j))).collect();
        let mirrored = if twin.is_some() && pairs.is_some() { self.twin_of(&m).flatten() } else { None };
        let mut linked = false;
        let mut other = None;
        match (mirrored, twin) {
            (Some(mut t), _) => {
                pairs.unwrap().into_iter().for_each(|j| pool[j] = None);
                t.group = m.group;
                other = Some(t);
                linked = true;
            }
            (None, Some(t)) => {
                // the mirrored line may meet the other end of the joined one
                pool.push(Some(m.clone()));
                let mine = pool.len() - 1;
                let mut also = Vec::new();
                let mut t = self.grow(t, &mut pool, &mut also, None, any);
                if also.contains(&mine) && self.path(&t).is_some() {
                    t.group = m.group;
                    m = t;
                    eaten.extend(also.into_iter().filter(|&i| i != mine));
                } else {
                    pool[mine] = None;
                    t.group = self.cs.next_group;
                    self.cs.next_group += 1;
                    eaten.extend(also);
                    other = Some(t);
                }
            }
            _ => {}
        }
        // a line whose mirror image was joined to something else stands on its own now
        for (i, x) in pool.iter_mut().enumerate().take(old.len()) {
            if let Some(x) = x.as_mut().filter(|_| eaten.iter().any(|&e| partner(e) == Some(i))) {
                x.group = self.cs.next_group;
                self.cs.next_group += 1;
            }
        }
        // ends that lay on the lines that changed lie on the new one again
        let was: Vec<Arc<CurvePath>> = eaten.iter().map(|&i| &old[i]).chain([&plain.0]).filter_map(|c| self.path(c)).collect();
        let now: Vec<Arc<CurvePath>> = [Some(&m), other.as_ref()].into_iter().flatten().filter_map(|c| self.path(c)).collect();
        for x in pool.iter_mut().flatten().filter(|x| !x.closed) {
            for k in [0, x.pts.len() - 1] {
                let q = self.surf.pt(&x.pts[k]);
                if was.iter().any(|p| p.nearest(&self.surf, q).is_some_and(|n| n.0 < self.touch())) {
                    if let Some(n) = now.iter().filter_map(|p| p.nearest(&self.surf, q)).min_by(|a, b| a.0.total_cmp(&b.0)) {
                        x.pts[k] = n.2;
                    }
                }
            }
        }
        self.cs.curves = pool.into_iter().flatten().collect();
        let ci = self.cs.curves.len();
        self.cs.curves.push(m);
        if let Some(t) = other {
            self.cs.curves.push(t);
            if linked {
                self.seat_twin(ci, ci + 1);
            }
        }
        (ci, eaten.len())
    }

    /// Make line `c` longer by every line in `pool` whose open end one of its ends meets, and
    /// close it when both of its ends then meet. Where three or more ends meet nothing is joined.
    /// `avoid`: its mirror image, which may start at the same place. `any`: also lines with another
    /// tag, which their part of the joined line keeps.
    fn grow(&self, c: Curve, pool: &mut [Option<Curve>], eaten: &mut Vec<usize>, avoid: Option<&Curve>, any: bool) -> Curve {
        let tol = self.touch();
        let end = |c: &Curve, last: bool| self.surf.pt(if last { &c.pts[c.pts.len() - 1] } else { &c.pts[0] });
        let near = |a: V3, b: V3| mesh::len(mesh::sub(a, b)) < tol;
        let mut m = c;
        if m.closed || m.pts.len() < 2 {
            return m;
        }
        for last in [true, false] {
            let q = end(&m, last);
            if avoid.is_some_and(|t| near(end(t, false), q) || near(end(t, true), q)) {
                continue;
            }
            let tag = |c: &Curve, last: bool| c.tag_of(if last { c.spans().saturating_sub(1) } else { 0 });
            let mine = tag(&m, last);
            let meet: Vec<(usize, bool)> = pool
                .iter()
                .enumerate()
                .filter_map(|(i, o)| o.as_ref().filter(|o| !o.closed && o.role == m.role && o.pts.len() >= 2).map(|o| (i, o)))
                .flat_map(|(i, o)| [false, true].into_iter().filter(|&l| near(end(o, l), q) && (any || tag(o, l) == mine)).map(move |l| (i, l)).collect::<Vec<_>>())
                .collect();
            let [(i, at_last)] = meet[..] else { continue };
            let mut o = pool[i].take().unwrap();
            eaten.push(i);
            m = if last {
                if at_last {
                    o.reverse();
                }
                self.chain(m, o)
            } else {
                if !at_last {
                    o.reverse();
                }
                self.chain(o, m)
            };
        }
        // both ends meet: a loop
        if m.pts.len() >= 4 && !eaten.is_empty() && near(end(&m, false), end(&m, true)) {
            let n = m.pts.len();
            let h = self.bend(&m, &m, m.handle(n - 1), m.handle(0));
            m.close_ends(h);
        }
        m
    }

    /// One line out of two: `b` starts where `a` ends.
    fn chain(&self, mut a: Curve, mut b: Curve) -> Curve {
        a.fit_handles();
        b.fit_handles();
        let h = self.bend(&a, &b, a.handles[a.pts.len() - 1], b.handles[0]);
        a.color = a.color.or(b.color);
        a.append(b, h);
        a
    }

    /// How a joined line passes the place where `b` goes on from the end of `a`: smoothly, or
    /// around a corner when the two meet at a clear angle.
    fn bend(&self, a: &Curve, b: &Curve, ha: Handle, hb: Handle) -> Handle {
        let (Some(pa), Some(pb)) = (self.path(a), self.path(b)) else { return Handle::default() };
        if ha.set.is_some() || hb.set.is_some() {
            // shaped by hand: both keep their shape
            let i = pa.ends.last().map(|e| e.0).unwrap_or_default();
            let o = pb.ends[0].1;
            let mode = if mesh::dot(mesh::norm(i), mesh::norm(o)) < -0.998 { HMode::Soft } else { HMode::Free };
            return Handle { mode, set: Some((i, o)) };
        }
        let win = self.surf.diag * 0.02;
        let dir = |ps: Vec<V3>| -> V3 {
            let q = ps.iter().find(|q| mesh::len(mesh::sub(**q, ps[0])) >= win).or(ps.last()).copied().unwrap_or(ps[0]);
            mesh::norm(mesh::sub(q, ps[0]))
        };
        let back = dir(self.surf.path_pos(&pa.path).into_iter().rev().collect());
        let on = dir(self.surf.path_pos(&pb.path));
        if (ha == CORNER && hb == CORNER) || mesh::dot(back, on) > -(48f64.to_radians().cos()) { CORNER } else { Handle::default() }
    }

    /// Whether an end of line ci lies on the open end of one other line, without being one line.
    fn can_join(&self, ci: usize) -> bool {
        let Some(c) = self.cs.curves.get(ci).filter(|c| !c.closed) else { return false };
        let mut pool: Vec<Option<Curve>> = self.cs.curves.iter().cloned().map(Some).collect();
        pool[ci] = None;
        let mut eaten = Vec::new();
        self.grow(c.clone(), &mut pool, &mut eaten, None, true);
        !eaten.is_empty()
    }

    /// Take line ci out and put it back in, joined to the lines its ends meet. Returns its new
    /// number and how many lines it took in.
    fn rejoin(&mut self, ci: usize, halves: bool) -> (usize, usize) {
        let group = if halves { [Some(ci), self.partner(ci)].into_iter().flatten().collect() } else { self.group_of(ci) };
        let c = self.cs.curves[ci].clone();
        let twin = group.iter().find(|&&j| j != ci).map(|&j| self.cs.curves[j].clone());
        let any = halves;
        // asked to join two halves that meet at the center: one line, not a pair any more
        let halves = halves && twin.as_ref().is_some_and(|t| {
            let e = |c: &Curve, k: usize| self.surf.pt(&c.pts[k]);
            [0, c.pts.len() - 1].iter().any(|&a| [0, t.pts.len() - 1].iter().any(|&b| mesh::len(mesh::sub(e(&c, a), e(t, b))) < self.touch()))
        });
        let mut i = 0;
        self.cs.curves.retain(|_| {
            i += 1;
            !group.contains(&(i - 1)) || (halves && i - 1 != ci)
        });
        self.weld(c, twin.filter(|_| !halves), any)
    }

    fn join_lines(&mut self, ci: usize) {
        self.push_undo();
        let before = self.pieces_n;
        let (ci, _) = self.rejoin(ci, true);
        self.recut(None);
        self.sel_curve = Some(ci);
        self.sel_point = None;
        let role = self.cs.curves[ci].role;
        self.report("Joined into one line".into(), role, ci, before);
    }

    /// Say plainly what a seam did.
    fn report(&mut self, what: String, role: CurveRole, ci: usize, before: usize) {
        if role == CurveRole::Marking {
            self.message = format!("{what} · guide lines show on the pattern and do not cut it");
            return;
        }
        let made = self.pieces_n.saturating_sub(before);
        let loose = self.loose.iter().filter(|l| self.same_group(l.0, ci)).count();
        self.message = if made > 0 {
            format!("{what} · it made {} · {} in all", if made == 1 { "a new piece".to_string() } else { format!("{made} new pieces") }, self.pieces_n)
        } else if loose > 0 {
            format!("{what} · it stops inside the piece (open circle): draw on from there to another seam or the border to cut a piece off")
        } else {
            format!("{what} · {} piece{}", self.pieces_n, if self.pieces_n == 1 { "" } else { "s" })
        };
        self.message.push_str(&self.not_flat());
    }

    /// What keeps pieces from lying flat, and what to do about it ("" when all of them do).
    pub(super) fn not_flat(&self) -> String {
        let n = self.islands.iter().filter(|i| i.scan.is_none() && !i.lies_flat()).count();
        let s = |n: usize| if n == 1 { ("", "s", "it") } else { ("s", "", "them") };
        match (self.shut, n) {
            (0, 0) => String::new(),
            (0, n) => format!(" · {n} piece{} go{} all the way around, like a sleeve: draw a line along {} to lay {} flat", s(n).0, if n == 1 { "es" } else { "" }, s(n).2, s(n).2),
            (k, _) => format!(" · {k} part{} {} closed all around: draw a line on {} to see {} flat", s(k).0, if k == 1 { "is" } else { "are" }, s(k).2, s(k).2),
        }
    }

    /// Add straight opening seams to pieces that cannot lie flat, or take them away again.
    pub(super) fn set_openings(&mut self, on: bool) {
        if self.mesh.polys.is_empty() || self.cs.open_anyway == on {
            return;
        }
        self.push_undo();
        self.cs.open_anyway = on;
        self.sel_opening = None;
        self.recut(None);
        let n = self.cs.openings.len();
        self.message = match (on, n) {
            (true, 0) => "Every piece lies flat already: no opening seams needed".into(),
            (true, n) => format!("{n} opening seam{} added (dashed lines) · click one and choose Edit as seam to move it", if n == 1 { "" } else { "s" }),
            (false, _) => format!("Opening seams off: only your own lines cut the model{}", self.not_flat()),
        };
    }

    /// Mirror copy of a line: None when it lies on the middle, Some(None) when it crosses it.
    fn twin_of(&self, c: &Curve) -> Option<Option<Curve>> {
        let (ax, mid, tol) = (self.sym_axis, self.mid(), self.surf.diag * 0.004);
        let p = self.path(c)?;
        let (mut lo, mut hi) = (0.0f64, 0.0f64);
        for q in self.surf.path_pos(&p.path) {
            lo = lo.min(q[ax] - mid);
            hi = hi.max(q[ax] - mid);
        }
        if lo > -tol && hi < tol {
            return None;
        }
        if lo < -tol && hi > tol {
            return Some(None);
        }
        Some(Some(self.mirror_curve(c)))
    }

    fn mirror_curve(&self, c: &Curve) -> Curve {
        let mut t = c.clone();
        t.pts = c.pts.iter().map(|p| self.mirror_pt(p)).collect();
        t.handles = c.handles.iter().map(|h| self.mirror_handle(h)).collect();
        t
    }

    /// Whether every part of path a lies on path b (both ways: the same line on the model).
    fn same_line(&self, a: &CurvePath, b: &CurvePath) -> bool {
        let tol = self.surf.diag * 0.004;
        let on = |a: &CurvePath, b: &CurvePath| {
            let ps = self.surf.path_pos(&a.path);
            let st = (ps.len() / 16).max(1);
            ps.iter().step_by(st).chain(ps.last()).all(|&q| b.nearest(&self.surf, q).is_some_and(|n| n.0 < tol))
        };
        on(a, b) && on(b, a)
    }

    /// While the mirror is on: for a line that runs across the center and is its own mirror image,
    /// the point on the other side of each of its points (itself for one on the center).
    fn own_mirror(&self, ci: usize) -> Option<Vec<Option<usize>>> {
        let c = self.cs.curves.get(ci)?;
        if !self.sym_on || self.partner(ci).is_some() || !matches!(self.twin_of(c), Some(None)) {
            return None;
        }
        let (p, t) = (self.path(c)?, self.path(&self.mirror_curve(c))?);
        if !self.same_line(&p, &t) {
            return None;
        }
        let tol = self.surf.diag * 0.006;
        let pos: Vec<V3> = c.pts.iter().map(|p| self.surf.pt(p)).collect();
        let find = |q: V3| {
            let d = |k: usize| mesh::len(mesh::sub(pos[k], q));
            (0..pos.len()).min_by(|&a, &b| d(a).total_cmp(&d(b))).filter(|&k| d(k) < tol)
        };
        Some(pos.iter().map(|&q| find(self.mirror_at(q))).collect())
    }

    /// The point of line ci nearest to a place.
    fn point_near(&self, ci: usize, q: V3) -> Option<usize> {
        let d = |p: &SurfPt| mesh::len(mesh::sub(self.surf.pt(p), q));
        self.cs.curves.get(ci)?.pts.iter().enumerate().min_by(|a, b| d(a.1).total_cmp(&d(b.1))).map(|x| x.0)
    }

    /// Give every seam without a twin one on the other side.
    pub(super) fn mirror_all_seams(&mut self) {
        let mut new = Vec::new();
        let tol = self.surf.diag * 0.012;
        for ci in 0..self.cs.curves.len() {
            let c = &self.cs.curves[ci];
            if self.partner(ci).is_some() {
                continue;
            }
            let Some(Some(t)) = self.twin_of(c) else { continue };
            // already there, drawn by hand?
            let Some(tp) = self.path(&t) else { continue };
            let ps = self.surf.path_pos(&tp.path);
            let there = ps.iter().step_by((ps.len() / 12).max(1)).all(|&q| {
                self.cs.curves.iter().filter(|o| o.role == t.role).any(|o| self.path(o).and_then(|p| p.nearest(&self.surf, q)).is_some_and(|n| n.0 < tol))
            });
            if !there {
                new.push((ci, t));
            }
        }
        if new.is_empty() {
            self.message = "Nothing to copy: every line already has its other side, or crosses the middle".into();
            return;
        }
        self.push_undo();
        let n = new.len();
        for (ci, t) in new {
            self.cs.curves.push(t);
            self.seat_twin(ci, self.cs.curves.len() - 1);
        }
        self.recut(None);
        self.message = format!("{n} line{} copied to the other side · {} pieces", if n == 1 { "" } else { "s" }, self.pieces_n);
    }

    /// Seams along the sharp edges of the model, as curves that can be reshaped.
    pub(super) fn suggest_seams(&mut self) {
        let m = self.surf.mesh.clone();
        let sharp: Vec<usize> = (0..m.edges.len()).filter(|&e| m.edge_real[e] && m.edge_polys[e].len() == 2 && m.edge_angle(e) >= self.auto_angle).collect();
        let mut g = self.cs.next_group;
        let new: Vec<Curve> = drawn::from_edges(&self.surf, &sharp, self.surf.diag * 0.04, &mut g);
        let tol = self.surf.diag * 0.004;
        let new: Vec<Curve> = new
            .into_iter()
            .filter(|c| {
                let Some(p) = self.path(c) else { return false };
                let ps = self.surf.path_pos(&p.path);
                !ps.iter().step_by((ps.len() / 8).max(1)).all(|&q| self.cs.curves.iter().any(|o| self.path(o).and_then(|p| p.nearest(&self.surf, q)).is_some_and(|n| n.0 < tol)))
            })
            .collect();
        if new.is_empty() {
            self.message = format!("No new sharp edges above {:.0}°: lower the angle, or draw the seams with the Seam tool", self.auto_angle);
            return;
        }
        self.push_undo();
        let n = new.len();
        self.cs.next_group = g;
        self.cs.curves.extend(new);
        self.recut(None);
        self.message = format!("{n} seam{} along the sharp edges · {} pieces · reshape or delete them like any other seam", if n == 1 { "" } else { "s" }, self.pieces_n);
    }

    pub(super) fn clear_all_seams(&mut self) {
        if !self.cs.curves.iter().any(|c| c.role == CurveRole::Seam) && !self.unfolded {
            self.message = "There are no seams".into();
            return;
        }
        self.push_undo();
        self.cs.curves.retain(|c| c.role != CurveRole::Seam);
        self.cs.open_anyway = false;
        self.sel_curve = None;
        self.sel_point = None;
        self.recut(None);
        self.message = "All seams removed: the model is unwrapped as it is (Ctrl Z brings them back)".into();
    }

    /// Turn a line the app added into a seam of the user.
    pub(super) fn keep_opening(&mut self, i: usize) {
        let Some(o) = self.cs.openings.get(i).filter(|o| o.ends.len() == 2).cloned() else {
            self.message = "This line cannot be edited: draw your own seam there instead".into();
            return;
        };
        self.push_undo();
        // the pattern does not change: this line simply becomes a seam you can move
        let mut c = Curve::new(CurveRole::Seam, self.cs.next_group);
        self.cs.next_group += 1;
        c.pts = o.ends;
        c.fit_handles();
        let ci = self.cs.curves.len();
        self.cs.curves.push(c);
        // ends exactly on the seams they touched
        for k in 0..2 {
            let q = self.surf.pt(&self.cs.curves[ci].pts[k]);
            let hit = (0..ci).filter_map(|j| self.path(&self.cs.curves[j]).and_then(|p| p.nearest(&self.surf, q))).filter(|n| n.0 < self.surf.diag * 0.01).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some(h) = hit {
                self.cs.curves[ci].pts[k] = h.2;
            }
        }
        self.recut(None);
        self.sel_curve = Some(ci);
        self.message = "This opening is now your seam: drag it where you want the piece to open".into();
    }

    // ------------------------------------------------------------ reshaping

    /// Whether points of lines are shown and can be dragged.
    pub(super) fn handles_live(&self) -> bool {
        matches!(self.tool, Tool::Select | Tool::Seam) && self.drawing.is_none()
    }

    /// Points of the picked line that can be seen: (point, screen position).
    fn points(&self, rect: Rect, ci: usize) -> Vec<(usize, Pos2)> {
        let Some(c) = self.cs.curves.get(ci) else { return Vec::new() };
        let basis = self.cam.basis();
        c.pts
            .iter()
            .enumerate()
            .filter_map(|(k, p)| {
                let q = self.surf.pt(p);
                let s = self.cam.project(&basis, rect, q)?.0;
                self.visible(&basis, q).then_some((k, s))
            })
            .collect()
    }

    /// Point under the mouse, of the picked line or the one pointed at. Only Select picks points:
    /// the drawing tools start a new line there instead.
    pub(super) fn point_at(&self, rect: Rect, p: Pos2) -> Option<(usize, usize)> {
        if self.tool != Tool::Select {
            return None;
        }
        let near = |ci: usize| {
            self.points(rect, ci)
                .into_iter()
                .filter(|h| h.1.distance(p) < 10.0)
                .min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p)))
                .map(|h| (ci, h.0))
        };
        self.sel_curve.and_then(near).or_else(|| self.curve_at(rect, p).and_then(near))
    }

    /// Handle ends of the picked point: (side 0 in / 1 out, tip and point on screen).
    fn tips(&self, rect: Rect) -> Vec<(usize, Pos2, Pos2)> {
        let (Some(ci), Some(k)) = (self.sel_curve, self.sel_point) else { return Vec::new() };
        let Some(c) = self.cs.curves.get(ci).filter(|c| k < c.pts.len()) else { return Vec::new() };
        // a corner has no handles
        if self.tool != Tool::Select || c.handle(k) == CORNER {
            return Vec::new();
        }
        let Some(cp) = self.path(c) else { return Vec::new() };
        let basis = self.cam.basis();
        let q = self.surf.pt(&c.pts[k]);
        let Some((a, _)) = self.cam.project(&basis, rect, q) else { return Vec::new() };
        if !self.visible(&basis, q) {
            return Vec::new();
        }
        let n = c.pts.len();
        [cp.ends[k].0, cp.ends[k].1]
            .into_iter()
            .enumerate()
            .filter(|&(side, _)| c.closed || !((side == 0 && k == 0) || (side == 1 && k == n - 1)))
            .filter_map(|(side, off)| self.cam.project(&basis, rect, mesh::add(q, off)).map(|t| (side, t.0, a)))
            .collect()
    }

    pub(super) fn tip_at(&self, rect: Rect, p: Pos2) -> Option<usize> {
        self.tips(rect).into_iter().filter(|t| t.1.distance(p) < 8.0 && t.2.distance(p) > 7.0).min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p))).map(|t| t.0)
    }

    /// What a press at `p` would drag: a handle, a point or the line itself.
    pub(super) fn grab(&mut self, rect: Rect, p: Pos2) -> Option<Drag3> {
        if self.tool != Tool::Select {
            return None;
        }
        if let (Some(side), Some(ci), Some(k)) = (self.tip_at(rect, p), self.sel_curve, self.sel_point) {
            self.begin_edit(p);
            return Some(Drag3::EditHandle { ci, k, side });
        }
        if let Some((ci, k)) = self.point_at(rect, p) {
            self.sel_curve = Some(ci);
            self.sel_point = Some(k);
            self.begin_edit(p);
            return Some(Drag3::EditPt { ci, k });
        }
        let (_, ci, leg, f) = self.line_at(rect, p, 8.0, &|_| true)?;
        self.sel_curve = Some(ci);
        self.sel_point = None;
        self.begin_edit(p);
        Some(Drag3::Pull { ci, leg, f })
    }

    fn begin_edit(&mut self, from: Pos2) {
        self.edit = Some(Edit { before: self.snapshot(), joins: self.joins(), start: self.cs.curves.clone(), from, moved: false, stale: false });
    }

    /// Add a point to line ci alone, where it passes nearest to `pt`. Returns its number.
    fn add_point(&mut self, ci: usize, pt: SurfPt) -> Option<usize> {
        let (_, (span, _), _) = self.path(self.cs.curves.get(ci)?)?.nearest(&self.surf, self.surf.pt(&pt))?;
        let c = &mut self.cs.curves[ci];
        c.insert(span + 1, pt, Handle::default());
        Some(span + 1)
    }

    /// Add a point to line ci and, with the mirror on, its counterpart on the other side. Returns
    /// its number.
    fn put_point(&mut self, ci: usize, pt: SurfPt) -> Option<usize> {
        let own = self.own_mirror(ci).is_some();
        let group = self.group_of(ci);
        let k = self.add_point(ci, pt)?;
        let mpt = self.mirror_pt(&pt);
        if own {
            if mesh::len(mesh::sub(self.surf.pt(&pt), self.surf.pt(&mpt))) > self.surf.diag * 0.006 {
                let m = self.add_point(ci, mpt)?;
                return Some(if m <= k { k + 1 } else { k });
            }
            return Some(k);
        }
        for j in group.into_iter().filter(|&j| j != ci) {
            let c = &mut self.cs.curves[j];
            if k <= c.pts.len() {
                c.insert(k, mpt, Handle::default());
            }
        }
        Some(k)
    }

    /// Where the line is at leg `leg`, part `f` along it.
    fn leg_pt(&self, ci: usize, leg: usize, f: f64) -> Option<SurfPt> {
        Some(self.surf.leg_point(&self.path(self.cs.curves.get(ci)?)?.path, leg, f))
    }

    /// Follow the mouse with whatever is being dragged.
    pub(super) fn edit_step(&mut self, rect: Rect, p: Pos2, mods: egui::Modifiers) {
        let Some(ed) = &self.edit else { return };
        if !ed.moved && ed.from.distance(p) < 4.0 {
            return;
        }
        // the pulled place, before the line gets new points
        let pull = if let Drag3::Pull { ci, leg, f } = self.drag3 { self.leg_pt(ci, leg, f).map(|p| (ci, p)) } else { None };
        if !ed.moved && self.sym_on {
            if let Drag3::EditPt { ci, .. } | Drag3::EditHandle { ci, .. } | Drag3::Pull { ci, .. } = self.drag3 {
                let at = match self.drag3 {
                    Drag3::EditPt { k, .. } | Drag3::EditHandle { k, .. } => self.cs.curves.get(ci).and_then(|c| c.pts.get(k)).map(|p| self.surf.pt(p)),
                    _ => None,
                };
                self.pair_up(ci);
                // the same point may have another number now
                if let Some(n) = at.and_then(|q| self.point_near(ci, q)) {
                    if let Drag3::EditPt { k, .. } | Drag3::EditHandle { k, .. } = &mut self.drag3 {
                        *k = n;
                    }
                    self.sel_point = Some(n);
                }
                let (start, joins) = (self.cs.curves.clone(), self.joins());
                if let Some(ed) = self.edit.as_mut() {
                    ed.start = start;
                    ed.joins = joins;
                }
            }
        }
        if let Some((ci, pt)) = pull {
            // pulling the line itself adds a point there and drags it
            let hung = self.edit.as_ref().unwrap().joins.clone();
            let Some(k) = self.put_point(ci, pt) else { return };
            // the new point may bend the line a little: what hangs on it stays on it
            let group = self.group_of(ci);
            self.follow_near(&hung, &group);
            let (start, joins) = (self.cs.curves.clone(), self.joins());
            if let Some(ed) = self.edit.as_mut() {
                ed.start = start;
                ed.joins = joins;
            }
            self.sel_point = Some(k);
            self.drag3 = Drag3::EditPt { ci, k };
        }
        let mut curves = std::mem::replace(&mut self.cs.curves, self.edit.as_ref().unwrap().start.clone());
        // the point on the other side of a line that is its own mirror image
        let own = match self.drag3 {
            Drag3::EditPt { ci, k } | Drag3::EditHandle { ci, k, .. } => self.own_mirror(ci).and_then(|m| m.get(k).copied().flatten()),
            _ => None,
        };
        let ok = match self.drag3 {
            Drag3::EditPt { ci, k } => match self.target(rect, p, Some((ci, k)), !mods.command) {
                Some(mut t) => {
                    if own == Some(k) {
                        // on the center: it stays there
                        t.q = self.surf.pt(&t.pt);
                        t.q[self.sym_axis] = self.mid();
                        t.pt = self.surf.closest(t.q);
                    }
                    let m = self.mirror_pt(&t.pt);
                    let ends = !self.cs.curves[ci].closed && (k == 0 || k + 1 == self.cs.curves[ci].pts.len());
                    let group = self.group_of(ci);
                    for &j in &group {
                        if let Some(x) = self.cs.curves[j].pts.get_mut(k) {
                            *x = if j == ci { t.pt } else { m };
                        }
                        if j != ci && ends {
                            self.seat_twin(ci, j);
                        } else if j != ci && matches!(t.m, Magnet::Point | Magnet::Seam) {
                            // on a line here: on that line's other side there
                            if let Some(n) = self.near_line(self.surf.pt(&m), self.surf.diag * 0.02, j) {
                                self.cs.curves[j].pts[k] = n.2;
                            }
                        }
                    }
                    if let Some(o) = own.filter(|&o| o != k) {
                        let on = if matches!(t.m, Magnet::Point | Magnet::Seam) { self.near_line(self.surf.pt(&m), self.surf.diag * 0.02, ci) } else { None };
                        self.cs.curves[ci].pts[o] = on.map(|n| n.2).unwrap_or(m);
                    }
                    let joins = self.edit.as_ref().unwrap().joins.clone();
                    self.follow(&joins, &group, Some((ci, k)));
                    self.magnet = Some(t);
                    true
                }
                None => false,
            },
            Drag3::EditHandle { ci, k, side } => match self.tip_offset(rect, ci, k, p) {
                Some(off) => {
                    let pulled = if mods.shift { self.tip_snap(rect, ci, k, p, off) } else { None };
                    let off = pulled.map(|t| t.0).unwrap_or(off);
                    self.magnet = pulled.map(|t| t.1);
                    let mut h = self.handle_after(ci, k, side, off, mods.alt);
                    let mh = self.mirror_handle(&h);
                    // on the other side of one line the way in is the way out
                    let turned = Handle { mode: mh.mode, set: mh.set.map(|(a, b)| (b, a)) };
                    if own == Some(k) {
                        if let (Some(h), Some(t)) = (h.set.as_mut(), turned.set) {
                            if side == 0 { h.1 = t.1 } else { h.0 = t.0 }
                        }
                    }
                    let group = self.group_of(ci);
                    for &j in &group {
                        let c = &mut self.cs.curves[j];
                        c.fit_handles();
                        if k < c.handles.len() {
                            c.handles[k] = if j == ci { h } else { mh };
                        }
                    }
                    if let Some(x) = own.filter(|&o| o != k).and_then(|o| self.cs.curves[ci].handles.get_mut(o)) {
                        *x = turned;
                    }
                    let joins = self.edit.as_ref().unwrap().joins.clone();
                    self.follow(&joins, &group, None);
                    true
                }
                None => false,
            },
            _ => false,
        };
        // a shape that cannot lie on the model is not taken
        if !ok || self.cs.curves.iter().any(|c| self.path(c).is_none()) {
            self.cs.curves = curves;
            return;
        }
        if curves == self.cs.curves {
            return;
        }
        std::mem::swap(&mut curves, &mut self.cs.curves);
        // every step starts from the state before the drag, so nothing drifts
        let live = self.recut_ms < LIVE_MS;
        if live {
            self.back_to_start(curves);
            self.recut(None);
        } else {
            self.cs.curves = curves;
        }
        if let Some(ed) = self.edit.as_mut() {
            ed.moved = true;
            ed.stale = !live;
        }
    }

    /// The model and pattern as they were before the drag, with the curves given.
    fn back_to_start(&mut self, curves: Vec<Curve>) {
        let Some(b) = self.edit.as_ref().map(|e| e.before.clone()) else { return };
        self.mesh = b.mesh;
        self.seams = b.seams;
        self.islands = b.islands;
        self.unfolded = b.unfolded;
        let next = self.cs.next_group.max(b.cs.next_group);
        self.cs = b.cs;
        self.cs.next_group = next;
        self.cs.curves = curves;
        self.hover_piece = None;
    }

    /// The mouse button was released.
    pub(super) fn edit_end(&mut self) {
        let drag = std::mem::replace(&mut self.drag3, Drag3::None);
        let magnet = self.magnet.take();
        let Some(ed) = &self.edit else { return };
        if !ed.moved {
            self.cs.curves = ed.before.cs.curves.clone();
            self.edit = None;
            self.sel_point = self.sel_point.filter(|&k| self.sel_curve.and_then(|c| self.cs.curves.get(c)).is_some_and(|c| k < c.pts.len()));
            return;
        }
        let mut curves = self.cs.curves.clone();
        let mut stale = ed.stale;
        // an end dropped on the line's other end closes it
        if let (Drag3::EditPt { ci, k }, Some(t)) = (&drag, magnet) {
            if t.m == Magnet::Close {
                for j in self.group_of(*ci) {
                    let c = &mut curves[j];
                    c.remove_end(*k);
                }
                self.sel_point = None;
                stale = true;
            }
        }
        let mut joined = 0;
        if let (Drag3::EditPt { ci, .. }, Some(Target { m: Magnet::End, .. })) = (&drag, magnet) {
            // an end dropped on the end of another line: the two are one line now
            self.back_to_start(curves);
            let (i, n) = self.rejoin(*ci, false);
            joined = n;
            self.recut(None);
            self.sel_curve = Some(i);
            self.sel_point = None;
        } else if stale {
            self.back_to_start(curves);
            self.recut(None);
        }
        let ed = self.edit.take().unwrap();
        let before = ed.before;
        self.push_snapshot(before);
        if let (Some(ci), true) = (self.sel_curve, joined > 0) {
            let role = self.cs.curves[ci].role;
            self.report("Joined into one line".into(), role, ci, self.pieces_n);
        } else if let Drag3::EditPt { ci, .. } | Drag3::EditHandle { ci, .. } = drag {
            if let Some((role, name)) = self.cs.curves.get(ci).map(|c| (c.role, line_name(c))) {
                self.report(format!("{name} reshaped"), role, ci, self.pieces_n);
            }
        }
    }

    pub(super) fn edit_cancel(&mut self) {
        if let Some(ed) = self.edit.take() {
            self.drag3 = Drag3::None;
            self.magnet = None;
            if ed.moved {
                let (c, k) = (self.sel_curve, self.sel_point);
                self.restore(ed.before);
                self.sel_curve = c.filter(|&c| c < self.cs.curves.len());
                self.sel_point = k.filter(|&k| self.sel_curve.is_some_and(|c| k < self.cs.curves[c].pts.len()));
            }
            self.message = "Change cancelled".into();
        }
    }

    /// Where a handle end dragged to `m` lies, as an offset along the surface at its point.
    fn tip_offset(&self, rect: Rect, ci: usize, k: usize, m: Pos2) -> Option<V3> {
        let s = self.cs.curves.get(ci)?.pts.get(k)?;
        let q = self.surf.pt(s);
        let n = *self.surf.mesh.tri_normal.get(s.tri)?;
        let (o, d) = self.cam.ray(rect, m);
        let den = mesh::dot(d, n);
        if den.abs() < 0.05 {
            return None;
        }
        let t = mesh::dot(mesh::sub(q, o), n) / den;
        let off = mesh::sub(mesh::add(o, mesh::scale(d, t)), q);
        (t > 0.0 && mesh::len(off) < self.surf.diag * 2.0 && mesh::len(off) > 1e-9).then_some(off)
    }

    /// Shift while dragging a handle: where the pull of the center line and of other lines puts it.
    /// When its point lies on one of them the handle runs exactly along that line or square to it;
    /// otherwise its tip goes onto the line it is close to.
    fn tip_snap(&self, rect: Rect, ci: usize, k: usize, m: Pos2, off: V3) -> Option<(V3, Target)> {
        let s = *self.cs.curves.get(ci)?.pts.get(k)?;
        let q = self.surf.pt(&s);
        let n = *self.surf.mesh.tri_normal.get(s.tri)?;
        let flat = |v: V3| mesh::sub(v, mesh::scale(n, mesh::dot(v, n)));
        let at = |off: V3, m: Magnet| {
            let q = mesh::add(q, off);
            (off, Target { pt: s, q, m })
        };
        let locked = |along: V3| -> Option<(V3, Target)> {
            let along = flat(along);
            if mesh::len(along) < 0.2 {
                return None;
            }
            let along = mesh::norm(along);
            let square = mesh::cross(n, along);
            let (a, b) = (mesh::dot(off, along), mesh::dot(off, square));
            Some(if a.abs() >= b.abs() { at(mesh::scale(along, a), Magnet::Along) } else { at(mesh::scale(square, b), Magnet::Square) })
        };
        let (ax, mid) = (self.sym_axis, self.mid());
        let mut axis = [0.0; 3];
        axis[ax] = 1.0;
        if (q[ax] - mid).abs() < self.touch() {
            if let Some(t) = locked(mesh::cross(n, axis)) {
                return Some(t);
            }
        }
        // the point lies on another line
        let host = (0..self.cs.curves.len()).filter(|&j| !self.same_group(ci, j)).find_map(|j| {
            let p = self.path(&self.cs.curves[j])?;
            let ps = self.surf.path_pos(&p.path);
            ps.windows(2).find_map(|w| {
                let d = mesh::sub(w[1], w[0]);
                let f = (mesh::dot(mesh::sub(q, w[0]), d) / mesh::dot(d, d).max(1e-30)).clamp(0.0, 1.0);
                (mesh::len(mesh::sub(q, mesh::add(w[0], mesh::scale(d, f)))) < self.touch() && mesh::len(d) > 1e-9).then(|| mesh::norm(d))
            })
        });
        if let Some(t) = host.and_then(locked) {
            return Some(t);
        }
        let basis = self.cam.basis();
        let tip = |to: V3| self.cam.project(&basis, rect, to).and_then(|s| self.tip_offset(rect, ci, k, s.0));
        if let Some((_, c, _)) = self.center_at(rect, m, SNAP_CENTER * 2.0) {
            if let Some(off) = tip(c) {
                // exactly on the plane, not only where it looks to be from here
                let a = flat(axis);
                let k = if a[ax] > 0.05 { (mid - q[ax] - off[ax]) / a[ax] } else { 0.0 };
                return Some(at(mesh::add(off, mesh::scale(a, k)), Magnet::Middle));
            }
        }
        let (_, j, leg, f) = self.line_at(rect, m, SNAP_LINE * 1.6, &|j| !self.same_group(ci, j))?;
        let p = self.path(&self.cs.curves[j])?;
        tip(self.surf.pt(&self.surf.leg_point(&p.path, leg, f))).map(|off| at(off, Magnet::Seam))
    }

    /// New handles of point k after its `side` end (0 in, 1 out) moved to `off`; `free` lets the
    /// other one stay where it is.
    fn handle_after(&self, ci: usize, k: usize, side: usize, off: V3, free: bool) -> Handle {
        let c = &self.cs.curves[ci];
        let mode = if free { HMode::Free } else { c.handle(k).mode };
        let (hi, ho) = c.handle(k).set.or_else(|| self.path(c).map(|p| p.ends[k])).unwrap_or_default();
        let turned = |keep: V3| mesh::scale(mesh::norm(off), -mesh::len(keep));
        let set = match (side, mode) {
            (0, HMode::Free) => (off, ho),
            (_, HMode::Free) => (hi, off),
            // smooth: the other handle turns to stay in line and keeps its length
            (0, HMode::Soft) => (off, turned(ho)),
            (_, HMode::Soft) => (turned(hi), off),
        };
        Handle { mode, set: Some(set) }
    }

    /// One undoable change of line ci and its twin (`f` gets each of them).
    fn change(&mut self, ci: usize, f: impl Fn(&mut Curve)) {
        self.change_at(ci, None, |c, _| f(c));
    }

    /// The same for one point: `f` also gets the numbers of the points to change, last one first:
    /// the point, and the one on the other side when the line is its own mirror image.
    fn change_at(&mut self, ci: usize, k: Option<usize>, f: impl Fn(&mut Curve, &[usize])) {
        self.push_undo();
        let at = k.and_then(|k| self.cs.curves.get(ci)?.pts.get(k)).map(|p| self.surf.pt(p));
        self.pair_up(ci);
        let mut ks: Vec<usize> = at.and_then(|q| self.point_near(ci, q)).into_iter().collect();
        if let Some(&k) = ks.first() {
            self.sel_point = Some(k);
            ks.extend(self.own_mirror(ci).and_then(|m| m[k]).filter(|&o| o != k));
        }
        ks.sort_unstable_by(|a, b| b.cmp(a));
        let joins = self.joins();
        let group = self.group_of(ci);
        for &j in &group {
            self.cs.curves[j].fit_handles();
            f(&mut self.cs.curves[j], &ks);
        }
        self.follow_near(&joins, &group);
        self.recut(None);
    }

    /// Double click: add a point to the line under the mouse.
    pub(super) fn insert_point(&mut self, rect: Rect, p: Pos2) -> bool {
        let Some((_, ci, leg, f)) = self.line_at(rect, p, 8.0, &|_| true) else { return false };
        self.insert_at(ci, leg, f);
        true
    }

    fn insert_at(&mut self, ci: usize, leg: usize, f: f64) {
        let Some(pt) = self.leg_pt(ci, leg, f) else { return };
        self.push_undo();
        self.pair_up(ci);
        let joins = self.joins();
        let k = self.put_point(ci, pt);
        self.follow_near(&joins, &self.group_of(ci));
        self.recut(None);
        self.sel_curve = Some(ci);
        self.sel_point = k;
        self.message = "Point added · drag it to reshape the line".into();
    }

    /// Remove a point; a line with no point to spare is deleted.
    pub(super) fn delete_point(&mut self, ci: usize, k: usize) {
        let Some(c) = self.cs.curves.get(ci) else { return };
        if c.pts.len() <= c.min_pts() {
            self.delete_curve(ci);
            return;
        }
        self.change_at(ci, Some(k), |c, ks| {
            for &k in ks {
                if k < c.pts.len() && c.pts.len() > c.min_pts() {
                    c.remove(k);
                }
            }
        });
        self.sel_curve = Some(ci);
        self.sel_point = None;
        self.message = "Point removed · Delete again removes the whole line".into();
    }

    /// Smooth or corner, for one point or the whole line.
    pub(super) fn set_corner(&mut self, ci: usize, k: Option<usize>, corner: bool) {
        self.change_at(ci, k, |c, ks| {
            for (i, h) in c.handles.iter_mut().enumerate() {
                if k.is_none() || ks.contains(&i) {
                    *h = if corner { CORNER } else { Handle::default() };
                }
            }
        });
        self.message = match (k.is_some(), corner) {
            (true, true) => "Corner: the line turns sharply at this point",
            (true, false) => "Smooth: the line flows through this point",
            (false, true) => "Straight lines between the points",
            (false, false) => "One smooth curve through all the points",
        }
        .into();
    }

    fn close_line(&mut self, ci: usize) {
        let before = self.pieces_n;
        self.change(ci, |c| {
            c.closed = c.pts.len() >= 3;
            c.settle();
        });
        let role = self.cs.curves[ci].role;
        self.report("Line closed".into(), role, ci, before);
    }

    fn swap_role(&mut self, ci: usize) {
        let to = if self.cs.curves[ci].role == CurveRole::Seam { CurveRole::Marking } else { CurveRole::Seam };
        let before = self.pieces_n;
        self.change(ci, |c| {
            c.role = to;
            c.set_tag(Tag::Plain);
        });
        self.report(format!("Now a {}", line_name(&self.cs.curves[ci]).to_lowercase()), to, ci, before);
    }

    /// The stretch colours are on show in one of the views.
    pub(super) fn stretch_shown(&self) -> bool {
        self.shade3 == Shade3::Stretch || self.shade2 == Shade2::Stretch
    }

    /// Say what a seam is for: a marking, a relief seam, or neither.
    fn set_tag(&mut self, ci: usize, tag: Tag) {
        self.change(ci, |c| {
            c.role = CurveRole::Seam;
            c.set_tag(tag);
        });
        let relief = self.relief_text();
        self.message = match tag {
            Tag::Plain => "Now a normal seam".into(),
            Tag::Marking => "Marking: still a seam · turn Seams off above the 3D view to see only the markings".into(),
            Tag::Relief => format!("Relief seam: it has its own seam allowance ({relief}), set in the Fabric tab"),
        };
        if !self.shown(&self.cs.curves[ci]) {
            self.sel_curve = None;
            self.sel_point = None;
        }
    }

    pub(super) fn delete_curve(&mut self, ci: usize) {
        let Some(name) = self.cs.curves.get(ci).map(line_name) else { return };
        self.push_undo();
        self.pair_up(ci);
        let gone = self.group_of(ci);
        let mut i = 0;
        self.cs.curves.retain(|_| {
            i += 1;
            !gone.contains(&(i - 1))
        });
        self.sel_curve = None;
        self.sel_point = None;
        self.recut(None);
        self.message = format!("{name} deleted · {} piece{}", self.pieces_n, if self.pieces_n == 1 { "" } else { "s" });
    }

    /// Keys while drawing / editing lines; true when the key was used.
    pub(super) fn curve_key(&mut self, k: Key, mods: egui::Modifiers) -> bool {
        if self.edit.is_some() {
            if k == Key::Escape {
                self.edit_cancel();
            }
            return true;
        }
        if self.drawing.is_some() {
            match k {
                Key::Enter => self.finish_drawing(false),
                Key::Escape => {
                    self.drawing = None;
                    self.message = "Line cancelled".into();
                }
                Key::Backspace | Key::Delete => self.pen_back(),
                Key::Z if mods.command => self.pen_back(),
                _ => return false,
            }
            return true;
        }
        match (self.sel_curve.filter(|&c| c < self.cs.curves.len()), k) {
            (Some(ci), Key::Delete | Key::Backspace | Key::X) if !mods.any() && self.tool != Tool::Grain => {
                let at = self.picked_parts().to_vec();
                match self.sel_point {
                    Some(k) => self.delete_point(ci, k),
                    None if !at.is_empty() => self.delete_parts(ci, &at),
                    None => self.delete_curve(ci),
                }
                true
            }
            (Some(_), Key::Escape) => {
                self.sel_curve = None;
                self.sel_point = None;
                true
            }
            _ => false,
        }
    }

    /// Take back the last point of the line being drawn.
    fn pen_back(&mut self) {
        if let Some(d) = self.drawing.as_mut() {
            d.c.pts.pop();
            d.c.handles.pop();
            if d.c.pts.is_empty() {
                self.drawing = None;
            }
        }
    }

    // ------------------------------------------------------------ on top of the 3D view

    /// Paint a line on the surface where it can be seen.
    fn paint_path(&self, painter: &egui::Painter, rect: Rect, path: &SPath, strokes: &[Stroke]) {
        self.paint_line(painter, rect, &self.surf.path_pos(path), strokes);
    }

    fn paint_line(&self, painter: &egui::Painter, rect: Rect, ps: &[V3], strokes: &[Stroke]) {
        let basis = self.cam.basis();
        let mut runs: Vec<Vec<Pos2>> = Vec::new();
        let mut on = false;
        for i in 0..ps.len().saturating_sub(1) {
            let mid = mesh::scale(mesh::add(ps[i], ps[i + 1]), 0.5);
            let (a, b) = (self.cam.project(&basis, rect, ps[i]), self.cam.project(&basis, rect, ps[i + 1]));
            match (a, b) {
                (Some(a), Some(b)) if self.visible(&basis, mid) => {
                    if !on {
                        runs.push(vec![a.0]);
                    }
                    runs.last_mut().unwrap().push(b.0);
                    on = true;
                }
                _ => on = false,
            }
        }
        for st in strokes {
            for r in &runs {
                painter.add(Shape::line(r.clone(), *st));
            }
        }
    }

    /// The tagged parts of a line in their colours, over the line itself.
    fn paint_tags(&self, painter: &egui::Painter, rect: Rect, ci: usize, p: &CurvePath, w: f32) {
        let c = &self.cs.curves[ci];
        for i in (0..c.parts.len()).filter(|&i| c.parts[i] != Tag::Plain) {
            self.paint_line(painter, rect, &p.stretch(&self.surf, i, 0.0, 1.0), &[Stroke::new(w, tag_color(c.parts[i]))]);
        }
    }

    /// On the picked line: the places where other lines cross it, the picked parts, and the part
    /// a click would pick.
    fn paint_parts(&self, painter: &egui::Painter, rect: Rect, ci: usize, pointer: Option<Pos2>) {
        let parts = self.parts(ci);
        if parts.len() < 2 {
            return;
        }
        let picked: Vec<Part> = self.picked_parts().iter().filter_map(|&q| self.part_near(ci, q)).collect();
        for &p in &picked {
            let col = self.cs.curves.get(ci).map(|c| c.tag_of(p.span)).filter(|t| *t != Tag::Plain).map(tag_color);
            let mut st = vec![Stroke::new(9.0, Color32::from_black_alpha(150)), Stroke::new(7.0, C_ACCENT)];
            st.extend(col.map(|c| Stroke::new(3.0, c)));
            self.paint_line(painter, rect, &self.part_line(ci, p), &st);
        }
        let hot = pointer.and_then(|p| self.line_at(rect, p, 8.0, &|c| c == ci)).and_then(|h| self.leg_pt(ci, h.2, h.3)).and_then(|q| self.part_near(ci, self.surf.pt(&q)));
        if let Some(p) = hot.filter(|p| !picked.contains(p)) {
            self.paint_line(painter, rect, &self.part_line(ci, p), &[Stroke::new(7.0, C_ACCENT.gamma_multiply(0.45))]);
        }
        let basis = self.cam.basis();
        for p in parts.iter().filter(|p| p.to < 1.0) {
            let Some(q) = self.path(&self.cs.curves[ci]).and_then(|c| c.point(&self.surf, (p.span, p.to))).map(|q| self.surf.pt(&q)) else { continue };
            if let Some((s, _)) = self.cam.project(&basis, rect, q).filter(|_| self.visible(&basis, q)) {
                painter.circle(s, 3.0, Color32::from_rgb(0x2b, 0x2b, 0x2b), Stroke::new(1.5, Color32::WHITE));
            }
        }
    }

    /// Lines whose cut on the model is not up to date while they are dragged.
    pub(super) fn stale_curves(&self) -> Vec<usize> {
        match &self.edit {
            Some(e) if e.stale => (0..self.cs.curves.len()).filter(|&i| e.before.cs.curves.get(i) != self.cs.curves.get(i)).collect(),
            _ => Vec::new(),
        }
    }

    /// Lines being drawn, the picked line with its points, snapping and loose ends.
    pub(super) fn draw_curve_overlay(&self, painter: &egui::Painter, rect: Rect, pointer: Option<Pos2>, mods: egui::Modifiers) {
        let basis = self.cam.basis();
        let shadow = |w: f32| Stroke::new(w, Color32::from_rgba_unmultiplied(0, 0, 0, 130));
        for ci in self.stale_curves() {
            if let Some(p) = self.path(&self.cs.curves[ci]) {
                self.paint_path(painter, rect, &p.path, &[shadow(4.0), Stroke::new(2.4, line_color(&self.cs.curves[ci]))]);
                self.paint_tags(painter, rect, ci, &p, 2.4);
            }
        }
        // ends that cut nothing off
        if !matches!(self.tool, Tool::Grain | Tool::Point) {
            for &(ci, k) in &self.loose {
                let Some(pt) = self.cs.curves.get(ci).filter(|c| self.span_shown(c, k.saturating_sub(1))).and_then(|c| c.pts.get(k)) else { continue };
                let q = self.surf.pt(pt);
                if let Some((s, _)) = self.cam.project(&basis, rect, q).filter(|_| self.visible(&basis, q)) {
                    let c = &self.cs.curves[ci];
                    let col = if c.parts.is_empty() { line_color(c) } else { tag_color(c.tag_of(k.saturating_sub(1))) };
                    painter.circle(s, 5.5, Color32::from_rgb(0x2b, 0x2b, 0x2b), Stroke::new(2.0, col));
                }
            }
        }
        let busy = self.edit.as_ref().is_some_and(|e| e.moved);
        if self.handles_live() {
            let hover = if busy { None } else { pointer.and_then(|p| self.point_at(rect, p)) };
            if let Some(ci) = self.hover_curve.filter(|&c| Some(c) != self.sel_curve && c < self.cs.curves.len() && !busy) {
                if let Some(p) = self.path(&self.cs.curves[ci]) {
                    self.paint_path(painter, rect, &p.path, &[Stroke::new(3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 150))]);
                }
                for (_, s) in self.points(rect, ci) {
                    painter.circle(s, 3.5, C_ACCENT, Stroke::new(1.0, Color32::BLACK));
                }
            }
            if let Some(ci) = self.sel_curve.filter(|&c| c < self.cs.curves.len()) {
                let c = &self.cs.curves[ci];
                if let Some(p) = self.path(c) {
                    if c.parts.is_empty() {
                        self.paint_path(painter, rect, &p.path, &[shadow(5.0), Stroke::new(3.0, Color32::WHITE)]);
                    } else {
                        // the colours of its parts show through
                        self.paint_path(painter, rect, &p.path, &[shadow(6.5), Stroke::new(4.6, Color32::WHITE)]);
                        self.paint_tags(painter, rect, ci, &p, 2.0);
                    }
                }
                if !busy && self.tool == Tool::Select && self.sel_point.is_none() {
                    self.paint_parts(painter, rect, ci, pointer.filter(|_| hover.is_none() && self.hover_curve == Some(ci)));
                }
                let tip_hover = pointer.and_then(|p| self.tip_at(rect, p));
                for (side, tip, anchor) in self.tips(rect) {
                    let col = Color32::from_rgb(0x8a, 0xd0, 0xff);
                    painter.line_segment([anchor, tip], Stroke::new(1.2, col));
                    let r = Rect::from_center_size(tip, Vec2::splat(if tip_hover == Some(side) { 9.0 } else { 7.0 }));
                    painter.rect_filled(r, 0, col);
                    painter.rect_stroke(r, 0, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Outside);
                }
                for (k, s) in self.points(rect, ci) {
                    let on = self.sel_point == Some(k);
                    if hover == Some((ci, k)) || on {
                        painter.circle_stroke(s, 9.0, Stroke::new(1.5, Color32::WHITE));
                    }
                    let fill = if on { C_ACCENT } else { Color32::WHITE };
                    // corners are little diamonds, smooth points are round
                    if c.handle(k).mode == HMode::Free {
                        let d = 6.5;
                        let v = vec![s + Vec2::new(0.0, -d), s + Vec2::new(d, 0.0), s + Vec2::new(0.0, d), s + Vec2::new(-d, 0.0)];
                        painter.add(Shape::convex_polygon(v, fill, Stroke::new(1.0, Color32::BLACK)));
                    } else {
                        painter.circle(s, 5.0, fill, Stroke::new(1.0, Color32::BLACK));
                    }
                }
            }
        }
        let bending = busy && mods.shift && matches!(self.drag3, Drag3::EditHandle { .. });
        if bending {
            self.paint_center_line(painter, rect, C_CENTER.gamma_multiply(0.75));
        }
        if let Some(t) = self.magnet.filter(|_| busy) {
            if !bending {
                self.paint_center(painter, rect, pointer.unwrap_or(Pos2::ZERO));
            }
            self.paint_magnet(painter, rect, &t);
        }
        if self.tool == Tool::Grain && matches!(self.drag3, Drag3::None | Drag3::Grain { .. }) && !mods.command {
            if let Some(p) = pointer {
                self.paint_center(painter, rect, p);
            }
        }
        if !self.is_draw_tool() || self.edit.is_some() {
            return;
        }
        let col = if self.stretch_shown() { C_RELIEF } else { C_SEAM };
        if let (Drag3::Around { from }, Some(p)) = (&self.drag3, pointer) {
            let to = Self::around_to(*from, p, mods.shift);
            if let Some((path, _)) = self.around(rect, *from, to) {
                self.paint_path(painter, rect, &path, &[shadow(4.5), Stroke::new(2.6, col)]);
            }
            painter.add(Shape::dashed_line(&[*from, to], Stroke::new(1.2, Color32::from_gray(230)), 6.0, 4.0));
            return;
        }
        let snap = !mods.command;
        if let Some(p) = pointer.filter(|_| snap && matches!(self.drag3, Drag3::None | Drag3::Stroke)) {
            self.paint_center(painter, rect, p);
        }
        if let Some(d) = self.drawing.as_ref().filter(|d| !d.stroke.is_empty()) {
            if self.stroke_straight(mods.shift) {
                let t = pointer.and_then(|p| self.target(rect, p, None, snap).or_else(|| self.target(rect, self.leaves_at(rect, p), None, snap)));
                if let Some(c) = t.and_then(|t| self.straight_to(t.pt)) {
                    if let Some(p) = self.path(&c) {
                        self.paint_path(painter, rect, &p.path, &[shadow(4.5), Stroke::new(2.6, col)]);
                    }
                    if let Some(p) = Some(&c).filter(|_| self.sym_on).and_then(|c| self.twin_of(c)).flatten().and_then(|c| self.path(&c)) {
                        self.paint_path(painter, rect, &p.path, &[Stroke::new(2.0, col.gamma_multiply(0.55))]);
                    }
                }
                if let Some(t) = t {
                    self.paint_magnet(painter, rect, &t);
                }
                return;
            }
            let line: Vec<Pos2> = d.stroke.iter().filter_map(|p| self.cam.project(&basis, rect, self.surf.pt(p)).map(|s| s.0)).collect();
            painter.add(Shape::line(line.clone(), shadow(4.5)));
            painter.add(Shape::line(line, Stroke::new(2.6, col)));
            if let Some(t) = pointer.and_then(|p| self.target(rect, p, None, snap)) {
                self.paint_magnet(painter, rect, &t);
            }
            return;
        }
        let navigating = !matches!(self.drag3, Drag3::None);
        let t = if navigating || self.draw_mode == DrawMode::Around { None } else { pointer.and_then(|p| self.target(rect, p, None, snap)) };
        if let Some(d) = &self.drawing {
            // the line so far, and on to the mouse
            let mut c = d.c.clone();
            let mut closing = false;
            if let Some(t) = &t {
                if t.m == Magnet::Close {
                    c.closed = true;
                    closing = true;
                } else {
                    c.pts.push(t.pt);
                    c.handles.push(if mods.shift != (self.draw_mode == DrawMode::Straight) { CORNER } else { Handle::default() });
                }
            }
            if let Some(p) = self.path(&c).filter(|_| c.pts.len() >= 2) {
                self.paint_path(painter, rect, &p.path, &[shadow(4.5), Stroke::new(2.6, col)]);
                if self.sym_on {
                    if let Some(Some(tw)) = self.twin_of(&c) {
                        if let Some(p) = self.path(&tw) {
                            self.paint_path(painter, rect, &p.path, &[Stroke::new(2.0, col.gamma_multiply(0.55))]);
                        }
                    }
                }
            }
            for (i, pt) in d.c.pts.iter().enumerate() {
                let q = self.surf.pt(pt);
                if let Some((s, _)) = self.cam.project(&basis, rect, q).filter(|_| self.visible(&basis, q)) {
                    painter.circle(s, if i == 0 { 5.5 } else { 4.0 }, if closing && i == 0 { Color32::WHITE } else { col }, Stroke::new(1.0, Color32::BLACK));
                }
            }
        }
        if let Some(t) = &t {
            self.paint_magnet(painter, rect, t);
        }
    }

    /// Ring and word where the pen snaps.
    fn paint_magnet(&self, painter: &egui::Painter, rect: Rect, t: &Target) {
        let Some((s, _)) = self.cam.project(&self.cam.basis(), rect, t.q) else { return };
        let word = match t.m {
            Magnet::None => {
                painter.circle(s, 3.0, Color32::WHITE, Stroke::new(1.0, Color32::BLACK));
                return;
            }
            Magnet::Close => "close",
            Magnet::End if self.drawing.is_some() || self.edit.is_some() => "join",
            Magnet::End => "continue this line",
            Magnet::Point => "point",
            Magnet::Seam => "join",
            Magnet::Border => "border",
            Magnet::Middle => "center",
            Magnet::Along => "straight along",
            Magnet::Square => "square",
        };
        painter.circle_stroke(s, 9.0, Stroke::new(4.0, Color32::from_black_alpha(150)));
        painter.circle_stroke(s, 9.0, Stroke::new(2.0, Color32::WHITE));
        let at = s + Vec2::new(12.0, -10.0);
        painter.text(at + Vec2::splat(1.0), Align2::LEFT_BOTTOM, word, FontId::proportional(12.0), Color32::BLACK);
        painter.text(at, Align2::LEFT_BOTTOM, word, FontId::proportional(12.0), Color32::WHITE);
    }

    /// Bottom left of the 3D view: what can be done with the line being drawn or picked.
    pub(super) fn curve_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        self.panel_rect = Rect::NOTHING;
        if self.sel_curve != Some(self.sel_parts.0) || self.sel_point.is_some() {
            self.sel_parts.1.clear();
        }
        enum Do {
            Finish(bool),
            Back,
            Cancel,
            Corner(bool),
            DelPoint,
            Close,
            Role,
            Tag(Tag),
            PartTag(Tag),
            Whole,
            Delete,
            Keep(usize),
        }
        let mut act = None;
        let drawing = self.drawing.as_ref().filter(|d| d.stroke.is_empty()).map(|d| d.c.pts.len());
        let picked = self.sel_curve.filter(|&c| c < self.cs.curves.len() && self.handles_live() && !self.edit.as_ref().is_some_and(|e| e.moved));
        let opening = self.sel_opening.filter(|&o| o < self.cs.openings.len() && self.tool == Tool::Select);
        if drawing.is_none() && picked.is_none() && opening.is_none() {
            return;
        }
        let area = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.bottom() - 42.0), Vec2::new(rect.width() - 20.0, 32.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let f = egui::Frame::new().fill(Color32::from_rgba_unmultiplied(30, 30, 30, 230)).corner_radius(4).inner_margin(egui::Margin::symmetric(8, 4)).show(&mut child, |ui| {
            ui.horizontal(|ui| {
                let hint = |ui: &mut egui::Ui, t: &str| {
                    ui.label(egui::RichText::new(t).small().color(Color32::from_gray(170)));
                };
                if let Some(n) = drawing {
                    if ui.add_enabled(n >= 2, egui::Button::new("✔ Finish").fill(C_BLUE)).on_hover_text("Enter or double click").clicked() {
                        act = Some(Do::Finish(false));
                    }
                    if ui.add_enabled(n >= 3, egui::Button::new("Close loop")).on_hover_text("Join the end to the start (or click the first point)").clicked() {
                        act = Some(Do::Finish(true));
                    }
                    if ui.button("Undo point").on_hover_text("Backspace").clicked() {
                        act = Some(Do::Back);
                    }
                    if ui.button("Cancel").on_hover_text("Esc").clicked() {
                        act = Some(Do::Cancel);
                    }
                    hint(ui, "Shift click: corner · Ctrl: no snapping");
                } else if let Some(ci) = picked.filter(|_| !self.picked_parts().is_empty()) {
                    let c = &self.cs.curves[ci];
                    let on: Vec<Tag> = self.picked_parts().iter().filter_map(|&q| self.part_near(ci, q)).map(|p| c.tag_of(p.span)).collect();
                    ui.label(egui::RichText::new(if on.len() == 1 { "Part of the line".into() } else { format!("{} parts of the line", on.len()) }).strong());
                    if c.role == CurveRole::Seam {
                        for (tag, label, col, tip) in [
                            (Tag::Marking, "Marking", C_MARK, "Tag only this part as a marking. Click again to take the tag off"),
                            (Tag::Relief, "Relief", C_RELIEF, "Tag only this part as a relief seam, with the relief seam allowance. Click again to take the tag off"),
                        ] {
                            let on = !on.is_empty() && on.iter().all(|t| *t == tag);
                            if ui.selectable_label(on, egui::RichText::new(format!("● {label}")).color(if on { Color32::WHITE } else { col })).on_hover_text(tip).clicked() {
                                act = Some(Do::PartTag(if on { Tag::Plain } else { tag }));
                            }
                        }
                    }
                    if ui.button("Delete part").on_hover_text("Delete").clicked() {
                        act = Some(Do::Delete);
                    }
                    if ui.button("Whole line").on_hover_text("Go back to the whole line").clicked() {
                        act = Some(Do::Whole);
                    }
                    hint(ui, "Shift click: more parts");
                } else if let Some(ci) = picked {
                    let c = &self.cs.curves[ci];
                    let k = self.sel_point.filter(|&k| k < c.pts.len());
                    let of: Vec<Handle> = (0..c.pts.len()).filter(|&i| k.is_none_or(|k| k == i)).map(|i| c.handle(i)).collect();
                    let (sharp, soft) = (of.iter().all(|h| *h == CORNER), of.iter().all(|h| h.mode == HMode::Soft));
                    ui.label(egui::RichText::new(if k.is_some() { "Point" } else { line_name(c) }).strong());
                    if ui.selectable_label(soft, "◠ Smooth").on_hover_text("The line flows through").clicked() {
                        act = Some(Do::Corner(false));
                    }
                    if ui.selectable_label(sharp, if k.is_some() { "∧ Corner" } else { "∧ Straight" }).on_hover_text("The line turns sharply; straight between two corners").clicked() {
                        act = Some(Do::Corner(true));
                    }
                    if k.is_some() {
                        if ui.button("Remove point").on_hover_text("Delete").clicked() {
                            act = Some(Do::DelPoint);
                        }
                    } else {
                        if !c.closed && c.pts.len() >= 3 && ui.button("Close loop").on_hover_text("Join its two ends").clicked() {
                            act = Some(Do::Close);
                        }
                        for (tag, label, col, tip) in [
                            (Tag::Marking, "Marking", C_MARK, "Tag this seam as a marking (eyes, patches, colour changes). It still cuts; the Seams button above hides the rest so you see only the markings. Click again to take the tag off"),
                            (Tag::Relief, "Relief", C_RELIEF, "Tag this seam as a relief seam: a cut that only lets the piece lie flat. It has its own seam allowance (Fabric tab). Click again to take the tag off"),
                        ] {
                            let on = c.role == CurveRole::Seam && c.parts.is_empty() && c.tag == tag;
                            if ui.selectable_label(on, egui::RichText::new(format!("● {label}")).color(if on { Color32::WHITE } else { col })).on_hover_text(tip).clicked() {
                                act = Some(Do::Tag(if on { Tag::Plain } else { tag }));
                            }
                        }
                        let to = if c.role == CurveRole::Seam { "Don't cut here" } else { "Cut here" };
                        if ui.button(to).on_hover_text("Every line cuts the fabric unless you turn that off here: then it only shows on the pattern, as a guide for darts, eyes or badges").clicked() {
                            act = Some(Do::Role);
                        }
                    }
                    if ui.button("Delete line").clicked() {
                        act = Some(Do::Delete);
                    }
                    if k.is_some() {
                        hint(ui, "blue handles bend it · Shift: snap");
                    }
                } else if let Some(o) = opening {
                    ui.label(egui::RichText::new("Automatic opening").strong());
                    if ui.button("Edit as seam").on_hover_text("Make it a seam you can move").clicked() {
                        act = Some(Do::Keep(o));
                    }
                    hint(ui, "added because Add opening seams is on (Unwrap menu); it goes away when your seams open the piece");
                }
            });
        });
        self.panel_rect = f.response.rect;
        let ci = picked.unwrap_or(0);
        let at = self.picked_parts().to_vec();
        match act {
            Some(Do::PartTag(t)) => self.tag_parts(ci, &at, t),
            Some(Do::Whole) => self.sel_parts.1.clear(),
            Some(Do::Delete) if !at.is_empty() => self.delete_parts(ci, &at),
            Some(Do::Finish(c)) => self.finish_drawing(c),
            Some(Do::Back) => self.pen_back(),
            Some(Do::Cancel) => self.drawing = None,
            Some(Do::Corner(x)) => self.set_corner(ci, self.sel_point, x),
            Some(Do::DelPoint) => self.delete_point(ci, self.sel_point.unwrap_or(0)),
            Some(Do::Close) => self.close_line(ci),
            Some(Do::Role) => self.swap_role(ci),
            Some(Do::Tag(t)) => self.set_tag(ci, t),
            Some(Do::Delete) => self.delete_curve(ci),
            Some(Do::Keep(o)) => {
                self.sel_opening = None;
                self.keep_opening(o);
            }
            None => {}
        }
    }

    /// Right click on a line.
    pub(super) fn curve_menu(&mut self, ui: &mut egui::Ui, ci: usize, k: Option<usize>, at: (usize, f64), cross: Option<OnCurve>) -> bool {
        let Some(c) = self.cs.curves.get(ci) else { return true };
        let (role, tag, closed, n) = (c.role, Some(c.tag).filter(|_| c.parts.is_empty()), c.closed, c.pts.len());
        let corner = k.map(|k| c.handle(k) == CORNER);
        ui.label(egui::RichText::new(line_name(c)).strong());
        ui.separator();
        let item = |ui: &mut egui::Ui, t: &str| ui.add(egui::Button::new(t).frame(false)).clicked();
        if let (Some(k), Some(corner)) = (k, corner) {
            if item(ui, if corner { "Make this point smooth" } else { "Make this point a corner" }) {
                self.set_corner(ci, Some(k), !corner);
                return true;
            }
            if item(ui, "Remove this point") {
                self.delete_point(ci, k);
                return true;
            }
            ui.separator();
        } else if item(ui, "Add a point here") {
            self.insert_at(ci, at.0, at.1);
            return true;
        }
        // two lines out of one: at a point, where another line crosses, or right here
        if closed || k.is_none_or(|k| k > 0 && k + 1 < n) {
            let t = if k.is_some() { "Split the line at this point" } else if cross.is_some() { "Split the line at the crossing" } else { "Split the line here" };
            if item(ui, t) {
                let place = cross.or_else(|| self.path(&self.cs.curves[ci]).map(|p| p.place(&self.surf.path_pos(&p.path), at.0, at.1)));
                self.split_line(ci, k, place.unwrap_or_default());
                return true;
            }
        }
        // the stretch under the mouse, when the line has more than one
        let part = self.leg_pt(ci, at.0, at.1).map(|q| self.surf.pt(&q)).and_then(|q| self.part_near(ci, q));
        if let Some(p) = part.filter(|_| k.is_none() && role == CurveRole::Seam && self.parts(ci).len() > 1) {
            let mut mids = self.picked_parts().to_vec();
            if !mids.iter().any(|&q| self.part_near(ci, q) == Some(p)) {
                mids = self.part_mid(ci, p).into_iter().collect();
            }
            let many = mids.len() > 1;
            let now = self.cs.curves[ci].tag_of(p.span);
            ui.separator();
            ui.label(egui::RichText::new(if many { "The picked parts" } else { "Only this part" }).small().weak());
            for (t, on, off) in [(Tag::Marking, "Tag as marking", "Take the marking tag off"), (Tag::Relief, "Tag as relief seam", "Take the relief tag off")] {
                if ui.push_id("part", |ui| item(ui, if now == t { off } else { on })).inner {
                    self.sel_curve = Some(ci);
                    self.sel_point = None;
                    self.sel_parts = (ci, mids.clone());
                    self.tag_parts(ci, &mids, if now == t { Tag::Plain } else { t });
                    return true;
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("The whole line").small().weak());
        }
        if item(ui, "Smooth the whole line") {
            self.set_corner(ci, None, false);
            return true;
        }
        if item(ui, "Straighten between points") {
            self.set_corner(ci, None, true);
            return true;
        }
        if self.can_join(ci) && item(ui, "Join with the line it meets") {
            self.join_lines(ci);
            return true;
        }
        if !closed && n >= 3 && item(ui, "Close into a loop") {
            self.close_line(ci);
            return true;
        }
        for (t, on, off) in [(Tag::Marking, "Tag as marking", "Take the marking tag off"), (Tag::Relief, "Tag as relief seam", "Take the relief tag off")] {
            let has = role == CurveRole::Seam && tag == Some(t);
            if item(ui, if has { off } else { on }) {
                self.set_tag(ci, if has { Tag::Plain } else { t });
                return true;
            }
        }
        if item(ui, if role == CurveRole::Seam { "Don't cut here (guide line only)" } else { "Cut here (seam)" }) {
            self.swap_role(ci);
            return true;
        }
        ui.separator();
        if item(ui, "Delete line    Del") {
            self.delete_curve(ci);
            return true;
        }
        false
    }

    /// Open the right menu for what is under the mouse.
    pub(super) fn menu_at(&mut self, rect: Rect, p: Pos2) {
        if let Some((_, ci, leg, f)) = self.line_at_mine(rect, p) {
            self.sel_curve = Some(ci);
            let k = self.points(rect, ci).into_iter().find(|h| h.1.distance(p) < 10.0).map(|h| h.0);
            self.sel_point = k;
            let cross = if k.is_none() { self.crossing_near(ci, rect, (leg, f)) } else { None };
            self.popup = Some((PopupKind::Curve { ci, k, leg, f, cross }, p));
        } else {
            self.popup = Some((PopupKind::Model, p));
        }
    }

    /// Letter and length of the seam under the mouse.
    pub(super) fn seam_tip(&self, rect: Rect, p: Pos2) -> Option<String> {
        if let Some((_, ci, leg, f)) = self.line_at(rect, p, 8.0, &|_| true) {
            let c = &self.cs.curves[ci];
            let cp = self.path(c)?;
            if c.role == CurveRole::Marking {
                return Some(format!("guide line · {}", self.fmt_len(drawn::path_len(&self.surf, &cp.path))));
            }
            let q = self.surf.pt(&self.surf.leg_point(&cp.path, leg, f));
            let near = |e: usize| {
                let [a, b] = self.mesh.edges[e];
                mesh::len(mesh::sub(mesh::scale(mesh::add(self.mesh.pos[a], self.mesh.pos[b]), 0.5), q))
            };
            let e = self.cs.curve_edges.get(ci)?.iter().copied().filter(|&e| e < self.mesh.edges.len()).min_by(|&a, &b| near(a).total_cmp(&near(b)))?;
            let sp = cp.at.partition_point(|&a| a <= leg).saturating_sub(1);
            let kind = match c.tag_of(sp) {
                Tag::Plain => "seam",
                Tag::Marking => "marking",
                Tag::Relief => "relief seam",
            };
            return self.chains.iter().find(|c| c.edges.contains(&e)).map(|c| format!("{kind} {} · {}", c.label, self.fmt_len(c.length)));
        }
        let o = self.opening_at(rect, p)?;
        let e = *self.cs.openings[o].edges.first()?;
        let l = self.chains.iter().find(|c| c.edges.contains(&e)).map(|c| format!("{} · {}", c.label, self.fmt_len(c.length))).unwrap_or_default();
        Some(format!("automatic opening {l}"))
    }

    /// Pieces tab: the drawn lines, in a list that opens under the pieces.
    pub(super) fn curves_ui(&mut self, ui: &mut egui::Ui) {
        if self.cs.curves.is_empty() {
            return;
        }
        let n = (0..self.cs.curves.len()).filter(|&i| self.group_of(i)[0] == i).count();
        ui.add_space(6.0);
        let title = egui::RichText::new(format!("Seams ({n})")).strong();
        egui::CollapsingHeader::new(title).id_salt("seam_list").default_open(false).show(ui, |ui| self.curve_list(ui));
    }

    fn curve_list(&mut self, ui: &mut egui::Ui) {
        let (mut del, mut pick) = (None, None);
        let mut recolor: Option<(usize, Option<[u8; 3]>)> = None;
        for (ci, c) in self.cs.curves.iter().enumerate() {
            // with the mirror on a line and its twin are one row
            let group = self.group_of(ci);
            if group[0] != ci {
                continue;
            }
            let twins = group.len();
            let loose = self.loose.iter().any(|l| self.same_group(l.0, ci));
            ui.horizontal(|ui| {
                let icon = if c.role == CurveRole::Seam { "✂" } else { "✏" };
                ui.label(egui::RichText::new(icon).color(line_color(c)));
                let text = format!(
                    "{} {}{}{}{}{}",
                    line_name(c),
                    c.group + 1,
                    match (c.has_tag(Tag::Marking), c.has_tag(Tag::Relief)) {
                        _ if c.parts.is_empty() => "",
                        (true, true) => " · parts marking, relief",
                        (true, false) => " · part marking",
                        _ => " · part relief",
                    },
                    if c.closed { " · loop" } else { "" },
                    if twins > 1 { " · mirrored" } else { "" },
                    if loose { " · loose end" } else { "" }
                );
                if ui.selectable_label(self.sel_curve.is_some_and(|s| self.same_group(s, ci)), text).clicked() {
                    pick = Some(ci);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("🗑").on_hover_text("Delete this line").clicked() {
                        del = Some(ci);
                    }
                    if c.role == CurveRole::Marking {
                        let mut on = c.color.is_some();
                        let mut rgb = c.color.unwrap_or([230, 120, 60]);
                        if on && ui.color_edit_button_srgb(&mut rgb).changed() {
                            recolor = Some((ci, Some(rgb)));
                        }
                        if ui.checkbox(&mut on, "").on_hover_text("Colour the part of the piece this line closes off (closed line, or ends on seams)").changed() {
                            recolor = Some((ci, if on { Some(rgb) } else { None }));
                        }
                    }
                });
            });
        }
        if let Some(ci) = pick {
            self.sel_curve = Some(ci);
            self.sel_point = None;
        }
        if let Some(ci) = del {
            self.delete_curve(ci);
        } else if let Some((ci, col)) = recolor {
            self.push_undo();
            for j in self.group_of(ci) {
                self.cs.curves[j].color = col;
            }
            self.refresh_regions();
        }
        ui.label(egui::RichText::new("Every line cuts the fabric. Right click one on the model to keep it as a guide line only. Select tool (V): drag a line or its points to reshape it · double click adds a point · Delete removes the picked point or line").small().weak());
    }
}

/// Marking lines on the flat pieces: (piece, a, b) in pattern coordinates.
pub(super) fn marking_segments(m: &Mesh, islands: &[Island], tri_island: &[(usize, usize)], mark: &[bool]) -> Vec<(usize, V2, V2)> {
    let mut out = Vec::new();
    for e in 0..m.edges.len().min(mark.len()) {
        if !mark[e] {
            continue;
        }
        let [a, b] = m.edges[e];
        let Some(&t) = m.edge_tris[e].first() else { continue };
        let Some(&(ii, lt)) = tri_island.get(t) else { continue };
        let Some(isl) = islands.get(ii) else { continue };
        let Some(c) = isl.corner.get(lt) else { continue };
        let tv = m.tris[t];
        let ia = tv.iter().position(|&v| v == a);
        let ib = tv.iter().position(|&v| v == b);
        if let (Some(ia), Some(ib)) = (ia, ib) {
            out.push((ii, isl.world_uv(c[ia]), isl.world_uv(c[ib])));
        }
    }
    out
}

impl App {
    /// Marking lines moved onto the paper copies.
    pub(super) fn copy_markings(&self, copies: &[(usize, Island)]) -> Vec<(usize, V2, V2)> {
        let mut out = Vec::new();
        for &(ii, a, b) in &self.markings {
            let Some((_, c)) = copies.iter().find(|(i, _)| *i == ii) else { continue };
            let isl = &self.islands[ii];
            let (s, co) = (c.angle - isl.angle).sin_cos();
            let tr = |p: V2| {
                let d = [p[0] - isl.offset[0], p[1] - isl.offset[1]];
                [co * d[0] - s * d[1] + c.offset[0], s * d[0] + co * d[1] + c.offset[1]]
            };
            out.push((ii, tr(a), tr(b)));
        }
        out
    }
}

impl App {
    /// --demo-curves: a coloured closed marking on the front, a closed seam (a cut-out) on the
    /// back and an open marking, to check drawing without a mouse.
    pub(super) fn demo_curves(&mut self) {
        if self.mesh.tris.is_empty() {
            return;
        }
        let (lo, hi) = self.mesh.bounds();
        let c = mesh::scale(mesh::add(lo, hi), 0.5);
        let size = mesh::sub(hi, lo);
        let s = self.surf.clone();
        let ring = |ctr: V3, r: f64, n: usize, role: CurveRole| {
            let mut out = Curve::new(role, 0);
            out.closed = true;
            out.pts = (0..n)
                .map(|i| {
                    let a = i as f64 / n as f64 * std::f64::consts::TAU;
                    s.closest([ctr[0] + r * a.cos(), ctr[1], ctr[2] + r * a.sin()])
                })
                .collect();
            out
        };
        let r = size[0].min(size[2]);
        let mut mark = ring([c[0], lo[1] - 1.0, c[2]], r * 0.18, 6, CurveRole::Marking);
        mark.color = Some([230, 120, 60]);
        self.add_curve(mark);
        self.add_curve(ring([c[0] + size[0] * 0.1, hi[1] + 1.0, c[2] - size[2] * 0.1], r * 0.15, 5, CurveRole::Seam));
        let mut line = Curve::new(CurveRole::Marking, 0);
        line.pts = [-0.35, 0.0, 0.35].iter().map(|&k| s.closest([c[0] + size[0] * k, lo[1] - 1.0, c[2] + size[2] * (0.3 + 0.5 * k * k)])).collect();
        self.add_curve(line);
    }
}

impl App {
    /// --demo-grain: give piece 0 a slanted grain on the model and report every piece's
    /// direction before and after (and after a re-unwrap), to check only that piece turns.
    pub(super) fn demo_grain(&mut self) {
        if self.islands.len() < 2 {
            eprintln!("demo-grain: needs a model with at least two pieces");
            return;
        }
        let angles = |a: &App| a.islands.iter().map(|i| format!("{:.1}", i.angle.to_degrees().rem_euclid(360.0))).collect::<Vec<_>>().join(" ");
        eprintln!("before:     {}", angles(self));
        let g = mesh::norm([1.0, 0.0, 1.0]);
        let d = self.set_piece_grain(0, g, None);
        eprintln!("set piece 0 -> {:?}", d);
        eprintln!("after:      {}", angles(self));
        self.unwrap_all(false);
        eprintln!("re-unwrap:  {}", angles(self));
    }
}
