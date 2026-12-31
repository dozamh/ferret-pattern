//! Suits: a skin-tight spandex bodysuit and a padded fursuit, with digitigrade legs. Whole, or
//! partial: only the sleeves, only the legs, or both.
//!
//! The padded shape ("form") is the avatar plus soft pads and, for digitigrade legs, a second
//! S-shaped leg around the client's own one. The suit is a net of points laid over that form
//! and tightened like cloth: it follows the bulges and bridges the hollows.

use crate::body::*;
use crate::field::*;
use crate::garment::*;
use crate::geom::*;
use crate::legs::{LegFoam, LegPads, Part};
use crate::measure::BodyBase;
use crate::tail::{self, TailParams, TailStyle};
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Closure {
    Back,
    Front,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LegSeams {
    /// outseam and inseam, front and back pieces
    Sides,
    /// seams wander to the front and back below the hip, so the leg's profile is cut flat
    FrontBack,
}

/// How much of the body the suit covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cover {
    Full,
    Sleeves,
    Legs,
    SleevesLegs,
}

impl Cover {
    pub const ALL: [Cover; 4] = [Cover::Full, Cover::Sleeves, Cover::Legs, Cover::SleevesLegs];
    pub fn body(self) -> bool {
        self == Cover::Full
    }
    pub fn arms(self) -> bool {
        self != Cover::Legs
    }
    pub fn legs(self) -> bool {
        self != Cover::Sleeves
    }
    pub fn label(self) -> &'static str {
        match self {
            Cover::Full => "Full suit",
            Cover::Sleeves => "Sleeves",
            Cover::Legs => "Legs",
            Cover::SleevesLegs => "Sleeves and legs",
        }
    }
}

/// The shape of the chest padding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Chest {
    /// two broad, flat chest muscles
    Masculine,
    /// two round breasts
    Feminine,
    /// one soft cushion across the chest
    Rounded,
}

impl Chest {
    pub const ALL: [Chest; 3] = [Chest::Masculine, Chest::Feminine, Chest::Rounded];
    pub fn label(self) -> &'static str {
        match self {
            Chest::Masculine => "Masculine",
            Chest::Feminine => "Feminine",
            Chest::Rounded => "Rounded",
        }
    }
    pub fn usual(base: BodyBase) -> Chest {
        if base == BodyBase::Male { Chest::Masculine } else { Chest::Feminine }
    }
}

/// Where a pad is listed in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadGroup {
    Chest,
    Arms,
    Hips,
    Legs,
}

/// Padding thickness in cm at the fullest point of each area.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pads {
    pub shoulders: f32,
    pub chest: f32,
    pub back: f32,
    pub arms: f32,
    pub forearms: f32,
    pub belly: f32,
    pub hips: f32,
    pub seat: f32,
    pub thighs: f32,
    pub calves: f32,
}

impl Default for Pads {
    /// How thick a pad is when it is switched on for the first time.
    fn default() -> Self {
        Pads { shoulders: 2.0, chest: 4.0, back: 2.0, arms: 2.0, forearms: 1.5, belly: 5.0, hips: 4.0, seat: 4.0, thighs: 3.5, calves: 2.0 }
    }
}

/// Which pads are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PadsOn {
    pub shoulders: bool,
    pub chest: bool,
    pub back: bool,
    pub arms: bool,
    pub forearms: bool,
    pub belly: bool,
    pub hips: bool,
    pub seat: bool,
    pub thighs: bool,
    pub calves: bool,
}

pub struct PadField {
    pub name: &'static str,
    /// its name in project files
    pub key: &'static str,
    pub get: fn(&mut Pads) -> &mut f32,
    pub on: fn(&mut PadsOn) -> &mut bool,
    /// thickest (cm)
    pub most: f32,
    pub group: PadGroup,
}

impl Pads {
    pub const NONE: Pads = Pads { shoulders: 0.0, chest: 0.0, back: 0.0, arms: 0.0, forearms: 0.0, belly: 0.0, hips: 0.0, seat: 0.0, thighs: 0.0, calves: 0.0 };
    pub const FIELDS: [PadField; 10] = [
        PadField { name: "Chest", key: "chest", get: |p| &mut p.chest, on: |p| &mut p.chest, most: 9.0, group: PadGroup::Chest },
        PadField { name: "Shoulders", key: "shoulders", get: |p| &mut p.shoulders, on: |p| &mut p.shoulders, most: 4.5, group: PadGroup::Chest },
        PadField { name: "Upper back", key: "back", get: |p| &mut p.back, on: |p| &mut p.back, most: 6.0, group: PadGroup::Chest },
        PadField { name: "Upper arms", key: "arms", get: |p| &mut p.arms, on: |p| &mut p.arms, most: 4.5, group: PadGroup::Arms },
        PadField { name: "Forearms", key: "forearms", get: |p| &mut p.forearms, on: |p| &mut p.forearms, most: 3.5, group: PadGroup::Arms },
        PadField { name: "Belly", key: "belly", get: |p| &mut p.belly, on: |p| &mut p.belly, most: 13.0, group: PadGroup::Hips },
        PadField { name: "Hips", key: "hips", get: |p| &mut p.hips, on: |p| &mut p.hips, most: 8.0, group: PadGroup::Hips },
        PadField { name: "Seat", key: "seat", get: |p| &mut p.seat, on: |p| &mut p.seat, most: 8.0, group: PadGroup::Hips },
        PadField { name: "Thighs", key: "thighs", get: |p| &mut p.thighs, on: |p| &mut p.thighs, most: 8.0, group: PadGroup::Legs },
        PadField { name: "Calves", key: "calves", get: |p| &mut p.calves, on: |p| &mut p.calves, most: 5.0, group: PadGroup::Legs },
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Make {
    /// closed parts for a 3D printer
    Print,
    /// flat pieces to cut from sheet foam
    Foam,
}

/// How the filling is made.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filling {
    pub make: Make,
    /// Printed parts: never thinner than this (cm).
    pub wall: f32,
    /// Room between the body and the filling (cm).
    pub gap: f32,
    /// Sleeves for thighs, calves and arms have a slit on the inside, to put them on.
    pub slit: bool,
    /// Foam parts: thickness of one sheet (cm), and whether more layers fill the inside.
    pub sheet: f32,
    pub layers: bool,
    /// Fabric for the inside of the padding, where it lies on the body.
    pub liner: bool,
}

impl Default for Filling {
    fn default() -> Self {
        Filling { make: Make::Print, wall: 0.4, gap: 0.3, slit: false, sheet: 1.5, layers: false, liner: false }
    }
}

impl Filling {
    /// Parts have at least this wall (cm); a sheet of foam can be shaved, but not to nothing.
    pub fn least_wall(&self) -> f32 {
        if self.make == Make::Print { self.wall.clamp(0.1, 2.0) } else { (0.4 * self.sheet.clamp(0.3, 10.0)).max(0.4) }
    }
    /// From the body to the outside of the thinnest place (cm).
    pub fn least(&self) -> f32 {
        self.gap.clamp(0.0, 2.0) + self.least_wall()
    }
}

/// Chest muscles thicker than this (cm) no longer look like muscles.
pub const MOST_MUSCLE: f32 = 5.0;

/// How far the hock can stand out (1 = the usual look), and how high it can be (share of the inseam).
pub const HOCK_OUT: std::ops::RangeInclusive<f32> = 0.0..=1.2;
pub const HOCK_HIGH: std::ops::RangeInclusive<f32> = 0.30..=0.42;

/// Chest shape in projects from before there was a choice.
fn old_chest() -> Chest {
    Chest::Rounded
}

/// Feet paws that are sewn to the legs of a suit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boots {
    /// how far up they go from the ankle (cm): there the legs of the suit end
    pub high: f32,
    /// the calf in them, and the height of its hock as a share of the inseam
    pub calf: Option<(Part, f32)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuitParams {
    /// Not a setting of the suit: it comes from the feet paws.
    #[serde(skip)]
    pub boots: Option<Boots>,
    pub covers: Cover,
    /// Whether the legs of the suit go down over the calves. Without them they end below the knee.
    pub calves: bool,
    /// Extra girth over the padded form (cm).
    pub ease_body: f32,
    pub ease_limbs: f32,
    /// How much smaller the pattern is cut than the body, in percent (stretch fabrics).
    pub reduction: f32,
    /// Height of the tube around the neck (cm), and its extra girth. No tube at 0.
    pub collar: f32,
    pub collar_ease: f32,
    /// Sleeve and leg ends, measured back from wrist and ankle (cm).
    pub sleeve_short: f32,
    pub leg_short: f32,
    /// Legs without calves: where they end above (+) or below (-) the fullest part of the calf (cm).
    pub thigh_end: f32,
    /// Partial suits: where sleeves start below the shoulder, and the waistline of the legs above
    /// (+) or below (-) the natural waist (cm).
    pub sleeve_top: f32,
    pub rise: f32,
    pub closure: Closure,
    pub leg_seams: LegSeams,
    /// All padding on or off; the values stay.
    pub padded: bool,
    pub pads: Pads,
    pub on: PadsOn,
    #[serde(default = "old_chest")]
    pub chest: Chest,
    pub digi: bool,
    /// How far the hock stands out behind; 1 = the usual look.
    pub digi_calf: f32,
    /// Height of the hock (backwards "ankle") as a share of the inseam.
    pub hock: f32,
    pub filling: Filling,
    pub belly: bool,
    /// Width of the belly panel as a share of the half front.
    pub belly_width: f32,
    pub gloves: bool,
    /// Length of the arm marking from the cuff up (share of the sleeve).
    pub glove_len: f32,
    pub socks: bool,
    /// Height of the leg marking (share of the leg).
    pub sock_len: f32,
    pub pile: f32,
    pub color: [f32; 3],
    pub belly_color: [f32; 3],
    /// the lower arms, and the lower legs
    pub mark_color: [f32; 3],
    pub sock_color: [f32; 3],
}

impl Default for SuitParams {
    fn default() -> Self {
        Self::preset(TopStyle::Fursuit)
    }
}

impl SuitParams {
    pub fn preset(style: TopStyle) -> Self {
        let base = SuitParams {
            covers: Cover::Full,
            boots: None,
            calves: true,
            ease_body: 0.0,
            ease_limbs: 0.0,
            reduction: 10.0,
            collar: 5.0,
            collar_ease: 0.0,
            sleeve_short: 0.5,
            leg_short: 1.0,
            thigh_end: -2.0,
            sleeve_top: 2.0,
            rise: 0.0,
            closure: Closure::Back,
            leg_seams: LegSeams::Sides,
            padded: true,
            pads: Pads::default(),
            on: PadsOn::default(),
            chest: Chest::Feminine,
            digi: false,
            digi_calf: 1.0,
            hock: 0.36,
            filling: Filling::default(),
            belly: false,
            belly_width: 0.55,
            gloves: false,
            glove_len: 0.42,
            socks: false,
            sock_len: 0.40,
            pile: 0.0,
            color: [0.20, 0.42, 0.50],
            belly_color: [0.90, 0.86, 0.78],
            mark_color: [0.16, 0.15, 0.17],
            sock_color: [0.16, 0.15, 0.17],
        };
        if style == TopStyle::Fursuit {
            SuitParams {
                ease_body: 8.0,
                ease_limbs: 6.0,
                reduction: 0.0,
                collar_ease: 3.0,
                leg_seams: LegSeams::FrontBack,
                belly: true,
                gloves: true,
                socks: true,
                pile: 3.0,
                color: [0.80, 0.42, 0.16],
                ..base
            }
        } else {
            base
        }
    }

