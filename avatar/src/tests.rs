//! Checks that hold for every client and outfit.

use crate::Args;
use crate::app::{FitApp, Layers};
use crate::body::*;
use crate::cut::{GIVE, folds_over};
use crate::drawing::Plan;
use crate::export::{ExportOptions, Item, export, files, sending, sent_project};
use crate::field::{QuadMesh, exit_ray};
use crate::flat::{Flat, lay_out};
use crate::foam::{Solid, build_padding, crossings, litres, touching};
use crate::garment::*;
use crate::geom::*;
use crate::measure::*;
use crate::palette::{BELLY, MAIN, MARKS, PADS, Pick};
use crate::paws::FootStyle;
use crate::pieces::Shown;
use crate::project::{Cuts, Opened, ROLL, SELVAGE, Setup, Sheet, State, Yardage, build};
use crate::sheets::{Paper, pdf};
use crate::suit::*;
use crate::tail::*;
use eframe::egui;
use std::collections::HashMap;
use std::f32::consts::TAU;

#[path = "paw_tests.rs"]
mod paws;
#[path = "palette_tests.rs"]
mod furs;

/// Small repeatable random numbers.
struct Dice(u32);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    fn pick(&mut self, a: f32, b: f32) -> f32 {
        lerp(a, b, self.roll())
    }
}

/// Edges used by one face only, as closed loops: how many loops there are.
fn rims(faces: &[[u32; 4]]) -> usize {
    let mut n: HashMap<(u32, u32), i32> = HashMap::new();
    for f in faces {
        for k in 0..4 {
            let (a, b) = (f[k], f[(k + 1) % 4]);
            if a != b {
                *n.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
    }
    assert!(n.values().all(|&c| c <= 2), "an edge joins more than two faces");
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for ((a, b), c) in n {
        if c == 1 {
            next.entry(a).or_default().push(b);
            next.entry(b).or_default().push(a);
        }
    }
    let mut loops = 0;
    while let Some(&s) = next.keys().next() {
        loops += 1;
        let mut todo = vec![s];
        while let Some(v) = todo.pop() {
            todo.extend(next.remove(&v).unwrap_or_default());
        }
    }
    loops
}

/// Neighbouring faces run around in the same sense, so the outside is outside everywhere.
fn same_side(faces: &[[u32; 4]]) -> bool {
    let mut n: HashMap<(u32, u32), i32> = HashMap::new();
    for f in faces {
        for k in 0..4 {
            let (a, b) = (f[k], f[(k + 1) % 4]);
            if a != b {
                *n.entry((a, b)).or_default() += 1;
            }
        }
    }
    n.values().all(|&c| c == 1)
}

fn finite(g: &Garment) -> bool {
    g.panels.iter().all(|p| p.p.iter().all(|v| v.x.is_finite() && v.y.is_finite() && v.z.is_finite() && v.len() < 400.0))
}

/// Both sides of every seam lie on each other.
fn seams_meet(g: &Garment) {
    for s in &g.seams {
        assert_eq!(s.a.idx.len(), s.b.idx.len(), "{}", s.name);
        for (i, j) in s.a.idx.iter().zip(&s.b.idx) {
            let d = (g.panels[s.a.panel].p[*i] - g.panels[s.b.panel].p[*j]).len();
            assert!(d < 0.05, "{}: {} is open by {d} cm", g.name, s.name);
        }
    }
}

fn suited(m: Measurements, style: TopStyle) -> State {
    let mut st = State { m, ..Default::default() };
    st.tail = TailParams::preset(TailStyle::None);
    st.pick_top(style);
    st
}

/// A fursuit with markings and a tail.
fn animal(base: BodyBase, size: usize, tail: TailStyle) -> State {
    let mut st = suited(Measurements::sized(base, size), TopStyle::Fursuit);
    st.pick_tail(tail);
    st
}

/// Ways to pad: which pads are on, and how thick.
const PADDING: [&[(&str, f32)]; 6] = [
    &[("shoulders", 2.0), ("chest", 4.0), ("back", 2.0), ("arms", 2.0), ("forearms", 1.5), ("belly", 5.0), ("hips", 4.0), ("seat", 4.0), ("thighs", 3.5), ("calves", 2.0)],
    &[("hips", 5.0), ("seat", 6.0), ("thighs", 5.0), ("calves", 2.5)],
    &[("thighs", 3.0)],
    &[("shoulders", 5.0), ("chest", 5.0), ("back", 4.0), ("arms", 4.0), ("forearms", 3.0), ("calves", 4.0)],
    &[("chest", 6.0), ("belly", 14.0), ("seat", 5.0)],
    &[("chest", 9.0), ("hips", 9.0), ("seat", 9.0), ("thighs", 8.0), ("calves", 5.0)],
];

/// Switch on only these pads.
fn pad(s: &mut SuitParams, pads: &[(&str, f32)]) {
    (s.on, s.padded) = (PadsOn::default(), true);
    for (key, thick) in pads {
        let f = Pads::FIELDS.iter().find(|f| f.key == *key).unwrap();
        *(f.get)(&mut s.pads) = *thick;
        *(f.on)(&mut s.on) = true;
    }
}

/// How many openings a suit has: neck or waist, cuffs, ankles, tops of loose sleeves.
fn openings(c: Cover) -> usize {
    match c {
        Cover::Full => 5,
        Cover::Sleeves => 4,
        Cover::Legs => 3,
        Cover::SleevesLegs => 7,
    }
}

/// Every piece is unfolded without much distortion, both edges of a seam are as long as each other
/// on the table, and left and right pieces are the same, turned over.
fn unfolds_well(who: &str, g: &Garment, f: &[Option<Flat>]) {
    for (p, f) in g.panels.iter().zip(f) {
        let f = f.as_ref().unwrap_or_else(|| panic!("{who} {} does not unfold", p.name));
        let area: f64 = p.faces.iter().map(|q| (0..4).map(|k| (f.uv[q[k] as usize], f.uv[q[(k + 1) % 4] as usize])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>() * 0.5).sum();
        assert!((area as f32 / p.area() - 1.0).abs() < if f.strain > 0.15 { 0.3 } else { 0.12 }, "{who} {}: {area} flat, {} on the body", p.name, p.area());
    }
    for sm in &g.seams {
        let long = |s: &EdgeRef| {
            let uv = &f[s.panel].as_ref().unwrap().uv;
            s.idx.windows(2).map(|k| (uv[k[0]][0] - uv[k[1]][0]).hypot(uv[k[0]][1] - uv[k[1]][1])).sum::<f64>() as f32
        };
        let (x, y) = (long(&sm.a), long(&sm.b));
        assert!((x - y).abs() < (x.max(y) * 0.05).max(0.8), "{who} {}: {x} against {y}", sm.name);
    }
    for (i, p) in g.panels.iter().enumerate().filter(|(_, p)| p.name.ends_with(" L") && !p.name.starts_with("Tail")) {
        let r = format!("{} R", p.name.trim_end_matches(" L"));
        // the halves of a piece on the middle of the body are named L and R as well
        let j = g.panels.iter().position(|q| q.name == r).unwrap_or_else(|| panic!("no {r}"));
        let (a, b) = (f[i].as_ref().unwrap().size, f[j].as_ref().unwrap().size);
        assert!((a.0 - b.0).abs() < 0.3 && (a.1 - b.1).abs() < 0.3, "{who} {r}: {a:?} and {b:?}");
    }
}

#[test]
fn avatar_has_the_clients_girths_in_every_size() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for size in 0..SIZES.len() {
            let m = Measurements::sized(base, size);
            let b = Body::new(&m);
            let skin = Form::new(&b, &SuitParams::preset(TopStyle::Spandex));
            let l = b.lm;
            for (name, want, got) in [
                ("bust", m.bust, b.torso_girth(l.bust)),
                ("underbust", m.underbust, b.torso_girth(l.underbust)),
                ("waist", m.waist, b.torso_girth(l.waist)),
                ("hip", m.hip, b.torso_girth(l.hip)),
                ("thigh", m.thigh, skin.girth(l.thigh, true)),
                ("knee", m.knee, skin.girth(l.knee, true)),
                ("calf", m.calf, skin.girth(l.calf, true)),
                ("ankle", m.ankle, skin.girth(l.ankle, true)),
                ("upper arm", m.upper_arm, skin.arm_girth(0.34)),
                ("wrist", m.wrist, skin.arm_girth(1.0)),
                ("neck", m.neck, b.torso_girth(l.neck_mid)),
                ("head", m.head, loop_len(&b.tape(l.brow, HEAD))),
            ] {
                assert!((got - want).abs() < (want * 0.02).max(1.0), "{} {name}: {got:.1} instead of {want:.1}", m.client);
            }
        }
    }
}

#[test]
fn avatar_height_and_inseam_are_right() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for h in [150.0, 170.0, 195.0] {
            let mut m = Measurements::sized(base, 2);
            let k = h / m.height;
            for f in FIELDS {
                *m.get_mut(f.key) *= k;
            }
            m.sanitize();
            let b = Body::new(&m);
            let q = b.build_mesh(0.8);
            let top = q.pos.iter().map(|v| v.y).fold(f32::MIN, f32::max);
            let low = q.pos.iter().map(|v| v.y).fold(f32::MAX, f32::min);
            assert!((top - h).abs() < 0.8 && low.abs() < 0.8, "{h}: from {low} to {top}");
            // lowest point between the legs
            let mut y = b.lm.hip;
            while b.parts(v3(0.0, y, -1.0), TRUNK | LEG) < 0.0 {
                y -= 0.1;
            }
            assert!((y - m.inseam).abs() < 1.2, "inseam {y} instead of {}", m.inseam);
        }
    }
}

#[test]
fn avatar_and_padding_are_closed_shapes() {
    for (base, size) in [(BodyBase::Female, 0), (BodyBase::Female, 2), (BodyBase::Female, 5), (BodyBase::Male, 1), (BodyBase::Male, 4)] {
        let b = Body::new(&Measurements::sized(base, size));
        for cell in [0.5, 0.8, 1.0] {
            let q = b.build_mesh(cell);
            assert_eq!(q.open_edges(), 0, "{base:?} {size} cell {cell}");
        }
    }
}

#[test]
fn suits_fit_every_padding_shape() {
    std::thread::scope(|s| {
        for (i, pads) in PADDING.iter().enumerate() {
            for (k, cover) in Cover::ALL.into_iter().enumerate() {
                s.spawn(move || {
                    for (n, base) in [BodyBase::Female, BodyBase::Male].into_iter().enumerate() {
                        let mut st = suited(Measurements::sized(base, i % SIZES.len()), TopStyle::Fursuit);
                        pad(&mut st.suit, pads);
                        st.suit.digi = (k + n) % 2 == 0;
                        st.suit.calves = (i + n) % 2 == 0;
                        st.suit.chest = Chest::ALL[(i + k + n) % 3];
                        st.suit.covers = cover;
                        st.suit.closure = if n == 0 { Closure::Back } else { Closure::Front };
                        let who = format!("{i} {base:?} {cover:?}");
                        let b = Body::new(&st.m);
                        let form = Form::new(&b, &st.suit);
                        let g = build_suit(&form, st.top.style, &st.suit, &TailParams::preset(TailStyle::Wolf));
                        assert!(finite(&g), "{who}");
                        seams_meet(&g);
                        let w = g.weld();
                        assert_eq!(rims(&w.faces), openings(cover), "{who}");
                        assert!(same_side(&w.faces), "{who}");
                        // only what was asked for
                        let calves = cover.legs() && st.suit.calves;
                        for (part, there) in [("Front", cover.legs()), ("Sleeve", cover.arms()), ("Neck tube", cover.body()), ("Tail", cover.legs()), ("Belly", cover.legs()), ("Throat", cover.body()), ("Sock", calves)] {
                            assert_eq!(g.panels.iter().any(|p| p.name.starts_with(part)), there, "{who} {part}");
                        }
                        for (edge, there) in [("Ankle L", calves), ("Below knee L", cover.legs() && !st.suit.calves)] {
                            assert_eq!(g.edges.iter().any(|e| e.name == edge), there, "{who} {edge}");
                        }
                        // the cloth stays outside the padding
                        for p in g.panels.iter().filter(|p| !p.name.starts_with("Tail")) {
                            let bad = p.p.iter().filter(|v| form.dist(**v, TRUNK | LEG | ARM) < -0.35).count();
                            assert!(bad * 100 < p.p.len().max(101), "{who} {}: {bad} of {} points inside", p.name, p.p.len());
                        }
                    }
                });
            }
        }
    });
}

#[test]
fn a_suit_without_calves_ends_in_a_neat_ring_below_the_knee() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for (digi, thighs, end) in [(false, 0.0, 3.0), (false, 6.0, 3.0), (true, 5.0, 3.0), (true, 8.0, 0.0), (true, 3.0, 8.0)] {
            let mut st = suited(Measurements::sized(base, 2), TopStyle::Fursuit);
            pad(&mut st.suit, if thighs > 0.0 { &[("thighs", 1.0), ("calves", 3.0)] } else { &[] });
            (st.suit.pads.thighs, st.suit.digi, st.suit.calves, st.suit.thigh_end) = (thighs, digi, false, end);
            let b = build(&st, true, None);
            let (g, body) = (&b.garments[0], &b.person.body);
            let e = g.edges.iter().find(|e| e.name == "Below knee L").unwrap();
            let ring: Vec<V3> = e.parts.iter().flat_map(|p| p.idx.iter().map(|&i| g.panels[p.panel].p[i])).collect();
            let who = format!("{base:?} digi {digi}, {thighs} cm, end {end}");
            let (low, high) = ring.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v.y), a.1.max(v.y)));
            assert!(high - low < 1.5 && low < body.lm.knee && low > body.lm.calf - 6.0, "{who}: from {low} to {high}, knee {}", body.lm.knee);
            // close to the leg all around, so feet paws go over it
            let off = ring.iter().map(|v| body.parts(*v, LEG)).fold(0.0, f32::max);
            assert!(off < 3.5, "{who}: {off} cm off the leg");
            // nothing below it, not even calf padding
            assert!(g.panels.iter().filter(|p| !p.name.starts_with("Tail")).all(|p| p.p.iter().all(|v| v.y > low - 0.5)), "{who}");
            assert!(b.padding.solids.iter().all(|c| !c.name.starts_with("Calf")), "{who}");
        }
    }
}

#[test]
fn thighs_and_calves_are_shaped_on_their_own() {
    for base in [BodyBase::Female, BodyBase::Male] {
        let b = Body::new(&Measurements::sized(base, 2));
        let lm = b.lm;
        let girths = |change: &dyn Fn(&mut SuitParams)| {
            let mut s = SuitParams::preset(TopStyle::Fursuit);
            pad(&mut s, &[("thighs", 3.0), ("calves", 2.0)]);
            s.digi = true;
            change(&mut s);
            let f = Form::new(&b, &s);
            [f.girth(lerp(lm.knee, lm.crotch, 0.65), true), f.girth(lerp(lm.ankle, lm.knee, 0.45), true)]
        };
        let plain = girths(&|_| {});
        for (what, i, change) in [
            ("thicker thighs", 0, (|s| s.pads.thighs = 6.0) as fn(&mut SuitParams)),
            ("thicker calves", 1, |s| s.pads.calves = 5.0),
            ("no thighs", 0, |s| s.on.thighs = false),
            ("no calves", 1, |s| s.on.calves = false),
            ("straight calves", 1, |s| s.digi_calf = 0.2),
        ] {
            let g = girths(&change);
            assert!((g[i] - plain[i]).abs() > 1.5, "{base:?} {what}: {plain:?} to {g:?}");
            assert!((g[1 - i] - plain[1 - i]).abs() < 0.3, "{base:?} {what} changes the other part: {plain:?} to {g:?}");
        }
    }
}

#[test]
fn partial_suits_begin_where_they_should() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for style in [TopStyle::Spandex, TopStyle::Fursuit] {
            for (rise, low) in [(0.0, 2.0), (-8.0, 0.0), (6.0, 15.0)] {
                let mut st = suited(Measurements::sized(base, 2), style);
                (st.suit.covers, st.suit.rise, st.suit.sleeve_top) = (Cover::SleevesLegs, rise, low);
                let b = build(&st, true, None);
                let g = &b.garments[0];
                let edge = |n: &str| {
                    let e = g.edges.iter().find(|e| e.name == n).unwrap_or_else(|| panic!("no {n}"));
                    e.parts.iter().flat_map(|p| p.idx.iter().map(|&i| g.panels[p.panel].p[i])).collect::<Vec<V3>>()
                };
                let want = b.person.body.lm.waist + rise;
                assert!(edge("Waistline").iter().all(|v| (v.y - want).abs() < 0.8), "{style:?} {base:?} {rise}");
                // the waistband holds: it lies close to the body, padded hips or not
                let skin = b.person.body.torso_girth(want);
                let band = g.girth_at(|n| !n.starts_with("Sleeve") && !n.starts_with("Glove"), v3(0.0, want - 0.5, 0.0), v3(0.0, 1.0, 0.0), false).unwrap();
                assert!(band > skin - 0.5 && band < skin + 6.5, "{style:?} {base:?} {rise}: {band} around {skin}");
                let f = b.person.body.arm_frame;
                let start = edge("Sleeve top L").iter().map(|v| (*v - f.joint).dot(f.dir)).fold(f32::MIN, f32::max);
                assert!(start > low - 3.0 && start < low + 16.0, "{style:?} {base:?}: starts at {start}");
                assert!(b.fit.iter().all(|r| r.garment.is_some() || r.name == "Bust / chest" || (r.name == "Waist" && rise < 0.0) || (r.name == "Upper arm" && low > 5.0)), "{:?}", b.fit.iter().map(|r| (r.name, r.garment)).collect::<Vec<_>>());
            }
        }
    }
    // without a back to sew it to, the tail goes on a belt
    let mut st = animal(BodyBase::Female, 2, TailStyle::Wolf);
    st.suit.covers = Cover::Sleeves;
    let b = build(&st, true, None);
    assert_eq!(b.garments.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Fursuit sleeves", "Tail"]);
}

