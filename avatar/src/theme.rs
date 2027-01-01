//! Look of the window: the colours of Ferret Pattern (dark greys, blue for what is chosen,
//! orange for the accent, red for seams) and a few small shared widgets.

use eframe::egui;
use egui::{Color32, RichText, Stroke, Vec2};
use std::ops::RangeInclusive;

pub const BG: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);
pub const HEADER: Color32 = Color32::from_rgb(0x28, 0x28, 0x28);
/// Behind the groups in the side panels.
pub const SIDE: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2b);
pub const BLUE: Color32 = Color32::from_rgb(0x47, 0x72, 0xb3);
pub const ACCENT: Color32 = Color32::from_rgb(0xf2, 0x60, 0x0c);
pub const CARD: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x3a);
/// Heading and outline of a group.
const HEAD: Color32 = Color32::from_rgb(0x4b, 0x4b, 0x4b);
const EDGE: Color32 = Color32::from_rgb(0x55, 0x55, 0x55);
pub const CARD_ON: Color32 = Color32::from_rgb(0x3d, 0x4a, 0x5e);
pub const MESSAGE: Color32 = Color32::from_rgb(0xe8, 0xc8, 0x90);
pub const GOOD: Color32 = Color32::from_rgb(0x9f, 0xd0, 0x8a);
pub const WARN: Color32 = Color32::from_rgb(0xff, 0x8a, 0x5a);
/// 3D view
pub const SEAM: [u8; 3] = [0xff, 0x30, 0x20];
pub const SELECT: [u8; 3] = [0xff, 0xa0, 0x00];

pub fn setup(ctx: &egui::Context) {
    let c = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = c(0x2b2b2b);
    v.extreme_bg_color = c(0x1d1d1d);
    v.faint_bg_color = c(0x363636);
    v.selection.bg_fill = BLUE;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.inactive.bg_fill = c(0x545454);
    v.widgets.inactive.weak_bg_fill = c(0x4a4a4a);
    v.widgets.hovered.bg_fill = c(0x656565);
    v.widgets.hovered.weak_bg_fill = c(0x5a5a5a);
    v.widgets.active.bg_fill = BLUE;
    v.widgets.active.weak_bg_fill = BLUE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, c(0xd9d9d9));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, EDGE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, c(0xe6e6e6));
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(6.0, 5.0);
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(10.5));
    });
}

/// A box of its own for settings that belong together: a heading on a strip, and `add` below it.
pub fn group<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    frame(ui, |ui| ui.label(RichText::new(title).strong().color(Color32::WHITE)), Some(add)).unwrap()
}

/// A group with a switch in its heading. What is in it only shows while it is on.
pub fn switch_group(ui: &mut egui::Ui, title: &str, help: &str, on: bool, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut now = on;
    let head = |ui: &mut egui::Ui| {
        let r = ui.checkbox(&mut now, RichText::new(title).strong().color(Color32::WHITE));
        if !help.is_empty() {
            r.on_hover_text(help);
        }
    };
    frame(ui, head, on.then_some(add));
    now
}

/// A group that opens when its heading is clicked, and is closed at first.
pub fn fold_group(ui: &mut egui::Ui, title: &str, help: &str, add: impl FnOnce(&mut egui::Ui)) {
    let id = ui.make_persistent_id(("fold", title));
    let was = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    let mut open = was;
    let head = |ui: &mut egui::Ui| {
        let (_, arrow) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::click());
        egui::collapsing_header::paint_default_icon(ui, if was { 1.0 } else { 0.0 }, &arrow);
        let name = ui.add(egui::Label::new(RichText::new(title).strong().color(Color32::WHITE)).selectable(false).sense(egui::Sense::click())).on_hover_text(help);
        let rest = ui.allocate_response(Vec2::new(ui.available_width(), 14.0), egui::Sense::click());
        open ^= arrow.clicked() || name.clicked() || rest.clicked();
    };
    frame(ui, head, was.then_some(add));
    if open != was {
        ui.data_mut(|d| d.insert_temp(id, open));
        ui.ctx().request_repaint();
    }
}