    /// Whether a pad lies under what the suit covers.
    pub fn reaches(&self, pad: &str) -> bool {
        match pad {
            "Chest" | "Shoulders" | "Upper back" | "Belly" => self.covers.body(),
            "Upper arms" | "Forearms" => self.covers.arms(),
            "Calves" => self.covers.legs() && self.calves,
            _ => self.covers.legs(),
        }
    }

    /// The thickest a pad may be (cm).
    pub fn most(&self, f: &PadField) -> f32 {
        if f.key == "chest" && self.chest == Chest::Masculine { MOST_MUSCLE } else { f.most }
    }

    /// The padding that is really there: switched on and under the suit.
    pub fn foam(&self) -> Pads {
        let (mut from, mut out) = (self.clone(), Pads::NONE);
        for f in &Pads::FIELDS {
            if self.padded && *(f.on)(&mut from.on) && self.reaches(f.name) {
                *(f.get)(&mut out) = (f.get)(&mut from.pads).clamp(0.0, self.most(f));
            }
        }
        out
    }

    /// Legs like an animal's, or none at all: thigh and calf are padded together, and can be
    /// switched off one by one after that.
    pub fn set_digi(&mut self, on: bool) {
        self.digi = on;
        self.padded |= on;
        self.on.thighs = on;
        self.on.calves = on;
    }

    /// The parts of the leg padding that are there.
    pub fn leg_pads(&self, body: &Body) -> LegPads {
        let p = self.foam();
        let part = |on: bool, pad: &str, t: f32, digi: f32| {
            let digi = if self.digi { digi.max(0.0) } else { 0.0 };
            (self.padded && on && self.reaches(pad) && (t > 0.05 || digi > 0.02)).then_some(Part { t, digi, front: None })
        };
        LegPads { thigh: part(self.on.thighs, "Thighs", p.thighs, 1.0), calf: part(self.on.calves, "Calves", p.calves, self.digi_calf), hock: self.hock * body.lm.crotch, end: (!self.calves).then(|| self.leg_end(body)), boots: None, least: self.filling.least() }
    }

    /// How high the leg markings go (cm). With feet paws sewn on only what is above those is there.
    pub fn marks_end(&self, body: &Body) -> Option<f32> {
        let end = lerp(SuitParams { boots: None, ..self.clone() }.leg_end(body), body.lm.crotch, self.sock_len);
        (self.socks && self.covers.legs() && self.calves && (self.boots.is_none() || end > self.leg_end(body) + 4.0)).then_some(end)
    }

    /// The same with the calf that is in feet paws sewn to the suit: the shape of the whole leg.
    pub fn leg_shape(&self, body: &Body) -> LegPads {
        let mut l = self.leg_pads(body);
        if let Some(Boots { calf: Some((q, hock)), .. }) = self.boots {
            l.calf = (q.t > 0.05 || q.digi > 0.02).then_some(q);
            (l.hock, l.boots) = (hock * body.lm.crotch, Some(self.leg_end(body)));
        }
        l
    }

    /// Lowest edge of the suit's legs.
    pub fn leg_end(&self, b: &Body) -> f32 {
        if let Some(q) = self.boots {
            return b.lm.ankle + q.high.min(crate::paws::boot_most(b)).max(3.0);
        }
        if self.calves { b.lm.ankle + 0.012 * b.lm.height + self.leg_short } else { (b.lm.calf + self.thigh_end).clamp(b.lm.ankle + 4.0, b.lm.knee - 2.0) }
    }
}

/// Top edge of partial suit legs.
fn waistline(b: &Body, s: &SuitParams) -> f32 {
    (b.lm.waist + s.rise).clamp(b.lm.crotch + 12.0, b.lm.underbust)
}

/// How high the neck tube can go: from the front of the neckline to just under the chin.
pub fn neck_room(b: &Body) -> f32 {
    (b.lm.chin - 0.006 * b.lm.height) - (b.lm.neck - 0.028 * b.lm.height)
}

enum Pad {
    /// A cushion on one side of the body: centre, direction it faces, spread (sideways, up), how
    /// far in it still counts, thickness.
    /// `low` = spread downwards.
    Spot { c: V3, n: V3, ru: f32, rv: f32, low: f32, depth: f32, t: f32 },
    /// A sleeve around a limb from `a` to `b`; `main` is its fullest side, `least` the share left
    /// on the opposite side.
    Limb { a: V3, dir: V3, len: f32, reach: f32, main: V3, least: f32, t: f32 },
    /// Broad chest muscles: flat plates with a firm lower edge that rises towards the armpit and a
    /// shallow groove between them. `c` = middle of the chest at bust height, `a`, `bf` = half its
    /// width and its depth to the front, `u` = body scale.
    Muscle { c: V3, a: f32, bf: f32, u: f32, t: f32 },
}

impl Pad {
    #[inline]
    fn at(&self, p: V3) -> f32 {
        match self {
            Pad::Spot { c, n, ru, rv, low, depth, t } => {
                let q = p - *c;
                let s = q.dot(*n);
                if s < -*depth {
                    return 0.0;
                }
                let q = q - *n * s;
                let up = v3(0.0, q.y, 0.0);
                let side = q - up;
                let rv = if up.y < 0.0 { low } else { rv };
                let r = side.dot(side) / (ru * ru) + up.y * up.y / (rv * rv);
                if r >= 1.0 { 0.0 } else { t * (1.0 - r * r.sqrt()).powi(2) * smoothstep(-*depth, -*depth * 0.2, s) }
            }
            Pad::Limb { a, dir, len, reach, main, least, t } => {
                let q = p - *a;
                let s = q.dot(*dir) / len * 2.0 - 1.0;
                if s.abs() >= 1.0 {
                    return 0.0;
                }
                let r = q - *dir * q.dot(*dir);
                let l = r.len();
                if l > reach * 1.5 {
                    return 0.0;
                }
                let side = lerp(*least, 1.0, 0.5 + 0.5 * r.dot(*main) / l.max(0.5));
                t * (1.0 - s * s).powi(2) * side * (1.0 - smoothstep(*reach, reach * 1.5, l))
            }
            Pad::Muscle { c, a, bf, u, t } => {
                let q = p - *c;
                let (x, up) = (q.x.abs() / a, q.y / u);
                if x > 1.15 || !(-6.0..20.0).contains(&up) {
                    return 0.0;
                }
                // the lower edge: lowest under the middle of the muscle, rising to the armpit and a
                // little to the breastbone
                let low = -5.5 + 8.0 * (x - 0.45).max(0.0).powi(2) / 0.30 + 2.5 * (0.35 - x).max(0.0);
                // a rounded plate: fullest well above its lower edge, it turns in below and runs out
                // flat to the collar bone
                let full = low + 8.0;
                let tall = if up < full { (1.0 - ((full - up) / 8.0).min(1.0).powf(2.4)).powf(1.05) } else { (1.0 - ((up - full) / 14.5).min(1.0).powf(2.4)).powf(1.3) };
                let groove = lerp(0.42, 1.0, smoothstep(0.0, 0.34, x));
                let wide = groove * (1.0 - ((x - 0.42).max(0.0) / 0.70).min(1.0).powf(2.2)).powf(1.2);
                t * tall * wide * smoothstep(-0.2 * bf, 0.45 * bf, q.z)
            }
        }
    }
}

/// Parts the filling is made in; a pad belongs to one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// thigh, hip and seat
    Thigh,
    Calf,
    Belly,
    Chest,
    Back,
    Shoulder,
    UpperArm,
    Forearm,
}

