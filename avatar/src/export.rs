//! Everything that can be exported: meshes, printed molds, flat pieces on paper, projects for
//! Ferret Pattern and a text sheet for the workshop. `files` lists what would be written, so the
//! window can show it before anything is.

use crate::drawing::{self, Plan};
use crate::field::{QuadMesh, split_quad};
use crate::flat::fan;
use crate::foam::Solid;
use crate::garment::{BottomStyle, Garment, Panel};
use crate::geom::*;
use crate::measure::FIELDS;
use crate::paws::{self, Claws, FootStyle, Sole};
use crate::project::{APART, Built, ROLL, SELVAGE, Setup, Sheet, base_name};
use crate::sheets::{self, Paper};
use crate::suit::{Make, Pads};
use crate::tail::{TailStyle, belt_loops};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Units {
    Mm,
    Cm,
    M,
}

impl Units {
    pub fn scale(self) -> f32 {
        match self {
            Units::Mm => 10.0,
            Units::Cm => 1.0,
            Units::M => 0.01,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Units::Mm => "mm",
            Units::Cm => "cm",
            Units::M => "m",
        }
    }
}

/// One thing to export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Item {
    /// the garment, into the open Ferret Pattern window
    SendGarment,
    SendFilling,
    Garment,
    Seams,
    PatternPdf,
    PatternSvg,
    Ferret,
    PrintObj,
    PrintStl,
    FoamPdf,
    FoamSvg,
    FoamGuide,
    FoamFerret,
    LinerPdf,
    LinerSvg,
    LinerFerret,
    LinerStl,
    HardStl,
    HardObj,
    Avatar,
    AvatarStl,
    WorkSheet,
    Project,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Pattern,
    Avatar,
    Garment,
    Padding,
    Liner,
    Hard,
    Client,
}

impl Group {
    pub const ALL: [Group; 7] = [Group::Pattern, Group::Avatar, Group::Garment, Group::Padding, Group::Liner, Group::Hard, Group::Client];
}

impl Item {
    pub const ALL: [Item; 23] = [
        Item::SendGarment,
        Item::SendFilling,
        Item::Avatar,
        Item::AvatarStl,
        Item::Garment,
        Item::Seams,
        Item::PatternPdf,
        Item::PatternSvg,
        Item::Ferret,
        Item::PrintObj,
        Item::PrintStl,
        Item::FoamPdf,
        Item::FoamSvg,
        Item::FoamGuide,
        Item::FoamFerret,
        Item::LinerPdf,
        Item::LinerSvg,
        Item::LinerFerret,
        Item::LinerStl,
        Item::HardStl,
        Item::HardObj,
        Item::WorkSheet,
        Item::Project,
    ];

    pub fn group(self) -> Group {
        use Item::*;
        match self {
            SendGarment | SendFilling => Group::Pattern,
            Garment | Seams | PatternPdf | PatternSvg | Ferret => Group::Garment,
            PrintObj | PrintStl | FoamPdf | FoamSvg | FoamGuide | FoamFerret => Group::Padding,
            LinerPdf | LinerSvg | LinerFerret | LinerStl => Group::Liner,
            HardStl | HardObj => Group::Hard,
            Avatar | AvatarStl => Group::Avatar,
            WorkSheet | Project => Group::Client,
        }
    }

