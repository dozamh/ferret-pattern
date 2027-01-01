//! A garment from Ferret Fit comes in, is worked on, and comes again.

use super::*;
use crate::drawn::{Curve, CurveRole, Tag};

fn app() -> App {
    App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()), None)
}

/// Files that Ferret Fit's own tests write with FIT_SENDS=folder. None: not asked for.
fn real(name: &str) -> Option<String> {
    let d = std::env::var_os("FIT_SENDS")?;
    Some(std::fs::read_to_string(std::path::Path::new(&d).join(format!("{name}.fpat"))).unwrap())
}

fn state(a: &App, t: &str) {
    for &i in &a.outside {
        let (isl, c) = (&a.islands[i], a.canvases[a.islands[i].fabric].bounds());
        let (lo, hi) = pattern::cut_bbox(isl, &a.fabric);
        eprintln!("    out: {} on {}: left {:.4} right {:.4} top {:?} bottom {:?}", isl.name, a.fabrics[isl.fabric].name, lo[0] - c.0, c.1 - hi[0], c.3.map(|y| y - hi[1]), c.2.map(|y| lo[1] - y));
    }
    for (i, j) in &a.overlaps {
        eprintln!("    over: {} {} on {}", a.islands[*i].name, a.islands[*j].name, a.fabrics[a.islands[*i].fabric].name);
    }
    eprintln!(
        "{t}: {} | pieces {} · curves {} · faces {} · overlaps {} · outside {} · fabrics {:?}",
        a.message,
        a.islands.len(),
        a.cs.curves.len(),
        a.mesh.polys.len(),
        a.overlaps.len(),
        a.outside.len(),
        a.fabrics.iter().map(|f| format!("{} {:?} {}", f.name, f.color, f.length)).collect::<Vec<_>>()
    );
}

/// Where every piece lies, by name.
fn layout(a: &App) -> Vec<(String, V2)> {
    let mut l: Vec<_> = a.islands.iter().map(|i| (i.name.clone(), middle(i))).collect();
    l.sort_by(|a, b| a.0.cmp(&b.0).then(a.1[0].total_cmp(&b.1[0])));
    l
}
fn same_layout(a: &[(String, V2)], b: &[(String, V2)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && near(a.1, b.1, 0.01))
}

/// A closed line around the middle of a piece, drawn by the person.
fn draw_on(a: &mut App, name: &str, r: f64) {
    let i = a.islands.iter().position(|i| i.name == name).unwrap();
    let isl = &a.islands[i];
    let (lt, w) = isl.spot(&a.mesh, None).unwrap();
    let c = isl.on_model(&a.mesh, lt, w);
    let up = isl.up_on(&a.mesh, lt).unwrap();
    let nrm = a.mesh.poly_normal(a.mesh.tri_poly[isl.tris[lt]]);
    let side = mesh::norm(mesh::cross(up, nrm));
    a.push_undo();
    let mut l = Curve::new(CurveRole::Seam, a.cs.next_group);
    a.cs.next_group += 1;
    l.closed = true;
    for k in 0..6 {
        let t = k as f64 / 6.0 * std::f64::consts::TAU;
        let q = mesh::add(c, mesh::add(mesh::scale(side, r * t.cos()), mesh::scale(up, r * t.sin())));
        l.pts.push(a.surf.closest(q));
    }
    l.fit_handles();
    a.cs.curves.push(l);
    a.recut(None);
}

