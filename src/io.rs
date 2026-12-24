//! Model loaders (STL, binary FBX) and the project file (.fpat, plain text; older .pfold files open too).

use crate::mesh::{self, Mesh, Unit, V3};
use crate::pattern::{CanvasKind, Fabric, FabricSettings, Orient, Printer};
use crate::unfold::{self, FlatParams, Island};
use std::collections::HashMap;
use std::fmt::Write;
use std::io::Read;

// ------------------------------------------------------------------ STL

/// STL (binary or ASCII). STL has no unit; it is usually Z-up already, so axes are kept.
pub fn load_stl(bytes: &[u8], name: &str, unit: Unit) -> Result<Mesh, String> {
    let s = unit.to_cm();
    let mut tris: Vec<[V3; 3]> = Vec::new();
    let is_ascii = bytes.starts_with(b"solid") && {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_string();
        head.contains("facet") || head.contains("endsolid")
    };
    let binary_ok = bytes.len() >= 84 && {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        84 + n * 50 == bytes.len()
    };
    if binary_ok && !(is_ascii && !binary_ok) {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        let f = |o: usize| f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as f64;
        for i in 0..n {
            let b = 84 + i * 50 + 12;
            let mut t = [[0.0; 3]; 3];
            for (k, v) in t.iter_mut().enumerate() {
                *v = [f(b + k * 12), f(b + k * 12 + 4), f(b + k * 12 + 8)];
            }
            tris.push(t);
        }
    } else {
        let text = String::from_utf8_lossy(bytes);
        let mut cur: Vec<V3> = Vec::new();
        for line in text.lines() {
            let mut it = line.split_whitespace();
            if it.next() == Some("vertex") {
                let v: Vec<f64> = it.take(3).filter_map(|x| x.parse().ok()).collect();
                if v.len() == 3 {
                    cur.push([v[0], v[1], v[2]]);
                }
                if cur.len() == 3 {
                    tris.push([cur[0], cur[1], cur[2]]);
                    cur.clear();
                }
            }
        }
    }
    if tris.is_empty() {
        return Err("No triangles found in this STL file".into());
    }
    // weld identical corners so seams and pieces can be found
    let mut map: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut pos = Vec::new();
    let mut polys = Vec::new();
    for t in &tris {
        let mut p = Vec::with_capacity(3);
        for v in t {
            let k = ((v[0] * 1e5).round() as i64, (v[1] * 1e5).round() as i64, (v[2] * 1e5).round() as i64);
            let id = *map.entry(k).or_insert_with(|| {
                pos.push([v[0] * s, v[1] * s, v[2] * s]);
                pos.len() - 1
            });
            p.push(id);
        }
        polys.push(p);
    }
    Ok(Mesh::build(name, pos, polys))
}

// ------------------------------------------------------------------ FBX (binary)

#[derive(Debug, Clone)]
enum Prop {
    Int(i64),
    Float(f64),
    Str(String),
    Ints(Vec<i64>),
    Floats(Vec<f64>),
    Other,
}

#[derive(Debug, Clone)]
struct Node {
    name: String,
    props: Vec<Prop>,
    children: Vec<Node>,
}

impl Node {
    fn child(&self, n: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == n)
    }
    fn int(&self, i: usize) -> Option<i64> {
        match self.props.get(i) {
            Some(Prop::Int(v)) => Some(*v),
            Some(Prop::Float(v)) => Some(*v as i64),
            _ => None,
        }
    }
    fn float(&self, i: usize) -> Option<f64> {
        match self.props.get(i) {
            Some(Prop::Float(v)) => Some(*v),
            Some(Prop::Int(v)) => Some(*v as f64),
            _ => None,
        }
    }
    fn str(&self, i: usize) -> Option<&str> {
        match self.props.get(i) {
            Some(Prop::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }
    /// Properties70 lookup
    fn p70(&self, key: &str) -> Option<&Node> {
        self.child("Properties70")?.children.iter().find(|p| p.str(0) == Some(key))
    }
}

struct Rd<'a> {
    b: &'a [u8],
    o: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.o + n > self.b.len() {
            return Err("FBX file is cut short".into());
        }
        let s = &self.b[self.o..self.o + n];
        self.o += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
}

fn read_array(r: &mut Rd, elem: usize) -> Result<Vec<u8>, String> {
    let len = r.u32()? as usize;
    let enc = r.u32()?;
    let clen = r.u32()? as usize;
    let data = r.take(clen)?;
    if enc == 1 {
        let mut out = Vec::with_capacity(len * elem);
        flate2::read::ZlibDecoder::new(data).read_to_end(&mut out).map_err(|e| format!("FBX array: {e}"))?;
        Ok(out)
    } else {
        Ok(data.to_vec())
    }
}

