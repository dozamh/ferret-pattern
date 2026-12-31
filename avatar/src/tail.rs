//! Tails: a tube along a curve behind the body, cut in two halves with a top and a bottom seam.
//! A tail is either sewn into a suit (its base fits the opening in the back pieces) or a piece of
//! its own, worn on a belt. A shark's ends in an upright fin whose hind edge is sewn left to right.

use crate::body::*;
use crate::field::*;
use crate::flat;
use crate::garment::*;
use crate::geom::*;
use crate::suit::Form;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TailStyle {
    None,
    Wolf,
    Fox,
    Husky,
    Cat,
    Lion,
    Raccoon,
    Skunk,
    Ferret,
    Bunny,
    Deer,
    Dragon,
    Shark,
}

/// How a style is drawn: radius and direction along its length.
struct Shape {
    /// (share of the length, share of the fullest radius)
    radius: &'static [(f32, f32)],
    /// (share of the length, degrees added to the lift; positive = curls up)
    angle: &'static [(f32, f32)],
    /// height and width compared to the round radius
    flat: (f32, f32),
}

impl TailStyle {
    pub const ALL: [TailStyle; 13] = [
        TailStyle::None,
        TailStyle::Wolf,
        TailStyle::Fox,
        TailStyle::Husky,
        TailStyle::Cat,
        TailStyle::Lion,
        TailStyle::Raccoon,
        TailStyle::Skunk,
        TailStyle::Ferret,
        TailStyle::Bunny,
        TailStyle::Deer,
        TailStyle::Dragon,
        TailStyle::Shark,
    ];
    pub fn label(self) -> &'static str {
        match self {
            TailStyle::None => "No tail",
            TailStyle::Wolf => "Wolf / dog",
            TailStyle::Fox => "Fox",
            TailStyle::Husky => "Husky (curled up)",
            TailStyle::Cat => "Cat",
            TailStyle::Lion => "Lion (tuft)",
            TailStyle::Raccoon => "Raccoon (striped)",
            TailStyle::Skunk => "Skunk (plume)",
            TailStyle::Ferret => "Ferret / otter",
            TailStyle::Bunny => "Bunny",
            TailStyle::Deer => "Deer",
            TailStyle::Dragon => "Dragon / lizard",
            TailStyle::Shark => "Shark",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            TailStyle::None => "none",
            TailStyle::Wolf => "wolf",
            TailStyle::Fox => "fox",
            TailStyle::Husky => "husky",
            TailStyle::Cat => "cat",
            TailStyle::Lion => "lion",
            TailStyle::Raccoon => "raccoon",
            TailStyle::Skunk => "skunk",
            TailStyle::Ferret => "ferret",
            TailStyle::Bunny => "bunny",
            TailStyle::Deer => "deer",
            TailStyle::Dragon => "dragon",
            TailStyle::Shark => "shark",
        }
    }
    fn shape(self) -> Shape {
        let round = (1.0, 1.0);
        match self {
            TailStyle::Fox => Shape { radius: &[(0.0, 0.40), (0.12, 0.46), (0.35, 0.78), (0.62, 1.0), (0.80, 0.84), (0.93, 0.44), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.35, -28.0), (0.7, -12.0), (1.0, 22.0)], flat: round },
            TailStyle::Husky => Shape { radius: &[(0.0, 0.55), (0.15, 0.68), (0.42, 1.0), (0.66, 0.88), (0.84, 0.56), (0.94, 0.28), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.3, 70.0), (0.65, 140.0), (1.0, 200.0)], flat: round },
            TailStyle::Cat => Shape { radius: &[(0.0, 1.0), (0.15, 0.90), (0.5, 0.80), (0.88, 0.70), (0.965, 0.50), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.35, -14.0), (0.65, 34.0), (0.85, 100.0), (1.0, 130.0)], flat: round },
            TailStyle::Lion => Shape { radius: &[(0.0, 0.62), (0.15, 0.50), (0.5, 0.42), (0.74, 0.40), (0.80, 0.58), (0.88, 1.0), (0.95, 0.68), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.35, -12.0), (0.65, 30.0), (1.0, 85.0)], flat: round },
            TailStyle::Raccoon => Shape { radius: &[(0.0, 0.50), (0.14, 0.66), (0.40, 0.96), (0.65, 1.0), (0.85, 0.84), (0.95, 0.52), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.4, -22.0), (1.0, 14.0)], flat: round },
            TailStyle::Skunk => Shape { radius: &[(0.0, 0.34), (0.12, 0.45), (0.40, 0.86), (0.68, 1.0), (0.86, 0.78), (0.95, 0.46), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.25, 34.0), (0.5, 20.0), (0.78, -45.0), (1.0, -120.0)], flat: (0.9, 1.1) },
            TailStyle::Ferret => Shape { radius: &[(0.0, 1.0), (0.20, 0.92), (0.55, 0.72), (0.85, 0.42), (0.95, 0.26), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.4, -14.0), (1.0, 16.0)], flat: (0.92, 1.05) },
            TailStyle::Bunny => Shape { radius: &[(0.0, 0.70), (0.2, 0.90), (0.5, 1.0), (0.78, 0.80), (0.93, 0.45), (1.0, 0.0)], angle: &[(0.0, 0.0), (1.0, 40.0)], flat: round },
            TailStyle::Deer => Shape { radius: &[(0.0, 0.75), (0.25, 0.95), (0.55, 1.0), (0.82, 0.62), (0.95, 0.28), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.5, -18.0), (1.0, 30.0)], flat: (0.58, 1.0) },
            TailStyle::Dragon => Shape { radius: &[(0.0, 1.0), (0.15, 0.86), (0.4, 0.60), (0.7, 0.33), (0.92, 0.13), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.3, -12.0), (0.7, 26.0), (1.0, 62.0)], flat: (1.0, 0.94) },
            TailStyle::Shark => Shape { radius: &[(0.0, 1.0), (0.25, 0.86), (0.55, 0.60), (0.85, 0.31), (1.0, 0.25)], angle: &[(0.0, 0.0), (0.4, -4.0), (0.75, 10.0), (1.0, 20.0)], flat: (1.0, 0.94) },
            _ => Shape { radius: &[(0.0, 0.55), (0.15, 0.62), (0.45, 0.98), (0.62, 1.0), (0.80, 0.80), (0.93, 0.42), (1.0, 0.0)], angle: &[(0.0, 0.0), (0.4, -24.0), (1.0, 6.0)], flat: round },
        }
    }
}

