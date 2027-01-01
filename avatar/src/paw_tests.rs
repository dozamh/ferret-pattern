//! Checks for hand paws and feet paws.

use super::*;
use crate::paws::*;
use crate::project::Built;

/// A fursuit with these paws on, by the words of the command line.
fn with(m: &Measurements, hands: &str, feet: &str) -> State {
    let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
    let mut st = State::from_args(&Args { top: Some("fursuit".into()), tail: Some("none".into()), hands: some(hands), feet: some(feet), ..Default::default() });
    st.m = m.clone();
    st
}

const HANDS: [&str; 11] = ["four", "five", "hooves", "five,slits,wrist", "four,sewn,slits,print", "hooves,hard,sewn", "four,wrist,no-claws,one-piece", "hooves,slits,wrist,no-lining", "", "", ""];
const FEET: [&str; 11] = ["low", "digitigrade", "hooves", "sock", "low,foam,claws,sewn", "hooves,hard,foam", "digitigrade,three,print", "sock,sewn,no-pads,no-lining", "hooves,calf", "sock,calf", "digitigrade,sewn,claws"];

/// All that is wrong with the paws of an outfit.
fn wrong(b: &Built) -> Vec<String> {
    let mut out = Vec::new();
    for (g, flats) in b.garments.iter().zip(&b.flats) {
        if !finite(g) {
            out.push(format!("{} has points that are nowhere", g.name));
        }
        seams_meet(g);
        // the seam allowance would turn a tiny dent into a mess
        for (p, f) in g.panels.iter().zip(flats) {
            let n = f.as_ref().map_or(0, |f| crate::flat::dents(p, &f.rim, &f.uv).len());
            if n > 0 {
                out.push(format!("{} has {n} dents in its edge", p.name));
            }
        }
        for (p, f) in g.panels.iter().zip(flats).filter(|q| is_paw(&q.0.name)) {
            let n = rims(&p.faces);
            if n != 1 || !same_side(&p.faces) || !one_body(&p.faces) {
                out.push(format!("{}: {n} borders, one side {}, one part {}", p.name, same_side(&p.faces), one_body(&p.faces)));
            }
            match f {
                None => out.push(format!("{} does not open flat", p.name)),
                Some(f) => {
                    // (the round fingers of a hand are eased in, like the pads)
                    let most = if gives(&p.name) { 0.30 } else if is_hand(&p.name) { 0.22 } else { 0.19 };
                    if f.strain > most {
                        out.push(format!("{} has to give {:.3}", p.name, f.strain));
                    }
                    let over = overlap(f);
                    // (Ferret Pattern warns from 0.05 on)
                    if over > 0.045 {
                        out.push(format!("{} lies over itself on {over:.2} cm2", p.name));
                    }
                }
            }
        }
        for s in g.seams.iter().filter(|s| [&s.a, &s.b].iter().any(|e| is_paw(&g.panels[e.panel].name))) {
            let long = |e: &EdgeRef| flats[e.panel].as_ref().map(|f| e.idx.windows(2).map(|k| (f.uv[k[0]][0] - f.uv[k[1]][0]).hypot(f.uv[k[0]][1] - f.uv[k[1]][1])).sum::<f64>() as f32);
            if let (Some(x), Some(y)) = (long(&s.a), long(&s.b)) {
                // (where a dent was pulled straight a little is eased in)
                // (and the cloth of hooves is stuffed round)
                let most = if s.name.starts_with("Hoof") { 0.14 } else { 0.09 };
                if (x - y).abs() > (x.max(y) * most).max(if is_hand(&g.panels[s.a.panel].name) { 0.95 } else { 0.8 }) {
                    let worn: f32 = s.a.idx.windows(2).map(|w| (g.panels[s.a.panel].p[w[1]] - g.panels[s.a.panel].p[w[0]]).len()).sum();
                    out.push(format!("{}: {x:.1} cm on {} against {y:.1} on {}, and {worn:.1} when worn", s.name, g.panels[s.a.panel].name, g.panels[s.b.panel].name));
                }
            }
        }
        // nothing is closed with a zip but the suit
        out.extend(g.seams.iter().filter(|s| s.name.contains("zip") && [&s.a, &s.b].iter().any(|e| is_paw(&g.panels[e.panel].name))).map(|s| format!("{} has a zip", s.name)));
    }
    for s in b.hard.iter().chain(b.padding.solids.iter().filter(|s| s.paw)) {
        let q = &s.mesh.quads;
        let full = crowded(q);
        if !full.is_empty() {
            let at = s.mesh.pos[full[0].0 as usize];
            out.push(format!("{} touches itself at {} places, one at {:.1} {:.1} {:.1}", s.name, full.len(), at.x, at.y, at.z));
            continue;
        }
        // the shoe is open above and in front, and a calf on its own is a ring
        // (and the plate of a claw has holes to sew it on)
        let shape = |e: i32| if s.name.contains(" claw") { (-16..=-10).contains(&e) && e % 2 == 0 } else { e == if s.name.starts_with("Foot shoe") || s.name.starts_with("Foot calf") { 0 } else { 2 } };
        if rims(q) != 0 || !same_side(q) || !one_body(q) || s.litres <= 0.0 || !shape(euler(q)) {
            out.push(format!("{} cannot be printed: {} holes, one side {}, one body {}, {} litres, {}", s.name, rims(q), same_side(q), one_body(q), s.litres, euler(q)));
        }
    }
    out
}