    /// Name, kind of file, and what it is good for.
    pub fn about(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Item::SendGarment => ("Garment", "SEND", "The outfit in 3D and all its pieces, cut and laid out: one fabric for each fur of the palette, with its pieces on it"),
            Item::SendFilling => ("Filling", "SEND", "The filling of padding, tail and feet paws in 3D, next to the garment. Foam sheets come with their flat pieces; parts to 3D print have none"),
            Item::Garment => ("Garment mesh", "OBJ", "The outfit in 3D, one group per piece, with its seams as lines"),
            Item::Seams => ("Seam list", "JSON", "Names, lengths and point numbers of all seams in the mesh, for other programs"),
            Item::PatternPdf => ("Pattern pieces, to print", "PDF", "Every piece in true size on ordinary paper, with seam allowance and matching marks"),
            Item::PatternSvg => ("Pattern pieces, one drawing", "SVG", "All pieces in true size as they lie on the fabric, for a plotter or a cutter"),
            Item::Ferret => ("Ferret Pattern project", "FPAT", "Opens in Ferret Pattern with the seams already cut and the fabrics listed"),
            Item::PrintObj => ("Padding molds, all in place", "OBJ", "Every part as a closed mesh, in one file"),
            Item::PrintStl => ("Padding molds, one by one", "STL", "Every part in a file of its own, in mm and standing on the plate"),
            Item::FoamPdf => ("Foam molds, to print", "PDF", "Every foam piece in true size on ordinary paper, with its marks and the order of the work"),
            Item::FoamSvg => ("Foam molds, one drawing", "SVG", "All foam pieces in true size with their marks, for a plotter or a cutter"),
            Item::FoamGuide => ("How to glue the foam", "HTML", "Pictures from four sides with the letters, and every step"),
            Item::FoamFerret => ("Foam molds for Ferret Pattern", "FPAT", "The foam pieces as a Ferret Pattern project"),
            Item::LinerPdf => ("Liner molds, to print", "PDF", "The lining of the padding in true size on ordinary paper, with seam allowance"),
            Item::LinerSvg => ("Liner molds, one drawing", "SVG", "All lining pieces in true size, for a plotter or a cutter"),
            Item::LinerFerret => ("Liner molds for Ferret Pattern", "FPAT", "The lining as a Ferret Pattern project"),
            Item::LinerStl => ("Liner shells, to 3D print", "STL", "The inside of the padding as shells 1.2 mm thick, for a soft filament"),
            Item::HardStl => ("Claws and hooves, one by one", "STL", "Every claw and hoof in a file of its own, in mm and standing on the plate. For a hard material"),
            Item::HardObj => ("Claws and hooves, all in place", "OBJ", "The same parts in one file, where they sit on the paws"),
            Item::Avatar => ("Avatar mesh", "OBJ", "The client's body in 3D without any clothes, closed and in true size, for Blender, CLO and others"),
            Item::AvatarStl => ("Avatar, to 3D print", "STL", "The same body in mm, standing on the plate"),
            Item::WorkSheet => ("Work sheet", "TXT", "Measurements, padding, seam lengths and fabric on one page"),
            Item::Project => ("Ferret Fit project", "AVATAR", "This project, to open here again"),
        }
    }

    /// Whether the outfit has anything of this.
    pub fn offered(self, b: &Built) -> bool {
        let print = b.st.suit.filling.make == Make::Print;
        match self {
            Item::SendFilling => if print { !b.padding.solids.is_empty() } else { !b.padding.foam.garments.is_empty() },
            Item::PrintObj | Item::PrintStl => print && !b.padding.solids.is_empty(),
            Item::FoamPdf | Item::FoamSvg | Item::FoamGuide | Item::FoamFerret => !print && !b.padding.foam.garments.is_empty(),
            Item::LinerPdf | Item::LinerSvg | Item::LinerFerret => !b.padding.liner.garments.is_empty(),
            Item::LinerStl => !b.padding.shells.is_empty(),
            Item::HardStl | Item::HardObj => !b.hard.is_empty(),
            Item::Avatar | Item::AvatarStl | Item::WorkSheet | Item::Project => true,
            _ => !b.garments.is_empty(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportOptions {
    pub separate_panels: bool,
    pub units: Units,
    pub paper: Paper,
    pub items: Vec<Item>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        use Item::*;
        let items = vec![Garment, Seams, PatternPdf, Ferret, PrintObj, PrintStl, FoamPdf, FoamGuide, LinerPdf, LinerStl, HardStl, Avatar, WorkSheet];
        Self { separate_panels: false, units: Units::Cm, paper: Paper::Letter, items }
    }
}

impl ExportOptions {
    pub fn has(&self, i: Item) -> bool {
        self.items.contains(&i)
    }
    pub fn set(&mut self, i: Item, on: bool) {
        self.items.retain(|&k| k != i);
        if on {
            self.items.push(i);
        }
    }
    /// Only the way to Ferret Pattern is ticked.
    pub fn only_send() -> Self {
        Self { items: vec![Item::SendGarment, Item::SendFilling], ..Default::default() }
    }
}

type Maker<'a> = Box<dyn Fn() -> Result<Vec<u8>, String> + Send + Sync + 'a>;

/// A file that can be written.
pub struct File<'a> {
    /// with its folder, if it has one of its own
    pub name: String,
    pub item: Item,
    make: Maker<'a>,
}

/// All files that the ticked items stand for. Nothing is worked out or written yet.
pub fn files<'a>(b: &'a Built, stem: &str, opt: &ExportOptions) -> Vec<File<'a>> {
    let mut out: Vec<File<'a>> = Vec::new();
    let (opt, stem) = (opt.clone(), stem.to_string());
    let cm = |x: f32| format!("{x:.0} cm");
    for item in Item::ALL.into_iter().filter(|&i| opt.has(i) && i.offered(b)) {
        let (o, st) = (opt.clone(), stem.clone());
        let mut add = |name: String, make: Maker<'a>| out.push(File { name, item, make });
        let gone = || "this is not part of the outfit any more".to_string();
        let on_paper = |plan: fn(&'a Built) -> Option<Plan<'a>>| -> Maker<'a> { Box::new(move || Ok(sheets::pdf(&plan(b).ok_or_else(gone)?, o.paper, cm).0)) };
        let drawn = |plan: fn(&'a Built) -> Option<Plan<'a>>| -> Maker<'a> { Box::new(move || Ok(drawing::drawing(&plan(b).ok_or_else(gone)?).into_bytes())) };
        let parts = |list: &'a [Solid], add: &mut dyn FnMut(String, Maker<'a>), dir: &str| {
            for q in list {
                add(format!("{dir}/{}.stl", clean(&q.name)), Box::new(move || Ok(stl(&q.mesh, q.stand, &q.name))));
            }
        };
        match item {
            // these are no files: see `sending`
            Item::SendGarment | Item::SendFilling => {}
            Item::Garment => add(format!("{stem}.obj"), Box::new(move || Ok(garment_mesh(b, &st, &o).0.into_bytes()))),
            Item::Seams => add(format!("{stem}.seams.json"), Box::new(move || serde_json::to_vec_pretty(&garment_mesh(b, &st, &o).1).map_err(|e| e.to_string()))),
            Item::PatternPdf => add(format!("{stem}_pattern.pdf"), on_paper(Plan::cloth)),
            Item::PatternSvg => add(format!("{stem}_pattern.svg"), drawn(Plan::cloth)),
            Item::Ferret => add(format!("{stem}.fpat"), {
                let names: Vec<&str> = b.garments.iter().map(|g| g.name.as_str()).collect();
                let title = format!("{}: {}", client(b), names.join(" and "));
                Box::new(move || Ok(ferret_project(b.sheet(), &title, None).into_bytes()))
            }),
            Item::PrintObj => add(format!("{stem}_filling.obj"), Box::new(move || Ok(solids(&b.padding.solids, b, &o).into_bytes()))),
            Item::PrintStl => parts(&b.padding.solids, &mut add, &format!("{stem}_filling_stl")),
            Item::FoamPdf => add(format!("{stem}_foam.pdf"), on_paper(Plan::foam)),
            Item::FoamSvg => add(format!("{stem}_foam.svg"), drawn(Plan::foam)),
            Item::FoamGuide => add(format!("{stem}_foam_guide.html"), Box::new(move || Ok(drawing::guide(b, &Plan::foam(b).ok_or_else(gone)?, cm)?.into_bytes()))),
            Item::FoamFerret => add(format!("{stem}_foam.fpat"), Box::new(move || Ok(ferret_project(b.padding.foam.sheet(), &format!("{}: foam pieces", client(b)), None).into_bytes()))),
            Item::LinerPdf => add(format!("{stem}_liner.pdf"), on_paper(Plan::liner)),
            Item::LinerSvg => add(format!("{stem}_liner.svg"), drawn(Plan::liner)),
            Item::LinerFerret => add(format!("{stem}_liner.fpat"), Box::new(move || Ok(ferret_project(b.padding.liner.sheet(), &format!("{}: liner pieces", client(b)), None).into_bytes()))),
            Item::LinerStl => parts(&b.padding.shells, &mut add, &format!("{stem}_liner_stl")),
            Item::HardStl => parts(&b.hard, &mut add, &format!("{stem}_claws_hooves_stl")),
            Item::HardObj => add(format!("{stem}_claws_hooves.obj"), Box::new(move || Ok(solids(&b.hard, b, &o).into_bytes()))),
            Item::Avatar => add(avatar_file(b, &stem), Box::new(move || Ok(avatar(b, &o, false)))),
            Item::AvatarStl => add(avatar_file(b, &stem).replace(".obj", ".stl"), Box::new(move || Ok(avatar(b, &o, true)))),
            Item::WorkSheet => add(format!("{stem}_worksheet.txt"), Box::new(move || Ok(work_sheet(b).into_bytes()))),
            Item::Project => add(format!("{stem}.avatar"), Box::new(move || Ok(b.st.to_text(&Setup { export: Some(o.clone()), ..Default::default() }).into_bytes()))),
        }
    }
    out
}