/// A colour that runs along the tail.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub color: [f32; 3],
    /// share of the girth
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TailParams {
    pub style: TailStyle,
    /// Worn on a belt (closed base) instead of sewn into the suit.
    pub belt: bool,
    pub length: f32,
    /// Girth where it meets the body, and at its fullest (cm).
    pub base_girth: f32,
    pub girth: f32,
    /// Direction at the base: 0 = straight back, positive = up (degrees).
    pub lift: f32,
    /// Share of the style's own curl.
    pub curl: f32,
    /// Position on the back, cm above (+) or below (-) the usual spot.
    pub height: f32,
    /// Left empty, to be stuffed by hand: no mold and no foam for it.
    pub empty: bool,
    pub tip: bool,
    pub tip_len: f32,
    pub stripes: u32,
    /// How many of `layer` there are besides the main colour. They lie side by side along the
    /// tail, the last one along its underside, or along its top.
    pub layers: u32,
    pub layer: [Layer; 3],
    pub layers_top: bool,
    /// Shark: height of the fin at the end (cm).
    pub fin: f32,
    /// On a belt: a firm piece that closes the base, and loops for the belt on it.
    pub cap: bool,
    pub loops: u32,
    pub belt_width: f32,
    pub pile: f32,
    pub color: [f32; 3],
    pub tip_color: [f32; 3],
}

impl Default for TailParams {
    fn default() -> Self {
        Self::preset(TailStyle::None)
    }
}

impl TailParams {
    pub fn preset(style: TailStyle) -> Self {
        let b = TailParams {
            style,
            empty: false,
            belt: false,
            length: 68.0,
            base_girth: 30.0,
            girth: 54.0,
            lift: -28.0,
            curl: 1.0,
            height: 0.0,
            tip: false,
            tip_len: 0.25,
            stripes: 0,
            layers: 0,
            layer: [Layer { color: [0.90, 0.86, 0.78], width: 0.40 }, Layer { color: [0.16, 0.15, 0.17], width: 0.20 }, Layer { color: [0.55, 0.52, 0.50], width: 0.15 }],
            layers_top: false,
            fin: 48.0,
            cap: true,
            loops: 1,
            belt_width: 4.0,
            pile: 4.0,
            color: [0.80, 0.42, 0.16],
            tip_color: [0.90, 0.86, 0.78],
        };
        let dark = [0.16, 0.15, 0.17];
        match style {
            TailStyle::Wolf => TailParams { tip: true, tip_color: dark, ..b },
            TailStyle::Fox => TailParams { length: 82.0, base_girth: 27.0, girth: 68.0, lift: -16.0, tip: true, tip_len: 0.28, ..b },
            TailStyle::Husky => TailParams { height: 1.0, length: 53.0, base_girth: 29.0, girth: 50.0, lift: -75.0, curl: 1.2, tip: true, tip_len: 0.3, ..b },
            TailStyle::Cat => TailParams { length: 88.0, base_girth: 26.0, girth: 26.0, lift: -46.0, pile: 1.5, ..b },
            TailStyle::Lion => TailParams { length: 84.0, base_girth: 24.0, girth: 40.0, lift: -46.0, tip: true, tip_len: 0.24, tip_color: [0.32, 0.18, 0.10], pile: 1.5, ..b },
            TailStyle::Raccoon => TailParams { length: 64.0, girth: 50.0, stripes: 4, tip: true, tip_len: 0.16, tip_color: dark, ..b },
            TailStyle::Skunk => TailParams { height: 2.5, length: 93.0, base_girth: 44.0, girth: 80.0, lift: 30.0, curl: 1.47, pile: 7.0, ..b },
            TailStyle::Ferret => TailParams { length: 46.0, base_girth: 32.0, girth: 32.0, lift: -34.0, tip: true, tip_len: 0.4, tip_color: dark, pile: 2.5, ..b },
            TailStyle::Bunny => TailParams { height: -2.0, length: 22.0, base_girth: 30.0, girth: 44.0, lift: -13.0, curl: 1.6, pile: 5.0, ..b },
            TailStyle::Deer => TailParams { length: 26.0, base_girth: 30.0, girth: 44.0, lift: -14.0, tip: true, tip_len: 0.3, ..b },
            TailStyle::Dragon => TailParams { length: 112.0, base_girth: 66.0, girth: 66.0, lift: -34.0, pile: 1.0, ..b },
            TailStyle::Shark => TailParams { length: 78.0, base_girth: 56.0, girth: 56.0, lift: -24.0, pile: 0.0, ..b },
            _ => b,
        }
    }
}

/// Where the tail meets the body.
pub struct Base {
    pub c: V3,
    /// outwards from the back, and upwards along it
    n: V3,
    up: V3,
    pub r: f32,
}

