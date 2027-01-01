//! Parametric garments fitted to the avatar, made of panels joined by named seams.

use crate::body::{Body, Ring};
use crate::field::{grad, hull, hull_len, split_quad};
use crate::geom::*;
use crate::palette::Pick;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const CLEAR: f32 = 0.4; // cloth clearance over the skin, cm

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TopStyle {
    None,
    TShirt,
    LongSleeve,
    Tank,
    Dress,
    /// skin-tight bodysuit (also the undersuit a fursuit's padding is sewn to)
    Spandex,
    /// padded full fursuit body
    Fursuit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BottomStyle {
    None,
    Trousers,
    Shorts,
    Skirt,
}

impl TopStyle {
    pub const ALL: [TopStyle; 7] = [TopStyle::None, TopStyle::Fursuit, TopStyle::Spandex, TopStyle::TShirt, TopStyle::LongSleeve, TopStyle::Tank, TopStyle::Dress];
    /// Full-body suits cover the legs too, so they replace the bottom.
    pub fn is_suit(self) -> bool {
        matches!(self, TopStyle::Spandex | TopStyle::Fursuit)
    }
    pub fn label(self) -> &'static str {
        match self {
            TopStyle::None => "None",
            TopStyle::TShirt => "T-shirt",
            TopStyle::LongSleeve => "Long-sleeve top",
            TopStyle::Tank => "Tank top",
            TopStyle::Dress => "Dress",
            TopStyle::Spandex => "Spandex bodysuit",
            TopStyle::Fursuit => "Fursuit",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            TopStyle::None => "none",
            TopStyle::TShirt => "tshirt",
            TopStyle::LongSleeve => "longsleeve",
            TopStyle::Tank => "tank",
            TopStyle::Dress => "dress",
            TopStyle::Spandex => "spandex",
            TopStyle::Fursuit => "fursuit",
        }
    }
}

