//! Flat pieces in true size on ordinary paper, as a PDF file: every piece on as few sheets as
//! possible, which are taped together at grey frames, with an overview in front and the order of
//! the work behind.

use crate::drawing::{Ink, Plan, Stuff, ink};
use crate::marks::within;
use crate::pdf::{Align, Page, Pdf, text_width};
use crate::project::{Laid, Lay};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::PI;

type P2 = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    Letter,
    A4,
}

impl Paper {
    pub const ALL: [Paper; 2] = [Paper::Letter, Paper::A4];
    pub fn label(self) -> &'static str {
        match self {
            Paper::Letter => "Letter",
            Paper::A4 => "A4",
        }
    }
    /// Width and height in mm.
    pub fn size(self) -> (f64, f64) {
        match self {
            Paper::Letter => (215.9, 279.4),
            Paper::A4 => (210.0, 297.0),
        }
    }
    /// The part of a sheet that is used: its corner and its size. Home printers need the rest.
    fn frame(self) -> (P2, P2) {
        let (w, h) = self.size();
        ([9.0, 13.0], [w - 18.0, h - 23.0])
    }
}

/// How a piece lies on a block of sheets: turned by `a`, then moved. In mm, y down.
#[derive(Clone, Copy)]
struct Place {
    a: f64,
    at: P2,
}

impl Place {
    fn map(&self, q: P2) -> P2 {
        let (s, c) = self.a.sin_cos();
        let (x, y) = (q[0] * 10.0, -q[1] * 10.0);
        [c * x - s * y + self.at[0], s * x + c * y + self.at[1]]
    }
}

/// Sheets that are taped together (or a single one) with what lies on them.
struct Block<'a> {
    pieces: Vec<(&'a Laid, &'a Lay, Place)>,
    /// column and row of the sheets that are used, row by row
    sheets: Vec<(usize, usize)>,
}

/// Points along a closed line, at most `step` apart.
fn dense(l: &[P2], step: f64) -> Vec<P2> {
    let mut out = Vec::new();
    for (i, a) in l.iter().enumerate() {
        let b = l[(i + 1) % l.len()];
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / step).ceil().max(1.0) as usize;
        out.extend((0..n).map(|k| k as f64 / n as f64).map(|t| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]));
    }
    out
}

fn bounds(l: &[P2]) -> (P2, P2) {
    l.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(a, b), p| ([a[0].min(p[0]), a[1].min(p[1])], [b[0].max(p[0]), b[1].max(p[1])]))
}

/// The sheets a closed line and its inside lie on.
fn used(l: &[P2], t: P2) -> Vec<(usize, usize)> {
    let mut on: Vec<(usize, usize)> = l.iter().map(|p| ((p[1] / t[1]).max(0.0) as usize, (p[0] / t[0]).max(0.0) as usize)).collect();
    let (_, hi) = bounds(l);
    for r in 0..(hi[1] / t[1]).ceil() as usize {
        for c in 0..(hi[0] / t[0]).ceil() as usize {
            if within(l, [(c as f64 + 0.5) * t[0], (r as f64 + 0.5) * t[1]]) {
                on.push((r, c));
            }
        }
    }
    on.sort_unstable();
    on.dedup();
    on.into_iter().map(|(r, c)| (c, r)).collect()
}

/// Room left around a piece (mm).
const EDGE: f64 = 2.0;

/// The way to turn and move a piece so that it needs the fewest sheets, upright if that is as good.
fn best(line: &[P2], t: P2) -> (Place, Vec<(usize, usize)>) {
    let cm: Vec<P2> = dense(line, 0.25);
    let mut best: Option<(usize, Place, Vec<(usize, usize)>)> = None;
    for k in 0..36 {
        // from upright on, to both sides
        let k = if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 };
        let a = PI + k as f64 * PI / 18.0;
        let turned: Vec<P2> = cm.iter().map(|&q| Place { a, at: [0.0; 2] }.map(q)).collect();
        let (lo, hi) = bounds(&turned);
        let size = [hi[0] - lo[0] + 2.0 * EDGE, hi[1] - lo[1] + 2.0 * EDGE];
        let slack = [0, 1].map(|i| (size[i] / t[i]).ceil() * t[i] - size[i]);
        for s in 0..25 {
            let at = [slack[0] * (s % 5) as f64 / 4.0 - lo[0] + EDGE, slack[1] * (s / 5) as f64 / 4.0 - lo[1] + EDGE];
            let on = used(&turned.iter().map(|p| [p[0] + at[0], p[1] + at[1]]).collect::<Vec<_>>(), t);
            if best.as_ref().is_none_or(|b| on.len() < b.0) {
                best = Some((on.len(), Place { a, at }, on));
            }
        }
    }
    let (_, place, on) = best.expect("at least one way was tried");
    (place, on)
}