/// The avatar with padding: what the suit is fitted over.
pub struct Form<'a> {
    pub body: &'a Body,
    /// thighs and calves
    leg: Option<LegFoam>,
    /// pads on the trunk and legs, and pads on the arms
    pads: Vec<(Zone, Pad)>,
    arm_pads: Vec<(Zone, Pad)>,
    /// a feminine chest: the left breast, the slope above it, and how far they melt together
    breast: Option<(Blob, Pad, f32)>,
    /// where the filling goes all the way around an arm (cm from the shoulder), and is at least
    /// this thick
    cuff: Option<(f32, f32, f32)>,
    /// partial legs: the padding runs out below this height
    hem: Option<f32>,
}

const SKIN_PARTS: u32 = TRUNK | LEG | ARM;

impl<'a> Form<'a> {
    /// The client with nothing on but this padding on the legs.
    pub fn legs_only(body: &'a Body, l: &LegPads) -> Form<'a> {
        Form { body, leg: Some(LegFoam::new(body, l)), pads: vec![], arm_pads: vec![], breast: None, cuff: None, hem: None }
    }

    pub fn new(body: &'a Body, s: &SuitParams) -> Form<'a> {
        let lm = body.lm;
        let u = lm.height / 168.0;
        let mut pads = Vec::new();
        let mut arm_pads = Vec::new();
        let p = &s.foam();
        let (hip, bust, chest_y) = (body.ring_at(lm.hip), body.ring_at(lm.bust), lm.bust + 2.0 * u);
        let mut spot = |zone: Zone, c: V3, n: V3, ru: f32, (rv, low): (f32, f32), depth: f32, t: f32| {
            if t > 0.05 {
                pads.push((zone, Pad::Spot { c, n: n.norm(), ru: ru * u, rv: rv * u, low: low * u, depth, t }));
            }
        };
        let fr = v3(0.0, 0.0, 1.0);
        if s.chest == Chest::Rounded {
            spot(Zone::Chest, v3(0.0, chest_y, bust.zc + bust.bf), fr, 19.0, (17.0, 17.0), bust.bf, p.chest);
        }
        let by = lerp(lm.hip, lm.waist, 0.62);
        let br = body.ring_at(by);
        spot(Zone::Belly, v3(0.0, by, br.zc + br.bf), v3(0.0, -0.06, 1.0), 23.0, (23.0, 23.0), br.bf, p.belly);
        spot(Zone::Back, v3(0.0, lerp(lm.bust, lm.shoulder, 0.45), bust.zc - bust.bb), -fr, 22.0, (20.0, 20.0), bust.bb, p.back);
        // the hip is fullest over the head of the thigh bone and runs down into the thigh
        spot(Zone::Thigh, v3(hip.a, lm.crotch + 5.0 * u, -1.5 * u), v3(1.0, 0.0, -0.06), 19.0, (24.0, 27.0), hip.a * 0.85, p.hips);
        // the seat is full below and flat above, with a fold where the thigh begins
        spot(Zone::Thigh, v3(hip.a * 0.46, lm.crotch + 6.5 * u, hip.zc - hip.bb), v3(0.12, 0.0, -1.0), 16.5, (21.0, 16.0), hip.bb, p.seat);
        let f = body.arm_frame;
        spot(Zone::Shoulder, v3(body.shoulder_half - 1.0, lm.shoulder - 1.0, f.joint.z), f.top + v3(0.4, 0.0, 0.0), 13.0, (13.0, 13.0), 9.0 * u, p.shoulders);
        // the shoulder cushion sits on the trunk and on the arm
        if p.shoulders > 0.05 {
            arm_pads.push((Zone::Shoulder, Pad::Spot { c: v3(body.shoulder_half - 1.0, lm.shoulder - 1.0, f.joint.z), n: (f.top + v3(0.4, 0.0, 0.0)).norm(), ru: 13.0 * u, rv: 13.0 * u, low: 13.0 * u, depth: 9.0 * u, t: p.shoulders }));
        }
        let r_up = body.m.upper_arm / TAU;
        let limb = |to: &mut Vec<(Zone, Pad)>, zone: Zone, a: V3, b: V3, reach: f32, main: V3, least: f32, t: f32| {
            if t > 0.05 {
                let d = b - a;
                to.push((zone, Pad::Limb { a, dir: d.norm(), len: d.len(), reach, main: main.norm(), least, t }));
            }
        };
        let al = body.arm_len;
        limb(&mut arm_pads, Zone::UpperArm, f.joint + f.dir * (-0.02 * al), f.joint + f.dir * (al * 0.62), r_up + p.arms + 2.0, f.top, 0.55, p.arms);
        let bend = f.front * (al * 0.05);
        limb(&mut arm_pads, Zone::Forearm, f.joint + f.dir * (al * 0.46), f.joint + f.dir * (al * 1.04) + bend, r_up + p.forearms + 2.0, f.top, 0.8, p.forearms);
        if s.chest == Chest::Masculine && p.chest > 0.05 {
            pads.push((Zone::Chest, Pad::Muscle { c: v3(0.0, lm.bust, bust.zc), a: bust.a, bf: bust.bf, u, t: p.chest }));
        }
        let breast = (s.chest == Chest::Feminine && p.chest > 0.05).then(|| {
            // a slope down from the collar bone
            let x = bust.a * 0.48;
            let slope = Pad::Spot { c: v3(x, lm.bust + 9.0 * u, bust.zc + bust.bf), n: fr, ru: 10.0 * u, rv: 10.5 * u, low: 10.5 * u, depth: bust.bf * 1.2, t: p.chest * 0.45 };
            (breast(body, p.chest), slope, 3.0 * u)
        });
        let hem = (s.covers.legs() && !s.covers.body()).then(|| waistline(body, s));
        let legs = s.leg_shape(body);
        let leg = (legs.thigh.is_some() || legs.calf.is_some()).then(|| LegFoam::new(body, &legs));
        // the sleeves of filling meet at the elbow
        let cuff = (p.arms > 0.05 || p.forearms > 0.05).then(|| (if p.arms > 0.05 { 0.26 } else { 0.53 } * al, if p.forearms > 0.05 { 1.1 } else { 0.53 } * al, s.filling.least()));
        Form { body, leg, pads, arm_pads, breast, cuff, hem }
    }

    pub fn is_bare(&self) -> bool {
        self.pads.is_empty() && self.arm_pads.is_empty() && self.breast.is_none() && self.leg.is_none()
    }

    /// Distance to the padded form (torso, arms and legs without hands, feet and head).
    #[inline]
    pub fn dist(&self, p: V3, mask: u32) -> f32 {
        self.left_dist(v3(p.x.abs(), p.y, p.z), mask)
    }

    /// The same without the right side.
    pub fn left_dist(&self, q: V3, mask: u32) -> f32 {
        let trunk = mask & !(ARM | HAND);
        let mut d = f32::MAX;
        if trunk != 0 {
            d = self.body.left_parts(q, trunk);
            if mask & TORSO != 0 {
                if let Some((b, slope, melt)) = &self.breast {
                    d = smin(d - slope.at(q), b.eval(q), *melt);
                }
            }
            let left = self.hem.map_or(1.0, |y| 1.0 - smoothstep(y - 10.0, y - 1.0, q.y));
            // where two pads meet they flow into each other instead of piling up
            let mut all = self.pads.iter().map(|k| k.1.at(q)).map(|t| t * t).sum::<f32>();
            if let (Some(l), true) = (&self.leg, mask & LEG != 0) {
                all += l.at(&self.body.leg, q).powi(2);
            }
            d -= all.sqrt() * left;
        }
        if mask & (ARM | HAND) != 0 {
            let mut t = self.arm_pads.iter().map(|k| k.1.at(q)).sum::<f32>();
            if let Some((from, to, least)) = self.cuff {
                let x = (q - self.body.arm_frame.joint).dot(self.body.arm_frame.dir);
                let on = smoothstep(from - 4.0, from, x) * (1.0 - smoothstep(to, to + 4.0, x));
                if on > 0.01 {
                    t = smax(t, least * on, 0.3 * on);
                }
            }
            let a = self.body.left_parts(q, mask & (ARM | HAND)) - t;
            d = if d == f32::MAX { a } else { smin(d, a, 3.6) };
        }
        d
    }

    pub fn leg_center(&self, y: f32) -> (f32, f32) {
        let (x, z) = self.body.leg.center(y);
        (x, z + self.leg.as_ref().map_or(0.0, |l| l.shift(y)))
    }

    /// How thick the padding of `zone` is at a point, less the thickest of the others: positive
    /// where the filling belongs to it.
    pub fn owns(&self, zone: Zone, p: V3) -> f32 {
        let q = v3(p.x.abs(), p.y, p.z);
        let part = |z: Zone| if z == Zone::Calf { Zone::Thigh } else { z };
        let mut all = [0.0f32; 8];
        for (z, k) in self.pads.iter().chain(&self.arm_pads) {
            // a shoulder lies on the trunk and on the arm and is in both lists
            let t = k.at(q).powi(2);
            let a = &mut all[*z as usize];
            *a = if *z == Zone::Shoulder { a.max(t) } else { *a + t };
        }
        if let Some(l) = &self.leg {
            all[Zone::Thigh as usize] += l.at(&self.body.leg, q).powi(2);
        }
        let mut all = all.map(f32::sqrt);
        if let Some((b, slope, melt)) = &self.breast {
            let skin = self.body.parts(q, TORSO | BREAST);
            let foam = smin(skin - slope.at(q), b.eval(q), *melt);
            // says nothing about places away from the chest, like the arms
            all[Zone::Chest as usize] = (skin - foam).max(0.0) * (1.0 - smoothstep(0.5, 3.0, foam));
        }
        if matches!(zone, Zone::UpperArm | Zone::Forearm) {
            // the arm is not on the trunk
            all[..Zone::Shoulder as usize].fill(0.0);
        }
        let own = all[part(zone) as usize];
        all[part(zone) as usize] = 0.0;
        own - all.iter().copied().fold(0.0, f32::max)
    }

    /// Tape measure around the form at height y.
    pub fn girth(&self, y: f32, thigh: bool) -> f32 {
        if thigh {
            let (x, z) = self.leg_center(y);
            // the other leg is not part of this girth
            loop_len(&tape_around(&|p| self.dist(p, LEG).max(-p.x), v3(x, y, z)))
        } else {
            loop_len(&tape_around(&|p| self.dist(p, TRUNK | LEG), v3(0.0, y, self.body.ring_at(y).zc)))
        }
    }

    pub fn arm_girth(&self, share: f32) -> f32 {
        let f = self.body.arm_frame;
        let d = self.body.arm_len * share;
        let (_, cv) = self.body.arm.center(d);
        let c = f.joint + f.dir * d + f.front * cv;
        let pts: Vec<(f32, f32)> = (0..72)
            .map(|i| {
                let a = TAU * i as f32 / 72.0;
                let t = exit_ray(&|p| self.dist(p, ARM), c, f.top * a.sin() + f.front * a.cos(), 0.5, 40.0);
                (t * a.sin(), t * a.cos())
            })
            .collect();
        hull_len(&hull(&pts))
    }
}

/// The left breast of foam, reaching `t` cm beyond the client's own chest.
fn breast(body: &Body, t: f32) -> Blob {
    let lm = body.lm;
    let r = 5.0 * lm.height / 168.0 + 0.5 * t;
    let x = (body.ring_at(lm.bust).a * 0.48).max(r * 0.90);
    let o = v3(x, lm.bust - 0.08 * t, body.ring_at(lm.bust).zc);
    let skin = o.z + exit_ray(&|p| body.parts(p, TRUNK), o, v3(0.0, 0.0, 1.0), 0.4, 40.0);
    Blob::new(v3(x, o.y, skin + t - r * 0.96), v3(r * 1.03, r, r * 0.96), 0.0)
}

/// What a point of the net may do while the cloth tightens.
#[derive(Clone, Copy, PartialEq)]
enum Pin {
    Free,
    /// on the mirror plane
    Mid,
    Fixed,
    /// hem of a leg: stays at its height
    Level,
    /// left leg: may not cross the mirror plane
    Side,
}

const CC: usize = N_NECK + N_SHOULDER;
const NA2: usize = N_ARMHOLE;

fn resample(line: &[V3], n: usize) -> Vec<V3> {
    let mut acc = vec![0.0];
    for w in line.windows(2) {
        acc.push(acc[acc.len() - 1] + (w[1] - w[0]).len());
    }
    let total = acc[acc.len() - 1];
    let mut k = 0;
    (0..n)
        .map(|i| {
            let d = total * i as f32 / (n - 1) as f32;
            while k + 2 < acc.len() && acc[k + 1] < d {
                k += 1;
            }
            line[k].lerp(line[k + 1], ((d - acc[k]) / (acc[k + 1] - acc[k]).max(1e-5)).clamp(0.0, 1.0))
        })
        .collect()
}

/// Build the suit, or the parts of it that are wanted (and the tail sewn into it, if any).
pub fn build_suit(form: &Form, style: TopStyle, s: &SuitParams, t: &TailParams) -> Garment {
    let b = form.body;
    let lm = b.lm;
    let f = b.arm_frame;
    let u = lm.height / 168.0;
    let (body, arms, legs) = (s.covers.body(), s.covers.arms(), s.covers.legs());
    let y_waist = waistline(b, s);
    let y_hem = s.leg_end(b);
    let off_body = s.ease_body / TAU + 0.25;
    let off_limb = s.ease_limbs / TAU + 0.25;
    let off = |p: V3| {
        let leg = 1.0 - smoothstep(lm.crotch - 8.0, lm.crotch + 8.0, p.y);
        let q = v3(p.x.abs(), p.y, p.z) - f.joint;
        let arm = smoothstep(0.0, 10.0, q.dot(f.dir)) * (1.0 - smoothstep(9.0, 16.0, q.dot(f.top).abs()));
        let o = lerp(off_body, off_limb, leg.max(arm));
        // a waistband lies close to the body
        let o = if body { o } else { lerp(o, o.min(0.5), smoothstep(y_waist - 12.0, y_waist, p.y) * (1.0 - arm)) };
        // and so does the edge of a leg that ends below the knee
        if s.calves { o } else { lerp(o.min(0.5), o, smoothstep(y_hem, y_hem + 13.0 * u, p.y)) }
    };
    let field = |p: V3| form.dist(p, SKIN_PARTS) - off(p);
    let trunk = |p: V3| form.dist(p, TRUNK | LEG) - off(p);
    let legf = |p: V3| form.dist(p, LEG | SEAT | TORSO) - off(p);
    let zc = |y: f32| b.ring_at(y.max(lm.crotch + 3.0)).zc;

    // --- crotch point ---
    let q0 = v3(0.0, lm.hip, zc(lm.hip));
    let low = exit_ray(&trunk, q0, v3(0.0, -1.0, 0.0), 0.4, lm.hip - lm.crotch + 5.0);
    let crotch = v3(0.0, lm.hip - low, q0.z);

    // --- underarm: the first gap between trunk and arm, going down from the shoulder ---
    let mut under = v3(0.0, 0.0, f.joint.z);
    let mut y = lm.shoulder - 4.0;
    loop {
        let d = (f.joint.y - y) / f.dir.y.abs().max(0.1);
        let x1 = (f.joint.x + d * f.dir.x).min(70.0);
        let mut best = (f32::MIN, 0.0);
        let mut x = b.shoulder_half * 0.5;
        while x < x1 {
            let v = field(v3(x, y, f.joint.z));
            if v > best.0 {
                best = (v, x);
            }
            x += 0.4;
        }
        under.x = best.1;
        under.y = y;
        if best.0 > 0.0 || y < lm.waist + 9.0 {
            break;
        }
        y -= 0.4;
    }
    // --- shoulder end ---
    let sx = b.shoulder_half - 0.8;
    let up = exit_ray(&field, v3(sx, f.joint.y, f.joint.z), v3(0.0, 1.0, 0.0), 0.4, 30.0);
    let tip = v3(sx, f.joint.y + up, f.joint.z);
    // --- armhole loop in the plane through both, front half and back half ---
    let mid = under.lerp(tip, 0.5);
    let w1 = (tip - under).norm();
    let armhole = |back: bool| -> Vec<V3> {
        (0..=NA2)
            .map(|j| {
                if j == 0 {
                    return under;
                }
                if j == NA2 {
                    return tip;
                }
                let a = PI * j as f32 / NA2 as f32;
                let d = w1 * -a.cos() + v3(0.0, 0.0, if back { -a.sin() } else { a.sin() });
                mid + d * exit_ray(&field, mid, d, 0.4, 40.0)
            })
            .collect()
    };
    let (ah_f, ah_b) = (armhole(false), armhole(true));

    // --- neckline, front to back ---
    let neck_pt = |th: f32| {
        let y = lerp(lm.neck - 0.028 * lm.height, lm.neck + 0.004 * lm.height, 0.5 - 0.5 * th.cos());
        let o = v3(0.0, y, zc(y));
        let d = v3(th.sin(), 0.0, th.cos());
        // at the base of the neck; padding lifts it off the skin but does not widen it
        let p = o + d * exit_ray(&|p| b.parts(p, TORSO), o, d, 0.3, 30.0);
        let (g, _) = grad(&|p| b.parts(p, TORSO), p, 0.4);
        let mut g = g.norm();
        g.x = if th.sin() < 1e-4 { 0.0 } else { g.x };
        p + g * exit_ray(&|p| form.dist(p, TORSO | ARM) - 0.4, p, g, 0.2, 12.0)
    };
    let neck_f: Vec<V3> = (0..=N_NECK).map(|i| neck_pt(FRAC_PI_2 * i as f32 / N_NECK as f32)).collect();
    let neck_b: Vec<V3> = (0..=N_NECK).map(|i| neck_pt(PI - FRAC_PI_2 * i as f32 / N_NECK as f32)).collect();
    let shoulder: Vec<V3> = (0..=N_SHOULDER)
        .map(|i| {
            let p = neck_f[N_NECK].lerp(tip, i as f32 / N_SHOULDER as f32);
            if i == 0 || i == N_SHOULDER {
                return p;
            }
            let o = v3(p.x, lerp(lm.shoulder, f.joint.y, 0.7), p.z);
            v3(p.x, o.y + exit_ray(&field, o, v3(0.0, 1.0, 0.0), 0.4, 30.0), p.z)
        })
        .collect();

    // --- rows ---
    let step = 1.9 * u;
    let n_leg = ((crotch.y - y_hem) / step).round().clamp(8.0, 60.0) as usize;
    // the trunk goes up to the underarm, or to the waistline of partial legs
    let y_top = if body { under.y } else { y_waist.max(crotch.y + 12.0) };
    let n_mid = ((y_top - crotch.y) / step).round().clamp(10.0, 40.0) as usize;
    let n_up = n_leg + n_mid;
    let rows = if body { n_up + NA2 + 1 } else { n_up + 1 };
    let cols = CC + 1;

    // centre line of a half, from the crotch to the neck
    let center = |back: bool| -> Vec<V3> {
        let z = if back { -1.0 } else { 1.0 };
        let o = v3(0.0, crotch.y + 9.0 * u, crotch.z);
        let mut line = vec![crotch];
        for i in 1..=8 {
            let a = FRAC_PI_2 * i as f32 / 8.0;
            let d = v3(0.0, -a.cos(), z * a.sin());
            line.push(o + d * exit_ray(&trunk, o, d, 0.4, 60.0));
        }
        let end = if body {
            if back { neck_b[0] } else { neck_f[0] }
        } else {
            let c = v3(0.0, y_top, zc(y_top));
            c + v3(0.0, 0.0, z) * exit_ray(&trunk, c, v3(0.0, 0.0, z), 0.4, 60.0)
        };
        let n = 60;
        for i in 1..n {
            let y = lerp(o.y, end.y, i as f32 / n as f32);
            let c = v3(0.0, y, zc(y));
            let d = v3(0.0, 0.0, z);
            line.push(c + d * exit_ray(&trunk, c, d, 0.4, 60.0));
        }
        line.push(end);
        resample(&line, rows - n_leg)
    };
    let twist = |y: f32| if s.leg_seams == LegSeams::FrontBack { FRAC_PI_2 * (1.0 - smoothstep(lm.knee + 2.0, lerp(lm.knee, lm.crotch, 0.95), y)) } else { 0.0 };
    // point on the leg at an angle (0 = front, positive = outside)
    let leg_pt = |y: f32, th: f32| -> V3 {
        let (cx, cz) = form.leg_center(y.min(crotch.y));
        let o = v3(cx, y, cz);
        let d = v3(th.sin(), 0.0, th.cos());
        let mut p = o + d * exit_ray(&legf, o, d, 0.4, 45.0);
        p.x = p.x.max(0.03);
        p
    };
    let half = |back: bool| -> Vec<V3> {
        let line = center(back);
        let ah = if back { &ah_b } else { &ah_f };
        let nk = if back { &neck_b } else { &neck_f };
        par_map(rows * cols, 32, |i| {
            let (r, c) = (i / cols, i % cols);
            let w = c as f32 / CC as f32;
            // angle on a leg: from the inseam to the outseam, over the front or the back
            let leg_th = |y: f32| {
                let tw = twist(y);
                if back { -FRAC_PI_2 - tw - PI * w } else { -FRAC_PI_2 - tw + PI * w }
            };
            if r < n_leg {
                let y = lerp(y_hem, crotch.y, r as f32 / n_leg as f32);
                return leg_pt(y, leg_th(y));
            }
            let row_mid = |k: usize| -> V3 {
                let cp = line[k];
                let ys = lerp(crotch.y, y_top, k as f32 / n_mid as f32);
                let y = lerp(cp.y, ys, smoothstep(0.0, 0.8, w));
                let a = FRAC_PI_2 * w;
                let o = v3(0.0, y, zc(y));
                let d = v3(a.sin(), 0.0, if back { -a.cos() } else { a.cos() });
                let q = o + d * exit_ray(&trunk, o, d, 0.4, 60.0);
                let h = smoothstep(0.0, 14.0 * u, ys - crotch.y);
                if h >= 1.0 { q } else { leg_pt(ys, leg_th(crotch.y)).lerp(q, h) }
            };
            if r <= n_up {
                let k = r - n_leg;
                if c == 0 {
                    return line[k];
                }
                if r == n_up && c == CC && body {
                    return under;
                }
                return row_mid(k);
            }
            // yoke: between the underarm row, the centre line, the armhole and neck + shoulder
            let k = r - n_up;
            let v = k as f32 / NA2 as f32;
            let top = |c: usize| if c <= N_NECK { nk[c] } else { shoulder[c - N_NECK] };
            if c == 0 {
                return line[n_mid + k];
            }
            if c == CC {
                return ah[k];
            }
            if r == rows - 1 {
                return top(c);
            }
            let bot = row_mid(n_mid);
            let (b0, b1, t0, t1) = (line[n_mid], under, nk[0], tip);
            bot * (1.0 - v) + top(c) * v + line[n_mid + k] * (1.0 - w) + ah[k] * w - (b0 * ((1.0 - w) * (1.0 - v)) + b1 * (w * (1.0 - v)) + t0 * ((1.0 - w) * v) + t1 * (w * v))
        })
    };
    let (front, backp) = if legs { (half(false), half(true)) } else { (vec![], vec![]) };

    // --- sleeve ---
    let d_end = b.arm_len - s.sleeve_short;
    let s_rows = ((d_end - 4.0) / step).round().clamp(10.0, 44.0) as usize;
    let s_cols = 2 * NA2 + 1;
    let hole = |j: usize| if j <= NA2 { ah_f[j] } else { ah_b[2 * NA2 - j] };
    let armf = |p: V3| form.dist(p, ARM) - off(p);
    let sleeve: Vec<V3> = par_map(s_rows * s_cols, 32, |i| {
        let (r, j) = (i / s_cols, i % s_cols);
        let h = hole(j);
        if r == 0 && body {
            return h;
        }
        let v = r as f32 / (s_rows - 1) as f32;
        // a sleeve of its own starts lower, with the same slant as the armhole
        let d0 = (h - f.joint).dot(f.dir) + if body { 0.0 } else { s.sleeve_top };
        let d = lerp(d0, d_end, v);
        let phi = PI * j as f32 / NA2 as f32;
        let (_, cv) = b.arm.center(d);
        let o = f.joint + f.dir * d + f.front * cv;
        let dir = f.top * -phi.cos() + f.front * phi.sin();
        let q = o + dir * exit_ray(&armf, o, dir, 0.4, 30.0);
        if body { (h + f.dir * (d - d0)).lerp(q, smoothstep(0.0, 11.0, d - d0)) } else { q }
    });

    // --- the net: shared points along the seams of the left half ---
    let mut pos: Vec<V3> = Vec::new();
    let mut pin: Vec<Pin> = Vec::new();
    let mut add = |p: V3, k: Pin| -> u32 {
        pos.push(p);
        pin.push(k);
        pos.len() as u32 - 1
    };
    let kind = |r: usize, c: usize| {
        if r == rows - 1 && (c <= N_NECK || !body) {
            Pin::Fixed
        } else if c == 0 && r >= n_leg {
            Pin::Mid
        } else if r == 0 {
            Pin::Level
        } else if r <= n_leg + 2 {
            Pin::Side
        } else {
            Pin::Free
        }
    };
    let n_net = if legs { rows * cols } else { 0 };
    let id_f: Vec<u32> = (0..n_net).map(|i| add(front[i], kind(i / cols, i % cols))).collect();
    let id_b: Vec<u32> = (0..n_net)
        .map(|i| {
            let (r, c) = (i / cols, i % cols);
            let shared = (c == 0 && r <= n_leg) || (c == CC && r <= n_up) || (body && r == rows - 1 && c >= N_NECK);
            if shared { id_f[i] } else { add(backp[i], kind(r, c)) }
        })
        .collect();
    let first_sleeve = if legs { id_b.iter().max().map_or(0, |&i| i as usize + 1) } else { 0 };
    let id_s: Vec<u32> = (0..if arms { s_rows * s_cols } else { 0 })
        .map(|i| {
            let (r, j) = (i / s_cols, i % s_cols);
            if r == 0 && body {
                if j <= NA2 { id_f[(n_up + j) * cols + CC] } else { id_b[(n_up + 2 * NA2 - j) * cols + CC] }
            } else if j == 2 * NA2 {
                u32::MAX
            } else {
                add(sleeve[i], if r == s_rows - 1 || r == 0 { Pin::Fixed } else { Pin::Free })
            }
        })
        .collect();
    let id_s: Vec<u32> = (0..id_s.len()).map(|i| if id_s[i] == u32::MAX { id_s[i - 2 * NA2] } else { id_s[i] }).collect();

    // --- opening for the tail in the back pieces ---
    let sewn = legs && t.style != TailStyle::None && !t.belt;
    let base = tail::base_frame(form, t, off_body);
    const HC: usize = 3;
    let (mut h0, mut h1) = (0, 0);
    if sewn {
        let row_at = |y: f32| (n_leg..n_up).min_by(|&a, &b| (backp[a * cols].y - y).abs().total_cmp(&(backp[b * cols].y - y).abs())).unwrap_or(n_leg + 5);
        h0 = row_at(base.c.y - base.r).max(n_leg + 3);
        h1 = row_at(base.c.y + base.r).max(h0 + 3);
        if !body {
            // room for the waistband above it
            h1 = h1.min(n_up - 2);
            h0 = h0.min(h1 - 3);
        }
    }
    let notch = |r: usize, c: usize| sewn && r >= h0 && r < h1 && c < HC;
    let m_loop = 2 * HC + (h1 - h0);
    let loop_idx: Vec<usize> = if sewn { (0..HC).map(|c| h1 * cols + c).chain((h0..=h1).rev().map(|r| r * cols + HC)).chain((0..HC).rev().map(|c| h0 * cols + c)).collect() } else { vec![] };
    for (i, &g) in loop_idx.iter().enumerate() {
        let a = PI * i as f32 / m_loop as f32;
        let id = id_b[g] as usize;
        pos[id] = base.rim(&field, a);
        pin[id] = Pin::Fixed;
    }

    // --- tighten ---
    let mut faces: Vec<[u32; 4]> = Vec::new();
    let mut net = |ids: &[u32], rows: usize, cols: usize, skip: &dyn Fn(usize, usize) -> bool| {
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                if !skip(r, c) {
                    let a = r * cols + c;
                    faces.push([ids[a], ids[a + 1], ids[a + cols + 1], ids[a + cols]]);
                }
            }
        }
    };
    if legs {
        net(&id_f, rows, cols, &|_, _| false);
        net(&id_b, rows, cols, &notch);
    }
    if arms {
        net(&id_s, s_rows, s_cols, &|_, _| false);
    }
    let nb = neighbours(pos.len(), &faces);
    // loose sleeves only touch the arm, and loose legs only the trunk
    let under_net = |i: usize, q: V3| if body { field(q) } else if i >= first_sleeve && arms { armf(q) } else { trunk(q) };
    let relax = |pos: &mut Vec<V3>, turns: usize, pull: f32, only: &dyn Fn(usize) -> bool| {
        let on: Vec<bool> = (0..pos.len()).map(only).collect();
        for _ in 0..turns {
        let cur = &*pos;
        let next = par_map(pos.len(), 96, |i| {
            let p = cur[i];
            if !on[i] || pin[i] == Pin::Fixed || nb[i].is_empty() {
                return p;
            }
            let (mut acc, mut w) = (V3::default(), 0.0);
            for &j in &nb[i] {
                // points beside the mirror plane have a twin on the other side
                let k = if pin[i] == Pin::Mid && cur[j as usize].x > 0.01 { 2.0 } else { 1.0 };
                acc += cur[j as usize] * k;
                w += k;
            }
            let mut q = p + (acc * (1.0 / w) - p) * pull;
            let hold = |q: &mut V3| match pin[i] {
                Pin::Mid => q.x = 0.0,
                Pin::Level => q.y = p.y,
                Pin::Side => q.x = q.x.max(0.02),
                _ => {}
            };
            hold(&mut q);
            for _ in 0..2 {
                let d = under_net(i, q);
                if d >= 0.0 {
                    break;
                }
                let (g, _) = grad(&|q| under_net(i, q), q, 0.2);
                q += g * ((-d / g.dot(g).max(0.1)).min(1.2));
                hold(&mut q);
            }
            q
        });
        *pos = next;
    }
    };
    relax(&mut pos, 44, 0.55, &|_| true);

