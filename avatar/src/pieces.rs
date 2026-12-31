//! What the filling will be, in the window: the parts to print as a picture to turn, and the
//! sheets of flat pieces, small in the panel and large with every mark.

use crate::app::FitApp;
use crate::foam::{Solid, colored};
use crate::geom::*;
use crate::project::{Cuts, ROLL, Yardage};
use crate::render::{self, Camera, DrawMesh, SOLID, Scene};
use crate::suit::Make;
use crate::theme::{len_text, note, pills};
use eframe::egui;
use egui::{Align2, Color32, FontId, RichText, Stroke, Vec2};

/// What the mouse points at in the picture of the pieces or in the list of steps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hot {
    pub piece: Option<usize>,
    pub join: Option<usize>,
}

/// The preview that is on show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Padding,
    /// the lining as flat pieces, and as shells to print
    Liner,
    Shells,
}

/// A picture of parts that can be turned.
pub struct Turntable {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    tex: Option<egui::TextureHandle>,
    key: String,
}

impl Default for Turntable {
    fn default() -> Self {
        Turntable { yaw: 0.55, pitch: 0.12, zoom: 1.0, tex: None, key: String::new() }
    }
}

impl Turntable {
    /// Draw the parts that would be exported, each in a tone of its own. `hot` = name of a part to
    /// point out.
    fn show(&mut self, ui: &mut egui::Ui, parts: &[Solid], size: Vec2, hot: Option<&str>, stamp: String) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let d = resp.drag_delta();
        let moving = resp.dragged() && d != Vec2::ZERO;
        self.yaw -= d.x * 0.01;
        self.pitch = (self.pitch + d.y * 0.008).clamp(-1.3, 1.45);
        let ppp = ui.ctx().pixels_per_point();
        let (w, h) = ((size.x * ppp).round().max(16.0) as usize, (size.y * ppp).round().max(16.0) as usize);
        let key = format!("{stamp} {w}x{h} {} {} {} {hot:?} {}", self.yaw, self.pitch, self.zoom, resp.dragged());
        if key != self.key {
            self.key = key;
            let (lo, hi) = parts.iter().flat_map(|s| &s.mesh.pos).fold((v3(1e9, 1e9, 1e9), v3(-1e9, -1e9, -1e9)), |(a, b), p| (v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)), v3(b.x.max(p.x), b.y.max(p.y), b.z.max(p.z))));
            let mid = (lo + hi) * 0.5;
            let fov = 0.5f32;
            // from every side it stays inside the picture
            let (wide, high) = ((hi.x - lo.x).hypot(hi.z - lo.z) * 0.5, (hi.y - lo.y) * 0.5);
            let half = (fov * 0.5).tan();
            let dist = ((high * self.pitch.cos() + wide * self.pitch.sin().abs()) / half).max(wide / half * size.y / size.x) * 1.06 + wide * 0.7;
            let mesh = colored(parts, hot);
            let cam = Camera { yaw: self.yaw, pitch: self.pitch, dist: dist / self.zoom, target: mid, fov, clip: crate::render::FAR, close: crate::render::FAR };
            let img = render::render(w, h, if moving { 1 } else { 2 }, &cam, &Scene { meshes: vec![DrawMesh { mesh: &mesh, cloth: false, shininess: 0.05, cover: SOLID, behind: 0.0 }], lines: vec![], strands: &[], back: render::VIEW });
            match &mut self.tex {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.tex = Some(ui.ctx().load_texture("parts", img, egui::TextureOptions::LINEAR)),
            }
        }
        if let Some(t) = &self.tex {
            ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        resp
    }
}

const INK: Color32 = Color32::from_rgb(0x20, 0x1a, 0x10);

