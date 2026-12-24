//! Print preview: every printer sheet laid out as separate pages with the unprintable border,
//! so you can see how a big piece is split across the paper (the piece itself stays whole).

use super::*;
use egui::{Align2, FontId, Shape, StrokeKind};

impl App {
    pub(super) fn print_preview_window(&mut self, ctx: &egui::Context) {
        if !self.show_print {
            return;
        }
        let mut open = true;
        let jobs = self.print_jobs();
        egui::Window::new("Print preview")
            .id(egui::Id::unique("print_preview_window"))
            .open(&mut open)
            .default_size(Vec2::new(720.0, 560.0))
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                if jobs.is_empty() {
                    ui.label("No paper sheets yet: set a fabric to Paper, or turn on Export to paper in its card.");
                    return;
                }
                if self.print_job >= jobs.len() {
                    self.print_job = 0;
                }
                let pr = self.fabric.printer;
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("print_job")
                        .selected_text(self.fabrics[jobs[self.print_job].0].name.clone())
                        .show_ui(ui, |ui| {
                            for (j, (k, ..)) in jobs.iter().enumerate() {
                                let label = format!("{}{}", self.fabrics[*k].name, if self.fabrics[*k].has_preview() { " (paper copy)" } else { "" });
                                ui.selectable_value(&mut self.print_job, j, label);
                            }
                        });
                    ui.label("Zoom");
                    ui.add(egui::Slider::new(&mut self.print_zoom, 0.3..=3.0).show_value(false));
                    if ui.button("Export (one PDF)…").clicked() {
                        self.export_pdf(None);
                    }
                });
                let (k, islands, marks, cv, lines) = &jobs[self.print_job];
                let fb = &self.fabrics[*k];
                let cells = pattern::paper_cells(islands, &self.fabric, cv, *k);
                let joins = pattern::paper_joins(islands, &self.fabric, cv, *k);
                let total: usize = jobs.iter().map(|(k, i, _, c, _)| pattern::paper_cells(i, &self.fabric, c, *k).len()).sum();
                let first: usize = jobs[..self.print_job].iter().map(|(k, i, _, c, _)| pattern::paper_cells(i, &self.fabric, c, *k).len()).sum();
                ui.label(
                    egui::RichText::new(format!(
                        "{} sheets of {} · grey border = where the printer cannot print ({:.0}/{:.0}/{:.0}/{:.0} mm) · cut along the thin line and tape the sheets together by their corner names",
                        cells.len(),
                        fb.paper_name(),
                        pr.margin[0] * 10.0,
                        pr.margin[1] * 10.0,
                        pr.margin[2] * 10.0,
                        pr.margin[3] * 10.0
                    ))
                    .small()
                    .weak(),
                );
                let (pw, ph) = fb.sheet();
                let (pw, ph) = (pw * 10.0, ph * 10.0);
                let (ml, mt) = (pr.margin[3] * 10.0, pr.margin[0] * 10.0);
                let (r0, c0) = (cells.iter().map(|c| c.0).min().unwrap_or(0), cells.iter().map(|c| c.1).min().unwrap_or(0));
                let (r1, c1) = (cells.iter().map(|c| c.0).max().unwrap_or(0), cells.iter().map(|c| c.1).max().unwrap_or(0));
                let z = self.print_zoom as f32 * 0.6; // px per mm
                let gap = 14.0;
                let size = Vec2::new(((c1 - c0 + 1) as f32) * (pw as f32 * z + gap) + gap, ((r1 - r0 + 1) as f32) * (ph as f32 * z + gap) + gap);
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    let (resp, painter) = ui.allocate_painter(size, Sense::hover());
                    let origin = resp.rect.min;
                    painter.rect_filled(resp.rect, 0, Color32::from_rgb(0x2a, 0x2a, 0x2a));
                    for (idx, &(r, c)) in cells.iter().enumerate() {
                        let page_min = origin + Vec2::new(gap + (c - c0) as f32 * (pw as f32 * z + gap), gap + (r - r0) as f32 * (ph as f32 * z + gap));
                        let page = Rect::from_min_size(page_min, Vec2::new(pw as f32 * z, ph as f32 * z));
                        let (a, b) = cv.cell_rect(r, c);
                        let (tw, th) = ((b[0] - a[0]) * 10.0, (b[1] - a[1]) * 10.0);
                        let tile = Rect::from_min_size(page_min + Vec2::new(ml as f32 * z, mt as f32 * z), Vec2::new(tw as f32 * z, th as f32 * z));
                        let to = |p: V2| -> Pos2 { tile.min + Vec2::new(((p[0] - a[0]) * 10.0) as f32 * z, ((b[1] - p[1]) * 10.0) as f32 * z) };
                        painter.rect_filled(page.translate(Vec2::new(3.0, 3.0)), 0, Color32::from_black_alpha(90));
                        painter.rect_filled(page, 0, Color32::from_rgb(0xdc, 0xdc, 0xdc));
                        painter.rect_filled(tile, 0, Color32::WHITE);
                        let clip = painter.with_clip_rect(tile.intersect(resp.rect));
                        for (i, isl) in islands.iter().enumerate().filter(|(_, i)| i.fabric == *k) {
                            let allow = pattern::has_allow(isl, &self.fabric);
                            for (lp, cut) in pattern::outlines(isl, &self.fabric) {
                                let cut: Vec<Pos2> = cut.iter().map(|p| to(*p)).collect();
                                clip.add(Shape::closed_line(cut, Stroke::new(1.2, Color32::BLACK)));
                                if allow {
                                    let mut st: Vec<Pos2> = lp.iter().map(|p| to(*p)).collect();
                                    if let Some(f) = st.first().copied() {
                                        st.push(f);
                                    }
                                    clip.extend(Shape::dashed_line(&st, Stroke::new(0.8, Color32::from_gray(90)), 5.0, 3.0));
                                }
                            }
                            let (lo, hi) = isl.bbox_world();
                            let cpos = to([(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5]);
                            if let Some(col) = isl.color {
                                clip.rect_filled(Rect::from_center_size(cpos - Vec2::new(8.0, 0.0), Vec2::splat(7.0)), 0, Color32::from_rgb(col[0], col[1], col[2]));
                            }
                            clip.text(cpos, Align2::LEFT_CENTER, pattern::piece_name(i, isl), FontId::proportional(11.0), Color32::from_gray(30));
                        }
                        for (_, la, lb) in lines.iter() {
                            clip.line_segment([to(*la), to(*lb)], Stroke::new(1.0, Color32::from_rgb(12, 122, 138)));
                        }
                        for mk in marks.iter() {
                            let p = to([mk.pos[0] + mk.normal[0] * 1.2, mk.pos[1] + mk.normal[1] * 1.2]);
                            clip.text(p, Align2::CENTER_CENTER, &mk.label, FontId::proportional(10.0), Color32::from_rgb(192, 48, 32));
                        }
                        for j in &joins {
                            for p in [j.a, j.b] {
                                let q = to(p);
                                clip.add(Shape::convex_polygon(vec![q + Vec2::new(0.0, -3.0), q + Vec2::new(3.0, 0.0), q + Vec2::new(0.0, 3.0), q + Vec2::new(-3.0, 0.0)], Color32::BLACK, Stroke::NONE));
                            }
                        }
                        painter.rect_stroke(tile, 0, Stroke::new(1.0, Color32::from_gray(150)), StrokeKind::Middle);
                        // corner crosshairs named like the grid points they sit on
                        let corners = [(tile.left_top(), r, c), (tile.right_top(), r, c + 1), (tile.left_bottom(), r + 1, c), (tile.right_bottom(), r + 1, c + 1)];
                        for (q, rr, cc) in corners {
                            let s = Stroke::new(1.0, Color32::BLACK);
                            painter.line_segment([q - Vec2::new(6.0, 0.0), q + Vec2::new(6.0, 0.0)], s);
                            painter.line_segment([q - Vec2::new(0.0, 6.0), q + Vec2::new(0.0, 6.0)], s);
                            painter.circle_stroke(q, 3.0, s);
                            let right = q.x > tile.center().x;
                            let below = q.y > tile.center().y;
                            let off = Vec2::new(if right { -5.0 } else { 5.0 }, if below { -5.0 } else { 5.0 });
                            let al = match (right, below) {
                                (false, false) => Align2::LEFT_TOP,
                                (true, false) => Align2::RIGHT_TOP,
                                (false, true) => Align2::LEFT_BOTTOM,
                                (true, true) => Align2::RIGHT_BOTTOM,
                            };
                            painter.text(q + off, al, format!("{}{}", pattern::chain_label(rr), cc + 1), FontId::proportional(10.0), Color32::from_gray(20));
                        }
                        painter.text(
                            page.center_top() + Vec2::new(0.0, (mt as f32 * z * 0.5).max(1.0)),
                            Align2::CENTER_CENTER,
                            format!("Sheet {} of {} · {}", first + idx + 1, total, pattern::sheet_label(r, c)),
                            FontId::proportional(10.0),
                            Color32::from_gray(80),
                        );
                    }
                });
            });
        if !open {
            self.show_print = false;
        }
    }
}