#[test]
fn real_suits_come_in_and_are_updated() {
    let Some(suit) = real("suit") else { return };
    let read = |n: &str| Arrived::read(&real(n).unwrap()).unwrap();
    let mut a = app();
    let t = std::time::Instant::now();
    a.receive(Arrived::read(&suit).unwrap());
    eprintln!("opened in {:?}", t.elapsed());
    state(&a, "suit");
    assert!(a.fit.is_some() && a.unsaved() && a.project_path.is_none());
    let first = layout(&a);
    let n = a.islands.len();

    // the same again changes nothing
    let t = std::time::Instant::now();
    a.receive(read("suit"));
    eprintln!("updated in {:?}", t.elapsed());
    state(&a, "again");
    assert!(same_layout(&first, &layout(&a)), "{:?}\n{:?}", first, layout(&a));
    assert!(a.arrived.is_none());

    // untouched, it is as if the new one was opened
    a.receive(read("bigger"));
    state(&a, "bigger");
    let mut b = app();
    b.receive(read("bigger"));
    assert!(same_layout(&layout(&b), &layout(&a)), "{:?}\n{:?}", layout(&b), layout(&a));
    assert_eq!(a.fabrics, b.fabrics);
    a.do_undo();
    assert!(same_layout(&first, &layout(&a)));

    // work on it
    let k = a.islands.iter().position(|i| i.name == "Back L").unwrap();
    draw_on(&mut a, "Front L", 6.0);
    state(&a, "drawn");
    assert_eq!(a.islands.len(), n + 1);
    a.fabrics[0].name = "Teal fox fur".into();
    a.fabrics[0].allowance = 2.5;
    let _ = k;
    let k = a.islands.iter().position(|i| i.name == "Back L").unwrap();
    a.fabrics.push(Fabric::new("Gold", [200, 170, 40], 1.0));
    let gold = a.fabrics.len() - 1;
    a.set_pieces_fabric(&[k], gold);
    let k = a.islands.iter().position(|i| i.name == "Sleeve L").unwrap();
    a.islands[k].name = "Arm".into();
    a.islands[k].pin = true;
    let pinned = middle(&a.islands[k]);
    let s = a.islands.iter().position(|i| i.name == "Sleeve R").unwrap();
    a.set_piece_dir(s, Some(30.0));
    state(&a, "worked");
    let saved = a.project_text();
    // (to look at it in the window)
    std::fs::write(std::path::Path::new(&std::env::var_os("FIT_SENDS").unwrap()).join("worked.fpat"), &saved).unwrap();
    for v in ["bigger", "plain", "garment", "filling", "print"] {
        let t = std::time::Instant::now();
        a.receive(read(v));
        eprintln!("{v} in {:?}", t.elapsed());
        state(&a, v);
        let by = |n: &str| a.islands.iter().find(|i| i.name == n).unwrap_or_else(|| panic!("{v}: no {n}"));
        assert!(near(middle(by("Arm")), pinned, 0.01) && by("Arm").pin, "{v}: {:?} {pinned:?}", middle(by("Arm")));
        assert_eq!(a.fabrics[by("Back L").fabric].name, "Gold");
        assert_eq!((a.fabrics[0].name.as_str(), a.fabrics[0].allowance), ("Teal fox fur", 2.5));
        assert!(same_dir(by("Sleeve R").dir.map(|d| (d * 10.0).round() / 10.0), Some(30.0)) || v != "garment", "{v}: {:?}", by("Sleeve R").dir);
        eprintln!("  sleeve {:?} · overlaps {:?}", by("Sleeve R").dir, a.overlaps.iter().map(|o| (&a.islands[o.0].name, &a.islands[o.1].name)).collect::<Vec<_>>());
        let text = a.project_text();
        // a saved project goes on where it was
        let mut c = app();
        let f = std::env::temp_dir().join(format!("fit-{v}-{}.fpat", std::process::id()));
        std::fs::write(&f, &text).unwrap();
        c.open_now(&f);
        std::fs::remove_file(&f).unwrap();
        assert!(c.fit.is_some() && c.project_text() == text, "{v}");
        eprintln!("  file {} KB", text.len() / 1024);
        a.do_undo();
        assert_eq!(a.project_text(), saved, "{v}: undo");
    }
}

#[test]
fn real_clothes_with_another_net() {
    if real("shirt").is_none() {
        return;
    }
    let read = |n: &str| Arrived::read(&real(n).unwrap()).unwrap();
    let mut a = app();
    a.receive(read("shirt"));
    state(&a, "shirt");
    let name = a.islands[0].name.clone();
    draw_on(&mut a, &name, 5.0);
    let n = a.islands.len();
    a.cs.curves[0].set_tag(Tag::Marking);
    a.recut(None);
    a.receive(read("shirt_m"));
    state(&a, "shirt_m");
    assert!(a.arrived.is_none() && a.islands.len() == n && a.cs.curves[0].tag == Tag::Marking);
    // behind another model
    let mut b = app();
    let (m, seams) = mesh::sample(Sample::Beanie);
    b.set_mesh(Arc::new(m), seams);
    let before = (b.islands.len(), b.mesh.polys.len(), layout(&b));
    b.receive(read("shirt"));
    assert!(b.arrived.is_some());
    let w = b.arrived.take().unwrap();
    b.take_in(*w);
    state(&b, "behind");
    assert_eq!(b.islands.len(), before.0 + n - 1);
    assert!(before.2.iter().all(|p| layout(&b).iter().any(|q| q.0 == p.0 && near(p.1, q.1, 0.01))));
    b.receive(read("shirt_m"));
    state(&b, "behind, updated");
    assert_eq!(b.islands.len(), before.0 + n - 1);
}

/// A sleeveless shirt as Ferret Fit would send it: a front and a back around a body, a seam on
/// each side, and maybe a tail and a pad. `n`: how fine its net is.
struct Shirt {
    who: &'static str,
    n: usize,
    r: f64,
    color: [u8; 3],
    tail: bool,
    parts: [bool; 2],
    /// a line around the place of a badge on the front, that cuts nothing
    badge: bool,
    furs: Furs,
}
/// What the shirt is cut from: one cloth, or a fur as it was sent before there was a palette (the
/// tail came with a fabric of its own) and as it is sent now.
#[derive(Clone, Copy, PartialEq)]
enum Furs {
    No,
    Parts,
    Palette,
}
const SHIRT: Shirt = Shirt { who: "Kit", n: 12, r: 20.0, color: [200, 60, 40], tail: true, parts: [true, true], badge: false, furs: Furs::No };

