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
use crate::measure::{BodyBase, Measurements, SIZES};
use crate::nest::{self, Effort, Pose, Shape, Turns};
use crate::paws::{self, CALF_MOST, CLAW_LONG, Claws, FeetPaws, FootColors, StyleShape, FootStyle, HandColors, HandPaws, HandStyle, PawParams, Sole, Worn};
use crate::render::Strand;
use crate::suit::{Boots, Chest, Closure, Cover, Form, HOCK_HIGH, HOCK_OUT, Make, PadGroup, Pads, PadsOn, SuitParams, build_suit};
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
    pub paws: PawParams,
    #[serde(deserialize_with = "or_nothing", skip_serializing_if = "Kept::is_empty")]
    pub kept: Kept,
}

/// What was taken off or changed for something else, as it was then: put on again, it comes back
/// like that. (What is worn is not in here.)
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    tops: Vec<TopParams>,
    suits: Vec<(TopStyle, SuitParams)>,
    bottoms: Vec<BottomParams>,
    /// The one that was worn last is the last one.
    tails: Vec<TailParams>,
    /// Hand paws and feet paws keep everything themselves; whether they were on before.
    hands: bool,
    feet: bool,
    shapes: Vec<StyleShape>,
    /// Which pads of the legs were on, thighs and calves, when not both.
    legs: Option<(bool, bool)>,
    /// Colors of the right paws.
    pub right_hand: Option<HandColors>,
    pub right_foot: Option<FootColors>,
    /// Belt loops of the tail.
    pub loops: Option<u32>,
}

impl Kept {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Take out the last one that fits.
fn take<T>(from: &mut Vec<T>, fits: impl Fn(&T) -> bool) -> Option<T> {
    from.iter().rposition(fits).map(|i| from.remove(i))
}

/// Put it at the end, in the place of the one that fits.
fn stow<T>(to: &mut Vec<T>, it: T, fits: impl Fn(&T) -> bool) {
    to.retain(|x| !fits(x));
    to.push(it);
}

/// The bare avatar.
impl Default for State {
    fn default() -> Self {
        State { m: Measurements::female(), top: TopParams::preset(TopStyle::None), bottom: BottomParams::preset(BottomStyle::None), suit: SuitParams::default(), tail: TailParams::default(), paws: PawParams::default(), kept: Kept::default() }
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

fn or_nothing<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    lenient(d).map(Option::unwrap_or_default)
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
        if let Some(s) = find(SIZES.iter().enumerate(), |s| s.1.to_string(), &a.size) {
            st.m = Measurements::sized(st.m.base, s.0);
        }
        if let Some(s) = find(TopStyle::ALL, |s| s.key().into(), &a.top) {
            st.pick_top(s);
        }
        if let Some(s) = find(BottomStyle::ALL, |s| s.key().into(), &a.bottom) {
            st.pick_bottom(s);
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
            st.set_digi(true);
        }
        st.suit.digi |= st.suit.on.thighs || st.suit.on.calves;
        st.suit.padded |= st.suit.on != PadsOn::default();
        for (list, hand) in [(&a.hands, true), (&a.feet, false)] {
            let Some(list) = list else { continue };
            if hand { st.put_on_hands(true) } else { st.put_on_feet(true) }
            for w in list.split(',').map(str::trim) {
                if !hand && w == "calf" {
                    st.fill_calf(true, 60.0);
                    continue;
                }
                if let (false, Some(s)) = (hand, FootStyle::ALL.into_iter().find(|s| s.key() == w)) {
                    st.pick_foot(s);
                    continue;
                }
                let (h, f) = (&mut st.paws.hands, &mut st.paws.feet);
                if let Some((k, v)) = w.split_once('=') {
                    let cm = v.trim().parse::<f32>().unwrap_or(0.0).max(0.0);
                    let rgb = u32::from_str_radix(v.trim(), 16).unwrap_or(0xffffff);
                    let rgb = [rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255].map(|c| c as f32 / 255.0);
                    match (k.trim(), hand) {
                        ("claw", true) => h.claw_len = cm.clamp(*CLAW_LONG.start(), *CLAW_LONG.end()),
                        ("claw", false) => f.claw_len = cm.clamp(*CLAW_LONG.start(), *CLAW_LONG.end()),
                        ("pointed", true) => h.claw_tip = (cm / 100.0).min(1.0),
                        ("pointed", false) => f.claw_tip = (cm / 100.0).min(1.0),
                        ("filling", true) => (h.stuff, h.back) = (cm.min(3.0), (cm * 0.7).min(2.6)),
                        ("longer", true) => h.longer = cm.min(4.0),
                        ("right", true) => h.right = Some(HandColors { fur: rgb, ..h.colors() }),
                        ("right", false) => f.right = Some(FootColors { fur: rgb, ..f.colors() }),
                        _ => eprintln!("There is no \"{k}\" for {} paws.", if hand { "hand" } else { "feet" }),
                    }
                    continue;
                }
                match (w, hand) {
                    ("sewn", true) => h.worn = Worn::Sewn,
                    ("sewn", false) => f.worn = Worn::Sewn,
                    ("slits", true) => h.finger_slits = true,
                    ("wrist", true) => h.wrist_slit = true,
                    ("one-piece", true) => h.own_cuff = false,
                    ("no-claws", true) => h.claws = Claws::None,
                    ("claws", false) => f.claws = Claws::Sewn,
                    ("print", true) => h.claws = Claws::Print,
                    ("print", false) => f.claws = Claws::Print,
                    ("hard", true) => h.hard = true,
                    ("hard", false) => f.hard = true,
                    ("no-pads", true) => h.pads = false,
                    ("no-pads", false) => f.pads = false,
                    ("no-lining", true) => h.lining = false,
                    ("no-lining", false) => f.lining = false,
                    ("foam", false) => f.sole = Sole::Foam,
                    ("three", false) => f.toes = 3,
                    _ if hand && HandStyle::ALL.iter().any(|s| s.key() == w) => h.style = HandStyle::ALL.into_iter().find(|s| s.key() == w).unwrap_or_default(),
                    ("", _) => {}
                    _ => eprintln!("There is no \"{w}\" for {} paws.", if hand { "hand" } else { "feet" }),
                }
            }
        }
        st
    }