pub fn base_frame(form: &Form, t: &TailParams, off: f32) -> Base {
    let b = form.body;
    let y = lerp(b.lm.hip, b.lm.waist, 0.34) + t.height;
    let f = |p: V3| form.dist(p, TRUNK) - off;
    let o = v3(0.0, y, b.ring_at(y).zc);
    let c = o + v3(0.0, 0.0, -exit_ray(&f, o, v3(0.0, 0.0, -1.0), 0.4, 60.0));
    let r = t.base_girth / TAU;
    // lean of the back over the size of the base
    let z = |dy: f32| exit_ray(&f, o + v3(0.0, dy, 0.0), v3(0.0, 0.0, -1.0), 0.4, 60.0);
    let up = v3(0.0, 2.0 * r, z(-r) - z(r)).norm();
    Base { c, n: v3(0.0, up.z, -up.y), up, r }
}

impl Base {
    /// Point of the opening on the surface; a = 0 at the top, PI at the bottom, over the left side.
    pub fn rim(&self, f: &impl Fn(V3) -> f32, a: f32) -> V3 {
        let p = self.c + (self.up * a.cos() + v3(1.0, 0.0, 0.0) * a.sin()) * self.r;
        let o = p - self.n * 7.0;
        let mut q = if f(o) < 0.0 { o + self.n * exit_ray(f, o, self.n, 0.3, 25.0) } else { project(f, p, 6, 1.5) };
        if a < 1e-4 || a > PI - 1e-3 {
            q.x = 0.0;
        }
        q
    }
}

/// Bookkeeping to finish the tail after its two halves are part of a garment.
pub struct TailSeams {
    top: Vec<usize>,
    bottom: Vec<usize>,
    /// hind edge of a fin
    hind: Vec<usize>,
    /// which piece each face belongs to, and per piece its (name, fabric)
    labels: Vec<u8>,
    names: Vec<(String, usize)>,
    /// pieces of the two halves that lie side by side and may be cut as one
    whole: Vec<String>,
}

/// Upper and lower front edge and the hind edge of a shark's fin: (behind the root, above its
/// middle) as shares of its height. `r` = half the height of the root. Its filling is `blunt`: it
/// ends before the two points, where there is no room for it.
fn fin_edges(r: f32, blunt: bool) -> [Vec<(f32, f32)>; 3] {
    let cubic = |p: [(f32, f32); 4]| {
        (0..=24).map(move |i| {
            let t = i as f32 / 24.0;
            let w = [(1.0 - t).powi(3), 3.0 * t * (1.0 - t).powi(2), 3.0 * t * t * (1.0 - t), t.powi(3)];
            (0..4).fold((0.0, 0.0), |a, k| (a.0 + w[k] * p[k].0, a.1 + w[k] * p[k].1))
        })
    };
    let (up, low, notch) = ((0.66, 0.60), (0.50, -0.40), (0.34, 0.04));
    let mut hind: Vec<_> = cubic([up, (0.47, 0.46), (0.34, 0.24), notch]).collect();
    hind.extend(cubic([notch, (0.34, -0.12), (0.37, -0.27), low]).skip(1));
    let (mut high, mut under): (Vec<_>, Vec<_>) = (cubic([(0.0, r), (0.12, r + 0.015), (0.25, 0.43), up]).collect(), cubic([(0.0, -r), (0.12, -r - 0.015), (0.22, -0.28), low]).collect());
    if blunt {
        let part = |l: &[(f32, f32)], from: f32, to: f32| (0..=24).map(|i| along(l, lerp(from, to, i as f32 / 24.0))).collect::<Vec<_>>();
        (high, under) = (part(&high, 0.0, 0.90), part(&under, 0.0, 0.88));
        hind = part(&hind, 0.08, 0.92);
        hind.insert(0, high[24]);
        hind.push(under[24]);
    }
    [high, under, hind]
}

/// Point at a share of the length of a line.
fn along(line: &[(f32, f32)], x: f32) -> (f32, f32) {
    let step = |i: usize| (line[i + 1].0 - line[i].0).hypot(line[i + 1].1 - line[i].1);
    let mut left = (0..line.len() - 1).map(step).sum::<f32>() * x;
    for i in 0..line.len() - 1 {
        let l = step(i);
        if left <= l || i + 2 == line.len() {
            let k = (left / l.max(1e-6)).min(1.0);
            return (lerp(line[i].0, line[i + 1].0, k), lerp(line[i].1, line[i + 1].1, k));
        }
        left -= l;
    }
    line[0]
}

/// Where the lengthwise layers meet: net column and share of the half girth, from the top down.
fn layer_cuts(t: &TailParams, cols: usize) -> Vec<(usize, f32)> {
    let m = (t.layers as usize).min(3);
    if m == 0 {
        return vec![];
    }
    let sum: f32 = t.layer[..m].iter().map(|l| l.width.max(0.05)).sum();
    let k = (0.92 / sum).min(1.0);
    // widths from the main colour to the far side
    let mut at = 1.0 - sum * k;
    let least = if cols >= 2 * (m + 1) { 2 } else { 1 };
    let mut out: Vec<(usize, f32)> = Vec::new();
    for (j, l) in t.layer[..m].iter().enumerate() {
        let c = (at * cols as f32).round() as usize;
        let low = out.last().map_or(0, |o| o.0) + least;
        out.push((c.clamp(low, cols - least * (m - j)), at));
        at += l.width.max(0.05) * k;
    }
    if t.layers_top {
        out = out.iter().rev().map(|&(c, x)| (cols - c, 1.0 - x)).collect();
    }
    out
}

fn fabric_for(list: &mut Vec<Fabric>, name: &str, color: [f32; 3], pile: f32) -> usize {
    if let Some(i) = list.iter().position(|f| f.color == color && (f.pile - pile).abs() < 0.05) {
        return i;
    }
    list.push(Fabric { name: name.into(), color, pile, sheet: 0.0 });
    list.len() - 1
}

