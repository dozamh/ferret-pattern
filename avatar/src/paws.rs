//! Hand paws and feet paws: how thick, how puffy and how high they are around the client's own hands
//! and feet, and everything that is needed to make them: the pieces of fur, pads that are sewn on
//! top, claws, a lining, and for feet the foam inside and under them or parts to print.

use crate::body::{ARM, Blob, Body, FOOT, HAND, HandFrame, LEG};
use crate::cover::{Face, GONE, Names, Shell};
use crate::field::{Cone, QuadMesh, exit_ray, mesh_field, smax, smin, touches};
use crate::foam::Solid;
use crate::garment::*;
use crate::geom::*;
use crate::legs::{LegPads, Part};
use crate::measure::Measurements;
use crate::project::{Built, State};
use crate::suit::{Form, HOCK_HIGH, HOCK_OUT, SuitParams};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HandStyle {
    #[default]
    Four,
    Five,
    Hooves,
}

impl HandStyle {
    pub const ALL: [HandStyle; 3] = [HandStyle::Four, HandStyle::Five, HandStyle::Hooves];
    pub fn label(self) -> &'static str {
        match self {
            HandStyle::Four => "4 fingers",
            HandStyle::Five => "5 fingers",
            HandStyle::Hooves => "Hooves",
        }
    }
    pub fn key(self) -> &'static str {
        ["four", "five", "hooves"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FootStyle {
    #[default]
    Low,
    Digitigrade,
    Hooves,
    Sock,
}

impl FootStyle {
    pub const ALL: [FootStyle; 4] = [FootStyle::Low, FootStyle::Digitigrade, FootStyle::Hooves, FootStyle::Sock];
    pub fn label(self) -> &'static str {
        match self {
            FootStyle::Low => "Low paws",
            FootStyle::Digitigrade => "High, digitigrade",
            FootStyle::Hooves => "Hooves",
            FootStyle::Sock => "Socks",
        }
    }
    pub fn key(self) -> &'static str {
        ["low", "digitigrade", "hooves", "sock"][self as usize]
    }
}

/// How a paw is worn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Worn {
    /// over the end of the sleeve or leg, to take off
    #[default]
    Over,
    /// part of the suit
    Sewn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Claws {
    None,
    #[default]
    Sewn,
    Print,
}