fn shirt(s: &Shirt) -> String {
    let (n, m) = (s.n, s.n + 3);
    let (mut pos, mut polys, mut keys, mut lines): (Vec<V3>, Vec<Vec<usize>>, Vec<(String, usize)>, Vec<(&str, Vec<usize>)>) = Default::default();
    let mut patch = |key: &str, f: &dyn Fn(f64, f64) -> V3, sides: bool| {
        let first = polys.len();
        let mut at = HashMap::new();
        for i in 0..=n {
            for j in 0..=m {
                let p = f(i as f64 / n as f64, j as f64 / m as f64);
                // the sides of front and back are the same points
                let k = pos.iter().position(|&q| sides && mesh::len(mesh::sub(p, q)) < 1e-6).unwrap_or_else(|| {
                    pos.push(p);
                    pos.len() - 1
                });
                at.insert((i, j), k);
            }
        }
        for i in 0..n {
            for j in 0..m {
                polys.push(vec![at[&(i, j)], at[&(i + 1, j)], at[&(i + 1, j + 1)], at[&(i, j + 1)]]);
            }
        }
        keys.push((key.into(), polys.len() - first));
        if key == "top/Front" {
            lines.push(("top/Side R", (0..=m).map(|j| at[&(0, j)]).collect()));
            lines.push(("top/Side L", (0..=m).map(|j| at[&(n, j)]).collect()));
            if s.badge {
                let ring = (4..8).map(|i| (i, 4)).chain((4..8).map(|j| (8, j))).chain((5..9).rev().map(|i| (i, 8))).chain((5..9).rev().map(|j| (4, j)));
                lines.push(("top/Badge goes here", ring.map(|k| at[&k]).collect()));
            }
        }
    };
    let (r, h) = (s.r, s.r * 3.0);
    let turn = std::f64::consts::PI;
    if s.parts[0] {
        patch("top/Front", &|u, v| [-r * (u * turn).cos(), -r * (u * turn).sin(), v * h], true);
        patch("top/Back", &|u, v| [r * (u * turn).cos(), r * (u * turn).sin(), v * h], true);
        if s.tail {
            patch("tail/Tail", &|u, v| [u * 20.0 - 10.0, r + 10.0, v * h * 0.8], false);
        }
    }
    if s.parts[1] {
        patch("filling/Pad", &|u, v| [u * r - r * 0.5, r + 30.0, v * r], false);
    }
    let mut a = app();
    a.reset_model(Arc::new(Mesh::build(s.who, pos, polys)));
    let surf = a.surf.clone();
    let tri_of = |v: usize| surf.mesh.tris.iter().position(|t| t.contains(&v)).unwrap();
    for (key, l) in &lines {
        let mark = key.ends_with("here");
        let mut c = Curve::new(if mark { CurveRole::Marking } else { CurveRole::Seam }, 0);
        c.closed = mark;
        for &v in l {
            let t = tri_of(v);
            c.pts.push(SurfPt { tri: t, bary: surf.mesh.tris[t].map(|w| (w == v) as u8 as f64) });
            c.handles.push(drawn::CORNER);
        }
        a.cs.curves.push(c);
    }
    a.fabrics = vec![Fabric::new("Jersey", s.color, 1.0), Fabric::new("Foam", [230, 200, 130], 0.0)];
    (a.fabrics[0].fit, a.fabrics[1].fit) = ("top/Jersey".into(), "filling/Foam".into());
    if s.furs != Furs::No {
        (a.fabrics[0].name, a.fabrics[0].fit) = ("Main fur".into(), if s.furs == Furs::Parts { "top/Main fur" } else { "fur/1" }.into());
        a.fabrics[0].pile.length = 3.0;
        if s.furs == Furs::Parts {
            let mut f = Fabric::new("Tail", s.color, 1.0);
            (f.fit, f.pile.length) = ("top/Tail".into(), 4.0);
            a.fabrics.push(f);
        }
    }
    a.unfolded = true;
    a.recut(None);
    let mut text = String::new();
    let mut first = 0;
    for (key, k) in &keys {
        text += &format!("sentpiece {first} {k} {key}\n");
        let i = a.islands.iter().position(|i| a.mesh.tri_poly[i.tris[0]] >= first && a.mesh.tri_poly[i.tris[0]] < first + k).unwrap();
        a.islands[i].name = key.split_once('/').unwrap().1.into();
        a.islands[i].fabric = if key.starts_with("tail") && s.furs == Furs::Parts { 2 } else { key.starts_with("filling") as usize };
        first += k;
    }
    assert_eq!(a.mesh.polys.len(), first);
    // only the fabrics that are needed
    if !s.parts[0] {
        a.fabrics.remove(0);
        a.islands.iter_mut().for_each(|i| i.fabric = 0);
    } else if !s.parts[1] {
        a.fabrics.truncate(1);
    }
    a.repack_all();
    for (i, (key, _)) in lines.iter().enumerate() {
        text += &format!("sentseam {i} {key}\n");
    }
    format!("{}sent {}\nsentparts {} {}\nsentdoc {{\"r\":{r}}}\n{text}", a.project_text(), s.who, s.parts[0] as u8, s.parts[1] as u8)
}