/// The left half of a tail before it is cut into colours: rows of `n` points from the base to the
/// end, each from the top to the bottom. Without a fin the last row is a single point.
struct Net {
    left: Panel,
    n: usize,
    rows: usize,
    /// how many rows the body has; a fin follows
    body_rows: usize,
    /// smallest radius at each row of the body
    radius: Vec<f32>,
    layers: Vec<(usize, f32)>,
}

impl Net {
    fn id(&self, k: usize, i: usize) -> usize {
        // the tip is the last point
        (k * self.n + i).min(self.left.p.len() - 1)
    }
    /// The upper and lower edge, and the hind edge of a fin.
    fn edges(&self) -> [Vec<usize>; 3] {
        let hind = if self.rows > self.body_rows { (0..self.n).map(|i| self.id(self.rows - 1, i)).collect() } else { vec![] };
        [(0..self.rows).map(|k| self.id(k, 0)).collect(), (0..self.rows).map(|k| self.id(k, self.n - 1)).collect(), hind]
    }
}

/// A tail that starts at `rim` (left half of the opening, top to bottom), or its filling.
fn net(form: &Form, t: &TailParams, base: &Base, rim: &[V3], filling: bool) -> Net {
    let sh = t.style.shape();
    let key = |k: &[(f32, f32)], x: f32| pchip(&k.iter().map(|q| q.0).collect::<Vec<_>>(), &k.iter().map(|q| q.1).collect::<Vec<_>>(), x);
    let n = rim.len();
    let shark = t.style == TailStyle::Shark;
    // a fin is a flat part of its own behind the round body of the tail
    let fin = t.fin.clamp(10.0, 120.0);
    let body_len = if shark { (t.length - 0.34 * fin).max(t.length * 0.4) } else { t.length };
    let rows = ((body_len / 2.3) as usize).clamp(9, 60) + 1;
    let fin_rows = if shark { ((fin * 0.62 / 2.6) as usize).clamp(6, 24) } else { 0 };
    let r_max = if shark { t.base_girth } else { t.girth } / TAU;
    // centre line in the mirror plane; it levels out instead of going through the floor
    let fine = 6;
    let ds = body_len / ((rows - 1) * fine) as f32;
    let mut c = base.c;
    let mut line = Vec::with_capacity(rows);
    let mut last: Option<f32> = None;
    let field = |p: V3| form.dist(p, TRUNK | LEG) - 0.5;
    for i in 0..=(rows - 1) * fine {
        let x = i as f32 / ((rows - 1) * fine) as f32;
        let r = key(sh.radius, x) * r_max;
        let mut a = (t.lift + t.curl * key(sh.angle, x)).to_radians();
        // look ahead: a tuft is thicker than the part before it
        let thick = (0..=4).map(|k| key(sh.radius, (x + k as f32 * 0.05).min(1.0))).fold(0.0, f32::max) * r_max;
        let thick = if shark { thick.max(0.42 * fin * smoothstep(0.3, 0.8, x)) } else { thick };
        let room = c.y - thick * sh.flat.0 - 1.5;
        if room < 14.0 && a.sin() < 0.35 {
            a = a.max(if room > 0.0 { -(room / 14.0) * PI * 0.5 } else { (-room * 0.12).min(0.8) });
        }
        if i % fine == 0 {
            line.push((c, a, r, x));
        }
        let mut d = v3(0.0, a.sin(), -a.cos());
        // a tail that curls back rests against the body instead of going through it
        let need = (r * sh.flat.0 * 0.95 + 0.8) * smoothstep(0.5 * base.r, 2.8 * base.r, x * body_len);
        let (g, gap) = grad(&field, c, 0.4);
        if gap < need {
            let g = v3(0.0, g.y, g.z).norm();
            d = d - g * d.dot(g).min(0.0) + g * ((need - gap) * 0.25).min(0.8);
        }
        // a thick tail cannot bend as tightly as a thin one: its inside would fold into itself
        let to = d.y.atan2(-d.z);
        let most = ds / ((0..=2).map(|k| key(sh.radius, (x + k as f32 * 0.05).min(1.0))).fold(0.0, f32::max) * r_max * sh.flat.0 * 1.15).max(1.0);
        let now = last.map_or(to, |l| l + (to - l + PI).rem_euclid(TAU) - PI);
        let now = last.map_or(now, |l| now.clamp(l - most, l + most));
        last = Some(now);
        let d = v3(0.0, now.sin(), -now.cos());
        c += d * ds;
    }
    let mut mid: Vec<V3> = line.iter().map(|l| l.0).collect();
    for _ in 0..4 {
        for k in 2..rows - 1 {
            mid[k] = mid[k].lerp((mid[k - 1] + mid[k + 1]) * 0.5, 0.5);
        }
    }
    for k in 1..rows {
        let d = mid[(k + 1).min(rows - 1)] - mid[k - 1];
        line[k].0 = mid[k];
        line[k].1 = d.y.atan2(-d.z);
    }
    let tip_id = (rows - 1) * n;
    // columns move so that the layers meet at their exact widths
    let layers = layer_cuts(t, n - 1);
    let turn = |i: usize| {
        let mut a = (0usize, 0.0f32);
        for &b in layers.iter().chain([&(n - 1, 1.0)]) {
            if i <= b.0 {
                return PI * lerp(a.1, b.1, (i - a.0) as f32 / (b.0 - a.0) as f32);
            }
            a = b;
        }
        PI
    };
    let mut pos: Vec<V3> = Vec::with_capacity(tip_id + 1);
    for (k, &(c, a, r, x)) in line.iter().enumerate() {
        if k == rows - 1 && !shark {
            pos.push(c);
            break;
        }
        let up = v3(0.0, a.cos(), a.sin());
        let w = smoothstep(0.0, 1.5 * base.r, x * body_len);
        for (i, rp) in rim.iter().enumerate() {
            if k == 0 {
                pos.push(*rp);
                continue;
            }
            let psi = turn(i);
            let q = c + up * (psi.cos() * r * sh.flat.0) + v3(1.0, 0.0, 0.0) * (psi.sin() * r * sh.flat.1);
            let mut p = (*rp + (c - base.c)).lerp(q, w);
            if field(p) < 0.0 && x < 0.8 && !(shark && x > 0.5) {
                p = project(&field, p, 5, 2.0);
            }
            if i == 0 || i == n - 1 {
                p.x = 0.0;
            }
            pos.push(p);
        }
    }
    // smooth the part that was moved off the body
    for _ in 0..8 {
        let cur = pos.clone();
        for k in 1..rows - 1 {
            for i in 0..n {
                let g = |k: usize, i: usize| if k == rows - 1 && !shark { cur[tip_id] } else { cur[k * n + i] };
                let side = if i == 0 { v3(0.0, cur[k * n + 1].y, cur[k * n + 1].z) * 2.0 } else if i == n - 1 { v3(0.0, cur[k * n + n - 2].y, cur[k * n + n - 2].z) * 2.0 } else { g(k, i - 1) + g(k, i + 1) };
                let ends = 1.0 - smoothstep(0.35, 0.6, k as f32 / rows as f32);
                let avg = (g(k - 1, i) + g(k + 1, i)) * 0.5;
                let q = cur[k * n + i];
                let mut p = q + (avg * 0.7 + side * 0.15 - q) * (0.5 * ends);
                if i == 0 || i == n - 1 {
                    p.x = 0.0;
                }
                pos[k * n + i] = p;
            }
        }
    }
    if shark {
        let (c, a, r, _) = line[rows - 1];
        let (back, up) = (v3(0.0, a.sin(), -a.cos()), v3(0.0, a.cos(), a.sin()));
        let [high, low, hind] = fin_edges(r / fin, filling);
        for k in 1..=fin_rows {
            let u = k as f32 / fin_rows as f32;
            for i in 0..n {
                let (psi, v) = (turn(i), i as f32 / (n - 1) as f32);
                let (h, l, e, root) = (along(&high, u), along(&low, u), along(&hind, v), (0.0, r / fin * psi.cos()));
                let (h0, h1, l0, l1) = (high[0], high[24], low[0], low[24]);
                let mix = |q: fn((f32, f32)) -> f32| {
                    (1.0 - u) * q(root) + u * q(e) + (1.0 - v) * q(h) + v * q(l) - (1.0 - u) * ((1.0 - v) * q(h0) + v * q(l0)) - u * ((1.0 - v) * q(h1) + v * q(l1))
                };
                // thick at the root, a round front edge and a thin hind edge
                let half = r * sh.flat.1 * (1.0 - u).powf(0.8) * psi.sin().max(0.0).powf(lerp(1.0, 0.55, u));
                let mut p = c + back * (mix(|q| q.0) * fin) + up * (mix(|q| q.1) * fin);
                p.x = if i == 0 || i == n - 1 || k == fin_rows { 0.0 } else { half };
                pos.push(p);
            }
        }
    }
    let body_rows = rows;
    let rows = rows + fin_rows;
    let id = |k: usize, i: usize| if k == rows - 1 && !shark { tip_id } else { k * n + i };
    let mut faces = Vec::new();
    for k in 0..rows - 1 {
        for i in 0..n - 1 {
            faces.push([id(k, i) as u32, id(k, i + 1) as u32, id(k + 1, i + 1) as u32, id(k + 1, i) as u32]);
        }
    }
    let flow: Vec<V3> = (0..pos.len())
        .map(|j| {
            let (k, i) = if j == tip_id && !shark { (rows - 1, 0) } else { (j / n, j % n) };
            (pos[id((k + 1).min(rows - 1), i)] - pos[id(k.saturating_sub(1), i)]).norm()
        })
        .collect();
    let mut left = Panel { name: "Tail L".into(), rows: 0, cols: 0, p: pos, faces, flow, fabric: 0 };
    // outside faces away from the centre line
    let vote: f32 = left
        .faces
        .iter()
        .take((body_rows - 1) * (n - 1))
        .enumerate()
        .map(|(j, q)| {
            let v = q.map(|i| left.p[i as usize]);
            let mid = (v[0] + v[1] + v[2] + v[3]) * 0.25;
            (v[2] - v[0]).cross(v[3] - v[1]).dot(mid - line[(j / (n - 1)).min(line.len() - 1)].0)
        })
        .sum();
    if vote < 0.0 {
        left.reverse();
    }
    let radius = line.iter().map(|l| l.2 * sh.flat.0.min(sh.flat.1)).collect();
    Net { left, n, rows, body_rows, radius, layers }
}

