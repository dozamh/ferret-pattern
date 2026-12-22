//! The two editors (3D viewport and pattern), popup menus and the --screenshot capture.

use super::*;
use crate::view3d;
use egui::{Align2, FontId, Shape, StrokeKind};

type Proj = Vec<Option<(Pos2, f64)>>;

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
                child
                    .selectable_value(&mut self.sel_mode, SelMode::Edge, "╱ Edges")
                    .on_hover_text("Click edges to select them (Tab)");
                child
                    .selectable_value(&mut self.sel_mode, SelMode::Piece, "◩ Pieces")
                    .on_hover_text("Click the model to select whole pieces (Tab)");
                child.separator();
                child.toggle_value(&mut self.show_grain3d, "⇡ Grain").on_hover_text("Small arrows printed on each face show which way the fabric grain runs");
                child.toggle_value(&mut self.show_letters3d, "A Letters").on_hover_text("Show the seam letters on the model");
                child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut self.shade3, Shade3::Stretch, "Stretch");
                    ui.selectable_value(&mut self.shade3, Shade3::Pieces, "Colours");
                    ui.selectable_value(&mut self.shade3, Shade3::Solid, "Solid");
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
        let on_widget = |p: Pos2| p.distance(gizmo_c) <= gizmo_r || p.distance(pan_btn) <= 14.0 || p.distance(zoom_btn) <= 14.0;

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
            let mmb_like = mmb_down || (self.emulate_mmb && mods.alt && lmb_down);
            // left drag on empty space: orbit (on the model: selection box) · right drag: pan
            let (_, proj0, _) = self.project_all(rect);
            let on_mesh = self.tri_at(&proj0, origin).is_some();
            let nav = |mods: egui::Modifiers| {
                if mods.shift {
                    Drag3::Pan
                } else if mods.command {
                    Drag3::Zoom
                } else {
                    Drag3::Orbit
                }
            };
            self.drag3 = if origin.distance(gizmo_c) <= gizmo_r && lmb_down {
                Drag3::Gizmo
            } else if origin.distance(pan_btn) <= 14.0 && lmb_down {
                Drag3::Pan
            } else if origin.distance(zoom_btn) <= 14.0 && lmb_down {
                Drag3::Zoom
            } else if mmb_like || (lmb_down && !on_mesh) {
                nav(mods)
            } else if rmb_down {
                Drag3::Pan
            } else if lmb_down && self.tool == Tool::SeamBrush {
                self.push_undo();
                Drag3::Paint { clear: mods.command, last: None }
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

        // hover
        self.hover_edge = None;
        let mut hover_piece3 = None;
        if let Some(p) = pointer {
            if hovered && !navigating && !on_widget(p) && self.popup.is_none() && self.rename.is_none() {
                if self.sel_mode == SelMode::Piece && self.tool == Tool::Select {
                    hover_piece3 = self.tri_at(&proj, p).and_then(|t| self.piece_of_tri(t));
                    self.hover_piece = hover_piece3;
                } else {
                    self.hover_edge = self.pick_edge(&proj, &front, p);
                    self.hover_piece = self.tri_at(&proj, p).and_then(|t| self.piece_of_tri(t));
                }
            }
        }
        // Maya-style: with an edge picked, holding Shift previews the shortest path to the hovered edge
        let edge_mode = self.tool == Tool::SeamBrush || self.sel_mode == SelMode::Edge;
        match (self.active_edge, self.hover_edge) {
            (Some(a), Some(h)) if edge_mode && mods.shift && !mods.alt && !navigating && a != h => {
                let fresh = !matches!(&self.path_preview, Some((pa, ph, _)) if *pa == a && *ph == h);
                if fresh {
                    let path = self.edge_path(a, h);
                    self.path_preview = Some((a, h, path));
                }
            }
            _ => self.path_preview = None,
        }
        // with mirror cuts on, show the twin of the hovered edge too
        self.hover_twin = None;
        if self.sym_on {
            self.ensure_sym_map();
            self.hover_twin = self.hover_edge.and_then(|e| self.mirror_edge(e));
        }

        if resp.clicked_by(egui::PointerButton::Primary) {
            if let Some(p) = pointer {
                if let Some(axis) = self.gizmo_hit(&basis, gizmo_c, gizmo_r, p) {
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
                } else if self.sel_mode == SelMode::Piece && self.tool == Tool::Select {
                    self.click_piece(hover_piece3, mods);
                } else {
                    self.click_edge(mods);
                }
            }
        }
        if resp.double_clicked() && self.sel_mode == SelMode::Piece && hover_piece3.is_some() {
            self.start_rename();
        }
        // three clicks on an edge: the whole loop around the model (same as Alt click)
        if resp.triple_clicked() && !(self.sel_mode == SelMode::Piece && self.tool == Tool::Select) && self.hover_edge.is_some() {
            let mut m = mods;
            m.alt = true;
            self.click_edge(m);
        }
        if let Drag3::Paint { clear, last } = self.drag3 {
            if resp.dragged() {
                if let Some(e) = self.hover_edge {
                    let run = match last {
                        Some(l) if l != e => self.edge_path(l, e),
                        _ => vec![e],
                    };
                    for x in run {
                        self.set_seam(x, !clear);
                    }
                    self.drag3 = Drag3::Paint { clear, last: Some(e) };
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
                Drag3::Paint { .. } => self.seams_changed(),
                Drag3::Box(o) => {
                    if let Some(p) = pointer {
                        self.box_select_3d(Rect::from_two_pos(o, p), &proj, &front, mods);
                    }
                }
                _ => {}
            }
        }

        self.draw_mesh(&painter, rect, &proj, &front, hover_piece3);
        self.draw_path_preview(&painter, &proj, &front);
        if self.show_letters3d {
            self.draw_letters3d(&painter, &proj, &front);
        }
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
        self.draw_gizmo(&painter, &basis, gizmo_c, gizmo_r, pan_btn, zoom_btn, pointer);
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
                self.mesh.polys.len(),
                self.mesh.name,
                match (self.tool, self.sel_mode) {
                    (Tool::SeamBrush, _) => "Seam tool",
                    (_, SelMode::Edge) => "Edge select",
                    (_, SelMode::Piece) => "Piece select",
                },
                if self.sym_on { format!(" · Mirror {}", ["X", "Y", "Z"][self.sym_axis]) } else { String::new() }
            ),
            FontId::proportional(12.0),
            Color32::from_gray(170),
        );
        if let Some(p) = pointer.filter(|_| hovered && !navigating) {
            let tip = if let Some(i) = hover_piece3 {
                Some(self.piece_label(i))
            } else if let Some(e) = self.hover_edge.filter(|&e| self.seams[e]) {
                self.chains.iter().find(|c| c.edges.contains(&e)).map(|c| format!("seam {} · {}", c.label, self.fmt_len(c.length)))
            } else {
                None
            };
            if let Some(t) = tip {
                painter.text(p + Vec2::new(14.0, -14.0), Align2::LEFT_BOTTOM, t, FontId::proportional(12.0), Color32::WHITE);
            }
        }
        if resp.secondary_clicked() && self.modal.is_none() {
            if let Some(p) = pointer {
                self.popup = Some((PopupKind::Seam, p));
            }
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
        if self.sel_mode == SelMode::Piece && self.tool == Tool::Select {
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
            return;
        }
        if !mods.shift && !mods.command {
            self.sel.iter_mut().for_each(|s| *s = false);
        }
        for e in 0..self.mesh.edges.len() {
            if !self.mesh.edge_real[e] {
                continue;
            }
            let [a, b] = self.mesh.edges[e];
            let vis = self.mesh.edge_tris[e].iter().any(|&t| front[t]);
            if let (Some((pa, _)), Some((pb, _))) = (proj[a], proj[b]) {
                if vis && r.contains(pa) && r.contains(pb) {
                    self.sel[e] = !mods.command;
                }
            }
        }
    }

    fn click_edge(&mut self, mods: egui::Modifiers) {
        let Some(e) = self.hover_edge else {
            // a click on empty space clears the selection (with either tool)
            if !mods.shift {
                self.deselect(Area::View3D);
            }
            return;
        };
        // Shift: the whole shortest path from the last picked edge (as previewed)
        let path = mods.shift && !mods.alt && self.active_edge.is_some_and(|a| a != e);
        let run: Vec<usize> = if mods.alt {
            self.edge_loop(e)
        } else if path {
            match &self.path_preview {
                Some((a, h, p)) if Some(*a) == self.active_edge && *h == e => p.clone(),
                _ => self.edge_path(self.active_edge.unwrap(), e),
            }
        } else {
            vec![e]
        };
        match self.tool {
            Tool::Select => {
                if mods.command && !mods.alt {
                    // Ctrl: add or remove one edge
                    self.sel[e] = !self.sel[e];
                } else {
                    if !(mods.shift || mods.command) {
                        self.sel.iter_mut().for_each(|s| *s = false);
                    }
                    for x in run {
                        self.sel[x] = true;
                    }
                }
                self.active_edge = Some(e);
            }
            Tool::SeamBrush => {
                self.push_undo();
                let on = if mods.command {
                    false
                } else if mods.alt || path {
                    // a Shift path (or loop) that runs along seams already cut removes them
                    !run.iter().all(|&x| self.seams[x] || !self.mesh.edge_real[x])
                } else {
                    !self.seams[e]
                };
                for x in run {
                    self.set_seam(x, on);
                }
                self.active_edge = Some(e);
                self.seams_changed();
            }
        }
        self.path_preview = None;
    }

    fn pick_edge(&self, proj: &Proj, front: &[bool], p: Pos2) -> Option<usize> {
        let m = &self.mesh;
        let mut surf = f64::INFINITY;
        for tri in &m.tris {
            if let (Some(a), Some(b), Some(c)) = (proj[tri[0]], proj[tri[1]], proj[tri[2]]) {
                if let Some(w) = view3d::in_tri(p, a.0, b.0, c.0) {
                    let z = a.1 * w[0] as f64 + b.1 * w[1] as f64 + c.1 * w[2] as f64;
                    surf = surf.min(z);
                }
            }
        }
        let tol = self.cam.dist * 0.02;
        let mut best = None;
        let mut best_d = 9.0f32;
        for e in 0..m.edges.len() {
            if !m.edge_real[e] {
                continue;
            }
            let [a, b] = m.edges[e];
            let (Some((pa, za)), Some((pb, zb))) = (proj[a], proj[b]) else { continue };
            let (d, t) = view3d::seg_dist(p, pa, pb);
            if d >= best_d {
                continue;
            }
            if surf.is_finite() && !m.edge_tris[e].iter().any(|&t| front[t]) {
                continue;
            }
            let z = za + (zb - za) * t as f64;
            if surf.is_finite() && z > surf + tol {
                continue;
            }
            best_d = d;
            best = Some(e);
        }
        best
    }

    fn draw_mesh(&self, painter: &egui::Painter, rect: Rect, proj: &Proj, front: &[bool], hover_piece: Option<usize>) {
        let m = &self.mesh;
        let basis = self.cam.basis();
        let basis_ref = &basis;
        let grain = self.show_grain3d && self.unfolded;
        // triangles still to draw per face; the arrow goes on top of the last one
        let mut left = vec![0usize; m.polys.len()];
        let mut parea = vec![0.0f64; m.polys.len()];
        if grain {
            for (t, tri) in m.tris.iter().enumerate() {
                parea[m.tri_poly[t]] += m.tri_area[t];
                if proj[tri[0]].is_some() && proj[tri[1]].is_some() && proj[tri[2]].is_some() {
                    left[m.tri_poly[t]] += 1;
                }
            }
        }
        let mut order: Vec<(f64, usize)> = Vec::with_capacity(m.tris.len());
        for (t, tri) in m.tris.iter().enumerate() {
            if let (Some(a), Some(b), Some(c)) = (proj[tri[0]], proj[tri[1]], proj[tri[2]]) {
                order.push(((a.1 + b.1 + c.1) / 3.0, t));
            }
        }
        // faces turned away first (they are always behind a front face of the same surface),
        // then far to near
        order.sort_by(|a, b| front[a.1].cmp(&front[b.1]).then(b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal)));
        let mut out = egui::Mesh::default();
        let light = mesh::norm(mesh::add(mesh::scale(basis.f, -1.0), mesh::scale(basis.u, 0.35)));
        let piece_mode = self.sel_mode == SelMode::Piece && self.tool == Tool::Select;
        for &(_, t) in &order {
            let tri = m.tris[t];
            let lam = mesh::dot(m.tri_normal[t], light).abs() as f32;
            let k = if front[t] { 0.35 + 0.65 * lam } else { 0.25 + 0.3 * lam };
            let (ii, lt) = self.tri_island.get(t).copied().unwrap_or((usize::MAX, 0));
            let has = ii != usize::MAX && ii < self.islands.len();
            let base = match self.shade3 {
                Shade3::Pieces if has => piece_color_of(ii, &self.islands[ii]),
                Shade3::Stretch if has => rgb(unfold::stretch_color(self.islands[ii].stretch[lt])),
                _ => Color32::from_gray(200),
            };
            let mut col = shade(base, k);
            if !front[t] {
                col = Color32::from_rgb((col.r() as f32 * 0.9 + 20.0) as u8, (col.g() as f32 * 0.7) as u8, (col.b() as f32 * 0.7) as u8);
            }
            if has && self.isl_sel.get(ii).copied().unwrap_or(false) {
                col = Color32::from_rgb(
                    (col.r() as f32 * 0.6 + 255.0 * 0.4) as u8,
                    (col.g() as f32 * 0.6 + 160.0 * 0.4) as u8,
                    (col.b() as f32 * 0.6) as u8,
                );
            } else if has && hover_piece == Some(ii) {
                col = shade(col, 1.25);
            }
            let i0 = out.vertices.len() as u32;
            for &v in &tri {
                out.colored_vertex(proj[v].unwrap().0, col);
            }
            out.add_triangle(i0, i0 + 1, i0 + 2);
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                let e = m.edge_id(a, b).unwrap();
                if !m.edge_real[e] {
                    continue;
                }
                let hover = Some(e) == self.hover_edge || Some(e) == self.hover_twin;
                let (w, c) = if self.sel[e] && !piece_mode {
                    (2.4, if hover { Color32::from_rgb(0xff, 0xd0, 0x60) } else { C_SEL })
                } else if hover {
                    (2.4, Color32::WHITE)
                } else if self.seams[e] {
                    (2.2, C_SEAM)
                } else if m.edge_tris[e].len() == 1 {
                    (1.4, Color32::from_rgb(0x20, 0x20, 0x20))
                } else {
                    (1.0, Color32::from_rgba_unmultiplied(0, 0, 0, if piece_mode { 50 } else { 90 }))
                };
                push_line(&mut out, proj[a].unwrap().0, proj[b].unwrap().0, w, c);
            }
            // grain arrow lying flat on the face, drawn once the whole face is drawn
            if grain {
                let p = m.tri_poly[t];
                left[p] -= 1;
                if left[p] == 0 && front[t] && has {
                    self.face_arrow(&mut out, basis_ref, rect, t, p, parea[p], col);
                }
            }
        }
        painter.add(Shape::mesh(out));
    }

    /// Direction on the surface of triangle t that runs along the fabric grain (pattern +Y).
    fn grain_dir(&self, t: usize) -> Option<[f64; 3]> {
        let (ii, lt) = *self.tri_island.get(t)?;
        let isl = self.islands.get(ii)?;
        let c = isl.corner.get(lt)?;
        let w = [isl.world_uv(c[0]), isl.world_uv(c[1]), isl.world_uv(c[2])];
        let e1 = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let e2 = [w[2][0] - w[0][0], w[2][1] - w[0][1]];
        let det = e1[0] * e2[1] - e1[1] * e2[0];
        if det.abs() < 1e-12 {
            return None;
        }
        let (a, b) = (-e2[0] / det, e1[0] / det);
        let m = &self.mesh;
        let tv = m.tris[t];
        let p0 = m.pos[tv[0]];
        let d3 = mesh::add(mesh::scale(mesh::sub(m.pos[tv[1]], p0), a), mesh::scale(mesh::sub(m.pos[tv[2]], p0), b));
        if mesh::len(d3) < 1e-12 {
            return None;
        }
        Some(mesh::norm(d3))
    }

    /// A small arrow printed flat on face p, like a grain mark on the cloth.
    #[allow(clippy::too_many_arguments)]
    fn face_arrow(&self, out: &mut egui::Mesh, basis: &view3d::Basis, rect: Rect, t: usize, p: usize, area: f64, face_col: Color32) {
        let m = &self.mesh;
        let Some(d) = self.grain_dir(t) else { return };
        let poly = &m.polys[p];
        let mut c = [0.0; 3];
        for &v in poly {
            c = mesh::add(c, m.pos[v]);
        }
        let c = mesh::scale(c, 1.0 / poly.len() as f64);
        let n = m.tri_normal[t];
        let side = mesh::norm(mesh::cross(n, d));
        let l = area.sqrt() * 0.3;
        let lift = mesh::scale(n, l * 0.01);
        let at = |k: f64, s: f64| mesh::add(mesh::add(c, lift), mesh::add(mesh::scale(d, k * l), mesh::scale(side, s * l)));
        let pts = [at(-1.0, 0.0), at(1.0, 0.0), at(0.45, 0.4), at(0.45, -0.4)];
        let mut sp = [Pos2::ZERO; 4];
        for (k, q) in pts.iter().enumerate() {
            match self.cam.project(basis, rect, *q) {
                Some((s, _)) => sp[k] = s,
                None => return,
            }
        }
        if (sp[1] - sp[0]).length() < 6.0 {
            return;
        }
        let col = shade(face_col, 0.55);
        push_line(out, sp[0], sp[1], 1.3, col);
        push_line(out, sp[1], sp[2], 1.3, col);
        push_line(out, sp[1], sp[3], 1.3, col);
    }

    fn draw_path_preview(&self, painter: &egui::Painter, proj: &Proj, front: &[bool]) {
        let Some((_, _, path)) = &self.path_preview else { return };
        let m = &self.mesh;
        // with the Seam tool, a path along seams already cut will remove them: shown in white
        let removes = self.tool == Tool::SeamBrush && path.iter().all(|&e| self.seams[e] || !m.edge_real[e]);
        let col = if removes { Color32::from_gray(245) } else { self.path_color };
        let mut out = egui::Mesh::default();
        let mut edges = path.clone();
        if self.sym_on {
            edges.extend(path.iter().filter_map(|&e| self.mirror_edge(e)));
        }
        for &e in &edges {
            if !m.edge_tris[e].iter().any(|&t| front[t]) {
                continue;
            }
            let [a, b] = m.edges[e];
            if let (Some(pa), Some(pb)) = (proj[a], proj[b]) {
                push_line(&mut out, pa.0, pb.0, 4.0, Color32::from_rgba_unmultiplied(0, 0, 0, 120));
                push_line(&mut out, pa.0, pb.0, 2.2, col);
            }
        }
        painter.add(Shape::mesh(out));
    }

    fn draw_letters3d(&self, painter: &egui::Painter, proj: &Proj, front: &[bool]) {
        let m = &self.mesh;
        for c in &self.chains {
            if c.edges.is_empty() {
                continue;
            }
            let e = c.edges[c.edges.len() / 2];
            if !m.edge_tris[e].iter().any(|&t| front[t]) {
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
                if let Some(p) = pointer {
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

        self.draw_pattern(&painter, rect);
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
                        isl.angle.to_degrees().rem_euclid(360.0)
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
                    }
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
                            let (a, b) = (isl.vert_global[lp[k]], isl.vert_global[lp[(k + 1) % n]]);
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
                let col = match self.shade2 {
                    Shade2::Pieces => shade(base, if selected { 1.05 } else if hover { 0.92 } else { 0.8 }),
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
                    let tv = self.mesh.tris[isl.tris[lt]];
                    for k in 0..3 {
                        let e = self.mesh.edge_id(tv[k], tv[(k + 1) % 3]).unwrap();
                        if self.mesh.edge_real[e] {
                            push_line(&mut lines, pts[c[k]], pts[c[(k + 1) % 3]], 1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 60));
                        }
                    }
                }
            }
            for &(a, b, e) in &isl.bedges {
                let (w, c) = if self.sel.get(e).copied().unwrap_or(false) {
                    (3.0, C_SEL)
                } else if Some(e) == self.hover_edge {
                    (3.0, Color32::WHITE)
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
        // cut lines; red where they touch another piece or leave the fabric
        for &(ii, isl, copy) in &all {
            let bad = if copy { self.copy_bad.contains(&ii) } else { self.overlaps.iter().any(|&(a, b)| a == ii || b == ii) || self.outside.contains(&ii) };
            if !(self.show_allowance && pattern::allow_of(isl, f) > 0.0) && !bad {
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
            painter.line_segment([a, b], gs);
            let along = (b - a).normalized();
            let side = Vec2::new(-along.y, along.x);
            for (tip, d) in [(b, -along), (a, along)] {
                painter.line_segment([tip, tip + d * 7.0 + side * 4.0], gs);
                painter.line_segment([tip, tip + d * 7.0 - side * 4.0], gs);
            }
            let fs = (self.uv_zoom as f32 * 2.0).clamp(10.0, 18.0);
            let cs = self.uv_to_screen(rect, c);
            let mut label = self.piece_label(ii);
            if let Some(d) = isl.dir.filter(|_| !copy) {
                label.push_str(&format!("  {d:.0}°"));
            }
            let ink = Color32::from_rgb(0x14, 0x14, 0x14);
            painter.text(cs + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(fs), ink);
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
                let d = self.islands.get(mk.island).map(|i| pattern::allow_of(i, f)).unwrap_or(f.allowance).max(0.5);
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
                if self.mesh.polys.is_empty() { "No model yet\nFile ▸ Open a model or project, or drop a file on the window" } else { "No pattern yet\nCut seams in the 3D view, then press U ▸ Unwrap" },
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
                            ui.separator();
                            if item(ui, "Mark seam") {
                                self.mark_selected(true);
                            }
                            if item(ui, "Clear seam") {
                                self.mark_selected(false);
                            }
                        }
                        PopupKind::Seam => {
                            ui.label(egui::RichText::new("Model").strong());
                            ui.separator();
                            if item(ui, "Mark seam") {
                                self.mark_selected(true);
                            }
                            if item(ui, "Clear seam") {
                                self.mark_selected(false);
                            }
                            if item(ui, "Select loop of active edge") {
                                if let Some(e) = self.active_edge {
                                    for x in self.edge_loop(e) {
                                        self.sel[x] = true;
                                    }
                                }
                            }
                            if item(ui, "Auto seams by angle") {
                                self.auto_seams();
                            }
                            if item(ui, "Copy seams to the mirrored side") {
                                self.mirror_all_seams();
                            }
                            ui.separator();
                            if item(ui, "Rename piece    F2") {
                                self.start_rename();
                            }
                            if item(ui, "Unwrap") {
                                self.unwrap_all(true);
                            }
                            if item(ui, "Clear all seams") {
                                self.clear_all_seams();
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
            let [w, h] = img.resolution();
            let mut buf = Vec::with_capacity(w * h * 4);
            for p in img.pixels() {
                buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
            }
            if let Some(dir) = shot.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                Some(im) => {
                    if let Err(e) = im.save(&shot.path) {
                        eprintln!("screenshot save failed: {e}");
                    }
                }
                None => eprintln!("screenshot buffer size mismatch"),
            }
            shot.done = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if shot.frames > 1200 {
            eprintln!("screenshot never arrived");
            shot.done = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
