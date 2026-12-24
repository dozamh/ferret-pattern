//! Pieces that come from photos (Ferret Capture): flat outlines at their true size, with their
//! arrows and match marks, and no 3D model behind them. Also reads Capture's JSON export.

use crate::unfold::{dist2, tri_area2, Island, V2};
use std::fmt::Write;
use std::sync::Arc;

/// What makes a piece a photo piece. Its outline is the piece's own `uv`, in cm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    /// the outline in Capture, to find the piece again when it is sent once more ("" = unknown)
    pub id: String,
    /// the photo in Capture
    pub photo: String,
    /// name and direction it was sent with (changes made here win over the ones made there)
    pub name: String,
    pub dir: Option<f64>,
    /// the outline is the cut line already: no seam allowance is added
    pub cut: bool,
    pub marks: Vec<ScanMark>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScanMark {
    /// a direction arrow (from a to its tip b), else a match mark
    pub arrow: bool,
    pub a: V2,
    pub b: V2,
    pub label: String,
}

/// A photo as Capture works with it: kept in the project, so that it can be opened there again.
#[derive(Debug, PartialEq)]
pub struct Photo {
    pub uid: String,
    /// Capture's own notes about it (JSON in one line): calibration, outlines, marks
    pub entry: String,
    pub image: Arc<Vec<u8>>,
    /// the outlines in it
    pub ids: Vec<String>,
}

impl Photo {
    pub fn new(uid: &str, entry: &str, image: Arc<Vec<u8>>) -> Photo {
        let doc = Json::parse(entry);
        let ids = doc.iter().flat_map(|d| d.get("pieces").map(Json::list).unwrap_or(&[])).filter_map(|p| p.get("id").and_then(Json::str)).map(String::from).collect();
        Photo { uid: uid.into(), entry: entry.into(), image, ids }
    }

    /// Its outlines as pieces, as they were sent last.
    pub fn pieces(&self) -> Vec<Island> {
        let doc = Json::parse(&self.entry);
        doc.iter().flat_map(|d| d.get("pieces").map(Json::list).unwrap_or(&[])).filter_map(|o| read_outline(o, &self.uid, false).ok()).collect()
    }
}

/// Names of photos become names of files, so they are plain letters and digits.
pub fn plain(uid: &str) -> bool {
    !uid.is_empty() && uid.len() <= 64 && uid.bytes().all(|c| c.is_ascii_alphanumeric())
}

/// Pieces read from Capture, and the photos they were read from (all pieces of these photos
/// are in the list).
#[derive(Default)]
pub struct Sheet {
    pub pieces: Vec<Island>,
    pub photos: Vec<String>,
    /// what Capture needs to open these photos again (photo, its notes)
    pub entries: Vec<(String, String)>,
    /// photos that were taken out there
    pub dropped: Vec<String>,
}

