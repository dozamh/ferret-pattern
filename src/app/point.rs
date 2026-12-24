//! The Point tool: one place shown on the model and on the flat pieces at the same time.

use super::*;
use crate::mesh::V3;
use egui::{Align2, FontId, Shape};

const C_LEFT: Color32 = Color32::from_rgb(0xff, 0xe0, 0x40);

impl App {
    /// The model as it is cut now, ready for looking places up.
    pub(super) fn cut_surf(&self) -> Arc<Surf> {
        if let Some(s) = self.cut_cache.borrow().as_ref().filter(|s| Arc::ptr_eq(&s.mesh, &self.mesh)) {
            return s.clone();
        }
        let s = Arc::new(Surf::new(self.mesh.clone()));
        self.cut_cache.replace(Some(s.clone()));
        s
    }

    /// Place on the model under the mouse in the 3D view.
    pub(super) fn probe_3d(&self, rect: Rect, p: Pos2) -> Option<V3> {
        self.surface_at(rect, p).map(|s| self.surf.pt(&s))
    }

    /// Place on the model of the point of a flat piece under the mouse.
    pub(super) fn probe_2d(&self, rect: Rect, p: Pos2) -> Option<V3> {
        let w = self.uv_to_world(rect, p);
        let inside = |isl: &Island| -> Option<V3> {
            isl.corner.iter().enumerate().find_map(|(lt, c)| {
                let [a, b, d] = c.map(|v| isl.world_uv(v));
                let den = unfold::tri_area2(a, b, d);
                let k = [unfold::tri_area2(w, b, d) / den, unfold::tri_area2(a, w, d) / den, unfold::tri_area2(a, b, w) / den];
                if !k.iter().all(|x| *x > -1e-9) {
                    return None;
                }
                let tv = self.mesh.tris.get(*isl.tris.get(lt)?)?;
                Some((0..3).fold([0.0; 3], |s, i| mesh::add(s, mesh::scale(self.mesh.pos[tv[i]], k[i]))))
            })
        };
        self.islands.iter().rev().find_map(inside).or_else(|| pattern::copies(&self.islands, &self.fabrics).iter().rev().find_map(|(_, c)| inside(c)))
    }

    /// Every place of the flat pieces that is this place of the model: two of them on a seam.
    fn flat_places(&self, q: V3) -> Vec<(usize, V2)> {
        let tol = self.surf.diag * 1e-5;
        let mut out: Vec<(usize, V2)> = Vec::new();
        let copies = pattern::copies(&self.islands, &self.fabrics);
        for (t, tv) in self.mesh.tris.iter().enumerate() {
            let p = tv.map(|v| self.mesh.pos[v]);
            if (0..3).any(|k| q[k] < p[0][k].min(p[1][k]).min(p[2][k]) - tol || q[k] > p[0][k].max(p[1][k]).max(p[2][k]) + tol) {
                continue;
            }
            let w = crate::surface::closest_bary(q, p[0], p[1], p[2]);
            let near = (0..3).fold([0.0; 3], |s, k| mesh::add(s, mesh::scale(p[k], w[k])));
            if mesh::len(mesh::sub(near, q)) > tol {
                continue;
            }
            let Some(&(ii, lt)) = self.tri_island.get(t) else { continue };
            let Some(c) = self.islands.get(ii).and_then(|i| i.corner.get(lt)) else { continue };
            for isl in std::iter::once(&self.islands[ii]).chain(copies.iter().filter(|c| c.0 == ii).map(|c| &c.1)) {
                let u = c.map(|v| isl.world_uv(v));
                let u = [0, 1].map(|x| (0..3).map(|k| u[k][x] * w[k]).sum::<f64>());
                if !out.iter().any(|(i, o)| *i == ii && unfold::dist2(*o, u) < 0.02) {
                    out.push((ii, u));
                }
            }
        }
        out
    }

    /// The point pointed at (when `live`) and the one left behind: (place, colour).
    fn probes(&self) -> Vec<(V3, Color32)> {
        [(self.probe_set, C_LEFT), (self.probe.filter(|_| self.tool == Tool::Point), C_ACCENT)].into_iter().filter_map(|(q, c)| Some((q?, c))).collect()
    }

    fn target_mark(painter: &egui::Painter, s: Pos2, col: Color32, seen: bool) {
        let cross = |st: Stroke| {
            for d in [Vec2::new(1.0, 0.0), Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(0.0, -1.0)] {
                painter.line_segment([s + d * 7.0, s + d * 14.0], st);
            }
        };
        cross(Stroke::new(4.0, Color32::from_black_alpha(170)));
        cross(Stroke::new(2.0, Color32::WHITE));
        painter.circle_stroke(s, 7.0, Stroke::new(3.6, Color32::from_black_alpha(170)));
        painter.circle_stroke(s, 7.0, Stroke::new(1.8, Color32::WHITE));
        if seen {
            painter.circle(s, 3.4, col, Stroke::new(1.0, Color32::BLACK));
        } else {
            painter.circle_stroke(s, 3.0, Stroke::new(1.6, col));
        }
    }

    fn mark_text(painter: &egui::Painter, s: Pos2, text: &str) {
        let at = s + Vec2::new(16.0, -10.0);
        painter.text(at + Vec2::splat(1.0), Align2::LEFT_BOTTOM, text, FontId::proportional(12.0), Color32::BLACK);
        painter.text(at, Align2::LEFT_BOTTOM, text, FontId::proportional(12.0), Color32::WHITE);
    }

    pub(super) fn paint_probe_3d(&self, painter: &egui::Painter, rect: Rect) {
        let basis = self.cam.basis();
        for (q, col) in self.probes() {
            let Some((s, _)) = self.cam.project(&basis, rect, q) else { continue };
            let seen = self.visible(&basis, q);
            Self::target_mark(painter, s, col, seen);
            if !seen {
                Self::mark_text(painter, s, "on the far side");
            }
        }
    }

    pub(super) fn paint_probe_2d(&self, painter: &egui::Painter, rect: Rect) {
        for (q, col) in self.probes() {
            let places = self.flat_places(q);
            for (i, u) in &places {
                let s = self.uv_to_screen(rect, *u);
                if rect.shrink(6.0).contains(s) {
                    Self::target_mark(painter, s, col, true);
                    continue;
                }
                // out of view: an arrow on the edge shows which way it is
                let c = rect.center();
                let d = s - c;
                let r = rect.shrink(26.0).size() * 0.5;
                let k = (r.x / d.x.abs().max(0.01)).min(r.y / d.y.abs().max(0.01));
                let (tip, u) = (c + d * k, d.normalized());
                let n = Vec2::new(-u.y, u.x);
                painter.add(Shape::convex_polygon(vec![tip + u * 12.0, tip - u * 4.0 + n * 8.0, tip - u * 4.0 - n * 8.0], col, Stroke::new(1.0, Color32::BLACK)));
                painter.text(tip - u * 10.0, Align2::CENTER_CENTER, self.piece_label(*i), FontId::proportional(12.0), Color32::WHITE);
            }
        }
    }
}
