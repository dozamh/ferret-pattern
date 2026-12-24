//! A project: the client, the outfit and the suit's padding and tail. Building one gives
//! everything the window shows and the exports write; it runs on a background thread so the
//! window stays quick while sliders move.

use crate::Args;
use crate::app::Layers;
use crate::body::{self, Body, LEG, TRUNK, tape_around};
use crate::export::ExportOptions;
use crate::field::{exit_ray, par_map};
use crate::flat::{self, Flat};
use crate::foam::{self, Padding};
use crate::fur;
use crate::garment::*;
use crate::geom::*;
use crate::marks::Assembly;
use crate::measure::{BodyBase, Measurements};
use crate::nest::{self, Effort, Pose, Shape, Turns};
use crate::render::Strand;
use crate::suit::{Chest, Closure, Cover, Form, HOCK_HIGH, HOCK_OUT, Make, PadGroup, Pads, SuitParams, build_suit};
use crate::tail::{self, TailParams, TailStyle, build_belt_tail};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

const FORMAT: &str = "ferret-avatar-1";

/// Everything that defines the result (shared by the window and the command-line export).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub m: Measurements,
    pub top: TopParams,
    pub bottom: BottomParams,
    pub suit: SuitParams,
    pub tail: TailParams,
}

/// The bare avatar.
impl Default for State {
    fn default() -> Self {
        State { m: Measurements::female(), top: TopParams::preset(TopStyle::None), bottom: BottomParams::preset(BottomStyle::None), suit: SuitParams::default(), tail: TailParams::default() }
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    project: State,
    #[serde(default)]
    setup: Setup,
}

/// How the program was set up with a project. What is not in the file stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    #[serde(deserialize_with = "lenient")]
    pub inch: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub layers: Option<Layers>,
    #[serde(deserialize_with = "lenient")]
    pub export: Option<ExportOptions>,
}

/// Something this version does not know must not keep a project from opening.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

impl State {
    pub fn from_args(a: &Args) -> State {
        let mut st = State { m: if a.male { Measurements::male() } else { Measurements::female() }, ..Default::default() };
        if let Some(p) = &a.client {
            match State::load(p) {
                Ok(Opened::Project(s, _)) => st = *s,
                Ok(Opened::Client(m)) => st.m = m,
                Err(e) => eprintln!("{}: {e}", p.display()),
            }
        }
        /// The one with that name; says so when there is none.
        fn find<T>(all: impl IntoIterator<Item = T>, name: impl Fn(&T) -> String, want: &Option<String>) -> Option<T> {
            let plain = |s: &str| s.to_lowercase().replace(['-', '_'], " ");
            let want = want.as_ref()?;
            let mut known = Vec::new();
            for x in all {
                if plain(&name(&x)) == plain(want) {
                    return Some(x);
                }
                known.push(plain(&name(&x)));
            }
            eprintln!("There is no \"{want}\". Known: {}", known.join(", "));
            None
        }
        if let Some(s) = find(TopStyle::ALL, |s| s.key().into(), &a.top) {
            st.pick_top(s);
        }
        if let Some(s) = find(BottomStyle::ALL, |s| s.key().into(), &a.bottom) {
            st.bottom = BottomParams::preset(s);
        }
        if let Some(s) = find(TailStyle::ALL, |s| s.key().into(), &a.tail) {
            st.pick_tail(s);
        }
        st.tail.empty |= a.empty_tail;
        if let Some(c) = find(Cover::ALL, |c| c.label().into(), &a.covers) {
            st.suit.covers = c;
        }
        if let Some(c) = find(Chest::ALL, |c| c.label().into(), &a.chest) {
            st.suit.chest = c;
        }
        // thighs=4.5,calves: which pads, and how thick
        for w in a.pads.iter().flat_map(|l| l.split(',')) {
            let (name, cm) = w.split_once('=').map_or((w, None), |(n, v)| (n, v.trim().parse::<f32>().ok()));
            let all = name.trim() == "all";
            let hits: Vec<_> = Pads::FIELDS.iter().filter(|f| all || f.key == name.trim() || f.name.eq_ignore_ascii_case(name.trim())).collect();
            if hits.is_empty() && !matches!(name.trim(), "none" | "") {
                eprintln!("There is no pad \"{name}\". Known: all, {}", Pads::FIELDS.map(|f| f.key).join(", "));
            }
            for f in hits {
                *(f.on)(&mut st.suit.on) = true;
                if let Some(cm) = cm {
                    *(f.get)(&mut st.suit.pads) = cm.clamp(0.0, f.most);
                }
            }
        }
        if let Some(m) = find([Make::Print, Make::Foam], |m| format!("{m:?}"), &a.filling) {
            st.suit.filling.make = m;
        }
        st.suit.calves &= !a.no_calves;
        if a.digi {
            st.suit.set_digi(true);
        }
        st.suit.digi |= st.suit.on.thighs || st.suit.on.calves;
        st
    }