fn come(a: &mut App, s: &Shirt) {
    a.receive(Arrived::read(&shirt(s)).unwrap());
}
fn by<'a>(a: &'a App, n: &str) -> &'a Island {
    a.islands.iter().find(|i| i.name == n).unwrap_or_else(|| panic!("no {n} in {:?}", a.islands.iter().map(|i| &i.name).collect::<Vec<_>>()))
}
fn index(a: &App, n: &str) -> usize {
    a.islands.iter().position(|i| i.name == n).unwrap()
}

#[test]
fn a_garment_opens_with_its_own_fabrics() {
    let mut a = app();
    come(&mut a, &SHIRT);
    assert_eq!(a.fabrics.iter().map(|f| (f.name.as_str(), f.color)).collect::<Vec<_>>(), [("Jersey", [200, 60, 40]), ("Foam", [230, 200, 130])]);
    assert_eq!((a.islands.len(), a.cs.curves.len()), (4, 2));
    assert!(a.unsaved() && a.fit.as_ref().is_some_and(|f| f.who == "Kit" && f.pieces.iter().all(|p| p.lies.is_some())));
    assert_eq!(a.title(), "Kit");
    // with photo pieces or fabrics of one's own it joins them, and nothing is lost
    let mut b = app();
    b.fabrics.push(Fabric::new("Linen", [250, 240, 220], 1.5));
    come(&mut b, &SHIRT);
    assert_eq!(b.fabrics.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Linen", "Jersey", "Foam"]);
    assert!(b.islands.len() == 4 && by(&b, "Pad").fabric == 2 && b.overlaps.is_empty() && b.outside.is_empty());
    b.do_undo();
    assert!(b.islands.is_empty() && b.fabrics.len() == 2 && b.fit.is_none());
}

/// Ferret Fit once sent a fabric for every part, now one for every fur.
#[test]
fn fabrics_of_old_outfits_become_one_fur() {
    let (old, new) = (Shirt { furs: Furs::Parts, ..SHIRT }, Shirt { furs: Furs::Palette, ..SHIRT });
    let names = |a: &App| a.fabrics.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    // nothing changed here: it is as if it was opened
    let mut a = app();
    come(&mut a, &old);
    assert_eq!(names(&a), ["Main fur", "Foam", "Tail"]);
    come(&mut a, &new);
    assert_eq!(names(&a), ["Main fur", "Foam"]);
    assert_eq!((a.fabrics[0].fit.as_str(), by(&a, "Tail").fabric, by(&a, "Front").fabric), ("fur/1", 0, 0));
    assert!(a.overlaps.is_empty() && a.outside.is_empty(), "{}", a.message);
    // another color in the same go, and a name, an allowance, and a place from here
    let mut b = app();
    come(&mut b, &old);
    (b.fabrics[0].name, b.fabrics[0].allowance) = ("Teal fox fur".into(), 2.0);
    b.repack_all();
    let f = index(&b, "Front");
    b.islands[f].pin = true;
    b.after_islands_changed();
    let pinned = middle(by(&b, "Front"));
    for color in [[10, 90, 200], [20, 80, 100]] {
        come(&mut b, &Shirt { color, ..new });
        assert_eq!(names(&b), ["Teal fox fur", "Foam"]);
        assert_eq!((b.fabrics[0].color, b.fabrics[0].allowance, b.fabrics[0].pile.length), (color, 2.0, 3.0));
        assert!(near(middle(by(&b, "Front")), pinned, 0.01) && by(&b, "Front").pin && by(&b, "Tail").fabric == 0);
        assert!(b.overlaps.is_empty() && b.outside.is_empty(), "{}", b.message);
    }
    // a tail that was given another color here keeps its fabric
    let mut c = app();
    come(&mut c, &old);
    (c.fabrics[2].name, c.fabrics[2].color) = ("White".into(), [250, 250, 250]);
    for color in [new.color, [10, 90, 200]] {
        come(&mut c, &Shirt { color, ..new });
        assert_eq!((names(&c), by(&c, "Tail").fabric), (vec!["Main fur".into(), "Foam".into(), "White".into()], 2));
        assert_eq!((c.fabrics[0].color, c.fabrics[2].color), (color, [250, 250, 250]));
    }
}

/// A color that is in the project already does not come a second time.
#[test]
fn an_outfit_is_cut_from_the_fabric_of_its_color() {
    let new = Shirt { furs: Furs::Palette, ..SHIRT };
    let mut a = app();
    let (m, seams) = mesh::sample(Sample::Beanie);
    a.set_mesh(Arc::new(m), seams);
    a.fabrics[0] = Fabric::new("Red fur from the shop", SHIRT.color, 1.5);
    (a.fabrics[0].roll_width, a.fabrics[0].length) = (160.0, 400.0);
    a.repack_all();
    let before = layout(&a);
    a.receive(Arrived::read(&shirt(&new)).unwrap());
    let w = a.arrived.take().unwrap();
    a.take_in(*w);
    let names = |a: &App| a.fabrics.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&a), ["Red fur from the shop", "Foam"]);
    let f = &a.fabrics[0];
    assert_eq!((f.allowance, f.roll_width, f.pile.length, by(&a, "Front").fabric, by(&a, "Tail").fabric), (1.5, 160.0, 3.0, 0, 0));
    // around what was there
    assert!(a.overlaps.is_empty() && a.outside.is_empty(), "{}", a.message);
    assert!(before.iter().all(|p| layout(&a).iter().any(|q| q.0 == p.0 && near(p.1, q.1, 0.01))));
    // the next version goes on there
    come(&mut a, &Shirt { r: 21.0, ..new });
    assert!(names(&a) == ["Red fur from the shop", "Foam"] && by(&a, "Front").fabric == 0);
    assert!(a.overlaps.is_empty() && a.outside.is_empty(), "{}", a.message);
    // foam is not cloth, and a fur is not a smooth fabric
    let (mut own, mut came) = (Fabric::new("Own", [1, 2, 3], 1.0), Fabric::new("Came", [1, 2, 3], 1.0));
    came.fit = "fur/3".into();
    assert!(own.is_same_cloth(&came));
    own.pile.length = 2.0;
    assert!(!own.is_same_cloth(&came));
    came.pile.length = 3.0;
    assert!(own.is_same_cloth(&came));
    came.allowance = 0.0;
    assert!(!own.is_same_cloth(&came));
}