fn read_node(r: &mut Rd, v75: bool) -> Result<Option<Node>, String> {
    let (end, nprops, _plen) = if v75 {
        (r.u64()? as usize, r.u64()? as usize, r.u64()?)
    } else {
        (r.u32()? as usize, r.u32()? as usize, r.u32()? as u64)
    };
    let nlen = r.u8()? as usize;
    if end == 0 {
        return Ok(None);
    }
    let name = String::from_utf8_lossy(r.take(nlen)?).to_string();
    let mut props = Vec::with_capacity(nprops);
    for _ in 0..nprops {
        let t = r.u8()?;
        let p = match t {
            b'Y' => Prop::Int(i16::from_le_bytes(r.take(2)?.try_into().unwrap()) as i64),
            b'C' => Prop::Int(r.u8()? as i64),
            b'I' => Prop::Int(i32::from_le_bytes(r.take(4)?.try_into().unwrap()) as i64),
            b'F' => Prop::Float(f32::from_le_bytes(r.take(4)?.try_into().unwrap()) as f64),
            b'D' => Prop::Float(f64::from_le_bytes(r.take(8)?.try_into().unwrap())),
            b'L' => Prop::Int(i64::from_le_bytes(r.take(8)?.try_into().unwrap())),
            b'f' => Prop::Floats(read_array(r, 4)?.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect()),
            b'd' => Prop::Floats(read_array(r, 8)?.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect()),
            b'i' => Prop::Ints(read_array(r, 4)?.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap()) as i64).collect()),
            b'l' => Prop::Ints(read_array(r, 8)?.chunks_exact(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect()),
            b'b' => {
                read_array(r, 1)?;
                Prop::Other
            }
            b'S' => {
                let n = r.u32()? as usize;
                Prop::Str(String::from_utf8_lossy(r.take(n)?).to_string())
            }
            b'R' => {
                let n = r.u32()? as usize;
                r.take(n)?;
                Prop::Other
            }
            _ => return Err(format!("FBX: unknown property type {}", t as char)),
        };
        props.push(p);
    }
    let mut children = Vec::new();
    while r.o < end {
        match read_node(r, v75)? {
            Some(n) => children.push(n),
            None => break,
        }
    }
    r.o = end;
    Ok(Some(Node { name, props, children }))
}

fn rot_xyz(p: V3, deg: V3) -> V3 {
    let (sx, cx) = deg[0].to_radians().sin_cos();
    let (sy, cy) = deg[1].to_radians().sin_cos();
    let (sz, cz) = deg[2].to_radians().sin_cos();
    let p = [p[0], cx * p[1] - sx * p[2], sx * p[1] + cx * p[2]];
    let p = [cy * p[0] + sy * p[2], p[1], -sy * p[0] + cy * p[2]];
    [cz * p[0] - sz * p[1], sz * p[0] + cz * p[1], p[2]]
}

/// Binary FBX: every mesh with its model transform, merged; the file's own unit is used when present.
pub fn load_fbx(bytes: &[u8], name: &str, fallback: Unit) -> Result<Mesh, String> {
    if !bytes.starts_with(b"Kaydara FBX Binary") {
        return Err("Only binary FBX is supported (re-export as binary FBX)".into());
    }
    let version = u32::from_le_bytes(bytes[23..27].try_into().unwrap());
    let v75 = version >= 7500;
    let mut r = Rd { b: bytes, o: 27 };
    let mut top = Vec::new();
    while r.o < bytes.len() {
        match read_node(&mut r, v75) {
            Ok(Some(n)) => top.push(n),
            _ => break,
        }
    }
    let find = |n: &str| top.iter().find(|x| x.name == n);
    // unit: UnitScaleFactor = centimetres per file unit
    let mut cm_per_unit = fallback.to_cm();
    let mut up_axis = 1;
    if let Some(gs) = find("GlobalSettings") {
        if let Some(p) = gs.p70("UnitScaleFactor") {
            if let Some(v) = p.float(4) {
                if v > 0.0 {
                    cm_per_unit = v;
                }
            }
        }
        if let Some(p) = gs.p70("UpAxis") {
            up_axis = p.int(4).unwrap_or(1);
        }
    }
    let objects = find("Objects").ok_or("FBX has no Objects")?;
    let mut models: HashMap<i64, (V3, V3, V3)> = HashMap::new();
    for m in objects.children.iter().filter(|c| c.name == "Model") {
        let id = m.int(0).unwrap_or(0);
        let v3 = |k: &str, d: f64| -> V3 {
            m.p70(k).map(|p| [p.float(4).unwrap_or(d), p.float(5).unwrap_or(d), p.float(6).unwrap_or(d)]).unwrap_or([d; 3])
        };
        models.insert(id, (v3("Lcl Translation", 0.0), v3("Lcl Rotation", 0.0), v3("Lcl Scaling", 1.0)));
    }
    let mut parent: HashMap<i64, i64> = HashMap::new();
    if let Some(conns) = find("Connections") {
        for c in &conns.children {
            if c.name == "C" && c.str(0) == Some("OO") {
                if let (Some(a), Some(b)) = (c.int(1), c.int(2)) {
                    parent.entry(a).or_insert(b);
                }
            }
        }
    }
    let mut pos: Vec<V3> = Vec::new();
    let mut polys: Vec<Vec<usize>> = Vec::new();
    for g in objects.children.iter().filter(|c| c.name == "Geometry") {
        let Some(Prop::Floats(vs)) = g.child("Vertices").and_then(|n| n.props.first()).cloned() else { continue };
        let Some(Prop::Ints(idx)) = g.child("PolygonVertexIndex").and_then(|n| n.props.first()).cloned() else { continue };
        let gid = g.int(0).unwrap_or(0);
        let base = pos.len();
        for c in vs.chunks_exact(3) {
            let mut p = [c[0], c[1], c[2]];
            let mut node = parent.get(&gid).copied();
            let mut guard = 0;
            while let Some(mid) = node {
                if let Some((t, rdeg, s)) = models.get(&mid) {
                    p = [p[0] * s[0], p[1] * s[1], p[2] * s[2]];
                    p = rot_xyz(p, *rdeg);
                    p = mesh::add(p, *t);
                }
                node = parent.get(&mid).copied();
                guard += 1;
                if guard > 64 {
                    break;
                }
            }
            let p = mesh::scale(p, cm_per_unit);
            pos.push(if up_axis == 2 { p } else { [p[0], -p[2], p[1]] });
        }
        let mut cur = Vec::new();
        for &i in &idx {
            if i < 0 {
                cur.push(base + (-i - 1) as usize);
                polys.push(std::mem::take(&mut cur));
            } else {
                cur.push(base + i as usize);
            }
        }
    }
    if polys.is_empty() {
        return Err("No meshes found in this FBX file".into());
    }
    Ok(Mesh::build(name, pos, polys))
}

