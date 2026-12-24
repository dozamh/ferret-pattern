//! A small PDF writer for printed patterns: vector lines, filled shapes and Helvetica text.
//! Page coordinates are millimetres from the top-left corner, y down.

use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::fmt::Write as _;
use std::io::Write as _;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Page {
    w: f64,
    h: f64,
    ops: String,
}

const PT: f64 = 72.0 / 25.4;

impl Page {
    pub fn new(w_mm: f64, h_mm: f64) -> Page {
        Page { w: w_mm, h: h_mm, ops: String::new() }
    }
    fn p(&self, x: f64, y: f64) -> (f64, f64) {
        (x * PT, (self.h - y) * PT)
    }
    pub fn save(&mut self) {
        self.ops.push_str("q\n");
    }
    pub fn restore(&mut self) {
        self.ops.push_str("Q\n");
    }
    /// Stretch everything drawn after this (until `restore`) by sx, sy from the top-left corner:
    /// the printer calibration.
    pub fn scale_from_top_left(&mut self, sx: f64, sy: f64) {
        if (sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9 {
            return;
        }
        let _ = writeln!(self.ops, "{:.6} 0 0 {:.6} 0 {:.4} cm", sx, sy, (1.0 - sy) * self.h * PT);
    }
    /// Only draw inside this rectangle until `restore`.
    pub fn clip_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let (a, b) = self.p(x, y + h);
        let _ = writeln!(self.ops, "{:.3} {:.3} {:.3} {:.3} re W n", a, b, w * PT, h * PT);
    }
    pub fn stroke_rgb(&mut self, c: [u8; 3]) {
        let _ = writeln!(self.ops, "{:.3} {:.3} {:.3} RG", c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0);
    }
    pub fn fill_rgb(&mut self, c: [u8; 3]) {
        let _ = writeln!(self.ops, "{:.3} {:.3} {:.3} rg", c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0);
    }
    pub fn line_width(&mut self, mm: f64) {
        let _ = writeln!(self.ops, "{:.3} w 1 J 1 j", mm * PT);
    }
    pub fn dash(&mut self, on_mm: f64, off_mm: f64) {
        let _ = writeln!(self.ops, "[{:.3} {:.3}] 0 d", on_mm * PT, off_mm * PT);
    }
    pub fn solid(&mut self) {
        self.ops.push_str("[] 0 d\n");
    }
    fn path(&mut self, pts: &[(f64, f64)], closed: bool) {
        for (i, &(x, y)) in pts.iter().enumerate() {
            let (a, b) = self.p(x, y);
            let _ = writeln!(self.ops, "{:.3} {:.3} {}", a, b, if i == 0 { "m" } else { "l" });
        }
        if closed {
            self.ops.push_str("h\n");
        }
    }
    pub fn polyline(&mut self, pts: &[(f64, f64)], closed: bool) {
        if pts.len() < 2 {
            return;
        }
        self.path(pts, closed);
        self.ops.push_str("S\n");
    }
    pub fn line(&mut self, a: (f64, f64), b: (f64, f64)) {
        self.polyline(&[a, b], false);
    }
    pub fn fill_polygon(&mut self, pts: &[(f64, f64)]) {
        if pts.len() < 3 {
            return;
        }
        self.path(pts, true);
        self.ops.push_str("f\n");
    }
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.polyline(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true);
    }
    pub fn circle(&mut self, cx: f64, cy: f64, r: f64) {
        let k = 0.552_284_75 * r;
        let (x0, y0) = self.p(cx + r, cy);
        let _ = writeln!(self.ops, "{:.3} {:.3} m", x0, y0);
        let quads = [
            ((cx + r, cy - k), (cx + k, cy - r), (cx, cy - r)),
            ((cx - k, cy - r), (cx - r, cy - k), (cx - r, cy)),
            ((cx - r, cy + k), (cx - k, cy + r), (cx, cy + r)),
            ((cx + k, cy + r), (cx + r, cy + k), (cx + r, cy)),
        ];
        for (a, b, c) in quads {
            let (a, b, c) = (self.p(a.0, a.1), self.p(b.0, b.1), self.p(c.0, c.1));
            let _ = writeln!(self.ops, "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c", a.0, a.1, b.0, b.1, c.0, c.1);
        }
        self.ops.push_str("S\n");
    }
    /// Text in Helvetica (bold = Helvetica-Bold); y is the baseline.
    pub fn text(&mut self, x: f64, y: f64, size_pt: f64, s: &str, align: Align, bold: bool) {
        let w = text_width(s, size_pt) / PT;
        let x = match align {
            Align::Left => x,
            Align::Center => x - w * 0.5,
            Align::Right => x - w,
        };
        let (a, b) = self.p(x, y);
        let _ = writeln!(self.ops, "BT /{} {:.2} Tf {:.3} {:.3} Td ({}) Tj ET", if bold { "F2" } else { "F1" }, size_pt, a, b, escape(s));
    }
}

