//! The fur palette: every fur and cloth of the outfit, each of them once. A part of the outfit is
//! cut from the usual one for it, or from the one that was picked. So a color is set in one place,
//! and Ferret Pattern gets one fabric for each with all its pieces on it.

use crate::garment::{Fabric, Garment, TopStyle};
use crate::paws::{PawParams, Sole, Worn};
use crate::project::State;
use crate::suit::SuitParams;
use crate::tail::{TailParams, TailStyle};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a part is cut from: one of the palette, by its number. None: the usual one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Pick(pub Option<u32>);

impl<'de> Deserialize<'de> for Pick {
    /// (Projects from before the palette have a color here, see `State::take_colors`.)
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Pick(Value::deserialize(d)?.as_u64().map(|n| n as u32)))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fur {
    pub id: u32,
    /// "" = its usual name
    pub name: String,
    pub color: [f32; 3],
    /// Length of the pile (cm), 0 = a smooth fabric.
    pub pile: f32,
}

// the usual ones
pub const MAIN: u32 = 1;
pub const BELLY: u32 = 2;
pub const MARKS: u32 = 3;
const THIRD: u32 = 4;
pub const PADS: u32 = 5;
const CLAWS: u32 = 6;
const HOOVES: u32 = 7;
const LINING: u32 = 8;
// a bodysuit is not made of fur
const BODY: u32 = 9;
const BODY_BELLY: u32 = 10;
const BODY_MARKS: u32 = 11;
/// Those that are added have numbers from here on.
const OWN: u32 = 100;

const CREAM: [f32; 3] = [0.90, 0.86, 0.78];
const DARK: [f32; 3] = [0.16, 0.15, 0.17];
const USUAL: [(u32, &str, [f32; 3], f32); 11] = [
    (MAIN, "Main", [0.80, 0.42, 0.16], 3.0),
    (BELLY, "Belly", CREAM, 3.0),
    (MARKS, "Marking", DARK, 3.0),
    (THIRD, "Third", [0.55, 0.52, 0.50], 3.0),
    (PADS, "Paw pads", [0.88, 0.55, 0.60], 0.0),
    (CLAWS, "Claws", [0.13, 0.12, 0.13], 0.0),
    (HOOVES, "Hooves", [0.27, 0.19, 0.15], 0.0),
    (LINING, "Lining", [0.30, 0.31, 0.34], 0.0),
    (BODY, "Main", [0.20, 0.42, 0.50], 0.0),
    (BODY_BELLY, "Belly", CREAM, 0.0),
    (BODY_MARKS, "Marking", DARK, 0.0),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    furs: Vec<Fur>,
    /// The number of the next one that is added: a number is never used again.
    next: u32,
}

impl Default for Palette {
    fn default() -> Self {
        Palette { furs: USUAL.iter().map(|&(id, _, color, pile)| Fur { id, name: String::new(), color, pile }).collect(), next: OWN }
    }
}

/// Colors as they are seen: in 256 steps.
fn steps(c: [f32; 3]) -> [i32; 3] {
    c.map(|v| (v * 255.0).round() as i32)
}

impl Fur {
    pub fn smooth(&self) -> bool {
        self.pile < 0.05
    }
    /// Added by hand.
    pub fn own(&self) -> bool {
        self.id >= OWN
    }
    /// What it is called when it has no name of its own.
    pub fn usual_name(&self) -> String {
        let kind = if self.smooth() { "fabric" } else { "fur" };
        match USUAL.iter().find(|u| u.0 == self.id) {
            Some((PADS..=LINING, name, ..)) => name.to_string(),
            Some((_, name, ..)) => format!("{name} {kind}"),
            None => format!("{} {}", if self.smooth() { "Fabric" } else { "Fur" }, self.id + 1 - OWN),
        }
    }
    pub fn label(&self) -> String {
        if self.name.trim().is_empty() { self.usual_name() } else { self.name.trim().to_string() }
    }
    /// The same color and the same pile: that is one fur, to buy and to cut.
    fn is_like(&self, o: &Fur) -> bool {
        steps(self.color) == steps(o.color) && (self.pile - o.pile).abs() < 0.05
    }
}