#[test]
fn an_update_keeps_the_work() {
    for (n, fine) in [(12, 0), (17, 0), (12, 1)] {
        let mut a = app();
        come(&mut a, &SHIRT);
        for _ in 0..fine {
            let (m, _) = a.surf.mesh.subdivide(true);
            a.apply_subdivision(m, true, true);
        }
        // a line, a marked seam, a fabric of one's own, a name, a direction, a place
        draw_on(&mut a, "Front", 5.0);
        a.cs.curves[0].set_tag(Tag::Relief);
        a.recut(None);
        let circle = a.islands.iter().position(|i| i.name.is_empty()).unwrap();
        a.islands[circle].name = "Pocket".into();
        a.fabrics.push(Fabric::new("Gold", [220, 180, 40], 0.5));
        a.sym_on = false;
        a.set_pieces_fabric(&[circle], 2);
        let t = index(&a, "Tail");
        a.islands[t].name = "Fluffy tail".into();
        a.set_piece_dir(t, Some(45.0));
        let k = index(&a, "Back");
        a.islands[k].offset[1] -= 7.0;
        a.islands[k].pin = true;
        a.after_islands_changed();
        let (back, size) = (middle(by(&a, "Back")), by(&a, "Pocket").area3d);
        a.fabrics[0].name = "Red jersey".into();
        let before = a.project_text();

        come(&mut a, &Shirt { n, r: 22.0, color: [40, 60, 200], ..SHIRT });
        let what = format!("net {n}, refined {fine}: {}", a.message);
        assert!(a.arrived.is_none(), "{what}");
        assert_eq!((a.islands.len(), a.cs.curves.len()), (5, 3), "{what}");
        assert_eq!((a.fabrics[0].name.as_str(), a.fabrics[0].color), ("Red jersey", [40, 60, 200]), "{what}");
        assert_eq!(a.fabrics[by(&a, "Pocket").fabric].name, "Gold", "{what}");
        assert!((by(&a, "Pocket").area3d / size - 1.0).abs() < 0.35, "{what}: {} was {size}", by(&a, "Pocket").area3d);
        assert!(a.cs.curves[0].tag == Tag::Relief && a.cs.curves[1].tag == Tag::Plain, "{what}");
        assert!(by(&a, "Fluffy tail").dir.is_some_and(|d| (d - 45.0).abs() < 1e-9), "{what}: {:?}", by(&a, "Fluffy tail").dir);
        assert!(near(middle(by(&a, "Back")), back, 0.01) && by(&a, "Back").pin, "{what}");
        assert!(a.loose.is_empty() && a.overlaps.is_empty() && a.outside.is_empty(), "{what}: {:?} {:?}", a.overlaps, a.outside);
        // the new body, not the old one
        let (lo, hi) = a.mesh.bounds();
        assert!((hi[0] - lo[0] - 44.0).abs() < 0.5, "{what}: {lo:?} {hi:?}");
        // saved and opened again, a third version still finds its way
        let f = std::env::temp_dir().join(format!("fit-up-{n}-{fine}-{}.fpat", std::process::id()));
        std::fs::write(&f, a.project_text()).unwrap();
        let mut b = app();
        b.open_now(&f);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(b.project_text(), a.project_text(), "{what}");
        come(&mut b, &SHIRT);
        assert!(b.islands.len() == 5 && b.fabrics[by(&b, "Pocket").fabric].name == "Gold" && b.fabrics[0].color == SHIRT.color, "{what}: {}", b.message);
        a.do_undo();
        assert_eq!(a.project_text(), before, "{what}");
    }
}