/// Write the files into a folder.
pub fn write(dir: &Path, files: &[File]) -> Result<Vec<PathBuf>, String> {
    if files.is_empty() {
        return Err("nothing is ticked that this outfit has.".into());
    }
    // all are worked out first, so that a failure leaves no half set behind
    let made = crate::field::par_map(files.len(), 1, |i| (files[i].make)());
    let mut written = Vec::new();
    for (f, data) in files.iter().zip(made) {
        let p = f.name.split('/').fold(dir.to_path_buf(), |d, n| d.join(n));
        if let Some(d) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d).map_err(|e| format!("could not make {}: {e}", d.display()))?;
        }
        std::fs::write(&p, data?).map_err(|e| format!("could not write {}: {e}", p.display()))?;
        written.push(p);
    }
    Ok(written)
}

/// All ticked items next to `<file>.obj`.
pub fn export(obj_path: &Path, b: &Built, opt: &ExportOptions) -> Result<Vec<PathBuf>, String> {
    let stem = obj_path.file_stem().and_then(|x| x.to_str()).unwrap_or("garment");
    write(obj_path.parent().unwrap_or(Path::new("")), &files(b, stem, opt))
}

/// The client's body as a closed mesh: an STL file, or OBJ.
pub fn avatar(b: &Built, opt: &ExportOptions, print: bool) -> Vec<u8> {
    let mesh = b.person.body.build_mesh(0.6);
    if print { stl(&mesh, None, "Avatar") } else { solid(&mesh, &format!("Avatar of {}", client(b)), "Avatar", opt.units.scale()).into_bytes() }
}

fn client(b: &Built) -> String {
    b.st.m.client.replace(['\n', '\r'], " ")
}

/// With nothing on it, the avatar is the main thing.
fn avatar_file(b: &Built, stem: &str) -> String {
    format!("{stem}{}.obj", if b.garments.is_empty() { "" } else { "_avatar" })
}

fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

fn fmt_v(out: &mut String, tag: &str, v: V3, s: f32) {
    let _ = writeln!(out, "{tag} {:.5} {:.5} {:.5}", v.x * s, v.y * s, v.z * s);
}

/// Corners of a face; triangles are stored with their last corner twice.
fn corners(f: &[u32; 4]) -> &[u32] {
    if f[2] == f[3] { &f[..3] } else { &f[..] }
}

fn face_line(out: &mut String, ids: impl Iterator<Item = usize>) {
    out.push('f');
    for i in ids {
        let _ = write!(out, " {i}//{i}");
    }
    out.push('\n');
}