#[test]
fn neck_tube_goes_up_the_neck_and_leaves_the_neckline_alone() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for closure in [Closure::Back, Closure::Front, Closure::None] {
            let b = Body::new(&Measurements::sized(base, 2));
            let make = |high: f32| {
                let s = SuitParams { collar: high, closure, belly: false, ..SuitParams::preset(TopStyle::Fursuit) };
                let form = Form::new(&b, &s);
                let g = build_suit(&form, TopStyle::Fursuit, &s, &TailParams::preset(TailStyle::None));
                let tube = g.panels.iter().find(|p| p.name == "Neck tube").cloned();
                let front = g.panels.iter().find(|p| p.name == "Front L").unwrap().p.clone();
                assert_eq!(rims(&g.weld().faces), 5);
                (front, tube)
            };
            let (plain, none) = make(0.0);
            assert!(none.is_none());
            let room = neck_room(&b);
            assert!(room > 5.0 && room < 12.0, "{base:?}: {room}");
            for high in [2.0, 5.0, 30.0] {
                let (front, tube) = make(high);
                assert!(front.iter().zip(&plain).all(|(a, b)| (*a - *b).len() < 0.01), "the neckline moved");
                let t = tube.unwrap();
                let want = high.min(room);
                for c in 0..t.cols {
                    let (low, top) = (t.p[c], t.p[(t.rows - 1) * t.cols + c]);
                    assert!((top.y - low.y - want).abs() < 0.05, "{base:?} {closure:?}: {} instead of {want}", top.y - low.y);
                    assert!(top.y < b.lm.height - 0.5 * b.m.head_height);
                }
                // around the neck, not in it and not far from it
                let off = t.p.iter().skip(t.cols).map(|v| b.parts(*v, TORSO | HEAD));
                let (least, most) = off.fold((f32::MAX, f32::MIN), |a, d| (a.0.min(d), a.1.max(d)));
                assert!(least > 0.0 && most < 3.5, "{base:?} {closure:?} {high}: {least} to {most}");
            }
        }
    }
}

#[test]
fn every_pad_has_its_own_switch_and_starts_off() {
    let mut st = suited(Measurements::sized(BodyBase::Female, 2), TopStyle::Fursuit);
    let hip = |st: &State| build(st, true, None).fit.iter().find(|r| r.name == "Hip").unwrap().garment.unwrap();
    let new = build(&st, false, None);
    assert!(new.litres == 0.0 && new.padding.solids.iter().all(|c| c.tail) && new.padding.foam.garments.is_empty() && !st.suit.digi, "{}", new.litres);
    assert!(new.fit.iter().all(|r| r.padded.is_none()) && !st.suit.padded);
    st.suit.padded = true;
    // one at a time
    let part = |key: &str| match key { "forearms" => "Forearm", "arms" => "Upper arm", "back" => "Upper back", "hips" => "Hip", "thighs" => "Thigh", "calves" => "Calf", "shoulders" => "Shoulder", "seat" => "Seat", "belly" => "Belly", _ => "Chest" };
    for f in &Pads::FIELDS {
        st.suit.on = PadsOn::default();
        *(f.on)(&mut st.suit.on) = true;
        let mut foam = st.suit.foam();
        assert!(Pads::FIELDS.iter().all(|g| (*(g.get)(&mut foam) > 0.0) == (g.key == f.key)), "{}", f.name);
        let b = build(&st, true, None);
        assert!(b.litres > 0.1, "{}: {} litres", f.name, b.litres);
        let pads = || b.padding.solids.iter().filter(|c| !c.tail);
        assert!(pads().count() > 0 && pads().all(|c| c.name.starts_with(part(f.key))), "{}: {:?}", f.name, b.padding.solids.iter().map(|c| &c.name).collect::<Vec<_>>());
    }
    // all together off and on again
    let bare = hip(&suited(Measurements::sized(BodyBase::Female, 2), TopStyle::Fursuit));
    pad(&mut st.suit, &[("hips", 7.0), ("seat", 5.0)]);
    let full = hip(&st);
    st.suit.padded = false;
    assert!((hip(&st) - bare).abs() < 0.1 && full > bare + 8.0, "{bare} and {full}");
    assert!(st.suit.pads.hips == 7.0 && st.suit.on.hips);
    // no foam where there is no suit
    st.suit.padded = true;
    pad(&mut st.suit, PADDING[0]);
    st.suit.covers = Cover::Sleeves;
    let mut foam = st.suit.foam();
    for f in &Pads::FIELDS {
        assert_eq!(*(f.get)(&mut foam) > 0.0, ["arms", "forearms"].contains(&f.key), "{}", f.name);
    }
}

#[test]
fn chest_shapes_are_as_thick_as_asked_and_differ() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for size in [0, 2, 5] {
            let b = Body::new(&Measurements::sized(base, size));
            let ahead = v3(0.0, 0.0, 1.0);
            // how far the foam sticks out in front of the skin, at a height and a distance from the middle
            let reach = |form: &Form, x: f32, y: f32| {
                let o = v3(x, y, b.ring_at(y).zc);
                exit_ray(&|p| form.dist(p, TRUNK), o, ahead, 0.3, 60.0) - exit_ray(&|p| b.parts(p, TRUNK), o, ahead, 0.3, 60.0)
            };
            // the foremost point of a shape around the chest
            let front = |f: &dyn Fn(V3) -> f32| {
                let at = |x: i32, y: i32| {
                    let o = v3(x as f32, b.lm.bust + y as f32, b.ring_at(b.lm.bust).zc);
                    o.z + exit_ray(&f, o, ahead, 0.3, 60.0)
                };
                (0..14).flat_map(|x| (-6..9).map(move |y| (x, y))).map(|(x, y)| at(x, y)).fold(0.0, f32::max)
            };
            let bare = front(&|p| b.parts(p, TRUNK));
            for t in [2.0f32, 5.0, 9.0] {
                let mut deep = vec![];
                for chest in Chest::ALL {
                    let s = SuitParams { chest, pads: Pads { chest: t, ..Default::default() }, on: PadsOn { chest: true, ..Default::default() }, ..SuitParams::preset(TopStyle::Fursuit) };
                    let form = Form::new(&b, &s);
                    let row = |x: f32| (-6..=8).map(|i| reach(&form, x, b.lm.bust + i as f32)).fold(0.0, f32::max);
                    let most = front(&|p| form.dist(p, TRUNK)) - bare;
                    let t = if chest == Chest::Masculine { t.min(MOST_MUSCLE) } else { t };
                    assert!((most - t).abs() < 0.6 + 0.2 * t, "{base:?} {size} {chest:?}: {most} instead of {t}");
                    // the groove in the middle
                    deep.push(row(0.0) / most);
                }
                assert!(deep[0] < 0.65 && deep[2] > 0.9, "{base:?} {size} {t}: {deep:?}");
            }
        }
    }
}

/// How much of `a` lies inside `b`: rays from some of its points cross `b` an odd number of times.
fn inside(a: &Solid, b: &Solid) -> f32 {
    let tris: Vec<[V3; 3]> = b.mesh.quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).map(|t| t.map(|i| b.mesh.pos[i as usize])).collect();
    let d = v3(0.123, 0.941, 0.317).norm();
    let hits = |o: V3| {
        tris.iter()
            .filter(|t| {
                let (e, f) = (t[1] - t[0], t[2] - t[0]);
                let h = d.cross(f);
                let k = e.dot(h);
                if k.abs() < 1e-9 {
                    return false;
                }
                let s = o - t[0];
                let (u, q) = (s.dot(h) / k, s.cross(e));
                let v = d.dot(q) / k;
                u >= 0.0 && v >= 0.0 && u + v <= 1.0 && f.dot(q) / k > 0.0
            })
            .count()
    };
    let some: Vec<V3> = a.mesh.pos.iter().step_by((a.mesh.pos.len() / 90).max(1)).copied().collect();
    some.iter().filter(|p| hits(**p) % 2 == 1).count() as f32 / some.len() as f32
}

/// Corners, edges and faces of a closed mesh, taken together: 2 for a ball, 0 for a ring.
fn euler(q: &[[u32; 4]]) -> i32 {
    let mut points = std::collections::HashSet::<u32>::new();
    let mut edges = std::collections::HashSet::new();
    for f in q {
        points.extend(f);
        edges.extend((0..4).map(|k| (f[k].min(f[(k + 1) % 4]), f[k].max(f[(k + 1) % 4]))).filter(|e| e.0 != e.1));
    }
    points.len() as i32 - edges.len() as i32 + q.len() as i32
}

/// Whether all faces hang together.
fn one_body(q: &[[u32; 4]]) -> bool {
    let most = q.iter().flatten().max().map_or(0, |m| *m as usize + 1);
    let mut up: Vec<u32> = (0..most as u32).collect();
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    for f in q {
        for k in 1..4 {
            let (a, b) = (root(&mut up, f[0]), root(&mut up, f[k]));
            up[a as usize] = b;
        }
    }
    let first = root(&mut up, q[0][0]);
    q.iter().flatten().all(|&i| root(&mut up, i) == first)
}

#[test]
fn filling_parts_are_closed_and_apart() {
    std::thread::scope(|s| {
        for (i, pads) in PADDING.iter().enumerate() {
            for (n, base) in [BodyBase::Female, BodyBase::Male].into_iter().enumerate() {
                s.spawn(move || {
                    for size in [0, 2, 5] {
                        let mut st = suited(Measurements::sized(base, size), TopStyle::Fursuit);
                        pad(&mut st.suit, pads);
                        st.suit.digi = (i + n + size) % 2 == 0;
                        st.suit.calves = (i + size) % 3 != 1;
                        st.suit.chest = Chest::ALL[(i + size) % 3];
                        st.suit.filling.gap = [0.3, 0.0, 0.8][(i + n) % 3];
                        st.suit.filling.slit = (n + size) % 3 == 0;
                        let b = Body::new(&st.m);
                        let form = Form::new(&b, &st.suit);
                        let all = build_padding(&form, &st.suit, None, None, true).solids.len();
                        let parts = build_padding(&form, &st.suit, None, None, false).solids;
                        let who = format!("{i} {base:?} {size} {:?}", st.suit.chest);
                        assert_eq!(parts.len(), all, "{who}: the draft has other parts");
                        for c in &parts {
                            let who = format!("{who} {}", c.name);
                            let q = &c.mesh.quads;
                            assert_eq!(rims(q), 0, "{who} has a hole");
                            assert!(same_side(q) && one_body(q), "{who}");
                            assert!(crossings(&c.mesh.pos, q).is_empty(), "{who} cuts through itself");
                            let sleeve = ["Thigh", "Calf", "Upper arm", "Forearm"].iter().any(|n| c.name.starts_with(n));
                            let shape = if sleeve && !st.suit.filling.slit { 0 } else { 2 };
                            assert_eq!(euler(q), shape, "{who} is not {}", if shape == 0 { "a ring" } else { "one lump" });
                            assert!(c.litres > 0.05 && (litres(&c.mesh) - c.litres).abs() < 1e-3 && c.thick < 28.0, "{who}: {} litres, {} cm", c.litres, c.thick);
                            // not in the body, and under the suit
                            let skin = c.mesh.pos.iter().map(|p| b.dist(*p)).fold(f32::MAX, f32::min);
                            assert!(skin > st.suit.filling.gap - 0.35, "{who} goes {skin} into the body");
                            let out = c.mesh.pos.iter().filter(|p| form.dist(**p, TRUNK | LEG | ARM) > st.suit.filling.gap + st.suit.filling.wall + 0.3).count();
                            assert!(out * 50 < c.mesh.pos.len(), "{who}: {out} of {} points stick out", c.mesh.pos.len());
                            // left and right do not touch
                            let side = |k: f32| c.mesh.pos.iter().all(|p| p.x * k > 0.04);
                            assert!(if c.name.ends_with(" L") { side(1.0) } else if c.name.ends_with(" R") { side(-1.0) } else { true }, "{who} crosses the middle");
                        }
                        for a in &parts {
                            for c in parts.iter().filter(|c| c.name != a.name) {
                                let share = inside(a, c);
                                assert!(share < 0.02, "{who}: {:.0} % of {} is in {}", share * 100.0, a.name, c.name);
                                assert!(touching(&a.mesh, &c.mesh)[0].is_empty(), "{who}: {} cuts into {}", a.name, c.name);
                            }
                        }
                        // nearly all of the room under the suit is filled
                        let step = 1.6;
                        let mut room = 0.0;
                        let (lo, hi) = b.bounds();
                        let mut p = lo + v3(-10.0, 0.0, -20.0);
                        while p.x < hi.x + 10.0 {
                            p.y = lo.y;
                            while p.y < hi.y {
                                p.z = lo.z - 20.0;
                                while p.z < hi.z + 25.0 {
                                    if form.dist(p, TRUNK | LEG | ARM) < 0.0 && b.dist(p) > st.suit.filling.gap {
                                        room += step * step * step / 1000.0;
                                    }
                                    p.z += step;
                                }
                                p.y += step;
                            }
                            p.x += step;
                        }
                        let sum: f32 = parts.iter().map(|c| c.litres).sum();
                        assert!(sum > room * 0.7 && sum < room * 1.35, "{who}: {sum} litres in a room of {room}");
                    }
                });
            }
        }
    });
}

#[test]
fn foam_pieces_unfold_and_fit_together() {
    std::thread::scope(|s| {
        for (i, pads) in PADDING.iter().enumerate() {
            for (n, base) in [BodyBase::Female, BodyBase::Male].into_iter().enumerate() {
                s.spawn(move || {
                    for size in [1, 4] {
                        let mut st = suited(Measurements::sized(base, size), TopStyle::Fursuit);
                        pad(&mut st.suit, pads);
                        st.suit.digi = (i + n + size) % 2 == 0;
                        st.suit.calves = (i + n) % 3 != 1;
                        st.suit.chest = Chest::ALL[(i + size) % 3];
                        st.suit.filling.sheet = [1.5, 2.5, 1.0][(i + size) % 3];
                        st.suit.filling.layers = n == 1;
                        st.suit.filling.make = Make::Foam;
                        let b = Body::new(&st.m);
                        let pad = build_padding(&Form::new(&b, &st.suit), &st.suit, None, None, false);
                        let who = format!("{i} {base:?} {size}");
                        let g = &pad.foam.garments[0];
                        assert!(finite(g), "{who}");
                        seams_meet(g);
                        for (k, p) in g.panels.iter().enumerate() {
                            assert_eq!(rims(&p.faces), 1, "{who} {} is not one flat piece", p.name);
                            assert!(g.panels[..k].iter().all(|q| q.name != p.name), "{who}: two pieces called {}", p.name);
                            assert!(pad.solids.iter().any(|c| p.name.starts_with(c.name.trim_end_matches([' ', 'L', 'R']))), "{who}: {} belongs to nothing", p.name);
                            let f = pad.foam.flats[0][k].as_ref().unwrap_or_else(|| panic!("{who} {} does not unfold", p.name));
                            assert!(f.strain < limit(&p.name) && f.size.0 < 140.0 && f.size.1 < 140.0, "{who} {}: strain {}, {:?} cm", p.name, f.strain, f.size);
                            assert!(!folds_over(f), "{who} {}: lies over itself", p.name);
                        }
                        // few and large pieces: a part is one piece, a sleeve usually two
                        for c in &pad.solids {
                            let mine = g.panels.iter().filter(|p| p.name.starts_with(c.name.trim_end_matches([' ', 'L', 'R'])) && !p.name.contains("layer") && (c.name.ends_with(['L', 'R']) == p.name.ends_with(['L', 'R'])) && p.name.ends_with(&c.name[c.name.len() - 1..])).count();
                            assert!(mine <= 4, "{who}: {} is in {mine} pieces", c.name);
                        }
                        // more layers only when asked for, and where there is room for them
                        let deep = pad.solids.iter().map(|c| c.thick).fold(0.0, f32::max);
                        let layered = g.panels.iter().any(|p| p.name.contains("layer 2"));
                        assert_eq!(layered, st.suit.filling.layers && deep > st.suit.filling.sheet * 1.6, "{who}: {deep} cm deep");
                        unfolds_well(&who, g, &pad.foam.flats[0]);
                        marks_pair_up(&who, &pad.foam);
                    }
                });
            }
        }
    });
}

