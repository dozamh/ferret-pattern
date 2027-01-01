//! Garments from Ferret Fit, fitted there on a client's avatar. The garment and its filling
//! come here in 3D, cut into pieces that lie on fabrics of their own colors. A later version
//! takes the place of the one before it: what was changed here is put on the new one.

use super::link::{self, Link};
use super::*;
use crate::drawn::{self, Curve, CurveState};
use crate::fit::{self, Fit, Lies, Way};
use crate::mesh::V3;
use crate::surface::SurfPt;
use std::path::PathBuf;

pub(super) const NAME: &str = "Ferret Fit";
/// Room between a model that is here and a garment that is added behind it, cm.
const BEHIND: f64 = 30.0;

/// What Ferret Fit sent.
pub(super) struct Arrived {
    p: io::ProjectData,
    cs: CurveState,
    /// its lines have to be cut again
    again: bool,
    fit: Fit,
    /// whether the garment and the filling are in it (else they stay as they are here)
    parts: [bool; 2],
    /// where it lies until it is taken in or refused
    file: Option<PathBuf>,
}

fn middle(isl: &Island) -> V2 {
    let (a, b) = isl.bbox_world();
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

/// The middle of a piece, from the corner of its fabric.
fn lies_at(isl: &Island, canvases: &[Canvas]) -> V2 {
    let m = middle(isl);
    canvases.get(isl.fabric).map_or(m, |c| [m[0] - c.x0, m[1] - c.y0])
}

fn near(a: V2, b: V2, tol: f64) -> bool {
    (a[0] - b[0]).abs() < tol && (a[1] - b[1]).abs() < tol
}

fn same_angle(a: f64, b: f64) -> bool {
    let d = (a - b).rem_euclid(std::f64::consts::TAU);
    d.min(std::f64::consts::TAU - d) < 1e-4
}

fn same_dir(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same_angle(a.to_radians(), b.to_radians()),
        _ => a == b,
    }
}

impl Arrived {
    fn read(text: &str) -> Result<Arrived, String> {
        let mut p = io::load_project(text)?;
        let (mut cs, again) = drawn::load_text(text, &p.mesh, &p.seams, &p.mesh.name);
        let (mut fit, parts) = fit::sent(text, &p, &cs).ok_or("it does not come from this version of Ferret Fit")?;
        if p.mesh.polys.is_empty() {
            return Err("there is nothing in it".into());
        }
        if cs.poly_base.len() != p.mesh.polys.len() {
            cs.poly_base = (0..p.mesh.polys.len()).collect();
        }
        Self::inside(&mut p);
        // (as long as the layout needs them)
        fit.fabrics = p.fabrics.clone();
        let isl = p.islands.as_deref().unwrap_or_default();
        let canvases = pattern::canvases(&p.fabrics, &p.fabric, isl);
        for i in isl {
            let poly = i.tris.first().and_then(|&t| p.mesh.tri_poly.get(t));
            let Some(k) = poly.and_then(|&q| fit.piece_of(q)) else { continue };
            let fabric = p.fabrics.get(i.fabric).map(|f| f.fit.clone()).unwrap_or_default();
            fit.pieces[k].lies = Some(Lies { name: i.name.clone(), fabric, angle: i.angle, dir: i.dir, mirror: i.mirror, grain3: i.grain3, at: lies_at(i, &canvases) });
        }
        Ok(Arrived { p, cs, again, fit, parts, file: None })
    }

    /// Ferret Fit rounds the corners of the cut lines, so here pieces along the edge of a fabric
    /// may stick out by a few millimetres: move them in.
    pub(super) fn inside(p: &mut io::ProjectData) {
        let Some(all) = p.islands.as_mut() else { return };
        let canvases = pattern::canvases(&p.fabrics, &p.fabric, all);
        let mut again = vec![false; all.len()];
        for (k, c) in canvases.iter().enumerate() {
            let ids: Vec<usize> = (0..all.len()).filter(|&i| all[i].fabric == k).collect();
            for i in ids.iter() {
                all[*i].allow = p.fabrics.get(k).map(|f| f.allowance);
            }
            let good = |l: &[Island]| {
                let (o, out) = pattern::check_layout(l, &p.fabric, &canvases);
                o.is_empty() && out.is_empty()
            };
            let mut now: Vec<Island> = ids.iter().map(|&i| all[i].clone()).collect();
            if now.is_empty() || good(&now) {
                continue;
            }
            // all of them together, else each on its own, else they are laid out again
            let (x0, _, _, top) = c.bounds();
            let far = now.iter().map(|i| pattern::cut_bbox(i, &p.fabric)).fold([0.0f64; 2], |d, (lo, hi)| [d[0].max(x0 - lo[0]), d[1].min(top.map_or(0.0, |t| t - hi[1]))]);
            now.iter_mut().for_each(|i| i.offset = [i.offset[0] + far[0], i.offset[1] + far[1]]);
            if !good(&now) {
                now = ids.iter().map(|&i| all[i].clone()).collect();
                now.iter_mut().for_each(|i| pattern::clamp_to_fabric(i, &p.fabric, &canvases));
            }
            if good(&now) {
                ids.iter().zip(now).for_each(|(&i, n)| all[i] = n);
            } else {
                ids.iter().for_each(|&i| again[i] = true);
            }
        }
        if again.contains(&true) {
            pattern::pack(all, &p.fabric, &mut p.fabrics, &canvases, Some(&again));
        }
    }

