//! The side panels: client on the left; outfit, colors, padding, tail, filling, checks and export
//! on the right.

use crate::app::{FitApp, Near, Tab, default_cam};
use crate::export::{self, Group, Item, Units};
use crate::fmt_name;
use crate::link;
use crate::garment::*;
use crate::measure::{BodyBase, FIELDS, Measurements, SIZES};
use crate::palette::{InUse, Palette, Pick};
use crate::paws::{self, CLAW_LONG, Claws, FeetPaws, FootStyle, HandPaws, HandStyle, Sole, Worn};
use crate::project::{ROLL, Sheet, Yardage};
use crate::sheets::Paper;
use crate::suit::{Chest, Closure, Cover, HOCK_HIGH, HOCK_OUT, LegSeams, Make, PadField, PadGroup, Pads, SuitParams, neck_room};
use crate::tail::{TailParams, TailStyle, widest_belt};
use crate::theme::{self, CARD_ON, GOOD, Kind, WARN, card, color_button, fold_group, group, len_text, length_box, note, part, pills, row, pile_box, slide, slider, switch_group, switch_row};
use eframe::egui;
use egui::{Color32, RichText, Vec2};

use Kind::{Count, Deg, Len, Percent, Share};

impl FitApp {
    // ------------------------------------------------------------ left: client