/// Every edge that is glued has marks, each with one partner, and all steps are written down.
fn marks_pair_up(who: &str, p: &Cuts) {
    use std::collections::HashSet;
    let (g, a) = (&p.garments[0], &p.assembly);
    assert_eq!((a.joins.len(), a.names.len()), (g.seams.len(), g.panels.len()), "{who}");
    let letters: HashSet<&str> = a.joins.iter().map(|j| j.letter.as_str()).collect();
    let seams: HashSet<usize> = a.joins.iter().map(|j| j.seam).collect();
    assert!(letters.len() == a.joins.len() && seams.len() == g.seams.len(), "{who}: a letter twice");
    let rims: Vec<Vec<[f64; 2]>> = p.flats[0].iter().map(|f| f.as_ref().map(|f| f.rim.iter().map(|&k| f.uv[k]).collect()).unwrap()).collect();
    let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut outside = 0;
    for j in &a.joins {
        let who = format!("{who} {}, {} to {}", j.letter, g.panels[j.panels[0]].name, g.panels[j.panels[1]].name);
        let s = &g.seams[j.seam];
        assert_eq!((j.dart, j.panels), (j.panels[0] == j.panels[1], [s.a.panel, s.b.panel]), "{who}");
        assert!(!j.marks.is_empty() && j.len / j.marks.len() as f32 <= 7.6, "{who}: {} marks on {} cm", j.marks.len(), j.len);
        assert!(!j.over.is_empty() && !j.place.is_empty(), "{who}");
        for m in j.marks.iter().flatten() {
            let r = &rims[m.panel];
            let on = (0..r.len()).map(|k| (r[k], r[(k + 1) % r.len()])).map(|(a, b)| far(m.at, a) + far(m.at, b) - far(a, b)).fold(f64::MAX, f64::min);
            assert!(on < 0.01, "{who}: a mark {on} cm off the edge");
            let within = |by: f64| crate::marks::within(r, [m.at[0] + m.inward[0] * by, m.at[1] + m.inward[1] * by]);
            assert!(within(0.01) && !within(-0.01), "{who}: a mark points out of the piece at {:?}", m.at);
            // the layers inside are too narrow for all texts
            if !g.panels[m.panel].name.contains("layer") && !crate::paws::is_foam_toe(&g.panels[m.panel].name) {
                outside += usize::from(!crate::marks::within(r, m.text));
            }
        }
        // the same way along both edges
        for w in j.marks.windows(2) {
            let [x, y] = [0, 1].map(|e| far(w[0][e].at, w[1][e].at));
            assert!((x - y).abs() < 1.2, "{who}: marks {x} and {y} cm apart");
        }
    }
    let marks: usize = a.joins.iter().map(|j| j.marks.len() * 2).sum();
    assert!(outside * 8 <= marks.max(40), "{who}: {outside} of {marks} texts beside their pieces");
    for (i, p) in g.panels.iter().enumerate() {
        let l: Vec<[f64; 2]> = a.joins.iter().flat_map(|j| j.marks.iter().flatten()).filter(|s| s.panel == i).map(|s| s.text).collect();
        let on = (0..l.len()).filter(|&k| l[..k].iter().any(|o| far(l[k], *o) < 0.35)).count();
        assert!(on < 3, "{who} {}: {on} texts on each other", p.name);
        assert!(crate::marks::within(&rims[i], a.names[i]), "{who} {}", p.name);
    }
    let steps = a.steps(g, false, |cm| format!("{cm:.0} cm"));
    assert_eq!(steps.iter().flat_map(|s| &s.1).filter(|t| t.contains(": ")).count(), g.seams.len(), "{who}");
    // darts come first in every part
    for q in &a.parts {
        assert!(q.joins.windows(2).all(|w| a.joins[w[0]].dart || !a.joins[w[1]].dart), "{who} {}", q.name);
    }
}

#[test]
fn the_thigh_goes_under_the_knee_and_the_filling_under_the_suit() {
    std::thread::scope(|s| {
        for base in [BodyBase::Female, BodyBase::Male] {
            for k in 0..8 {
                s.spawn(move || {
                    let mut st = suited(Measurements::sized(base, [1, 2, 4][k % 3]), TopStyle::Fursuit);
                    pad(&mut st.suit, PADDING[[0, 1, 2, 5][k / 2]]);
                    (st.suit.digi, st.suit.calves) = (k % 2 == 0, k / 2 % 2 == 0);
                    // nothing between the cloth and the filling
                    (st.suit.ease_body, st.suit.ease_limbs) = (0.0, 0.0);
                    let b = Body::new(&st.m);
                    let who = format!("{base:?} {k}");
                    for make in [Make::Print, Make::Foam] {
                        st.suit.filling.make = make;
                        let form = Form::new(&b, &st.suit);
                        let parts = build_padding(&form, &st.suit, None, None, false).solids;
                        for c in &parts {
                            let out = c.mesh.pos.iter().map(|p| form.dist(*p, TRUNK | LEG | ARM)).fold(f32::MIN, f32::max);
                            // the hand begins at the end of a forearm, and is a little fuller
                            assert!(out < if c.name.starts_with("Forearm") { 0.6 } else { 0.4 }, "{who} {make:?} {}: {out} cm above the suit's shape", c.name);
                        }
                        let thigh = parts.iter().find(|c| c.name == "Thigh L").unwrap();
                        let mid = b.leg.center(b.lm.knee).1;
                        let low = |side: f32| thigh.mesh.pos.iter().filter(|p| (p.z - mid) * side > 2.0).map(|p| p.y).fold(f32::MAX, f32::min) - b.lm.knee;
                        assert!(low(1.0) < -6.0, "{who}: in front the thigh ends {} cm from the knee", low(1.0));
                        assert!(low(-1.0) < 1.0, "{who}: behind the thigh ends {} cm from the knee", low(-1.0));
                    }
                    // past its fullest place the leg only gets slimmer, down under the knee
                    if !st.suit.on.calves || !st.suit.calves {
                        let form = Form::new(&b, &st.suit);
                        let girth: Vec<f32> = (0..16).map(|i| form.girth(lerp(b.lm.crotch - 6.0, b.lm.knee - 7.0, i as f32 / 15.0), true)).collect();
                        let top = (0..16).max_by(|a, c| girth[*a].total_cmp(&girth[*c])).unwrap();
                        assert!(top < 9 && girth[top..].windows(2).all(|w| w[1] < w[0] + 0.3), "{who}: {girth:?}");
                    }
                });
            }
        }
    });
}

#[test]
fn a_tail_hides_its_filling() {
    for (who, st) in tails(BodyBase::Female).into_iter().filter(|t| t.0.ends_with('1')) {
        let b = build(&st, false, None);
        let w = b.garments[0].weld();
        let cloth = QuadMesh { pos: w.pos, nrm: vec![], quads: w.faces };
        let c = b.padding.solids.iter().find(|c| c.name == "Tail").unwrap();
        let hit = touching(&c.mesh, &cloth)[0].iter().filter(|&&i| b.person.body.dist(c.mesh.pos[i as usize]) > 4.0).count();
        assert!(hit < 8, "{who}: comes through in {hit} places");
    }
}

/// Most strain in a piece of foam; the layers deep inside need not fit as well.
fn limit(name: &str) -> f32 {
    if name.contains("layer") { 0.3 } else { GIVE * 1.35 }
}

/// All tails as they come, then thick, thin, short, curled and lifted ones.
fn tails(base: BodyBase) -> Vec<(String, State)> {
    let mut out = Vec::new();
    for t in TailStyle::ALL.into_iter().filter(|t| *t != TailStyle::None) {
        for k in 0..4 {
            let mut st = if k == 1 { suited(Measurements::sized(base, 2), TopStyle::Fursuit) } else { State { m: Measurements::sized(base, 2), ..Default::default() } };
            st.pick_tail(t);
            let q = &mut st.tail;
            match k {
                0 => {}
                1 => (q.girth, q.length) = (q.girth * 1.4, q.length * 0.8),
                2 => (q.girth, q.curl, q.lift) = (q.girth * 0.8, 1.2, 40.0),
                _ => (q.length, q.lift, q.belt) = (q.length * 1.3, -40.0, true),
            }
            out.push((format!("{} {k}", t.key()), st));
        }
    }
    out
}

#[test]
fn a_tail_fills_with_one_closed_part() {
    std::thread::scope(|s| {
        for base in [BodyBase::Female, BodyBase::Male] {
            s.spawn(move || {
                for (who, st) in tails(base) {
                    let b = build(&st, false, None);
                    assert!(b.padding.foam.garments.is_empty() && b.litres == 0.0, "{who}");
                    let [c] = &b.padding.solids[..] else { panic!("{who}: {} parts", b.padding.solids.len()) };
                    let q = &c.mesh.quads;
                    assert!(c.name == "Tail" && rims(q) == 0 && same_side(q) && one_body(q) && euler(q) == 2, "{who}: {} holes, same side {}, {}", rims(q), same_side(q), euler(q));
                    let across = crossings(&c.mesh.pos, q).len();
                    assert!(across == 0, "{who}: cuts through itself in {across} places");
                    assert!(c.litres > 0.05 && (litres(&c.mesh) - c.litres).abs() < 1e-3, "{who}: {} litres", c.litres);
                    // the same left and right
                    let (lo, hi) = c.mesh.pos.iter().fold((0.0f32, 0.0f32), |a, p| (a.0.min(p.x), a.1.max(p.x)));
                    assert!((lo + hi).abs() < 0.01, "{who}: {lo} to {hi}");
                }
            });
        }
    });
}

#[test]
fn a_tail_is_cut_from_few_pieces_of_foam() {
    std::thread::scope(|s| {
        for (i, base) in [BodyBase::Female, BodyBase::Male].into_iter().enumerate() {
            s.spawn(move || {
                for (k, (who, mut st)) in tails(base).into_iter().enumerate() {
                    st.suit.filling.make = Make::Foam;
                    st.suit.filling.sheet = [1.5, 2.5, 1.0][(k + i) % 3];
                    st.suit.filling.layers = (k + i) % 2 == 1;
                    let b = build(&st, false, None);
                    let (g, f) = (&b.padding.foam.garments[0], &b.padding.foam.flats[0]);
                    assert!(finite(g), "{who}");
                    seams_meet(g);
                    unfolds_well(&who, g, f);
                    marks_pair_up(&who, &b.padding.foam);
                    // whatever colours it has, the outer layer is two halves (and a fin) and the base
                    let outer = g.panels.iter().filter(|p| !p.name.contains("layer")).count();
                    assert!((3..=5).contains(&outer), "{who}: {:?}", g.panels.iter().map(|p| &p.name).collect::<Vec<_>>());
                    assert_eq!(g.panels.iter().filter(|p| p.name == "Tail base").count(), 1, "{who}");
                    for (p, f) in g.panels.iter().zip(f) {
                        let f = f.as_ref().unwrap();
                        assert_eq!(rims(&p.faces), 1, "{who} {} is not one flat piece", p.name);
                        assert!(!folds_over(f), "{who} {}: lies over itself", p.name);
                        assert!(f.strain < limit(&p.name), "{who} {}: strain {}", p.name, f.strain);
                    }
                    // glued together it is closed
                    let mut outer = g.clone();
                    let keep: Vec<usize> = (0..g.panels.len()).filter(|&i| !g.panels[i].name.contains("layer")).collect();
                    outer.panels = keep.iter().map(|&i| g.panels[i].clone()).collect();
                    let to = |i: usize| keep.iter().position(|&k| k == i);
                    outer.seams = g.seams.iter().filter_map(|s| Some(Seam { name: s.name.clone(), a: EdgeRef { panel: to(s.a.panel)?, idx: s.a.idx.clone() }, b: EdgeRef { panel: to(s.b.panel)?, idx: s.b.idx.clone() } })).collect();
                    let w = outer.weld();
                    assert!(rims(&w.faces) == 0 && same_side(&w.faces) && one_body(&w.faces), "{who}: {} holes", rims(&w.faces));
                }
            });
        }
    });
}

#[test]
fn head_and_hands_have_the_clients_measurements() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for size in [0, 2, 5] {
            for (long, wide) in [(1.0, 1.0), (1.08, 0.94), (0.93, 1.06)] {
                let mut m = Measurements::sized(base, size);
                for k in ["head_height", "hand_length", "middle_finger", "thumb"] {
                    *m.get_mut(k) *= long;
                }
                m.index_finger *= wide;
                m.little_finger *= long;
                for k in ["head_width", "hand_width", "eye_distance"] {
                    *m.get_mut(k) *= wide;
                }
                m.head_depth /= wide;
                m.sanitize();
                let b = Body::new(&m);
                let q = b.build_mesh(0.6);
                let h = b.hand_frame;
                let skull = |d: V3| exit_ray(&|p| b.parts(p, HEAD), v3(0.0, b.lm.brow + 1.0, b.ring_at(b.lm.brow).zc + 1.0), d, 0.2, 20.0);
                let hand: Vec<V3> = q.pos.iter().map(|p| *p - h.o).filter(|p| p.dot(h.dir) > 0.0 && p.len() < h.len * 1.3).collect();
                let reach = hand.iter().map(|p| p.dot(h.dir)).fold(0.0, f32::max);
                let across = [1.0, -1.0].map(|k| exit_ray(&|p| b.parts(p, HAND), h.o + h.dir * h.knuckles, h.wide * k, 0.1, 12.0)).iter().sum::<f32>();
                for (name, want, got, tol) in [
                    ("head width", m.head_width, skull(v3(1.0, 0.0, 0.0)) * 2.0, 0.07),
                    ("head depth", m.head_depth, skull(v3(0.0, 0.0, 1.0)) + skull(v3(0.0, 0.0, -1.0)), 0.07),
                    ("head girth", m.head, loop_len(&b.tape(b.lm.brow, HEAD)), 0.02),
                    ("head height", m.head_height, m.height - b.lm.chin, 0.01),
                    ("hand length", m.hand_length, reach, 0.06),
                    ("hand width", m.hand_width, across, 0.10),
                    ("thumb", m.thumb, (h.thumb[1] - h.thumb[0]).len(), 0.03),
                    ("index finger", m.index_finger, loop_len(&h.fingers[0]) - (h.fingers[0][3] - h.fingers[0][0]).len(), 0.02),
                    ("middle finger", m.middle_finger, loop_len(&h.fingers[1]) - (h.fingers[1][3] - h.fingers[1][0]).len(), 0.02),
                    ("ring finger", m.ring_finger, loop_len(&h.fingers[2]) - (h.fingers[2][3] - h.fingers[2][0]).len(), 0.02),
                    ("little finger", m.little_finger, loop_len(&h.fingers[3]) - (h.fingers[3][3] - h.fingers[3][0]).len(), 0.02),
                ] {
                    assert!((got / want - 1.0).abs() < tol, "{} long {long} wide {wide}, {name}: {got:.1} instead of {want:.1}", m.client);
                }
            }
        }
    }
}

#[test]
fn feet_and_fingers_have_the_clients_measurements() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for size in [0, 2, 5] {
            for (wide, high) in [(1.0, 1.0), (1.12, 1.05), (0.92, 0.94), (1.0, 1.1)] {
                let mut m = Measurements::sized(base, size);
                m.foot_width *= wide;
                for k in ["foot_girth", "instep", "heel_girth"] {
                    *m.get_mut(k) *= high;
                }
                m.sanitize();
                let b = Body::new(&m);
                let [w, ball, instep, heel] = b.foot_sizes();
                for (name, want, got, tol) in [("width", m.foot_width, w, 0.03), ("girth", m.foot_girth, ball, 0.03), ("instep", m.instep, instep, 0.03), ("heel", m.heel_girth, heel, 0.09)] {
                    assert!((got / want - 1.0).abs() < tol, "{} wide {wide} high {high}, foot {name}: {got:.1} instead of {want:.1}", m.client);
                }
                let r = b.hand_frame.finger_r * TAU;
                assert!((r / m.finger_girth - 1.0).abs() < 0.1, "{}: finger girth {r:.1} instead of {:.1}", m.client, m.finger_girth);
                // it still stands on the floor and is one closed shape
                let q = b.build_mesh(0.7);
                assert_eq!(q.open_edges(), 0);
                assert!(q.pos.iter().map(|p| p.y).fold(f32::MAX, f32::min).abs() < 0.8);
            }
        }
    }
}

#[test]
fn all_fingers_change_together_and_the_palm_stays() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for size in [0, 2, 5] {
            let m = Measurements::sized(base, size);
            assert!((m.fingers() - 1.0).abs() < 0.01, "{base:?} {size}: {}", m.fingers());
            let palm = |m: &Measurements| Body::new(m).hand_frame.knuckles;
            for share in [0.7, 1.0, 1.25, 1.5] {
                let mut n = m.clone();
                n.set_fingers(share);
                n.sanitize();
                assert!((n.fingers() - share).abs() < 0.02, "{share}: {}", n.fingers());
                for k in FINGERS {
                    assert!((n.get(k) / m.get(k) - n.middle_finger / m.middle_finger).abs() < 0.01, "{k}");
                }
                assert!((palm(&n) - palm(&m)).abs() < 0.4, "{base:?} {share}: the palm goes from {} to {}", palm(&m), palm(&n));
                // the tips are where the hand ends, and the mesh is closed around them
                let b = Body::new(&n);
                for f in b.hand_frame.fingers {
                    assert!(b.parts(f[3], HAND).abs() < 0.15 && b.parts(f[2], HAND) < 0.0, "{base:?} {share}: {}", b.parts(f[3], HAND));
                }
                assert_eq!(b.build_mesh(0.8).open_edges(), 0);
            }
            // there and back again
            let mut n = m.clone();
            n.set_fingers(1.3);
            n.set_fingers(1.0);
            assert!(FIELDS.iter().all(|f| (n.get(f.key) - m.get(f.key)).abs() < 0.01));
        }
    }
}

#[test]
fn spandex_is_skin_tight() {
    for base in [BodyBase::Female, BodyBase::Male] {
        let b = build(&suited(Measurements::sized(base, 3), TopStyle::Spandex), true, None);
        for r in &b.fit {
            let g = r.garment.unwrap_or_else(|| panic!("{} has no girth", r.name));
            assert!(g > r.avatar - 0.2 && g < r.avatar + 4.0, "{}: {g} on {}", r.name, r.avatar);
        }
        assert!(b.litres < 0.1);
    }
}

#[test]
fn padding_makes_the_suit_bigger_where_it_is_added() {
    let m = Measurements::sized(BodyBase::Female, 2);
    let girth = |f: &dyn Fn(&mut Pads), row: &str| {
        let mut st = suited(m.clone(), TopStyle::Fursuit);
        st.suit.on = PadsOn { shoulders: true, chest: true, back: true, arms: true, forearms: true, belly: true, hips: true, seat: true, thighs: true, calves: true };
        (st.suit.pads, st.suit.padded) = (Pads::NONE, true);
        f(&mut st.suit.pads);
        build(&st, true, None).fit.iter().find(|r| r.name == row).unwrap().garment.unwrap_or_else(|| panic!("{row} has no girth"))
    };
    for (row, set) in [
        ("Hip", (|p: &mut Pads| p.hips = 6.0) as fn(&mut Pads)),
        ("Thigh", |p| p.thighs = 6.0),
        ("Calf", |p| p.calves = 5.0),
        ("Upper arm", |p| p.arms = 4.0),
        ("Bust / chest", |p| p.chest = 6.0),
        ("Waist", |p| p.belly = 10.0),
    ] {
        let (plain, more) = (girth(&|_| {}, row), girth(&set, row));
        assert!(more > plain + 3.0, "{row}: {plain} to {more}");
    }
}