    /// Stand somewhere else.
    fn shift(&mut self, d: V3) {
        let m = &self.p.mesh;
        let moved = Arc::new(Mesh::build(&m.name, m.pos.iter().map(|&p| mesh::add(p, d)).collect(), m.polys.clone()));
        self.p.mesh = (*moved).clone();
        self.fit.mesh = moved.clone();
        self.fit.at = d;
        self.cs.base = Some(moved);
        for at in self.p.islands.iter_mut().flatten().filter_map(|i| i.grain_at.as_mut()) {
            *at = mesh::add(*at, d);
        }
    }

    /// Tell Ferret Fit what became of it.
    fn answer(&self, taken: bool) {
        let Some(f) = &self.file else { return };
        if let Some(d) = f.parent().filter(|_| !taken) {
            let _ = std::fs::write(d.join("no"), b"");
        }
        let _ = std::fs::remove_file(f);
    }

    fn whose(&self) -> String {
        whose(&self.fit)
    }
}

fn whose(f: &Fit) -> String {
    if f.who.trim().is_empty() { "the outfit".into() } else { format!("{}'s outfit", f.who.trim()) }
}

/// "1 line", "3 lines"
fn n_of(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl App {
    pub(super) fn avatar_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("From measurements…").on_hover_text("Opens Ferret Fit in its own window: type a client's measurements, dress the avatar, and send the garment and its filling here").clicked() {
            ui.close();
            self.open_avatar(None);
        }
        if ui.button("Open a design…").on_hover_text("A design (.avatar) that a client made in Ferret Fit and sent you. It opens there, and you send the garment here from it").clicked() {
            ui.close();
            if let Some(p) = rfd::FileDialog::new().add_filter("Ferret Fit design", &["avatar"]).pick_file() {
                self.open_design(&p);
            }
        }
        if let Some(f) = self.fit.clone() {
            if ui.button(format!("Change {}…", whose(&f))).on_hover_text("Opens it again in Ferret Fit. Send it from there when it is changed: your work on it here is kept").clicked() {
                ui.close();
                self.open_avatar(Some(f.doc.clone()));
            }
        }
        ui.label(egui::RichText::new("The garment and its filling come in 3D and as cut\npieces, one fabric for each fur").small().weak());
    }

    /// Open a file that was saved in Ferret Fit, there.
    pub(super) fn open_design(&mut self, p: &std::path::Path) {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match std::fs::read_to_string(p) {
            Ok(t) if t.contains("\"ferret-avatar-") => self.open_avatar(Some(t)),
            Ok(_) => self.message = format!("{name} is not a design from Ferret Fit"),
            Err(e) => self.message = format!("Could not open {name}: {e}"),
        }
    }

    /// Open the Ferret Fit window or bring it to the front, with a garment to change: `doc` is a
    /// project of Ferret Fit.
    pub(super) fn open_avatar(&mut self, doc: Option<String>) {
        let doc = doc.filter(|d| !d.is_empty());
        if let Some(l) = self.avatar.as_mut().and_then(|l| l.running().then_some(l)) {
            // (when it is what that window had last, the changes made there since stay)
            let fresh = doc.filter(|d| *d != self.avatar_doc);
            if let Some(d) = &fresh {
                if let Err(e) = l.hand("open.avatar", d) {
                    self.message = format!("Could not reach Ferret Fit: {e}");
                    return;
                }
                self.avatar_doc = d.clone();
            }
            l.show();
            self.message = "Ferret Fit is already open".into();
            return;
        }
        let Some(exe) = link::program("FERRET_FIT", "avatar", "Ferret Fit/ferret_fit.exe") else {
            self.message = "Ferret Fit was not found: put its folder (Ferret Fit) beside this program, or build it with avatar/build.ps1".into();
            return;
        };
        let l = Link::start(NAME, &exe, |cmd, dir| {
            // --avatar-args "--top fursuit --auto-send": to check the hand-over without a mouse
            let args: Vec<String> = std::env::args().collect();
            if let Some(a) = args.iter().position(|a| a == "--avatar-args").and_then(|i| args.get(i + 1)) {
                cmd.args(a.split_whitespace());
            }
            doc.as_ref().map_or(Ok(()), |d| link::hand(dir, "open.avatar", d))
        });
        match l {
            Ok(l) => {
                self.avatar = Some(l);
                self.avatar_doc = doc.unwrap_or_default();
                self.message = "Ferret Fit is opening: when the outfit is ready, send it here from its Export tab".into();
            }
            Err(e) => self.message = format!("Could not open Ferret Fit: {e}"),
        }
    }

    /// Take in what Ferret Fit sent since the last look.
    pub(super) fn poll_avatar(&mut self, ctx: &egui::Context) {
        let Some(l) = self.avatar.as_mut() else { return };
        let done = !l.running();
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        if !self.can_take(ctx) {
            return;
        }
        let Some(l) = &self.avatar else { return };
        let mut files = l.sent("fpat");
        if let Some(f) = files.pop() {
            // only the newest version counts
            files.iter().for_each(|f| drop(std::fs::remove_file(f)));
            match std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|t| Arrived::read(&t)) {
                Ok(mut a) => {
                    a.file = Some(f);
                    self.receive(a);
                }
                Err(e) => {
                    l.refuse(&e);
                    if std::fs::remove_file(&f).is_err() {
                        return;
                    }
                    self.message = format!("What Ferret Fit sent could not be read: {e}");
                }
            }
            link::to_front(ctx);
        } else if done {
            self.avatar.take().iter().for_each(|l| l.tidy());
        }
    }

    /// Decide where a garment goes, or ask.
    fn receive(&mut self, a: Arrived) {
        let bare = self.mesh.polys.is_empty();
        if bare && self.islands.is_empty() && !self.unsaved() {
            self.arrived = Some(Box::new(a));
            self.open_arrived();
        } else if bare || self.fit.as_ref().is_some_and(|f| f.who == a.fit.who) {
            self.take_in(a);
        } else {
            self.popup = None;
            self.arrived = Some(Box::new(a));
        }
    }

    /// Something else is open here: what to do with the garment that came?
    pub(super) fn arrived_window(&mut self, ctx: &egui::Context) {
        let Some(a) = self.arrived.as_ref().filter(|_| self.ask.is_none()) else { return };
        let whose = a.whose();
        let cap: String = whose.chars().enumerate().flat_map(|(i, c)| if i == 0 { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] }).collect();
        let old = self.fit.as_ref().map(|f| self::whose(f));
        let (mut add, mut open, mut no) = (false, false, false);
        egui::Modal::new(egui::Id::unique("arrived")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(egui::RichText::new(format!("{cap} came from Ferret Fit")).size(15.0).strong());
            ui.add_space(4.0);
            let text = match &old {
                Some(o) => format!("This project has {o}. The new one can take its place: your lines, fabrics and grain are put on it."),
                None => format!("{} is open here. The garment can stand behind it, or start a project of its own.", self.title()),
            };
            ui.label(egui::RichText::new(text).color(Color32::from_gray(180)));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let first = if old.is_some() { "Take its place" } else { "Add to this project" };
                add = ui.add(egui::Button::new(first).fill(C_BLUE).min_size(Vec2::new(90.0, 26.0))).clicked();
                open = ui.add(egui::Button::new("Open as a new project").min_size(Vec2::new(90.0, 26.0))).clicked();
                no = ui.add(egui::Button::new("Not now").min_size(Vec2::new(90.0, 26.0))).clicked();
            });
        });
        no |= ctx.input(|i| i.key_pressed(Key::Escape));
        if add {
            if let Some(a) = self.arrived.take() {
                self.take_in(*a);
            }
        } else if open {
            self.leave_for(After::Arrived);
        } else if no {
            self.arrived.take().iter().for_each(|a| a.answer(false));
            self.message = "Not taken in. It is still in Ferret Fit: send it again when you want it here".into();
        }
    }

    /// The garment that waits becomes a project of its own.
    pub(super) fn open_arrived(&mut self) {
        let Some(a) = self.arrived.take() else { return };
        a.answer(true);
        let Arrived { mut p, cs, again, fit, .. } = *a;
        // units and printer stay as they are set here
        p.unit = self.unit;
        p.fabric.printer = self.fabric.printer.clone();
        self.bg_subd = None;
        self.modal = None;
        self.popup = None;
        self.fab_open = None;
        self.avatar_doc = fit.doc.clone();
        let whose = whose(&fit);
        self.show_project(p, cs, again, Some(Arc::new(fit)));
        self.project_path = None;
        // it is in no file yet
        self.saved = 0;
        self.message = format!("From Ferret Fit: {whose} · {} on {}{}", n_of(self.islands.len(), "piece"), n_of(self.fabrics.len(), "fabric"), self.not_flat());
    }

    /// Bring the garment into the project: behind the model that is here, or in the place of
    /// the version before it, with the work done on that one.
    fn take_in(&mut self, mut a: Arrived) {
        a.answer(true);
        self.stop_pack();
        self.drop_picks();
        self.push_undo();
        self.sync_fabrics();
        self.refresh_canvases();
        self.avatar_doc = a.fit.doc.clone();

        // ---- where it stands
        let was = self.fit.clone();
        let old_surf = self.surf.clone();
        let old_base = old_surf.mesh.clone();
        let at = match &was {
            Some(f) => f.at,
            None if old_base.polys.is_empty() => [0.0; 3],
            None => {
                // behind what is here: the front looks to -Y
                let ((lo, hi), (nlo, nhi)) = (old_base.bounds(), a.fit.mesh.bounds());
                [(lo[0] + hi[0] - nlo[0] - nhi[0]) * 0.5, hi[1] + BEHIND - nlo[1], lo[2] - nlo[2]]
            }
        };
        a.shift(at);

        // ---- what stays: other models, and a garment or filling that was not sent this time
        let parts = a.parts;
        let hold = move |key: &str| !parts[fit::is_filling(key) as usize];
        let new_fit = was.as_ref().map_or_else(|| a.fit.clone(), |f| a.fit.after(f, &hold));
        let way = was.as_ref().map(|f| Way::new(f, &a.fit));
        let n = old_base.polys.len();
        let other = was.as_ref().map_or(n, |f| f.other.min(n));
        // the piece of the version before that each polygon belongs to
        let on: Vec<Option<usize>> = (0..n)
            .map(|p| {
                let (f, w) = (was.as_ref().filter(|_| p >= other)?, way.as_ref()?);
                if n - other == f.mesh.polys.len() {
                    return f.piece_of(p - other);
                }
                let poly = &old_base.polys[p];
                w.piece_at(poly.iter().fold([0.0; 3], |c, &v| mesh::add(c, mesh::scale(old_base.pos[v], 1.0 / poly.len() as f64))))
            })
            .collect();
        let stays = |p: usize| p < other || on[p].zip(was.as_ref()).is_some_and(|(k, f)| hold(&f.pieces[k].key));

        // ---- the models as one
        let old_mesh = self.mesh.clone();
        let old_poly_base = std::mem::take(&mut self.cs.poly_base);
        let (cut, cut_at, cut_pts) = fit::part(&old_mesh, |q| old_poly_base.get(q).is_some_and(|&p| stays(p)));
        let (base, base_at, _) = fit::part(&old_base, stays);
        let name = if other == 0 { a.p.mesh.name.clone() } else { old_mesh.name.clone() };
        let named = |mut m: Mesh| {
            m.name = name.clone();
            Arc::new(m)
        };
        let (new_mesh, new_base) = (named(fit::join(&cut, &a.p.mesh)), named(fit::join(&base, &a.fit.mesh)));
        let first = base.polys.len();
        let kept_base = cut_at.iter().enumerate().filter(|x| x.1.is_some()).filter_map(|(q, _)| base_at[old_poly_base[q]]);
        let poly_base: Vec<usize> = kept_base.chain(a.cs.poly_base.iter().map(|p| p + first)).collect();

        // ---- pieces that stay, and the ones that are replaced
        let (starts, cut_starts) = (fit::tri_starts(&old_mesh), fit::tri_starts(&cut));
        let old_canvases = self.canvases.clone();
        let (mut kept, mut scans, mut gone) = (vec![], vec![], vec![]);
        for mut isl in std::mem::take(&mut self.islands) {
            if isl.scan.is_some() {
                scans.push(isl);
            } else if isl.tris.first().is_some_and(|&t| cut_at[old_mesh.tri_poly[t]].is_some()) {
                for t in isl.tris.iter_mut() {
                    let p = old_mesh.tri_poly[*t];
                    *t = *t - starts[p] + cut_starts[cut_at[p].unwrap_or(0)];
                }
                isl.vert_global.iter_mut().for_each(|v| *v = cut_pts.get(v).copied().unwrap_or(0));
                kept.push(isl);
            } else if !isl.tris.is_empty() {
                gone.push(isl);
            }
        }

        // ---- fabrics
        let old_fabrics = self.fabrics.clone();
        let (fab, spare, joined) = self.merge_fabrics(&a.p.fabrics, &a.fit, was.as_deref());
        self.islands = kept.iter().chain(&scans).cloned().collect();
        self.refresh_canvases();
        kept = std::mem::take(&mut self.islands);
        scans = kept.split_off(kept.len() - scans.len());
        let mut came = a.p.islands.take().unwrap_or_default();
        let came_on = pattern::canvases(&a.p.fabrics, &a.p.fabric, &came);
        for isl in came.iter_mut() {
            let (from, k) = (came_on.get(isl.fabric).map_or([0.0; 2], |c| [c.x0, c.y0]), fab.get(isl.fabric).copied().unwrap_or(0));
            let to = self.canvases.get(k).map_or([0.0; 2], |c| [c.x0, c.y0]);
            isl.offset = [isl.offset[0] + to[0] - from[0], isl.offset[1] + to[1] - from[1]];
            isl.fabric = k;
            isl.paper = None;
            isl.tris.iter_mut().for_each(|t| *t += cut.tris.len());
            isl.vert_global.iter_mut().for_each(|v| *v += cut.pos.len());
        }
        let came_n = came.len();
        self.islands = kept.into_iter().chain(came).chain(scans).collect();

        // ---- lines
        let joins = self.joins();
        let lines = std::mem::take(&mut self.cs.curves);
        let group = self.cs.next_group.max(lines.iter().map(|c| c.group + 1).max().unwrap_or(0));
        let (now, mine, lost, own) = self.merge_lines(&lines, &a.fit, was.as_deref().zip(way.as_ref()), (&old_base, &base_at, &base), group, &stays);
        self.cs.next_group = self.cs.curves.iter().map(|c| c.group + 1).max().unwrap_or(0).max(group);

        // ---- show it, cut along all lines
        self.subd_stack.clear();
        self.seams = vec![false; new_mesh.edges.len()];
        self.mesh = new_mesh;
        self.cs.poly_base = poly_base;
        self.set_base(new_base);
        self.put_on_hosts(&joins, &now, &mine);
        self.fit = Some(Arc::new(Fit { other, ..new_fit }));
        self.unfolded = !self.islands.is_empty();
        self.recut(None);

        // ---- what was changed on the pieces
        if let (Some(f), Some(w)) = (was.as_ref(), way.as_ref()) {
            let gone: Vec<Gone> = gone.into_iter().map(|isl| Gone { k: on[old_poly_base[old_mesh.tri_poly[isl.tris[0]]]], at: lies_at(&isl, &old_canvases), isl }).collect();
            self.merge_pieces(&gone, &old_mesh, &old_fabrics, f, &a.fit, w, first, &joined);
        } else if !joined.is_empty() {
            // around what lies on that fabric already
            let fresh: Vec<bool> = self.islands.iter().map(|i| joined.contains(&i.fabric) && i.tris.first().is_some_and(|&t| self.cs.poly_base[self.mesh.tri_poly[t]] >= first)).collect();
            self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, Some(&fresh));
        }
        self.drop_fabrics(&spare, was.as_deref());
        self.after_islands_changed();
        self.isl_sel = vec![false; self.islands.len()];
        self.hover_piece = None;
        self.probe = None;
        self.probe_set = None;
        self.sync_scale_target();
        self.frame_uv_pending = true;
        if was.is_none() {
            let (lo, hi) = self.mesh.bounds();
            self.cam.frame(lo, hi);
        }
        let mut t = match was {
            None => format!("From Ferret Fit: {} · {} added", whose(&a.fit), n_of(came_n, "piece")),
            Some(_) => format!("Updated from Ferret Fit: {} · {} · your work here is kept (Ctrl Z goes back)", whose(&a.fit), n_of(came_n, "piece")),
        };
        if own > 0 {
            t += &format!(" · {} moved along", if own == 1 { "your line".into() } else { format!("your {own} lines") });
        }
        if lost > 0 {
            t += &format!(" · {} left out: the piece under {} is gone", n_of(lost, "line"), if lost == 1 { "it" } else { "them" });
        }
        self.message = t + &self.not_flat();
    }

    /// Put the fabrics of a new version into the list: what was not changed here follows it.
    /// Returns the place of each one in the list, the fabrics that had been taken out here, and
    /// the places of fabrics made here that are used for it too.
    fn merge_fabrics(&mut self, new: &[Fabric], now: &Fit, was: Option<&Fit>) -> (Vec<usize>, Vec<String>, Vec<usize>) {
        let (mut spare, mut joined) = (Vec::new(), Vec::new());
        let before = followed(new, now, was);
        let plain = Fabric::new("Main fabric", PALETTE[11], 1.0);
        let place = new
            .iter()
            .zip(before)
            .map(|(n, base)| {
                let key = base.map_or(&n.fit, |b| &b.fit);
                let Some(k) = self.fabrics.iter().position(|f| !f.fit.is_empty() && (f.fit == n.fit || f.fit == *key)) else {
                    if base.is_some() {
                        spare.push(n.fit.clone());
                    } else if let Some(k) = self.fabrics.iter().position(|f| f.is_same_cloth(n) && *f != plain) {
                        // the same color is here already: that is the fabric to cut it from
                        let f = &mut self.fabrics[k];
                        f.fit = n.fit.clone();
                        if f.pile.length == 0.0 {
                            f.pile = n.pile;
                        }
                        joined.push(k);
                        return k;
                    }
                    self.fabrics.push(n.clone());
                    return self.fabrics.len() - 1;
                };
                let f = &mut self.fabrics[k];
                f.fit = n.fit.clone();
                let Some(b) = base else { return k };
                if f.name == b.name {
                    f.name = n.name.clone();
                }
                if f.color == b.color {
                    f.color = n.color;
                }
                if f.allowance == b.allowance {
                    f.allowance = n.allowance;
                }
                if f.relief == b.relief {
                    f.relief = n.relief;
                }
                if f.pile == b.pile {
                    f.pile = n.pile;
                }
                // (a length that only packing added was not chosen by the person)
                let own = f.grown.filter(|g| g.1 == f.length).map_or(f.length, |g| g.0);
                if own == b.length {
                    (f.length, f.grown) = (n.length, None);
                }
                k
            })
            .collect();
        (place, spare, joined)
    }

    /// Take out fabrics nothing is cut from: the ones that had been taken out here before, the
    /// ones Ferret Fit has no more, and the plain one of an empty project.
    fn drop_fabrics(&mut self, spare: &[String], was: Option<&Fit>) {
        let now: Vec<String> = self.fit.iter().flat_map(|f| f.fabrics.iter().map(|b| b.fit.clone())).collect();
        let plain = Fabric::new("Main fabric", PALETTE[11], 1.0);
        for k in (0..self.fabrics.len()).rev() {
            let f = &self.fabrics[k];
            let same = |b: &Fabric| b.fit == f.fit && b.name == f.name && b.color == f.color && b.allowance == f.allowance;
            let left = !f.fit.is_empty() && !now.contains(&f.fit) && was.is_some_and(|w| w.fabrics.iter().any(same));
            if self.fabrics.len() > 1 && (spare.contains(&f.fit) || left || (was.is_none() && *f == plain)) && self.islands.iter().all(|i| i.fabric != k) {
                self.fabrics.remove(k);
                if k < self.canvases.len() {
                    self.canvases.remove(k);
                }
                self.islands.iter_mut().filter(|i| i.fabric > k).for_each(|i| i.fabric -= 1);
                self.fab_open = None;
            }
        }
    }

    /// The lines on the new model: seams that are as Ferret Fit made them give way to the new
    /// ones, lines drawn or changed here are moved onto it. Returns for each old line the number
    /// it has now, which of the new ones were moved, and how many were lost and moved.
    fn merge_lines(&mut self, lines: &[Curve], new: &Fit, was: Option<(&Fit, &Way)>, (old, at, base): (&Mesh, &[Option<usize>], &Mesh), group: u32, stays: &dyn Fn(usize) -> bool) -> (Vec<Option<usize>>, Vec<bool>, usize, usize) {
        let s = self.surf.clone();
        let (starts, base_starts, first) = (fit::tri_starts(old), fit::tri_starts(base), base.tris.len());
        let moved_in = |c: &Curve| {
            let mut c = c.clone();
            c.pts.iter_mut().for_each(|p| p.tri += first);
            c.group += group;
            c
        };
        // where the points of the old seams are now: the model may have been refined since
        let fine = self.subd_stack.is_empty();
        let levels: Vec<Arc<Surf>> = self.subd_stack.iter().skip(1).map(|m| Arc::new(Surf::new(m.clone()))).chain((!fine).then(|| s.clone())).collect();
        let places: Vec<Vec<V3>> = was.map_or(vec![], |(f, w)| f.seams.iter().map(|(_, c)| c.pts.iter().map(|p| levels.iter().fold(w.from.pt(p), |q, l| l.pt(&l.closest(q)))).collect()).collect());
        let slack = s.diag * if fine { 1e-5 } else { 2e-3 };

        let (mut now, mut mine) = (Vec::with_capacity(lines.len()), Vec::new());
        let (mut lost, mut own) = (0, 0);
        let mut out: Vec<Curve> = Vec::new();
        for c in lines {
            let mut take = None;
            let mut moved = false;
            if c.pts.iter().all(|p| stays(old.tri_poly[p.tri])) {
                take = fit::renumber(c, old, at, &starts, &base_starts);
            } else if let Some((f, w)) = was {
                let on: Vec<V3> = c.pts.iter().map(|p| s.pt(p)).collect();
                if let Some(k) = w.untouched(c, &on, &places, slack) {
                    // the seam as it is in the new version, for what it was marked here
                    take = new.seams.iter().find(|n| n.0 == f.seams[k].0).map(|(_, n)| {
                        let mut n = moved_in(n);
                        n.tag = c.tag;
                        n.parts = fit::respan(&c.parts, n.spans());
                        n
                    });
                } else {
                    let pts: Option<Vec<SurfPt>> = on.iter().map(|&q| w.go(q).map(|p| SurfPt { tri: p.tri + first, ..p })).collect();
                    match pts {
                        Some(pts) => {
                            let mut n = Curve { pts, ..c.clone() };
                            for (h, &q) in n.handles.iter_mut().zip(&on) {
                                h.set = h.set.map(|(a, b)| (w.turn(q, a), w.turn(q, b)));
                            }
                            take = Some(n);
                            moved = true;
                            own += 1;
                        }
                        None => lost += 1,
                    }
                }
            }
            now.push(take.as_ref().map(|_| out.len()));
            if let Some(n) = take {
                out.push(n);
                mine.push(moved);
            }
        }
        for (key, c) in &new.seams {
            // a seam that was there before and is not now was taken out or changed here
            if was.is_none_or(|(f, _)| f.seams.iter().all(|o| o.0 != *key)) {
                out.push(moved_in(c));
                mine.push(false);
            }
        }
        self.cs.curves = out;
        (now, mine, lost, own)
    }

    /// Put on the new pieces what was changed on the ones they replace: name, fabric, side,
    /// grain, and the place on the fabric. `first`: the polygons of the model before them.
    #[allow(clippy::too_many_arguments)]
    fn merge_pieces(&mut self, gone: &[Gone], old_mesh: &Mesh, old_fabrics: &[Fabric], was: &Fit, new: &Fit, way: &Way, first: usize, joined: &[usize]) {
        let is_new = |app: &App, i: usize| -> Option<usize> {
            let t = *app.islands[i].tris.first()?;
            new.piece_of(app.cs.poly_base[app.mesh.tri_poly[t]].checked_sub(first)?)
        };
        let piece: Vec<Option<usize>> = (0..self.islands.len()).map(|i| is_new(self, i)).collect();
        // which old piece covers most of each new one
        let s = self.cut_surf();
        let mut votes: Vec<HashMap<usize, usize>> = vec![HashMap::new(); self.islands.len()];
        for (gi, g) in gone.iter().enumerate() {
            for &t in g.isl.tris.iter().step_by((g.isl.tris.len() / 64).max(1)) {
                let c = old_mesh.tris[t].iter().fold([0.0; 3], |c, &v| mesh::add(c, mesh::scale(old_mesh.pos[v], 1.0 / 3.0)));
                let Some(p) = way.go(c) else { continue };
                let hit = s.closest(way.to.pt(&p));
                if let Some(v) = self.tri_island.get(hit.tri).and_then(|x| votes.get_mut(x.0)) {
                    *v.entry(gi).or_default() += 1;
                }
            }
        }
        let count = |l: &mut dyn Iterator<Item = Option<usize>>| l.flatten().fold(HashMap::<usize, usize>::new(), |mut m, k| (*m.entry(k).or_default() += 1, m).1);
        let (parts_old, parts_new) = (count(&mut gone.iter().map(|g| g.k)), count(&mut piece.iter().copied()));

        // a fabric whose pieces are as they came is laid out as Ferret Fit has it now
        let mut touched: Vec<bool> = (0..self.fabrics.len()).map(|k| joined.contains(&k)).collect();
        // fabrics that became part of another one, but were changed here: they stay
        let stays: Vec<bool> = old_fabrics
            .iter()
            .zip(&self.fabrics)
            .map(|(o, f)| f.fit == o.fit && new.fabrics.iter().all(|n| n.fit != f.fit) && was.fabrics.iter().any(|b| b.fit == o.fit && (&b.name, b.color) != (&o.name, o.color)))
            .collect();
        let old_lies: Vec<Option<&Lies>> = gone.iter().map(|g| g.k.filter(|k| parts_old[k] == 1).and_then(|k| was.pieces[k].lies.as_ref())).collect();
        for (g, l) in gone.iter().zip(&old_lies) {
            let as_it_came = l.is_some_and(|l| near(g.at, l.at, 0.05) && same_angle(g.isl.angle, l.angle) && g.isl.mirror == l.mirror) && !g.isl.pin;
            if let Some(t) = touched.get_mut(g.isl.fabric).filter(|_| !as_it_came) {
                *t = true;
            }
        }

        let mut order: Vec<usize> = (0..self.islands.len()).filter(|&i| piece[i].is_some()).collect();
        order.sort_by(|&a, &b| self.islands[b].area3d.total_cmp(&self.islands[a].area3d));
        let mut used = vec![false; gone.len()];
        let mut from: Vec<Option<usize>> = vec![None; self.islands.len()];
        for &i in &order {
            let nk = piece[i].unwrap_or(0);
            let mut n = self.islands[i].clone();
            let whole = parts_new[&nk] == 1;
            let Some((&gi, _)) = votes[i].iter().max_by_key(|x| (x.1, std::cmp::Reverse(x.0))) else {
                touched[n.fabric] |= !whole;
                continue;
            };
            let g = &gone[gi].isl;
            let l = gone[gi].k.and_then(|k| was.pieces[k].lies.as_ref());
            let lies = new.pieces[nk].lies.as_ref();
            let lead = !std::mem::replace(&mut used[gi], true);
            let came = n.fabric;
            if l.is_none_or(|l| g.name != l.name) {
                n.name = if lead { g.name.clone() } else { String::new() };
            }
            if l.is_none_or(|l| old_fabrics.get(g.fabric).is_none_or(|f| f.fit != l.fabric)) || stays.get(g.fabric) == Some(&true) {
                n.fabric = g.fabric;
            }
            let flipped = l.is_some_and(|l| l.mirror != g.mirror);
            if n.mirror != lies.filter(|_| l.is_some()).map_or(g.mirror, |x| x.mirror != flipped) {
                Self::flip_piece(&mut n);
            }
            // the direction it came with follows; one that was set here runs the same way on
            // the new model
            let side = if flipped { -1.0 } else { 1.0 };
            let kept_dir = l.is_some_and(|l| same_dir(g.dir, l.dir.map(|d| d * side)) && g.grain3 == l.grain3);
            if !kept_dir {
                (n.dir, n.grain3, n.grain_at) = (None, None, None);
                if g.dir.is_some() {
                    if let Some((mut d, run, at)) = Self::carry_grain(g, old_mesh, &n, &self.mesh, way) {
                        // an angle that was typed stays that number on a piece of about the same shape
                        let off = g.dir.map_or(180.0, |o| ((d - o + 180.0).rem_euclid(360.0) - 180.0).abs());
                        if whole && g.grain3.is_none() && off < 15.0 {
                            d = g.dir.unwrap_or(d);
                        }
                        n.dir = Some(d);
                        (n.grain3, n.grain_at) = (g.grain3.map(|_| run), g.grain_at.map(|_| at));
                        n.angle = d.to_radians();
                    }
                } else if whole {
                    n.angle = g.angle;
                }
            } else if let Some(l) = l.filter(|l| whole && !same_angle(g.angle, l.angle * side)) {
                // turned by hand
                n.angle += g.angle - l.angle * side;
            }
            (n.grain, n.pin) = (g.grain, g.pin);
            let (fabric, changed) = (n.fabric, !whole || n.fabric != came || flipped || !kept_dir || g.pin);
            self.islands[i] = n;
            touched[fabric] |= changed;
            from[i] = Some(gi);
        }
        for (i, isl) in self.islands.iter().enumerate() {
            touched[isl.fabric] |= piece[i].is_none();
        }

        // ---- places on the fabric
        self.sync_fabrics();
        let mut fresh = vec![false; self.islands.len()];
        let mut settle = Vec::new();
        let mut placed = vec![false; gone.len()];
        for &i in &order {
            let k = self.islands[i].fabric;
            if !touched[k] {
                continue;
            }
            let Some(gi) = from[i].filter(|&gi| gone[gi].isl.fabric == k && !std::mem::replace(&mut placed[gi], true)) else {
                fresh[i] = true;
                continue;
            };
            let (g, to) = (&gone[gi], self.canvases.get(k).map_or([0.0; 2], |c| [c.x0, c.y0]));
            let isl = &mut self.islands[i];
            let m = middle(isl);
            isl.offset = [isl.offset[0] + to[0] + g.at[0] - m[0], isl.offset[1] + to[1] + g.at[1] - m[1]];
            let same = isl.uv.len() == g.isl.uv.len() && same_angle(isl.angle, g.isl.angle) && isl.uv.iter().zip(&g.isl.uv).all(|(a, b)| near(*a, *b, 1e-6));
            if same {
                isl.paper = g.isl.paper;
            } else if !isl.pin {
                settle.push(i);
            }
        }
        // (this also makes a fabric longer where that is needed)
        self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, Some(&fresh));
        self.settle_pieces(settle);
    }

    /// Pieces that changed their shape move to the nearest free place; the others stay.
    pub(super) fn settle_pieces(&mut self, settle: Vec<usize>) {
        for &i in &settle {
            pattern::settle_piece(&mut self.islands, &self.fabric, &self.canvases, i);
        }
        // no room left on that fabric: it is made longer
        let (over, out) = pattern::check_layout(&self.islands, &self.fabric, &self.canvases);
        let mut tight = vec![false; self.islands.len()];
        for i in settle.into_iter().filter(|i| out.contains(i) || over.iter().any(|o| o.0 == *i || o.1 == *i)) {
            // of two that overlap one can stay
            tight[i] = !over.iter().any(|o| (o.0 == i && tight[o.1]) || (o.1 == i && tight[o.0])) || out.contains(&i);
        }
        if tight.contains(&true) {
            self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, Some(&tight));
        }
    }

    /// How the grain of an old piece runs on the new one: its direction on the fabric, and the
    /// direction and the place on the model.
    fn carry_grain(g: &Island, old: &Mesh, n: &Island, mesh: &Mesh, way: &Way) -> Option<(f64, V3, V3)> {
        let (lt, w) = g.spot(old, g.grain_at)?;
        let at = g.on_model(old, lt, w);
        let run = mesh::norm(g.grain3.or_else(|| g.up_on(old, lt))?);
        let to = way.to.pt(&way.go(at)?);
        let run = mesh::norm(way.turn(at, mesh::scale(run, 2.0)));
        // measured in the same way on both: what it turned by
        let from = g.angle_for_grain(old, mesh::norm(g.grain3.or_else(|| g.up_on(old, lt))?), Some(at))?;
        let d = (g.dir? + n.angle_for_grain(mesh, run, Some(to))? - from).rem_euclid(360.0);
        // the same as it was, but for rounding
        let d = g.dir.filter(|o| ((d - o + 180.0).rem_euclid(360.0) - 180.0).abs() < 0.05).unwrap_or(d);
        Some((d, run, to))
    }
}