    pub fn ui_client(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            group(ui, "Client", |ui| self.client_box(ui));

            for w in &self.built.warnings {
                card(ui, WARN, w, None);
                ui.add_space(4.0);
            }

            group(ui, "Measurements", |ui| self.measure_box(ui));
            group(ui, "Pose", |ui| {
                let i = self.inch;
                slide(ui, i, "Arms out", "Padded suits need open arms, or the foam pushes against them", &mut self.st.m.arm_angle, 15.0..=85.0, Deg);
                slide(ui, i, "Legs apart", "", &mut self.st.m.leg_angle, 1.0..=16.0, Deg);
                if self.st.paws.hands.on && slide(ui, i, "Open the hand", "Spreads the fingers of the hand paws in the view, to see where they join. In the middle the hand is as open as one holds it comfortably. The pattern does not change: it is always made for the wide open hand, so that no finger is in the way of the next one", &mut self.open_hand, 0.0..=1.0, Share).changed() {
                    self.built.open_hands(self.open_hand);
                }
            });
            if ui.button("Save only the measurements…").on_hover_text("A small file with this client's body, to use with other outfits").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Client measurements", &["json"]).set_file_name(format!("{}.json", fmt_name(&self.st.m.client))).save_file() {
                    let txt = serde_json::to_string_pretty(&self.st.m).unwrap_or_default();
                    self.status = match std::fs::write(&p, txt) {
                        Ok(_) => format!("Saved {}", p.display()),
                        Err(e) => format!("Could not save: {e}"),
                    };
                }
            }
        });
    }

    fn client_box(&mut self, ui: &mut egui::Ui) {
            row(ui, "Name", "", |ui| ui.add(egui::TextEdit::singleline(&mut self.st.m.client).desired_width(ui.available_width() - 8.0)));
            let mut base = self.st.m.base;
            if row(ui, "Body", "The shape everything starts from; the measurements do the rest", |ui| pills(ui, &mut base, &[(BodyBase::Female, "Female", ""), (BodyBase::Male, "Male", "")])) {
                let old = self.st.m.clone();
                self.st.usual_chest(old.base, base);
                self.st.m = Measurements { client: old.client, arm_angle: old.arm_angle, leg_angle: old.leg_angle, ..Measurements::sized(base, 2) };
                let c = default_cam(self.st.m.height);
                (self.cam.dist, self.cam.target) = (c.dist, c.target);
            }
            row(ui, "Fill in a size", "Standard measurements to start from", |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.spacing_mut().button_padding.x = 5.0;
                for (i, s) in SIZES.iter().enumerate() {
                    if ui.button(*s).on_hover_text("Replaces the measurements below").clicked() {
                        let old = self.st.m.clone();
                        self.st.m = Measurements { arm_angle: old.arm_angle, leg_angle: old.leg_angle, ..Measurements::sized(old.base, i) };
                        if !old.client.starts_with("Standard ") && old.client != "New client" {
                            self.st.m.client = old.client;
                        }
                    }
                }
            });
            row(ui, "Show lengths in", "", |ui| pills(ui, &mut self.inch, &[(false, "cm", "Centimetres"), (true, "inch", "Inches; you can also type 38 1/2")]));
    }

    fn measure_box(&mut self, ui: &mut egui::Ui) {
            let mut hovered = None;
            for group in ["Lengths", "Upper body", "Lower body", "Arms", "Head", "Hands", "Feet"] {
                egui::CollapsingHeader::new(RichText::new(group).strong().color(Color32::from_gray(235))).show(ui, |ui| {
                    if group == "Hands" {
                        let mut share = self.st.m.fingers();
                        let was = share;
                        slide(ui, self.inch, "All fingers", "Makes all fingers and the thumb longer or shorter together. The palm stays as it is", &mut share, was.min(0.6)..=was.max(1.6), Share);
                        if (share - was).abs() > 1e-4 {
                            self.st.m.set_fingers(share);
                        }
                    }
                    egui::Grid::new(group).num_columns(2).spacing([8.0, 4.0]).min_col_width(118.0).striped(true).show(ui, |ui| {
                        for f in FIELDS.iter().filter(|f| f.group == group) {
                            let lr = ui.label(f.label).on_hover_text(f.help);
                            let r = length_box(ui, self.inch, self.st.m.get_mut(f.key), f.min..=f.max).on_hover_text(f.help);
                            if lr.hovered() || r.hovered() || r.has_focus() || r.dragged() {
                                hovered = Some(f.key);
                            }
                            ui.end_row();
                        }
                    });
                });
            }
            self.hovered_tape = hovered;
            note(ui, "Point at a row to see on the avatar where the tape goes.");
    }

    // ------------------------------------------------------------ right

    pub fn ui_outfit(&mut self, ui: &mut egui::Ui) {
        ui.scope(|ui| {
            let mut tabs = vec![
                (Tab::Outfit, "Outfit", "What the client wears, and how it fits"),
                (Tab::Colors, "Colors", "The fur palette, markings, and what each part is cut from"),
                (Tab::Padding, "Padding", "Shapes under the suit, and digitigrade legs"),
                (Tab::Tail, "Tail", "Tail style and size"),
                (Tab::Paws, "Paws", "Hand paws and feet paws: style, size, pads, claws and lining"),
                (Tab::Filling, "Filling", "What the padding, the tail and the feet paws are made of: printed or from sheet foam"),
                (Tab::Check, "Check", "Fit, seams and fabric needed"),
                (Tab::Export, "Export", "Choose what to save to a folder"),
            ];
            // these are only there while there is something to set up on them
            tabs.retain(|t| match t.0 {
                Tab::Padding => self.has_padding(),
                Tab::Tail => self.st.tail.style != TailStyle::None,
                Tab::Paws => self.st.paws.hands.on || self.st.paws.feet.on,
                _ => true,
            });
            if !tabs.iter().any(|t| t.0 == self.tab) {
                self.tab = Tab::Outfit;
            }
            ui.spacing_mut().button_padding.x = if tabs.len() > 7 { 2.5 } else { 6.0 };
            pills(ui, &mut self.tab, &tabs);
        });
        ui.separator();
        self.hot_piece = None;
        if self.tab == Tab::Export {
            egui::Panel::bottom("export_foot").frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 0, top: 8, bottom: 2 })).show(ui, |ui| self.export_foot(ui));
        }
        egui::ScrollArea::vertical().id_salt(format!("{:?}", self.tab)).auto_shrink([false, false]).show(ui, |ui| match self.tab {
            Tab::Outfit => self.tab_outfit(ui),
            Tab::Colors => self.tab_colors(ui),
            Tab::Padding => self.tab_padding(ui),
            Tab::Tail => self.tab_tail(ui),
            Tab::Paws => self.tab_paws(ui),
            Tab::Filling => self.tab_filling(ui),
            Tab::Check => self.tab_check(ui),
            Tab::Export => self.tab_export(ui),
        });
    }

    fn wear(&mut self, s: TopStyle) {
        self.status = self.st.pick_top(s).unwrap_or_else(|| format!("{} on.", s.label()));
    }

    /// Padding goes under a suit, and is switched on for all of it on the Outfit tab.
    fn has_padding(&self) -> bool {
        self.st.top.style.is_suit() && self.st.suit.padded
    }

    /// All tails in one list.
    fn tail_list(&mut self, ui: &mut egui::Ui) {
        let mut style = self.st.tail.style;
        if choose(ui, "tail_style", 150.0, &mut style, &TailStyle::ALL[1..].iter().map(|s| (*s, s.label())).collect::<Vec<_>>()) {
            self.st.pick_tail(style);
            self.status = format!("Tail: {}.", style.label());
        }
    }

    fn tab_outfit(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        group(ui, "Top", |ui| {
            let mut style = self.st.top.style;
            if row(ui, "Garment", "", |ui| choose(ui, "top_style", 190.0, &mut style, &TopStyle::ALL.map(|s| (s, s.label())))) {
                self.wear(style);
            }
            if self.st.top.style.is_suit() {
                self.suit_type(ui);
            }
        });
        self.part_switches(ui);
        if self.st.top.style.is_suit() {
            self.suit_options(ui);
            return;
        }
        if self.st.top.style != TopStyle::None {
            let t = &mut self.st.top;
            group(ui, "Top: fit", |ui| {
                slide(ui, i, "Ease at bust", "How much bigger than the body", &mut t.ease_bust, 0.0..=30.0, Len);
                slide(ui, i, "Ease at waist", "", &mut t.ease_waist, 0.0..=40.0, Len);
                slide(ui, i, "Ease at hip", "", &mut t.ease_hip, 0.0..=40.0, Len);
                slide(ui, i, "Waist shaping", "0 % hangs straight, 100 % follows the waist", &mut t.waist_shaping, 0.0..=1.0, Share);
                slide(ui, i, "Flare", "", &mut t.flare, 0.0..=1.0, Share);
                slide(ui, i, "Below the waist", "Where the hem is", &mut t.length, -10.0..=90.0, Len);
            });
            group(ui, "Top: sleeves", |ui| {
                slide(ui, i, "Sleeve length", "0 = no sleeve", &mut t.sleeve_length, 0.0..=75.0, Len);
                if t.sleeve_length >= 6.0 {
                    slide(ui, i, "Sleeve ease", "", &mut t.sleeve_ease, 0.0..=25.0, Len);
                    slide(ui, i, "Sleeve hem ease", "", &mut t.cuff_ease, 0.0..=30.0, Len);
                }
                slide(ui, i, "Armhole drop", "", &mut t.armhole_drop, 0.0..=12.0, Len);
            });
            group(ui, "Top: neckline and shoulders", |ui| {
                slide(ui, i, "Neck, front", "Depth of the neckline", &mut t.neck_depth_front, 0.0..=30.0, Len);
                slide(ui, i, "Neck, back", "", &mut t.neck_depth_back, 0.0..=20.0, Len);
                slide(ui, i, "Neck width", "", &mut t.neck_width, 0.0..=1.0, Share);
                slide(ui, i, "Shoulder length", "Less gives straps", &mut t.shoulder_len, 0.2..=1.0, Share);
            });
        }
        group(ui, "Bottom", |ui| {
            let mut style = self.st.bottom.style;
            if row(ui, "Garment", "", |ui| choose(ui, "bottom_style", 190.0, &mut style, &BottomStyle::ALL.map(|s| (s, s.label())))) {
                self.st.pick_bottom(style);
            }
        });
        if self.st.bottom.style != BottomStyle::None {
            let b = &mut self.st.bottom;
            group(ui, "Bottom: fit", |ui| {
                slide(ui, i, "Ease at waist", "", &mut b.ease_waist, 0.0..=20.0, Len);
                slide(ui, i, "Ease at hip", "", &mut b.ease_hip, 0.0..=30.0, Len);
                slide(ui, i, "Waistline", "Above (+) or below (-) the natural waist", &mut b.rise, -12.0..=6.0, Len);
                slide(ui, i, "Length", "From the waistline down", &mut b.length, 20.0..=120.0, Len);
                if b.style == BottomStyle::Skirt {
                    slide(ui, i, "Flare", "", &mut b.flare, 0.0..=1.5, Share);
                } else {
                    slide(ui, i, "Ease at thigh", "", &mut b.ease_thigh, 0.0..=30.0, Len);
                    slide(ui, i, "Hem opening", "Girth of the leg opening", &mut b.hem_opening, 20.0..=90.0, Len);
                }
            });
        }
    }

    /// What there can be beside the garment itself. Each has a tab of its own while it is on.
    fn part_switches(&mut self, ui: &mut egui::Ui) {
        group(ui, "Paws, tail and padding", |ui| {
            let (mut hands, mut feet, mut tail) = (self.st.paws.hands.on, self.st.paws.feet.on, self.st.tail.style != TailStyle::None);
            let suit = self.st.top.style.is_suit();
            let mut padded = self.has_padding();
            egui::Grid::new("parts").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                if ui.checkbox(&mut hands, "Hand paws").on_hover_text("Paws or hooves for the hands, over the suit or sewn into it").changed() {
                    self.st.paws.hands.on = hands;
                    self.on_feet = !hands;
                    self.status = if hands { "Hand paws on. Their style and size are on the Paws tab." } else { "Hand paws taken off. They come back as they were." }.into();
                }
                if ui.checkbox(&mut feet, "Feet paws").on_hover_text("Paws, hooves or socks for the feet, over the suit or sewn into it").changed() {
                    self.st.paws.feet.on = feet;
                    self.on_feet = feet || !hands;
                    self.status = if feet { "Feet paws on. Their style and size are on the Paws tab." } else { "Feet paws taken off. They come back as they were." }.into();
                }
                ui.end_row();
                if ui.checkbox(&mut tail, "Tail").on_hover_text("Sewn into the suit, or on a belt with any other outfit").changed() {
                    self.st.put_on_tail(tail);
                    self.status = if tail { "Tail on. Its style and size are on the Tail tab." } else { "Tail taken off. It comes back as it was." }.into();
                }
                let r = ui.add_enabled(suit, egui::Checkbox::new(&mut padded, "Padding"));
                if r.on_hover_text("Shapes under the suit, and digitigrade legs").on_disabled_hover_text("Padding goes under a suit. Pick a fursuit first").changed() {
                    self.st.suit.padded = padded;
                    self.status = if padded { "Padding on. Tick the pads you want on the Padding tab." } else { "Padding taken off. It comes back as it was." }.into();
                }
                ui.end_row();
            });
            note(ui, "Each of them has a tab of its own while it is ticked, for its style and size.");
        });
    }

    /// Hands or feet, a box for each part of them.
    fn tab_paws(&mut self, ui: &mut egui::Ui) {
        let (hands, feet) = (self.st.paws.hands.on, self.st.paws.feet.on);
        if hands && feet {
            let mut on_feet = self.on_feet;
            if row(ui, "Set up", "", |ui| pills(ui, &mut on_feet, &[(false, "Hand paws", ""), (true, "Feet paws", "")])) {
                self.look_near(if on_feet { Near::Foot } else { Near::Hand });
            }
        } else {
            self.on_feet = feet;
        }
        if self.on_feet { self.feet_boxes(ui) } else { self.hand_boxes(ui) }
    }

    fn hand_boxes(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        let (can, sewn) = (self.st.can_sew_hands(), self.st.hands_sewn());
        let opening = paws::hand_opening(&self.built);
        let tucked = self.st.m.hand_tucked;
        let mut near = None;
        let uses = self.st.in_use();
        let (p, furs) = (&mut self.st.paws.hands, &mut self.st.furs);
        let hoof = p.hoofed();
        group(ui, "Hand paws", |ui| {
            row(ui, "Style", "", |ui| pills(ui, &mut p.style, &HandStyle::ALL.map(|s| (s, s.label(), if s == HandStyle::Four { "Ring and little finger share one finger of the paw" } else if s == HandStyle::Hooves { "Two hooves for two fingers each, and one for the thumb" } else { "" }))));
            worn_row(ui, &mut p.worn, can, "Its cuff goes over the end of the sleeve, and it comes off", "The sleeve and the paw become one piece");
            near = look_row(ui, &[(Near::Hand, "Back"), (Near::Palm, "Palm")]);
            note(ui, "Made to the client's own hand: girths and fingers are on the left under Measurements, Hands. How far the hand is open is there under Pose.");
        });
        group(ui, "Stuffing", |ui| {
            slide(ui, i, if hoof { "Hooves" } else { "Fingers" }, "Thickness of the stuffing around each finger. More makes them rounder and puffier", &mut p.stuff, 0.0..=3.0, Len);
            slide(ui, i, "Back of the hand", "", &mut p.back, 0.0..=2.6, Len);
            slide(ui, i, "Longer fingers", "How much further the paw reaches than the client's fingers, besides the stuffing", &mut p.longer, 0.0..=4.0, Len);
            if p.stuff < 0.05 && p.back < 0.05 {
                note(ui, "There is no stuffing in the hand now: the paw lies close around it.");
            }
        });
        group(ui, "Opening and cuff", |ui| {
            if !sewn {
                slide(ui, i, "Room", "Girth of the opening beyond the sleeve or arm that goes into it", &mut p.ease, 0.0..=5.0, Len);
                slide(ui, i, "Cuff", "How far it goes up the arm from the wrist", &mut p.cuff, 1.0..=20.0, Len);
                switch_row(ui, &mut p.own_cuff, "Own cuff", "The cuff is a piece of its own, from another fur", |ui| {
                    fur_pick(ui, i, furs, &uses, "hand cuffs", &mut p.cuff_color);
                });
            }
            if let Some(o) = opening {
                let more = paws::stretch(tucked, o);
                note(ui, format!("The opening is {} around, as big as the wrist with its sleeve. No zip.{}", len_text(o, i), if more > 0.02 { format!(" With the thumb tucked in the hand is {}, so take fur and lining that stretch by {:.0} % there.", len_text(tucked, i), more * 100.0) } else { String::new() }));
            }
            part(ui, "To get the hand out");
            ui.checkbox(&mut p.finger_slits, "Openings at the fingers").on_hover_text("A cut across the root of each finger, on the palm: the client's fingers come out to hold things");
            ui.checkbox(&mut p.wrist_slit, "Opening at the wrist").on_hover_text("A cut across the palm side of the wrist: the whole hand comes out");
        });
        let on = switch_group(ui, "Paw pads", "Pieces of their own, stuffed and sewn on", p.pads, |ui| {
            slide(ui, i, "Stuffing", "How far they stand out", &mut p.pad_stuff, 0.0..=1.5, Len);
            row(ui, "Cut from", "", |ui| fur_pick(ui, i, furs, &uses, "hand pads", &mut p.pad_color));
        });
        p.pads = on;
        if hoof {
            group(ui, "Hooves", |ui| {
                row(ui, "Made of", "", |ui| pills(ui, &mut p.hard, &[(false, "Fabric", "Two pieces each, stuffed. Take cloth that stretches a little, like fleece or minky"), (true, "3D print", "Hard shells to glue into the fur")]));
                row(ui, if p.hard { "Color of" } else { "Cut from" }, "", |ui| fur_pick(ui, i, furs, &uses, "hand claws", &mut p.claw_color));
            });
        } else {
            claw_box(ui, i, &mut p.claws, (&mut p.claw_len, &mut p.claw_tip), |ui| fur_pick(ui, i, furs, &uses, "hand claws", &mut p.claw_color));
        }
        group(ui, "Fabric", |ui| {
            row(ui, "Fur", "Short fur shows the shape of the fingers best", |ui| fur_pick(ui, i, furs, &uses, "hand paws", &mut p.color));
            switch_row(ui, &mut p.lining, "Lining", "A glove of its own inside, so that the stuffing stays in its place", |ui| {
                fur_pick(ui, i, furs, &uses, "hand lining", &mut p.lining_color);
            });
        });
        let had = &mut self.st.kept.right_hand;
        let mut c = p.right.or(*had).unwrap_or_default();
        let on = other_colors(ui, p.right.is_some(), |ui| {
            for (on, label, what, pick) in [
                (true, "Fur", "right hand paw", &mut c.fur),
                (p.own_cuff && !sewn, "Cuff", "right hand cuff", &mut c.cuff),
                (p.pads, "Paw pads", "right hand pads", &mut c.pads),
                (hoof || p.has_claws(), if hoof { "Hooves" } else { "Claws" }, "right hand claws", &mut c.claws),
                (p.lining, "Lining", "right hand lining", &mut c.lining),
            ] {
                if on {
                    row(ui, label, "", |ui| fur_pick(ui, i, furs, &uses, what, pick));
                }
            }
        });
        swap_right(&mut p.right, had, on, c);
        if ui.button("Reset the hand paws").on_hover_text("Style and colors stay").clicked() {
            let d = HandPaws::default();
            *p = HandPaws { on: true, style: p.style, worn: p.worn, color: p.color, cuff_color: p.cuff_color, pad_color: p.pad_color, claw_color: p.claw_color, lining_color: p.lining_color, right: p.right, ..d };
        }
        if let Some(n) = near {
            self.look_near(n);
        }
    }

    fn feet_boxes(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        let (can, sewn) = (self.st.can_sew_feet(), self.st.feet_sewn());
        let digi_suit = self.st.top.style.is_suit() && self.st.suit.digi;
        let calf_suit = self.st.can_sew_feet();
        let (mut fill_calf, mut pick) = (None, None);
        let room = (paws::boot_most(&self.built.person.body) * 2.0).floor() / 2.0;
        // where the left one goes over the middle, it stands in the right one
        let touch = self.built.garments.iter().flat_map(|g| &g.panels).filter(|q| paws::is_paw(&q.name) && !paws::is_hand(&q.name) && q.name.ends_with(" L")).any(|q| q.p.iter().any(|v| v.x < -0.3));
        let mut near = None;
        let uses = self.st.in_use();
        let (p, furs) = (&mut self.st.paws.feet, &mut self.st.furs);
        group(ui, "Feet paws", |ui| {
            let mut style = p.style;
            if row(ui, "Style", "", |ui| choose(ui, "foot_style", 190.0, &mut style, &FootStyle::ALL.map(|s| (s, s.label())))) {
                pick = Some(style);
            }
            note(ui, match p.style {
                FootStyle::Low => "One big round front with soft lines for the toes, and a boot that ends just above the ankle.",
                FootStyle::Digitigrade => "One big round front with soft lines for the toes, and a tall boot that has the calf and the hock in it.",
                FootStyle::Hooves => "One big round hoof, cloven in front, and a tall boot with a hock behind the ankle.",
                FootStyle::Sock => "Soft and close to the foot, with a small round front and paw prints below. There is no foam inside.",
            });
            worn_row(ui, &mut p.worn, can, "They go over the end of the legs, and come off", "The legs and the paws become one piece");
            near = look_row(ui, &[(Near::Foot, "Above"), (Near::Sole, "Below")]);
            note(ui, "Made to the client's own feet: length, width and girths are on the left under Measurements, Feet.");
        });
        group(ui, "Shape", |ui| {
            if !p.hoofed() {
                row(ui, "Toes", "", |ui| pills(ui, &mut p.toes, &[(3, "3", ""), (4, "4", ""), (5, "5", "")]));
            }
            let sock = p.style == FootStyle::Sock;
            let mut high = p.high.min(room);
            if slide(ui, i, "Height", "How far they go up from the ankle", &mut high, 3.0..=room, Len).changed() {
                p.high = high;
            }
            if sewn {
                note(ui, "The legs of the suit end there, and are sewn to the paws.");
            }
            slide(ui, i, if p.hoofed() { "Hoof size" } else { "Front size" }, if p.hoofed() { "How thick the filling of the hoof is" } else { "How far the big round front stands out around the toes" }, &mut p.stuff, if sock { 0.3..=1.6 } else { 0.8..=4.0 }, Len);
            if p.hoofed() {
                slide(ui, i, "Cleft", "How deep the line between the two halves of the hoof is", &mut p.groove, 1.0..=6.0, Len);
            } else {
                slide(ui, i, "Toe lines", "How deep the lines between the toes are. The front stays one round piece", &mut p.groove, 0.3..=if sock { 1.2 } else { 2.0 }, Len);
            }
            slide(ui, i, "Around the foot", "How thick the filling beside and above the foot is", &mut p.around, if sock { 0.2..=1.4 } else { 1.2..=4.5 }, Len);
            slide(ui, i, "Room inside", "More room for the foot, to wear a shoe inside", &mut p.room, 0.2..=2.5, Len);
            if touch {
                note(ui, "The two paws touch in this pose. To see them side by side, set Legs apart higher under Pose.");
            }
        });
        // low paws have no calf, only a height
        if p.style != FootStyle::Low {
            group(ui, "Calf", |ui| {
                if p.may_fill_calf() {
                    let mut calf = p.calf;
                    let none = if calf_suit { ("In the suit", "The calf is padded on the Padding tab, and goes into the paws with the leg") } else { ("None", "The paws follow the client's own calf") };
                    if row(ui, "Filling", "", |ui| pills(ui, &mut calf, &[(false, none.0, none.1), (true, "In the feet paws", "The paws go up over the calf, with its foam in them. The suit has none there")])) {
                        fill_calf = Some(calf);
                    }
                } else {
                    note(ui, "The filling of the calf is in these paws, and the suit has none there.");
                }
                if p.fills_calf() {
                    slide(ui, i, "Thickness", "Of the foam at the fullest place of the calf", &mut p.calf_fill, 0.0..=paws::CALF_MOST, Len);
                }
                if p.can_hock() {
                    slide(ui, i, "Hock stands out", "0 % = none. Not needed when the suit's own padding has one", &mut p.hock, 0.0..=*HOCK_OUT.end(), Share);
                    if p.has_hock() {
                        slide(ui, i, "Hock height", "As a share of the inseam", &mut p.hock_high, HOCK_HIGH, Share);
                        if digi_suit && !p.fills_calf() {
                            note(ui, "The suit is digitigrade as well. Its padding goes into the boot, and the bigger of the two hocks shows.");
                        }
                    }
                }
            });
        }
        let cloth = if p.hoofed() { "Fabric" } else { "Fur" };
        group(ui, "Sole", |ui| {
            row(ui, "Made of", "", |ui| pills(ui, &mut p.sole, &[(Sole::Fur, cloth, "Soft, for indoors"), (Sole::Foam, "Foam pad", "Cut from a sheet of dense foam, such as EVA, and glued under the paw")]));
            if p.sole == Sole::Foam {
                slide(ui, i, "Thickness", "Of the foam sheet", &mut p.thick, 0.5..=4.0, Len);
                row(ui, "Color", "", |ui| color_button(ui, &mut p.sole_color));
            }
            if p.style == FootStyle::Sock {
                row(ui, "Paw prints", "One under each toe and a big one under the ball of the foot", |ui| fur_pick(ui, i, furs, &uses, "feet pads", &mut p.pad_color));
            } else if !p.hoofed() {
                switch_row(ui, &mut p.pads, "Paw pads", "One under each toe and a big one under the ball of the foot", |ui| {
                    fur_pick(ui, i, furs, &uses, "feet pads", &mut p.pad_color);
                });
            }
            if p.has_pads() {
                if p.sole == Sole::Fur {
                    slide(ui, i, "   Stuffing", "How far they stand out", &mut p.pad_stuff, 0.0..=1.5, Len);
                }
            }
        });
        if p.hoofed() {
            group(ui, "Hooves", |ui| {
                row(ui, "Made of", "", |ui| pills(ui, &mut p.hard, &[(false, "Fabric", "Pieces to sew, over foam"), (true, "3D print", "One hard shell for each foot. The fur is glued to its edge")]));
                row(ui, if p.hard { "Color of" } else { "Cut from" }, "", |ui| fur_pick(ui, i, furs, &uses, "feet hooves", &mut p.hoof_color));
            });
        } else {
            claw_box(ui, i, &mut p.claws, (&mut p.claw_len, &mut p.claw_tip), |ui| fur_pick(ui, i, furs, &uses, "feet claws", &mut p.claw_color));
        }
        group(ui, "Fabric", |ui| {
            row(ui, "Boot", "", |ui| fur_pick(ui, i, furs, &uses, "feet paws", &mut p.color));
            if !p.hoofed() {
                row(ui, if p.sole == Sole::Fur { "Toes and sole" } else { "Toes" }, "", |ui| fur_pick(ui, i, furs, &uses, "toes", &mut p.toe_color));
            }
            switch_row(ui, &mut p.lining, "Lining", "A sock of its own inside, between the foot and the foam", |ui| {
                fur_pick(ui, i, furs, &uses, "feet lining", &mut p.lining_color);
            });
        });
        let had = &mut self.st.kept.right_foot;
        let mut c = p.right.or(*had).unwrap_or(p.colors());
        let on = other_colors(ui, p.right.is_some(), |ui| {
            for (on, label, what, pick) in [
                (true, "Boot", "right foot paw", &mut c.fur),
                (!p.hoofed(), if p.sole == Sole::Fur { "Toes and sole" } else { "Toes" }, "right toes", &mut c.toes),
                (p.has_pads(), "Paw pads", "right foot pads", &mut c.pads),
                (p.hoofed(), "Hooves", "right foot hooves", &mut c.hoof),
                (p.has_claws(), "Claws", "right foot claws", &mut c.claws),
                (p.lining, "Lining", "right foot lining", &mut c.lining),
            ] {
                if on {
                    row(ui, label, "", |ui| fur_pick(ui, i, furs, &uses, what, pick));
                }
            }
            if p.sole == Sole::Foam {
                row(ui, "Foam sole", "", |ui| color_button(ui, &mut c.sole));
            }
        });
        swap_right(&mut p.right, had, on, c);
        if p.has_filling() {
            note(ui, "The foam inside is made the way that is set on the Filling tab: as parts to print or as pieces of sheet foam.");
        } else {
            note(ui, if p.shapes_leg() { "Stuff the toes lightly with pillow filling. The calf is made the way that is set on the Filling tab: to print, or from sheet foam." } else { "Stuff the toes lightly with pillow filling." });
        }
        if ui.button("Reset the feet paws").on_hover_text("Style and colors stay").clicked() {
            let mut d = FeetPaws { on: true, worn: p.worn, color: p.color, toe_color: p.toe_color, pad_color: p.pad_color, hoof_color: p.hoof_color, sole_color: p.sole_color, claw_color: p.claw_color, lining_color: p.lining_color, right: p.right, ..FeetPaws::default() };
            d.pick(p.style);
            *p = d;
        }
        if let Some(s) = pick {
            self.st.pick_foot(s);
            if self.st.paws.feet.fills_calf() && self.st.top.style.is_suit() {
                self.status = "The calves are filled in the feet paws now, and no longer in the suit.".into();
            }
        }
        if let Some(on) = fill_calf {
            self.st.fill_calf(on, room);
            self.status = if on { "The calves are filled in the feet paws now, and no longer in the suit." } else { "The feet paws have no filling for the calves anymore." }.into();
        }
        if let Some(n) = near {
            self.look_near(n);
        }
    }

    /// Full suits and partials in one list.
    fn suit_type(&mut self, ui: &mut egui::Ui) {
        const TYPES: [((Cover, bool), &str); 5] = [((Cover::Full, true), "Full suit"), ((Cover::Full, false), "No calves"), ((Cover::Sleeves, true), "Sleeves"), ((Cover::Legs, true), "Legs"), ((Cover::SleevesLegs, true), "Sleeves and legs")];
        let covers = self.st.suit.covers;
        let mut pick = (covers, self.st.suit.calves || covers != Cover::Full);
        if row(ui, "Full suit type", "What the suit covers. The last three are for partials", |ui| choose(ui, "suit_type", 190.0, &mut pick, &TYPES)) {
            (self.st.suit.covers, self.st.suit.calves) = pick;
        }
        note(
            ui,
            match pick {
                (Cover::Full, true) => "From the neck to the ankles.",
                (Cover::Full, false) => "From the neck to just below the knee, to wear with tall feet paws.",
                (Cover::Sleeves, _) => "Two loose sleeves.",
                (Cover::Legs, _) => "Trousers up to the waist.",
                (Cover::SleevesLegs, _) => "Loose sleeves, and trousers up to the waist.",
            },
        );
    }

    fn suit_options(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        let room = neck_room(&self.built.person.body);
        let sewn = self.st.feet_sewn();
        let s = &mut self.st.suit;
        let covers = s.covers;
        group(ui, "Fabric and fit", |ui| {
            slide(ui, i, "Cut smaller", "Stretch fabrics are cut smaller than the body. Leave at 0 % for fur", &mut s.reduction, 0.0..=30.0, Percent);
            if covers.legs() {
                slide(ui, i, "Ease, body", "Extra girth over the padding: room to move, and for the fur's backing", &mut s.ease_body, 0.0..=30.0, Len);
            }
            slide(ui, i, "Ease, limbs", "Extra girth of the sleeves and legs", &mut s.ease_limbs, 0.0..=24.0, Len);
        });
        if covers.body() {
            group(ui, "Body", |ui| {
                // the neck is only so long
                let room = (room * 2.0).floor() / 2.0;
                let mut high = s.collar.min(room);
                if slide(ui, i, "Neck tube", "How far a tube of fabric goes up the neck. 0 = the suit ends at the base of the neck", &mut high, 0.0..=room, Len).changed() {
                    s.collar = high;
                }
                if s.collar >= 0.8 {
                    slide(ui, i, "Neck tube ease", "Extra girth of the tube around the neck", &mut s.collar_ease, 0.0..=16.0, Len);
                }
                row(ui, "Zip", "", |ui| pills(ui, &mut s.closure, &[(Closure::Back, "Back", ""), (Closure::Front, "Front", "Splits the belly panel in two"), (Closure::None, "None", "")]));
            });
        }
        if covers.arms() {
            group(ui, "Arms", |ui| {
                if !covers.body() {
                    slide(ui, i, "Sleeves start", "Distance below the shoulder", &mut s.sleeve_top, 0.0..=25.0, Len);
                }
                slide(ui, i, "Sleeves end", "Distance above the wrist", &mut s.sleeve_short, 0.0..=25.0, Len);
            });
        }
        if covers.legs() {
            group(ui, "Legs", |ui| {
                if !covers.body() {
                    slide(ui, i, "Waistline", "Above (+) or below (-) the natural waist", &mut s.rise, -12.0..=8.0, Len);
                    row(ui, "Calves", "Without them the legs end just below the knee, to wear with tall feet paws", |ui| pills(ui, &mut s.calves, &[(true, "On", ""), (false, "Off", "")]));
                }
                if sewn {
                    note(ui, "The legs end at the feet paws that are sewn to them. How high those go is set on the Paws tab.");
                } else if s.calves {
                    slide(ui, i, "Legs end", "Distance above the ankle", &mut s.leg_short, 0.0..=25.0, Len);
                } else {
                    slide(ui, i, "Legs end", "Above (+) or below (-) the fullest part of the calf", &mut s.thigh_end, -10.0..=8.0, Len);
                }
                row(ui, "Seams", "", |ui| {
                    pills(
                        ui,
                        &mut s.leg_seams,
                        &[(LegSeams::FrontBack, "Front and back", "Best for padded and digitigrade legs: the side shape is cut into each piece"), (LegSeams::Sides, "Both sides", "Like trousers")],
                    )
                });
            });
        }
        if ui.button("Reset the fit").on_hover_text("This page back to the suit's starting values. Colors and padding stay").clicked() {
            let p = SuitParams::preset(self.st.top.style);
            self.st.suit = SuitParams {
                reduction: p.reduction,
                ease_body: p.ease_body,
                ease_limbs: p.ease_limbs,
                collar: p.collar,
                collar_ease: p.collar_ease,
                closure: p.closure,
                sleeve_top: p.sleeve_top,
                sleeve_short: p.sleeve_short,
                rise: p.rise,
                leg_short: p.leg_short,
                thigh_end: p.thigh_end,
                leg_seams: p.leg_seams,
                ..self.st.suit.clone()
            };
            self.status = "Fit reset.".into();
        }
    }

    /// The palette, and below it a box for each part of the outfit.
    fn tab_colors(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        let suit = self.st.top.style.is_suit();
        self.palette(ui);
        if !suit {
            if self.st.top.style != TopStyle::None {
                group(ui, "Top", |ui| row(ui, "Color", "", |ui| color_button(ui, &mut self.st.top.color)));
            }
            if self.st.bottom.style != BottomStyle::None {
                group(ui, "Bottom", |ui| row(ui, "Color", "", |ui| color_button(ui, &mut self.st.bottom.color)));
            }
        } else {
            let sewn = self.st.feet_sewn();
            // feet paws that are sewn on may go up over all of the leg markings
            let over = sewn && self.st.suit.socks && self.st.padded_suit().marks_end(&self.built.person.body).is_none();
            let uses = self.st.in_use();
            let (s, furs) = (&mut self.st.suit, &mut self.st.furs);
            let covers = s.covers;
            group(ui, "Body", |ui| {
                row(ui, "Main color", "The whole suit, wherever there are no markings", |ui| fur_pick(ui, i, furs, &uses, "body", &mut s.color));
                if covers.legs() {
                    let help = if covers.body() { "A front panel from the throat to the crotch" } else { "A front panel from the waistline to the crotch" };
                    switch_row(ui, &mut s.belly, "Belly panel", help, |ui| fur_pick(ui, i, furs, &uses, "belly", &mut s.belly_color));
                    if s.belly {
                        slide(ui, i, "Belly width", "Share of the front", &mut s.belly_width, 0.15..=0.60, Share);
                    }
                }
            });
            if covers.arms() {
                group(ui, "Arms", |ui| {
                    switch_row(ui, &mut s.gloves, "Arm markings", "A second color on the lower arms", |ui| fur_pick(ui, i, furs, &uses, "arm markings", &mut s.mark_color));
                    if s.gloves {
                        slide(ui, i, "Length", "Share of the sleeve, from the wrist up", &mut s.glove_len, 0.1..=0.9, Share);
                    }
                });
            }
            if covers.legs() {
                group(ui, "Legs", |ui| {
                    if !s.calves && !sewn {
                        note(ui, "This suit ends below the knee, so there are no leg markings.");
                        return;
                    }
                    switch_row(ui, &mut s.socks, "Leg markings", "A second color on the lower legs", |ui| fur_pick(ui, i, furs, &uses, "leg markings", &mut s.sock_color));
                    if s.socks {
                        slide(ui, i, "Height", "Share of the leg, from the ankle up", &mut s.sock_len, 0.1..=0.9, Share);
                    }
                    if over {
                        note(ui, "The feet paws go up as high as these markings. Set them higher to see them, or pick another fur for the boot below.");
                    }
                });
            }
        }
        let (tail, paws) = (self.st.tail.style != TailStyle::None, self.st.paws.hands.on || self.st.paws.feet.on);
        if tail || paws {
            note(ui, match (tail, paws) {
                (true, true) => "What tail and paws are cut from is on their own tabs.",
                (true, false) => "What the tail is cut from is on its own tab.",
                _ => "What the paws are cut from is on their own tab.",
            });
        }
    }

    /// The fur palette: what each fur looks like, and what is cut from it.
    fn palette(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        let uses = self.st.in_use();
        let plain = !self.st.top.style.is_suit() && (self.st.top.style != TopStyle::None || self.st.bottom.style != BottomStyle::None);
        if uses.shown.is_empty() {
            note(ui, if plain { "The fur palette shows up here with the first part that is made of fur." } else { "Nothing to color yet. Pick a garment on the Outfit tab." });
            return;
        }
        let long = |m: f32| if i { format!("{:.2} yd", m / 0.9144) } else { format!("{m:.2} m") };
        let need: Vec<(u32, String)> = self.built.yardage.iter().filter(|y| y.sheet == 0.0).filter_map(|y| Some((y.fur?, long(y.metres)))).collect();
        let (mut gone, mut new) = (None, false);
        let furs = &mut self.st.furs;
        group(ui, "Fur palette", |ui| {
            for &id in &uses.shown {
                let twin = furs.first_like(id);
                let twin = (twin != id).then(|| furs.get(twin).map(|f| f.label())).flatten();
                let Some(f) = furs.get_mut(id) else { continue };
                ui.horizontal(|ui| {
                    color_button(ui, &mut f.color);
                    // (its usual name makes way as soon as another one is typed)
                    let field = ui.make_persistent_id(("fur name", id));
                    let mut name = if ui.memory(|m| m.has_focus(field)) { f.name.clone() } else { f.label() };
                    let r = ui.add(egui::TextEdit::singleline(&mut name).id(field).hint_text(f.usual_name()).desired_width(132.0));
                    if r.on_hover_text("Its name, here and in Ferret Pattern").changed() {
                        f.name = name;
                    }
                    pile_box(ui, i, &mut f.pile);
                    if f.own() && ui.add(egui::Button::new("×").frame(false)).on_hover_text("Take it out. What is cut from it goes back to its usual fur").clicked() {
                        gone = Some(id);
                    }
                });
                let mut on = uses.from(id).join(", ");
                if let Some(c) = on.get(..1).map(str::to_uppercase) {
                    on.replace_range(..1, &c);
                }
                note(ui, match (twin, on.is_empty(), need.iter().find(|n| n.0 == id)) {
                    (_, true, _) => "Not used yet".into(),
                    (Some(t), ..) => format!("{on}. Looks like {t}, so it is the same fabric"),
                    (None, _, Some(n)) => format!("{on}: {}", n.1),
                    _ => on,
                });
                ui.add_space(3.0);
            }
            new = ui.button("+ Add a fur").on_hover_text("Then pick it for the parts that are cut from it").clicked();
            note(ui, "Each fur is one fabric in Ferret Pattern, with all its pieces on it.");
        });
        if new {
            let id = furs.add_new();
            self.status = format!("{} is in the palette. Pick it for the parts that are cut from it.", furs.get(id).map_or(String::new(), |f| f.label()));
        }
        if let Some(id) = gone {
            let name = furs.get(id).map_or(String::new(), |f| f.label());
            furs.remove(id);
            self.status = format!("{name} is out of the palette.");
        }
    }

    fn tab_padding(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        let moved = self.st.calf_in_paws();
        let s = &mut self.st.suit;
        note(ui, "Tick the pads you want. The numbers are the thickness at the fullest point; the edges run out to nothing.");
        for (g, title) in [(PadGroup::Chest, "Upper body"), (PadGroup::Arms, "Arms"), (PadGroup::Hips, "Belly, hips and seat")] {
            let fields: Vec<_> = Pads::FIELDS.iter().filter(|f| f.group == g && s.reaches(f.name)).collect();
            if fields.is_empty() {
                continue;
            }
            group(ui, title, |ui| {
                for f in fields {
                    pad_row(ui, i, s, f);
                    if f.name == "Chest" && s.on.chest {
                        row(ui, "     Shape", "", |ui| {
                            ui.spacing_mut().button_padding.x = 6.0;
                            pills(ui, &mut s.chest, &[(Chest::Masculine, "Masculine", "Broad, flat chest muscles"), (Chest::Feminine, "Feminine", "Two round breasts"), (Chest::Rounded, "Rounded", "One soft cushion across the chest")])
                        });
                    }
                }
            });
        }
        if !s.covers.legs() {
            return;
        }
        let on = switch_group(ui, "Digitigrade legs", "Shaped like an animal's: the thigh leans forward and a hock stands out behind, so the leg reads as standing on its toes", s.digi, |ui| {
            for f in Pads::FIELDS.iter().filter(|f| f.group == PadGroup::Legs) {
                if s.reaches(f.name) && !(moved && f.name == "Calves") {
                    pad_row(ui, i, s, f);
                }
            }
            if moved {
                note(ui, "The calves are filled in the feet paws. Their thickness and the hock are on the Paws tab.");
            } else if !s.calves {
                note(ui, "This suit ends below the knee, so there is no calf and no hock. Digitigrade feet paws have both in them: pick them on the Paws tab.");
            } else if s.on.calves {
                part(ui, "Hock");
                slide(ui, i, "Stands out", "How far the backward-pointing ankle stands out. 100 % is the usual look", &mut s.digi_calf, HOCK_OUT, Share);
                slide(ui, i, "Height", "As a share of the inseam", &mut s.hock, HOCK_HIGH, Share);
            }
        });
        if on != s.digi {
            self.st.set_digi(on);
        }
    }

    /// How the pads and the tail are made, and what comes out of it.
    fn tab_filling(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        let pads = self.built.padding.solids.iter().any(|c| c.is_pad());
        let none = self.built.padding.solids.is_empty();
        let f = &mut self.st.suit.filling;
        group(ui, "Make it from", |ui| {
            pills(ui, &mut f.make, &MAKES);
            if none {
                note(ui, if self.st.tail.style != TailStyle::None && self.st.tail.empty { "There is nothing to fill: the tail is set to no filling on the Tail tab, and there is no padding." } else { NO_FILLING });
            }
        });
        if none {
            return;
        }
        let foam = f.make == Make::Foam;
        if foam || pads {
            group(ui, if foam { "Foam sheets" } else { "3D print" }, |ui| {
                if foam {
                    slide(ui, i, "Sheet thickness", "Of the foam you cut the pieces from", &mut f.sheet, 0.5..=6.0, Len);
                    row(ui, "Build", "", |ui| pills(ui, &mut f.layers, &[(false, "Shell", "One sheet that has the outer shape, hollow behind it"), (true, "Solid", "More layers inside it until the filling is full")]));
                }
                if pads {
                    slide(ui, i, "Gap to the body", "Room between the skin and the filling, for an undersuit", &mut f.gap, 0.0..=1.5, Len);
                    if foam {
                        ui.checkbox(&mut f.slit, "Fewer, larger pieces").on_hover_text("Thighs, calves and arms wrap around the limb in one piece where they can, open along the inside, instead of being closed from a front and a back piece");
                    } else {
                        slide(ui, i, "Thinnest wall", "Nothing is thinner than this. The borders end this thick", &mut f.wall, 0.2..=1.5, Len);
                        ui.checkbox(&mut f.slit, "Open along the inside").on_hover_text("Thighs, calves and arms go on without pulling them over the foot or hand");
                    }
                }
            });
        }
        if pads {
            group(ui, "Liner", |ui| {
                ui.checkbox(&mut f.liner, "Make a liner for the padding").on_hover_text("Covers the inside of the padding, where it lies on the body");
                note(ui, if foam { "Pieces of thin fabric, with seam allowance. The fabric is counted on the Check tab." } else { "Pieces of thin fabric, with seam allowance, and the same as thin shells to print. The fabric is counted on the Check tab." });
            });
        }
        group(ui, "Preview: what will be exported", |ui| {
            let waiting = self.built.draft || self.built.st.suit.filling.make != self.st.suit.filling.make;
            if foam && !waiting && self.built.padding.foam.garments.is_empty() {
                note(ui, "Nothing to cut: the filling is much thinner than the sheet.");
                return;
            }
            if foam && waiting {
                note(ui, "Working out the pieces…");
                return;
            }
            self.preview(ui);
            use crate::pieces::Shown;
            match (self.showing(), foam) {
                (Shown::Padding, true) => note(ui, "Click for a large view with every mark and the order of the work. Edges with the same letter are glued together. Close the darts (the wedges) first. There is no seam allowance."),
                (Shown::Liner, _) => note(ui, "Click for a large view with every mark. Cut along the solid lines, sew along the dashed ones."),
                (Shown::Shells, _) => note(ui, "Drag to turn, click for a large view. The shells are 1.2 mm thick and fit the inside of the padding."),
                (Shown::Padding, false) => {
                    note(ui, "Drag to turn, click for a large view. Every part is a closed mesh of its own.");
                    self.parts(ui);
                }
            }
        });
    }

    fn parts(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        let mut hot = None;
        egui::Grid::new("solids").num_columns(4).spacing([10.0, 4.0]).striped(true).show(ui, |ui| {
            for h in ["Part", "Liters each", "Thickest", "Size"] {
                ui.label(RichText::new(h).small().strong());
            }
            ui.end_row();
            for c in self.built.padding.solids.iter().filter(|c| !c.name.ends_with(" R")) {
                let r = ui.label(match c.name.strip_suffix(" L") {
                    Some(n) => format!("{n}, L and R"),
                    None => c.name.clone(),
                });
                let row = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), r.rect.y_range().expand(2.0));
                if ui.rect_contains_pointer(row) {
                    hot = Some(c.name.clone());
                }
                ui.label(format!("{:.1}", c.litres));
                ui.label(len_text(c.thick, i));
                let k = if i { 1.0 / 2.54 } else { 1.0 };
                ui.label(format!("{:.0} × {:.0} × {:.0}", c.size.x * k, c.size.z * k, c.size.y * k)).on_hover_text("Width, depth and height, to compare with your printer");
                ui.end_row();
            }
        });
        if hot != self.hot_part {
            self.hot_part = hot;
            ui.ctx().request_repaint();
        }
    }

    fn tab_tail(&mut self, ui: &mut egui::Ui) {
        let i = self.inch;
        group(ui, "Tail", |ui| row(ui, "Style", "", |ui| self.tail_list(ui)));
        let suit = self.st.top.style.is_suit() && self.st.suit.covers.legs();
        let uses = self.st.in_use();
        let (t, furs) = (&mut self.st.tail, &mut self.st.furs);
        group(ui, "Worn", |ui| {
        if suit {
            pills(ui, &mut t.belt, &[(false, "Sewn into the suit", "The back pieces get an opening that fits the tail's base"), (true, "On a belt", "A tail of its own")]);
        } else {
            note(ui, "On a belt, as a separate piece.");
        }
        if t.belt || !suit {
            ui.checkbox(&mut t.cap, "Cap").on_hover_text("Closes the base with a round piece of canvas, so the filling stays in");
            if t.cap {
                let before = t.loops;
                let mut on = before > 0;
                if ui.checkbox(&mut on, "Belt loop").on_hover_text("Straps sewn onto the cap for the belt to go through").changed() {
                    let had = &mut self.st.kept.loops;
                    t.loops = if on { had.take().unwrap_or(1) } else { 0 };
                    *had = (!on).then_some(before);
                }
                if t.loops > 0 {
                    slide(ui, i, "   Belt width", "", &mut t.belt_width, 2.0..=10.0, Len);
                    let mut n = t.loops as f32;
                    slide(ui, i, "   Loops", "Two or three keep a heavy tail from swinging", &mut n, 1.0..=3.0, Count);
                    t.loops = n.round() as u32;
                    if t.belt_width > widest_belt(t) + 0.05 {
                        note(ui, "The loop is longer than the cap. Take a narrower belt or a bigger base, or let the ends go into the base seam.");
                    }
                }
            }
        }
        slide(ui, i, "Height", "Above (+) or below (-) the usual spot", &mut t.height, -12.0..=15.0, Len);
        });
        group(ui, "Filling", |ui| {
            pills(ui, &mut t.empty, &[(false, "Mold or foam", "Made the way that is set on the Filling tab"), (true, "No filling", "The tail stays empty, to stuff it with pillow filling")]);
            note(ui, if t.empty { "Only the fur is made. Stuff the tail with pillow filling." } else { "Exported as a mold to print or as foam pieces, as set on the Filling tab." });
        });
        let shark = t.style == TailStyle::Shark;
        group(ui, "Shape", |ui| {
        slide(ui, i, "Length", "Along the middle of the tail", &mut t.length, 8.0..=180.0, Len);
        slide(ui, i, "Girth at the base", "", &mut t.base_girth, 14.0..=90.0, Len);
        if shark {
            slide(ui, i, "Fin height", "From the upper to the lower point of the fin", &mut t.fin, 10.0..=100.0, Len);
        } else {
            slide(ui, i, "Girth, fullest", "Without the fur's pile", &mut t.girth, 14.0..=140.0, Len);
        }
        slide(ui, i, "Lift", "Direction at the base: 0° is straight back, more is up", &mut t.lift, -75.0..=80.0, Deg);
        slide(ui, i, "Curl", "How much of this style's own curve", &mut t.curl, 0.0..=1.6, Share);
        });
        group(ui, "Colors", |ui| {
        row(ui, "Main", "", |ui| fur_pick(ui, i, furs, &uses, "tail", &mut t.color));
        row(ui, if shark { "Fin" } else { "Tip" }, "A color of its own", |ui| {
            ui.checkbox(&mut t.tip, "");
            if t.tip || t.stripes > 0 {
                fur_pick(ui, i, furs, &uses, "tail tip", &mut t.tip_color);
            }
        });
        if t.tip && !shark {
            slide(ui, i, "  Length", "Share of the tail", &mut t.tip_len, 0.05..=0.8, Share);
        }
        let mut n = t.stripes as f32;
        slide(ui, i, "Rings", "Around the tail, in the color of the tip", &mut n, 0.0..=8.0, Count);
        t.stripes = n.round() as u32;
        let mut n = t.layers.min(3) as f32;
        slide(ui, i, "Layers", "Colors that run along the tail, side by side with the main one", &mut n, 0.0..=3.0, Count);
        t.layers = n.round() as u32;
        if t.layers > 0 {
            row(ui, "   Lie along", "", |ui| pills(ui, &mut t.layers_top, &[(false, "The underside", ""), (true, "The top", "")]));
            for (k, l) in t.layer[..t.layers as usize].iter_mut().enumerate() {
                row(ui, &format!("   Layer {}", k + 1), if k == 0 { "Next to the main color" } else { "" }, |ui| fur_pick(ui, i, furs, &uses, ["tail layer 1", "tail layer 2", "tail layer 3"][k], &mut l.color));
                slide(ui, i, "      Width", "Share of the girth", &mut l.width, 0.05..=0.85, Share);
            }
        }
        });
        if ui.button("Reset this tail").clicked() {
            *t = TailParams { belt: t.belt, empty: t.empty, color: t.color, ..TailParams::preset(t.style) };
        }
        if suit {
            let a = self.st.tail.length;
            if a > 100.0 && !self.st.tail.belt {
                ui.add_space(4.0);
                card(ui, theme::MESSAGE, "Long tails are heavy. A belt inside the suit takes the weight off the fabric.", None);
            }
        }
    }

    fn tab_check(&mut self, ui: &mut egui::Ui) {
        group(ui, "Fabric needed", |ui| self.fabric(ui));
        group(ui, "Seams", |ui| self.seams(ui));
        fold_group(ui, "Girths", "The client, the avatar and the garment, measured around", |ui| self.girths(ui));
    }

    fn girths(&self, ui: &mut egui::Ui) {
        let inch = self.inch;
        let b = &self.built;
        let padded = b.fit.iter().any(|r| r.padded.is_some());
        let cut = if b.st.top.style.is_suit() { b.st.suit.reduction } else { 0.0 };
        let mut heads = vec!["", "Client", "Avatar"];
        if padded {
            heads.push("Padded");
        }
        heads.push("Garment");
        heads.push(if cut > 0.0 { "Cut to" } else { "Ease" });
        let val = |v: f32| format!("{:.1}", if inch { v / 2.54 } else { v });
        egui::Grid::new("fit").num_columns(heads.len()).spacing([12.0, 4.0]).striped(true).show(ui, |ui| {
            for h in &heads {
                ui.label(RichText::new(*h).small().strong());
            }
            ui.end_row();
            for r in &b.fit {
                ui.label(r.name);
                ui.label(val(r.client));
                ui.label(RichText::new(val(r.avatar)).color(if (r.avatar - r.client).abs() > (r.client * 0.02).max(1.2) { WARN } else { Color32::from_gray(0xd9) }));
                if padded {
                    ui.label(r.padded.map_or("–".into(), val));
                }
                match r.garment {
                    Some(g) => {
                        ui.label(val(g));
                        let under = r.padded.unwrap_or(r.avatar);
                        if cut > 0.0 {
                            ui.label(RichText::new(val(g * (1.0 - cut / 100.0))).color(GOOD));
                        } else {
                            let e = g - under;
                            ui.label(RichText::new(format!("{}{}", if e < 0.0 { "" } else { "+" }, val(e))).color(if e < -0.5 { WARN } else { GOOD }));
                        }
                    }
                    None => {
                        ui.label("–");
                        ui.label("–");
                    }
                }
                ui.end_row();
            }
        });
        note(ui, if inch { "All in inches, measured on the 3D shapes like with a tape." } else { "All in cm, measured on the 3D shapes like with a tape." });
        ui.add_space(3.0);
        ui.label(format!("Body loop: {}", len_text(b.person.trunk_loop, inch))).on_hover_text("From the shoulder through the legs and back up. The measurement that decides whether a full suit pulls at the crotch");
    }

    fn fabric(&self, ui: &mut egui::Ui) {
        let inch = self.inch;
        let b = &self.built;
        let (foam, liner) = (&b.padding.foam, &b.padding.liner);
        if b.yardage.is_empty() && foam.yardage.is_empty() {
            note(ui, "Nothing to cut yet.");
            return;
        }
        let mut sum = 0.0;
        let long = |m: f32| if inch { format!("{:.2} yd", m / 0.9144) } else { format!("{m:.2} m") };
        egui::Grid::new("fabric").num_columns(5).min_col_width(0.0).spacing([10.0, 4.0]).show(ui, |ui| {
            for (y, what) in b.yardage.iter().map(|y| (y, None)).chain(liner.yardage.iter().map(|y| (y, Some("thin, stretchy")))).chain(foam.yardage.iter().map(|y| (y, Some("foam")))) {
                let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), egui::Sense::hover());
                let c = y.color.map(|v| (v * 255.0) as u8);
                ui.painter().rect_filled(r, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
                ui.label(&y.name);
                ui.label(RichText::new(long(y.metres)).strong());
                ui.label(RichText::new(format!("{:.0} % used", y.filled * 100.0)).small().weak()).on_hover_text("How much of the roll the pieces cover. The rest is waste");
                let kind = match what {
                    Some("foam") => format!("{} thick", len_text(b.st.suit.filling.sheet, inch)),
                    Some(t) => t.into(),
                    None if y.sheet > 0.0 => format!("foam, {} thick", len_text(y.sheet, inch)),
                    None if y.pile > 0.0 => format!("fur, {} pile", len_text(y.pile, inch)),
                    None => "no pile".into(),
                };
                ui.label(RichText::new(kind).small().weak());
                ui.end_row();
                if what != Some("foam") {
                    sum += y.metres;
                }
            }
        });
        if b.yardage.len() + liner.yardage.len() > 1 {
            ui.label(format!("Fabric together: {}", long(sum)));
        }
        if self.packer.busy() {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(12.0));
                note(ui, "Fitting the pieces together more tightly…");
            });
        }
        note(ui, "Off a 150 cm (59 in) wide roll, packed the way Ferret Pattern does it, with 1 cm seam allowance and the pile all one way. Buy some extra for the head and mistakes.");

        if !b.draft {
            let rolls: Vec<(Sheet, &Yardage)> = b.yardage.iter().map(|y| (b.sheet(), y)).chain(liner.yardage.iter().map(|y| (liner.sheet(), y))).chain(foam.yardage.iter().map(|y| (foam.sheet(), y))).collect();
            let most = rolls.iter().map(|r| r.1.metres * 100.0).fold(1.0, f32::max);
            let k = (ui.available_width() / most).min(118.0 / ROLL);
            // short rolls side by side
            let wide = |y: &Yardage| ((y.metres * 100.0).max(20.0) * k).max(y.name.len() as f32 * 5.5);
            let (mut from, room) = (0, ui.available_width() + 1.0);
            while from < rolls.len() {
                let mut sum = 0.0;
                let n = rolls[from..].iter().take_while(|r| {
                    sum += wide(r.1) + 8.0;
                    sum - 8.0 <= room
                });
                let n = n.count().max(1);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (sheet, y) in &rolls[from..from + n] {
                        ui.allocate_ui(Vec2::new(wide(y), 10.0), |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(wide(y));
                                ui.add(egui::Label::new(RichText::new(&y.name).small().color(Color32::from_gray(165))).truncate());
                                draw_roll(ui, *sheet, y, k, inch);
                            })
                        });
                    }
                });
                from += n;
            }
            // pieces too round for flat cloth
            let mut round: Vec<(&str, f32)> = Vec::new();
            for (p, f) in b.garments.iter().zip(&b.flats).flat_map(|(g, f)| g.panels.iter().zip(f)) {
                if let Some(f) = f.as_ref().filter(|f| f.strain > paws::most_give(&p.name)) {
                    round.push((&p.name, f.strain));
                }
            }
            if !round.is_empty() {
                let most = round.iter().map(|r| r.1).fold(0.0, f32::max);
                let names: Vec<&str> = round.iter().map(|r| r.0).collect();
                ui.label(RichText::new(format!("{}: too round to lie flat, the cloth would have to give {:.0} %. Sew a dart or add a seam.", names.join(", "), most * 100.0)).small().color(theme::MESSAGE));
            }
        }

    }

    fn seams(&mut self, ui: &mut egui::Ui) {
        let inch = self.inch;
        let b = &self.built;
        note(ui, "Click a seam to find it in the 3D view.");
        let mut clicked = None;
        for (gi, v) in b.views.iter().enumerate() {
            egui::CollapsingHeader::new(RichText::new(format!("{} ({})", b.garments[gi].name, v.seams.len())).strong()).id_salt(("seams", gi)).default_open(b.views.len() == 1).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (si, s) in v.seams.iter().enumerate() {
                    let sel = self.selected_seam == Some((gi, si));
                    egui::Frame::new().fill(if sel { CARD_ON } else { theme::SIDE }).corner_radius(3).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let r = ui
                            .horizontal(|ui| {
                                ui.label(&s.name);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(len_text(s.len, inch)).weak()));
                            })
                            .response
                            .interact(egui::Sense::click());
                        if r.clicked() {
                            clicked = Some(if sel { None } else { Some((gi, si)) });
                        }
                    });
                }
            });
        }
        if let Some(c) = clicked {
            self.selected_seam = c;
        }
    }

    /// A list of everything there is to export, with a box to tick for each.
    fn tab_export(&mut self, ui: &mut egui::Ui) {
        if self.alone {
            self.design_box(ui);
        }
        let b = &self.built;
        let pads = b.padding.solids.iter().any(|c| c.is_pad());
        let make = b.st.suit.filling.make;
        let has = |f: fn(&crate::foam::Solid) -> bool| b.padding.solids.iter().any(f);
        let what = [(pads, "padding"), (has(|c| c.tail), "tail"), (has(|c| c.paw), "feet")].iter().filter(|q| q.0).map(|q| q.1).collect::<Vec<_>>();
        let mut what = match &what[..] {
            [a, b, c] => format!("{a}, {b} and {c}"),
            l => l.join(" and "),
        };
        if let Some(c) = what.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        for g in Group::ALL {
            let items: Vec<Item> = Item::ALL.into_iter().filter(|i| i.group() == g && i.offered(b)).collect();
            let title = match g {
                Group::Pattern => "Send to Ferret Pattern".into(),
                Group::Avatar => "Avatar".into(),
                Group::Garment => "Garment".into(),
                Group::Padding => format!("{what} molds, {}", if make == Make::Print { "3D print" } else { "foam sheets" }),
                Group::Liner => "Liner molds".into(),
                Group::Hard => "Claws and hooves, 3D print".into(),
                Group::Client => "Client and project".to_string(),
            };
            if g == Group::Liner && pads {
                group(ui, &title, |ui| {
                    ui.checkbox(&mut self.st.suit.filling.liner, "Make a liner for the padding").on_hover_text("Covers the inside of the padding, where it lies on the body. The same switch as on the Filling tab");
                    if self.st.suit.filling.liner {
                        ui.separator();
                        tick_list(ui, &mut self.export_opt, &items);
                    }
                });
            } else if g == Group::Pattern && self.alone {
                // (there is no Ferret Pattern to send it to: see `design_box`)
            } else if g == Group::Pattern && items.is_empty() {
                group(ui, &title, |ui| note(ui, "Nothing to send yet: the avatar has nothing on. Pick a top, a bottom, a tail or paws first."));
            } else if !items.is_empty() {
                group(ui, &title, |ui| {
                    tick_list(ui, &mut self.export_opt, &items);
                    if g == Group::Padding {
                        note(ui, format!("For {}, change \"Make it from\" on the Filling tab.", if make == Make::Print { "foam sheets" } else { "3D printing" }));
                    }
                });
            }
        }
        let o = &mut self.export_opt;
        group(ui, "Options", |ui| {
            row(ui, "Paper", "For the PDF files", |ui| pills(ui, &mut o.paper, &Paper::ALL.map(|p| (p, p.label(), ""))));
            row(ui, "Mesh size in", "For the OBJ files. STL files are always in mm", |ui| pills(ui, &mut o.units, &[(Units::Mm, "mm", ""), (Units::Cm, "cm", ""), (Units::M, "m", "")]));
            row(ui, "Garment mesh", "", |ui| {
                pills(ui, &mut o.separate_panels, &[(false, "Joined", "Pieces share their points at the seams, and the seams are marked"), (true, "Separate pieces", "Every piece has its own edge points")])
            });
        });
    }

    /// Without Ferret Pattern the design goes to the maker as a file.
    fn design_box(&mut self, ui: &mut egui::Ui) {
        let (there, changed) = (self.file.is_some(), self.has_changes());
        group(ui, "Send the design", |ui| {
            note(ui, "Saves everything you set here in one small file: name, measurements, outfit, sizes and colors. Send that file to the person who makes the suit.");
            if ["", Measurements::default().client.as_str()].contains(&self.st.m.client.trim()) {
                note(ui, "Type your name at the top left first, so that they know whose it is.");
            }
            ui.horizontal(|ui| {
                let text = if there { "Save the design again" } else { "Save the design…" };
                if ui.add_enabled(!there || changed, egui::Button::new(RichText::new(text).strong()).min_size(Vec2::new(150.0, 26.0)).fill(theme::BLUE)).clicked() {
                    self.save(false);
                }
                if let Some(f) = &self.file {
                    if ui.add(egui::Button::new("Show the file").min_size(Vec2::new(0.0, 26.0))).on_hover_text(f.display().to_string()).clicked() {
                        link::show_file(f);
                    }
                }
            });
            if let Some(name) = self.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().to_string()) {
                note(ui, if self.has_changes() { format!("{name} does not have your last changes yet.") } else { format!("{name} is ready to send.") });
            }
        });
    }

    /// The button that starts the export, always in sight below the list.
    fn export_foot(&mut self, ui: &mut egui::Ui) {
        let ready = self.is_current();
        let n = export::files(&self.built, "x", &self.export_opt).len();
        let send = !export::sending(&self.built, &self.export_opt).is_empty();
        ui.horizontal(|ui| {
            let files = if n == 1 { "1 file".to_string() } else { format!("{n} files") };
            // (with nothing on the avatar there is nothing to send yet)
            let only = n == 0 && (self.export_opt.has(Item::SendGarment) || self.export_opt.has(Item::SendFilling));
            let text = match (send || only, n) {
                (true, 0) => "Send to Ferret Pattern…".to_string(),
                (true, _) => format!("Send, and export {files}…"),
                _ => format!("Export {files}…"),
            };
            if ui.add_enabled(n > 0 || (send && ready), egui::Button::new(RichText::new(text).strong()).min_size(Vec2::new(150.0, 26.0)).fill(theme::BLUE)).on_hover_text("Shows the list first, and where it goes").clicked() {
                self.ask_export();
            }
            if !ready {
                note(ui, "Updating…");
            }
        });
        if let Some(rt) = self.return_to.clone() {
            ui.add_space(4.0);
            if ui.add_enabled(!self.built.garments.is_empty(), egui::Button::new("Send to the pattern app")).on_hover_text("Writes the garment mesh and everything ticked, then closes").clicked() {
                let mut opt = self.export_opt.clone();
                opt.set(Item::Garment, true);
                opt.set(Item::Seams, true);
                if self.do_export(&rt, &opt) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }
}

const MAKES: [(Make, &str, &str); 2] = [(Make::Print, "3D print", "Closed parts to print in a flexible material"), (Make::Foam, "Foam sheets", "Flat pieces to cut from sheet foam and glue together")];
const NO_FILLING: &str = "There is nothing to fill yet. Put on padding, a tail or feet paws on the Outfit tab. Padding needs at least one pad on its own tab.";

/// A drop-down list; true when another entry was picked.
fn choose<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, width: f32, cur: &mut T, items: &[(T, &str)]) -> bool {
    let was = *cur;
    let name = items.iter().find(|i| i.0 == was).map_or("", |i| i.1);
    egui::ComboBox::from_id_salt(id).width(width.min(ui.available_width())).height(400.0).selected_text(name).show_ui(ui, |ui| {
        for (v, label) in items {
            ui.selectable_value(cur, *v, *label);
        }
    });
    *cur != was
}