impl Claws {
    pub const ALL: [Claws; 3] = [Claws::None, Claws::Sewn, Claws::Print];
    pub fn label(self) -> &'static str {
        ["None", "Sewn", "3D printed"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Sole {
    #[default]
    Fur,
    Foam,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HandPaws {
    pub on: bool,
    pub style: HandStyle,
    pub worn: Worn,
    /// Stuffing around each finger, and on the back of the hand (cm).
    pub stuff: f32,
    pub back: f32,
    /// How far the paw's fingers reach beyond the client's (cm), beside their stuffing.
    pub longer: f32,
    pub pads: bool,
    pub pad_stuff: f32,
    pub claws: Claws,
    pub claw_len: f32,
    /// 0 = blunt and round, 1 = as thin as a needle.
    pub claw_tip: f32,
    /// Openings at the root of each finger, and one across the wrist, all on the palm. They are
    /// cuts, no cloth is taken away.
    pub finger_slits: bool,
    pub wrist_slit: bool,
    /// How far it goes up the arm from the wrist (cm), and whether that part is a piece of its own.
    pub cuff: f32,
    pub own_cuff: bool,
    /// Room around wrist and arm (cm of girth).
    pub ease: f32,
    pub lining: bool,
    /// Hooves printed as hard shells instead of sewn.
    pub hard: bool,
    pub pile: f32,
    pub cuff_pile: f32,
    pub color: [f32; 3],
    pub cuff_color: [f32; 3],
    pub pad_color: [f32; 3],
    pub claw_color: [f32; 3],
    pub lining_color: [f32; 3],
    /// The right one has colors of its own, and those above are only for the left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<HandColors>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandColors {
    pub fur: [f32; 3],
    pub cuff: [f32; 3],
    pub pads: [f32; 3],
    /// or hooves
    pub claws: [f32; 3],
    pub lining: [f32; 3],
}

const DARK: [f32; 3] = [0.13, 0.12, 0.13];

impl Default for HandPaws {
    fn default() -> Self {
        HandPaws {
            on: false,
            style: HandStyle::Four,
            worn: Worn::Over,
            stuff: 0.0,
            back: 0.0,
            longer: 0.6,
            pads: true,
            pad_stuff: 0.6,
            claws: Claws::Sewn,
            claw_len: 2.4,
            claw_tip: 0.5,
            finger_slits: false,
            wrist_slit: false,
            cuff: 6.0,
            own_cuff: true,
            ease: 0.5,
            lining: true,
            hard: false,
            pile: 1.5,
            cuff_pile: 3.0,
            color: [0.55, 0.38, 0.24],
            cuff_color: [0.93, 0.87, 0.77],
            pad_color: [0.88, 0.55, 0.60],
            claw_color: DARK,
            lining_color: [0.30, 0.31, 0.34],
            right: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeetPaws {
    pub on: bool,
    pub style: FootStyle,
    pub worn: Worn,
    pub toes: u32,
    /// How thick the toes are, and the foam around the foot (cm).
    pub stuff: f32,
    /// How deep the lines between the toes are (cm).
    pub groove: f32,
    pub around: f32,
    /// Room inside, for example for a shoe (cm).
    pub room: f32,
    /// How far it goes up the leg from the ankle (cm).
    pub high: f32,
    /// A hock behind the ankle: how far it stands out (0 = none), and how high it is.
    pub hock: f32,
    pub hock_high: f32,
    /// The calf is filled here and not in the suit: that much at its fullest place (cm). (Low paws
    /// never have one, and digitigrade ones always, see `fills_calf`.)
    pub calf: bool,
    pub calf_fill: f32,
    pub sole: Sole,
    /// Thickness of a foam sole (cm).
    pub thick: f32,
    pub pads: bool,
    pub pad_stuff: f32,
    pub claws: Claws,
    pub claw_len: f32,
    pub claw_tip: f32,
    pub lining: bool,
    pub hard: bool,
    pub pile: f32,
    pub color: [f32; 3],
    pub toe_color: [f32; 3],
    pub pad_color: [f32; 3],
    pub hoof_color: [f32; 3],
    pub sole_color: [f32; 3],
    pub claw_color: [f32; 3],
    pub lining_color: [f32; 3],
    /// As on `HandPaws`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<FootColors>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FootColors {
    pub fur: [f32; 3],
    pub toes: [f32; 3],
    pub pads: [f32; 3],
    pub hoof: [f32; 3],
    /// of foam
    pub sole: [f32; 3],
    pub claws: [f32; 3],
    pub lining: [f32; 3],
}

impl Default for FeetPaws {
    fn default() -> Self {
        FeetPaws {
            on: false,
            style: FootStyle::Low,
            worn: Worn::Over,
            toes: 4,
            stuff: 2.6,
            groove: 1.5,
            around: 2.6,
            room: 0.6,
            high: 12.0,
            hock: 0.0,
            hock_high: 0.30,
            calf: false,
            calf_fill: 2.0,
            sole: Sole::Fur,
            thick: 2.0,
            pads: true,
            pad_stuff: 0.6,
            claws: Claws::None,
            claw_len: 2.4,
            claw_tip: 0.5,
            lining: true,
            hard: false,
            pile: 1.5,
            color: [0.55, 0.38, 0.24],
            toe_color: [0.93, 0.87, 0.77],
            pad_color: [0.88, 0.55, 0.60],
            hoof_color: [0.27, 0.19, 0.15],
            sole_color: DARK,
            claw_color: DARK,
            lining_color: [0.30, 0.31, 0.34],
            right: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PawParams {
    pub hands: HandPaws,
    pub feet: FeetPaws,
}

/// What is different from one style of feet paws to the next.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleShape {
    pub style: FootStyle,
    pub calf: bool,
    pub stuff: f32,
    pub groove: f32,
    pub around: f32,
    pub high: f32,
    pub hock: f32,
    pub hock_high: f32,
    pub calf_fill: f32,
    pub pad_stuff: f32,
}

impl FeetPaws {
    pub fn shape(&self) -> StyleShape {
        let f = self;
        StyleShape { style: f.style, calf: f.calf, stuff: f.stuff, groove: f.groove, around: f.around, high: f.high, hock: f.hock, hock_high: f.hock_high, calf_fill: f.calf_fill, pad_stuff: f.pad_stuff }
    }
    pub fn set_shape(&mut self, s: StyleShape) {
        let StyleShape { style, calf, stuff, groove, around, high, hock, hock_high, calf_fill, pad_stuff } = s;
        *self = FeetPaws { style, calf, stuff, groove, around, high, hock, hock_high, calf_fill, pad_stuff, ..self.clone() };
    }
    /// Those of the left one.
    pub fn colors(&self) -> FootColors {
        FootColors { fur: self.color, toes: self.toe_color, pads: self.pad_color, hoof: self.hoof_color, sole: self.sole_color, claws: self.claw_color, lining: self.lining_color }
    }
    /// The usual shape of a style; colors, claws and the like stay.
    pub fn pick(&mut self, s: FootStyle) {
        let leg = self.fills_calf().then_some((self.high, self.hock));
        let was = std::mem::replace(&mut self.style, s);
        (self.stuff, self.groove, self.around, self.high, self.hock) = match s {
            FootStyle::Low => (2.6, 1.5, 2.6, 12.0, 0.0),
            FootStyle::Digitigrade => (2.4, 1.5, 2.2, 28.0, 1.0),
            FootStyle::Hooves => (2.2, 5.0, 1.8, 28.0, 1.0),
            FootStyle::Sock => (0.9, 0.9, 0.5, 14.0, 0.0),
        };
        // a calf that is filled here stays
        if let (Some(l), true) = (leg, self.fills_calf()) {
            (self.high, self.hock) = l;
        }
        // the prints below a sock are flat, for walking on them
        if (s == FootStyle::Sock) != (was == FootStyle::Sock) {
            self.pad_stuff = if s == FootStyle::Sock { 0.3 } else { Self::default().pad_stuff };
        }
    }
    /// Whether the calf is filled here and not in the suit.
    pub fn fills_calf(&self) -> bool {
        match self.style {
            FootStyle::Low => false,
            FootStyle::Digitigrade => true,
            _ => self.calf,
        }
    }
    /// Whether that is a choice: low paws have no calf, and digitigrade ones always one.
    pub fn may_fill_calf(&self) -> bool {
        matches!(self.style, FootStyle::Hooves | FootStyle::Sock)
    }
    /// The shape of the calf in them.
    pub fn calf_part(&self) -> Part {
        Part { t: if self.fills_calf() { self.calf_fill.clamp(0.0, CALF_MOST) } else { 0.6 }, digi: if self.has_hock() { self.hock.min(*HOCK_OUT.end()) } else { 0.0 }, front: Some(if self.has_filling() { 0.0 } else { SOCK_WALL }) }
    }
    pub fn hock_height(&self) -> f32 {
        self.hock_high.clamp(*HOCK_HIGH.start(), *HOCK_HIGH.end())
    }
    /// Soft socks have no thick toes to fill.
    pub fn has_filling(&self) -> bool {
        self.style != FootStyle::Sock
    }
    /// Whether a hock can be set: tall boots have one of their own, others with the calf.
    pub fn can_hock(&self) -> bool {
        self.fills_calf() || self.hoofed()
    }
    pub fn has_hock(&self) -> bool {
        self.can_hock() && self.hock > 0.02
    }
    /// The boot has the shape of a calf with foam in it, not only that of the leg inside.
    pub fn shapes_leg(&self) -> bool {
        self.has_hock() || self.fills_calf() && self.calf_fill > 0.05
    }
    /// Something is made of foam.
    pub fn has_foam(&self) -> bool {
        self.has_filling() || self.shapes_leg()
    }
    pub fn hoofed(&self) -> bool {
        self.style == FootStyle::Hooves
    }
    pub fn has_claws(&self) -> bool {
        self.claws != Claws::None && !self.hoofed()
    }
    /// Socks always have paw prints below.
    pub fn has_pads(&self) -> bool {
        self.style == FootStyle::Sock || self.pads && !self.hoofed()
    }
}

/// Socks have no foam but the calf, and this much of it in front of the leg (cm).
const SOCK_WALL: f32 = 1.0;

impl HandPaws {
    /// Those of the left one.
    pub fn colors(&self) -> HandColors {
        HandColors { fur: self.color, cuff: self.cuff_color, pads: self.pad_color, claws: self.claw_color, lining: self.lining_color }
    }
    pub fn hoofed(&self) -> bool {
        self.style == HandStyle::Hooves
    }
    pub fn has_claws(&self) -> bool {
        self.claws != Claws::None && !self.hoofed()
    }
    /// Which fingers of the client share one of the paw.
    fn groups(&self) -> &'static [&'static [usize]] {
        match self.style {
            HandStyle::Five => &[&[0], &[1], &[2], &[3]],
            HandStyle::Four => &[&[0], &[1], &[2, 3]],
            HandStyle::Hooves => &[&[0, 1], &[2, 3]],
        }
    }
    /// The hand is made as wide open as it takes for every finger of the paw to be free of the next
    /// one down to where they join. That is also how its pattern is cut. The client's fingers are in
    /// the middle of those of the paw. (It is shown as far open as one likes, see `Hinges`.)
    fn fan(&self, m: &Measurements) -> Fan {
        let (_, pw) = Body::knuckles(m);
        let (thin, further) = Body::finger(m);
        let rf = (thin * 1.05).max(m.finger_girth / TAU);
        let hl = m.hand_length;
        let snug = SKIN + LINING;
        let len = [m.index_finger, m.middle_finger, m.ring_finger, m.little_finger];
        let groups = self.groups();
        let n = groups.len();
        let mean = |g: &[usize], f: &dyn Fn(usize) -> f32| g.iter().map(|&k| f(k)).sum::<f32>() / g.len() as f32;
        // half the width of the client's fingers in each one of the paw
        let own: Vec<f32> = groups.iter().map(|g| rf + (g.len() as f32 - 1.0) * rf * BESIDE * 0.5).chain([rf]).collect();
        let even = own.iter().copied().fold(0.0, f32::max);
        let mut side: Vec<f32> = own.iter().map(|&w| lerp(w, even, EVEN) + snug + self.stuff * SIDE).collect();
        if !self.hoofed() {
            side[n] = side[..n].iter().sum::<f32>() / n as f32 * 0.96;
        }
        // on the plane of the hand: (away from the wrist, sideways)
        let row: Vec<(f32, f32)> = groups.iter().map(|g| (mean(g, &|k| hl * (Body::ROW[k].1 + further)), mean(g, &|k| pw * Body::ROW[k].0))).chain([(hl * Body::THUMB[0].0, pw * Body::THUMB[0].1)]).collect();
        let tip: Vec<f32> = groups.iter().map(|g| g.iter().map(|&k| len[k]).fold(0.0, f32::max)).chain([m.thumb]).collect();
        let crease = |i: usize| if i == n { 0.0 } else { 0.085 * tip[i] + 0.8 * rf };
        let lobe = |i: usize, side: f32| {
            let end = tip[i] * 0.97 + self.beyond(i == n || i == 3);
            if self.hoofed() {
                let high = side * 0.9;
                return [(0.0, 0.9)].into_iter().chain(drop_of((end + 0.6 - high * 0.80).max(tip[i] * 0.4), high)).collect();
            }
            lobe(end, side.min(end * 0.4), (own[i] + snug + BASE) / side).to_vec()
        };
        // the smallest gap between two of them, from where they come out of the hand
        let gap = |i: usize, a: f32, j: usize, b: f32, side: &[f32]| {
            let balls = |i: usize, a: f32| {
                let (l, sn, cs) = (lobe(i, side[i]), a.sin(), a.cos());
                let to = l[l.len() - 1].0;
                (0..=10).map(|k| lerp(if self.hoofed() { 2.2 } else { FREE }, to, k as f32 / 10.0)).map(|z| {
                    let s = z + crease(i);
                    ((row[i].0 + cs * s, row[i].1 + sn * s), wide_at(&l, z) * side[i])
                }).collect::<Vec<_>>()
            };
            let (p, q) = (balls(i, a), balls(j, b));
            p.iter().flat_map(|a| q.iter().map(move |b| (a.0.0 - b.0.0).hypot(a.0.1 - b.0.1) - a.1 - b.1)).fold(f32::MAX, f32::min)
        };
        // no wider than it has to be
        let easy = self.stance(m, &EASY);
        let mut ang = vec![0.0f32; n + 1];
        let most: f32 = if n > 3 { 0.60 } else { 0.80 };
        let full = side.clone();
        for _ in 0..6 {
            let was = ang.clone();
            side.clone_from(&full);
            // from the little finger to the thumb
            let mut order: Vec<usize> = (0..n).rev().collect();
            order.push(n);
            for w in order.clone().windows(2) {
                let (i, j) = (w[0], w[1]);
                let from = ang[i];
                // (further out the thumb would be at the wrist)
                let most = if j == n { most.min(1.40 - from) } else { most };
                let mut by = easy[j] - easy[i];
                while by < most && gap(i, from, j, from + by, &side) < CLEAR {
                    by += 0.01;
                }
                // what is still too thick is made slimmer, and the others with it, as far as the
                // client's fingers leave room for that
                while by >= most && gap(i, from, j, from + by, &side) < CLEAR {
                    let slim: Vec<f32> = side.iter().zip(&own).map(|(s, w)| (s * 0.985).max(w + snug + 0.3).min(*s)).collect();
                    if slim == side {
                        break;
                    }
                    side = slim;
                }
                // (and then it is opened wider after all, but for the thumb: that lies lower)
                while j < n && by >= most && by < most + 0.35 && gap(i, from, j, from + by, &side) < CLEAR {
                    by += 0.01;
                }
                ang[j] = from + by;
            }
            let turn = (0..n).map(|i| easy[i] - ang[i]).sum::<f32>() / n as f32;
            ang.iter_mut().for_each(|a| *a += turn);
            if ang.iter().zip(&was).all(|(a, b)| (a - b).abs() < 0.005) {
                break;
            }
        }
        Fan { ang, side }
    }
    /// Which way the fingers of the paw point when those of the client do like that.
    fn stance(&self, m: &Measurements, of: &[f32; 5]) -> Vec<f32> {
        let mut out: Vec<f32> = self.groups().iter().map(|g| g.iter().map(|&k| of[k]).sum::<f32>() / g.len() as f32).chain([own_thumb(m) + of[4]]).collect();
        if self.style == HandStyle::Four {
            // (halfway between the index finger and the wide one that has two in it)
            out[1] -= 0.10;
        }
        out
    }
    /// How far a finger of the paw reaches beyond the client's (cm).
    fn beyond(&self, less: bool) -> f32 {
        let usual = 0.30 + 0.45 * self.stuff + self.longer * if less { 0.5 } else { 1.0 };
        // (the plate of a printed claw is between the client's finger and the tip)
        if self.has_claws() && self.claws == Claws::Print { usual.max(1.35) } else { usual }
    }
    /// How far fingers are held apart while the paw is made, for `Measurements::splay`.
    pub fn splay(&self, m: &Measurements) -> [f32; 5] {
        let fan = self.fan(m);
        let mut out = [0.0; 5];
        for (g, a) in self.groups().iter().zip(&fan.ang) {
            for &k in *g {
                out[k] = a.tan() - Body::ROW[k].2;
            }
        }
        out[4] = fan.ang[fan.ang.len() - 1] - own_thumb(m);
        out
    }
}

/// How the fingers of a paw stand while it is made: index finger to little finger, then the thumb.
struct Fan {
    /// away from the direction of the hand, towards the thumb
    ang: Vec<f32>,
    /// half their width
    side: Vec<f32>,
}

/// How a hand holds its fingers, index to little finger, and the thumb beyond where it points
/// (radians towards the thumb): comfortably open, and with the fingers together.
const EASY: [f32; 5] = [0.34, 0.07, -0.19, -0.45, 0.58];
const CLOSED: [f32; 5] = [0.18, 0.03, -0.12, -0.29, 0.38];
/// How far open the hand is then, where 1 is as wide as the paws are made.
pub const EASY_OPEN: f32 = 0.5;

/// Where the client's thumb points, as `Fan::ang`.
fn own_thumb(m: &Measurements) -> f32 {
    let [(a, w), (b, v)] = Body::THUMB;
    (Body::knuckles(m).1 * (v - w)).atan2(m.hand_length * (b - a))
}

/// A finger of a paw is a lobe: slimmer where it comes out of the hand, and full and round at its
/// end. How far along, and the share of its full width; `base` is that share at its root.
fn lobe(end: f32, up: f32, base: f32) -> Vec<(f32, f32)> {
    let (z, b) = ((end - up).max(1.2), base.clamp(0.55, 1.0));
    vec![(-1.0, b), (z * 0.28, lerp(b, 1.0, 0.45)), (z * 0.62, 0.98), (z, 1.0)]
}

fn wide_at(l: &[(f32, f32)], z: f32) -> f32 {
    let i = (0..l.len() - 2).find(|&i| z < l[i + 1].0).unwrap_or(l.len() - 2);
    lerp(l[i].1, l[i + 1].1, ((z - l[i].0) / (l[i + 1].0 - l[i].0)).clamp(0.0, 1.0))
}

/// A finger of a hoof hand: how far along, and how thick there (share of its half height). `z` is
/// where it begins to get slimmer.
fn drop_of(z: f32, up: f32) -> [(f32, f32); 5] {
    [(z * 0.42, 1.0), (z, 0.84), (z + 0.35 * up, 0.72), (z + 0.72 * up, 0.54), (z + 1.02 * up, 0.32)]
}

/// Two fingers of the client in one of the paw lie this many finger radii apart.
const BESIDE: f32 = 2.04;
/// Stuffing beside the root of a finger (cm).
const BASE: f32 = 0.5;
/// While the paw is made its fingers are this far apart (cm), from this far beyond the client's
/// crease between them, and never more than this angle.
const CLEAR: f32 = 0.6;
const FREE: f32 = 3.4;
/// The seam around a finger runs this much above its middle (share of its half height), so that
/// back and palm of the paw lie flat equally well.
const RISE: f32 = -0.08;
/// How round the gap between two hooves without stuffing is, in the fur before them.
const FILL: f32 = 2.2;
/// Where the cuff begins (cm from the wrist): before the paw gets wide.
const WRIST: f32 = -1.0;

/// Stuffing beside a finger is less than above and below it.
const SIDE: f32 = 0.62;
/// How far slimmer fingers are filled up to the widest one, so that all look alike.
const EVEN: f32 = 0.8;
/// Room between skin and lining, and between lining and fur (cm).
const SKIN: f32 = 0.22;
const LINING: f32 = 0.22;

/// Whether a panel belongs to a hand paw.
pub fn is_hand(name: &str) -> bool {
    ["Paw", "Hoof", "Finger", "Thumb", "Palm"].iter().any(|s| name.starts_with(s))
}

/// Stuffed until it is round, or of cloth that stretches: it need not lie flat.
pub fn gives(name: &str) -> bool {
    is_paw(name) && [" pad", " claw", " lining"].iter().any(|s| name.contains(s)) || name.starts_with("Hoof")
}

/// How much the cloth may have to give before a piece needs a dart. Small stuffed ones are eased in.
pub fn most_give(name: &str) -> f32 {
    if gives(name) { f32::MAX } else if is_hand(name) { 0.22 } else if is_paw(name) { 0.20 } else { 0.15 }
}

/// A toe or half a hoof of foam, which is glued on the foam shoe.
pub fn is_foam_toe(name: &str) -> bool {
    name.starts_with("Foot foam toe") || name.starts_with("Foot foam hoof")
}

/// Whether a panel belongs to paws, not to the suit itself.
pub fn is_paw(name: &str) -> bool {
    is_hand(name) || ["Toe", "Boot", "Foot", "Ball", "Outsole"].iter().any(|s| name.starts_with(s))
}

// ---------------------------------------------------------------- fingers and toes

/// A finger or toe: a bent sausage in its own frame. In that frame x is sideways, y up and z along.
#[derive(Clone)]
pub struct Digit {
    pub name: String,
    o: V3,
    s: V3,
    u: V3,
    d: V3,
    /// how much narrower than high it is, and at its root
    k: f32,
    root: f32,
    /// along, up, half height
    line: Vec<(f32, f32, f32)>,
    kind: Kind,
}

/// How a digit gets its shape from its line.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// round, or as an egg when it is wider than high
    Round,
    /// one of the soft waves on the front of a foot
    Wave(Wave),
}

/// The front of a foot paw: one big round dome that stands on the floor. The toes are not made one
/// by one, they are soft waves on it.
#[derive(Clone, Copy, PartialEq)]
struct Dome {
    /// half its width
    wide: f32,
    /// from its widest place up, and as far down as it would be round
    up: f32,
    down: f32,
    front: f32,
    back: f32,
    /// its widest place: how high it is, and how far along the foot
    mid: (f32, f32),
    /// the lines between the toes fan out from here on the middle line of the foot
    pole: f32,
    /// how deep they are, and how far below the top of a hoof its cleft reaches that depth (0 = at once)
    groove: f32,
    fade: f32,
    /// 2 = the toes are even waves; with more they are fuller, and the lines between them narrow
    plump: f32,
}

/// The big toe stands a little further out in front than the small one.
const SKEW: f32 = 0.09;

impl Dome {
    /// `q` is in the frame of the foot.
    fn eval(&self, q: V3) -> f32 {
        let (y, z) = (q.y - self.mid.0, q.z + SKEW * q.x - self.mid.1);
        let r = [self.wide, if y > 0.0 { self.up } else { self.down }, if z > 0.0 { self.front } else { self.back }];
        let a = [q.x.abs() / r[0], y.abs() / r[1], z.abs() / r[2]];
        // a little fuller than an egg
        let s: f32 = a.iter().map(|a| a * a * a.sqrt()).sum();
        if s < 1e-5 {
            return -r[0].min(r[1]).min(r[2]);
        }
        let g = v3(a[0] * a[0].sqrt() / r[0], a[1] * a[1].sqrt() / r[1], a[2] * a[2].sqrt() / r[2]).len();
        (s.powf(0.4) - 1.0) / (g * s.powf(-0.6))
    }
    /// The outline on the floor from the outer to the inner side is one half circle, seen as
    /// round: which way a part of it lies from the pole, and how far.
    fn at(&self, round: f32) -> (f32, f32) {
        let (sn, cs) = round.sin_cos();
        let k = (sn.abs().powf(2.5) + cs.abs().powf(2.5)).powf(-0.4);
        let x = self.wide * sn * k;
        let z = self.front * cs * k + self.mid.1 - SKEW * x - self.pole;
        (x.atan2(z), x.hypot(z))
    }
}

/// One toe on the dome. In its frame the pole is at 0 and z runs through its middle.
#[derive(Clone, Copy, PartialEq)]
struct Wave {
    dome: Dome,
    /// which way it goes from the pole
    turn: f32,
    /// from its middle to the lines on both sides (0 = there is no other toe), as angles
    side: [f32; 2],
    far: f32,
}

impl Wave {
    /// How far its skin lies below the dome beside its middle, and how steep it is there.
    fn drop(&self, q: V3) -> (f32, f32) {
        let (a, r) = (crate::field::fast_atan2(q.x, q.z), q.x.hypot(q.z).max(0.1));
        let o = &self.dome;
        // a cleft gets deeper and wider on its way down
        let down = if o.fade > 0.0 { smoothstep(0.0, 1.0, (o.mid.0 + o.up - q.y) / o.fade) } else { 0.0 };
        let deep = o.groove * (r / (0.7 * self.far)).min(1.0) * if o.fade > 0.0 { lerp(0.6, 1.0, down) } else { 1.0 };
        let w = self.side[usize::from(a > 0.0)];
        if w == 0.0 {
            return (deep * 0.5 * smoothstep(0.0, 1.3 * (self.side[0] + self.side[1]), a.abs()), 0.0);
        }
        let v = a.abs() / w;
        let k = lerp(o.plump, 2.0, down);
        (deep * if v < 1.0 { v.powf(k) } else { k * (v - 1.0) + 1.0 }, k * deep * v.min(1.0).powf(k - 1.0) / (w * r))
    }
    fn eval(&self, q: V3) -> f32 {
        let (sn, cs) = self.turn.sin_cos();
        self.dome.eval(v3(q.x * cs + q.z * sn, q.y, q.z * cs - q.x * sn + self.dome.pole)) + self.drop(q).0
    }
}

impl Digit {
    pub fn local(&self, p: V3) -> V3 {
        let q = p - self.o;
        v3(q.dot(self.s), q.dot(self.u), q.dot(self.d))
    }
    pub fn place(&self, q: V3) -> V3 {
        self.o + self.s * q.x + self.u * q.y + self.d * q.z
    }
    pub fn eval(&self, p: V3) -> f32 {
        let q = self.local(p);
        match self.kind {
            Kind::Round => {
                let end = self.tip().0.z;
                let z = q.z.clamp(self.line[0].0, end);
                let (y, r, m) = self.middle(z);
                let (x, y) = (q.x * lerp(self.root, self.k, smoothstep(0.0, 0.8 * end, q.z)), q.y - y);
                // (its end is the ball that goes on from there without a corner)
                let steep = m.hypot(1.0);
                if q.z > end { v3(x, y, q.z - end - r * m).len() - r * steep } else { (v3(x, y, q.z - z).len() - r) / steep }
            }
            Kind::Wave(w) => w.eval(q),
        }
    }
    /// Its middle, its half height and how fast that grows at a place along it: a smooth line
    /// through all of `line`.
    fn middle(&self, z: f32) -> (f32, f32, f32) {
        let l = &self.line;
        let i = (0..l.len() - 2).find(|&i| z < l[i + 1].0).unwrap_or(l.len() - 2);
        let far = |i: usize| (l[i + 1].0 - l[i].0).max(1e-3);
        let t = ((z - l[i].0) / far(i)).clamp(0.0, 1.0);
        let along = |v: &dyn Fn(usize) -> f32| {
            let rise = |i: usize| (v(i + 1) - v(i)) / far(i);
            // (never beyond the points on both sides)
            let slope = |i: usize| {
                if i == 0 { return rise(0) }
                if i == l.len() - 1 { return rise(i - 1) }
                let (a, b) = (rise(i - 1), rise(i));
                if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
            };
            let (a, b, t2, t3) = (slope(i) * far(i), slope(i + 1) * far(i), t * t, t * t * t);
            let at = v(i) * (2.0 * t3 - 3.0 * t2 + 1.0) + a * (t3 - 2.0 * t2 + t) + v(i + 1) * (3.0 * t2 - 2.0 * t3) + b * (t3 - t2);
            (at, ((v(i + 1) - v(i)) * 6.0 * (t - t2) + a * (3.0 * t2 - 4.0 * t + 1.0) + b * (3.0 * t2 - 2.0 * t)) / far(i))
        };
        let (r, m) = along(&|i| l[i].2);
        (along(&|i| l[i].1).0, r, m)
    }
    /// Height above its middle line.
    fn above(&self, p: V3) -> f32 {
        let q = self.local(p);
        q.y - self.middle(q.z).0
    }
    /// Middle and half height of the ball at its tip.
    fn tip(&self) -> (V3, f32) {
        let l = self.line[self.line.len() - 1];
        (v3(0.0, l.1, l.0), l.2)
    }
    fn half_width(&self) -> f32 {
        self.tip().1 / self.k
    }
    /// The same at a place along it.
    fn half_at(&self, z: f32) -> f32 {
        self.middle(z).1 / lerp(self.root, self.k, smoothstep(0.0, 0.8 * self.tip().0.z, z))
    }
}

fn nearest(all: &[Digit], p: V3, k: usize, rest: f32) -> f32 {
    all.iter().enumerate().filter(|q| q.0 != k).map(|q| q.1.eval(p)).fold(rest, f32::min)
}

// ---------------------------------------------------------------- the hand, opened and closed

/// How the fingers turn when the hand closes. The paws are made with the hand wide open, and only
/// shown with it closed: so the fingers lie over each other then, and never grow together. Their
/// shape is that of a comfortably open hand, and every place of it is found by turning it there.
#[derive(Clone)]
pub struct Hinges {
    /// the plane of the hand: away from the wrist, to the thumb
    dir: V3,
    wide: V3,
    fingers: Vec<Hinge>,
}

#[derive(Clone)]
struct Hinge {
    at: V3,
    digit: Digit,
    /// from where to where along the finger the cloth goes along only partly
    soft: (f32, f32),
    /// to which side there is no other finger
    free: f32,
    /// how far it turns until the hand is comfortably open, and until it is closed
    easy: f32,
    close: f32,
}

impl Hinge {
    /// How much a place goes along with it.
    fn share(&self, p: V3) -> f32 {
        let q = self.digit.local(p);
        // (a longer bend where there is room for it)
        let far = smoothstep(0.0, self.digit.half_width(), q.x * self.free);
        smoothstep(self.soft.0 - 2.0 * far, self.soft.1 + 1.5 * far, q.z)
    }
    fn turn(&self, ax: V3, p: V3, by: f32) -> V3 {
        if by.abs() < 1e-5 { p } else { self.at + (p - self.at).turn(ax, by) }
    }
}

/// How much a place belongs to every finger, and how far it goes along with that one.
#[derive(Clone, Copy, Default)]
pub struct Along {
    of: [f32; 5],
    share: [f32; 5],
}

impl Hinges {
    fn new(h: &HandFrame, m: &Measurements, p: &HandPaws, fan: &Fan, digits: &[Digit]) -> Hinges {
        let groups = p.groups();
        let n = groups.len();
        let (easy, closed) = (p.stance(m, &EASY), p.stance(m, &CLOSED));
        let fingers = digits
            .iter()
            .enumerate()
            .map(|(i, digit)| {
                let own = if i == n { &[4][..] } else { groups[i] };
                let at = own.iter().fold(V3::default(), |a, &k| a + h.hinges[k]) * (1.0 / own.len() as f32);
                let root = (digit.o - at).dot(digit.d);
                let (before, behind) = if i == n { (0.5, 4.0) } else { (1.0, 1.2) };
                Hinge { at, digit: digit.clone(), soft: (-0.3 * root - before, behind), free: if i + 1 == n { -1.0 } else { 0.0 }, easy: easy[i] - fan.ang[i], close: closed[i] - fan.ang[i] }
            })
            .collect();
        Hinges { dir: h.dir, wide: h.wide, fingers }
    }

    /// For the client's own hand, where every finger turns by itself.
    fn bare(&self, h: &HandFrame, p: &HandPaws) -> Hinges {
        let fingers = p
            .groups()
            .iter()
            .zip(&self.fingers)
            .flat_map(|(g, f)| g.iter().map(move |&k| (k, f)))
            .map(|(k, f)| {
                let [o, _, _, tip] = h.fingers[k];
                let (s, u, d) = (f.digit.s, f.digit.u, f.digit.d);
                let line = vec![(-1.0, 0.0, h.finger_r), ((tip - o).dot(d) - h.finger_r, (tip - o).dot(u), h.finger_r)];
                Hinge { at: h.hinges[k], digit: Digit { name: String::new(), o, s, u, d, k: 1.0, root: 1.0, line, kind: Kind::Round }, free: 0.0, ..f.clone() }
            })
            .chain(self.fingers.last().cloned())
            .collect();
        Hinges { fingers, ..self.clone() }
    }

    fn axis(&self) -> V3 {
        self.dir.cross(self.wide)
    }

    /// Where a place is on the comfortably open hand, and how far off every finger. `digits` are
    /// the fingers, as the hand is made.
    fn easy(&self, digits: &[Digit], p: V3) -> (V3, [f32; 5]) {
        let ax = self.axis();
        let mut off = [f32::MAX; 5];
        let mut to = [p; 5];
        let mut least = f32::MAX;
        for (i, (f, d)) in self.fingers.iter().zip(digits).enumerate() {
            let share = f.share(p);
            // (the finger itself is straight, and stands where it is made)
            off[i] = d.eval(f.turn(ax, p, f.easy * (share - 1.0)));
            to[i] = f.turn(ax, p, f.easy * share);
            least = least.min(off[i]);
        }
        let of = Self::blend(&off, least);
        (to.iter().zip(of).fold(V3::default(), |a, (q, k)| a + *q * k), off)
    }

    /// Between two fingers a place belongs to both.
    fn blend(off: &[f32; 5], least: f32) -> [f32; 5] {
        const MELT: f32 = 0.7;
        let k = off.map(|d| if d == f32::MAX { 0.0 } else { (-(d - least) / MELT).exp() });
        let sum: f32 = k.iter().sum();
        k.map(|k| k / sum)
    }

    /// For a place on the left hand while it is wide open; nothing where it does not move.
    /// `far`: how far off a finger it can be and still belong to it (cm).
    pub fn along(&self, p: V3, far: f32) -> Option<Along> {
        let mut w = Along::default();
        for (s, f) in w.share.iter_mut().zip(&self.fingers) {
            *s = f.share(p);
        }
        if w.share.iter().all(|a| *a <= 0.0) {
            return None;
        }
        let ax = self.axis();
        let mut off = [f32::MAX; 5];
        for (d, (f, s)) in off.iter_mut().zip(self.fingers.iter().zip(w.share)) {
            *d = f.digit.eval(f.turn(ax, p, f.easy * (s - 1.0)));
        }
        let least = off.iter().copied().fold(f32::MAX, f32::min);
        let stay = smoothstep(far, 2.5 * far, least);
        if stay >= 1.0 {
            return None;
        }
        w.of = Self::blend(&off, least);
        w.share.iter_mut().for_each(|s| *s *= 1.0 - stay);
        w.of.iter().zip(w.share).any(|(k, s)| k * s > 1e-3).then_some(w)
    }

    /// Where a place goes when the hand closes, and which way its surface looks then: `open` = 1
    /// is the hand as it is made, 0 a relaxed one.
    pub fn close(&self, w: &Along, open: f32, p: V3, n: V3) -> (V3, V3) {
        let ax = self.axis();
        let (mut q, mut m) = (V3::default(), V3::default());
        for (f, (&k, s)) in self.fingers.iter().zip(w.of.iter().zip(w.share)).filter(|f| *f.1.0 > 0.0) {
            let by = s * if open > EASY_OPEN { f.easy * (1.0 - open) / (1.0 - EASY_OPEN) } else { lerp(f.close, f.easy, open / EASY_OPEN) };
            q += f.turn(ax, p, by) * k;
            m += n.turn(ax, by) * k;
        }
        (q, m.norm())
    }
}

// ---------------------------------------------------------------- the hand

struct HandShape<'a> {
    form: &'a Form<'a>,
    h: HandFrame,
    /// fingers from the index finger on, then the thumb
    digits: Vec<Digit>,
    palm: Vec<Cone>,
    /// the middle of the palm lies this much higher than the bones
    lift: f32,
    /// off the padded arm
    off: f32,
    /// how round the bottom of the gap between two fingers is
    web: f32,
    /// the same between hooves, above where they begin
    fill: f32,
    /// this is the lining
    inner: bool,
    /// How much higher than its middle the seam runs around a finger (share of its half height).
    /// A thick one is wider when it lies flat, and the back of the paw is one piece with all of
    /// them: so there has to be room between them.
    rise: f32,
    hinges: Hinges,
    /// from the thumb to the first finger, so that the lining has no deep fold there
    fold: Vec<Cone>,
    /// half the width of the palm
    half: f32,
    /// where a paw that is worn over the sleeve ends (cm from the wrist)
    top: f32,
    /// what the lining stays inside of
    within: Option<&'a HandShape<'a>>,
}

impl<'a> HandShape<'a> {
    /// `inner`: the lining, close around the client's own hand. `close`: how
    /// many more of the folds at the thumb are filled.
    fn new(form: &'a Form<'a>, p: &HandPaws, off: f32, inner: bool, close: usize) -> HandShape<'a> {
        let b = form.body;
        let h = b.hand_frame;
        let rf = h.finger_r.max(b.m.finger_girth / TAU);
        let snug = SKIN + if inner { 0.0 } else { LINING };
        let (stuff, back) = if inner { (0.0, 0.0) } else { (p.stuff, p.back) };
        let groups = p.groups();
        let n = groups.len();
        let mut digits: Vec<Digit> = Vec::new();
        let ring = |g: &[usize], j: usize| g.iter().map(|&k| h.fingers[k][j]).fold(V3::default(), |s, p| s + p) * (1.0 / g.len() as f32);
        let mut lines: Vec<(String, Vec<V3>, f32, f32)> = groups
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let pts: Vec<V3> = (0..4).map(|j| ring(g, j)).collect();
                let d = (pts[3] - pts[0]).norm();
                let s = (h.wide - d * h.wide.dot(d)).norm();
                let wide = g.iter().flat_map(|&k| (1..4).map(move |j| (k, j))).map(|(k, j)| (h.fingers[k][j] - pts[j]).dot(s).abs()).fold(0.0, f32::max);
                let far = g.iter().map(|&k| (h.fingers[k][3] - pts[3]).dot(d)).fold(0.0, f32::max);
                (format!("finger {}", i + 1), pts, wide, far)
            })
            .collect();
        let ax = h.dir.cross(h.wide);
        lines.push(("thumb".into(), vec![h.thumb_line[1], h.thumb_line[1].lerp(h.thumb_line[2], 0.55), h.thumb_line[2], h.thumb_line[3]], 0.0, 0.0));
        let fan = p.fan(&b.m);
        // the palm: as thick as the hand, with stuffing on the back
        let front = if inner { 0.0 } else { 0.35 + 0.25 * back };
        let (t, lift) = (snug + (back + front) * 0.5, (back - front) * 0.5);
        for (i, (name, pts, wide, far)) in lines.into_iter().enumerate() {
            let thumb = i == n;
            let d = (pts[3] - pts[0]).norm();
            let s = ax.cross(d).norm();
            let u = (h.up - d * h.up.dot(d) - s * h.up.dot(s)).norm();
            let r = if thumb { rf * 1.08 } else { rf };
            let side = if inner { rf + wide + snug } else { fan.side[i] };
            // a wide finger is not flat, and a slim one is not high
            let up = if inner { r + snug } else { (r + snug + stuff * 0.85).min(side * 0.96).max(side * 0.84).max(r + snug + 0.3) };
            let at = |q: V3| v3((q - pts[0]).dot(s), (q - pts[0]).dot(u), (q - pts[0]).dot(d));
            let (j1, j2, tip) = (at(pts[1]), at(pts[2]), at(pts[3]).z + far);
            let hoof = p.hoofed();
            let end = tip + if inner { SKIN } else { p.beyond(thumb || i == 3) };
            let mut root = up / side;
            let line = if inner {
                vec![(-1.0, 0.0, up * 0.90), (j1.z, j1.y, up * 0.94), ((end - up).max(j1.z + 0.6), j2.y * 0.9, up * 0.94)]
            } else if hoof {
                // like a drop: full where the fur ends, and slimmer to its tip
                let z = (end + 0.6 - up * 0.80).max(j1.z + 1.0);
                let high = if thumb { up * 0.75 } else { ((h.thick + t) * 0.70).clamp(r + snug + 0.1, up) };
                root *= high / (up * 0.90);
                let mut l = vec![(-1.0, if thumb { 0.0 } else { lift * 2.0 }, high)];
                l.extend(drop_of(z, up).into_iter().zip([j1.y].into_iter().chain([j2.y * 0.5; 4])).map(|((z, r), y)| (z, y, up * r)));
                l
            } else {
                let least = ((rf + wide + snug + BASE) / side).max((r + snug + 0.1) / up);
                let mut l: Vec<_> = lobe(end, up, least).into_iter().zip([0.0, j1.y * 0.6, j2.y * 0.6, j2.y * 0.7]).map(|((z, r), y)| (z, y, up * r)).collect();
                // it comes out of the hand as high as that is, so that there is no step
                let high = if thumb { l[0].2 } else { ((h.thick + t) * 0.92).max(l[0].2) };
                root *= high / l[0].2;
                l[0] = (-1.0, if thumb { 0.0 } else { lift }, high);
                l[1].2 = l[1].2.max(lerp(high, up, 0.5));
                l
            };
            digits.push(Digit { name, o: pts[0], s, u, d, k: up / side, root, line, kind: Kind::Round });
        }
        let rw = b.m.wrist / TAU;
        // as wide as the hand, with only a little beside it: so its outer rays lie further in
        let beside = snug + if inner { 0.0 } else { 0.25 + 0.28 * stuff };
        let mut palm: Vec<Cone> = (0..4)
            .map(|k| {
                let f = h.hinges[k] - h.o;
                let r = h.thick * if k == 3 { 0.86 } else { 1.0 };
                let w = f.dot(h.wide);
                let w = if k == 0 || k == 3 { w.signum() * (w.abs() - (t - beside)).max(w.abs() * 0.4) } else { w * 0.9 };
                let a = f.dot(h.dir) + rf * 0.7 - r;
                let at = |a: f32, w: f32| h.o + h.dir * a + h.wide * w + h.up * lift;
                Cone { a: at(0.02 * h.len, w * 0.42), b: at(a, w), ra: rw * 0.50 + t, rb: r + t }
            })
            .collect();
        // and the ball of the thumb
        let [t0, t1, ..] = h.thumb_line;
        palm.push(Cone { a: t0, b: t1, ra: rf * 1.7 + beside, rb: rf * 1.2 + beside });
        let half = h.half * 0.72 + rf + beside;
        let at = |d: &Digit, k: f32| d.place(v3(0.0, 0.0, k * d.tip().0.z));
        let r = h.finger_r + snug;
        let fold = FOLDS[..=close].iter().map(|k| Cone { a: at(&digits[n], k.0), b: at(&digits[0], k.1), ra: r, rb: r }).collect();
        let hinges = Hinges::new(&h, &b.m, p, &fan, &digits);
        HandShape { form, h, digits, hinges, palm, lift, off, web: if inner { 2.6 } else { 0.5 }, fill: lerp(FILL, 0.5, (p.stuff / 1.5).min(1.0)), inner, rise: if inner || p.hoofed() { 0.0 } else { RISE }, fold, half, top: if p.worn == Worn::Sewn { f32::MIN } else { -p.cuff.max(0.5) }, within: None }
    }

    /// How much further out than usual the piece under a finger begins, because next to a thick
    /// thumb its opening would lie on the thumb.
    fn out(&self, name: &str) -> f32 {
        let Some(k) = self.digits.iter().position(|d| d.name == name) else { return 0.0 };
        let d = &self.digits[k];
        let (tip, r) = d.tip();
        // on the skin, looking up at the palm
        let own = |x: f32, z: f32| {
            let skin = (0..40).map(|i| d.place(v3(x * d.half_width(), tip.y - r - 4.0 + 0.2 * i as f32, z))).find(|&p| self.dist(p) < 0.0);
            skin.is_some_and(|p| nearest(&self.digits, p, k, f32::MAX) > d.eval(p) + 0.1)
        };
        let most = 0.5 * tip.z;
        (0..40).map(|i| 0.2 * i as f32).take_while(|by| *by < most).find(|by| [-0.25, 0.0, 0.25].iter().all(|&x| own(x, 0.15 * tip.z + by + 0.7))).unwrap_or(0.0)
    }
    fn arm(&self, p: V3) -> f32 {
        self.form.dist(p, ARM) - self.off
    }
    fn palm(&self, p: V3) -> f32 {
        self.palm[1..].iter().fold(self.palm[0].eval(p), |d, c| smin(d, c.eval(p), 1.7))
    }
    fn hand(&self, p: V3) -> f32 {
        smin(self.palm(p), self.arm(p), 2.2)
    }
    fn dist(&self, p: V3) -> f32 {
        let q = p - self.h.o;
        if q.dot(self.h.dir) < -6.0 {
            return self.arm(p);
        }
        let n = self.digits.len() - 1;
        let (at, off) = self.hinges.easy(&self.digits, p);
        // (rounder where they come out of the hand, and free of each other further out)
        let (web, knuckle) = if self.inner {
            (self.web, 0.9)
        } else {
            let near = self.digits[..n].iter().zip(off).min_by(|a, b| a.1.total_cmp(&b.1)).map(|d| d.0);
            let z = near.map_or(0.0, |d| d.local(p).z);
            // (hooves are thicker than the hand, without a step)
            if self.rise == 0.0 {
                // (between slim ones the fur goes down to where they begin: a narrow gap in it
                // would be hard to sew)
                let from = near.map_or(0.0, hoof_line);
                (lerp(self.fill, self.web, smoothstep(from - 0.6, from + 0.7, z)).max(self.web), lerp(3.0, 0.9, smoothstep(1.0, 3.5, z)))
            } else { (self.web * lerp(3.0, 1.0, smoothstep(1.6, 3.4, z)), 1.5) }
        };
        let f = off[1..n].iter().fold(off[0], |a, b| smin(a, *b, web));
        let d = smin(smin(self.hand(at), f, knuckle), off[n], if self.inner { 1.6 } else { 1.2 + (self.web - 0.5) * 1.5 });
        // with a short cuff the paw is as narrow as the wrist first
        let on = self.along(p) - self.top;
        let d = if on < 5.0 && !self.inner { smax(d, self.arm(p) - 0.3 - 0.6 * on.max(0.0) - 0.6 * on.max(0.0).powi(2), 0.5) } else { d };
        // the client's hand always has its room
        let d = if self.inner { d } else { smin(d, self.form.body.parts(p, HAND) - SKIN - LINING, 0.5) };
        // a lining has the whole hand in it
        let d = if self.inner { smin(self.fold.iter().fold(d, |d, c| smin(d, c.eval(p), 1.2)), self.form.body.parts(p, HAND) - 0.15, 0.3) } else { d };
        self.within.map_or(d, |w| smax(d, w.dist(p) + 0.12, lerp(0.05, 0.5, smoothstep(1.5, 4.0, self.along(p)))))
    }
    /// From the wrist towards the fingers; less than nothing on the arm.
    fn along(&self, p: V3) -> f32 {
        let f = &self.form.body.arm_frame;
        (p - f.joint).dot(f.dir) - self.form.body.arm_len
    }
    /// A line around the wrist that looks level: the paw gets wider to the thumb, so that one just
    /// across the arm would leave a longer cuff there. This one is as far from the edge of the cuff
    /// at `top` on both sides, and at `mid` between them. Gives how far along it is at a place.
    fn level(&self, top: f32, mid: f32) -> impl Fn(V3) -> f32 + Sync + use<> {
        let b = self.form.body;
        let f = b.arm_frame;
        let o = self.h.o;
        const STEP: f32 = 0.25;
        // how far the skin is off the middle on one side, and how long the way there is
        let side = |to: f32| {
            let mut way = vec![(top, 0.0f32, 0.0f32)];
            let mut last = None;
            let mut long = 0.0;
            for i in 0..=((mid - top + 4.0) / STEP) as usize {
                let a = top + STEP * i as f32;
                // (the middle of the arm is not a straight line)
                let mid = |d: f32| b.arm.center(d.min(b.arm_len)).1;
                let shift = mid(b.arm_len + a) - mid(b.arm_len);
                let r = exit_ray(&|p| self.dist(p), o + f.dir * a + f.front * shift, f.front * to, 0.3, 30.0) + to * shift;
                long += last.map_or(0.0, |l: f32| STEP.hypot(r - l));
                last = Some(r);
                way.push((a, long, r));
            }
            way
        };
        let (a, b) = (side(1.0), side(-1.0));
        let at = |w: &[(f32, f32, f32)], a: f32| w.iter().copied().min_by(|p, q| (p.0 - a).abs().total_cmp(&(q.0 - a).abs())).unwrap_or_default();
        let want = (at(&a, mid).1 + at(&b, mid).1) * 0.5;
        let find = |w: &[(f32, f32, f32)]| w.windows(2).skip(1).find(|p| p[1].1 >= want).map_or(at(w, mid), |p| {
            let t = (want - p[0].1) / (p[1].1 - p[0].1).max(1e-3);
            (lerp(p[0].0, p[1].0, t), want, p[1].2)
        });
        let (a, b) = (find(&a), find(&b));
        let turn = (mid - (a.0 + b.0) * 0.5, (a.0 - b.0) / (a.2 + b.2).max(1.0), (a.2 - b.2) * 0.5);
        move |q: V3| (a.0 + b.0) * 0.5 + turn.0 + turn.1 * ((q - o).dot(f.front) - turn.2).clamp(-12.0, 12.0)
    }
    /// Above (back of the hand) or below (palm) the middle: the seam runs where this is zero.
    fn above(&self, p: V3) -> f32 {
        let b = self.form.body;
        let f = &b.arm_frame;
        let q = p - f.joint;
        let arm = q.dot(f.top) - b.arm.center(q.dot(f.dir).min(b.arm_len)).0;
        let palm = (p - self.h.o).dot(self.h.up) - self.lift;
        // from the middle of the palm to that of a finger it goes little by little: a step would
        // be a dent in the edge of the piece
        let (_, off) = self.hinges.easy(&self.digits, p);
        let least = off.iter().copied().fold(f32::MAX, f32::min);
        let (s, w) = self.digits.iter().zip(off).enumerate().fold((0.0, 0.0), |(s, w), (i, (d, off))| {
            let k = (-(off - least) / 0.8).exp();
            // (the thumb begins far down in the palm, and lies lower. Beside the little finger
            // there is only one long edge)
            let (from, to) = match self.digits.len() - i {
                1 => (-4.0, 3.0),
                2 => (-3.5, 6.0),
                _ => (-2.5, 3.0),
            };
            let z = d.local(p).z;
            let own = d.above(p) - self.rise * d.tip().1 * smoothstep(0.0, 0.5 * d.tip().0.z, z);
            (s + lerp(palm, own, smoothstep(from, to, z)) * k, w + k)
        });
        lerp(arm, s / w, smoothstep(-2.5, 2.5, self.along(p)))
    }
    fn bounds(&self, from: f32) -> (V3, V3) {
        let f = &self.form.body.arm_frame;
        let start = f.joint + f.dir * (self.form.body.arm_len + from);
        let r = self.form.arm_girth(1.0 + from / self.form.body.arm_len) / TAU * 1.4 + self.off + 2.0;
        let mut pts = vec![(start, r)];
        for d in &self.digits {
            pts.extend(d.line.iter().map(|l| (d.place(v3(0.0, l.1, l.0)), l.2 * (1.0f32).max(1.0 / d.k) + 0.8)));
        }
        pts.extend(self.palm.iter().flat_map(|c| [(c.a, c.ra + 0.8), (c.b, c.rb + 0.8)]));
        boxed(&pts)
    }
}

fn boxed(pts: &[(V3, f32)]) -> (V3, V3) {
    pts.iter().fold((v3(1e9, 1e9, 1e9), v3(-1e9, -1e9, -1e9)), |(a, b), (p, r)| (v3(a.x.min(p.x - r), a.y.min(p.y - r), a.z.min(p.z - r)), v3(b.x.max(p.x + r), b.y.max(p.y + r), b.z.max(p.z + r))))
}

// pieces of a hand
const BACK: u8 = 0;
const PALM: u8 = 1;
const CUFF_BACK: u8 = 2;
const CUFF_PALM: u8 = 3;
const UNDER: u8 = 10;
const HOOF: u8 = 20;
const HOOF_IN: u8 = 30;
/// what lies on top: pads, then claws
const PAD: u8 = 1;
const CLAW: u8 = 40;

/// Names and colors for one item. What each one is for shows in its name: `finish` makes those that
/// are the same into one.
struct Rolls {
    list: Vec<Fabric>,
}

impl Rolls {
    fn get(&mut self, name: &str, color: [f32; 3], pile: f32, sheet: f32) -> usize {
        self.list.iter().position(|f| f.name == name && f.color == color && (f.pile - pile).abs() < 0.05 && f.sheet == sheet).unwrap_or_else(|| {
            self.list.push(Fabric { name: name.into(), color, pile, sheet });
            self.list.len() - 1
        })
    }
}

/// A pad, as a field: negative inside. In the frame of the palm, or of a digit.
type Shape<'a> = Box<dyn Fn(V3) -> f32 + Sync + 'a>;

/// An oval on the underside of a digit near its tip, but not before `z0`.
fn oval<'a>(d: &'a Digit, z0: f32, wide: f32) -> Shape<'a> {
    let (tip, r) = d.tip();
    let end = tip.z + r * 0.50;
    let long = (d.half_width() * wide * 1.30).min((end - z0) * 0.5);
    let c = end - long;
    let wide = (d.half_width() * wide).min(long * 1.05);
    Box::new(move |p| {
        let q = d.local(p);
        // a little like an egg, wider towards the tip
        let w = wide * (1.0 + 0.12 * ((q.z - c) / long).clamp(-1.0, 1.0));
        ((q.x / w).hypot((q.z - c) / long) - 1.0) * wide.min(long)
    })
}