// ------------------------------------------------------------------ project file

pub struct ProjectData {
    pub mesh: Mesh,
    pub seams: Vec<bool>,
    pub islands: Option<Vec<Island>>,
    pub model_unit: Unit,
    pub unit: Unit,
    pub fabric: FabricSettings,
    pub flat: FlatParams,
    pub fabrics: Vec<Fabric>,
}

fn hex(c: [u8; 3]) -> String {
    format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
fn unhex(s: &str) -> Option<[u8; 3]> {
    if s.len() != 6 {
        return None;
    }
    u32::from_str_radix(s, 16).ok().map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8])
}

fn unit_code(u: Unit) -> &'static str {
    u.label()
}
fn unit_from(s: &str) -> Unit {
    Unit::ALL.into_iter().find(|u| u.label() == s).unwrap_or(Unit::Cm)
}

pub fn save_project(
    m: &Mesh,
    seams: &[bool],
    islands: Option<&[Island]>,
    model_unit: Unit,
    unit: Unit,
    f: &FabricSettings,
    flat: &FlatParams,
    fabrics: &[Fabric],
) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "FERRETPATTERN 2");
    let _ = writeln!(s, "name {}", m.name);
    let _ = writeln!(s, "units {} {}", unit_code(model_unit), unit_code(unit));
    let _ = writeln!(
        s,
        "fabric {} {} {} {} {}",
        f.width,
        f.margin,
        f.allowance,
        f.gap,
        if f.orient == Orient::BestFit { 1 } else { 0 }
    );
    // (projects without this line are from before pieces could touch)
    let _ = writeln!(s, "nest 1");
    let _ = writeln!(s, "flat {} {}", flat.iterations, flat.mix);
    let p = &f.printer;
    let _ = writeln!(s, "printer {} {} {} {} {} {}", p.margin[0], p.margin[1], p.margin[2], p.margin[3], p.scale[0], p.scale[1]);
    let _ = writeln!(s, "canvas {}", f.length.map(|l| l.to_string()).unwrap_or("-".into()));
    for fb in fabrics {
        let _ = writeln!(s, "fab {} {} {}", hex(fb.color), fb.allowance, fb.name.replace('\n', " "));
        let kind = match fb.kind {
            CanvasKind::Meters => 0,
            CanvasKind::Yards => 1,
            CanvasKind::Paper => 2,
        };
        let _ = writeln!(
            s,
            "fabcanvas {} {} {} {} {} {} {} {} {}",
            kind,
            fb.roll_width,
            fb.length,
            fb.paper,
            fb.landscape as u8,
            fb.force as u8,
            fb.force_w,
            fb.force_l,
            fb.paper_cols
        );
        let last = |l: Option<(f64, f64)>| l.map(|(w, l)| format!("{w} {l}")).unwrap_or("-1 -1".into());
        let _ = writeln!(s, "fabextra {} {} {} {} {}", fb.margin, fb.auto_flip as u8, fb.to_paper as u8, last(fb.last_m), last(fb.last_yd));
        let _ = writeln!(s, "fabpile {} {} {} {}", fb.pile.length, fb.pile.density, fb.pile.structure, fb.pile.bend);
        let _ = writeln!(s, "fabrelief {}", fb.relief);
        if !fb.fit.is_empty() {
            let _ = writeln!(s, "fabfit {}", fb.fit);
        }
        if !fb.notes.is_empty() {
            let _ = writeln!(s, "fabnote {}", fb.notes.replace('\n', " "));
        }
    }
    for p in &m.pos {
        let _ = writeln!(s, "v {} {} {}", p[0], p[1], p[2]);
    }
    for p in &m.polys {
        let _ = write!(s, "f");
        for v in p {
            let _ = write!(s, " {v}");
        }
        s.push('\n');
    }
    for e in 0..m.edges.len() {
        if seams[e] {
            let _ = writeln!(s, "s {} {}", m.edges[e][0], m.edges[e][1]);
        }
    }
    if let Some(isl) = islands {
        for i in isl {
            let col = i.color.map(|c| format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])).unwrap_or("-".into());
            let dir = i.dir.map(|d| d.to_string()).unwrap_or("-".into());
            let _ = writeln!(
                s,
                "piece {} {} {} {} {} {} {} {}",
                i.tris.first().map(|t| t.to_string()).unwrap_or("photo".into()),
                i.angle,
                i.offset[0],
                i.offset[1],
                i.mirror as u8,
                dir,
                col,
                i.name.replace('\n', " ")
            );
            let _ = writeln!(s, "pfab {}", i.fabric);
            if let Some(sc) = &i.scan {
                let or = |t: &str| if t.is_empty() { "-".to_string() } else { t.to_string() };
                let _ = writeln!(s, "pphoto {} {} {} {} {}", sc.cut as u8, or(&sc.id), or(&sc.photo), sc.dir.map(|d| d.to_string()).unwrap_or("-".into()), sc.name);
                for m in &sc.marks {
                    let _ = writeln!(s, "pmark {} {} {} {} {} {}", m.arrow as u8, m.a[0], m.a[1], m.b[0], m.b[1], m.label);
                }
            }
            if let Some((a, o)) = i.paper {
                let _ = writeln!(s, "ppaper {} {} {}", a, o[0], o[1]);
            }
            if let Some(g) = i.grain3 {
                let _ = write!(s, "pgrain {} {} {}", g[0], g[1], g[2]);
                if let Some(a) = i.grain_at {
                    let _ = write!(s, " {} {} {}", a[0], a[1], a[2]);
                }
                s.push('\n');
            }
            let _ = writeln!(s, "pgset {}", i.grain as u8);
            if i.pin {
                let _ = writeln!(s, "ppin 1");
            }
            let _ = write!(s, "uv {}", i.uv.len());
            for p in &i.uv {
                let _ = write!(s, " {} {}", p[0], p[1]);
            }
            s.push('\n');
        }
    }
    s
}

