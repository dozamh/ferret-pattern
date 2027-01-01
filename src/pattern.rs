//! Fabric layout: one canvas per fabric (a roll, a forced piece of fabric or an array of
//! printer sheets), packing, seam allowance outlines, matching seam labels, overlap checks and
//! exports (SVG, per-sheet SVG, DXF, OBJ).

use crate::mesh::{Mesh, Unit};
use crate::nest::{self, Effort, Pose, Shape, Turns, HAIR};
use crate::unfold::{dist2, Island, V2};
use std::collections::HashMap;
use std::fmt::Write;
use crate::pdf::{Align, Page};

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
    /// the home printer: safe zones and calibration
    pub printer: Printer,
}

/// What a home printer can do: it cannot print up to the paper edge (safe zone on each side)
/// and may print a little too big or too small (calibration, measured on a test page).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Printer {
    /// unprintable border: top, right, bottom, left, cm
    pub margin: [f64; 4],
    /// correction applied when printing: 1.0 = as is; 1.02 when a 50 mm bar prints as 49 mm
    pub scale: [f64; 2],
}

impl Default for Printer {
    fn default() -> Self {
        Printer { margin: [PRINT_MARGIN; 4], scale: [1.0, 1.0] }
    }
}

/// Pile of a furry fabric (faux fur, minky, velvet): drawn as strands in the 3D preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pile {
    /// strand length, cm (0 = bare fabric)
    pub length: f64,
    /// how many strands, percent
    pub density: f64,
    /// 0 = smooth and straight, 100 = clumped and wavy
    pub structure: f64,
    /// how far the strands lie down along the fur direction, degrees from upright
    pub bend: f64,
}

impl Default for Pile {
    fn default() -> Self {
        Pile { length: 0.0, density: 75.0, structure: 0.0, bend: 45.0 }
    }
}

/// Pile presets: name and length in cm.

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
/// Default unprintable border of a home printer on each side of a sheet, cm.
pub const PRINT_MARGIN: f64 = 0.6;
/// Space between the canvases of two fabrics, cm.
pub const CANVAS_GAP: f64 = 20.0;
pub const HALF_M: f64 = 50.0;
pub const HALF_YD: f64 = 45.72;
/// Space between a fabric canvas and its paper copy above it, cm.
pub const PREVIEW_GAP: f64 = 30.0;

/// Seam allowance of relief seams on a new fabric, cm.
const RELIEF: f64 = 0.5;

/// One fabric of the project. The fabric list is the colour palette of the pieces and every
/// fabric has its own canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Fabric {
    pub name: String,
    pub color: [u8; 3],
    /// seam allowance used by pieces cut from this fabric, cm
    pub allowance: f64,
    /// seam allowance along relief seams, cm
    pub relief: f64,
    pub notes: String,
    pub kind: CanvasKind,
    /// roll width (meters / yards), cm
    pub roll_width: f64,
    /// length of fabric to buy (meters / yards), cm
    pub length: f64,
    /// packing made the roll longer: its length before and after. Forgotten when the length is
    /// changed by hand
    pub grown: Option<(f64, f64)>,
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
    /// pile (fur) of the fabric, for the 3D preview
    pub pile: Pile,
    /// from Ferret Fit: its name there, the same in every version ("" = made here)
    pub fit: String,
}