/// The big pad: one round lobe towards the fingers and two behind it. `at` gives places as
/// sideways and along; `r` is half its width.
fn bean<'a>(at: impl Fn(V3) -> (f32, f32) + Sync + 'a, c: (f32, f32), r: f32) -> Shape<'a> {
    Box::new(move |p| {
        let (x, z) = at(p);
        let (x, z) = ((x - c.0) / r, (z - c.1) / r);
        let ball = |a: f32, b: f32, s: f32| (x - a).hypot(z - b) - s;
        // (a corner on each side, and a shallow notch between them)
        let low = smin(ball(-0.56, -0.36, 0.44), ball(0.56, -0.36, 0.44), 0.55);
        smin(smin(low, ball(0.0, -0.10, 0.52), 0.30), ball(0.0, 0.24, 0.60), 0.40) * r
    })
}

/// A pad lifts off the cloth like a cushion.
fn cushion(g: f32, half: f32, high: f32) -> f32 {
    let x = (-g / half).clamp(0.0, 1.0);
    0.05 + high * (1.0 - (1.0 - x) * (1.0 - x)).max(0.0).powf(0.65)
}

/// Pads as pieces of their own, cut out of a copy of the cloth below and puffed up.
fn pad_pieces(base: &Shell, below: &[u8], skin: &(impl Fn(V3) -> f32 + Sync), shape: &Shape, name: &str, high: f32, flow: &dyn Fn(V3) -> V3) -> Option<Garment> {
    let mut s = base.clone();
    s.cut(|f| below.contains(&f.on), shape, skin, |f| f.on = 200);
    s.drop(|f| f.on != 200);
    if s.f.len() < 4 {
        return None;
    }
    s.tidy();
    let half = s.f.iter().flat_map(|f| f.c).map(|i| -shape(s.p[i as usize])).fold(0.0, f32::max);
    if s.f.len() < 90 {
        s.finer(skin, shape);
    }
    // a small one cannot be as high: its cloth would have to stretch too much
    s.puff(skin, |p| cushion(shape(p), half.max(0.3), high.min(half * 0.62)));
    let edge = format!("{name} edge");
    Some(s.garment(&Names { piece: &|_| (name.to_string(), 0), seam: &|_, _| String::new(), open: &|_| edge.clone(), top: &|_| String::new(), flow }))
}

