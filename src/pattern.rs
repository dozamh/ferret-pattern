//! Fabric layout: one canvas per fabric (a roll, a forced piece of fabric or an array of
//! printer sheets), packing, seam allowance outlines, matching seam labels, overlap checks and
//! exports (SVG, per-sheet SVG, DXF, OBJ).

use crate::mesh::{Mesh, Unit};
use crate::unfold::{dist2, Island, V2};
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Orient {
    /// rotate each piece to its tightest box, then 90 degree trials
    BestFit,
    /// keep the unfolded direction (grain follows the 3D up direction)
    KeepGrain,
}

/// Layout settings shared by all fabrics.
#[derive(Clone)]
pub struct FabricSettings {
    /// kept for old project files; each fabric now has its own canvas width
    pub width: f64,
    /// selvage margin kept free on each side, cm
    pub margin: f64,
    /// default seam allowance (pieces normally use their fabric's), cm
    pub allowance: f64,
    /// extra gap between cut lines, cm
    pub gap: f64,
    pub orient: Orient,
    /// kept for old project files
    pub length: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CanvasKind {
    Meters,
    Yards,
    Paper,
}

/// Common printer papers: name, width, height in cm (portrait).
pub const PAPERS: [(&str, f64, f64); 9] = [
    ("A4", 21.0, 29.7),
    ("Letter", 21.59, 27.94),
    ("A3", 29.7, 42.0),
    ("Legal", 21.59, 35.56),
    ("Tabloid / Ledger", 27.94, 43.18),
    ("A5", 14.8, 21.0),
    ("A2", 42.0, 59.4),
    ("A1", 59.4, 84.1),
    ("A0", 84.1, 118.9),
];
/// Unprintable border of a home printer, kept on every side of a sheet, cm.
pub const PRINT_MARGIN: f64 = 0.6;
/// Space between the canvases of two fabrics, cm.
pub const CANVAS_GAP: f64 = 20.0;
pub const HALF_M: f64 = 50.0;
pub const HALF_YD: f64 = 45.72;
/// Space between a fabric canvas and its paper copy above it, cm.
pub const PREVIEW_GAP: f64 = 30.0;

/// One fabric of the project. The fabric list is the colour palette of the pieces and every
/// fabric has its own canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Fabric {
    pub name: String,
    pub color: [u8; 3],
    /// seam allowance used by pieces cut from this fabric, cm
    pub allowance: f64,
    pub notes: String,
    pub kind: CanvasKind,
    /// roll width (meters / yards), cm
    pub roll_width: f64,
    /// length of fabric to buy (meters / yards), cm
    pub length: f64,
    /// index into PAPERS
    pub paper: usize,
    pub landscape: bool,
    /// sheets per row when printing on paper
    pub paper_cols: usize,
    /// the piece of fabric the person really has
    pub force: bool,
    pub force_w: f64,
    pub force_l: f64,
    /// selvage margin kept free on each side of the roll, cm
    pub margin: f64,
    /// pieces are mirrored when they first land on this fabric
    pub auto_flip: bool,
    /// a roll fabric also gets a paper copy of its pieces (printed pattern)
    pub to_paper: bool,
    /// last roll width and length used in meters / in yards
    pub last_m: Option<(f64, f64)>,
    pub last_yd: Option<(f64, f64)>,
}

impl Fabric {
    pub fn new(name: &str, color: [u8; 3], allowance: f64) -> Fabric {
        Fabric {
            name: name.to_string(),
            color,
            allowance,
            notes: String::new(),
            kind: CanvasKind::Meters,
            roll_width: 150.0,
            length: 100.0,
            paper: 0,
            landscape: false,
            paper_cols: 3,
            force: false,
            force_w: 150.0,
            force_l: 100.0,
            margin: 1.0,
            auto_flip: false,
            to_paper: false,
            last_m: None,
            last_yd: None,
        }
    }
    pub fn is_paper(&self) -> bool {
        !self.force && self.kind == CanvasKind::Paper
    }
    /// A roll (or forced) fabric that also shows a paper copy of its pieces.
    pub fn has_preview(&self) -> bool {
        self.to_paper && !self.is_paper()
    }
    pub fn paper_name(&self) -> &'static str {
        PAPERS[self.paper.min(PAPERS.len() - 1)].0
    }
    /// Paper size as printed (cm).
    pub fn sheet(&self) -> (f64, f64) {
        let (_, w, h) = PAPERS[self.paper.min(PAPERS.len() - 1)];
        if self.landscape {
            (h, w)
        } else {
            (w, h)
        }
    }
    /// Printable part of one sheet: the tile the pattern is cut into.
    pub fn tile(&self) -> (f64, f64) {
        let (w, h) = self.sheet();
        ((w - 2.0 * PRINT_MARGIN).max(1.0), (h - 2.0 * PRINT_MARGIN).max(1.0))
    }
    /// Length step of the +/- buttons.
    pub fn step(&self) -> f64 {
        if self.kind == CanvasKind::Yards {
            HALF_YD
        } else {
            HALF_M
        }
    }
    fn roll(&self) -> (f64, f64) {
        if self.force {
            (self.force_w, self.force_l)
        } else {
            (self.roll_width, self.length)
        }
    }
    /// Switch between Meters / Yards / Paper, remembering the last roll size of each system.
    pub fn switch_kind(&mut self, kind: CanvasKind) {
        if kind == self.kind {
            return;
        }
        match self.kind {
            CanvasKind::Meters => self.last_m = Some((self.roll_width, self.length)),
            CanvasKind::Yards => self.last_yd = Some((self.roll_width, self.length)),
            CanvasKind::Paper => {}
        }
        self.kind = kind;
        match kind {
            CanvasKind::Meters => {
                let (w, l) = self.last_m.unwrap_or((150.0, 100.0));
                self.roll_width = w;
                self.length = l;
            }
            CanvasKind::Yards => {
                let (w, l) = self.last_yd.unwrap_or((60.0 * 2.54, 2.0 * HALF_YD));
                self.roll_width = w;
                self.length = l;
            }
            CanvasKind::Paper => {}
        }
    }
}

/// Where a fabric's pieces go on the pattern plane. x runs x0..x0+width; a fabric canvas runs
/// from its top edge y0 toward -y. A paper copy canvas (`up`) sits above its fabric: its
/// bottom edge is fixed and it grows upward.
#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    pub x0: f64,
    pub y0: f64,
    pub width: f64,
    pub length: f64,
    /// selvage margin on each side (0 on paper)
    pub margin: f64,
    /// printable tile size when the fabric is printed on paper
    pub tile: Option<(f64, f64)>,
    pub up: bool,
}

impl Canvas {
    /// Allowed area for cut lines: x range, lowest y and highest y (None = no limit).
    pub fn bounds(&self) -> (f64, f64, Option<f64>, Option<f64>) {
        if self.up {
            return (self.x0, self.x0 + self.width, Some(self.y0 - self.length), None);
        }
        match self.tile {
            Some(_) => (self.x0, self.x0 + self.width, None, Some(self.y0)),
            None => (self.x0 + self.margin, self.x0 + self.width - self.margin, Some(self.y0 - self.length), Some(self.y0)),
        }
    }
    pub fn cell_rect(&self, r: usize, c: usize) -> (V2, V2) {
        let (tw, th) = self.tile.unwrap_or((self.width, self.length));
        let x = self.x0 + c as f64 * tw;
        let y = self.y0 - r as f64 * th;
        ([x, y - th], [x + tw, y])
    }
}
/// One fabric of the project. The fabric list is the colour palette of the pieces and every

pub fn sheet_label(r: usize, c: usize) -> String {
    format!("{}{}", chain_label(r), c + 1)
}

pub fn piece_name(i: usize, isl: &Island) -> String {
    if isl.name.trim().is_empty() {
        format!("Piece {}", i + 1)
    } else {
        isl.name.clone()
    }
}

/// Angle that gives the smallest bounding box (2 degree steps).
fn best_angle(isl: &Island) -> f64 {
    let pts: Vec<V2> = isl
        .loops
        .iter()
        .flatten()
        .map(|&i| {
            let p = isl.uv[i];
            [if isl.mirror { -p[0] } else { p[0] }, p[1]]
        })
        .collect();
    let mut best = (f64::MAX, 0.0);
    let mut a = 0.0f64;
    while a < 180.0 {
        let (s, c) = a.to_radians().sin_cos();
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        for p in &pts {
            let x = c * p[0] - s * p[1];
            let y = s * p[0] + c * p[1];
            lo = [lo[0].min(x), lo[1].min(y)];
            hi = [hi[0].max(x), hi[1].max(y)];
        }
        let area = (hi[0] - lo[0]) * (hi[1] - lo[1]);
        if area < best.0 - 1e-9 {
            best = (area, a);
        }
        a += 2.0;
    }
    best.1.to_radians()
}