fn hex(c: [f32; 3]) -> String {
    let c = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// The outfit as an OBJ file, and the list of its seams.
fn garment_mesh(b: &Built, stem: &str, opt: &ExportOptions) -> (String, Value) {
    let m = &b.st.m;
    let s = opt.units.scale();
    let mut out = String::new();
    let _ = writeln!(out, "# Ferret Fit garment");
    let _ = writeln!(out, "# client: {}", client(b));
    let _ = writeln!(out, "# units: {}  up: +Y  front: +Z", opt.units.label());
    let _ = writeln!(out, "# seams are written as 'l' polylines in groups named seam_*; see {stem}.seams.json");
    let mut vbase = 1usize; // OBJ indices are 1-based
    let mut gjson = Vec::new();
    for g in &b.garments {
        let oname = clean(&g.name);
        let _ = writeln!(out, "o {oname}");
        // vertex number of each panel's points
        let mut vidx: Vec<Vec<usize>> = Vec::new();
        if opt.separate_panels {
            for p in &g.panels {
                let q = QuadMesh { pos: p.p.clone(), quads: p.faces.clone(), nrm: vec![] };
                write_points(&mut out, &q, s);
                vidx.push((0..p.p.len()).map(|i| vbase + i).collect());
                vbase += p.p.len();
            }
        } else {
            let w = g.weld();
            vidx = w.map.iter().map(|map| map.iter().map(|&i| vbase + i as usize).collect()).collect();
            vbase += w.pos.len();
            write_points(&mut out, &QuadMesh { pos: w.pos, quads: w.faces, nrm: vec![] }, s);
        }
        let mut pjson = Vec::new();
        let flats = b.garments.iter().position(|k| std::ptr::eq(k, g)).map_or(&[][..], |gi| &b.flats[gi]);
        for (pi, p) in g.panels.iter().enumerate() {
            let strain = flats.get(pi).and_then(|f| f.as_ref()).map(|f| (f.strain * 1000.0).round() / 1000.0);
            let gname = format!("{oname}_{}", clean(&p.name));
            let _ = writeln!(out, "g {gname}");
            for f in &p.faces {
                face_line(&mut out, corners(f).iter().map(|&i| vidx[pi][i as usize]));
            }
            pjson.push(json!({"name": p.name, "obj_group": gname, "faces": p.faces.len(), "area_cm2": p.area().round(), "stretch_to_lie_flat": strain, "fabric": g.fabrics[p.fabric].name}));
        }
        let mut sjson = Vec::new();
        for sm in &g.seams {
            let side = |e: &crate::garment::EdgeRef| -> Vec<usize> { e.idx.iter().map(|&i| vidx[e.panel][i]).collect() };
            let (a, c) = (side(&sm.a), side(&sm.b));
            let gname = format!("seam_{oname}_{}", clean(&sm.name));
            let _ = writeln!(out, "g {gname}");
            for l in if opt.separate_panels { vec![&a, &c] } else { vec![&a] } {
                let line: Vec<String> = l.iter().map(|i| i.to_string()).collect();
                let _ = writeln!(out, "l {}", line.join(" "));
            }
            sjson.push(json!({
                "name": sm.name,
                "obj_group": gname,
                "length_cm": (seam_len(g, sm) as f64 * 10.0).round() / 10.0,
                "side_a": {"panel": g.panels[sm.a.panel].name, "vertices": a},
                "side_b": {"panel": g.panels[sm.b.panel].name, "vertices": c},
            }));
        }
        let ejson: Vec<Value> = g
            .edges
            .iter()
            .map(|e| {
                let parts: Vec<Value> = e.parts.iter().map(|p| json!({"panel": g.panels[p.panel].name, "vertices": p.idx.iter().map(|&i| vidx[p.panel][i]).collect::<Vec<_>>()})).collect();
                json!({"name": e.name, "parts": parts})
            })
            .collect();
        let fjson: Vec<Value> = g.fabrics.iter().zip(g.areas()).map(|(f, a)| json!({"name": f.name, "color": hex(f.color), "pile_cm": f.pile, "foam_thickness_cm": f.sheet, "area_cm2": a.round()})).collect();
        gjson.push(json!({"name": g.name, "obj_object": oname, "panels": pjson, "seams": sjson, "open_edges": ejson, "fabrics": fjson}));
    }
    let st = &b.st;
    let beside = |list: &[(Item, &str)]| list.iter().find(|q| opt.has(q.0) && q.0.offered(b)).map_or(Value::Null, |q| json!(format!("{stem}{}", q.1)));
    let avatar_name = if opt.has(Item::Avatar) { json!(avatar_file(b, stem)) } else { Value::Null };
    let filling_name = beside(&[(Item::PrintObj, "_filling.obj"), (Item::FoamSvg, "_foam.svg"), (Item::FoamPdf, "_foam.pdf")]);
    let suit = st.top.style.is_suit();
    let sheet = json!({
        "format": "parametric-garment/2",
        "mesh_file": format!("{stem}.obj"),
        "avatar_file": avatar_name,
        "filling_file": filling_name,
        "units": opt.units.label(),
        "up_axis": "+Y",
        "front_axis": "+Z",
        "vertex_indices": "1-based, same as the OBJ file",
        "mode": if opt.separate_panels { "separate_panels" } else { "joined_at_seams" },
        "client_measurements_cm": m,
        "top": st.top,
        "bottom": if st.has_bottom() { json!(st.bottom) } else { Value::Null },
        "suit": if suit { json!(st.suit) } else { Value::Null },
        "paws": if st.paws.hands.on || st.paws.feet.on { json!(st.paws) } else { Value::Null },
        "tail": if st.tail.style != TailStyle::None { json!(st.tail) } else { Value::Null },
        "filling_litres": b.padding.solids.iter().fold(0.0, |s, c| s + c.litres).round(),
        "garments": gjson,
    });
    (out, sheet)
}

fn seam_len(g: &Garment, s: &crate::garment::Seam) -> f32 {
    let p = &g.panels[s.a.panel].p;
    s.a.idx.windows(2).map(|w| (p[w[1]] - p[w[0]]).len()).sum()
}

fn write_points(out: &mut String, q: &QuadMesh, s: f32) {
    let mut n = vec![V3::default(); q.pos.len()];
    for f in &q.quads {
        let v = f.map(|i| q.pos[i as usize]);
        let c = (v[2] - v[0]).cross(v[3] - v[1]);
        for &i in f {
            n[i as usize] += c;
        }
    }
    for &v in &q.pos {
        fmt_v(out, "v", v, s);
    }
    for v in n {
        fmt_v(out, "vn", v.norm(), 1.0);
    }
}

/// A closed shape as one OBJ object.
fn solid(q: &QuadMesh, title: &str, name: &str, s: f32) -> String {
    let mut a = String::new();
    let _ = writeln!(a, "# {title}");
    let _ = writeln!(a, "o {name}");
    write_points(&mut a, q, s);
    for f in &q.quads {
        face_line(&mut a, corners(f).iter().map(|&i| i as usize + 1));
    }
    a
}

/// Triangles of a closed shape as a binary STL file for a printer: mm, Z up, standing on the plate.
fn stl(q: &QuadMesh, up: Option<V3>, name: &str) -> Vec<u8> {
    let turned: Option<Vec<V3>> = up.map(|up| q.pos.iter().map(|p| crate::foam::upright(*p, up)).collect());
    let pos = turned.as_ref().unwrap_or(&q.pos);
    let mut tris: Vec<[V3; 3]> = Vec::with_capacity(q.quads.len() * 2);
    for f in &q.quads {
        for t in split_quad(pos, *f) {
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                tris.push(t.map(|i| pos[i as usize]).map(|p| v3(p.x, -p.z, p.y) * 10.0));
            }
        }
    }
    let far = tris.iter().flatten().fold((v3(1e9, 1e9, 1e9), v3(-1e9, -1e9, -1e9)), |(a, b), p| (v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)), v3(b.x.max(p.x), b.y.max(p.y), b.z.max(p.z))));
    let o = v3((far.0.x + far.1.x) * 0.5, (far.0.y + far.1.y) * 0.5, far.0.z);
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    let mut head = format!("Ferret Fit, mm: {name}").into_bytes();
    head.resize(80, b' ');
    out.extend(head);
    out.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        let n = (t[1] - t[0]).cross(t[2] - t[0]).norm();
        for v in [n, t[0] - o, t[1] - o, t[2] - o] {
            for x in [v.x, v.y, v.z] {
                out.extend(x.to_le_bytes());
            }
        }
        out.extend([0, 0]);
    }
    out
}

/// Closed parts in their places, as objects of one OBJ file.
fn solids(parts: &[Solid], b: &Built, opt: &ExportOptions) -> String {
    let s = opt.units.scale();
    let mut a = String::new();
    let _ = writeln!(a, "# Parts for {}", client(b));
    let _ = writeln!(a, "# units: {}  up: +Y  front: +Z", opt.units.label());
    let mut base = 1;
    for q in parts {
        let _ = writeln!(a, "o {}", clean(&q.name));
        write_points(&mut a, &q.mesh, s);
        for f in &q.mesh.quads {
            face_line(&mut a, corners(f).iter().map(|&i| i as usize + base));
        }
        base += q.mesh.pos.len();
    }
    a
}

/// What would go to Ferret Pattern: each ticked item, and what is in it.
pub fn sending(b: &Built, opt: &ExportOptions) -> Vec<(Item, String)> {
    let count = |s: Sheet| s.garments.iter().map(|g| g.panels.len()).sum::<usize>();
    let made = |what: &str, n: usize, one: &str| format!("{what}: {n} {one}{}", if n == 1 { "" } else { "s" });
    let mut out = Vec::new();
    for item in [Item::SendGarment, Item::SendFilling].into_iter().filter(|&i| opt.has(i) && i.offered(b)) {
        out.push((item, match item {
            Item::SendGarment => {
                let names: Vec<&str> = b.garments.iter().map(|g| g.name.as_str()).collect();
                let n = b.yardage.len();
                format!("{}, {n} fabric{}", made(&names.join(" and "), count(b.sheet()), "cut piece"), if n == 1 { "" } else { "s" })
            }
            _ if b.st.suit.filling.make == Make::Print => format!("{}, 3D only", made("To 3D print", b.padding.solids.len(), "part")),
            _ => made("Foam sheets", count(b.padding.foam.sheet()), "cut piece"),
        }));
    }
    out
}

