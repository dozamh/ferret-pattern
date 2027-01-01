//! Checks for the fur palette.

use super::*;
use crate::palette::*;
use crate::paws::{FootColors, HandColors};

/// A fursuit with a tail, paws, markings, filling: everything that is cut from a fur.
fn whole(top: &str, tail: &str, hands: &str, feet: &str) -> State {
    let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
    let mut st = State::from_args(&Args { top: some(top), tail: some(tail), hands: some(hands), feet: some(feet), pads: (top == "fursuit").then(|| "chest".into()), filling: Some("foam".into()), ..Default::default() });
    if top != "" {
        (st.suit.belly, st.suit.gloves, st.suit.socks) = (true, true, true);
    }
    st
}

/// The fabrics Ferret Pattern gets: name, color, and what stays the same about each.
fn fabrics(st: &State) -> Vec<(String, String, String)> {
    let text = sent_project(&build(st, false, None), &ExportOptions { items: vec![Item::SendGarment, Item::SendFilling], ..Default::default() }, "{}");
    let mut out: Vec<(String, String, String)> = Vec::new();
    for l in text.lines() {
        if let Some(l) = l.strip_prefix("fab ") {
            let w: Vec<&str> = l.splitn(3, ' ').collect();
            out.push((w[2].into(), w[0].into(), String::new()));
        } else if let Some(k) = l.strip_prefix("fabfit ") {
            out.last_mut().unwrap().2 = k.into();
        }
    }
    out
}

#[test]
fn ferret_pattern_gets_every_fur_once() {
    let ways = [
        ("fursuit", "raccoon", "four", "low", 6),
        ("fursuit", "fox", "four", "digitigrade,claws", 6),
        ("fursuit", "wolf", "hooves", "hooves", 6),
        ("fursuit", "husky", "five,sewn,slits", "low,foam,sewn", 6),
        ("spandex", "cat", "four", "sock", 6),
        ("", "bunny", "four,no-claws", "low", 4),
    ];
    std::thread::scope(|s| {
        for (top, tail, hands, feet, n) in ways {
            s.spawn(move || {
                let who = format!("{top} {tail} {hands} {feet}");
                let all = fabrics(&whole(top, tail, hands, feet));
                let furs: Vec<_> = all.iter().filter(|f| f.2.starts_with("fur/")).collect();
                assert_eq!(furs.len(), n, "{who}: {all:?}");
                for (k, what) in [(0, "name"), (1, "color"), (2, "number")] {
                    let of = |f: &(String, String, String)| [f.0.clone(), f.1.clone(), f.2.clone()][k].clone();
                    let once: std::collections::HashSet<String> = furs.iter().map(|f| of(f)).collect();
                    assert_eq!(once.len(), n, "{who}: a {what} twice in {furs:?}");
                }
            });
        }
    });
}

#[test]
fn a_fur_fills_all_its_parts() {
    let mut st = whole("fursuit", "fox", "four", "low");
    let before = fabrics(&st);
    // one color changed: everything that was cut from it
    st.furs.get_mut(MAIN).unwrap().color = [0.0, 0.0, 1.0];
    let after = fabrics(&st);
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(&after) {
        assert_eq!((&a.0, &a.2), (&b.0, &b.2));
        assert_eq!(a.1 != b.1, b.2 == format!("fur/{MAIN}"), "{a:?} {b:?}");
    }
    let uses = st.in_use();
    assert_eq!(uses.from(MAIN), ["body", "tail", "hand cuffs"]);
    assert_eq!(uses.from(MARKS), ["arm markings", "leg markings", "hand paws", "feet paws"]);
    // without markings the paws are as the body
    (st.suit.gloves, st.suit.socks) = (false, false);
    assert!(st.in_use().from(MARKS).is_empty() && st.in_use().from(MAIN).contains(&"hand paws") && st.in_use().from(MAIN).contains(&"feet paws"));
    // another fur for the body: its tail, and its paws, go along
    let own = st.furs.add([1.0, 1.0, 1.0], 2.0);
    st.suit.color = Pick(Some(own));
    assert!(own >= 100 && st.in_use().from(MAIN).is_empty() && st.in_use().from(own).len() == 5);
    let b = build(&st, true, None);
    let y = b.yardage.iter().find(|y| y.fur == Some(own)).unwrap();
    assert_eq!((y.name.as_str(), y.color, y.pile), ("Fur 1", [1.0, 1.0, 1.0], 2.0));
    // two that look the same are one fabric
    let f = st.furs.get_mut(own).unwrap();
    (f.color, f.pile, f.name) = ([0.9, 0.86, 0.78], 3.0, " Cream ".into());
    assert_eq!((st.furs.get(own).unwrap().label().as_str(), st.furs.first_like(own)), ("Cream", BELLY));
    assert!(fabrics(&st).iter().filter(|f| f.1 == "e6dbc7").count() == 1);
    // taken out: the usual ones are back, and its number is not used again
    st.furs.remove(own);
    st.furs.remove(MAIN);
    assert!(st.furs.get(MAIN).is_some() && st.in_use().from(MAIN).contains(&"body"));
    assert_eq!(st.furs.add([0.0; 3], 0.0), own + 1);
    assert_eq!(st.furs.get(own + 1).unwrap().label(), "Fabric 2");
}