impl Palette {
    pub fn get(&self, id: u32) -> Option<&Fur> {
        self.furs.iter().find(|f| f.id == id)
    }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Fur> {
        self.furs.iter_mut().find(|f| f.id == id)
    }
    pub fn all(&self) -> &[Fur] {
        &self.furs
    }
    pub fn color(&self, p: Pick) -> [f32; 3] {
        p.0.and_then(|i| self.get(i)).map_or([0.5; 3], |f| f.color)
    }
    pub fn add(&mut self, color: [f32; 3], pile: f32) -> u32 {
        let id = self.next.max(OWN);
        self.next = id + 1;
        self.furs.push(Fur { id, name: String::new(), color, pile });
        id
    }
    /// One in a color that is not there yet.
    pub fn add_new(&mut self) -> u32 {
        const COLORS: [[f32; 3]; 8] = [[0.94, 0.93, 0.91], [0.56, 0.58, 0.62], [0.30, 0.47, 0.72], [0.46, 0.33, 0.62], [0.72, 0.22, 0.24], [0.93, 0.74, 0.30], [0.36, 0.58, 0.40], [0.45, 0.30, 0.20]];
        let free = |c: &&[f32; 3]| self.furs.iter().all(|f| steps(f.color) != steps(**c));
        let color = COLORS.iter().find(free).copied().unwrap_or(COLORS[0]);
        self.add(color, self.get(MAIN).map_or(3.0, |f| f.pile.max(0.5)))
    }
    /// What was cut from it is cut from the usual ones again.
    pub fn remove(&mut self, id: u32) {
        self.furs.retain(|f| f.id != id || !f.own());
    }
    /// The first one that looks the same.
    pub fn first_like(&self, id: u32) -> u32 {
        self.get(id).and_then(|f| self.furs.iter().find(|q| q.is_like(f))).map_or(id, |f| f.id)
    }
    /// A file may come from another version.
    pub fn mend(&mut self) {
        for (k, f) in Palette::default().furs.into_iter().enumerate() {
            if self.get(f.id).is_none() {
                self.furs.insert(k.min(self.furs.len()), f);
            }
        }
        self.next = self.furs.iter().map(|f| f.id + 1).fold(self.next.max(OWN), u32::max);
    }

    /// Garments are made with only the numbers of their furs. This gives them their names and
    /// colors, and makes one of those that are the same.
    pub fn dye(&self, g: &mut Garment) {
        let mut list: Vec<Fabric> = Vec::new();
        let to: Vec<usize> = std::mem::take(&mut g.fabrics)
            .into_iter()
            .map(|mut f| {
                if let Some(q) = f.fur.and_then(|i| self.get(i)) {
                    f.color = q.color;
                    // (a pad of foam only has its color)
                    if f.sheet == 0.0 {
                        (f.name, f.pile) = (q.label(), q.pile);
                    }
                }
                list.iter().position(|q| *q == f).unwrap_or_else(|| {
                    list.push(f);
                    list.len() - 1
                })
            })
            .collect();
        g.panels.iter_mut().for_each(|p| p.fabric = to[p.fabric]);
        g.fabrics = list;
    }
}

/// A part of the outfit that is cut from a fur of the palette.
pub struct Part<'a> {
    /// Its name.
    pub what: &'static str,
    pub pick: &'a mut Pick,
    pub usual: u32,
    /// What it is cut from now.
    pub fur: u32,
    /// Whether it is there.
    pub on: bool,
    /// Where projects from before the palette have its color and its pile.
    old: (&'static str, &'static str),
}