// ---------------------------------------------------------------- claws

/// A claw on the tip of a digit: the way it grows, and how thick it is.
struct Claw {
    /// in the frame of the digit
    b: V3,
    out: V3,
    down: V3,
    long: f32,
    r: f32,
    /// how far it bends down (share of its length)
    bend: f32,
    /// 0 = blunt, 1 = a needle
    tip: f32,
    plate: Option<Plate>,
}

/// What holds a printed claw: a round plate under the cloth, with holes to sew it on. It is flat
/// below, to print it standing, and falls away from the neck above, like the tip of the digit.
#[derive(Clone, Copy)]
struct Plate {
    /// how deep under the cloth it is at the neck, and at its rim
    deep: (f32, f32),
    /// how far it stands out around the neck
    ring: f32,
}

/// A printed claw is this much thinner where it comes out of the cloth, so that it stays in its hole.
const NECK: f32 = 0.78;
/// Thickness of the rim of its plate (cm).
const RIM: f32 = 0.22;
pub const CLAW_LONG: std::ops::RangeInclusive<f32> = 1.0..=10.0;

impl Claw {
    fn new(d: &Digit, skin: &impl Fn(V3) -> f32, long: f32, tip: f32, high: f32, print: bool) -> Claw {
        let (c, r) = d.tip();
        let e = v3(0.0, high.sin(), high.cos());
        let out = v3(0.0, high.sin() * 0.55, high.cos()).norm();
        // out from the middle of the tip to just below its skin
        let mut far = r * 0.5;
        for _ in 0..24 {
            far -= d.eval(d.place(c + e * far)) + 0.1 * r.min(2.0);
        }
        // (its length is measured straight from the root to the point)
        let bend = if print { 0.52 } else { 0.42 };
        let along = long / 1f32.hypot(bend);
        let most = d.half_width() * lerp(0.50, 0.62, smoothstep(2.4, 7.0, long));
        let thick = if print { 0.24 * long + 0.20 } else { 0.20 * long + 0.18 };
        let mut claw = Claw { b: c + e * far.clamp(0.0, 1.5 * r), out, down: v3(0.0, -out.z, out.y), long: along, r: thick.min(most), bend, tip: tip.clamp(0.0, 1.0), plate: None };
        if print {
            // the rim has to be some way inside to stay under a round tip: that of a smaller one less
            let under = |r: f32| (3..=40).map(|i| 0.05 * i as f32).find(|deep| (0..16).all(|j| skin(d.place(claw.foot(-deep, TAU * j as f32 / 16.0, r))) < -0.04)).unwrap_or(2.0);
            let tries = [1.0, 0.92, 0.84, 0.76, 0.68, 0.6].into_iter().flat_map(|k| [0.62, 0.54, 0.46].map(|ring| (k, ring)));
            let all: Vec<_> = tries.map(|(k, ring)| (k, Plate { deep: (under(claw.r * k * NECK + 0.05), under(claw.r * k * NECK + ring)), ring })).collect();
            let (k, plate) = all.iter().find(|q| q.1.deep.1 < 0.85).or(all.last()).copied().unwrap_or((1.0, Plate { deep: (0.2, 0.6), ring: 0.5 }));
            claw.r *= k;
            claw.plate = Some(plate);
        }
        claw
    }
    /// How thick it is along its length, as a share.
    fn slim(&self, t: f32) -> f32 {
        let s = self.tip * 2.0;
        let (a, b) = if s < 1.0 { (lerp(3.2, 1.35, s), lerp(0.5, 1.0, s)) } else { (lerp(1.35, 1.0, s - 1.0), lerp(1.0, 1.4, s - 1.0)) };
        (1.0 - t.clamp(0.0, 1.0).powf(a)).max(0.0).powf(b)
    }
    /// `t` = 0 at the root, 1 at the point; a little before the root it goes on inside.
    fn at(&self, t: f32) -> (V3, V3, f32) {
        let c = self.b + self.out * (self.long * t) + self.down * (self.long * self.bend * t * t.abs());
        let way = (self.out + self.down * (2.0 * self.bend * t.max(0.0))).norm();
        (c, way, self.r * self.slim(t))
    }
    fn point(&self, t: f32, a: f32) -> V3 {
        let (c, way, r) = self.at(t);
        let side = v3(1.0, 0.0, 0.0);
        let up = side.cross(way).norm() * -1.0;
        // seam below: a = 0
        c + (up * -a.cos() + side * a.sin()) * r
    }
    /// Distance from its middle line, less its thickness: where it meets the cloth.
    fn field(&self, q: V3) -> f32 {
        let far = |cm: f32| (cm / self.long).min(0.5);
        let t = ((q - self.b).dot(self.out) / self.long).clamp(-far(1.0), far(1.2f32.max(1.3 * self.r)));
        let (c, _, r) = self.at(t);
        let v = q - c;
        let side = v - self.out * v.dot(self.out);
        side.len() - if self.plate.is_some() { self.r * NECK } else { r } + if v.dot(self.out) < -1.2 { 5.0 } else { 0.0 }
    }
    const COLS: usize = 12;

    /// Its cloth, with an open root on that of the digit. A pointed one is one piece, folded around
    /// and sewn together below; a blunt one has two halves, as that does not go flat in one.
    /// `inner` is the way to the inner side.
    fn piece(&self, d: &Digit, skin: &impl Fn(V3) -> f32, name: &str, inner: V3) -> Garment {
        let (n, m) = (((self.long / 0.35) as usize).clamp(8, 22), Self::COLS);
        // where each line from the point back to the root comes to the cloth
        let most = (1.1f32.max(1.4 * self.r) / self.long).min(0.45);
        let root: Vec<f32> = (0..=m)
            .map(|j| {
                let a = TAU * j as f32 / m as f32;
                let f = |t: f32| skin(d.place(self.point(t, a)));
                let (mut lo, mut hi) = (-most, most);
                if f(lo) > 0.0 {
                    return lo;
                }
                for _ in 0..14 {
                    let mid = (lo + hi) * 0.5;
                    if f(mid) < 0.05 { lo = mid } else { hi = mid }
                }
                hi
            })
            .collect();
        // (closer together where it gets round at its end)
        let close = lerp(2.0, 1.0, (self.tip * 2.0).min(1.0));
        let way = (d.place(self.at(1.0).0) - d.place(self.b)).norm();
        let make = |name: String, on: std::ops::RangeInclusive<usize>| {
            let w = on.clone().count() as u32;
            let mut p: Vec<V3> = Vec::new();
            for i in 0..n {
                let u = 1.0 - (1.0 - i as f32 / n as f32).powf(close);
                p.extend(on.clone().map(|j| d.place(self.point(lerp(root[j], 1.0, u), TAU * j as f32 / m as f32))));
            }
            let tip = p.len() as u32;
            p.push(d.place(self.at(1.0).0));
            let mut faces: Vec<[u32; 4]> = (0..n as u32 - 1).flat_map(|i| (0..w - 1).map(move |j| [i * w + j, i * w + j + 1, (i + 1) * w + j + 1, (i + 1) * w + j])).collect();
            let last = (n as u32 - 1) * w;
            faces.extend((0..w - 1).map(|j| [last + j, last + j + 1, tip, tip]));
            let mut q = Panel { name, rows: 0, cols: 0, flow: vec![way; p.len()], fabric: 0, p, faces };
            face_out(&mut q, d.place(self.at(0.4).0));
            q
        };
        let halves = self.tip < 0.35;
        let panels = if halves {
            let first = (d.place(v3(1.0, 0.0, 0.0)) - d.place(V3::default())).dot(inner) > 0.0;
            let of = |k: bool| format!("{name} {}", if k == first { "inner" } else { "outer" });
            vec![make(of(true), 0..=m / 2), make(of(false), m / 2..=m)]
        } else {
            vec![make(name.into(), 0..=m)]
        };
        let line = |panel: usize, j: usize, w: usize| EdgeRef { panel, idx: (0..n).map(|i| i * w + j).chain([n * w]).collect() };
        let h = m / 2;
        let seams = if halves {
            vec![Seam { name: format!("{name} lower seam"), a: line(0, 0, h + 1), b: line(1, h, h + 1) }, Seam { name: format!("{name} upper seam"), a: line(0, h, h + 1), b: line(1, 0, h + 1) }]
        } else {
            vec![Seam { name: format!("{name} seam"), a: line(0, 0, m + 1), b: line(0, m, m + 1) }]
        };
        let parts = (0..panels.len()).map(|panel| EdgeRef { panel, idx: (0..if halves { h + 1 } else { m + 1 }).collect() }).collect();
        Garment { name: String::new(), panels, seams, edges: vec![OpenEdge { name: format!("{name} root"), parts }], fabrics: vec![], marks: vec![] }
    }

    /// A place on the plate and on the neck above it: how high over the root, which way from its
    /// middle, and how far from there.
    fn foot(&self, z: f32, a: f32, r: f32) -> V3 {
        let side = v3(1.0, 0.0, 0.0);
        self.b + self.out * z + (side.cross(self.out).norm() * a.cos() + side * a.sin()) * r
    }

    /// To print: a curved claw on a round plate with holes around it to sew it on. The cloth lies
    /// on the plate, around the neck, and the claw gets thicker again above it.
    fn solid(&self, d: &Digit, name: &str) -> Solid {
        /// steps along the plate from one hole to the next
        const A: usize = 6;
        let Plate { deep: (deep, rim), ring } = self.plate.unwrap_or(Plate { deep: (0.2, 0.6), ring: 0.5 });
        let neck = self.r * NECK;
        let (mid, far, hole) = (neck + ring * 0.52, neck + ring, ring * 0.23);
        let holes = ((TAU * mid / 0.80).round() as usize).clamp(6, 9);
        let m = holes * A;
        let turn = |j: f32| TAU * j / m as f32;
        let mut pos: Vec<V3> = Vec::new();
        let mut row = |f: &dyn Fn(f32) -> V3, n: usize, step: f32, from: f32| -> usize {
            pos.extend((0..n).map(|j| f(turn(from + j as f32 * step))));
            pos.len() - n
        };
        // higher than wide, but round where the plate begins
        let body = |c: V3, way: V3, r: f32, slim: f32, a: f32| {
            let side = v3(1.0, 0.0, 0.0);
            c + (side.cross(way).norm() * a.cos() + side * (a.sin() * slim)) * r
        };
        // from the plate up: the neck, and then the claw to its point
        let mut rows = vec![row(&|a| self.foot(-deep, a, neck), m, 1.0, 0.0)];
        if deep > 0.2 {
            rows.push(row(&|a| self.foot(-deep * 0.5, a, neck), m, 1.0, 0.0));
        }
        // how high the upper side of the plate is
        let top = |r: f32| -lerp(deep, rim, ((r * r - neck * neck) / (far * far - neck * neck)).clamp(0.0, 1.0));
        let up = (0.30 * self.long).min(0.55);
        const N: usize = 32;
        for i in 0..N {
            let t = 0.5 - 0.5 * (PI * i as f32 / N as f32).cos();
            let (c, way, r) = self.at(t);
            let full = smoothstep(0.02, up, t * self.long);
            // (a needle is still thick enough to print)
            rows.push(row(&|a| body(c, way, (r * lerp(NECK, 1.0, full)).hypot(0.045 * t), lerp(1.0, 0.86, full), a), m, 1.0, 0.0));
        }
        let (low, bevel) = (-rim - RIM, 0.05);
        let under = row(&|a| self.foot(low, a, neck), m, 1.0, 0.0);
        let walls = [(low, far - bevel), (low + bevel, far), (-rim - bevel, far), (top(far - bevel), far - bevel)].map(|(z, r)| row(&|a| self.foot(z, a, r), m, 1.0, 0.0));
        let between = [low, top(mid)].map(|z| row(&|a| self.foot(z, a, mid), holes, A as f32, 0.0));
        // each hole has as many corners as the patch of the plate around it
        let edge = |k: usize, inner: usize, outer: usize, mids: usize| -> Vec<usize> {
            let on = |j: usize| (k * A + j) % m;
            (0..=A).map(|j| inner + on(j)).chain([mids + (k + 1) % holes]).chain((0..=A).rev().map(|j| outer + on(j))).chain([mids + k]).collect()
        };
        let mut faces: Vec<[usize; 4]> = Vec::new();
        for k in 0..holes {
            let (below, above) = (edge(k, under, walls[0], between[0]), edge(k, rows[0], walls[3], between[1]));
            let n = below.len();
            let a = turn((k as f32 + 0.5) * A as f32);
            // (the corners of the patch start on its inner side, before its middle)
            let round: Vec<(f32, f32)> = (0..n).map(|i| (TAU * (i as f32 - A as f32 * 0.5) / n as f32).sin_cos()).map(|(s, c)| (mid - c * hole, s * hole)).collect();
            let cut = [true, false].map(|flat| {
                pos.extend(round.iter().map(|&(r, side)| (r.hypot(side), a + side.atan2(r))).map(|(r, a)| self.foot(if flat { low } else { top(r) }, a, r)));
                pos.len() - n
            });
            for i in 0..n {
                let j = (i + 1) % n;
                faces.push([above[j], above[i], cut[1] + i, cut[1] + j]);
                faces.push([below[i], below[j], cut[0] + j, cut[0] + i]);
                faces.push([cut[1] + j, cut[1] + i, cut[0] + i, cut[0] + j]);
            }
        }
        let next = |j: usize| (j + 1) % m;
        for w in rows.windows(2).chain(walls.windows(2)) {
            faces.extend((0..m).map(|j| [w[0] + j, w[0] + next(j), w[1] + next(j), w[1] + j]));
        }
        let (a, b, last) = (pos.len(), pos.len() + 1, rows[rows.len() - 1]);
        pos.extend([self.foot(low, 0.0, 0.0), self.at(1.0).0]);
        faces.extend((0..m).flat_map(|j| [[under + next(j), under + j, a, a], [last + j, last + next(j), b, b]]));
        let mut mesh = QuadMesh { pos: pos.into_iter().map(|q| d.place(q)).collect(), nrm: vec![], quads: faces.into_iter().map(|f| f.map(|i| i as u32)).collect() };
        if crate::foam::litres(&mesh) < 0.0 {
            mesh.quads.iter_mut().for_each(|q| q.reverse());
        }
        Solid::closed(name, mesh).standing(d.place(self.out) - d.place(V3::default()))
    }
}

/// Faces look away from a point inside.
fn face_out(p: &mut Panel, inside: V3) {
    let vote: f32 = p.faces.iter().map(|f| f.map(|i| p.p[i as usize])).map(|v| (v[2] - v[0]).cross(v[3] - v[1]).dot(v[0] - inside)).sum();
    if vote < 0.0 {
        p.reverse();
    }
}

// ---------------------------------------------------------------- hand paws

/// Everything there is of a pair of paws.
#[derive(Default)]
pub struct Made {
    /// the cloth, left and right, to wear over the suit or to put into it
    pub cloth: Option<Garment>,
    /// hard parts to print: claws and hooves
    pub hard: Vec<Solid>,
    pub colors: Vec<[f32; 3]>,
    /// for the cloth, and for the hand in it
    pub hinges: Option<[Hinges; 2]>,
}

/// The end of a sleeve or a leg of the suit, as a closed line on the left side.
pub type Cuff = Vec<V3>;