/// Angle (degrees) that turns the direction a -> b to run up the fabric.
pub fn up_angle(a: V2, b: V2) -> f64 {
    (90.0 - (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()).rem_euclid(360.0)
}

/// A flat piece with this outline (cm, y up), points in the order given (turned around when they
/// run clockwise). None when the outline crosses itself or has no area.
pub fn piece(outline: &[V2], scan: Scan) -> Option<Island> {
    let mut uv: Vec<V2> = Vec::with_capacity(outline.len());
    for &p in outline {
        if !p.iter().all(|x| x.is_finite()) {
            return None;
        }
        if uv.last().is_none_or(|&l| dist2(l, p) > 1e-6) {
            uv.push(p);
        }
    }
    while uv.len() > 3 && dist2(uv[0], uv[uv.len() - 1]) <= 1e-6 {
        uv.pop();
    }
    if area(&uv) < 0.0 {
        uv.reverse();
    }
    let a = area(&uv);
    if uv.len() < 3 || a < 1e-3 {
        return None;
    }
    let corner = triangulate(&uv)?;
    let n = uv.len();
    Some(Island {
        tris: Vec::new(),
        vert_global: Vec::new(),
        stretch: vec![1.0; corner.len()],
        corner,
        uv,
        area3d: a,
        bedges: (0..n).map(|i| (i, (i + 1) % n, usize::MAX)).collect(),
        loops: vec![(0..n).collect()],
        euler: 1,
        angle: scan.dir.unwrap_or(0.0).to_radians(),
        offset: [0.0, 0.0],
        mirror: false,
        name: scan.name.clone(),
        color: None,
        dir: scan.dir,
        fabric: 0,
        allow: None,
        relief: Vec::new(),
        relief_allow: 0.0,
        pin: false,
        paper: None,
        grain3: None,
        grain_at: None,
        grain: false,
        scan: Some(Box::new(scan)),
    })
}

fn area(p: &[V2]) -> f64 {
    (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f64>() * 0.5
}

/// Triangles of a simple counter-clockwise polygon (ears cut off one by one).
fn triangulate(p: &[V2]) -> Option<Vec<[usize; 3]>> {
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::with_capacity(p.len());
    let eps = area(p) * 1e-12;
    let mut i = 0;
    let mut miss = 0;
    while left.len() > 3 {
        let n = left.len();
        i %= n;
        let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
        let t = tri_area2(p[a], p[b], p[c]);
        // straight runs are dropped without a check: nothing can be inside them
        let ear = t.abs() <= eps
            || (t > 0.0
                && left.iter().all(|&v| {
                    v == a || v == b || v == c || {
                        let q = p[v];
                        !(tri_area2(p[a], p[b], q) >= 0.0 && tri_area2(p[b], p[c], q) >= 0.0 && tri_area2(p[c], p[a], q) >= 0.0)
                    }
                }));
        if ear {
            if t > eps {
                out.push([a, b, c]);
            }
            left.remove(i);
            miss = 0;
            // take ears around the outline, not all from one point: rounder triangles
            i += 1;
        } else {
            miss += 1;
            i += 1;
            if miss > n {
                return None;
            }
        }
    }
    out.push([left[0], left[1], left[2]]);
    let sum: f64 = out.iter().map(|t| tri_area2(p[t[0]], p[t[1]], p[t[2]])).sum();
    let want = area(p);
    ((sum - want).abs() < want * 1e-6).then_some(out)
}

/// The piece shows its own arrow up the fabric already: a grain line would only double it.
pub fn shows_up(isl: &Island) -> bool {
    isl.scan.as_ref().is_some_and(|s| {
        s.marks.iter().filter(|m| m.arrow).any(|m| {
            let (a, b) = (isl.world(m.a), isl.world(m.b));
            let t = up_angle(a, b);
            t < 1.0 || t > 359.0
        })
    })
}

/// Lines to draw for a mark, in the piece's own coordinates.
pub fn strokes(m: &ScanMark) -> Vec<(V2, V2)> {
    let mut out = vec![(m.a, m.b)];
    let l = dist2(m.a, m.b);
    if m.arrow && l > 1e-6 {
        let d = [(m.b[0] - m.a[0]) / l, (m.b[1] - m.a[1]) / l];
        let h = (l * 0.25).min(1.2);
        for s in [-1.0, 1.0] {
            let w = 0.55 * s;
            out.push((m.b, [m.b[0] - h * (d[0] - w * d[1]), m.b[1] - h * (d[1] + w * d[0])]));
        }
    }
    out
}

/// Nearest place on the outline to a match mark: (place, direction into the piece).
pub fn on_outline(isl: &Island, m: &ScanMark) -> Option<(V2, V2)> {
    let n = isl.uv.len();
    let mut best: Option<(f64, V2, V2)> = None;
    for i in 0..n {
        let (a, b) = (isl.uv[i], isl.uv[(i + 1) % n]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let l2 = (e[0] * e[0] + e[1] * e[1]).max(1e-18);
        for q in [m.a, m.b] {
            let t = (((q[0] - a[0]) * e[0] + (q[1] - a[1]) * e[1]) / l2).clamp(0.0, 1.0);
            let c = [a[0] + e[0] * t, a[1] + e[1] * t];
            let d = dist2(c, q);
            if best.is_none_or(|x| d < x.0) {
                let l = l2.sqrt();
                best = Some((d, c, [-e[1] / l, e[0] / l]));
            }
        }
    }
    best.filter(|x| x.0 < 2.0).map(|x| (x.1, x.2))
}

/// The same piece, mirrored in its own shape's direction: the other half of a pair.
pub fn mirrored(isl: &Island) -> Island {
    let mut c = isl.clone();
    c.mirror = !c.mirror;
    c.pin = false;
    c.dir = c.dir.map(|d| (-d).rem_euclid(360.0));
    c.angle = -c.angle;
    c
}

// ------------------------------------------------------------------ Capture's JSON

/// Read a Ferret Capture JSON export ("ferret-capture-1", millimetres, y down).
pub fn read_capture(text: &str) -> Result<Sheet, String> {
    let doc = Json::parse(text).ok_or("the file is damaged")?;
    if doc.get("format").and_then(Json::str) != Some("ferret-capture-1") || doc.get("units").and_then(Json::str) != Some("mm") {
        return Err("not a Ferret Capture export".into());
    }
    let cut = doc.get("includes_allowance").is_some_and(|v| *v == Json::Bool(true));
    let words = |k: &str| -> Vec<String> { doc.get(k).map(Json::list).unwrap_or(&[]).iter().filter_map(Json::str).map(String::from).collect() };
    let mut sheet = Sheet { photos: words("photo_ids"), dropped: words("dropped_ids"), ..Sheet::default() };
    let notes = words("session");
    if notes.len() == sheet.photos.len() {
        sheet.entries = sheet.photos.iter().cloned().zip(notes).filter(|e| plain(&e.0)).collect();
    }
    for o in doc.get("outlines").map(Json::list).unwrap_or(&[]) {
        let photo = o.get("photo_id").and_then(Json::str).unwrap_or("").replace(' ', "");
        sheet.pieces.push(read_outline(o, &photo, cut)?);
    }
    if sheet.pieces.is_empty() && sheet.dropped.is_empty() {
        return Err("there are no outlines in it".into());
    }
    Ok(sheet)
}

fn read_outline(o: &Json, photo: &str, cut: bool) -> Result<Island, String> {
    let pt = |v: &Json| -> Option<V2> {
        let l = v.list();
        // millimetres down the photo -> centimetres up the fabric
        Some([l.first()?.num()? / 10.0, -l.get(1)?.num()? / 10.0])
    };
    let text = |k: &str| o.get(k).and_then(Json::str).unwrap_or("").replace(['\n', '\r'], " ");
    let name = text("name");
    let pts: Option<Vec<V2>> = o.get("points").map(Json::list).unwrap_or(&[]).iter().map(pt).collect();
    let pts = pts.ok_or_else(|| format!("{name}: unreadable points"))?;
    let mut marks = Vec::new();
    for m in o.get("marks").map(Json::list).unwrap_or(&[]) {
        let l: Vec<V2> = m.get("points").map(Json::list).unwrap_or(&[]).iter().filter_map(pt).collect();
        if let [a, b] = l[..] {
            let label = m.get("label").and_then(Json::str).unwrap_or("").replace(['\n', '\r'], " ");
            marks.push(ScanMark { arrow: m.get("kind").and_then(Json::str) == Some("fur"), a, b, label });
        }
    }
    // the first arrow says how the piece lies on the fabric
    let dir = marks.iter().find(|m| m.arrow).map(|m| up_angle(m.a, m.b));
    let scan = Scan { id: text("id").replace(' ', ""), photo: photo.to_string(), name: name.trim().to_string(), dir, cut, marks };
    // keep the numbers small: the piece starts around its own middle
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let mv = |p: V2| [p[0] - (lo[0] + hi[0]) * 0.5, p[1] - (lo[1] + hi[1]) * 0.5];
    let pts: Vec<V2> = pts.into_iter().map(mv).collect();
    let mut scan = scan;
    for m in scan.marks.iter_mut() {
        (m.a, m.b) = (mv(m.a), mv(m.b));
    }
    piece(&pts, scan).ok_or_else(|| format!("{name}: its outline crosses itself; fix it in Capture"))
}

/// The list Capture opens: photos with its notes, and the outline to show first.
pub fn write_open(photos: &[Arc<Photo>], pick: &str) -> String {
    let list: Vec<String> = photos.iter().map(|p| format!("{{\"uid\":{},\"entry\":{}}}", quote(&p.uid), quote(&p.entry))).collect();
    format!("{{\"photos\":[{}],\"pick\":{}}}", list.join(","), quote(pick))
}

fn quote(t: &str) -> String {
    let mut s = String::with_capacity(t.len() + 2);
    s.push('"');
    for c in t.chars() {
        match c {
            '"' | '\\' => s.extend(['\\', c]),
            c if (c as u32) < 32 => drop(write!(s, "\\u{:04x}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

// ------------------------------------------------------------------ photos in the project file

pub fn save_photos<'a>(photos: impl Iterator<Item = &'a Arc<Photo>>) -> String {
    photos.map(|p| format!("capphoto {} {}\n", p.uid, p.entry.replace(['\n', '\r'], " "))).collect()
}

/// The pictures themselves. They are large and never change, so they are kept apart.
pub fn save_images<'a>(photos: impl Iterator<Item = &'a Arc<Photo>>) -> String {
    let mut s = String::new();
    for p in photos {
        let _ = write!(s, "capimage {} ", p.uid);
        to_base64(&p.image, &mut s);
        s.push('\n');
    }
    s
}

pub fn load_photos(text: &str) -> Vec<Arc<Photo>> {
    let of = |head: &str| -> Vec<(&str, &str)> { text.lines().filter_map(|l| l.strip_prefix(head)?.split_once(' ')).filter(|x| plain(x.0)).collect() };
    let images = of("capimage ");
    let read = |(uid, entry): (&str, &str)| {
        let image = images.iter().find(|i| i.0 == uid).and_then(|i| from_base64(i.1))?;
        Some(Arc::new(Photo::new(uid, entry, Arc::new(image))))
    };
    of("capphoto ").into_iter().filter_map(read).collect()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(data: &[u8], out: &mut String) {
    out.reserve(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= c.len() { B64[(v >> (18 - 6 * k)) as usize & 63] as char } else { '=' });
        }
    }
}

fn from_base64(t: &str) -> Option<Vec<u8>> {
    let mut of = [255u8; 256];
    B64.iter().enumerate().for_each(|(i, &c)| of[c as usize] = i as u8);
    let t = t.trim_end().trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(t.len() * 3 / 4);
    for c in t.chunks(4) {
        let mut v = 0u32;
        for k in 0..4 {
            let x = c.get(k).map_or(0, |&b| of[b as usize]);
            if x == 255 {
                return None;
            }
            v = v << 6 | x as u32;
        }
        if c.len() == 1 {
            return None;
        }
        out.extend(&v.to_be_bytes()[1..c.len()]);
    }
    Some(out)
}

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Map(m) => m.iter().find(|x| x.0 == k).map(|x| &x.1),
            _ => None,
        }
    }
    fn str(&self) -> Option<&str> {
        if let Json::Str(s) = self { Some(s) } else { None }
    }
    fn num(&self) -> Option<f64> {
        if let Json::Num(n) = self { Some(*n) } else { None }
    }
    fn list(&self) -> &[Json] {
        if let Json::List(l) = self { l } else { &[] }
    }

    fn parse(t: &str) -> Option<Json> {
        let b = t.trim_start_matches('\u{feff}').as_bytes();
        let mut i = 0;
        let v = Self::value(b, &mut i, 0)?;
        Self::space(b, &mut i);
        (i == b.len()).then_some(v)
    }

    fn space(b: &[u8], i: &mut usize) {
        while b.get(*i).is_some_and(|c| c.is_ascii_whitespace()) {
            *i += 1;
        }
    }

    fn value(b: &[u8], i: &mut usize, depth: usize) -> Option<Json> {
        if depth > 40 {
            return None;
        }
        Self::space(b, i);
        match *b.get(*i)? {
            b'"' => Self::text(b, i).map(Json::Str),
            open @ (b'[' | b'{') => {
                *i += 1;
                let close = if open == b'[' { b']' } else { b'}' };
                let (mut l, mut m) = (Vec::new(), Vec::new());
                Self::space(b, i);
                if b.get(*i) == Some(&close) {
                    *i += 1;
                } else {
                    loop {
                        if open == b'{' {
                            Self::space(b, i);
                            let k = Self::text(b, i)?;
                            Self::space(b, i);
                            if b.get(*i) != Some(&b':') {
                                return None;
                            }
                            *i += 1;
                            m.push((k, Self::value(b, i, depth + 1)?));
                        } else {
                            l.push(Self::value(b, i, depth + 1)?);
                        }
                        Self::space(b, i);
                        let c = *b.get(*i)?;
                        *i += 1;
                        if c == close {
                            break;
                        } else if c != b',' {
                            return None;
                        }
                    }
                }
                Some(if open == b'[' { Json::List(l) } else { Json::Map(m) })
            }
            _ => {
                let s = *i;
                while b.get(*i).is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) {
                    *i += 1;
                }
                match std::str::from_utf8(&b[s..*i]).ok()? {
                    "null" => Some(Json::Null),
                    "true" => Some(Json::Bool(true)),
                    "false" => Some(Json::Bool(false)),
                    n => n.parse().ok().filter(|x: &f64| x.is_finite()).map(Json::Num),
                }
            }
        }
    }

    fn text(b: &[u8], i: &mut usize) -> Option<String> {
        if b.get(*i) != Some(&b'"') {
            return None;
        }
        *i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *b.get(*i)?;
            *i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *b.get(*i)?;
                    *i += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' | b'f' => ' ',
                        b'u' => {
                            let mut hex = || -> Option<u32> {
                                let v = u32::from_str_radix(std::str::from_utf8(b.get(*i..*i + 4)?).ok()?, 16).ok()?;
                                *i += 4;
                                Some(v)
                            };
                            let mut v = hex()?;
                            if (0xd800..0xdc00).contains(&v) && b.get(*i..*i + 2) == Some(b"\\u") {
                                *i += 2;
                                let mut hex2 = || -> Option<u32> {
                                    let v = u32::from_str_radix(std::str::from_utf8(b.get(*i..*i + 4)?).ok()?, 16).ok()?;
                                    *i += 4;
                                    Some(v)
                                };
                                v = 0x10000 + ((v - 0xd800) << 10) + hex2()?.wrapping_sub(0xdc00) % 0x400;
                            }
                            char::from_u32(v).unwrap_or('\u{fffd}')
                        }
                        c => c as char,
                    };
                    out.extend(ch.to_string().as_bytes());
                }
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"format":"ferret-capture-1","units":"mm","axis":"x-right y-down","closed":true,
      "photo_ids":["ph1"],"outlines":[
      {"name":"Ear \u00e9 \"L\"","id":"a1","photo_id":"ph1","points":[[100,100],[300,100],[300,150],[200,150],[200,400],[100,400]],
       "marks":[{"kind":"fur","points":[[150,200],[150,350]],"accepted":true},
                {"kind":"tick","points":[[100,250],[112,250]],"accepted":true,"label":"B2"},
                {"kind":"tick","points":[[100,300],[112,300]],"accepted":false}]}]}"#;

    #[test]
    fn capture_pieces_keep_their_size_marks_and_direction() {
        let s = read_capture(DOC).unwrap();
        assert_eq!(s.photos, ["ph1"]);
        let p = &s.pieces[0];
        assert_eq!(p.name, "Ear é \"L\"");
        // 20 x 5 + 10 x 25 cm
        assert!((p.area3d - 350.0).abs() < 1e-9 && (p.uv_area() - 350.0).abs() < 1e-9);
        assert!(p.is_disk());
        let sc = p.scan.as_ref().unwrap();
        // also the one nobody looked at yet
        assert_eq!(sc.marks.len(), 3);
        // the arrow points down on the photo: the piece is turned so its tip points up
        assert!((p.dir.unwrap() - 180.0).abs() < 1e-9);
        let (a, b) = (p.world(sc.marks[0].a), p.world(sc.marks[0].b));
        assert!((b[0] - a[0]).abs() < 1e-9 && (b[1] - a[1] - 15.0).abs() < 1e-9);
        // not flipped: right of the photo is right of the piece before the turn
        assert!(p.uv.iter().any(|q| q[0] > 9.9 && q[1] > 14.9));
        let (q, n) = on_outline(p, &sc.marks[1]).unwrap();
        assert!((q[0] + 10.0).abs() < 1e-9 && n[0] > 0.99);
        assert_eq!(sc.marks[1].label, "B2");
        // the other half of a pair lies with its arrow up too
        let m = mirrored(p);
        let (a, b) = (m.world(sc.marks[0].a), m.world(sc.marks[0].b));
        assert!(b[1] - a[1] > 14.9);
    }

    #[test]
    fn photos_survive_the_project_file() {
        let entry = r#"{"cal":{"mode":0},"name":"Pho\u00e9 \"1\"","pieces":[{"name":"Ear","id":"a1","points":[[0,0],[200,0],[200,300],[0,300]],"marks":[{"kind":"fur","points":[[50,50],[150,50]],"accepted":false}]}]}"#;
        for n in 0..70usize {
            let image: Vec<u8> = (0..n).map(|i| (i * 37 + n * 101) as u8).collect();
            let p = Arc::new(Photo::new("ab12", entry, Arc::new(image)));
            let text = format!("name x\n{}piece y\n", save_photos([&p].into_iter()) + &save_images([&p].into_iter()));
            assert_eq!(load_photos(&text), [p]);
        }
        let p = Arc::new(Photo::new("ab12", entry, Arc::new(vec![1, 2, 3])));
        assert_eq!(p.ids, ["a1"]);
        assert_eq!(p.pieces()[0].scan.as_ref().unwrap().marks.len(), 1);
        // the list for Capture reads back as it was
        let doc = Json::parse(&write_open(&[p], "a1")).unwrap();
        assert_eq!(doc.get("photos").unwrap().list()[0].get("entry").and_then(Json::str), Some(entry));
        assert_eq!(doc.get("pick").and_then(Json::str), Some("a1"));
        assert!(!plain("../x") && !plain("") && load_photos("capphoto ../x {}\ncapimage ../x AAAA\n").is_empty());
    }

    #[test]
    fn odd_outlines() {
        // a comb: many deep notches, straight runs and doubled points
        let mut p = vec![[0.0, 0.0], [20.0, 0.0], [40.0, 0.0], [40.0, 0.0], [40.0, 20.0]];
        for i in (0..13).rev() {
            let x = i as f64 * 3.0;
            p.extend([[x + 2.0, 20.0], [x + 1.5, 1.0], [x + 1.0, 20.0]]);
        }
        p.push([0.0, 20.0]);
        let a = area(&p);
        let i = piece(&p, Scan::default()).unwrap();
        assert!((i.uv_area() - a).abs() < 1e-6);
        // clockwise input comes out the same way round
        p.reverse();
        assert!(piece(&p, Scan::default()).unwrap().uv_area() > 0.0);
        assert!(piece(&[[0.0, 0.0], [5.0, 5.0], [5.0, 0.0], [0.0, 5.0]], Scan::default()).is_none());
        assert!(read_capture("{\"format\":\"x\"}").is_err() && read_capture("[1,").is_err());
    }
}