    /// Switch the top. One that was worn before comes back as it was. A new suit brings a tail and
    /// an open pose. Says what else changed.
    pub fn pick_top(&mut self, s: TopStyle) -> Option<String> {
        let old = self.top.style;
        if old.is_suit() {
            stow(&mut self.kept.suits, (old, self.suit.clone()), |k| k.0 == old);
        } else if old != TopStyle::None {
            stow(&mut self.kept.tops, self.top.clone(), |k| k.style == old);
        }
        self.top = take(&mut self.kept.tops, |k| k.style == s).unwrap_or(TopParams::preset(s));
        if !s.is_suit() {
            return None;
        }
        let before = take(&mut self.kept.suits, |k| k.0 == s).map(|k| k.1);
        let new = before.is_none();
        let had = self.suit.color;
        // how the filling is made is one choice for everything
        self.suit = SuitParams { filling: self.suit.filling, ..before.unwrap_or_else(|| SuitParams { chest: Chest::usual(self.m.base), padded: false, ..SuitParams::preset(s) }) };
        let mut said = Vec::new();
        if s == TopStyle::Fursuit {
            if new && self.tail.style == TailStyle::None {
                self.put_on_tail(true);
                said.push("added a tail");
            }
        }
        // a tail in the color of the suit goes along with it, and one with a color of its own stays
        if old.is_suit() && self.tail.color == had || new && self.tail.color == TailParams::preset(self.tail.style).color {
            self.tail.color = self.suit.color;
        }
        if s == TopStyle::Fursuit && new {
            self.tail.belt = false;
            if self.m.arm_angle < 45.0 || self.m.leg_angle < 7.0 {
                self.m.arm_angle = self.m.arm_angle.max(45.0);
                self.m.leg_angle = self.m.leg_angle.max(7.0);
                said.push("opened the pose so the padding has room");
            }
        }
        let extra = if said.is_empty() { String::new() } else { format!(" Also {}.", said.join(" and ")) };
        Some(format!("{} on{}; it covers the legs, so the bottom is left out.{extra}", s.label(), if new { "" } else { " as it was before" }))
    }