/// All parts. One that follows another comes after it.
pub fn parts<'a>(top: TopStyle, furs: &Palette, suit: &'a mut SuitParams, tail: &'a mut TailParams, paws: &'a mut PawParams) -> Vec<Part<'a>> {
    let worn = top.is_suit();
    let (main, belly, marks) = if top == TopStyle::Spandex { (BODY, BODY_BELLY, BODY_MARKS) } else { (MAIN, BELLY, MARKS) };
    let (arms, legs) = (worn && suit.covers.arms(), worn && suit.covers.legs());
    let mut out: Vec<Part> = Vec::new();
    let mut put = |what, on, usual: u32, pick: &'a mut Pick, old| {
        let fur = pick.0.filter(|&i| furs.get(i).is_some()).unwrap_or(usual);
        out.push(Part { what, pick, usual, fur, on, old });
        fur
    };
    const BODY_PILE: &str = "/suit/pile";
    let body = put("body", worn, main, &mut suit.color, ("/suit/color", BODY_PILE));
    put("belly", legs && suit.belly, belly, &mut suit.belly_color, ("/suit/belly_color", BODY_PILE));
    let arm = put("arm markings", arms && suit.gloves, marks, &mut suit.mark_color, ("/suit/mark_color", BODY_PILE));
    let low = suit.calves || paws.feet.on && paws.feet.worn == Worn::Sewn;
    let leg = put("leg markings", legs && suit.socks && low, marks, &mut suit.sock_color, ("/suit/sock_color", BODY_PILE));
    // without a suit there is only the fur itself
    let body = if worn { body } else { MAIN };
    let (arm, leg) = (if worn && suit.gloves { arm } else { body }, if worn && suit.socks { leg } else { body });

    let t = tail;
    let on = t.style != TailStyle::None;
    const TAIL_PILE: &str = "/tail/pile";
    put("tail", on, body, &mut t.color, ("/tail/color", TAIL_PILE));
    let dark = matches!(t.style, TailStyle::Wolf | TailStyle::Lion | TailStyle::Raccoon | TailStyle::Ferret);
    put("tail tip", on && (t.tip || t.stripes > 0), if dark { marks } else { belly }, &mut t.tip_color, ("/tail/tip_color", TAIL_PILE));
    let n = t.layers;
    for ((k, l), (what, usual, old)) in t.layer.iter_mut().enumerate().zip([("tail layer 1", belly, "/tail/layer/0/color"), ("tail layer 2", marks, "/tail/layer/1/color"), ("tail layer 3", THIRD, "/tail/layer/2/color")]) {
        put(what, on && (k as u32) < n, usual, &mut l.color, (old, TAIL_PILE));
    }

    let h = &mut paws.hands;
    let cuff = h.on && h.own_cuff && !(h.worn == Worn::Sewn && arms);
    let (pads, claws, lining) = (h.on && h.pads, h.on && (h.hoofed() || h.has_claws()), h.on && h.lining);
    let horns = if h.hoofed() { HOOVES } else { CLAWS };
    const HAND_PILE: &str = "/paws/hands/pile";
    let left = [
        put("hand paws", h.on, arm, &mut h.color, ("/paws/hands/color", HAND_PILE)),
        put("hand cuffs", cuff, if worn { body } else { BELLY }, &mut h.cuff_color, ("/paws/hands/cuff_color", "/paws/hands/cuff_pile")),
        put("hand pads", pads, PADS, &mut h.pad_color, ("/paws/hands/pad_color", "")),
        put("hand claws", claws, horns, &mut h.claw_color, ("/paws/hands/claw_color", "")),
        put("hand lining", lining, LINING, &mut h.lining_color, ("/paws/hands/lining_color", "")),
    ];
    if let Some(c) = &mut h.right {
        put("right hand paw", h.on, left[0], &mut c.fur, ("/paws/hands/right/fur", HAND_PILE));
        put("right hand cuff", cuff, left[1], &mut c.cuff, ("/paws/hands/right/cuff", "/paws/hands/cuff_pile"));
        put("right hand pads", pads, left[2], &mut c.pads, ("/paws/hands/right/pads", ""));
        put("right hand claws", claws, left[3], &mut c.claws, ("/paws/hands/right/claws", ""));
        put("right hand lining", lining, left[4], &mut c.lining, ("/paws/hands/right/lining", ""));
    }

    let f = &mut paws.feet;
    let on = f.on;
    let (pads, claws, hoof) = (on && f.has_pads(), on && f.has_claws(), on && f.hoofed());
    // (above a foam sole the cloth is that of the lining)
    let lining = on && (f.lining || f.sole == Sole::Foam);
    const FEET_PILE: &str = "/paws/feet/pile";
    let left = [
        put("feet paws", on, leg, &mut f.color, ("/paws/feet/color", FEET_PILE)),
        put("toes", on && !hoof, belly, &mut f.toe_color, ("/paws/feet/toe_color", FEET_PILE)),
        put("feet pads", pads, PADS, &mut f.pad_color, ("/paws/feet/pad_color", "")),
        put("feet hooves", hoof, HOOVES, &mut f.hoof_color, ("/paws/feet/hoof_color", "")),
        put("feet claws", claws, CLAWS, &mut f.claw_color, ("/paws/feet/claw_color", "")),
        put("feet lining", lining, LINING, &mut f.lining_color, ("/paws/feet/lining_color", "")),
    ];
    if let Some(c) = &mut f.right {
        put("right foot paw", on, left[0], &mut c.fur, ("/paws/feet/right/fur", FEET_PILE));
        put("right toes", on && !hoof, left[1], &mut c.toes, ("/paws/feet/right/toes", FEET_PILE));
        put("right foot pads", pads, left[2], &mut c.pads, ("/paws/feet/right/pads", ""));
        put("right foot hooves", hoof, left[3], &mut c.hoof, ("/paws/feet/right/hoof", ""));
        put("right foot claws", claws, left[4], &mut c.claws, ("/paws/feet/right/claws", ""));
        put("right foot lining", lining, left[5], &mut c.lining, ("/paws/feet/right/lining", ""));
    }
    out
}