    /// Switch the top; suits bring their own padding, tail and an open pose. Says what else changed.
    pub fn pick_top(&mut self, s: TopStyle) -> Option<String> {
        self.top = TopParams::preset(s);
        if !s.is_suit() {
            return None;
        }
        self.suit = SuitParams { chest: Chest::usual(self.m.base), filling: self.suit.filling, ..SuitParams::preset(s) };
        let mut said = Vec::new();
        if s == TopStyle::Fursuit {
            if self.tail.style == TailStyle::None {
                self.tail = TailParams::preset(TailStyle::Wolf);
                said.push("added a tail");
            }
            self.tail.belt = false;
            self.tail.color = self.suit.color;
            if self.m.arm_angle < 45.0 || self.m.leg_angle < 7.0 {
                self.m.arm_angle = self.m.arm_angle.max(45.0);
                self.m.leg_angle = self.m.leg_angle.max(7.0);
                said.push("opened the pose so the padding has room");
            }
        }
        let extra = if said.is_empty() { String::new() } else { format!(" Also {}.", said.join(" and ")) };
        Some(format!("{} on; it covers the legs, so the bottom is left out.{extra}", s.label()))
    }

    pub fn pick_tail(&mut self, s: TailStyle) {
        let old = self.tail.clone();
        self.tail = TailParams { belt: old.belt, empty: old.empty, cap: old.cap, loops: old.loops, belt_width: old.belt_width, ..TailParams::preset(s) };
        if self.top.style.is_suit() {
            self.tail.color = self.suit.color;
            if self.suit.pile == 0.0 {
                self.tail.pile = 0.0;
            }
        } else if old.style != TailStyle::None {
            self.tail.color = old.color;
        }
    }

    /// What a project file holds.
    pub fn to_text(&self, setup: &Setup) -> String {
        serde_json::to_string_pretty(&File { format: FORMAT.into(), project: self.clone(), setup: setup.clone() }).unwrap_or_default()
    }

    pub fn save(&self, p: &Path, setup: &Setup) -> Result<(), String> {
        std::fs::write(p, self.to_text(setup)).map_err(|e| e.to_string())
    }

    /// Opens a project, or a file with only a client's measurements.
    pub fn load(p: &Path) -> Result<Opened, String> {
        let txt = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
        let mut v: serde_json::Value = serde_json::from_str(&txt).map_err(|e| format!("not a JSON file ({e})"))?;
        if v.get("project").is_some() {
            v.pointer_mut("/project/suit").map(update_suit);
            let mut f: File = serde_json::from_value(v).map_err(|e| e.to_string())?;
            f.project.m.sanitize();
            return Ok(Opened::Project(Box::new(f.project), f.setup));
        }
        if v.get("height").is_none() && v.get("bust").is_none() {
            return Err("there are no measurements in it".into());
        }
        let mut m: Measurements = serde_json::from_value(v).map_err(|e| e.to_string())?;
        m.sanitize();
        Ok(Opened::Client(m))
    }

    /// The tail is part of the suit; without a suit's back to sew it to it is worn on a belt.
    pub fn tail_sewn_in(&self) -> bool {
        self.tail.style != TailStyle::None && !self.tail.belt && self.top.style.is_suit() && self.suit.covers.legs()
    }

    pub fn has_bottom(&self) -> bool {
        !self.top.style.is_suit() && self.bottom.style != BottomStyle::None
    }
}

/// Suits from older versions of the program.
fn update_suit(s: &mut serde_json::Value) {
    single_pads(s);
    // arms and legs once shared the colour of their markings
    if let (None, Some(c)) = (s.get("sock_color"), s.get("mark_color").cloned()) {
        s["sock_color"] = c;
    }
    // padded legs are always digitigrade now
    let legs = ["/on/thighs", "/on/calves"].iter().any(|k| s.pointer(k).and_then(|v| v.as_bool()) == Some(true));
    if legs {
        s["digi"] = true.into();
    }
    // the hock once went further than looked right
    for (k, lo, hi) in [("digi_calf", *HOCK_OUT.start(), *HOCK_OUT.end()), ("hock", *HOCK_HIGH.start(), *HOCK_HIGH.end())] {
        if let Some(v) = s.get(k).and_then(|v| v.as_f64()).filter(|v| *v < lo as f64 - 1e-4 || *v > hi as f64 + 1e-4) {
            s[k] = v.clamp(lo as f64, hi as f64).into();
        }
    }
}

/// Suits from before every pad had its own switch and thigh and calf were apart.
fn single_pads(s: &mut serde_json::Value) {
    let num = |s: &serde_json::Value, k: &str, d: f64| s.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
    let is = |s: &serde_json::Value, k: &str| s.get(k).and_then(|v| v.as_bool()).unwrap_or(true);
    if s.get("on").is_some() || s.get("pads").is_none() {
        return;
    }
    let amount = num(s, "pad_amount", 1.0);
    // a digitigrade leg was one piece of foam over thigh and calf
    let digi = is(s, "digi") && is(s, "pad_legs");
    let mut on = serde_json::Map::new();
    for f in &Pads::FIELDS {
        let group = match f.group {
            PadGroup::Chest => "pad_chest",
            PadGroup::Arms => "pad_arms",
            PadGroup::Hips => "pad_hips",
            PadGroup::Legs => "pad_legs",
        };
        let cm = num(&s["pads"], f.key, 0.0) * amount;
        let used = is(s, group) && (cm > 0.05 || (f.group == PadGroup::Legs && digi));
        on.insert(f.key.into(), used.into());
        if used {
            s["pads"][f.key] = cm.into();
        }
    }
    let strength = num(s, "digi_amount", 1.0);
    s["digi_calf"] = strength.into();
    s["on"] = on.into();
}

pub enum Opened {
    Project(Box<State>, Setup),
    Client(Measurements),
}