/// Where a pad goes is a line on the piece that cuts nothing. It moves along, unless it was
/// changed or taken out here.
#[test]
fn a_place_for_a_pad_comes_along() {
    let badge = Shirt { badge: true, ..SHIRT };
    let bigger = Shirt { r: 22.0, n: 17, ..badge };
    let marks = |a: &App| a.cs.curves.iter().filter(|c| c.role == CurveRole::Marking).cloned().collect::<Vec<_>>();
    let mut a = app();
    come(&mut a, &badge);
    assert_eq!((a.islands.len(), a.cs.curves.len(), marks(&a).len()), (4, 3, 1), "{}", a.message);
    assert!(marks(&a)[0].closed && a.cs.mark.iter().filter(|m| **m).count() >= 16);
    let f = std::env::temp_dir().join(format!("fit-badge-{}.fpat", std::process::id()));
    std::fs::write(&f, a.project_text()).unwrap();
    let mut b = app();
    b.open_now(&f);
    std::fs::remove_file(&f).unwrap();
    assert_eq!(b.project_text(), a.project_text());
    // as it came, the new one takes its place
    for a in [&mut a, &mut b] {
        come(a, &bigger);
        let mut fresh = app();
        come(&mut fresh, &bigger);
        assert_eq!((a.islands.len(), a.cs.curves.len()), (4, 3), "{}", a.message);
        assert_eq!(marks(a)[0].pts, marks(&fresh)[0].pts, "{}", a.message);
        a.do_undo();
    }
    // with a color of one's own it is kept, and does not come twice
    let k = a.cs.curves.iter().position(|c| c.role == CurveRole::Marking).unwrap();
    a.cs.curves[k].color = Some([10, 200, 90]);
    a.recut(None);
    come(&mut a, &bigger);
    assert!(marks(&a).len() == 1 && marks(&a)[0].color == Some([10, 200, 90]) && a.islands.len() == 4, "{}", a.message);
    // taken out here, it stays away
    let k = b.cs.curves.iter().position(|c| c.role == CurveRole::Marking).unwrap();
    b.cs.curves.remove(k);
    b.recut(None);
    come(&mut b, &bigger);
    assert!(marks(&b).is_empty() && b.islands.len() == 4, "{}", b.message);
    // and one that is new in Ferret Fit comes in
    let mut c = app();
    come(&mut c, &SHIRT);
    come(&mut c, &badge);
    assert_eq!((c.islands.len(), marks(&c).len()), (4, 1), "{}", c.message);
}

/// A project that Ferret Fit saved as a file opens with its pieces inside the fabric, although
/// the corners of the cut lines are a bit longer here.
#[test]
fn an_exported_project_lies_on_its_fabric() {
    let sent = shirt(&SHIRT);
    let mut text = String::new();
    for l in sent.lines().filter(|l| !l.starts_with("sent")) {
        let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
        if w[0] == "piece" {
            w[3] = format!("{:.4}", w[3].parse::<f64>().unwrap() - 0.2);
        }
        text += &(w.join(" ") + "\n");
    }
    for (mark, out) in [("", true), ("fromfit\n", false)] {
        let f = std::env::temp_dir().join(format!("fit-exported-{}-{}.fpat", out, std::process::id()));
        std::fs::write(&f, text.clone() + mark).unwrap();
        let mut a = app();
        a.open_now(&f);
        std::fs::remove_file(&f).unwrap();
        assert_eq!((a.islands.len(), a.overlaps.len()), (4, 0), "{}", a.message);
        assert_eq!(a.outside.is_empty(), !out, "{:?}", a.layout_warning());
        assert!(!a.project_text().contains("fromfit"));
    }
}

#[test]
fn real_paws_come_in_and_are_updated() {
    if real("paws").is_none() {
        return;
    }
    let read = |n: &str| Arrived::read(&real(n).unwrap()).unwrap();
    for n in ["paws", "paws_sewn", "paws_hooves", "paws_five", "paws_calf"] {
        let mut a = app();
        let t = std::time::Instant::now();
        a.receive(read(n));
        eprintln!("{n} in {:?}", t.elapsed());
        state(&a, n);
        let marks = a.cs.curves.iter().filter(|c| c.role == CurveRole::Marking).count();
        eprintln!("  {marks} marked lines");
        // only the seam of a claw and a dart end in the middle of their piece
        for l in &a.loose {
            let first = a.surf.pt(&a.cs.curves[l.0].pts[0]);
            let name = a.fit.as_ref().unwrap().seams.iter().find(|s| s.1.pts.first().is_some_and(|p| a.surf.pt(p) == first)).map(|s| s.0.as_str()).unwrap_or("");
            assert!(name.contains(" claw seam") || name.contains("Dart"), "{n}: {name}");
        }
        assert!(a.overlaps.is_empty() && a.outside.is_empty() && a.crossed_pieces().is_empty(), "{n}: {:?} {:?}", a.layout_warning(), a.cross_warning());
        assert!(a.fit.as_ref().unwrap().pieces.iter().filter(|p| !p.key.starts_with("filling/")).all(|p| p.lies.is_some()), "{n}");
        let lie = layout(&a);
        a.receive(read(n));
        assert!(same_layout(&lie, &layout(&a)), "{n}");
        let text = a.project_text();
        let f = std::env::temp_dir().join(format!("fit-{n}-{}.fpat", std::process::id()));
        std::fs::write(&f, &text).unwrap();
        let mut b = app();
        b.open_now(&f);
        std::fs::remove_file(&f).unwrap();
        assert!(b.project_text() == text, "{n}");
    }
    // paws that become part of the suit keep what was done to them here
    let mut a = app();
    a.receive(read("paws"));
    let k = index(&a, "Palm pad L");
    a.fabrics.push(Fabric::new("Gold", [200, 170, 40], 1.0));
    let gold = a.fabrics.len() - 1;
    a.sym_on = false;
    a.set_pieces_fabric(&[k], gold);
    draw_on(&mut a, "Paw back L", 2.0);
    let n = a.cs.curves.iter().filter(|c| c.role == CurveRole::Marking).count();
    a.receive(read("paws_sewn"));
    state(&a, "paws, then sewn in");
    assert_eq!(a.fabrics[by(&a, "Palm pad L").fabric].name, "Gold");
    assert_eq!(a.cs.curves.iter().filter(|c| c.role == CurveRole::Marking).count(), n);
    // so does a boot that gets the filling of the calf
    let mut c = app();
    c.receive(read("paws"));
    let k = index(&c, "Boot outer L");
    c.fabrics.push(Fabric::new("Gold", [200, 170, 40], 1.0));
    let gold = c.fabrics.len() - 1;
    c.sym_on = false;
    c.set_pieces_fabric(&[k], gold);
    c.receive(read("paws_calf"));
    state(&c, "paws, then with calves");
    assert_eq!(c.fabrics[by(&c, "Boot outer L").fabric].name, "Gold");
    let mut fresh = app();
    fresh.receive(read("paws_calf"));
    assert_eq!(c.islands.len(), fresh.islands.len(), "{}", c.message);
    let mut fresh = app();
    fresh.receive(read("paws_sewn"));
    assert_eq!(a.islands.len(), fresh.islands.len() + 1, "{}", a.message);
}