/// What the window needs to show about the palette.
pub struct InUse {
    /// every part, with its usual fur, the one it is cut from, and whether it is there
    parts: Vec<(&'static str, u32, u32, bool)>,
    /// the furs to show: those that something is cut from, and the added ones
    pub shown: Vec<u32>,
}

impl InUse {
    /// The fur that is usual for a part.
    pub fn usual(&self, what: &str) -> u32 {
        let p = self.parts.iter().find(|p| p.0 == what);
        // (those of a right paw come with the switch for it)
        debug_assert!(p.is_some() || what.starts_with("right"), "no part {what}");
        p.map_or(MAIN, |p| p.1)
    }
    #[cfg(test)]
    pub fn fur(&self, what: &str) -> u32 {
        self.parts.iter().find(|p| p.0 == what).map_or(MAIN, |p| p.2)
    }
    /// Everything that is cut from a fur. (A right paw only when it is not as the left one.)
    pub fn from(&self, id: u32) -> Vec<&'static str> {
        self.parts.iter().filter(|p| p.3 && p.2 == id && !(p.0.starts_with("right") && p.1 == id)).map(|p| p.0).collect()
    }
}

impl State {
    pub fn parts(&mut self) -> Vec<Part<'_>> {
        parts(self.top.style, &self.furs, &mut self.suit, &mut self.tail, &mut self.paws)
    }

    pub fn in_use(&self) -> InUse {
        let parts: Vec<_> = self.clone().parts().iter().map(|p| (p.what, p.usual, p.fur, p.on)).collect();
        let shown = self.furs.all().iter().filter(|f| f.own() || parts.iter().any(|p| p.3 && p.2 == f.id)).map(|f| f.id).collect();
        InUse { parts, shown }
    }

    /// With the number of its fur on every part, to build it. Furs that look the same are one.
    pub fn with_furs(&self) -> State {
        let mut s = self.clone();
        let is: Vec<u32> = s.parts().iter().map(|p| p.fur).collect();
        let is: Vec<u32> = is.into_iter().map(|i| s.furs.first_like(i)).collect();
        s.parts().into_iter().zip(is).for_each(|(p, i)| *p.pick = Pick(Some(i)));
        s
    }

    /// Projects from before the palette have a color for every part, and a pile for some. `old` is
    /// what was in the file. The usual furs take those colors, and what looks the same is one fur.
    pub fn take_colors(&mut self, old: &Value) {
        let read = |v: &Value, at: (&str, &str)| -> Option<([f32; 3], f32)> {
            let c = serde_json::from_value(v.pointer(at.0)?.clone()).ok()?;
            Some((c, v.pointer(at.1).filter(|_| !at.1.is_empty()).and_then(Value::as_f64).unwrap_or(0.0) as f32))
        };
        let mut taken: Vec<u32> = Vec::new();
        // what is there comes first; the rest only takes what is left
        for on in [true, false] {
            for k in 0..self.parts().len() {
                let p = &self.parts()[k];
                if p.on != on {
                    continue;
                }
                let (usual, at) = (p.usual, p.old);
                let Some((color, pile)) = read(old, at) else { continue };
                // the pile is not missing, only as long as it is now
                let pile = if old.pointer(at.1).is_some() || at.1.is_empty() { pile } else { self.furs.get(usual).map_or(0.0, |f| f.pile) };
                let pick = self.take_color(&mut taken, usual, color, pile, on);
                *self.parts()[k].pick = pick;
            }
        }
        // suits that were taken off
        for k in old.pointer("/kept/suits").and_then(Value::as_array).into_iter().flatten() {
            let ids = if k[0] == "Spandex" { [BODY, BODY_BELLY, BODY_MARKS] } else { [MAIN, BELLY, MARKS] };
            for (id, at) in ids.into_iter().zip(["/color", "/belly_color", "/mark_color"]) {
                if let Some((color, pile)) = read(&k[1], (at, "/pile")) {
                    self.take_color(&mut taken, id, color, pile, false);
                }
            }
        }
    }

    fn take_color(&mut self, taken: &mut Vec<u32>, usual: u32, color: [f32; 3], pile: f32, on: bool) -> Pick {
        // (there were two creams that hardly differ)
        let like = |f: &Fur| f.color.iter().zip(&color).all(|(a, b)| (a - b).abs() < 0.035) && f.smooth() == (pile < 0.05);
        let found = [usual].iter().chain(taken.iter()).copied().find(|i| taken.contains(i) && self.furs.get(*i).is_some_and(like));
        if let Some(i) = found {
            return Pick((i != usual).then_some(i));
        }
        if !taken.contains(&usual) {
            if let Some(f) = self.furs.get_mut(usual) {
                (f.color, f.pile) = (color, pile);
            }
            taken.push(usual);
            return Pick(None);
        }
        if !on {
            return Pick(None);
        }
        let id = self.furs.add(color, pile);
        taken.push(id);
        Pick(Some(id))
    }
}
