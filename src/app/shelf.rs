//! Lower part of the tool shelf: fabric colours and the mirror button.

use super::*;

const SW: f32 = 18.0;

impl App {
    /// Fabric colours, to give the selected pieces a fabric with one click. `room`: height left.
    pub(super) fn fabric_shelf(&mut self, ui: &mut egui::Ui, room: f32) {
        let sel = self.selected_pieces();
        let cur = sel.first().and_then(|&i| self.islands.get(i)).map(|i| i.fabric);
        let n = self.fabrics.len();
        // two in a row; what does not fit goes into the drop-down
        let fit = (((room / (SW + 4.0)).floor() as usize).max(1) * 2).min(10);
        let show = if n <= fit { n } else { fit };
        let mut pick = None;
        let gap = Vec2::splat(4.0);
        for row in (0..show).collect::<Vec<_>>().chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = gap;
                ui.add_space(1.0);
                for &k in row {
                    if Self::swatch(ui, self.fabrics[k].color, SW, cur == Some(k)).on_hover_text(&self.fabrics[k].name).clicked() {
                        pick = Some(k);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = gap;
            ui.spacing_mut().button_padding = Vec2::ZERO;
            ui.add_space(1.0);
            let small = |ui: &mut egui::Ui, t: &str| ui.add(egui::Button::new(egui::RichText::new(t).size(13.0)).min_size(Vec2::splat(SW)));
            let add = small(ui, "+").on_hover_text("New fabric: pick its colour. With pieces selected they get it too");
            if add.clicked() {
                // offer a colour that is not in use yet
                let used: Vec<[u8; 3]> = self.fabrics.iter().map(|f| f.color).collect();
                let c = PALETTE.iter().find(|c| !used.contains(c)).copied().unwrap_or(PALETTE[0]);
                self.new_color = Color32::from_rgb(c[0], c[1], c[2]);
            }
            egui::Popup::menu(&add).id(egui::Id::unique("new_fabric_popup")).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.spacing_mut().slider_width = 200.0;
                egui::color_picker::color_picker_color32(ui, &mut self.new_color, egui::color_picker::Alpha::Opaque);
                let label = if sel.is_empty() { "Add fabric" } else { "Add fabric and use it" };
                if ui.add(egui::Button::new(egui::RichText::new(label).color(Color32::WHITE)).fill(C_BLUE).min_size(Vec2::new(200.0, 26.0))).clicked() {
                    let c = self.new_color;
                    let k = self.add_fabric([c.r(), c.g(), c.b()]);
                    if sel.is_empty() {
                        self.message = format!("{} added · its settings are in the Fabric tab", self.fabrics[k].name);
                    } else {
                        pick = Some(k);
                    }
                    ui.close();
                }
            });
            if n > show {
                let more = small(ui, "▾").on_hover_text("All fabrics");
                egui::Popup::menu(&more).id(egui::Id::unique("all_fabrics_popup")).show(|ui| {
                    egui::Grid::new("all_fabrics").spacing(gap).min_col_width(0.0).show(ui, |ui| {
                        for k in 0..n {
                            if Self::swatch(ui, self.fabrics[k].color, 22.0, cur == Some(k)).on_hover_text(&self.fabrics[k].name).clicked() {
                                pick = Some(k);
                                ui.close();
                            }
                            if k % 6 == 5 {
                                ui.end_row();
                            }
                        }
                    });
                });
            }
        });
        if let Some(k) = pick {
            if sel.is_empty() {
                self.message = "Pick a piece first (Select tool), then click a colour to cut it from that fabric".into();
            } else {
                self.set_pieces_fabric(&sel, k);
                // still selected: another colour is one click away
                for i in sel {
                    if let Some(s) = self.isl_sel.get_mut(i) {
                        *s = true;
                    }
                }
            }
        }
    }

    /// A new fabric like the last one, in another colour. Returns its number.
    pub(super) fn add_fabric(&mut self, color: [u8; 3]) -> usize {
        self.push_undo();
        let mut fb = self.fabrics.last().cloned().unwrap_or_else(|| Fabric::new("", color, 1.0));
        fb.name = format!("Fabric {}", self.fabrics.len() + 1);
        fb.color = color;
        fb.notes.clear();
        self.fabrics.push(fb);
        self.after_islands_changed();
        self.fabrics.len() - 1
    }

    /// The mirror switch at the bottom of the shelf. Right click picks the axis.
    pub(super) fn mirror_button(&mut self, ui: &mut egui::Ui) {
        let on = self.sym_on;
        let btn = egui::Button::new("").min_size(Vec2::new(40.0, 40.0)).fill(if on { C_BLUE } else { Color32::from_rgb(0x3a, 0x3a, 0x3a) });
        let tip = if on { "Mirror is on: every change is made on both sides. Click to work on one side only · right click: axis" } else { "Mirror is off: changes stay on one side. Click to change both sides together · right click: axis" };
        let r = ui.add(btn).on_hover_text(tip);
        let c = r.rect.center() + Vec2::new(0.0, -6.0);
        let p = ui.painter();
        let ink = Color32::from_gray(if on { 255 } else { 200 });
        for s in [-1.0, 1.0] {
            let v = vec![c + Vec2::new(s * 3.5, -8.0), c + Vec2::new(s * 3.5, 8.0), c + Vec2::new(s * 13.0, 8.0)];
            if s < 0.0 || on {
                p.add(egui::Shape::convex_polygon(v, ink, Stroke::NONE));
            } else {
                p.add(egui::Shape::closed_line(v, Stroke::new(1.2, ink)));
            }
        }
        p.extend(egui::Shape::dashed_line(&[c + Vec2::new(0.0, -10.0), c + Vec2::new(0.0, 10.0)], Stroke::new(1.2, ink), 3.0, 2.0));
        p.text(r.rect.center_bottom() - Vec2::new(0.0, 3.0), egui::Align2::CENTER_BOTTOM, "Mirror", egui::FontId::proportional(10.0), ink);
        if r.clicked() {
            self.set_mirror(!on);
        }
        r.context_menu(|ui| {
            ui.label(egui::RichText::new("Mirror across").strong());
            for (k, l) in ["X (left and right)", "Y (front and back)", "Z (top and bottom)"].iter().enumerate() {
                if ui.selectable_label(self.sym_axis == k, *l).clicked() {
                    self.sym_axis = k;
                    ui.close();
                }
            }
        });
    }
}