// ---------------------------------------------------------------- building

/// The avatar with its picture and tape lines.
pub struct Person {
    m: Measurements,
    draft: bool,
    pub body: Body,
    pub mesh: Mesh,
    pub tapes: Vec<(&'static str, Vec<V3>)>,
    /// tape from the shoulder through the legs and back up
    pub trunk_loop: f32,
}

pub struct SeamView {
    pub name: String,
    pub pts: Vec<V3>,
    pub len: f32,
}

pub struct View {
    pub mesh: Mesh,
    /// one tint per panel instead of the fabric colours
    pub tints: Vec<[f32; 3]>,
    pub tinted: bool,
    pub seams: Vec<SeamView>,
    pub hair: Vec<Strand>,
}

impl View {
    pub fn show_tints(&mut self, on: bool) {
        if self.tinted != on {
            std::mem::swap(&mut self.mesh.col, &mut self.tints);
            self.tinted = on;
        }
    }
}

#[derive(Clone, Debug)]
pub struct FitRow {
    pub name: &'static str,
    pub client: f32,
    pub avatar: f32,
    /// girth over the padding, when there is any
    pub padded: Option<f32>,
    pub garment: Option<f32>,
}

/// Fabric needed in one colour.
#[derive(Clone, Debug)]
pub struct Yardage {
    pub name: String,
    pub color: [f32; 3],
    pub pile: f32,
    pub pieces: Vec<Laid>,
    /// To buy off a roll of `ROLL` cm.
    pub metres: f32,
    /// How much of that the pieces cover, with their seam allowance.
    pub filled: f32,
    /// How the pieces may lie, and what is cut around them.
    pub lay: Lay,
}

/// How pieces are cut from their material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lay {
    /// Seam allowance and the room between two pieces (cm).
    pub allowance: f32,
    pub apart: f32,
    /// The piece as it is, or upside down, or either.
    pub ways: Ways,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ways {
    /// the pile runs one way
    AsIs,
    /// up on the body is up on the page, to read what is written on it
    Turned,
    Both,
}

impl Lay {
    pub const FUR: Lay = Lay { allowance: ALLOWANCE, apart: APART, ways: Ways::AsIs };
    pub const CLOTH: Lay = Lay { ways: Ways::Both, ..Lay::FUR };
    /// Foam has no allowance, and room beside the pieces for the marks.
    pub const FOAM: Lay = Lay { allowance: 0.0, apart: 2.5, ways: Ways::Turned };
}

/// A piece on the roll.
#[derive(Clone, Copy, Debug)]
pub struct Laid {
    pub garment: usize,
    pub panel: usize,
    /// Across and along the pile (cm), without seam allowance.
    pub size: (f32, f32),
    /// Its corner, from the corner of the roll.
    pub at: (f32, f32),
    /// Upside down on the roll.
    pub turned: bool,
}

impl Laid {
    /// Where a point of the flat piece lies: across the roll and down from its start (cm).
    pub fn place(&self, q: [f64; 2]) -> (f32, f32) {
        let (u, v) = (q[0] as f32, q[1] as f32);
        if self.turned { (self.at.0 + self.size.0 - u, self.at.1 + v) } else { (self.at.0 + u, self.at.1 + self.size.1 - v) }
    }
    /// The point of the flat piece that lies there.
    pub fn back(&self, x: f32, y: f32) -> [f64; 2] {
        if self.turned { [(self.at.0 + self.size.0 - x) as f64, (y - self.at.1) as f64] } else { [(x - self.at.0) as f64, (self.at.1 + self.size.1 - y) as f64] }
    }
}

/// Usual width of fur and stretch fabric (cm).
pub const ROLL: f32 = 150.0;
/// Seam allowance, selvage and room between two pieces (cm), the same as in a new Ferret Pattern
/// project.
pub const ALLOWANCE: f32 = 1.0;
pub const SELVAGE: f32 = 1.0;
pub const APART: f32 = 1.0;

/// Garments with their flat pieces, laid out on fabric.
#[derive(Clone, Copy)]
pub struct Sheet<'a> {
    pub garments: &'a [Garment],
    pub flats: &'a [Vec<Option<Flat>>],
    pub yardage: &'a [Yardage],
}

/// Flat pieces to cut from one material or more: unfolded, laid out, and how they go together.
#[derive(Default)]
pub struct Cuts {
    /// The pieces as one garment (or none).
    pub garments: Vec<Garment>,
    pub flats: Vec<Vec<Option<Flat>>>,
    pub yardage: Vec<Yardage>,
    /// Where the pieces meet and their darts, just above their surface.
    pub joins: Vec<[V3; 2]>,
    /// Which edges belong together, with their letters and marks.
    pub assembly: Assembly,
}

impl Cuts {
    pub fn sheet(&self) -> Sheet<'_> {
        Sheet { garments: &self.garments, flats: &self.flats, yardage: &self.yardage }
    }
}