#[test]
fn every_tail_is_whole_sewn_in_or_on_a_belt() {
    let st = suited(Measurements::sized(BodyBase::Male, 2), TopStyle::Fursuit);
    let b = Body::new(&st.m);
    let form = Form::new(&b, &st.suit);
    for style in TailStyle::ALL.into_iter().filter(|s| *s != TailStyle::None) {
        for (scale, lift) in [(1.0, 0.0), (0.5, 30.0), (1.7, -30.0)] {
            let mut t = TailParams::preset(style);
            t.length = (t.length * scale).max(8.0);
            t.lift += lift;
            let g = build_belt_tail(&form, &t, 1.0);
            assert!(finite(&g), "{style:?}");
            seams_meet(&g);
            let w = g.weld();
            // every belt loop is a strip of its own
            assert_eq!(rims(&w.faces), t.loops as usize, "{style:?} on a belt is closed");
            assert!(same_side(&w.faces), "{style:?}");
            assert!(w.pos.iter().all(|v| v.y > -1.0), "{style:?} goes through the floor");
        }
        let t = TailParams::preset(style);
        let g = build_suit(&form, TopStyle::Fursuit, &st.suit, &t);
        seams_meet(&g);
        assert_eq!(rims(&g.weld().faces), 5, "{style:?} sewn in");
        assert!(same_side(&g.weld().faces), "{style:?} sewn in");
    }
}

#[test]
fn tails_have_layers_caps_and_loops() {
    let st = suited(Measurements::sized(BodyBase::Female, 2), TopStyle::Fursuit);
    let b = Body::new(&st.m);
    let form = Form::new(&b, &st.suit);
    let named = |g: &Garment, n: &str| g.panels.iter().filter(|p| p.name.starts_with(n)).count();
    std::thread::scope(|s| {
        for style in TailStyle::ALL.into_iter().filter(|s| *s != TailStyle::None) {
            let (form, st) = (&form, &st);
            s.spawn(move || {
                for (layers, top, cap, loops, stripes) in [(0, false, true, 1, 0), (1, false, true, 2, 3), (2, true, false, 1, 0), (3, false, true, 3, 5), (3, true, true, 0, 0)] {
                    let mut t = TailParams { layers, layers_top: top, cap, loops, stripes, ..TailParams::preset(style) };
                    let who = format!("{style:?} with {layers} layers, {loops} loops, {stripes} rings");
                    let g = build_belt_tail(form, &t, 1.0);
                    assert!(finite(&g), "{who}");
                    seams_meet(&g);
                    let w = g.weld();
                    assert!(same_side(&w.faces), "{who}");
                    let there = if cap { loops as usize } else { 0 };
                    assert_eq!((named(&g, "Tail cap"), named(&g, "Belt loop")), (cap as usize, there), "{who}");
                    assert_eq!(rims(&w.faces), if cap { there } else { 1 }, "{who}");
                    for k in 1..=3 {
                        assert_eq!(named(&g, &format!("Tail layer {k}")) > 0, k <= layers, "{who}: layer {k}");
                    }
                    // the loops are wide enough for the belt
                    if let (Some(((_, long), at)), true) = (belt_loops(&t), cap) {
                        assert!(at.len() == there && long > t.belt_width + 2.0, "{who}: {long}");
                    }
                    let flats = crate::flat::unfold_all(&g.panels);
                    for (p, f) in g.panels.iter().zip(&flats) {
                        assert!(f.is_some(), "{who}: {} does not unfold", p.name);
                        assert_eq!(rims(&p.faces), 1, "{who} {}", p.name);
                    }
                    // the same tail sewn into the suit, which needs neither cap nor loops
                    t.belt = false;
                    let g = build_suit(form, TopStyle::Fursuit, &st.suit, &t);
                    seams_meet(&g);
                    assert!(rims(&g.weld().faces) == 5 && named(&g, "Tail cap") + named(&g, "Belt loop") == 0, "{who} sewn in");
                }
            });
        }
    });
    // a shark has a flat fin that stands up, in a colour of its own
    let t = TailParams::preset(TailStyle::Shark);
    let g = build_belt_tail(&form, &t, 1.0);
    let fin: Vec<V3> = g.panels.iter().filter(|p| p.name.starts_with("Tail fin")).flat_map(|p| p.p.iter().copied()).collect();
    let span = |f: fn(&V3) -> f32| fin.iter().map(f).fold(f32::MIN, f32::max) - fin.iter().map(f).fold(f32::MAX, f32::min);
    assert!((span(|v| v.y) - t.fin).abs() < t.fin * 0.2 && span(|v| v.x) < 9.0, "{} high, {} thick", span(|v| v.y), span(|v| v.x));
    // the measured values from the maker
    for (style, height, length, base, girth) in [(TailStyle::Husky, 1.0, 53.0, 29.0, 50.0), (TailStyle::Skunk, 2.5, 93.0, 44.0, 80.0), (TailStyle::Bunny, -2.0, 22.0, 30.0, 44.0)] {
        let t = TailParams::preset(style);
        assert_eq!((t.height, t.length, t.base_girth, t.girth), (height, length, base, girth), "{style:?}");
    }
}

#[test]
fn loose_clothes_stay_outside_the_body() {
    for base in [BodyBase::Female, BodyBase::Male] {
        for size in [0, 2, 5] {
            let m = Measurements::sized(base, size);
            for (top, bottom) in [(TopStyle::TShirt, BottomStyle::Trousers), (TopStyle::LongSleeve, BottomStyle::Skirt), (TopStyle::Tank, BottomStyle::Shorts), (TopStyle::Dress, BottomStyle::None)] {
                let st = State { m: m.clone(), top: TopParams::preset(top), bottom: BottomParams::preset(bottom), ..Default::default() };
                let b = build(&st, true, None);
                for g in &b.garments {
                    assert!(finite(g));
                    seams_meet(g);
                    let all: Vec<V3> = g.panels.iter().flat_map(|p| p.p.iter().copied()).collect();
                    let bad = all.iter().filter(|v| b.person.body.dist(**v) < -0.25).count();
                    assert!(bad * 50 < all.len(), "{base:?} {size} {}: {bad} of {} points inside", g.name, all.len());
                }
                // the shirt hangs over the trousers
                if let [t, u] = &b.garments[..] {
                    let up = v3(0.0, 1.0, 0.0);
                    let y = b.person.body.lm.hip + 3.0;
                    let trunk = |n: &str| !n.starts_with("Sleeve");
                    if let (Some(a), Some(c)) = (t.girth_at(trunk, v3(0.0, y, 0.0), up, false), u.girth_at(trunk, v3(0.0, y, 0.0), up, false)) {
                        assert!(a > c, "{base:?} {size} {}: {a} over {c}", t.name);
                    }
                }
            }
        }
    }
}

#[test]
fn odd_measurements_and_sliders_never_break_it() {
    let mut d = Dice(7);
    for round in 0..60 {
        let mut st = State::default();
        st.m = Measurements::sized(if d.roll() < 0.5 { BodyBase::Female } else { BodyBase::Male }, 2);
        // every third client is fully random, the others are within reach of a real body
        for f in FIELDS {
            let v = st.m.get(f.key);
            *st.m.get_mut(f.key) = if round % 3 == 0 { d.pick(f.min, f.max) } else { v * d.pick(0.8, 1.25) };
        }
        st.m.arm_angle = d.pick(15.0, 85.0);
        st.m.leg_angle = d.pick(1.0, 16.0);
        st.bottom = BottomParams::preset(if d.roll() < 0.5 { BottomStyle::None } else { BottomStyle::Trousers });
        st.pick_top(TopStyle::ALL[(d.roll() * 6.99) as usize]);
        st.pick_tail(TailStyle::ALL[(d.roll() * 12.99) as usize]);
        st.tail.belt = d.roll() < 0.4;
        st.tail.length = d.pick(8.0, 180.0);
        st.tail.girth = d.pick(14.0, 140.0);
        st.tail.base_girth = d.pick(14.0, 90.0);
        st.tail.lift = d.pick(-75.0, 80.0);
        st.tail.curl = d.pick(0.0, 1.6);
        st.tail.height = d.pick(-12.0, 15.0);
        st.tail.stripes = (d.roll() * 8.0) as u32;
        st.tail.tip = d.roll() < 0.5;
        st.tail.tip_len = d.pick(0.05, 0.8);
        for f in &Pads::FIELDS {
            *(f.get)(&mut st.suit.pads) = d.pick(0.0, f.most);
            *(f.on)(&mut st.suit.on) = d.roll() < 0.6;
        }
        st.tail.layers = (d.roll() * 3.99) as u32;
        st.tail.layers_top = d.roll() < 0.5;
        st.tail.layer.iter_mut().for_each(|l| l.width = d.pick(0.05, 0.6));
        st.tail.fin = d.pick(15.0, 90.0);
        st.tail.cap = d.roll() < 0.7;
        st.tail.loops = (d.roll() * 3.99) as u32;
        st.tail.belt_width = d.pick(1.5, 8.0);
        st.suit.filling = Filling { make: if d.roll() < 0.5 { Make::Print } else { Make::Foam }, wall: d.pick(0.2, 1.5), gap: d.pick(0.0, 1.5), slit: d.roll() < 0.3, sheet: d.pick(0.5, 6.0), layers: d.roll() < 0.4, liner: d.roll() < 0.4 };
        st.suit.padded = d.roll() < 0.8;
        st.suit.chest = Chest::ALL[(d.roll() * 2.99) as usize];
        st.suit.covers = Cover::ALL[if d.roll() < 0.5 { 0 } else { (d.roll() * 3.99) as usize }];
        st.suit.rise = d.pick(-12.0, 8.0);
        st.suit.sleeve_top = d.pick(0.0, 25.0);
        st.suit.collar_ease = d.pick(0.0, 16.0);
        st.suit.digi = d.roll() < 0.7;
        st.suit.digi_calf = d.pick(0.0, 1.6);
        st.suit.calves = d.roll() < 0.6;
        st.suit.thigh_end = d.pick(0.0, 15.0);
        st.suit.hock = d.pick(0.22, 0.42);
        st.suit.belly_width = d.pick(0.15, 0.6);
        st.suit.glove_len = d.pick(0.1, 0.9);
        st.suit.sock_len = d.pick(0.1, 0.9);
        st.suit.collar = d.pick(0.0, 14.0);
        st.suit.sleeve_short = d.pick(0.0, 25.0);
        st.suit.leg_short = d.pick(0.0, 25.0);
        st.suit.closure = if d.roll() < 0.5 { Closure::Front } else { Closure::Back };
        st.suit.leg_seams = if d.roll() < 0.5 { LegSeams::Sides } else { LegSeams::FrontBack };
        st.m.sanitize();
        // now and then the whole way, with patterns
        let b = build(&st, round % 4 != 0, None);
        for c in b.padding.solids.iter().chain(&b.padding.shells) {
            let q = &c.mesh.quads;
            assert!(rims(q) == 0 && same_side(q) && one_body(q) && c.litres > 0.0, "round {round}: {}", c.name);
        }
        for g in b.garments.iter().chain(&b.padding.foam.garments).chain(&b.padding.liner.garments) {
            assert!(finite(g), "round {round}: {}", g.name);
            seams_meet(g);
            if st.top.style.is_suit() && !matches!(g.name.as_str(), "Filling" | "Liner") {
                let w = g.weld();
                let want = if g.name != "Tail" { openings(st.suit.covers) } else if st.tail.cap { belt_loops(&st.tail).map_or(0, |l| l.1.len()) } else { 1 };
                assert_eq!(rims(&w.faces), want, "round {round}: {}", g.name);
            }
        }
        assert!(b.fit.iter().all(|r| r.avatar.is_finite() && r.avatar > 5.0), "round {round}");
    }
}