/// The two halves of the tail starting at `rim` (left half of the opening, top to bottom).
pub fn panels(form: &Form, t: &TailParams, base: &Base, rim: &[V3], fabrics: &mut Vec<Fabric>) -> (Panel, Panel, TailSeams) {
    let net = net(form, t, base, rim, false);
    let [top, bottom, hind] = net.edges();
    let Net { mut left, n, rows, body_rows, layers, .. } = net;
    let shark = t.style == TailStyle::Shark;
    let body_fab = fabric_for(fabrics, "Tail", t.color, t.pile);
    left.fabric = body_fab;
    let right = left.mirrored("Tail R");

    // colour bands along the length: stripes, then the tip
    let mut names = vec![("Tail".to_string(), body_fab)];
    let mut cuts: Vec<(f32, bool)> = Vec::new();
    let tip = t.tip && !shark;
    let tip_at = if tip { 1.0 - t.tip_len } else { 1.0 };
    let ns = t.stripes.min(8);
    for s in 0..ns {
        let w = tip_at / (ns as f32 + 0.5);
        cuts.push((w * (s as f32 + 0.5), true));
        cuts.push((w * (s as f32 + 1.0), false));
    }
    if tip {
        cuts.push((tip_at, true));
    }
    let mut row_cuts: Vec<(usize, bool)> = Vec::new();
    for (x, m) in cuts {
        let r = ((x * (body_rows - 1) as f32).round() as usize).clamp(2, body_rows - 3);
        if row_cuts.last().is_none_or(|l| r > l.0 + 1) {
            row_cuts.push((r, m));
        }
    }
    let mut bands = vec![0u8; rows - 1];
    if !row_cuts.is_empty() {
        let mark = fabric_for(fabrics, "Tail markings", t.tip_color, t.pile);
        for (i, &(r, m)) in row_cuts.iter().enumerate() {
            let last = i + 1 == row_cuts.len();
            let name = if m && last && tip { "Tail tip".to_string() } else if m { format!("Tail stripe {}", i / 2 + 1) } else { format!("Tail part {}", i / 2 + 2) };
            names.push((name, if m { mark } else { body_fab }));
            bands[r..].fill(names.len() as u8 - 1);
        }
    }
    // the fin is a flat piece; the bend at its root is cut into the seam
    if shark {
        let fab = if t.tip { fabric_for(fabrics, "Tail markings", t.tip_color, t.pile) } else { body_fab };
        names.push(("Tail fin".into(), fab));
        bands[body_rows - 1..].fill(names.len() as u8 - 1);
    }
    let mut labels: Vec<u8> = bands.iter().flat_map(|&b| std::iter::repeat_n(b, n - 1)).collect();
    // lengthwise layers go under the rings, the tip and the fin
    let mut whole = Vec::new();
    let plain: Vec<u8> = (0..names.len() as u8).filter(|&b| names[b as usize].1 == body_fab && names[b as usize].0 != "Tail fin").collect();
    for j in 0..layers.len() {
        // counted from the main colour outwards, and its columns
        let (l, from, to) = if t.layers_top { (layers.len() - 1 - j, if j == 0 { 0 } else { layers[j - 1].0 }, layers[j].0) } else { (j, layers[j].0, layers.get(j + 1).map_or(n - 1, |c| c.0)) };
        let fab = fabric_for(fabrics, &format!("Tail layer {}", l + 1), t.layer[l].color, t.pile);
        for &b in &plain {
            let part = if b == 0 { String::new() } else { format!(" part {}", names[b as usize].0.rsplit(' ').next().unwrap_or("2")) };
            names.push((format!("Tail layer {}{part}", l + 1), fab));
            let new = names.len() as u8 - 1;
            for (i, q) in labels.iter_mut().enumerate() {
                if *q == b && (from..to).contains(&(i % (n - 1))) {
                    *q = new;
                }
            }
            if l + 1 == layers.len() {
                whole.push(names[new as usize].0.clone());
            }
        }
    }
    let seams = TailSeams { top, bottom, hind, labels, names, whole };
    (left, right, seams)
}