/// All pieces by fabric, laid out on its roll. `lay` for all of them, or else what suits the fabric.
pub fn lay_all(garments: &[Garment], flats: &[Vec<Option<Flat>>], lay: Option<Lay>) -> Vec<Yardage> {
    let mut out: Vec<Yardage> = Vec::new();
    for (garment, g) in garments.iter().enumerate() {
        for (panel, p) in g.panels.iter().enumerate() {
            let f = &g.fabrics[p.fabric];
            let size = flats[garment][panel].as_ref().map_or_else(|| p.flat_size(), |f| f.size);
            let piece = Laid { garment, panel, size, at: (0.0, 0.0), turned: false };
            // two garments may both have a main fabric
            let taken = out.iter().any(|y| y.name == f.name);
            match out.iter_mut().find(|y| y.color == f.color && y.pile == f.pile) {
                Some(y) => y.pieces.push(piece),
                None => out.push(Yardage {
                    name: if taken { format!("{} {}", g.name, f.name.to_lowercase()) } else { f.name.clone() },
                    color: f.color,
                    pile: f.pile,
                    pieces: vec![piece],
                    metres: 0.0,
                    filled: 0.0,
                    lay: lay.unwrap_or(if f.pile > 0.0 { Lay::FUR } else { Lay::CLOTH }),
                }),
            }
        }
    }
    par_map(out.len(), 1, |k| out[k].laid(flats, &Effort::quick()))
}

impl Yardage {
    /// The same pieces laid out by their real outlines, the way Ferret Pattern packs them. A roll
    /// that is already laid out only gets shorter. Without flat pieces they are laid out as boxes.
    pub fn laid(&self, flats: &[Vec<Option<Flat>>], effort: &Effort) -> Yardage {
        let mut y = self.clone();
        let usable = (ROLL - 2.0 * SELVAGE) as f64;
        let edge = self.lay.allowance;
        let turns = match self.lay.ways {
            Ways::AsIs => vec![0.0],
            Ways::Turned => vec![PI as f64],
            Ways::Both => vec![0.0, PI as f64],
        };
        let shapes: Option<Vec<(Shape, f64)>> = y
            .pieces
            .iter()
            .map(|l| {
                // the roll runs down, so the piece is seen in a mirror there and its line runs back
                let line: Vec<[f64; 2]> = flats[l.garment][l.panel].as_ref()?.cut_line(edge).iter().rev().map(|q| [q[0], -q[1]]).collect();
                let area = nest::signed_area(&line);
                let shape = Shape::new(&[line], self.lay.apart as f64, Turns::Only(turns.clone()));
                (area > 1.0 && shape.fits(usable)).then_some((shape, area))
            })
            .collect();
        let Some(shapes) = shapes else {
            let edge = edge + self.lay.apart * 0.5;
            let cut: Vec<_> = y.pieces.iter().map(|p| (p.size.0 + 2.0 * edge, p.size.1 + 2.0 * edge)).collect();
            let (at, length) = flat::lay_out(&cut, ROLL - 2.0 * SELVAGE);
            for (p, a) in y.pieces.iter_mut().zip(at) {
                (p.at, p.turned) = ((a.0 + SELVAGE + edge, a.1 + edge), self.lay.ways == Ways::Turned);
            }
            y.metres = length / 100.0;
            y.filled = cut.iter().map(|c| c.0 * c.1).sum::<f32>() / (length * ROLL).max(1.0);
            return y;
        };
        // where a piece's own origin lies on the strip, and back
        let from: Vec<Pose> = y
            .pieces
            .iter()
            .map(|l| {
                let o = l.place([0.0, 0.0]);
                Pose { a: if l.turned { PI as f64 } else { 0.0 }, at: [(o.0 - SELVAGE) as f64, o.1 as f64] }
            })
            .collect();
        let area: f64 = shapes.iter().map(|s| s.1).sum();
        let shapes: Vec<Shape> = shapes.into_iter().map(|s| s.0).collect();
        let to = nest::pack(&shapes, &[], usable, (self.metres > 0.0).then_some(&from[..]), effort);
        let mut length = 0.0f32;
        for (l, p) in y.pieces.iter_mut().zip(&to) {
            l.turned = p.a.abs() > 1.0;
            let (x, d) = (p.at[0] as f32 + SELVAGE, p.at[1] as f32);
            l.at = if l.turned { (x - l.size.0, d) } else { (x, d - l.size.1) };
            length = length.max(l.at.1 + l.size.1 + edge);
        }
        if self.metres > 0.0 && length >= self.metres * 100.0 - 0.01 {
            return self.clone();
        }
        y.metres = length / 100.0;
        y.filled = area as f32 / (length * ROLL).max(1.0);
        y
    }
}

pub struct Built {
    pub st: State,
    pub draft: bool,
    pub person: Arc<Person>,
    pub garments: Vec<Garment>,
    pub views: Vec<View>,
    pub pads_mesh: Mesh,
    pub litres: f32,
    /// The filling in parts; without flat pieces in a draft.
    pub padding: Padding,
    pub fit: Vec<FitRow>,
    /// The flat pattern pieces, by garment and panel (none in a draft).
    pub flats: Vec<Vec<Option<Flat>>>,
    pub yardage: Vec<Yardage>,
    pub warnings: Vec<String>,
}

impl Built {
    pub fn sheet(&self) -> Sheet<'_> {
        Sheet { garments: &self.garments, flats: &self.flats, yardage: &self.yardage }
    }
}

pub const FOAM: [f32; 3] = [0.93, 0.80, 0.52];
pub const LINER: [f32; 3] = [0.62, 0.74, 0.86];