#[test]
fn every_part_has_a_name_of_its_own() {
    for top in TopStyle::ALL {
        let mut st = suited(Measurements::sized(BodyBase::Female, 2), top);
        st.pick_tail(TailStyle::Fox);
        let f = st.paws.feet.colors();
        (st.paws.hands.right, st.paws.feet.right) = (Some(HandColors::default()), Some(FootColors { ..f }));
        let all: Vec<_> = st.parts().iter().map(|p| p.what).collect();
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), all.len());
        // all of them have their fur when it is built
        let all = st.with_furs();
        assert!(all.clone().parts().iter().all(|p| p.pick.0.is_some_and(|i| all.furs.get(i).is_some())));
    }
}

/// Projects from before the palette had a color for every part.
#[test]
fn colors_of_old_projects_become_furs() {
    let old = serde_json::json!({"format": "ferret-avatar-1", "project": {
        "top": {"style": "Fursuit"},
        "suit": {"pile": 2.5, "color": [0.2, 0.3, 0.7], "belly": true, "belly_color": [0.90, 0.86, 0.78], "gloves": true, "socks": true, "mark_color": [0.16, 0.15, 0.17], "sock_color": [0.8, 0.1, 0.1]},
        "tail": {"style": "Fox", "pile": 4.0, "color": [0.2, 0.3, 0.7], "tip": true, "tip_color": [0.90, 0.86, 0.78], "layers": 0},
        "paws": {
            "hands": {"on": true, "pile": 1.5, "cuff_pile": 3.0, "color": [0.16, 0.15, 0.17], "cuff_color": [0.2, 0.3, 0.7], "pad_color": [0.88, 0.55, 0.60], "claw_color": [0.13, 0.12, 0.13], "lining_color": [0.30, 0.31, 0.34],
                "right": {"fur": [0.1, 0.8, 0.2], "cuff": [0.2, 0.3, 0.7], "pads": [0.88, 0.55, 0.60], "claws": [0.13, 0.12, 0.13], "lining": [0.30, 0.31, 0.34]}},
            "feet": {"on": true, "style": "Low", "pile": 1.5, "color": [0.8, 0.1, 0.1], "toe_color": [0.93, 0.87, 0.77], "pad_color": [0.5, 0.5, 0.9], "sole_color": [0.1, 0.1, 0.1]}},
        "kept": {"suits": [["Spandex", {"pile": 0.0, "color": [0.9, 0.2, 0.9]}]]}}});
    let f = std::env::temp_dir().join(format!("old-colors-{}.avatar", std::process::id()));
    std::fs::write(&f, old.to_string()).unwrap();
    let Opened::Project(s, _) = State::load(&f).unwrap() else { panic!("read as a client") };
    let uses = s.in_use();
    let fur = |part: &str| s.furs.get(uses.fur(part)).unwrap();
    for (part, color, pile) in [("body", [0.2, 0.3, 0.7], 2.5), ("tail", [0.2, 0.3, 0.7], 2.5), ("hand cuffs", [0.2, 0.3, 0.7], 2.5), ("belly", [0.90, 0.86, 0.78], 2.5), ("tail tip", [0.90, 0.86, 0.78], 2.5), ("toes", [0.90, 0.86, 0.78], 2.5), ("arm markings", [0.16, 0.15, 0.17], 2.5), ("hand paws", [0.16, 0.15, 0.17], 2.5), ("leg markings", [0.8, 0.1, 0.1], 2.5), ("feet paws", [0.8, 0.1, 0.1], 2.5), ("hand pads", [0.88, 0.55, 0.60], 0.0), ("feet pads", [0.5, 0.5, 0.9], 0.0), ("right hand paw", [0.1, 0.8, 0.2], 1.5), ("right hand claws", [0.13, 0.12, 0.13], 0.0)] {
        assert_eq!((fur(part).color, fur(part).pile), (color, pile), "{part}");
    }
    // (the red of the legs, the other pads, and the right paw)
    assert_eq!(s.furs.all().iter().filter(|f| f.own()).count(), 3);
    assert!(s.suit.color == Pick(None) && s.tail.color == Pick(None) && s.paws.feet.color == Pick(None));
    let mut other = (*s).clone();
    other.pick_top(TopStyle::Spandex);
    assert_eq!(other.furs.get(other.in_use().fur("body")).unwrap().color, [0.9, 0.2, 0.9]);
    // saved and opened again it is the same
    std::fs::write(&f, s.to_text(&Setup::default())).unwrap();
    assert!(matches!(State::load(&f), Ok(Opened::Project(t, _)) if *t == *s));
    std::fs::remove_file(&f).unwrap();
}