/// The text that goes to Ferret Pattern: a project of its own with the ticked garment and
/// filling, and with the names that let a later one take its place there. `doc` is this
/// project, so that Ferret Pattern can open it here again.
pub fn sent_project(b: &Built, opt: &ExportOptions, doc: &str) -> String {
    let on = |i: Item| opt.has(i) && i.offered(b);
    let (mut garments, mut flats, mut yardage) = (vec![], vec![], vec![]);
    if on(Item::SendGarment) {
        garments.extend(b.garments.iter().cloned());
        flats.extend(b.flats.iter().cloned());
        yardage.extend(b.yardage.iter().cloned());
    }
    let mut roles: Vec<&str> = garments.iter().map(role).collect();
    if on(Item::SendFilling) {
        let f = &b.padding.foam;
        let first = garments.len();
        let mut more: Vec<Garment> = if b.st.suit.filling.make == Make::Print {
            // closed parts: they have a shape, and no flat pieces
            let part = |q: &Solid| Panel { name: q.name.clone(), rows: 0, cols: 0, p: q.mesh.pos.clone(), faces: q.mesh.quads.clone(), flow: vec![], fabric: 0 };
            vec![Garment { name: "Filling".into(), panels: b.padding.solids.iter().map(part).collect(), seams: vec![], edges: vec![], fabrics: vec![], marks: vec![] }]
        } else {
            f.garments.clone()
        };
        // it stands behind the garment, so that both can be seen and worked on. (Also when it is
        // sent alone: the garment may be there already)
        let depth = |g: &[Garment]| g.iter().flat_map(|g| &g.panels).flat_map(|p| &p.p).fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.z), a.1.max(p.z)));
        if !b.garments.is_empty() {
            let back = depth(&b.garments).0 - 30.0 - depth(&more).1;
            more.iter_mut().flat_map(|g| &mut g.panels).flat_map(|p| &mut p.p).for_each(|p| p.z += back);
        }
        roles.extend(more.iter().map(|_| "filling"));
        flats.extend(more.iter().enumerate().map(|(i, g)| f.flats.get(i).filter(|l| l.len() == g.panels.len()).cloned().unwrap_or_else(|| vec![None; g.panels.len()])));
        garments.extend(more);
        yardage.extend(f.yardage.iter().cloned().map(|mut y| {
            y.pieces.iter_mut().for_each(|l| l.garment += first);
            y
        }));
    }
    ferret_project(Sheet { garments: &garments, flats: &flats, yardage: &yardage }, &client(b), Some(Sent { who: &client(b), doc, roles: &roles, parts: [opt.has(Item::SendGarment), opt.has(Item::SendFilling)] }))
}

/// Which part of the outfit a garment is, whatever its style: a longer sleeve is still the top.
fn role(g: &Garment) -> &'static str {
    match g.name.as_str() {
        "Tail" => "tail",
        "Hand paws" => "hands",
        "Feet paws" => "feet",
        n if BottomStyle::ALL.iter().any(|s| s.label() == n) => "bottom",
        _ => "top",
    }
}

/// The part a piece belongs to: paws are paws, also when they are sewn into the suit. So work on
/// them in Ferret Pattern is still theirs when that changes.
fn part_of<'a>(role: &'a str, piece: &str) -> &'a str {
    match crate::paws::is_paw(piece) {
        true if role != "filling" => if crate::paws::is_hand(piece) { "hands" } else { "feet" },
        _ => role,
    }
}

/// A line on the joined mesh: a seam, or only a mark on a piece.
struct Line {
    at: Vec<usize>,
    cuts: bool,
}

/// What a project needs to be brought up to date in Ferret Pattern later.
struct Sent<'a> {
    who: &'a str,
    doc: &'a str,
    /// of each garment
    roles: &'a [&'a str],
    /// whether the garment and the filling were ticked: what was not stays there as it is
    parts: [bool; 2],
}