fn blocks<'a>(plan: &'a Plan, t: P2) -> Vec<Block<'a>> {
    let all: Vec<(&Laid, &Lay)> = plan.sheet.yardage.iter().flat_map(|y| y.pieces.iter().map(|l| (l, &y.lay))).filter(|q| plan.flat(q.0).is_some_and(|f| f.rim.len() > 2)).collect();
    let line = |i: usize| plan.flat(all[i].0).map(|f| f.cut_line(all[i].1.allowance)).unwrap_or_default();
    let found = crate::field::par_map(all.len(), 1, |i| best(&line(i), t));
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by_key(|&i| (all[i].0.garment, all[i].0.panel));
    let (mut out, mut small) = (Vec::new(), Vec::new());
    for i in order {
        let (place, sheets) = &found[i];
        if sheets.len() > 1 {
            out.push(Block { pieces: vec![(all[i].0, all[i].1, *place)], sheets: sheets.clone() });
        } else {
            small.push(i);
        }
    }
    // small pieces share a sheet, in rows
    let size = |i: usize| {
        let (lo, hi) = bounds(&line(i).iter().map(|&q| found[i].0.map(q)).collect::<Vec<_>>());
        (lo, [hi[0] - lo[0] + 2.0 * EDGE, hi[1] - lo[1] + 2.0 * EDGE])
    };
    small.sort_by(|&a, &b| size(b).1[1].total_cmp(&size(a).1[1]));
    // rows of each shared sheet: where they begin, how high they are and how full
    let mut rows: Vec<(usize, f64, f64, f64)> = Vec::new();
    let first = out.len();
    for i in small {
        let (lo, s) = size(i);
        let k = rows.iter().position(|r| r.3 + s[0] <= t[0] && s[1] <= r.2 + 1e-6).unwrap_or_else(|| {
            let free = |b: usize| rows.iter().filter(|r| r.0 == b).map(|r| r.1 + r.2).fold(0.0, f64::max);
            let b = (first..out.len()).find(|&b| free(b) + s[1] <= t[1]).unwrap_or_else(|| {
                out.push(Block { pieces: vec![], sheets: vec![(0, 0)] });
                out.len() - 1
            });
            rows.push((b, free(b), s[1], 0.0));
            rows.len() - 1
        });
        let r = &mut rows[k];
        let was = found[i].0;
        out[r.0].pieces.push((all[i].0, all[i].1, Place { at: [was.at[0] + r.3 + EDGE - lo[0], was.at[1] + r.1 + EDGE - lo[1]], ..was }));
        r.3 += s[0];
    }
    out
}

/// Text in lines that are not wider than `mm`.
fn wrap(t: &str, pt: f64, mm: f64) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    for w in t.split_whitespace() {
        let last = out.last_mut().unwrap();
        let longer = if last.is_empty() { w.to_string() } else { format!("{last} {w}") };
        if last.is_empty() || text_width(&longer, pt) * 25.4 / 72.0 <= mm {
            *last = longer;
        } else {
            out.push(w.to_string());
        }
    }
    out
}

const PER_MM: f64 = 72.0 / 25.4;