#[test]
fn window_has_a_fur_palette() {
    let mut h = Hand::new([1500.0, 940.0], Args { top: Some("fursuit".into()), tail: Some("fox".into()), ..Default::default() });
    h.settle();
    h.click_at(main_tab(&h, "Colors"));
    h.frames(4);
    for t in ["Fur palette", "Main fur", "Belly fur", "+ Add a fur"] {
        h.find(t);
    }
    assert!(h.texts().iter().any(|t| t.0.starts_with("Body, tail: ") && t.0.ends_with(" m")), "{:?}", h.texts().iter().map(|t| &t.0).collect::<Vec<_>>());
    // a name of its own, and back to the usual one
    h.click("Main fur");
    h.frame(vec![egui::Event::Text("Fox".into())]);
    h.frames(2);
    assert_eq!(h.app.st.furs.get(MAIN).unwrap().label(), "Fox");
    (0..3).for_each(|_| h.key(egui::Key::Backspace, Default::default()));
    h.key(egui::Key::Escape, Default::default());
    assert!(h.app.st.furs.get(MAIN).unwrap().name.is_empty());
    h.find("Main fur");
    h.settle();
    let was = h.app.st.clone();
    h.click("+ Add a fur");
    let own = h.app.st.in_use().shown.last().copied().unwrap();
    assert!(own >= 100);
    h.find("Not used yet");
    // pick it for the belly
    let belly = h.find("Belly panel");
    let button = h.texts().iter().filter(|t| t.0 == "Belly fur ▾" && (t.1.center().y - belly.y).abs() < 6.0).map(|t| t.1.center()).next().unwrap();
    h.click_at(button);
    h.find("+ New fur…");
    h.find("Belly fur  (usual)");
    let line = h.texts().iter().filter(|t| t.0 == "Fur 1").map(|t| t.1.center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    h.click_at(line);
    assert_eq!(h.app.st.suit.belly_color, Pick(Some(own)));
    h.settle();
    assert!(h.app.built.yardage.iter().any(|y| y.fur == Some(own)));
    // one made on the spot
    let tail = h.texts().iter().filter(|t| t.0 == "Fur 1 ▾").map(|t| t.1.center()).next().unwrap();
    h.click_at(tail);
    h.click("+ New fur…");
    h.click("Add and use it");
    assert_eq!(h.app.st.suit.belly_color, Pick(Some(own + 1)));
    assert_eq!(h.app.st.furs.first_like(own + 1), own);
    // (the same color twice is one fabric, and it says so)
    assert!(h.texts().iter().any(|t| t.0.contains("so it is the same fabric")));
    // both out again
    for _ in 0..2 {
        h.click("×");
    }
    assert_eq!((h.app.st.in_use().fur("belly"), h.app.st.in_use().shown.iter().any(|i| *i >= 100)), (BELLY, false));
    // everything back, step by step
    for _ in 0..5 {
        h.key(egui::Key::Z, CTRL);
    }
    assert!(h.app.st == was);
}