#[test]
fn cloth_under_other_cloth_is_known() {
    // three sheets, 2 mm apart, and one that looks the other way
    let mut pos = Vec::new();
    let mut polys = Vec::new();
    for (z, up) in [(0.0, true), (0.2, true), (0.4, true), (0.9, false), (1.2, true)] {
        let n = pos.len();
        pos.extend([[0.0, 0.0, z], [10.0, 0.0, z], [10.0, 10.0, z], [0.0, 10.0, z]]);
        polys.push(if up { vec![n, n + 1, n + 2, n + 3] } else { vec![n + 3, n + 2, n + 1, n] });
    }
    let s = crate::surface::Surf::new(Arc::new(Mesh::build("sheets", pos, polys)));
    assert_eq!(super::editors::layers_over(&s), [2, 1, 0, 0, 0]);
}

#[test]
fn an_update_respects_what_was_taken_out() {
    let mut a = app();
    come(&mut a, &SHIRT);
    // without the seam on one side, front and back are one piece
    a.cs.curves.remove(0);
    a.recut(None);
    assert_eq!(a.islands.len(), 3);
    // a line on the tail, which then goes
    draw_on(&mut a, "Tail", 4.0);
    come(&mut a, &Shirt { tail: false, r: 21.0, ..SHIRT });
    assert_eq!((a.islands.len(), a.cs.curves.len()), (2, 1), "{}", a.message);
    assert!(a.message.contains("1 line left out"), "{}", a.message);
    // and a new part comes in, laid out clear of the rest
    let n = a.islands.len();
    come(&mut a, &SHIRT);
    assert!(a.islands.len() == n + 1 && a.overlaps.is_empty() && a.outside.is_empty(), "{}", a.message);
}

#[test]
fn garment_and_filling_are_updated_apart() {
    let mut a = app();
    come(&mut a, &SHIRT);
    draw_on(&mut a, "Pad", 3.0);
    draw_on(&mut a, "Front", 5.0);
    let lie = layout(&a);
    come(&mut a, &Shirt { parts: [true, false], color: [1, 2, 3], ..SHIRT });
    assert_eq!((a.islands.len(), a.cs.curves.len(), a.fabrics[0].color), (6, 4, [1, 2, 3]), "{}", a.message);
    assert!(same_layout(&lie, &layout(&a)), "{lie:?}\n{:?}", layout(&a));
    let (lo, hi) = a.surf.mesh.bounds();
    come(&mut a, &Shirt { parts: [false, true], ..SHIRT });
    assert_eq!((a.islands.len(), a.cs.curves.len(), a.fabrics[0].color), (6, 4, [1, 2, 3]), "{}", a.message);
    assert_eq!((lo, hi), a.surf.mesh.bounds());
    // both again: every piece is still known
    come(&mut a, &Shirt { r: 21.0, ..SHIRT });
    assert_eq!((a.islands.len(), a.cs.curves.len(), a.fabrics.len()), (6, 4, 2), "{}", a.message);
}