/// One piece, mapped onto the page. `scale` 1 = true size; smaller only shows its outline.
fn draw(pg: &mut Page, plan: &Plan, (l, lay, place): (&Laid, &Lay, Place), to: impl Fn(P2) -> (f64, f64)) {
    for i in ink(plan, l, lay, false) {
        match i {
            Ink::Line { class, color, at, closed } => {
                let pts: Vec<(f64, f64)> = at.into_iter().map(|q| to(place.map(q))).collect();
                pg.stroke_rgb(color);
                pg.line_width(match class {
                    "sew" => 0.25,
                    "mark" => 0.5,
                    _ => 0.45,
                });
                match class {
                    "sew" => pg.dash(3.0, 1.8),
                    "place" => pg.dash(0.9, 1.1),
                    _ => {}
                }
                pg.polyline(&pts, closed);
                pg.solid();
            }
            Ink::Text { class, color, at, down, size, text } => {
                let (x, y) = to(place.map(at));
                pg.fill_rgb(color);
                pg.text(x, y + down, size * 0.95 * PER_MM, &text, Align::Center, !class.is_empty());
            }
            Ink::Disc { color, at, r, text } => {
                let (x, y) = to(place.map(at));
                pg.fill_rgb(color);
                pg.fill_polygon(&(0..32).map(|k| k as f64 / 32.0 * 2.0 * PI).map(|a| (x + r * a.cos(), y + r * a.sin())).collect::<Vec<_>>());
                pg.fill_rgb([255; 3]);
                pg.text(x, y + r * 0.42, r * if text.len() > 1 { 1.0 } else { 1.25 } * PER_MM, &text, Align::Center, true);
            }
            Ink::Arrow { at, way, down, half, text, size } => {
                let (p, q) = (place.map(at), place.map([at[0] + way[0], at[1] + way[1]]));
                let d = [(q[0] - p[0]) / 10.0 * half, (q[1] - p[1]) / 10.0 * half];
                let (x, y) = to([p[0], p[1] + down]);
                let tip = (x + d[0], y + d[1]);
                pg.stroke_rgb([0; 3]);
                pg.fill_rgb([0; 3]);
                pg.line_width(0.45);
                pg.line((x - d[0], y - d[1]), tip);
                let k = 0.32;
                pg.polyline(&[(tip.0 - d[0] * k - d[1] * k, tip.1 - d[1] * k + d[0] * k), tip, (tip.0 - d[0] * k + d[1] * k, tip.1 - d[1] * k - d[0] * k)], false);
                pg.text(x + d[0].abs() + 1.5, y + size * 0.35, size * 0.95 * PER_MM, text, Align::Left, false);
            }
        }
    }
}

/// Places where a line goes from one sheet to the next, on the edges of the sheet at `o`.
fn crossings(l: &[P2], o: P2, t: P2) -> Vec<P2> {
    let mut out = Vec::new();
    for (i, a) in l.iter().enumerate() {
        let b = l[(i + 1) % l.len()];
        for k in 0..2 {
            for e in [o[k], o[k] + t[k]] {
                if (a[k] < e) != (b[k] < e) {
                    let q = a[1 - k] + (b[1 - k] - a[1 - k]) * (e - a[k]) / (b[k] - a[k]);
                    if q >= o[1 - k] && q <= o[1 - k] + t[1 - k] {
                        out.push(if k == 0 { [e, q] } else { [q, e] });
                    }
                }
            }
        }
    }
    out
}