/// Over the suit, or part of it.
fn worn_row(ui: &mut egui::Ui, worn: &mut Worn, can: bool, over: &str, sewn: &str) {
    if can {
        row(ui, "Worn", "", |ui| pills(ui, worn, &[(Worn::Over, "On top", over), (Worn::Sewn, "Sewn into the suit", sewn)]));
    } else {
        note(ui, "On top, as a pair of its own. The outfit has nothing to sew them to.");
    }
}

/// Buttons that move the camera.
fn look_row(ui: &mut egui::Ui, at: &[(Near, &str)]) -> Option<Near> {
    row(ui, "Look at it from", "", |ui| at.iter().filter(|a| ui.button(a.1).clicked()).last().map(|a| a.0))
}

/// Colors of the right paw that are switched off are kept for the next time.
fn swap_right<T>(right: &mut Option<T>, kept: &mut Option<T>, on: bool, colors: T) {
    if on {
        (*right, *kept) = (Some(colors), None);
    } else if right.is_some() {
        (*right, *kept) = (None, Some(colors));
    }
}

/// What a new fur would be, while it is set up in the list of furs.
#[derive(Clone, Copy, Default)]
struct NewFur {
    on: bool,
    color: Color32,
    pile: f32,
}

/// The fur a part is cut from, and the palette to pick another one from. `what`: the part.
fn fur_pick(ui: &mut egui::Ui, inch: bool, furs: &mut Palette, uses: &InUse, what: &str, pick: &mut Pick) {
    let usual = uses.usual(what);
    let now = pick.0.filter(|&i| furs.get(i).is_some()).unwrap_or(usual);
    let (name, color, pile) = furs.get(now).map_or(Default::default(), |f| (f.label(), f.color, f.pile));
    let hit = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let square = theme::swatch(ui, color, egui::Sense::click());
        square | ui.add(egui::Button::new(format!("{name} ▾")).truncate())
    });
    let hit = hit.inner.on_hover_text("Cut it from another fur of the palette");
    let id = ui.make_persistent_id(("fur", what));
    if hit.clicked() {
        ui.data_mut(|d| d.insert_temp(id, NewFur::default()));
    }
    egui::Popup::menu(&hit).id(id.with("list")).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let mut list = uses.shown.clone();
        list.extend([usual, now].into_iter().filter(|i| !uses.shown.contains(i)));
        list.dedup();
        for f in list.iter().filter_map(|&i| furs.get(i)) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let text = if f.id == usual && list.len() > 1 { format!("{}  (usual)", f.label()) } else { f.label() };
                if (theme::swatch(ui, f.color, egui::Sense::click()) | ui.selectable_label(f.id == now, text)).clicked() {
                    // the usual one is followed, also when it becomes another one
                    *pick = Pick((f.id != usual).then_some(f.id));
                    ui.close();
                }
            });
        }
        ui.separator();
        let mut n: NewFur = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        if !n.on {
            if ui.button("+ New fur…").clicked() {
                let c = color.map(|v| (v * 255.0).round() as u8);
                n = NewFur { on: true, color: Color32::from_rgb(c[0], c[1], c[2]), pile };
            }
        } else {
            ui.spacing_mut().slider_width = 190.0;
            egui::color_picker::color_picker_color32(ui, &mut n.color, egui::color_picker::Alpha::Opaque);
            ui.horizontal(|ui| {
                ui.label("Pile");
                pile_box(ui, inch, &mut n.pile);
                if ui.add(egui::Button::new("Add and use it").fill(CARD_ON)).clicked() {
                    *pick = Pick(Some(furs.add([n.color.r(), n.color.g(), n.color.b()].map(|v| v as f32 / 255.0), n.pile)));
                    ui.close();
                }
            });
        }
        ui.data_mut(|d| d.insert_temp(id, n));
    });
}