const TINTS: [[f32; 3]; 8] = [[0.36, 0.56, 0.78], [0.80, 0.50, 0.36], [0.46, 0.72, 0.46], [0.72, 0.46, 0.72], [0.82, 0.74, 0.38], [0.40, 0.72, 0.74], [0.78, 0.40, 0.48], [0.55, 0.55, 0.80]];

impl Person {
    fn new(m: &Measurements, draft: bool) -> Person {
        let body = Body::new(m);
        let mesh = body.build_mesh(if draft { 1.0 } else { 0.5 }).to_mesh(|_| body::SKIN);
        let tapes = tape_lines(&body);
        let trunk_loop = body.trunk_loop();
        Person { m: m.clone(), draft, body, mesh, tapes, trunk_loop }
    }
}

/// Where each measurement is taken, as lines just off the skin.
fn tape_lines(b: &Body) -> Vec<(&'static str, Vec<V3>)> {
    let lm = &b.lm;
    let off = |mut l: Vec<V3>, d: f32| -> Vec<V3> {
        let c = l.iter().fold(V3::default(), |a, &p| a + p) * (1.0 / l.len().max(1) as f32);
        for p in &mut l {
            *p += (*p - c).norm() * d;
        }
        if let Some(&f) = l.first() {
            l.push(f);
        }
        l
    };
    let ring = |y: f32| off(b.tape(y, if y < lm.waist { TRUNK | LEG } else { TRUNK }), 0.2);
    let leg = |y: f32| {
        let (x, z, _) = b.leg_at(y);
        off(tape_around(&|p| b.parts(p, LEG).max(-p.x), v3(x, y, z)), 0.2)
    };
    let arm = |d: f32| -> Vec<V3> {
        let (rt, rf) = b.arm_at(d);
        (0..=48).map(|i| b.arm_point(d, TAU * i as f32 / 48.0, rt + 0.2, rf + 0.2)).collect()
    };
    let f = &b.arm_frame;
    let tip = v3(b.shoulder_half, lm.shoulder + 1.0, -1.0);
    let back = |y: f32| {
        let r = b.ring_at(y);
        v3(0.0, y, r.zc - r.bb - 0.4)
    };
    let (foot, toes) = b.foot_frame();
    // head and hands
    let skull = |p: V3| b.parts(p, body::HEAD);
    let middle = v3(0.0, lm.brow, b.ring_at(lm.brow).zc + 1.0);
    let brow = |x: f32, z: f32| {
        let d = v3(x, 0.0, z);
        (middle + d * (exit_ray(&skull, middle, d, 0.3, 20.0) + 0.3)).z
    };
    let side = v3(1.0, 0.0, 0.0);
    let temple = middle + side * (exit_ray(&skull, middle, side, 0.3, 20.0) + 0.3);
    let level = v3(0.0, lm.chin + 0.498 * (lm.height - lm.chin), middle.z);
    let look = v3(b.m.eye_distance * 0.5, 0.0, 0.0);
    let eye = level + look + v3(0.0, 0.0, exit_ray(&skull, level + look, v3(0.0, 0.0, 1.0), 0.3, 20.0) + 0.4);
    let h = b.hand_frame;
    let over = |p: V3| p + h.up * (exit_ray(&|q| b.parts(q, body::HAND), p - h.up * 0.4, h.up, 0.2, 5.0) - 0.1);
    let hand = |at: &[(f32, f32)]| at.iter().map(|&(along, wide)| over(h.o + (h.dir * along + h.wide * wide) * h.len)).collect::<Vec<_>>();
    let fist = h.o + h.dir * h.knuckles;
    let knuckles: Vec<V3> = (0..=40)
        .map(|i| {
            let a = TAU * i as f32 / 40.0;
            let d = h.wide * a.cos() + h.up * a.sin();
            fist + d * (exit_ray(&|q| b.parts(q, body::HAND), fist, d, 0.2, b.m.hand_width * 0.6) + 0.2)
        })
        .collect();
    vec![
        ("height", vec![v3(-b.shoulder_half - 12.0, 0.0, 0.0), v3(-b.shoulder_half - 12.0, lm.height, 0.0)]),
        ("neck", ring(lm.neck_mid)),
        ("bust", ring(lm.bust)),
        ("underbust", ring(lm.underbust)),
        ("waist", ring(lm.waist)),
        ("hip", ring(lm.hip)),
        ("thigh", leg(lm.thigh)),
        ("knee", leg(lm.knee)),
        ("calf", leg(lm.calf)),
        ("ankle", leg(lm.ankle)),
        ("upper_arm", arm(b.arm_len * 0.34)),
        ("wrist", arm(b.arm_len)),
        ("inseam", vec![v3(0.0, 0.0, 6.0), v3(0.0, lm.crotch, 6.0)]),
        ("back_waist_length", (0..=12).map(|i| back(lerp(lm.neck, lm.waist, i as f32 / 12.0))).collect()),
        ("shoulder_width", vec![tip.mirror_x(), back(lerp(lm.shoulder, lm.neck, 0.3)), tip]),
        ("arm_length", vec![tip, f.joint + f.dir * b.arm_len + f.top * 2.5]),
        ("head", off(b.tape(lm.brow, body::HEAD), 0.2)),
        ("head_height", vec![temple + side * 3.0 + v3(0.0, lm.chin - lm.brow, 0.0), temple + side * 3.0 + v3(0.0, lm.height - lm.brow, 0.0)]),
        ("head_width", vec![v3(-temple.x, lm.brow + 1.5, brow(0.0, 1.0) + 0.6), v3(temple.x, lm.brow + 1.5, brow(0.0, 1.0) + 0.6)]),
        ("head_depth", vec![v3(temple.x + 0.8, lm.brow + 1.5, brow(0.0, 1.0)), v3(temple.x + 0.8, lm.brow + 1.5, brow(0.0, -1.0))]),
        ("eye_distance", vec![eye.mirror_x(), v3(0.0, eye.y, eye.z + 0.6), eye]),
        ("hand_length", hand(&[(0.0, 0.0), (0.5, 0.05), (1.0, 0.06)])),
        ("hand_width", knuckles.iter().filter(|p| (**p - h.o).dot(h.up) > 0.0).copied().collect()),
        ("hand_girth", knuckles.iter().chain(knuckles.first()).copied().collect()),
        ("index_finger", h.fingers[0].map(over).to_vec()),
        ("middle_finger", h.fingers[1].map(over).to_vec()),
        ("ring_finger", h.fingers[2].map(over).to_vec()),
        ("little_finger", h.fingers[3].map(over).to_vec()),
        ("thumb", h.thumb.to_vec()),
        ("foot_length", vec![foot - toes * (0.255 * b.m.foot_length) + v3(0.0, 0.3, 0.0), foot + toes * (0.74 * b.m.foot_length) + v3(0.0, 0.3, 0.0)]),
    ]
}