#[test]
fn next_to_another_model_it_asks_and_stands_behind() {
    let mut a = app();
    let (m, seams) = mesh::sample(Sample::Beanie);
    a.set_mesh(Arc::new(m), seams);
    let (n, own, top) = (a.islands.len(), layout(&a), a.mesh.bounds().1[1]);
    come(&mut a, &SHIRT);
    assert!(a.arrived.is_some() && a.islands.len() == n);
    let w = a.arrived.take().unwrap();
    a.take_in(*w);
    assert_eq!(a.islands.len(), n + 4, "{}", a.message);
    assert!(own.iter().all(|p| layout(&a).iter().any(|q| q.0 == p.0 && near(p.1, q.1, 0.01))));
    assert!((a.fit.as_ref().unwrap().mesh.bounds().0[1] - top - BEHIND).abs() < 1e-6);
    // the other model refined or not, an update goes to the same place
    let (m, _) = a.surf.mesh.subdivide(false);
    a.apply_subdivision(m, false, true);
    let faces = a.fit.as_ref().unwrap().other;
    come(&mut a, &Shirt { color: [9, 9, 9], ..SHIRT });
    assert_eq!((a.islands.len(), a.fit.as_ref().unwrap().other), (n + 4, faces), "{}", a.message);
    // another client's garment does not just take its place
    come(&mut a, &Shirt { who: "Robin", ..SHIRT });
    assert!(a.arrived.is_some() && a.fit.as_ref().unwrap().who == "Kit");
    a.open_arrived();
    assert!(a.islands.len() == 4 && a.title() == "Robin" && a.fit.as_ref().unwrap().other == 0);
}

#[test]
fn what_cannot_be_read_does_no_harm() {
    let good = shirt(&SHIRT);
    for bad in [String::new(), "FERRETPATTERN 2\n".into(), good.replace("\nsent ", "\nwas "), good.replace("sentpiece 0 ", "sentpiece 99999999999 "), good.replace("sentseam 1 ", "sentseam 7 ")] {
        assert!(Arrived::read(&bad).is_err());
    }
    // a project whose record of the garment is damaged opens without it
    let mut a = app();
    come(&mut a, &SHIRT);
    let text = a.project_text();
    let f = std::env::temp_dir().join(format!("fit-bad-{}.fpat", std::process::id()));
    std::fs::write(&f, text.replace("fitpt ", "fitpt 9999999")).unwrap();
    let mut b = app();
    b.open_now(&f);
    std::fs::remove_file(&f).unwrap();
    assert!(b.fit.is_none() && b.islands.len() == 4, "{}", b.message);
}

/// Real outfits as the version before the palette sent them, brought up to date by this one.
/// (Run alone, with FIT_SENDS=new folder and FIT_SENT=old folder.)
#[test]
fn real_outfits_from_before_the_palette() {
    let (Some(old), Some(new)) = (std::env::var_os("FIT_SENT"), std::env::var_os("FIT_SENDS")) else { return };
    for name in ["suit", "paws", "paws_five", "paws_hooves", "paws_sewn"] {
        let read = |d: &std::ffi::OsString| Arrived::read(&std::fs::read_to_string(std::path::Path::new(d).join(format!("{name}.fpat"))).unwrap()).unwrap();
        let mut a = app();
        a.receive(read(&old));
        state(&a, &format!("{name}, old"));
        let pieces = a.islands.len();
        let mut worked = app();
        worked.receive(read(&old));
        worked.fabrics[0].name = "Fox fur".into();
        draw_on(&mut worked, "Front L", 6.0);
        a.receive(read(&new));
        state(&a, &format!("{name}, now"));
        let mut b = app();
        b.receive(read(&new));
        let (mut x, mut y): (Vec<_>, Vec<_>) = (a.fabrics.iter().map(|f| (f.name.clone(), f.fit.clone(), f.color, f.length)).collect(), b.fabrics.iter().map(|f| (f.name.clone(), f.fit.clone(), f.color, f.length)).collect());
        x.sort_by(|a, b| a.1.cmp(&b.1));
        y.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(x, y, "{name}");
        assert_eq!(a.islands.len(), pieces);
        worked.receive(read(&new));
        state(&worked, &format!("{name}, worked on"));
        assert_eq!((worked.islands.len(), worked.fabrics[0].name.as_str(), worked.fabrics.len()), (pieces + 1, "Fox fur", b.fabrics.len()));
        for a in [&a, &worked] {
            let furs: Vec<_> = a.fabrics.iter().filter(|f| f.fit.starts_with("fur/")).map(|f| f.color).collect();
            assert!(furs.iter().enumerate().all(|(k, c)| !furs[..k].contains(c)), "{name}: {furs:?}");
        }
    }
}

/// A design that a client sent opens in Ferret Fit; nothing here is replaced or asked about.
#[test]
fn only_a_design_opens_in_ferret_fit() {
    let dir = std::env::temp_dir();
    let (wrong, gone) = (dir.join(format!("not-a-design-{}.avatar", std::process::id())), dir.join("no-such-design.avatar"));
    std::fs::write(&wrong, "{\"client\": \"Kit\"}").unwrap();
    let mut a = app();
    let pieces = a.islands.len();
    a.open_path(&wrong);
    assert!(a.message.ends_with("is not a design from Ferret Fit") && a.avatar.is_none(), "{}", a.message);
    a.open_path(&gone);
    assert!(a.message.starts_with("Could not open no-such-design.avatar") && a.avatar.is_none(), "{}", a.message);
    assert!(a.islands.len() == pieces && a.fit.is_none());
    std::fs::remove_file(&wrong).unwrap();
}