    // --- the belly panel narrows to a round end above the crotch: slide the net sideways ---
    let bc = ((s.belly_width * CC as f32).round() as usize).clamp(2, N_NECK);
    let b_low = n_leg + 7;
    if s.belly && legs {
        let rows_up = (n_mid as f32 * 0.34).max(6.0);
        for r in n_leg - 3..(b_low + rows_up as usize).min(rows - 1) {
            let k = r as f32 - b_low as f32;
            let share = if k >= 0.0 { (1.0 - (1.0 - k / rows_up).powi(2)).max(0.0).sqrt() } else { 1.0 - smoothstep(-9.0, 0.0, k) };
            let share = lerp(0.30, 1.0, share);
            let row: Vec<V3> = (0..cols).map(|c| pos[id_f[r * cols + c] as usize]).collect();
            let fb = bc as f32 / CC as f32;
            for c in 1..CC {
                let w = c as f32 / CC as f32;
                let to = if w <= fb { w * share } else { lerp(fb * share, 1.0, (w - fb) / (1.0 - fb)) } * CC as f32;
                let i = (to as usize).min(CC - 1);
                let q = row[i].lerp(row[i + 1], to - i as f32);
                pos[id_f[r * cols + c] as usize] = if field(q) < 0.0 { project(&field, q, 3, 1.0) } else { q };
            }
        }
        // front points come first in the net, row by row
        let (lo, hi) = ((n_leg - 6) * cols, (b_low + rows_up as usize + 2).min(rows) * cols);
        relax(&mut pos, 7, 0.45, &|i| i >= lo && i < hi);
    }