/// The right paw's own colors; true while it has them.
fn other_colors(ui: &mut egui::Ui, on: bool, rows: impl FnOnce(&mut egui::Ui)) -> bool {
    switch_group(ui, "Right paw in other colors", "The colors above are then only for the left paw", on, |ui| {
        rows(ui);
        note(ui, "The colors further up are those of the left paw.");
    })
}

/// `shape`: how long they are, and how pointed.
fn claw_box(ui: &mut egui::Ui, inch: bool, claws: &mut Claws, shape: (&mut f32, &mut f32), color: impl FnOnce(&mut egui::Ui)) {
    group(ui, "Claws", |ui| {
        pills(ui, claws, &Claws::ALL.map(|c| (c, c.label(), ["", "Stuffed and sewn on by hand. Pointed ones are one piece each, blunt ones two", "On a round plate that stays inside, behind the fur, with holes to sew it on. The fur lies in the groove above it"][c as usize])));
        if *claws != Claws::None {
            slide(ui, inch, "Length", "From the fur to the tip", shape.0, CLAW_LONG, Len);
            slide(ui, inch, "Pointed", "0 % is blunt and round, 100 % as thin as a needle at its end", shape.1, 0.0..=1.0, Share);
            row(ui, if *claws == Claws::Print { "Color of" } else { "Cut from" }, "", color);
        }
    });
}