pub fn hands(form: &Form, p: &HandPaws, off: f32, cuff: Option<&Cuff>, draft: bool) -> Made {
    let h = if draft { 0.75 } else { 0.5 };
    let mut rolls = Rolls { list: vec![] };
    let mut out = Made::default();
    let sewn = cuff.is_some();
    // over the suit it goes over the sleeve
    let room = if sewn { off } else { off + 0.12 + p.ease / TAU };
    let shape = HandShape::new(form, p, room, false, 0);
    out.hinges = Some([shape.hinges.clone(), shape.hinges.bare(&shape.h, p)]);
    let mut left = sound(h, draft, &mut out, |h, web, out| {
        let s = HandShape { web: shape.web * web, ..HandShape::new(form, p, room, false, 0) };
        hand_cover(&s, p, cuff, h, &mut rolls, None, out)
    });
    if p.lining {
        let room = if sewn { off - 0.15 } else { off + 0.06 + p.ease / TAU * 0.5 };
        let mut one = |close: usize| {
            let s = HandShape { within: Some(&shape), hinges: shape.hinges.clone(), ..HandShape::new(form, p, room, true, close) };
            sound(h, draft, &mut Made::default(), |h, _, out| hand_cover(&s, p, cuff, h, &mut rolls, Some("Paw lining"), out))
        };
        // on some hands the first fold leaves a hole behind it
        let mut g = one(0);
        for close in 1..FOLDS.len() {
            if g.panels.iter().all(|p| borders(&p.faces) == 1) {
                break;
            }
            g = one(close);
        }
        left.add(Garment { fabrics: rolls.list.clone(), ..g });
    }
    left.fabrics = rolls.list;
    left.name = "Hand paws".into();
    let right = p.right.map(|c| {
        move |name: &str| match name {
            "Cuff fur" => c.cuff,
            "Paw pads" => c.pads,
            "Claws" | "Hooves" => c.claws,
            "Paw lining" => c.lining,
            _ => c.fur,
        }
    });
    out.cloth = Some(finish(left, right));
    out
}

/// How far out on the thumb and on the first finger the lining is closed between them.
const FOLDS: [(f32, f32); 4] = [(0.42, 0.22), (0.26, 0.06), (0.10, -0.10), (-0.06, -0.26)];

/// How many lines go around a piece: one, or more if it has holes.
fn borders(faces: &[[u32; 4]]) -> usize {
    let sides = || faces.iter().flat_map(|f| (0..4).map(move |k| (f[k], f[(k + 1) % 4]))).filter(|s| s.0 != s.1);
    let all: std::collections::HashSet<(u32, u32)> = sides().collect();
    let mut next: std::collections::BTreeMap<u32, u32> = sides().filter(|s| !all.contains(&(s.1, s.0))).collect();
    let mut n = 0;
    while let Some((&s, _)) = next.first_key_value() {
        let mut i = s;
        while let Some(j) = next.remove(&i) {
            i = j;
        }
        n += 1;
    }
    n
}

/// Where two parts just touch, the cloth can close on itself or go around a hole. Then a slightly
/// finer net is taken, and rounder gaps between fingers and toes.
fn sound(h: f32, draft: bool, out: &mut Made, mut make: impl FnMut(f32, f32, &mut Made) -> Garment) -> Garment {
    for (k, web) in [(1.0, 1.0), (0.94, 1.0), (0.97, 2.2), (0.91, 3.6)] {
        let mut made = Made::default();
        let g = make(h * k, web, &mut made);
        if draft || web > 3.0 || g.panels.iter().all(|p| single(&p.faces) && borders(&p.faces) == 1) {
            out.hard.append(&mut made.hard);
            out.colors.append(&mut made.colors);
            return g;
        }
    }
    unreachable!()
}

/// Both sides, and only the fabrics that are used, each of them once. `right` gives the color of a
/// fabric on the right side, by its name, when that has colors of its own.
fn finish(left: Garment, right: Option<impl Fn(&str) -> [f32; 3]>) -> Garment {
    let mut g = left.both_sides();
    if let Some(color) = right {
        let n = g.fabrics.len();
        let other: Vec<Fabric> = g.fabrics.iter().map(|f| Fabric { name: format!("{}, right", f.name), color: color(&f.name), ..f.clone() }).collect();
        g.fabrics.extend(other);
        g.panels.iter_mut().filter(|p| p.name.ends_with(" R")).for_each(|p| p.fabric += n);
    }
    let mut list: Vec<Fabric> = Vec::new();
    let to: Vec<usize> = g
        .fabrics
        .iter()
        .enumerate()
        .map(|(k, f)| {
            if !g.panels.iter().any(|p| p.fabric == k) {
                return 0;
            }
            list.iter().position(|q| q.color == f.color && (q.pile - f.pile).abs() < 0.05 && q.sheet == f.sheet).unwrap_or_else(|| {
                list.push(f.clone());
                list.len() - 1
            })
        })
        .collect();
    g.panels.iter_mut().for_each(|p| p.fabric = to[p.fabric]);
    g.fabrics = list;
    g
}

/// The cloth of the left hand; with `lining` only the plain pieces, with that name.
fn hand_cover(s: &HandShape, p: &HandPaws, cuff: Option<&Cuff>, h: f32, rolls: &mut Rolls, lining: Option<&str>, out: &mut Made) -> Garment {
    let skin = |q: V3| s.dist(q);
    let outer = lining.is_none();
    let top = cuff.map_or(-p.cuff.max(0.5), |c| c.iter().map(|q| s.along(*q)).fold(f32::MIN, f32::max) + 0.8);
    let (lo, hi) = s.bounds(top - 1.0);
    let mut sh = Shell::around(&|q| smax(s.dist(q), top - 1.4 - s.along(q), 0.4), lo, hi, h);
    sh.cut(|_| true, |q| s.along(q) - top, &skin, |f| f.on = GONE);
    sh.drop(|f| f.on == GONE);
    let n = s.digits.len();
    // --- hooves: the ends of the fingers, in two halves each ---
    let hoof = p.hoofed() && outer;
    if hoof {
        for (k, d) in s.digits.iter().enumerate() {
            let from = hoof_line(d);
            // cloth stays wherever a hard shell does not reach
            let shell = |q: V3| if p.hard { d.eval(q) - 0.25 } else { f32::MIN };
            sh.cut(|f| f.on == BACK, |q| smax(from - d.local(q).z + d.local(q).y * 0.12, d.eval(q) - nearest(&s.digits, q, k, s.hand(q)), 0.2).max(shell(q)), &skin, |f| f.on = HOOF + k as u8);
            if p.hard {
                continue;
            }
            sh.cut(|f| f.on == HOOF + k as u8, |q| d.local(q).x, &skin, |f| f.on = HOOF_IN + k as u8);
        }
        if p.hard {
            sh.drop(|f| f.on >= HOOF);
        }
    }
    // --- the seam around the hand ---
    sh.cut(|f| f.on == BACK, |q| s.above(q), &skin, |f| f.on = PALM);
    let wrist = WRIST.max(top + 2.2).min(1.3f32.max(top + 1.2));
    let own_cuff = p.own_cuff && wrist - top > 2.0;
    let level = s.within.unwrap_or(s).level(top, wrist);
    let cuff_line = |q: V3| s.along(q) - level(q);
    if own_cuff {
        sh.cut(|f| f.on <= PALM, |q| cuff_line(q), &skin, |f| f.on += CUFF_BACK);
    } else if p.wrist_slit {
        sh.cut(|f| f.on == PALM, |q| cuff_line(q), &skin, |f| f.on = CUFF_PALM);
    }
    let uncut = sh.clone();
    // --- openings on the palm ---
    let root = |d: &Digit| 0.15 * d.tip().0.z + s.within.unwrap_or(s).out(&d.name);
    // (they are only cuts: the pieces come together again at the end, with a line where the cut is)
    if p.finger_slits {
        for (k, d) in s.digits.iter().enumerate() {
            let z0 = root(d);
            sh.cut(|f| f.on == PALM, |q| smax(z0 - d.local(q).z, d.eval(q) - nearest(&s.digits, q, k, f32::MAX), 0.1), &skin, |f| f.on = UNDER + k as u8);
        }
    }
    let across = |q: V3| (q - s.h.o).dot(s.h.wide);
    sh.tidy();
    sh.ease(&skin, 6);
    // --- what is sewn on top ---
    let flow = |_: V3| s.h.dir;
    let mut extra: Vec<(Garment, usize)> = Vec::new();
    let mut tops: Vec<(u8, String)> = Vec::new();
    if outer && p.pads {
        let cloth = rolls.get("Paw pads", p.pad_color, 0.0, 0.0);
        let mut pads: Vec<(String, Shape)> = Vec::new();
        if !p.hoofed() {
            for (k, d) in s.digits.iter().enumerate() {
                let (tip, r) = d.tip();
                let under = |z: f32| d.place(v3(0.0, tip.y - r, z));
                let free = |z: f32| nearest(&s.digits, under(z), k, f32::MAX) - d.eval(under(z)) > 0.7;
                // it starts where the finger comes out from between the others
                let from = root(d) + 0.55;
                let most = tip.z + r * 0.46 - 2.2;
                let from = (0..40).map(|i| from + 0.2 * i as f32).find(|&z| free(z) || z > most).unwrap_or(from);
                // (a slim finger has more of its width under the pad)
                let egg = oval(d, from, lerp(0.80, 0.66, smoothstep(1.0, 1.7, d.half_width())));
                // never onto the next finger
                let pad = move |q: V3| smax(egg(q), (d.eval(q) - nearest(&s.digits, q, k, f32::MAX)) * 0.6 + 0.35, 0.4);
                pads.push((format!("{} pad", big(&d.name)), Box::new(pad)));
            }
        }
        let a = |q: V3| (q - s.h.o).dot(s.h.dir);
        let r = (s.half * 0.76).min(0.245 * s.h.len) * if p.hoofed() { 0.76 } else { 1.0 };
        let knuckle = s.digits[..n - 1].iter().map(|d| a(d.place(v3(0.0, 0.0, root(d))))).fold(f32::MAX, f32::min);
        let far = (knuckle + if p.finger_slits { -0.4 } else { 0.5 }) - 0.86 * r;
        let near = wrist + 0.88 * r + if p.wrist_slit { 0.6 } else { 0.4 };
        pads.push(("Palm pad".into(), bean(move |q| (across(q), a(q)), (0.12 * s.half, far.max(near.min(far + 1.0))), r)));
        for (k, (name, shape)) in pads.iter().enumerate() {
            let t = PAD + k as u8;
            sh.cut(|f| (f.on == PALM || (UNDER..HOOF).contains(&f.on)) && f.top == 0, shape, &skin, |f| f.top = t);
            tops.push((t, name.clone()));
            extra.extend(pad_pieces(&uncut, &[PALM], &skin, shape, name, 0.12 + p.pad_stuff, &flow).map(|g| (g, cloth)));
        }
    }
    let colors = [p.claw_color, p.right.map_or(p.claw_color, |c| c.claws)];
    if outer && p.has_claws() {
        let cloth = rolls.get("Claws", p.claw_color, 0.0, 0.0);
        for (k, d) in s.digits.iter().enumerate() {
            let c = Claw::new(d, &skin, p.claw_len, p.claw_tip, 0.42, p.claws == Claws::Print);
            let name = format!("{} claw", big(&d.name));
            let t = CLAW + k as u8;
            sh.cut(|f| f.top == 0, |q| c.field(d.local(q)), &skin, |f| f.top = t);
            tops.push((t, name.clone()));
            if p.claws == Claws::Sewn {
                extra.push((c.piece(d, &skin, &name, s.h.wide), cloth));
            } else {
                both(out, c.solid(d, &name), colors);
            }
        }
    }
    if hoof && p.hard {
        for (k, d) in s.digits.iter().enumerate() {
            let from = hoof_line(d);
            // each one is whole, with a little room to the next
            let edge = |q: V3| from - d.local(q).z + d.local(q).y * 0.12;
            let f = |q: V3| smax(d.eval(q), (d.eval(q) - nearest(&s.digits, q, k, f32::MAX)) * 0.5 + 0.1, 0.5) + lip(edge(q));
            let (lo, hi) = boxed(&d.line.iter().map(|l| (d.place(v3(0.0, l.1, l.0)), l.2 * 1.2 / d.k.min(1.0) + 1.0)).collect::<Vec<_>>());
            let mut one = Shell::around(&f, lo, hi, h * 0.8);
            one.cut(|_| true, |q| edge(q) - LIP, &f, |f| f.on = 1);
            one.drop(|f| f.on == 0);
            both(out, Solid::closed(&format!("Hoof {}", d.name), largest(one.thicken(&f, WALL))), colors);
        }
    }
    // --- on to the sleeve ---
    if let (Some(c), true) = (cuff, outer) {
        let rim = sh.rims().into_iter().max_by(|a, b| rim_len(&sh, a).total_cmp(&rim_len(&sh, b)));
        let far = |l: &Vec<u32>| l.iter().map(|&i| s.along(sh.p[i as usize])).fold(f32::MAX, f32::min);
        if let Some(rim) = sh.rims().into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).or(rim) {
            sh.reach(&rim, c);
        }
    }
    let fur = if outer { rolls.get("Paw fur", p.color, p.pile, 0.0) } else { rolls.get("Paw lining", p.lining_color, 0.0, 0.0) };
    let (cuff_fur, hoof_cloth) = if outer { (rolls.get("Cuff fur", p.cuff_color, p.cuff_pile, 0.0), rolls.get("Hooves", p.claw_color, 0.0, 0.0)) } else { (fur, fur) };
    let pre = lining.unwrap_or("Paw");
    let digit = |on: u8, from: u8| s.digits[(on - from) as usize].name.clone();
    let piece = |on: u8| match on {
        BACK => (format!("{pre} back"), fur),
        PALM => (format!("{pre} palm"), fur),
        CUFF_BACK => (format!("{pre} cuff back"), cuff_fur),
        CUFF_PALM => (format!("{pre} cuff palm"), if own_cuff { cuff_fur } else { fur }),
        HOOF..HOOF_IN => (format!("Hoof {} inner", digit(on, HOOF)), hoof_cloth),
        _ => (format!("Hoof {} outer", digit(on, HOOF_IN)), hoof_cloth),
    };
    let part = if outer { "Paw" } else { "Paw lining" };
    let seam = |a: u8, b: u8| match (a, b) {
        (BACK, PALM) => format!("{part} side"),
        (CUFF_BACK, CUFF_PALM) => format!("{part} cuff side"),
        (BACK | PALM, CUFF_BACK | CUFF_PALM) => format!("{part} wrist"),
        (HOOF..HOOF_IN, HOOF_IN..) => format!("Hoof {} middle", digit(a, HOOF)),
        (_, HOOF..) => format!("Hoof {} edge", digit(if b >= HOOF_IN { b - HOOF_IN + HOOF } else { b }, HOOF)),
        _ => format!("{part} seam"),
    };
    let open = |q: V3| {
        if s.along(q) < top + 0.6 {
            return format!("{part} opening");
        }
        let k = (0..n).min_by(|&a, &b| s.digits[a].eval(q).total_cmp(&s.digits[b].eval(q))).unwrap_or(0);
        format!("Hoof {} edge", s.digits[k].name)
    };
    let named = |t: u8| tops.iter().find(|q| q.0 == t).map_or(String::new(), |q| q.1.clone());
    // --- the cuts, long enough for a finger or the hand ---
    if p.finger_slits {
        for (k, d) in s.digits.iter().enumerate() {
            let (z0, half) = (root(d), d.half_at(root(d)));
            let own = p.groups().get(k).map_or(1, |g| g.len()) as f32;
            let need = s.form.body.m.finger_girth * (0.60 + 0.42 * (own - 1.0));
            let wide = half * (need * 0.5 / half).min(PI * 0.5).sin().clamp(0.62, 0.95);
            // some cloth stays between it and the next one, and beside the seam
            let free = |q: V3| nearest(&s.digits, q, k, f32::MAX) - d.eval(q) > 0.5 && s.above(q) < -0.3;
            sh.slit(format!("{part} {} slit", d.name), [PALM, UNDER + k as u8], |a, b| {
                let on = free((a + b) * 0.5);
                let (a, b) = (d.local(a), d.local(b));
                on && (a.x + b.x).abs() < 2.0 * wide && (a.z + b.z - 2.0 * z0).abs() < 2.0 && (a.z - b.z).abs() < 1.5 * (a.x - b.x).abs()
            });
        }
        (0..n as u8).for_each(|k| sh.join(UNDER + k, PALM));
    }
    if p.wrist_slit {
        // with a cuff of its own the seam to it stays open there
        let wide = s.form.arm_girth(1.0) / TAU * 1.05 + s.off;
        sh.slit(format!("{part} wrist slit"), [PALM, CUFF_PALM], |a, b| (across(a) + across(b)).abs() < 2.0 * wide && s.above((a + b) * 0.5) < -0.4);
        if !own_cuff {
            sh.join(CUFF_PALM, PALM);
        }
    }
    let mut g = sh.garment(&Names { piece: &piece, seam: &seam, open: &open, top: &named, flow: &flow });
    g.fabrics = rolls.list.clone();
    for (mut e, cloth) in extra {
        e.panels.iter_mut().for_each(|p| p.fabric = cloth);
        e.fabrics = rolls.list.clone();
        g.add(e);
    }
    g
}

const WALL: f32 = 0.3;
/// A printed hoof goes on this far under the cloth, a little slimmer, to glue the cloth to.
const LIP: f32 = 0.8;

/// How much slimmer: `edge` is negative on the hoof and positive under the cloth.
fn lip(edge: f32) -> f32 {
    0.22 * smoothstep(-0.10, 0.12, edge)
}

fn hoof_line(d: &Digit) -> f32 {
    d.line[2].0 * 0.42
}

fn big(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |a| a.to_uppercase().collect::<String>() + c.as_str())
}

fn rim_len(s: &Shell, l: &[u32]) -> f32 {
    (0..l.len()).map(|i| (s.p[l[i] as usize] - s.p[l[(i + 1) % l.len()] as usize]).len()).sum()
}

/// `colors`: of the left and the right one.
fn both(out: &mut Made, s: Solid, colors: [[f32; 3]; 2]) {
    for ((sd, m), color) in [("L", false), ("R", true)].into_iter().zip(colors) {
        out.hard.push(s.side(&format!("{} {sd}", s.name), m));
        out.colors.push(color);
    }
}