fn frame<H, R>(ui: &mut egui::Ui, head: impl FnOnce(&mut egui::Ui) -> H, add: Option<impl FnOnce(&mut egui::Ui) -> R>) -> Option<R> {
    ui.add_space(2.0);
    let r = egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0, EDGE)).corner_radius(5).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        let low = if add.is_some() { 0 } else { 5 };
        egui::Frame::new().fill(HEAD).corner_radius(egui::CornerRadius { nw: 5, ne: 5, sw: low, se: low }).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(head);
        });
        let add = add?;
        let body = egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 7, bottom: 8 });
        Some(
            body.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 5.0;
                add(ui)
            })
            .inner,
        )
    });
    ui.add_space(4.0);
    r.inner
}

/// A smaller heading inside a group, with a line above it.
pub fn part(ui: &mut egui::Ui, title: &str) {
    ui.add_space(2.0);
    ui.separator();
    ui.label(RichText::new(title).strong().color(Color32::from_gray(225)));
}

pub fn note(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).small().color(Color32::from_gray(165)));
}

/// A boxed message; true when its button was pressed.
pub fn card(ui: &mut egui::Ui, color: Color32, text: &str, button: Option<&str>) -> bool {
    let mut hit = false;
    egui::Frame::new().fill(CARD).corner_radius(4).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(color));
        if let Some(b) = button {
            hit = ui.button(b).clicked();
        }
    });
    hit
}

/// A row of buttons of which one is on.
pub fn pills<T: PartialEq + Copy>(ui: &mut egui::Ui, cur: &mut T, items: &[(T, &str, &str)]) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
        for (v, label, help) in items {
            let mut r = ui.add(egui::Button::new(*label).selected(*cur == *v));
            if !help.is_empty() {
                r = r.on_hover_text(*help);
            }
            if r.clicked() && *cur != *v {
                *cur = *v;
                changed = true;
            }
        }
    });
    changed
}

/// How a number is shown.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// cm, or inches when the user prefers them
    Len,
    Share,
    /// Already in hundredths.
    Percent,
    Deg,
    Count,
}

const LABEL_W: f32 = 112.0;

/// A switch in the column of the labels, and the rest of the row for `add` while it is on.
pub fn switch_row(ui: &mut egui::Ui, on: &mut bool, label: &str, help: &str, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let was = *on;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(LABEL_W, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(LABEL_W);
            let r = ui.checkbox(on, label);
            if !help.is_empty() {
                r.on_hover_text(help);
            }
        });
        if was {
            add(ui);
        }
    });
    *on != was
}

/// Label in its own column on the left, the rest of the row for `add`.
pub fn row<R>(ui: &mut egui::Ui, label: &str, help: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(LABEL_W, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(LABEL_W);
            let r = ui.add(egui::Label::new(label).truncate());
            if !help.is_empty() {
                r.on_hover_text(help);
            }
        });
        add(ui)
    })
    .inner
}

pub fn slide(ui: &mut egui::Ui, inch: bool, label: &str, help: &str, v: &mut f32, range: RangeInclusive<f32>, kind: Kind) -> egui::Response {
    let r = row(ui, label, help, |ui| slider(ui, inch, v, range, kind));
    if help.is_empty() { r } else { r.on_hover_text(help) }
}

/// A slider over the rest of the row.
pub fn slider(ui: &mut egui::Ui, inch: bool, v: &mut f32, range: RangeInclusive<f32>, kind: Kind) -> egui::Response {
    // a fixed share of the panel: following the number's width would push the panel wider
    ui.spacing_mut().slider_width = (ui.available_width() - 76.0).max(60.0);
    let s = egui::Slider::new(v, range);
    ui.add(match kind {
        Kind::Len => s.custom_formatter(move |v, _| len_text(v as f32, inch)).custom_parser(move |t| parse_length(t, inch)),
        Kind::Percent => s.custom_formatter(|v, _| format!("{v:.0} %")).custom_parser(|t| t.trim().trim_end_matches('%').trim().parse().ok()),
        Kind::Share => s.custom_formatter(|v, _| format!("{:.0} %", v * 100.0)).custom_parser(|t| t.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0)),
        Kind::Deg => s.fixed_decimals(0).suffix("°"),
        Kind::Count => s.fixed_decimals(0),
    })
}