    // --- feet paws that are sewn on go on just where the legs end: there these lie close ---
    // (tightening pulls an edge towards the row above it)
    if s.boots.is_some() && legs {
        const ROWS: usize = 6;
        let mut ids: Vec<(usize, u32)> = (0..ROWS * cols).flat_map(|i| [(i / cols, id_f[i]), (i / cols, id_b[i])]).collect();
        ids.sort_unstable_by_key(|i| i.1);
        ids.dedup();
        for (r, i) in ids {
            let p = pos[i as usize];
            let mut q = p;
            for _ in 0..5 {
                let (g, d) = grad(&legf, q, 0.2);
                let g = v3(g.x, 0.0, g.z);
                q = q - g * (d / g.dot(g).max(0.2)).clamp(-0.6, 0.6);
            }
            pos[i as usize] = p.lerp(q, 1.0 - smoothstep(0.0, ROWS as f32, r as f32));
        }
    }

    // --- panels of both sides ---
    let take = |ids: &[u32]| -> Vec<V3> { ids.iter().map(|&i| pos[i as usize]).collect() };
    let mut left: Vec<Panel> = Vec::new();
    if legs {
        left.push(Panel::grid("Front L", rows, cols, take(&id_f), |_, _| false));
        left.push(Panel::grid("Back L", rows, cols, take(&id_b), notch));
        left.iter_mut().for_each(|p| p.flow_rows(true));
    }
    if arms {
        let mut p = Panel::grid("Sleeve L", s_rows, s_cols, take(&id_s), |_, _| false);
        p.flow_rows(false);
        left.push(p);
    }
    let name = if body { style.label().to_string() } else { format!("{} {}", if style == TopStyle::Fursuit { "Fursuit" } else { "Spandex" }, s.covers.label().to_lowercase()) };
    let mut g = Garment { name, panels: vec![], seams: vec![], edges: vec![], fabrics: vec![], marks: vec![] };
    g.fabrics.push(Fabric { name: if s.pile > 0.0 { "Main fur" } else { "Main fabric" }.into(), color: s.color, pile: s.pile, sheet: 0.0 });
    g.panels = left.clone();
    g.panels.extend(left.iter().map(|p| p.mirrored(p.name.replace(" L", " R"))));
    // where front, back and sleeve of the left (0) and right (1) side are
    let half_n = left.len();
    let (pf, pb, ps) = (|k: usize| k * half_n, |k: usize| k * half_n + 1, |k: usize| k * half_n + if legs { 2 } else { 0 });
    let collar = if body { neck_tube(form, s, [&neck_f, &neck_b]) } else { None };
    let (mut fl, mut bl, mut sl) = (None, None, None);
    if legs {
        (fl, bl) = (Some(&left[0]), Some(&left[1]));
    }
    if arms {
        sl = left.last();
    }
    let top_r = rows - 1;
    let eref = |panel: usize, idx: Vec<usize>| EdgeRef { panel, idx };
    let mut rim = OpenEdge { name: if body { "Neckline" } else { "Waistline" }.into(), parts: vec![] };
    for (k, sd) in ["L", "R"].into_iter().enumerate() {
        let mut seam = |name: String, a: EdgeRef, b: EdgeRef| g.seams.push(Seam { name, a, b });
        if let (Some(fl), Some(bl)) = (fl, bl) {
            seam(format!("Side seam {sd}"), eref(pf(k), fl.col(CC, 0, n_up)), eref(pb(k), bl.col(CC, 0, n_up)));
            seam(format!("Inseam {sd}"), eref(pf(k), fl.col(0, 0, n_leg)), eref(pb(k), bl.col(0, 0, n_leg)));
            if let (true, Some(sl)) = (body, sl) {
                seam(format!("Shoulder seam {sd}"), eref(pf(k), fl.row(top_r, N_NECK, CC)), eref(pb(k), bl.row(top_r, N_NECK, CC)));
                seam(format!("Armhole front {sd}"), eref(pf(k), fl.col(CC, n_up, top_r)), eref(ps(k), sl.row(0, 0, NA2)));
                let mut arm_b = bl.col(CC, n_up, top_r);
                arm_b.reverse();
                seam(format!("Armhole back {sd}"), eref(pb(k), arm_b), eref(ps(k), sl.row(0, NA2, 2 * NA2)));
            }
            let end = if body { N_NECK } else { CC };
            rim.parts.push(eref(pf(k), fl.row(top_r, 0, end)));
            rim.parts.push(eref(pb(k), bl.row(top_r, 0, end)));
        }
        if let Some(sl) = sl {
            seam(format!("Sleeve underarm {sd}"), eref(ps(k), sl.col(0, 0, s_rows - 1)), eref(ps(k), sl.col(2 * NA2, 0, s_rows - 1)));
            if !body {
                g.edges.push(OpenEdge { name: format!("Sleeve top {sd}"), parts: vec![eref(ps(k), sl.row(0, 0, 2 * NA2))] });
            }
            g.edges.push(OpenEdge { name: format!("Cuff {sd}"), parts: vec![eref(ps(k), sl.row(s_rows - 1, 0, 2 * NA2))] });
        }
        if let (Some(fl), Some(bl)) = (fl, bl) {
            g.edges.push(OpenEdge { name: format!("{} {sd}", if s.calves { "Ankle" } else { "Below knee" }), parts: vec![eref(pf(k), fl.row(0, 0, CC)), eref(pb(k), bl.row(0, 0, CC))] });
        }
    }
    let zip = |on: bool, n: &str| if on { format!("{n} (zip)") } else { n.to_string() };
    if let (Some(fl), Some(bl)) = (fl, bl) {
        g.seams.push(Seam { name: zip(s.closure == Closure::Front, "Center front"), a: eref(pf(0), fl.col(0, n_leg, top_r)), b: eref(pf(1), fl.col(0, n_leg, top_r)) });
        let bname = zip(s.closure == Closure::Back, "Center back");
        if sewn {
            g.seams.push(Seam { name: "Center back seat".into(), a: eref(pb(0), bl.col(0, n_leg, h0)), b: eref(pb(1), bl.col(0, n_leg, h0)) });
            g.seams.push(Seam { name: bname, a: eref(pb(0), bl.col(0, h1, top_r)), b: eref(pb(1), bl.col(0, h1, top_r)) });
        } else {
            g.seams.push(Seam { name: bname, a: eref(pb(0), bl.col(0, n_leg, top_r)), b: eref(pb(1), bl.col(0, n_leg, top_r)) });
        }
    }