/// Rough Helvetica width (points) for centring labels.
pub fn text_width(s: &str, size_pt: f64) -> f64 {
    s.chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | '.' | ',' | ':' | ';' | '|' | '!' | '\'' => 0.25,
            'f' | 't' | 'r' | ' ' | '(' | ')' | '-' => 0.33,
            'm' | 'w' | 'M' | 'W' => 0.85,
            'A'..='Z' => 0.68,
            _ => 0.55,
        })
        .sum::<f64>()
        * size_pt
}

/// PDF string with WinAnsi-friendly characters (others become '?').
fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '·' => out.push_str("\\267"),
            '×' => out.push_str("\\327"),
            '°' => out.push_str("\\260"),
            '½' => out.push_str("\\275"),
            '–' | '—' => out.push('-'),
            '→' => out.push_str("->"),
            '←' => out.push_str("<-"),
            '↓' => out.push('v'),
            '↑' => out.push('^'),
            c if (' '..='~').contains(&c) => out.push(c),
            c if (c as u32) >= 0xa0 && (c as u32) <= 0xff => {
                let _ = write!(out, "\\{:03o}", c as u32);
            }
            _ => out.push('?'),
        }
    }
    out
}

pub struct Pdf {
    title: String,
    pages: Vec<Page>,
}

impl Pdf {
    pub fn new(title: &str) -> Pdf {
        Pdf { title: title.to_string(), pages: Vec::new() }
    }
    pub fn add(&mut self, p: Page) {
        self.pages.push(p);
    }
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets: Vec<usize> = Vec::new();
        // objects: 1 catalog, 2 pages, 3 font, 4 bold font, 5 info, then per page: page, content
        let n_pages = self.pages.len();
        let page_id = |i: usize| 6 + i * 2;
        let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
            offsets.push(out.len());
            let id = offsets.len();
            out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        };
        obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
        let kids: Vec<String> = (0..n_pages).map(|i| format!("{} 0 R", page_id(i))).collect();
        obj(&mut out, &mut offsets, format!("<< /Type /Pages /Count {} /Kids [{}] >>", n_pages, kids.join(" ")).as_bytes());
        obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
        obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>");
        obj(&mut out, &mut offsets, format!("<< /Title ({}) /Producer (Ferret Pattern) >>", escape(&self.title)).as_bytes());
        for (i, p) in self.pages.iter().enumerate() {
            obj(
                &mut out,
                &mut offsets,
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                    p.w * PT,
                    p.h * PT,
                    page_id(i) + 1
                )
                .as_bytes(),
            );
            let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
            let _ = z.write_all(p.ops.as_bytes());
            let data = z.finish().unwrap_or_default();
            let mut body = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", data.len()).into_bytes();
            body.extend_from_slice(&data);
            body.extend_from_slice(b"\nendstream");
            obj(&mut out, &mut offsets, &body);
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
        for o in &offsets {
            out.extend_from_slice(format!("{:010} 00000 n \n", o).as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{}\n%%EOF\n", offsets.len() + 1, xref).as_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_valid_looking_pdf() {
        let mut pdf = Pdf::new("Test (1)");
        let mut p = Page::new(210.0, 297.0);
        p.line_width(0.3);
        p.rect(10.0, 10.0, 50.0, 50.0);
        p.circle(100.0, 100.0, 5.0);
        p.text(20.0, 20.0, 10.0, "Sheet A1 · 50 mm × 2", Align::Left, true);
        pdf.add(p);
        pdf.add(Page::new(297.0, 210.0));
        let b = pdf.to_bytes();
        let s = String::from_utf8_lossy(&b);
        assert!(s.starts_with("%PDF-1.4"));
        assert!(s.contains("/Count 2"));
        assert!(s.contains("/MediaBox [0 0 595.276 841.890]"));
        assert!(s.trim_end().ends_with("%%EOF"));
        // xref offsets point at the objects
        let xref_at: usize = s.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(b[xref_at..].starts_with(b"xref"));
    }
}