#[test]
fn projects_and_old_client_files_open_again() {
    let dir = std::env::temp_dir().join(format!("avatar-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = State::default();
    st.pick_top(TopStyle::Fursuit);
    st.pick_tail(TailStyle::Raccoon);
    (st.suit.covers, st.suit.chest, st.suit.padded) = (Cover::Legs, Chest::Masculine, false);
    st.m.client = "Zoë \"Test\"".into();
    st.suit.pads.hips = 7.5;
    let p = dir.join("a.avatar");
    st.tail.empty = true;
    let mut export = ExportOptions { separate_panels: true, paper: Paper::A4, ..Default::default() };
    export.set(Item::AvatarStl, true);
    let setup = Setup { inch: Some(true), layers: None, export: Some(export) };
    st.save(&p, &setup).unwrap();
    match State::load(&p).unwrap() {
        Opened::Project(s, back) => assert_eq!((*s, back), (st, setup)),
        Opened::Client(_) => panic!("read as a client"),
    }
    // an unknown item to export does not keep a project from opening
    std::fs::write(&p, std::fs::read_to_string(&p).unwrap().replace("AvatarStl", "Hologram")).unwrap();
    assert!(matches!(State::load(&p).unwrap(), Opened::Project(_, Setup { inch: Some(true), export: None, .. })));
    // files from before the head and foot measurements existed
    let old = dir.join("old.json");
    std::fs::write(&old, r#"{"client":"Old","base":"male","height":181.0,"bust":101.0,"waist":88.0}"#).unwrap();
    match State::load(&old).unwrap() {
        Opened::Client(m) => {
            assert_eq!((m.client.as_str(), m.height, m.base), ("Old", 181.0, BodyBase::Male));
            // what nobody measured is filled in
            for f in FIELDS.iter().filter(|f| f.group == "Head" || f.group == "Hands") {
                assert!(m.get(f.key) >= f.min && m.get(f.key) <= f.max, "{} {}", f.key, m.get(f.key));
            }
        }
        Opened::Project(..) => panic!("read as a project"),
    }
    // a project from the time of paws and characters
    std::fs::write(&old, r#"{"format":"ferret-avatar-1","project":{"top":{"style":"Fursuit"},"suit":{"collar":3.0,"handpaws":true,"feetpaws":false,"paw_size":1.3,"pads":{"chest":3.0,"hips":4.0},"digi":false}}}"#).unwrap();
    match State::load(&old).unwrap() {
        Opened::Project(s, _) => {
            assert_eq!((s.suit.covers, s.suit.chest, s.suit.padded, s.suit.foam().chest, s.suit.foam().hips), (Cover::Full, Chest::Rounded, true, 3.0, 4.0));
            assert!(s.suit.calves && !s.suit.digi && s.suit.foam().belly == 0.0);
            assert_eq!(rims(&build(&s, true, None).garments[0].weld().faces), 5);
        }
        Opened::Client(_) => panic!("read as a client"),
    }
    // one with an amount and a switch for each group of pads
    std::fs::write(&old, r#"{"format":"ferret-avatar-1","project":{"top":{"style":"Fursuit"},"suit":{"pad_amount":1.5,"pad_chest":true,"pad_arms":false,"pad_hips":true,"pad_legs":true,"digi_amount":0.8,"digi":true,"pads":{"chest":2.0,"arms":3.0,"hips":4.0,"thighs":2.0,"calves":0.0}}}}"#).unwrap();
    match State::load(&old).unwrap() {
        Opened::Project(s, _) => {
            let foam = s.suit.foam();
            assert_eq!((foam.chest, foam.arms, foam.hips, foam.thighs), (3.0, 0.0, 6.0, 3.0));
            assert_eq!((s.suit.digi, s.suit.digi_calf), (true, 0.8));
        }
        Opened::Client(_) => panic!("read as a client"),
    }
    // one from when arms and legs had one color for markings, and padded legs were not always
    // digitigrade
    std::fs::write(&old, r#"{"format":"ferret-avatar-1","project":{"top":{"style":"Fursuit"},"suit":{"mark_color":[0.1,0.2,0.3],"digi":false,"digi_calf":1.5,"hock":0.46,"on":{"thighs":true,"chest":true},"pads":{"thighs":12.0,"chest":15.0}}}}"#).unwrap();
    match State::load(&old).unwrap() {
        Opened::Project(s, _) => {
            assert_eq!((s.suit.mark_color, s.suit.sock_color, s.suit.digi), (Pick(None), Pick(None), true));
            assert_eq!(s.furs.get(MARKS).unwrap().color, [0.1, 0.2, 0.3]);
            assert!((s.suit.digi_calf - 1.2).abs() < 1e-5 && (s.suit.hock - 0.42).abs() < 1e-5);
            // thicker pads than there are today are only as thick as the limit
            assert_eq!((s.suit.foam().thighs, s.suit.foam().chest), (8.0, 9.0));
        }
        Opened::Client(_) => panic!("read as a client"),
    }
    std::fs::write(&old, "{\"some\": 1}").unwrap();
    assert!(State::load(&old).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_suit_has_all_girths_and_sensible_yardage() {
    let tails = [TailStyle::Fox, TailStyle::Husky, TailStyle::Cat, TailStyle::Raccoon, TailStyle::Bunny, TailStyle::Dragon];
    std::thread::scope(|s| {
        for (i, tail) in tails.into_iter().enumerate() {
            s.spawn(move || {
                for base in [BodyBase::Female, BodyBase::Male] {
                    let who = format!("{tail:?} {base:?}");
                    let mut st = animal(base, i % SIZES.len(), tail);
                    st.suit.covers = Cover::ALL[if i < 4 { 0 } else { i % 4 + 2 }];
                    st.suit.filling.liner = i % 2 == 0;
                    pad(&mut st.suit, PADDING[i]);
                    st.suit.digi = true;
                    st.suit.filling.make = if i % 3 == 0 { Make::Foam } else { Make::Print };
                    let mut b = build(&st, false, None);
                    let before: Vec<f32> = b.yardage.iter().map(|y| y.metres).collect();
                    b.pack();
                    for (y, was) in b.yardage.iter().zip(before) {
                        assert!(y.metres <= was + 1e-3 && y.filled > 0.08 && y.filled < 1.0, "{who} {}: {was} to {} m, {} filled", y.name, y.metres, y.filled);
                    }
                    let (foam, liner) = (&b.padding.foam, &b.padding.liner);
                    assert_eq!((foam.garments.is_empty(), liner.garments.is_empty()), (st.suit.filling.make == Make::Print, !st.suit.filling.liner), "{who}");
                    for (y, flats, n) in b.yardage.iter().map(|y| (y, &b.flats, 0)).chain(foam.yardage.iter().map(|y| (y, &foam.flats, foam.garments[0].panels.len()))).chain(liner.yardage.iter().map(|y| (y, &liner.flats, liner.garments[0].panels.len()))) {
                        assert!(n == 0 || y.pieces.len() == n);
                        lie_apart(&format!("{who} {}", y.name), y, flats);
                    }
                    assert_eq!(b.yardage.iter().map(|y| y.pieces.len()).sum::<usize>(), b.garments.iter().map(|g| g.panels.len()).sum::<usize>(), "{who}");
                    for r in b.fit.iter().filter(|r| st.suit.covers.body() || match r.name {
                        "Bust / chest" => false,
                        "Upper arm" | "Wrist" => st.suit.covers.arms(),
                        _ => true,
                    }) {
                        let (g, p) = (r.garment.unwrap_or_else(|| panic!("{who}: {} has no girth", r.name)), r.padded.unwrap_or(r.avatar));
                        assert!(g > p + if r.name == "Waist" { -0.5 } else { 1.0 } && g < p + 22.0, "{who} {}: {g} over {p}", r.name);
                    }
                    let all: f32 = b.yardage.iter().map(|y| y.metres).sum();
                    let area: f32 = b.garments.iter().flat_map(|g| &g.panels).map(|p| p.area()).sum();
                    assert!(all * 100.0 * ROLL > area && all < 8.0, "{who}: {all} m for {area} cm²");
                    for (g, f) in b.garments.iter().zip(&b.flats) {
                        unfolds_well(&who, g, f);
                    }
                }
            });
        }
    });
}

/// How far two outlines are from each other, 0 when one is on the other.
fn apart(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    if crate::marks::within(a, b[0]) || crate::marks::within(b, a[0]) {
        return 0.0;
    }
    let near = |a: &[[f64; 2]], b: &[[f64; 2]]| a.iter().map(|&q| crate::marks::gap(b, q, 1.0)).fold(f64::MAX, f64::min);
    near(a, b).min(near(b, a))
}

/// Pieces on a roll are on it as a whole, with room for the seam allowance, and none is on another.
fn lie_apart(who: &str, y: &Yardage, flats: &[Vec<Option<Flat>>]) {
    let rims: Vec<Vec<[f64; 2]>> = y
        .pieces
        .iter()
        .map(|l| {
            let f = flats[l.garment][l.panel].as_ref().unwrap();
            f.rim.iter().map(|&i| l.place(f.uv[i])).map(|(x, d)| [x as f64, d as f64]).collect()
        })
        .collect();
    let edge = (y.lay.allowance) as f64;
    for (i, r) in rims.iter().enumerate() {
        for q in r {
            assert!(q[0] > edge + SELVAGE as f64 - 0.2 && q[0] < (ROLL - SELVAGE) as f64 - edge + 0.2 && q[1] > edge - 0.2 && q[1] < y.metres as f64 * 100.0 - edge + 0.2, "{who}: {q:?} is off the {} m of the roll", y.metres);
        }
        for (k, o) in rims[..i].iter().enumerate() {
            let d = apart(r, o);
            assert!(d > 2.0 * edge + y.lay.apart as f64 * 0.7, "{who}: pieces {i} and {k} are {d} cm apart");
        }
    }
}

#[test]
fn pieces_are_laid_out_side_by_side() {
    assert_eq!(lay_out(&[(70.0, 100.0), (70.0, 80.0)], 150.0).1, 100.0);
    assert_eq!(lay_out(&[(80.0, 100.0), (80.0, 80.0)], 150.0).1, 180.0);
    // the short one goes on top of the shorter neighbour
    assert_eq!(lay_out(&[(70.0, 100.0), (70.0, 60.0), (70.0, 30.0)], 150.0).1, 100.0);
    assert_eq!(lay_out(&[(200.0, 50.0)], 150.0).1, 100.0);
    assert_eq!(lay_out(&[], 150.0).1, 0.0);
}

/// Pieces that fall apart when a mesh is cut along `cuts`, each with its Euler number.
fn cut_pieces(faces: &[Vec<usize>], cuts: &std::collections::HashSet<(usize, usize)>) -> Vec<i32> {
    let key = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut at: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (i, f) in faces.iter().enumerate() {
        for k in 0..f.len() {
            at.entry(key(f[k], f[(k + 1) % f.len()])).or_default().push(i);
        }
    }
    for c in cuts {
        assert!(at.contains_key(c), "a cut is not an edge of the mesh");
    }
    let mut piece = vec![usize::MAX; faces.len()];
    let mut out = Vec::new();
    for s in 0..faces.len() {
        if piece[s] != usize::MAX {
            continue;
        }
        let id = out.len();
        piece[s] = id;
        let mut todo = vec![s];
        let mut mine = vec![];
        while let Some(i) = todo.pop() {
            mine.push(i);
            let f = &faces[i];
            for k in 0..f.len() {
                let e = key(f[k], f[(k + 1) % f.len()]);
                if !cuts.contains(&e) {
                    for &j in &at[&e] {
                        if piece[j] == usize::MAX {
                            piece[j] = id;
                            todo.push(j);
                        }
                    }
                }
            }
        }
        // corners that stay together after cutting are one point of the flat piece
        let first: HashMap<usize, usize> = mine.iter().scan(0, |n, &i| { let o = *n; *n += faces[i].len(); Some((i, o)) }).collect();
        let total: usize = mine.iter().map(|&i| faces[i].len()).sum();
        let mut up: Vec<usize> = (0..total).collect();
        fn root(up: &mut [usize], mut i: usize) -> usize {
            while up[i] != i {
                up[i] = up[up[i]];
                i = up[i];
            }
            i
        }
        let mut edges = total;
        for &i in &mine {
            let f = &faces[i];
            for k in 0..f.len() {
                let e = key(f[k], f[(k + 1) % f.len()]);
                for &j in at[&e].iter().filter(|&&j| j > i && !cuts.contains(&e)) {
                    edges -= 1;
                    for v in [e.0, e.1] {
                        let corner = |q: usize| first[&q] + faces[q].iter().position(|&x| x == v).unwrap();
                        let (x, y) = (root(&mut up, corner(i)), root(&mut up, corner(j)));
                        up[x] = y;
                    }
                }
            }
        }
        let points = (0..total).filter(|&i| up[i] == i).count();
        out.push(points as i32 - edges as i32 + mine.len() as i32);
    }
    out
}

/// A Ferret Pattern project falls apart into exactly the pattern pieces, none a tube or a ball, all
/// unfolded and laid out on their rolls.
fn opens_flat(t: &str, b: Sheet) {
    assert!(t.starts_with("FERRETPATTERN 2\n"));
    let nums = |l: &str| l.split_whitespace().skip(1).map(|x| x.parse::<usize>().unwrap()).collect::<Vec<_>>();
    let faces: Vec<Vec<usize>> = t.lines().filter(|l| l.starts_with("f ")).map(nums).collect();
    let cuts: std::collections::HashSet<(usize, usize)> = t.lines().filter(|l| l.starts_with("s ")).map(|l| (nums(l)[0], nums(l)[1])).collect();
    let pieces = cut_pieces(&faces, &cuts);
    let panels: usize = b.garments.iter().map(|g| g.panels.len()).sum();
    assert_eq!(pieces.len(), panels);
    assert!(pieces.iter().all(|&e| e == 1), "{pieces:?}");
    // the seams as drawn lines: they run along the cut edges, point by point, and nothing is left
    // that would make Ferret Pattern cut again
    let tris: Vec<[usize; 3]> = faces.iter().flat_map(|f| (1..f.len() - 1).map(|k| [f[0], f[k], f[k + 1]])).collect();
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut known = std::collections::HashSet::new();
    for t in &tris {
        edges.extend((0..3).map(|k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]))).filter(|e| known.insert(*e)));
    }
    assert!(t.contains("\ndver 2\n"));
    let on: Vec<usize> = t.lines().filter(|l| l.starts_with("cpbase ")).flat_map(nums).collect();
    assert!(on.iter().copied().eq(0..faces.len()));
    let cut_by: Vec<Vec<usize>> = t.lines().filter(|l| l.starts_with("cedges ")).map(nums).collect();
    let mut curves: Vec<(bool, Vec<usize>)> = Vec::new();
    for c in t.split("\ncurve ").skip(1) {
        let head: Vec<&str> = c.lines().next().unwrap().split(' ').collect();
        let mut on: Vec<usize> = c.lines().skip(1).map_while(|l| l.strip_prefix("cpt ")).map(|l| nums(&format!("- {l}"))).map(|p| tris[p[0]][p[1..].iter().position(|&x| x == 1).unwrap()]).collect();
        if head[2] == "1" {
            on.insert(0, on[on.len() - 1]);
        }
        curves.push((head[0] == "seam", on));
    }
    let count = |f: fn(&Garment) -> usize| b.garments.iter().map(f).sum::<usize>();
    assert_eq!((curves.iter().filter(|c| c.0).count(), curves.len()), (count(|g| g.seams.len()), count(|g| g.seams.len() + g.marks.len())));
    assert_eq!(curves.len(), cut_by.len());
    // lines that only show where something goes cut nothing
    let marked: std::collections::HashSet<usize> = t.lines().filter(|l| l.starts_with("cmark ")).flat_map(nums).collect();
    assert!(marked.iter().all(|&e| !cuts.contains(&edges[e])));
    for (k, ((_, c), e)) in curves.iter().zip(&cut_by).enumerate() {
        assert_eq!(e[0], k);
        assert!(c.windows(2).map(|w| (w[0].min(w[1]), w[0].max(w[1]))).eq(e[1..].iter().map(|&i| edges[i])), "line {k}");
    }
    assert_eq!(cut_by.iter().zip(&curves).filter(|c| c.1.0).flat_map(|e| &e.0[1..]).map(|&i| edges[i]).collect::<std::collections::HashSet<_>>(), cuts);
    assert_eq!(cut_by.iter().zip(&curves).filter(|c| !c.1.0).flat_map(|e| &e.0[1..]).copied().collect::<std::collections::HashSet<_>>(), marked);
    // every piece is there, unfolded, inside its roll and clear of the others
    let mut there = 0;
    let mut lines = t.lines();
    while let Some(l) = lines.next() {
        let Some(l) = l.strip_prefix("piece ") else { continue };
        let w: Vec<f32> = l.split(' ').take(4).map(|x| x.parse().unwrap()).collect();
        let fabric: usize = lines.next().unwrap().strip_prefix("pfab ").unwrap().parse().unwrap();
        assert!(lines.next().unwrap().starts_with("pgrain "));
        let uv: Vec<f32> = lines.next().unwrap().strip_prefix("uv ").unwrap().split(' ').map(|x| x.parse().unwrap()).collect();
        assert_eq!(uv[0] as usize * 2 + 1, uv.len());
        let (s, c) = w[1].sin_cos();
        let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for q in uv[1..].chunks(2) {
            let (x, y) = (c * q[0] - s * q[1] + w[2], s * q[0] + c * q[1] + w[3]);
            r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
        }
        let x0 = fabric as f32 * (ROLL + 20.0);
        let long = (b.yardage[fabric].metres * 2.0).ceil() * 50.0;
        let edge = b.yardage[fabric].lay.allowance - 0.1;
        assert!(r[0] > x0 + SELVAGE + edge && r[2] < x0 + ROLL - SELVAGE - edge && r[3] < -edge && r[1] > edge - long, "{l}: {r:?} on {long}");
        // where the layout has it, turned as it is there
        let y = &b.yardage[fabric];
        let me = y.pieces.iter().find(|p| l.ends_with(&format!(" {}", b.garments[p.garment].panels[p.panel].name))).unwrap_or_else(|| panic!("{l} is on another roll"));
        let f = b.flats[me.garment][me.panel].as_ref().unwrap();
        let on: Vec<(f32, f32)> = f.rim.iter().map(|&i| me.place(f.uv[i])).collect();
        let far = |v: fn(&(f32, f32)) -> f32| (on.iter().map(v).fold(f32::MAX, f32::min), on.iter().map(v).fold(f32::MIN, f32::max));
        let ((x1, x2), (d1, d2)) = (far(|q| q.0), far(|q| q.1));
        assert!((r[0] - x0 - x1).abs() < 0.6 && (r[2] - x0 - x2).abs() < 0.6 && (r[3] + d1).abs() < 0.6 && (r[1] + d2).abs() < 0.6, "{l}: {r:?} instead of {x1} to {x2}, {d1} to {d2}");
        there += 1;
    }
    assert_eq!(there, panels);
    for y in b.yardage {
        lie_apart(&y.name, y, b.flats);
    }
}

#[test]
fn exports_are_complete_and_open_flat() {
    let dir = std::env::temp_dir().join(format!("avatar-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = State::default();
    st.pick_top(TopStyle::Fursuit);
    st.pick_tail(TailStyle::Raccoon);
    pad(&mut st.suit, PADDING[0]);
    st.suit.digi = true;
    st.suit.filling.liner = true;
    let mut print = build(&st, false, None);
    st.suit.filling.make = Make::Foam;
    let mut b = build(&st, false, None);
    std::thread::scope(|s| {
        s.spawn(|| print.pack());
        s.spawn(|| b.pack());
    });
    let everything = ExportOptions { items: Item::ALL.to_vec(), ..Default::default() };
    let (parts, shells) = (&print.padding.solids, &print.padding.shells);
    assert_eq!(shells.len(), parts.iter().filter(|c| !c.tail).count());
    assert!(print.padding.foam.garments.is_empty() && !b.padding.foam.garments.is_empty() && b.padding.solids.len() == parts.len());
    // the filling is either printed or cut from sheets, and never both
    for (b, extra, separate) in [(&print, 1 + parts.len() + shells.len(), false), (&b, 4, true)] {
        let opt = ExportOptions { separate_panels: separate, ..everything.clone() };
        // the list that is shown first is what is written
        let said: Vec<_> = files(b, "suit", &opt).into_iter().map(|f| dir.join(f.name)).collect();
        assert!(said.iter().all(|f| b.st.suit.filling.make == Make::Foam || !f.exists()));
        let files = export(&dir.join("suit.obj"), b, &opt).unwrap();
        assert_eq!(files, said);
        assert_eq!(files.len(), 5 + extra + 3 + 4, "{files:?}");
        assert!(files.iter().all(|f| f.exists()));
        match State::load(&dir.join("suit.avatar")).unwrap() {
            Opened::Project(s, _) => assert_eq!(*s, b.st),
            Opened::Client(_) => panic!("read as a client"),
        }
        for f in files.iter().filter(|f| f.extension().is_some_and(|e| e == "obj")) {
            let t = std::fs::read_to_string(f).unwrap();
            let n = t.lines().filter(|l| l.starts_with("v ")).count();
            assert_eq!(n, t.lines().filter(|l| l.starts_with("vn ")).count());
            assert!(n > 100);
            for l in t.lines().filter(|l| l.starts_with("f ") || l.starts_with("l ")) {
                assert!(l.split_whitespace().skip(1).all(|i| (1..=n).contains(&i.split('/').next().unwrap().parse().unwrap())), "{l}");
            }
        }
        let sheet: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("suit.seams.json")).unwrap()).unwrap();
        assert_eq!(sheet["garments"][0]["seams"].as_array().unwrap().len(), b.garments[0].seams.len());
        assert!(sheet["suit"]["digi"].as_bool().unwrap());
    }
    let t = std::fs::read_to_string(dir.join("suit.fpat")).unwrap();
    opens_flat(&t, b.sheet());
    opens_flat(&std::fs::read_to_string(dir.join("suit_liner.fpat")).unwrap(), b.padding.liner.sheet());
    // the filling: every part an object in the mesh, and a file of its own that is as large in mm
    let obj = std::fs::read_to_string(dir.join("suit_filling.obj")).unwrap();
    let names: Vec<&str> = obj.lines().filter_map(|l| l.strip_prefix("o ")).collect();
    assert_eq!(names, parts.iter().map(|c| c.name.replace(' ', "_")).collect::<Vec<_>>());
    assert!(names.contains(&"Thigh_L") && names.contains(&"Thigh_R") && names.contains(&"Calf_L") && names.contains(&"Belly") && names.contains(&"Tail"), "{names:?}");
    for (c, folder) in parts.iter().map(|c| (c, "suit_filling_stl")).chain(shells.iter().map(|c| (c, "suit_liner_stl"))) {
        let t = std::fs::read(dir.join(folder).join(format!("{}.stl", c.name.replace(' ', "_")))).unwrap();
        let n = u32::from_le_bytes(t[80..84].try_into().unwrap()) as usize;
        assert!(!t.starts_with(b"solid") && t.len() == 84 + n * 50 && n > c.mesh.quads.len(), "{}", c.name);
        let at = |k: usize| f32::from_le_bytes(t[k..k + 4].try_into().unwrap());
        let (mut lo, mut hi, mut vol) = ([f32::MAX; 3], [f32::MIN; 3], 0.0f64);
        for i in 0..n {
            let v: [V3; 3] = std::array::from_fn(|j| std::array::from_fn::<f32, 3, _>(|a| at(84 + i * 50 + 12 + j * 12 + a * 4))).map(|q| v3(q[0], q[1], q[2]));
            for p in v {
                for (a, x) in [p.x, p.y, p.z].into_iter().enumerate() {
                    (lo[a], hi[a]) = (lo[a].min(x), hi[a].max(x));
                }
            }
            vol += v[0].dot(v[1].cross(v[2])) as f64 / 6e6;
        }
        assert!(lo[2].abs() < 1e-3 && (hi[2] - c.size.y * 10.0).abs() < 0.1 && (hi[0] - lo[0] - c.size.x * 10.0).abs() < 0.1, "{}: {lo:?} to {hi:?}", c.name);
        assert!((vol as f32 / c.litres - 1.0).abs() < 0.01, "{}: {vol} litres", c.name);
    }
    let foam = std::fs::read_to_string(dir.join("suit_foam.fpat")).unwrap();
    opens_flat(&foam, b.padding.foam.sheet());
    for (f, g) in [(&foam, "fabric 150 1 0 "), (&t, "fabric 150 1 1 ")] {
        assert!(f.contains(g), "{:?}", f.lines().find(|l| l.starts_with("fabric ")));
    }
    // the drawing has every piece, in true size, with a letter on both sides of every seam
    let svg = std::fs::read_to_string(dir.join("suit_foam.svg")).unwrap();
    let g = &b.padding.foam.garments[0];
    assert_eq!(svg.matches("<g id=").count(), g.panels.len());
    // every mark is there twice, with its number
    let a = &b.padding.foam.assembly;
    // on a picture from the front no letter shows from the other side of the body
    let cam = |yaw| crate::render::Camera { yaw, pitch: 0.0, dist: 420.0, target: v3(0.0, 80.0, 0.0), fov: 0.6, clip: crate::render::FAR, close: crate::render::FAR };
    let shown = |yaw| a.tags(g, Some(&b.person.body), &cam(yaw), (600.0, 800.0), 20.0).into_iter().map(|t| a.joins[t.0].place).collect::<Vec<_>>();
    let (front, back) = (shown(0.0), shown(3.14));
    assert!(front.contains(&"at the front") && !front.contains(&"at the back") && !front.contains(&"around the base"), "{front:?}");
    assert!(back.contains(&"at the back") && !back.contains(&"at the front"), "{back:?}");
    let marks: usize = a.joins.iter().map(|j| j.marks.len() * 2).sum();
    assert!(marks > g.seams.len() * 6 && svg.matches("class=\"mark\"").count() == marks && svg.matches("class=\"no\"").count() == marks);
    for j in &a.joins {
        for m in 1..=j.marks.len() {
            assert_eq!(svg.matches(&format!(">{}{m}</text>", j.letter)).count(), 2, "{}{m}", j.letter);
        }
    }
    assert_eq!(svg.matches("this side out").count(), g.panels.len());
    assert!(svg.contains("open edge") && svg.contains("10 cm: check the size"));
    // the guide has four pictures, all pieces and all steps, and the work sheet has the steps
    let guide = std::fs::read_to_string(dir.join("suit_foam_guide.html")).unwrap();
    assert_eq!((guide.matches("data:image/png;base64,").count(), guide.matches("<g id=").count(), guide.matches("class=\"l\"").count()), (4, g.panels.len(), a.joins.len()));
    assert!(guide.ends_with("</html>\n") && !guide.split("<h2").last().unwrap().contains("NaN") && !guide.contains("{thick}"));
    let work = std::fs::read_to_string(dir.join("suit_worksheet.txt")).unwrap();
    for (part, steps) in a.steps(g, false, |cm| format!("{cm:.0} cm")) {
        assert!(guide.contains(&format!("<h3>{part}</h3>")) && work.contains(&part) && steps.iter().all(|t| work.contains(t)), "{part}");
    }
    assert!(svg.starts_with("<svg") && svg.ends_with("</svg>\n") && svg.matches("<g").count() == svg.matches("</g>").count() && !svg.contains("NaN"));
    for (p, f) in g.panels.iter().zip(&b.padding.foam.flats[0]) {
        let at = svg.find(&format!("<g id=\"{}\"", p.name.replace(' ', "_"))).unwrap_or_else(|| panic!("no {}", p.name));
        let sew = svg[at..].split("class=\"cut\" d=\"M").nth(1).unwrap().split('Z').next().unwrap();
        let pts: Vec<(f32, f32)> = sew.split('L').map(|q| q.split_once(' ').unwrap()).map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap())).collect();
        let span = |v: fn(&(f32, f32)) -> f32| pts.iter().map(v).fold(f32::MIN, f32::max) - pts.iter().map(v).fold(f32::MAX, f32::min);
        let size = f.as_ref().unwrap().size;
        assert!((span(|q| q.0) - size.0 * 10.0).abs() < 1.0 && (span(|q| q.1) - size.1 * 10.0).abs() < 1.0, "{}: {} by {} mm, {size:?} cm", p.name, span(|q| q.0), span(|q| q.1));
    }
    // liner pieces have a seam allowance and are sewn
    let sewn = std::fs::read_to_string(dir.join("suit_liner.svg")).unwrap();
    let l = &b.padding.liner;
    assert_eq!((sewn.matches("class=\"cut\"").count() >= l.garments[0].panels.len(), sewn.matches("class=\"sew\"").count()), (true, l.garments[0].panels.len()));
    assert!(work.contains("Sew ") && work.contains("Liner "), "{work}");
    // the sheets to print are real PDF files of the paper that was asked for
    for (name, plan) in [("suit_foam.pdf", Plan::foam(&b)), ("suit_liner.pdf", Plan::liner(&b)), ("suit_pattern.pdf", Plan::cloth(&b))] {
        let plan = plan.unwrap();
        for (paper, w, h) in [(Paper::Letter, 612.0, 792.0), (Paper::A4, 595.28, 841.89)] {
            let (t, pages) = pdf(&plan, paper, |cm| format!("{cm:.0} cm"));
            assert!(paper != Paper::Letter || t == std::fs::read(dir.join(name)).unwrap(), "{name}");
            let t = String::from_utf8_lossy(&t);
            assert!(t.starts_with("%PDF-1.") && t.trim_end().ends_with("%%EOF") && t.matches("/Type /Page ").count() == pages, "{name}: {pages}");
            let at = t.find("/MediaBox [").unwrap() + 11;
            let size: Vec<f64> = t[at..].split(']').next().unwrap().split_whitespace().map(|x| x.parse().unwrap()).collect();
            assert!((size[2] - w).abs() < 0.1 && (size[3] - h).abs() < 0.1, "{name}: {size:?}");
            // never more paper than a grid over the whole roll would take
            let sheets: f32 = plan.sheet.yardage.iter().map(|y| (y.metres * 100.0 / 24.0).ceil() * 8.0).sum();
            assert!(pages > 2 && (pages as f32) < sheets * 1.6 + 6.0, "{name}: {pages} pages against {sheets}");
        }
    }
    // only what is ticked, and nothing that is not there
    let only = |i: &[Item]| ExportOptions { items: i.to_vec(), ..Default::default() };
    assert_eq!(files(&print, "x", &only(&[Item::PrintStl])).len(), parts.len());
    assert!(files(&b, "x", &only(&[Item::PrintStl, Item::PrintObj, Item::LinerStl])).is_empty());
    st.suit.padded = false;
    let tail = build(&st, false, None);
    assert!(tail.padding.liner.garments.is_empty());
    assert_eq!(export(&dir.join("tail.obj"), &tail, &ExportOptions::default()).unwrap().len(), 8);
    st.pick_tail(TailStyle::None);
    let bare = build(&st, false, None);
    assert_eq!(export(&dir.join("bare.obj"), &bare, &ExportOptions::default()).unwrap().len(), 6);
    // with nothing on, the avatar and its measurements can still be written
    let nobody = build(&State::default(), false, None);
    assert!(nobody.garments.is_empty() && nobody.padding.solids.is_empty());
    assert_eq!(export(&dir.join("avatar.obj"), &nobody, &ExportOptions::default()).unwrap().len(), 2);
    assert!(export(&dir.join("avatar.obj"), &nobody, &only(&[Item::Garment])).is_err());
    // the pile runs down the body, so an upright body piece has to be turned over
    let turn = |n: &str| t.lines().find(|l| l.starts_with("piece ") && l.ends_with(n)).unwrap().split(' ').nth(6).unwrap().parse::<f32>().unwrap();
    assert!((turn(" Front L") - 180.0).abs() < 25.0 && (turn(" Belly") - 180.0).abs() < 25.0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_girth_is_measured_around_the_whole_garment() {
    let b = build(&suited(Measurements::sized(BodyBase::Female, 2), TopStyle::Spandex), true, None);
    let g = &b.garments[0];
    let lm = b.person.body.lm;
    let up = v3(0.0, 1.0, 0.0);
    let hip = g.girth_at(|n| !n.starts_with("Sleeve"), v3(0.0, lm.hip, 0.0), up, false).unwrap();
    assert!((hip - 96.0 - 0.25 * TAU).abs() < 2.0, "{hip}");
    // above the collar there is no garment
    assert!(g.girth_at(|_| true, v3(0.0, lm.height - 5.0, 0.0), up, false).is_none());
}

/// Uses the window like a person: looks for texts, clicks, drags and types.
struct Hand {
    ctx: egui::Context,
    app: FitApp,
    size: egui::Vec2,
    time: f64,
    out: Vec<egui::epaint::ClippedShape>,
    /// the person clicks the window's X
    close: bool,
    asked: Vec<egui::ViewportCommand>,
}

impl Hand {
    fn new(size: [f32; 2], args: Args) -> Hand {
        let ctx = egui::Context::default();
        let app = FitApp::new(&ctx, args);
        let mut h = Hand { ctx, app, size: size.into(), time: 0.0, out: vec![], close: false, asked: vec![] };
        h.frames(3);
        h
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        let mut root = egui::ViewportInfo::default();
        if std::mem::take(&mut self.close) {
            root.events.push(egui::ViewportEvent::Close);
        }
        let input = egui::RawInput { viewports: [(egui::ViewportId::ROOT, root)].into_iter().collect(), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)), time: Some(self.time), events, ..Default::default() };
        self.time += 0.05;
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
        self.asked = out.viewport_output.remove(&egui::ViewportId::ROOT).map_or(vec![], |v| v.commands);
        self.out = out.shapes;
    }
    fn frames(&mut self, n: usize) {
        (0..n).for_each(|_| self.frame(vec![]));
    }
    /// Wait for the background builder.
    fn settle(&mut self) {
        let t = std::time::Instant::now();
        while !self.app.is_current() {
            assert!(t.elapsed().as_secs() < 40, "never finished building: {}", self.app.status);
            self.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    fn texts(&self) -> Vec<(String, egui::Rect, egui::Rect)> {
        fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
                egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.galley.rect.translate(t.pos.to_vec2()), clip)),
                _ => {}
            }
        }
        let mut out = vec![];
        self.out.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut out));
        out
    }
    fn find(&self, text: &str) -> egui::Pos2 {
        let all = self.texts();
        let hit = all.iter().rev().find(|t| t.0.trim() == text && t.2.contains(t.1.center()));
        hit.unwrap_or_else(|| panic!("\"{text}\" is not among {:?}", all.iter().map(|t| &t.0).collect::<Vec<_>>())).1.center()
    }
    fn press(&mut self, pos: egui::Pos2, pressed: bool) {
        self.frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
    }
    fn click_at(&mut self, p: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(p)]);
        self.press(p, true);
        self.press(p, false);
        // not a double click next time
        self.time += 1.0;
        self.frames(2);
    }
    fn click(&mut self, text: &str) {
        self.click_at(self.find(text));
    }
    fn scroll(&mut self, at: egui::Pos2, by: f32) {
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, by), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() }]);
        self.frames(30);
    }
    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        for pressed in [true, false] {
            let held = if pressed { modifiers } else { Default::default() };
            self.frame(vec![egui::Event::ModifiersChanged(held), egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: held }]);
        }
    }
}

