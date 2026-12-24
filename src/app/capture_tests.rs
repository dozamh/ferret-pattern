//! Pieces from photos come in, are worked on, and come again.

use super::*;
use std::path::PathBuf;

fn app() -> App {
    App::new(&eframe::CreationContext::_new_kittest(egui::Context::default()), None)
}

/// A photo with its outlines: (id, x, width, height, direction of its arrow).
type Shot<'a> = (&'a str, &'a [(&'a str, f64, f64, f64, Option<[f64; 2]>)]);

fn outline(photo: &str, &(id, x, w, h, arrow): &(&str, f64, f64, f64, Option<[f64; 2]>)) -> String {
    let (cx, cy) = (x + w * 0.5, 300.0 + h * 0.5);
    let fur = arrow.map_or(String::new(), |d| format!(r#"{{"kind":"fur","points":[[{cx},{cy}],[{},{}]],"accepted":false}},"#, cx + d[0], cy + d[1]));
    let pts = [[x, 300.0], [x + w, 300.0], [x + w, 300.0 + h], [x, 300.0 + h]].map(|p| format!("[{},{}]", p[0], p[1])).join(",");
    format!(r#"{{"name":"Piece {id}","id":"{id}","photo_id":"{photo}","points":[{pts}],"marks":[{fur}{{"kind":"tick","points":[[{x},350],[{},350]],"accepted":true,"label":"A1"}}]}}"#, x + 8.0)
}

fn sheet(shots: &[Shot], dropped: &[&str]) -> String {
    let list = |l: Vec<String>| l.join(",");
    let all = list(shots.iter().flat_map(|s| s.1.iter().map(|o| outline(s.0, o))).collect());
    let ids = list(shots.iter().map(|s| format!("\"{}\"", s.0)).collect());
    let notes = list(shots.iter().map(|s| format!("{:?}", format!(r#"{{"name":"{}.jpg","pieces":[{}]}}"#, s.0, list(s.1.iter().map(|o| outline(s.0, o)).collect())))).collect());
    let gone = list(dropped.iter().map(|d| format!("\"{d}\"")).collect());
    format!(r#"{{"format":"ferret-capture-1","units":"mm","photo_ids":[{ids}],"dropped_ids":[{gone}],"session":[{notes}],"outlines":[{all}]}}"#)
}

/// As it comes from Capture: through the folder that both programs share.
struct There(PathBuf, usize);

impl There {
    fn new(a: &mut App, name: &str) -> There {
        let d = std::env::temp_dir().join(format!("ferret-test-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        a.capture = Some(Link::joined(NAME, d.clone()));
        There(d, 0)
    }
    fn send(&mut self, a: &mut App, text: &str) {
        self.1 += 1;
        for p in ["p1", "p2"] {
            std::fs::write(self.0.join(format!("photo-{p}.img")), format!("picture {p}")).unwrap();
        }
        let f = self.0.join(format!("send-{:05}.json", self.1));
        std::fs::write(&f, text).unwrap();
        a.poll_capture(&egui::Context::default());
        assert!(!f.exists());
    }
}

impl Drop for There {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn at(a: &App, id: &str) -> usize {
    a.islands.iter().position(|i| i.scan.as_ref().is_some_and(|s| s.id == id)).unwrap_or_else(|| panic!("{id} is not here"))
}

/// Everything a person can see of a piece, but for its place in the list.
fn looks(a: &App) -> String {
    a.project_text()
}

const RIGHT: Option<[f64; 2]> = Some([60.0, 0.0]);
const DOWN: Option<[f64; 2]> = Some([0.0, 60.0]);

#[test]
fn photo_pieces_are_updated_and_keep_the_work() {
    let mut a = app();
    a.new_project();
    let mut c = There::new(&mut a, "update");
    let one: Shot = ("p1", &[("a", 0.0, 200.0, 300.0, RIGHT), ("b", 300.0, 150.0, 200.0, None), ("c", 500.0, 100.0, 100.0, DOWN)]);
    let two: Shot = ("p2", &[("d", 900.0, 120.0, 220.0, None)]);
    c.send(&mut a, &sheet(&[one, two], &[]));
    assert!(a.message.contains("4 pieces added") && a.message.contains("2 arrows and 4 ticks"), "{}", a.message);
    assert_eq!((a.photos.len(), a.used_photos().count(), a.overlaps.len(), a.outside.len()), (2, 2, 0, 0));
    // each piece lies with its arrow up the fabric, and arrows and ticks are drawn on it
    let i = &a.islands[at(&a, "a")];
    let m = &i.scan.as_ref().unwrap().marks[0];
    assert!(m.arrow && i.world(m.b)[1] - i.world(m.a)[1] > 5.99);
    assert_eq!(a.markings.len(), 2 * 3 + 4);

    // the same again: nothing moves, also when the numbers were rounded on the way
    let was = looks(&a);
    c.send(&mut a, &sheet(&[one, two], &[]));
    assert!(a.message.contains("nothing changed"), "{}", a.message);
    assert_eq!(was, looks(&a));
    let near: Shot = ("p1", &[("a", 1e-9, 200.0, 300.0, RIGHT), ("b", 300.0 + 1e-9, 150.0, 200.0, None), ("c", 500.0, 100.0, 100.0, DOWN)]);
    c.send(&mut a, &sheet(&[near, two], &[]));
    assert!(a.message.contains("nothing changed"), "{}", a.message);

    // work on them
    a.push_undo();
    a.fabrics.push(Fabric::new("Gold", [200, 170, 40], 2.0));
    let (ia, ib) = (at(&a, "a"), at(&a, "b"));
    a.islands[ia].name = "Sleeve".into();
    a.islands[ia].fabric = 1;
    a.islands[ib].dir = Some(30.0);
    a.islands[ib].angle = 30f64.to_radians();
    a.canvases.clear();
    a.sync_fabrics();
    a.pack_all();
    while a.pack_job.is_some() {
        a.poll_pack(&egui::Context::default());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    a.islands[ib].pin = true;
    a.isl_sel = (0..a.islands.len()).map(|i| i == at(&a, "c")).collect();
    a.remove_scans();
    assert_eq!((a.islands.len(), a.removed_scans().len()), (3, 1));

    // one is larger now, one got an arrow, one has another arrow, one is new
    let changed: Shot = ("p1", &[("a", 0.0, 260.0, 300.0, DOWN), ("b", 300.0, 150.0, 200.0, RIGHT), ("c", 500.0, 100.0, 100.0, DOWN), ("e", 700.0, 90.0, 90.0, None)]);
    let place = middle_of(&a, "b");
    let before = looks(&a);
    c.send(&mut a, &sheet(&[changed, two], &[]));
    assert!(a.message.contains("1 piece added · 2 pieces updated · 1 you removed here stays away"), "{}", a.message);
    let (i, j) = (&a.islands[at(&a, "a")], &a.islands[at(&a, "b")]);
    assert_eq!((i.name.as_str(), i.fabric, i.dir.unwrap().round()), ("Sleeve", 1, 180.0));
    assert!((i.area3d - 26.0 * 30.0).abs() < 1e-6);
    // the direction set by hand wins over the arrow, and a pinned piece does not move
    assert_eq!((j.pin, j.dir, j.scan.as_ref().unwrap().marks.len()), (true, Some(30.0), 2));
    let now = middle_of(&a, "b");
    assert!((now[0] - place[0]).abs() < 1e-6 && (now[1] - place[1]).abs() < 1e-6);
    assert!(a.overlaps.is_empty() && a.outside.is_empty(), "over {:?} out {:?} {:?}", a.overlaps, a.outside, a.islands.iter().map(|i| (&i.name, i.fabric, i.pin, pattern::cut_bbox(i, &a.fabric))).collect::<Vec<_>>());
    // one step back is all as before, with the photos of that time
    let after = looks(&a);
    a.do_undo();
    assert_eq!(before, looks(&a));
    a.do_redo();
    assert_eq!(after, looks(&a));

    // the removed one comes back when it is asked for
    a.restore_scans();
    assert!(a.removed_scans().is_empty() && a.message.contains("1 piece brought back"), "{}", a.message);
    assert_eq!(a.islands[at(&a, "c")].scan.as_ref().unwrap().marks.len(), 2);
    let was = looks(&a);
    c.send(&mut a, &sheet(&[changed, two], &[]));
    assert_eq!(was, looks(&a), "{}", a.message);

    // another Capture window that never saw the first photo leaves its pieces alone
    c.send(&mut a, &sheet(&[two], &[]));
    assert_eq!((a.islands.len(), a.photos.len()), (5, 2));
    // but a photo that was taken out there goes, also when it is the last one
    c.send(&mut a, &sheet(&[two], &["p1"]));
    assert_eq!((a.islands.len(), a.photos.len()), (1, 1));
    c.send(&mut a, &sheet(&[], &["p2"]));
    assert!(a.islands.is_empty() && a.photos.is_empty() && !a.can_change_photos(), "{}", a.message);
}

fn middle_of(a: &App, id: &str) -> V2 {
    let (lo, hi) = a.islands[at(a, id)].bbox_world();
    [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5]
}

#[test]
fn all_pieces_of_a_photo_removed_here_come_again() {
    let mut a = app();
    a.new_project();
    let mut c = There::new(&mut a, "again");
    let one: Shot = ("p1", &[("a", 0.0, 200.0, 300.0, RIGHT), ("b", 300.0, 150.0, 200.0, None)]);
    c.send(&mut a, &sheet(&[one], &[]));
    a.isl_sel = vec![true; 2];
    a.remove_scans();
    assert!(!a.can_change_photos());
    c.send(&mut a, &sheet(&[one], &[]));
    assert_eq!(a.islands.len(), 2);
}

#[test]
fn what_cannot_be_read_is_refused_with_a_reason() {
    let mut a = app();
    a.new_project();
    let mut c = There::new(&mut a, "refuse");
    let was = looks(&a);
    c.send(&mut a, "{\"format\":");
    let no = c.0.join("no");
    assert!(std::fs::read_to_string(&no).unwrap().contains("damaged") && was == looks(&a) && a.undo.is_empty());
    std::fs::remove_file(&no).unwrap();
    // a question is open: it waits, and is taken after the answer
    a.ask = Some(After::New);
    let one: Shot = ("p1", &[("a", 0.0, 200.0, 300.0, RIGHT)]);
    let f = c.0.join("send-00009.json");
    std::fs::write(&f, sheet(&[one], &[])).unwrap();
    std::fs::write(c.0.join("photo-p1.img"), "x").unwrap();
    a.poll_capture(&egui::Context::default());
    assert!(f.exists() && a.islands.is_empty());
    a.ask = None;
    a.poll_capture(&egui::Context::default());
    assert!(!f.exists() && !no.exists() && a.islands.len() == 1);
}

#[test]
fn minimized_it_comes_up_for_what_is_sent_and_before_work_is_lost() {
    let mut a = app();
    a.new_project();
    let minimized = |a: &mut App, close: bool| {
        let mut raw = egui::RawInput::default();
        let v = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
        v.minimized = Some(true);
        if close {
            v.events.push(egui::ViewportEvent::Close);
        }
        let mut out = egui::Context::default().run_logic(&raw, |ctx| a.look_while_hidden(ctx));
        out.viewport_commands.remove(&egui::ViewportId::ROOT).unwrap_or_default()
    };
    let mut c = There::new(&mut a, "hidden");
    assert!(minimized(&mut a, false).is_empty() && minimized(&mut a, true).is_empty());
    std::fs::write(c.0.join("send-00000.json"), "{}").unwrap();
    assert!(minimized(&mut a, false).contains(&egui::ViewportCommand::Minimized(false)));
    std::fs::remove_file(c.0.join("send-00000.json")).unwrap();
    c.send(&mut a, &sheet(&[("p1", &[("a", 0.0, 200.0, 300.0, RIGHT)])], &[]));
    let said = minimized(&mut a, true);
    assert!(said.contains(&egui::ViewportCommand::CancelClose) && said.contains(&egui::ViewportCommand::Minimized(false)) && a.close_asked);
}

#[test]
fn a_saved_project_opens_its_photos_again() {
    let mut a = app();
    a.new_project();
    let mut c = There::new(&mut a, "saved");
    let one: Shot = ("p1", &[("a", 0.0, 200.0, 300.0, RIGHT), ("b", 300.0, 150.0, 200.0, None)]);
    let two: Shot = ("p2", &[("d", 900.0, 120.0, 220.0, None)]);
    c.send(&mut a, &sheet(&[one, two], &[]));
    // a photo without a piece here is not kept in the file
    a.isl_sel = (0..3).map(|i| i == at(&a, "d")).collect();
    a.remove_scans();
    assert!(a.unsaved());
    let path = c.0.join("p.fpat");
    a.project_path = Some(path.clone());
    a.save_project(false);
    assert!(!a.unsaved() && !c.0.join("p.fpat.part").exists(), "{}", a.message);
    let mut b = app();
    b.open_now(&path);
    assert_eq!((b.photos.len(), b.photos[0].uid.as_str(), b.photos[0].image.as_slice()), (1, "p1", b"picture p1".as_slice()));
    assert!(!b.unsaved() && b.used_photos().eq(a.used_photos()));

    // it is handed to a Capture window that has something else, once
    b.capture = Some(Link::joined(NAME, c.0.clone()));
    let open = c.0.join("open.json");
    std::fs::remove_file(c.0.join("photo-p1.img")).unwrap();
    b.isl_sel = (0..2).map(|i| i == at(&b, "b")).collect();
    b.change_photos();
    let given = std::fs::read_to_string(&open).unwrap();
    assert!(given.contains("\"uid\":\"p1\"") && given.ends_with("\"pick\":\"b\"}"), "{given}");
    assert_eq!(std::fs::read(c.0.join("photo-p1.img")).unwrap(), b"picture p1");
    b.change_photos();
    assert!(std::fs::read_to_string(&open).unwrap().starts_with("{\"photos\":[],"));
    // when the person kept other work there, it is given again
    std::fs::write(c.0.join("kept"), "").unwrap();
    b.poll_capture(&egui::Context::default());
    b.change_photos();
    assert!(std::fs::read_to_string(&open).unwrap().contains("\"uid\":\"p1\""));
    // sent back from there, the saved pieces are the ones that are updated
    let more: Shot = ("p1", &[("a", 0.0, 210.0, 300.0, RIGHT), ("b", 300.0, 150.0, 200.0, None)]);
    c.send(&mut b, &sheet(&[more], &[]));
    assert!(b.message.contains("From photos: 1 piece updated · with"), "{}", b.message);
    b.new_project();
    assert!(b.photos.is_empty() && !b.can_change_photos());
}