    pub fn pick_bottom(&mut self, s: BottomStyle) {
        let old = self.bottom.style;
        if old != BottomStyle::None {
            stow(&mut self.kept.bottoms, self.bottom.clone(), |k| k.style == old);
        }
        self.bottom = take(&mut self.kept.bottoms, |k| k.style == s).unwrap_or(BottomParams::preset(s));
    }

    /// Another style of tail, or none. The color and how it is worn go over to the next style, and
    /// each style keeps its shape. One that was taken off comes back as it was.
    pub fn pick_tail(&mut self, s: TailStyle) {
        let old = self.tail.clone();
        if s == old.style {
            return;
        }
        let worn = old.style != TailStyle::None;
        if worn {
            stow(&mut self.kept.tails, old.clone(), |k| k.style == old.style);
        }
        let before = take(&mut self.kept.tails, |k| k.style == s);
        let new = before.is_none();
        self.tail = before.unwrap_or(TailParams::preset(s));
        if new || worn {
            self.tail = TailParams { belt: old.belt, empty: old.empty, cap: old.cap, loops: old.loops, belt_width: old.belt_width, ..self.tail.clone() };
        }
        let suit = self.top.style.is_suit();
        if worn {
            self.tail.color = old.color;
        } else if new && suit {
            self.tail.color = self.suit.color;
        }
        if new && suit && self.suit.pile == 0.0 {
            self.tail.pile = 0.0;
        }
    }

    /// The tail that was worn last, or a first one.
    pub fn put_on_tail(&mut self, on: bool) {
        let last = self.kept.tails.last().map_or(TailStyle::Wolf, |k| k.style);
        self.pick_tail(if on { last } else { TailStyle::None });
    }

    /// The main color of the suit is that of its tail too.
    pub fn color_tail(&mut self) {
        self.tail.color = self.suit.color;
        self.kept.tails.iter_mut().for_each(|k| k.color = self.suit.color);
    }

    /// New paws come in the colours of the suit. Those that were on before stay as they were.
    pub fn put_on_hands(&mut self, on: bool) {
        let (s, h, d) = (&self.suit, &mut self.paws.hands, HandPaws::default());
        let new = !h.on && !self.kept.hands && (h.color, h.cuff_color) == (d.color, d.cuff_color);
        if on && new && self.top.style.is_suit() {
            h.cuff_color = s.color;
            h.color = if s.gloves { s.mark_color } else { s.color };
        }
        self.kept.hands = !on && (h.on || self.kept.hands);
        h.on = on;
    }

    pub fn put_on_feet(&mut self, on: bool) {
        let (s, f) = (&self.suit, &mut self.paws.feet);
        let new = !f.on && !self.kept.feet && f.color == FeetPaws::default().color;
        if on && new && self.top.style.is_suit() {
            f.color = if s.socks { s.sock_color } else { s.color };
        }
        self.kept.feet = !on && (f.on || self.kept.feet);
        f.on = on;
    }

    /// Digitigrade legs, with the pads on them that were there before.
    pub fn set_digi(&mut self, on: bool) {
        let s = &mut self.suit;
        let had = (s.on.thighs, s.on.calves);
        s.set_digi(on);
        if on {
            (s.on.thighs, s.on.calves) = self.kept.legs.take().unwrap_or((true, true));
        } else {
            self.kept.legs = (had.0 != had.1).then_some(had);
        }
    }

    /// Another body. A chest shape picked by hand stays.
    pub fn usual_chest(&mut self, from: BodyBase, to: BodyBase) {
        for s in self.kept.suits.iter_mut().map(|k| &mut k.1).chain([&mut self.suit]).filter(|s| s.chest == Chest::usual(from)) {
            s.chest = Chest::usual(to);
        }
    }