fn ink(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A white letter on a round patch of the join's color.
pub fn tag(paint: &egui::Painter, at: egui::Pos2, letter: &str, color: [u8; 3], r: f32) {
    paint.circle(at, r, ink(color), Stroke::new(1.0, Color32::from_white_alpha(200)));
    paint.text(at, Align2::CENTER_CENTER, letter, FontId::proportional(r * if letter.len() > 1 { 1.15 } else { 1.5 }), Color32::WHITE);
}

/// The pieces from the outside, the way they are on the drawing, `k` pixels for a cm. Gives the
/// piece under the mouse.
fn draw(ui: &mut egui::Ui, p: &Cuts, y: &Yardage, k: f32, hot: Hot, inch: bool) -> (egui::Response, Option<usize>) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ROLL, (y.metres * 100.0).max(20.0)) * k, egui::Sense::click());
    let paint = ui.painter_at(r);
    let c = y.color.map(|v| (v * 255.0) as u8);
    paint.rect_filled(r, 3.0, ink(c));
    let (g, flats, work) = (&p.garments[0], &p.flats[0], &p.assembly);
    let mut over = None;
    for l in &y.pieces {
        let Some(f) = &flats[l.panel] else { continue };
        let at = |q: [f64; 2]| {
            let (x, d) = l.place(q);
            r.min + Vec2::new(x, d) * k
        };
        let edge = y.lay.allowance;
        let here = egui::Rect::from_min_size(r.min + Vec2::new(l.at.0 - edge, l.at.1 - edge) * k, Vec2::new(l.size.0 + 2.0 * edge, l.size.1 + 2.0 * edge) * k);
        if !ui.is_rect_visible(here) {
            continue;
        }
        let rim = f.cut_line(0.0);
        let on = resp.hover_pos().is_some_and(|m| crate::marks::within(&rim, l.back((m.x - r.min.x) / k, (m.y - r.min.y) / k)));
        if on {
            over = Some(l.panel);
        }
        let bold = on || hot.piece == Some(l.panel);
        let stroke = Stroke::new(if bold { 2.5 } else { 1.0 }, INK);
        if edge > 0.0 {
            paint.add(egui::Shape::closed_line(f.cut_line(edge).into_iter().map(at).collect(), stroke));
            let mut sew: Vec<egui::Pos2> = rim.iter().map(|&q| at(q)).collect();
            sew.push(sew[0]);
            paint.extend(egui::Shape::dashed_line(&sew, Stroke::new(1.0, INK.gamma_multiply(0.6)), 4.0, 3.0));
        } else {
            paint.add(egui::Shape::closed_line(rim.iter().map(|&q| at(q)).collect(), stroke));
        }

        let name = &g.panels[l.panel].name;
        let font = (k * 2.4).clamp(9.0, 16.0);
        if l.size.0 * k > name.len() as f32 * font * 0.5 + if k < 4.5 { 64.0 } else { 0.0 } || !work.joins.iter().any(|j| j.panels.contains(&l.panel)) {
            if let Some(q) = work.names.get(l.panel) {
                paint.text(at(*q), Align2::CENTER_CENTER, name, FontId::proportional(font), INK);
            }
        }
        for (i, j) in work.joins.iter().enumerate().filter(|(_, j)| j.panels.contains(&l.panel)) {
            for e in (0..2).filter(|&e| j.panels[e] == l.panel) {
                let near = hot.join == Some(i);
                let way = |s: &crate::marks::Spot| (at([s.at[0] + s.inward[0], s.at[1] + s.inward[1]]) - at(s.at)) / k;
                for (m, s) in j.marks.iter().map(|m| m[e]).enumerate() {
                    let step = |by: f32| at(s.at) + way(&s) * by;
                    paint.line_segment([at(s.at), step(if near { 14.0 } else { (0.8 * k).max(3.0) })], Stroke::new(if near { 3.0 } else { 1.5 }, ink(j.color)));
                    if k >= 4.5 {
                        // beside the piece where the drawing has it there, too
                        let inside = (s.text[0] - s.at[0]) * s.inward[0] + (s.text[1] - s.at[1]) * s.inward[1] > 0.0;
                        let to = if !inside { step(-(0.9 * k).max(9.0)) } else if k < 9.0 { step((0.8 * k).max(3.0) + 9.0) } else { at(s.text) };
                        paint.text(to, Align2::CENTER_CENTER, format!("{}{}", j.letter, m + 1), FontId::proportional((0.8 * k).max(9.5)), ink(j.color));
                    }
                }
                let s = j.marks[j.marks.len() / 2][e];
                let size = (0.75 * k).max(6.5);
                let deep = size + (0.8 * k).max(3.0) + if k < 4.5 { 1.0 } else { 19.0 };
                let to = j.big[e].filter(|_| k >= 9.0).map_or_else(|| at(s.at) + way(&s) * deep, at);
                if k < 4.5 || j.big[e].is_some() {
                    tag(&paint, to, &j.letter, j.color, size);
                }
            }
        }
    }
    let resp = match over.and_then(|i| Some((i, flats[i].as_ref()?))) {
        Some((i, f)) => resp.on_hover_text(format!("{}\n{} by {}", g.panels[i].name, len_text(f.size.0, inch), len_text(f.size.1, inch))),
        None => resp,
    };
    (resp, over)
}

impl FitApp {
    /// What the mouse points at, in the small or the large picture.
    pub fn pointed(&self) -> Hot {
        if self.showing() != Shown::Padding {
            return Hot::default();
        }
        Hot { piece: self.hot_piece.or(self.hot.piece), join: self.hot.join }
    }

    /// The preview that is on show, of those there are.
    pub fn showing(&self) -> Shown {
        let p = &self.built.padding;
        match self.shown {
            Shown::Liner if !p.liner.garments.is_empty() => Shown::Liner,
            Shown::Shells if !p.shells.is_empty() => Shown::Shells,
            _ => Shown::Padding,
        }
    }