/// Build everything. `draft` is quicker and coarser, for while a slider moves.
pub fn build(st: &State, draft: bool, last: Option<&Arc<Person>>) -> Built {
    let mut st = st.clone();
    st.m.sanitize();
    let person = match last {
        Some(p) if p.m == st.m && (p.draft == draft || !p.draft) => p.clone(),
        _ => Arc::new(Person::new(&st.m, draft)),
    };
    let b = &person.body;
    let form = Form::new(b, &if st.top.style.is_suit() { st.suit.clone() } else { SuitParams::preset(TopStyle::Spandex) });
    let mut garments = Vec::new();
    if st.top.style.is_suit() {
        garments.push(build_suit(&form, st.top.style, &st.suit, &st.tail));
    } else {
        let (mut top, bottom) = (build_top(b, &st.top), build_bottom(b, &st.bottom));
        if let (Some(t), Some(u)) = (&mut top, &bottom) {
            t.lay_over(u, b);
        }
        garments.extend(top);
        garments.extend(bottom);
    }
    let off = if st.top.style.is_suit() { st.suit.ease_body / TAU } else { 1.0 };
    if st.tail.style != TailStyle::None && !st.tail_sewn_in() {
        garments.push(build_belt_tail(&form, &st.tail, off));
    }
    let core = (st.tail.style != TailStyle::None && !st.tail.empty).then(|| tail::core(&form, &st.tail, st.tail_sewn_in(), if st.tail_sewn_in() { off + 0.25 } else { off }));
    let views = garments.iter().map(|g| make_view(g, if draft { 25_000 } else { 90_000 })).collect();
    let fit = fit_rows(&st, b, &form, &garments);
    let warnings = warnings(&st, b, &form, &fit);
    // while something is dragged, a guess of the flat sizes is enough
    let (flats, padding): (Vec<Vec<Option<Flat>>>, Padding) = if draft {
        (garments.iter().map(|g| vec![None; g.panels.len()]).collect(), foam::build_padding(&form, &st.suit, core.as_ref(), true))
    } else {
        std::thread::scope(|s| {
            let padding = s.spawn(|| foam::build_padding(&form, &st.suit, core.as_ref(), false));
            (garments.iter().map(|g| flat::unfold_all(&g.panels)).collect(), padding.join().unwrap_or_default())
        })
    };
    let yardage = lay_all(&garments, &flats, None);
    let pads_mesh = padding.view().to_mesh(|_| FOAM);
    let litres = padding.litres();
    Built { draft, person: person.clone(), garments, views, pads_mesh, litres, padding, fit, flats, yardage, warnings, st }
}

fn make_view(g: &Garment, hairs: usize) -> View {
    let w = g.weld();
    let mesh = g.view_mesh(&w, |pi| g.fabrics[g.panels[pi].fabric].color);
    let tints = g.panels.iter().enumerate().flat_map(|(pi, p)| std::iter::repeat_n(TINTS[pi % TINTS.len()], p.p.len())).collect();
    let mut first = Vec::new();
    let mut n = 0;
    for p in &g.panels {
        first.push(n);
        n += p.p.len();
    }
    let seams = g
        .seams
        .iter()
        .map(|s| {
            let pts: Vec<V3> = s.a.idx.iter().map(|&i| mesh.pos[first[s.a.panel] + i] + mesh.nrm[first[s.a.panel] + i] * 0.25).collect();
            let len = pts.windows(2).map(|p| (p[1] - p[0]).len()).sum();
            SeamView { name: s.name.clone(), pts, len }
        })
        .collect();
    let hair = fur::strands(g, &mesh, hairs);
    View { mesh, tints, tinted: false, seams, hair }
}