    /// Whether the suit has a sleeve and a leg that paws can be sewn to.
    pub fn can_sew_hands(&self) -> bool {
        self.top.style.is_suit() && self.suit.covers.arms()
    }
    pub fn can_sew_feet(&self) -> bool {
        self.top.style.is_suit() && self.suit.covers.legs()
    }
    pub fn hands_sewn(&self) -> bool {
        self.paws.hands.worn == Worn::Sewn && self.can_sew_hands()
    }
    pub fn feet_sewn(&self) -> bool {
        self.paws.feet.on && self.paws.feet.worn == Worn::Sewn && self.can_sew_feet()
    }

    /// The calves are filled in the feet paws, so there is nothing for them in the suit.
    pub fn calf_in_paws(&self) -> bool {
        self.paws.feet.on && self.paws.feet.fills_calf()
    }

    /// The suit with the padding that is really in it. Its legs end where feet paws are sewn on.
    pub fn padded_suit(&self) -> SuitParams {
        let mut s = self.suit.clone();
        s.on.calves &= !self.calf_in_paws();
        if self.feet_sewn() {
            let f = &self.paws.feet;
            s.calves = true;
            s.boots = Some(Boots { high: f.high, calf: f.fills_calf().then(|| (f.calf_part(), f.hock_height())) });
        }
        s
    }

    /// A calf in the feet paws starts with the shape that it has in the suit.
    fn take_calf(&mut self) {
        let (s, f) = (&self.suit, &mut self.paws.feet);
        if self.top.style.is_suit() && s.reaches("Calves") && s.padded && s.on.calves {
            f.calf_fill = s.pads.calves.min(CALF_MOST);
            if s.digi {
                (f.hock, f.hock_high) = (s.digi_calf, s.hock);
            }
        }
    }

    /// Another style of feet paws. Each keeps its own shape.
    pub fn pick_foot(&mut self, s: FootStyle) {
        let was = self.paws.feet.shape();
        if s == was.style {
            return;
        }
        self.stow_shape(was);
        if let Some(k) = take(&mut self.kept.shapes, |k| k.style == s) {
            self.paws.feet.set_shape(k);
            return;
        }
        let had = self.paws.feet.fills_calf();
        self.paws.feet.pick(s);
        if self.paws.feet.fills_calf() && !had {
            self.take_calf();
        }
    }

    fn stow_shape(&mut self, was: StyleShape) {
        stow(&mut self.kept.shapes, was, |k| (k.style, k.calf) == (was.style, was.calf));
    }