    // --- the tube around the neck, sewn to all four body pieces ---
    let neck_piece = g.panels.len();
    if let (Some(c), Some(fl), Some(bl)) = (&collar, fl, bl) {
        // columns 0 to 4N: from the opening over the left side, the far side and back over the right
        let front_first = s.closure == Closure::Front;
        const N: usize = N_NECK;
        for (k, sd, from) in [(0usize, "L", 0usize), (1, "R", 2 * N)] {
            for near in [true, false] {
                // `near` = the quarter beside the opening on this side
                let front = near == front_first;
                let q = if (k == 0) == near { from } else { from + N };
                let (panel, src) = if front { (pf(k), fl) } else { (pb(k), bl) };
                // body columns run from the centre line outwards
                let out = (k == 0) == near;
                let cols_: Vec<usize> = if out { (q..=q + N).collect() } else { (q..=q + N).rev().collect() };
                g.seams.push(Seam { name: format!("Neck seam {sd}"), a: eref(panel, src.row(top_r, 0, N)), b: eref(neck_piece, cols_) });
            }
        }
        let top = c.rows - 1;
        g.seams.push(Seam { name: zip(s.closure != Closure::None, if front_first { "Neck tube front" } else { "Neck tube back" }), a: eref(neck_piece, c.col(0, 0, top)), b: eref(neck_piece, c.col(4 * N, 0, top)) });
        rim = OpenEdge { name: "Neck tube top".into(), parts: vec![eref(neck_piece, c.row(top, 0, 4 * N))] };
        g.panels.push(c.clone());
    }
    if legs {
        g.edges.insert(0, rim);
    }