/// A pad's switch, and its thickness when it is on.
fn pad_row(ui: &mut egui::Ui, inch: bool, s: &mut SuitParams, f: &PadField) {
    let most = s.most(f);
    let t = (f.get)(&mut s.pads);
    // projects from before may have more, and a feminine chest more than a masculine one
    let mut v = t.min(most);
    switch_row(ui, (f.on)(&mut s.on), f.name, "", |ui| {
        if slider(ui, inch, &mut v, 0.0..=most, Len).changed() {
            *t = v;
        }
    });
}

/// Things to export, each with its kind of file on the right.
fn tick_list(ui: &mut egui::Ui, o: &mut export::ExportOptions, items: &[Item]) {
    let all = items.iter().all(|&i| o.has(i));
    for &i in items {
        let (name, kind, help) = i.about();
        ui.horizontal(|ui| {
            let mut on = o.has(i);
            if ui.checkbox(&mut on, name).on_hover_text(help).changed() {
                o.set(i, on);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(kind).small().color(Color32::from_gray(170))));
        });
    }
    if items.len() > 2 && ui.link(RichText::new(if all { "Tick none of these" } else { "Tick all of these" }).small()).clicked() {
        items.iter().for_each(|&i| o.set(i, !all));
    }
}

/// A roll of fabric with its pieces on it, lying on its side: the roll starts on the left.
fn draw_roll(ui: &mut egui::Ui, b: Sheet, y: &Yardage, k: f32, inch: bool) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new((y.metres * 100.0).max(20.0), ROLL) * k, egui::Sense::hover());
    let c = y.color.map(|v| (v * 255.0) as u8);
    let line = if y.color.iter().sum::<f32>() > 1.4 { Color32::from_gray(0x18) } else { Color32::from_gray(0xe6) };
    let paint = ui.painter_at(r);
    paint.rect_filled(r, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
    let mut hit = None;
    for l in &y.pieces {
        let Some(f) = &b.flats[l.garment][l.panel] else { continue };
        let rim = f.cut_line(0.0);
        let over = resp.hover_pos().is_some_and(|p| crate::marks::within(&rim, l.back((p.y - r.min.y) / k, (p.x - r.min.x) / k)));
        let at = |q: [f64; 2]| {
            let (x, d) = l.place(q);
            r.min + Vec2::new(d, x) * k
        };
        paint.add(egui::Shape::closed_line(rim.into_iter().map(at).collect(), egui::Stroke::new(if over { 2.5 } else { 1.0 }, line)));
        if over {
            hit = Some(format!("{}\n{} by {}", b.garments[l.garment].panels[l.panel].name, len_text(l.size.0, inch), len_text(l.size.1, inch)));
        }
    }
    resp.on_hover_text(hit.unwrap_or_else(|| y.name.clone()));
}