const CTRL: egui::Modifiers = egui::Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

#[test]
fn window_clicks_types_drags_and_undoes() {
    let mut h = Hand::new([1500.0, 940.0], Args::default());
    // nothing is on at first, and the measurements are folded away
    h.settle();
    assert!(h.app.built.garments.is_empty());
    assert!(!h.texts().iter().any(|t| t.0 == "Height" || t.0 == "Waist"));
    // pick the padded suit from the list of tops, which is the first of the two lists
    let top = h.texts().iter().filter(|t| t.0 == "None").map(|t| t.1.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    h.click_at(top);
    h.click("Fursuit");
    assert_eq!(h.app.st.top.style, TopStyle::Fursuit);
    h.settle();
    assert_eq!(h.app.built.garments[0].name, "Fursuit");
    assert!(h.app.has_changes());
    // it is shown without its fur, to see the shape and the seams
    assert!(!h.app.layers.fur);
    // tails are in one list on a tab of their own, which is there only with a tail
    let first = h.app.st.clone();
    let there = |h: &Hand, tab: &str| h.texts().iter().any(|t| t.0 == tab && (t.1.center().y - main_tab(h, "Export").y).abs() < 2.0);
    assert!(there(&h, "Tail") && !there(&h, "Padding") && !there(&h, "Paws"));
    h.click("Tail");
    assert!(h.app.st.tail.style == TailStyle::None && !there(&h, "Tail"));
    h.click("Tail");
    assert!(h.app.st == first && there(&h, "Tail"));
    h.click_at(main_tab(&h, "Tail"));
    h.click(first.tail.style.label());
    h.click(TailStyle::Raccoon.label());
    let raccoon = h.app.st.clone();
    assert_eq!((raccoon.tail.style, &raccoon.furs), (TailStyle::Raccoon, &first.furs));
    h.click(TailStyle::Raccoon.label());
    h.click("Bunny");
    assert_eq!(h.app.st.tail.style, TailStyle::Bunny);
    // two steps back, one forward
    h.click("Edit");
    h.click("Undo");
    assert_eq!(h.app.st, raccoon);
    h.key(egui::Key::Z, CTRL);
    assert_eq!(h.app.st, first);
    h.key(egui::Key::Y, CTRL);
    assert_eq!(h.app.st, raccoon);
    h.settle();

    // dragging a slider shows drafts on the way and is one step to undo
    h.click_at(main_tab(&h, "Outfit"));
    h.frames(2);
    h.click("Padding");
    h.click_at(main_tab(&h, "Padding"));
    assert!(h.app.st.suit.on == PadsOn::default() && h.app.st.suit.padded);
    h.click("Hips");
    assert!(h.app.st.suit.on == PadsOn { hips: true, ..Default::default() } && h.app.st.suit.pads.hips < 6.0);
    let raccoon = h.app.st.clone();
    h.settle();
    let y = h.find("Hips").y;
    let (x0, x1) = (h.size.x - 185.0, h.size.x - 95.0);
    h.press(egui::pos2(x0, y), true);
    let mut drafts = 0;
    let t = std::time::Instant::now();
    for i in 0.. {
        if i > 45 && (drafts > 0 || t.elapsed().as_secs() > 20) {
            break;
        }
        h.frame(vec![egui::Event::PointerMoved(egui::pos2(x0 + (x1 - x0) * (i as f32 / 40.0).min(1.0), y))]);
        std::thread::sleep(std::time::Duration::from_millis(8));
        drafts += usize::from(h.app.built.draft && h.app.built.st != raccoon);
    }
    let hips = h.app.st.suit.pads.hips;
    assert!(hips > 7.0, "{hips}");
    assert!(drafts > 0, "nothing was shown while dragging");
    h.press(egui::pos2(x1, y), false);
    h.settle();
    assert!(!h.app.built.draft && h.app.built.st.suit.pads.hips == hips);
    h.key(egui::Key::Z, CTRL);
    assert_eq!(h.app.st, raccoon);

    // only the sleeves, then padding off and on
    h.click("Outfit");
    h.click("Full suit");
    h.click("Sleeves");
    h.settle();
    assert_eq!(h.app.built.garments[0].name, "Fursuit sleeves");
    h.click("Sleeves");
    h.click("Full suit");
    h.click("Padding");
    h.settle();
    assert!(h.app.built.litres < 0.1 && !there(&h, "Padding"));
    h.click("Padding");
    h.settle();
    assert!(h.app.built.litres > 1.5 && h.app.st == raccoon, "{}", h.app.built.litres);
    h.click_at(main_tab(&h, "Padding"));
    h.frames(2);
    // digitigrade legs are one switch, with their settings below it
    assert!(!h.texts().iter().any(|t| t.0 == "Thighs"));
    h.click("Digitigrade legs");
    h.settle();
    h.find("Calves");
    h.find("Hock");
    assert!(h.app.st.suit.digi && h.app.st.suit.on.thighs && h.app.st.suit.on.calves && h.app.built.padding.solids.iter().any(|c| c.name == "Calf L"));
    h.click("Outfit");
    h.click("Full suit");
    h.click("No calves");
    h.settle();
    assert!(h.app.built.garments[0].edges.iter().any(|e| e.name == "Below knee R"));
    h.click_at(main_tab(&h, "Padding"));
    h.frames(2);
    assert!(!h.texts().iter().any(|t| t.0 == "Calves" || t.0 == "Hock"));
    h.click("Digitigrade legs");
    assert!(h.app.st.suit.on == PadsOn { hips: true, ..Default::default() } && !h.app.st.suit.digi);
    h.click("Outfit");
    h.click("No calves");
    h.click("Full suit");
    h.settle();
    assert_eq!(h.app.st, raccoon);

    // what is switched all the time has its own buttons, and the rest is in one menu that stays open
    let bar = |h: &Hand, name: &str| h.texts().iter().filter(|t| t.0 == name).map(|t| t.1.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("no {name}"));
    let was = h.app.layers;
    for name in ["Filling", "Fur", "See-through"] {
        assert!((bar(&h, name).y - h.find("👁 Visibility ▾").y).abs() < 4.0, "{name} is not in the top bar");
    }
    h.click("👁 Visibility ▾");
    for name in ["Fur", "See-through"] {
        assert_eq!(h.texts().iter().filter(|t| t.0 == name).count(), 1, "{name}");
    }
    h.click("Pieces");
    h.click("Tape lines");
    assert!(h.app.layers.panels != was.panels && h.app.layers.tapes != was.tapes && h.app.layers.seams == was.seams);
    h.click("Pieces");
    h.click("Tape lines");
    h.key(egui::Key::Escape, Default::default());
    h.frames(2);
    assert!(!h.texts().iter().any(|t| t.0 == "Tape lines"));
    h.click("Fur");
    assert!(h.app.layers == Layers { fur: !was.fur, ..was });
    // filling under a closed suit would not be seen
    h.click_at(bar(&h, "Filling"));
    assert!(h.app.layers.padding && h.app.layers.see_through);
    h.click("See-through");
    assert!(h.app.layers.padding && !h.app.layers.see_through);
    h.click_at(bar(&h, "Filling"));
    h.click("Fur");
    assert!(h.app.layers == was);

    // arms and legs have colors of their own
    h.click("Colors");
    for t in ["Fur palette", "Body", "Arms", "Legs", "Main color", "Belly width", "Arm markings", "Leg markings"] {
        h.find(t);
    }

    // how the filling is made is one choice, and it can be made before there is any
    h.click("Filling");
    h.click("Foam sheets");
    h.settle();
    assert!(h.app.built.padding.foam.garments[0].panels.iter().any(|p| p.name.starts_with("Tail")));
    // all marks and steps in a window of their own, from a click on the preview
    h.frames(2);
    assert!(!h.app.built.padding.foam.assembly.joins.is_empty());
    let below = h.find("Preview: what will be exported") + egui::vec2(20.0, 80.0);
    h.click_at(below);
    h.frames(6);
    assert!(h.app.pieces_open);
    h.find("Foam pieces");
    h.app.pieces_open = false;
    h.frames(2);
    h.click("3D print");
    h.settle();
    h.frames(2);
    assert_eq!(h.app.st.suit.filling.make, Make::Print);
    // the preview of the parts turns, and a click shows it large
    let below = h.find("Preview: what will be exported") + egui::vec2(20.0, 120.0);
    h.click_at(below);
    h.frames(3);
    h.find("Parts to print");
    h.app.pieces_open = false;
    h.click("Make a liner for the padding");
    h.settle();
    assert!(!h.app.built.padding.shells.is_empty());
    for (tab, shown) in [("Liner, fabric", Shown::Liner), ("Liner, printed", Shown::Shells), ("Padding", Shown::Padding)] {
        h.frames(2);
        let y = h.find("Preview: what will be exported").y;
        let at = h.texts().iter().filter(|t| t.0 == tab && t.1.center().y > y).map(|t| t.1.center()).next().unwrap();
        h.click_at(at);
        assert_eq!(h.app.showing(), shown);
    }
    h.click("Make a liner for the padding");
    h.settle();

    // a height typed in feet and inches
    h.click("Lengths");
    h.frames(10);
    h.click("168.0 cm");
    h.key(egui::Key::A, CTRL);
    h.frame(vec![egui::Event::Text("5'10\"".into())]);
    h.key(egui::Key::Enter, Default::default());
    h.frames(2);
    assert!((h.app.st.m.height - 177.8).abs() < 0.06, "{}", h.app.st.m.height);
    h.click("inch");
    h.find("70.00 in");
    h.click("Male");
    assert_eq!((h.app.st.m.base, h.app.st.suit.chest), (BodyBase::Male, Chest::Masculine));
    h.settle();

    // turn the view, then look at the back
    let (mid, yaw) = (egui::pos2(720.0, 500.0), h.app.cam.yaw);
    h.press(mid, true);
    h.frame(vec![egui::Event::PointerMoved(mid + egui::vec2(60.0, 0.0))]);
    h.press(mid + egui::vec2(60.0, 0.0), false);
    assert!((h.app.cam.yaw - yaw).abs() > 0.2);
    h.click("View");
    h.click("Back");
    h.find("Back view");

    // save, change, open
    let p = std::env::temp_dir().join(format!("avatar-window-{}.avatar", std::process::id()));
    assert!(h.app.save_to(p.clone()) && !h.app.has_changes());
    let kept = h.app.st.clone();
    h.click("Outfit");
    h.frames(2);
    h.click("Tail");
    assert!(h.app.has_changes() && h.app.st.tail.style == TailStyle::None);
    h.app.open(&p);
    h.frames(2);
    assert_eq!(h.app.st, kept);
    assert!(!h.app.has_changes());
    std::fs::remove_file(&p).unwrap();
}

/// The same with every number, switch and color in it changed.
fn changed<T: serde::Serialize + serde::de::DeserializeOwned>(x: &T) -> T {
    fn go(v: &mut serde_json::Value) {
        use serde_json::Value as V;
        match v {
            V::Bool(b) => *b = !*b,
            V::Number(n) if n.is_f64() => *v = (n.as_f64().unwrap() + 0.125).into(),
            V::Number(n) => *v = (n.as_i64().unwrap() + 1).into(),
            V::Array(a) => a.iter_mut().for_each(go),
            V::Object(o) => o.values_mut().for_each(go),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(x).unwrap();
    go(&mut v);
    serde_json::from_value(v).unwrap()
}

/// Whatever is taken off and put on again is as it was, with everything that was set on it.
#[test]
fn what_is_taken_off_comes_back_as_it_was() {
    let same = |a: &State, b: &State, what: &str| {
        let [a, b] = [a, b].map(|s| serde_json::to_value(s).unwrap());
        for (k, v) in a.as_object().unwrap() {
            assert_eq!(v, &b[k], "{what}: {k}");
        }
        assert_eq!(a, b, "{what}");
    };
    for top in [TopStyle::None, TopStyle::Dress, TopStyle::Spandex, TopStyle::Fursuit] {
        let mut st = suited(Measurements::sized(BodyBase::Female, 2), top);
        st.pick_bottom(BottomStyle::Skirt);
        st.pick_tail(TailStyle::Fox);
        (st.paws.hands.on, st.paws.feet.on) = (true, true);
        st.pick_foot(FootStyle::Hooves);
        st.paws.hands.right = Some(crate::paws::HandColors { fur: Pick(Some(PADS)), ..Default::default() });
        // (a fur that was picked is changed below too)
        (st.suit.color, st.suit.sock_color, st.tail.color, st.paws.feet.color) = (Pick(Some(BELLY)), Pick(Some(MAIN)), Pick(Some(MARKS)), Pick(Some(PADS)));
        // everything set by hand
        let on = |mut s: State| {
            (s.paws.hands.on, s.paws.feet.on) = (true, true);
            s
        };
        if top == TopStyle::Dress {
            st.top = changed(&st.top);
        }
        let filling = st.suit.filling;
        st = on(State { suit: SuitParams { filling, ..changed(&st.suit) }, tail: changed(&st.tail), paws: changed(&st.paws), bottom: changed(&st.bottom), kept: Default::default(), ..st });
        (st.m.arm_angle, st.m.leg_angle) = (30.0, 3.0);
        // saved and opened in between, and other things worn in between
        let again = |s: &State| match serde_json::from_str::<serde_json::Value>(&s.to_text(&Setup::default())).map(|v| serde_json::from_value::<State>(v["project"].clone())) {
            Ok(Ok(s)) => s,
            e => panic!("{e:?}"),
        };
        type Do = fn(&mut State);
        let ways: [(&str, Do, Do); 9] = [
            ("hands", |s| s.paws.hands.on = false, |s| s.paws.hands.on = true),
            ("feet", |s| s.paws.feet.on = false, |s| s.paws.feet.on = true),
            ("tail", |s| s.put_on_tail(false), |s| s.put_on_tail(true)),
            ("bottom", |s| s.pick_bottom(BottomStyle::None), |s| s.pick_bottom(BottomStyle::Skirt)),
            ("another bottom", |s| s.pick_bottom(BottomStyle::Shorts), |s| s.pick_bottom(BottomStyle::Skirt)),
            ("another tail", |s| s.pick_tail(TailStyle::Shark), |s| s.pick_tail(TailStyle::Fox)),
            ("socks", |s| s.pick_foot(FootStyle::Sock), |s| s.pick_foot(FootStyle::Hooves)),
            ("low", |s| s.pick_foot(FootStyle::Low), |s| s.pick_foot(FootStyle::Hooves)),
            ("calf", |s| s.fill_calf(!s.paws.feet.calf, 30.0), |s| s.fill_calf(!s.paws.feet.calf, 30.0)),
        ];
        for (name, off, back) in ways {
            let mut s = st.clone();
            off(&mut s);
            assert!(s != st, "{name}");
            s = again(&s);
            back(&mut s);
            s.kept = Default::default();
            same(&st, &s, &format!("{top:?}, {name}"));
        }
        // all of it at once, in any order
        let mut s = st.clone();
        ways[..4].iter().for_each(|w| w.1(&mut s));
        if top != TopStyle::None {
            s.pick_top(TopStyle::None);
            s = again(&s);
            s.pick_top(top);
        }
        ways[..4].iter().rev().for_each(|w| w.2(&mut s));
        same(&st, &s, &format!("{top:?}, all"));
        // through every other top
        for other in TopStyle::ALL.into_iter().filter(|o| *o != top && top != TopStyle::None) {
            let mut s = st.clone();
            s.pick_top(other);
            s.pick_top(top);
            let suit = if top.is_suit() { &st } else { &s }.suit.clone();
            same(&State { kept: Default::default(), suit, tail: s.tail.clone(), m: s.m.clone(), ..st.clone() }, &State { kept: Default::default(), ..s.clone() }, &format!("{top:?} after {other:?}"));
            assert_eq!(TailParams { belt: st.tail.belt, ..s.tail }, st.tail);
        }
    }
    let mut st = suited(Measurements::sized(BodyBase::Female, 2), TopStyle::Fursuit);
    // the pads of a leg are the ones that were ticked
    st.set_digi(true);
    assert!(st.suit.on.thighs && st.suit.on.calves);
    st.suit.on.calves = false;
    st.set_digi(false);
    st.set_digi(true);
    assert!(st.suit.on.thighs && !st.suit.on.calves);
    // a file with things that are not known opens all the same
    let mut v = serde_json::to_value(&st).unwrap();
    v["kept"] = serde_json::json!({ "tails": [{ "style": "Whale" }] });
    let s: State = serde_json::from_value(v).unwrap();
    assert!(s.kept == Default::default() && s.suit == st.suit);
}

/// The same with the mouse.
#[test]
fn window_puts_things_on_again_as_they_were() {
    let mut h = Hand::new([1500.0, 940.0], Args { top: Some("fursuit".into()), ..Default::default() });
    h.settle();
    h.click("Hand paws");
    h.click("Feet paws");
    let p = &mut h.app.st.paws;
    (p.hands.color, p.hands.cuff_color, p.hands.stuff, p.hands.claw_len, p.feet.color, p.feet.high) = (Pick(Some(PADS)), Pick(Some(MARKS)), 1.3, 5.5, Pick(Some(BELLY)), 9.0);
    (h.app.st.suit.color, h.app.st.tail.length, h.app.st.tail.color) = (Pick(Some(BELLY)), 40.0, Pick(Some(MARKS)));
    h.frames(3);
    let was = h.app.st.clone();
    for name in ["Hand paws", "Feet paws", "Tail"] {
        h.click(name);
        assert!(h.app.st != was, "{name}");
        h.click(name);
        assert!(h.app.st == was, "{name}");
    }
    h.click("Fursuit");
    h.click("None");
    assert_eq!(h.app.st.top.style, TopStyle::None);
    let list = h.texts().iter().filter(|t| t.0 == "None").map(|t| t.1.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    h.click_at(list);
    h.click("Fursuit");
    assert!(h.app.st == was);
    // the colors of a right paw that has its own
    h.app.on_feet = false;
    h.click_at(main_tab(&h, "Paws"));
    h.app.st.paws.hands.right = Some(crate::paws::HandColors { fur: Pick(Some(BELLY)), ..Default::default() });
    h.frames(2);
    let was = h.app.st.clone();
    let side = main_tab(&h, "Paws") + egui::vec2(0.0, 300.0);
    (0..6).for_each(|_| h.scroll(side, -400.0));
    h.click("Right paw in other colors");
    assert_eq!(h.app.st.paws.hands.right, None);
    h.click("Right paw in other colors");
    assert!(h.app.st == was);
}

#[test]
fn window_asks_before_losing_work() {
    let mut h = Hand::new([1500.0, 940.0], Args::default());
    let close = |h: &mut Hand| {
        h.close = true;
        h.frame(vec![]);
        h.asked.contains(&egui::ViewportCommand::CancelClose)
    };
    assert!(!close(&mut h), "nothing was changed");
    h.click("Male");
    assert!(close(&mut h));
    h.frames(3);
    h.find("Save before closing?");
    h.click("Cancel");
    assert!(!h.texts().iter().any(|t| t.0 == "Save before closing?"));
    assert!(close(&mut h));
    h.frames(3);
    let p = h.find("Close without saving");
    h.press(p, true);
    h.press(p, false);
    assert!(h.asked.contains(&egui::ViewportCommand::Close));
    assert!(!close(&mut h));
}

#[test]
fn window_sends_the_garment_back() {
    let dir = std::env::temp_dir().join(format!("avatar-back-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("back.obj");
    let mut h = Hand::new([1500.0, 940.0], Args { return_to: Some(to.clone()), top: Some("fursuit".into()), tail: Some("dragon".into()), ..Default::default() });
    h.click("Export");
    h.settle();
    h.frames(2);
    let p = h.find("Send to the pattern app");
    h.press(p, true);
    h.press(p, false);
    assert!(h.asked.contains(&egui::ViewportCommand::Close), "{}", h.app.status);
    assert!(to.exists() && dir.join("back.fpat").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn window_lists_every_file_before_it_exports() {
    let dir = std::env::temp_dir().join(format!("avatar-list-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Hand::new([1500.0, 1080.0], Args { top: Some("fursuit".into()), pads: Some("chest,hips".into()), filling: Some("foam".into()), ..Default::default() });
    h.click("Export");
    h.settle();
    h.frames(3);
    // untick one, and tick another
    h.click("Work sheet");
    h.click("Foam molds, one drawing");
    assert!(!h.app.export_opt.has(Item::WorkSheet) && h.app.export_opt.has(Item::FoamSvg));
    h.click("A4");
    let n = files(&h.app.built, "x", &h.app.export_opt).len();
    // (the window gets smaller when the layout is found, and its buttons move)
    let t = std::time::Instant::now();
    while h.app.packer.busy() {
        assert!(t.elapsed().as_secs() < 60, "never finished the layout");
        h.frame(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.click(&format!("Export {n} files…"));
    h.frames(3);
    h.find("No folder chosen yet");
    // without a folder there is nothing to click
    let go = |h: &Hand| h.texts().iter().rev().find(|t| t.0 == "Export").unwrap().1.center();
    let at = go(&h);
    h.click_at(at);
    assert!(h.app.asking.is_some());
    let ask = h.app.asking.as_mut().unwrap();
    (ask.dir, ask.name) = (Some(dir.clone()), "Fox suit".into());
    h.frames(3);
    for f in ["Fox_suit.obj", "Fox_suit_pattern.pdf", "Fox_suit_foam.pdf", "Fox_suit_foam.svg"] {
        h.find(f);
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "written before it was confirmed");
    let at = go(&h);
    h.click_at(at);
    assert!(h.app.asking.is_none(), "{}", h.app.status);
    let mut there: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    there.sort();
    let mut said: Vec<_> = files(&h.app.built, "Fox_suit", &h.app.export_opt).into_iter().map(|f| f.name).collect();
    said.sort();
    assert!(there == said && there.len() == n && !there.iter().any(|f| f.contains("worksheet")), "{there:?} instead of {said:?}");
    // the next time it says what would be replaced, and can be called off
    h.click(&format!("Export {n} files…"));
    h.app.asking.as_mut().unwrap().name = "Fox suit".into();
    h.frames(3);
    h.find(&format!("{n} of them are in that folder already and will be replaced."));
    h.click("Cancel");
    assert!(h.app.asking.is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn window_texts_fit_in_every_tab_and_size() {
    std::thread::scope(|s| {
        for (size, inch, hands, feet) in [([1500.0, 940.0], false, "five,slits,wrist", "digitigrade,claws"), ([960.0, 600.0], true, "hooves,hard,sewn", "hooves,hard,foam"), ([960.0, 600.0], true, "four", "sock,sewn"), ([1280.0, 720.0], true, "", "low,foam"), ([960.0, 600.0], false, "four,print", "")] {
            s.spawn(move || {
                let some = |t: &str| (!t.is_empty()).then(|| t.to_string());
                let mut h = Hand::new(size, Args { inch, top: Some("fursuit".into()), pads: some("hips"), hands: some(hands), feet: some(feet), ..Default::default() });
                // (with all there is to see)
                let p = &mut h.app.st.paws;
                (p.hands.right, p.feet.right) = (Some(Default::default()), Some(p.feet.colors()));
                h.app.on_feet = false;
                for tab in ["Outfit", "Colors", "Padding", "Tail", "Paws", "Filling", "Check", "Export"].into_iter().filter(|t| *t != "Paws" || h.app.st.paws.hands.on || h.app.st.paws.feet.on).collect::<Vec<_>>() {
                    tab_texts_fit(&mut h, tab, hands);
                    if tab == "Paws" && !feet.is_empty() {
                        if !hands.is_empty() {
                            let at = h.texts().iter().filter(|t| t.0 == "Feet paws").map(|t| t.1.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
                            h.click_at(at);
                        }
                        assert!(h.app.on_feet);
                        tab_texts_fit(&mut h, tab, feet);
                    }
                }
                // one row of tabs
                let y: Vec<f32> = ["Outfit", "Paws", "Export"].iter().map(|n| main_tab(&h, n).y).collect();
                assert!(size[0] < 1200.0 || y.iter().all(|v| (v - y[0]).abs() < 2.0), "{size:?}: {y:?}");
            });
        }
    });
    std::thread::scope(|s| {
        for (size, inch, covers) in [([1500.0, 940.0], false, "full-suit"), ([960.0, 600.0], true, "full-suit"), ([960.0, 600.0], true, "sleeves-and-legs"), ([960.0, 600.0], false, ""), ([1280.0, 720.0], true, "")] {
            s.spawn(move || {
                let args = Args { inch, top: (!covers.is_empty()).then(|| "fursuit".into()), covers: Some(covers.into()), pads: Some("all".into()), show: Some("liner".into()), ..Default::default() };
                let mut h = Hand::new(size, args);
                h.app.st.suit.filling.liner = true;
                for group in ["Feet", "Hands", "Head", "Arms", "Lower body", "Upper body", "Lengths"] {
                    h.click(group);
                }
                let suit = !covers.is_empty();
                for tab in ["Outfit", "Colors", "Padding", "Tail", "Filling", "Check", "Export"].into_iter().filter(|t| suit || !matches!(*t, "Padding" | "Tail")) {
                    tab_texts_fit(&mut h, tab, covers);
                    if tab == "Check" && suit {
                        // the girths come last and are closed at first
                        let y = |h: &Hand, name: &str| h.texts().iter().filter(|t| t.0 == name && t.1.center().x > h.size.x - 380.0 && t.2.contains(t.1.center())).map(|t| t.1.center().y).next();
                        assert!(y(&h, "Fabric needed").is_some() && y(&h, "Girths").is_none());
                        h.scroll(egui::pos2(size[0] - 150.0, 300.0), -20000.0);
                        assert!(y(&h, "Seams").unwrap_or(0.0) < y(&h, "Girths").unwrap() && y(&h, "Waist").is_none());
                        h.click("Girths");
                        h.frames(3);
                        h.scroll(egui::pos2(size[0] - 150.0, 300.0), -20000.0);
                        assert!(y(&h, "Waist").is_some());
                        tab_texts_fit(&mut h, tab, covers);
                        h.click("Girths");
                        assert!(y(&h, "Waist").is_none());
                    }
                }
            });
        }
    });
}

/// (the main tabs are the first texts with their names)
fn main_tab(h: &Hand, tab: &str) -> egui::Pos2 {
    h.texts().iter().filter(|t| t.0 == tab && t.1.center().x > h.size.x - 380.0).map(|t| t.1.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("no tab {tab}"))
}

fn tab_texts_fit(h: &mut Hand, tab: &str, who: &str) {
    h.click_at(main_tab(h, tab));
    h.settle();
    h.frames(12);
    for (t, r, clip) in h.texts() {
        // scrolled out of sight is fine, cut off at the side is not
        let seen = clip.intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, h.size));
        if !r.is_negative() && r.center().y > seen.top() && r.center().y < seen.bottom() && !t.trim().is_empty() {
            assert!(r.left() > seen.left() - 1.5 && r.right() < seen.right() + 1.5, "{:?} {who} {tab}: \"{t}\" at {r:?} is cut off by {seen:?}", h.size);
        }
    }
}

/// How long an update takes. Run it alone: `cargo test speed -- --ignored --nocapture`
#[test]
#[ignore]
fn speed() {
    let suit = suited(Measurements::sized(BodyBase::Female, 2), TopStyle::Fursuit);
    let mut all = suit.clone();
    pad(&mut all.suit, PADDING[3]);
    all.suit.digi = true;
    for (name, st) in [("Bare", State::default()), ("Fursuit", suit), ("Padded", all)] {
        let first = build(&st, false, None);
        for (what, draft, last) in [("dragging, same body", true, Some(&first.person)), ("dragging, new body", true, None), ("finished, same body", false, Some(&first.person)), ("finished, new body", false, None)] {
            let t = std::time::Instant::now();
            for _ in 0..5 {
                build(&st, draft, last);
            }
            println!("{name:8} {what:20} {:4.0} ms", t.elapsed().as_secs_f32() * 200.0);
        }
        for p in first.garments.iter().flat_map(|g| &g.panels).filter(|p| !p.name.ends_with(" R")) {
            let t = std::time::Instant::now();
            let f = crate::flat::unfold(p).unwrap();
            let ms = t.elapsed().as_secs_f32() * 1000.0;
            let r = crate::flat::unfold_to(p, 6000, 1e-4, 1e-6).unwrap();
            println!("    {:14} {:5} points {ms:4.0} ms  {:.2} x {:.2}  exact {:.2} x {:.2}", p.name, p.p.len(), f.size.0, f.size.1, r.size.0, r.size.1);
        }
    }
}

#[test]
fn a_tail_can_stay_empty() {
    for (belt, make, padded) in [(false, Make::Print, false), (true, Make::Foam, false), (false, Make::Foam, true)] {
        let mut st = State::default();
        st.pick_top(TopStyle::Fursuit);
        st.pick_tail(TailStyle::Husky);
        (st.tail.belt, st.suit.filling.make, st.suit.on.hips, st.suit.padded) = (belt, make, padded, padded);
        let full = build(&st, false, None);
        st.tail.empty = true;
        let b = build(&st, false, None);
        // the fur stays the same, only the inside is left out
        assert!(full.garments.iter().zip(&b.garments).all(|(a, b)| a.panels.len() == b.panels.len() && a.seams.len() == b.seams.len()));
        assert!(full.padding.solids.iter().any(|c| c.tail) && !b.padding.solids.iter().any(|c| c.tail));
        assert_eq!((b.padding.solids.is_empty(), b.padding.foam.garments.is_empty()), (!padded, !(padded && make == Make::Foam)));
        assert!(b.padding.foam.garments.iter().flat_map(|g| &g.panels).all(|p| !p.name.contains("Tail")));
        let all = ExportOptions { items: Item::ALL.to_vec(), ..Default::default() };
        let files: Vec<String> = files(&b, "x", &all).into_iter().map(|f| f.name).collect();
        assert_eq!(files.iter().any(|f| f.contains("_filling") || f.contains("_foam")), padded, "{files:?}");
        // another tail stays empty as well
        st.pick_tail(TailStyle::Fox);
        assert!(st.tail.empty);
    }
}

#[test]
fn the_avatar_exports_as_a_closed_mesh() {
    let dir = std::env::temp_dir().join(format!("avatar-mesh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ctx = egui::Context::default();
    for male in [false, true] {
        let mut app = FitApp::new(&ctx, crate::Args { male, ..Default::default() });
        let (obj, stl) = (dir.join("a.obj"), dir.join("a.stl"));
        app.write_avatar(&obj);
        app.write_avatar(&stl);
        assert!(app.status.starts_with("Exported the avatar"), "{}", app.status);
        let text = std::fs::read_to_string(&obj).unwrap();
        let ys: Vec<f32> = text.lines().filter(|l| l.starts_with("v ")).map(|l| l.split(' ').nth(2).unwrap().parse().unwrap()).collect();
        let tall = ys.iter().copied().fold(0.0, f32::max) - ys.iter().copied().fold(9.0, f32::min);
        assert!((tall - app.st.m.height).abs() < 0.5, "{tall} cm");
        // every edge of a closed surface is used once in each direction
        let mut sides = HashMap::new();
        for l in text.lines().filter(|l| l.starts_with("f ")) {
            let c: Vec<u32> = l[2..].split(' ').map(|w| w.split('/').next().unwrap().parse().unwrap()).collect();
            for i in 0..c.len() {
                *sides.entry((c[i], c[(i + 1) % c.len()])).or_insert(0) += 1;
            }
        }
        assert!(sides.iter().all(|((a, b), n)| *n == 1 && sides.contains_key(&(*b, *a))));
        let bytes = std::fs::read(&stl).unwrap();
        let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
        assert!(n > 50_000 && bytes.len() == 84 + n * 50, "{n} triangles");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What goes to Ferret Pattern: the garment and the filling as one project, with names that are
/// the same in every version. (FIT_SENDS=folder keeps the files, to try them there.)
#[test]
fn sends_garment_and_filling_with_names_that_stay() {
    let keep = std::env::var_os("FIT_SENDS").map(std::path::PathBuf::from);
    let args = |top: &str, tail: Option<&str>, bottom: Option<&str>, male: bool, filling: &str| Args {
        top: Some(top.into()),
        tail: tail.map(str::to_string),
        bottom: bottom.map(str::to_string),
        male,
        pads: (top == "fursuit").then(|| "chest,hips".into()),
        filling: Some(filling.into()),
        ..Default::default()
    };
    let suit = State::from_args(&args("fursuit", Some("dragon"), None, false, "foam"));
    let mut bigger = suit.clone();
    (bigger.m.height, bigger.m.bust) = (bigger.m.height + 5.0, bigger.m.bust + 4.0);
    bigger.furs.get_mut(MAIN).unwrap().color = [0.8, 0.2, 0.1];
    let mut plain = suit.clone();
    plain.tail.style = TailStyle::None;
    let (shirt, shirt_m) = (State::from_args(&args("tshirt", None, Some("trousers"), false, "foam")), State::from_args(&args("tshirt", None, Some("trousers"), true, "foam")));
    let print = State::from_args(&args("fursuit", Some("dragon"), None, false, "print"));
    let paws = |hands: &str, feet: &str, male: bool| State::from_args(&Args { hands: Some(hands.into()), feet: Some(feet.into()), ..args("fursuit", None, None, male, "foam") });
    let paws_calf = paws("four", "digitigrade,foam,calf", false);
    let (paws_a, paws_b, paws_c, paws_d) = (paws("four", "digitigrade,foam", false), paws("four,sewn", "digitigrade,foam,sewn", true), paws("hooves", "hooves", false), paws("five,slits,wrist", "low,claws", false));
    let both = [Item::SendGarment, Item::SendFilling];
    let all: Vec<(&str, &State, &[Item])> =
        vec![("suit", &suit, &both), ("bigger", &bigger, &both), ("plain", &plain, &both), ("garment", &suit, &both[..1]), ("filling", &bigger, &both[1..]), ("shirt", &shirt, &both), ("shirt_m", &shirt_m, &both), ("print", &print, &both), ("paws", &paws_a, &both), ("paws_sewn", &paws_b, &both), ("paws_hooves", &paws_c, &both), ("paws_five", &paws_d, &both), ("paws_calf", &paws_calf, &both)];
    let sent: Vec<(String, String)> = std::thread::scope(|s| {
        let jobs: Vec<_> = all
            .iter()
            .map(|(name, st, items)| {
                s.spawn(move || {
                    let b = build(st, false, None);
                    let opt = ExportOptions { items: items.to_vec(), ..Default::default() };
                    assert_eq!(sending(&b, &opt).len(), if b.padding.foam.garments.is_empty() && b.padding.solids.is_empty() { 1 } else { items.len() }, "{name}");
                    (name.to_string(), sent_project(&b, &opt, &st.to_text(&Setup::default())))
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let get = |n: &str| &sent.iter().find(|s| s.0 == n).unwrap().1;
    let keys = |t: &str, head: &str, skip: usize| t.lines().filter_map(|l| l.strip_prefix(head)).map(|l| l.splitn(skip + 1, ' ').last().unwrap().to_string()).collect::<Vec<_>>();
    for (name, t) in &sent {
        if let Some(d) = &keep {
            std::fs::write(d.join(format!("{name}.fpat")), t).unwrap();
        }
        let faces = t.lines().filter(|l| l.starts_with("f ")).count();
        // every face is in one piece, one after the other, and every line has its name
        let mut next = 0;
        for l in t.lines().filter_map(|l| l.strip_prefix("sentpiece ")) {
            let n: Vec<usize> = l.splitn(3, ' ').take(2).map(|x| x.parse().unwrap()).collect();
            assert_eq!(n[0], next, "{name}: {l}");
            next += n[1];
        }
        assert_eq!(next, faces, "{name}");
        let (pieces, seams, fabrics) = (keys(t, "sentpiece ", 2), keys(t, "sentseam ", 1), keys(t, "fabfit ", 0));
        assert_eq!(seams.len(), t.matches("\ncurve ").count(), "{name}");
        assert_eq!(fabrics.len(), t.matches("\nfab ").count(), "{name}");
        for k in [&pieces, &seams, &fabrics] {
            assert_eq!(k.iter().collect::<std::collections::HashSet<_>>().len(), k.len(), "{name}: {k:?}");
        }
        // Ferret Pattern can open the outfit here again
        let doc = keys(t, "sentdoc ", 0);
        let p = std::env::temp_dir().join(format!("sent-{name}-{}.avatar", std::process::id()));
        std::fs::write(&p, &doc[0]).unwrap();
        assert!(matches!(State::load(&p), Ok(Opened::Project(s, _)) if *s == *all.iter().find(|a| a.0 == name).unwrap().1), "{name}");
        std::fs::remove_file(&p).unwrap();
    }
    for (a, b) in [("suit", "bigger"), ("shirt", "shirt_m")] {
        let own = |t: &str| keys(t, "sentpiece ", 2).into_iter().filter(|k| !k.starts_with("filling/")).collect::<Vec<_>>();
        assert_eq!(own(get(a)), own(get(b)));
        assert_eq!(keys(get(a), "fabfit ", 0), keys(get(b), "fabfit ", 0));
    }
    // sent alone or together, the filling stands in the same place
    let last = |t: &str| t.lines().filter(|l| l.starts_with("v ")).last().unwrap().to_string();
    assert_eq!(last(get("bigger")), last(get("filling")));
    assert!(get("garment").contains("\nsentparts 1 0\n") && get("filling").contains("\nsentparts 0 1\n"));
}

/// A client has only this program: the design goes to the maker as a file.
#[test]
fn window_saves_a_design_for_the_maker() {
    let p = std::env::temp_dir().join(format!("design-{}.avatar", std::process::id()));
    // the maker may have ticked what only works there
    let mut maker = suited(Measurements::sized(BodyBase::Male, 3), TopStyle::Fursuit);
    maker.m.client = "Kit".into();
    std::fs::write(&p, maker.to_text(&Setup { export: Some(ExportOptions::only_send()), ..Default::default() })).unwrap();
    for size in [[1500.0, 940.0], [960.0, 600.0]] {
        let mut h = Hand::new(size, Args { top: Some("fursuit".into()), ..Default::default() });
        h.app.alone = true;
        tab_texts_fit(&mut h, "Export", "alone");
        h.find("Send the design");
        h.find("Save the design…");
        h.find("Type your name at the top left first, so that they know whose it is.");
        assert!(!h.texts().iter().any(|t| t.0.contains("Ferret Pattern…") || t.0 == "Send to Ferret Pattern"));
        // a start that came from the maker, and back again
        h.app.open(&p);
        h.settle();
        h.frames(3);
        assert!(h.app.st == maker && !h.app.export_opt.has(Item::SendGarment) && !h.app.export_opt.has(Item::SendFilling));
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        h.find(&format!("{name} is ready to send."));
        h.app.st.furs.get_mut(MAIN).unwrap().color = [0.1, 0.5, 0.9];
        h.frames(3);
        h.find(&format!("{name} does not have your last changes yet."));
        h.click("Save the design again");
        h.frames(3);
        h.find(&format!("{name} is ready to send."));
        tab_texts_fit(&mut h, "Export", "alone, saved");
        assert!(matches!(State::load(&p), Ok(Opened::Project(s, _)) if *s == h.app.st));
        std::fs::write(&p, maker.to_text(&Setup { export: Some(ExportOptions::only_send()), ..Default::default() })).unwrap();
    }
    // dropped on the program, or opened with it
    let h = Hand::new([1500.0, 940.0], Args { file: Some(p.clone()), ..Default::default() });
    assert!(h.app.st == maker && h.app.file == Some(p.clone()) && !h.app.has_changes());
    std::fs::remove_file(&p).unwrap();
}

#[test]
fn window_sends_to_ferret_pattern_and_goes_on() {
    let dir = std::env::temp_dir().join(format!("fit-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Hand::new([1500.0, 940.0], Args { ferret: Some((dir.clone(), std::process::id())), top: Some("tshirt".into()), ..Default::default() });
    h.app.st.m.client = "Kit".into();
    h.click("Export");
    h.settle();
    h.frames(3);
    // only the way back is ticked when it was opened from there
    assert_eq!(files(&h.app.built, "x", &h.app.export_opt).len(), 0);
    h.click("Send to Ferret Pattern…");
    h.frames(3);
    h.find("The window this one was opened from");
    let at = h.texts().iter().rev().find(|t| t.0 == "Send").unwrap().1.center();
    h.click_at(at);
    let file = dir.join("send-00001.fpat");
    assert!(file.exists() && h.app.asking.is_none(), "{}", h.app.status);
    assert!(h.app.has_changes());
    std::fs::remove_file(&file).unwrap();
    h.frames(2);
    assert!(h.app.status.starts_with("Ferret Pattern has it") && !h.app.has_changes(), "{}", h.app.status);
    // not wanted there: it is still unsaved work here
    h.app.st.m.height += 3.0;
    h.settle();
    assert!(h.app.send());
    std::fs::write(dir.join("no"), b"").unwrap();
    std::fs::remove_file(dir.join("send-00002.fpat")).unwrap();
    h.frames(2);
    assert!(h.app.status.contains("did not take it") && h.app.has_changes(), "{}", h.app.status);
    // closing there: a question here first, and Cancel keeps both open
    std::fs::write(dir.join("quit"), b"").unwrap();
    h.frames(1);
    assert!(h.asked.contains(&egui::ViewportCommand::Close));
    // minimized, nothing is drawn: it still comes up when it is called or closed with changes
    let minimized = |h: &mut Hand, close: bool| {
        let mut raw = egui::RawInput::default();
        let v = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
        v.minimized = Some(true);
        if close {
            v.events.push(egui::ViewportEvent::Close);
        }
        let app = &mut h.app;
        let mut out = egui::Context::default().run_logic(&raw, |ctx| app.look_while_hidden(ctx));
        out.viewport_commands.remove(&egui::ViewportId::ROOT).unwrap_or_default()
    };
    assert!(minimized(&mut h, false).is_empty());
    std::fs::write(dir.join("show"), b"").unwrap();
    assert!(minimized(&mut h, false).contains(&egui::ViewportCommand::Minimized(false)));
    std::fs::remove_file(dir.join("show")).unwrap();
    let said = minimized(&mut h, true);
    assert!(said.contains(&egui::ViewportCommand::CancelClose) && said.contains(&egui::ViewportCommand::Minimized(false)));
    assert!(h.app.closing == crate::app::Closing::Asking);
    h.app.closing = crate::app::Closing::No;
    // a project to change comes back from there
    let mut other = h.app.st.clone();
    other.m.client = "Robin".into();
    std::fs::write(dir.join("open.avatar"), other.to_text(&Setup::default())).unwrap();
    h.frames(2);
    assert!(h.app.st.m.client == "Robin" && h.app.file.is_none() && !dir.join("open.avatar").exists(), "{}", h.app.status);
    std::fs::remove_dir_all(&dir).unwrap();
}
