//! Flat pieces on paper: a drawing in true size to cut by, and a guide with pictures that shows
//! which foam edges are glued together, and in which order. What is on a piece is worked out once
//! and drawn both here and on the pages of `sheets.rs`.

use crate::app::png_of;
use crate::flat::Flat;
use crate::geom::*;
use crate::marks::Assembly;
use crate::project::{Built, Laid, Lay, ROLL, Sheet};
use crate::render::{Camera, DrawMesh, Line3, SOLID, Scene, render};
use std::fmt::Write as _;

type P2 = [f64; 2];

fn text(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn css(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn id(s: &str) -> String {
    s.replace(' ', "_")
}

/// What the pieces are cut from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stuff {
    Foam,
    Liner,
    Cloth,
}

/// Flat pieces to draw, and what to say about them.
pub struct Plan<'a> {
    pub stuff: Stuff,
    pub title: String,
    pub sheet: Sheet<'a>,
    pub how: Vec<String>,
    lent: Option<&'a Assembly>,
    own: Vec<Assembly>,
}

impl<'a> Plan<'a> {
    fn new(b: &Built, stuff: Stuff, what: &str, sheet: Sheet<'a>, lent: Option<&'a Assembly>, own: Vec<Assembly>, how: Vec<String>) -> Plan<'a> {
        Plan { stuff, title: format!("{}: {what}", b.st.m.client.replace(['\n', '\r'], " ")), sheet, how, lent, own }
    }
    pub fn foam(b: &'a Built) -> Option<Plan<'a>> {
        let c = &b.padding.foam;
        let how = HOW.iter().map(|t| t.replace("{thick}", &b.st.suit.filling.sheet.to_string())).collect();
        (!c.garments.is_empty()).then(|| Plan::new(b, Stuff::Foam, "foam pieces", c.sheet(), Some(&c.assembly), vec![], how))
    }
    pub fn liner(b: &'a Built) -> Option<Plan<'a>> {
        let c = &b.padding.liner;
        let how = LINER.iter().map(|t| t.to_string()).collect();
        (!c.garments.is_empty()).then(|| Plan::new(b, Stuff::Liner, "liner pieces", c.sheet(), Some(&c.assembly), vec![], how))
    }
    /// The garment's own pieces.
    pub fn cloth(b: &'a Built) -> Option<Plan<'a>> {
        let own = b.garments.iter().zip(&b.flats).map(|(g, f)| Assembly::new(g, f, 0.0)).collect();
        let mut how: Vec<String> = CLOTH.iter().map(|t| t.to_string()).collect();
        let marks = |cut: bool| b.garments.iter().any(|g| g.marks.iter().any(|m| m.cut == cut));
        if marks(false) {
            how.push("Dotted lines show where a pad or a claw is sewn on. Its own piece has the same name.".into());
        }
        if b.hard.iter().any(|s| s.name.contains(" claw")) {
            how.push("Printed claws go through the fur from the inside: cut a hole along the dotted line. The fur lies in the groove, and is sewn to the plate below through its holes.".into());
        }
        if marks(true) {
            how.push("A solid line inside a piece is an opening: cut it open, nothing is taken away. Sew fur and lining together around it.".into());
        }
        if b.garments.iter().any(|g| g.fabrics.iter().any(|f| f.sheet > 0.0)) {
            how.push("Soles and pads from sheet foam have no seam allowance: cut them along the solid line and glue them on.".into());
        }
        if b.st.top.style.is_suit() && b.st.suit.reduction > 0.0 {
            how.push(format!("Stretch fabric: cut every piece {:.0} % smaller across the stretch.", b.st.suit.reduction));
        }
        (!b.garments.is_empty()).then(|| Plan::new(b, Stuff::Cloth, "pattern pieces", b.sheet(), None, own, how))
    }
    /// How the pieces of a garment go together.
    pub fn work(&self, garment: usize) -> &Assembly {
        self.lent.unwrap_or_else(|| &self.own[garment])
    }
    pub fn flat(&self, l: &Laid) -> Option<&Flat> {
        self.sheet.flats[l.garment][l.panel].as_ref()
    }
    pub fn name(&self, l: &Laid) -> &str {
        &self.sheet.garments[l.garment].panels[l.panel].name
    }
}

const HOW: [&str; 5] = [
    "Cut from foam {thick} cm thick along the black lines, straight down. There is no seam allowance. Copy the marks to the edge of the foam before you cut.",
    "Edges with the same letter are glued together, mark on mark: A1 on A1, A2 on A2, and so on. The letters are in the order of the work.",
    "A wedge that goes into a piece is a dart: its two sides have the same letter. Close it first. That is what makes the piece round.",
    "You see the pieces from outside, and the arrow points up the body, or along the tail to the body. The pieces with R in their name are the L pieces turned over.",
    "Edges marked open stay as they are. Where there is less room than the sheet is thick, there and at the end of a tail, shave the foam on the inside.",
];

const LINER: [&str; 4] = [
    "The liner covers the inside of the padding, where it lies on the body. Use a thin fabric that stretches a little, and cut along the solid lines: 1 cm seam allowance is included.",
    "Sew along the dashed lines. Edges with the same letter belong together, mark on mark: A1 on A1, A2 on A2, and so on. A wedge that goes into a piece is a dart: sew it first.",
    "You see the side that lies against the padding, and the arrow points up the body. The pieces with R in their name are the L pieces turned over.",
    "Edges marked open are sewn or glued to the border of the padding.",
];

const CLOTH: [&str; 3] = [
    "Cut along the solid lines and sew along the dashed ones: 1 cm seam allowance is included.",
    "Edges with the same letter belong together, mark on mark: A1 on A1, A2 on A2, and so on. A wedge that goes into a piece is a dart.",
    "You see the pieces from outside. The arrow shows the way the pile lies, or down the body on fabric without a pile.",
];

/// Color of the lines for what is sewn on top.
const PLACE: [u8; 3] = [0xc2, 0x18, 0x5b];

/// One thing on a piece. Places are points of the flat piece (cm); what is written there keeps
/// its distance on the page (mm), however the piece is turned.
pub enum Ink {
    Line { class: &'static str, color: [u8; 3], at: Vec<P2>, closed: bool },
    Text { class: &'static str, color: [u8; 3], at: P2, down: f64, size: f64, text: String },
    /// a letter in a disc
    Disc { color: [u8; 3], at: P2, r: f64, text: String },
    /// above a place, with a word beside it
    Arrow { at: P2, way: P2, down: f64, half: f64, text: &'static str, size: f64 },
}

/// Everything on one piece. `small` leaves out what cannot be read on a page.
pub fn ink(plan: &Plan, l: &Laid, lay: &Lay, small: bool) -> Vec<Ink> {
    let Some(f) = plan.flat(l) else { return vec![] };
    let g = &plan.sheet.garments[l.garment];
    let (panel, work) = (&g.panels[l.panel], plan.work(l.garment));
    const BLACK: [u8; 3] = [0; 3];
    let mut out = vec![Ink::Line { class: "cut", color: BLACK, at: f.cut_line(lay.allowance), closed: true }];
    if lay.allowance > 0.0 {
        out.push(Ink::Line { class: "sew", color: [0x55; 3], at: f.cut_line(0.0), closed: true });
    }
    let mid = work.names.get(l.panel).copied().unwrap_or([l.size.0 as f64 * 0.5, l.size.1 as f64 * 0.5]);
    let wide = l.size.0 as f64 * 10.0 / panel.name.len() as f64;
    // small pieces have small writing, and no big letters: mm from the middle to the edge
    let room = crate::marks::gap(&f.cut_line(0.0), mid, 1.0) as f64 * 10.0;
    let tight = !small && room < 50.0;
    let size = if small { (wide * 1.15).clamp(16.0, 28.0) } else { (wide * 1.3).clamp(5.0, 14.0).min(room / if tight { 4.6 } else { 3.6 }).max(4.0) };
    out.push(Ink::Text { class: "name", color: BLACK, at: mid, down: 0.0, size, text: panel.name.clone() });
    if !small {
        let less = (size * 0.6).max(if tight { 3.2 } else { 4.5 });
        let below = if plan.stuff == Stuff::Cloth { g.fabrics[panel.fabric].name.clone() } else if plan.stuff == Stuff::Liner { "this side to the padding".into() } else { "this side out".into() };
        out.push(Ink::Text { class: "", color: BLACK, at: mid, down: less * 1.4, size: less, text: below });
        // the flat piece has the way down the body, or the pile, along its second axis
        let (way, word) = match plan.stuff {
            Stuff::Cloth => ([0.0, 1.0], if g.fabrics[panel.fabric].pile > 0.0 { "pile" } else { "down" }),
            _ if panel.name.starts_with("Tail") && panel.name != "Tail base" => ([0.0, -1.0], "to the body"),
            _ => ([0.0, -1.0], "up"),
        };
        out.push(Ink::Arrow { at: mid, way, down: -size * if tight { 2.0 } else { 2.45 }, half: size * if tight { 0.85 } else { 1.15 }, text: word, size: less });
    }
    // where pads and claws are sewn on
    for m in g.marks.iter().filter(|m| m.panel == l.panel && m.idx.len() > 1) {
        let at: Vec<P2> = m.idx.iter().map(|&i| f.uv[i]).collect();
        let k = 1.0 / at.len() as f64;
        let mid = at.iter().fold([0.0; 2], |s, q| [s[0] + q[0] * k, s[1] + q[1] * k]);
        let wide = at.iter().map(|q| (q[0] - mid[0]).abs()).fold(0.0, f64::max) * 20.0;
        let name = m.name.trim_start_matches("Foot foam ").trim_start_matches("Paw lining ").trim_start_matches("Paw ").trim_end_matches(" L").trim_end_matches(" R");
        if m.cut {
            out.push(Ink::Line { class: "cut", color: BLACK, at, closed: false });
            if !small {
                out.push(Ink::Text { class: "", color: BLACK, at: mid, down: 4.0, size: (wide * 1.6 / (name.len() + 5) as f64).clamp(2.4, 4.0), text: format!("cut: {name}") });
            }
            continue;
        }
        out.push(Ink::Line { class: "place", color: PLACE, at, closed: false });
        if !small && !m.under.is_empty() {
            out.push(Ink::Text { class: "", color: PLACE, at: mid, down: 1.0, size: (wide * 1.6 / name.len() as f64).clamp(2.6, 5.0), text: name.into() });
        }
    }
    for j in work.joins.iter().filter(|j| j.panels.contains(&l.panel)) {
        for (e, big) in j.big.iter().enumerate().filter(|(e, _)| j.panels[*e] == l.panel) {
            let color = j.color;
            for (m, spot) in j.marks.iter().map(|m| &m[e]).enumerate() {
                let step = |by: f64| [spot.at[0] + spot.inward[0] * by, spot.at[1] + spot.inward[1] * by];
                let deep = if small { 1.6 } else if lay.allowance > 0.0 { 0.35 } else { 0.8 };
                out.push(Ink::Line { class: "mark", color, at: vec![step(-lay.allowance as f64), step(deep)], closed: false });
                if !small {
                    out.push(Ink::Text { class: "no", color, at: spot.text, down: 2.1, size: if tight { 4.5 } else { 6.0 }, text: format!("{}{}", j.letter, m + 1) });
                }
            }
            // a letter to see from far away
            let s = &j.marks[j.marks.len() / 2][e];
            let far = [s.at[0] + s.inward[0] * 3.2, s.at[1] + s.inward[1] * 3.2];
            if let Some(at) = if small { Some(far) } else { big.filter(|_| !tight) } {
                out.push(Ink::Disc { color, at, r: if small { 15.0 } else { 7.5 }, text: j.letter.clone() });
            }
        }
    }
    if !small {
        out.extend(work.open.iter().filter(|o| o.panel == l.panel).map(|o| Ink::Text { class: "", color: [0x66; 3], at: if tight { [o.at[0] + o.inward[0] * 0.6, o.at[1] + o.inward[1] * 0.6] } else { o.text }, down: 2.0, size: if tight { 3.6 } else { 5.5 }, text: if crate::paws::is_foam_toe(&panel.name) { "to the shoe" } else { "open edge" }.into() }));
    }
    out
}

/// All pieces side by side from the outside, in mm, and the length they take (cm).
fn pieces(plan: &Plan, small: bool) -> (String, f32) {
    let mut s = String::new();
    let mut top = 0.0;
    for y in plan.sheet.yardage {
        for l in &y.pieces {
            let at = |q: P2| {
                let (x, d) = l.place(q);
                (x as f64 * 10.0, (top + d) as f64 * 10.0)
            };
            let _ = writeln!(s, r#"<g id="{}">"#, id(plan.name(l)));
            for i in ink(plan, l, &y.lay, small) {
                let _ = match i {
                    Ink::Line { class, color, at: p, closed } => {
                        let d = p.iter().enumerate().fold(String::new(), |s, (i, &q)| {
                            let (x, y) = at(q);
                            s + &format!("{}{x:.2} {y:.2}", if i == 0 { "M" } else { "L" })
                        });
                        let color = if class == "mark" { format!(r#" stroke="{}""#, css(color)) } else { String::new() };
                        writeln!(s, r#"<path class="{class}"{color} d="{d}{}"/>"#, if closed { "Z" } else { "" })
                    }
                    Ink::Text { class, color, at: p, down, size, text: t } => {
                        let (x, y) = at(p);
                        let class = if class.is_empty() { String::new() } else { format!(r#" class="{class}""#) };
                        let color = if color == [0; 3] { String::new() } else { format!(r#" fill="{}""#, css(color)) };
                        writeln!(s, r#"<text{class}{color} x="{x:.1}" y="{:.1}" font-size="{size:.1}">{}</text>"#, y + down, text(&t))
                    }
                    Ink::Disc { color, at: p, r, text: t } => {
                        let (x, y) = at(p);
                        writeln!(s, r#"<circle class="big" fill="{}" cx="{x:.1}" cy="{y:.1}" r="{r}"/><text class="in" x="{x:.1}" y="{:.1}" font-size="{:.1}">{}</text>"#, css(color), y + r * 0.42, r * if t.len() > 1 { 1.0 } else { 1.25 }, text(&t))
                    }
                    Ink::Arrow { at: p, way, down, half, text: t, size } => {
                        let ((x, y), (u, v)) = (at(p), at([p[0] + way[0], p[1] + way[1]]));
                        let up = if v < y || u < x { -1.0 } else { 1.0 };
                        let (foot, tip, k) = (y + down - up * half, y + down + up * half, half * 0.3);
                        writeln!(s, r#"<path class="cut" d="M{x:.1} {foot:.1}V{tip:.1}m{:.1} {:.1}L{x:.1} {tip:.1}l{k:.1} {:.1}"/><text x="{:.1}" y="{:.1}" font-size="{size:.1}" style="text-anchor:start">{t}</text>"#, -k, -up * k, -up * k, x + k * 1.4, y + down + size * 0.35)
                    }
                };
            }
            s.push_str("</g>\n");
        }
        top += y.metres * 100.0;
    }
    (s, top)
}

const STYLE: &str = "path{fill:none;stroke-linejoin:round} .cut{stroke:#000;stroke-width:.6} .sew{stroke:#555;stroke-width:.4;stroke-dasharray:4 2.5} .mark{stroke-width:.7} .place{stroke:#c2185b;stroke-width:.45;stroke-dasharray:1.2 1.4} text{font-family:sans-serif;text-anchor:middle} .name,.no,.in{font-weight:bold} .in{fill:#fff}";

/// The pieces in true size, as an SVG file.
pub fn drawing(plan: &Plan) -> String {
    let (pieces, top) = pieces(plan, false);
    let high = top + 16.0;
    let mut s = String::new();
    let _ = writeln!(s, r#"<svg xmlns="http://www.w3.org/2000/svg" width="{ROLL}cm" height="{high:.1}cm" viewBox="0 0 {} {:.0}">"#, ROLL * 10.0, high * 10.0);
    let _ = writeln!(s, "<title>{}</title>\n<style>{STYLE}</style>", text(&plan.title));
    s.push_str(&pieces);
    let y = top * 10.0 + 20.0;
    let _ = writeln!(s, r#"<path class="cut" d="M20 {y}h100v100h-100z"/><text x="70" y="{}" font-size="8">10 cm: check the size</text>"#, y + 53.0);
    for (i, t) in std::iter::once(&plan.title).chain(&plan.how).enumerate() {
        let _ = writeln!(s, r#"<text x="140" y="{}" font-size="{}" style="text-anchor:start">{}</text>"#, y + 14.0 + 18.0 * i as f32, if i == 0 { 14 } else { 10 }, text(t));
    }
    s.push_str("</svg>\n");
    s
}

fn base64(d: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(d.len() * 4 / 3 + 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= c.len() { ABC[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

/// The whole filling from one side, with the letters of the joins.
fn picture(b: &Built, yaw: f32) -> Result<String, String> {
    const W: usize = 460;
    const H: usize = 600;
    let (p, g) = (&b.padding.foam, &b.padding.foam.garments[0]);
    let all = || g.panels.iter().flat_map(|q| &q.p);
    let (lo, hi) = all().fold((v3(f32::MAX, f32::MAX, f32::MAX), v3(f32::MIN, f32::MIN, f32::MIN)), |(l, h), p| (v3(l.x.min(p.x), l.y.min(p.y), l.z.min(p.z)), v3(h.x.max(p.x), h.y.max(p.y), h.z.max(p.z))));
    let mut cam = Camera { yaw, pitch: 0.06, dist: 60.0, target: (lo + hi) * 0.5, fov: 0.5, clip: crate::render::FAR, close: crate::render::FAR };
    let size = (W as f32, H as f32);
    let fits = |cam: &Camera| all().all(|q| cam.on_screen(*q, size).is_some_and(|s| s.0 > 24.0 && s.1 > 24.0 && s.0 < size.0 - 24.0 && s.1 < size.1 - 24.0));
    while !fits(&cam) && cam.dist < 3000.0 {
        cam.dist *= 1.03;
    }
    let mesh = |mesh| DrawMesh { mesh, cloth: false, shininess: 0.0, cover: SOLID, behind: 0.0 };
    let lines = p.joins.iter().map(|&[a, b]| Line3 { a, b, color: [0x5a, 0x3c, 0x14], width: 2.0, dash: 0.0, bias: 0.8 }).collect();
    let img = render(W, H, 2, &cam, &Scene { meshes: vec![mesh(&b.person.mesh), mesh(&b.pads_mesh)], lines, strands: &[], back: [[0xff; 3], [0xf0; 3]] });
    let mut s = format!(r#"<svg viewBox="0 0 {W} {H}"><image width="{W}" height="{H}" href="data:image/png;base64,{}"/>"#, base64(&png_of(&img)?));
    for (j, (x, y)) in p.assembly.tags(g, Some(&b.person.body), &cam, size, 24.0) {
        let j = &p.assembly.joins[j];
        let _ = write!(s, r##"<circle cx="{x:.0}" cy="{y:.0}" r="11" fill="{}" stroke="#fff"/><text class="in" x="{x:.0}" y="{:.0}" font-size="{}">{}</text>"##, css(j.color), y + 5.0, if j.letter.len() > 1 { 12 } else { 14 }, j.letter);
    }
    s.push_str("</svg>");
    Ok(s)
}

/// How to build the filling from foam, as a page for any browser, to print as well.
pub fn guide(b: &Built, plan: &Plan, len: impl Fn(f32) -> String) -> Result<String, String> {
    let (p, g, title) = (&b.padding.foam, &b.padding.foam.garments[0], &plan.title);
    let mut s = String::new();
    let _ = writeln!(s, "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{0}</title>\n<style>{STYLE}", text(title));
    s.push_str(
        "body{font:15px/1.5 sans-serif;color:#222;max-width:900px;margin:24px auto;padding:0 16px;-webkit-print-color-adjust:exact;print-color-adjust:exact}
h1{font-size:24px} h2{font-size:19px;margin-top:28px} h3{font-size:16px;margin:14px 0 4px}
.views{display:grid;grid-template-columns:1fr 1fr;gap:10px} .views svg,.all svg{width:100%;height:auto;display:block;border:1px solid #ccc}
.all .cut{stroke-width:2} .all .mark{stroke-width:3}
.part{break-inside:avoid} .part p{margin:3px 0 3px 34px;text-indent:-34px}
b.l{display:inline-block;width:26px;margin-right:8px;text-indent:0;text-align:center;border-radius:13px;color:#fff}
@media print{h2.new{break-before:page}}
</style></head><body>\n",
    );
    let _ = writeln!(s, "<h1>{}</h1>", text(title));
    for t in &plan.how {
        let _ = writeln!(s, "<p>{}</p>", text(t));
    }
    s.push_str("<h2>Where the letters meet</h2>\n<div class=\"views\">\n");
    // four sides at the same time
    let views = std::thread::scope(|sc| [0.45f32, -0.45, 2.45, -2.45].map(|yaw| sc.spawn(move || picture(b, yaw))).map(|t| t.join().map_err(|_| "the pictures could not be drawn".to_string()).and_then(|r| r)));
    for v in views {
        s.push_str(&v?);
        s.push('\n');
    }
    s.push_str("</div>\n<h2 class=\"new\">Order of the work</h2>\n");
    for (part, steps) in p.assembly.steps(g, false, len) {
        let _ = writeln!(s, "<div class=\"part\"><h3>{}</h3>", text(&part));
        for t in steps {
            let _ = match t.split_once(": ").and_then(|(l, t)| Some((p.assembly.joins.iter().find(|j| j.letter == l)?, t))) {
                Some((j, t)) => writeln!(s, r#"<p><b class="l" style="background:{}">{}</b>{}</p>"#, css(j.color), j.letter, text(t)),
                None => writeln!(s, "<p style=\"text-indent:0\">{}</p>", text(&t)),
            };
        }
        s.push_str("</div>\n");
    }
    let (pieces, top) = pieces(plan, true);
    let _ = writeln!(s, "<h2 class=\"new\">All pieces</h2>\n<div class=\"all\"><svg viewBox=\"0 0 {} {:.0}\">\n{pieces}</svg></div>\n</body></html>", ROLL * 10.0, top * 10.0);
    Ok(s)
}