impl Fabric {
    /// Made here, and the same color as this one from Ferret Fit: no need for two of them. Foam
    /// (cut without seam allowance) is not cloth, and a fur is not a smooth fabric; a fabric with
    /// no pile set may be either.
    pub fn is_same_cloth(&self, new: &Fabric) -> bool {
        let cloth = self.kind != CanvasKind::Paper && self.allowance > 0.0 && new.allowance > 0.0 && !crate::fit::is_filling(&new.fit);
        self.fit.is_empty() && self.color == new.color && cloth && (self.pile.length == 0.0 || new.pile.length > 0.0)
    }
    pub fn new(name: &str, color: [u8; 3], allowance: f64) -> Fabric {
        Fabric {
            name: name.to_string(),
            color,
            allowance,
            relief: RELIEF.min(allowance),
            notes: String::new(),
            kind: CanvasKind::Meters,
            roll_width: 150.0,
            length: 100.0,
            grown: None,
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
            pile: Pile::default(),
            fit: String::new(),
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
    pub fn tile(&self, p: &Printer) -> (f64, f64) {
        let (w, h) = self.sheet();
        ((w - p.margin[1] - p.margin[3]).max(1.0), (h - p.margin[0] - p.margin[2]).max(1.0))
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

/// Seam allowance along one boundary half-edge of a piece: relief seams have their own.
pub fn allow_at(isl: &Island, f: &FabricSettings, a: usize, b: usize) -> f64 {
    if !isl.relief.is_empty() && isl.relief.binary_search(&(a, b)).is_ok() { isl.relief_allow } else { allow_of(isl, f) }
}

/// Whether a piece has seam allowance anywhere, so its cut line differs from its stitch line.
pub fn has_allow(isl: &Island, f: &FabricSettings) -> bool {
    allow_of(isl, f) > 0.0 || (!isl.relief.is_empty() && isl.relief_allow > 0.0)
}

/// (stitch line, cut line) of every loop of a piece, in fabric coordinates.
pub fn outlines(isl: &Island, f: &FabricSettings) -> Vec<(Vec<V2>, Vec<V2>)> {
    isl.loops
        .iter()
        .map(|l| {
            let n = l.len();
            let mut pts: Vec<V2> = l.iter().map(|&i| isl.world_uv(i)).collect();
            let mut d: Vec<f64> = (0..n).map(|i| allow_at(isl, f, l[i], l[(i + 1) % n])).collect();
            if isl.mirror {
                pts.reverse();
                // side i of the turned loop is side n - 2 - i of the old one
                d = (0..n).map(|i| d[(2 * n - 2 - i) % n]).collect();
            }
            let cut = offset_loop(&pts, &d);
            (pts, cut)
        })
        .collect()
}

/// Cut lines (stitch line offset by the allowance) of a piece, in fabric coordinates.
pub fn cut_loops(isl: &Island, f: &FabricSettings) -> Vec<Vec<V2>> {
    outlines(isl, f).into_iter().map(|o| o.1).collect()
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
        let (tw, th) = fb.tile(&f.printer);
        let depth = depth_of(islands, f, k, None);
        let rows = ((depth / th).ceil() as usize).max(1);
        Canvas { x0, y0: 0.0, width: fb.paper_cols.max(1) as f64 * tw, length: rows as f64 * th, margin: 0.0, tile: Some((tw, th)), up: false }
    } else {
        let (w, l) = fb.roll();
        Canvas { x0, y0: 0.0, width: w.max(1.0), length: l.max(1.0), margin: fb.margin.max(0.0), tile: None, up: false }
    }
}

/// Room a fabric takes sideways: its canvas, or its paper copy when that is wider.
fn span_of(fb: &Fabric, c: &Canvas, f: &FabricSettings) -> f64 {
    if fb.has_preview() {
        c.width.max(fb.paper_cols.max(1) as f64 * fb.tile(&f.printer).0)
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
        x0 = c.x0 + span_of(fb, &c, f) + CANVAS_GAP;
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

/// Length of roll the pieces of a fabric take, and how much of that stretch they fill (0..1).
pub fn used(islands: &[Island], f: &FabricSettings, canvases: &[Canvas], k: usize) -> (f64, f64) {
    let (mut d, mut area) = (0.0f64, 0.0);
    for isl in islands.iter().filter(|i| i.fabric == k) {
        d = d.max(-cut_bbox(isl, f).0[1]);
        area += solid_loops(isl, f).iter().map(|l| nest::signed_area(l)).sum::<f64>();
    }
    let w = canvases.get(k).map_or(1.0, |c| c.width - 2.0 * c.margin);
    (d, if d > 0.0 { area / (d * w) } else { 0.0 })
}

/// Move a piece so its cut box starts at (left, top).
fn place(isl: &mut Island, f: &FabricSettings, left: f64, top: f64) {
    let (lo, hi) = cut_bbox(isl, f);
    isl.offset[0] += left - lo[0];
    isl.offset[1] += top - hi[1];
}

/// Pack every fabric's pieces on its own canvas. `only` packs just those pieces (the others
/// of the same fabric stay where they are). Pinned pieces never move: the others are laid out
/// around them. Roll lengths grow in half yard / half metre steps
/// when the pieces need more; printed fabrics get a sheet layout. Returns the new canvases.
pub fn pack(islands: &mut [Island], f: &FabricSettings, fabrics: &mut [Fabric], old: &[Canvas], only: Option<&[bool]>) -> Vec<Canvas> {
    pack_with(islands, f, fabrics, old, only, &Effort::quick())
}

/// `pack`, looking for the tightest layout for as long as `eff` allows (shared by the fabrics).
/// The layout there is now stays when nothing shorter turns up.
pub fn pack_with(islands: &mut [Island], f: &FabricSettings, fabrics: &mut [Fabric], old: &[Canvas], only: Option<&[bool]>, eff: &Effort) -> Vec<Canvas> {
    let busy = (0..fabrics.len()).filter(|&k| islands.iter().enumerate().any(|(i, isl)| isl.fabric == k && !isl.pin && only.is_none_or(|s| s.get(i).copied().unwrap_or(false)))).count();
    let eff = &Effort { time: eff.time / busy.max(1) as u32, stop: eff.stop, note: eff.note };
    let mut x0 = 0.0;
    let mut out = Vec::with_capacity(fabrics.len());
    for k in 0..fabrics.len() {
        let in_pack = |i: usize, isl: &Island| isl.fabric == k && !isl.pin && only.map(|s| s.get(i).copied().unwrap_or(false)).unwrap_or(true);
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
                fabrics[k].paper_cols = pack_sheets(islands, f, fb.tile(&f.printer), &ids, &fixed, x0, 0.0, false, min_cols, eff);
            }
        } else {
            let (w, _) = fb.roll();
            let margin = fb.margin.max(0.0);
            pack_strip(islands, f, &ids, &fixed, x0 + margin, (w - 2.0 * margin).max(1.0), eff);
            if !fb.force {
                let need = depth_of(islands, f, k, None);
                // a length packing added earlier goes away when the pieces no longer need it
                let own = fb.grown.filter(|g| g.1 == fb.length).map_or(fb.length, |g| g.0);
                let step = fb.step();
                let length = if need > own + 1e-6 { ((need - 1e-6) / step).ceil() * step } else { own };
                fabrics[k].length = length;
                fabrics[k].grown = (length > own).then_some((own, length));
            }
        }
        let c = canvas_for(&fabrics[k], k, x0, islands, f);
        x0 = c.x0 + span_of(&fabrics[k], &c, f) + CANVAS_GAP;
        out.push(c);
    }
    out
}

/// The cut line of a piece and its holes that are big enough to lay another piece in.
pub fn solid_loops(isl: &Island, f: &FabricSettings) -> Vec<Vec<V2>> {
    outlines(isl, f)
        .into_iter()
        .enumerate()
        .filter(|(i, (_, cut))| {
            if *i == 0 {
                return true;
            }
            // a hole gets smaller by its allowance; small ones turn inside out
            let n = cut.len();
            nest::signed_area(cut) < -4.0
                && !(0..n).any(|a| (a + 2..n).any(|b| (a > 0 || b + 1 < n) && seg_cross(cut[a], cut[a + 1], cut[b], cut[(b + 1) % n])))
        })
        .map(|(_, (_, cut))| cut)
        .collect()
}

/// Between fabric coordinates and the strip the pieces are packed on: its left edge, the edge
/// it starts from, and the way it runs (-1: down the fabric, 1: up from the edge).
#[derive(Clone, Copy)]
struct Strip {
    x0: f64,
    y0: f64,
    way: f64,
}

impl Strip {
    fn shape(&self, isl: &Island, f: &FabricSettings, turns: Turns) -> Shape {
        let mut flat = isl.clone();
        (flat.angle, flat.offset) = (0.0, [0.0, 0.0]);
        let mut loops = solid_loops(&flat, f);
        if self.way < 0.0 {
            for lp in loops.iter_mut() {
                lp.reverse();
                lp.iter_mut().for_each(|p| p[1] = -p[1]);
            }
        }
        Shape::new(&loops, f.gap, turns)
    }
    fn pose(&self, isl: &Island) -> Pose {
        Pose { a: self.way * isl.angle, at: [isl.offset[0] - self.x0, self.way * (isl.offset[1] - self.y0)] }
    }
    fn put(&self, isl: &mut Island, p: &Pose) {
        isl.angle = self.way * p.a;
        isl.offset = [self.x0 + p.at[0], self.y0 + self.way * p.at[1]];
    }
    /// How a piece may turn: its own direction, upright, or any way.
    fn turns(&self, isl: &Island, f: &FabricSettings) -> Turns {
        match (isl.dir, f.orient) {
            (Some(d), _) => Turns::Only(vec![self.way * d.to_radians()]),
            (None, Orient::KeepGrain) => Turns::Only(vec![0.0]),
            (None, Orient::BestFit) => Turns::Free,
        }
    }
}

/// How many pairs of these pieces overlap, or none.
fn any_overlap(islands: &[Island], f: &FabricSettings, ids: &[usize]) -> bool {
    let cuts: Vec<Vec<Vec<V2>>> = ids.iter().map(|&i| solid_loops(&islands[i], f)).collect();
    (0..ids.len()).any(|a| (a + 1..ids.len()).any(|b| shapes_overlap(&cuts[a], &cuts[b])))
}

/// Lay pieces on a roll `usable` wide around the `fixed` ones, as tight as they go.
fn pack_strip(islands: &mut [Island], f: &FabricSettings, ids: &[usize], fixed: &[usize], left: f64, usable: f64, eff: &Effort) {
    let st = Strip { x0: left, y0: 0.0, way: -1.0 };
    let mut shapes: Vec<Shape> = Vec::new();
    let (mut fit, mut wide): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    for &i in ids {
        let mut s = st.shape(&islands[i], f, st.turns(&islands[i], f));
        if !s.fits(usable) && islands[i].dir.is_none() {
            s = st.shape(&islands[i], f, Turns::Only(vec![std::f64::consts::FRAC_PI_2, 0.0]));
        }
        if s.fits(usable) {
            shapes.push(s);
            fit.push(i);
        } else {
            wide.push(i);
        }
    }
    let still: Vec<(Shape, Pose)> = fixed.iter().map(|&i| (st.shape(&islands[i], f, Turns::Only(vec![0.0])), st.pose(&islands[i]))).collect();
    let depth = |isl: &[Island]| fit.iter().map(|&i| -cut_bbox(&isl[i], f).0[1]).fold(0.0, f64::max);
    // where the pieces lie now, if that is a layout the settings allow
    let now: Vec<Pose> = fit.iter().map(|&i| st.pose(&islands[i])).collect();
    let good = fit.iter().zip(&now).all(|(&i, p)| {
        let (lo, hi) = cut_bbox(&islands[i], f);
        let turned = match st.turns(&islands[i], f) {
            Turns::Only(v) => v.iter().any(|a| ((p.a - a).sin().abs() < 1e-6) && (p.a - a).cos() > 0.0),
            Turns::Free => true,
        };
        turned && lo[0] >= left - 1e-6 && hi[0] <= left + usable + 1e-6 && hi[1] <= 1e-6
    });
    let was: Vec<(f64, V2)> = islands.iter().map(|i| (i.angle, i.offset)).collect();
    let was_depth = depth(islands);
    let around: Vec<usize> = fit.iter().chain(fixed).copied().collect();
    let keep = !eff.time.is_zero() && good && f.gap <= HAIR && !any_overlap(islands, f, &around);
    let to = nest::pack(&shapes, &still, usable, if good { Some(&now) } else { None }, eff);
    for (&i, p) in fit.iter().zip(&to) {
        st.put(&mut islands[i], p);
    }
    if keep && was_depth <= depth(islands) + 1e-6 {
        for &i in &fit {
            (islands[i].angle, islands[i].offset) = was[i];
        }
    }
    // too wide any way: below the others, so it shows that the fabric is too narrow
    for i in wide {
        islands[i].angle = islands[i].dir.unwrap_or(0.0).to_radians();
        let d = around.iter().map(|&i| -cut_bbox(&islands[i], f).0[1]).fold(0.0, f64::max);
        place(&mut islands[i], f, left, -d - f.gap.max(HAIR));
    }
}

/// Lay pieces out on a grid of printer sheets using as few sheets as possible: every piece
/// tries each free spot next to the sheet edges and the pieces already laid, and takes the one
/// that adds the fewest new sheets (then the one cut into the fewest parts, then the highest).
/// Several column counts are tried. Positions are measured from an anchor edge: down from it
/// (a printed fabric) or up from it (the paper copy above a roll). `fixed` pieces stay put.
/// Returns the number of sheet columns.
#[allow(clippy::too_many_arguments)]
fn pack_sheets(islands: &mut [Island], f: &FabricSettings, tile: (f64, f64), ids: &[usize], fixed: &[usize], x0: f64, anchor: f64, up: bool, min_cols: usize, eff: &Effort) -> usize {
    type B = (f64, f64, f64, f64); // x0, depth0, x1, depth1
    let (tw, th) = tile;
    let gap = f.gap.max(HAIR);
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
    let Some((_, mut cols, out)) = best else { return lo_c };
    for (n, a, x, d) in out {
        let i = items[n].i;
        islands[i].angle = a;
        islands[i].offset = [0.0, 0.0];
        let (lo, hi) = cut_bbox(&islands[i], f);
        let h = hi[1] - lo[1];
        let top = if up { anchor + d + h } else { anchor - d };
        place(&mut islands[i], f, x0 + x, top);
    }
    // fewer sheets still, with the pieces in each other's curves and notches
    if eff.time.is_zero() || ids.is_empty() {
        return cols;
    }
    let st = Strip { x0, y0: anchor, way: if up { 1.0 } else { -1.0 } };
    let mut used = std::collections::HashSet::new();
    for &i in ids.iter().chain(fixed) {
        let lp: Vec<V2> = cut_loops(&islands[i], f).into_iter().next().unwrap_or_default().iter().map(|p| [p[0] - x0, st.way * (p[1] - anchor)]).collect();
        let (a, b) = lp.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(a, b), p| ([a[0].min(p[0]), a[1].min(p[1])], [b[0].max(p[0]), b[1].max(p[1])]));
        let (c0, c1, r0, r1) = cells_of(&(a[0], a[1], b[0], b[1]));
        for r in r0..=r1 {
            for c in c0..=c1 {
                if loop_hits_rect(&lp, [c as f64 * tw, r as f64 * th], [(c + 1) as f64 * tw, (r + 1) as f64 * th]) {
                    used.insert((r, c));
                }
            }
        }
    }
    let shapes: Vec<Shape> = ids.iter().map(|&i| st.shape(&islands[i], f, st.turns(&islands[i], f))).collect();
    let still: Vec<(Shape, Pose)> = fixed.iter().map(|&i| (st.shape(&islands[i], f, Turns::Only(vec![0.0])), st.pose(&islands[i]))).collect();
    let mut sizes: Vec<(usize, usize)> = (1..used.len()).flat_map(|r| (min_cols.max(fixed_cols)..=8).map(move |c| (c, r))).filter(|(c, r)| c * r < used.len()).collect();
    sizes.sort_by_key(|&(c, r)| (c * r, c.abs_diff(r)));
    let tries = sizes.len().clamp(1, 6) as u32;
    let (t0, share) = (std::time::Instant::now(), Effort { time: eff.time / tries, stop: eff.stop, note: eff.note });
    for (c, r) in sizes {
        if t0.elapsed() > eff.time {
            break;
        }
        if let Some(to) = nest::fit(&shapes, &still, c as f64 * tw, r as f64 * th, &share) {
            for (&i, p) in ids.iter().zip(&to) {
                st.put(&mut islands[i], p);
            }
            cols = c;
            break;
        }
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
            let (tw, th) = fb.tile(&f.printer);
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
    fabrics[k].paper_cols = pack_sheets(&mut tmp, f, fb.tile(&f.printer), &ids_t, &fixed_t, cv.x0, cv.y0 + PREVIEW_GAP, true, min_cols, &Effort::quick());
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

/// Where a piece covers itself once it is flat: the shared parts of its triangles, in the piece's
/// own coordinates. Empty when the piece can be cut from one layer of fabric.
pub fn self_cross(isl: &Island) -> Vec<Vec<V2>> {
    // a flat piece can only cover itself where its outline crosses itself
    let seg: Vec<(V2, V2, usize, usize)> = isl.bedges.iter().map(|&(a, b, _)| (isl.uv[a], isl.uv[b], a, b)).collect();
    let mut order: Vec<usize> = (0..seg.len()).collect();
    let lo = |i: usize| seg[i].0[0].min(seg[i].1[0]);
    let hi = |i: usize| seg[i].0[0].max(seg[i].1[0]);
    order.sort_by(|&a, &b| lo(a).total_cmp(&lo(b)));
    let crosses = order.iter().enumerate().any(|(n, &i)| {
        order[n + 1..].iter().take_while(|&&j| lo(j) <= hi(i)).any(|&j| {
            let (a, b) = (&seg[i], &seg[j]);
            a.2 != b.2 && a.2 != b.3 && a.3 != b.2 && a.3 != b.3 && a.0[1].min(a.1[1]) <= b.0[1].max(b.1[1]) && b.0[1].min(b.1[1]) <= a.0[1].max(a.1[1]) && seg_cross(a.0, a.1, b.0, b.1)
        })
    });
    if !crosses {
        return Vec::new();
    }
    let tri: Vec<[V2; 3]> = isl
        .corner
        .iter()
        .map(|c| {
            let t = c.map(|v| isl.uv[v]);
            if crate::unfold::tri_area2(t[0], t[1], t[2]) < 0.0 { [t[0], t[2], t[1]] } else { t }
        })
        .collect();
    let side = |t: &[V2; 3], k: usize, f: fn(f64, f64) -> f64| f(f(t[0][k], t[1][k]), t[2][k]);
    let mut order: Vec<usize> = (0..tri.len()).collect();
    order.sort_by(|&a, &b| side(&tri[a], 0, f64::min).total_cmp(&side(&tri[b], 0, f64::min)));
    let area = |p: &[V2]| (1..p.len().max(2) - 1).map(|i| crate::unfold::tri_area2(p[0], p[i], p[i + 1])).sum::<f64>();
    let mut out: Vec<Vec<V2>> = Vec::new();
    let mut total = 0.0;
    for (n, &i) in order.iter().enumerate() {
        let (x1, y0, y1) = (side(&tri[i], 0, f64::max), side(&tri[i], 1, f64::min), side(&tri[i], 1, f64::max));
        for &j in order[n + 1..].iter().take_while(|&&j| side(&tri[j], 0, f64::min) < x1) {
            if side(&tri[j], 1, f64::min) >= y1 || side(&tri[j], 1, f64::max) <= y0 || isl.corner[i].iter().any(|v| isl.corner[j].contains(v)) {
                continue;
            }
            // the part of triangle j inside triangle i
            let mut p: Vec<V2> = tri[j].to_vec();
            for k in 0..3 {
                let (a, b) = (tri[i][k], tri[i][(k + 1) % 3]);
                let h = |q: V2| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
                let mut c = Vec::with_capacity(p.len() + 1);
                for m in 0..p.len() {
                    let (q, r) = (p[m], p[(m + 1) % p.len()]);
                    let (hq, hr) = (h(q), h(r));
                    if hq >= 0.0 {
                        c.push(q);
                    }
                    if (hq > 0.0 && hr < 0.0) || (hq < 0.0 && hr > 0.0) {
                        let s = hq / (hq - hr);
                        c.push([q[0] + (r[0] - q[0]) * s, q[1] + (r[1] - q[1]) * s]);
                    }
                }
                p = c;
            }
            let a = area(&p);
            if p.len() >= 3 && a > 1e-9 {
                total += a;
                out.push(p);
            }
        }
    }
    // the two sides of a cut may touch by a hair: that is not worth a warning
    if total < 0.05_f64.max(isl.area3d * 1e-4) { Vec::new() } else { out }
}

/// Whether two pieces (cut line and holes) share any fabric.
fn shapes_overlap(a: &[Vec<V2>], b: &[Vec<V2>]) -> bool {
    let (Some(oa), Some(ob)) = (a.first().filter(|l| !l.is_empty()), b.first().filter(|l| !l.is_empty())) else { return false };
    let on = |s: &[Vec<V2>], p: V2| s.iter().filter(|l| point_in(l, p)).count() % 2 == 1;
    if on(a, ob[0]) || on(b, oa[0]) {
        return true;
    }
    a.iter().any(|la| {
        b.iter().any(|lb| {
            (0..la.len()).any(|i| {
                let (p, q) = (la[i], la[(i + 1) % la.len()]);
                (0..lb.len()).any(|j| seg_cross(p, q, lb[j], lb[(j + 1) % lb.len()]))
            })
        })
    })
}

/// After a piece was moved by hand: keep it on its canvas and, if its cut line touches
/// another piece, slide it to the nearest free spot (spiral search).
pub fn settle_piece(islands: &mut [Island], f: &FabricSettings, canvases: &[Canvas], i: usize) -> bool {
    clamp_to_fabric(&mut islands[i], f, canvases);
    let Some(cv) = canvases.get(islands[i].fabric) else { return false };
    let (bx0, bx1, ymin, ymax) = cv.bounds();
    let others: Vec<(V2, V2, Vec<Vec<V2>>)> = islands
        .iter()
        .enumerate()
        .filter(|&(j, _)| j != i)
        .map(|(_, o)| {
            let (lo, hi) = cut_bbox(o, f);
            (lo, hi, solid_loops(o, f))
        })
        .collect();
    let base = solid_loops(&islands[i], f);
    if base.is_empty() {
        return false;
    }
    let (blo, bhi) = cut_bbox(&islands[i], f);
    let gap = f.gap.max(0.0);
    let hits = |d: V2| -> bool {
        let lo = [blo[0] + d[0] - gap * 0.5, blo[1] + d[1] - gap * 0.5];
        let hi = [bhi[0] + d[0] + gap * 0.5, bhi[1] + d[1] + gap * 0.5];
        if blo[0] + d[0] < bx0 - 1e-6 || bhi[0] + d[0] > bx1 + 1e-6 || ymax.map(|y| bhi[1] + d[1] > y + 1e-6).unwrap_or(false) || ymin.map(|y| blo[1] + d[1] < y - 1e-6).unwrap_or(false) {
            return true;
        }
        let mut moved: Option<Vec<Vec<V2>>> = None;
        for (olo, ohi, ol) in &others {
            if lo[0] > ohi[0] || olo[0] > hi[0] || lo[1] > ohi[1] || olo[1] > hi[1] {
                continue;
            }
            let m = moved.get_or_insert_with(|| base.iter().map(|l| l.iter().map(|p| [p[0] + d[0], p[1] + d[1]]).collect()).collect());
            if shapes_overlap(m, ol) {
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
    let cuts: Vec<Vec<Vec<V2>>> = islands.iter().map(|i| solid_loops(i, f)).collect();
    let boxes: Vec<(V2, V2)> = islands.iter().map(|i| cut_bbox(i, f)).collect();
    let mut pairs = Vec::new();
    for a in 0..islands.len() {
        for b in a + 1..islands.len() {
            let (la, ha) = boxes[a];
            let (lb, hb) = boxes[b];
            if la[0] > hb[0] || lb[0] > ha[0] || la[1] > hb[1] || lb[1] > ha[1] {
                continue;
            }
            if shapes_overlap(&cuts[a], &cuts[b]) {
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
/// Sharp outside corners are bevelled so the cut line never shoots far out. `ds[i]`: distance for
/// the side from point i to the next one. Where the offset would run through itself, as in tight
/// inside corners, notches and small dents, the loop it makes there is left out.
pub fn offset_loop(pts: &[V2], ds: &[f64]) -> Vec<V2> {
    let n = pts.len();
    if n < 3 || ds.iter().all(|d| *d <= 0.0) {
        return pts.to_vec();
    }
    let side: Vec<f64> = (0..n).map(|i| (pts[(i + 1) % n][0] - pts[i][0]).hypot(pts[(i + 1) % n][1] - pts[i][1])).collect();
    // direction from the place `r` back along the outline to the point, and on to the place `r` ahead
    let reach = |i: usize, r: f64| {
        let walk = |fwd: bool| {
            let (mut left, mut k) = (r, i);
            for _ in 0..n {
                let j = if fwd { (k + 1) % n } else { (k + n - 1) % n };
                let l = side[if fwd { k } else { j }];
                if l >= left {
                    let f = left / l;
                    return [pts[k][0] + (pts[j][0] - pts[k][0]) * f, pts[k][1] + (pts[j][1] - pts[k][1]) * f];
                }
                left -= l;
                k = j;
            }
            pts[k]
        };
        (right_normal(walk(false), pts[i]), right_normal(pts[i], walk(true)))
    };
    // the offset, and the point of the outline each of its points belongs to
    let mut out: Vec<(V2, usize)> = Vec::with_capacity(n + 8);
    for i in 0..n {
        let p0 = pts[(i + n - 1) % n];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % n];
        let n0 = right_normal(p0, p1);
        let n1 = right_normal(p1, p2);
        let (d0, d) = (ds[(i + n - 1) % n].max(0.0), ds[i].max(0.0));
        let short = side[(i + n - 1) % n].min(side[i]);
        let mut put = |p: V2| out.push((p, i));
        if (d0 - d).abs() > 1e-9 {
            // the allowance changes here: where the two cut lines meet, or a step between them
            let det = n0[0] * n1[1] - n0[1] * n1[0];
            let x = [(d0 * n1[1] - d * n0[1]) / det, (n0[0] * d - n1[0] * d0) / det];
            if det.abs() > 0.3 && x[0].hypot(x[1]) < 1.6 * d0.max(d) {
                put([p1[0] + x[0], p1[1] + x[1]]);
            } else {
                put([p1[0] + n0[0] * d0, p1[1] + n0[1] * d0]);
                put([p1[0] + n1[0] * d, p1[1] + n1[1] * d]);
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
        let inside = n0[0] * n1[1] - n0[1] * n1[0] < 0.0;
        // how far the corner of the offset moves along the sides
        let back = d * (1.0 - cosv * cosv).max(0.0).sqrt() / cosv.max(1e-9);
        let (a, b) = ([p1[0] + n0[0] * d, p1[1] + n0[1] * d], [p1[0] + n1[0] * d, p1[1] + n1[1] * d]);
        if inside && (cosv < 0.7 || back > 0.5 * short) {
            // by way of the point itself, so the loop this makes always lies inside the cut line
            put(a);
            put(p1);
            put(b);
        } else if cosv < 0.7 || (cosv < 0.985 && back > short && {
            // a dent, not a corner: the outline runs on nearly straight a little further
            let (u, v) = reach(i, 0.3 * d);
            let turn = |x: V2, y: V2| (x[0] * y[1] - x[1] * y[0]).atan2(x[0] * y[0] + x[1] * y[1]);
            turn(u, v) < 0.6 * turn(n0, n1)
        }) {
            // bevel: two points, each at exactly d
            put(a);
            put(b);
        } else {
            put([p1[0] + m[0] * d / cosv, p1[1] + m[1] * d / cosv]);
        }
    }
    let most = ds.iter().copied().fold(0.0, f64::max);
    let clean = without_loops(&without_loops(&out, pts, &side, most), pts, &side, most);
    let clean: Vec<V2> = clean.into_iter().map(|p| p.0).collect();
    // (nothing sensible is left of a hole narrower than its allowance)
    if clean.len() < 3 || nest::signed_area(&clean) * nest::signed_area(pts) <= 0.0 {
        return out.into_iter().map(|p| p.0).collect();
    }
    clean
}

/// Leave out the loops where an offset line runs through itself: small ones, and those in a notch
/// of the outline, where the allowance of both sides fills it. Others stay: the open middle of a
/// ring that nearly closes, or a piece that lies over itself. The result starts halfway along, so
/// a second round finds what lies across the start.
fn without_loops(line: &[(V2, usize)], pts: &[V2], side: &[f64], d: f64) -> Vec<(V2, usize)> {
    let n = line.len();
    let total: f64 = side.iter().sum();
    let mut out: Vec<(V2, usize)> = Vec::with_capacity(n);
    for k in 0..=n {
        let q = line[(k + n / 2) % n];
        let Some(&(mut from)) = out.last() else {
            out.push(q);
            continue;
        };
        // the way to q crosses what is there: go on from the crossing, nearest to `from` first
        for _ in 0..n {
            let (a, b) = (from.0, q.0);
            let (lo, hi) = ([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]);
            let mut first: Option<(f64, usize, V2)> = None;
            for i in 0..out.len().saturating_sub(2) {
                let (c, e) = (out[i].0, out[i + 1].0);
                if c[0].max(e[0]) < lo[0] || c[0].min(e[0]) > hi[0] || c[1].max(e[1]) < lo[1] || c[1].min(e[1]) > hi[1] {
                    continue;
                }
                let (r, s) = ([b[0] - a[0], b[1] - a[1]], [e[0] - c[0], e[1] - c[1]]);
                let det = r[0] * s[1] - r[1] * s[0];
                if det.abs() < 1e-15 {
                    continue;
                }
                let w = [c[0] - a[0], c[1] - a[1]];
                let (t, u) = ((w[0] * s[1] - w[1] * s[0]) / det, (w[0] * r[1] - w[1] * r[0]) / det);
                if t > 1e-9 && t < 1.0 - 1e-9 && u > -1e-12 && u < 1.0 + 1e-12 {
                    let x = [a[0] + r[0] * t, a[1] + r[1] * t];
                    let mut l: Vec<V2> = vec![x];
                    l.extend(out[i + 1..].iter().map(|p| p.0));
                    let area = nest::signed_area(&l);
                    // the same part of the outline itself
                    let (p, q) = (out[i + 1].1, from.1);
                    let own: Vec<usize> = (0..=(q + pts.len() - p) % pts.len()).map(|k| (p + k) % pts.len()).collect();
                    let arc: f64 = own[1..].iter().map(|&k| side[(k + pts.len() - 1) % pts.len()]).sum();
                    let small = area.abs() < 2.0 * d * d && arc < 4.0 * d;
                    let notch = || area > 0.0 && arc < 0.5 * total && nest::signed_area(&own.iter().map(|&k| pts[k]).collect::<Vec<_>>()) < 0.5 * area;
                    if first.is_none_or(|f| t < f.0) && (small || notch()) {
                        first = Some((t, i, x));
                    }
                }
            }
            let Some((_, i, x)) = first else { break };
            out.truncate(i + 1);
            from = (x, from.1);
            out.push(from);
        }
        if k < n {
            out.push(q);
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
#[derive(Clone)]
pub struct Mark {
    pub island: usize,
    pub pos: V2,
    pub normal: V2,
    pub label: String,
    /// the boundary half-edge of the piece it sits on
    pub edge: Option<(usize, usize)>,
}

/// Seam allowance where a seam letter sits.
pub fn mark_allow(islands: &[Island], f: &FabricSettings, mk: &Mark) -> f64 {
    match islands.get(mk.island) {
        Some(i) => mk.edge.map(|(a, b)| allow_at(i, f, a, b)).unwrap_or_else(|| allow_of(i, f)),
        None => f.allowance,
    }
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
                out.push(Mark { island: ii, pos: mid, normal: inward, label: chains[ci].label.clone(), edge: Some(pick) });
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
        for (k, (lp, cut)) in outlines(isl, f).into_iter().enumerate() {
            let _ = writeln!(
                s,
                r##"<path d="{}" fill="{}" fill-opacity="0.25" stroke="#000" stroke-width="0.6"/>"##,
                path_d(&cut, &tr),
                if k == 0 { fill.as_str() } else { "none" }
            );
            if has_allow(isl, f) {
                let _ = writeln!(s, r##"<path d="{}" fill="none" stroke="#c03020" stroke-width="0.4" stroke-dasharray="3 2"/>"##, path_d(&lp, &tr));
            }
        }
        let (lo, hi) = isl.bbox_world();
        let c = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        // grain line: parallel to the selvage (fabric length)
        let h = (hi[1] - lo[1]).max(1.0) * 0.3;
        let (x0, y0) = tr([c[0], c[1] - h]);
        let (x1, y1) = tr([c[0], c[1] + h]);
        if isl.grain && !crate::scan::shows_up(isl) {
            let _ = writeln!(s, r##"<line x1="{x0:.2}" y1="{y0:.2}" x2="{x1:.2}" y2="{y1:.2}" stroke="#2050c0" stroke-width="0.5"/><circle cx="{x1:.2}" cy="{y1:.2}" r="1.5" fill="#2050c0"/>"##);
        }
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
        let ma = mark_allow(islands, f, mk);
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
/// Marking lines drawn on the model, as they land on the pieces.
fn svg_lines(lines: &[(usize, V2, V2)]) -> String {
    let mut s = String::new();
    for (_, a, b) in lines {
        let _ = writeln!(s, r##"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="#0c7a8a" stroke-width="0.5"/>"##, a[0] * 10.0, -a[1] * 10.0, b[0] * 10.0, -b[1] * 10.0);
    }
    s
}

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
#[allow(clippy::too_many_arguments)]
pub fn export_svg(islands: &[Island], marks: &[Mark], f: &FabricSettings, unit: Unit, title: &str, fabrics: &[Fabric], canvases: &[Canvas], lines: &[(usize, V2, V2)]) -> String {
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
    s.push_str(&svg_lines(lines));
    let _ = writeln!(s, "</svg>");
    s
}

/// One SVG page per printer sheet of a fabric printed on paper, at true size.
/// Returns (sheet label, file text).
#[allow(clippy::too_many_arguments)]
pub fn export_sheets(islands: &[Island], marks: &[Mark], f: &FabricSettings, unit: Unit, title: &str, fabric: &Fabric, cv: &Canvas, k: usize, lines: &[(usize, V2, V2)]) -> Vec<(String, String)> {
    let cells = paper_cells(islands, f, cv, k);
    let mut body = svg_body(islands, marks, f, unit);
    body.push_str(&svg_lines(lines));
    body.push_str(&svg_joins(&paper_joins(islands, f, cv, k)));
    let (pw, ph) = fabric.sheet();
    let (ml, mt) = (f.printer.margin[3] * 10.0, f.printer.margin[0] * 10.0);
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
                x - ml,
                y - mt,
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

// ------------------------------------------------------------------ PDF printing

fn loop_hits_rect(lp: &[V2], a: V2, b: V2) -> bool {
    if lp.is_empty() {
        return false;
    }
    let corners = [a, [b[0], a[1]], b, [a[0], b[1]]];
    lp.iter().any(|p| p[0] >= a[0] && p[0] <= b[0] && p[1] >= a[1] && p[1] <= b[1])
        || corners.iter().any(|q| point_in(lp, *q))
        || (0..lp.len()).any(|j| {
            let (p, q) = (lp[j], lp[(j + 1) % lp.len()]);
            (0..4).any(|s| seg_cross(p, q, corners[s], corners[(s + 1) % 4]))
        })
}

/// Grid point name used by the crosshair marks: row letter + column number. Neighbouring
/// sheets share the names of the corners they share, so they line up by name.
fn node_label(r: usize, c: usize) -> String {
    format!("{}{}", chain_label(r), c + 1)
}

fn lighten(c: [u8; 3], t: f64) -> [u8; 3] {
    let m = |v: u8| (v as f64 + (255.0 - v as f64) * t).round() as u8;
    [m(c[0]), m(c[1]), m(c[2])]
}

/// One printed fabric (or paper copy) to put in a PDF.
pub struct SheetJob<'a> {
    pub islands: &'a [Island],
    pub marks: &'a [Mark],
    pub fabric: &'a Fabric,
    pub cv: &'a Canvas,
    pub k: usize,
    /// marking lines on the pieces
    pub lines: &'a [(usize, V2, V2)],
}

/// Crosshair registration mark with its grid point name.
fn crosshair(pg: &mut Page, x: f64, y: f64, label: &str, right: bool, below: bool) {
    pg.stroke_rgb([0, 0, 0]);
    pg.line_width(0.2);
    pg.solid();
    pg.line((x - 5.0, y), (x + 5.0, y));
    pg.line((x, y - 5.0), (x, y + 5.0));
    pg.circle(x, y, 2.2);
    let tx = if right { x - 3.0 } else { x + 3.0 };
    let ty = if below { y - 3.0 } else { y + 5.5 };
    pg.fill_rgb([0, 0, 0]);
    pg.text(tx, ty, 7.0, label, if right { Align::Right } else { Align::Left }, true);
}

/// 50 mm scale bar with 10 mm ticks, horizontal or vertical, starting at (x, y).
fn scale_bar(pg: &mut Page, x: f64, y: f64, vertical: bool) {
    pg.stroke_rgb([0, 0, 0]);
    pg.fill_rgb([0, 0, 0]);
    pg.line_width(0.3);
    pg.solid();
    for i in 0..5 {
        let (a, b) = (i as f64 * 10.0, i as f64 * 10.0 + 10.0);
        let pts = if vertical {
            [(x, y + a), (x + 2.0, y + a), (x + 2.0, y + b), (x, y + b)]
        } else {
            [(x + a, y), (x + b, y), (x + b, y + 2.0), (x + a, y + 2.0)]
        };
        if i % 2 == 0 {
            pg.fill_polygon(&pts);
        }
        pg.polyline(&pts, true);
    }
    pg.fill_rgb([40, 40, 40]);
    if vertical {
        pg.text(x + 3.5, y + 52.0, 6.0, "50 mm", Align::Left, true);
    } else {
        pg.text(x + 52.0, y + 2.0, 6.0, "50 mm", Align::Left, true);
    }
}

/// Number of PDF pages a job makes.
pub fn sheet_count(job: &SheetJob, f: &FabricSettings) -> usize {
    paper_cells(job.islands, f, job.cv, job.k).len()
}

/// True-size PDF pages for the sheets of one printed fabric. `first` is the number of pages
/// before these and `total` the page count of the whole file (for "Sheet 3 of 9").
pub fn pdf_sheet_pages(job: &SheetJob, f: &FabricSettings, title: &str, first: usize, total: usize) -> Vec<Page> {
    let (islands, cv, k, fabric) = (job.islands, job.cv, job.k, job.fabric);
    let pr = f.printer;
    let (pw, ph) = fabric.sheet();
    let (pw, ph) = (pw * 10.0, ph * 10.0);
    let (ml, mt) = (pr.margin[3] * 10.0, pr.margin[0] * 10.0);
    let joins = paper_joins(islands, f, cv, k);
    let cells = paper_cells(islands, f, cv, k);
    let mut out = Vec::new();
    for (idx, &(r, c)) in cells.iter().enumerate() {
        let (a, b) = cv.cell_rect(r, c);
        let (tw, th) = ((b[0] - a[0]) * 10.0, (b[1] - a[1]) * 10.0);
        let map = |p: V2| -> (f64, f64) { (ml + (p[0] - a[0]) * 10.0, mt + (b[1] - p[1]) * 10.0) };
        let mut pg = Page::new(pw, ph);
        pg.save();
        pg.scale_from_top_left(pr.scale[0], pr.scale[1]);
        let on: Vec<usize> = islands
            .iter()
            .enumerate()
            .filter(|(_, isl)| isl.fabric == k && cut_loops(isl, f).first().map(|lp| loop_hits_rect(lp, a, b)).unwrap_or(false))
            .map(|(i, _)| i)
            .collect();
        // 1. light tint of each piece (under the header so both stay readable)
        pg.save();
        pg.clip_rect(ml, mt, tw, th);
        for &i in &on {
            let isl = &islands[i];
            if let Some(col) = isl.color {
                pg.fill_rgb(lighten(col, 0.85));
                if let Some(lp) = cut_loops(isl, f).first() {
                    let pts: Vec<(f64, f64)> = lp.iter().map(|p| map(*p)).collect();
                    pg.fill_polygon(&pts);
                }
            }
        }
        pg.restore();
        // 2. header, scale bars and the trim line
        let names: Vec<String> = on.iter().map(|&i| piece_name(i, &islands[i])).collect();
        let mut pieces = names.join(", ");
        if pieces.len() > 90 {
            pieces = format!("{}...", pieces.chars().take(88).collect::<String>());
        }
        let (hx, hy) = (ml + 14.0, mt + 8.0);
        pg.fill_rgb([30, 30, 30]);
        pg.text(hx, hy, 9.0, &format!("{} · Sheet {} of {} · {}", title, first + idx + 1, total, sheet_label(r, c)), Align::Left, true);
        pg.fill_rgb([90, 90, 90]);
        pg.text(hx, hy + 4.5, 7.0, &format!("Pieces on this sheet: {}", if pieces.is_empty() { "none".to_string() } else { pieces }), Align::Left, false);
        pg.text(
            hx,
            hy + 8.5,
            7.0,
            &format!("{} · {} · print at 100% (Actual size)", fabric.name, fabric.paper_name()),
            Align::Left,
            false,
        );
        let by = mt + th - 14.0;
        scale_bar(&mut pg, ml + 14.0, by, false);
        pg.fill_rgb([90, 90, 90]);
        pg.text(ml + 14.0, by + 6.5, 6.0, "PRINT SCALE CHECK: this bar must measure exactly 50 mm.", Align::Left, true);
        pg.text(ml + 14.0, by + 10.0, 6.0, "If it does not, measure it and enter the value in Fabric > Printer.", Align::Left, false);
        scale_bar(&mut pg, ml + 4.0, mt + 24.0, true);
        pg.stroke_rgb([150, 150, 150]);
        pg.line_width(0.15);
        pg.solid();
        pg.rect(ml, mt, tw, th);
        // 3. pieces: cut line solid, stitch line dashed
        pg.save();
        pg.clip_rect(ml, mt, tw, th);
        for &i in &on {
            let isl = &islands[i];
            let allow = has_allow(isl, f);
            for (lp, cut) in outlines(isl, f) {
                let cut: Vec<(f64, f64)> = cut.iter().map(|p| map(*p)).collect();
                pg.stroke_rgb([0, 0, 0]);
                pg.line_width(0.35);
                pg.solid();
                pg.polyline(&cut, true);
                if allow {
                    let st: Vec<(f64, f64)> = lp.iter().map(|p| map(*p)).collect();
                    pg.stroke_rgb([60, 60, 60]);
                    pg.line_width(0.2);
                    pg.dash(2.0, 1.2);
                    pg.polyline(&st, true);
                }
            }
            // grain arrow, parallel to the selvage
            let (lo, hi) = isl.bbox_world();
            let cx = (lo[0] + hi[0]) * 0.5;
            let cy = (lo[1] + hi[1]) * 0.5;
            let h = (hi[1] - lo[1]).max(1.0) * 0.3;
            let (g0, g1) = (map([cx, cy - h]), map([cx, cy + h]));
            pg.stroke_rgb([32, 80, 192]);
            pg.fill_rgb([32, 80, 192]);
            pg.line_width(0.3);
            pg.solid();
            if isl.grain && !crate::scan::shows_up(isl) {
                pg.line(g0, g1);
                pg.fill_polygon(&[g1, (g1.0 - 1.5, g1.1 + 3.5), (g1.0 + 1.5, g1.1 + 3.5)]);
                pg.fill_polygon(&[g0, (g0.0 - 1.5, g0.1 - 3.5), (g0.0 + 1.5, g0.1 - 3.5)]);
            }
            // label with the piece colour
            let (tx, ty) = map([cx, cy]);
            let name = piece_name(i, isl);
            let w = crate::pdf::text_width(&name, 9.0) / (72.0 / 25.4);
            let lx = tx + 3.0 - w * 0.5;
            if let Some(col) = isl.color {
                pg.fill_rgb(col);
                pg.fill_polygon(&[(lx - 5.0, ty - 3.2), (lx - 1.5, ty - 3.2), (lx - 1.5, ty + 0.3), (lx - 5.0, ty + 0.3)]);
            }
            pg.fill_rgb([20, 20, 20]);
            pg.text(lx, ty, 9.0, &name, Align::Left, true);
            pg.fill_rgb([80, 80, 80]);
            let sub = format!("cut 1{} · {}", if isl.mirror { " · mirrored" } else { "" }, fabric.name);
            pg.text(tx + 3.0, ty + 4.0, 6.5, &sub, Align::Center, false);
        }
        // seam letters and notches
        for mk in job.marks {
            if !on.contains(&mk.island) {
                continue;
            }
            let ma = mark_allow(islands, f, mk);
            let p0 = map(mk.pos);
            let p1 = map([mk.pos[0] - mk.normal[0] * ma, mk.pos[1] - mk.normal[1] * ma]);
            let pl = map([mk.pos[0] + mk.normal[0] * 1.2, mk.pos[1] + mk.normal[1] * 1.2]);
            pg.stroke_rgb([0, 0, 0]);
            pg.line_width(0.35);
            pg.solid();
            pg.line(p0, p1);
            pg.fill_rgb([192, 48, 32]);
            pg.text(pl.0, pl.1 + 1.5, 8.0, &mk.label, Align::Center, true);
        }
        // markings drawn on the model
        pg.stroke_rgb([12, 122, 138]);
        pg.line_width(0.3);
        pg.solid();
        for (_, la, lb) in job.lines {
            pg.line(map(*la), map(*lb));
        }
        // where the piece continues on the next sheet
        for j in &joins {
            let (ja, jb) = (map(j.a), map(j.b));
            pg.fill_rgb([0, 0, 0]);
            for (x, y) in [ja, jb] {
                pg.fill_polygon(&[(x, y - 2.0), (x + 2.0, y), (x, y + 2.0), (x - 2.0, y)]);
            }
            let (mx, my) = ((ja.0 + jb.0) * 0.5, (ja.1 + jb.1) * 0.5);
            pg.fill_rgb([26, 95, 180]);
            if j.vertical {
                pg.text(mx - 2.0, my, 7.0, &format!("> {}", j.far), Align::Right, true);
                pg.text(mx + 2.0, my, 7.0, &format!("{} <", j.near), Align::Left, true);
            } else {
                pg.text(mx, my - 2.0, 7.0, &format!("v {}", j.far), Align::Center, true);
                pg.text(mx, my + 5.0, 7.0, &format!("{} ^", j.near), Align::Center, true);
            }
        }
        pg.restore();
        // 4. crosshairs on the tile corners, named like the grid points they sit on
        crosshair(&mut pg, ml, mt, &node_label(r, c), false, false);
        crosshair(&mut pg, ml + tw, mt, &node_label(r, c + 1), true, false);
        crosshair(&mut pg, ml, mt + th, &node_label(r + 1, c), false, true);
        crosshair(&mut pg, ml + tw, mt + th, &node_label(r + 1, c + 1), true, true);
        pg.restore();
        out.push(pg);
    }
    out
}

/// Test page for the home printer: printed without correction so the bars show what the
/// printer really does, with border rulers to find how close to the edge it can print.
pub fn calibration_page(paper: (f64, f64), pr: &Printer) -> Page {
    let (pw, ph) = (paper.0 * 10.0, paper.1 * 10.0);
    let mut pg = Page::new(pw, ph);
    // border rulers: a line every 2 mm from each edge; the first one you can see is the safe zone
    pg.line_width(0.15);
    pg.solid();
    for i in 1..=8 {
        let d = i as f64 * 2.0;
        pg.stroke_rgb(if i % 2 == 0 { [0, 0, 0] } else { [150, 150, 150] });
        pg.line((pw * 0.5 - 20.0, d), (pw * 0.5 + 20.0, d));
        pg.line((pw * 0.5 - 20.0, ph - d), (pw * 0.5 + 20.0, ph - d));
        pg.line((d, ph * 0.5 - 20.0), (d, ph * 0.5 + 20.0));
        pg.line((pw - d, ph * 0.5 - 20.0), (pw - d, ph * 0.5 + 20.0));
        if i % 2 == 0 {
            pg.fill_rgb([0, 0, 0]);
            let t = format!("{}", i * 2);
            pg.text(pw * 0.5 + 22.0, d + 1.0, 5.0, &t, Align::Left, false);
            pg.text(pw * 0.5 + 22.0, ph - d + 1.0, 5.0, &t, Align::Left, false);
            pg.text(d, ph * 0.5 - 22.0, 5.0, &t, Align::Center, false);
            pg.text(pw - d, ph * 0.5 - 22.0, 5.0, &t, Align::Center, false);
        }
    }
    // the safe zone currently set
    let m = pr.margin.map(|v| v * 10.0);
    pg.stroke_rgb([26, 95, 180]);
    pg.line_width(0.25);
    pg.dash(3.0, 2.0);
    pg.rect(m[3], m[0], pw - m[1] - m[3], ph - m[0] - m[2]);
    pg.solid();
    let (x, mut y) = (m[3] + 14.0, m[0] + 22.0);
    pg.fill_rgb([20, 20, 20]);
    pg.text(x, y, 14.0, "Printer test page", Align::Left, true);
    y += 8.0;
    pg.fill_rgb([60, 60, 60]);
    for line in [
        "Print this page at 100% (Actual size, no \"fit to page\").",
        "1. Measure the two 100 mm bars below with a ruler.",
        "   Enter what you measured in Fabric > Printer (bar length X and Y).",
        "2. Look at the little rulers in the middle of each edge (2 to 16 mm from the edge).",
        "   The first line you can see on each side is how close your printer prints:",
        "   enter those numbers as the safe zone (top, right, bottom, left).",
        "3. The dashed blue frame is the safe zone set now. It must be fully printed.",
    ] {
        pg.text(x, y, 8.0, line, Align::Left, false);
        y += 4.6;
    }
    y += 8.0;
    // 100 mm bars
    let bar = |pg: &mut Page, x: f64, y: f64, vertical: bool| {
        pg.stroke_rgb([0, 0, 0]);
        pg.fill_rgb([0, 0, 0]);
        pg.line_width(0.3);
        for i in 0..10 {
            let (a, b) = (i as f64 * 10.0, i as f64 * 10.0 + 10.0);
            let pts = if vertical {
                [(x, y + a), (x + 3.0, y + a), (x + 3.0, y + b), (x, y + b)]
            } else {
                [(x + a, y), (x + b, y), (x + b, y + 3.0), (x + a, y + 3.0)]
            };
            if i % 2 == 0 {
                pg.fill_polygon(&pts);
            }
            pg.polyline(&pts, true);
        }
    };
    bar(&mut pg, x, y, false);
    pg.fill_rgb([20, 20, 20]);
    pg.text(x + 104.0, y + 3.0, 8.0, "X: 100 mm", Align::Left, true);
    bar(&mut pg, x, y + 10.0, true);
    pg.text(x + 5.0, y + 112.0, 8.0, "Y: 100 mm", Align::Left, true);
    // a 50 mm square to see if the printer stretches one way
    pg.stroke_rgb([0, 0, 0]);
    pg.line_width(0.3);
    pg.rect(x + 25.0, y + 20.0, 50.0, 50.0);
    pg.line((x + 25.0, y + 20.0), (x + 75.0, y + 70.0));
    pg.line((x + 75.0, y + 20.0), (x + 25.0, y + 70.0));
    pg.text(x + 50.0, y + 76.0, 7.0, "50 x 50 mm square", Align::Center, false);
    pg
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
pub fn export_dxf(islands: &[Island], f: &FabricSettings, unit: Unit, lines: &[(usize, V2, V2)]) -> String {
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
        for (lp, cut) in outlines(isl, f) {
            for (layer, pts) in [("CUT", &cut), ("STITCH", &lp)] {
                if layer == "STITCH" && !has_allow(isl, f) {
                    continue;
                }
                let _ = write!(s, "0\nLWPOLYLINE\n8\n{}\n90\n{}\n70\n1\n", layer, pts.len());
                for p in pts.iter() {
                    let _ = write!(s, "10\n{:.4}\n20\n{:.4}\n", p[0] * k, p[1] * k);
                }
            }
        }
    }
    // markings, arrows and match marks
    for (_, a, b) in lines {
        let _ = write!(s, "0\nLINE\n8\nMARK\n10\n{:.4}\n20\n{:.4}\n11\n{:.4}\n21\n{:.4}\n", a[0] * k, a[1] * k, b[0] * k, b[1] * k);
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
    for isl in islands.iter().filter(|i| i.scan.is_none()) {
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
        FabricSettings { width: 150.0, margin: 1.0, allowance: 1.0, gap: 1.0, orient: Orient::KeepGrain, length: None, printer: Printer::default() }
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
        let pages = export_sheets(&isl, &[], &f, Unit::Cm, "t", &fabrics[0], &cv[0], 0, &[]);
        assert_eq!(pages.len(), cells.len());
        assert!(pages[0].1.contains("width=\"210.0mm\""));
    }

    #[test]
    fn one_pdf_holds_every_sheet_and_a_bigger_safe_zone_needs_more_sheets() {
        let mut isl = tote();
        let mut f = settings();
        let mut fb = Fabric::new("Paper", [200, 200, 200], 1.0);
        fb.kind = CanvasKind::Paper;
        let mut fabrics = vec![fb];
        let cv = pack(&mut isl, &f, &mut fabrics, &[], None);
        let job = SheetJob { islands: &isl, marks: &[], fabric: &fabrics[0], cv: &cv[0], k: 0, lines: &[] };
        let n = sheet_count(&job, &f);
        let pages = pdf_sheet_pages(&job, &f, "t", 0, n);
        assert_eq!(pages.len(), n);
        let mut doc = crate::pdf::Pdf::new("t");
        for p in pages {
            doc.add(p);
        }
        assert_eq!(doc.page_count(), n);
        assert!(doc.to_bytes().starts_with(b"%PDF-"));
        // a printer that leaves 2 cm on every side gets smaller tiles, so more sheets
        f.printer.margin = [2.0; 4];
        f.printer.scale = [1.02, 0.98];
        let mut isl2 = tote();
        let cv2 = pack(&mut isl2, &f, &mut fabrics, &[], None);
        assert_eq!(cv2[0].tile, Some((21.0 - 4.0, 29.7 - 4.0)));
        let job2 = SheetJob { islands: &isl2, marks: &[], fabric: &fabrics[0], cv: &cv2[0], k: 0, lines: &[] };
        assert!(sheet_count(&job2, &f) > n);
        let cal = calibration_page((21.0, 29.7), &f.printer);
        let mut doc = crate::pdf::Pdf::new("cal");
        doc.add(cal);
        assert!(doc.to_bytes().len() > 500);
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

    fn flat(base: &Island, pts: &[V2]) -> Island {
        let mut i = outline_piece(base, pts);
        i.bedges = (0..pts.len()).map(|k| (k, (k + 1) % pts.len(), usize::MAX)).collect();
        i
    }

    #[test]
    fn relief_sides_have_their_own_allowance() {
        let base = tote().remove(0);
        let f = settings();
        let mut p = flat(&base, &[[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]]);
        p.relief = vec![(1, 2)];
        p.relief_allow = 0.25;
        let size = |i: &Island| {
            let (lo, hi) = cut_bbox(i, &f);
            [hi[0] - lo[0], hi[1] - lo[1]]
        };
        let s = size(&p);
        assert!((s[0] - 11.25).abs() < 1e-9 && (s[1] - 8.0).abs() < 1e-9, "{s:?}");
        // the same side of the piece when it is turned over
        p.mirror = true;
        let (st, cut) = outlines(&p, &f).remove(0);
        assert_eq!(st.len(), 4);
        let side = |v: &[V2], hi: bool| v.iter().map(|q| q[0]).fold(if hi { f64::MIN } else { f64::MAX }, if hi { f64::max } else { f64::min });
        assert!((side(&st, false) - side(&cut, false) - 0.25).abs() < 1e-9);
        assert!((side(&cut, true) - side(&st, true) - 1.0).abs() < 1e-9);
        // equal allowances give the same cut line as a piece without relief seams
        p.relief_allow = 1.0;
        let a = cut_loops(&p, &f);
        p.relief.clear();
        assert_eq!(a, cut_loops(&p, &f));
    }

    /// Whether a closed line runs through itself.
    fn tangled(l: &[V2]) -> bool {
        let n = l.len();
        (0..n).any(|a| (a + 2..n).any(|b| (a > 0 || b + 1 < n) && seg_cross(l[a], l[a + 1], l[b], l[(b + 1) % n])))
    }

    #[test]
    fn dents_and_tight_corners_do_not_tangle_the_cut_line() {
        let dist = |q: V2, l: &[V2]| {
            (0..l.len())
                .map(|i| {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    let (x, w) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
                    let t = ((x[0] * w[0] + x[1] * w[1]) / (x[0] * x[0] + x[1] * x[1]).max(1e-300)).clamp(0.0, 1.0);
                    (w[0] - x[0] * t).hypot(w[1] - x[1] * t)
                })
                .fold(f64::MAX, f64::min)
        };
        let mut seed = 7u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        for round in 0..400 {
            // a wavy outline with small dents, as in and out as they come
            let (waves, deep, n) = (2.0 + (rnd() * 4.0).floor(), 0.25 * rnd(), 40 + (rnd() * 160.0) as usize);
            let mut p: Vec<V2> = Vec::new();
            for k in 0..n {
                let t = k as f64 / n as f64 * std::f64::consts::TAU;
                let r = 12.0 * (1.0 + deep * (waves * t).sin());
                let q = [r * t.cos(), r * t.sin()];
                p.push(q);
                if rnd() < 0.08 {
                    let (a, r2) = (t + 0.004, r + 0.1 * (rnd() - 0.5));
                    p.push([r2 * a.cos(), r2 * a.sin()]);
                    p.push([r * (a + 0.004).cos(), r * (a + 0.004).sin()]);
                }
            }
            let d = 0.3 + 1.2 * rnd();
            let c = offset_loop(&p, &vec![d; p.len()]);
            assert!(!tangled(&c), "round {round}");
            let (lo, hi) = c.iter().map(|q| dist(*q, &p)).fold((f64::MAX, 0.0f64), |s, x| (s.0.min(x), s.1.max(x)));
            assert!(lo > 0.6 * d && hi < 1.44 * d, "round {round}: {lo} {hi} for {d}");
        }
        // a dart: the cut line turns back before its walls meet
        let p = [[0.0, 0.0], [9.0, 0.0], [10.0, 8.0], [11.0, 0.0], [20.0, 0.0], [20.0, 12.0], [0.0, 12.0]];
        let c = offset_loop(&p, &[0.5; 7]);
        assert!(!tangled(&c) && c.iter().any(|q| (q[0] - 10.0).abs() < 1e-9 && q[1] > 3.0), "{c:?}");
        // corners stay sharp, also between finely divided sides
        let mut p: Vec<V2> = Vec::new();
        for (a, b) in [([0.0, 0.0], [10.0, 0.0]), ([10.0, 0.0], [10.0, 6.0]), ([10.0, 6.0], [0.0, 6.0]), ([0.0, 6.0], [0.0, 0.0])] {
            p.extend((0..50).map(|k| [a[0] + (b[0] - a[0]) * k as f64 / 50.0, a[1] + (b[1] - a[1]) * k as f64 / 50.0f64]));
        }
        let c = offset_loop(&p, &[1.0; 200]);
        assert!((nest::signed_area(&c) - 96.0).abs() < 1e-9);
        // a ring that nearly closes keeps its middle
        let mut p: Vec<V2> = (0..=60).map(|k| k as f64 / 60.0 * 6.1).map(|a| [10.0 * a.cos(), 10.0 * a.sin()]).collect();
        p.extend((0..=60).rev().map(|k| k as f64 / 60.0 * 6.1).map(|a: f64| [6.0 * a.cos(), 6.0 * a.sin()]));
        let c = offset_loop(&p, &vec![1.0; p.len()]);
        assert!(c.iter().any(|q| q[0].hypot(q[1]) < 5.1), "{c:?}");
    }

    #[test]
    fn a_step_joins_two_allowances_on_a_straight_side() {
        let c = offset_loop(&[[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]], &[1.0, 0.3, 1.0, 1.0, 1.0]);
        assert!(c.iter().any(|p| (p[0] - 5.0).abs() < 1e-9 && (p[1] + 1.0).abs() < 1e-9), "{c:?}");
        assert!(c.iter().any(|p| (p[0] - 5.0).abs() < 1e-9 && (p[1] + 0.3).abs() < 1e-9), "{c:?}");
    }

    #[test]
    fn a_piece_over_itself_is_found() {
        let base = tote().remove(0);
        assert!(self_cross(&base).is_empty());
        // a strip that runs around in a spiral and over its own start
        let mut p = base.clone();
        let mut uv = Vec::new();
        let n = 40;
        for k in 0..=n {
            let a = k as f64 / n as f64 * 7.2;
            uv.push([10.0 * a.cos(), 10.0 * a.sin()]);
            uv.push([14.0 * a.cos(), 14.0 * a.sin()]);
        }
        p.uv = uv;
        p.corner = (0..n).flat_map(|k| [[2 * k, 2 * k + 1, 2 * k + 3], [2 * k, 2 * k + 3, 2 * k + 2]]).collect();
        p.bedges = (0..n).flat_map(|k| [(2 * k + 1, 2 * k + 3, 0), (2 * k + 2, 2 * k, 0)]).chain([(0, 1, 0), (2 * n + 1, 2 * n, 0)]).collect();
        let area: f64 = self_cross(&p).iter().map(|q| (1..q.len() - 1).map(|i| crate::unfold::tri_area2(q[0], q[i], q[i + 1])).sum::<f64>()).sum();
        let want = (7.2 - std::f64::consts::TAU) * (14.0 * 14.0 - 100.0) * 0.5;
        assert!((area - want).abs() < want * 0.05, "{area} for {want}");
    }

    #[test]
    fn a_tight_layout_stays_and_directions_are_kept() {
        let base = tote().remove(0);
        let f = FabricSettings { gap: 0.0, ..settings() };
        let tri = flat(&base, &[[0.0, 0.0], [20.0, 0.0], [10.0, 18.0]]);
        let mut fb = Fabric::new("A", [1, 1, 1], 1.0);
        (fb.roll_width, fb.margin) = (62.0, 0.0);
        let mut fabrics = vec![fb];
        // every other triangle is meant to lie upside down: one row when they are fitted together
        let mut isl = vec![tri; 4];
        for (i, t) in isl.iter_mut().enumerate() {
            t.dir = Some(if i % 2 == 0 { 0.0 } else { 180.0 });
        }
        let stop = std::sync::atomic::AtomicBool::new(false);
        let eff = Effort { time: std::time::Duration::from_millis(900), stop: &stop, note: &|_| {} };
        let cv = pack_with(&mut isl, &f, &mut fabrics, &[], None, &eff);
        let (ov, out) = check_layout(&isl, &f, &cv);
        assert!(ov.is_empty() && out.is_empty(), "{ov:?} {out:?}");
        let (len, part) = used(&isl, &f, &cv, 0);
        assert!(len < cut_bbox(&isl[0], &f).1[1] - cut_bbox(&isl[0], &f).0[1] + 0.1 && part > 0.7, "{len} {part}");
        for (i, t) in isl.iter().enumerate() {
            assert!((t.angle.to_degrees() - if i % 2 == 0 { 0.0 } else { 180.0 }).abs() < 1e-6);
        }
        // nothing shorter exists: packing again leaves the pieces alone
        let at: Vec<V2> = isl.iter().map(|t| t.offset).collect();
        pack_with(&mut isl, &f, &mut fabrics, &cv, None, &eff);
        assert_eq!(at, isl.iter().map(|t| t.offset).collect::<Vec<_>>());
    }

    #[test]
    fn a_roll_made_longer_by_packing_gets_short_again() {
        let base = tote().remove(0);
        let f = FabricSettings { gap: 0.0, ..settings() };
        let mut isl = vec![flat(&base, &[[0.0, 0.0], [100.0, 0.0], [100.0, 40.0], [0.0, 40.0]]); 4];
        let mut fabrics = vec![Fabric::new("A", [1, 1, 1], 1.0)];
        let cv = pack(&mut isl, &f, &mut fabrics, &[], None);
        assert_eq!(fabrics[0].length, 200.0);
        isl.truncate(2);
        let cv = pack(&mut isl, &f, &mut fabrics, &cv, None);
        assert_eq!(fabrics[0].length, 100.0);
        // a length chosen by hand stays
        fabrics[0].length = 300.0;
        pack(&mut isl, &f, &mut fabrics, &cv, None);
        assert_eq!(fabrics[0].length, 300.0);
    }

    #[test]
    fn turned_and_flipped_pieces_lie_tight_and_free() {
        let base = tote().remove(0);
        // a crooked hook, some flipped, some tilted, one pinned
        let hook = flat(&base, &[[0.0, 0.0], [30.0, 0.0], [34.0, 6.0], [12.0, 9.0], [9.0, 28.0], [0.0, 25.0]]);
        for orient in [Orient::KeepGrain, Orient::BestFit] {
            let f = FabricSettings { gap: 0.0, orient, ..settings() };
            let mut isl = vec![hook.clone(); 9];
            for (i, t) in isl.iter_mut().enumerate() {
                t.mirror = i % 3 == 0;
                t.dir = if i % 2 == 0 { Some(33.0 * i as f64) } else { None };
            }
            isl[4].pin = true;
            (isl[4].angle, isl[4].offset) = (0.3, [60.0, -40.0]);
            let mut fabrics = vec![Fabric::new("A", [1, 1, 1], 1.0)];
            let stop = std::sync::atomic::AtomicBool::new(false);
            let quick = Effort::quick();
            let long = Effort { time: std::time::Duration::from_millis(900), stop: &stop, note: &|_| {} };
            let mut last = f64::MAX;
            for eff in [&quick, &long] {
                let cv = pack_with(&mut isl, &f, &mut fabrics, &[], None, eff);
                let (ov, out) = check_layout(&isl, &f, &cv);
                assert!(ov.is_empty() && out.is_empty(), "{ov:?} {out:?}");
                for (i, t) in isl.iter().enumerate().filter(|(i, _)| i % 2 == 0 && *i != 4) {
                    assert!((t.angle.to_degrees() - 33.0 * i as f64).abs() < 1e-6);
                }
                assert_eq!((isl[4].angle, isl[4].offset), (0.3, [60.0, -40.0]));
                let len = used(&isl, &f, &cv, 0).0;
                assert!(len <= last + 0.05, "{len} {last}");
                last = len;
            }
        }
    }

    #[test]
    fn fitted_pieces_need_fewer_sheets() {
        let base = tote().remove(0);
        let f = FabricSettings { gap: 0.0, allowance: 0.0, ..settings() };
        let mut isl = vec![flat(&base, &[[0.0, 0.0], [20.0, 0.0], [10.0, 26.0]]); 3];
        for (i, t) in isl.iter_mut().enumerate() {
            t.allow = Some(0.0);
            t.dir = Some(if i == 1 { 180.0 } else { 0.0 });
        }
        let mut fb = Fabric::new("Paper", [1, 1, 1], 0.0);
        fb.kind = CanvasKind::Paper;
        fb.paper = 1;
        let mut fabrics = vec![fb];
        let cv = pack(&mut isl, &f, &mut fabrics, &[], None);
        assert_eq!(paper_cells(&isl, &f, &cv[0], 0).len(), 3);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let eff = Effort { time: std::time::Duration::from_millis(1500), stop: &stop, note: &|_| {} };
        let cv = pack_with(&mut isl, &f, &mut fabrics, &cv, None, &eff);
        let (ov, out) = check_layout(&isl, &f, &cv);
        assert!(ov.is_empty() && out.is_empty(), "{ov:?} {out:?}");
        assert_eq!(paper_cells(&isl, &f, &cv[0], 0).len(), 2);
    }

    #[test]
    fn packing_works_around_pinned_pieces() {
        let base = tote().remove(0);
        let f = settings();
        let sq = flat(&base, &[[0.0, 0.0], [20.0, 0.0], [20.0, 15.0], [0.0, 15.0]]);
        for kind in [CanvasKind::Yards, CanvasKind::Paper] {
            let mut isl = vec![sq.clone(); 7];
            let mut fb = Fabric::new("A", [1, 1, 1], 1.0);
            fb.kind = kind;
            fb.paper = 1;
            let mut fabrics = vec![fb];
            let cv = pack(&mut isl, &f, &mut fabrics, &[], None);
            isl[3].pin = true;
            isl[3].offset[1] -= 9.0;
            isl[3].offset[0] += 5.0;
            let at = isl[3].offset;
            let cv = pack(&mut isl, &f, &mut fabrics, &cv, None);
            assert_eq!(isl[3].offset, at);
            let (ov, _) = check_layout(&isl, &f, &cv);
            assert!(ov.is_empty(), "{ov:?}");
        }
    }
}