/// `rough`: only for a quick look.
fn hard_shell(f: &(impl Fn(V3) -> f32 + Sync), lo: V3, hi: V3, h: f32, name: &str, rough: bool) -> Solid {
    let net = |h: f32| largest(mesh_field(lo, hi, h, &|p, _| f(p), &|c, r| touches(f, c, r, f(c)).then_some(0)));
    // where a gap is just as wide as the net is fine, two sheets can share an edge: another net
    // does not do that
    let mut q = net(h);
    for k in [0.94, 0.87, 1.05, 0.81] {
        if rough || clean(&q) {
            break;
        }
        q = net(h * k);
    }
    Solid::closed(name, q)
}

/// No edge has more than two faces.
fn clean(q: &QuadMesh) -> bool {
    single(&q.quads)
}

/// No edge joins more than two faces.
fn single(faces: &[[u32; 4]]) -> bool {
    let mut n: std::collections::HashMap<(u32, u32), u8> = std::collections::HashMap::with_capacity(faces.len() * 2);
    faces.iter().flat_map(|f| (0..4).map(move |k| (f[k], f[(k + 1) % 4]))).filter(|e| e.0 != e.1).all(|(a, b)| {
        let e = n.entry((a.min(b), a.max(b))).or_default();
        *e += 1;
        *e < 3
    })
}

/// Only the biggest part of a mesh.
fn largest(q: QuadMesh) -> QuadMesh {
    let mut up: Vec<u32> = (0..q.pos.len() as u32).collect();
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    for f in &q.quads {
        for k in 1..4 {
            let (a, b) = (root(&mut up, f[0]), root(&mut up, f[k]));
            up[a.max(b) as usize] = a.min(b);
        }
    }
    let mut n = vec![0u32; q.pos.len()];
    q.quads.iter().for_each(|f| n[root(&mut up, f[0]) as usize] += 1);
    let most = (0..n.len()).max_by_key(|&i| n[i]).unwrap_or(0) as u32;
    let mut to = vec![u32::MAX; q.pos.len()];
    let mut out = QuadMesh::default();
    for f in &q.quads {
        if root(&mut up, f[0]) == most {
            out.quads.push(f.map(|i| {
                if to[i as usize] == u32::MAX {
                    to[i as usize] = out.pos.len() as u32;
                    out.pos.push(q.pos[i as usize]);
                    out.nrm.extend(q.nrm.get(i as usize));
                }
                to[i as usize]
            }));
        }
    }
    out
}

// ---------------------------------------------------------------- the foot

/// What is made around the foot.
#[derive(Clone, Copy, PartialEq)]
enum Coat {
    Fur,
    Lining,
}

/// A pipe that stands on the floor, with a round edge below.
struct Tube {
    a: V3,
    b: V3,
    ra: f32,
    rb: f32,
    rim: f32,
}

impl Tube {
    fn eval(&self, p: V3) -> f32 {
        let t = ((p.y - self.a.y) / (self.b.y - self.a.y)).clamp(0.0, 1.0);
        let c = self.a.lerp(self.b, t);
        let (x, y) = ((p.x - c.x).hypot(p.z - c.z) - lerp(self.ra, self.rb, t) + self.rim, self.a.y - p.y + self.rim);
        x.max(y).min(0.0) + x.max(0.0).hypot(y.max(0.0)) - self.rim
    }
}

/// The lower part of a boot: from the heel it gets wider to the front in one smooth curve, so there
/// is no hollow beside the foot where the toes begin. Its sides go straight down to the floor.
struct Hull {
    /// how far along the foot its ends are, and half its width there
    heel: (f32, f32),
    front: (f32, f32),
    /// its widest place, and how far it goes over and under that
    mid: f32,
    up: f32,
    down: f32,
}

impl Hull {
    /// `q` is in the frame of the foot.
    fn eval(&self, q: V3) -> f32 {
        let y = q.y - self.mid;
        let t = ((q.z - self.heel.0) / (self.front.0 - self.heel.0)).clamp(0.0, 1.0);
        let (r, h) = (lerp(self.heel.1, self.front.1, t), if y > 0.0 { self.up } else { self.down });
        let (a, b) = (q.x.hypot(q.z - lerp(self.heel.0, self.front.0, t)) / r, y.abs() / h);
        let s = a * a * a + b * b * b;
        if s < 1e-4 {
            return -r.min(h);
        }
        (s.cbrt() - 1.0) * s.powf(2.0 / 3.0) / (a * a / r).hypot(b * b / h)
    }
}

struct FootShape<'a> {
    /// the leg in it, with the padding of the suit
    form: &'a Form<'a>,
    /// ... or the client's own leg, where the suit's padding ends with the suit above
    bare: Option<Form<'a>>,
    b: &'a Body,
    /// the shape of a leg with a calf and a hock; without it the boot follows the leg in it
    calf: Option<Form<'a>>,
    tall: bool,
    sewn: bool,
    /// a low boot instead stands straight like a pipe
    tube: Option<Tube>,
    hull: Option<Hull>,
    /// so much thicker a leg with a hock is at the ankle, and none of that at the hock
    flare: f32,
    high: f32,
    toes: Vec<Digit>,
    blobs: Vec<(Blob, f32)>,
    /// off the bare foot, and off the leg low down and at the opening
    off: f32,
    leg: (f32, f32),
    top: f32,
    /// this far below the top it begins to close in to the opening
    rim: f32,
    round: f32,
    /// the cloth ends this far below the floor of the bare foot
    floor: f32,
    less: f32,
    len: f32,
    /// how round the bottom of the gap between two toes is
    web: f32,
    /// and where they come out of the boot
    melt: f32,
    /// how round the edge at the floor is
    edge: f32,
}

/// Rooms and heights that all layers of a pair share.
#[derive(Clone, Copy)]
struct FootFit {
    /// off the leg, and at the opening: the suit and the ease
    leg: (f32, f32),
    /// the same for the lining: over the leg of the suit, or inside it
    lining: (f32, f32),
    top: f32,
    rim: f32,
    /// it goes over into the leg of the suit
    sewn: bool,
}

/// The client's own leg, when all padding around it is that of the boot.
fn bare_leg<'a>(form: &Form<'a>, p: &FeetPaws, sewn: bool) -> Option<Form<'a>> {
    (sewn && p.fills_calf()).then(|| Form::new(form.body, &SuitParams { padded: false, ..SuitParams::preset(TopStyle::Spandex) }))
}

impl<'a> FootShape<'a> {
    fn new(form: &'a Form<'a>, p: &FeetPaws, fit: FootFit, coat: Coat) -> FootShape<'a> {
        let b = form.body;
        let m = &b.m;
        let len = m.foot_length;
        let inner = coat == Coat::Lining;
        // (sewn to the suit, a calf is there already: the suit has the shape of the whole leg)
        let tall = !inner && p.shapes_leg();
        let bare = if inner { bare_leg(form, p, fit.sewn) } else { None };
        let calf = (tall && !(fit.sewn && p.fills_calf())).then(|| Form::legs_only(b, &LegPads { thigh: None, calf: Some(p.calf_part()), hock: p.hock_height() * b.lm.crotch, end: None, boots: None, least: 0.0 }));
        let w = m.foot_width * 0.5;
        let own = p.room + if inner { 0.0 } else { LINING };
        let t = p.around;
        let hard = if p.hoofed() && p.hard { WALL } else { 0.0 };
        // some of the foam goes under the foot
        let floor = if inner { 0.2 } else { 1.05 + hard };
        let shell = if p.has_filling() { 0.9 } else { 0.25 };
        // a calf has its own foam
        let around = if !p.has_filling() { shell } else if tall { shell + 0.10 * t } else { shell + 0.30 * t };
        let mut s = FootShape { form, bare, b, calf, tall, sewn: fit.sewn, tube: None, hull: None, flare: 0.0, high: p.hock_height() * b.lm.crotch, toes: vec![], blobs: vec![], off: own + 0.1, leg: if inner { fit.lining } else { (fit.leg.0 + around, fit.leg.1) }, top: fit.top, rim: fit.rim, round: if fit.rim > 5.0 { 1.6 } else { 2.2 }, floor, less: 0.0, len, web: if p.hoofed() { 0.6 } else { 1.1 }, melt: if p.hoofed() { 1.0 } else { 0.9 }, edge: if p.hoofed() { 0.7 } else { 1.1 } };
        if inner {
            return s;
        }
        s.off += if p.has_filling() { 0.95 + hard } else { 0.3 };
        let l = len;
        let half = w + own + 0.75 * t;
        let full = p.has_filling();
        // one dome from the floor in front up over the instep, wider than the boot
        let wide = if full { half + if p.hoofed() { 4.2 + 0.75 * p.stuff } else { 1.7 + 0.70 * p.stuff } } else { half * 1.03 + 0.2 + 0.4 * p.stuff };
        let high = if full { l * if p.hoofed() { 0.42 } else { 0.26 } + own + 1.2 * p.stuff } else { 0.15 * l + own + 0.9 * p.stuff } + floor;
        let front = 0.74 * l + own + if full { 1.6 + 0.65 * p.stuff } else { 0.4 + 0.85 * p.stuff } + if p.hoofed() { 3.0 } else { 0.0 };
        let z = if full { 0.42 } else { 0.50 } * l;
        // how much of it is under its widest place
        let low = if p.hoofed() { 0.24 } else { 0.32 };
        let back = if full { 0.34 } else { 0.26 } * l;
        let dome = Dome { wide, up: high * (1.0 - low), down: high * low * if p.hoofed() { 3.2 } else { 1.7 }, front: front - z, back, mid: (high * low - floor, z), pole: z - (front - z), groove: 0.0, fade: if p.hoofed() { 0.7 * high } else { 0.0 }, plump: if p.hoofed() { 2.6 } else { 2.0 } };
        if !full {
            // from the heel over the instep to the ball
            for (c, r, k) in [
                (v3(0.0, 0.11 * l, -0.10 * l), v3(w * 0.90 + own + 0.50 * t, 0.17 * l + own + 0.5 * t, 0.17 * l + own + 0.45 * t), 0.0),
                (v3(0.0, 0.11 * l, 0.13 * l), v3(w * 0.94 + own + 0.60 * t, 0.150 * l + own + 0.60 * t, 0.26 * l + 0.4 * t), 3.0),
                (v3(0.0, 0.05 * l, 0.28 * l), v3(half + 0.1, 0.13 * l + own + 0.70 * t, 0.34 * l + 0.3 * t), 3.0),
            ] {
                s.blobs.push((Blob::new(c, r, 0.0), k));
            }
        } else {
            let ra = w * 0.86 + own + 0.62 * t;
            let heel = -0.245 * l - s.off - 0.10 * t;
            // (a hoof stands out from it all around; with a thin leg the instep is as high as the toes)
            let (z, r, up) = if p.hoofed() { (0.2 * l, wide - 2.8, 1.0) } else { (0.30 * l, wide - 1.0, if s.tall { 1.1 } else { 0.80 }) };
            let hull = |ra: f32, rb: f32| Hull { heel: (heel + ra, rb), front: (z, r), mid: 3.0, up: up * dome.up, down: 3.0 + 2.0 * floor };
            if s.tall {
                s.hull = Some(hull(ra, ra));
                s.flare = 0.8 + 0.4 * t;
            } else {
                // a low boot goes straight up from the heel, without a waist at the ankle
                let y = b.lm.ankle.max(s.top - 1.0);
                let (x, z) = form.leg_center(y);
                let rb = form.girth(y, true) / TAU + s.leg.0 + 0.10 * t;
                let ra = ra.max(rb);
                s.hull = Some(hull(ra, ra - 0.8));
                s.tube = Some(Tube { a: b.foot_point(v3(0.0, -floor, heel + ra)), b: v3(x, y, z), ra, rb, rim: 1.6 + 0.35 * t });
            }
        }
        let at = |q: V3| b.foot_point(q);
        let axes = |turn: f32| {
            let (sn, cs) = turn.sin_cos();
            let o = at(V3::default());
            ((at(v3(cs, 0.0, -sn)) - o).norm(), v3(0.0, 1.0, 0.0), (at(v3(sn, 0.0, cs)) - o).norm())
        };
        let digit = |name: String, x: f32, turn: f32, k: f32, line: Vec<(f32, f32, f32)>, kind| {
            let (s, u, d) = axes(turn);
            Digit { name, o: at(v3(x, 0.0, 0.0)), s, u, d, k, root: k, line, kind }
        };
        let n = if p.hoofed() { 2 } else { p.toes.clamp(3, 5) as usize };
        let most = if p.hoofed() { 0.55 * wide } else { 0.5 * PI * (wide + front - z) * 0.25 / n as f32 };
        let dome = Dome { groove: p.groove.clamp(0.0, most), ..dome };
        // the toes share its outline from side to side
        let round = |i: f32| dome.at((i / n as f32 - 0.5) * PI);
        for i in 0..n {
            let (turn, far) = round(i as f32 + 0.5);
            let to = |k: usize| if k == 0 || k == n { 0.0 } else { (round(k as f32).0 - turn).abs() };
            let side = [to(i), to(i + 1)];
            let rs = far * side.into_iter().fold(0.0, f32::max);
            let rb = high * 0.42;
            let line = vec![(far - 2.0 * rb, rb - floor, rb), (far - rb, rb - floor, rb)];
            let mut d = digit(format!("{}", i + 1), 0.0, turn, rb / rs, line, Kind::Wave(Wave { dome, turn, side, far }));
            d.o = at(v3(0.0, 0.0, dome.pole));
            s.toes.push(d);
        }
        s
    }

    fn leg_in(&self) -> &Form<'a> {
        self.bare.as_ref().unwrap_or(self.form)
    }

    fn legs(&self, p: V3) -> f32 {
        // a leg with a calf has its filling behind; in front there is only a thin wall, up to the rim
        let behind = if self.tall {
            let (x, z) = self.leg_in().leg_center(p.y);
            1.0 - smoothstep(-0.3, 0.8, (p.z - z) / (p.x - x).hypot(p.z - z).max(0.1))
        } else {
            1.0
        };
        // the opening is closer than the rest, with a thick round rim
        let rim = self.rim * lerp(if self.sewn { 1.0 } else { 0.5 }, 1.0, behind);
        let end = ((p.y - self.top + rim) / rim).clamp(0.0, 1.0);
        // (sewn on, there is no rim: one goes over into the other)
        let end = if self.sewn { smoothstep(0.0, 1.0, end) } else { end.powf(self.round) };
        // (one leg alone: thick paws may stand in each other, but they are made one by one)
        // (below the ankle it gets thinner and ends in the foot: padding of the suit would end at once)
        let y = smax(p.y, self.b.lm.ankle - 2.5, 4.0);
        let leg = self.leg_in().left_dist(v3(p.x, y, p.z), LEG) + 0.3 * (y - p.y);
        let mut d = leg - self.leg.0;
        if self.tall {
            // (from the ankle it goes on straight down, and has no waist there)
            let low = self.b.lm.ankle + 2.0;
            let q = v3(p.x, smax(p.y, low - 1.5, 10.0), p.z);
            let flare = self.flare * behind * (1.0 - smoothstep(low, self.high.max(low + 4.0), q.y));
            d = match &self.calf {
                Some(f) => smin(d, f.left_dist(q, LEG) - self.leg.0 - flare, 0.8),
                None => self.form.left_dist(q, LEG) - self.leg.0 - flare,
            };
        }
        if let Some(t) = &self.tube {
            d = smin(d, t.eval(p), 1.0);
        }
        lerp(d, leg - self.leg.1, end)
    }
    /// The foot and the leg without the toes.
    fn body(&self, p: V3) -> f32 {
        let q = self.b.foot_local(p);
        let mut d = self.b.left_parts(p, FOOT) - self.off;
        if q.y < 0.85 * self.len {
            let mut e = f32::MAX;
            for (b, k) in &self.blobs {
                e = if e == f32::MAX { b.eval(q) } else { smin(e, b.eval(q), *k) };
            }
            d = if e == f32::MAX { d } else { smin(d, e, 1.5) };
            if let Some(h) = &self.hull {
                d = smin(d, h.eval(q), 1.5);
            }
        }
        // (a boot is one soft piece, and a sock keeps the shape of the heel)
        let k = match (&self.hull, self.blobs.is_empty()) {
            // (in front of a leg with a calf there is no filling, only the wall)
            (Some(_), _) if self.tall => lerp(8.0, 4.0, smoothstep(-1.0, 5.0, q.z) * smoothstep(6.0, 16.0, q.y)),
            (Some(_), _) => 8.0,
            (_, false) => 4.0,
            _ => 1.6,
        };
        smin(d, self.legs(p), k)
    }
    /// All toes, or the hoof, without the boot.
    fn front(&self, p: V3, web: f32) -> f32 {
        let Some(Digit { kind: Kind::Wave(w), .. }) = self.toes.first() else { return f32::MAX };
        let (mut low, mut steep) = (f32::MAX, 0.0);
        for t in &self.toes {
            let Kind::Wave(w) = t.kind else { continue };
            let (a, k) = w.drop(t.local(p));
            steep = if a < low { k } else { steep };
            low = if low == f32::MAX { a } else { smin(low, a, web) };
        }
        let d = (w.dome.eval(self.b.foot_local(p)) + low) / 1f32.hypot(steep);
        // a hoof is a cap with a round rim, and the foot goes into it
        if w.dome.fade > 0.0 { smax(d, self.hoof(p), 1.2) } else { d }
    }
    fn dist(&self, p: V3) -> f32 {
        let mut d = self.body(p);
        if p.y < 0.6 * self.len {
            let t = self.front(p, self.web);
            if t < f32::MAX {
                d = smin(d, t, self.melt);
            }
            d = smax(d, -(p.y + self.floor), self.edge);
        }
        d + self.less
    }
    /// Beside the middle line of foot and leg, outwards.
    fn beside(&self, p: V3) -> f32 {
        let low = 0.36 * self.len;
        let (x, z) = self.leg_in().leg_center(p.y.max(low));
        self.b.foot_local(p).x - self.b.foot_local(v3(x, p.y, z)).x * smoothstep(low, low + 14.0, p.y)
    }
    fn bounds(&self) -> (V3, V3) {
        let l = self.len;
        let mut pts = vec![(self.b.foot_point(v3(0.0, 0.1 * l, 0.1 * l)), 0.55 * l + self.off), (self.b.foot_point(v3(0.0, 0.1 * l, 0.6 * l)), 0.24 * l + self.off + 1.5)];
        for d in &self.toes {
            let Kind::Wave(Wave { dome: o, .. }) = d.kind else { continue };
            pts.extend([-1.0, 1.0].into_iter().flat_map(|x| [(x, o.mid.1 - o.back), (x, o.mid.1 + o.front)]).map(|(x, z)| (self.b.foot_point(v3(x * o.wide, o.mid.0 + o.up, z)), 1.5)));
        }
        for i in 0..=6 {
            let y = lerp(self.b.lm.ankle, self.top + 1.8, i as f32 / 6.0);
            for f in [Some(self.leg_in()), self.calf.as_ref()].into_iter().flatten() {
                let (x, z) = f.leg_center(y);
                pts.push((v3(x, y, z), f.girth(y, true) / TAU * 1.5 + self.leg.0 + self.flare + 1.0));
            }
        }
        let (lo, hi) = boxed(&pts);
        (v3(lo.x, lo.y.max(-self.floor - 1.0), lo.z), v3(hi.x, hi.y.min(self.top + 3.0), hi.z))
    }
    /// Below the seam that goes around the sole.
    fn sole(&self, p: V3) -> f32 {
        p.y - (self.floor * -1.0 + 0.75 + self.less)
    }
    /// Below the rim of a hoof: a line that climbs to the front, in a bow on each half.
    fn hoof(&self, p: V3) -> f32 {
        let q = self.b.foot_local(p);
        const S: f32 = 1.3;
        ((q.y + self.floor) - S * (q.z - 0.14 * self.len) + 2.5 * (-(q.x / 1.8).powi(2)).exp()) / 1f32.hypot(S)
    }
    /// Where the hoof comes out of the fur (negative on the hoof).
    fn hoof_edge(&self, p: V3) -> f32 {
        self.front(p, self.web) - self.body(p) - 0.2
    }
}