/// Project file for Ferret Pattern: the joined mesh, every seam as a cut, the fabrics, and every
/// piece unfolded and laid out on its fabric with the pile up the roll.
fn ferret_project(b: Sheet, title: &str, sent: Option<Sent>) -> String {
    let allowance = b.yardage.iter().map(|y| y.lay.allowance).fold(0.0, f32::max);
    let apart = b.yardage.iter().map(|y| y.lay.apart).fold(APART, f32::min);
    let mut s = String::new();
    let _ = writeln!(s, "FERRETPATTERN 2");
    let _ = writeln!(s, "name {title}");
    let _ = writeln!(s, "units cm cm");
    let _ = writeln!(s, "fabric {ROLL} {SELVAGE} {allowance} {apart} 0");
    let _ = writeln!(s, "flat 20 1");
    let _ = writeln!(s, "printer 0.6 0.6 0.6 0.6 1 1");
    let _ = writeln!(s, "canvas -");
    if sent.is_none() {
        // a file of its own: tells Ferret Pattern to take the pieces as they are
        let _ = writeln!(s, "fromfit");
    }
    if let Some(t) = &sent {
        let _ = writeln!(s, "sent {}", t.who);
        let _ = writeln!(s, "sentparts {} {}", t.parts[0] as u8, t.parts[1] as u8);
        // (JSON has no line breaks inside its texts)
        let _ = writeln!(s, "sentdoc {}", t.doc.lines().map(str::trim).collect::<String>());
    }
    for y in b.yardage {
        // rolls grow in half metres there
        let length = (y.metres * 2.0).ceil().max(1.0) * 50.0;
        let _ = writeln!(s, "fab {} {} {}", hex(y.color), y.lay.allowance, y.name);
        if let (Some(t), Some(l)) = (&sent, y.pieces.first()) {
            let g = &b.garments[l.garment];
            let f = g.panels[l.panel].fabric;
            let _ = match y.fur.filter(|_| y.sheet == 0.0) {
                // a fur keeps its number, whatever is cut from it and however it is called
                Some(fur) => writeln!(s, "fabfit fur/{fur}"),
                // (a fabric of the suit stays one of the suit when paws are cut from it too)
                None => {
                    let first = g.panels.iter().filter(|p| p.fabric == f).find(|p| part_of(t.roles[l.garment], &p.name) == t.roles[l.garment]).unwrap_or(&g.panels[l.panel]);
                    writeln!(s, "fabfit {}/{}", part_of(t.roles[l.garment], &first.name), g.fabrics.get(f).map_or("", |f| f.name.as_str()))
                }
            };
        }
        let _ = writeln!(s, "fabcanvas 0 {ROLL} {length} 0 0 0 {ROLL} 100 3");
        let _ = writeln!(s, "fabextra {SELVAGE} 0 0 -1 -1 -1 -1");
        let _ = writeln!(s, "fabpile {:.2} 75 0 45", y.pile);
    }
    let mut faces = String::new();
    let mut cuts: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut n_faces = 0;
    // every triangle: its garment and panel, its points in the file and in the panel
    let mut tris: Vec<((usize, usize), [usize; 3], [usize; 3])> = Vec::new();
    let mut base = 0;
    // which faces are which piece, and which line is which seam
    let mut names = String::new();
    let mut key = {
        let mut seen: HashMap<String, usize> = HashMap::new();
        move |k: String| {
            let n = seen.entry(k.clone()).or_default();
            *n += 1;
            if *n > 1 { format!("{k} #{n}") } else { k }
        }
    };
    for (gi, g) in b.garments.iter().enumerate() {
        let w = g.weld();
        for v in &w.pos {
            // Ferret Pattern has Z up
            let _ = writeln!(s, "v {:.5} {:.5} {:.5}", v.x, -v.z, v.y);
        }
        for (pi, p) in g.panels.iter().enumerate() {
            let first = n_faces;
            for f in &p.faces {
                let mut ids: Vec<usize> = Vec::with_capacity(4);
                let mut own: Vec<usize> = Vec::with_capacity(4);
                for &i in f {
                    let id = base + w.map[pi][i as usize] as usize;
                    if !ids.contains(&id) {
                        ids.push(id);
                        own.push(i as usize);
                    }
                }
                if ids.len() >= 3 {
                    n_faces += 1;
                    let _ = writeln!(faces, "f {}", ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" "));
                    tris.extend(fan(&ids).zip(fan(&own)).map(|(a, b)| ((gi, pi), a, b)));
                }
            }
            if let Some(t) = &sent {
                let _ = writeln!(names, "sentpiece {first} {} {}", n_faces - first, key(format!("{}/{}", part_of(t.roles[gi], &p.name), p.name)));
            }
        }
        for sm in &g.seams {
            let mut line: Vec<usize> = sm.a.idx.iter().map(|&i| base + w.map[sm.a.panel][i] as usize).collect();
            line.dedup();
            if let Some(t) = sent.as_ref().filter(|_| line.len() > 1) {
                let _ = writeln!(names, "sentseam {} {}", lines.len(), key(format!("{}/{}", part_of(t.roles[gi], &g.panels[sm.a.panel].name), sm.name)));
            }
            cuts.extend(line.windows(2).map(|k| (k[0].min(k[1]), k[0].max(k[1]))));
            if line.len() > 1 {
                lines.push(Line { at: line, cuts: true });
            }
        }
        // where pads and claws go, and openings: lines on the pieces that cut nothing here
        for m in &g.marks {
            let mut line: Vec<usize> = m.idx.iter().map(|&i| base + w.map[m.panel][i] as usize).collect();
            line.dedup();
            if line.len() > 1 {
                if let Some(t) = &sent {
                    let _ = writeln!(names, "sentseam {} {}", lines.len(), key(format!("{}/{}{}", part_of(t.roles[gi], &g.panels[m.panel].name), m.name, if m.cut { ": cut it open" } else { " goes here" })));
                }
                lines.push(Line { at: line, cuts: false });
            }
        }
        base += w.pos.len();
    }
    s.push_str(&faces);
    s.push_str(&names);
    for (a, c) in &cuts {
        let _ = writeln!(s, "s {a} {c}");
    }
    s.push_str(&drawn_lines(&tris, &lines, n_faces));
    let shapes = numbered(&tris, &cuts);
    for (k, y) in b.yardage.iter().enumerate() {
        let x0 = k as f32 * (ROLL + 20.0);
        for l in &y.pieces {
            let (Some(flat), Some((first, points))) = (&b.flats[l.garment][l.panel], shapes.get(&(l.garment, l.panel))) else { continue };
            let p = &b.garments[l.garment].panels[l.panel];
            let (uv, turn) = flat.upright(p);
            // as it lies on the roll: turned pieces head the other way
            let turn = if l.turned { turn + std::f64::consts::PI } else { turn };
            // the top of the roll is y = 0 there, and it runs down
            let (x, y) = (x0 + l.at.0 + l.size.0 * 0.5, -l.at.1 - l.size.1 * 0.5);
            let _ = writeln!(s, "piece {first} {turn:.6} {x:.4} {y:.4} 0 {:.4} - {}", turn.to_degrees(), p.name);
            let _ = writeln!(s, "pfab {k}");
            let _ = writeln!(s, "pgrain {:.5} {:.5} {:.5}", flat.grain.x, -flat.grain.z, flat.grain.y);
            let _ = write!(s, "uv {}", points.len());
            for &i in points {
                let _ = write!(s, " {:.4} {:.4}", uv[i][0], uv[i][1]);
            }
            s.push('\n');
        }
    }
    s
}

/// The seams as Ferret Pattern's drawn lines: straight from point to point, with the edges they cut.
/// Seams without a line are redrawn there as curves, which leave the edges and cut slivers off.
#[allow(clippy::type_complexity)]
fn drawn_lines(tris: &[((usize, usize), [usize; 3], [usize; 3])], lines: &[Line], n_faces: usize) -> String {
    // edges are numbered there as the triangles come
    let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
    let mut corner: HashMap<usize, (usize, usize)> = HashMap::new();
    for (t, (_, ids, _)) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b, n) = (ids[k], ids[(k + 1) % 3], edges.len());
            edges.entry((a.min(b), a.max(b))).or_insert(n);
            corner.entry(a).or_insert((t, k));
        }
    }
    let mut s = String::new();
    let _ = writeln!(s, "drawn {} 0\ndver 2", lines.len());
    for (g, l) in lines.iter().enumerate() {
        let around = !l.cuts && l.at.len() > 3 && l.at[0] == l.at[l.at.len() - 1];
        let _ = writeln!(s, "curve {} line {} {g}", if l.cuts { "seam" } else { "marking" }, u8::from(around));
        for (t, k) in l.at[usize::from(around)..].iter().filter_map(|i| corner.get(i)) {
            let at = [0, 1, 2].map(|j| u8::from(j == *k));
            let _ = writeln!(s, "cpt {t} {} {} {}", at[0], at[1], at[2]);
        }
    }
    let row = |v: &[usize]| v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
    for faces in (0..n_faces).collect::<Vec<_>>().chunks(64) {
        let _ = writeln!(s, "cpbase {}", row(faces));
    }
    for (g, l) in lines.iter().enumerate() {
        let on: Vec<usize> = l.at.windows(2).filter_map(|k| edges.get(&(k[0].min(k[1]), k[0].max(k[1]))).copied()).collect();
        if !l.cuts {
            let _ = writeln!(s, "cmark {}", row(&on));
        }
        let _ = writeln!(s, "cedges {g} {}", row(&on));
    }
    s
}