    /// Fill the calves in the feet paws, or in the suit again, for a style that can have both.
    /// `most`: how high the paws can be.
    pub fn fill_calf(&mut self, in_paws: bool, most: f32) {
        if self.paws.feet.calf == in_paws || !self.paws.feet.may_fill_calf() {
            return;
        }
        let was = self.paws.feet.shape();
        self.stow_shape(was);
        let before = take(&mut self.kept.shapes, |k| (k.style, k.calf) == (was.style, in_paws));
        if in_paws && before.is_none() {
            self.take_calf();
        }
        let f = &mut self.paws.feet;
        if let Some(k) = before {
            f.set_shape(k);
        } else if in_paws {
            f.high = most;
            f.calf = true;
        } else {
            f.calf = false;
            f.pick(f.style);
        }
        // the front is the same with and without a calf
        (f.stuff, f.groove, f.around, f.pad_stuff) = (was.stuff, was.groove, was.around, was.pad_stuff);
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
            old_paws(&mut v["project"]);
            v.pointer_mut("/project/suit").map(update_suit);
            for k in v.pointer_mut("/project/kept/suits").and_then(|k| k.as_array_mut()).into_iter().flatten() {
                k.get_mut(1).map(update_suit);
            }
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

/// Paws were once switches of the suit.
fn old_paws(p: &mut serde_json::Value) {
    if p.get("paws").is_none() {
        let on = |k: &str| p.pointer(k).and_then(|v| v.as_bool()) == Some(true);
        let (hands, feet) = (on("/suit/handpaws"), on("/suit/feetpaws"));
        let color = p.pointer("/suit/color").cloned();
        p["paws"] = serde_json::json!({ "hands": { "on": hands }, "feet": { "on": feet } });
        if let Some(c) = color {
            for k in ["/paws/hands", "/paws/feet"] {
                p.pointer_mut(k).unwrap()["color"] = c.clone();
            }
            p["paws"]["hands"]["cuff_color"] = c;
        }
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
    /// where the cloth is cut open
    pub slits: Vec<Slit>,
    pub hair: Vec<Strand>,
}

pub struct Slit {
    pub pts: Vec<V3>,
    /// on dark cloth the line has to be light
    pub dark: bool,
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
    /// Thickness of a sheet of foam (cm), or 0.
    pub sheet: f32,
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
            match out.iter_mut().find(|y| y.color == f.color && y.pile == f.pile && y.sheet == f.sheet) {
                Some(y) => y.pieces.push(piece),
                None => out.push(Yardage {
                    name: if taken { format!("{} {}", g.name, f.name.to_lowercase()) } else { f.name.clone() },
                    color: f.color,
                    pile: f.pile,
                    sheet: f.sheet,
                    pieces: vec![piece],
                    metres: 0.0,
                    filled: 0.0,
                    lay: lay.unwrap_or(if f.sheet > 0.0 { Lay { apart: APART, ..Lay::FOAM } } else if f.pile > 0.0 { Lay::FUR } else { Lay::CLOTH }),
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
                let f = flats[l.garment][l.panel].as_ref()?;
                let line = |wide: f32| -> Vec<[f64; 2]> { f.cut_line(wide).iter().rev().map(|q| [q[0], -q[1]]).collect() };
                let area = nest::signed_area(&line(edge));
                // (the wide room around foam has to hold at its sharp corners as well)
                let (line, gap) = if edge > 0.0 { (line(edge), self.lay.apart) } else { (line(self.lay.apart * 0.5), 0.0) };
                let shape = Shape::new(&[line], gap as f64, Turns::Only(turns.clone()));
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
    /// Claws and hooves to print, with their colours.
    pub hard: Vec<foam::Solid>,
    pub hard_mesh: Mesh,
    /// Height of the floor: thick soles stand on it, not the bare feet.
    pub ground: f32,
    pub fit: Vec<FitRow>,
    /// The flat pattern pieces, by garment and panel (none in a draft).
    pub flats: Vec<Vec<Option<Flat>>>,
    pub yardage: Vec<Yardage>,
    pub warnings: Vec<String>,
    /// The avatar and its tapes as they are shown, and what moves them inside hand paws.
    pub skin: Mesh,
    pub tapes: Vec<(&'static str, Vec<V3>)>,
    fingers: Option<Fingers>,
}

/// Something in the view that moves with a finger: what it is, and where while the hand is open.
struct Move {
    what: Moved,
    p: V3,
    n: V3,
    along: paws::Along,
    right: bool,
}

/// A point of the avatar, of a claw or hoof, or of a tape on it (which, point); of a garment's
/// view a point of its cloth, of a seam or a slit (which, point), or a hair (all three of its
/// points).
enum Moved {
    Skin(u32),
    Hard(u32),
    Tape(u32, u32),
    Cloth(u32, u32),
    Seam(u32, u32, u32),
    Slit(u32, u32, u32),
    Hair(u32, u32, u8),
}

impl Moved {
    fn on_body(&self) -> bool {
        matches!(self, Moved::Skin(_) | Moved::Tape(..))
    }
}

/// The hands as they are shown: all that moves with the fingers, and how far they are open.
pub struct Fingers {
    /// of the paw, and of the client's hand
    hinges: [paws::Hinges; 2],
    moves: Vec<Move>,
    open: f32,
}

impl Fingers {
    fn new(hinges: [paws::Hinges; 2], person: &Person, hard: &Mesh, garments: &[Garment], views: &[View]) -> Fingers {
        // what is in a paw or on it, and claws, which stand far out
        const NEAR: f32 = 1.8;
        const CLAW: f32 = 7.0;
        // (only a small part of all points is near a hand)
        let h = person.body.hand_frame;
        let mut all: Vec<(Moved, V3, V3, V3, f32)> = Vec::new();
        // `at`: the place that says which finger it belongs to
        let mut put = |what: Moved, p: V3, n: V3, at: V3, far: f32| {
            let q = v3(at.x.abs(), at.y, at.z) - h.o;
            if q.dot(h.dir) > -2.0 && q.dot(h.up) > -8.0 && q.dot(q) < 45.0 * 45.0 {
                all.push((what, p, n, at, far));
            }
        };
        let none = V3::default();
        for (m, what, far) in [(&person.mesh, Moved::Skin as fn(u32) -> Moved, NEAR), (hard, Moved::Hard, CLAW)] {
            m.pos.iter().zip(&m.nrm).enumerate().for_each(|(i, (p, n))| put(what(i as u32), *p, *n, *p, far));
        }
        for (k, t) in person.tapes.iter().enumerate() {
            t.1.iter().enumerate().for_each(|(i, p)| put(Moved::Tape(k as u32, i as u32), *p, none, *p, NEAR));
        }
        for (k, (g, v)) in garments.iter().zip(views).enumerate() {
            let k = k as u32;
            let far = |panel: usize| if g.panels[panel].name.contains(" claw") { CLAW } else { NEAR };
            let which = g.panels.iter().enumerate().flat_map(|(i, p)| std::iter::repeat_n(far(i), p.p.len()));
            v.mesh.pos.iter().zip(&v.mesh.nrm).zip(which).enumerate().for_each(|(i, ((p, n), far))| put(Moved::Cloth(k, i as u32), *p, *n, *p, far));
            for (j, (s, t)) in v.seams.iter().zip(&g.seams).enumerate() {
                s.pts.iter().enumerate().for_each(|(i, p)| put(Moved::Seam(k, j as u32, i as u32), *p, none, *p, far(t.a.panel)));
            }
            for (j, s) in v.slits.iter().enumerate() {
                s.pts.iter().enumerate().for_each(|(i, p)| put(Moved::Slit(k, j as u32, i as u32), *p, none, *p, NEAR));
            }
            for (i, h) in v.hair.iter().enumerate() {
                h.p.iter().enumerate().for_each(|(j, p)| put(Moved::Hair(k, i as u32, j as u8), *p, h.n, h.p[0], NEAR));
            }
        }
        let along = crate::field::par_map(all.len(), 512, |i| {
            let (at, far) = (all[i].3, all[i].4);
            hinges[all[i].0.on_body() as usize].along(v3(at.x.abs(), at.y, at.z), far)
        });
        let side = |v: V3, right: bool| if right { v.mirror_x() } else { v };
        let moves = all.into_iter().zip(along).filter_map(|((what, p, n, ..), a)| a.map(|along| Move { what, p: side(p, p.x < 0.0), n: side(n, p.x < 0.0), along, right: p.x < 0.0 })).collect();
        Fingers { hinges, moves, open: 1.0 }
    }
}

impl Built {
    /// Show the hands more or less open: 1 = as wide as the paws are cut, 0 = fingers together.
    /// Pattern and measurements stay as they are.
    pub fn open_hands(&mut self, open: f32) {
        let Some(f) = self.fingers.as_mut().filter(|f| f.open != open) else { return };
        f.open = open;
        let to = crate::field::par_map(f.moves.len(), 512, |i| {
            let m = &f.moves[i];
            let (p, n) = f.hinges[m.what.on_body() as usize].close(&m.along, open, m.p, m.n);
            if m.right { (p.mirror_x(), n.mirror_x()) } else { (p, n) }
        });
        for (m, (p, n)) in f.moves.iter().zip(to) {
            match m.what {
                Moved::Skin(i) => (self.skin.pos[i as usize], self.skin.nrm[i as usize]) = (p, n),
                Moved::Hard(i) => (self.hard_mesh.pos[i as usize], self.hard_mesh.nrm[i as usize]) = (p, n),
                Moved::Tape(k, i) => self.tapes[k as usize].1[i as usize] = p,
                Moved::Cloth(k, i) => {
                    let v = &mut self.views[k as usize].mesh;
                    (v.pos[i as usize], v.nrm[i as usize]) = (p, n);
                }
                Moved::Seam(k, j, i) => self.views[k as usize].seams[j as usize].pts[i as usize] = p,
                Moved::Slit(k, j, i) => self.views[k as usize].slits[j as usize].pts[i as usize] = p,
                Moved::Hair(k, i, j) => {
                    let h = &mut self.views[k as usize].hair[i as usize];
                    (h.p[j as usize], h.n) = (p, n);
                }
            }
        }
    }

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
    let middle = h.fingers[1];
    let joint = middle[1];
    let along = (middle[2] - middle[0]).norm();
    let ring_at = |c: V3, dir: V3, r: f32| -> Vec<V3> {
        let up = (h.up - dir * h.up.dot(dir)).norm();
        let side = dir.cross(up);
        (0..=24).map(|i| (TAU * i as f32 / 24.0).sin_cos()).map(|(s, k)| c + up * (r * k) + side * (r * s)).collect()
    };
    // over the knuckles and the root of the thumb
    let tucked: Vec<V3> = {
        let c = h.o + h.dir * (h.knuckles * 0.72) + h.wide * (0.12 * h.len);
        let d = h.dir.lerp(h.wide, 0.12).norm();
        let side = (h.wide - d * h.wide.dot(d)).norm();
        let l: Vec<V3> = (0..48).map(|i| (TAU * i as f32 / 48.0).sin_cos()).map(|(s, k)| side * k + h.up * s).map(|w| c + w * exit_ray(&|q| b.parts(q, body::HAND), c, w, 0.2, 9.0)).collect();
        off(l, 0.2)
    };
    let [across, ball, instep, heel] = b.foot_tapes();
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
        ("finger_girth", ring_at(joint, along, h.finger_r + 0.2)),
        ("hand_tucked", tucked),
        ("foot_width", across.iter().map(|p| *p + v3(0.0, 0.3, 0.0)).collect()),
        ("foot_girth", off(ball, 0.2)),
        ("instep", off(instep, 0.2)),
        ("heel_girth", off(heel, 0.2)),
        ("foot_length", vec![foot - toes * (0.255 * b.m.foot_length) + v3(0.0, 0.3, 0.0), foot + toes * (0.74 * b.m.foot_length) + v3(0.0, 0.3, 0.0)]),
    ]
}

/// Build everything. `draft` is quicker and coarser, for while a slider moves.
pub fn build(st: &State, draft: bool, last: Option<&Arc<Person>>) -> Built {
    let mut st = st.clone();
    st.m.sanitize();
    // inside a paw the fingers are apart
    let mut m = st.m.clone();
    if st.paws.hands.on {
        m.splay = st.paws.hands.splay(&m);
    }
    let person = match last {
        Some(p) if p.m == m && (p.draft == draft || !p.draft) => p.clone(),
        _ => Arc::new(Person::new(&m, draft)),
    };
    let b = &person.body;
    let suit = st.padded_suit();
    let form = Form::new(b, &if st.top.style.is_suit() { suit.clone() } else { SuitParams::preset(TopStyle::Spandex) });
    let mut garments = Vec::new();
    if st.top.style.is_suit() {
        garments.push(build_suit(&form, st.top.style, &suit, &st.tail));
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
    let worn = paws::dress(&form, &st, &mut garments, draft);
    let core = (st.tail.style != TailStyle::None && !st.tail.empty).then(|| tail::core(&form, &st.tail, st.tail_sewn_in(), if st.tail_sewn_in() { off + 0.25 } else { off }));
    let views: Vec<View> = garments.iter().map(|g| make_view(g, if draft { 25_000 } else { 90_000 })).collect();
    let fit = fit_rows(&st, b, &form, &garments);
    let warnings = warnings(&st, b, &form, &fit);
    // while something is dragged, a guess of the flat sizes is enough
    let (flats, padding): (Vec<Vec<Option<Flat>>>, Padding) = if draft {
        (garments.iter().map(|g| vec![None; g.panels.len()]).collect(), foam::build_padding(&form, &suit, core.as_ref(), worn.feet.as_ref(), true))
    } else {
        std::thread::scope(|s| {
            let padding = s.spawn(|| foam::build_padding(&form, &suit, core.as_ref(), worn.feet.as_ref(), false));
            (garments.iter().map(|g| flat::unfold_all(&g.panels)).collect(), padding.join().unwrap_or_default())
        })
    };
    let yardage = lay_all(&garments, &flats, None);
    let pads_mesh = padding.view().to_mesh(|_| FOAM);
    let litres = padding.litres();
    let ground = paws::ground(&garments, &worn.hard);
    let mut hard_mesh = Mesh::default();
    for (s, c) in worn.hard.iter().zip(&worn.colors) {
        hard_mesh.add(&s.mesh.to_mesh(|_| *c));
    }
    let fingers = worn.hinges.map(|h| Fingers::new(h, &person, &hard_mesh, &garments, &views));
    let (skin, tapes) = (person.mesh.clone(), person.tapes.clone());
    Built { draft, person: person.clone(), hard: worn.hard, hard_mesh, ground, garments, views, pads_mesh, litres, padding, fit, flats, yardage, warnings, st, skin, tapes, fingers }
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
    let line = |panel: usize, idx: &[usize]| -> Vec<V3> {
        // (in a deep fold the ways out differ from point to point: the line is drawn calm)
        let mut out: Vec<V3> = idx.iter().map(|&i| mesh.nrm[first[panel] + i]).collect();
        for _ in 0..4 {
            out = (0..out.len()).map(|k| (out[k.saturating_sub(1)] + out[k] * 2.0 + out[(k + 1).min(out.len() - 1)]).norm()).collect();
        }
        idx.iter().zip(&out).map(|(&i, n)| mesh.pos[first[panel] + i] + *n * 0.25).collect()
    };
    let seams = g
        .seams
        .iter()
        .map(|s| {
            let pts = line(s.a.panel, &s.a.idx);
            let len = pts.windows(2).map(|p| (p[1] - p[0]).len()).sum();
            SeamView { name: s.name.clone(), pts, len }
        })
        .collect();
    let slits = g
        .slits()
        .into_iter()
        .map(|(panel, idx)| {
            let c = g.fabrics[g.panels[panel].fabric].color;
            Slit { pts: line(panel, idx), dark: c[0] * 0.3 + c[1] * 0.6 + c[2] * 0.1 < 0.25 }
        })
        .collect();
    let hair = fur::strands(g, &mesh, hairs);
    let mut tints: Vec<[f32; 3]> = tints;
    let mut mesh = mesh;
    let slabs = paws::slabs(g);
    tints.extend(&slabs.col);
    mesh.add(&slabs);
    View { mesh, tints, tinted: false, seams, slits, hair }
}

fn fit_rows(st: &State, b: &Body, form: &Form, gs: &[Garment]) -> Vec<FitRow> {
    let lm = &b.lm;
    let plain = SuitParams::preset(TopStyle::Spandex);
    let skin = Form::new(b, &plain);
    let trunk = |n: &str| !paws::is_paw(n) && !["Sleeve", "Glove", "Tail", "Neck", "Throat"].iter().any(|s| n.starts_with(s));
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
    odd(m.hand_tucked < m.hand_girth, "With the thumb tucked in the hand cannot be thinner than around the knuckles. Check both.");
    odd(m.finger_girth > m.hand_girth * 0.42, "The finger girth is big for this hand. Check both.");
    odd(m.foot_girth < m.foot_width * 2.15 || m.foot_girth > m.foot_width * 3.15, "The foot girth does not match the foot width. Check both.");
    odd(m.heel_girth < m.instep * 1.1 || m.heel_girth < m.ankle * 1.1, "Around heel and instep a foot is always wider than at the instep and the ankle. Check them.");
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