pub fn load_project(text: &str) -> Result<ProjectData, String> {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    if !(first.starts_with("FERRETPATTERN") || first.starts_with("PATTERNFOLD")) {
        return Err("Not a Ferret Pattern project".into());
    }
    let mut name = "Project".to_string();
    let (mut mu, mut du) = (Unit::Cm, Unit::Cm);
    let mut nest = false;
    let mut fabric = FabricSettings { width: 150.0, margin: 1.0, allowance: 1.0, gap: 0.0, orient: Orient::KeepGrain, length: None, printer: Printer::default() };
    let mut flat = FlatParams { iterations: 20, mix: 1.0 };
    let mut fabrics: Vec<Fabric> = Vec::new();
    let mut canvas_len: Option<f64> = None;
    let mut has_extra = false;
    let mut pos = Vec::new();
    let mut polys = Vec::new();
    let mut seam_pairs = Vec::new();
    struct P {
        tri: usize,
        angle: f64,
        off: [f64; 2],
        mirror: bool,
        dir: Option<f64>,
        color: Option<[u8; 3]>,
        name: String,
        fab: usize,
        paper: Option<(f64, [f64; 2])>,
        grain3: Option<[f64; 3]>,
        grain_at: Option<[f64; 3]>,
        grain: Option<bool>,
        pin: bool,
        uv: Vec<[f64; 2]>,
        scan: Option<crate::scan::Scan>,
    }
    let mut pieces: Vec<P> = Vec::new();
    for line in lines {
        let (head, rest) = line.split_once(' ').unwrap_or((line, ""));
        let nums = || rest.split_whitespace().filter_map(|x| x.parse::<f64>().ok()).collect::<Vec<f64>>();
        match head {
            "name" => name = rest.to_string(),
            "units" => {
                let v: Vec<&str> = rest.split_whitespace().collect();
                if v.len() == 2 {
                    mu = unit_from(v[0]);
                    du = unit_from(v[1]);
                }
            }
            "nest" => nest = true,
            "fabric" => {
                let v = nums();
                if v.len() == 5 {
                    fabric.width = v[0];
                    fabric.margin = v[1];
                    fabric.allowance = v[2];
                    fabric.gap = v[3];
                    fabric.orient = if v[4] > 0.5 { Orient::BestFit } else { Orient::KeepGrain };
                }
            }
            "printer" => {
                let v = nums();
                if v.len() == 6 {
                    fabric.printer = Printer { margin: [v[0], v[1], v[2], v[3]], scale: [v[4], v[5]] };
                }
            }
            "canvas" => canvas_len = rest.trim().parse::<f64>().ok().filter(|l| *l > 0.0),
            "fab" => {
                let t: Vec<&str> = rest.splitn(3, ' ').collect();
                if t.len() >= 2 {
                    fabrics.push(Fabric::new(t.get(2).copied().unwrap_or(""), unhex(t[0]).unwrap_or([200, 200, 200]), t[1].parse().unwrap_or(1.0)));
                }
            }
            "fabcanvas" => {
                let v = nums();
                if let (Some(fb), true) = (fabrics.last_mut(), v.len() >= 9) {
                    fb.kind = match v[0] as i64 {
                        1 => CanvasKind::Yards,
                        2 => CanvasKind::Paper,
                        _ => CanvasKind::Meters,
                    };
                    fb.roll_width = v[1];
                    fb.length = v[2];
                    fb.paper = v[3] as usize;
                    fb.landscape = v[4] > 0.5;
                    fb.force = v[5] > 0.5;
                    fb.force_w = v[6];
                    fb.force_l = v[7];
                    fb.paper_cols = (v[8] as usize).max(1);
                }
            }
            "fabextra" => {
                let v = nums();
                if let (Some(fb), true) = (fabrics.last_mut(), v.len() >= 7) {
                    fb.margin = v[0];
                    fb.auto_flip = v[1] > 0.5;
                    fb.to_paper = v[2] > 0.5;
                    fb.last_m = if v[3] > 0.0 { Some((v[3], v[4])) } else { None };
                    fb.last_yd = if v[5] > 0.0 { Some((v[5], v[6])) } else { None };
                    has_extra = true;
                }
            }
            "fabpile" => {
                let v = nums();
                if let (Some(fb), true) = (fabrics.last_mut(), v.len() >= 4) {
                    fb.pile = crate::pattern::Pile { length: v[0], density: v[1], structure: v[2], bend: v[3] };
                }
            }
            "fabfit" => {
                if let Some(fb) = fabrics.last_mut() {
                    fb.fit = rest.to_string();
                }
            }
            "pgrain" => {
                let v = nums();
                if let (Some(p), true) = (pieces.last_mut(), v.len() >= 3) {
                    p.grain3 = Some([v[0], v[1], v[2]]);
                    p.grain_at = (v.len() == 6).then(|| [v[3], v[4], v[5]]);
                }
            }
            "fabrelief" => {
                if let (Some(fb), Some(&a)) = (fabrics.last_mut(), nums().first()) {
                    fb.relief = a.max(0.0);
                }
            }
            "ppin" => {
                if let Some(p) = pieces.last_mut() {
                    p.pin = rest.trim() == "1";
                }
            }
            "pgset" => {
                if let Some(p) = pieces.last_mut() {
                    p.grain = Some(rest.trim() == "1");
                }
            }
            "ppaper" => {
                let v = nums();
                if let (Some(p), true) = (pieces.last_mut(), v.len() == 3) {
                    p.paper = Some((v[0], [v[1], v[2]]));
                }
            }
            "fabnote" => {
                if let Some(fb) = fabrics.last_mut() {
                    fb.notes = rest.to_string();
                }
            }
            "pfab" => {
                if let Some(p) = pieces.last_mut() {
                    p.fab = rest.trim().parse().unwrap_or(0);
                }
            }
            "flat" => {
                let v = nums();
                if v.len() == 2 {
                    flat = FlatParams { iterations: v[0] as usize, mix: v[1] };
                }
            }
            "v" => {
                let v = nums();
                if v.len() == 3 {
                    pos.push([v[0], v[1], v[2]]);
                }
            }
            "f" => polys.push(rest.split_whitespace().filter_map(|x| x.parse::<usize>().ok()).collect::<Vec<_>>()),
            "s" => {
                let v = nums();
                if v.len() == 2 {
                    seam_pairs.push((v[0] as usize, v[1] as usize));
                }
            }
            "piece" => {
                let t: Vec<&str> = rest.splitn(8, ' ').collect();
                if t.len() >= 7 {
                    pieces.push(P {
                        tri: if t[0] == "photo" { usize::MAX } else { t[0].parse().unwrap_or(0) },
                        angle: t[1].parse().unwrap_or(0.0),
                        off: [t[2].parse().unwrap_or(0.0), t[3].parse().unwrap_or(0.0)],
                        mirror: t[4] == "1",
                        dir: t[5].parse().ok(),
                        color: unhex(t[6]),
                        name: t.get(7).map(|s| s.to_string()).unwrap_or_default(),
                        fab: 0,
                        paper: None,
                        grain3: None,
                        grain_at: None,
                        grain: None,
                        pin: false,
                        uv: Vec::new(),
                        scan: None,
                    });
                }
            }
            "pphoto" => {
                let t: Vec<&str> = rest.splitn(5, ' ').collect();
                if let (Some(p), true) = (pieces.last_mut(), t.len() >= 4) {
                    let or = |t: &str| if t == "-" { String::new() } else { t.to_string() };
                    p.scan = Some(crate::scan::Scan { cut: t[0] == "1", id: or(t[1]), photo: or(t[2]), dir: t[3].parse().ok(), name: t.get(4).unwrap_or(&"").to_string(), marks: Vec::new() });
                }
            }
            "pmark" => {
                let t: Vec<&str> = rest.splitn(6, ' ').collect();
                let v: Vec<f64> = t.iter().skip(1).take(4).filter_map(|x| x.parse().ok()).collect();
                if let (Some(sc), &[a, b, c, d]) = (pieces.last_mut().and_then(|p| p.scan.as_mut()), &v[..]) {
                    sc.marks.push(crate::scan::ScanMark { arrow: t[0] == "1", a: [a, b], b: [c, d], label: t.get(5).unwrap_or(&"").to_string() });
                }
            }
            "uv" => {
                let v = nums();
                if let Some(p) = pieces.last_mut() {
                    p.uv = v.get(1..).unwrap_or(&[]).chunks_exact(2).map(|c| [c[0], c[1]]).collect();
                }
            }
            _ => {}
        }
    }
    // pieces from photos stand on their own
    let mut photo = Vec::new();
    for p in pieces.extract_if(.., |p| p.scan.is_some()) {
        let Some(mut i) = crate::scan::piece(&p.uv, p.scan.unwrap()) else { continue };
        i.angle = p.angle;
        i.offset = p.off;
        i.mirror = p.mirror;
        i.dir = p.dir;
        i.grain = p.grain.unwrap_or(false);
        i.color = p.color;
        i.name = p.name;
        i.fabric = p.fab;
        i.paper = p.paper;
        i.pin = p.pin;
        photo.push(i);
    }
    if polys.is_empty() && photo.is_empty() {
        return Err("The project has no model".into());
    }
    let m = Mesh::build(&name, pos, polys);
    let mut seams = vec![false; m.edges.len()];
    for (a, b) in seam_pairs {
        if let Some(e) = m.edge_id(a, b) {
            seams[e] = true;
        }
    }
    let islands = if pieces.is_empty() {
        if photo.is_empty() { None } else { Some(photo) }
    } else {
        let mut isl = unfold::build_islands(&m, &seams);
        // a part closed all around has no flat shape until a seam opens it
        isl.retain(|i| !i.loops.is_empty());
        for i in isl.iter_mut() {
            match pieces.iter().find(|p| p.tri == i.tris[0]) {
                Some(p) if p.uv.len() == i.uv.len() => {
                    i.uv = p.uv.clone();
                    i.angle = p.angle;
                    i.offset = p.off;
                    i.mirror = p.mirror;
                    i.dir = p.dir;
                    i.color = p.color;
                    i.name = p.name.clone();
                    i.fabric = p.fab;
                    i.paper = p.paper;
                    i.pin = p.pin;
                    i.grain3 = p.grain3;
                    i.grain_at = p.grain_at;
                    // older files: a direction there was always set by hand
                    i.grain = p.grain.unwrap_or(p.dir.is_some());
                    i.sort_loops();
                    unfold::measure_stretch(&m, i);
                }
                _ => unfold::flatten(&m, i, &flat),
            }
        }
        isl.extend(photo);
        Some(isl)
    };
    fabric.length = canvas_len;
    if !has_extra {
        // older projects had one selvage margin for all fabrics
        for fb in fabrics.iter_mut() {
            fb.margin = fabric.margin;
        }
    }
    if fabrics.is_empty() {
        // older projects: one fabric with the old shared allowance
        let mut fb = Fabric::new("Main fabric", [0xd8, 0xc8, 0xa8], fabric.allowance);
        fb.roll_width = fabric.width;
        fabrics.push(fb);
    }
    // older projects had 1 cm between the pieces unless someone chose another gap
    if !nest && fabric.gap == 1.0 {
        fabric.gap = 0.0;
    }
    Ok(ProjectData { mesh: m, seams, islands, model_unit: mu, unit: du, fabric, flat, fabrics })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn s(v: &str) -> Vec<u8> {
        let mut o = vec![b'S'];
        o.extend((v.len() as u32).to_le_bytes());
        o.extend(v.as_bytes());
        o
    }
    fn d(v: f64) -> Vec<u8> {
        let mut o = vec![b'D'];
        o.extend(v.to_le_bytes());
        o
    }
    fn l(v: i64) -> Vec<u8> {
        let mut o = vec![b'L'];
        o.extend(v.to_le_bytes());
        o
    }
    fn darr_zlib(v: &[f64]) -> Vec<u8> {
        let raw: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&raw).unwrap();
        let c = z.finish().unwrap();
        let mut o = vec![b'd'];
        o.extend((v.len() as u32).to_le_bytes());
        o.extend(1u32.to_le_bytes());
        o.extend((c.len() as u32).to_le_bytes());
        o.extend(c);
        o
    }
    fn iarr(v: &[i32]) -> Vec<u8> {
        let mut o = vec![b'i'];
        o.extend((v.len() as u32).to_le_bytes());
        o.extend(0u32.to_le_bytes());
        o.extend(((v.len() * 4) as u32).to_le_bytes());
        o.extend(v.iter().flat_map(|x| x.to_le_bytes()));
        o
    }
    struct N(&'static str, Vec<Vec<u8>>, Vec<N>);
    fn write(out: &mut Vec<u8>, n: &N) {
        let start = out.len();
        out.extend([0u8; 24]);
        out.push(n.0.len() as u8);
        out.extend(n.0.as_bytes());
        let p0 = out.len();
        for p in &n.1 {
            out.extend(p);
        }
        let plen = (out.len() - p0) as u64;
        if !n.2.is_empty() {
            for c in &n.2 {
                write(out, c);
            }
            out.extend([0u8; 25]);
        }
        let end = out.len() as u64;
        out[start..start + 8].copy_from_slice(&end.to_le_bytes());
        out[start + 8..start + 16].copy_from_slice(&(n.1.len() as u64).to_le_bytes());
        out[start + 16..start + 24].copy_from_slice(&plen.to_le_bytes());
    }

    #[test]
    fn photo_pieces_survive_the_project_file() {
        let doc = r#"{"format":"ferret-capture-1","units":"mm","photo_ids":["p"],"outlines":[{"name":"Left ear","id":"a","photo_id":"p",
            "points":[[0,0],[200,0],[200,300],[0,300]],"marks":[{"kind":"fur","points":[[50,50],[150,50]]},{"kind":"tick","points":[[0,100],[10,100]],"label":"A 1"}]}]}"#;
        let mut one = crate::scan::read_capture(doc).unwrap().pieces.remove(0);
        one.offset = [12.0, -34.5];
        one.name = "Ear".into();
        let mut two = crate::scan::mirrored(&one);
        two.scan.as_mut().unwrap().cut = true;
        let f = FabricSettings { width: 150.0, margin: 1.0, allowance: 1.0, gap: 1.0, orient: Orient::KeepGrain, length: None, printer: Printer::default() };
        let flat = FlatParams { iterations: 20, mix: 1.0 };
        let fabs = [Fabric::new("Fur", [1, 2, 3], 1.0)];
        // on their own, and behind the pieces of a model
        let none = Mesh::build("", Vec::new(), Vec::new());
        let (ball, cut) = crate::mesh::sample(crate::mesh::Sample::Pillow);
        let mut seams = vec![false; ball.edges.len()];
        // closed all around it has no flat piece: only the photo pieces come back
        let mut with = unfold::build_islands(&ball, &seams);
        with.extend([one.clone(), two.clone()]);
        assert!(with[0].loops.is_empty());
        let text = save_project(&ball, &seams, Some(&with), Unit::Cm, Unit::Cm, &f, &flat, &fabs);
        assert_eq!(load_project(&text).unwrap_or_else(|e| panic!("{e}")).islands.unwrap().len(), 2);
        assert!(cut.is_empty());
        // cut where the upper faces meet the others
        for (e, s) in seams.iter_mut().enumerate() {
            let up = |t: usize| ball.tris[t].iter().map(|&v| ball.pos[v][2]).sum::<f64>() > 1e-9;
            let t = &ball.edge_tris[e];
            *s = t.len() == 2 && up(t[0]) != up(t[1]);
        }
        let mut with = unfold::build_islands(&ball, &seams);
        let parts = with.len();
        assert!(parts > 0 && with.iter().all(|i| !i.loops.is_empty()));
        with[0].grain = true;
        with[0].grain3 = Some([0.0, 0.6, 0.8]);
        with[0].grain_at = Some([1.0, -2.0, 3.5]);
        with.extend([one.clone(), two.clone()]);
        for (m, sm, isl, n) in [(&none, Vec::new(), vec![one.clone(), two.clone()], 0), (&ball, seams.clone(), with, parts)] {
            let text = save_project(m, &sm, Some(&isl), Unit::Cm, Unit::Cm, &f, &flat, &fabs);
            let back = load_project(&text).unwrap_or_else(|e| panic!("{e}"));
            let got = back.islands.unwrap();
            assert_eq!(got.len(), n + 2);
            for (i, g) in got.iter().enumerate() {
                assert_eq!((g.grain, g.grain3.is_some(), g.grain_at), (i == 0 && n > 0, i == 0 && n > 0, (i == 0 && n > 0).then_some([1.0, -2.0, 3.5])));
            }
            for (g, w) in got[n..].iter().zip([&one, &two]) {
                assert_eq!(g.scan, w.scan);
                assert_eq!((&g.name, g.mirror, g.dir, g.offset), (&w.name, w.mirror, w.dir, w.offset));
                assert!((g.angle - w.angle).abs() < 1e-9 && (g.area3d - 600.0).abs() < 1e-9 && g.uv == w.uv);
            }
        }
    }

    #[test]
    fn fbx_binary_quad_with_unit_and_transform() {
        let mut b = b"Kaydara FBX Binary  \0\x1a\0".to_vec();
        b.extend(7500u32.to_le_bytes());
        let p = |k: &'static str, vals: Vec<f64>| {
            let mut props = vec![s(k), s("Number"), s(""), s("A")];
            props.extend(vals.into_iter().map(d));
            N("P", props, vec![])
        };
        let p_int = |k: &'static str, v: i32| {
            let mut i = vec![b'I'];
            i.extend(v.to_le_bytes());
            N("P", vec![s(k), s("int"), s("Integer"), s(""), i], vec![])
        };
        let nodes = vec![
            N(
                "GlobalSettings",
                vec![],
                vec![N("Properties70", vec![], vec![p("UnitScaleFactor", vec![100.0]), p_int("UpAxis", 2)])],
            ),
            N(
                "Objects",
                vec![],
                vec![
                    N(
                        "Geometry",
                        vec![l(1), s("Geo"), s("Mesh")],
                        vec![
                            N("Vertices", vec![darr_zlib(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0])], vec![]),
                            N("PolygonVertexIndex", vec![iarr(&[0, 1, 2, -4])], vec![]),
                        ],
                    ),
                    N(
                        "Model",
                        vec![l(2), s("Quad"), s("Mesh")],
                        vec![N("Properties70", vec![], vec![p("Lcl Translation", vec![2.0, 0.0, 0.0])])],
                    ),
                ],
            ),
            N("Connections", vec![], vec![N("C", vec![s("OO"), l(1), l(2)], vec![]), N("C", vec![s("OO"), l(2), l(0)], vec![])]),
        ];
        for n in &nodes {
            write(&mut b, n);
        }
        b.extend([0u8; 25]);
        let m = load_fbx(&b, "quad", Unit::Cm).expect("fbx loads");
        assert_eq!(m.polys.len(), 1);
        assert_eq!(m.polys[0].len(), 4);
        // metres -> cm, translated 2 m along x, Z up kept
        let (lo, hi) = m.bounds();
        assert!((lo[0] - 200.0).abs() < 1e-6 && (hi[0] - 300.0).abs() < 1e-6, "{lo:?} {hi:?}");
        assert!((hi[1] - 100.0).abs() < 1e-6 && hi[2].abs() < 1e-6);
    }

    #[test]
    fn project_round_trip() {
        let (m, seams) = mesh::sample(mesh::Sample::ToteBag);
        let mut s = vec![false; m.edges.len()];
        for e in seams {
            s[e] = true;
        }
        let mut isl = crate::unfold::build_islands(&m, &s);
        let fp = FlatParams { iterations: 5, mix: 1.0 };
        for i in isl.iter_mut() {
            crate::unfold::flatten(&m, i, &fp);
        }
        isl[0].name = "Front panel".into();
        isl[0].color = Some([10, 20, 30]);
        isl[0].dir = Some(37.5);
        isl[0].fabric = 1;
        isl[0].paper = Some((0.5, [12.0, 34.0]));
        isl[0].pin = true;
        let f = FabricSettings { width: 140.0, margin: 1.0, allowance: 1.5, gap: 1.0, orient: crate::pattern::Orient::KeepGrain, length: Some(91.44), printer: crate::pattern::Printer { margin: [0.3, 0.5, 1.2, 0.4], scale: [1.01, 0.995] } };
        let fabs = vec![
            Fabric::new("Canvas", [1, 2, 3], 1.0),
            {
                let mut f = Fabric::new("Lining fabric", [10, 20, 30], 0.6);
                f.notes = "light cotton".into();
                f.kind = CanvasKind::Paper;
                f.paper = 2;
                f.landscape = true;
                f.paper_cols = 4;
                f.margin = 2.5;
                f.auto_flip = true;
                f.relief = 0.35;
                f.to_paper = true;
                f.last_yd = Some((152.4, 91.44));
                f.pile = crate::pattern::Pile { length: 4.0, density: 60.0, structure: 20.0, bend: 30.0 };
                f
            },
        ];
        let text = save_project(&m, &s, Some(&isl), Unit::Cm, Unit::Mm, &f, &fp, &fabs);
        let p = load_project(&text).expect("project loads");
        let li = p.islands.expect("pieces restored");
        assert_eq!(li.len(), isl.len());
        let front = li.iter().find(|x| x.tris[0] == isl[0].tris[0]).unwrap();
        assert_eq!(front.name, "Front panel");
        assert_eq!(front.color, Some([10, 20, 30]));
        assert_eq!(front.dir, Some(37.5));
        assert_eq!(p.unit, Unit::Mm);
        assert!((p.fabric.width - 140.0).abs() < 1e-9 && (p.fabric.allowance - 1.5).abs() < 1e-9);
        assert_eq!(p.seams, s);
        assert_eq!(p.fabrics, fabs);
        assert_eq!(front.fabric, 1);
        assert_eq!(li.iter().filter(|x| x.pin).count(), 1);
        assert!(front.pin);
        assert_eq!(front.paper, Some((0.5, [12.0, 34.0])));
        assert_eq!(p.fabric.length, Some(91.44));
        assert_eq!(p.fabric.printer, f.printer);
    }
}
