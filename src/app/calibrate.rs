//! Calibrate size: before a model comes in, its bounding box is shown at the size the
//! pattern will be cut at, in the unit picked, and the person can scale it down (or up).

use super::*;
use egui::{Align2, FontId, Shape};

pub(super) struct Calib {
    /// the model as read, with `loaded_unit` as the file's unit
    pub mesh: Mesh,
    pub name: String,
    pub loaded_unit: Unit,
    /// what one unit in the file means
    pub file_unit: Unit,
    /// extra uniform scale chosen by the person
    pub scale: f64,
    /// bounding box of the model as read (cm, with loaded_unit)
    size: [f64; 3],
    /// preview triangles in -1..1 view space, back to front, with their shade
    preview: Vec<([[f32; 2]; 3], f32)>,
    /// preview box corners in the same space
    corners: [[f32; 2]; 8],
}

const YAW: f64 = 35.0;
const PITCH: f64 = 22.0;

impl Calib {
    pub fn new(mesh: Mesh, name: String, unit: Unit) -> Self {
        let (lo, hi) = mesh.bounds();
        let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let c = mesh::scale(mesh::add(lo, hi), 0.5);
        let (y, p) = (YAW.to_radians(), PITCH.to_radians());
        // Z up, looking from the front-right and a little above
        let r = [y.cos(), y.sin(), 0.0];
        let f = [-y.sin() * p.cos(), y.cos() * p.cos(), -p.sin()];
        let u = mesh::cross(r, f);
        let ext = 0.5 * mesh::len(mesh::sub(hi, lo)).max(1e-9);
        let to_view = |q: mesh::V3| -> ([f32; 2], f64) {
            let d = mesh::sub(q, c);
            ([(mesh::dot(d, r) / ext) as f32, (mesh::dot(d, u) / ext) as f32], mesh::dot(d, f))
        };
        let light = mesh::norm(mesh::add(mesh::scale(f, -1.0), mesh::scale(u, 0.4)));
        let mut tris: Vec<(f64, [[f32; 2]; 3], f32)> = mesh
            .tris
            .iter()
            .enumerate()
            .map(|(t, tv)| {
                let (a, da) = to_view(mesh.pos[tv[0]]);
                let (b, db) = to_view(mesh.pos[tv[1]]);
                let (cc, dc) = to_view(mesh.pos[tv[2]]);
                let lam = mesh::dot(mesh.tri_normal[t], light).abs() as f32;
                ((da + db + dc) / 3.0, [a, b, cc], 0.3 + 0.7 * lam)
            })
            .collect();
        tris.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut corners = [[0.0f32; 2]; 8];
        for (k, q) in corners.iter_mut().enumerate() {
            let v = [if k & 1 == 0 { lo[0] } else { hi[0] }, if k & 2 == 0 { lo[1] } else { hi[1] }, if k & 4 == 0 { lo[2] } else { hi[2] }];
            *q = to_view(v).0;
        }
        Calib { mesh, name, loaded_unit: unit, file_unit: unit, scale: 1.0, size, preview: tris.into_iter().map(|t| (t.1, t.2)).collect(), corners }
    }

    /// Total factor from the model as read to the model brought in.
    pub fn factor(&self) -> f64 {
        self.file_unit.to_cm() / self.loaded_unit.to_cm() * self.scale
    }

    /// Final bounding box size in cm.
    pub fn final_size(&self) -> [f64; 3] {
        let f = self.factor();
        [self.size[0] * f, self.size[1] * f, self.size[2] * f]
    }
}