impl TailSeams {
    /// Add the tail's own seams to the garment and cut its markings. `first` = left half.
    pub fn finish(self, g: &mut Garment, first: usize) {
        for (name, ids) in [("Tail top", &self.top), ("Tail bottom", &self.bottom), ("Tail fin edge", &self.hind)] {
            if ids.is_empty() {
                continue;
            }
            g.seams.push(Seam { name: name.into(), a: EdgeRef { panel: first, idx: ids.clone() }, b: EdgeRef { panel: first + 1, idx: ids.clone() } });
        }
        if self.names.len() > 1 {
            for (pi, sd) in [(first, "L"), (first + 1, "R")] {
                let parts: Vec<(u8, String, usize, String)> = self.names.iter().enumerate().skip(1).map(|(i, (n, f))| (i as u8, format!("{n} {sd}"), *f, format!("Tail marking {sd}"))).collect();
                g.split_panel(pi, &self.labels, &parts);
            }
        }
        // the layer in the middle is one piece where it lies flat enough
        for name in &self.whole {
            let find = |g: &Garment, sd: &str| g.panels.iter().position(|p| p.name == format!("{name} {sd}"));
            if let (Some(a), Some(b)) = (find(g, "L"), find(g, "R")) {
                let mut one = g.clone();
                one.merge_panels(a.min(b), a.max(b), name);
                if flat::unfold(&one.panels[a.min(b)]).is_some_and(|f| f.strain < 0.10) {
                    *g = one;
                }
            }
        }
    }
}

/// Room for the thickness of a belt, and how much of each end of a loop is sewn down (cm).
const BELT_ROOM: f32 = 1.0;
const LOOP_END: f32 = 1.5;

/// The loops on the cap: size of one (across, along) and where they sit, from the middle outwards.
pub fn belt_loops(t: &TailParams) -> Option<((f32, f32), Vec<f32>)> {
    if !t.cap || t.loops == 0 {
        return None;
    }
    let r = t.base_girth / TAU;
    let n = t.loops.min(3) as f32;
    let wide = (1.5 * r / (1.6 * n - 0.6)).clamp(1.5, if n < 2.0 { 5.0 } else { 3.0 });
    let far = if n < 2.0 { 0.0 } else { (0.80 * r - wide * 0.5).max(wide * 0.55 * (n - 1.0)) };
    let at = (0..n as usize).map(|i| if n < 2.0 { 0.0 } else { far * (2.0 * i as f32 / (n - 1.0) - 1.0) }).collect();
    Some(((wide, t.belt_width + BELT_ROOM + 2.0 * LOOP_END), at))
}