/// The flat points of each piece in the order Ferret Pattern counts them: triangle by triangle,
/// a new point wherever a corner is not joined to an earlier one inside the piece. With it the
/// number of the piece's first triangle. Pieces that are not exactly one panel are left out.
#[allow(clippy::type_complexity)]
fn numbered(tris: &[((usize, usize), [usize; 3], [usize; 3])], cuts: &BTreeSet<(usize, usize)>) -> HashMap<(usize, usize), (usize, Vec<usize>)> {
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut at: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (t, (_, ids, _)) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (ids[k], ids[(k + 1) % 3]);
            at.entry((a.min(b), a.max(b))).or_default().push(t);
        }
    }
    let mut piece: Vec<usize> = (0..tris.len()).collect();
    let mut corner: Vec<usize> = (0..tris.len() * 3).collect();
    for (e, on) in &at {
        let &[a, b] = &on[..] else { continue };
        if cuts.contains(e) {
            continue;
        }
        let (x, y) = (root(&mut piece, a), root(&mut piece, b));
        piece[x] = y;
        for v in [e.0, e.1] {
            let find = |t: usize| t * 3 + tris[t].1.iter().position(|&i| i == v).unwrap_or(0);
            let (x, y) = (root(&mut corner, find(a)), root(&mut corner, find(b)));
            corner[x] = y;
        }
    }
    // piece -> (its panel if only one, first triangle, points)
    let mut out: BTreeMap<usize, (Option<(usize, usize)>, usize, Vec<usize>)> = BTreeMap::new();
    let mut seen = HashSet::new();
    for (t, (panel, _, own)) in tris.iter().enumerate() {
        let r = root(&mut piece, t);
        let o = out.entry(r).or_insert_with(|| (Some(*panel), t, vec![]));
        if o.0 != Some(*panel) {
            o.0 = None;
        }
        for k in 0..3 {
            if seen.insert(root(&mut corner, t * 3 + k)) {
                o.2.push(own[k]);
            }
        }
    }
    let mut times: HashMap<(usize, usize), usize> = HashMap::new();
    for p in out.values().filter_map(|o| o.0) {
        *times.entry(p).or_default() += 1;
    }
    out.into_values().filter_map(|(p, first, points)| p.filter(|p| times[p] == 1).map(|p| (p, (first, points)))).collect()
}

/// Hand and feet paws on the work sheet.
fn paw_sheet(s: &mut String, b: &Built) {
    let st = &b.st;
    let both = |cm: f32| format!("{cm:6.1} cm  {:6.2} in", cm / 2.54);
    let mut line = |a: &str, t: String| {
        let _ = writeln!(s, "{a:20}{t}");
    };
    let worn = |sewn: bool| if sewn { "Sewn into the suit" } else { "Worn on top" }.to_string();
    let (h, f) = (&st.paws.hands, &st.paws.feet);
    let claws = |long: f32, tip: f32, how: Claws| {
        format!("{}  {}, {:.0} % pointed{}", both(long), how.label().to_lowercase(), tip * 100.0, if how == Claws::Print { "; put them through a hole in the fur from inside and sew them on through the holes of the plate" } else { "" })
    };
    if h.on {
        line("\nHand paws", String::new());
        line("---------", String::new());
        line("Style", format!("{}, {}", h.style.label(), worn(st.hands_sewn()).to_lowercase()));
        if let Some(o) = paws::hand_opening(b) {
            line("Opening", format!("{}  no zip; the hand needs {} to slip in", both(o), both(b.st.m.hand_tucked).trim()));
        }
        if h.stuff > 0.05 || h.back > 0.05 {
            line("Stuffing, fingers", format!("{}  all around", both(h.stuff)));
            line("Stuffing, back", both(h.back));
        } else {
            line("Stuffing", "none, only in the pads".into());
        }
        if h.pads {
            line("Stuffing, pads", both(h.pad_stuff));
        }
        if h.has_claws() {
            line("Claws", claws(h.claw_len, h.claw_tip, h.claws));
        }
        if h.finger_slits || h.wrist_slit {
            line("Openings", format!("cuts {}; sew fur and lining together around them", [(h.finger_slits, "at the root of every finger"), (h.wrist_slit, "across the wrist, on the palm")].iter().filter(|q| q.0).map(|q| q.1).collect::<Vec<_>>().join(", and ")));
        }
        line("Lining", if h.lining { "yes: sew it to the cuff, seams facing the stuffing" } else { "none" }.into());
    }
    if f.on {
        line("\nFeet paws", String::new());
        line("---------", String::new());
        line("Style", format!("{}, {}", f.style.label(), worn(st.feet_sewn()).to_lowercase()));
        line("Sole", if f.sole == Sole::Foam { format!("foam, {}", both(f.thick).trim()) } else { "fabric".into() });
        if f.has_pads() && f.sole == Sole::Fur {
            line("Stuffing, pads", both(f.pad_stuff));
        }
        if f.has_claws() {
            line("Claws", claws(f.claw_len, f.claw_tip, f.claws));
        }
        if st.calf_in_paws() {
            line("Calf filling", format!("{}  at the fullest point, in the paws and not in the suit", both(f.calf_fill)));
        }
        line("Height", format!("{}  up from the ankle{}", both(f.high.min(paws::boot_most(&b.person.body))), if st.feet_sewn() { "; the legs of the suit end there" } else { "" }));
        if f.has_hock() {
            line("Hock", format!("{:.0} % backward, {} above the floor", f.hock * 100.0, both(f.hock_height() * b.person.body.lm.crotch).trim()));
        }
        if f.style == FootStyle::Sock {
            line("Toes", "stuff them lightly with pillow filling".into());
        }
        line("Lining", if f.lining { "yes" } else { "none" }.into());
    }
    if !b.hard.is_empty() {
        line("\nClaws and hooves to print", String::new());
        line("-------------------------", String::new());
        for c in &b.hard {
            line(&c.name, format!("{:4.1} x {:4.1} x {:4.1} cm", c.size.x, c.size.z, c.size.y));
        }
    }
}