fn fit_rows(st: &State, b: &Body, form: &Form, gs: &[Garment]) -> Vec<FitRow> {
    let lm = &b.lm;
    let plain = SuitParams::preset(TopStyle::Spandex);
    let skin = Form::new(b, &plain);
    let trunk = |n: &str| !["Sleeve", "Glove", "Tail", "Neck", "Throat"].iter().any(|s| n.starts_with(s));
    let sleeve = |n: &str| n.starts_with("Sleeve") || n.starts_with("Glove");
    let legs = gs.iter().any(|g| g.name == BottomStyle::Trousers.label() || g.name == BottomStyle::Shorts.label()) || (st.top.style.is_suit() && st.suit.covers.legs());
    let up = v3(0.0, 1.0, 0.0);
    let suit = st.top.style.is_suit();
    let mut rows = Vec::new();
    for (name, client, y, leg) in [
        ("Bust / chest", st.m.bust, lm.bust, false),
        ("Waist", st.m.waist, lm.waist, false),
        ("Hip", st.m.hip, lm.hip, false),
        ("Thigh", st.m.thigh, lm.thigh, true),
        ("Knee", st.m.knee, lm.knee, true),
        ("Calf", st.m.calf, lm.calf, true),
    ] {
        // a loose crotch hangs lower than the body's, so there the leg starts further down
        let down = if leg { 16 } else if suit && !st.suit.covers.body() { 3 } else { 1 };
        let cut = |k: i32| {
            let y = y - k as f32;
            gs.iter().filter_map(|g| g.girth_at(trunk, v3(0.0, y, 0.0), up, leg)).reduce(f32::max).map(|girth| (y, girth))
        };
        let garment = if leg && !legs { None } else { (0..down).find_map(cut) };
        let at = garment.map_or(y, |g| g.0);
        rows.push(FitRow { name, client, avatar: skin.girth(y, leg), padded: if form.is_bare() { None } else { Some(form.girth(at, leg)) }, garment: garment.map(|g| g.1) });
    }
    // the neck tube is measured along its upper edge
    if let Some((g, e)) = gs.iter().find_map(|g| g.edges.iter().find(|e| e.name == "Neck tube top").map(|e| (g, e))) {
        let long = e.parts.iter().map(|p| p.idx.windows(2).map(|w| (g.panels[p.panel].p[w[1]] - g.panels[p.panel].p[w[0]]).len()).sum::<f32>()).sum();
        rows.insert(0, FitRow { name: "Neck", client: st.m.neck, avatar: body::loop_len(&b.tape(lm.neck_mid, TRUNK)), padded: None, garment: Some(long) });
    }
    let f = &b.arm_frame;
    for (name, client, share) in [("Upper arm", st.m.upper_arm, 0.34), ("Wrist", st.m.wrist, 1.0)] {
        // measured just above the cuff at the wrist
        let at = if name == "Wrist" && suit { 0.97 } else { share };
        let garment = gs.iter().filter_map(|g| g.girth_at(sleeve, f.joint + f.dir * (b.arm_len * at), f.dir, true)).reduce(f32::max);
        rows.push(FitRow { name, client, avatar: skin.arm_girth(share), padded: if form.is_bare() { None } else { Some(form.arm_girth(share)) }, garment });
    }
    rows
}

/// Measurements that look like typing mistakes, and places where the result cannot be right.
fn warnings(st: &State, b: &Body, form: &Form, fit: &[FitRow]) -> Vec<String> {
    let m = &st.m;
    let mut w = Vec::new();
    let mut odd = |bad: bool, t: &str| {
        if bad {
            w.push(t.to_string());
        }
    };
    odd(m.waist > m.hip * 1.25, "The waist is much bigger than the hip. Check both.");
    odd(m.inseam < m.height * 0.39, "The inseam is short for this height. It is measured from the crotch to the floor.");
    odd(m.inseam > m.height * 0.53, "The inseam is long for this height. It is measured from the crotch to the floor.");
    odd(m.arm_length < m.height * 0.28 || m.arm_length > m.height * 0.40, "The arm length looks unusual for this height.");
    odd(m.shoulder_width < m.height * 0.18 || m.shoulder_width > m.height * 0.32, "The shoulder width looks unusual for this height.");
    odd(m.thigh > m.hip * 0.74 || m.thigh < m.hip * 0.42, "The thigh does not match the hip. Check both.");
    odd(m.knee >= m.thigh, "The knee is as big as the thigh. Check both.");
    odd(m.ankle >= m.calf, "The ankle is as big as the calf. Check both.");
    odd(m.wrist >= m.upper_arm, "The wrist is as big as the upper arm. Check both.");
    odd(m.neck > m.bust * 0.55, "The neck is big for this bust. Check both.");
    odd(m.head < m.height * 0.27 || m.head > m.height * 0.42, "The head girth looks unusual for this height.");
    odd(m.head_width >= m.head_depth, "The head is wider than it is deep. Check both.");
    odd(m.hand_length < m.height * 0.085 || m.hand_length > m.height * 0.13, "The hand length looks unusual for this height.");
    odd(m.hand_girth < m.hand_width * 1.9 || m.hand_girth > m.hand_width * 3.2, "The hand girth does not match the hand width. Check both.");
    odd(m.foot_length < m.height * 0.12 || m.foot_length > m.height * 0.18, "The foot length looks unusual for this height.");
    for r in fit {
        if (r.avatar - r.client).abs() > (r.client * 0.02).max(1.2) {
            w.push(format!("The avatar's {} came out at {:.1} cm instead of {:.1}: the other measurements leave no room for it.", r.name.to_lowercase(), r.avatar, r.client));
        }
    }
    if !form.is_bare() {
        let f = &b.arm_frame;
        let hits = [0.55, 0.75, 0.95].iter().any(|&k| {
            let p = f.joint + f.dir * (b.arm_len * k);
            form.dist(p, TRUNK | LEG) < form.arm_girth(k) / TAU + 0.5
        });
        if hits {
            w.push("The padding pushes against the arms. Open the arms under Pose for a clean fit.".into());
        }
    }
    let s = &st.suit;
    let neck = m.neck + 3.0 + s.collar_ease;
    if st.top.style.is_suit() && s.covers.body() && s.closure == Closure::None && s.reduction < 1.0 && neck < m.head {
        w.push(format!("Without a zip the head ({:.0} cm) has to go through the neck ({neck:.0} cm). Add a zip under Seams.", m.head));
    }
    if st.top.style.is_suit() && st.suit.reduction > 0.5 && st.suit.pile > 0.0 {
        w.push("Fur backing hardly stretches. Set 'Cut smaller' to 0 % for fur.".into());
    }
    w
}

