//! Ferret Capture: the photo-to-pattern window. It is its own program; the two talk through a
//! private folder. Capture leaves the pieces there, this side takes them into the 2D view.

use super::*;
use crate::scan;
use std::path::{Path, PathBuf};

pub(super) struct Link {
    child: std::process::Child,
    dir: PathBuf,
}

/// Where Ferret Capture is: beside the app, or in the project's capture folder.
fn program() -> Option<PathBuf> {
    let exe = "Ferret Capture/FerretCapture.exe";
    let mut places: Vec<PathBuf> = std::env::var_os("FERRET_CAPTURE").map(PathBuf::from).into_iter().collect();
    if let Ok(me) = std::env::current_exe() {
        for d in me.ancestors().skip(1) {
            places.push(d.join(exe));
            places.push(d.join("capture").join(exe));
        }
    }
    places.into_iter().find(|p| p.is_file())
}

/// Windows only lets the program in front hand the front to another one.
#[cfg(windows)]
fn allow_front(pid: u32) {
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }
    unsafe {
        AllowSetForegroundWindow(pid);
    }
}
#[cfg(not(windows))]
fn allow_front(_: u32) {}

impl App {
    /// Open the Capture window, or bring it to the front.
    pub(super) fn open_capture(&mut self) {
        if let Some(l) = self.capture.as_mut() {
            if matches!(l.child.try_wait(), Ok(None)) {
                allow_front(l.child.id());
                let _ = std::fs::write(l.dir.join("show"), b"");
                self.message = "Ferret Capture is already open".into();
                return;
            }
        }
        let Some(exe) = program() else {
            self.message = "Ferret Capture was not found: put its folder (Ferret Capture) beside this program, or build it with capture/build.ps1".into();
            return;
        };
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("ferret-pattern-{}-{stamp}", std::process::id()));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.message = format!("Could not open Ferret Capture: {e}");
            return;
        }
        let mut cmd = std::process::Command::new(&exe);
        cmd.arg("--ferret").arg(&dir);
        // it closes when this program is gone, however that happened
        cmd.arg("--parent").arg(std::process::id().to_string());
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        // --capture-photo file: start with a photo (to check the hand-over without a mouse)
        let args: Vec<String> = std::env::args().collect();
        if let Some(p) = args.iter().position(|a| a == "--capture-photo").and_then(|i| args.get(i + 1)) {
            cmd.arg("--auto-send").arg(p);
            // and change something there after sending, to check the question when closing
            if args.iter().any(|a| a == "--capture-edit") {
                cmd.arg("--auto-edit");
            }
        }
        match cmd.spawn() {
            Ok(child) => {
                self.capture = Some(Link { child, dir });
                self.message = "Ferret Capture is opening: check the outlines and marks there, then press Send to Ferret Pattern".into();
            }
            Err(e) => self.message = format!("Could not open Ferret Capture: {e}"),
        }
    }

    pub(super) fn capture_open(&mut self) -> bool {
        self.capture.is_some()
    }

    /// Capture asks about its own unsaved work, then closes.
    pub(super) fn ask_capture_to_close(&mut self) {
        if let Some(l) = &self.capture {
            allow_front(l.child.id());
            let _ = std::fs::remove_file(l.dir.join("stay"));
            let _ = std::fs::write(l.dir.join("quit"), b"");
        }
    }

    /// The person chose to go on working in Capture.
    pub(super) fn capture_stays(&mut self) -> bool {
        self.capture.as_ref().is_some_and(|l| std::fs::remove_file(l.dir.join("stay")).is_ok())
    }

    /// This window stays open after all.
    pub(super) fn never_mind_capture(&mut self) {
        if let Some(l) = &self.capture {
            let _ = std::fs::remove_file(l.dir.join("quit"));
        }
    }

    /// Take in what Capture sent since the last look.
    pub(super) fn poll_capture(&mut self, ctx: &egui::Context) {
        let Some(l) = self.capture.as_mut() else { return };
        let done = !matches!(l.child.try_wait(), Ok(None));
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        // not in the middle of a drag
        if ctx.input(|i| i.pointer.any_down()) || self.edit.is_some() || (self.modal.is_some() && self.quitting.is_none()) {
            return;
        }
        let dir = l.dir.clone();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
        files.sort();
        for f in files {
            let text = std::fs::read_to_string(&f);
            // taking the file away tells Capture that it arrived
            if std::fs::remove_file(&f).is_err() {
                return;
            }
            match text.map_err(|e| e.to_string()).and_then(|t| scan::read_capture(&t)) {
                Ok(s) => self.take_scans(s),
                Err(e) => self.message = format!("The pieces from Ferret Capture could not be read: {e}"),
            }
        }
        if done {
            // only the folder made above, and only when it is empty
            for f in ["show", "quit", "stay"] {
                let _ = std::fs::remove_file(dir.join(f));
            }
            let _ = std::fs::remove_dir(&dir);
            self.capture = None;
        }
    }

    /// A Capture JSON export opened as a file.
    pub(super) fn open_scan(&mut self, path: &Path, text: &str) {
        match scan::read_capture(text) {
            Ok(s) => self.take_scans(s),
            Err(e) => self.message = format!("Could not open {}: {e}", path.file_name().unwrap_or_default().to_string_lossy()),
        }
    }

    /// Put photo pieces on the fabric. Pieces sent before are updated where they lie; the ones
    /// taken out in Capture go; the rest are new.
    pub(super) fn take_scans(&mut self, sheet: scan::Sheet) {
        self.push_undo();
        let first = self.islands.is_empty();
        let mut new: Vec<Option<Island>> = sheet.pieces.into_iter().map(Some).collect();
        let mut used = vec![false; new.len()];
        let (mut changed, mut gone) = (0, 0);
        let mut moved = Vec::new();
        let mut out: Vec<Island> = Vec::new();
        for isl in std::mem::take(&mut self.islands) {
            let Some(old) = isl.scan.clone().filter(|s| !s.id.is_empty() && sheet.photos.contains(&s.photo)) else {
                out.push(isl);
                continue;
            };
            let Some(i) = new.iter().position(|n| n.as_ref().and_then(|n| n.scan.as_ref()).is_some_and(|s| s.id == old.id)) else {
                gone += 1;
                continue;
            };
            used[i] = true;
            let mut n = new[i].clone().unwrap();
            let same = n.uv == isl.uv && n.scan.as_ref().map(|s| &s.marks) == Some(&old.marks);
            // what was changed here stays; what was not follows Capture
            if isl.name != old.name {
                n.name = isl.name.clone();
            }
            let flip = |d: Option<f64>| if isl.mirror { d.map(|d| (-d).rem_euclid(360.0)) } else { d };
            let sent = n.dir;
            let follows = isl.dir == flip(old.dir) && sent != old.dir;
            n.mirror = isl.mirror;
            n.dir = if follows { flip(sent) } else { isl.dir };
            n.angle = if follows { n.dir.unwrap_or(0.0).to_radians() } else { isl.angle };
            n.fabric = isl.fabric;
            n.grain = isl.grain;
            if let Some(s) = n.scan.as_mut() {
                s.cut = old.cut;
            }
            let (a, b) = isl.bbox_world();
            let (c, d) = n.bbox_world();
            n.offset = [(a[0] + b[0] - c[0] - d[0]) * 0.5, (a[1] + b[1] - c[1] - d[1]) * 0.5];
            if same {
                n.offset = isl.offset;
                n.paper = isl.paper;
            } else {
                changed += 1;
                moved.push(out.len());
            }
            out.push(n);
        }
        let start = out.len();
        for (i, n) in new.iter_mut().enumerate() {
            if !used[i] {
                out.extend(n.take());
            }
        }
        let added = out.len() - start;
        self.islands = out;
        self.sync_fabrics();
        let fresh: Vec<bool> = (0..self.islands.len()).map(|i| i >= start).collect();
        if added > 0 {
            self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, if first { None } else { Some(&fresh) });
        }
        for i in moved {
            pattern::settle_piece(&mut self.islands, &self.fabric, &self.canvases, i);
        }
        self.isl_sel = fresh;
        self.hover_piece = None;
        self.after_islands_changed();
        self.frame_uv_pending |= added > 0;
        let n = |k: usize, w: &str| format!("{k} piece{} {w}", if k == 1 { "" } else { "s" });
        let mut what = Vec::new();
        if added > 0 {
            what.push(n(added, "added"));
        }
        if changed > 0 {
            what.push(n(changed, "updated"));
        }
        if gone > 0 {
            what.push(n(gone, "removed"));
        }
        if what.is_empty() {
            what.push("nothing changed".into());
        }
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