/// Reads a length the way people write it, in cm: 88.5, 88,5 cm, 1.78 m, 38 1/2, 38.5 in, 5'10",
/// 5 ft 10. A bare number is in inches if `inch`, else in cm.
fn parse_length(t: &str, inch: bool) -> Option<f64> {
    let mut t = t.trim().to_lowercase().replace(',', ".");
    for (from, to) in [("inches", "\""), ("inch", "\""), ("in", "\""), ("feet", "'"), ("foot", "'"), ("ft", "'"), ("\u{2019}", "'"), ("\u{2032}", "'"), ("''", "\""), ("\u{201d}", "\""), ("\u{2033}", "\"")] {
        t = t.replace(from, to);
    }
    // whole numbers, decimals and fractions, added up
    let sum = |t: &str| {
        let mut s = 0.0;
        let mut any = false;
        for w in t.split_whitespace() {
            s += match w.split_once('/') {
                Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok().filter(|b| *b > 0.0)?,
                None => w.parse::<f64>().ok()?,
            };
            any = true;
        }
        any.then_some(s)
    };
    let cm = if let Some((feet, rest)) = t.split_once('\'') {
        let rest = rest.trim().trim_end_matches('"');
        (sum(feet)? * 12.0 + if rest.trim().is_empty() { 0.0 } else { sum(rest)? }) * 2.54
    } else if let Some(t) = t.strip_suffix('"') {
        sum(t)? * 2.54
    } else if let Some(t) = t.strip_suffix("cm") {
        sum(t)?
    } else if let Some(t) = t.strip_suffix("mm") {
        sum(t)? * 0.1
    } else if let Some(t) = t.strip_suffix('m') {
        sum(t)? * 100.0
    } else {
        sum(&t)? * if inch { 2.54 } else { 1.0 }
    };
    cm.is_finite().then_some(cm)
}

/// Number box for a length.
pub fn length_box(ui: &mut egui::Ui, inch: bool, v: &mut f32, range: RangeInclusive<f32>) -> egui::Response {
    let d = egui::DragValue::new(v).range(range).speed(0.1);
    ui.add(d.custom_formatter(move |v, _| if inch { format!("{:.2} in", v / 2.54) } else { format!("{v:.1} cm") }).custom_parser(move |t| parse_length(t, inch)))
}

/// Number box for the pile of a fur.
pub fn pile_box(ui: &mut egui::Ui, inch: bool, v: &mut f32) -> egui::Response {
    let d = egui::DragValue::new(v).range(0.0..=12.0).speed(0.05);
    ui.add(d.custom_formatter(move |v, _| if v < 0.05 { "no pile".into() } else { len_text(v as f32, inch) }).custom_parser(move |t| parse_length(t, inch).or(t.trim().starts_with("no").then_some(0.0))))
        .on_hover_text("Length of the pile. 0 = no fur, a smooth fabric")
}

/// A length in the user's unit.
pub fn len_text(cm: f32, inch: bool) -> String {
    if inch { format!("{:.1} in", cm / 2.54) } else { format!("{cm:.1} cm") }
}

/// A little square in a color.
pub fn swatch(ui: &mut egui::Ui, c: [f32; 3], sense: egui::Sense) -> egui::Response {
    let (r, hit) = ui.allocate_exact_size(Vec2::splat(16.0), sense);
    let c = c.map(|v| (v * 255.0).round() as u8);
    ui.painter().rect(r, 3.0, Color32::from_rgb(c[0], c[1], c[2]), Stroke::new(1.0, EDGE), egui::StrokeKind::Inside);
    hit
}

pub fn color_button(ui: &mut egui::Ui, c: &mut [f32; 3]) -> bool {
    let mut b = c.map(|v| (v * 255.0).round() as u8);
    let hit = ui.color_edit_button_srgb(&mut b).changed();
    if hit {
        *c = b.map(|v| v as f32 / 255.0);
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::parse_length;

    #[test]
    fn lengths_are_read_as_people_write_them() {
        let near = |t: &str, inch: bool, cm: f64| {
            let got = parse_length(t, inch).unwrap_or_else(|| panic!("{t} is not read"));
            assert!((got - cm).abs() < 1e-6, "{t}: {got}");
        };
        near("38", true, 96.52);
        near("38", false, 38.0);
        near("38.5 in", false, 97.79);
        near("38 1/2", true, 97.79);
        near("96.5 cm", true, 96.5);
        near("88,5", false, 88.5);
        near("1.78 m", false, 178.0);
        near("245 mm", false, 24.5);
        near("5'10\"", false, 177.8);
        near("5 ft 10 1/2 in", false, 179.07);
        near("5\u{2019}10\u{201d}", true, 177.8);
        near("6'", true, 182.88);
        for t in ["abc", "1/0", "", "cm", "5'x", "inf"] {
            assert!(parse_length(t, true).is_none(), "{t}");
        }
    }
}