// ---------------------------------------------------------------- background thread

pub struct Worker {
    tx: Sender<(State, bool)>,
    rx: Receiver<Result<Box<Built>, String>>,
    pub busy: bool,
}

impl Worker {
    pub fn new(ctx: eframe::egui::Context) -> Worker {
        let (tx, jobs) = channel::<(State, bool)>();
        let (out, rx) = channel();
        std::thread::spawn(move || {
            let mut last: Option<Arc<Person>> = None;
            while let Ok(mut job) = jobs.recv() {
                while let Ok(newer) = jobs.try_recv() {
                    job = newer;
                }
                let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&job.0, job.1, last.as_ref())));
                let r = match made {
                    Ok(b) => {
                        last = Some(b.person.clone());
                        Ok(Box::new(b))
                    }
                    Err(_) => Err("These settings could not be built. Undo the last change and try a smaller step.".to_string()),
                };
                if out.send(r).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Worker { tx, rx, busy: false }
    }

    pub fn start(&mut self, st: &State, draft: bool) {
        self.busy = self.tx.send((st.clone(), draft)).is_ok();
    }

    pub fn take(&mut self) -> Option<Result<Box<Built>, String>> {
        let r = self.rx.try_iter().last();
        if r.is_some() {
            self.busy = false;
        }
        r
    }
}

pub fn base_name(b: BodyBase) -> &'static str {
    if b == BodyBase::Female { "female" } else { "male" }
}

/// All rolls of an outfit, to lay them out more tightly than there is time for while it is built:
/// those of the garments, of the foam and of the liner.
pub struct Rolls {
    flats: [Vec<Vec<Option<Flat>>>; 3],
    yards: [Vec<Yardage>; 3],
}

impl Rolls {
    pub fn of(b: &Built) -> Rolls {
        let (f, l) = (&b.padding.foam, &b.padding.liner);
        Rolls { flats: [b.flats.clone(), f.flats.clone(), l.flats.clone()], yards: [b.yardage.clone(), f.yardage.clone(), l.yardage.clone()] }
    }

    /// Lay out one roll after the other until `stop`, and give each one away when it is done.
    pub fn tighten(&self, stop: &AtomicBool, mut done: impl FnMut(usize, usize, Yardage)) {
        for (kind, rolls) in self.yards.iter().enumerate() {
            for (k, y) in rolls.iter().enumerate().filter(|q| q.1.pieces.len() > 1) {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let time = Duration::from_millis((800 + 100 * y.pieces.len() as u64).min(5000));
                let new = y.laid(&self.flats[kind], &Effort { time, stop, note: &|_| {} });
                if !stop.load(Ordering::Relaxed) {
                    done(kind, k, new);
                }
            }
        }
    }
}

impl Built {
    fn put(&mut self, kind: usize, k: usize, y: Yardage) {
        let rolls = [&mut self.yardage, &mut self.padding.foam.yardage, &mut self.padding.liner.yardage].into_iter().nth(kind);
        if let Some(r) = rolls.and_then(|r| r.get_mut(k)) {
            *r = y;
        }
    }
    /// Lay the pieces out tightly; takes a few seconds.
    pub fn pack(&mut self) {
        let rolls = Rolls::of(self);
        rolls.tighten(&AtomicBool::new(false), |kind, k, y| self.put(kind, k, y));
    }
}

/// Lays the pieces of the finished outfit out in the background.
#[derive(Default)]
pub struct Packer {
    rx: Option<Receiver<(usize, usize, Yardage)>>,
    stop: Arc<AtomicBool>,
}

impl Packer {
    pub fn start(&mut self, b: &Built, ctx: eframe::egui::Context) {
        self.stop();
        self.stop = Arc::default();
        let (tx, rx) = channel();
        let (rolls, stop) = (Rolls::of(b), self.stop.clone());
        self.rx = Some(rx);
        std::thread::spawn(move || {
            rolls.tighten(&stop, |kind, k, y| {
                let _ = tx.send((kind, k, y));
                ctx.request_repaint();
            });
            drop(tx);
            ctx.request_repaint();
        });
    }
    /// The outfit has changed.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.rx = None;
    }
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }
    /// Put what is ready into the outfit it was made from.
    pub fn take(&mut self, b: &mut Built) {
        while let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok((kind, k, y)) => b.put(kind, k, y),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.rx = None,
            }
        }
    }
}