    g.orient(b);

    // --- markings: cut along the net's own lines, so the new seams are smooth ---
    let fabric = |g: &mut Garment, name: &str, color: [f32; 3]| -> usize {
        g.fabrics.push(Fabric { name: name.into(), color, pile: s.pile, sheet: 0.0 });
        g.fabrics.len() - 1
    };
    let sock_end = s.marks_end(b);
    let (socks, gloves, chest) = (sock_end.is_some(), s.gloves && arms, s.belly && legs);
    let same = socks && gloves && s.mark_color == s.sock_color;
    let arm_marks = gloves.then(|| fabric(&mut g, if same { "Markings" } else { "Arm markings" }, s.mark_color));
    let leg_marks = if same { arm_marks } else { socks.then(|| fabric(&mut g, "Leg markings", s.sock_color)) };
    let belly = if chest { Some(fabric(&mut g, "Belly", s.belly_color)) } else { None };
    let sock_r = ((sock_end.map_or(s.sock_len, |y| (y - y_hem) / (lm.crotch - y_hem)) * n_leg as f32) as usize).clamp(2, n_leg - 2);
    let glove_r = (((1.0 - s.glove_len) * (s_rows - 1) as f32) as usize).clamp(3, s_rows - 3);
    for (k, sd) in ["L", "R"].into_iter().enumerate() {
        for (pi, part) in if legs { vec![(pf(k), "front"), (pb(k), "back")] } else { vec![] } {
            let q = &g.panels[pi];
            // one label per face, in the order the grid made them
            let mut labels = Vec::with_capacity(q.faces.len());
            for f in &q.faces {
                let m = *f.iter().min().unwrap() as usize;
                let (r, c) = (m / cols, m % cols);
                labels.push(if socks && r < sock_r {
                    1u8
                } else if chest && part == "front" && r >= b_low && c < bc {
                    2
                } else {
                    0
                });
            }
            let mut parts = vec![];
            if let Some(m) = leg_marks {
                parts.push((1u8, format!("Sock {part} {sd}"), m, format!("Sock seam {sd}")));
            }
            if let Some(m) = belly {
                parts.push((2u8, format!("Belly {sd}"), m, format!("Belly seam {sd}")));
            }
            g.split_panel(pi, &labels, &parts);
        }
        if let Some(m) = arm_marks {
            let labels: Vec<u8> = g.panels[ps(k)].faces.iter().map(|f| u8::from(*f.iter().min().unwrap() as usize / s_cols >= glove_r)).collect();
            g.split_panel(ps(k), &labels, &[(1, format!("Glove {sd}"), m, format!("Glove seam {sd}"))]);
        }
    }
    // the belly's colour goes on up the throat
    if let (Some(c), Some(m)) = (&collar, belly) {
        let front_first = s.closure == Closure::Front;
        let labels: Vec<u8> = g.panels[neck_piece]
            .faces
            .iter()
            .map(|f| {
                let c = *f.iter().min().unwrap() as usize % c.cols;
                // faces away from the centre front, and whether it is the left side
                let (away, left) = if front_first { (c.min(4 * N_NECK - 1 - c), c < 2 * N_NECK) } else { (if c < 2 * N_NECK { 2 * N_NECK - 1 - c } else { c - 2 * N_NECK }, false) };
                // without the throat, a tube that opens at the back is two pieces
                if away >= bc { if front_first || c < 2 * N_NECK { 0 } else { 3 } } else if front_first && left { 1 } else { 2 }
            })
            .collect();
        let part = |l: u8, n: &str| (l, n.to_string(), m, "Throat seam".to_string());
        g.split_panel(neck_piece, &labels, &if front_first { vec![part(1, "Throat L"), part(2, "Throat R")] } else { vec![part(2, "Throat"), (3, "Neck tube R".into(), 0, String::new())] });
        if !front_first && labels.contains(&0) {
            g.panels[neck_piece].name = "Neck tube L".into();
        }
    }
    if chest && s.closure != Closure::Front {
        let find = |g: &Garment, n: &str| g.panels.iter().position(|p| p.name == n);
        if let (Some(a), Some(b)) = (find(&g, "Belly L"), find(&g, "Belly R")) {
            g.merge_panels(a.min(b), a.max(b), "Belly");
        }
    }