    /// The small preview in the panel. A click shows it large.
    pub fn preview(&mut self, ui: &mut egui::Ui) {
        let now = self.showing();
        let p = &self.built.padding;
        if !p.liner.garments.is_empty() {
            let print = self.built.st.suit.filling.make == Make::Print;
            let mut all = vec![(Shown::Padding, "Padding", if print { "The parts to print" } else { "The foam pieces" }), (Shown::Liner, "Liner, fabric", "The lining as pieces to cut from fabric")];
            if !p.shells.is_empty() {
                all.push((Shown::Shells, "Liner, printed", "The lining as thin shells to print"));
            }
            self.shown = now;
            pills(ui, &mut self.shown, &all);
        }
        let width = ui.available_width();
        let hot = self.hot_part.clone();
        let stamp = format!("{now:?} {}", self.stamp());
        let parts = match now {
            Shown::Padding if p.foam.garments.is_empty() => &p.solids,
            Shown::Shells => &p.shells,
            _ => {
                let c = if now == Shown::Liner { &p.liner } else { &p.foam };
                let Some(y) = c.yardage.first() else { return };
                let k = (width / ROLL).min(520.0 / (y.metres * 100.0));
                let (resp, over) = draw(ui, c, y, k, self.hot, self.inch);
                self.hot_piece = over.filter(|_| now == Shown::Padding);
                if resp.on_hover_cursor(egui::CursorIcon::ZoomIn).clicked() {
                    self.pieces_open = true;
                }
                return;
            }
        };
        if self.small_view.show(ui, parts, Vec2::new(width, 330.0), hot.as_deref(), stamp).on_hover_cursor(egui::CursorIcon::Grab).clicked() {
            self.pieces_open = true;
        }
    }

    /// The preview in a window of its own: parts to turn, or the sheet with all marks and the
    /// steps beside it.
    pub fn pieces_window(&mut self, ctx: &egui::Context) {
        let now = self.showing();
        let p = &self.built.padding;
        let mut hot = Hot::default();
        let flat = match now {
            Shown::Padding => Some(&p.foam),
            Shown::Liner => Some(&p.liner),
            Shown::Shells => None,
        }
        .filter(|c| !c.garments.is_empty() && !c.assembly.names.is_empty());
        let parts = if now == Shown::Shells { &p.shells } else { &p.solids };
        // while something changes, the pieces of a foam filling are not there for a moment
        let waiting = self.built.draft || now == Shown::Padding && self.built.st.suit.filling.make == Make::Foam;
        if !self.pieces_open || parts.is_empty() || (flat.is_none() && waiting) {
            self.hot = hot;
            return;
        }
        let mut open = true;
        let room = ctx.content_rect().size();
        let title = match (now, flat.is_some()) {
            (Shown::Liner, _) => "Liner pieces",
            (Shown::Shells, _) => "Liner to print",
            (_, true) => "Foam pieces",
            _ => "Parts to print",
        };
        let stamp = format!("{now:?} {}", self.stamp());
        egui::Window::new(title).id(egui::Id::unique("pieces")).open(&mut open).default_pos([30.0, 50.0]).default_size([(room.x * 0.72).min(1150.0), (room.y * 0.78).min(860.0)]).show(ctx, |ui| {
            let Some((c, y)) = flat.and_then(|c| Some((c, c.yardage.first()?))) else {
                note(ui, "Drag to turn, scroll to zoom. Every part is a closed mesh of its own, just as it will be in the files.");
                let resp = self.large_view.show(ui, parts, ui.available_size().max(Vec2::splat(200.0)), None, stamp);
                let scroll = ui.input(|i| i.smooth_scroll_delta().y);
                if resp.hovered() && scroll != 0.0 {
                    self.large_view.zoom = (self.large_view.zoom * (scroll * 0.0015).exp()).clamp(0.5, 8.0);
                }
                return;
            };
            let sew = now == Shown::Liner;
            egui::Panel::right("steps").default_size(330.0).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    note(ui, format!("{} edges with the same letter together, mark on mark: A1 on A1, A2 on A2. The letters are in the order of the work. Point at a step to see where it is.", if sew { "Sew" } else { "Glue" }));
                    for (part, steps) in c.assembly.steps(&c.garments[0], sew, |cm| len_text(cm, self.inch)) {
                        ui.add_space(4.0);
                        ui.label(RichText::new(part).strong());
                        for t in steps {
                            let join = t.split_once(": ").and_then(|(l, t)| Some((c.assembly.joins.iter().position(|j| j.letter == l)?, t)));
                            let Some((i, t)) = join else {
                                ui.label(RichText::new(t).small());
                                continue;
                            };
                            let j = &c.assembly.joins[i];
                            let row = ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                                tag(ui.painter(), r.center(), &j.letter, j.color, 9.0);
                                ui.add(egui::Label::new(RichText::new(t).small()).wrap());
                            });
                            if ui.rect_contains_pointer(row.response.rect) {
                                hot.join = Some(i);
                            }
                        }
                    }
                });
            });
            egui::CentralPanel::no_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Zoom");
                    ui.add(egui::Slider::new(&mut self.pieces_zoom, 2.0..=16.0).show_value(false));
                });
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    hot.piece = draw(ui, c, y, self.pieces_zoom, self.hot, self.inch).1;
                });
            });
        });
        self.pieces_open = open;
        if hot != self.hot {
            // the 3D view behind it shows the same place
            self.hot = hot;
            ctx.request_repaint();
        }
    }
}