/// One page for the workshop: what to build and with what.
fn work_sheet(b: &Built) -> String {
    let st = &b.st;
    let mut s = String::new();
    let both = |cm: f32| format!("{cm:6.1} cm  {:6.2} in", cm / 2.54);
    let title = |s: &mut String, t: &str| {
        let _ = writeln!(s, "\n{t}\n{}", "-".repeat(t.chars().count()));
    };
    let _ = writeln!(s, "WORK SHEET: {}", st.m.client);
    let mut names: Vec<&str> = b.garments.iter().map(|g| g.name.as_str()).collect();
    if names.is_empty() {
        names.push("Only the avatar");
    }
    let _ = writeln!(s, "{}, {} body", names.join(" + "), base_name(st.m.base));

    title(&mut s, "Client's measurements");
    for f in FIELDS {
        let _ = writeln!(s, "{:20}{}", f.label, both(st.m.get(f.key)));
    }
    let _ = writeln!(s, "{:20}{}", "Body loop", both(b.person.trunk_loop));

    title(&mut s, "Finished girths");
    for r in &b.fit {
        if let Some(g) = r.garment {
            let _ = writeln!(s, "{:20}{}{}", r.name, both(g), r.padded.map_or(String::new(), |p| format!("   over padding of {p:.1} cm")));
        }
    }
    if st.top.style.is_suit() {
        if st.suit.reduction > 0.0 {
            let _ = writeln!(s, "\nStretch fabric: cut every piece {:.0} % smaller across the stretch.", st.suit.reduction);
        }
        let suit = st.padded_suit();
        let mut p = suit.foam();
        let legs = suit.leg_pads(&b.person.body);
        if Pads::FIELDS.iter().any(|f| *(f.get)(&mut p) > 0.05) || legs.thigh.is_some() || legs.calf.is_some() {
            title(&mut s, &format!("Padding, about {:.0} liters", b.litres));
            for f in &Pads::FIELDS {
                let t = *(f.get)(&mut p);
                if t > 0.05 {
                    let _ = writeln!(s, "{:20}{}  at the fullest point", f.name, both(t));
                }
            }
            if p.chest > 0.05 {
                let _ = writeln!(s, "{:20}{}", "Chest shape", st.suit.chest.label());
            }
            if st.suit.digi && legs.thigh.is_some() {
                let _ = writeln!(s, "Digitigrade thighs, leaning forward over the knee");
            }
            if st.suit.digi && legs.calf.is_some() {
                let _ = writeln!(s, "Digitigrade calves  {:.0} % backward, hock {} above the floor", st.suit.digi_calf * 100.0, both(legs.hock).trim());
            }
        }
    }
    if !b.padding.solids.is_empty() && st.suit.filling.make == Make::Print {
        title(&mut s, "Filling: parts to print");
        for c in &b.padding.solids {
            let _ = writeln!(s, "{:26}{:5.1} liters   {:3.0} x {:3.0} x {:3.0} cm   thickest {:4.1} cm", c.name, c.litres, c.size.x, c.size.z, c.size.y, c.thick);
        }
    }
    for (c, sew, what, how) in [
        (&b.padding.foam, false, format!("Filling: pieces to cut from foam {} cm thick", st.suit.filling.sheet), "Filling: how to glue the foam"),
        (&b.padding.liner, true, "Liner: pieces to cut from thin, stretchy fabric".into(), "Liner: how to sew it"),
    ] {
        let (Some(g), Some(flats)) = (c.garments.first(), c.flats.first()) else { continue };
        title(&mut s, &what);
        for (p, f) in g.panels.iter().zip(flats) {
            let size = f.as_ref().map_or_else(|| p.flat_size(), |f| f.size);
            let _ = writeln!(s, "piece  {:42}{:3.0} x {:3.0} cm", p.name, size.0, size.1);
        }
        for y in &c.yardage {
            let _ = writeln!(s, "{:20}{:5.2} m   {:5.2} yd   {}", y.name, y.metres, y.metres / 0.9144, if sew { "with 1 cm seam allowance, off a roll 150 cm wide" } else { "off a sheet 150 cm wide" });
        }
        title(&mut s, how);
        let _ = writeln!(s, "Edges with the same letter belong together, mark on mark: A1 on A1, A2 on A2.");
        for (part, steps) in c.assembly.steps(g, sew, |cm| format!("{cm:.0} cm")) {
            let _ = writeln!(s, "\n{part}");
            for t in steps {
                let _ = writeln!(s, "   {t}");
            }
        }
    }
    if !b.padding.shells.is_empty() {
        title(&mut s, "Liner: thin shells to print");
        for c in &b.padding.shells {
            let _ = writeln!(s, "{:26}{:3.0} x {:3.0} x {:3.0} cm", c.name, c.size.x, c.size.z, c.size.y);
        }
    }
    if st.tail.style != TailStyle::None {
        let t = &st.tail;
        title(&mut s, &format!("Tail: {}", t.style.label()));
        let _ = writeln!(s, "{:20}{}", "Length", both(t.length));
        let _ = writeln!(s, "{:20}{}", "Girth at the base", both(t.base_girth));
        if t.style == TailStyle::Shark {
            let _ = writeln!(s, "{:20}{}", "Fin height", both(t.fin));
        } else {
            let _ = writeln!(s, "{:20}{}", "Girth, fullest", both(t.girth));
        }
        let _ = writeln!(s, "{}", if st.tail_sewn_in() { "Sewn into the suit" } else { "Worn on a belt" });
        if t.empty {
            let _ = writeln!(s, "No mold or foam: stuff it with pillow filling{}", if st.tail_sewn_in() { ". Close the base with a round of lining, so that the filling stays in the tail" } else { "" });
        }
        if !st.tail_sewn_in() && t.cap {
            let _ = writeln!(s, "Cap and belt loops: strong canvas or webbing, no pile");
            if let Some(((wide, long), at)) = belt_loops(t) {
                let _ = writeln!(s, "{:20}for a belt of {}; sew the ends down 1.5 cm, halfway up the cap", format!("{} x {wide:.1} x {long:.1} cm", at.len()), both(t.belt_width).trim());
                for x in at.iter().filter(|x| **x > 0.01) {
                    let _ = writeln!(s, "{:20}{}  left and right of the middle", "Loops sit", both(*x));
                }
            }
        }
    }
    paw_sheet(&mut s, b);
    if b.garments.is_empty() {
        return s;
    }
    title(&mut s, "Fabric, from a roll 150 cm (59 in) wide");
    for y in b.yardage.iter().chain(&b.padding.liner.yardage) {
        let _ = writeln!(s, "{:20}{:5.2} m   {:5.2} yd   #{}{}", y.name, y.metres, y.metres / 0.9144, hex(y.color), if y.sheet > 0.0 { format!("   foam, {:.1} cm thick", y.sheet) } else if y.pile > 0.0 { format!("   pile {:.1} cm", y.pile) } else { String::new() });
    }
    let _ = writeln!(s, "Packed with 1 cm seam allowance, the pile all one way. Buy some extra for the head and mistakes.");
    for (gi, g) in b.garments.iter().enumerate() {
        title(&mut s, &format!("{}: pieces and seams", g.name));
        for (pi, p) in g.panels.iter().enumerate() {
            let size = b.flats[gi][pi].as_ref().map_or_else(|| p.flat_size(), |f| f.size);
            let _ = writeln!(s, "piece  {:22}{:3.0} x {:3.0} cm   {}", p.name, size.0, size.1, g.fabrics[p.fabric].name);
        }
        for sm in &g.seams {
            let _ = writeln!(s, "seam   {:22}{}   {} to {}", sm.name, both(seam_len(g, sm)), g.panels[sm.a.panel].name, g.panels[sm.b.panel].name);
        }
    }
    s
}
