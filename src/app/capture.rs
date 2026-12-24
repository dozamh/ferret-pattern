//! Ferret Capture: the photo-to-pattern window. It is its own program; the two talk through a
//! private folder. Capture leaves the pieces there, this side takes them into the 2D view.

use super::*;
use crate::scan::{self, Photo};
use super::link::{self, Link};
use std::path::Path;

/// The same outline, but for the rounding on its way here.
fn same_shape(a: &Island, b: &Island) -> bool {
    a.uv.len() == b.uv.len() && a.uv.iter().zip(&b.uv).all(|(p, q)| close(*p, *q))
}

fn same_marks(a: &Island, b: &Island) -> bool {
    let of = |i: &Island| i.scan.as_ref().map(|s| s.marks.clone()).unwrap_or_default();
    let (a, b) = (of(a), of(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(m, n)| m.arrow == n.arrow && m.label == n.label && close(m.a, n.a) && close(m.b, n.b))
}

fn close(p: V2, q: V2) -> bool {
    (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6
}

pub(super) const NAME: &str = "Ferret Capture";

/// "1 piece", "3 pieces"
fn n_of(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn notes(photos: &[Arc<Photo>]) -> Vec<(String, String)> {
    photos.iter().map(|p| (p.uid.clone(), p.entry.clone())).collect()
}

impl App {
    pub(super) fn capture_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("From photos…").on_hover_text("Opens Ferret Capture in its own window: photograph paper pieces, check their outlines and marks, and send them to the 2D view").clicked() {
            ui.close();
            self.open_capture(None);
        }
        if self.can_change_photos() {
            let n = self.used_photos().count();
            let text = if n == 1 { "Change the photo…".to_string() } else { format!("Change the {n} photos…") };
            if ui.button(text).on_hover_text("Opens the photos of the pieces in this project again in Ferret Capture, with their outlines and marks. Send them from there when they are changed: your work on the pieces here is kept").clicked() {
                ui.close();
                self.change_photos();
            }
        }
        ui.label(egui::RichText::new("Photographed pieces come in at their real size,\nwith their arrows and marks, without a 3D model").small().weak());
    }

    /// The photos that pieces in the project come from.
    pub(super) fn used_photos(&self) -> impl Iterator<Item = &Arc<Photo>> {
        self.photos.iter().filter(|p| self.islands.iter().any(|i| i.scan.as_ref().is_some_and(|s| s.photo == p.uid)))
    }

    pub(super) fn can_change_photos(&self) -> bool {
        self.used_photos().next().is_some()
    }

    /// Open the photos of this project in Capture again, at the picked piece.
    pub(super) fn change_photos(&mut self) {
        let sel = self.selected_pieces();
        // (all of them are picked when they just came: that says nothing)
        let pick = if let [i] = sel[..] { self.islands[i].scan.as_ref().map(|s| s.id.clone()) } else { None };
        self.open_capture(Some(pick.unwrap_or_default()));
    }

    /// Open the Capture window or bring it to the front; `change`: with the photos of this project,
    /// and the outline to show there first.
    pub(super) fn open_capture(&mut self, change: Option<String>) {
        let photos: Vec<Arc<Photo>> = if change.is_some() { self.used_photos().cloned().collect() } else { Vec::new() };
        let pick = change.as_deref().unwrap_or("");
        let give = |dir: &Path, photos: &[Arc<Photo>]| -> std::io::Result<()> {
            for p in photos {
                let to = dir.join(format!("photo-{}.img", p.uid));
                if !to.exists() {
                    std::fs::write(&to, &*p.image)?;
                }
            }
            link::hand(dir, "open.json", &scan::write_open(photos, pick))
        };
        if let Some(l) = self.capture.as_mut().and_then(|l| l.running().then_some(l)) {
            // (when they are what that window had last, the changes made there since stay)
            let has = notes(&photos);
            let known = has.iter().all(|h| self.capture_has.contains(h));
            if change.is_some() {
                if let Err(e) = give(&l.dir, if known { &[] } else { &photos }) {
                    self.message = format!("Could not reach Ferret Capture: {e}");
                    return;
                }
                if !known {
                    self.capture_has = has;
                }
            }
            l.show();
            self.message = "Ferret Capture is already open".into();
            return;
        }
        let Some(exe) = link::program("FERRET_CAPTURE", "capture", "Ferret Capture/FerretCapture.exe") else {
            self.message = "Ferret Capture was not found: put its folder (Ferret Capture) beside this program, or build it with capture/build.ps1".into();
            return;
        };
        let l = Link::start(NAME, &exe, |cmd, dir| {
            // --capture-args "--auto-send photo.jpg": to check the hand-over without a mouse
            let args: Vec<String> = std::env::args().collect();
            if let Some(a) = args.iter().position(|a| a == "--capture-args").and_then(|i| args.get(i + 1)) {
                cmd.args(a.split_whitespace());
            }
            if photos.is_empty() { Ok(()) } else { give(dir, &photos) }
        });
        match l {
            Ok(l) => {
                self.capture = Some(l);
                self.capture_has = notes(&photos);
                self.message = if photos.is_empty() {
                    "Ferret Capture is opening: check the outlines and marks there, then press Send to Ferret Pattern".into()
                } else {
                    "Ferret Capture is opening with the photos of this project: change them there and send them again".into()
                };
            }
            Err(e) => self.message = format!("Could not open Ferret Capture: {e}"),
        }
    }

    /// Take in what Capture sent since the last look.
    pub(super) fn poll_capture(&mut self, ctx: &egui::Context) {
        let Some(l) = self.capture.as_mut() else { return };
        let done = !l.running();
        if l.kept() {
            self.capture_has.clear();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        if !self.can_take(ctx) {
            return;
        }
        let Some(l) = &self.capture else { return };
        let mut files = l.sent("json");
        let Some(f) = files.pop() else {
            if done {
                self.capture.take().iter().for_each(|l| l.tidy());
            }
            return;
        };
        // only the newest version counts
        files.iter().for_each(|f| drop(std::fs::remove_file(f)));
        match std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|t| scan::read_capture(&t)) {
            Ok(s) => {
                let had = |uid: &str| self.photos.iter().find(|p| p.uid == uid).map(|p| p.image.clone());
                let image = |uid: &str| had(uid).or_else(|| std::fs::read(l.dir.join(format!("photo-{uid}.img"))).ok().map(Arc::new));
                let photos: Vec<Arc<Photo>> = s.entries.iter().filter_map(|(uid, entry)| Some(Arc::new(Photo::new(uid, entry, image(uid)?)))).collect();
                self.capture_has = s.entries.clone();
                self.take_scans(s, photos);
            }
            Err(e) => {
                l.refuse(&e);
                self.message = format!("The pieces from Ferret Capture could not be read: {e}");
            }
        }
        // taking the file away tells Capture that it arrived
        let _ = std::fs::remove_file(&f);
        link::to_front(ctx);
    }

    /// A Capture JSON export opened as a file.
    pub(super) fn open_scan(&mut self, path: &Path, text: &str) {
        match scan::read_capture(text) {
            Ok(s) => self.take_scans(s, Vec::new()),
            Err(e) => self.message = format!("Could not open {}: {e}", path.file_name().unwrap_or_default().to_string_lossy()),
        }
    }

    /// Outlines that Capture has and that were removed here (photo, outline), while other pieces
    /// of the same photo are still here.
    fn removed_scans(&self) -> Vec<(Arc<Photo>, String)> {
        let here = |id: &str| self.islands.iter().any(|i| i.scan.as_ref().is_some_and(|s| s.id == id));
        self.used_photos().flat_map(|p| p.ids.iter().filter(|id| !here(id)).map(|id| (p.clone(), id.clone())).collect::<Vec<_>>()).collect()
    }

    /// Bring them back.
    fn restore_scans(&mut self) {
        let gone = self.removed_scans();
        let mut new: Vec<Island> = Vec::new();
        for (p, id) in &gone {
            new.extend(p.pieces().into_iter().filter(|i| i.scan.as_ref().is_some_and(|s| s.id == *id)));
        }
        if new.is_empty() {
            return;
        }
        self.push_undo();
        let n = new.len();
        let cut = self.islands.iter().filter_map(|i| i.scan.as_ref()).all(|s| s.cut);
        new.iter_mut().filter_map(|i| i.scan.as_mut()).for_each(|s| s.cut = cut);
        self.add_scans(new, false);
        self.message = format!("{} brought back · fabric needed {}", n_of(n, "piece"), self.fabric_size_text());
    }

    /// Lay new photo pieces on the fabric, next to what lies there.
    fn add_scans(&mut self, new: Vec<Island>, first: bool) {
        let start = self.islands.len();
        self.islands.extend(new);
        self.sync_fabrics();
        let fresh: Vec<bool> = (0..self.islands.len()).map(|i| i >= start).collect();
        if fresh.contains(&true) {
            self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, if first { None } else { Some(&fresh) });
            self.frame_uv_pending = true;
        }
        self.isl_sel = fresh;
        self.hover_piece = None;
        self.after_islands_changed();
    }

    /// Put photo pieces on the fabric. Pieces sent before are updated where they lie, with what
    /// was changed on them here; the ones taken out in Capture go; the rest are new.
    pub(super) fn take_scans(&mut self, sheet: scan::Sheet, photos: Vec<Arc<Photo>>) {
        self.stop_pack();
        self.push_undo();
        self.sync_fabrics();
        self.refresh_canvases();
        // what was removed here stays away
        let away: Vec<String> = self.removed_scans().into_iter().filter(|(p, _)| sheet.photos.contains(&p.uid)).map(|x| x.1).collect();
        let first = self.islands.is_empty();
        let mut new: Vec<Option<Island>> = sheet.pieces.into_iter().map(Some).collect();
        let mut used = vec![false; new.len()];
        let (mut changed, mut gone) = (0, 0);
        let mut moved = Vec::new();
        let mut out: Vec<Island> = Vec::new();
        for isl in std::mem::take(&mut self.islands) {
            let Some(old) = isl.scan.clone().filter(|s| !s.id.is_empty() && (sheet.photos.contains(&s.photo) || sheet.dropped.contains(&s.photo))) else {
                out.push(isl);
                continue;
            };
            let Some(i) = new.iter().position(|n| n.as_ref().and_then(|n| n.scan.as_ref()).is_some_and(|s| s.id == old.id)) else {
                gone += 1;
                continue;
            };
            used[i] = true;
            let mut n = new[i].clone().unwrap();
            let same = same_shape(&n, &isl);
            // what was changed here stays; what was not follows Capture
            if isl.name != old.name {
                n.name = isl.name.clone();
            }
            let flip = |d: Option<f64>| if isl.mirror { d.map(|d| (-d).rem_euclid(360.0)) } else { d };
            let near = |a: Option<f64>, b: Option<f64>| match (a, b) {
                (Some(a), Some(b)) => ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs() < 1e-6,
                _ => a.is_none() && b.is_none(),
            };
            let sent = n.dir;
            let follows = near(isl.dir, flip(old.dir)) && !near(sent, old.dir);
            n.mirror = isl.mirror;
            n.dir = if follows { flip(sent) } else { isl.dir };
            n.angle = if follows { n.dir.map_or(isl.angle, f64::to_radians) } else { isl.angle };
            n.fabric = isl.fabric;
            n.grain = isl.grain;
            n.color = isl.color;
            n.pin = isl.pin;
            if let Some(s) = n.scan.as_mut() {
                s.cut = old.cut;
            }
            if same && !follows {
                // the same piece to the last digit, so nothing moves
                n.uv = isl.uv.clone();
                n.corner = isl.corner.clone();
                n.offset = isl.offset;
                n.paper = isl.paper;
            } else {
                let (a, b) = isl.bbox_world();
                let (c, d) = n.bbox_world();
                n.offset = [(a[0] + b[0] - c[0] - d[0]) * 0.5, (a[1] + b[1] - c[1] - d[1]) * 0.5];
                moved.extend((!n.pin).then_some(out.len()));
            }
            changed += (!same || !same_marks(&n, &isl) || follows) as usize;
            out.push(n);
        }
        let mut stay = 0;
        let mut fresh: Vec<Island> = Vec::new();
        for n in new.iter_mut().zip(&used).filter(|x| !x.1).filter_map(|x| x.0.take()) {
            if n.scan.as_ref().is_some_and(|s| away.contains(&s.id)) {
                stay += 1;
            } else {
                fresh.push(n);
            }
        }
        let (added, marks) = (fresh.len(), out.iter().chain(&fresh).filter_map(|i| i.scan.as_ref()).filter(|s| sheet.photos.contains(&s.photo)).flat_map(|s| &s.marks).fold([0, 0], |[a, t], m| if m.arrow { [a + 1, t] } else { [a, t + 1] }));
        self.islands = out;
        self.photos.retain(|p| !sheet.photos.contains(&p.uid) && !sheet.dropped.contains(&p.uid));
        self.photos.extend(photos);
        self.sync_fabrics();
        self.refresh_canvases();
        self.settle_pieces(moved);
        self.add_scans(fresh, first);
        let mut what = Vec::new();
        for (n, w) in [(added, "added"), (changed, "updated"), (gone, "removed")] {
            if n > 0 {
                what.push(format!("{} {w}", n_of(n, "piece")));
            }
        }
        if what.is_empty() {
            what.push("nothing changed".into());
        }
        if stay > 0 {
            what.push(format!("{} you removed here {} away", stay, if stay == 1 { "stays" } else { "stay" }));
        }
        what.push(format!("with {} and {}", n_of(marks[0], "arrow"), n_of(marks[1], "tick")));
        self.message = format!("From photos: {} · fabric needed {}", what.join(" · "), self.fabric_size_text());
    }

    /// Selected photo pieces, or all of them when none is selected.
    fn scan_targets(&self) -> Vec<usize> {
        let all: Vec<usize> = (0..self.islands.len()).filter(|&i| self.islands[i].scan.is_some()).collect();
        let sel: Vec<usize> = all.iter().copied().filter(|&i| self.isl_sel.get(i).copied().unwrap_or(false)).collect();
        if sel.is_empty() { all } else { sel }
    }

    /// Another copy of the picked photo pieces, as it is or mirrored (left and right of a pair).
    pub(super) fn copy_scans(&mut self, mirror: bool) {
        let ids: Vec<usize> = self.selected_pieces().into_iter().filter(|&i| self.islands[i].scan.is_some()).collect();
        if ids.is_empty() {
            self.message = "Pick a photo piece first: pieces of the model are cut once each".into();
            return;
        }
        self.push_undo();
        let start = self.islands.len();
        for &i in &ids {
            let mut c = if mirror { scan::mirrored(&self.islands[i]) } else { self.islands[i].clone() };
            c.paper = None;
            self.islands.push(c);
        }
        let fresh: Vec<bool> = (0..self.islands.len()).map(|i| i >= start).collect();
        self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, Some(&fresh));
        self.isl_sel = fresh;
        self.after_islands_changed();
        self.message = format!("{} cop{} added · fabric needed {}", ids.len(), if ids.len() == 1 { "y" } else { "ies" }, self.fabric_size_text());
    }

    /// Take the picked photo pieces away.
    pub(super) fn remove_scans(&mut self) {
        let ids: Vec<usize> = self.selected_pieces().into_iter().filter(|&i| self.islands[i].scan.is_some()).collect();
        if ids.is_empty() {
            if !self.selected_pieces().is_empty() {
                self.message = "Pieces of the model go away with the seams around them".into();
            }
            return;
        }
        self.push_undo();
        let mut i = 0;
        self.islands.retain(|_| {
            i += 1;
            !ids.contains(&(i - 1))
        });
        self.isl_sel = vec![false; self.islands.len()];
        self.hover_piece = None;
        self.after_islands_changed();
        self.message = format!("{} photo piece{} removed", ids.len(), if ids.len() == 1 { "" } else { "s" });
    }

    /// The part of the Pieces tab about photo pieces.
    pub(super) fn scans_ui(&mut self, ui: &mut egui::Ui) {
        let ids = self.scan_targets();
        if ids.is_empty() {
            return;
        }
        let picked = ids.iter().any(|&i| self.isl_sel.get(i).copied().unwrap_or(false));
        Self::section(ui, "Pieces from photos");
        ui.label(egui::RichText::new(if picked { format!("{} selected", ids.len()) } else { format!("{} in all", ids.len()) }).small().weak());
        let on = ids.iter().filter(|&&i| self.islands[i].scan.as_ref().is_some_and(|s| s.cut)).count();
        let mut cut = on == ids.len();
        if ui
            .checkbox(&mut cut, "Outline is the cut line")
            .on_hover_text("The seam allowance is already part of the outline, so none is added around it. For the selected photo pieces, or all of them when none is selected")
            .changed()
        {
            self.push_undo();
            for &i in &ids {
                if let Some(s) = self.islands[i].scan.as_mut() {
                    s.cut = cut;
                }
            }
            self.after_islands_changed();
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(picked, |ui| {
                if ui.button("Copy").on_hover_text("Cut one more of the selected pieces").clicked() {
                    self.copy_scans(false);
                }
                if ui.button("Copy mirrored").on_hover_text("Add the other half of a pair: left and right").clicked() {
                    self.copy_scans(true);
                }
                if ui.button("Remove").on_hover_text("Delete").clicked() {
                    self.remove_scans();
                }
            });
        });
        ui.horizontal(|ui| {
            if self.can_change_photos() && ui.button("Change in Capture…").on_hover_text("Opens the photos again in Ferret Capture, with their outlines and marks. Send them from there when they are changed: your work on the pieces here is kept").clicked() {
                self.change_photos();
            }
            let gone = self.removed_scans().len();
            if gone > 0 && ui.button(format!("Bring back {gone} removed")).on_hover_text("Pieces of these photos that you removed here. They stay away when Capture sends the photos again, until you bring them back").clicked() {
                self.restore_scans();
            }
        });
    }

    /// Arrows and match marks of the photo pieces, as pattern lines and letters.
    pub(super) fn scan_marks(&mut self) {
        for (ii, isl) in self.islands.iter().enumerate() {
            let Some(s) = &isl.scan else { continue };
            for m in &s.marks {
                self.markings.extend(scan::strokes(m).into_iter().map(|(a, b)| (ii, isl.world(a), isl.world(b))));
                let on = if m.arrow { None } else { scan::on_outline(isl, m) };
                if let Some((q, n)) = on {
                    let (p, t) = (isl.world(q), isl.world([q[0] + n[0], q[1] + n[1]]));
                    self.marks.push(Mark { island: ii, pos: p, normal: [t[0] - p[0], t[1] - p[1]], label: m.label.clone(), edge: None });
                } else if !m.label.is_empty() {
                    let c = isl.world([(m.a[0] + m.b[0]) * 0.5, (m.a[1] + m.b[1]) * 0.5]);
                    self.marks.push(Mark { island: ii, pos: c, normal: [0.0, 0.0], label: m.label.clone(), edge: None });
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod tests;