/// Widest belt whose loop still fits on the cap (cm).
pub fn widest_belt(t: &TailParams) -> f32 {
    t.base_girth / TAU * 2.0 - BELT_ROOM - 2.0 * LOOP_END
}

/// Where a tail on a belt begins, and the left half of its edge, top to bottom.
fn belt_base(form: &Form, t: &TailParams, off: f32) -> (Base, Vec<V3>) {
    let base = base_frame(form, t, off + if belt_loops(t).is_some() { 1.6 } else { 0.6 });
    let n = ((t.base_girth * 0.5 / 1.9).round() as usize).clamp(7, 24);
    let lean = base.n;
    let rim: Vec<V3> = (0..n)
        .map(|i| {
            let a = PI * i as f32 / (n - 1) as f32;
            let mut p = base.c + lean * 0.6 + (base.up * a.cos() + v3(1.0, 0.0, 0.0) * a.sin()) * base.r;
            if i == 0 || i == n - 1 {
                p.x = 0.0;
            }
            p
        })
        .collect();
    (base, rim)
}

/// What fills a tail: one shape, whatever its colours are.
pub struct Core {
    net: Net,
    /// outwards from each point
    out: Vec<V3>,
    /// how far a point may move inwards
    room: Vec<f32>,
}

/// `sewn` into the back of a suit that is `off` away from the padded body, or else on a belt.
pub fn core(form: &Form, t: &TailParams, sewn: bool, off: f32) -> Core {
    let plain = TailParams { layers: 0, ..t.clone() };
    let (base, rim) = if sewn {
        let base = base_frame(form, t, off);
        let n = ((t.base_girth * 0.5 / 1.9).round() as usize).clamp(7, 24);
        let rim = (0..n).map(|i| base.rim(&|p| form.dist(p, TRUNK) - off, PI * i as f32 / (n - 1) as f32)).collect();
        (base, rim)
    } else {
        belt_base(form, t, off)
    };
    let net = net(form, &plain, &base, &rim, true);
    let p = &net.left.p;
    let mut out = vec![V3::default(); p.len()];
    for f in &net.left.faces {
        let v = f.map(|i| p[i as usize]);
        let w = (v[2] - v[0]).cross(v[3] - v[1]);
        f.iter().for_each(|&i| out[i as usize] += w);
    }
    let mut room: Vec<f32> = (0..p.len()).map(|i| net.radius.get(i / net.n).copied().unwrap_or(p[i].x)).collect();
    for (o, p) in out.iter_mut().zip(p) {
        // the two halves meet in the middle
        if p.x == 0.0 {
            o.x = 0.0;
        }
        *o = o.norm();
    }
    // the base may lie slanted on the body: there it is made smaller, not moved along
    for k in 0..2 {
        let row = k * net.n..(k + 1) * net.n;
        let mid = p[row.clone()].iter().fold(V3::default(), |s, &q| s + v3(0.0, q.y, q.z)) * (1.0 / net.n as f32);
        row.for_each(|i| out[i] = (p[i] - mid).norm());
    }
    // the edges of a fin and the tip move inwards too, or the filling would show at the seams
    let (n, last) = (net.n, net.rows - 1);
    let mut inset = |i: usize, to: &[usize]| {
        let way = to.iter().fold(V3::default(), |s, &q| s + p[q] - p[i]) * (1.0 / to.len() as f32);
        let way = v3(0.0, way.y, way.z);
        (out[i], room[i]) = (-way.norm(), way.len() * 0.9);
    };
    if last < net.body_rows {
        inset(net.id(last, 0), &[net.id(last - 1, 0), net.id(last - 1, n - 1)]);
    }
    for k in net.body_rows..net.rows {
        for i in 0..n {
            let to: Vec<usize> = [(i == 0).then(|| net.id(k, 1)), (i == n - 1).then(|| net.id(k, n - 2)), (k == last).then(|| net.id(k - 1, i))].into_iter().flatten().collect();
            if !to.is_empty() {
                inset(net.id(k, i), &to);
            }
        }
    }
    Core { net, out, room }
}

impl Core {
    /// The left half, moved inwards as far as there is room.
    pub fn half(&self, deep: f32) -> Panel {
        let mut q = self.net.left.clone();
        for ((p, o), r) in q.p.iter_mut().zip(&self.out).zip(&self.room) {
            *p = *p - *o * deep.min(r * 0.5);
        }
        q
    }
    /// The upper and lower edge, and the hind edge of a fin.
    pub fn edges(&self) -> [Vec<usize>; 3] {
        self.net.edges()
    }
    /// Points across a row, and in it the left half of the base.
    pub fn across(&self) -> usize {
        self.net.n
    }
    /// Row and column of each face as shares of the net, and whether it belongs to a fin.
    pub fn at(&self) -> Vec<(f32, f32, bool)> {
        let (n, last) = (self.net.n - 1, self.net.body_rows - 1);
        (0..self.net.left.faces.len()).map(|f| (((f / n) as f32 + 0.5) / last as f32, ((f % n) as f32 + 0.5) / n as f32, f / n >= last)).collect()
    }
    /// The longest stretch of the body that is more than `r` thick from the middle, as faces.
    pub fn thicker(&self, r: f32) -> Option<std::ops::Range<usize>> {
        let mut best = 0..0;
        let mut from = 0;
        for k in 0..=self.net.body_rows {
            if self.net.radius.get(k).is_none_or(|q| *q < r) {
                if k - from > best.len() {
                    best = from..k;
                }
                from = k + 1;
            }
        }
        (best.len() > 3).then(|| best.start * (self.net.n - 1)..(best.end - 1) * (self.net.n - 1))
    }
    /// The round piece that closes the base, along the left half of its edge.
    pub fn base(&self, rim: &[V3]) -> Panel {
        let mut q = disc(rim, V3::default());
        // two faces run along a common edge in opposite ways
        if self.net.left.faces.iter().any(|f| (0..4).any(|k| (f[k], f[(k + 1) % 4]) == (0, 1))) {
            q.faces.iter_mut().for_each(|f| *f = [f[0], f[2], f[1], f[1]]);
        }
        q
    }
    /// Radius at the thickest place.
    pub fn thick(&self) -> f32 {
        self.net.radius.iter().copied().fold(0.0, f32::max)
    }
}