const OUTER: u8 = 0;
const INNER: u8 = 1;
const SOLE: u8 = 2;
const TOE: u8 = 10;
const HOOVES: u8 = 30;
const HOOVES_IN: u8 = 40;

/// The thickest a calf in a boot may be (cm), as in a suit.
pub const CALF_MOST: f32 = 5.0;

/// How far a boot can go up from the ankle: never over the knee.
pub fn boot_most(b: &Body) -> f32 {
    b.lm.knee - 0.04 * b.lm.height - b.lm.ankle
}

fn boot_top(b: &Body, p: &FeetPaws) -> f32 {
    b.lm.ankle + p.high.min(boot_most(b))
}

pub fn feet(form: &Form, p: &FeetPaws, off: f32, cuff: Option<&Cuff>, draft: bool) -> Made {
    let h = if draft { 1.1 } else { 0.7 };
    let mut rolls = Rolls { list: vec![] };
    let mut out = Made::default();
    let fit = foot_fit(form, p, off, cuff);
    let shape = FootShape::new(form, p, fit, Coat::Fur);
    let mut left = sound(h, draft, &mut out, |h, web, out| {
        let mut s = FootShape::new(form, p, fit, Coat::Fur);
        s.web *= web;
        foot_cover(&s, p, cuff, h, &mut rolls, Coat::Fur, out)
    });
    if p.lining {
        let inner = FootShape::new(form, p, fit, Coat::Lining);
        let g = sound(h, draft, &mut Made::default(), |h, _, out| foot_cover(&inner, p, None, h, &mut rolls, Coat::Lining, out));
        left.add(Garment { fabrics: rolls.list.clone(), ..g });
    }
    if p.sole == Sole::Foam {
        let g = outsole(&left, &shape, p, &mut rolls);
        left.add(Garment { fabrics: rolls.list.clone(), ..g });
    }
    left.fabrics = rolls.list;
    left.name = "Feet paws".into();
    let right = p.right.map(|c| {
        move |name: &str| match name {
            "Toe fur" => c.toes,
            "Paw pads" | "Pad foam" => c.pads,
            "Hooves" => c.hoof,
            "Sole foam" => c.sole,
            "Claws" => c.claws,
            "Paw lining" => c.lining,
            _ => c.fur,
        }
    });
    out.cloth = Some(finish(left, right));
    out
}

/// The girth of a leg where it is slimmest between the ankle and `top`.
fn slimmest(form: &Form, top: f32) -> f32 {
    let low = form.body.lm.ankle;
    (0..=8).map(|i| form.girth(lerp(low, top.max(low), i as f32 / 8.0), true)).fold(f32::MAX, f32::min)
}

fn foot_fit(form: &Form, p: &FeetPaws, off: f32, cuff: Option<&Cuff>) -> FootFit {
    match cuff {
        Some(c) => {
            let top = c.iter().map(|q| q.y).fold(f32::MAX, f32::min) - 0.9;
            let bare = bare_leg(form, p, true);
            // it lies under the suit where they meet, and is wide enough for the heel further down
            let need = (form.body.m.heel_girth * 1.02 - slimmest(bare.as_ref().unwrap_or(form), top)) / TAU;
            let lining = (off * 0.6).max(need);
            FootFit { leg: (off.max(lining + 0.20), off), lining: (lining, off * 0.6), top, rim: if p.shapes_leg() { 12.0 } else { (0.55 * top).min(10.0) }, sewn: true }
        }
        None => {
            // heel and instep go through every place above the ankle
            let top = boot_top(form.body, p);
            let lining = (off + 0.25).max((form.body.m.heel_girth * 1.02 - slimmest(form, top)) / TAU);
            // the opening is above the front of the foot, however thick that is
            let mut fit = FootFit { leg: (lining + 0.20, lining + 0.20), lining: (lining, lining), top, rim: if p.shapes_leg() { 11.0 } else if p.has_filling() { 2.4 } else { 7.0 }, sewn: false };
            let s = FootShape::new(form, p, fit, Coat::Fur);
            for i in 0..60 {
                let q = s.b.foot_point(v3([0.0, -0.13, -0.06, 0.06, 0.13][i / 12], 0.0, 0.40 + 0.04 * (i % 12) as f32) * s.len);
                let high = (0..60).find(|k| s.dist(v3(q.x, (0.60 - 0.01 * *k as f32) * s.len, q.z)) < 0.0).unwrap_or(60);
                // (from the first step on that is the leg)
                if high > 0 {
                    fit.top = fit.top.max((0.60 - 0.01 * high as f32) * s.len + 0.8);
                }
            }
            fit
        }
    }
}

/// The cloth, or the foam, of the left foot.
fn foot_cover(s: &FootShape, p: &FeetPaws, cuff: Option<&Cuff>, h: f32, rolls: &mut Rolls, coat: Coat, out: &mut Made) -> Garment {
    let skin = |q: V3| s.dist(q);
    let fur = coat == Coat::Fur;
    let (lo, hi) = s.bounds();
    let mut sh = Shell::around(&|q| smax(s.dist(q), q.y - s.top - 1.4, 0.4), lo, hi, h);
    sh.cut(|_| true, |q| s.top - q.y, &skin, |f| f.on = GONE);
    sh.drop(|f| f.on == GONE);
    let hoof = p.hoofed() && coat != Coat::Lining;
    let hard = hoof && p.hard;
    let n = s.toes.len();
    if hard {
        // the fur is glued to the edge of the shell
        sh.cut(|_| true, |q| s.hoof_edge(q), &skin, |f| f.on = GONE);
        sh.drop(|f| f.on == GONE);
    }
    sh.cut(|_| true, |q| s.sole(q), &skin, |f| f.on = SOLE);
    let part = |q: V3, k: usize| s.toes[k].eval(q) - nearest(&s.toes, q, k, f32::MAX);
    if hoof && !hard {
        sh.cut(|f| f.on == OUTER, |q| s.hoof_edge(q), &skin, |f| f.on = HOOVES);
        // the line between the two toes lies in the middle plane of the foot, so it is straight
        sh.cut(|f| f.on == HOOVES, |q| -s.b.foot_local(q).x, &skin, |f| f.on = HOOVES + 1);
        for k in 0..n {
            sh.cut(|f| f.on == HOOVES + k as u8, |q| s.toes[k].local(q).x, &skin, |f| f.on = HOOVES_IN + k as u8);
        }
    } else if !hoof {
        // the seam runs where the dome comes out of the boot, and then along the lines between the toes
        let from = if p.style == FootStyle::Sock { 0.42 } else if s.tall { 0.38 } else { 0.20 } * s.len;
        sh.cut(|f| f.on == OUTER, |q| smax(s.front(q, s.web) - s.body(q) - 0.2, from - s.b.foot_local(q).z, 1.2), &skin, |f| f.on = TOE);
        for k in 1..n {
            sh.cut(|f| f.on == TOE, |q| part(q, k), &skin, |f| f.on = TOE + k as u8);
        }
    }
    sh.cut(|f| f.on == OUTER, |q| s.beside(q), &skin, |f| f.on = INNER);
    sh.tidy();
    sh.ease(&skin, 10);
    if hoof && !hard {
        // (the foot's middle line goes through its own frame's origin)
        let (o, side) = (s.b.foot_point(V3::default()), (s.b.foot_point(v3(1.0, 0.0, 0.0)) - s.b.foot_point(V3::default())).norm());
        sh.level([HOOVES, HOOVES + 1], (o, side), &skin);
    }
    let toes = s.b.foot_frame().1;
    // the pile runs down the leg and out over the toes
    let down = |q: V3| if q.y > 0.35 * s.len { v3(0.0, -1.0, 0.0) } else { (toes + v3(0.0, -0.5, 0.0)).norm() };
    let mut extra: Vec<(Garment, usize)> = Vec::new();
    let mut tops: Vec<(u8, String)> = Vec::new();
    if fur && p.sole == Sole::Fur && p.has_pads() {
        let cloth = rolls.get("Paw pads", p.pad_color, 0.0, 0.0);
        let uncut = sh.clone();
        for (k, (name, shape)) in sole_pads(s).iter().enumerate() {
            let t = PAD + k as u8;
            sh.cut(|f| f.on == SOLE && f.top == 0, shape, &skin, |f| f.top = t);
            tops.push((t, name.clone()));
            extra.extend(pad_pieces(&uncut, &[SOLE], &skin, shape, name, 0.12 + p.pad_stuff, &|_| toes).map(|g| (g, cloth)));
        }
    }
    if fur && p.has_claws() {
        let cloth = rolls.get("Claws", p.claw_color, 0.0, 0.0);
        for (k, d) in s.toes.iter().enumerate() {
            let c = Claw::new(d, &skin, p.claw_len, p.claw_tip, 0.60, p.claws == Claws::Print);
            let name = format!("Toe {} claw", d.name);
            let t = CLAW + k as u8;
            sh.cut(|f| f.top == 0, |q| c.field(d.local(q)), &skin, |f| f.top = t);
            tops.push((t, name.clone()));
            if p.claws == Claws::Sewn {
                extra.push((c.piece(d, &skin, &name, v3(-1.0, 0.0, 0.0)), cloth));
            } else {
                both(out, c.solid(d, &name), [p.claw_color, p.right.map_or(p.claw_color, |c| c.claws)]);
            }
        }
    }
    if fur && hard {
        let skin = |q: V3| s.dist(q) + lip(s.hoof_edge(q));
        let mut one = Shell::around(&|q| smax(skin(q), q.y - 0.75 * s.len, 0.4), lo, v3(hi.x, hi.y.min(0.80 * s.len), hi.z), h * 0.8);
        one.cut(|_| true, |q| s.hoof_edge(q) - LIP, &skin, |f| f.on = 1);
        one.drop(|f| f.on == 0);
        both(out, Solid::closed("Foot hoof", largest(one.thicken(&skin, WALL))), [p.hoof_color, p.right.map_or(p.hoof_color, |c| c.hoof)]);
    }
    if let (Some(c), true) = (cuff, fur) {
        let high = |l: &Vec<u32>| l.iter().map(|&i| sh.p[i as usize].y).fold(f32::MIN, f32::max);
        if let Some(rim) = sh.rims().into_iter().max_by(|a, b| high(a).total_cmp(&high(b))) {
            sh.reach(&rim, c);
        }
    }
    let lining = if coat == Coat::Lining { rolls.get("Paw lining", p.lining_color, 0.0, 0.0) } else { 0 };
    let [boot, toe, hooves, sole] = match coat {
        Coat::Lining => [lining; 4],
        Coat::Fur => [
            rolls.get("Boot fur", p.color, p.pile, 0.0),
            rolls.get("Toe fur", p.toe_color, p.pile, 0.0),
            rolls.get("Hooves", p.hoof_color, 0.0, 0.0),
            match (p.sole, p.hoofed()) {
                (Sole::Foam, _) => rolls.get("Paw lining", p.lining_color, 0.0, 0.0),
                (_, true) => rolls.get("Hooves", p.hoof_color, 0.0, 0.0),
                _ => rolls.get("Toe fur", p.toe_color, p.pile, 0.0),
            },
        ],
    };
    let pre = match coat {
        Coat::Lining => "Foot lining",
        Coat::Fur => "Boot",
    };
    let toe_name = |on: u8| format!("Toe {}", on % 10 + 1);
    let hoof_name = |on: u8| format!("Foot hoof {}", ["inner", "outer"][(on % 10) as usize % 2]);
    let piece = |on: u8| match on {
        OUTER => (format!("{pre} outer"), boot),
        INNER => (format!("{pre} inner"), boot),
        SOLE => (if fur { "Foot sole".into() } else { format!("{pre} sole") }, sole),
        TOE..HOOVES => (toe_name(on), toe),
        // the cleft is between the two toes
        _ => (format!("{} {}", hoof_name(on), if (on >= HOOVES_IN) == (on % 10 == 0) { "side" } else { "cleft" }), hooves),
    };
    let seam = |a: u8, b: u8| match (a, b) {
        (OUTER, INNER) => format!("{pre} middle"),
        (OUTER | INNER, SOLE) => format!("{pre} sole edge"),
        (OUTER | INNER, TOE..HOOVES) => format!("{} seam", toe_name(b)),
        (OUTER | INNER, _) => format!("{pre} hoof edge"),
        (SOLE, TOE..HOOVES) => format!("{} sole edge", toe_name(b)),
        (SOLE, _) => format!("{} sole edge", hoof_name(b)),
        (TOE.., _) if a % 10 == b % 10 => format!("{} middle", if a >= HOOVES { hoof_name(a) } else { toe_name(a) }),
        (HOOVES.., _) => "Foot hoof cleft".into(),
        _ => format!("{pre} between toes {} and {}", (a % 10).min(b % 10) + 1, (a % 10).max(b % 10) + 1),
    };
    let open = |q: V3| if q.y > s.top - 1.2 { format!("{pre} opening") } else { format!("{pre} hoof edge") };
    let named = |t: u8| tops.iter().find(|q| q.0 == t).map_or(String::new(), |q| q.1.clone());
    let mut g = sh.garment(&Names { piece: &piece, seam: &seam, open: &open, top: &named, flow: &down });
    g.fabrics = rolls.list.clone();
    for (mut e, cloth) in extra {
        e.panels.iter_mut().for_each(|p| p.fabric = cloth);
        e.fabrics = rolls.list.clone();
        g.add(e);
    }
    g
}

/// One oval under every toe and the big one under the ball.
fn sole_pads<'a>(s: &'a FootShape<'a>) -> Vec<(String, Shape<'a>)> {
    let l = s.len;
    let b = s.b;
    let mut out: Vec<(String, Shape)> = Vec::new();
    let (mut back, mut r) = (f32::MAX, 0.20 * l);
    let n = s.toes.len();
    for (i, d) in s.toes.iter().enumerate() {
        let Kind::Wave(w) = d.kind else { continue };
        // where the dome stands on the floor, and the pads in an arc within that
        let o = w.dome;
        let low = |x: f32, z: f32| o.eval(v3(x, 0.4 - s.floor, z)) + o.groove * 0.4 < 0.0;
        let reach = |f: &dyn Fn(f32) -> bool, most: f32| (0..100).map(|i| most * (1.0 - 0.01 * i as f32)).find(|&r| f(r)).unwrap_or(most * 0.5);
        let (wide, front) = (reach(&|x| low(x, o.mid.1), o.wide), reach(&|z| low(0.0, o.mid.1 + z), o.front));
        let round = ((i as f32 + 0.5) / n as f32 - 0.5) * PI;
        let big = if s.hull.is_some() { 0.42 } else { 0.45 };
        let half = (0.70 * PI * (wide + front) * 0.5 / n as f32 * big).min(0.27 * wide) * (1.0 - 0.10 * round.sin().abs());
        let long = half * 1.42;
        let c = (round.sin() * (wide - half * 1.45), o.mid.1 + round.cos() * (front - long * 1.28));
        let (sn, cs) = (round * 0.55).sin_cos();
        back = back.min(if i * 2 + 1 == n || i * 2 + 2 == n { c.1 - long } else { f32::MAX });
        r = r.min(1.2 * big * wide);
        out.push((format!("Toe {} pad", d.name), Box::new(move |p| {
            let q = b.foot_local(p);
            let (x, z) = (q.x - c.0, q.z - c.1);
            (((x * cs - z * sn) / half).hypot((x * sn + z * cs) / long) - 1.0) * half
        })));
    }
    out.push(("Ball pad".into(), bean(move |p| { let q = b.foot_local(p); (q.x, q.z) }, (0.0, back - 0.03 * l - 0.86 * r), r)));
    out
}

/// A foam sole: the outline of the paw's bottom, cut from a thick sheet, with pads from foam on it.
fn outsole(g: &Garment, s: &FootShape, p: &FeetPaws, rolls: &mut Rolls) -> Garment {
    let mut out = Garment { name: String::new(), panels: vec![], seams: vec![], edges: vec![], fabrics: vec![], marks: vec![] };
    let Some(sole) = g.panels.iter().find(|q| q.name == "Foot sole") else { return out };
    let slab = rolls.get("Sole foam", p.sole_color, 0.0, p.thick);
    let y = -s.floor - p.thick;
    let toes = s.b.foot_frame().1;
    let flat = |q: &V3| v3(q.x, y, q.z);
    let mut sh = Shell::default();
    sh.p = sole.p.iter().map(flat).collect();
    sh.f = sole.faces.iter().map(|&c| Face { c, on: 0, top: 0 }).collect();
    sh.tie();
    let level = |q: V3| y - q.y;
    let mut tops = Vec::new();
    let mut extra = Vec::new();
    if p.has_pads() {
        let thin = rolls.get("Pad foam", p.pad_color, 0.0, PLATE);
        let uncut = sh.clone();
        for (k, (name, shape)) in sole_pads(s).iter().enumerate() {
            let t = PAD + k as u8;
            sh.cut(|f| f.top == 0, shape, &level, |f| f.top = t);
            tops.push(name.clone());
            if let Some(mut e) = pad_pieces(&uncut, &[0], &level, shape, name, 0.0, &|_| toes) {
                e.panels.iter_mut().for_each(|q| {
                    q.fabric = thin;
                    q.p.iter_mut().for_each(|v| v.y = y - PLATE);
                });
                extra.push(e);
            }
        }
    }
    let mut a = sh.garment(&Names { piece: &|_| ("Outsole".into(), slab), seam: &|_, _| String::new(), open: &|_| "Outsole edge".into(), top: &|t| tops[(t - PAD) as usize].clone(), flow: &|_| toes });
    a.fabrics = rolls.list.clone();
    out.fabrics = rolls.list.clone();
    out.add(a);
    for e in extra {
        out.add(Garment { fabrics: rolls.list.clone(), ..e });
    }
    out
}