/// Edges where more than two faces meet.
fn crowded(faces: &[[u32; 4]]) -> Vec<(u32, u32)> {
    let mut n: std::collections::BTreeMap<(u32, u32), i32> = Default::default();
    for f in faces {
        for (a, b) in (0..4).map(|k| (f[k], f[(k + 1) % 4])).filter(|e| e.0 != e.1) {
            *n.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    n.into_iter().filter(|e| e.1 > 2).map(|e| e.0).collect()
}

/// How much of a piece lies over itself when it is flat (cm2).
fn overlap(f: &Flat) -> f64 {
    crate::flat::laps(&f.rim.iter().map(|&i| f.uv[i]).collect::<Vec<_>>()).0
}

fn sound(hands: &str, feet: &str) {
    let found: Vec<String> = std::thread::scope(|s| {
        let jobs: Vec<_> = [(BodyBase::Female, 0), (BodyBase::Female, 2), (BodyBase::Male, 2), (BodyBase::Male, 5)]
            .into_iter()
            .map(|(base, size)| s.spawn(move || wrong(&build(&with(&Measurements::sized(base, size), hands, feet), false, None)).into_iter().map(move |w| format!("{hands} / {feet}, {base:?} {size}: {w}")).collect::<Vec<_>>()))
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

macro_rules! each_style {
    ($($name:ident $i:expr),*) => { $(#[test] fn $name() { sound(HANDS[$i], FEET[$i]); })* };
}
each_style!(paws_are_sound_0 0, paws_are_sound_1 1, paws_are_sound_2 2, paws_are_sound_3 3, paws_are_sound_4 4, paws_are_sound_5 5, paws_are_sound_6 6, paws_are_sound_7 7, paws_are_sound_8 8, paws_are_sound_9 9, paws_are_sound_10 10);

/// The paws of a build: what is worn on top, by name.
fn worn<'a>(b: &'a Built, name: &str) -> &'a Garment {
    b.garments.iter().find(|g| g.name == name).unwrap_or_else(|| panic!("no {name} among {:?}", b.garments.iter().map(|g| &g.name).collect::<Vec<_>>()))
}

#[test]
fn a_hand_paw_opens_as_wide_as_the_wrist_without_a_zip() {
    std::thread::scope(|s| {
        for (base, size) in [(BodyBase::Female, 0), (BodyBase::Female, 4), (BodyBase::Male, 1), (BodyBase::Male, 5)] {
            s.spawn(move || {
                let m = Measurements::sized(base, size);
                for (hands, cuff) in [("four", 4.0), ("five,no-lining", 1.0), ("hooves", 12.0), ("five,sewn", 4.0)] {
                    let mut st = with(&m, hands, "");
                    st.paws.hands.cuff = cuff;
                    let b = build(&st, false, None);
                    let o = hand_opening(&b).unwrap();
                    let sleeve = opening(&b.garments[0], "Cuff L").unwrap_or(0.0);
                    let who = format!("{hands}, {base:?} {size}, {cuff} cm: {o:.1} around, wrist {:.1}, sleeve {sleeve:.1}, tucked {:.1}", m.wrist, m.hand_tucked);
                    // room for the sleeve and a finger, and no more than the arm gets wider there
                    assert!(o > m.wrist && if hands.contains("sewn") { o < m.wrist + 8.5 } else { o < sleeve + if cuff > 6.0 { 8.0 } else if cuff < 2.0 { 3.6 } else { 2.0 } }, "{who}");
                    assert!(stretch(m.hand_tucked, o) < 0.45, "{who}: the hand does not go in");
                    let zips = b.garments.iter().flat_map(|g| g.seams.iter().map(|s| &s.name).chain(g.edges.iter().map(|e| &e.name))).filter(|n| n.to_lowercase().contains("zip") && is_paw(n)).count();
                    assert_eq!(zips, 0, "{who}");
                }
            });
        }
    });
}

/// There is no zip in a foot paw either: heel and instep pass through it everywhere.
#[test]
fn a_foot_goes_through_the_whole_boot() {
    std::thread::scope(|s| {
        for (feet, base, size) in [("low", BodyBase::Female, 0), ("digitigrade", BodyBase::Female, 4), ("sock", BodyBase::Male, 1), ("hooves", BodyBase::Male, 5), ("digitigrade,sewn", BodyBase::Female, 1)] {
            s.spawn(move || {
                let m = Measurements::sized(base, size);
                for style in [TopStyle::Fursuit, TopStyle::Spandex] {
                    let mut st = with(&m, "", feet);
                    st.top.style = style;
                    let b = build(&st, true, None);
                    let lm = b.person.body.lm;
                    let g = b.garments.iter().find(|g| g.panels.iter().any(|p| p.name.starts_with("Foot lining"))).unwrap();
                    let top = g.panels.iter().filter(|p| p.name.starts_with("Foot lining")).flat_map(|p| &p.p).map(|p| p.y).fold(0.0, f32::max);
                    let mut y = lm.ankle + 1.5;
                    while y < top - 1.2 {
                        let around = g.girth_at(|n| n.starts_with("Foot lining"), v3(0.0, y, 0.0), v3(0.0, 1.0, 0.0), true).unwrap();
                        assert!(around > m.heel_girth - 0.4, "{feet}, {base:?} {size}, {style:?}: {around:.1} at {y:.1}, heel {:.1}", m.heel_girth);
                        y += 1.5;
                    }
                }
            });
        }
    });
}

#[test]
fn paws_are_worn_on_top_or_sewn_into_the_suit() {
    let m = Measurements::sized(BodyBase::Female, 2);
    let suit = build(&with(&m, "", ""), false, None);
    let over = build(&with(&m, "four,no-lining", "low,no-lining"), false, None);
    let sewn = build(&with(&m, "four,sewn,no-lining,no-pads,no-claws", "low,sewn,no-lining,no-pads"), false, None);
    assert_eq!((suit.garments.len(), suit.hard.len()), (1, 0));
    // on top, the suit under them stays just as it was
    let names = |g: &Garment| g.panels.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&suit.garments[0]), names(&over.garments[0]));
    assert_eq!(over.garments.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), [suit.garments[0].name.as_str(), "Hand paws", "Feet paws"]);
    assert_eq!(rims(&suit.garments[0].weld().faces), 5);
    // sewn in there is one garment, and only the neck is still open
    assert_eq!(sewn.garments.len(), 1);
    let g = &sewn.garments[0];
    assert_eq!(rims(&g.weld().faces), 1, "{:?}", g.edges.iter().map(|e| &e.name).collect::<Vec<_>>());
    for s in ["Hand paw seam L", "Hand paw seam R", "Foot paw seam L", "Foot paw seam R"] {
        assert!(g.seams.iter().any(|q| q.name == s), "no {s} among {:?}", g.seams.iter().map(|s| &s.name).filter(|n| n.contains("paw")).collect::<Vec<_>>());
    }
    // a suit that has no hands and feet to sew to keeps them on top
    let mut legs = with(&m, "four,sewn", "low,sewn");
    legs.suit.covers = Cover::Legs;
    let b = build(&legs, false, None);
    worn(&b, "Hand paws");
    assert!(b.garments.iter().all(|g| g.name != "Feet paws"));
    // and paws go with other clothes too
    let mut shirt = State::from_args(&Args { top: Some("tshirt".into()), hands: Some("five,sewn".into()), feet: Some("sock".into()), ..Default::default() });
    shirt.m = m;
    let b = build(&shirt, false, None);
    assert!(rims(&worn(&b, "Hand paws").panels[0].faces) == 1 && !worn(&b, "Feet paws").panels.is_empty());
}

/// What is chosen is what there are pieces for.
#[test]
fn every_choice_has_its_pattern() {
    let m = Measurements::sized(BodyBase::Male, 2);
    let count = |b: &Built, word: &str| b.garments.iter().flat_map(|g| &g.panels).filter(|p| is_paw(&p.name) && p.name.ends_with(" L") && p.name.contains(word)).count();
    let all = [
        ("four", "low", 4, 5, 0),
        ("five", "low,three,claws", 5, 4, 3),
        ("four,no-pads,no-claws", "digitigrade,no-pads", 0, 0, 0),
        ("five,print", "digitigrade,claws", 0, 5, 4),
    ];
    for (hands, feet, claws, toes, toe_claws) in all {
        let b = build(&with(&m, hands, feet), false, None);
        let of = |hand: bool, word: &str| b.garments.iter().flat_map(|g| &g.panels).filter(|p| is_paw(&p.name) && is_hand(&p.name) == hand && p.name.ends_with(" L") && p.name.contains(word)).count();
        assert_eq!((of(true, " claw"), of(false, " pad"), of(false, " claw")), (claws, toes, toe_claws), "{hands} / {feet}");
        // a pad for every finger and the palm
        let pads = if hands.contains("no-pads") { 0 } else if hands.starts_with("five") { 6 } else { 5 };
        assert_eq!(of(true, " pad"), pads, "{hands}");
        assert!(count(&b, "lining") > 3, "{hands}");
        // where each of them goes is drawn on the piece under it
        let marks = b.garments.iter().flat_map(|g| &g.marks).filter(|m| m.name.ends_with(" L")).count();
        assert!(marks >= of(true, " pad") + of(false, " pad") + of(true, " claw") + of(false, " claw"), "{hands} / {feet}: {marks} marks");
        assert_eq!(b.hard.iter().filter(|s| s.name.contains("claw") && s.name.ends_with(" L")).count(), if hands.contains("print") { 5 } else { 0 });
    }
    let b = build(&with(&m, "five,slits,wrist", "low,foam"), false, None);
    assert!(b.garments.iter().flat_map(|g| &g.panels).any(|p| p.name.starts_with("Outsole")));
    let none = build(&with(&m, "four,no-lining", "low,no-lining"), false, None);
    assert_eq!(count(&none, "lining"), 0);
}

/// The toes of a foot are not made one by one: they are shallow waves on one round front.
#[test]
fn the_front_of_a_foot_is_one_round_piece() {
    let m = Measurements::sized(BodyBase::Female, 2);
    // how far the lines between the toes lie inside of the outline around all of them
    let deep = |feet: &str, toes: u32, groove: Option<f32>| {
        let mut st = with(&m, "", feet);
        st.paws.feet.toes = toes;
        st.paws.feet.groove = groove.unwrap_or(st.paws.feet.groove);
        let b = build(&st, false, None);
        let g = worn(&b, "Feet paws");
        let body = &b.person.body;
        let left = |start: &'static str| g.panels.iter().filter(move |p| p.name.starts_with(start) && p.name.ends_with(" L") && !p.name.contains(" pad") && !p.name.contains(" claw"));
        let who = format!("{feet}, {toes} toes");
        // one strip for each, side by side
        assert_eq!(left("Toe ").count(), toes as usize, "{who}: {:?}", left("Toe ").map(|p| &p.name).collect::<Vec<_>>());
        let low = left("Toe ").flat_map(|p| &p.p).map(|q| q.y).fold(f32::MAX, f32::min);
        let wide = |start: &'static str| left(start).flat_map(|p| &p.p).filter(|q| q.y < low + 6.0).map(|q| body.foot_local(*q).x.abs()).fold(0.0, f32::max);
        assert!(wide("Toe ") > wide("Boot ") - 0.8, "{who}: {:.1} and {:.1} cm", wide("Toe "), wide("Boot "));
        let within = |q: &V3| (low + 2.0..low + 4.0).contains(&q.y);
        let flat = |q: &V3| { let q = body.foot_local(*q); (q.x, q.z) };
        let around = crate::field::hull(&left("Toe ").flat_map(|p| &p.p).filter(|q| within(q)).map(flat).collect::<Vec<_>>());
        (1..toes)
            .map(|k| {
                let s = g.seams.iter().find(|s| s.name == format!("Boot between toes {k} and {} L", k + 1)).unwrap_or_else(|| panic!("{who}: no seam {k}"));
                let line = s.a.idx.iter().map(|&i| &g.panels[s.a.panel].p[i]);
                line.filter(|q| within(q))
                    .map(flat)
                    .map(|q| (0..around.len()).map(|i| (around[i], around[(i + 1) % around.len()])).map(|(a, b)| ((b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0)).abs() / (b.0 - a.0).hypot(b.1 - a.1).max(1e-3)).fold(f32::MAX, f32::min))
                    .fold(0.0, f32::max)
            })
            .fold(0.0, f32::max)
    };
    std::thread::scope(|s| {
        for (feet, toes) in [("low", 3), ("low", 4), ("low", 5), ("digitigrade", 4), ("sock", 4)] {
            let deep = &deep;
            s.spawn(move || {
                let (soft, usual, more) = (deep(feet, toes, Some(0.3)), deep(feet, toes, None), deep(feet, toes, Some(if feet == "sock" { 1.2 } else { 2.0 })));
                assert!(soft < 0.8 && usual > soft + 0.2 && more > usual + 0.1 && more < 2.2, "{feet}, {toes} toes: {soft:.2}, {usual:.2}, {more:.2} cm");
            });
        }
    });
}

#[test]
fn paw_pieces_keep_their_names() {
    let names = |m: &Measurements, hands: &str, feet: &str| {
        let b = build(&with(m, hands, feet), false, None);
        let mut all = std::collections::BTreeSet::new();
        let mut long = std::collections::BTreeMap::<String, f32>::new();
        for g in &b.garments {
            all.extend(g.panels.iter().map(|p| p.name.clone()).chain(g.marks.iter().map(|m| m.name.clone())).filter(|n| !n.is_empty()));
            for s in &g.seams {
                let p = &g.panels[s.a.panel].p;
                *long.entry(s.name.clone()).or_default() += s.a.idx.windows(2).map(|w| (p[w[1]] - p[w[0]]).len()).sum::<f32>();
            }
        }
        (all, long)
    };
    // where two toes only just touch each other or the sole, a short seam may come and go
    let gone = |a: &std::collections::BTreeMap<String, f32>, b: &std::collections::BTreeMap<String, f32>| a.iter().filter(|(n, l)| **l > 3.0 && !b.contains_key(*n)).map(|(n, l)| format!("{n} ({l:.1} cm)")).collect::<Vec<_>>();
    for (hands, feet) in HANDS.into_iter().zip(FEET) {
        let sizes = [(BodyBase::Female, 0), (BodyBase::Female, 3), (BodyBase::Male, 5)];
        let [one, all @ ..] = std::thread::scope(|s| sizes.map(|(base, size)| s.spawn(move || names(&Measurements::sized(base, size), hands, feet))).map(|j| j.join().unwrap()));
        for ((base, size), two) in sizes[1..].iter().zip(all) {
            let who = format!("{hands} / {feet}, {base:?} {size}");
            assert!(one.0 == two.0, "{who}: gone {:?}, new {:?}", one.0.difference(&two.0).collect::<Vec<_>>(), two.0.difference(&one.0).collect::<Vec<_>>());
            let (old, new) = (gone(&one.1, &two.1), gone(&two.1, &one.1));
            assert!(old.is_empty() && new.is_empty(), "{who}: seams gone {old:?}, new {new:?}");
        }
    }
}

#[test]
fn foam_for_feet_unfolds_and_fits_together() {
    let found: Vec<String> = std::thread::scope(|s| {
        let jobs: Vec<_> = [("low", 2.5), ("digitigrade", 2.5), ("hooves", 1.5), ("digitigrade,three,foam", 4.0), ("low,sewn", 1.0), ("hooves,hard", 2.5), ("hooves,calf", 2.5), ("sock,calf", 1.5), ("digitigrade,sewn", 3.0)]
            .into_iter()
            .map(|(feet, sheet)| {
                s.spawn(move || {
                    let mut out = Vec::new();
                    for (base, size) in [(BodyBase::Female, 1), (BodyBase::Male, 4)] {
                        let mut st = with(&Measurements::sized(base, size), "", feet);
                        st.suit.filling.make = Make::Foam;
                        st.suit.filling.sheet = sheet;
                        let b = build(&st, false, None);
                        let who = format!("{feet} / {base:?} {size}");
                        let f = &b.padding.foam;
                        assert_eq!(f.garments.len(), 1, "{who}");
                        let g = &f.garments[0];
                        assert!(g.panels.len() >= if feet.contains("sock") { 4 } else { 8 } && finite(g), "{who}: {:?}", g.panels.iter().map(|p| &p.name).collect::<Vec<_>>());
                        seams_meet(g);
                        let mut flat = true;
                        for (p, l) in g.panels.iter().zip(&f.flats[0]).filter(|p| p.0.name.ends_with(" L")) {
                            let n = rims(&p.faces);
                            if n != 1 {
                                out.push(format!("{who} {}: {n} borders", p.name));
                            }
                            flat &= l.is_some();
                            let Some(l) = l else {
                                out.push(format!("{who} {} does not unfold", p.name));
                                continue;
                            };
                            if l.strain > 0.30 || overlap(l) > 0.045 {
                                out.push(format!("{who} {}: strain {:.2}, {:.2} cm2 over itself", p.name, l.strain, overlap(l)));
                            }
                        }
                        if flat {
                            if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| marks_pair_up(&who, f))) {
                                out.push(e.downcast_ref::<String>().cloned().unwrap_or_else(|| who.clone()));
                            }
                        }
                    }
                    out
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn odd_sizes_and_sliders_do_not_break_paws() {
    let found: Vec<String> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..3u32).map(|seed| {
            s.spawn(move || {
                let mut out = Vec::new();
                // (SEED and ALL_FULL look at others, and at all of them in full)
                let more = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
                let mut d = Dice(11 + 97 * (seed + 3 * more));
                for round in 0..14 {
                    let mut who = format!("{seed}.{round}");
                    let mut m = Measurements::sized(if d.roll() < 0.5 { BodyBase::Female } else { BodyBase::Male }, 2);
                    for f in FIELDS {
                        let v = m.get(f.key);
                        *m.get_mut(f.key) = v * d.pick(0.85, 1.18);
                    }
                    m.sanitize();
                    let i = (d.roll() * 7.99) as usize;
                    let mut st = with(&m, HANDS[i], FEET[(d.roll() * (FEET.len() as f32 - 0.01)) as usize]);
                    (st.paws.feet.calf, st.paws.feet.calf_fill) = (d.roll() < 0.4, d.pick(0.0, CALF_MOST));
                    st.suit.digi = d.roll() < 0.4;
                    let h = &mut st.paws.hands;
                    (h.stuff, h.back, h.longer, h.pad_stuff) = (d.pick(0.0, 3.0), d.pick(0.0, 2.6), d.pick(0.0, 4.0), d.pick(0.0, 1.5));
                    // (without any it is another shape than with a little)
                    if d.roll() < 0.4 {
                        (h.stuff, h.back) = (0.0, 0.0);
                    }
                    (h.ease, h.cuff, h.claw_len, h.claw_tip) = (d.pick(0.0, 5.0), d.pick(1.0, 20.0), d.pick(*CLAW_LONG.start(), *CLAW_LONG.end()), d.roll());
                    let f = &mut st.paws.feet;
                    let sock = f.style == FootStyle::Sock;
                    f.stuff = if sock { d.pick(0.3, 1.6) } else { d.pick(0.8, 4.0) };
                    f.around = if sock { d.pick(0.2, 1.4) } else { d.pick(1.2, 4.5) };
                    f.groove = if f.hoofed() { d.pick(1.0, 6.0) } else { d.pick(0.3, 2.0) };
                    (f.room, f.high, f.hock, f.hock_high) = (d.pick(0.2, 2.5), d.pick(3.0, 45.0), d.pick(*HOCK_OUT.start(), *HOCK_OUT.end()), d.pick(*HOCK_HIGH.start(), *HOCK_HIGH.end()));
                    (f.thick, f.pad_stuff, f.claw_len, f.claw_tip) = (d.pick(0.5, 4.0), d.pick(0.0, 1.5), d.pick(*CLAW_LONG.start(), *CLAW_LONG.end()), d.roll());
                    st.suit.filling.make = if d.roll() < 0.5 { Make::Print } else { Make::Foam };
                    who = format!("{who} / {}, {:?} {} toes{}", HANDS[i], st.paws.feet.style, st.paws.feet.toes, if st.paws.feet.fills_calf() { ", calf" } else { "" });
                    // (a quick look, as while a slider moves, may have a hole or touch itself)
                    let quick = round % 3 != 0 && std::env::var("ALL_FULL").is_err();
                    let b = build(&st, quick, None);
                    for g in b.garments.iter().chain(&b.padding.foam.garments) {
                        assert!(finite(g), "{who} {}", g.name);
                        seams_meet(g);
                        for p in g.panels.iter().filter(|p| is_paw(&p.name)) {
                            let twice = crowded(&p.faces).len();
                            if twice > 0 {
                                if !quick {
                                    out.push(format!("{who} {} (sheet {}): {twice} edges join more than two faces", p.name, g.name));
                                }
                                continue;
                            }
                            if rims(&p.faces) != 1 && !quick || !same_side(&p.faces) || !one_body(&p.faces) {
                                out.push(format!("{who} {} (sheet {}): {} borders, one side {}, one body {}", p.name, g.name, rims(&p.faces), same_side(&p.faces), one_body(&p.faces)));
                            }
                        }
                    }
                    for q in b.hard.iter().chain(&b.padding.solids) {
                        let f = &q.mesh.quads;
                        let full = crowded(f).len();
                        if full > 0 && quick {
                            continue;
                        }
                        if full > 0 || rims(f) != 0 || !one_body(f) || q.litres <= 0.0 {
                            out.push(format!("{who} {}: touches itself at {full}, {} holes, one body {}, {} litres", q.name, if full > 0 { 0 } else { rims(f) }, one_body(f), q.litres));
                        }
                    }
                }
                out
            })
        }).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

/// A hand opens as wide as its paw needs, whatever its size: this used to go on forever for some
/// hands with thick hooves.
#[test]
fn hands_of_any_size_find_how_far_they_open() {
    let mut d = Dice(5);
    for round in 0..3000 {
        let mut m = Measurements::sized(if d.roll() < 0.5 { BodyBase::Female } else { BodyBase::Male }, 2);
        for f in FIELDS {
            let v = m.get(f.key);
            *m.get_mut(f.key) = v * d.pick(0.8, 1.25);
        }
        m.sanitize();
        let mut h = with(&m, HANDS[round % 3], "").paws.hands;
        (h.stuff, h.back, h.longer) = (d.pick(0.0, 3.0), d.pick(0.0, 2.6), d.pick(0.0, 4.0));
        let turned = h.splay(&m);
        assert!(turned.iter().all(|a| a.abs() < 1.5), "{round} {}: {turned:?}", HANDS[round % 3]);
    }
}

/// The filling of the calf is in the suit or in the feet paws, and never in both.
#[test]
fn a_calf_is_filled_in_the_suit_or_in_the_paws() {
    let m = Measurements::sized(BodyBase::Female, 2);
    let mut st = with(&m, "", "hooves");
    st.suit.set_digi(true);
    (st.suit.pads.calves, st.suit.digi_calf, st.suit.hock) = (3.0, 0.9, 0.34);
    let suit = build(&st, false, None);
    let litres = |b: &Built, name: &str| b.padding.solids.iter().find(|s| s.name == name).map(|s| s.litres);
    let most = boot_most(&suit.person.body);
    let mut paws = st.clone();
    paws.fill_calf(true, most);
    // the shape moves over as it was, and the suit remembers its own
    let f = &paws.paws.feet;
    assert_eq!((f.calf, f.calf_fill, f.hock, f.hock_high, f.high), (true, 3.0, 0.9, 0.34, most));
    assert_eq!(paws.suit, st.suit);
    assert!(paws.calf_in_paws() && !paws.padded_suit().on.calves && paws.padded_suit().on.thighs);
    let here = build(&paws, false, None);
    assert!(litres(&suit, "Calf L").is_some() && litres(&here, "Calf L").is_none() && litres(&here, "Thigh L").is_some());
    let shoe = |b: &Built| litres(b, "Foot shoe L").unwrap();
    assert!(shoe(&here) > shoe(&suit) + 1.0, "{} and {} litres", shoe(&here), shoe(&suit));
    // from outside the leg looks the same: how far out the boot goes behind
    let back = |b: &Built, y: f32| b.garments.iter().flat_map(|g| &g.panels).filter(|p| p.name.ends_with(" L")).flat_map(|p| &p.p).filter(|p| (p.y - y).abs() < 1.0).map(|p| p.z).fold(f32::MAX, f32::min);
    for y in [15.0, 20.0, 25.0] {
        assert!((back(&suit, y) - back(&here, y)).abs() < 2.0, "{y}: {} and {}", back(&suit, y), back(&here, y));
    }
    // the sliders of the paws change the foam in the paws only
    paws.paws.feet.calf_fill = 5.0;
    let more = build(&paws, false, None);
    assert!(shoe(&more) > shoe(&here) + 0.3 && litres(&more, "Thigh L") == litres(&here, "Thigh L"));
    // back in the suit it is as before
    paws.fill_calf(false, most);
    assert_eq!((&paws.paws, &paws.suit), (&st.paws, &st.suit));
    assert_eq!(litres(&build(&paws, false, None), "Calf L"), litres(&suit, "Calf L"));
    // and once more in the paws with what was set there
    paws.fill_calf(true, most);
    assert_eq!(paws.paws, more.st.paws);
    // digitigrade paws always have it, with the shape from the suit, and low ones never
    let mut other = st.clone();
    other.pick_foot(FootStyle::Digitigrade);
    let f = &other.paws.feet;
    assert!(other.calf_in_paws() && !other.padded_suit().on.calves && !f.calf);
    assert_eq!((f.calf_fill, f.hock, f.hock_high), (3.0, 0.9, 0.34));
    other.fill_calf(true, most);
    assert!(!other.paws.feet.calf);
    other.pick_foot(FootStyle::Low);
    other.fill_calf(true, most);
    assert!(!other.calf_in_paws() && !other.paws.feet.shapes_leg() && other.padded_suit().on.calves);
    assert!(litres(&build(&other, false, None), "Calf L").is_some());
    // a sock has a calf of its own, to print or from sheets, also with a suit that ends at the knee
    let mut sock = with(&m, "", "sock,calf");
    sock.suit.calves = false;
    let b = build(&sock, false, None);
    let names: Vec<&str> = b.padding.solids.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Foot calf L", "Foot calf R"]);
    sock.paws.feet.calf = false;
    assert!(build(&sock, false, None).padding.solids.is_empty());
}

/// Feet paws that are sewn on begin where the legs of the suit end, as high as is set, and one goes
/// over into the other.
#[test]
fn a_sewn_leg_ends_at_the_feet_paws() {
    let m = Measurements::sized(BodyBase::Female, 2);
    std::thread::scope(|s| {
        for (feet, high) in [("digitigrade,sewn", 28.0), ("digitigrade,sewn", 20.0), ("hooves,sewn", 24.0), ("low,sewn", 10.0), ("sock,calf,sewn", 30.0)] {
            let m = &m;
            s.spawn(move || {
                let mut st = with(m, "", feet);
                st.suit.set_digi(true);
                st.paws.feet.high = high;
                let b = build(&st, false, None);
                let who = format!("{feet}, {high} cm");
                assert_eq!(b.garments.len(), 1, "{who}");
                let g = &b.garments[0];
                let top = b.person.body.lm.ankle + high;
                let end = g.panels.iter().filter(|p| !is_paw(&p.name)).flat_map(|p| &p.p).map(|p| p.y).fold(f32::MAX, f32::min);
                assert!((end - top).abs() < 1.5, "{who}: the suit ends at {end:.1}, the paws at {top:.1}");
                assert!(g.seams.iter().any(|q| q.name == "Foot paw seam L"), "{who}");
                // the calf is in one of them
                let has = |name: &str| b.padding.solids.iter().any(|s| s.name == name);
                assert!(has("Calf L") != st.calf_in_paws() && has("Thigh L"), "{who}: {:?}", b.padding.solids.iter().map(|s| &s.name).collect::<Vec<_>>());
                // no step at the seam
                let around = |y: f32| g.girth_at(|n| !n.contains("lining"), v3(0.0, y, 0.0), v3(0.0, 1.0, 0.0), true).unwrap_or_else(|| panic!("{who}: nothing at {y}"));
                let (below, above) = (around(end - 1.0), around(end + 1.0));
                assert!((below - above).abs() < 5.5, "{who}: {below:.1} cm below the seam, {above:.1} above");
                // leg markings are what is left of them above the paws
                let marks = |share: f32| {
                    let mut st = st.clone();
                    (st.suit.socks, st.suit.sock_len) = (true, share);
                    build(&st, true, None).garments[0].panels.iter().any(|p| p.name.starts_with("Sock"))
                };
                assert!(marks(0.8) && (high < 20.0 || !marks(0.2)), "{who}");
            });
        }
    });
}

/// The line between the two halves of a hoof is straight, and deeper with its slider.
#[test]
fn the_cleft_of_a_hoof_is_straight() {
    let m = Measurements::sized(BodyBase::Male, 2);
    let deep = |groove: f32| {
        let mut st = with(&m, "", "hooves");
        st.paws.feet.groove = groove;
        let b = build(&st, false, None);
        let g = worn(&b, "Feet paws");
        let body = &b.person.body;
        let names = || g.seams.iter().map(|s| &s.name).filter(|n| n.ends_with(" L")).collect::<Vec<_>>();
        let cleft = g.seams.iter().find(|s| s.name.to_lowercase().contains("cleft") && s.name.ends_with(" L")).unwrap_or_else(|| panic!("no cleft among {:?}", names()));
        let line: Vec<V3> = cleft.a.idx.iter().map(|&i| body.foot_local(g.panels[cleft.a.panel].p[i])).collect();
        let off = line.iter().map(|q| q.x.abs()).fold(0.0, f32::max);
        assert!(line.len() > 10 && off < 0.06, "it is {off:.2} cm beside the middle");
        // how far the halves go out in front of it on the floor
        let low = line.iter().copied().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        let tip = g.panels.iter().filter(|p| p.name.starts_with("Foot hoof") && p.name.ends_with(" L")).flat_map(|p| &p.p).map(|q| body.foot_local(*q)).filter(|q| (q.y - low.y).abs() < 1.5).map(|q| q.z).fold(0.0, f32::max);
        assert!(tip > 0.0, "{:?}", g.panels.iter().map(|p| &p.name).collect::<Vec<_>>());
        tip - low.z
    };
    let (soft, usual) = (deep(1.0), deep(5.0));
    assert!(soft < 1.6 && usual > 2.5, "{soft:.1} and {usual:.1} cm");
}

/// High paws have their filling behind the leg. In front there is only what holds the shape.
#[test]
fn high_paws_are_thin_in_front() {
    std::thread::scope(|s| {
        for (base, size) in [(BodyBase::Female, 1), (BodyBase::Male, 3)] {
            for feet in ["digitigrade", "digitigrade,sewn", "hooves,calf"] {
                s.spawn(move || {
                    let b = build(&with(&Measurements::sized(base, size), "", feet), false, None);
                    let (body, high) = (&b.person.body, 28.0);
                    let skin: Vec<V3> = b.garments.iter().flat_map(|g| &g.panels).filter(|p| p.name.starts_with("Boot ")).flat_map(|p| p.p.iter().copied()).filter(|p| p.x > 0.0).collect();
                    for up in [0.35, 0.5, 0.65] {
                        let y = body.lm.ankle + up * high;
                        let z = |f: fn(f32, f32) -> f32, from: f32| skin.iter().filter(|p| (p.y - y).abs() < 0.8).map(|p| p.z).fold(from, f);
                        let (cz, r) = (body.leg.center(y).1, |th: f32| body.leg.radius(y, th));
                        let (front, behind) = (z(f32::max, f32::MIN) - cz - r(0.0), cz - r(std::f32::consts::PI) - z(f32::min, f32::MAX));
                        assert!(front > 0.8 && front < 3.6 && behind > front + 3.0, "{feet}, {base:?} {size}, {up}: {front:.1} cm in front, {behind:.1} behind");
                    }
                });
            }
        }
    });
}

/// A hoof is a cap with a rim: it stands out from the fur, and each half of it has its own bow.
#[test]
fn a_hoof_has_a_rim_where_the_foot_goes_in() {
    for base in [BodyBase::Female, BodyBase::Male] {
        let b = build(&with(&Measurements::sized(base, 2), "", "hooves"), false, None);
        let (g, body) = (worn(&b, "Feet paws"), &b.person.body);
        let local = |fur: bool| g.panels.iter().filter(move |p| p.name.ends_with(" L") && p.name.starts_with(if fur { "Boot " } else { "Foot hoof" }) && !p.name.contains("sole")).flat_map(|p| &p.p).map(|q| body.foot_local(*q)).collect::<Vec<_>>();
        let (fur, hoof) = (local(true), local(false));
        // the highest of the hoof, and the fur right behind it
        let top = |x: f32| hoof.iter().copied().filter(|q| (q.x - x).abs() < 0.8).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        for x in [-4.0, 4.0] {
            let t = top(x);
            let near = fur.iter().filter(|q| (q.x - x).abs() < 0.8 && q.y > 0.5 * t.y).max_by(|a, b| a.z.total_cmp(&b.z)).unwrap();
            assert!(t.y - near.y > 0.4 && t.z > near.z, "{base:?} {x}: {:.1} cm high, the fur beside it {:.1}", t.y, near.y);
            assert!(t.y - top(0.0).y > 0.5, "{base:?} {x}: {:.1} and {:.1} at the cleft", t.y, top(0.0).y);
        }
    }
}

#[test]
fn socks_have_paw_prints_below() {
    let m = Measurements::sized(BodyBase::Female, 2);
    for (feet, n) in [("sock", 5), ("sock,no-pads,three", 4), ("sock,foam", 5), ("low,no-pads", 0), ("hooves", 0)] {
        let b = build(&with(&m, "", feet), true, None);
        assert_eq!(b.garments.iter().flat_map(|g| &g.panels).filter(|p| p.name.contains(" pad") && p.name.ends_with(" L")).count(), n, "{feet}");
    }
}

#[test]
fn old_projects_have_their_paws_back() {
    let f = std::env::temp_dir().join(format!("old-paws-{}.avatar", std::process::id()));
    std::fs::write(&f, r#"{"format":"ferret-avatar-1","project":{"top":{"style":"Fursuit"},"suit":{"color":[0.1,0.4,0.7],"handpaws":true,"feetpaws":true}}}"#).unwrap();
    let Opened::Project(s, _) = State::load(&f).unwrap() else { panic!("read as a client") };
    std::fs::remove_file(&f).unwrap();
    assert!(s.paws.hands.on && s.paws.feet.on);
    let uses = s.in_use();
    for part in ["body", "hand paws", "feet paws", "hand cuffs"] {
        assert_eq!(s.furs.get(uses.fur(part)).unwrap().color, [0.1, 0.4, 0.7], "{part}");
    }
}

#[test]
fn window_has_a_paws_tab_only_with_paws() {
    let mut h = Hand::new([1500.0, 940.0], Args { top: Some("fursuit".into()), ..Default::default() });
    h.app.st.suit.padded = true;
    let tabs = |h: &Hand| h.texts().iter().any(|t| t.0 == "Paws" && t.1.center().y < main_tab(h, "Export").y + 4.0);
    let click_box = |h: &mut Hand, name: &str| {
        let at = h.texts().iter().rev().find(|t| t.0 == name).unwrap_or_else(|| panic!("no {name}")).1.center();
        h.click_at(at);
        h.settle();
        h.frames(3);
    };
    assert!(!tabs(&h));
    h.click_at(main_tab(&h, "Outfit"));
    click_box(&mut h, "Feet paws");
    assert!(h.app.st.paws.feet.on && tabs(&h));
    h.click_at(main_tab(&h, "Paws"));
    h.frames(3);
    // only the feet are there to set up
    assert!(h.texts().iter().any(|t| t.0 == "Sole") && !h.texts().iter().any(|t| t.0 == "Set up"));
    h.click_at(main_tab(&h, "Outfit"));
    h.frames(3);
    click_box(&mut h, "Hand paws");
    let has = |h: &Hand, name: &str| h.texts().iter().find(|t| t.0 == name).map(|t| t.1.center());
    // how far the hand is open is with the rest of the pose, on the left
    assert!(has(&h, "Open the hand").is_some_and(|p| p.x < 300.0 && p.y > has(&h, "Legs apart").unwrap().y));
    h.click_at(main_tab(&h, "Paws"));
    h.frames(3);
    assert!(h.texts().iter().any(|t| t.0 == "Set up"));
    assert_eq!(h.texts().iter().filter(|t| t.0 == "Open the hand").count(), 1);
    // without any stuffing at first
    assert_eq!((h.app.st.paws.hands.stuff, h.app.st.paws.hands.back), (0.0, 0.0));
    // the calf goes to the paws and back
    h.click("Feet paws");
    h.settle();
    h.frames(3);
    // (low ones have only a height, and digitigrade ones have it always)
    let pick = |h: &mut Hand, from: &str, to: &str| {
        h.click(from);
        h.click(to);
        h.settle();
        h.frames(3);
    };
    let there = |h: &Hand, name: &str| h.texts().iter().any(|t| t.0 == name);
    let first = h.app.st.paws.feet.style.label();
    if first != "Low paws" {
        pick(&mut h, first, "Low paws");
    }
    assert!(there(&h, "Height") && !there(&h, "Calf") && !h.app.st.calf_in_paws());
    pick(&mut h, "Low paws", "High, digitigrade");
    assert!(there(&h, "Height") && there(&h, "Calf") && there(&h, "Hock height") && !there(&h, "In the suit") && h.app.st.calf_in_paws());
    pick(&mut h, "High, digitigrade", "Hooves");
    assert!(there(&h, "Height") && there(&h, "Cleft") && !h.app.st.calf_in_paws());
    h.click("In the feet paws");
    h.settle();
    assert!(h.app.st.calf_in_paws() && h.texts().iter().any(|t| t.0 == "Thickness"));
    h.click_at(main_tab(&h, "Padding"));
    h.frames(3);
    assert!(!h.texts().iter().any(|t| t.0 == "Calves"));
    h.click_at(main_tab(&h, "Paws"));
    h.frames(3);
    h.click("In the suit");
    h.settle();
    assert!(!h.app.st.paws.feet.calf);
    h.click("Sewn into the suit");
    h.settle();
    assert!(h.app.st.paws.hands.worn == Worn::Sewn || h.app.st.paws.feet.worn == Worn::Sewn);
    // taken off, the tab is gone and nothing is lost
    h.click_at(main_tab(&h, "Outfit"));
    h.frames(3);
    click_box(&mut h, "Hand paws");
    click_box(&mut h, "Feet paws");
    assert!(!tabs(&h) && !h.app.st.paws.hands.on && !h.app.st.paws.feet.on);
}

#[test]
fn paws_export_as_patterns_and_parts() {
    let dir = std::env::temp_dir().join(format!("avatar-paws-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = with(&Measurements::sized(BodyBase::Female, 2), "five,print", "hooves,hard,foam");
    st.suit.filling.make = Make::Foam;
    let mut b = build(&st, false, None);
    b.pack();
    let opt = ExportOptions { items: Item::ALL.to_vec(), ..Default::default() };
    let made = export(&dir.join("p.obj"), &b, &opt).unwrap();
    assert!(made.iter().all(|f| f.exists()));
    opens_flat(&std::fs::read_to_string(dir.join("p.fpat")).unwrap(), b.sheet());
    opens_flat(&std::fs::read_to_string(dir.join("p_foam.fpat")).unwrap(), b.padding.foam.sheet());
    // hard parts: five claws and a hoof for each side
    let stl: Vec<String> = made.iter().filter(|f| f.extension().is_some_and(|e| e == "stl")).map(|f| f.file_stem().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(b.hard.len(), 12, "{:?}", b.hard.iter().map(|s| &s.name).collect::<Vec<_>>());
    assert!(b.hard.iter().all(|s| stl.contains(&s.name.replace(' ', "_"))), "{stl:?}");
    let work = std::fs::read_to_string(dir.join("p_worksheet.txt")).unwrap();
    assert!(work.to_lowercase().contains("paw"), "{work}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Suit, lining and paw lie one over the other where a paw is worn on top.
#[test]
fn layers_do_not_come_through_each_other() {
    fn tri(p: V3, a: V3, b: V3, c: V3) -> (f32, f32) {
        // closest of a dense grid of points, and on which side
        let n = (b - a).cross(c - a).norm();
        let mut best = (f32::MAX, 0.0);
        for i in 0..=8 {
            for j in 0..=8 - i {
                let q = a + (b - a) * (i as f32 / 8.0) + (c - a) * (j as f32 / 8.0);
                let d = (p - q).len();
                if d < best.0 {
                    best = (d, (p - q).dot(n));
                }
            }
        }
        best
    }
    let check = |base: BodyBase, size: usize, hands: &str, feet: &str| {
        let b = build(&with(&Measurements::sized(base, size), hands, feet), false, None);
        let of = |word: &'static [&'static str]| b.garments.iter().flat_map(|g| &g.panels).filter(move |p| p.name.ends_with(" L") && word.iter().any(|w| p.name.starts_with(w)));
        for (outer, inner) in [(&["Paw cuff", "Paw palm", "Paw back"][..], &["Glove", "Sleeve"][..]), (&["Paw cuff", "Paw palm", "Paw back", "Hoof"][..], &["Paw lining"][..]), (&["Paw lining"][..], &["Glove", "Sleeve"][..]), (&["Boot"][..], &["Sock", "Leg", "Front", "Back"][..]), (&["Boot"][..], &["Foot lining"][..]), (&["Foot lining"][..], &["Sock", "Leg", "Front", "Back"][..])] {
            // (sewn on, one ends where the other begins)
            if feet.contains("sewn") && inner[0] == "Sock" {
                continue;
            }
            let tris: Vec<[V3; 3]> = of(inner).flat_map(|p| p.faces.iter().flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]]).map(|t| t.map(|i| p.p[i as usize])).collect::<Vec<_>>()).filter(|t| (t[1] - t[0]).cross(t[2] - t[0]).len() > 1e-4).collect();
            let mut near: Vec<(f32, V3)> = vec![];
            for p in of(outer) {
                for q in p.p.iter().step_by(3) {
                    let d = tris.iter().filter(|t| (t[0] - *q).len() < 5.0).map(|t| tri(*q, t[0], t[1], t[2])).fold((f32::MAX, 0.0), |a, b| if b.0 < a.0 { b } else { a });
                    if d.0 < 1.0 {
                        near.push((d.1, *q));
                    }
                }
            }
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            if near.is_empty() {
                continue;
            }
            let at = |k: f32| near[((near.len() - 1) as f32 * k) as usize].0;
            assert!(at(0.0) > 0.03, "{base:?} {size}, {outer:?} over {inner:?}: {:.2} cm at {:?}, {} of {} points", at(0.0), near[0].1, near.iter().filter(|q| q.0 < 0.03).count(), near.len());
        }
    };
    let all = [
        (BodyBase::Female, 2, "four", "low"),
        (BodyBase::Male, 4, "four", "digitigrade"),
        (BodyBase::Female, 0, "five", "sock"),
        (BodyBase::Male, 1, "hooves", "hooves"),
        (BodyBase::Female, 2, "", "sock,calf,sewn"),
        (BodyBase::Male, 3, "", "digitigrade,sewn"),
        (BodyBase::Female, 4, "", "low,sewn"),
    ];
    std::thread::scope(|s| {
        for (base, size, hands, feet) in all {
            let check = &check;
            s.spawn(move || check(base, size, hands, feet));
        }
    });
}

/// Close to a paw the hip before it is left out. From further away all is there again.
#[test]
fn a_close_look_leaves_nothing_out_from_further_away() {
    let mut h = Hand::new([1500.0, 900.0], Args { feet: Some("low".into()), top: Some("fursuit".into()), ..Default::default() });
    h.settle();
    let a = &mut h.app;
    a.look_near(crate::app::Near::Foot);
    let (_, _, _, fwd) = a.cam.basis();
    let front = a.cam.target - fwd * (a.cam.clip * 1.2);
    let size = (800.0, 600.0);
    assert!(a.cam.on_screen(front, size).is_none() && a.cam.on_screen(a.cam.target, size).is_some());
    a.cam.dist *= 1.3;
    assert!(a.cam.on_screen(front, size).is_some());
}

/// How the fingers of the paw share those of the client.
fn shared(hands: &str) -> Vec<Vec<usize>> {
    match hands.split(',').next().unwrap() {
        "four" => vec![vec![0], vec![1], vec![2, 3]],
        "five" => vec![vec![0], vec![1], vec![2], vec![3]],
        _ => vec![vec![0, 1], vec![2, 3]],
    }
}

/// The cloth of the left hand paw as it lies on the plane of the hand: whether it covers a place
/// there (away from the wrist, and towards the thumb).
fn shadow(b: &Built) -> impl Fn((f32, f32)) -> bool {
    let h = b.person.body.hand_frame;
    let on = move |p: V3| ((p - h.o).dot(h.dir), (p - h.o).dot(h.wide));
    let cloth: Vec<[(f32, f32); 3]> = b
        .garments
        .iter()
        .flat_map(|g| &g.panels)
        .filter(|p| is_hand(&p.name) && p.name.ends_with(" L"))
        .flat_map(|p| p.faces.iter().flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]]).map(|t| t.map(|i| on(p.p[i as usize]))))
        .collect();
    move |q| {
        cloth.iter().any(|t| {
            let side: [f32; 3] = std::array::from_fn(|k| (t[(k + 1) % 3].0 - t[k].0) * (q.1 - t[k].1) - (t[(k + 1) % 3].1 - t[k].1) * (q.0 - t[k].0));
            side.iter().all(|s| *s > 0.0) || side.iter().all(|s| *s < 0.0)
        })
    }
}

/// The paw follows the client's hand: every finger lies in the middle of its own, and beside the
/// palm there is as much room all the way up to the little finger.
#[test]
fn a_hand_is_in_the_middle_of_its_paw() {
    std::thread::scope(|s| {
        for (hands, base, size) in [("four", BodyBase::Female, 0), ("four", BodyBase::Male, 5), ("five", BodyBase::Female, 3), ("five", BodyBase::Male, 1), ("hooves", BodyBase::Female, 2), ("hooves", BodyBase::Male, 4)] {
            for (stuff, back) in [(0.0, 0.0), (0.3, 0.0), (1.8, 1.3), (3.0, 2.6)] {
                s.spawn(move || {
                    let mut st = with(&Measurements::sized(base, size), &format!("{hands},no-lining,no-pads,no-claws"), "");
                    (st.paws.hands.stuff, st.paws.hands.back) = (stuff, back);
                    let b = build(&st, true, None);
                    let (h, who) = (b.person.body.hand_frame, format!("{hands}, {base:?} {size}, {stuff} cm"));
                    let covered = shadow(&b);
                    // how far there is cloth from a place on
                    let reach = |c: V3, to: V3| (0..400).map(|i| 0.05 * i as f32).find(|t| { let q = c + to * *t - h.o; !covered((q.dot(h.dir), q.dot(h.wide))) }).unwrap_or(20.0);
                    for g in shared(hands) {
                        let [from, tip] = [2, 3].map(|j| g.iter().fold(V3::default(), |a, &k| a + h.fingers[k][j]) * (1.0 / g.len() as f32));
                        let side = h.up.cross((tip - from).norm()).norm();
                        for t in [0.3, 0.6, 0.9] {
                            let (l, r) = (reach(from.lerp(tip, t), side), reach(from.lerp(tip, t), side * -1.0));
                            assert!((l - r).abs() < 0.45, "{who}: finger {g:?} has {l:.2} and {r:.2} cm beside it");
                        }
                    }
                    let end = (h.hinges[3] - h.o).dot(h.dir);
                    let room: Vec<f32> = (0..=8).map(|i| h.o + h.dir * lerp(0.35 * end, 0.9 * end, i as f32 / 8.0)).map(|c| reach(c, h.wide * -1.0) - crate::field::exit_ray(&|q| b.person.body.parts(q, crate::body::HAND), c, h.wide * -1.0, 0.1, 12.0)).collect();
                    let (least, most) = room.iter().fold((f32::MAX, f32::MIN), |(a, b), r| (a.min(*r), b.max(*r)));
                    assert!(least > 0.2 && most < 1.5 + 0.35 * stuff && most - least < 0.7, "{who}: {least:.2} to {most:.2} cm beside the palm");
                });
            }
        }
    });
}

/// No paw is a mitten: seen from above there is a gap between every two fingers, however much is
/// stuffed into them.
#[test]
fn fingers_of_a_paw_never_grow_together() {
    std::thread::scope(|s| {
        for (hands, base, size) in [("four", BodyBase::Female, 0), ("four", BodyBase::Male, 5), ("five", BodyBase::Female, 1), ("five", BodyBase::Male, 4), ("hooves", BodyBase::Female, 3), ("five,sewn", BodyBase::Male, 2)] {
            s.spawn(move || {
                let m = Measurements::sized(base, size);
                // (with nothing on the back of the hand the gap begins a little further out)
                for (stuff, back, out) in [(0.0, 0.0, 0.0), (0.6, 1.3, 0.0), (1.8, 1.3, 0.0), (3.0, 1.3, 0.0), (1.8, 0.0, 0.25)] {
                    let mut st = with(&m, &format!("{hands},no-lining,no-pads,no-claws"), "");
                    (st.paws.hands.stuff, st.paws.hands.back) = (stuff, back);
                    // (thick fingers are longer, or they would be balls)
                    st.paws.hands.longer = if stuff > 0.5 { 1.0 } else { 0.6 };
                    let b = build(&st, true, None);
                    let h = b.person.body.hand_frame;
                    let on = |p: V3| ((p - h.o).dot(h.dir), (p - h.o).dot(h.wide));
                    let covered = shadow(&b);
                    // (hooves begin only beyond the last joint)
                    let from = out + if hands.starts_with("hooves") { 0.5 } else { 0.0 };
                    let mut fingers: Vec<[V3; 2]> = shared(hands).iter().map(|g| [from, 1.0].map(|t| g.iter().fold(V3::default(), |a, &k| a + h.fingers[k][2].lerp(h.fingers[k][3], t)) * (1.0 / g.len() as f32))).collect();
                    // (the thumb is short: its joint is still in the hand)
                    fingers.push([h.thumb_line[2].lerp(h.thumb_line[3], 0.7 + out), h.thumb_line[3]]);
                    let n = fingers.len();
                    for (i, j) in (0..n - 2).map(|i| (i, i + 1)).chain([(0, n - 1)]) {
                        for k in 0..2 {
                            let (a, b) = (on(fingers[i][k]), on(fingers[j][k]));
                            assert!(covered(a) && covered(b), "{hands}, {base:?} {size}, {stuff} cm: no cloth on a finger");
                            let free = (5..=35).any(|t| !covered((a.0 + (b.0 - a.0) * t as f32 / 40.0, a.1 + (b.1 - a.1) * t as f32 / 40.0)));
                            assert!(free, "{hands}, {base:?} {size}, {stuff} and {back} cm: fingers {i} and {j} have grown together at {}", ["their last joints", "their tips"][k]);
                        }
                    }
                }
            });
        }
    });
}

/// The slider that opens the hand turns the fingers in the view. What is sewn stays as it is.
#[test]
fn opening_the_hand_changes_only_the_view() {
    let m = Measurements::sized(BodyBase::Male, 3);
    let mut b = build(&with(&m, "four", ""), false, None);
    let sewn = |b: &Built| {
        let cloth: Vec<V3> = b.garments.iter().flat_map(|g| g.panels.iter().flat_map(|p| p.p.clone())).collect();
        let flat: Vec<[f64; 2]> = b.flats.iter().flatten().flatten().flat_map(|f| f.uv.clone()).collect();
        (cloth, flat, b.garments.iter().flat_map(|g| g.seams.iter().map(|s| s.name.clone())).collect::<Vec<_>>())
    };
    let seen = |b: &Built| b.views.iter().flat_map(|v| v.mesh.pos.clone()).chain(b.skin.pos.clone()).collect::<Vec<V3>>();
    b.open_hands(1.0);
    let (was, wide) = (sewn(&b), seen(&b));
    let h = b.person.body.hand_frame;
    b.open_hands(0.0);
    let shut = seen(&b);
    assert!(sewn(&b) == was, "the pattern changed");
    let q = |p: &V3| (v3(p.x.abs(), p.y, p.z) - h.o).dot(h.dir);
    let far = wide.iter().zip(&shut).map(|(a, b)| (*a - *b).len()).fold(0.0, f32::max);
    assert!(far > 4.0, "fingers move only {far} cm");
    for (a, b) in wide.iter().zip(&shut) {
        assert!(b.x.is_finite() && b.y.is_finite() && b.z.is_finite());
        assert!(q(a) > -1.0 || (*a - *b).len() < 0.05, "the cuff moves at {:.1}", q(a));
    }
    // the outer fingers come closer to each other
    let reach = |s: &[V3]| {
        let near: Vec<f32> = s.iter().zip(&wide).filter(|(_, a)| a.x > 0.0 && (**a - h.o).dot(h.dir) > 0.55 * h.len && (**a - h.o).len() < 2.0 * h.len).map(|(p, _)| (*p - h.o).dot(h.wide)).collect();
        near.iter().copied().fold(f32::MIN, f32::max) - near.iter().copied().fold(f32::MAX, f32::min)
    };
    assert!(reach(&shut) < reach(&wide) - 3.0, "{:.1} open, {:.1} closed", reach(&wide), reach(&shut));
    b.open_hands(1.0);
    assert!(seen(&b).iter().zip(&wide).all(|(a, b)| (*a - *b).len() < 1e-3), "it does not open again");
}

/// The color of the cuff begins at the same height at the thumb and at the little finger.
#[test]
fn a_cuff_is_as_high_on_both_sides() {
    std::thread::scope(|s| {
        for (hands, base, size) in [("four", BodyBase::Female, 2), ("five", BodyBase::Male, 4), ("hooves", BodyBase::Female, 0), ("four,wrist", BodyBase::Male, 1)] {
            s.spawn(move || {
                for cuff in [4.0, 6.0, 12.0] {
                    let mut st = with(&Measurements::sized(base, size), hands, "");
                    st.paws.hands.cuff = cuff;
                    let b = build(&st, true, None);
                    let g = worn(&b, "Hand paws");
                    let long: Vec<f32> = g.seams.iter().filter(|s| s.name == "Paw cuff side L").map(|s| s.a.idx.windows(2).map(|w| (g.panels[s.a.panel].p[w[1]] - g.panels[s.a.panel].p[w[0]]).len()).sum()).collect();
                    assert_eq!(long.len(), 2, "{hands} {cuff}");
                    assert!((long[0] - long[1]).abs() < 0.5, "{hands}, {base:?} {size}, {cuff} cm: {:.1} and {:.1}", long[0], long[1]);
                }
            });
        }
    });
}

/// The sides of a gap that cross at its bottom are put side by side, and keep their length.
#[test]
fn a_crossed_gap_is_put_right() {
    // a sheet with a slot from above, whose sides cross just above its bottom
    let slot = [[6.0, 8.0], [5.2, 4.0], [4.9, 3.0], [4.8, 2.4], [5.0, 2.0], [5.2, 2.4], [5.1, 3.0], [4.8, 4.0], [4.0, 8.0]];
    let mut uv: Vec<[f64; 2]> = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0]].into_iter().chain(slot).chain([[0.0, 8.0]]).collect();
    let rim: Vec<usize> = (0..uv.len()).collect();
    let long = |uv: &[[f64; 2]]| (0..uv.len()).map(|i| (uv[i], uv[(i + 1) % uv.len()])).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum::<f64>();
    let (over, before) = (crate::flat::laps(&uv).0, long(&uv));
    assert!(over > 0.05, "{over}");
    crate::flat::uncross(&rim, &mut uv);
    assert!(crate::flat::laps(&uv).0 < 1e-3, "{uv:?}");
    assert!((long(&uv) - before).abs() < 0.8, "{before:.2}, then {:.2}", long(&uv));
}

/// Where a hand comes out of its paw the cloth is only cut open: nothing is missing, and the cut is
/// long enough to get through.
#[test]
fn openings_are_cuts_and_not_holes() {
    std::thread::scope(|s| {
        for (hands, base, size) in [("four", BodyBase::Female, 2), ("five", BodyBase::Male, 4), ("hooves", BodyBase::Female, 0), ("five,sewn", BodyBase::Male, 1), ("four,one-piece,no-lining", BodyBase::Female, 5)] {
            s.spawn(move || {
                let m = Measurements::sized(base, size);
                let [shut, open] = ["", ",slits,wrist"].map(|w| build(&with(&m, &format!("{hands}{w}"), ""), false, None));
                let who = format!("{hands}, {base:?} {size}");
                let area = |b: &Built| b.garments.iter().flat_map(|g| &g.panels).filter(|p| is_hand(&p.name) && p.name.ends_with(" L")).map(|p| p.area()).sum::<f32>();
                assert!((area(&shut) / area(&open) - 1.0).abs() < 0.01, "{who}: {:.0} cm2 of cloth, and {:.0} with openings", area(&shut), area(&open));
                assert!(shut.garments.iter().all(|g| g.slits().is_empty()), "{who}");
                let cuts: Vec<(String, f32)> = open
                    .garments
                    .iter()
                    .flat_map(|g| {
                        let long = |(p, idx): &(usize, &[usize])| idx.windows(2).map(|w| (g.panels[*p].p[w[1]] - g.panels[*p].p[w[0]]).len()).sum::<f32>();
                        let names = g.marks.iter().filter(|m| m.cut && !g.panels[m.panel].name.contains("lining")).map(|m| m.name.clone()).chain(g.edges.iter().filter(|e| e.name.contains(" slit") && !g.panels[e.parts[0].panel].name.contains("lining")).map(|e| e.name.clone()));
                        names.zip(g.slits().iter().map(long).collect::<Vec<_>>()).collect::<Vec<_>>()
                    })
                    .filter(|c| c.0.ends_with(" L"))
                    .collect();
                // one for every finger and the thumb
                let n = if hands.starts_with("five") { 5 } else if hands.starts_with("four") { 4 } else { 3 };
                let (fingers, wrist): (Vec<_>, Vec<_>) = cuts.iter().partition(|c| !c.0.contains("wrist"));
                assert_eq!(fingers.len(), n, "{who}: {cuts:?}");
                assert!(fingers.iter().all(|c| c.1 > 1.6 && c.1 < 9.0), "{who}: {cuts:?}");
                assert!(!wrist.is_empty() && wrist.iter().all(|c| c.1 > 0.3 * m.wrist), "{who}: {cuts:?}, wrist {}", m.wrist);
                // a cut in the middle of a piece is no border of it
                assert!(open.garments.iter().flat_map(|g| &g.panels).filter(|p| is_hand(&p.name)).all(|p| rims(&p.faces) == 1), "{who}");
            });
        }
    });
}

/// Claws of every length up to 10 cm, from blunt to thin.
#[test]
fn claws_are_as_long_and_as_pointed_as_asked() {
    let m = Measurements::sized(BodyBase::Female, 2);
    std::thread::scope(|s| {
        for (long, tips) in [(1.0, vec![0.0, 1.0]), (2.4, vec![0.3, 0.5]), (5.0, vec![0.0, 0.6]), (10.0, vec![0.0, 0.3, 0.6, 1.0])] {
            for tip in tips {
                let m = &m;
                s.spawn(move || {
                    let of = |hands: &str, feet: &str| {
                        let mut st = with(m, hands, feet);
                        (st.paws.hands.claw_len, st.paws.hands.claw_tip) = (long, tip);
                        (st.paws.feet.claw_len, st.paws.feet.claw_tip) = (long, tip);
                        build(&st, false, None)
                    };
                    let who = format!("{long} cm, {tip}");
                    let sewn = of("four", "low,claws");
                    let bad = wrong(&sewn);
                    assert!(bad.is_empty(), "{who}: {}", bad.join(", "));
                    // blunt ones do not open flat in one piece
                    let pieces = sewn.garments.iter().flat_map(|g| &g.panels).filter(|p| p.name.starts_with("Thumb claw") && p.name.ends_with(" L")).count();
                    assert_eq!(pieces, if tip < 0.35 { 2 } else { 1 }, "{who}");
                    let far = |p: &[V3]| p.iter().flat_map(|a| p.iter().map(|b| (*a - *b).len())).fold(0.0, f32::max);
                    let cloth: Vec<V3> = sewn.garments.iter().flat_map(|g| &g.panels).filter(|p| p.name.starts_with("Thumb claw") && p.name.ends_with(" L")).flat_map(|p| p.p.clone()).collect();
                    assert!(far(&cloth) > long * 0.95 && far(&cloth) < long + 1.6, "{who}: {:.1} cm sewn", far(&cloth));
                    let hard = of("four,print", "low,print");
                    let bad = wrong(&hard);
                    assert!(bad.is_empty(), "{who}: {}", bad.join(", "));
                    let claws: Vec<_> = hard.hard.iter().filter(|q| q.name.contains("claw") && q.name.ends_with(" L")).collect();
                    assert_eq!(claws.len(), 8, "{who}");
                    for c in claws {
                        // (with its plate, which lies under the cloth)
                        let l = far(&c.mesh.pos);
                        assert!(l > long && l < long + 2.6, "{who}: {} is {l:.1} cm", c.name);
                        // it stands on its plate to be printed: a lot of it lies on the bed
                        let up = c.stand.expect("no side to stand on");
                        let low = c.mesh.pos.iter().map(|p| p.dot(up)).fold(f32::MAX, f32::min);
                        assert!(c.mesh.pos.iter().filter(|p| p.dot(up) < low + 0.01).count() > 50, "{who}: {} does not stand", c.name);
                    }
                });
            }
        }
    });
}

/// The plate of a printed claw is inside the paw, and so far from the edge that it can be sewn on.
#[test]
fn the_plate_of_a_claw_stays_inside() {
    std::thread::scope(|s| {
        for (hands, base, size) in [("four", BodyBase::Female, 0), ("five", BodyBase::Female, 2), ("five", BodyBase::Male, 5), ("four", BodyBase::Male, 3)] {
            for (long, stuff) in [(1.5, 0.0), (4.0, 0.0), (10.0, 0.0), (4.0, 2.0)] {
                s.spawn(move || {
                    let mut st = with(&Measurements::sized(base, size), &format!("{hands},print"), "");
                    (st.paws.hands.claw_len, st.paws.hands.stuff) = (long, stuff);
                    let b = build(&st, false, None);
                    let cloth: Vec<[V3; 3]> = b.garments.iter().flat_map(|g| &g.panels).filter(|p| ["Paw palm", "Paw back", "Paw cuff"].iter().any(|n| p.name.starts_with(n)) && p.name.ends_with(" L")).flat_map(|p| p.faces.iter().flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]]).map(|t| t.map(|i| p.p[i as usize]))).collect();
                    // how much of the view all around is cloth: about 1 inside, and 0 outside
                    let around = |p: V3| cloth.iter().map(|t| t.map(|q| q - p)).map(|[a, b, c]| 2.0 * a.dot(b.cross(c)).atan2(a.len() * b.len() * c.len() + a.dot(b) * c.len() + b.dot(c) * a.len() + c.dot(a) * b.len())).sum::<f32>().abs() / (2.0 * TAU);
                    let h = b.person.body.hand_frame;
                    for c in b.hard.iter().filter(|q| q.name.contains("claw") && q.name.ends_with(" L")) {
                        let up = c.stand.unwrap();
                        let low = c.mesh.pos.iter().map(|p| p.dot(up)).fold(f32::MAX, f32::min);
                        let plate: Vec<V3> = c.mesh.pos.iter().copied().filter(|p| p.dot(up) < low + 0.2).collect();
                        let who = format!("{hands}, {base:?} {size}, {long} cm, {stuff} cm of filling: the plate of {}", c.name);
                        let out = plate.iter().filter(|p| around(**p) < 0.5).count();
                        assert!(out == 0, "{who} comes out at {out} of {} points", plate.len());
                        // and it is not where the client's finger is
                        let near = plate.iter().map(|p| b.person.body.parts(*p, crate::body::HAND)).fold(f32::MAX, f32::min);
                        assert!(near > 0.05, "{who} is {:.2} cm in the finger", -near);
                        assert!(plate.iter().all(|p| (*p - h.o).dot(h.dir) > 0.0));
                    }
                });
            }
        }
    });
}

/// The right paw can have colors of its own. The pieces stay the same.
#[test]
fn a_right_paw_can_have_other_colors() {
    let m = Measurements::sized(BodyBase::Female, 2);
    let st = with(&m, "four,print", "low,claws,foam");
    let same = build(&st, false, None);
    let mut two = st.clone();
    let (blue, red) = ([0.1, 0.2, 0.9], [0.9, 0.1, 0.1]);
    let mut add = |c| Pick(Some(two.furs.add(c, 3.0)));
    (two.paws.hands.right, two.paws.feet.right) = (Some(HandColors { fur: add(blue), ..Default::default() }), Some(FootColors { toes: add(red), ..st.paws.feet.colors() }));
    let left = st.furs.get(st.in_use().fur("hand paws")).unwrap().color;
    let other = build(&two, false, None);
    let color = |b: &Built, name: &str| b.garments.iter().find_map(|g| g.panels.iter().find(|p| p.name == name).map(|p| g.fabrics[p.fabric].color)).unwrap_or_else(|| panic!("no {name}"));
    for name in ["Paw palm", "Paw back"] {
        assert_eq!((color(&other, &format!("{name} L")), color(&other, &format!("{name} R"))), (left, blue));
        assert_eq!(color(&same, &format!("{name} R")), left);
    }
    let toes: Vec<_> = worn(&other, "Feet paws").panels.iter().filter(|p| worn(&other, "Feet paws").fabrics[p.fabric].color == red).map(|p| p.name.clone()).collect();
    assert!(!toes.is_empty() && toes.iter().all(|n| n.ends_with(" R")), "{toes:?}");
    // the rest is what it was, and only what is different is another fabric to buy
    let names = |b: &Built| b.garments.iter().flat_map(|g| g.panels.iter().map(|p| p.name.clone())).collect::<Vec<_>>();
    assert_eq!(names(&same), names(&other));
    let rolls = |b: &Built, g: &str| worn(b, g).fabrics.len();
    assert_eq!((rolls(&other, "Hand paws"), rolls(&other, "Feet paws")), (rolls(&same, "Hand paws") + 1, rolls(&same, "Feet paws") + 1));
    // the same colors twice are the same cloth
    let mut twice = st.clone();
    twice.paws.hands.right = Some(HandColors::default());
    assert_eq!(rolls(&build(&twice, false, None), "Hand paws"), rolls(&same, "Hand paws"));
}