impl BottomStyle {
    pub const ALL: [BottomStyle; 4] = [BottomStyle::None, BottomStyle::Trousers, BottomStyle::Shorts, BottomStyle::Skirt];
    pub fn label(self) -> &'static str {
        match self {
            BottomStyle::None => "None",
            BottomStyle::Trousers => "Trousers",
            BottomStyle::Shorts => "Shorts",
            BottomStyle::Skirt => "Skirt",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            BottomStyle::None => "none",
            BottomStyle::Trousers => "trousers",
            BottomStyle::Shorts => "shorts",
            BottomStyle::Skirt => "skirt",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TopParams {
    pub style: TopStyle,
    pub ease_bust: f32,
    pub ease_waist: f32,
    pub ease_hip: f32,
    /// Hem position below the natural waist (cm, negative = cropped).
    pub length: f32,
    /// Sleeve length from the shoulder tip (cm, 0 = sleeveless).
    pub sleeve_length: f32,
    pub sleeve_ease: f32,
    pub cuff_ease: f32,
    pub neck_depth_front: f32,
    pub neck_depth_back: f32,
    /// 0 = close to the neck, 1 = wide (boat) neckline.
    pub neck_width: f32,
    /// 1 = full shoulder, smaller = narrower straps.
    pub shoulder_len: f32,
    pub armhole_drop: f32,
    /// 0 = straight from bust to hip, 1 = follows the waist.
    pub waist_shaping: f32,
    pub flare: f32,
    pub color: [f32; 3],
}

impl Default for TopParams {
    fn default() -> Self {
        Self::preset(TopStyle::TShirt)
    }
}

impl TopParams {
    pub fn preset(style: TopStyle) -> Self {
        let base = TopParams {
            style,
            ease_bust: 8.0,
            ease_waist: 8.0,
            ease_hip: 6.0,
            length: 20.0,
            sleeve_length: 20.0,
            sleeve_ease: 6.0,
            cuff_ease: 7.0,
            neck_depth_front: 7.0,
            neck_depth_back: 2.0,
            neck_width: 0.15,
            shoulder_len: 1.0,
            armhole_drop: 2.0,
            waist_shaping: 0.2,
            flare: 0.0,
            color: [0.33, 0.50, 0.68],
        };
        match style {
            TopStyle::LongSleeve => TopParams { sleeve_length: 58.0, cuff_ease: 3.5, sleeve_ease: 5.0, color: [0.55, 0.33, 0.36], ..base },
            TopStyle::Tank => TopParams {
                sleeve_length: 0.0,
                neck_depth_front: 13.0,
                neck_depth_back: 7.0,
                neck_width: 0.35,
                shoulder_len: 0.35,
                armhole_drop: 4.0,
                ease_bust: 4.0,
                ease_waist: 4.0,
                waist_shaping: 0.5,
                color: [0.86, 0.86, 0.82],
                ..base
            },
            TopStyle::Dress => TopParams {
                sleeve_length: 12.0,
                length: 58.0,
                ease_bust: 6.0,
                ease_waist: 5.0,
                ease_hip: 8.0,
                waist_shaping: 0.85,
                flare: 0.45,
                neck_depth_front: 10.0,
                neck_width: 0.3,
                color: [0.42, 0.30, 0.55],
                ..base
            },
            _ => base,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BottomParams {
    pub style: BottomStyle,
    pub ease_waist: f32,
    pub ease_hip: f32,
    pub ease_thigh: f32,
    /// Waistline offset from the natural waist (negative = lower rise).
    pub rise: f32,
    /// Length from the waistline down (cm).
    pub length: f32,
    /// Hem opening girth for trousers and shorts (cm).
    pub hem_opening: f32,
    /// Skirt flare (0 = pencil, 1 = full A-line).
    pub flare: f32,
    pub color: [f32; 3],
}

impl Default for BottomParams {
    fn default() -> Self {
        Self::preset(BottomStyle::Trousers)
    }
}

impl BottomParams {
    pub fn preset(style: BottomStyle) -> Self {
        let base = BottomParams {
            style,
            ease_waist: 2.0,
            ease_hip: 5.0,
            ease_thigh: 7.0,
            rise: -3.0,
            length: 100.0,
            hem_opening: 40.0,
            flare: 0.0,
            color: [0.24, 0.27, 0.34],
        };
        match style {
            BottomStyle::Shorts => BottomParams { length: 40.0, hem_opening: 58.0, ease_thigh: 10.0, color: [0.62, 0.55, 0.40], ..base },
            BottomStyle::Skirt => BottomParams { length: 58.0, flare: 0.35, ease_hip: 5.0, rise: 0.0, color: [0.30, 0.42, 0.36], ..base },
            _ => base,
        }
    }
}

/// A cloth or fur the panels are cut from.
#[derive(Clone, Debug, PartialEq)]
pub struct Fabric {
    pub name: String,
    pub color: [f32; 3],
    /// Fur pile length in cm (0 = no fur).
    pub pile: f32,
    /// Thickness of a sheet of foam in cm (0 = cloth): cut without seam allowance.
    pub sheet: f32,
    /// Its number in the fur palette.
    pub fur: Option<u32>,
}

impl Fabric {
    /// Not from the palette: canvas, foam, or the cloth of everyday clothes.
    pub fn plain(name: &str, color: [f32; 3]) -> Fabric {
        Fabric { name: name.into(), color, pile: 0.0, sheet: 0.0, fur: None }
    }
    /// From the palette, which gives it its color later (see `Palette::dye`).
    pub fn of(name: &str, pick: Pick) -> Fabric {
        Fabric { fur: pick.0, ..Fabric::plain(name, [0.5; 3]) }
    }
}

/// One pattern piece: a patch of quads (triangles repeat their last corner).
#[derive(Clone, Debug)]
pub struct Panel {
    pub name: String,
    /// Grid size while the panel is still a plain grid (0 after cutting it up).
    pub rows: usize,
    pub cols: usize,
    pub p: Vec<V3>,
    pub faces: Vec<[u32; 4]>,
    /// Which way the pile lies at each point (may be empty).
    pub flow: Vec<V3>,
    pub fabric: usize,
}

impl Panel {
    /// A grid of points; `skip(row, col)` leaves faces out (holes and notches).
    pub fn grid(name: impl Into<String>, rows: usize, cols: usize, p: Vec<V3>, skip: impl Fn(usize, usize) -> bool) -> Panel {
        let mut faces = Vec::with_capacity((rows - 1) * (cols - 1));
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                if !skip(r, c) {
                    let a = (r * cols + c) as u32;
                    let d = a + cols as u32;
                    faces.push([a, a + 1, d + 1, d]);
                }
            }
        }
        Panel { name: name.into(), rows, cols, p, faces, flow: vec![], fabric: 0 }
    }
    /// Pile direction along the grid rows; `down` = towards row 0.
    pub fn flow_rows(&mut self, down: bool) {
        let (rows, cols) = (self.rows, self.cols);
        let k = if down { -1.0 } else { 1.0 };
        self.flow = (0..self.p.len())
            .map(|i| {
                let (r, c) = (i / cols, i % cols);
                ((self.p[(r + 1).min(rows - 1) * cols + c] - self.p[r.saturating_sub(1) * cols + c]) * k).norm()
            })
            .collect();
    }
    pub fn idx(&self, r: usize, c: usize) -> usize {
        r * self.cols + c
    }
    pub fn col(&self, c: usize, r0: usize, r1: usize) -> Vec<usize> {
        (r0..=r1).map(|r| self.idx(r, c)).collect()
    }
    /// Row r from column c0 to c1 (either direction, inclusive).
    pub fn row(&self, r: usize, c0: usize, c1: usize) -> Vec<usize> {
        if c0 <= c1 { (c0..=c1).map(|c| self.idx(r, c)).collect() } else { (c1..=c0).rev().map(|c| self.idx(r, c)).collect() }
    }
    /// Triangles without the collapsed ones.
    pub fn tris(&self) -> Vec<[usize; 3]> {
        self.faces
            .iter()
            .flat_map(|q| split_quad(&self.p, *q))
            .map(|t| t.map(|i| i as usize))
            .filter(|t| (self.p[t[1]] - self.p[t[0]]).cross(self.p[t[2]] - self.p[t[0]]).len() > 1e-6)
            .collect()
    }
    pub fn area(&self) -> f32 {
        self.tris().iter().map(|t| (self.p[t[1]] - self.p[t[0]]).cross(self.p[t[2]] - self.p[t[0]]).len() * 0.5).sum()
    }
    /// Quick guess of the piece's size when it lies flat: across the pile and along it (cm).
    /// Without a pile the length runs down the body. `flat::unfold` is exact.
    pub fn flat_size(&self) -> (f32, f32) {
        const SLICE: f32 = 4.0;
        let mean = self.flow.iter().fold(V3::default(), |a, &f| a + f);
        let dir = if mean.len() > 1e-3 { mean.norm() } else { v3(0.0, -1.0, 0.0) };
        let low = self.p.iter().map(|q| q.dot(dir)).fold(f32::MAX, f32::min);
        let mut slices: Vec<(f32, V3)> = Vec::new();
        for t in self.tris() {
            let q = t.map(|i| self.p[i]);
            let a = (q[1] - q[0]).cross(q[2] - q[0]).len() * 0.5;
            let mid = (q[0] + q[1] + q[2]) * (1.0 / 3.0);
            let i = ((mid.dot(dir) - low) / SLICE) as usize;
            if slices.len() <= i {
                slices.resize(i + 1, (0.0, V3::default()));
            }
            slices[i].0 += a;
            slices[i].1 += mid * a;
        }
        slices.retain(|s| s.0 > 1e-3);
        let mid: Vec<V3> = slices.iter().map(|s| s.1 * (1.0 / s.0)).collect();
        // the piece's middle line, which bends with the body
        let step = |i: usize| (mid[i + 1] - mid[i]).len();
        let along = SLICE + (0..mid.len().saturating_sub(1)).map(step).sum::<f32>();
        let across = (0..mid.len())
            .map(|i| {
                let near: Vec<f32> = [i.checked_sub(1), (i + 1 < mid.len()).then_some(i)].into_iter().flatten().map(step).collect();
                slices[i].0 / if near.is_empty() { SLICE } else { near.iter().sum::<f32>() / near.len() as f32 }
            })
            .fold(0.0, f32::max);
        (across, along)
    }
    pub fn reverse(&mut self) {
        for f in &mut self.faces {
            f.reverse();
        }
    }
    pub fn mirrored(&self, name: impl Into<String>) -> Panel {
        let mut q = self.clone();
        q.name = name.into();
        for v in q.p.iter_mut().chain(q.flow.iter_mut()) {
            *v = v.mirror_x();
        }
        q.reverse();
        q
    }
}

#[derive(Clone, Debug)]
pub struct EdgeRef {
    pub panel: usize,
    pub idx: Vec<usize>,
}

/// A seam joins edge `a` to edge `b` point by point (same count, same direction).
#[derive(Clone, Debug)]
pub struct Seam {
    pub name: String,
    pub a: EdgeRef,
    pub b: EdgeRef,
}

/// An open (unsewn) edge such as a hem or neckline.
#[derive(Clone, Debug)]
pub struct OpenEdge {
    pub name: String,
    pub parts: Vec<EdgeRef>,
}

/// A line on a piece where something is sewn on top of it, such as a pad or a claw, or where it is
/// cut open.
#[derive(Clone, Debug)]
pub struct Mark {
    pub name: String,
    pub panel: usize,
    /// the same point at both ends if it goes all the way around
    pub idx: Vec<usize>,
    /// faces of the piece that are covered
    pub under: Vec<u32>,
    /// an opening: nothing lies here, the cloth is cut along the line
    pub cut: bool,
}

#[derive(Clone, Debug)]
pub struct Garment {
    pub name: String,
    pub panels: Vec<Panel>,
    pub seams: Vec<Seam>,
    pub edges: Vec<OpenEdge>,
    pub fabrics: Vec<Fabric>,
    pub marks: Vec<Mark>,
}

/// Garment welded into one mesh: vertices shared across seams.
pub struct Welded {
    pub pos: Vec<V3>,
    /// Quads; a triangle repeats its last corner.
    pub faces: Vec<[u32; 4]>,
    /// Panel-local vertex -> welded vertex, per panel.
    pub map: Vec<Vec<u32>>,
}

impl Garment {
    /// Where the outside is cut open, as lines on its pieces.
    pub fn slits(&self) -> Vec<(usize, &[usize])> {
        let marks = self.marks.iter().filter(|m| m.cut).map(|m| (m.panel, &m.idx[..]));
        let edges = self.edges.iter().filter(|e| e.name.contains(" slit")).flat_map(|e| e.parts.iter().take(1)).map(|p| (p.panel, &p.idx[..]));
        marks.chain(edges).filter(|q| !self.panels[q.0].name.contains(" lining")).collect()
    }
    /// Smooth the cloth a little and keep every point outside the avatar.
    fn settle(&mut self, body: &Body, legs: bool) {
        // sewn first, so both edges of a seam move together
        let w = self.weld();
        let mut fixed = vec![false; w.pos.len()];
        for e in &self.edges {
            for part in &e.parts {
                for &i in &part.idx {
                    fixed[w.map[part.panel][i] as usize] = true;
                }
            }
        }
        let nb = neighbours(w.pos.len(), &w.faces);
        let mut pos: Vec<V3> = w.pos.iter().map(|&v| body.push_out(v, CLEAR, legs)).collect();
        for it in 0..14 {
            // smooth, then swell back by almost as much, so the cloth keeps its size
            let k = if it % 2 == 0 { 0.5 } else { -0.52 };
            let avg: Vec<V3> = (0..pos.len()).map(|i| nb[i].iter().fold(V3::default(), |a, &j| a + pos[j as usize]) * (1.0 / nb[i].len().max(1) as f32)).collect();
            for i in 0..pos.len() {
                if !fixed[i] && !nb[i].is_empty() {
                    pos[i] = pos[i] + (avg[i] - pos[i]) * k;
                    if k < 0.0 {
                        pos[i] = body.push_out(pos[i], CLEAR, legs);
                    }
                }
            }
        }
        for (p, map) in self.panels.iter_mut().zip(&w.map) {
            for (v, &i) in p.p.iter_mut().zip(map) {
                *v = pos[i as usize];
            }
        }
    }

    /// Make every panel face away from the body.
    pub fn orient(&mut self, body: &Body) {
        for p in &mut self.panels {
            let mut vote = 0.0;
            let step = (p.faces.len() / 40).max(1);
            for q in p.faces.iter().step_by(step) {
                let v = q.map(|i| p.p[i as usize]);
                let n = (v[2] - v[0]).cross(v[3] - v[1]);
                vote += n.dot(grad(&|x| body.dist(x), (v[0] + v[1] + v[2] + v[3]) * 0.25, 0.3).0);
            }
            if vote < 0.0 {
                p.reverse();
            }
        }
    }

    /// Mesh for the 3D view: sharp colour changes at the seams, smooth shading across them.
    pub fn view_mesh(&self, w: &Welded, color: impl Fn(usize) -> [f32; 3]) -> Mesh {
        let mut nrm = vec![V3::default(); w.pos.len()];
        for q in &w.faces {
            let v = q.map(|i| w.pos[i as usize]);
            let n = (v[2] - v[0]).cross(v[3] - v[1]);
            // a long narrow face, such as where a coarse net is sewn to a fine one, says little about the surface
            let long = (0..4).map(|k| (v[(k + 1) % 4] - v[k]).len()).fold((v[2] - v[0]).len(), f32::max);
            let n = n * (n.len() / (long * long).max(1e-9)).powi(2);
            for &i in q {
                nrm[i as usize] += n;
            }
        }
        let mut m = Mesh::default();
        for (pi, p) in self.panels.iter().enumerate() {
            let o = m.pos.len() as u32;
            m.pos.extend(w.map[pi].iter().map(|&i| w.pos[i as usize]));
            m.nrm.extend(w.map[pi].iter().map(|&i| nrm[i as usize].norm()));
            m.col.resize(m.pos.len(), color(pi));
            m.tris.extend(p.faces.iter().flat_map(|q| split_quad(&p.p, *q)).map(|t| t.map(|i| i + o)));
        }
        m
    }

    /// Lie over another garment, such as a shirt over trousers: every point keeps outside of it.
    pub fn lay_over(&mut self, under: &Garment, body: &Body) {
        const AROUND: usize = 96;
        const STEP: f32 = 0.8;
        let ys = || under.panels.iter().flat_map(|p| p.p.iter().map(|v| v.y));
        let (y0, y1) = (ys().fold(f32::MAX, f32::min), ys().fold(f32::MIN, f32::max));
        if y1 <= y0 {
            return;
        }
        let rows = ((y1 - y0) / STEP) as usize + 2;
        let axis = |y: f32| body.ring_at(y.max(body.lm.crotch + 3.0)).zc;
        let bin = |v: V3| (v.x.atan2(v.z - axis(v.y)) / TAU + 1.0) * AROUND as f32;
        // how far the lower garment reaches, by height and direction
        let mut far = vec![0f32; rows * AROUND];
        for p in &under.panels {
            for f in &p.faces {
                let v = f.map(|i| p.p[i as usize]);
                for k in 0..25 {
                    let (s, t) = ((k % 5) as f32 / 4.0, (k / 5) as f32 / 4.0);
                    let q = v[0].lerp(v[1], s).lerp(v[3].lerp(v[2], s), t);
                    let i = ((q.y - y0) / STEP) as usize * AROUND + bin(q) as usize % AROUND;
                    far[i] = far[i].max(q.x.hypot(q.z - axis(q.y)));
                }
            }
        }
        for p in self.panels.iter_mut().filter(|p| !p.name.starts_with("Sleeve")) {
            for v in &mut p.p {
                if v.y < y0 - STEP || v.y > y1 + 6.0 {
                    continue;
                }
                let (r, a) = ((((v.y - y0) / STEP).max(0.0) as usize).min(rows - 2), bin(*v) as usize);
                let mut need = 0f32;
                for i in r.saturating_sub(1)..=(r + 1).min(rows - 1) {
                    for j in AROUND - 1..=AROUND + 1 {
                        need = need.max(far[i * AROUND + (a + j) % AROUND]);
                    }
                }
                // above the waistline the cloth runs back in
                need += CLEAR - (v.y - y1).max(0.0) * 0.3;
                let z = axis(v.y);
                let d = v.x.hypot(v.z - z);
                if d < need && d > 0.1 {
                    *v = v3(v.x * need / d, v.y, z + (v.z - z) * need / d);
                }
            }
        }
        // sleeves stay sewn on
        for s in &self.seams {
            if self.panels[s.b.panel].name.starts_with("Sleeve") && s.a.panel != s.b.panel {
                for (&i, &j) in s.a.idx.iter().zip(&s.b.idx) {
                    self.panels[s.b.panel].p[j] = self.panels[s.a.panel].p[i];
                }
            }
        }
    }

    /// Tape measure around the garment where a plane cuts it. `pick` chooses the panels by name;
    /// `left` keeps to the left half (one leg or arm). None if the cut does not go all around.
    pub fn girth_at(&self, pick: impl Fn(&str) -> bool, o: V3, n: V3, left: bool) -> Option<f32> {
        let u = if n.y.abs() > 0.9 { v3(1.0, 0.0, 0.0) } else { v3(0.0, 0.0, 1.0) };
        let v = n.cross(u).norm();
        let u = v.cross(n).norm();
        let mut pts = Vec::new();
        for p in self.panels.iter().filter(|p| pick(&p.name)) {
            let side: Vec<f32> = p.p.iter().map(|q| (*q - o).dot(n)).collect();
            for f in &p.faces {
                for k in 0..4 {
                    let (a, b) = (f[k] as usize, f[(k + 1) % 4] as usize);
                    if (side[a] < 0.0) != (side[b] < 0.0) {
                        let q = p.p[a].lerp(p.p[b], side[a] / (side[a] - side[b]));
                        if !left || q.x > 0.0 {
                            pts.push(((q - o).dot(u), (q - o).dot(v)));
                        }
                    }
                }
            }
        }
        if pts.len() < 12 {
            return None;
        }
        let k = 1.0 / pts.len() as f32;
        let c = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 * k, a.1 + p.1 * k));
        let mut seen = [false; 8];
        for p in &pts {
            seen[(((p.1 - c.1).atan2(p.0 - c.0) / TAU + 1.0) * 8.0) as usize % 8] = true;
        }
        if seen.iter().all(|s| *s) { Some(hull_len(&hull(&pts))) } else { None }
    }

    pub fn weld(&self) -> Welded {
        let mut offs = Vec::new();
        let mut total = 0;
        for p in &self.panels {
            offs.push(total);
            total += p.p.len();
        }
        let mut parent: Vec<usize> = (0..total).collect();
        fn find(par: &mut [usize], mut i: usize) -> usize {
            while par[i] != i {
                par[i] = par[par[i]];
                i = par[i];
            }
            i
        }
        for s in &self.seams {
            for (ia, ib) in s.a.idx.iter().zip(&s.b.idx) {
                let x = find(&mut parent, offs[s.a.panel] + ia);
                let y = find(&mut parent, offs[s.b.panel] + ib);
                if x != y {
                    parent[x] = y;
                }
            }
        }
        let mut root_id = vec![u32::MAX; total];
        let mut acc: Vec<(V3, f32)> = Vec::new();
        let mut map = Vec::new();
        for (pi, p) in self.panels.iter().enumerate() {
            let mut m = Vec::with_capacity(p.p.len());
            for (vi, &pt) in p.p.iter().enumerate() {
                let r = find(&mut parent, offs[pi] + vi);
                if root_id[r] == u32::MAX {
                    root_id[r] = acc.len() as u32;
                    acc.push((V3::default(), 0.0));
                }
                let id = root_id[r];
                acc[id as usize].0 += pt;
                acc[id as usize].1 += 1.0;
                m.push(id);
            }
            map.push(m);
        }
        let pos: Vec<V3> = acc.iter().map(|(s, n)| *s * (1.0 / n)).collect();
        let mut faces = Vec::new();
        for (pi, p) in self.panels.iter().enumerate() {
            for q in &p.faces {
                let mut c: Vec<u32> = q.iter().map(|&i| map[pi][i as usize]).collect();
                c.dedup();
                if c.len() > 1 && c[0] == c[c.len() - 1] {
                    c.pop();
                }
                if c.len() < 3 {
                    continue;
                }
                faces.push([c[0], c[1], c[2], *c.get(3).unwrap_or(&c[2])]);
            }
        }
        Welded { pos, faces, map }
    }

    /// Cut a panel into regions: `label(face centre index)` gives the region of each face.
    /// Region 0 keeps the panel; the others become new panels joined by new seams.
    pub fn split_panel(&mut self, pi: usize, labels: &[u8], parts: &[(u8, String, usize, String)]) {
        let used: Vec<&(u8, String, usize, String)> = parts.iter().filter(|p| labels.contains(&p.0)).collect();
        if used.is_empty() {
            return;
        }
        let src = self.panels[pi].clone();
        // region -> (panel index, old vertex -> new vertex)
        let mut target: std::collections::HashMap<u8, (usize, std::collections::HashMap<u32, u32>)> = Default::default();
        let keep0 = labels.contains(&0);
        let mut next = self.panels.len();
        if keep0 {
            target.insert(0, (pi, Default::default()));
        }
        for (k, u) in used.iter().enumerate() {
            let at = if !keep0 && k == 0 { pi } else { next };
            if at == next {
                next += 1;
            }
            target.insert(u.0, (at, Default::default()));
        }
        let mut fresh: Vec<(usize, Panel)> = Vec::new();
        let mut keys: Vec<u8> = target.keys().copied().collect();
        keys.sort_unstable();
        for key in keys {
            let (at, map) = target.get_mut(&key).unwrap();
            let info = used.iter().find(|u| u.0 == key);
            let mut q = Panel { name: info.map(|u| u.1.clone()).unwrap_or(src.name.clone()), rows: 0, cols: 0, p: vec![], faces: vec![], flow: vec![], fabric: info.map(|u| u.2).unwrap_or(src.fabric) };
            for (f, &l) in src.faces.iter().zip(labels) {
                if l != key {
                    continue;
                }
                q.faces.push(f.map(|i| {
                    *map.entry(i).or_insert_with(|| {
                        q.p.push(src.p[i as usize]);
                        if let Some(d) = src.flow.get(i as usize) {
                            q.flow.push(*d);
                        }
                        q.p.len() as u32 - 1
                    })
                }));
            }
            fresh.push((*at, q));
        }
        fresh.sort_by_key(|f| f.0);
        for (at, q) in fresh {
            if at < self.panels.len() {
                self.panels[at] = q;
            } else {
                self.panels.push(q);
            }
        }
        // which region owns each edge of the old panel
        let mut owner: std::collections::HashMap<(u32, u32), Vec<u8>> = Default::default();
        for (f, &l) in src.faces.iter().zip(labels) {
            for k in 0..4 {
                let (a, b) = (f[k], f[(k + 1) % 4]);
                if a != b {
                    owner.entry((a.min(b), a.max(b))).or_default().push(l);
                }
            }
        }
        let own = |a: usize, b: usize| owner.get(&((a.min(b)) as u32, (a.max(b)) as u32)).and_then(|v| v.first().copied()).unwrap_or(0);
        let to = |l: u8, i: usize| -> (usize, usize) {
            let (at, m) = &target[&l];
            (*at, m.get(&(i as u32)).copied().unwrap_or(0) as usize)
        };
        // old seams and hems: cut them where the region changes
        let mut seams = Vec::new();
        for s in std::mem::take(&mut self.seams) {
            if s.a.panel != pi && s.b.panel != pi {
                seams.push(s);
                continue;
            }
            let side = |e: &EdgeRef, i: usize| if e.panel == pi { own(e.idx[i], e.idx[i + 1]) } else { 0 };
            let n = s.a.idx.len();
            let mut i = 0;
            while i + 1 < n {
                let key = (side(&s.a, i), side(&s.b, i));
                let mut j = i + 1;
                while j + 1 < n && (side(&s.a, j), side(&s.b, j)) == key {
                    j += 1;
                }
                let part = |e: &EdgeRef, l: u8| -> EdgeRef {
                    if e.panel == pi {
                        let ids: Vec<(usize, usize)> = (i..=j).map(|k| to(l, e.idx[k])).collect();
                        EdgeRef { panel: ids[0].0, idx: ids.iter().map(|q| q.1).collect() }
                    } else {
                        EdgeRef { panel: e.panel, idx: e.idx[i..=j].to_vec() }
                    }
                };
                seams.push(Seam { name: s.name.clone(), a: part(&s.a, key.0), b: part(&s.b, key.1) });
                i = j;
            }
        }
        for e in &mut self.edges {
            let mut out = Vec::new();
            for part in std::mem::take(&mut e.parts) {
                if part.panel != pi {
                    out.push(part);
                    continue;
                }
                let n = part.idx.len();
                let mut i = 0;
                while i + 1 < n {
                    let l = own(part.idx[i], part.idx[i + 1]);
                    let mut j = i + 1;
                    while j + 1 < n && own(part.idx[j], part.idx[j + 1]) == l {
                        j += 1;
                    }
                    let ids: Vec<(usize, usize)> = (i..=j).map(|k| to(l, part.idx[k])).collect();
                    out.push(EdgeRef { panel: ids[0].0, idx: ids.iter().map(|q| q.1).collect() });
                    i = j;
                }
            }
            e.parts = out;
        }
        // new seams along the cuts, one per pair of regions
        let mut cuts: std::collections::BTreeMap<(u8, u8), Vec<(u32, u32)>> = Default::default();
        for (e, l) in &owner {
            if l.len() == 2 && l[0] != l[1] {
                cuts.entry((l[0].min(l[1]), l[0].max(l[1]))).or_default().push(*e);
            }
        }
        for ((la, lb), mut es) in cuts {
            es.sort_unstable();
            let name = used.iter().find(|u| u.0 == lb).map(|u| u.3.clone()).unwrap_or("Cut".into());
            for chain in chains(es) {
                let side = |l: u8| {
                    let ids: Vec<(usize, usize)> = chain.iter().map(|&i| to(l, i as usize)).collect();
                    EdgeRef { panel: ids[0].0, idx: ids.iter().map(|q| q.1).collect() }
                };
                seams.push(Seam { name: name.clone(), a: side(la), b: side(lb) });
            }
        }
        self.seams = seams;
    }

    /// Join two panels along all their common seams into one piece (panel `b` disappears).
    pub fn merge_panels(&mut self, a: usize, b: usize, name: &str) {
        let (pa, pb) = (self.panels[a].clone(), self.panels[b].clone());
        let mut map = vec![u32::MAX; pb.p.len()];
        self.seams.retain(|s| {
            let (sa, sb) = if s.a.panel == a && s.b.panel == b {
                (&s.a, &s.b)
            } else if s.a.panel == b && s.b.panel == a {
                (&s.b, &s.a)
            } else {
                return true;
            };
            for (&i, &j) in sa.idx.iter().zip(&sb.idx) {
                map[j] = i as u32;
            }
            false
        });
        let mut q = Panel { name: name.into(), rows: 0, cols: 0, ..pa };
        for (j, m) in map.iter_mut().enumerate() {
            if *m == u32::MAX {
                *m = q.p.len() as u32;
                q.p.push(pb.p[j]);
                if !pb.flow.is_empty() {
                    q.flow.push(pb.flow[j]);
                }
            }
        }
        q.faces.extend(pb.faces.iter().map(|f| f.map(|i| map[i as usize])));
        self.panels[a] = q;
        self.panels.remove(b);
        let fix = |e: &mut EdgeRef| {
            if e.panel == b {
                e.panel = a;
                for i in &mut e.idx {
                    *i = map[*i] as usize;
                }
            }
            if e.panel > b {
                e.panel -= 1;
            }
        };
        for s in &mut self.seams {
            fix(&mut s.a);
            fix(&mut s.b);
        }
        for e in &mut self.edges {
            e.parts.iter_mut().for_each(fix);
        }
    }

    /// Cloth area per fabric in square centimetres.
    pub fn areas(&self) -> Vec<f32> {
        let mut a = vec![0.0; self.fabrics.len()];
        for p in &self.panels {
            a[p.fabric.min(self.fabrics.len() - 1)] += p.area();
        }
        a
    }
}

/// Neighbouring points of every point of a quad mesh.
pub fn neighbours(n: usize, faces: &[[u32; 4]]) -> Vec<Vec<u32>> {
    let mut nb = vec![Vec::new(); n];
    for f in faces {
        for k in 0..4 {
            let (a, b) = (f[k], f[(k + 1) % 4]);
            if a != b {
                nb[a as usize].push(b);
                nb[b as usize].push(a);
            }
        }
    }
    for l in &mut nb {
        l.sort_unstable();
        l.dedup();
    }
    nb
}

/// Order loose edges into continuous lines.
pub fn chains(mut es: Vec<(u32, u32)>) -> Vec<Vec<u32>> {
    let mut out = Vec::new();
    while !es.is_empty() {
        let mut deg: std::collections::HashMap<u32, usize> = Default::default();
        for (a, b) in &es {
            *deg.entry(*a).or_default() += 1;
            *deg.entry(*b).or_default() += 1;
        }
        let start = es.iter().flat_map(|e| [e.0, e.1]).filter(|v| deg[v] == 1).min().unwrap_or(es[0].0);
        let mut line = vec![start];
        while let Some(k) = es.iter().position(|e| e.0 == line[line.len() - 1] || e.1 == line[line.len() - 1]) {
            let e = es.remove(k);
            line.push(if e.0 == line[line.len() - 1] { e.1 } else { e.0 });
        }
        out.push(line);
    }
    out
}

// ---------------------------------------------------------------- tops

pub const N_NECK: usize = 8;
pub const N_SHOULDER: usize = 6;
pub const N_ARMHOLE: usize = 12;
/// Half-width of the front/back grid in columns (neckline + shoulder).
pub const HALF: usize = N_NECK + N_SHOULDER;

fn top_ease(b: &Body, p: &TopParams, y: f32) -> f32 {
    let lm = &b.lm;
    let e = if y >= lm.bust {
        lerp(p.ease_bust, 4.5, smoothstep(lm.armpit, lm.shoulder, y))
    } else if y >= lm.waist {
        lerp(p.ease_waist, p.ease_bust, (y - lm.waist) / (lm.bust - lm.waist))
    } else if y >= lm.hip {
        lerp(p.ease_hip, p.ease_waist, (y - lm.hip) / (lm.waist - lm.hip))
    } else {
        p.ease_hip
    };
    e.max(0.0)
}

/// The garment cross-section of a top at height y (already inflated by ease).
pub fn top_ring(b: &Body, p: &TopParams, y: f32) -> Ring {
    let lm = &b.lm;
    let body_r = b.ring_at(y);
    let mut r = if y >= lm.bust {
        body_r
    } else if y >= lm.hip {
        let t = (lm.bust - y) / (lm.bust - lm.hip);
        let straight = b.ring_at(lm.bust).lerp(&b.ring_at(lm.hip), t);
        straight.lerp(&body_r, p.waist_shaping).max(&body_r)
    } else {
        let hr = b.ring_at(lm.hip);
        let g = p.flare * (lm.hip - y) * 0.45;
        Ring { y, a: hr.a + g, bf: hr.bf + g * 0.85, bb: hr.bb + g * 0.95, zc: hr.zc }.max(&body_r)
    };
    r.y = y;
    let inf = top_ease(b, p, y) / TAU + CLEAR;
    r.a += inf;
    r.bf += inf;
    r.bb += inf;
    r
}

struct TopEdge {
    y_ns: f32,
    y_tip: f32,
    y_ah: f32,
    y_hem: f32,
}

/// Neckline + shoulder point for half column c (0 = centre .. HALF = shoulder end): (angle, y).
fn top_edge(b: &Body, p: &TopParams, e: &TopEdge, c: usize, back: bool) -> (f32, f32) {
    if c <= N_NECK {
        // quarter ellipse in front view: from the centre (lowest) up to the neck side point
        let s = c as f32 / N_NECK as f32;
        let depth = if back { p.neck_depth_back } else { p.neck_depth_front };
        let phi = s * FRAC_PI_2;
        let y = e.y_ns - depth * phi.cos();
        let x_ns = top_ring(b, p, e.y_ns).a;
        let x = x_ns * phi.sin();
        let a = top_ring(b, p, y).a;
        ((x / a).clamp(-1.0, 1.0).asin(), y)
    } else {
        let s = (c - N_NECK) as f32 / N_SHOULDER as f32;
        (FRAC_PI_2, lerp(e.y_ns, e.y_tip, s))
    }
}

/// Armhole point, s = 0 at the shoulder end .. 1 at the underarm: (angle, y).
fn armhole_pt(b: &Body, p: &TopParams, e: &TopEdge, s: f32, back: bool) -> (f32, f32) {
    let y = e.y_ah + (e.y_tip - e.y_ah) * (s * FRAC_PI_2).cos();
    let x_tip = top_ring(b, p, e.y_tip).a;
    let x_ap = top_ring(b, p, e.y_ah).a;
    let scoop = if back { 1.3 } else { 2.3 } * (b.m.shoulder_width / 40.0);
    let x = lerp(x_tip, x_ap, s) - scoop * (PI * s).sin().max(0.0).powf(0.8);
    let a = top_ring(b, p, y).a;
    ((x / a).clamp(0.0, 1.0).asin(), y)
}

pub fn top_hem_y(b: &Body, p: &TopParams) -> f32 {
    (b.lm.waist - p.length).clamp(b.lm.ankle + 8.0, b.lm.bust - 4.0)
}

/// Build one body panel (front or back) as a grid whose side edges run up the side seam
/// and then along the armhole, and whose top edge is shoulder + neckline. The interior is a
/// Coons patch relaxed into a harmonic map in unrolled (arc, height) coordinates.
fn top_panel(b: &Body, p: &TopParams, e: &TopEdge, n_side: usize, back: bool) -> Panel {
    let rows = n_side + N_ARMHOLE + 1;
    let cols = 2 * HALF + 1;
    let a_at = |y: f32| top_ring(b, p, y).a;
    // boundary curves in (X = a*theta, y) for the left half (X >= 0)
    let side = |r: usize| -> (f32, f32) {
        if r <= n_side {
            let y = lerp(e.y_hem, e.y_ah, r as f32 / n_side as f32);
            (a_at(y) * FRAC_PI_2, y)
        } else {
            let s = 1.0 - (r - n_side) as f32 / N_ARMHOLE as f32;
            let (t, y) = armhole_pt(b, p, e, s, back);
            (a_at(y) * t, y)
        }
    };
    let top = |k: usize| -> (f32, f32) {
        let c = k as i32 - HALF as i32;
        let (t, y) = top_edge(b, p, e, c.unsigned_abs() as usize, back);
        (c.signum() as f32 * a_at(y) * t, y)
    };
    let bottom = |k: usize| -> (f32, f32) {
        let t = -FRAC_PI_2 + PI * k as f32 / (cols - 1) as f32;
        (a_at(e.y_hem) * t, e.y_hem)
    };
    let mut xs = vec![0.0f32; rows * cols];
    let mut ys = vec![0.0f32; rows * cols];
    let (b0, b1) = (bottom(0), bottom(cols - 1));
    let (t0, t1) = (top(0), top(cols - 1));
    let sides: Vec<(f32, f32)> = (0..rows).map(side).collect();
    let tops: Vec<(f32, f32)> = (0..cols).map(top).collect();
    let bots: Vec<(f32, f32)> = (0..cols).map(bottom).collect();
    for r in 0..rows {
        let v = r as f32 / (rows - 1) as f32;
        let (rx, ry) = sides[r];
        let (lx, ly) = (-rx, ry);
        for k in 0..cols {
            let u = k as f32 / (cols - 1) as f32;
            let (bx, by) = bots[k];
            let (tx, ty) = tops[k];
            let x = (1.0 - v) * bx + v * tx + (1.0 - u) * lx + u * rx
                - ((1.0 - u) * (1.0 - v) * b0.0 + u * (1.0 - v) * b1.0 + (1.0 - u) * v * t0.0 + u * v * t1.0);
            let y = (1.0 - v) * by + v * ty + (1.0 - u) * ly + u * ry
                - ((1.0 - u) * (1.0 - v) * b0.1 + u * (1.0 - v) * b1.1 + (1.0 - u) * v * t0.1 + u * v * t1.1);
            xs[r * cols + k] = x;
            ys[r * cols + k] = y;
        }
        xs[r * cols] = lx;
        ys[r * cols] = ly;
        xs[r * cols + cols - 1] = rx;
        ys[r * cols + cols - 1] = ry;
    }
    for k in 0..cols {
        xs[k] = bots[k].0;
        ys[k] = bots[k].1;
        xs[(rows - 1) * cols + k] = tops[k].0;
        ys[(rows - 1) * cols + k] = tops[k].1;
    }
    relax_grid(&mut xs, &mut ys, rows, cols);
    let mut pts = vec![V3::default(); rows * cols];
    for i in 0..rows * cols {
        let ring = top_ring(b, p, ys[i]);
        let t = (xs[i] / ring.a).clamp(-FRAC_PI_2, FRAC_PI_2);
        let t = if back { if t >= 0.0 { PI - t } else { -PI - t } } else { t };
        pts[i] = ring.point(t, 0.0);
    }
    Panel::grid(if back { "Back" } else { "Front" }, rows, cols, pts, |_, _| false)
}

/// Relax the interior of a grid towards the average of its neighbours (harmonic map).
fn relax_grid(xs: &mut [f32], ys: &mut [f32], rows: usize, cols: usize) {
    for _ in 0..300 {
        for r in 1..rows - 1 {
            for k in 1..cols - 1 {
                let i = r * cols + k;
                let nb = [i - 1, i + 1, i - cols, i + cols];
                let tx = nb.iter().map(|&j| xs[j]).sum::<f32>() * 0.25;
                let ty = nb.iter().map(|&j| ys[j]).sum::<f32>() * 0.25;
                xs[i] += 1.5 * (tx - xs[i]);
                ys[i] += 1.5 * (ty - ys[i]);
            }
        }
    }
}

pub fn build_top(b: &Body, p: &TopParams) -> Option<Garment> {
    if p.style == TopStyle::None || p.style.is_suit() {
        return None;
    }
    let lm = &b.lm;
    let y_ns = lerp(lm.neck + 0.4, lm.shoulder + 1.5, p.neck_width.clamp(0.0, 1.0) * 0.75);
    let y_tip = lerp(y_ns, lm.shoulder, p.shoulder_len.clamp(0.2, 1.0));
    let y_ah = lm.armpit - p.armhole_drop;
    let y_hem = top_hem_y(b, p);
    let edge = TopEdge { y_ns, y_tip, y_ah, y_hem };
    let n_side = ((y_ah - y_hem) / 2.2).clamp(6.0, 70.0) as usize;
    let front = top_panel(b, p, &edge, n_side, false);
    let back = top_panel(b, p, &edge, n_side, true);
    let rows = front.rows;
    let cols = front.cols;
    let top_r = rows - 1;
    let h = HALF;
    let n3 = N_ARMHOLE;

    let mut g = Garment { name: p.style.label().into(), panels: vec![front, back], seams: vec![], edges: vec![], fabrics: vec![Fabric::plain("Main fabric", p.color)], marks: vec![] };
    let (f, bk) = (&g.panels[0], &g.panels[1]);
    let mut seams = Vec::new();
    let mut edges = vec![
        OpenEdge { name: "Hem".into(), parts: vec![EdgeRef { panel: 0, idx: f.row(0, 0, 2 * h) }, EdgeRef { panel: 1, idx: bk.row(0, 0, 2 * h) }] },
        OpenEdge {
            name: "Neckline".into(),
            parts: vec![EdgeRef { panel: 0, idx: f.row(top_r, h - N_NECK, h + N_NECK) }, EdgeRef { panel: 1, idx: bk.row(top_r, h - N_NECK, h + N_NECK) }],
        },
    ];

    let has_sleeves = p.sleeve_length >= 6.0;
    let front_pts = g.panels[0].p.clone();
    let back_pts = g.panels[1].p.clone();
    for side in [1.0f32, -1.0] {
        let sname = if side > 0.0 { "L" } else { "R" };
        let kside = if side > 0.0 { cols - 1 } else { 0 };
        let kshoulder = if side > 0.0 { h + N_NECK } else { h - N_NECK };
        let (f, bk) = (&g.panels[0], &g.panels[1]);
        seams.push(Seam {
            name: format!("Side seam {sname}"),
            a: EdgeRef { panel: 0, idx: f.col(kside, 0, n_side) },
            b: EdgeRef { panel: 1, idx: bk.col(kside, 0, n_side) },
        });
        seams.push(Seam {
            name: format!("Shoulder seam {sname}"),
            a: EdgeRef { panel: 0, idx: f.row(top_r, kshoulder, kside) },
            b: EdgeRef { panel: 1, idx: bk.row(top_r, kshoulder, kside) },
        });
        if !has_sleeves {
            edges.push(OpenEdge {
                name: format!("Armhole {sname}"),
                parts: vec![EdgeRef { panel: 0, idx: f.col(kside, n_side, top_r) }, EdgeRef { panel: 1, idx: bk.col(kside, n_side, top_r) }],
            });
            continue;
        }
        let scols = 2 * n3 + 1;
        // armhole loop: j = 0 underarm, front up to j = n3 shoulder end, then back down to the underarm
        let loop_pt = |j: usize| -> V3 {
            if j <= n3 { front_pts[(n_side + j) * cols + kside] } else { back_pts[(n_side + 2 * n3 - j) * cols + kside] }
        };
        let d_end = (p.sleeve_length - 1.5).clamp(8.0, b.arm_len + 2.0);
        let srows = ((d_end / 2.0) as usize).clamp(8, 34);
        let d_cap = (0.7 * d_end).min(11.0);
        let tb = d_cap / d_end;
        let mut pts = vec![V3::default(); srows * scols];
        for r in 0..srows {
            let t = r as f32 / (srows - 1) as f32;
            let d = t * d_end;
            let (rt, rf) = b.arm_at(d.max(0.0));
            let e = lerp(p.sleeve_ease, p.cuff_ease, smoothstep(0.0, 1.0, t)).max(0.0) / TAU + CLEAR;
            let w = smoothstep(0.0, tb, t);
            for j in 0..scols {
                let phi = PI * j as f32 / n3 as f32;
                let mut q = b.arm_point(d, phi, rt + e, rf + e);
                if side < 0.0 {
                    q = q.mirror_x();
                }
                pts[r * scols + j] = if r == 0 { loop_pt(j) } else { loop_pt(j).lerp(q, w) };
            }
        }
        let sp = Panel::grid(format!("Sleeve {sname}"), srows, scols, pts, |_, _| false);
        let spi = g.panels.len();
        seams.push(Seam {
            name: format!("Armhole front {sname}"),
            a: EdgeRef { panel: 0, idx: g.panels[0].col(kside, n_side, top_r) },
            b: EdgeRef { panel: spi, idx: sp.row(0, 0, n3) },
        });
        let mut back_arm = g.panels[1].col(kside, n_side, top_r);
        back_arm.reverse();
        seams.push(Seam { name: format!("Armhole back {sname}"), a: EdgeRef { panel: 1, idx: back_arm }, b: EdgeRef { panel: spi, idx: sp.row(0, n3, 2 * n3) } });
        seams.push(Seam {
            name: format!("Sleeve underarm {sname}"),
            a: EdgeRef { panel: spi, idx: sp.col(0, 0, srows - 1) },
            b: EdgeRef { panel: spi, idx: sp.col(2 * n3, 0, srows - 1) },
        });
        edges.push(OpenEdge { name: format!("Sleeve hem {sname}"), parts: vec![EdgeRef { panel: spi, idx: sp.row(srows - 1, 0, 2 * n3) }] });
        g.panels.push(sp);
    }
    g.seams = seams;
    g.edges = edges;
    g.settle(b, true);
    g.orient(b);
    Some(g)
}

// ---------------------------------------------------------------- bottoms

fn bottom_ring(b: &Body, p: &BottomParams, y: f32) -> Ring {
    let lm = &b.lm;
    let mut r = if y >= lm.hip { b.ring_at(y) } else { b.ring_at(lm.hip) };
    let e = if y >= lm.hip { lerp(p.ease_hip, p.ease_waist, ((y - lm.hip) / (lm.waist - lm.hip)).clamp(0.0, 1.0)) } else { p.ease_hip };
    if p.style == BottomStyle::Skirt && y < lm.hip {
        let g = p.flare * (lm.hip - y) * 0.5;
        r.a += g;
        r.bf += g * 0.85;
        r.bb += g * 0.95;
    }
    r.y = y;
    let inf = e.max(0.0) / TAU + CLEAR;
    r.a += inf;
    r.bf += inf;
    r.bb += inf;
    r
}

pub fn bottom_waist_y(b: &Body, p: &BottomParams) -> f32 {
    (b.lm.waist + p.rise).clamp(b.lm.hip + 3.0, b.lm.underbust - 1.0)
}

pub fn build_bottom(b: &Body, p: &BottomParams) -> Option<Garment> {
    match p.style {
        BottomStyle::None => None,
        BottomStyle::Skirt => Some(build_skirt(b, p)),
        _ => Some(build_trousers(b, p)),
    }
}

fn build_skirt(b: &Body, p: &BottomParams) -> Garment {
    let y_w = bottom_waist_y(b, p);
    let y_hem = (y_w - p.length).clamp(b.lm.ankle, b.lm.crotch - 2.0);
    let rows = ((y_w - y_hem) / 2.0).clamp(16.0, 60.0) as usize;
    let cols = 33;
    let make = |back: bool| -> Panel {
        let mut pts = Vec::with_capacity(rows * cols);
        for r in 0..rows {
            let y = lerp(y_hem, y_w, r as f32 / (rows - 1) as f32);
            let ring = bottom_ring(b, p, y);
            for k in 0..cols {
                let th = -FRAC_PI_2 + PI * k as f32 / (cols - 1) as f32;
                pts.push(ring.point(if back { PI - th } else { th }, 0.0));
            }
        }
        Panel::grid(if back { "Back" } else { "Front" }, rows, cols, pts, |_, _| false)
    };
    let f = make(false);
    let bk = make(true);
    let tr = rows - 1;
    let seams = vec![
        Seam { name: "Side seam L".into(), a: EdgeRef { panel: 0, idx: f.col(cols - 1, 0, tr) }, b: EdgeRef { panel: 1, idx: bk.col(cols - 1, 0, tr) } },
        Seam { name: "Side seam R".into(), a: EdgeRef { panel: 0, idx: f.col(0, 0, tr) }, b: EdgeRef { panel: 1, idx: bk.col(0, 0, tr) } },
    ];
    let edges = vec![
        OpenEdge { name: "Waistline".into(), parts: vec![EdgeRef { panel: 0, idx: f.row(tr, 0, cols - 1) }, EdgeRef { panel: 1, idx: bk.row(tr, 0, cols - 1) }] },
        OpenEdge { name: "Hem".into(), parts: vec![EdgeRef { panel: 0, idx: f.row(0, 0, cols - 1) }, EdgeRef { panel: 1, idx: bk.row(0, 0, cols - 1) }] },
    ];
    let mut g = Garment { name: "Skirt".into(), panels: vec![f, bk], seams, edges, fabrics: vec![Fabric::plain("Main fabric", p.color)], marks: vec![] };
    g.settle(b, true);
    g.orient(b);
    g
}

fn build_trousers(b: &Body, p: &BottomParams) -> Garment {
    let lm = &b.lm;
    let y_w = bottom_waist_y(b, p);
    let y_cr = lm.crotch - 1.5;
    let y_hem = (y_w - p.length).clamp(1.5, y_cr - 4.0);
    let n_up = 16usize;
    let n_leg = ((y_cr - y_hem) / 2.4).clamp(4.0, 60.0) as usize;
    let rows = n_up + n_leg + 1;
    let cols = 17;
    let bz = (lm.hip - lm.crotch) * 0.9;
    let e_th = p.ease_thigh.max(0.0) / TAU + CLEAR;
    let r_top = b.leg_at(y_cr).2 + e_th;
    let r_hem = p.hem_opening / TAU;
    let row_y = |r: usize| -> f32 {
        if r <= n_leg { lerp(y_hem, y_cr, r as f32 / n_leg as f32) } else { lerp(y_cr, y_w, (r - n_leg) as f32 / n_up as f32) }
    };
    let leg_pt = |y_sec: f32, y: f32, u: f32, back: bool| -> V3 {
        let (cx, cz, rb) = b.leg_at(y_sec);
        let t = ((y_cr - y_sec) / (y_cr - lm.ankle)).clamp(0.0, 1.0);
        let r = (rb + e_th).max(lerp(r_top, r_hem, t));
        let psi = PI * u;
        let zs = if back { -1.0 } else { 1.0 };
        v3(cx - r * psi.cos(), y, cz + zs * r * psi.sin())
    };
    let make = |back: bool| -> Panel {
        let mut pts = Vec::with_capacity(rows * cols);
        for r in 0..rows {
            let y = row_y(r);
            let ring = if y > y_cr { Some(bottom_ring(b, p, y)) } else { None };
            for k in 0..cols {
                let u = k as f32 / (cols - 1) as f32;
                let mut q = if let Some(ring) = &ring {
                    let th = FRAC_PI_2 * u;
                    let tp = ring.point(if back { PI - th } else { th }, 0.0);
                    let lp = leg_pt(y_cr, y, u, back);
                    lp.lerp(tp, smoothstep(y_cr, y_cr + bz, y))
                } else {
                    leg_pt(y, y, u, back)
                };
                q.x = q.x.max(0.0);
                pts.push(q);
            }
        }
        Panel::grid(if back { "Back L" } else { "Front L" }, rows, cols, pts, |_, _| false)
    };
    let fl = make(false);
    let bl = make(true);
    let fr = fl.mirrored("Front R");
    let br = bl.mirrored("Back R");
    let tr = rows - 1;
    let c1 = cols - 1;
    let ic = n_leg;
    let mut seams = Vec::new();
    for (s, f, bk) in [("L", 0usize, 1usize), ("R", 2, 3)] {
        let pf = if f == 0 { &fl } else { &fr };
        seams.push(Seam { name: format!("Outseam {s}"), a: EdgeRef { panel: f, idx: pf.col(c1, 0, tr) }, b: EdgeRef { panel: bk, idx: pf.col(c1, 0, tr) } });
        seams.push(Seam { name: format!("Inseam {s}"), a: EdgeRef { panel: f, idx: pf.col(0, 0, ic) }, b: EdgeRef { panel: bk, idx: pf.col(0, 0, ic) } });
    }
    seams.push(Seam { name: "Center front".into(), a: EdgeRef { panel: 0, idx: fl.col(0, ic, tr) }, b: EdgeRef { panel: 2, idx: fl.col(0, ic, tr) } });
    seams.push(Seam { name: "Center back".into(), a: EdgeRef { panel: 1, idx: fl.col(0, ic, tr) }, b: EdgeRef { panel: 3, idx: fl.col(0, ic, tr) } });
    let edges = vec![
        OpenEdge { name: "Waistline".into(), parts: (0..4).map(|pi| EdgeRef { panel: pi, idx: fl.row(tr, 0, c1) }).collect() },
        OpenEdge { name: "Hem L".into(), parts: vec![EdgeRef { panel: 0, idx: fl.row(0, 0, c1) }, EdgeRef { panel: 1, idx: fl.row(0, 0, c1) }] },
        OpenEdge { name: "Hem R".into(), parts: vec![EdgeRef { panel: 2, idx: fl.row(0, 0, c1) }, EdgeRef { panel: 3, idx: fl.row(0, 0, c1) }] },
    ];
    let mut g = Garment { name: p.style.label().into(), panels: vec![fl, bl, fr, br], seams, edges, fabrics: vec![Fabric::plain("Main fabric", p.color)], marks: vec![] };
    g.settle(b, false);
    g.orient(b);
    g
}