impl App {
    pub(super) fn calibrate_window(&mut self, ctx: &egui::Context) {
        if self.calib.is_none() {
            return;
        }
        let mut import = false;
        let mut cancel = false;
        let unit = self.unit;
        // dim what is behind: the model is not in yet
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::new("calib_dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(r, 0, Color32::from_rgba_unmultiplied(0, 0, 0, 110));
        });
        egui::Window::new("Calibrate size")
            .id(egui::Id::new("calibrate_window"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let fmt = |cm: f64| -> String {
                    let v = cm / unit.to_cm();
                    match unit {
                        Unit::M => format!("{v:.3} m"),
                        Unit::In => format!("{v:.2} in"),
                        Unit::Mm => format!("{v:.0} mm"),
                        Unit::Cm => format!("{v:.1} cm"),
                    }
                };
                let c = self.calib.as_mut().unwrap();
                ui.set_width(430.0);
                ui.label(egui::RichText::new(format!("{} · {} faces", c.name, c.mesh.polys.len())).strong());
                ui.label(egui::RichText::new("This is the real size the pattern pieces will be cut at. Check it, scale the model if needed, then import.").small().weak());
                ui.add_space(4.0);
                // preview with the final size box
                let fs = c.final_size();
                let (rect, _) = ui.allocate_exact_size(Vec2::new(430.0, 250.0), Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 4, Color32::from_rgb(0x2b, 0x2b, 0x2b));
                let half = (rect.width().min(rect.height()) * 0.40).max(10.0);
                let to = |p: [f32; 2]| Pos2::new(rect.center().x + p[0] * half, rect.center().y - p[1] * half);
                let mut m = egui::Mesh::default();
                for (tri, k) in &c.preview {
                    let col = shade(Color32::from_gray(205), *k);
                    let i0 = m.vertices.len() as u32;
                    for p in tri {
                        m.colored_vertex(to(*p), col);
                    }
                    m.add_triangle(i0, i0 + 1, i0 + 2);
                }
                painter.add(Shape::mesh(m));
                let box_col = Color32::from_rgb(0xff, 0xc0, 0x40);
                let st = Stroke::new(1.3, box_col);
                for (a, b) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
                    painter.extend(Shape::dashed_line(&[to(c.corners[a]), to(c.corners[b])], st, 5.0, 3.0));
                }
                let tag = |p: Pos2, text: String, col: Color32| {
                    let g = painter.layout_no_wrap(text, FontId::proportional(13.0), col);
                    let r = Align2::CENTER_CENTER.anchor_size(p, g.size()).expand(3.0);
                    painter.rect_filled(r, 3, Color32::from_rgba_unmultiplied(15, 15, 15, 215));
                    painter.galley(r.min + Vec2::splat(3.0), g, col);
                };
                let mid = |a: usize, b: usize| to(c.corners[a]) + (to(c.corners[b]) - to(c.corners[a])) * 0.5;
                tag(mid(0, 1) + Vec2::new(0.0, 14.0), format!("W {}", fmt(fs[0])), Color32::from_rgb(0xff, 0x6a, 0x7a));
                tag(mid(1, 3) + Vec2::new(22.0, 10.0), format!("D {}", fmt(fs[1])), Color32::from_rgb(0xa8, 0xe0, 0x50));
                tag(mid(0, 4) - Vec2::new(34.0, 0.0), format!("H {}", fmt(fs[2])), Color32::from_rgb(0x70, 0xb0, 0xff));
                ui.add_space(6.0);
                egui::Grid::new("calib_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Units in the file");
                    egui::ComboBox::from_id_salt("calib_file_unit").selected_text(c.file_unit.name()).show_ui(ui, |ui| {
                        for u in Unit::ALL {
                            ui.selectable_value(&mut c.file_unit, u, u.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Show sizes in");
                    egui::ComboBox::from_id_salt("calib_show_unit").selected_text(self.unit.name()).show_ui(ui, |ui| {
                        for u in Unit::ALL {
                            ui.selectable_value(&mut self.unit, u, u.name());
                        }
                    });
                    ui.end_row();
                    // typing one side scales the whole model (proportions stay)
                    for (k, axis) in ["Width (X)", "Depth (Y)", "Height (Z)"].iter().enumerate() {
                        ui.label(*axis);
                        let mut v = fs[k];
                        if Self::type_len(ui, ui.scope_id().with(("calib", k)), &mut v, unit, (0.001, 1.0e7)) && fs[k] > 1e-12 {
                            c.scale *= v / fs[k];
                        }
                        ui.end_row();
                    }
                    ui.label("Scale");
                    ui.horizontal(|ui| {
                        let mut pct = c.scale * 100.0;
                        if ui.add(egui::DragValue::new(&mut pct).speed(0.5).range(0.001..=100000.0).suffix(" %").max_decimals(3)).changed() {
                            c.scale = (pct / 100.0).max(1e-5);
                        }
                        for (label, f) in [("÷ 10", 0.1), ("÷ 2", 0.5), ("× 2", 2.0)] {
                            if ui.small_button(label).clicked() {
                                c.scale *= f;
                            }
                        }
                        if ui.small_button("100%").clicked() {
                            c.scale = 1.0;
                        }
                    });
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Import").strong()).fill(C_BLUE).min_size(Vec2::new(90.0, 24.0))).clicked() {
                        import = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                    ui.label(egui::RichText::new(format!("final box {} × {} × {}", fmt(fs[0]), fmt(fs[1]), fmt(fs[2]))).small().weak());
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if cancel {
            self.calib = None;
            self.message = "Import cancelled".into();
            return;
        }
        if import {
            self.finish_import();
        }
    }

    /// Bring the calibrated model in at its final size.
    pub(super) fn finish_import(&mut self) {
        {
            let Some(c) = self.calib.take() else { return };
            let f = c.factor();
            let m = if (f - 1.0).abs() > 1e-12 { c.mesh.scaled([f; 3], [0.0; 3]) } else { c.mesh };
            self.model_unit = c.file_unit;
            self.set_mesh(Arc::new(m), Vec::new());
            let (lo, hi) = self.mesh.bounds();
            self.message = format!(
                "Imported {} · {} faces · {} × {} × {} · {}",
                c.name,
                self.mesh.polys.len(),
                self.fmt_len(hi[0] - lo[0]),
                self.fmt_len(hi[1] - lo[1]),
                self.fmt_len(hi[2] - lo[2]),
                self.message
            );
            // fine faces for drawing seams, made quietly in the background
            self.start_bg_subd(4, false, true);
        }
    }
}