/// Thickness of the pads on a foam sole (cm).
const PLATE: f32 = 0.5;

/// Pieces cut from sheets are thick: their upper side and their edges, for the picture.
pub fn slabs(g: &Garment) -> Mesh {
    let mut m = Mesh::default();
    for p in g.panels.iter().filter(|p| g.fabrics[p.fabric].sheet > 0.0) {
        let f = &g.fabrics[p.fabric];
        let up = v3(0.0, f.sheet, 0.0);
        let mut put = |v: [V3; 4]| {
            let n = (v[2] - v[0]).cross(v[3] - v[1]).norm();
            let o = m.pos.len() as u32;
            m.pos.extend(v);
            m.nrm.extend([n; 4]);
            m.col.extend([f.color; 4]);
            m.tris.extend([[o, o + 1, o + 2], [o, o + 2, o + 3]]);
        };
        let mut n: std::collections::HashMap<(u32, u32), u32> = Default::default();
        let steps = |q: &[u32; 4]| (0..4).map(|k| (q[k], q[(k + 1) % 4])).filter(|e| e.0 != e.1).collect::<Vec<_>>();
        p.faces.iter().for_each(|q| steps(q).into_iter().for_each(|(a, b)| *n.entry((a.min(b), a.max(b))).or_default() += 1));
        for q in &p.faces {
            let v = q.map(|i| p.p[i as usize] + up);
            put([v[3], v[2], v[1], v[0]]);
            for (a, b) in steps(q) {
                if n[&(a.min(b), a.max(b))] == 1 {
                    let (a, b) = (p.p[a as usize], p.p[b as usize]);
                    put([b, a, a + up, b + up]);
                }
            }
        }
    }
    m
}

/// The lowest point of what is worn: the floor to stand on.
pub fn ground(gs: &[Garment], hard: &[Solid]) -> f32 {
    let all = gs.iter().flat_map(|g| &g.panels).filter(|p| is_paw(&p.name)).flat_map(|p| &p.p).chain(hard.iter().flat_map(|s| &s.mesh.pos));
    all.map(|p| p.y).fold(0.0, f32::min)
}

// ---------------------------------------------------------------- what is inside the feet

/// How far the foam ends below the fur (cm).
const GAP: f32 = 0.3;

/// Foam for one foot, as closed parts to print: the toes, and the shoe around the foot.
pub fn fill_solids(form: &Form, f: &Shod, draft: bool) -> Vec<Solid> {
    let (p, off, cuff) = (&f.p, f.off, f.cuff.as_ref());
    if !p.has_foam() {
        return vec![];
    }
    let h = if draft { 1.1 } else { 0.5 };
    let fit = foot_fit(form, p, off, cuff);
    let mut s = FootShape::new(form, p, fit, Coat::Fur);
    s.web = 1.6;
    let inner = FootShape::new(form, p, fit, Coat::Lining);
    let less = GAP + if p.hoofed() && p.hard { WALL } else { 0.0 };
    let top = foam_top(&s, &inner, less);
    // the lining has its room, and the bottom stays closed
    let shape = |q: V3| smax(smax(s.dist(q) + less, -(smax(inner.dist(q), -(q.y + 0.1), 0.2) - 0.12), 0.15), q.y - top, 0.15);
    // the hoof is a part of its own up to its rim
    let cut = |q: V3| if p.hoofed() { -s.hoof(q) } else { s.b.foot_local(q).z - 0.47 * s.len };
    let (lo, hi) = s.bounds();
    let hi = v3(hi.x, hi.y.min(top + 1.0), hi.z);
    let mut out = Vec::new();
    let mut add = |s: Solid| {
        if s.litres > 0.01 {
            out.push(s.side(&format!("{} L", s.name), false));
            out.push(s.side(&format!("{} R", s.name), true));
        }
    };
    if !p.has_filling() {
        // a sock has only a calf in it
        if let Some(low) = calf_low(&s, &inner, less, top) {
            add(hard_shell(&|q: V3| smax(shape(q), low - q.y, 0.1), v3(lo.x, low - 1.0, lo.z), hi, h, "Foot calf", draft));
        }
        return out;
    }
    let (front, back) = (|q: V3| smax(shape(q), 0.1 - cut(q), 0.1), |q: V3| smax(shape(q), cut(q) + 0.1, 0.1));
    for s in [hard_shell(&front, lo, hi, h, if p.hoofed() { "Foot hoof" } else { "Foot toes" }, draft), hard_shell(&back, lo, hi, h, "Foot shoe", draft)] {
        add(s);
    }
    out
}

/// Foam thinner than this is left out (cm).
const THIN: f32 = 0.55;

/// How thick the foam between the fur and the lining of a leg is at a height, where it is
/// thinnest: `less` is what the fur and the gap need.
fn foam_room(s: &FootShape, inner: &FootShape, less: f32, y: f32) -> f32 {
    let (x, z) = inner.leg_in().leg_center(y);
    (0..32)
        .map(|k| (TAU * k as f32 / 32.0).sin_cos())
        .map(|(a, b)| {
            // out from the middle of the leg to the lining
            let at = |r: f32| v3(x + a * r, y, z + b * r);
            let mut r = 1.0;
            for _ in 0..40 {
                let d = 0.12 - inner.dist(at(r));
                if d.abs() < 0.02 {
                    break;
                }
                r += d;
            }
            -(s.dist(at(r)) - s.less) - less
        })
        .fold(f32::MAX, f32::min)
}

/// The foam goes up as far as there is room for it.
fn foam_top(s: &FootShape, inner: &FootShape, less: f32) -> f32 {
    let low = (s.b.lm.ankle + 1.5).min(s.top - 1.0);
    let steps = ((s.top - 1.0 - low) / 0.5).max(0.0) as usize;
    (0..steps).map(|i| s.top - 1.0 - 0.5 * i as f32).find(|&y| foam_room(s, inner, less, y) > THIN).unwrap_or(low)
}

/// A calf on its own begins where the foam below `top` gets thin, or is not there at all.
fn calf_low(s: &FootShape, inner: &FootShape, less: f32, top: f32) -> Option<f32> {
    let steps = ((top - s.b.lm.ankle) / 0.5).max(0.0) as usize;
    let low = (0..steps).map(|i| top - 0.5 * i as f32).take_while(|&y| foam_room(s, inner, less, y) > THIN).last()?;
    (top - low > 5.0).then_some(low)
}

/// A shoe around the foot from two sides and a sole. The toes are one hollow dome with a strip for
/// each, and so is a hoof, with two for each half: it is glued on the shoe in front. `calf`: only
/// the leg from there up.
fn foot_foam(s: &FootShape, hoof: bool, calf: Option<f32>, h: f32) -> Garment {
    let flat = |q: V3, d: f32| smax(d, -(q.y + s.floor), 1.1) + s.less;
    let shoe = |q: V3| flat(q, s.body(q));
    let (lo, hi) = s.bounds();
    let mut sh = Shell::around(&|q| smax(shoe(q), q.y - s.top - 1.4, 0.4), lo, hi, h);
    sh.cut(|_| true, |q| s.top - q.y, &shoe, |f| f.on = GONE);
    if let Some(low) = calf {
        sh.cut(|_| true, |q| q.y - low, &shoe, |f| f.on = GONE);
    }
    sh.drop(|f| f.on == GONE);
    if calf.is_none() {
        sh.cut(|_| true, |q| s.sole(q), &shoe, |f| f.on = SOLE);
    }
    sh.cut(|f| f.on == OUTER, |q| s.beside(q), &shoe, |f| f.on = INNER);
    sh.tidy();
    let toes = if calf.is_some() { &[] } else { &s.toes[..] };
    let cap = |q: V3| flat(q, s.front(q, s.web));
    if !toes.is_empty() {
        sh.cut(|_| true, cap, &shoe, |f| f.top = 1);
    }
    let piece = |on: u8| (format!("Foot foam {}", ["outer", "inner", "sole"][on as usize % 3]), 0);
    let seam = |_: u8, b: u8| format!("Foot foam {}", if b == SOLE { "sole edge" } else { "middle" });
    let flow = |_: V3| v3(0.0, -1.0, 0.0);
    let all = if hoof { "Foot foam hoof" } else { "Foot foam toes" };
    let mut g = sh.garment(&Names { piece: &piece, seam: &seam, open: &|_| String::new(), top: &|_| all.into(), flow: &flow });
    let sheet = || vec![Fabric { name: "Foam sheet".into(), color: crate::project::FOAM, pile: 0.0, sheet: 0.0 }];
    g.fabrics = sheet();
    if !toes.is_empty() {
        let mut t = Shell::around(&cap, lo, hi, h);
        // from where it comes out of the shoe
        t.cut(|_| true, |q| smin(s.body(q) + s.less, s.b.foot_local(q).z - 0.12 * s.len, 0.4), &cap, |f| f.on = GONE);
        t.drop(|f| f.on == GONE);
        t.keep_largest();
        t.cut(|_| true, |q| s.sole(q), &cap, |f| f.on = SOLE);
        let last = toes.len() as u8 - 1;
        for k in 0..last {
            t.cut(|f| f.on == OUTER, |q| if hoof { s.b.foot_local(q).x } else { toes[k as usize].eval(q) - nearest(toes, q, k as usize, f32::MAX) }, &cap, |f| f.on = TOE + k);
        }
        t.f.iter_mut().filter(|f| f.on == OUTER).for_each(|f| f.on = TOE + last);
        if hoof {
            // each half has a side and a part of the cleft
            for k in 0..=last {
                t.cut(|f| f.on == TOE + k, |q| toes[k as usize].local(q).x, &cap, |f| f.on = HOOVES + k);
            }
        }
        t.tidy();
        let name = |on: u8| if hoof { format!("Foot foam hoof {}", ["inner", "outer"][(on % 10) as usize % 2]) } else { format!("Foot foam toe {}", on - TOE + 1) };
        let piece = |on: u8| match on {
            SOLE => (format!("{all} sole"), 0),
            _ if hoof => (format!("{} {}", name(on), if (on >= HOOVES) == (on % 10 == 0) { "side" } else { "cleft" }), 0),
            _ => (name(on), 0),
        };
        let seam = |a: u8, b: u8| match (a.min(b), a.max(b)) {
            (SOLE, b) => format!("{} sole edge", name(b)),
            (a, b) if a % 10 == b % 10 => format!("{} middle", name(a)),
            _ if hoof => "Foot foam hoof cleft".into(),
            (a, b) => format!("Foot foam between toes {} and {}", a - TOE + 1, b - TOE + 1),
        };
        let t = t.garment(&Names { piece: &piece, seam: &seam, open: &|_| String::new(), top: &|_| String::new(), flow: &flow });
        g.add(Garment { fabrics: sheet(), ..t });
    }
    g.edges.clear();
    g
}

/// The same foam as pieces of a sheet.
pub fn fill_pieces(form: &Form, f: &Shod, sheet: f32) -> Option<Garment> {
    let (p, off, cuff) = (&f.p, f.off, f.cuff.as_ref());
    if !p.has_foam() {
        return None;
    }
    let fit = foot_fit(form, p, off, cuff);
    let mut s = FootShape::new(form, p, fit, Coat::Fur);
    // pieces are measured in the middle of the sheet, but toes keep some size
    let least = s.toes.iter().map(|t| t.half_width().min(t.tip().1)).fold(f32::MAX, f32::min);
    s.less = GAP + (sheet * 0.5).min(least * 0.22) + if p.hoofed() && p.hard { WALL } else { 0.0 };
    let inner = FootShape::new(form, p, fit, Coat::Lining);
    let top = foam_top(&s, &inner, GAP);
    let calf = if p.has_filling() { None } else { Some(calf_low(&s, &inner, GAP, top)?) };
    s.top = top;
    Some(foot_foam(&s, p.hoofed(), calf, 0.8))
}

/// How much a cuff has to stretch to let the hand through.
pub fn stretch(tucked: f32, opening: f32) -> f32 {
    (tucked / opening.max(1.0) - 1.0).max(0.0)
}

/// Girth of the opening for the hand.
pub fn hand_opening(b: &Built) -> Option<f32> {
    b.garments.iter().find_map(|g| {
        opening(g, "Paw opening L").or_else(|| {
            // sewn in, it is where the sleeve ends
            let s: Vec<&Seam> = g.seams.iter().filter(|s| s.name == "Hand paw seam L").collect();
            (!s.is_empty()).then(|| s.iter().map(|s| s.a.idx.windows(2).map(|w| (g.panels[s.a.panel].p[w[1]] - g.panels[s.a.panel].p[w[0]]).len()).sum::<f32>()).sum())
        })
    })
}

/// Length around an open edge.
pub fn opening(g: &Garment, name: &str) -> Option<f32> {
    let e = g.edges.iter().find(|e| e.name == name)?;
    Some(e.parts.iter().map(|p| p.idx.windows(2).map(|w| (g.panels[p.panel].p[w[1]] - g.panels[p.panel].p[w[0]]).len()).sum::<f32>()).sum())
}

// ---------------------------------------------------------------- on the client, over or in the suit

/// Feet paws as they are worn: over how much cloth, and sewn to which edge.
pub struct Shod {
    pub p: FeetPaws,
    pub off: f32,
    pub cuff: Option<Cuff>,
}

#[derive(Default)]
pub struct Dressed {
    pub hard: Vec<Solid>,
    pub colors: Vec<[f32; 3]>,
    pub feet: Option<Shod>,
    /// how the fingers of the left hand turn: those of the paw, and the client's own
    pub hinges: Option<[Hinges; 2]>,
}

/// Put the paws on: as garments of their own, or as part of the suit.
pub fn dress(form: &Form, st: &State, garments: &mut Vec<Garment>, draft: bool) -> Dressed {
    let suit = st.top.style.is_suit();
    let cloth = st.suit.ease_limbs / TAU + 0.25;
    let arm = if suit && st.suit.covers.arms() { cloth } else if st.top.style == TopStyle::LongSleeve { 0.9 } else { 0.15 };
    let leg = if suit && st.suit.covers.legs() && (st.suit.calves || st.feet_sewn()) { cloth } else { 0.15 };
    let (hands_on, feet_on) = (st.paws.hands.on, st.paws.feet.on);
    let sleeve = if hands_on && st.hands_sewn() { rim_line(&garments[0], "Cuff L") } else { None };
    let ankle = if st.feet_sewn() { rim_line(&garments[0], "Ankle L") } else { None };
    let (h, f) = std::thread::scope(|s| {
        let h = s.spawn(|| hands_on.then(|| hands(form, &st.paws.hands, arm, sleeve.as_ref(), draft)));
        let f = feet_on.then(|| feet(form, &st.paws.feet, leg, ankle.as_ref(), draft));
        (h.join().expect("hand paws"), f)
    });
    let mut out = Dressed::default();
    for (made, sewn, to, from, seam) in [(h, sleeve.is_some(), "Cuff", "Paw opening", "Hand paw seam"), (f, ankle.is_some(), "Ankle", "Boot opening", "Foot paw seam")] {
        let Some(made) = made else { continue };
        out.hard.extend(made.hard);
        out.colors.extend(made.colors);
        out.hinges = out.hinges.or(made.hinges);
        let Some(cloth) = made.cloth else { continue };
        if !sewn {
            garments.push(cloth);
            continue;
        }
        let g = &mut garments[0];
        g.add(cloth);
        for sd in ["L", "R"] {
            join(g, &format!("{to} {sd}"), &format!("{from} {sd}"), &format!("{seam} {sd}"));
        }
    }
    out.feet = feet_on.then(|| Shod { p: st.paws.feet.clone(), off: leg, cuff: ankle });
    out
}

type Spot = [i32; 3];

fn spot(p: V3) -> Spot {
    [p.x, p.y, p.z].map(|x| (x * 1000.0).round() as i32)
}

/// An open edge as one closed line.
fn rim_line(g: &Garment, name: &str) -> Option<Cuff> {
    let e = g.edges.iter().find(|e| e.name == name)?;
    let mut lines: Vec<Vec<V3>> = e.parts.iter().map(|p| p.idx.iter().map(|&i| g.panels[p.panel].p[i]).collect()).collect();
    let mut out = lines.pop()?;
    while let Some(k) = lines.iter().position(|l| [l[0], l[l.len() - 1]].iter().any(|p| spot(*p) == spot(out[out.len() - 1]))) {
        let mut l = lines.remove(k);
        if spot(l[0]) != spot(out[out.len() - 1]) {
            l.reverse();
        }
        out.extend(&l[1..]);
    }
    if out.len() < 4 || spot(out[0]) != spot(out[out.len() - 1]) {
        return None;
    }
    out.pop();
    Some(out)
}

/// Sew two open edges together whose points lie on each other.
fn join(g: &mut Garment, to: &str, from: &str, name: &str) {
    let find = |n: &str| g.edges.iter().position(|e| e.name == n);
    let (Some(a), Some(b)) = (find(to), find(from)) else { return };
    let (a, b) = (g.edges[a].clone(), g.edges[b].clone());
    let at = |e: &EdgeRef, k: usize| spot(g.panels[e.panel].p[e.idx[k]]);
    let mut steps: std::collections::HashMap<(Spot, Spot), (usize, usize, bool)> = Default::default();
    for (j, p) in a.parts.iter().enumerate() {
        for k in 1..p.idx.len() {
            let (u, v) = (at(p, k - 1), at(p, k));
            steps.insert((u, v), (j, k - 1, true));
            steps.insert((v, u), (j, k, false));
        }
    }
    let mut seams: Vec<Seam> = Vec::new();
    for q in &b.parts {
        // part of the suit's edge, the place on it that comes next, and its direction
        let mut last: Option<(usize, usize, bool)> = None;
        for k in 1..q.idx.len() {
            let Some(&(j, i, up)) = steps.get(&(at(q, k - 1), at(q, k))) else {
                last = None;
                continue;
            };
            let p = &a.parts[j];
            let next = if up { i + 1 } else { i - 1 };
            if last != Some((j, i, up)) {
                seams.push(Seam { name: name.into(), a: EdgeRef { panel: p.panel, idx: vec![p.idx[i]] }, b: EdgeRef { panel: q.panel, idx: vec![q.idx[k - 1]] } });
            }
            let s = seams.last_mut().unwrap();
            s.a.idx.push(p.idx[next]);
            s.b.idx.push(q.idx[k]);
            last = Some((j, next, up));
        }
    }
    g.seams.extend(seams);
    g.edges.retain(|e| e.name != to && e.name != from);
}