/// The whole file, and how many pages it has.
pub fn pdf(plan: &Plan, paper: Paper, len: impl Fn(f32) -> String) -> (Vec<u8>, usize) {
    let (pw, ph) = paper.size();
    let (o, t) = paper.frame();
    let blocks = blocks(plan, t);
    let count: usize = blocks.iter().map(|b| b.sheets.len()).sum();
    const DARK: [u8; 3] = [30; 3];
    const GREY: [u8; 3] = [140; 3];
    let mut pages: Vec<Page> = Vec::new();

    // the overview
    let mut pg = Page::new(pw, ph);
    let mut y = o[1] + 6.0;
    pg.fill_rgb(DARK);
    pg.text(o[0], y, 16.0, &plan.title, Align::Left, true);
    y += 8.0;
    let mut say = vec![
        format!("{count} sheets of {} paper. Print them at 100 % (\"Actual size\"), then measure the bar below.", paper.label()),
        "Cut the left and the top margin off along the gray frame, lay each sheet on its neighbors so that the frames and the black diamonds meet, and tape them together. Every piece has its own group of sheets.".to_string(),
    ];
    say.extend(plan.how.iter().cloned());
    for p in say {
        for l in wrap(&p, 9.5, t[0]) {
            pg.text(o[0], y, 9.5, &l, Align::Left, false);
            y += 4.3;
        }
        y += 1.6;
    }
    y += 3.0;
    pg.stroke_rgb(DARK);
    pg.line_width(0.3);
    pg.line((o[0], y), (o[0] + 100.0, y));
    for k in 0..=10 {
        let x = o[0] + 10.0 * k as f64;
        pg.line((x, y - if k % 5 == 0 { 3.0 } else { 1.8 }), (x, y));
    }
    pg.text(o[0] + 104.0, y, 9.0, "This bar must be exactly 10 cm (100 mm) long.", Align::Left, true);
    y += 9.0;

    // every group of sheets, small
    const SMALL: f64 = 0.095;
    let (cw, ch) = (t[0] * SMALL, t[1] * SMALL);
    let mut first = 1;
    let mut firsts = Vec::new();
    let (mut x, mut high) = (o[0], 0.0f64);
    for b in &blocks {
        firsts.push(first);
        let cols = b.sheets.iter().map(|s| s.0).max().unwrap_or(0) + 1;
        let rows = b.sheets.iter().map(|s| s.1).max().unwrap_or(0) + 1;
        let names: Vec<&str> = b.pieces.iter().map(|p| plan.name(p.0)).collect();
        let label = if names.len() > 2 { format!("{} small pieces", names.len()) } else { names.join(", ") };
        let last = first + b.sheets.len() - 1;
        let under = if last > first { format!("sheets {first} to {last}") } else { format!("sheet {first}") };
        let w = (cols as f64 * cw).max(text_width(&label, 7.0) / PER_MM) + 5.0;
        let h = rows as f64 * ch + 11.0;
        if x + w > o[0] + t[0] + 5.0 {
            (x, y, high) = (o[0], y + high, 0.0);
        }
        if y + h > o[1] + t[1] {
            pages.push(std::mem::replace(&mut pg, Page::new(pw, ph)));
            (x, y, high) = (o[0], o[1] + 4.0, 0.0);
        }
        let to = |q: P2| (x + q[0] * SMALL, y + q[1] * SMALL);
        pg.line_width(0.15);
        pg.stroke_rgb(GREY);
        for (k, s) in b.sheets.iter().enumerate() {
            let (a, d) = to([s.0 as f64 * t[0], s.1 as f64 * t[1]]);
            pg.rect(a, d, cw, ch);
            pg.fill_rgb(GREY);
            pg.text(a + 0.8, d + 2.8, 6.0, &(first + k).to_string(), Align::Left, false);
        }
        pg.stroke_rgb([0; 3]);
        pg.line_width(0.3);
        for (l, lay, place) in &b.pieces {
            if let Some(f) = plan.flat(l) {
                pg.polyline(&f.cut_line(lay.allowance).into_iter().map(|q| to(place.map(q))).collect::<Vec<_>>(), true);
            }
        }
        pg.fill_rgb(DARK);
        pg.text(x, y + rows as f64 * ch + 3.6, 7.0, &label, Align::Left, true);
        pg.fill_rgb([90; 3]);
        pg.text(x, y + rows as f64 * ch + 6.8, 7.0, &under, Align::Left, false);
        x += w;
        high = high.max(h);
        first = last + 1;
    }
    pages.push(pg);

    // the sheets in true size
    for (b, first) in blocks.iter().zip(&firsts) {
        let number: HashMap<(usize, usize), usize> = b.sheets.iter().enumerate().map(|(k, s)| (*s, first + k)).collect();
        let lines: Vec<Vec<P2>> = b.pieces.iter().filter_map(|(l, lay, p)| Some(plan.flat(l)?.cut_line(lay.allowance).into_iter().map(|q| p.map(q)).collect())).collect();
        for (k, &(c, r)) in b.sheets.iter().enumerate() {
            let from = [c as f64 * t[0], r as f64 * t[1]];
            let to = |q: P2| (o[0] + q[0] - from[0], o[1] + q[1] - from[1]);
            let mut pg = Page::new(pw, ph);
            let names: Vec<&str> = b.pieces.iter().map(|p| plan.name(p.0)).collect();
            let on = if b.sheets.len() > 1 { format!("{}: row {}, column {}", names[0], r + 1, c + 1) } else { names.join(", ") };
            pg.fill_rgb(DARK);
            pg.text(o[0], o[1] - 4.0, 8.5, &format!("Sheet {} of {count}", first + k), Align::Left, true);
            let on = if on.len() > 95 { format!("{}...", on.chars().take(92).collect::<String>()) } else { on };
            pg.text(o[0] + 32.0, o[1] - 4.0, 8.5, &on, Align::Left, false);
            pg.fill_rgb(GREY);
            pg.text(o[0], ph - 4.5, 7.0, &format!("{}  ·  {}  ·  print at 100 %", plan.title, paper.label()), Align::Left, false);
            pg.stroke_rgb([165; 3]);
            pg.line_width(0.2);
            pg.rect(o[0], o[1], t[0], t[1]);
            pg.save();
            pg.clip_rect(o[0] - 0.3, o[1] - 0.3, t[0] + 0.6, t[1] + 0.6);
            for &p in &b.pieces {
                draw(&mut pg, plan, p, to);
            }
            // where a line goes on, and on which sheet
            pg.fill_rgb([0; 3]);
            for q in lines.iter().flat_map(|l| crossings(l, from, t)) {
                let (x, y) = to(q);
                pg.fill_polygon(&[(x, y - 1.8), (x + 1.8, y), (x, y + 1.8), (x - 1.8, y)]);
            }
            pg.fill_rgb([26, 95, 180]);
            let beside = |c: Option<usize>, r: Option<usize>| number.get(&(c?, r?)).copied();
            let (mx, my) = (o[0] + t[0] * 0.5, o[1] + t[1] * 0.5);
            for (n, x, y, al) in [
                (beside(c.checked_sub(1), Some(r)), o[0] + 2.0, my, Align::Left),
                (beside(Some(c + 1), Some(r)), o[0] + t[0] - 2.0, my, Align::Right),
                (beside(Some(c), r.checked_sub(1)), mx, o[1] + 4.0, Align::Center),
                (beside(Some(c), Some(r + 1)), mx, o[1] + t[1] - 2.0, Align::Center),
            ] {
                if let Some(n) = n {
                    pg.text(x, y, 8.0, &format!("sheet {n}"), al, true);
                }
            }
            pg.restore();
            pages.push(pg);
        }
    }

    // the order of the work
    let mut pg = Page::new(pw, ph);
    let mut y = o[1] + 5.0;
    pg.fill_rgb(DARK);
    pg.text(o[0], y, 14.0, "Order of the work", Align::Left, true);
    y += 8.0;
    for (i, g) in plan.sheet.garments.iter().enumerate() {
        for (part, steps) in plan.work(i).steps(g, plan.stuff != Stuff::Foam, &len) {
            let lines: Vec<String> = steps.iter().flat_map(|s| wrap(s, 9.0, t[0] - 4.0)).collect();
            for (k, l) in std::iter::once(&part).chain(&lines).enumerate() {
                // a heading does not stay alone at the end of a page
                if y + if k == 0 { 12.0 } else { 0.0 } > o[1] + t[1] {
                    pages.push(std::mem::replace(&mut pg, Page::new(pw, ph)));
                    pg.fill_rgb(DARK);
                    y = o[1] + 5.0;
                }
                pg.text(o[0] + if k == 0 { 0.0 } else { 4.0 }, y, if k == 0 { 10.5 } else { 9.0 }, l, Align::Left, k == 0);
                y += if k == 0 { 4.8 } else { 4.2 };
            }
            y += 3.0;
        }
    }
    pages.push(pg);

    let mut out = Pdf::new(&plan.title);
    pages.into_iter().for_each(|p| out.add(p));
    (out.to_bytes(), out.page_count())
}