/// For each new fabric the one of the version before that it goes on from. That is the one with its
/// key; but Ferret Fit had no fur palette once, and sent a fabric for every part. A fur goes on
/// from the one that most of its pieces were cut from.
fn followed<'a>(new: &[Fabric], now: &Fit, was: Option<&'a Fit>) -> Vec<Option<&'a Fabric>> {
    let Some(was) = was else { return vec![None; new.len()] };
    let on: HashMap<&str, &str> = now.pieces.iter().filter_map(|p| Some((p.key.as_str(), p.lies.as_ref()?.fabric.as_str()))).collect();
    let mut taken: Vec<&str> = Vec::new();
    new.iter()
        .map(|n| {
            if let Some(b) = was.fabrics.iter().find(|b| b.fit == n.fit) {
                return Some(b);
            }
            let from = |b: &Fabric| was.pieces.iter().filter(|p| p.lies.as_ref().is_some_and(|l| l.fabric == b.fit) && on.get(p.key.as_str()) == Some(&n.fit.as_str())).map(|p| p.count).sum::<usize>();
            let b = was.fabrics.iter().filter(|b| fit::is_fur(&n.fit) && !fit::is_fur(&b.fit) && !taken.contains(&b.fit.as_str()) && new.iter().all(|n| n.fit != b.fit)).map(|b| (from(b), b)).filter(|b| b.0 > 0).reduce(|a, b| if b.0 > a.0 { b } else { a })?.1;
            taken.push(&b.fit);
            Some(b)
        })
        .collect()
}

/// A piece of the version before.
struct Gone {
    /// the piece Ferret Fit had made there
    k: Option<usize>,
    /// its middle, from the corner of its fabric
    at: V2,
    isl: Island,
}

#[cfg(test)]
#[path = "avatar_tests.rs"]
mod tests;