    // --- tail ---
    if sewn {
        let rim: Vec<V3> = loop_idx.iter().map(|&i| pos[id_b[i] as usize]).collect();
        let first = g.panels.len();
        let (tl, tr, tail_g) = tail::panels(form, t, &base, &rim, &mut g.fabrics);
        g.panels.push(tl);
        g.panels.push(tr);
        let n = rim.len();
        for (k, sd) in ["L", "R"].into_iter().enumerate() {
            let (side, bk) = (first + k, pb(k));
            // the loop's points inside the back piece; the piece may have been cut up since
            let ids: Vec<usize> = loop_idx.iter().map(|&i| nearest(&g.panels[bk], if k == 0 { pos[id_b[i] as usize] } else { pos[id_b[i] as usize].mirror_x() })).collect();
            g.seams.push(Seam { name: format!("Tail base {sd}"), a: eref(bk, ids), b: eref(side, (0..n).collect()) });
        }
        tail_g.finish(&mut g, first);
    }
    g
}

/// A tube from the neckline up the neck: one piece, open where the zip is. Its columns start at
/// the opening and go over the left side first. `neck` = left half of the neckline, front and back,
/// each from its centre to the shoulder.
fn neck_tube(form: &Form, s: &SuitParams, neck: [&[V3]; 2]) -> Option<Panel> {
    let b = form.body;
    let high = s.collar.min(neck_room(b));
    if high < 0.8 {
        return None;
    }
    let rows = ((high / 1.6).round() as usize).clamp(2, 14) + 1;
    let zc = |y: f32| b.ring_at(y).zc;
    // around the neck, and past the top of thick shoulder pads
    let neck_at = |o: V3, d: V3| {
        let t = exit_ray(&|p| form.dist(p, TORSO | HEAD), o, d, 0.3, 30.0);
        t.max(exit_ray(&|p| form.dist(p, TORSO | HEAD | ARM), o, d, 0.3, 30.0).min(t + 2.5))
    };
    // left half from the front centre to the back centre
    let edge: Vec<V3> = neck[0].iter().chain(neck[1].iter().rev().skip(1)).copied().collect();
    let half = edge.len();
    let mut p: Vec<V3> = par_map(rows * half, 16, |i| {
        let (r, c) = (i / half, i % half);
        let e = edge[c];
        if r == 0 {
            return e;
        }
        let v = r as f32 / (rows - 1) as f32;
        let y = e.y + high * v;
        let o = v3(0.0, y, zc(y));
        let q = e - v3(0.0, e.y, zc(e.y));
        let d = v3(q.x, 0.0, q.z).norm();
        let off = lerp(0.4, 0.4 + s.collar_ease / TAU, smoothstep(0.0, 0.6, v));
        o + d * (neck_at(o, d) + off)
    });
    // cloth does not follow every cord of the neck
    for _ in 0..6 {
        let old = p.clone();
        for r in 1..rows {
            for c in 0..half {
                let at = |r: usize, c: isize| {
                    // beyond the centre lines the other half mirrors this one
                    let m = half as isize - 1;
                    let i = if c < 0 { -c } else if c > m { 2 * m - c } else { c };
                    let q = old[r * half + i as usize];
                    if c < 0 || c > m { q.mirror_x() } else { q }
                };
                let c = c as isize;
                let side = (at(r, c - 1) + at(r, c + 1)) * 0.5;
                let q = &mut p[r * half + c as usize];
                let y = q.y;
                *q = q.lerp(side, 0.5);
                q.y = y;
                let o = v3(0.0, y, zc(y));
                let d = v3(q.x, 0.0, q.z - o.z);
                let least = neck_at(o, d.norm()) + 0.35;
                if d.len() < least {
                    *q = o + d.norm() * least;
                }
            }
        }
    }
    for r in 0..rows {
        p[r * half].x = 0.0;
        p[r * half + half - 1].x = 0.0;
    }
    let cols = 2 * half - 1;
    let front_first = s.closure == Closure::Front;
    let all = (0..rows * cols)
        .map(|i| {
            let (r, c) = (i / cols, i % cols);
            let k = if c < half { c } else { 2 * (half - 1) - c };
            let q = p[r * half + if front_first { k } else { half - 1 - k }];
            if c < half { q } else { q.mirror_x() }
        })
        .collect();
    let mut t = Panel::grid("Neck tube", rows, cols, all, |_, _| false);
    t.flow_rows(true);
    Some(t)
}

fn nearest(p: &Panel, v: V3) -> usize {
    (0..p.p.len()).min_by(|&a, &b| (p.p[a] - v).len().total_cmp(&(p.p[b] - v).len())).unwrap_or(0)
}