/// A round piece that closes the base: the left edge of `n` points top to bottom, the right one
/// back up, and a point in the middle. Its outside looks towards the body.
pub fn disc(rim: &[V3], lean: V3) -> Panel {
    let n = rim.len();
    let mut p = rim.to_vec();
    p.extend((1..n - 1).rev().map(|i| rim[i].mirror_x()));
    let m = p.len();
    p.push(p.iter().fold(V3::default(), |s, &q| s + q) * (1.0 / m as f32));
    let faces: Vec<[u32; 4]> = (0..m as u32).map(|i| [m as u32, i, (i + 1) % m as u32, (i + 1) % m as u32]).collect();
    let mut q = Panel { name: String::new(), rows: 0, cols: 0, flow: vec![(rim[n - 1] - rim[0]).norm(); p.len()], fabric: 0, faces, p };
    let v = q.faces[0].map(|i| q.p[i as usize]);
    if (v[1] - v[0]).cross(v[2] - v[0]).dot(lean) > 0.0 {
        q.faces.iter_mut().for_each(|f| *f = [f[0], f[2], f[1], f[1]]);
    }
    q
}

/// The disc's point for each point of the right edge.
pub fn disc_right(n: usize) -> Vec<usize> {
    (0..n).map(|i| if i == 0 { 0 } else if i == n - 1 { n - 1 } else { 2 * n - 2 - i }).collect()
}

/// A tail of its own, to be worn on a belt.
pub fn build_belt_tail(form: &Form, t: &TailParams, off: f32) -> Garment {
    let loops = belt_loops(t);
    let (base, rim) = belt_base(form, t, off);
    let (n, lean) = (rim.len(), base.n);
    let mut g = Garment { name: "Tail".into(), panels: vec![], seams: vec![], edges: vec![], fabrics: vec![], marks: vec![] };
    let (l, r, seams) = panels(form, t, &base, &rim, &mut g.fabrics);
    g.panels = vec![l, r];
    let whole: Vec<usize> = (0..n).collect();
    if t.cap {
        g.fabrics.push(Fabric { name: "Canvas".into(), color: [0.44, 0.41, 0.36], pile: 0.0, sheet: 0.0 });
        let canvas = g.fabrics.len() - 1;
        g.panels.push(Panel { name: "Tail cap".into(), fabric: canvas, ..disc(&rim, lean) });
        let right = disc_right(n);
        g.seams.push(Seam { name: "Tail base L".into(), a: EdgeRef { panel: 2, idx: whole.clone() }, b: EdgeRef { panel: 0, idx: whole.clone() } });
        g.seams.push(Seam { name: "Tail base R".into(), a: EdgeRef { panel: 2, idx: right }, b: EdgeRef { panel: 1, idx: whole } });
        // loops lie on the side of the body and stand off it by the thickness of the belt
        if let Some(((wide, long), at)) = loops {
            const ROWS: usize = 11;
            for (k, x) in at.iter().enumerate() {
                let p: Vec<V3> = (0..ROWS * 2)
                    .map(|i| {
                        let (r, c) = (i / 2, i % 2);
                        let up = long * (0.5 - r as f32 / (ROWS - 1) as f32);
                        let high = 0.12 + 0.8 * (1.0 - smoothstep(0.5 * long - LOOP_END - 1.2, 0.5 * long - LOOP_END + 0.3, up.abs()));
                        base.c + lean * (0.6 - high) + base.up * up + v3(x + wide * (c as f32 - 0.5), 0.0, 0.0)
                    })
                    .collect();
                let faces = (0..ROWS as u32 - 1).map(|r| [2 * r, 2 * r + 1, 2 * r + 3, 2 * r + 2]).collect();
                let mut q = Panel { name: if at.len() > 1 { format!("Belt loop {}", k + 1) } else { "Belt loop".into() }, rows: 0, cols: 0, flow: vec![base.up * -1.0; p.len()], fabric: canvas, faces, p };
                let v = q.faces[0].map(|i| q.p[i as usize]);
                if (v[2] - v[0]).cross(v[3] - v[1]).dot(lean) > 0.0 {
                    q.reverse();
                }
                let edge = (0..ROWS).map(|r| 2 * r).chain((0..ROWS).rev().map(|r| 2 * r + 1)).chain([0]).collect();
                g.edges.push(OpenEdge { name: q.name.clone(), parts: vec![EdgeRef { panel: g.panels.len(), idx: edge }] });
                g.panels.push(q);
            }
        }
    } else {
        g.edges.push(OpenEdge { name: "Tail base".into(), parts: (0..2).map(|panel| EdgeRef { panel, idx: whole.clone() }).collect() });
    }
    seams.finish(&mut g, 0);
    g
}
