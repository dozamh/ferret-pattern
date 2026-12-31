//! The two editors (3D viewport and pattern), popup menus and the --screenshot capture.

use super::*;
use crate::drawn::Tag;
use crate::view3d;
use egui::{Align2, FontId, Shape, StrokeKind};

/// Pixels from the center line within which the Grain tool snaps to it.
const GRAIN_NEAR: f32 = 16.0;

type Proj = Vec<Option<(Pos2, f64)>>;

/// An angle as it is read out: 0 to 359, never "-0" or "360".
fn whole_deg(d: f64) -> i64 {
    (d.round() as i64).rem_euclid(360)
}

impl App {
    pub(super) fn editors(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        let (r3, r2, div) = match self.maximized {
            Some(Area::View3D) => (Some(full), None, None),
            Some(Area::Pattern) => (None, Some(full), None),
            _ => {
                let x = full.left() + full.width() * self.split;
                (
                    Some(Rect::from_min_max(full.min, Pos2::new(x - 2.0, full.bottom()))),
                    Some(Rect::from_min_max(Pos2::new(x + 2.0, full.top()), full.max)),
                    Some(Rect::from_min_max(Pos2::new(x - 2.0, full.top()), Pos2::new(x + 2.0, full.bottom()))),
                )
            }
        };
        self.hover_area = Area::Other;
        self.hover_piece = None;
        if let Some(d) = div {
            let resp = ui.interact(d, ui.scope_id().with("divider"), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.dragged() {
                if let Some(p) = resp.interact_pointer_pos() {
                    self.split = ((p.x - full.left()) / full.width()).clamp(0.2, 0.8);
                }
            }
        }
        if let Some(r) = r3 {
            self.view3d(ui, r);
        }
        if let Some(r) = r2 {
            self.view2d(ui, r);
        }
    }

    fn editor_header(&mut self, ui: &mut egui::Ui, r: Rect, which: Area) -> Rect {
        let hr = Rect::from_min_size(r.min, Vec2::new(r.width(), 28.0));
        ui.painter().rect_filled(hr, 0, C_HEADER);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(hr.shrink2(Vec2::new(6.0, 2.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        match which {
            Area::View3D => {
                if hr.width() < 500.0 {
                    // on a small screen the two groups of buttons would lie over each other
                    child.spacing_mut().item_spacing.x = 3.0;
                    child.spacing_mut().button_padding.x = 4.0;
                }
                child.toggle_value(&mut self.show_grain3d, "⇡ Grain").on_hover_text("Arrows on the pieces whose grain you set with the Grain tool");
                child.toggle_value(&mut self.show_letters3d, "A Letters").on_hover_text("Show the seam letters on the model");
                if child.toggle_value(&mut self.show_seams, "┄ Seams").on_hover_text("Off: normal and relief seams are hidden, only the lines tagged as Marking stay").changed() {
                    self.hide_pick();
                }
                child.toggle_value(&mut self.show_fur, "≋ Fur").on_hover_text("Preview the pile of furry fabrics (set the pile length in each fabric's card)");
                child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut self.shade3, Shade3::Stretch, "Stretch").on_hover_text("How much each part of the fabric is stretched or squeezed");
                    ui.selectable_value(&mut self.shade3, Shade3::Pieces, "Colours").on_hover_text("Each piece in its fabric colour");
                    ui.selectable_value(&mut self.shade3, Shade3::Random, "Pieces").on_hover_text("Every seam piece in its own random colour");
                    ui.selectable_value(&mut self.shade3, Shade3::Solid, "Solid").on_hover_text("The model with no colours");
                });
            }
            _ => {
                child.label(egui::RichText::new(format!("Real Space · grid {}", if self.unit == Unit::In { "1 in" } else { "1 cm" })).weak());
                child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut self.shade2, Shade2::Stretch, "Stretch");
                    ui.selectable_value(&mut self.shade2, Shade2::Pieces, "Colours");
                    ui.checkbox(&mut self.show_allowance, "Allowance");
                });
            }
        }
        Rect::from_min_max(Pos2::new(r.left(), hr.bottom()), r.max)
    }

    // ------------------------------------------------------------ 3D

    fn project_all(&self, rect: Rect) -> (view3d::Basis, Proj, Vec<bool>) {
        let basis = self.cam.basis();
        let proj: Proj = self.mesh.pos.iter().map(|&p| self.cam.project(&basis, rect, p)).collect();
        let m = &self.mesh;
        let front = (0..m.tris.len())
            .map(|t| {
                let c = m.pos[m.tris[t][0]];
                let view = if self.cam.ortho { mesh::scale(basis.f, -1.0) } else { mesh::sub(basis.eye, c) };
                mesh::dot(m.tri_normal[t], view) > 0.0
            })
            .collect();
        (basis, proj, front)
    }

    /// Nearest triangle under a screen point.
    fn tri_at(&self, proj: &Proj, p: Pos2) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for (t, tri) in self.mesh.tris.iter().enumerate() {
            if let (Some(a), Some(b), Some(c)) = (proj[tri[0]], proj[tri[1]], proj[tri[2]]) {
                if let Some(w) = view3d::in_tri(p, a.0, b.0, c.0) {
                    let z = a.1 * w[0] as f64 + b.1 * w[1] as f64 + c.1 * w[2] as f64;
                    if best.map(|b| z < b.0).unwrap_or(true) {
                        best = Some((z, t));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    fn piece_of_tri(&self, t: usize) -> Option<usize> {
        let (ii, _) = self.tri_island.get(t).copied()?;
        if ii == usize::MAX {
            None
        } else {
            Some(ii)
        }
    }

    fn view3d(&mut self, ui: &mut egui::Ui, outer: Rect) {
        let rect = self.editor_header(ui, outer, Area::View3D);
        let id = ui.scope_id().with("view3d");
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let mut bg = egui::Mesh::default();
        bg.colored_vertex(rect.left_top(), C_VIEW_TOP);
        bg.colored_vertex(rect.right_top(), C_VIEW_TOP);
        bg.colored_vertex(rect.right_bottom(), C_VIEW_BOT);
        bg.colored_vertex(rect.left_bottom(), C_VIEW_BOT);
        bg.add_triangle(0, 1, 2);
        bg.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(bg));

        let pointer = ui.input(|i| i.pointer.hover_pos());
        let hovered = pointer.map(|p| rect.contains(p)).unwrap_or(false);
        if hovered || resp.dragged() {
            self.hover_area = Area::View3D;
        }

        let gizmo_c = Pos2::new(rect.right() - 62.0, rect.top() + 66.0);
        let gizmo_r = 48.0f32;
        let pan_btn = Pos2::new(gizmo_c.x, gizmo_c.y + gizmo_r + 26.0);
        let zoom_btn = Pos2::new(gizmo_c.x, pan_btn.y + 34.0);
        let giz = self.show_nav_gizmo;
        let panel = self.panel_rect;
        let on_widget = |p: Pos2| giz && (p.distance(gizmo_c) <= gizmo_r || p.distance(pan_btn) <= 14.0 || p.distance(zoom_btn) <= 14.0) || panel.contains(p);

        let (mods, scroll, zoom_d, mmb_down, lmb_down, rmb_down, delta, press_origin) = ui.input(|i| {
            (
                i.modifiers,
                i.smooth_scroll_delta,
                i.zoom_delta(),
                i.pointer.middle_down(),
                i.pointer.primary_down(),
                i.pointer.secondary_down(),
                i.pointer.delta(),
                i.pointer.press_origin(),
            )
        });
        if hovered && self.modal.is_none() {
            if scroll.y != 0.0 {
                self.cam.zoom(1.2f64.powf(scroll.y as f64 / 50.0));
            }
            if zoom_d != 1.0 {
                self.cam.zoom(zoom_d as f64);
            }
        }
        if resp.drag_started() {
            let origin = press_origin.unwrap_or(rect.center());
            let mmb_like = mmb_down || (mods.alt && lmb_down);
            // left drag on empty space: orbit (on the model: selection box) · right drag: pan
            let (_, proj0, _) = self.project_all(rect);
            let on_mesh = self.tri_at(&proj0, origin).is_some();
            let near_line = self.drawing.is_none()
                && (self.tip_at(rect, origin).is_some()
                    || self.point_at(rect, origin).is_some()
                    || (self.tool == Tool::Select && self.curve_at(rect, origin).is_some())
                    || (self.is_draw_tool() && (self.draw_mode == DrawMode::Around || self.target(rect, origin, None, !mods.command).is_some())));
            let nav = |mods: egui::Modifiers| {
                if mods.shift {
                    Drag3::Pan
                } else if mods.command {
                    Drag3::Zoom
                } else {
                    Drag3::Orbit
                }
            };
            self.drag3 = if giz && origin.distance(gizmo_c) <= gizmo_r && lmb_down {
                Drag3::Gizmo
            } else if giz && origin.distance(pan_btn) <= 14.0 && lmb_down {
                Drag3::Pan
            } else if giz && origin.distance(zoom_btn) <= 14.0 && lmb_down {
                Drag3::Zoom
            } else if mmb_like || (lmb_down && !on_mesh && !near_line) {
                nav(mods)
            } else if rmb_down {
                Drag3::Pan
            } else if lmb_down && (self.drawing.is_some() || self.tool == Tool::Point) {
                nav(mods)
            } else if let Some(g) = Some(()).filter(|_| lmb_down).and_then(|_| self.grab(rect, origin)) {
                g
            } else if lmb_down && self.is_draw_tool() {
                match self.draw_mode {
                    DrawMode::Around => Drag3::Around { from: origin },
                    _ => {
                        self.sel_curve = None;
                        self.sel_point = None;
                        self.stroke_add(rect, origin, !mods.command, mods.shift);
                        Drag3::Stroke
                    }
                }
            } else if lmb_down && self.tool == Tool::Grain {
                match self.tri_at(&proj0, origin) {
                    Some(t) if self.piece_of_tri(t).is_some() => Drag3::Grain { tri: t, from: origin },
                    _ => {
                        self.message = "Unwrap first (U), then drag on a piece to set its grain".into();
                        Drag3::None
                    }
                }
            } else if lmb_down {
                Drag3::Box(origin)
            } else {
                Drag3::None
            };
        }
        if resp.dragged() {
            match self.drag3 {
                Drag3::Orbit | Drag3::Gizmo => self.cam.orbit(delta.x, delta.y),
                Drag3::Pan => self.cam.pan(rect, delta.x, delta.y),
                Drag3::Zoom => self.cam.zoom(1.0 + (-delta.y as f64) * 0.01),
                _ => {}
            }
        }
        let navigating = matches!(self.drag3, Drag3::Orbit | Drag3::Pan | Drag3::Zoom | Drag3::Gizmo) && resp.dragged();
        if navigating {
            ui.ctx().set_cursor_icon(egui::CursorIcon::AllScroll);
        }

        let (basis, proj, front) = self.project_all(rect);

        if self.tool == Tool::Point && hovered {
            self.probe = pointer.filter(|p| !navigating && !on_widget(*p)).and_then(|p| self.probe_3d(rect, p));
        }

        // hover
        self.hover_curve = None;
        let mut hover_piece3 = None;
        if let Some(p) = pointer {
            if hovered && !navigating && !on_widget(p) && self.popup.is_none() && self.rename.is_none() && matches!(self.drag3, Drag3::None) {
                if self.tool == Tool::Select {
                    self.hover_curve = self.curve_at(rect, p);
                }
                let piece = self.tri_at(&proj, p).and_then(|t| self.piece_of_tri(t));
                self.hover_piece = piece;
                if self.tool == Tool::Select && self.hover_curve.is_none() && self.point_at(rect, p).is_none() {
                    hover_piece3 = piece;
                }
            }
        }

        if resp.clicked_by(egui::PointerButton::Primary) {
            if let Some(p) = pointer {
                if let Some(axis) = self.gizmo_hit(&basis, gizmo_c, gizmo_r, p).filter(|_| giz) {
                    let (yaw, pitch) = match axis {
                        0 => (90.0, 0.0),
                        1 => (-90.0, 0.0),
                        2 => (180.0, 0.0),
                        3 => (0.0, 0.0),
                        4 => (0.0, 90.0),
                        _ => (0.0, -90.0),
                    };
                    self.cam.set_view(yaw, pitch);
                } else if on_widget(p) {
                } else if self.tool == Tool::Point {
                    self.probe_set = self.probe_3d(rect, p);
                } else if self.is_draw_tool() {
                    // the second click of a double click only finishes the line
                    if !resp.double_clicked() {
                        self.pen_click(rect, p, mods);
                    }
                } else if self.tool == Tool::Select && self.tip_at(rect, p).is_none() {
                    self.sel_opening = None;
                    if let Some((ci, k)) = self.point_at(rect, p) {
                        self.sel_curve = Some(ci);
                        self.sel_point = Some(k);
                        self.message = "Point picked · drag it, or its blue handles, to reshape · Delete removes it".into();
                    } else if self.pick_line(rect, p, mods.shift) {
                    } else if let Some(o) = self.opening_at(rect, p) {
                        self.sel_curve = None;
                        self.sel_point = None;
                        self.sel_opening = Some(o);
                    } else {
                        self.sel_curve = None;
                        self.sel_point = None;
                        self.click_piece(hover_piece3, mods);
                    }
                }
            }
        }
        if resp.double_clicked() && !pointer.is_some_and(on_widget) {
            if self.is_draw_tool() {
                if self.drawing.is_some() {
                    self.finish_drawing(false);
                }
            } else if self.tool == Tool::Select {
                let p = pointer.unwrap_or_default();
                if self.point_at(rect, p).is_none() && !self.insert_point(rect, p) && hover_piece3.is_some() {
                    self.start_rename();
                }
            }
        }
        if resp.dragged() {
            if let Some(p) = pointer {
                match self.drag3 {
                    Drag3::Stroke => self.stroke_add(rect, p, !mods.command, mods.shift),
                    Drag3::EditPt { .. } | Drag3::EditHandle { .. } | Drag3::Pull { .. } => self.edit_step(rect, p, mods),
                    _ => {}
                }
            }
        }
        let mut box_rect = None;
        if let Drag3::Box(o) = self.drag3 {
            if let Some(p) = pointer {
                box_rect = Some(Rect::from_two_pos(o, p));
            }
        }
        if resp.drag_stopped() {
            match std::mem::replace(&mut self.drag3, Drag3::None) {
                Drag3::Box(o) => {
                    if let Some(p) = pointer {
                        self.box_select_3d(Rect::from_two_pos(o, p), &proj, &front, mods);
                    }
                }
                Drag3::Stroke => self.stroke_end(rect, pointer, !mods.command, mods.shift),
                Drag3::Around { from } => {
                    if let Some(p) = pointer {
                        self.around_end(rect, from, p, mods.shift);
                    }
                }
                d @ (Drag3::EditPt { .. } | Drag3::EditHandle { .. } | Drag3::Pull { .. }) => {
                    self.drag3 = d;
                    self.edit_end();
                }
                Drag3::Grain { tri, from } => {
                    if let Some(p) = pointer.filter(|p| p.distance(from) > 6.0) {
                        let line = self.grain_snap(rect, from, p, !mods.command);
                        let (a, b) = line.unwrap_or((from, p));
                        // the drag reads where it starts, on the center line when it snapped there
                        let (tri, a) = match self.tri_at(&proj, a).filter(|&t| self.piece_of_tri(t).is_some()) {
                            Some(t) => (t, a),
                            None => (tri, from),
                        };
                        if let Some((i, mut g)) = self.grain_from_drag(&proj, tri, a, a + (b - line.map_or(from, |l| l.0))) {
                            if line.is_some() {
                                // exactly along the center, not a hair to the side
                                g[self.sym_axis] = 0.0;
                                g = mesh::norm(g);
                            }
                            let at = self.surface_at(rect, a).map(|s| self.surf.pt(&s));
                            self.push_undo();
                            match self.set_piece_grain(i, g, at) {
                                Some(deg) => {
                                    let alone = self.islands.len() == 1;
                                    let both = self.mirror_grain(&[i]) > 0;
                                    self.message = format!(
                                        "{}: grain set{} ({:.0}° on the fabric){}",
                                        self.piece_label(i),
                                        if line.is_some() { " along the center line" } else { "" },
                                        deg.round().rem_euclid(360.0),
                                        if both { " · mirrored on the other side" } else if alone { " · the whole model is one piece: cut seams to give parts their own grain" } else { " · other pieces keep theirs" }
                                    );
                                }
                                None => self.message = "Could not read a direction from that drag: drag a bit longer across the piece".into(),
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // a drawn line may have cut the model this frame: project it again
        let (proj, front) = if proj.len() != self.mesh.pos.len() || front.len() != self.mesh.tris.len() {
            let (_, p, f) = self.project_all(rect);
            (p, f)
        } else {
            (proj, front)
        };
        let hover_piece3 = hover_piece3.filter(|&i| i < self.islands.len());
        self.draw_mesh(&painter, rect, &proj, &front, hover_piece3);
        self.draw_grain_arrows(&painter, rect);
        let over = pointer.filter(|&p| (hovered || resp.dragged()) && !on_widget(p) && self.popup.is_none());
        self.draw_curve_overlay(&painter, rect, over, mods);
        if let (Drag3::Grain { from, .. }, Some(p)) = (&self.drag3, pointer) {
            let line = self.grain_snap(rect, *from, p, !mods.command);
            let (from, p) = line.unwrap_or((*from, p));
            if p.distance(from) > 3.0 {
                let d = (p - from).normalized();
                let s = Vec2::new(-d.y, d.x);
                let st = Stroke::new(3.0, C_ACCENT);
                painter.line_segment([from, p], st);
                painter.line_segment([p, p - d * 14.0 + s * 8.0], st);
                painter.line_segment([p, p - d * 14.0 - s * 8.0], st);
                painter.circle_filled(from, 4.0, C_ACCENT);
                if line.is_some() {
                    let at = p + Vec2::new(12.0, -10.0);
                    painter.text(at + Vec2::splat(1.0), Align2::LEFT_BOTTOM, "center", FontId::proportional(12.0), Color32::BLACK);
                    painter.text(at, Align2::LEFT_BOTTOM, "center", FontId::proportional(12.0), Color32::WHITE);
                }
            }
        }
        if self.show_letters3d {
            self.draw_letters3d(&painter, &proj, &front);
        }
        self.paint_probe_3d(&painter, rect);
        if let Some(r) = box_rect {
            painter.rect_filled(r, 0, Color32::from_rgba_unmultiplied(255, 255, 255, 12));
            painter.rect_stroke(r, 0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
        }
        if self.mesh.polys.is_empty() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Open a model to start\nFile ▸ Open (OBJ, STL, FBX or a project), or drop a file here",
                FontId::proportional(15.0),
                Color32::from_gray(170),
            );
        }
        if giz {
            self.draw_gizmo(&painter, &basis, gizmo_c, gizmo_r, pan_btn, zoom_btn, pointer);
        }
        let vname = match (self.cam.yaw.round() as i64, self.cam.pitch.round() as i64) {
            (_, 90) => "Top",
            (_, -90) => "Bottom",
            (0, 0) => "Front",
            (180, 0) | (-180, 0) => "Back",
            (90, 0) => "Right",
            (-90, 0) => "Left",
            _ => "User",
        };
        painter.text(
            rect.left_top() + Vec2::new(10.0, 8.0),
            Align2::LEFT_TOP,
            format!("{} {}", vname, if self.cam.ortho { "Orthographic" } else { "Perspective" }),
            FontId::proportional(13.0),
            Color32::from_gray(220),
        );
        painter.text(
            rect.left_top() + Vec2::new(10.0, 26.0),
            Align2::LEFT_TOP,
            format!(
                "({}) {} · {}{}",
                self.surf.mesh.polys.len(),
                self.mesh.name,
                match self.tool {
                    Tool::Seam => match self.draw_mode {
                        _ if self.stretch_shown() => "Draw a relief seam (stretch is on show)",
                        DrawMode::Draw => "Draw a cut",
                        DrawMode::Straight => "Draw a straight cut",
                        DrawMode::Around => "Cut all the way around",
                    },
                    Tool::Point => "Point: the same place in both views",
                    Tool::Grain => "Grain tool: drag on a piece",
                    Tool::Select => "Select",
                },
                if self.sym_on { format!(" · Mirror {}", ["X", "Y", "Z"][self.sym_axis]) } else { String::new() }
            ),
            FontId::proportional(12.0),
            Color32::from_gray(170),
        );
        if let Some(p) = pointer.filter(|_| hovered && !navigating) {
            let tip = match hover_piece3 {
                _ if on_widget(p) || !matches!(self.drag3, Drag3::None) || self.tool != Tool::Select => None,
                Some(i) if self.opening_at(rect, p).is_none() => Some(self.piece_label(i)),
                _ => self.seam_tip(rect, p),
            };
            if let Some(t) = tip {
                painter.text(p + Vec2::new(14.0, -14.0), Align2::LEFT_BOTTOM, t, FontId::proportional(12.0), Color32::WHITE);
            }
        }
        if resp.secondary_clicked() && self.modal.is_none() {
            if self.drawing.is_some() {
                self.finish_drawing(false);
            } else if let Some(p) = pointer {
                self.menu_at(rect, p);
            }
        }
        self.curve_panel(ui, rect);
    }

    /// Lines that were just hidden are not picked any more.
    fn hide_pick(&mut self) {
        if self.sel_curve.and_then(|c| self.cs.curves.get(c)).is_some_and(|c| !self.shown(c)) {
            self.sel_curve = None;
            self.sel_point = None;
        }
        if !self.show_seams {
            self.sel_opening = None;
        }
    }

    fn click_piece(&mut self, piece: Option<usize>, mods: egui::Modifiers) {
        match piece {
            Some(i) => {
                if mods.shift || mods.command {
                    self.isl_sel[i] = !self.isl_sel[i];
                } else {
                    self.isl_sel.iter_mut().for_each(|s| *s = false);
                    self.isl_sel[i] = true;
                }
                self.message = format!("{} selected · F2 rename · colour and direction in the Pieces tab", self.piece_label(i));
            }
            None => {
                if !mods.shift {
                    self.isl_sel.iter_mut().for_each(|s| *s = false);
                }
            }
        }
    }

    fn box_select_3d(&mut self, r: Rect, proj: &Proj, front: &[bool], mods: egui::Modifiers) {
        if !mods.shift && !mods.command {
            self.isl_sel.iter_mut().for_each(|s| *s = false);
        }
        for (t, tri) in self.mesh.tris.iter().enumerate() {
            if !front[t] {
                continue;
            }
            let Some(ii) = self.piece_of_tri(t) else { continue };
            if let (Some(a), Some(b), Some(c)) = (proj[tri[0]], proj[tri[1]], proj[tri[2]]) {
                let cen = Pos2::new((a.0.x + b.0.x + c.0.x) / 3.0, (a.0.y + b.0.y + c.0.y) / 3.0);
                if r.contains(cen) {
                    self.isl_sel[ii] = !mods.command;
                }
            }
        }
    }

    fn draw_mesh(&self, painter: &egui::Painter, rect: Rect, proj: &Proj, front: &[bool], hover_piece: Option<usize>) {
        let m = &self.mesh;
        let basis = self.cam.basis();
        let layers = self.layers();
        let under = |t: usize| self.layer_of(&layers, t) as f64 * 2.0;
        let mut order: Vec<(f64, usize)> = Vec::with_capacity(m.tris.len());
        for (t, tri) in m.tris.iter().enumerate() {
            if let (Some(a), Some(b), Some(c)) = (proj[tri[0]], proj[tri[1]], proj[tri[2]]) {
                order.push(((a.1 + b.1 + c.1) / 3.0 + under(t), t));
            }
        }
        // faces turned away first (they are always behind a front face of the same surface),
        // then far to near
        order.sort_by(|a, b| front[a.1].cmp(&front[b.1]).then(b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal)));
        let mut out = egui::Mesh::default();
        let light = mesh::norm(mesh::add(mesh::scale(basis.f, -1.0), mesh::scale(basis.u, 0.35)));
        // lines being dragged are painted by the overlay; the app's own openings are dashed
        let mut hide = vec![false; m.edges.len()];
        // markings and relief seams have their own colour; where lines share an edge they win
        let mut paint: Vec<Option<Color32>> = vec![None; m.edges.len()];
        for tag in [Tag::Relief, Tag::Marking] {
            for (e, t) in self.cs.seam_tags().filter(|x| x.1 == tag) {
                if let Some(x) = paint.get_mut(e) {
                    *x = Some(super::curves::tag_color(t));
                }
            }
        }
        for ci in self.stale_curves() {
            self.cs.curve_edges.get(ci).into_iter().flatten().for_each(|&e| hide[e] = true);
        }
        let mut opened = vec![false; m.edges.len()];
        for (i, o) in self.cs.openings.iter().enumerate() {
            if self.sel_opening != Some(i) {
                for &e in &o.edges {
                    if let Some(x) = opened.get_mut(e) {
                        *x = true;
                    }
                }
            }
        }
        let mut dashes: Vec<(Pos2, Pos2)> = Vec::new();
        let cache = self.corner_normals();
        let cn = &cache.1;
        let lf = [light[0] as f32, light[1] as f32, light[2] as f32];
        let fur = self.fur(rect);
        for &(_, t) in &order {
            let tri = m.tris[t];
            // soft shading: each corner lit by its smoothed normal
            let ks: [f32; 3] = std::array::from_fn(|j| {
                let n = cn.get(t).map(|c| c[j]).unwrap_or([m.tri_normal[t][0] as f32, m.tri_normal[t][1] as f32, m.tri_normal[t][2] as f32]);
                let lam = (n[0] * lf[0] + n[1] * lf[1] + n[2] * lf[2]).abs();
                if front[t] { 0.35 + 0.65 * lam } else { 0.25 + 0.3 * lam }
            });
            let ks = fur.as_ref().filter(|_| front[t]).map(|f| self.fur_ground(f, t)).unwrap_or(ks);
            let (ii, lt) = self.tri_island.get(t).copied().unwrap_or((usize::MAX, 0));
            let has = ii != usize::MAX && ii < self.islands.len();
            let base = match self.shade3 {
                Shade3::Pieces if has => piece_color_of(ii, &self.islands[ii]),
                Shade3::Random if has => auto_color(ii),
                Shade3::Stretch if has => rgb(unfold::stretch_color(self.islands[ii].stretch[lt])),
                _ => Color32::from_gray(200),
            };
            // marking colour regions show with the fabric colours only; Solid has no colour at all
            let base = match (self.shade3, self.cs.region.get(m.tri_poly[t]).copied().flatten()) {
                (Shade3::Pieces, Some(c)) => Color32::from_rgb(c[0], c[1], c[2]),
                _ => base,
            };
            let selected = has && self.isl_sel.get(ii).copied().unwrap_or(false);
            let hovered = has && hover_piece == Some(ii);
            let tint = |k: f32| {
                let mut col = shade(base, k);
                if !front[t] {
                    col = Color32::from_rgb((col.r() as f32 * 0.9 + 20.0) as u8, (col.g() as f32 * 0.7) as u8, (col.b() as f32 * 0.7) as u8);
                }
                if selected {
                    col = Color32::from_rgb(
                        (col.r() as f32 * 0.6 + 255.0 * 0.4) as u8,
                        (col.g() as f32 * 0.6 + 160.0 * 0.4) as u8,
                        (col.b() as f32 * 0.6) as u8,
                    );
                } else if hovered {
                    col = shade(col, 1.25);
                }
                col
            };
            let i0 = out.vertices.len() as u32;
            for (j, &v) in tri.iter().enumerate() {
                out.colored_vertex(proj[v].unwrap().0, tint(ks[j]));
            }
            out.add_triangle(i0, i0 + 1, i0 + 2);
            if let Some(f) = fur.as_ref().filter(|_| front[t]) {
                let nor = cn.get(t).copied().unwrap_or([m.tri_normal[t].map(|x| x as f32); 3]);
                self.fur_strands(f, &mut out, rect, t, &nor, &tint);
            }
            // no wireframe: only seams, markings, the open rim and what is picked or hovered
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                let e = m.edge_id(a, b).unwrap();
                if !m.edge_real[e] {
                    continue;
                }
                let (w, c) = if hide[e] {
                    continue;
                } else if !self.show_seams && self.seams[e] && paint[e] != Some(super::curves::C_MARK) {
                    continue;
                } else if opened[e] {
                    if front[t] {
                        dashes.push((proj[a].unwrap().0, proj[b].unwrap().0));
                    }
                    (1.2, Color32::from_rgb(0xb0, 0x58, 0x4c))
                } else if self.seams[e] {
                    (if paint[e].is_some() { 2.8 } else { 2.2 }, paint[e].unwrap_or(C_SEAM))
                } else if self.cs.mark.get(e).copied().unwrap_or(false) {
                    (2.0, super::curves::C_GUIDE)
                } else if m.edge_tris[e].len() == 1 {
                    (1.2, Color32::from_rgb(0x20, 0x20, 0x20))
                } else {
                    continue;
                };
                push_line(&mut out, proj[a].unwrap().0, proj[b].unwrap().0, w, c);
            }
        }
        painter.add(Shape::mesh(out));
    }

    /// How many layers of cloth lie close over each face of what came from Ferret Fit, as a paw
    /// over its lining over the sleeve. Faces are painted far to near, and layers a few
    /// millimeters apart would come through each other.
    pub(super) fn layers(&self) -> Arc<Vec<u8>> {
        if self.fit.is_none() {
            return Default::default();
        }
        let key = Arc::as_ptr(&self.surf) as usize;
        if let Some((k, l)) = &*self.layer_cache.borrow() {
            if *k == key {
                return l.clone();
            }
        }
        let l = Arc::new(layers_over(&self.surf));
        *self.layer_cache.borrow_mut() = Some((key, l.clone()));
        l
    }

    fn layer_of(&self, layers: &[u8], t: usize) -> u8 {
        self.cs.poly_base.get(self.mesh.tri_poly[t]).and_then(|&p| layers.get(p)).copied().unwrap_or(0)
    }

    /// Smoothed normal at each triangle corner: the faces around the corner that bend less than
    /// 60° from this one are averaged (sharper creases stay crisp). Kept until the model changes.
    fn corner_normals(&self) -> std::cell::Ref<'_, (u64, Vec<[[f32; 3]; 3]>)> {
        let m = &self.mesh;
        let mut key = (m.tris.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (m.pos.len() as u64).rotate_left(21);
        for p in m.pos.iter().step_by((m.pos.len() / 64).max(1)) {
            key = key.rotate_left(7) ^ p[0].to_bits() ^ p[1].to_bits().rotate_left(13) ^ p[2].to_bits().rotate_left(29);
        }
        let stale = self.smooth_cache.borrow().0 != key || self.smooth_cache.borrow().1.len() != m.tris.len();
        if stale {
            let mut vt: Vec<Vec<usize>> = vec![Vec::new(); m.pos.len()];
            for (t, tv) in m.tris.iter().enumerate() {
                for &v in tv {
                    vt[v].push(t);
                }
            }
            let out: Vec<[[f32; 3]; 3]> = m
                .tris
                .iter()
                .enumerate()
                .map(|(t, tv)| {
                    let nt = m.tri_normal[t];
                    std::array::from_fn(|j| {
                        let mut acc = [0.0f64; 3];
                        for &u in &vt[tv[j]] {
                            let nu = m.tri_normal[u];
                            if mesh::dot(nu, nt) > 0.5 {
                                acc = mesh::add(acc, mesh::scale(nu, m.tri_area[u].max(1e-12)));
                            }
                        }
                        let n = if mesh::len(acc) > 1e-12 { mesh::norm(acc) } else { nt };
                        [n[0] as f32, n[1] as f32, n[2] as f32]
                    })
                })
                .collect();
            *self.smooth_cache.borrow_mut() = (key, out);
        }
        self.smooth_cache.borrow()
    }

    /// The grain arrow of piece i on the model: a line lying on the surface along the fabric
    /// grain, through the place where it was drawn (or the middle of the piece). Only pieces
    /// whose grain was set have one.
    pub(super) fn grain_line(&self, i: usize) -> Option<Vec<(mesh::V3, mesh::V3)>> {
        let isl = self.islands.get(i).filter(|i| i.grain && !i.tris.is_empty())?;
        let m = &self.mesh;
        let (lt0, w) = isl.spot(m, isl.grain_at)?;
        let uv: Vec<V2> = (0..isl.uv.len()).map(|k| isl.world_uv(k)).collect();
        let c = isl.corner[lt0];
        let p0 = [0, 1].map(|x| (0..3).map(|k| uv[c[k]][x] * w[k]).sum::<f64>());
        // the same place on the model: walked along the flat piece, face by face
        let place = |p: V2, near: usize| -> Option<(usize, mesh::V3, mesh::V3)> {
            let inside = |lt: usize| -> Option<[f64; 3]> {
                let c = isl.corner[lt];
                let (a, b, d) = (uv[c[0]], uv[c[1]], uv[c[2]]);
                let den = unfold::tri_area2(a, b, d);
                if den.abs() < 1e-14 {
                    return None;
                }
                let w = [unfold::tri_area2(p, b, d) / den, unfold::tri_area2(a, p, d) / den, unfold::tri_area2(a, b, p) / den];
                w.iter().all(|x| *x > -1e-6).then_some(w)
            };
            let (lt, w) = inside(near).map(|w| (near, w)).or_else(|| (0..isl.corner.len()).find_map(|lt| inside(lt).map(|w| (lt, w))))?;
            let tv = m.tris[isl.tris[lt]];
            Some((lt, (0..3).fold([0.0; 3], |s, k| mesh::add(s, mesh::scale(m.pos[tv[k]], w[k]))), m.tri_normal[isl.tris[lt]]))
        };
        let l = isl.area3d.max(0.0).sqrt() * 0.26;
        const N: usize = 14;
        let side = |dir: f64| {
            let (mut out, mut at) = (Vec::new(), lt0);
            for k in 1..=N {
                let Some((lt, q, n)) = place([p0[0], p0[1] + dir * l * k as f64 / N as f64], at) else { break };
                at = lt;
                out.push((q, n));
            }
            out
        };
        let (up, mut line) = (side(1.0), side(-1.0));
        line.reverse();
        let (_, q, n) = place(p0, lt0)?;
        line.push((q, n));
        line.extend(up);
        (line.len() > 2).then_some(line)
    }

    /// Grain arrows of the pieces whose grain was set. They lie on the surface like the seams do:
    /// the parts that face away or are behind the model are not drawn.
    pub(super) fn draw_grain_arrows(&self, painter: &egui::Painter, rect: Rect) {
        if !self.show_grain3d || !self.unfolded {
            return;
        }
        let basis = self.cam.basis();
        let layers = self.layers();
        for (ii, line) in &self.grain_lines {
            let selected = self.isl_sel.get(*ii).copied().unwrap_or(false);
            // a lining shows its arrow only when it is picked
            if let Some(isl) = self.islands.get(*ii).filter(|_| !selected && !layers.is_empty()) {
                if isl.tris.iter().filter(|&&t| self.layer_of(&layers, t) > 0).count() * 2 > isl.tris.len() {
                    continue;
                }
            }
            let ink = if selected { C_SEL } else { Color32::from_rgb(0xf4, 0xf4, 0xf4) };
            // a face seen from the side is as good as hidden
            let seen: Vec<Option<Pos2>> = line
                .iter()
                .map(|&(q, n)| {
                    let (o, d) = self.cam.ray_to(&basis, q);
                    let faces = mesh::dot(mesh::norm(mesh::sub(o, q)), n) > 0.1 && mesh::dot(d, n) < 0.0;
                    if faces && self.visible(&basis, q) { self.cam.project(&basis, rect, q).map(|s| s.0) } else { None }
                })
                .collect();
            let mut strokes: Vec<[Pos2; 2]> = seen.windows(2).filter_map(|w| Some([w[0]?, w[1]?])).collect();
            // the head follows the surface at the tip; it is as wide as the line there is long
            let n = line.len();
            if let (Some(tip), true) = (seen[n - 1], n > 4) {
                let (q, nrm) = line[n - 1];
                let back = mesh::sub(line[n - 4].0, q);
                let side = mesh::scale(mesh::norm(mesh::cross(nrm, back)), mesh::len(back) * 0.6);
                for s in [1.0, -1.0] {
                    if let Some((p, _)) = self.cam.project(&basis, rect, mesh::add(q, mesh::add(back, mesh::scale(side, s)))) {
                        strokes.push([tip, p]);
                    }
                }
            }
            for st in [Stroke::new(4.6, Color32::from_rgba_unmultiplied(0, 0, 0, 170)), Stroke::new(2.2, ink)] {
                for s in &strokes {
                    painter.line_segment(*s, st);
                }
            }
            if let Some(p) = seen[0] {
                painter.circle_filled(p, 3.0, ink);
            }
        }
    }

    /// Where a grain drag starts and ends once the center line pulls on it: on the line when both
    /// are close to it, along it when only the start is and the drag goes nearly the same way.
    pub(super) fn grain_snap(&self, rect: Rect, from: Pos2, to: Pos2, snap: bool) -> Option<(Pos2, Pos2)> {
        let basis = self.cam.basis();
        let scr = |q: mesh::V3| self.cam.project(&basis, rect, q).map(|s| s.0);
        let (_, a, dir) = self.center_at(rect, from, GRAIN_NEAR).filter(|_| snap)?;
        let a2 = scr(a)?;
        if let Some((_, b, _)) = self.center_at(rect, to, GRAIN_NEAR) {
            let b2 = scr(b)?;
            return (a2.distance(b2) > 4.0).then_some((a2, b2));
        }
        let ahead = scr(mesh::add(a, mesh::scale(dir, self.surf.diag * 0.02)))? - a2;
        let d = to - from;
        if ahead.length() < 0.5 || d.length() < 4.0 {
            return None;
        }
        let u = ahead.normalized();
        let k = d.dot(u);
        (k.abs() > d.length() * 15f32.to_radians().cos()).then(|| (a2, a2 + u * k))
    }

    /// Direction on the surface of triangle t that runs along the fabric grain (pattern +Y).
    pub(super) fn grain_dir(&self, t: usize) -> Option<[f64; 3]> {
        let (ii, lt) = *self.tri_island.get(t)?;
        self.islands.get(ii)?.up_on(&self.mesh, lt)
    }

    /// Grain tool: the 3D drag on a piece, as a direction on the model's surface.
    /// Returns (piece, direction); only that piece takes it.
    pub(super) fn grain_from_drag(&self, proj: &Proj, t: usize, from: Pos2, to: Pos2) -> Option<(usize, mesh::V3)> {
        let (ii, _) = *self.tri_island.get(t)?;
        if ii >= self.islands.len() {
            return None;
        }
        let tv = self.mesh.tris[t];
        let (a, b, cc) = (proj[tv[0]]?.0, proj[tv[1]]?.0, proj[tv[2]]?.0);
        let (e1, e2) = (b - a, cc - a);
        let det = e1.x * e2.y - e1.y * e2.x;
        if det.abs() < 1e-6 {
            return None;
        }
        let d = to - from;
        // screen drag = al e1 + be e2  ->  same mix of the triangle's 3D edges
        let al = ((d.x * e2.y - d.y * e2.x) / det) as f64;
        let be = ((e1.x * d.y - e1.y * d.x) / det) as f64;
        let m = &self.mesh;
        let p0 = m.pos[tv[0]];
        let g = mesh::add(mesh::scale(mesh::sub(m.pos[tv[1]], p0), al), mesh::scale(mesh::sub(m.pos[tv[2]], p0), be));
        if mesh::len(g) < 1e-12 {
            return None;
        }
        Some((ii, mesh::norm(g)))
    }

    fn draw_letters3d(&self, painter: &egui::Painter, proj: &Proj, front: &[bool]) {
        let m = &self.mesh;
        let layers = self.layers();
        for c in &self.chains {
            if c.edges.is_empty() {
                continue;
            }
            let e = c.edges[c.edges.len() / 2];
            if !self.show_seams && !self.cs.seam_tags().any(|x| x == (e, Tag::Marking)) {
                continue;
            }
            if !m.edge_tris[e].iter().any(|&t| front[t] && self.layer_of(&layers, t) == 0) {
                continue;
            }
            let [a, b] = m.edges[e];
            let (Some(pa), Some(pb)) = (proj[a], proj[b]) else { continue };
            let p = pa.0 + (pb.0 - pa.0) * 0.5;
            let r = 8.0 + 3.0 * (c.label.len() as f32 - 1.0);
            painter.circle(p, r, Color32::from_rgb(0xff, 0xf4, 0xe0), Stroke::new(1.2, C_SEAM));
            painter.text(p, Align2::CENTER_CENTER, &c.label, FontId::proportional(11.0), Color32::from_rgb(0xa0, 0x18, 0x08));
        }
    }

    fn gizmo_axes(&self, b: &view3d::Basis, c: Pos2, r: f32) -> Vec<(usize, Pos2, f64)> {
        let axes: [[f64; 3]; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
        let mut v: Vec<(usize, Pos2, f64)> = axes
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let x = mesh::dot(*a, b.r) as f32;
                let y = mesh::dot(*a, b.u) as f32;
                (i, Pos2::new(c.x + x * (r - 12.0), c.y - y * (r - 12.0)), mesh::dot(*a, b.f))
            })
            .collect();
        v.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap());
        v
    }

    fn gizmo_hit(&self, b: &view3d::Basis, c: Pos2, r: f32, p: Pos2) -> Option<usize> {
        let mut hit = None;
        for (i, q, _) in self.gizmo_axes(b, c, r) {
            if q.distance(p) <= 10.0 {
                hit = Some(i);
            }
        }
        hit
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_gizmo(&self, painter: &egui::Painter, b: &view3d::Basis, c: Pos2, r: f32, pan: Pos2, zoom: Pos2, pointer: Option<Pos2>) {
        if pointer.map(|p| p.distance(c) <= r).unwrap_or(false) {
            painter.circle_filled(c, r, Color32::from_rgba_unmultiplied(255, 255, 255, 22));
        }
        let cols = [Color32::from_rgb(0xff, 0x37, 0x52), Color32::from_rgb(0x8b, 0xdc, 0x00), Color32::from_rgb(0x28, 0x90, 0xff)];
        let names = ["X", "Y", "Z"];
        for (i, q, _) in self.gizmo_axes(b, c, r) {
            let col = cols[i / 2];
            if i % 2 == 0 {
                painter.line_segment([c, q], Stroke::new(2.0, col));
                painter.circle_filled(q, 9.0, col);
                painter.text(q, Align2::CENTER_CENTER, names[i / 2], FontId::proportional(11.0), Color32::from_rgb(0x10, 0x10, 0x10));
            } else {
                painter.circle_filled(q, 8.0, col.gamma_multiply(0.35));
                painter.circle_stroke(q, 8.0, Stroke::new(1.0, col.gamma_multiply(0.8)));
            }
        }
        for (pos, kind) in [(pan, 0), (zoom, 1)] {
            let h = pointer.map(|p| p.distance(pos) <= 14.0).unwrap_or(false);
            painter.circle_filled(pos, 14.0, Color32::from_rgba_unmultiplied(0, 0, 0, if h { 140 } else { 80 }));
            let s = Stroke::new(1.5, Color32::from_gray(220));
            if kind == 0 {
                for d in [Vec2::new(1.0, 0.0), Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(0.0, -1.0)] {
                    let tip = pos + d * 8.0;
                    painter.line_segment([pos, tip], s);
                    let n = Vec2::new(-d.y, d.x);
                    painter.line_segment([tip, tip - d * 3.0 + n * 3.0], s);
                    painter.line_segment([tip, tip - d * 3.0 - n * 3.0], s);
                }
            } else {
                painter.circle_stroke(pos + Vec2::new(-2.0, -2.0), 5.0, s);
                painter.line_segment([pos + Vec2::new(2.0, 2.0), pos + Vec2::new(7.0, 7.0)], Stroke::new(2.0, Color32::from_gray(220)));
            }
        }
    }

    // ------------------------------------------------------------ pattern editor

    fn view2d(&mut self, ui: &mut egui::Ui, outer: Rect) {
        let rect = self.editor_header(ui, outer, Area::Pattern);
        self.uv_rect = rect;
        if self.frame_uv_pending && rect.width() > 10.0 {
            let (lo, hi) = self.layout_bounds();
            let (w, len) = ((hi[0] - lo[0]).max(1.0), (hi[1] - lo[1]).max(1.0));
            self.uv_center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
            self.uv_zoom = ((rect.width() as f64 - 60.0) / (w * 1.04)).min((rect.height() as f64 - 70.0) / (len * 1.06)).max(0.05);
            self.frame_uv_pending = false;
        }
        let id = ui.scope_id().with("view2d");
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0, Color32::from_rgb(0x26, 0x26, 0x26));
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let hovered = pointer.map(|p| rect.contains(p)).unwrap_or(false);
        if hovered || resp.dragged() || self.modal.is_some() {
            self.hover_area = Area::Pattern;
        }
        let (mods, scroll, zoom_d, mmb_down, lmb_down, rmb_down, delta, press_origin) = ui.input(|i| {
            (
                i.modifiers,
                i.smooth_scroll_delta,
                i.zoom_delta(),
                i.pointer.middle_down(),
                i.pointer.primary_down(),
                i.pointer.secondary_down(),
                i.pointer.delta(),
                i.pointer.press_origin(),
            )
        });

        if hovered {
            let mut f = 1.0;
            if scroll.y != 0.0 {
                f *= 1.2f64.powf(scroll.y as f64 / 50.0);
            }
            if zoom_d != 1.0 {
                f *= zoom_d as f64;
            }
            if f != 1.0 {
                if let Some(p) = pointer {
                    let before = self.uv_to_world(rect, p);
                    self.uv_zoom = (self.uv_zoom * f).clamp(0.05, 500.0);
                    let after = self.uv_to_world(rect, p);
                    self.uv_center[0] += before[0] - after[0];
                    self.uv_center[1] += before[1] - after[1];
                }
            }
        }

        if self.modal.is_some() {
            self.run_modal(ui, rect, pointer, mods);
        } else {
            if resp.drag_started() {
                let origin = press_origin.unwrap_or(rect.center());
                let mmb_like = mmb_down || (self.emulate_mmb && mods.alt && lmb_down);
                self.drag2 = if mmb_like {
                    Drag2::Pan
                } else if lmb_down && self.tool == Tool::Point {
                    Drag2::Pan
                } else if lmb_down {
                    match self.any_piece_at(rect, origin) {
                        Some((i, copy)) => {
                            if !self.isl_sel[i] {
                                if !mods.shift {
                                    self.isl_sel.iter_mut().for_each(|s| *s = false);
                                }
                                self.isl_sel[i] = true;
                            }
                            self.push_undo();
                            if copy {
                                let orig = self.selected_pieces().into_iter().filter_map(|i| self.islands[i].paper.map(|(_, o)| (i, o))).collect();
                                Drag2::MoveCopy { start: origin, orig }
                            } else {
                                let orig = self.selected_pieces().into_iter().map(|i| (i, self.islands[i].offset)).collect();
                                Drag2::Move { start: origin, orig }
                            }
                        }
                        // left drag on empty space: selection box
                        None => Drag2::Box(origin),
                    }
                } else if rmb_down {
                    Drag2::Pan
                } else {
                    Drag2::None
                };
            }
            if resp.dragged() {
                match &self.drag2 {
                    Drag2::Pan => {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        self.uv_center[0] -= delta.x as f64 / self.uv_zoom;
                        self.uv_center[1] += delta.y as f64 / self.uv_zoom;
                    }
                    Drag2::Move { start, orig } => {
                        if let Some(p) = pointer {
                            let w0 = self.uv_to_world(rect, *start);
                            let w1 = self.uv_to_world(rect, p);
                            let d = [w1[0] - w0[0], w1[1] - w0[1]];
                            let orig = orig.clone();
                            for (i, o) in orig {
                                self.islands[i].offset = [o[0] + d[0], o[1] + d[1]];
                            }
                            // live warning while dragging
                            let (ov, out) = pattern::check_layout(&self.islands, &self.fabric, &self.canvases);
                            self.overlaps = ov;
                            self.outside = out;
                            self.refresh_paper();
                        }
                    }
                    Drag2::MoveCopy { start, orig } => {
                        if let Some(p) = pointer {
                            let w0 = self.uv_to_world(rect, *start);
                            let w1 = self.uv_to_world(rect, p);
                            let d = [w1[0] - w0[0], w1[1] - w0[1]];
                            let orig = orig.clone();
                            for (i, o) in orig {
                                if let Some((a, _)) = self.islands[i].paper {
                                    self.islands[i].paper = Some((a, [o[0] + d[0], o[1] + d[1]]));
                                }
                            }
                            self.refresh_paper();
                        }
                    }
                    _ => {}
                }
            }
            if resp.drag_stopped() {
                match std::mem::replace(&mut self.drag2, Drag2::None) {
                    Drag2::Move { orig, .. } => {
                        let ids: Vec<usize> = orig.iter().map(|o| o.0).collect();
                        self.settle(&ids);
                    }
                    Drag2::MoveCopy { orig, .. } => {
                        let ids: Vec<usize> = orig.iter().map(|o| o.0).collect();
                        self.settle_copies(&ids);
                    }
                    Drag2::Box(o) => {
                        if let Some(p) = pointer {
                            let r = Rect::from_two_pos(o, p);
                            if !mods.shift && !mods.command {
                                self.isl_sel.iter_mut().for_each(|s| *s = false);
                            }
                            for i in 0..self.islands.len() {
                                let (lo, hi) = self.islands[i].bbox_world();
                                let c = self.uv_to_screen(rect, [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5]);
                                if r.contains(c) {
                                    self.isl_sel[i] = true;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            if resp.clicked_by(egui::PointerButton::Primary) {
                if let Some(p) = pointer.filter(|_| self.tool == Tool::Point) {
                    self.probe_set = self.probe_2d(rect, p);
                } else if let Some(p) = pointer {
                    match self.any_piece_at(rect, p).map(|h| h.0) {
                        Some(i) => {
                            if mods.shift {
                                self.isl_sel[i] = !self.isl_sel[i];
                            } else {
                                self.isl_sel.iter_mut().for_each(|s| *s = false);
                                self.isl_sel[i] = true;
                            }
                        }
                        None => {
                            if !mods.shift {
                                self.isl_sel.iter_mut().for_each(|s| *s = false);
                            }
                        }
                    }
                }
            }
            if resp.double_clicked() {
                if let Some(i) = pointer.and_then(|p| self.any_piece_at(rect, p)).map(|h| h.0) {
                    self.isl_sel.iter_mut().for_each(|s| *s = false);
                    self.isl_sel[i] = true;
                    self.start_rename();
                }
            }
            if resp.secondary_clicked() {
                if let Some(p) = pointer {
                    self.popup = Some((PopupKind::Unwrap, p));
                }
            }
        }
        if hovered {
            self.hover_piece = pointer.and_then(|p| self.any_piece_at(rect, p)).map(|h| h.0);
        }

        if self.tool == Tool::Point && hovered {
            let q = pointer.and_then(|p| self.probe_2d(rect, p));
            if q != self.probe {
                // the 3D view is painted before this one
                self.probe = q;
                ui.ctx().request_repaint();
            }
        }
        self.draw_pattern(&painter, rect);
        self.paint_probe_2d(&painter, rect);
        if let Drag2::Box(o) = self.drag2 {
            if let Some(p) = pointer {
                painter.rect_stroke(Rect::from_two_pos(o, p), 0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
            }
        }
        if let (Some(i), Some(p)) = (self.hover_piece.filter(|_| hovered), pointer) {
            if self.modal.is_none() && !resp.dragged() {
                let isl = &self.islands[i];
                let a = isl.area3d / (self.unit.to_cm() * self.unit.to_cm());
                let (lo, hi) = isl.bbox_world();
                painter.text(
                    p + Vec2::new(14.0, -10.0),
                    Align2::LEFT_BOTTOM,
                    format!(
                        "{} · {} × {} · {:.1} {}² · {:.0}°",
                        self.piece_label(i),
                        self.fmt_len(hi[0] - lo[0]),
                        self.fmt_len(hi[1] - lo[1]),
                        a,
                        self.unit.label(),
                        whole_deg(isl.angle.to_degrees())
                    ),
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );
            }
        }
    }

    fn run_modal(&mut self, ui: &mut egui::Ui, rect: Rect, pointer: Option<Pos2>, mods: egui::Modifiers) {
        let (confirm, cancel) = ui.input(|i| {
            (
                i.pointer.primary_clicked() || i.key_pressed(Key::Enter),
                i.pointer.secondary_clicked() || i.key_pressed(Key::Escape),
            )
        });
        if let Some(p) = pointer {
            match self.modal.as_ref().unwrap() {
                Modal::Grab { start, orig } => {
                    let w0 = self.uv_to_world(rect, *start);
                    let w1 = self.uv_to_world(rect, p);
                    let d = [w1[0] - w0[0], w1[1] - w0[1]];
                    let orig = orig.clone();
                    for (i, o) in orig {
                        self.islands[i].offset = [o[0] + d[0], o[1] + d[1]];
                    }
                    self.message = format!("Move {} , {}", self.fmt_len(d[0]), self.fmt_len(d[1]));
                }
                Modal::Rotate { center, start, orig } => {
                    let center = *center;
                    let w = self.uv_to_world(rect, p);
                    let mut a = (w[1] - center[1]).atan2(w[0] - center[0]) - start;
                    if mods.command {
                        let step = 15f64.to_radians();
                        a = (a / step).round() * step;
                    }
                    let (s, c) = a.sin_cos();
                    let orig = orig.clone();
                    for (i, ang, off) in orig {
                        self.islands[i].angle = ang + a;
                        let d = [off[0] - center[0], off[1] - center[1]];
                        self.islands[i].offset = [center[0] + c * d[0] - s * d[1], center[1] + s * d[0] + c * d[1]];
                    }
                    self.message = format!("Rotate {:.1}°", a.to_degrees());
                }
            }
        }
        if cancel {
            if let Some(s) = self.undo.pop() {
                let sel = self.isl_sel.clone();
                self.restore(s);
                self.isl_sel = sel;
            }
            self.modal = None;
            self.message = "Cancelled".into();
        } else if confirm {
            let ids: Vec<usize> = match self.modal.take() {
                Some(Modal::Grab { orig, .. }) => orig.iter().map(|o| o.0).collect(),
                Some(Modal::Rotate { orig, .. }) => {
                    let ids: Vec<usize> = orig.iter().map(|o| o.0).collect();
                    for &i in &ids {
                        // a hand rotation fixes the piece direction
                        self.islands[i].dir = Some(self.islands[i].angle.to_degrees().rem_euclid(360.0));
                        self.grain_follows(i);
                    }
                    self.after_islands_changed();
                    self.mirror_grain(&ids);
                    ids
                }
                None => Vec::new(),
            };
            self.settle(&ids);
        }
    }

    /// Side lengths (stitch line, split where the seam changes) and piece sizes.
    fn draw_measures(&self, painter: &egui::Painter, rect: Rect) {
        let f = &self.fabric;
        let ink = Color32::from_rgb(0xff, 0xe0, 0x60);
        let back = Color32::from_rgba_unmultiplied(20, 20, 20, 190);
        let tag = |p: Pos2, align: Align2, text: String| {
            let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), ink);
            let r = align.anchor_size(p, galley.size()).expand(2.0);
            painter.rect_filled(r, 2, back);
            painter.galley(r.min + Vec2::splat(2.0), galley, ink);
        };
        let mut chain_of: HashMap<usize, usize> = HashMap::new();
        for (ci, c) in self.chains.iter().enumerate() {
            for &e in &c.edges {
                chain_of.insert(e, ci);
            }
        }
        for isl in &self.islands {
            if self.show_side_len {
                let (lo, hi) = isl.bbox_world();
                let cen = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
                for lp in &isl.loops {
                    let n = lp.len();
                    if n < 2 {
                        continue;
                    }
                    // which seam each boundary segment belongs to
                    let side: Vec<Option<usize>> = (0..n)
                        .map(|k| {
                            let (&a, &b) = (isl.vert_global.get(lp[k])?, isl.vert_global.get(lp[(k + 1) % n])?);
                            self.mesh.edge_id(a, b).and_then(|e| chain_of.get(&e).copied())
                        })
                        .collect();
                    let start = (0..n).find(|&k| side[k] != side[(k + n - 1) % n]).unwrap_or(0);
                    let mut k = 0;
                    while k < n {
                        let s0 = (start + k) % n;
                        let id = side[s0];
                        let mut segs = vec![s0];
                        k += 1;
                        while k < n && side[(start + k) % n] == id {
                            segs.push((start + k) % n);
                            k += 1;
                        }
                        let pts: Vec<V2> = segs.iter().map(|&s| isl.world_uv(lp[s])).chain(std::iter::once(isl.world_uv(lp[(segs[segs.len() - 1] + 1) % n]))).collect();
                        let len: f64 = pts.windows(2).map(|w| unfold::dist2(w[0], w[1])).sum();
                        // label at the middle of the side, pushed away from the piece centre
                        let mut walk = len * 0.5;
                        let mut mid = pts[0];
                        for w in pts.windows(2) {
                            let d = unfold::dist2(w[0], w[1]);
                            if d >= walk && d > 0.0 {
                                let t = walk / d;
                                mid = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
                                break;
                            }
                            walk -= d;
                        }
                        let out = [mid[0] - cen[0], mid[1] - cen[1]];
                        let ol = (out[0] * out[0] + out[1] * out[1]).sqrt().max(1e-9);
                        let push = 2.5 + pattern::allow_of(isl, f);
                        let at = self.uv_to_screen(rect, [mid[0] + out[0] / ol * push, mid[1] + out[1] / ol * push]);
                        let name = id.and_then(|c| self.chains.get(c)).map(|c| format!("{} ", c.label)).unwrap_or_default();
                        tag(at, Align2::CENTER_CENTER, format!("{name}{}", self.fmt_len(len)));
                    }
                }
            }
            if self.show_bbox {
                let (slo, shi) = isl.bbox_world();
                let (clo, chi) = pattern::cut_bbox(isl, f);
                let sr = Rect::from_two_pos(self.uv_to_screen(rect, slo), self.uv_to_screen(rect, shi));
                let cr = Rect::from_two_pos(self.uv_to_screen(rect, clo), self.uv_to_screen(rect, chi));
                let dash = |r: Rect, col: Color32, a: f32, b: f32| {
                    let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                    painter.extend(Shape::dashed_line(&c, Stroke::new(1.0, col), a, b));
                };
                dash(sr, Color32::from_rgb(0x9a, 0xd0, 0xff), 3.0, 3.0);
                dash(cr, ink, 6.0, 3.0);
                tag(
                    cr.center_top() + Vec2::new(0.0, 4.0),
                    Align2::CENTER_TOP,
                    format!(
                        "{} × {}\ncut {} × {}",
                        self.fmt_len(shi[0] - slo[0]),
                        self.fmt_len(shi[1] - slo[1]),
                        self.fmt_len(chi[0] - clo[0]),
                        self.fmt_len(chi[1] - clo[1])
                    ),
                );
            }
        }
    }

    fn island_hit(isl: &Island, w: V2) -> bool {
        let wp = Pos2::new(w[0] as f32, w[1] as f32);
        let (lo, hi) = isl.bbox_world();
        if w[0] < lo[0] || w[0] > hi[0] || w[1] < lo[1] || w[1] > hi[1] {
            return false;
        }
        isl.corner.iter().any(|c| {
            let q: Vec<Pos2> = c
                .iter()
                .map(|&v| {
                    let a = isl.world_uv(v);
                    Pos2::new(a[0] as f32, a[1] as f32)
                })
                .collect();
            view3d::in_tri(wp, q[0], q[1], q[2]).is_some() || view3d::in_tri(wp, q[0], q[2], q[1]).is_some()
        })
    }

    fn piece_at(&self, rect: Rect, p: Pos2) -> Option<usize> {
        let w = self.uv_to_world(rect, p);
        (0..self.islands.len()).rev().find(|&i| Self::island_hit(&self.islands[i], w))
    }

    /// The piece whose paper copy is under the mouse.
    fn copy_at(&self, rect: Rect, p: Pos2) -> Option<usize> {
        if !self.previews.iter().any(|c| c.is_some()) {
            return None;
        }
        let w = self.uv_to_world(rect, p);
        pattern::copies(&self.islands, &self.fabrics).into_iter().rev().find(|(_, c)| Self::island_hit(c, w)).map(|(i, _)| i)
    }

    /// Piece under the mouse, on the fabric or as a paper copy (true = copy).
    fn any_piece_at(&self, rect: Rect, p: Pos2) -> Option<(usize, bool)> {
        self.piece_at(rect, p).map(|i| (i, false)).or_else(|| self.copy_at(rect, p).map(|i| (i, true)))
    }

    fn draw_pattern(&self, painter: &egui::Painter, rect: Rect) {
        let f = &self.fabric;
        let bg = Color32::from_rgb(0x3b, 0x37, 0x33);
        let tint = |c: [u8; 3], k: f32| {
            let m = |a: u8, b: u8| (a as f32 * (1.0 - k) + b as f32 * k) as u8;
            Color32::from_rgb(m(bg.r(), c[0]), m(bg.g(), c[1]), m(bg.b(), c[2]))
        };
        let srect = |lo: V2, hi: V2| Rect::from_two_pos(self.uv_to_screen(rect, lo), self.uv_to_screen(rect, hi));
        // canvas backgrounds, tinted with their fabric's colour
        for (k, cv) in self.canvases.iter().enumerate() {
            let col = self.fabrics.get(k).map(|f| f.color).unwrap_or([128; 3]);
            if cv.tile.is_some() {
                for &(r, c) in self.sheets.get(k).map(|s| s.as_slice()).unwrap_or(&[]) {
                    let (a, b) = cv.cell_rect(r, c);
                    painter.rect_filled(srect(a, b), 0, tint(col, 0.26));
                }
            } else {
                painter.rect_filled(srect([cv.x0, 0.0], [cv.x0 + cv.width, -cv.length]), 0, tint(col, 0.16));
            }
        }
        // paper copies above roll fabrics: one tinted rectangle per printer sheet
        for (k, pv) in self.previews.iter().enumerate() {
            let Some(cv) = pv else { continue };
            let col = self.fabrics.get(k).map(|f| f.color).unwrap_or([128; 3]);
            for &(r, c) in self.copy_sheets.get(k).map(|s| s.as_slice()).unwrap_or(&[]) {
                let (a, b) = cv.cell_rect(r, c);
                painter.rect_filled(srect(a, b), 0, tint(col, 0.10));
            }
        }
        if self.show_grid {
            let unit_cm = if self.unit == Unit::In { 2.54 } else { 1.0 };
            let major = if self.unit == Unit::In { 12.0 } else { 10.0 };
            let w0 = self.uv_to_world(rect, rect.left_top());
            let w1 = self.uv_to_world(rect, rect.right_bottom());
            let lines = |step: f64, col: Color32| {
                let (xs, xe) = ((w0[0] / step).floor() as i64, (w1[0] / step).ceil() as i64);
                let (ys, ye) = ((w1[1] / step).floor() as i64, (w0[1] / step).ceil() as i64);
                if xe - xs > 1500 || ye - ys > 1500 {
                    return;
                }
                for i in xs..=xe {
                    let s = self.uv_to_screen(rect, [i as f64 * step, 0.0]).x;
                    painter.line_segment([Pos2::new(s, rect.top()), Pos2::new(s, rect.bottom())], Stroke::new(1.0, col));
                }
                for i in ys..=ye {
                    let s = self.uv_to_screen(rect, [0.0, i as f64 * step]).y;
                    painter.line_segment([Pos2::new(rect.left(), s), Pos2::new(rect.right(), s)], Stroke::new(1.0, col));
                }
            };
            if unit_cm * self.uv_zoom > 5.0 {
                lines(unit_cm, Color32::from_rgba_unmultiplied(255, 255, 255, 8));
            }
            lines(unit_cm * major, Color32::from_rgba_unmultiplied(255, 255, 255, 22));
        }
        for (k, cv) in self.canvases.iter().enumerate() {
            let Some(fb) = self.fabrics.get(k) else { continue };
            if cv.tile.is_some() {
                for &(r, c) in self.sheets.get(k).map(|s| s.as_slice()).unwrap_or(&[]) {
                    let (a, b) = cv.cell_rect(r, c);
                    let sr = srect(a, b);
                    painter.rect_stroke(sr, 0, Stroke::new(1.0, Color32::from_gray(150)), StrokeKind::Inside);
                    painter.text(sr.left_top() + Vec2::new(4.0, 3.0), Align2::LEFT_TOP, pattern::sheet_label(r, c), FontId::proportional(11.0), Color32::from_gray(175));
                }
            } else {
                let len = cv.length;
                if !fb.force {
                    for x in [cv.x0 + cv.margin, cv.x0 + cv.width - cv.margin] {
                        let pa = self.uv_to_screen(rect, [x, 0.0]);
                        let pb = self.uv_to_screen(rect, [x, -len]);
                        painter.extend(Shape::dashed_line(&[pa, pb], Stroke::new(1.0, Color32::from_gray(110)), 6.0, 4.0));
                    }
                }
                painter.rect_stroke(srect([cv.x0, 0.0], [cv.x0 + cv.width, -len]), 0, Stroke::new(1.0, Color32::from_gray(120)), StrokeKind::Inside);
            }
            // ruler along the top, counted from this canvas' edge
            if self.show_grid {
                let unit_cm = if self.unit == Unit::In { 2.54 } else { 1.0 };
                let major = if self.unit == Unit::In { 12.0 } else { 10.0 };
                let step = unit_cm * major;
                let n = (cv.width / step).floor() as i64;
                if (step * self.uv_zoom) > 18.0 {
                    for i in 0..=n {
                        let s = self.uv_to_screen(rect, [cv.x0 + i as f64 * step, 0.0]);
                        painter.text(s + Vec2::new(2.0, -3.0), Align2::LEFT_BOTTOM, format!("{}", (i as f64 * major) as i64), FontId::proportional(10.0), Color32::from_gray(150));
                    }
                }
            }
            let top = self.uv_to_screen(rect, [cv.x0, 0.0]);
            painter.text(
                top + Vec2::new(0.0, -17.0),
                Align2::LEFT_BOTTOM,
                self.canvas_text(k, fb),
                FontId::proportional(12.0),
                Color32::from_rgb(fb.color[0].max(120), fb.color[1].max(120), fb.color[2].max(120)),
            );
        }
        for (k, pv) in self.previews.iter().enumerate() {
            let (Some(cv), Some(fb)) = (pv, self.fabrics.get(k)) else { continue };
            let cells = self.copy_sheets.get(k).map(|s| s.as_slice()).unwrap_or(&[]);
            for &(r, c) in cells {
                let (a, b) = cv.cell_rect(r, c);
                let sr = srect(a, b);
                painter.rect_stroke(sr, 0, Stroke::new(1.0, Color32::from_gray(150)), StrokeKind::Inside);
                painter.text(sr.left_top() + Vec2::new(4.0, 3.0), Align2::LEFT_TOP, pattern::sheet_label(r, c), FontId::proportional(11.0), Color32::from_gray(175));
            }
            // title above the highest sheet in use
            let top_r = cells.iter().map(|c| c.0).min().unwrap_or(0);
            let top = self.uv_to_screen(rect, cv.cell_rect(top_r, 0).1);
            let left = self.uv_to_screen(rect, [cv.x0, 0.0]);
            painter.text(
                Pos2::new(left.x, top.y) + Vec2::new(0.0, -4.0),
                Align2::LEFT_BOTTOM,
                format!("{} · paper copy · {} × {}", fb.name, cells.len().max(1), fb.paper_name()),
                FontId::proportional(12.0),
                Color32::from_rgb(fb.color[0].max(120), fb.color[1].max(120), fb.color[2].max(120)),
            );
        }

        // sides that are markings or relief seams keep their colour on the flat pieces
        let mut tagged: HashMap<usize, Color32> = HashMap::new();
        tagged.extend(self.cs.seam_tags().filter(|x| x.1 != Tag::Plain).map(|(e, t)| (e, super::curves::tag_color(t))));
        let copies = pattern::copies(&self.islands, &self.fabrics);
        let all: Vec<(usize, &Island, bool)> = self.islands.iter().enumerate().map(|(i, s)| (i, s, false)).chain(copies.iter().map(|(i, c)| (*i, c, true))).collect();
        let mut fill = egui::Mesh::default();
        let mut lines = egui::Mesh::default();
        for &(ii, isl, _) in &all {
            let selected = self.isl_sel.get(ii).copied().unwrap_or(false);
            let hover = self.hover_piece == Some(ii);
            let pts: Vec<Pos2> = (0..isl.uv.len()).map(|i| self.uv_to_screen(rect, isl.world_uv(i))).collect();
            let base = piece_color_of(ii, isl);
            for (lt, c) in isl.corner.iter().enumerate() {
                let region = isl.tris.get(lt).and_then(|&t| self.cs.region.get(self.mesh.tri_poly[t])).copied().flatten().map(|c| Color32::from_rgb(c[0], c[1], c[2]));
                let col = match self.shade2 {
                    Shade2::Pieces => shade(region.unwrap_or(base), if selected { 1.05 } else if hover { 0.92 } else { 0.8 }),
                    Shade2::Stretch => shade(rgb(unfold::stretch_color(isl.stretch[lt])), 0.95),
                };
                let i0 = fill.vertices.len() as u32;
                for &v in c {
                    fill.colored_vertex(pts[v], col);
                }
                fill.add_triangle(i0, i0 + 1, i0 + 2);
            }
            if self.show_wire2d {
                for (lt, c) in isl.corner.iter().enumerate() {
                    let Some(&t) = isl.tris.get(lt) else { break };
                    let tv = self.mesh.tris[t];
                    for k in 0..3 {
                        let e = self.mesh.edge_id(tv[k], tv[(k + 1) % 3]).unwrap();
                        if self.mesh.edge_real[e] {
                            push_line(&mut lines, pts[c[k]], pts[c[(k + 1) % 3]], 1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 60));
                        }
                    }
                }
            }
            let hot: &[usize] = self.hover_curve.or(self.sel_curve).and_then(|c| self.cs.curve_edges.get(c)).map(|v| v.as_slice()).unwrap_or(&[]);
            for &(a, b, e) in &isl.bedges {
                let (w, c) = if hot.contains(&e) {
                    (3.0, Color32::WHITE)
                } else if let Some(&c) = tagged.get(&e) {
                    (2.2, c)
                } else if selected {
                    (2.0, C_SEL)
                } else {
                    (1.4, Color32::from_gray(225))
                };
                push_line(&mut lines, pts[a], pts[b], w, c);
            }
        }
        painter.add(Shape::mesh(fill));
        painter.add(Shape::mesh(lines));
        // where a piece covers itself: red, with a warning
        for &(ii, isl, _) in &all {
            let Some(parts) = self.crossed.get(ii).filter(|c| !c.is_empty()) else { continue };
            let mut red = egui::Mesh::default();
            let (mut mid, mut n) = (Vec2::ZERO, 0.0);
            for p in parts {
                let i0 = red.vertices.len() as u32;
                for &q in p {
                    let s = self.uv_to_screen(rect, isl.world(q));
                    red.colored_vertex(s, Color32::from_rgb(0xe0, 0x18, 0x18));
                    mid += s.to_vec2();
                    n += 1.0;
                }
                for k in 1..p.len() as u32 - 1 {
                    red.add_triangle(i0, i0 + k, i0 + k + 1);
                }
            }
            painter.add(Shape::mesh(red));
            let c = (mid / n).to_pos2();
            painter.circle_stroke(c, 13.0, Stroke::new(4.0, Color32::from_black_alpha(140)));
            painter.circle_stroke(c, 13.0, Stroke::new(2.0, C_WARN));
            let g = painter.layout_no_wrap("⚠ crosses over itself".into(), FontId::proportional(12.0), Color32::WHITE);
            let r = Align2::LEFT_CENTER.anchor_size(c + Vec2::new(18.0, 0.0), g.size()).expand2(Vec2::new(5.0, 2.0));
            painter.rect_filled(r, 3, Color32::from_rgb(0xb0, 0x20, 0x20));
            painter.galley(r.min + Vec2::new(5.0, 2.0), g, Color32::WHITE);
        }
        // markings drawn on the model, on the flat pieces (and their paper copies)
        let ms = Stroke::new(1.8, Color32::from_rgb(0x0c, 0x7a, 0x8a));
        for (_, a, b) in self.markings.iter().chain(self.copy_markings(&copies).iter()) {
            painter.line_segment([self.uv_to_screen(rect, *a), self.uv_to_screen(rect, *b)], ms);
        }
        // cut lines; red where they touch another piece or leave the fabric
        for &(ii, isl, copy) in &all {
            let bad = if copy { self.copy_bad.contains(&ii) } else { self.overlaps.iter().any(|&(a, b)| a == ii || b == ii) || self.outside.contains(&ii) };
            if !(self.show_allowance && pattern::has_allow(isl, f)) && !bad {
                continue;
            }
            for lp in pattern::cut_loops(isl, f) {
                let mut pts: Vec<Pos2> = lp.iter().map(|&p| self.uv_to_screen(rect, p)).collect();
                if let Some(&p0) = pts.first() {
                    pts.push(p0);
                }
                if bad {
                    painter.add(Shape::line(pts, Stroke::new(2.0, C_WARN)));
                } else {
                    painter.extend(Shape::dashed_line(&pts, Stroke::new(1.0, Color32::from_rgb(0xe8, 0xc8, 0x90)), 5.0, 3.0));
                }
            }
        }
        for &(ii, isl, copy) in &all {
            let (lo, hi) = isl.bbox_world();
            let c = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
            // grain line: parallel to the selvage (a paper copy shows it turned with the copy)
            let turn = if copy { isl.angle - self.islands[ii].angle } else { 0.0 };
            let gdir = [-turn.sin(), turn.cos()];
            let h = (hi[1] - lo[1]).max(1.0) * 0.3;
            let a = self.uv_to_screen(rect, [c[0] - gdir[0] * h, c[1] - gdir[1] * h]);
            let b = self.uv_to_screen(rect, [c[0] + gdir[0] * h, c[1] + gdir[1] * h]);
            let gs = Stroke::new(1.3, Color32::from_rgb(40, 70, 150));
            let grain = self.islands[ii].grain && !crate::scan::shows_up(&self.islands[ii]);
            if grain {
                painter.line_segment([a, b], gs);
            }
            let along = (b - a).normalized();
            let side = Vec2::new(-along.y, along.x);
            for (tip, d) in [(b, -along), (a, along)].into_iter().filter(|_| grain) {
                painter.line_segment([tip, tip + d * 7.0 + side * 4.0], gs);
                painter.line_segment([tip, tip + d * 7.0 - side * 4.0], gs);
            }
            let fs = (self.uv_zoom as f32 * 2.0).clamp(10.0, 18.0);
            let cs = self.uv_to_screen(rect, c);
            let mut label = self.piece_label(ii);
            if let Some(d) = isl.dir.filter(|_| !copy) {
                label.push_str(&format!("  {}°", whole_deg(d)));
            }
            let ink = Color32::from_rgb(0x14, 0x14, 0x14);
            painter.text(cs + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(fs), ink);
            if self.islands[ii].pin && !copy {
                painter.circle_filled(cs - Vec2::new(8.0, 0.0), 10.0, Color32::from_black_alpha(150));
                paint_pin(painter, cs - Vec2::new(8.0, 0.0), 1.0, Color32::from_rgb(0xff, 0xe0, 0x40));
            }
            // small second line: the piece's colour (fabric), and a mark when it is mirrored
            let mut sub = self.fabrics.get(isl.fabric).map(|f| f.name.clone()).unwrap_or_default();
            if isl.mirror {
                sub.push_str(" · ⇄ mirrored");
            }
            if copy {
                sub.push_str(" · paper copy");
            }
            painter.text(cs + Vec2::new(6.0, fs * 0.55 + 2.0), Align2::LEFT_TOP, sub, FontId::proportional((fs * 0.68).max(9.0)), Color32::from_rgb(0x30, 0x30, 0x30));
        }
        if self.show_labels {
            let fs = (self.uv_zoom as f32 * 1.6).clamp(9.0, 15.0);
            let moved = self.copy_marks(&copies);
            for mk in self.marks.iter().chain(moved.iter()) {
                let p = [mk.pos[0] + mk.normal[0] * 1.6, mk.pos[1] + mk.normal[1] * 1.6];
                painter.text(self.uv_to_screen(rect, p), Align2::CENTER_CENTER, &mk.label, FontId::proportional(fs), Color32::from_rgb(0xa0, 0x18, 0x08));
                let a = self.uv_to_screen(rect, mk.pos);
                let d = pattern::mark_allow(&self.islands, f, mk).max(0.5);
                let o = self.uv_to_screen(rect, [mk.pos[0] - mk.normal[0] * d, mk.pos[1] - mk.normal[1] * d]);
                painter.line_segment([a, o], Stroke::new(1.5, Color32::from_gray(230)));
            }
        }
        if self.show_side_len || self.show_bbox {
            self.draw_measures(painter, rect);
        }
        // where a printed piece continues on the next sheet: matching marks on both sheets
        let jc = Color32::from_rgb(0x5a, 0xa8, 0xff);
        let jfs = (self.uv_zoom as f32 * 1.4).clamp(9.0, 13.0);
        for j in &self.joins {
            let a = self.uv_to_screen(rect, j.a);
            let b = self.uv_to_screen(rect, j.b);
            for p in [a, b] {
                let s = 4.0;
                painter.add(Shape::convex_polygon(vec![p + Vec2::new(0.0, -s), p + Vec2::new(s, 0.0), p + Vec2::new(0.0, s), p + Vec2::new(-s, 0.0)], jc, Stroke::new(1.0, Color32::from_gray(20))));
            }
            let m = a + (b - a) * 0.5;
            let font = FontId::proportional(jfs);
            if j.vertical {
                painter.text(m - Vec2::new(6.0, 0.0), Align2::RIGHT_CENTER, format!("→ {}", j.far), font.clone(), jc);
                painter.text(m + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, format!("{} ←", j.near), font, jc);
            } else {
                painter.text(m - Vec2::new(0.0, 4.0), Align2::CENTER_BOTTOM, format!("↓ {}", j.far), font.clone(), jc);
                painter.text(m + Vec2::new(0.0, 4.0), Align2::CENTER_TOP, format!("{} ↑", j.near), font, jc);
            }
        }
        if self.islands.is_empty() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                if self.mesh.polys.is_empty() { "No model yet\nFile ▸ Open a model or project, or drop a file on the window\nCapture ▸ From photos: bring in paper patterns you photographed\nAvatar ▸ From measurements: fit a garment on a client's avatar" } else { if self.shut > 0 { "No flat pattern yet: this model is closed all around\nDraw a first line on it (K) and the pattern appears here" } else { "No pattern yet\nPress U to unwrap" } },
                FontId::proportional(15.0),
                Color32::from_gray(160),
            );
        }
    }

    // ------------------------------------------------------------ popup menus (U, Ctrl E, right click)

    pub(super) fn popup_menu(&mut self, ctx: &egui::Context) {
        let Some((kind, pos)) = self.popup else { return };
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("popup_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos + Vec2::new(-20.0, -10.0))
            .show(ctx, |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    ui.set_min_width(190.0);
                    let mut item = |ui: &mut egui::Ui, label: &str| -> bool {
                        let c = ui.add(egui::Button::new(label).frame(false)).clicked();
                        if c {
                            close = true;
                        }
                        c
                    };
                    match kind {
                        PopupKind::Unwrap => {
                            ui.label(egui::RichText::new("Pattern").strong());
                            ui.separator();
                            if item(ui, "Unwrap") {
                                self.unwrap_all(true);
                            }
                            if item(ui, "Optimize (true lengths)") {
                                self.optimize_all();
                            }
                            if item(ui, "Pack on fabric") {
                                self.pack_all();
                            }
                            ui.separator();
                            if item(ui, "Rename piece    F2") {
                                self.start_rename();
                            }
                            if item(ui, "Rotate selected 90°") {
                                if let Some(i) = self.selected_pieces().first().copied() {
                                    self.rotate_piece_90(i);
                                }
                            }
                            if item(ui, "Mirror selected pieces") {
                                self.mirror_selected();
                            }
                            let ids = self.piece_targets();
                            let pinned = !ids.is_empty() && ids.iter().all(|&i| self.islands[i].pin);
                            if item(ui, if pinned { "Unpin selected pieces" } else { "Pin selected pieces (packing skips them)" }) {
                                self.set_pin(&ids, !pinned);
                            }
                            if self.selected_pieces().iter().any(|&i| self.islands[i].scan.is_some()) {
                                ui.separator();
                                if self.can_change_photos() && item(ui, "Change in Ferret Capture…") {
                                    self.change_photos();
                                }
                                if item(ui, "Copy photo piece") {
                                    self.copy_scans(false);
                                }
                                if item(ui, "Copy photo piece mirrored") {
                                    self.copy_scans(true);
                                }
                                if item(ui, "Remove photo piece    Del") {
                                    self.remove_scans();
                                }
                            }
                        }
                        PopupKind::Model => {
                            ui.label(egui::RichText::new("Model").strong());
                            ui.separator();
                            for (label, m) in [("Draw a seam    K", DrawMode::Draw), ("Draw a straight seam", DrawMode::Straight), ("Cut all the way around", DrawMode::Around)] {
                                if item(ui, label) {
                                    self.draw_mode = m;
                                    self.set_tool(Tool::Seam);
                                }
                            }
                            if item(ui, "Suggest seams along sharp edges") {
                                self.suggest_seams();
                            }
                            if item(ui, "Copy seams to the other side") {
                                self.mirror_all_seams();
                            }
                            ui.separator();
                            if item(ui, "Rename piece    F2") {
                                self.start_rename();
                            }
                            if item(ui, "Unwrap    U") {
                                self.unwrap_all(true);
                            }
                            if item(ui, "Remove all seams") {
                                self.clear_all_seams();
                            }
                        }
                        PopupKind::Curve { ci, k, leg, f, cross } => {
                            if self.curve_menu(ui, ci, k, (leg, f), cross) {
                                close = true;
                            }
                        }
                    }
                });
            });
        let clicked_outside =
            ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_interact_pos().map(|p| !area.response.rect.contains(p)).unwrap_or(false);
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        if close || clicked_outside || esc {
            self.popup = None;
        }
    }

    // ------------------------------------------------------------ --screenshot

    pub(super) fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else { return };
        ctx.request_repaint();
        if shot.done {
            return;
        }
        shot.frames += 1;
        if shot.frames >= 120 && !shot.requested {
            shot.requested = true;
            let slot = shot.image.clone();
            ctx.request_screenshot(move |img| {
                *slot.lock().unwrap() = Some(img);
            });
        }
        let img = shot.image.lock().unwrap().take();
        if let Some(img) = img {
            save_image(&img, &shot.path);
            shot.done = true;
            self.quit_ok = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if shot.frames > 1200 {
            eprintln!("screenshot never arrived");
            shot.done = true;
            self.quit_ok = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// For each polygon: how many others that look the same way are less than 4.5 cm above it.
pub(super) fn layers_over(s: &crate::surface::Surf) -> Vec<u8> {
    let m = &s.mesh;
    let above = |c: mesh::V3, n: mesh::V3| -> u8 {
        let (mut up, mut found) = (0.002, 0);
        while let Some((d, q)) = s.ray(mesh::add(c, mesh::scale(n, up)), n) {
            up += d + 0.002;
            if up > 4.5 || found == 3 || mesh::dot(m.tri_normal[q.tri], n) < 0.3 {
                break;
            }
            found += 1;
        }
        found
    };
    let one = |p: usize| -> u8 {
        let c = m.polys[p].iter().fold([0.0; 3], |c, &v| mesh::add(c, m.pos[v]));
        let c = mesh::scale(c, 1.0 / m.polys[p].len().max(1) as f64);
        let n = m.poly_normal(p);
        // (one that is only partly covered as well)
        m.polys[p].iter().map(|&v| mesh::add(mesh::scale(m.pos[v], 0.85), mesh::scale(c, 0.15))).chain([c]).map(|q| above(q, n)).max().unwrap_or(0)
    };
    let n = m.polys.len();
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).clamp(1, 8);
    let mut out = vec![0u8; n];
    let part = n.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (i, o) in out.chunks_mut(part).enumerate() {
            let one = &one;
            sc.spawn(move || o.iter_mut().enumerate().for_each(|(k, x)| *x = one(i * part + k)));
        }
    });
    out
}

pub(super) fn save_image(img: &egui::ColorImage, path: &std::path::Path) {
    let [w, h] = img.resolution();
    let mut buf = Vec::with_capacity(w * h * 4);
    for p in img.pixels() {
        buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match image::RgbaImage::from_raw(w as u32, h as u32, buf) {
        Some(im) => {
            if let Err(e) = im.save(path) {
                eprintln!("screenshot save failed: {e}");
            }
        }
        None => eprintln!("screenshot buffer size mismatch"),
    }
}