/// Seam allowance of a piece: its fabric's, else the layout default.
pub fn allow_of(isl: &Island, f: &FabricSettings) -> f64 {
    isl.allow.unwrap_or(f.allowance)
}

/// Cut lines (stitch line offset by the allowance) of a piece, in fabric coordinates.
pub fn cut_loops(isl: &Island, f: &FabricSettings) -> Vec<Vec<V2>> {
    let a = allow_of(isl, f);
    isl.world_loops()
        .into_iter()
        .map(|lp| {
            let lp: Vec<V2> = if isl.mirror { lp.into_iter().rev().collect() } else { lp };
            offset_loop(&lp, a)
        })
        .collect()
}

/// Bounding box of the cut line (what really takes room on the fabric).
pub fn cut_bbox(isl: &Island, f: &FabricSettings) -> (V2, V2) {
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for lp in cut_loops(isl, f) {
        for p in lp {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
    }
    if lo[0] > hi[0] {
        return isl.bbox_world();
    }
    (lo, hi)
}

/// Rotate a piece in place (about its centre) to an absolute angle.
pub fn set_angle_in_place(isl: &mut Island, angle: f64) {
    let (lo, hi) = isl.bbox_world();
    let c0 = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    isl.angle = angle;
    let (lo, hi) = isl.bbox_world();
    isl.offset[0] += c0[0] - (lo[0] + hi[0]) * 0.5;
    isl.offset[1] += c0[1] - (lo[1] + hi[1]) * 0.5;
}

/// Deepest point (as a positive length) reached by the cut lines of a fabric's pieces.
fn depth_of(islands: &[Island], f: &FabricSettings, k: usize, skip: Option<&[bool]>) -> f64 {
    let mut d = 0.0f64;
    for (i, isl) in islands.iter().enumerate() {
        if isl.fabric != k || skip.map(|s| s.get(i).copied().unwrap_or(false)).unwrap_or(false) {
            continue;
        }
        let (lo, _) = cut_bbox(isl, f);
        d = d.max(-lo[1]);
    }
    d
}

fn canvas_for(fb: &Fabric, k: usize, x0: f64, islands: &[Island], f: &FabricSettings) -> Canvas {
    if fb.is_paper() {
        let (tw, th) = fb.tile();
        let depth = depth_of(islands, f, k, None);
        let rows = ((depth / th).ceil() as usize).max(1);
        Canvas { x0, y0: 0.0, width: fb.paper_cols.max(1) as f64 * tw, length: rows as f64 * th, margin: 0.0, tile: Some((tw, th)), up: false }
    } else {
        let (w, l) = fb.roll();
        Canvas { x0, y0: 0.0, width: w.max(1.0), length: l.max(1.0), margin: fb.margin.max(0.0), tile: None, up: false }
    }
}

/// Room a fabric takes sideways: its canvas, or its paper copy when that is wider.
fn span_of(fb: &Fabric, c: &Canvas) -> f64 {
    if fb.has_preview() {
        c.width.max(fb.paper_cols.max(1) as f64 * fb.tile().0)
    } else {
        c.width
    }
}

/// The canvases of all fabrics, side by side.
pub fn canvases(fabrics: &[Fabric], f: &FabricSettings, islands: &[Island]) -> Vec<Canvas> {
    let mut x0 = 0.0;
    let mut out = Vec::with_capacity(fabrics.len());
    for (k, fb) in fabrics.iter().enumerate() {
        let c = canvas_for(fb, k, x0, islands, f);
        x0 = c.x0 + span_of(fb, &c) + CANVAS_GAP;
        out.push(c);
    }
    out
}

/// Turn a piece for packing (its own direction, else the layout rule).
fn orient_for_pack(isl: &mut Island, f: &FabricSettings, usable: Option<f64>) {
    isl.offset = [0.0, 0.0];
    if let Some(d) = isl.dir {
        isl.angle = d.to_radians();
        return;
    }
    isl.angle = match f.orient {
        Orient::BestFit => best_angle(isl),
        Orient::KeepGrain => 0.0,
    };
    let (lo, hi) = cut_bbox(isl, f);
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    let too_wide = usable.map(|u| w + f.gap > u).unwrap_or(false);
    if (f.orient == Orient::BestFit && w > h) || too_wide {
        isl.angle += std::f64::consts::FRAC_PI_2;
    }
}

/// Move a piece so its cut box starts at (left, top).
fn place(isl: &mut Island, f: &FabricSettings, left: f64, top: f64) {
    let (lo, hi) = cut_bbox(isl, f);
    isl.offset[0] += left - lo[0];
    isl.offset[1] += top - hi[1];
}

/// Pack every fabric's pieces on its own canvas. `only` packs just those pieces (the others
/// of the same fabric stay where they are). Roll lengths grow in half yard / half metre steps
/// when the pieces need more; printed fabrics get a sheet layout. Returns the new canvases.
pub fn pack(islands: &mut [Island], f: &FabricSettings, fabrics: &mut [Fabric], old: &[Canvas], only: Option<&[bool]>) -> Vec<Canvas> {
    let half_gap = f.gap * 0.5;
    let mut x0 = 0.0;
    let mut out = Vec::with_capacity(fabrics.len());
    for k in 0..fabrics.len() {
        let in_pack = |i: usize, isl: &Island| isl.fabric == k && only.map(|s| s.get(i).copied().unwrap_or(false)).unwrap_or(true);
        let ids: Vec<usize> = islands.iter().enumerate().filter(|(i, isl)| in_pack(*i, isl)).map(|(i, _)| i).collect();
        // pieces kept in place (and paper copies) follow their canvas when it moves sideways
        let old_x0 = old.get(k).map(|c| c.x0).unwrap_or(x0);
        let dx = x0 - old_x0;
        if dx.abs() > 1e-9 {
            for (i, isl) in islands.iter_mut().enumerate() {
                if isl.fabric == k {
                    if !ids.contains(&i) {
                        isl.offset[0] += dx;
                    }
                    if let Some((_, o)) = isl.paper.as_mut() {
                        o[0] += dx;
                    }
                }
            }
        }
        let fixed: Vec<usize> = (0..islands.len()).filter(|&i| islands[i].fabric == k && !ids.contains(&i)).collect();
        let kept_any = !fixed.is_empty();
        let fb = fabrics[k].clone();
        if fb.is_paper() {
            if !ids.is_empty() {
                let min_cols = if kept_any { fb.paper_cols } else { 1 };
                fabrics[k].paper_cols = pack_sheets(islands, f, fb.tile(), &ids, &fixed, x0, 0.0, false, min_cols);
            }
        } else {
            let mask: Vec<bool> = (0..islands.len()).map(|i| ids.contains(&i)).collect();
            let start_depth = if kept_any { depth_of(islands, f, k, Some(&mask)) + half_gap } else { 0.0 };
            let (w, _) = fb.roll();
            let margin = fb.margin.max(0.0);
            let usable = (w - 2.0 * margin).max(1.0);
            for &i in &ids {
                orient_for_pack(&mut islands[i], f, Some(usable));
            }
            let mut order = ids.clone();
            let heights: Vec<f64> = islands.iter().map(|isl| {
                let (lo, hi) = cut_bbox(isl, f);
                hi[1] - lo[1]
            }).collect();
            order.sort_by(|&a, &b| heights[b].partial_cmp(&heights[a]).unwrap());
            let left = x0 + margin;
            let mut x = left;
            let mut row_top = -start_depth;
            let mut row_h = 0.0f64;
            for &i in &order {
                let (lo, hi) = cut_bbox(&islands[i], f);
                let w = hi[0] - lo[0] + f.gap;
                let h = hi[1] - lo[1] + f.gap;
                if x + w > left + usable + 1e-9 && x > left + 1e-9 {
                    row_top -= row_h;
                    x = left;
                    row_h = 0.0;
                }
                place(&mut islands[i], f, x + half_gap, row_top - half_gap);
                x += w;
                row_h = row_h.max(h);
            }
            if !fb.force {
                let need = depth_of(islands, f, k, None) + half_gap;
                if need > fabrics[k].length + 1e-6 {
                    let step = fb.step();
                    fabrics[k].length = (need / step).ceil() * step;
                }
            }
        }
        let c = canvas_for(&fabrics[k], k, x0, islands, f);
        x0 = c.x0 + span_of(&fabrics[k], &c) + CANVAS_GAP;
        out.push(c);
    }
    out
}

/// Lay pieces out on a grid of printer sheets using as few sheets as possible: every piece
/// tries each free spot next to the sheet edges and the pieces already laid, and takes the one
/// that adds the fewest new sheets (then the one cut into the fewest parts, then the highest).
/// Several column counts are tried. Positions are measured from an anchor edge: down from it
/// (a printed fabric) or up from it (the paper copy above a roll). `fixed` pieces stay put.
/// Returns the number of sheet columns.
#[allow(clippy::too_many_arguments)]
fn pack_sheets(islands: &mut [Island], f: &FabricSettings, tile: (f64, f64), ids: &[usize], fixed: &[usize], x0: f64, anchor: f64, up: bool, min_cols: usize) -> usize {
    type B = (f64, f64, f64, f64); // x0, depth0, x1, depth1
    let (tw, th) = tile;
    let gap = f.gap.max(0.0);
    let hg = gap * 0.5;
    let to_pack = |lo: V2, hi: V2| -> B {
        if up {
            (lo[0] - x0, lo[1] - anchor, hi[0] - x0, hi[1] - anchor)
        } else {
            (lo[0] - x0, anchor - hi[1], hi[0] - x0, anchor - lo[1])
        }
    };
    struct Item {
        i: usize,
        vars: Vec<(f64, f64, f64)>, // angle, w, h
    }
    let mut items: Vec<Item> = Vec::new();
    for &i in ids {
        orient_for_pack(&mut islands[i], f, None);
        let a0 = islands[i].angle;
        let mut angles = vec![a0];
        if islands[i].dir.is_none() && f.orient == Orient::BestFit {
            angles.push(a0 + std::f64::consts::FRAC_PI_2);
        }
        let vars = angles
            .into_iter()
            .map(|a| {
                islands[i].angle = a;
                let (lo, hi) = cut_bbox(&islands[i], f);
                (a, hi[0] - lo[0], hi[1] - lo[1])
            })
            .collect();
        islands[i].angle = a0;
        items.push(Item { i, vars });
    }
    let area = |it: &Item| it.vars[0].1 * it.vars[0].2;
    items.sort_by(|a, b| area(b).partial_cmp(&area(a)).unwrap());
    let fixed_boxes: Vec<B> = fixed
        .iter()
        .map(|&i| {
            let (lo, hi) = cut_bbox(&islands[i], f);
            to_pack(lo, hi)
        })
        .collect();
    let cells_of = |b: &B| -> (i64, i64, i64, i64) {
        (
            (b.0 / tw).floor().max(0.0) as i64,
            ((b.2 - 1e-6) / tw).floor().max(0.0) as i64,
            (b.1 / th).floor().max(0.0) as i64,
            ((b.3 - 1e-6) / th).floor().max(0.0) as i64,
        )
    };
    let widest = items
        .iter()
        .map(|it| it.vars.iter().map(|v| ((v.1 + gap) / tw).ceil().max(1.0) as usize).min().unwrap_or(1))
        .max()
        .unwrap_or(1);
    let fixed_cols = fixed_boxes.iter().map(|b| (b.2 / tw).ceil().max(1.0) as usize).max().unwrap_or(1);
    let total: f64 = items.iter().map(area).sum::<f64>() + fixed_boxes.iter().map(|b| (b.2 - b.0) * (b.3 - b.1)).sum::<f64>();
    let est = ((total / (tw * th)).sqrt().ceil() as usize).max(1);
    let lo_c = widest.max(min_cols).max(fixed_cols).max(1);
    let hi_c = lo_c.max(est + 1).min(lo_c + 4);

    // one trial: (sheets used, rows used, placements (item, angle, x, depth))
    let simulate = |cols: usize| -> (usize, i64, Vec<(usize, f64, f64, f64)>) {
        let width = cols as f64 * tw;
        let mut placed: Vec<B> = fixed_boxes.clone();
        let mut covered: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();
        for b in &fixed_boxes {
            let (c0, c1, r0, r1) = cells_of(b);
            for r in r0..=r1 {
                for c in c0..=c1 {
                    covered.insert((r, c));
                }
            }
        }
        let mut out = Vec::with_capacity(items.len());
        for (n, it) in items.iter().enumerate() {
            let max_r = covered.iter().map(|c| c.0).max().unwrap_or(-1);
            let mut best: Option<((usize, usize, i64, f64, f64), (f64, f64, f64, f64, f64))> = None;
            for &(a, w, h) in &it.vars {
                let mut xs = vec![hg];
                for c in 0..cols {
                    xs.push(c as f64 * tw + hg);
                    xs.push((c + 1) as f64 * tw - w - hg);
                }
                let rows_lim = max_r + (h / th).ceil() as i64 + 1;
                let mut ds = vec![hg];
                for r in 0..=rows_lim.max(0) {
                    ds.push(r as f64 * th + hg);
                    ds.push((r + 1) as f64 * th - h - hg);
                }
                for b in &placed {
                    xs.push(b.2 + gap);
                    ds.push(b.3 + gap);
                }
                for &x in &xs {
                    if x < -1e-9 || x + w > width + 1e-9 {
                        continue;
                    }
                    for &d in &ds {
                        if d < -1e-9 {
                            continue;
                        }
                        let bx = (x, d, x + w, d + h);
                        if placed.iter().any(|p| bx.0 < p.2 + gap - 1e-9 && p.0 < bx.2 + gap - 1e-9 && bx.1 < p.3 + gap - 1e-9 && p.1 < bx.3 + gap - 1e-9) {
                            continue;
                        }
                        let (c0, c1, r0, r1) = cells_of(&bx);
                        let mut new = 0usize;
                        for r in r0..=r1 {
                            for c in c0..=c1 {
                                if !covered.contains(&(r, c)) {
                                    new += 1;
                                }
                            }
                        }
                        let own = ((c1 - c0 + 1) * (r1 - r0 + 1)) as usize;
                        let key = (new, own, r1, d + h, x);
                        let better = match &best {
                            None => true,
                            Some((k, _)) => key.partial_cmp(k) == Some(std::cmp::Ordering::Less),
                        };
                        if better {
                            best = Some((key, (a, x, d, w, h)));
                        }
                    }
                }
            }
            let (a, x, d, w, h) = match best {
                Some((_, v)) => v,
                None => {
                    // nothing fits beside the others: start below everything
                    let (a, w, h) = it.vars[0];
                    let d = placed.iter().map(|b| b.3 + gap).fold(hg, f64::max);
                    (a, hg, d, w, h)
                }
            };
            let bx = (x, d, x + w, d + h);
            let (c0, c1, r0, r1) = cells_of(&bx);
            for r in r0..=r1 {
                for c in c0..=c1 {
                    covered.insert((r, c));
                }
            }
            placed.push(bx);
            out.push((n, a, x, d));
        }
        let rows = covered.iter().map(|c| c.0).max().unwrap_or(0) + 1;
        (covered.len(), rows, out)
    };
    let mut best: Option<((usize, i64, usize), usize, Vec<(usize, f64, f64, f64)>)> = None;
    for cols in lo_c..=hi_c {
        let (cells, rows, out) = simulate(cols);
        let key = (cells, rows * cols as i64, cols);
        if best.as_ref().map(|b| key < b.0).unwrap_or(true) {
            best = Some((key, cols, out));
        }
    }
    let Some((_, cols, out)) = best else { return lo_c };
    for (n, a, x, d) in out {
        let i = items[n].i;
        islands[i].angle = a;
        islands[i].offset = [0.0, 0.0];
        let (lo, hi) = cut_bbox(&islands[i], f);
        let h = hi[1] - lo[1];
        let top = if up { anchor + d + h } else { anchor - d };
        place(&mut islands[i], f, x0 + x, top);
    }
    cols
}

// ------------------------------------------------------------------ paper copy of a roll fabric

/// The paper copy of a piece: same shape, its own place on the printer sheets.
pub fn copy_of(isl: &Island) -> Option<Island> {
    let (a, o) = isl.paper?;
    let mut c = isl.clone();
    c.angle = a;
    c.offset = o;
    Some(c)
}

/// Paper copies of the pieces of fabrics that show one: (piece index, copy).
pub fn copies(islands: &[Island], fabrics: &[Fabric]) -> Vec<(usize, Island)> {
    islands
        .iter()
        .enumerate()
        .filter(|(_, isl)| fabrics.get(isl.fabric).map(|f| f.has_preview()).unwrap_or(false))
        .filter_map(|(i, isl)| copy_of(isl).map(|c| (i, c)))
        .collect()
}

/// The sheets above each fabric that has a paper copy (bottom-left corner over the fabric's
/// top-left corner). None for the other fabrics.
pub fn preview_canvases(fabrics: &[Fabric], f: &FabricSettings, canvases: &[Canvas], islands: &[Island]) -> Vec<Option<Canvas>> {
    fabrics
        .iter()
        .enumerate()
        .map(|(k, fb)| {
            if !fb.has_preview() {
                return None;
            }
            let cv = canvases.get(k)?;
            let (tw, th) = fb.tile();
            let anchor = cv.y0 + PREVIEW_GAP;
            let mut top = anchor;
            for isl in islands.iter().filter(|i| i.fabric == k) {
                if let Some(c) = copy_of(isl) {
                    top = top.max(cut_bbox(&c, f).1[1]);
                }
            }
            let rows = (((top - anchor) / th - 1e-6).ceil() as usize).max(1);
            Some(Canvas {
                x0: cv.x0,
                y0: anchor + rows as f64 * th,
                width: fb.paper_cols.max(1) as f64 * tw,
                length: rows as f64 * th,
                margin: 0.0,
                tile: Some((tw, th)),
                up: true,
            })
        })
        .collect()
}

/// Lay out the paper copies of one fabric's pieces. `only_missing` keeps copies already placed.
pub fn pack_copies(islands: &mut [Island], f: &FabricSettings, fabrics: &mut [Fabric], canvases: &[Canvas], k: usize, only_missing: bool) {
    let Some(fb) = fabrics.get(k).cloned() else { return };
    let Some(cv) = canvases.get(k) else { return };
    if !fb.has_preview() {
        return;
    }
    let ids: Vec<usize> = (0..islands.len()).filter(|&i| islands[i].fabric == k && (!only_missing || islands[i].paper.is_none())).collect();
    if ids.is_empty() {
        return;
    }
    let fixed: Vec<usize> = (0..islands.len()).filter(|&i| islands[i].fabric == k && !ids.contains(&i)).collect();
    let all: Vec<usize> = ids.iter().chain(fixed.iter()).copied().collect();
    let mut tmp: Vec<Island> = all.iter().map(|&i| copy_of(&islands[i]).unwrap_or_else(|| islands[i].clone())).collect();
    let ids_t: Vec<usize> = (0..ids.len()).collect();
    let fixed_t: Vec<usize> = (ids.len()..all.len()).collect();
    let min_cols = if fixed.is_empty() { 1 } else { fb.paper_cols };
    fabrics[k].paper_cols = pack_sheets(&mut tmp, f, fb.tile(), &ids_t, &fixed_t, cv.x0, cv.y0 + PREVIEW_GAP, true, min_cols);
    for (t, &i) in ids.iter().enumerate() {
        islands[i].paper = Some((tmp[t].angle, tmp[t].offset));
    }
}

/// Keep a piece's cut line inside its canvas.
pub fn clamp_to_fabric(isl: &mut Island, f: &FabricSettings, canvases: &[Canvas]) {
    let Some(cv) = canvases.get(isl.fabric) else { return };
    let (x0, x1, ymin, ymax) = cv.bounds();
    let (lo, hi) = cut_bbox(isl, f);
    let mut dx = 0.0;
    if hi[0] - lo[0] <= x1 - x0 {
        if lo[0] < x0 {
            dx = x0 - lo[0];
        } else if hi[0] > x1 {
            dx = x1 - hi[0];
        }
    } else {
        dx = x0 - lo[0];
    }
    let mut dy = 0.0;
    if let Some(ym) = ymax {
        if hi[1] > ym {
            dy = ym - hi[1];
        }
    }
    if let Some(yl) = ymin {
        let fits = ymax.map(|ym| hi[1] - lo[1] <= ym - yl).unwrap_or(true);
        if lo[1] + dy < yl && fits {
            dy = yl - lo[1];
        }
    }
    isl.offset[0] += dx;
    isl.offset[1] += dy;
}
/// Deepest point (as a positive length) reached by the cut lines of a fabric's pieces.

fn seg_cross(a: V2, b: V2, c: V2, d: V2) -> bool {
    let o = |p: V2, q: V2, r: V2| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2, d3, d4) = (o(a, b, c), o(a, b, d), o(c, d, a), o(c, d, b));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

fn point_in(lp: &[V2], p: V2) -> bool {
    let mut inside = false;
    let n = lp.len();
    for i in 0..n {
        let (a, b) = (lp[i], lp[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
    }
    inside
}

fn loops_overlap(oa: &[V2], ob: &[V2]) -> bool {
    if oa.is_empty() || ob.is_empty() {
        return false;
    }
    if point_in(oa, ob[0]) || point_in(ob, oa[0]) {
        return true;
    }
    for i in 0..oa.len() {
        let (p, q) = (oa[i], oa[(i + 1) % oa.len()]);
        for j in 0..ob.len() {
            if seg_cross(p, q, ob[j], ob[(j + 1) % ob.len()]) {
                return true;
            }
        }
    }
    false
}

/// After a piece was moved by hand: keep it on its canvas and, if its cut line touches
/// another piece, slide it to the nearest free spot (spiral search).
pub fn settle_piece(islands: &mut [Island], f: &FabricSettings, canvases: &[Canvas], i: usize) -> bool {
    clamp_to_fabric(&mut islands[i], f, canvases);
    let Some(cv) = canvases.get(islands[i].fabric) else { return false };
    let (bx0, bx1, ymin, ymax) = cv.bounds();
    let others: Vec<(V2, V2, Vec<V2>)> = islands
        .iter()
        .enumerate()
        .filter(|&(j, _)| j != i)
        .filter_map(|(_, o)| {
            let (lo, hi) = cut_bbox(o, f);
            cut_loops(o, f).into_iter().next().map(|l| (lo, hi, l))
        })
        .collect();
    let base_loop = match cut_loops(&islands[i], f).into_iter().next() {
        Some(l) => l,
        None => return false,
    };
    let (blo, bhi) = cut_bbox(&islands[i], f);
    let gap = f.gap.max(0.0);
    let hits = |d: V2| -> bool {
        let lo = [blo[0] + d[0] - gap * 0.5, blo[1] + d[1] - gap * 0.5];
        let hi = [bhi[0] + d[0] + gap * 0.5, bhi[1] + d[1] + gap * 0.5];
        if blo[0] + d[0] < bx0 - 1e-6 || bhi[0] + d[0] > bx1 + 1e-6 || ymax.map(|y| bhi[1] + d[1] > y + 1e-6).unwrap_or(false) || ymin.map(|y| blo[1] + d[1] < y - 1e-6).unwrap_or(false) {
            return true;
        }
        let mut moved: Option<Vec<V2>> = None;
        for (olo, ohi, ol) in &others {
            if lo[0] > ohi[0] || olo[0] > hi[0] || lo[1] > ohi[1] || olo[1] > hi[1] {
                continue;
            }
            let m = moved.get_or_insert_with(|| base_loop.iter().map(|p| [p[0] + d[0], p[1] + d[1]]).collect());
            if loops_overlap(m, ol) {
                return true;
            }
        }
        false
    };
    if !hits([0.0, 0.0]) {
        return false;
    }
    let size = (bhi[0] - blo[0]).max(bhi[1] - blo[1]).max(1.0);
    let step = (size / 20.0).max(0.5);
    for ring in 1..400 {
        let r = ring as f64 * step;
        let n = (8 * ring).min(96);
        for k in 0..n {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            let d = [r * a.cos(), r * a.sin()];
            if !hits(d) {
                islands[i].offset[0] += d[0];
                islands[i].offset[1] += d[1];
                return true;
            }
        }
    }
    false
}

/// Put a piece at the bottom of its fabric's canvas (used when it changes fabric).
pub fn drop_into_canvas(islands: &mut [Island], f: &FabricSettings, canvases: &[Canvas], i: usize) {
    let k = islands[i].fabric;
    let Some(cv) = canvases.get(k) else { return };
    let mask: Vec<bool> = (0..islands.len()).map(|j| j == i).collect();
    let depth = depth_of(islands, f, k, Some(&mask));
    let left = cv.bounds().0;
    let top = if depth > 0.0 { -depth - f.gap } else { -f.gap * 0.5 };
    place(&mut islands[i], f, left + f.gap * 0.5, top);
}

/// Pairs of pieces whose cut lines overlap, and pieces whose cut line leaves its canvas.
pub fn check_layout(islands: &[Island], f: &FabricSettings, canvases: &[Canvas]) -> (Vec<(usize, usize)>, Vec<usize>) {
    let cuts: Vec<Vec<Vec<V2>>> = islands.iter().map(|i| cut_loops(i, f)).collect();
    let boxes: Vec<(V2, V2)> = islands.iter().map(|i| cut_bbox(i, f)).collect();
    let mut pairs = Vec::new();
    for a in 0..islands.len() {
        for b in a + 1..islands.len() {
            let (la, ha) = boxes[a];
            let (lb, hb) = boxes[b];
            if la[0] > hb[0] || lb[0] > ha[0] || la[1] > hb[1] || lb[1] > ha[1] {
                continue;
            }
            let (Some(oa), Some(ob)) = (cuts[a].first(), cuts[b].first()) else { continue };
            if loops_overlap(oa, ob) {
                pairs.push((a, b));
            }
        }
    }
    let outside = (0..islands.len())
        .filter(|&i| {
            let Some(cv) = canvases.get(islands[i].fabric) else { return false };
            let (x0, x1, ymin, ymax) = cv.bounds();
            let (lo, hi) = boxes[i];
            lo[0] < x0 - 1e-6 || hi[0] > x1 + 1e-6 || ymax.map(|y| hi[1] > y + 1e-6).unwrap_or(false) || ymin.map(|y| lo[1] < y - 1e-6).unwrap_or(false)
        })
        .collect();
    (pairs, outside)
}

// ------------------------------------------------------------------ printing on paper

/// Sheets of a printed fabric that hold part of a piece (row, column), sorted.
pub fn paper_cells(islands: &[Island], f: &FabricSettings, cv: &Canvas, k: usize) -> Vec<(usize, usize)> {
    let Some((tw, th)) = cv.tile else { return Vec::new() };
    let mut cells: Vec<(usize, usize)> = Vec::new();
    for isl in islands.iter().filter(|i| i.fabric == k) {
        let Some(lp) = cut_loops(isl, f).into_iter().next() else { continue };
        let (lo, hi) = cut_bbox(isl, f);
        let c0 = ((lo[0] - cv.x0) / tw).floor().max(0.0) as usize;
        let c1 = ((hi[0] - cv.x0) / tw).floor().max(0.0) as usize;
        let r0 = ((cv.y0 - hi[1]) / th).floor().max(0.0) as usize;
        let r1 = ((cv.y0 - lo[1]) / th).floor().max(0.0) as usize;
        for r in r0..=r1 {
            for c in c0..=c1 {
                let (a, b) = cv.cell_rect(r, c);
                let corners = [a, [b[0], a[1]], b, [a[0], b[1]]];
                let hit = lp.iter().any(|p| p[0] >= a[0] && p[0] <= b[0] && p[1] >= a[1] && p[1] <= b[1])
                    || corners.iter().any(|q| point_in(&lp, *q))
                    || (0..lp.len()).any(|j| {
                        let (p, q) = (lp[j], lp[(j + 1) % lp.len()]);
                        (0..4).any(|s| seg_cross(p, q, corners[s], corners[(s + 1) % 4]))
                    });
                if hit && !cells.contains(&(r, c)) {
                    cells.push((r, c));
                }
            }
        }
    }
    if cells.is_empty() {
        cells.push((0, 0));
    }
    cells.sort();
    cells
}

/// Where a printed piece crosses from one sheet to the next: the part of the sheet edge
/// inside the piece (a..b) and the sheets on each side (left/up first).
#[derive(Clone, Debug)]
pub struct Join {
    pub a: V2,
    pub b: V2,
    pub vertical: bool,
    pub near: String,
    pub far: String,
}

pub fn paper_joins(islands: &[Island], f: &FabricSettings, cv: &Canvas, k: usize) -> Vec<Join> {
    let Some((tw, th)) = cv.tile else { return Vec::new() };
    let mut out = Vec::new();
    for isl in islands.iter().filter(|i| i.fabric == k) {
        let Some(lp) = cut_loops(isl, f).into_iter().next() else { continue };
        let (lo, hi) = cut_bbox(isl, f);
        let n = lp.len();
        // vertical sheet edges
        let c0 = ((lo[0] - cv.x0) / tw).floor() as i64 + 1;
        let c1 = ((hi[0] - cv.x0) / tw).ceil() as i64 - 1;
        for c in c0.max(1)..=c1 {
            let x = cv.x0 + c as f64 * tw;
            let mut ys: Vec<f64> = Vec::new();
            for j in 0..n {
                let (p, q) = (lp[j], lp[(j + 1) % n]);
                if (p[0] - x) * (q[0] - x) < 0.0 {
                    ys.push(p[1] + (q[1] - p[1]) * (x - p[0]) / (q[0] - p[0]));
                }
            }
            ys.sort_by(|a, b| b.partial_cmp(a).unwrap());
            for pair in ys.chunks_exact(2) {
                let mid = (pair[0] + pair[1]) * 0.5;
                let r = ((cv.y0 - mid) / th).floor().max(0.0) as usize;
                out.push(Join {
                    a: [x, pair[0]],
                    b: [x, pair[1]],
                    vertical: true,
                    near: sheet_label(r, c as usize - 1),
                    far: sheet_label(r, c as usize),
                });
            }
        }
        // horizontal sheet edges
        let r0 = ((cv.y0 - hi[1]) / th).floor() as i64 + 1;
        let r1 = ((cv.y0 - lo[1]) / th).ceil() as i64 - 1;
        for r in r0.max(1)..=r1 {
            let y = cv.y0 - r as f64 * th;
            let mut xs: Vec<f64> = Vec::new();
            for j in 0..n {
                let (p, q) = (lp[j], lp[(j + 1) % n]);
                if (p[1] - y) * (q[1] - y) < 0.0 {
                    xs.push(p[0] + (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for pair in xs.chunks_exact(2) {
                let mid = (pair[0] + pair[1]) * 0.5;
                let c = ((mid - cv.x0) / tw).floor().max(0.0) as usize;
                out.push(Join {
                    a: [pair[0], y],
                    b: [pair[1], y],
                    vertical: false,
                    near: sheet_label(r as usize - 1, c),
                    far: sheet_label(r as usize, c),
                });
            }
        }
    }
    out
}

/// Offset a closed loop outward (material on the left, so outward is the right side).
/// Sharp outside corners are bevelled so the cut line never shoots far out.
pub fn offset_loop(pts: &[V2], d: f64) -> Vec<V2> {
    let n = pts.len();
    if n < 3 || d <= 0.0 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(n + 8);
    for i in 0..n {
        let p0 = pts[(i + n - 1) % n];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % n];
        let n0 = right_normal(p0, p1);
        let n1 = right_normal(p1, p2);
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

/// A run of seam edges between junctions; both of its sides get the same letter.
pub struct SeamChain {
    pub label: String,
    pub edges: Vec<usize>,
    pub length: f64,
}

pub fn chain_label(i: usize) -> String {
    let mut s = String::new();
    let mut n = i;
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s
}

pub fn seam_chains(m: &Mesh, seams: &[bool]) -> Vec<SeamChain> {
    let is_seam = |e: usize| seams[e] && m.edge_real[e] && m.edge_tris[e].len() == 2;
    let mut deg = vec![0usize; m.pos.len()];
    for e in 0..m.edges.len() {
        if is_seam(e) {
            deg[m.edges[e][0]] += 1;
            deg[m.edges[e][1]] += 1;
        }
    }
    let mut used = vec![false; m.edges.len()];
    let mut chains = Vec::new();
    let walk = |start_e: usize, used: &mut Vec<bool>| -> Vec<usize> {
        let mut out = vec![start_e];
        used[start_e] = true;
        for side in 0..2 {
            let mut v = m.edges[start_e][side];
            let mut e = start_e;
            while deg[v] == 2 {
                let nx = m.vert_edges[v].iter().copied().find(|&n| n != e && is_seam(n) && !used[n]);
                match nx {
                    Some(n) => {
                        used[n] = true;
                        if side == 0 {
                            out.insert(0, n);
                        } else {
                            out.push(n);
                        }
                        v = if m.edges[n][0] == v { m.edges[n][1] } else { m.edges[n][0] };
                        e = n;
                    }
                    None => break,
                }
            }
        }
        out
    };
    let mut starts: Vec<usize> = (0..m.edges.len()).filter(|&e| is_seam(e)).collect();
    starts.sort_by_key(|&e| {
        let [a, b] = m.edges[e];
        if deg[a] != 2 || deg[b] != 2 {
            0
        } else {
            1
        }
    });
    for e in starts {
        if used[e] {
            continue;
        }
        let edges = walk(e, &mut used);
        let length = edges.iter().map(|&x| m.edge_len(x)).sum();
        chains.push(SeamChain { label: String::new(), edges, length });
    }
    chains.sort_by(|a, b| b.length.partial_cmp(&a.length).unwrap());
    for (i, c) in chains.iter_mut().enumerate() {
        c.label = chain_label(i);
    }
    chains
}

/// Where to print a seam letter on a piece: position (world), inward normal, label.
pub struct Mark {
    pub island: usize,
    pub pos: V2,
    pub normal: V2,
    pub label: String,
}

pub fn seam_marks(islands: &[Island], chains: &[SeamChain]) -> Vec<Mark> {
    let mut edge_chain: HashMap<usize, usize> = HashMap::new();
    for (ci, c) in chains.iter().enumerate() {
        for &e in &c.edges {
            edge_chain.insert(e, ci);
        }
    }
    let mut out = Vec::new();
    for (ii, isl) in islands.iter().enumerate() {
        let mut by_chain: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
        for &(a, b, e) in &isl.bedges {
            if let Some(&ci) = edge_chain.get(&e) {
                by_chain.entry(ci).or_default().push((a, b));
            }
        }
        let mut keys: Vec<usize> = by_chain.keys().copied().collect();
        keys.sort();
        for ci in keys {
            for run in split_runs(&by_chain[&ci]) {
                let total: f64 = run.iter().map(|&(a, b)| dist2(isl.uv[a], isl.uv[b])).sum();
                let mut acc = 0.0;
                let mut pick = run[0];
                for &(a, b) in &run {
                    let l = dist2(isl.uv[a], isl.uv[b]);
                    if acc + l >= total * 0.5 {
                        pick = (a, b);
                        break;
                    }
                    acc += l;
                }
                let pa = isl.world_uv(pick.0);
                let pb = isl.world_uv(pick.1);
                let mid = [(pa[0] + pb[0]) * 0.5, (pa[1] + pb[1]) * 0.5];
                let rn = right_normal(pa, pb);
                let inward = if isl.mirror { rn } else { [-rn[0], -rn[1]] };
                out.push(Mark { island: ii, pos: mid, normal: inward, label: chains[ci].label.clone() });
            }
        }
    }
    out
}

/// Split a seam's segments on one piece into connected runs, each in walking order.
fn split_runs(segs: &[(usize, usize)]) -> Vec<Vec<(usize, usize)>> {
    let mut next: HashMap<usize, (usize, usize)> = HashMap::new();
    let mut has_in: std::collections::HashSet<usize> = Default::default();
    for &(a, b) in segs {
        next.insert(a, (a, b));
        has_in.insert(b);
    }
    let mut used: std::collections::HashSet<(usize, usize)> = Default::default();
    let mut runs = Vec::new();
    let mut starts: Vec<(usize, usize)> = segs.iter().copied().filter(|s| !has_in.contains(&s.0)).collect();
    starts.extend(segs.iter().copied());
    for s0 in starts {
        if used.contains(&s0) {
            continue;
        }
        let mut run = vec![s0];
        used.insert(s0);
        let mut cur = s0.1;
        while let Some(&s) = next.get(&cur) {
            if used.contains(&s) {
                break;
            }
            used.insert(s);
            run.push(s);
            cur = s.1;
        }
        runs.push(run);
    }
    runs
}

// ------------------------------------------------------------------ exports

/// SVG elements of every piece and seam mark, 1 user unit = 1 mm, y pointing down.
fn svg_body(islands: &[Island], marks: &[Mark], f: &FabricSettings, unit: Unit) -> String {
    let mut s = String::new();
    let tr = |p: V2| -> (f64, f64) { (p[0] * 10.0, -p[1] * 10.0) };
    for (i, isl) in islands.iter().enumerate() {
        let fill = match isl.color {
            Some(c) => format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]),
            None => "none".into(),
        };
        let _ = writeln!(s, r#"<g id="piece{}">"#, i + 1);
        for (k, lp) in isl.world_loops().into_iter().enumerate() {
            let lp: Vec<V2> = if isl.mirror { lp.into_iter().rev().collect() } else { lp };
            let cut = offset_loop(&lp, allow_of(isl, f));
            let _ = writeln!(
                s,
                r##"<path d="{}" fill="{}" fill-opacity="0.25" stroke="#000" stroke-width="0.6"/>"##,
                path_d(&cut, &tr),
                if k == 0 { fill.as_str() } else { "none" }
            );
            if allow_of(isl, f) > 0.0 {
                let _ = writeln!(s, r##"<path d="{}" fill="none" stroke="#c03020" stroke-width="0.4" stroke-dasharray="3 2"/>"##, path_d(&lp, &tr));
            }
        }
        let (lo, hi) = isl.bbox_world();
        let c = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        // grain line: parallel to the selvage (fabric length)
        let h = (hi[1] - lo[1]).max(1.0) * 0.3;
        let (x0, y0) = tr([c[0], c[1] - h]);
        let (x1, y1) = tr([c[0], c[1] + h]);
        let _ = writeln!(s, r##"<line x1="{x0:.2}" y1="{y0:.2}" x2="{x1:.2}" y2="{y1:.2}" stroke="#2050c0" stroke-width="0.5"/><circle cx="{x1:.2}" cy="{y1:.2}" r="1.5" fill="#2050c0"/>"##);
        let (tx, ty) = tr(c);
        let area = isl.area3d * unit_area(unit);
        let _ = writeln!(
            s,
            r##"<text x="{:.2}" y="{:.2}" font-family="sans-serif" font-size="8" fill="#222" text-anchor="middle">{}{}</text><text x="{:.2}" y="{:.2}" font-family="sans-serif" font-size="5" fill="#555" text-anchor="middle">{:.1} {}²</text>"##,
            tx + 4.0,
            ty,
            xml_escape(&piece_name(i, isl)),
            if isl.mirror { " (mirrored)" } else { "" },
            tx + 4.0,
            ty + 7.0,
            area,
            unit.label()
        );
        let _ = writeln!(s, "</g>");
    }
    for mk in marks {
        let ma = islands.get(mk.island).map(|i| allow_of(i, f)).unwrap_or(f.allowance);
        let (ax, ay) = tr(mk.pos);
        let (bx, by) = tr([mk.pos[0] - mk.normal[0] * ma, mk.pos[1] - mk.normal[1] * ma]);
        let (lx, ly) = tr([mk.pos[0] + mk.normal[0] * 1.2, mk.pos[1] + mk.normal[1] * 1.2]);
        let _ = writeln!(
            s,
            r##"<line x1="{ax:.2}" y1="{ay:.2}" x2="{bx:.2}" y2="{by:.2}" stroke="#000" stroke-width="0.6"/><text x="{lx:.2}" y="{:.2}" font-family="sans-serif" font-size="6" font-weight="bold" fill="#c03020" text-anchor="middle">{}</text>"##,
            ly + 2.0,
            xml_escape(&mk.label)
        );
    }
    s
}

/// Matching marks where a printed piece continues on the next sheet.
fn svg_joins(joins: &[Join]) -> String {
    let mut s = String::new();
    let diamond = |s: &mut String, x: f64, y: f64| {
        let _ = writeln!(s, r##"<polygon points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="#000"/>"##, x, y - 2.0, x + 2.0, y, x, y + 2.0, x - 2.0, y);
    };
    for j in joins {
        let (ax, ay) = (j.a[0] * 10.0, -j.a[1] * 10.0);
        let (bx, by) = (j.b[0] * 10.0, -j.b[1] * 10.0);
        diamond(&mut s, ax, ay);
        diamond(&mut s, bx, by);
        let (mx, my) = ((ax + bx) * 0.5, (ay + by) * 0.5);
        let t = |s: &mut String, x: f64, y: f64, anchor: &str, txt: String| {
            let _ = writeln!(s, r##"<text x="{x:.2}" y="{y:.2}" font-family="sans-serif" font-size="4.5" font-weight="bold" fill="#1a5fb4" text-anchor="{anchor}">{}</text>"##, xml_escape(&txt));
        };
        if j.vertical {
            t(&mut s, mx - 2.0, my, "end", format!("→ {}", j.far));
            t(&mut s, mx + 2.0, my, "start", format!("{} ←", j.near));
        } else {
            t(&mut s, mx, my - 2.0, "middle", format!("↓ {}", j.far));
            t(&mut s, mx, my + 5.5, "middle", format!("{} ↑", j.near));
        }
    }
    s
}

/// Whole layout at true size: every fabric's canvas side by side.
pub fn export_svg(islands: &[Island], marks: &[Mark], f: &FabricSettings, unit: Unit, title: &str, fabrics: &[Fabric], canvases: &[Canvas]) -> String {
    let w = canvases.last().map(|c| c.x0 + c.width).unwrap_or(150.0).max(1.0);
    let length = canvases.iter().map(|c| c.length).fold(1.0, f64::max);
    let mm = |v: f64| v * 10.0;
    let mut s = String::new();
    let _ = writeln!(s, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{:.1}mm" height="{:.1}mm" viewBox="0 0 {:.2} {:.2}">"#,
        mm(w),
        mm(length),
        mm(w),
        mm(length)
    );
    let _ = writeln!(s, "<title>{}</title>", xml_escape(title));
    for (k, cv) in canvases.iter().enumerate() {
        let name = fabrics.get(k).map(|f| f.name.as_str()).unwrap_or("");
        if cv.tile.is_some() {
            for (r, c) in paper_cells(islands, f, cv, k) {
                let (a, b) = cv.cell_rect(r, c);
                let _ = writeln!(
                    s,
                    r##"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="none" stroke="#999" stroke-width="0.4" stroke-dasharray="4 4"/><text x="{:.2}" y="{:.2}" font-family="sans-serif" font-size="5" fill="#999">{}</text>"##,
                    mm(a[0]),
                    mm(-b[1]),
                    mm(b[0] - a[0]),
                    mm(b[1] - a[1]),
                    mm(a[0]) + 2.0,
                    mm(-b[1]) + 6.0,
                    sheet_label(r, c)
                );
            }
            s.push_str(&svg_joins(&paper_joins(islands, f, cv, k)));
        } else {
            let _ = writeln!(
                s,
                r##"<rect x="{:.2}" y="0" width="{:.2}" height="{:.2}" fill="none" stroke="#999" stroke-width="0.5" stroke-dasharray="4 4"/>"##,
                mm(cv.x0),
                mm(cv.width),
                mm(cv.length)
            );
        }
        let _ = writeln!(s, r##"<text x="{:.2}" y="6" font-family="sans-serif" font-size="5" fill="#777">{}</text>"##, mm(cv.x0) + 2.0, xml_escape(name));
    }
    s.push_str(&svg_body(islands, marks, f, unit));
    let _ = writeln!(s, "</svg>");
    s
}

/// One SVG page per printer sheet of a fabric printed on paper, at true size.
/// Returns (sheet label, file text).
#[allow(clippy::too_many_arguments)]
pub fn export_sheets(islands: &[Island], marks: &[Mark], f: &FabricSettings, unit: Unit, title: &str, fabric: &Fabric, cv: &Canvas, k: usize) -> Vec<(String, String)> {
    let cells = paper_cells(islands, f, cv, k);
    let mut body = svg_body(islands, marks, f, unit);
    body.push_str(&svg_joins(&paper_joins(islands, f, cv, k)));
    let (pw, ph) = fabric.sheet();
    let m = PRINT_MARGIN * 10.0;
    let n = cells.len();
    cells
        .iter()
        .enumerate()
        .map(|(idx, &(r, c))| {
            let (a, b) = cv.cell_rect(r, c);
            let (x, y) = (a[0] * 10.0, -b[1] * 10.0);
            let (tw, th) = ((b[0] - a[0]) * 10.0, (b[1] - a[1]) * 10.0);
            let label = sheet_label(r, c);
            let mut s = String::new();
            let _ = writeln!(s, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
            let _ = writeln!(
                s,
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{:.1}mm" height="{:.1}mm" viewBox="{:.2} {:.2} {:.2} {:.2}">"#,
                pw * 10.0,
                ph * 10.0,
                x - m,
                y - m,
                pw * 10.0,
                ph * 10.0
            );
            let _ = writeln!(s, "<title>{} · {} · sheet {}</title>", xml_escape(title), xml_escape(&fabric.name), label);
            // trim line: cut the paper here and tape it to the neighbouring sheets
            let _ = writeln!(s, r##"<rect x="{x:.2}" y="{y:.2}" width="{tw:.2}" height="{th:.2}" fill="none" stroke="#888" stroke-width="0.3"/>"##);
            let _ = writeln!(
                s,
                r##"<text x="{:.2}" y="{:.2}" font-family="sans-serif" font-size="4" fill="#666">{} · sheet {} ({} of {}) · print at 100%</text>"##,
                x + 2.0,
                y + 5.0,
                xml_escape(&fabric.name),
                label,
                idx + 1,
                n
            );
            s.push_str(&body);
            let _ = writeln!(s, "</svg>");
            (label, s)
        })
        .collect()
}

fn unit_area(u: Unit) -> f64 {
    let k = 1.0 / u.to_cm();
    k * k
}

fn path_d(pts: &[V2], tr: &dyn Fn(V2) -> (f64, f64)) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        let (x, y) = tr(*p);
        let _ = write!(d, "{}{:.2},{:.2} ", if i == 0 { "M" } else { "L" }, x, y);
    }
    d.push('Z');
    d
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Boundaries as LWPOLYLINEs (CUT and STITCH layers), in the chosen unit.
pub fn export_dxf(islands: &[Island], f: &FabricSettings, unit: Unit) -> String {
    let k = 1.0 / unit.to_cm();
    let insunits = match unit {
        Unit::In => 1,
        Unit::Mm => 4,
        Unit::Cm => 5,
        Unit::M => 6,
    };
    let mut s = String::new();
    let _ = write!(s, "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n{}\n0\nENDSEC\n", insunits);
    s.push_str("0\nSECTION\n2\nENTITIES\n");
    for isl in islands {
        for lp in isl.world_loops() {
            let lp: Vec<V2> = if isl.mirror { lp.into_iter().rev().collect() } else { lp };
            let cut = offset_loop(&lp, allow_of(isl, f));
            for (layer, pts) in [("CUT", &cut), ("STITCH", &lp)] {
                if layer == "STITCH" && allow_of(isl, f) <= 0.0 {
                    continue;
                }
                let _ = write!(s, "0\nLWPOLYLINE\n8\n{}\n90\n{}\n70\n1\n", layer, pts.len());
                for p in pts.iter() {
                    let _ = write!(s, "10\n{:.4}\n20\n{:.4}\n", p[0] * k, p[1] * k);
                }
            }
        }
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}

/// The 3D model with the pattern as its UVs (fabric width = 1 UV unit), back in OBJ's Y-up.
pub fn export_obj(m: &Mesh, islands: &[Island], canvases: &[Canvas]) -> String {
    let width = canvases.last().map(|c| c.x0 + c.width).unwrap_or(150.0).max(1.0);
    let mut s = String::new();
    let _ = writeln!(s, "# pattern UVs: 1 UV unit = layout width ({:.1} cm)", width);
    for p in &m.pos {
        let _ = writeln!(s, "v {:.6} {:.6} {:.6}", p[0], p[2], -p[1]);
    }
    let mut base = 1;
    let mut faces = String::new();
    for isl in islands {
        for i in 0..isl.uv.len() {
            let w = isl.world_uv(i);
            let _ = writeln!(s, "vt {:.6} {:.6}", w[0] / width, 1.0 + w[1] / width);
        }
        for (lt, c) in isl.corner.iter().enumerate() {
            let t = m.tris[isl.tris[lt]];
            let _ = writeln!(faces, "f {}/{} {}/{} {}/{}", t[0] + 1, c[0] + base, t[1] + 1, c[1] + base, t[2] + 1, c[2] + base);
        }
        base += isl.uv.len();
    }
    s.push_str(&faces);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh;
    use crate::unfold::{self, FlatParams};

    fn tote() -> Vec<Island> {
        let (m, seams) = mesh::sample(mesh::Sample::ToteBag);
        let mut s = vec![false; m.edges.len()];
        for e in seams {
            s[e] = true;
        }
        let mut isl = unfold::build_islands(&m, &s);
        for i in isl.iter_mut() {
            unfold::flatten(&m, i, &FlatParams { iterations: 5, mix: 1.0 });
        }
        isl
    }

    fn settings() -> FabricSettings {
        FabricSettings { width: 150.0, margin: 1.0, allowance: 1.0, gap: 1.0, orient: Orient::KeepGrain, length: None }
    }

    #[test]
    fn paper_tiles_big_pieces_with_joins() {
        let mut isl = tote();
        let f = settings();
        let mut fb = Fabric::new("Paper", [200, 200, 200], 1.0);
        fb.kind = CanvasKind::Paper;
        let mut fabrics = vec![fb];
        let cv = pack(&mut isl, &f, &mut fabrics, &[], None);
        let (ov, out) = check_layout(&isl, &f, &cv);
        assert!(ov.is_empty(), "overlaps {ov:?}");
        assert!(out.is_empty(), "outside {out:?}");
        let cells = paper_cells(&isl, &f, &cv[0], 0);
        // 40 x 35 cm panels and a 110 cm gusset cannot fit on one A4 sheet
        assert!(cells.len() > 4, "{cells:?}");
        let joins = paper_joins(&isl, &f, &cv[0], 0);
        assert!(!joins.is_empty());
        for j in &joins {
            assert_ne!(j.near, j.far);
        }
        let pages = export_sheets(&isl, &[], &f, Unit::Cm, "t", &fabrics[0], &cv[0], 0);
        assert_eq!(pages.len(), cells.len());
        assert!(pages[0].1.contains("width=\"210.0mm\""));
    }

    /// A flat piece with the given outline (counter-clockwise), built from a tote piece.
    fn outline_piece(base: &Island, pts: &[V2]) -> Island {
        let mut isl = base.clone();
        isl.uv = pts.to_vec();
        isl.loops = vec![(0..pts.len()).collect()];
        isl.corner = (1..pts.len() - 1).map(|i| [0, i, i + 1]).collect();
        isl.angle = 0.0;
        isl.offset = [0.0, 0.0];
        isl.mirror = false;
        isl.dir = None;
        isl.fabric = 0;
        isl.allow = Some(1.0);
        isl
    }

    #[test]
    fn small_pieces_share_the_sheets_of_a_long_strip() {
        // a 58 x 8 cm strip and two small triangles on Letter paper: 3 sheets, not 5
        let base = tote().remove(0);
        let strip = outline_piece(&base, &[[0.0, 0.0], [58.0, 0.0], [58.0, 8.0], [0.0, 8.0]]);
        let tri = outline_piece(&base, &[[0.0, 0.0], [11.0, 0.0], [5.5, 13.0]]);
        let mut isl = vec![strip, tri.clone(), tri];
        let f = settings();
        let mut fb = Fabric::new("Paper", [200, 200, 200], 1.0);
        fb.kind = CanvasKind::Paper;
        fb.paper = 1; // Letter
        let mut fabrics = vec![fb];
        let cv = pack(&mut isl, &f, &mut fabrics, &[], None);
        let (ov, out) = check_layout(&isl, &f, &cv);
        assert!(ov.is_empty() && out.is_empty(), "{ov:?} {out:?}");
        let cells = paper_cells(&isl, &f, &cv[0], 0);
        assert_eq!(cells.len(), 3, "{cells:?}");
    }

    #[test]
    fn paper_copy_sits_above_its_fabric() {
        let mut isl = tote();
        let f = settings();
        let mut fb = Fabric::new("Roll", [1, 1, 1], 1.0);
        fb.to_paper = true;
        let mut fabrics = vec![fb];
        let cv = pack(&mut isl, &f, &mut fabrics, &[], None);
        pack_copies(&mut isl, &f, &mut fabrics, &cv, 0, false);
        let pv = preview_canvases(&fabrics, &f, &cv, &isl);
        let p = pv[0].clone().expect("paper copy canvas");
        assert!((p.x0 - cv[0].x0).abs() < 1e-9);
        assert!((p.y0 - p.length - PREVIEW_GAP).abs() < 1e-9, "bottom edge sits above the fabric");
        let cps: Vec<Island> = copies(&isl, &fabrics).into_iter().map(|c| c.1).collect();
        assert_eq!(cps.len(), isl.len());
        let cvs = vec![p];
        let (ov, out) = check_layout(&cps, &f, &cvs);
        assert!(ov.is_empty() && out.is_empty(), "{ov:?} {out:?}");
        // the copies did not move the pieces on the fabric
        let (ov, out) = check_layout(&isl, &f, &cv);
        assert!(ov.is_empty() && out.is_empty());
    }

    #[test]
    fn subdivision_keeps_points_and_splits_every_face() {
        let (m, seams) = mesh::sample(mesh::Sample::ToteBag);
        let (simple, ep) = m.subdivide(false);
        let quads: usize = m.polys.iter().map(|p| p.len()).sum();
        assert_eq!(simple.polys.len(), quads);
        assert!((simple.total_area() - m.total_area()).abs() < 1e-6 * m.total_area());
        for v in 0..m.pos.len() {
            assert_eq!(simple.pos[v], m.pos[v]);
        }
        // every seam edge has its middle point, joined to both ends in the new mesh
        for e in seams {
            let [a, b] = m.edges[e];
            let mid = ep[&(a.min(b), a.max(b))];
            assert!(simple.edge_id(a, mid).is_some() && simple.edge_id(mid, b).is_some());
        }
        let (smooth, _) = m.subdivide(true);
        assert_eq!(smooth.polys.len(), quads);
        let scaled = m.scaled([2.0, 2.0, 2.0], [0.0; 3]);
        assert!((scaled.total_area() - 4.0 * m.total_area()).abs() < 1e-6 * m.total_area());
    }

    #[test]
    fn meters_and_yards_remember_their_roll() {
        let mut fb = Fabric::new("A", [1, 1, 1], 1.0);
        fb.roll_width = 140.0;
        fb.length = 150.0;
        fb.switch_kind(CanvasKind::Yards);
        fb.length = 4.0 * HALF_YD;
        fb.switch_kind(CanvasKind::Meters);
        assert_eq!((fb.roll_width, fb.length), (140.0, 150.0));
        fb.switch_kind(CanvasKind::Yards);
        assert_eq!(fb.length, 4.0 * HALF_YD);
    }

    #[test]
    fn fabrics_get_side_by_side_canvases() {
        let mut isl = tote();
        let f = settings();
        isl[0].fabric = 1;
        let mut fabrics = vec![Fabric::new("A", [1, 1, 1], 1.0), Fabric::new("B", [2, 2, 2], 1.0)];
        fabrics[1].kind = CanvasKind::Yards;
        fabrics[1].roll_width = 45.0 * 2.54;
        fabrics[1].length = HALF_YD;
        let cv = pack(&mut isl, &f, &mut fabrics, &[], None);
        assert_eq!(cv.len(), 2);
        assert!((cv[1].x0 - (cv[0].width + CANVAS_GAP)).abs() < 1e-9);
        let (lo, _) = cut_bbox(&isl[0], &f);
        assert!(lo[0] >= cv[1].x0, "piece of fabric B sits on B's canvas");
        // the yardage grew in half-yard steps to hold the piece
        let steps = fabrics[1].length / HALF_YD;
        assert!((steps - steps.round()).abs() < 1e-9 && fabrics[1].length >= 35.0);
        let (ov, out) = check_layout(&isl, &f, &cv);
        assert!(ov.is_empty() && out.is_empty(), "{ov:?} {out:?}");
    }
}
