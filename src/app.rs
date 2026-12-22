//! The window: Blender-style top bar, tool shelf (T), sidebar (N), a 3D viewport for cutting
//! seams and a real-space pattern editor showing the pieces on the fabric.

mod editors;

use crate::io;
use crate::mesh::{self, Mesh, Sample, Unit};
use crate::pattern::{self, Canvas, CanvasKind, Fabric, FabricSettings, Join, Mark, Orient, SeamChain};
use crate::unfold::{self, FlatParams, Island, V2};
use crate::view3d::Camera;
use egui::{Color32, Key, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::{BinaryHeap, HashMap};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
enum Shade3 {
    Solid,
    Pieces,
    Stretch,
}
#[derive(Clone, Copy, PartialEq)]
enum Shade2 {
    Pieces,
    Stretch,
}
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    SeamBrush,
}
#[derive(Clone, Copy, PartialEq)]
enum SelMode {
    Edge,
    Piece,
}
#[derive(Clone, Copy, PartialEq)]
enum Area {
    View3D,
    Pattern,
    Other,
}
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Unfold,
    Fabric,
    Pieces,
    Geo,
    View,
}
#[derive(Clone, Copy, PartialEq)]
enum PopupKind {
    Unwrap,
    Seam,
}

enum Modal {
    Grab { start: Pos2, orig: Vec<(usize, V2)> },
    Rotate { center: V2, start: f64, orig: Vec<(usize, f64, V2)> },
}

#[derive(Clone)]
struct Snapshot {
    seams: Vec<bool>,
    islands: Vec<Island>,
    unfolded: bool,
    fabrics: Vec<Fabric>,
    /// the model and its lower subdivision levels, when the step changed the model
    geo: Option<Box<(Mesh, Vec<(Mesh, HashMap<(usize, usize), usize>)>)>>,
}

/// How many steps Ctrl Z can go back.
const UNDO_STEPS: usize = 300;

enum Drag3 {
    None,
    Orbit,
    Pan,
    Zoom,
    Box(Pos2),
    Paint { clear: bool, last: Option<usize> },
    Gizmo,
}

enum Drag2 {
    None,
    Pan,
    Move { start: Pos2, orig: Vec<(usize, V2)> },
    /// moving paper copies (piece, copy offset at the start)
    MoveCopy { start: Pos2, orig: Vec<(usize, V2)> },
    Box(Pos2),
}

// Blender-like theme colours
const C_BG: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);
const C_HEADER: Color32 = Color32::from_rgb(0x28, 0x28, 0x28);
const C_VIEW_TOP: Color32 = Color32::from_rgb(0x45, 0x45, 0x45);
const C_VIEW_BOT: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2b);
const C_SEL: Color32 = Color32::from_rgb(0xff, 0xa0, 0x00);
const C_SEAM: Color32 = Color32::from_rgb(0xff, 0x30, 0x20);
const C_ACCENT: Color32 = Color32::from_rgb(0xf2, 0x60, 0x0c);
const C_BLUE: Color32 = Color32::from_rgb(0x47, 0x72, 0xb3);
const C_WARN: Color32 = Color32::from_rgb(0xff, 0x40, 0x40);

/// Colour palette offered in the Pieces tab.
const PALETTE: [[u8; 3]; 16] = [
    [0xe5, 0x73, 0x73],
    [0xf0, 0x9a, 0x5a],
    [0xf2, 0xc9, 0x4c],
    [0xb5, 0xd3, 0x6b],
    [0x6c, 0xc0, 0x8a],
    [0x4d, 0xb6, 0xac],
    [0x5f, 0xb0, 0xe0],
    [0x6f, 0x8f, 0xe8],
    [0x9a, 0x7f, 0xe0],
    [0xc9, 0x7f, 0xd8],
    [0xe8, 0x84, 0xb4],
    [0xd8, 0xc8, 0xa8],
    [0x9e, 0x8a, 0x70],
    [0xf2, 0xf2, 0xf2],
    [0x9a, 0x9a, 0x9a],
    [0x4a, 0x4a, 0x4a],
];

pub struct Shot {
    pub path: std::path::PathBuf,
    pub frames: u32,
    pub requested: bool,
    pub image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    pub done: bool,
}

pub struct App {
    mesh: Mesh,
    seams: Vec<bool>,
    sel: Vec<bool>,
    active_edge: Option<usize>,
    islands: Vec<Island>,
    isl_sel: Vec<bool>,
    tri_island: Vec<(usize, usize)>,
    chains: Vec<SeamChain>,
    marks: Vec<Mark>,
    overlaps: Vec<(usize, usize)>,
    outside: Vec<usize>,
    unfolded: bool,
    dirty: bool,
    live_unwrap: bool,
    cam: Camera,
    uv_center: V2,
    uv_zoom: f64,
    uv_rect: Rect,
    model_unit: Unit,
    unit: Unit,
    fabric: FabricSettings,
    flat: FlatParams,
    auto_angle: f64,
    shade3: Shade3,
    shade2: Shade2,
    show_labels: bool,
    show_allowance: bool,
    show_grid: bool,
    show_wire2d: bool,
    show_grain3d: bool,
    show_letters3d: bool,
    emulate_mmb: bool,
    tool: Tool,
    sel_mode: SelMode,
    sym_on: bool,
    sym_axis: usize,
    sym_map: Vec<Option<usize>>,
    show_tools: bool,
    show_sidebar: bool,
    tab: Tab,
    split: f32,
    maximized: Option<Area>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    message: String,
    modal: Option<Modal>,
    popup: Option<(PopupKind, Pos2)>,
    rename: Option<(usize, String, bool)>,
    color_pick: Option<Vec<usize>>,
    dir_pick: Option<(Vec<usize>, bool)>,
    fabrics: Vec<Fabric>,
    fab_open: Option<usize>,
    path_preview: Option<(usize, usize, Vec<usize>)>,
    path_color: Color32,
    hover_twin: Option<usize>,
    canvases: Vec<Canvas>,
    sheets: Vec<Vec<(usize, usize)>>,
    joins: Vec<Join>,
    /// paper copy sheets above roll fabrics that are also printed
    previews: Vec<Option<Canvas>>,
    copy_sheets: Vec<Vec<(usize, usize)>>,
    copy_bad: Vec<usize>,
    /// lower subdivision levels (mesh, edge point of each old edge), last = one level down
    subd_stack: Vec<(Mesh, HashMap<(usize, usize), usize>)>,
    subd_smooth: bool,
    /// target bounding box size of the model (cm) and whether the sides keep their ratio
    scale_target: [f64; 3],
    scale_lock: bool,
    show_side_len: bool,
    show_bbox: bool,
    fab_undo_open: bool,
    /// tool and selection mode at the end of the last frame
    prev_mode: (Tool, SelMode),
    logo: Option<egui::TextureHandle>,
    drag3: Drag3,
    drag2: Drag2,
    hover_edge: Option<usize>,
    hover_piece: Option<usize>,
    hover_area: Area,
    fabric_len: f64,
    frame_uv_pending: bool,
    project_path: Option<std::path::PathBuf>,
    pub shot: Option<Shot>,
}

fn auto_color(i: usize) -> Color32 {
    let h = (i as f32 * 0.618_034 + 0.08).fract();
    Color32::from(egui::ecolor::Hsva::new(h, 0.42, 0.78, 1.0))
}

fn piece_color_of(i: usize, isl: &Island) -> Color32 {
    match isl.color {
        Some(c) => Color32::from_rgb(c[0], c[1], c[2]),
        None => auto_color(i),
    }
}

fn shade(c: Color32, k: f32) -> Color32 {
    Color32::from_rgb(
        (c.r() as f32 * k).min(255.0) as u8,
        (c.g() as f32 * k).min(255.0) as u8,
        (c.b() as f32 * k).min(255.0) as u8,
    )
}

fn push_line(m: &mut egui::Mesh, a: Pos2, b: Pos2, w: f32, c: Color32) {
    let d = b - a;
    let l = d.length();
    if l < 0.01 {
        return;
    }
    let n = Vec2::new(-d.y, d.x) / l * (w * 0.5);
    let i = m.vertices.len() as u32;
    m.colored_vertex(a + n, c);
    m.colored_vertex(b + n, c);
    m.colored_vertex(b - n, c);
    m.colored_vertex(a - n, c);
    m.add_triangle(i, i + 1, i + 2);
    m.add_triangle(i, i + 2, i + 3);
}

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

#[derive(PartialEq)]
struct HeapItem(f64, usize);
impl Eq for HeapItem {}
impl PartialOrd for HeapItem {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for HeapItem {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal)
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shot: Option<Shot>) -> Self {
        setup_style(&cc.egui_ctx);
        // optional: --sample beanie|tote|sleeve|pillow [--auto-seams]
        let args: Vec<String> = std::env::args().collect();
        let which = args
            .iter()
            .position(|a| a == "--sample")
            .and_then(|i| args.get(i + 1))
            .map(|s| match s.as_str() {
                "tote" => Sample::ToteBag,
                "sleeve" => Sample::Sleeve,
                "pillow" => Sample::Pillow,
                _ => Sample::Beanie,
            });
        let auto = args.iter().any(|a| a == "--auto-seams");
        // the app opens empty; samples only on request
        let (mesh, mut seam_list) = match which {
            Some(w) => mesh::sample(w),
            None => (Mesh::build("No model", Vec::new(), Vec::new()), Vec::new()),
        };
        if auto {
            let mut s = vec![false; mesh.edges.len()];
            unfold::auto_seams_by_angle(&mesh, &mut s, 60.0);
            seam_list.extend((0..s.len()).filter(|&e| s[e]));
        }
        let mut app = App {
            seams: vec![false; mesh.edges.len()],
            sel: vec![false; mesh.edges.len()],
            mesh,
            active_edge: None,
            islands: Vec::new(),
            isl_sel: Vec::new(),
            tri_island: Vec::new(),
            chains: Vec::new(),
            marks: Vec::new(),
            overlaps: Vec::new(),
            outside: Vec::new(),
            unfolded: false,
            dirty: false,
            live_unwrap: true,
            cam: Camera::default(),
            uv_center: [75.0, -40.0],
            uv_zoom: 4.0,
            uv_rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)),
            model_unit: Unit::Cm,
            unit: Unit::Cm,
            fabric: FabricSettings { width: 150.0, margin: 1.0, allowance: 1.0, gap: 1.0, orient: Orient::KeepGrain, length: None },
            flat: FlatParams { iterations: 20, mix: 1.0 },
            auto_angle: 60.0,
            shade3: Shade3::Pieces,
            shade2: Shade2::Pieces,
            show_labels: true,
            show_allowance: true,
            show_grid: true,
            show_wire2d: false,
            show_grain3d: true,
            show_letters3d: true,
            emulate_mmb: false,
            tool: Tool::Select,
            sel_mode: SelMode::Edge,
            sym_on: false,
            sym_axis: 0,
            sym_map: Vec::new(),
            show_tools: true,
            show_sidebar: true,
            tab: Tab::Pieces,
            split: 0.5,
            maximized: None,
            undo: Vec::new(),
            redo: Vec::new(),
            message: String::new(),
            modal: None,
            popup: None,
            rename: None,
            color_pick: None,
            dir_pick: None,
            fabrics: vec![Fabric::new("Main fabric", PALETTE[11], 1.0)],
            fab_open: None,
            path_preview: None,
            path_color: Color32::from_rgb(0x2a, 0x9d, 0xff),
            hover_twin: None,
            canvases: Vec::new(),
            sheets: Vec::new(),
            joins: Vec::new(),
            previews: Vec::new(),
            copy_sheets: Vec::new(),
            copy_bad: Vec::new(),
            subd_stack: Vec::new(),
            subd_smooth: true,
            scale_target: [0.0; 3],
            scale_lock: true,
            show_side_len: false,
            show_bbox: false,
            fab_undo_open: false,
            prev_mode: (Tool::Select, SelMode::Edge),
            logo: None,
            drag3: Drag3::None,
            drag2: Drag2::None,
            hover_edge: None,
            hover_piece: None,
            hover_area: Area::Other,
            fabric_len: 0.0,
            frame_uv_pending: true,
            project_path: None,
            shot,
        };
        app.set_mesh_seams(seam_list);
        let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        if let Some(p) = arg("--open") {
            app.open_path(std::path::Path::new(&p));
        }
        if let Some(p) = arg("--save-project") {
            app.project_path = Some(p.into());
            app.save_project(false);
        }
        if let Some(t) = arg("--tab") {
            app.tab = match t.as_str() {
                "fabric" => Tab::Fabric,
                "view" => Tab::View,
                "unfold" => Tab::Unfold,
                "geo" => Tab::Geo,
                _ => Tab::Pieces,
            };
        }
        if args.iter().any(|a| a == "--demo-fabrics") {
            app.fabrics.push(Fabric::new("Contrast", PALETTE[6], 1.5));
            if args.iter().any(|a| a == "--demo-paper") {
                app.fabrics[1].kind = CanvasKind::Paper;
            }
            if args.iter().any(|a| a == "--demo-topaper") {
                app.fabrics[0].to_paper = true;
                app.fabrics[0].auto_flip = true;
            }
            let n = app.islands.len();
            for i in (0..n).step_by(2) {
                app.islands[i].fabric = 1;
            }
            app.fab_open = Some(if app.fabrics[0].to_paper { 0 } else { 1 });
            app.repack_all();
        }
        if args.iter().any(|a| a == "--subdivide") {
            app.subdivide();
        }
        if args.iter().any(|a| a == "--measures") {
            app.show_side_len = true;
            app.show_bbox = true;
        }
        if args.iter().any(|a| a == "--f3") {
            app.color_pick = Some(vec![0]);
        }
        if args.iter().any(|a| a == "--f4") {
            app.dir_pick = Some((vec![0], false));
        }
        if args.iter().any(|a| a == "--mirror-seams") {
            app.mirror_all_seams();
        }
        if args.iter().any(|a| a == "--pieces-mode") {
            app.sel_mode = SelMode::Piece;
            if let Some(s) = app.isl_sel.first_mut() {
                *s = true;
            }
        }
        app
    }

    // ------------------------------------------------------------ model & state

    fn set_mesh(&mut self, mesh: Mesh, seam_list: Vec<usize>) {
        self.mesh = mesh;
        self.subd_stack.clear();
        self.undo.clear();
        self.redo.clear();
        self.project_path = None;
        self.set_mesh_seams(seam_list);
    }

    fn set_mesh_seams(&mut self, seam_list: Vec<usize>) {
        let ne = self.mesh.edges.len();
        self.seams = vec![false; ne];
        for e in seam_list {
            self.seams[e] = true;
        }
        self.sel = vec![false; ne];
        self.active_edge = None;
        self.islands.clear();
        self.isl_sel.clear();
        self.tri_island = vec![(usize::MAX, 0); self.mesh.tris.len()];
        self.chains.clear();
        self.marks.clear();
        self.unfolded = false;
        self.sym_map.clear();
        if self.sym_on {
            self.sym_map = mesh::mirror_map(&self.mesh, self.sym_axis);
        }
        let (lo, hi) = self.mesh.bounds();
        if self.mesh.pos.is_empty() {
            self.cam.frame([-30.0, -30.0, 0.0], [30.0, 30.0, 40.0]);
        } else {
            self.cam.frame(lo, hi);
        }
        self.scale_target = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let has_open = (0..ne).any(|e| self.mesh.edge_tris[e].len() == 1);
        let has_seams = self.seams.iter().any(|&s| s);
        if self.mesh.polys.is_empty() {
            self.message = "Open a model to start: File ▸ Open (OBJ, STL, FBX or a saved project), or drop a file on the window".into();
            self.fabric_len = 0.0;
            self.after_islands_changed();
        } else if has_seams || has_open {
            self.unwrap_all(false);
        } else {
            self.message = format!(
                "{} is closed with no seams yet: cut seams (Seam tool, Ctrl E) or Seams ▸ Auto seams, then U ▸ Unwrap",
                self.mesh.name
            );
            self.fabric_len = 0.0;
            self.after_islands_changed();
        }
        self.frame_uv_pending = true;
    }

    /// Swap in a changed model (subdivided, unsubdivided or scaled) keeping the seams given,
    /// and each piece's name, fabric, direction and flip. `parent[p]` = a polygon of the old
    /// model that new polygon p came from (or went into).
    fn replace_mesh(&mut self, mesh: Mesh, seams: Vec<bool>, parent: Vec<usize>) {
        let old = std::mem::replace(&mut self.mesh, mesh);
        let mut poly_isl = vec![usize::MAX; old.polys.len()];
        for (ii, isl) in self.islands.iter().enumerate() {
            for &t in &isl.tris {
                if let Some(&p) = old.tri_poly.get(t) {
                    poly_isl[p] = ii;
                }
            }
        }
        for isl in self.islands.iter_mut() {
            isl.tris.clear();
            isl.uv.clear();
        }
        for (t, &np) in self.mesh.tri_poly.iter().enumerate() {
            if let Some(&ii) = parent.get(np).and_then(|&op| poly_isl.get(op)) {
                if ii != usize::MAX {
                    self.islands[ii].tris.push(t);
                }
            }
        }
        self.islands.retain(|i| !i.tris.is_empty());
        let ne = self.mesh.edges.len();
        self.seams = seams;
        self.seams.resize(ne, false);
        self.sel = vec![false; ne];
        self.active_edge = None;
        self.hover_edge = None;
        self.hover_twin = None;
        self.path_preview = None;
        self.sym_map.clear();
        let (lo, hi) = self.mesh.bounds();
        self.scale_target = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        if self.unfolded {
            self.unwrap_all_ex(false, true);
        } else {
            self.islands.clear();
            self.isl_sel.clear();
            self.after_islands_changed();
            self.chains = pattern::seam_chains(&self.mesh, &self.seams);
        }
    }

    fn subdivide(&mut self) {
        if self.mesh.polys.is_empty() {
            self.message = "Open a model first".into();
            return;
        }
        if self.mesh.polys.len() > 150_000 {
            self.message = "The model is already very dense: subdividing again would make it too heavy".into();
            return;
        }
        let (new, ep) = self.mesh.subdivide(self.subd_smooth);
        // each old seam becomes its two halves
        let mut seams = vec![false; new.edges.len()];
        for e in 0..self.mesh.edges.len() {
            if !(self.seams[e] && self.mesh.edge_real[e]) {
                continue;
            }
            let [a, b] = self.mesh.edges[e];
            if let Some(&m) = ep.get(&(a.min(b), a.max(b))) {
                for (x, y) in [(a, m), (m, b)] {
                    if let Some(id) = new.edge_id(x, y) {
                        seams[id] = true;
                    }
                }
            }
        }
        let parent: Vec<usize> = self.mesh.polys.iter().enumerate().flat_map(|(pi, p)| std::iter::repeat(pi).take(p.len())).collect();
        let s = self.snapshot_geo();
        self.push_snapshot(s);
        self.subd_stack.push((self.mesh.clone(), ep));
        self.replace_mesh(new, seams, parent);
        self.message = format!("Subdivided ({}) · {} faces · seams kept", if self.subd_smooth { "smooth" } else { "simple" }, self.mesh.polys.len());
    }

    fn unsubdivide(&mut self) {
        let before = self.snapshot_geo();
        let Some((low, ep)) = self.subd_stack.pop() else {
            self.message = "Nothing to go back to: unsubdivide returns to levels made with Subdivide".into();
            return;
        };
        // a lower edge is a seam when either of its halves was cut
        let mut seams = vec![false; low.edges.len()];
        for e in 0..low.edges.len() {
            if !low.edge_real[e] {
                continue;
            }
            let [a, b] = low.edges[e];
            if let Some(&m) = ep.get(&(a.min(b), a.max(b))) {
                seams[e] = [(a, m), (m, b)].iter().any(|&(x, y)| self.mesh.edge_id(x, y).map(|id| self.seams[id]).unwrap_or(false));
            }
        }
        self.push_snapshot(before);
        let mut start = 0;
        let parent: Vec<usize> = low
            .polys
            .iter()
            .map(|p| {
                let s = start;
                start += p.len();
                s
            })
            .collect();
        self.replace_mesh(low, seams, parent);
        self.message = format!("Back one level · {} faces · seams kept", self.mesh.polys.len());
    }

    /// Scale the model so its bounding box gets the target size.
    fn apply_scale(&mut self) {
        if self.mesh.pos.is_empty() {
            return;
        }
        let (lo, hi) = self.mesh.bounds();
        let c = mesh::scale(mesh::add(lo, hi), 0.5);
        let mut s = [1.0; 3];
        for k in 0..3 {
            let cur = hi[k] - lo[k];
            if cur > 1e-9 && self.scale_target[k] > 1e-9 {
                s[k] = self.scale_target[k] / cur;
            }
        }
        if s.iter().all(|v| (v - 1.0).abs() < 1e-9) {
            return;
        }
        let before = self.snapshot_geo();
        self.push_snapshot(before);
        let new = self.mesh.scaled(s, c);
        for (m, _) in self.subd_stack.iter_mut() {
            *m = m.scaled(s, c);
        }
        let seams = self.seams.clone();
        let parent: Vec<usize> = (0..self.mesh.polys.len()).collect();
        self.replace_mesh(new, seams, parent);
        let (lo, hi) = self.mesh.bounds();
        self.cam.frame(lo, hi);
        self.message = format!("Model is now {} × {} × {}", self.fmt_len(hi[0] - lo[0]), self.fmt_len(hi[1] - lo[1]), self.fmt_len(hi[2] - lo[2]));
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { seams: self.seams.clone(), islands: self.islands.clone(), unfolded: self.unfolded, fabrics: self.fabrics.clone(), geo: None }
    }

    /// A snapshot that also keeps the model itself (before subdividing or scaling).
    fn snapshot_geo(&self) -> Snapshot {
        let mut s = self.snapshot();
        s.geo = Some(Box::new((self.mesh.clone(), self.subd_stack.clone())));
        s
    }

    fn push_undo(&mut self) {
        let s = self.snapshot();
        self.push_snapshot(s);
    }

    fn push_snapshot(&mut self, s: Snapshot) {
        self.undo.push(s);
        if self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn restore(&mut self, s: Snapshot) {
        if let Some(g) = s.geo {
            let (m, stack) = *g;
            self.mesh = m;
            self.subd_stack = stack;
            let ne = self.mesh.edges.len();
            self.sel = vec![false; ne];
            self.active_edge = None;
            self.hover_edge = None;
            self.hover_twin = None;
            self.path_preview = None;
            self.sym_map.clear();
            let (lo, hi) = self.mesh.bounds();
            self.scale_target = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        }
        if s.seams.len() == self.mesh.edges.len() {
            self.seams = s.seams;
        }
        self.islands = s.islands;
        self.unfolded = s.unfolded;
        if !s.fabrics.is_empty() {
            self.fabrics = s.fabrics;
        }
        self.isl_sel = vec![false; self.islands.len()];
        self.after_islands_changed();
    }

    fn do_undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let cur = if s.geo.is_some() { self.snapshot_geo() } else { self.snapshot() };
            self.redo.push(cur);
            self.restore(s);
            self.message = format!("Undo ({} more)", self.undo.len());
        }
    }

    fn do_redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let cur = if s.geo.is_some() { self.snapshot_geo() } else { self.snapshot() };
            self.undo.push(cur);
            self.restore(s);
            self.message = "Redo".into();
        }
    }

    /// Copy each piece's fabric colour and seam allowance onto the piece.
    fn sync_fabrics(&mut self) {
        if self.fabrics.is_empty() {
            self.fabrics.push(Fabric::new("Main fabric", PALETTE[11], self.fabric.allowance));
        }
        let n = self.fabrics.len();
        for isl in self.islands.iter_mut() {
            if isl.fabric >= n {
                isl.fabric = 0;
            }
            let fb = &self.fabrics[isl.fabric];
            isl.color = Some(fb.color);
            isl.allow = Some(fb.allowance);
        }
    }

    fn after_islands_changed(&mut self) {
        self.sync_fabrics();
        self.tri_island = vec![(usize::MAX, 0); self.mesh.tris.len()];
        for (ii, isl) in self.islands.iter().enumerate() {
            for (lt, &t) in isl.tris.iter().enumerate() {
                self.tri_island[t] = (ii, lt);
            }
        }
        if self.isl_sel.len() != self.islands.len() {
            self.isl_sel = vec![false; self.islands.len()];
        }
        self.chains = pattern::seam_chains(&self.mesh, &self.seams);
        self.marks = pattern::seam_marks(&self.islands, &self.chains);
        self.refresh_canvases();
        let (o, out) = pattern::check_layout(&self.islands, &self.fabric, &self.canvases);
        self.overlaps = o;
        self.outside = out;
        self.dirty = false;
    }

    /// Unwrap every piece. `keep` keeps pieces whose faces did not change exactly where they
    /// are (live unwrap after a cut), and only lays the new pieces out.
    fn unwrap_all_ex(&mut self, undo: bool, keep: bool) {
        if undo {
            self.push_undo();
        }
        let added = unfold::ensure_flat_pieces(&self.mesh, &mut self.seams);
        let old = std::mem::take(&mut self.islands);
        let mut old_of_tri = vec![usize::MAX; self.mesh.tris.len()];
        for (oi, isl) in old.iter().enumerate() {
            for &t in &isl.tris {
                old_of_tri[t] = oi;
            }
        }
        let mut islands = unfold::build_islands(&self.mesh, &self.seams);
        let mut kept = vec![false; islands.len()];
        let mut matched = vec![false; islands.len()];
        let mut name_taken = vec![false; old.len()];
        // largest pieces first claim the old names
        let mut order: Vec<usize> = (0..islands.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(islands[i].tris.len()));
        for &ni in &order {
            let mut count: HashMap<usize, usize> = HashMap::new();
            for &t in &islands[ni].tris {
                let o = old_of_tri[t];
                if o != usize::MAX {
                    *count.entry(o).or_default() += 1;
                }
            }
            let Some((&oi, &n)) = count.iter().max_by_key(|(_, &n)| n) else { continue };
            if n * 2 < islands[ni].tris.len() {
                continue;
            }
            let o = &old[oi];
            let same = keep && n == islands[ni].tris.len() && n == o.tris.len() && o.uv.len() == islands[ni].uv.len();
            let isl = &mut islands[ni];
            isl.fabric = o.fabric;
            isl.dir = o.dir;
            if !name_taken[oi] {
                isl.name = o.name.clone();
                name_taken[oi] = true;
            }
            if same && o.tris == isl.tris {
                isl.uv = o.uv.clone();
                isl.angle = o.angle;
                isl.offset = o.offset;
                isl.mirror = o.mirror;
                isl.stretch = o.stretch.clone();
                isl.paper = o.paper;
                kept[ni] = true;
            } else {
                // a piece keeps the side it was flipped to
                isl.mirror = o.mirror;
            }
            matched[ni] = true;
        }
        for (i, isl) in islands.iter_mut().enumerate() {
            if !matched[i] {
                // a brand new piece: flipped if its fabric asks for it
                isl.mirror = self.fabrics.get(isl.fabric).map(|f| f.auto_flip).unwrap_or(false);
            }
            if !kept[i] {
                unfold::flatten(&self.mesh, isl, &self.flat);
            }
        }
        self.islands = islands;
        self.isl_sel = vec![false; self.islands.len()];
        let fresh: Vec<bool> = kept.iter().map(|k| !k).collect();
        let any_kept = kept.iter().any(|&k| k);
        self.sync_fabrics();
        self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, if keep && any_kept { Some(&fresh) } else { None });
        self.unfolded = true;
        self.after_islands_changed();
        let worst = self.worst_stretch();
        self.message = format!(
            "Unwrapped {} piece{} · fabric needed {} · largest length change {:.1}%{}",
            self.islands.len(),
            if self.islands.len() == 1 { "" } else { "s" },
            self.fabric_size_text(),
            worst * 100.0,
            if added > 0 { format!(" · added {added} seam edges so every piece lies flat") } else { String::new() }
        );
    }

    fn unwrap_all(&mut self, undo: bool) {
        self.unwrap_all_ex(undo, false);
    }

    fn optimize_all(&mut self) {
        if !self.unfolded {
            self.unwrap_all(true);
            return;
        }
        self.push_undo();
        let ids: Vec<usize> = if self.isl_sel.iter().any(|&s| s) {
            (0..self.islands.len()).filter(|&i| self.isl_sel[i]).collect()
        } else {
            (0..self.islands.len()).collect()
        };
        for i in ids {
            let (lo, hi) = self.islands[i].bbox_world();
            let c0 = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
            unfold::optimize(&self.mesh, &mut self.islands[i], self.flat.iterations.max(1));
            let (lo, hi) = self.islands[i].bbox_world();
            self.islands[i].offset[0] += c0[0] - (lo[0] + hi[0]) * 0.5;
            self.islands[i].offset[1] += c0[1] - (lo[1] + hi[1]) * 0.5;
        }
        self.after_islands_changed();
        self.message = format!("Optimized · largest length change {:.1}%", self.worst_stretch() * 100.0);
    }

    fn pack_all(&mut self) {
        if !self.unfolded {
            return;
        }
        self.push_undo();
        let only = if self.isl_sel.iter().any(|&s| s) && !self.isl_sel.iter().all(|&s| s) {
            Some(self.isl_sel.clone())
        } else {
            None
        };
        self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, only.as_deref());
        self.after_islands_changed();
        self.message = format!("Packed · fabric needed {}", self.fabric_size_text());
    }

    fn worst_stretch(&self) -> f64 {
        self.islands.iter().flat_map(|i| i.stretch.iter()).map(|&s| (s - 1.0).abs()).fold(0.0, f64::max)
    }

    fn ensure_sym_map(&mut self) {
        if self.sym_map.len() != self.mesh.pos.len() {
            self.sym_map = mesh::mirror_map(&self.mesh, self.sym_axis);
        }
    }

    /// The edge on the other side of the mirror plane (None when it has no twin or is on the plane).
    fn mirror_edge(&self, e: usize) -> Option<usize> {
        let [a, b] = self.mesh.edges[e];
        let (ma, mb) = (self.sym_map.get(a).copied().flatten()?, self.sym_map.get(b).copied().flatten()?);
        let me = self.mesh.edge_id(ma, mb)?;
        if me == e || !self.mesh.edge_real[me] {
            None
        } else {
            Some(me)
        }
    }

    /// Set a seam, and its mirror twin when symmetry is on.
    fn set_seam(&mut self, e: usize, on: bool) {
        if !self.mesh.edge_real[e] {
            return;
        }
        self.seams[e] = on;
        if self.sym_on {
            if self.sym_map.len() != self.mesh.pos.len() {
                self.sym_map = mesh::mirror_map(&self.mesh, self.sym_axis);
            }
            let [a, b] = self.mesh.edges[e];
            if let (Some(ma), Some(mb)) = (self.sym_map[a], self.sym_map[b]) {
                if let Some(me) = self.mesh.edge_id(ma, mb) {
                    if self.mesh.edge_real[me] {
                        self.seams[me] = on;
                    }
                }
            }
        }
    }

    fn mirror_all_seams(&mut self) {
        self.push_undo();
        self.sym_map = mesh::mirror_map(&self.mesh, self.sym_axis);
        let was = self.sym_on;
        self.sym_on = true;
        let list: Vec<usize> = (0..self.seams.len()).filter(|&e| self.seams[e]).collect();
        for e in list {
            self.set_seam(e, true);
        }
        self.sym_on = was;
        let matched = self.sym_map.iter().filter(|m| m.is_some()).count();
        self.seams_changed();
        self.message = format!("Copied seams to the other side ({}/{} points have a mirror twin) · {}", matched, self.mesh.pos.len(), self.message);
    }

    fn seams_changed(&mut self) {
        self.dirty = true;
        if self.live_unwrap {
            self.unwrap_all_ex(false, true);
        } else {
            self.chains = pattern::seam_chains(&self.mesh, &self.seams);
            self.message = "Seams changed · press U ▸ Unwrap to update the pattern".into();
        }
    }

    fn mark_selected(&mut self, on: bool) {
        let list: Vec<usize> = (0..self.sel.len()).filter(|&e| self.sel[e] && self.mesh.edge_real[e]).collect();
        if list.is_empty() {
            self.message = "Select edges first (click, Alt click for a loop, Ctrl click for a path)".into();
            return;
        }
        self.push_undo();
        let n = list.len();
        for e in list {
            self.set_seam(e, on);
        }
        self.seams_changed();
        if !self.live_unwrap {
            self.message = format!("{} {n} edges · press U ▸ Unwrap", if on { "Marked" } else { "Cleared" });
        }
    }

    fn clear_all_seams(&mut self) {
        self.push_undo();
        self.seams.iter_mut().for_each(|s| *s = false);
        self.islands.clear();
        self.unfolded = false;
        self.after_islands_changed();
        self.message = "All seams cleared".into();
    }

    fn auto_seams(&mut self) {
        self.push_undo();
        let n = unfold::auto_seams_by_angle(&self.mesh, &mut self.seams, self.auto_angle);
        self.seams_changed();
        self.message = format!("Auto seams: {n} edges sharper than {:.0}° · {}", self.auto_angle, self.message);
    }

    fn fmt_len(&self, cm: f64) -> String {
        let v = cm / self.unit.to_cm();
        match self.unit {
            Unit::M => format!("{v:.3} m"),
            Unit::In => format!("{v:.2} in"),
            Unit::Mm => format!("{v:.0} mm"),
            Unit::Cm => format!("{v:.1} cm"),
        }
    }

    /// What each fabric needs: roll size, or number of printer sheets.
    fn fabric_size_text(&self) -> String {
        let parts: Vec<String> = self
            .fabrics
            .iter()
            .enumerate()
            .map(|(k, fb)| self.canvas_text(k, fb))
            .collect();
        parts.join(" · ")
    }

    fn canvas_text(&self, k: usize, fb: &Fabric) -> String {
        match self.canvases.get(k) {
            Some(cv) if cv.tile.is_some() => {
                let n = self.sheets.get(k).map(|s| s.len()).unwrap_or(1);
                format!("{} {} × {}", fb.name, n, fb.paper_name())
            }
            Some(cv) if !fb.force && fb.kind == CanvasKind::Yards => {
                let yd = (cv.length / 91.44 * 100.0).round() / 100.0;
                let w = (cv.width / 2.54 * 10.0).round() / 10.0;
                format!("{} {} yard{} ({} in wide)", fb.name, yd, if (yd - 1.0).abs() < 1e-9 { "" } else { "s" }, w)
            }
            Some(cv) if !fb.force => {
                let m = (cv.length / 100.0 * 100.0).round() / 100.0;
                format!("{} {} m ({} wide)", fb.name, m, self.fmt_len(cv.width))
            }
            Some(cv) => format!("{} {} × {}", fb.name, self.fmt_len(cv.width), self.fmt_len(cv.length)),
            None => fb.name.clone(),
        }
    }

    /// Box around every canvas and paper copy (lo, hi).
    fn layout_bounds(&self) -> (V2, V2) {
        let mut lo = [0.0, -10.0];
        let mut hi = [150.0f64, 0.0f64];
        let mut first = true;
        for c in self.canvases.iter().chain(self.previews.iter().flatten()) {
            let (a, b) = ([c.x0, c.y0 - c.length], [c.x0 + c.width, c.y0]);
            if first {
                lo = a;
                hi = b;
                first = false;
            } else {
                lo = [lo[0].min(a[0]), lo[1].min(a[1])];
                hi = [hi[0].max(b[0]), hi[1].max(b[1])];
            }
        }
        (lo, hi)
    }

    /// Recompute the canvases; a canvas that moved sideways carries its pieces along.
    fn refresh_canvases(&mut self) {
        let new = pattern::canvases(&self.fabrics, &self.fabric, &self.islands);
        for (k, c) in new.iter().enumerate() {
            if let Some(o) = self.canvases.get(k) {
                let dx = c.x0 - o.x0;
                if dx.abs() > 1e-9 {
                    for isl in self.islands.iter_mut().filter(|i| i.fabric == k) {
                        isl.offset[0] += dx;
                        if let Some((_, o)) = isl.paper.as_mut() {
                            o[0] += dx;
                        }
                    }
                }
            }
        }
        self.canvases = new;
        // pieces new to a fabric with a paper copy get their copy laid out
        if self.unfolded {
            for k in 0..self.fabrics.len() {
                if self.fabrics[k].has_preview() && self.islands.iter().any(|i| i.fabric == k && i.paper.is_none()) {
                    pattern::pack_copies(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, k, true);
                }
            }
        }
        self.fabric_len = self.canvases.iter().map(|c| c.length).fold(0.0, f64::max);
        self.refresh_paper();
    }

    /// Canvases the paper copies live on (the copy sheets, else the fabric canvas).
    fn copy_canvases(&self) -> Vec<Canvas> {
        self.canvases
            .iter()
            .enumerate()
            .map(|(k, c)| self.previews.get(k).cloned().flatten().unwrap_or_else(|| c.clone()))
            .collect()
    }

    /// Printer sheets and the join marks of fabrics printed on paper, and of paper copies.
    fn refresh_paper(&mut self) {
        self.sheets = self
            .canvases
            .iter()
            .enumerate()
            .map(|(k, c)| if c.tile.is_some() { pattern::paper_cells(&self.islands, &self.fabric, c, k) } else { Vec::new() })
            .collect();
        self.joins = self
            .canvases
            .iter()
            .enumerate()
            .flat_map(|(k, c)| pattern::paper_joins(&self.islands, &self.fabric, c, k))
            .collect();
        self.previews = pattern::preview_canvases(&self.fabrics, &self.fabric, &self.canvases, &self.islands);
        let copies: Vec<Island> = pattern::copies(&self.islands, &self.fabrics).into_iter().map(|(_, c)| c).collect();
        self.copy_sheets = self
            .previews
            .iter()
            .enumerate()
            .map(|(k, p)| p.as_ref().map(|c| pattern::paper_cells(&copies, &self.fabric, c, k)).unwrap_or_default())
            .collect();
        for (k, p) in self.previews.iter().enumerate() {
            if let Some(c) = p {
                self.joins.extend(pattern::paper_joins(&copies, &self.fabric, c, k));
            }
        }
        // copies that touch each other or leave their sheets
        let all: Vec<Island> = self.islands.iter().map(|i| if self.fabrics.get(i.fabric).map(|f| f.has_preview()).unwrap_or(false) { pattern::copy_of(i).unwrap_or_else(|| i.clone()) } else { i.clone() }).collect();
        self.copy_bad.clear();
        if self.previews.iter().any(|p| p.is_some()) {
            let (ov, out) = pattern::check_layout(&all, &self.fabric, &self.copy_canvases());
            for i in ov.into_iter().flat_map(|(a, b)| [a, b]).chain(out) {
                let has = self.fabrics.get(self.islands[i].fabric).map(|f| f.has_preview()).unwrap_or(false);
                if has && !self.copy_bad.contains(&i) {
                    self.copy_bad.push(i);
                }
            }
        }
    }

    /// Seam letters moved onto the paper copies (same piece index as the original).
    fn copy_marks(&self, copies: &[(usize, Island)]) -> Vec<Mark> {
        let mut out = Vec::new();
        for mk in &self.marks {
            let Some((_, c)) = copies.iter().find(|(i, _)| *i == mk.island) else { continue };
            let isl = &self.islands[mk.island];
            // copy = R(copy angle - angle) (p - offset) + copy offset
            let (s, co) = (c.angle - isl.angle).sin_cos();
            let rot = |v: V2| [co * v[0] - s * v[1], s * v[0] + co * v[1]];
            let d = rot([mk.pos[0] - isl.offset[0], mk.pos[1] - isl.offset[1]]);
            out.push(Mark { island: mk.island, pos: [d[0] + c.offset[0], d[1] + c.offset[1]], normal: rot(mk.normal), label: mk.label.clone() });
        }
        out
    }

    /// Settle paper copies after they were moved by hand.
    fn settle_copies(&mut self, ids: &[usize]) {
        let cvs = self.copy_canvases();
        let mut all: Vec<Island> = self.islands.iter().map(|i| pattern::copy_of(i).filter(|_| self.fabrics.get(i.fabric).map(|f| f.has_preview()).unwrap_or(false)).unwrap_or_else(|| i.clone())).collect();
        for &i in ids {
            if i < all.len() && self.islands[i].paper.is_some() {
                pattern::settle_piece(&mut all, &self.fabric, &cvs, i);
                self.islands[i].paper = Some((all[i].angle, all[i].offset));
            }
        }
        self.after_islands_changed();
    }

    fn piece_label(&self, i: usize) -> String {
        pattern::piece_name(i, &self.islands[i])
    }

    // ------------------------------------------------------------ piece edits

    fn set_piece_dir(&mut self, i: usize, dir: Option<f64>) {
        let dir = dir.map(|d| d.rem_euclid(360.0));
        self.islands[i].dir = dir;
        let angle = match dir {
            Some(d) => Some(d),
            None if self.fabric.orient == Orient::KeepGrain => Some(0.0),
            None => None,
        };
        if let Some(d) = angle {
            pattern::set_angle_in_place(&mut self.islands[i], d.to_radians());
            pattern::settle_piece(&mut self.islands, &self.fabric, &self.canvases, i);
        }
        self.after_islands_changed();
    }

    /// Pieces an F-key acts on: the selection, else the piece under the mouse.
    fn piece_targets(&self) -> Vec<usize> {
        let s = self.selected_pieces();
        if !s.is_empty() {
            s
        } else if let Some(h) = self.hover_piece.filter(|&h| h < self.islands.len()) {
            vec![h]
        } else if self.islands.len() == 1 {
            vec![0]
        } else {
            Vec::new()
        }
    }

    fn start_color_pick(&mut self) {
        let t = self.piece_targets();
        if t.is_empty() {
            self.message = "Select a piece (or point at one) to choose its fabric".into();
        } else {
            self.color_pick = Some(t);
        }
    }

    fn start_dir_pick(&mut self) {
        let t = self.piece_targets();
        if t.is_empty() {
            self.message = "Select a piece (or point at one) to set its direction".into();
        } else {
            self.push_undo();
            self.dir_pick = Some((t, true));
        }
    }

    fn set_pieces_fabric(&mut self, ids: &[usize], k: usize) {
        if k >= self.fabrics.len() {
            return;
        }
        self.push_undo();
        self.sync_fabrics();
        self.refresh_canvases();
        for &i in ids {
            if i < self.islands.len() && self.islands[i].fabric != k {
                self.islands[i].fabric = k;
                // first time on this fabric: flipped if the fabric asks for it, new paper copy
                if self.islands[i].mirror != self.fabrics[k].auto_flip {
                    Self::flip_piece(&mut self.islands[i]);
                }
                self.islands[i].paper = None;
                // its colour and allowance change, and it moves onto that fabric's canvas
                self.sync_fabrics();
                pattern::drop_into_canvas(&mut self.islands, &self.fabric, &self.canvases, i);
            }
        }
        self.settle(ids);
        self.message = format!(
            "{} piece{} now cut from {}",
            ids.len(),
            if ids.len() == 1 { "" } else { "s" },
            self.fabrics[k].name
        );
    }

    /// Keep moved pieces on the fabric and away from other pieces' cut lines.
    fn settle(&mut self, ids: &[usize]) {
        for &i in ids {
            if i < self.islands.len() {
                pattern::settle_piece(&mut self.islands, &self.fabric, &self.canvases, i);
            }
        }
        self.after_islands_changed();
    }

    fn rotate_piece_90(&mut self, i: usize) {
        self.push_undo();
        let a = (self.islands[i].angle.to_degrees() + 90.0).rem_euclid(360.0);
        self.set_piece_dir(i, Some(a));
    }

    fn start_rename(&mut self) {
        let target = self
            .isl_sel
            .iter()
            .position(|&s| s)
            .or(self.hover_piece)
            .or(if self.islands.len() == 1 { Some(0) } else { None });
        match target {
            Some(i) if i < self.islands.len() => self.rename = Some((i, self.piece_label(i), true)),
            _ => self.message = "Select a piece to rename (click it in the pattern, or in Piece select mode)".into(),
        }
    }

    // ------------------------------------------------------------ selection helpers

    fn other_vert(&self, e: usize, v: usize) -> usize {
        let [a, b] = self.mesh.edges[e];
        if a == v {
            b
        } else {
            a
        }
    }

    fn edge_loop(&self, e0: usize) -> Vec<usize> {
        let m = &self.mesh;
        let mut out = vec![e0];
        for side in 0..2 {
            let mut e = e0;
            let mut v = m.edges[e0][side];
            for _ in 0..100000 {
                if m.vert_edges[v].len() != 4 {
                    break;
                }
                let pe = &m.edge_polys[e];
                let next = m.vert_edges[v].iter().copied().find(|&n| n != e && !m.edge_polys[n].iter().any(|p| pe.contains(p)));
                match next {
                    Some(n) if !out.contains(&n) => {
                        out.push(n);
                        v = self.other_vert(n, v);
                        e = n;
                    }
                    _ => break,
                }
            }
        }
        out
    }

    /// Shortest run of real edges joining edge a to edge b (both included).
    fn edge_path(&self, a: usize, b: usize) -> Vec<usize> {
        let m = &self.mesh;
        let n = m.pos.len();
        let mut d = vec![f64::INFINITY; n];
        let mut prev: Vec<Option<(usize, usize)>> = vec![None; n];
        let mut h = BinaryHeap::new();
        for &v in &m.edges[a] {
            d[v] = 0.0;
            h.push(HeapItem(0.0, v));
        }
        let targets = m.edges[b];
        let mut reached = None;
        while let Some(HeapItem(dv, v)) = h.pop() {
            if dv > d[v] {
                continue;
            }
            if targets.contains(&v) {
                reached = Some(v);
                break;
            }
            for &e in &m.vert_edges[v] {
                let w = self.other_vert(e, v);
                let nd = dv + m.edge_len(e);
                if nd < d[w] {
                    d[w] = nd;
                    prev[w] = Some((v, e));
                    h.push(HeapItem(nd, w));
                }
            }
        }
        let mut out = vec![a, b];
        if let Some(mut v) = reached {
            while let Some((p, e)) = prev[v] {
                out.push(e);
                v = p;
            }
        }
        out
    }

    fn select_all_toggle(&mut self, area: Area) {
        if area == Area::Pattern || (area == Area::View3D && self.sel_mode == SelMode::Piece) {
            let all = self.isl_sel.iter().all(|&s| s);
            self.isl_sel.iter_mut().for_each(|s| *s = !all);
        } else {
            for e in 0..self.sel.len() {
                self.sel[e] = self.mesh.edge_real[e];
            }
        }
    }

    fn deselect(&mut self, area: Area) {
        if area == Area::Pattern || (area == Area::View3D && self.sel_mode == SelMode::Piece) {
            self.isl_sel.iter_mut().for_each(|s| *s = false);
        } else {
            self.sel.iter_mut().for_each(|s| *s = false);
            self.active_edge = None;
        }
    }

    // ------------------------------------------------------------ files

    fn open_any(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Projects and models", &["fpat", "pfold", "obj", "fbx", "stl"])
            .add_filter("Ferret Pattern project", &["fpat", "pfold"])
            .add_filter("Models (OBJ, FBX, STL)", &["obj", "fbx", "stl"])
            .pick_file()
        else {
            return;
        };
        self.open_path(&path);
    }

    fn open_path(&mut self, path: &std::path::Path) {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.message = format!("Could not open file: {e}");
                return;
            }
        };
        if ext == "fpat" || ext == "pfold" {
            match io::load_project(&String::from_utf8_lossy(&bytes)) {
                Ok(p) => {
                    self.mesh = p.mesh;
                    self.model_unit = p.model_unit;
                    self.unit = p.unit;
                    self.fabric = p.fabric;
                    self.fabrics = p.fabrics;
                    self.flat = p.flat;
                    self.undo.clear();
                    self.redo.clear();
                    let seams: Vec<usize> = (0..p.seams.len()).filter(|&e| p.seams[e]).collect();
                    // set up the mesh without unwrapping, then restore the saved pieces
                    let ne = self.mesh.edges.len();
                    self.seams = vec![false; ne];
                    for e in seams {
                        self.seams[e] = true;
                    }
                    self.sel = vec![false; ne];
                    self.active_edge = None;
                    self.sym_map = if self.sym_on { mesh::mirror_map(&self.mesh, self.sym_axis) } else { Vec::new() };
                    let (lo, hi) = self.mesh.bounds();
                    self.cam.frame(lo, hi);
                    match p.islands {
                        Some(isl) => {
                            self.islands = isl;
                            self.unfolded = true;
                        }
                        None => {
                            self.islands.clear();
                            self.unfolded = false;
                        }
                    }
                    self.isl_sel = vec![false; self.islands.len()];
                    self.after_islands_changed();
                    self.frame_uv_pending = true;
                    self.project_path = Some(path.to_path_buf());
                    self.message = format!("Opened project {}", path.display());
                }
                Err(e) => self.message = format!("Could not open project: {e}"),
            }
            return;
        }
        let res = match ext.as_str() {
            "fbx" => io::load_fbx(&bytes, &name, self.model_unit),
            "stl" => io::load_stl(&bytes, &name, self.model_unit),
            _ => mesh::load_obj(&String::from_utf8_lossy(&bytes), &name, self.model_unit),
        };
        match res {
            Ok(m) => {
                self.set_mesh(m, Vec::new());
                let (lo, hi) = self.mesh.bounds();
                self.message = format!(
                    "Loaded {} · {} faces · {} × {} × {} · {}",
                    name,
                    self.mesh.polys.len(),
                    self.fmt_len(hi[0] - lo[0]),
                    self.fmt_len(hi[1] - lo[1]),
                    self.fmt_len(hi[2] - lo[2]),
                    self.message
                );
            }
            Err(e) => self.message = format!("Could not read {name}: {e}"),
        }
    }

    fn save_project(&mut self, save_as: bool) {
        let path = match (&self.project_path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let Some(p) = rfd::FileDialog::new()
                    .add_filter("Ferret Pattern project", &["fpat", "pfold"])
                    .set_file_name(format!("{}.fpat", self.mesh.name.replace(' ', "_")))
                    .save_file()
                else {
                    return;
                };
                p
            }
        };
        let text = io::save_project(
            &self.mesh,
            &self.seams,
            if self.unfolded { Some(&self.islands) } else { None },
            self.model_unit,
            self.unit,
            &self.fabric,
            &self.flat,
            &self.fabrics,
        );
        match std::fs::write(&path, text) {
            Ok(_) => {
                self.message = format!("Saved project {}", path.display());
                self.project_path = Some(path);
            }
            Err(e) => self.message = format!("Could not save: {e}"),
        }
    }

    /// One true-size SVG page per printer sheet, for every fabric printed on paper.
    fn export_sheets(&mut self) {
        if !self.unfolded {
            self.message = "Nothing to export yet: unwrap first (U)".into();
            return;
        }
        let Some(dir) = rfd::FileDialog::new().set_title("Folder for the printer sheets").pick_folder() else { return };
        let base = self.mesh.name.replace(' ', "_");
        let mut written = 0;
        let copies = pattern::copies(&self.islands, &self.fabrics);
        for (k, fb) in self.fabrics.iter().enumerate() {
            let pages = if let Some(cv) = self.canvases.get(k).filter(|c| c.tile.is_some()) {
                pattern::export_sheets(&self.islands, &self.marks, &self.fabric, self.unit, &self.mesh.name, fb, cv, k)
            } else if let Some(Some(cv)) = self.previews.get(k) {
                // the paper copy of a roll fabric, with its seam letters moved along
                let list: Vec<Island> = copies.iter().filter(|(_, c)| c.fabric == k).map(|(_, c)| c.clone()).collect();
                let marks: Vec<Mark> = self.copy_marks(&copies);
                let marks: Vec<Mark> = marks.into_iter().filter_map(|mut m| {
                    let pos = copies.iter().filter(|(_, c)| c.fabric == k).position(|(i, _)| *i == m.island)?;
                    m.island = pos;
                    Some(m)
                }).collect();
                pattern::export_sheets(&list, &marks, &self.fabric, self.unit, &self.mesh.name, fb, cv, k)
            } else {
                continue;
            };
            let fname: String = fb.name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
            for (label, text) in pages {
                let path = dir.join(format!("{base}_{fname}_{label}.svg"));
                match std::fs::write(&path, text) {
                    Ok(_) => written += 1,
                    Err(e) => {
                        self.message = format!("Could not save: {e}");
                        return;
                    }
                }
            }
        }
        self.message = format!("Saved {written} printer sheets in {} · print each at 100% (actual size)", dir.display());
    }

    fn export(&mut self, kind: &str) {
        if !self.unfolded {
            self.message = "Nothing to export yet: unwrap first (U)".into();
            return;
        }
        let (ext, label) = match kind {
            "svg" => ("svg", "SVG pattern (true size)"),
            "dxf" => ("dxf", "DXF pattern"),
            _ => ("obj", "OBJ with pattern UVs"),
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(label, &[ext])
            .set_file_name(format!("{}_pattern.{}", self.mesh.name.replace(' ', "_"), ext))
            .save_file()
        else {
            return;
        };
        let text = match kind {
            "svg" => pattern::export_svg(&self.islands, &self.marks, &self.fabric, self.unit, &self.mesh.name, &self.fabrics, &self.canvases),
            "dxf" => pattern::export_dxf(&self.islands, &self.fabric, self.unit),
            _ => pattern::export_obj(&self.mesh, &self.islands, &self.canvases),
        };
        match std::fs::write(&path, text) {
            Ok(_) => self.message = format!("Saved {}", path.display()),
            Err(e) => self.message = format!("Could not save: {e}"),
        }
    }

    // ------------------------------------------------------------ keyboard

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.rename.is_some() || self.color_pick.is_some() || self.dir_pick.is_some() {
            return;
        }
        let (mods, pressed): (egui::Modifiers, Vec<Key>) = ctx.input(|i| {
            let keys = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, .. } => Some(*key),
                    _ => None,
                })
                .collect();
            (i.modifiers, keys)
        });
        let area = self.hover_area;
        for k in pressed {
            if self.modal.is_some() {
                continue;
            }
            match k {
                Key::Escape => self.popup = None,
                Key::Z if mods.command && mods.shift => self.do_redo(),
                Key::Z if mods.command => self.do_undo(),
                Key::Y if mods.command => self.do_redo(),
                Key::O if mods.command => self.open_any(),
                Key::S if mods.command => self.save_project(mods.shift),
                Key::F2 => self.start_rename(),
                Key::F3 => self.start_color_pick(),
                Key::F4 => self.start_dir_pick(),
                Key::N if !mods.any() => self.show_sidebar = !self.show_sidebar,
                Key::T if !mods.any() => self.show_tools = !self.show_tools,
                Key::Space if mods.command => {
                    self.maximized = if self.maximized.is_some() || area == Area::Other { None } else { Some(area) };
                }
                Key::A if mods.alt => self.deselect(area),
                Key::A if !mods.any() => self.select_all_toggle(area),
                Key::E if mods.command => self.popup = ctx.pointer_hover_pos().map(|p| (PopupKind::Seam, p)),
                Key::U if !mods.any() => self.popup = ctx.pointer_hover_pos().map(|p| (PopupKind::Unwrap, p)),
                Key::P if mods.command => self.pack_all(),
                _ => {}
            }
            if area == Area::View3D {
                let ctrl = mods.command;
                match k {
                    Key::Num1 => self.cam.set_view(if ctrl { 180.0 } else { 0.0 }, 0.0),
                    Key::Num3 => self.cam.set_view(if ctrl { -90.0 } else { 90.0 }, 0.0),
                    Key::Num7 => self.cam.set_view(0.0, if ctrl { -90.0 } else { 90.0 }),
                    Key::Num5 => self.cam.ortho = !self.cam.ortho,
                    Key::Num4 => self.cam.yaw += 15.0,
                    Key::Num6 => self.cam.yaw -= 15.0,
                    Key::Num8 => self.cam.pitch = (self.cam.pitch - 15.0).max(-90.0),
                    Key::Num2 => self.cam.pitch = (self.cam.pitch + 15.0).min(90.0),
                    Key::Home => {
                        let (lo, hi) = self.mesh.bounds();
                        self.cam.frame(lo, hi);
                    }
                    Key::Period => self.frame_selected_3d(),
                    Key::Tab => self.sel_mode = if self.sel_mode == SelMode::Edge { SelMode::Piece } else { SelMode::Edge },
                    _ => {}
                }
            }
            if area == Area::Pattern {
                match k {
                    Key::Home => self.frame_uv_pending = true,
                    Key::Period => self.frame_selected_uv(),
                    Key::G if !mods.any() => self.start_grab(ctx),
                    Key::R if !mods.any() => self.start_rotate(ctx),
                    Key::M if mods.command => self.mirror_selected(),
                    _ => {}
                }
            }
        }
    }

    fn frame_selected_3d(&mut self) {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        let mut any = false;
        let mut grow = |p: [f64; 3]| {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        };
        for e in 0..self.sel.len() {
            if self.sel[e] {
                for &v in &self.mesh.edges[e] {
                    grow(self.mesh.pos[v]);
                    any = true;
                }
            }
        }
        for (i, isl) in self.islands.iter().enumerate() {
            if self.isl_sel.get(i).copied().unwrap_or(false) {
                for &v in &isl.vert_global {
                    grow(self.mesh.pos[v]);
                    any = true;
                }
            }
        }
        if !any {
            (lo, hi) = self.mesh.bounds();
        }
        self.cam.frame(lo, hi);
    }

    /// Picking Pieces brings back the Select tool; picking the Seam tool switches to edges.
    fn sync_tool_mode(&mut self) {
        let (pt, pm) = self.prev_mode;
        if self.tool != pt && self.tool == Tool::SeamBrush {
            self.sel_mode = SelMode::Edge;
        } else if self.sel_mode != pm && self.sel_mode == SelMode::Piece {
            self.tool = Tool::Select;
        }
        self.prev_mode = (self.tool, self.sel_mode);
    }

    fn selected_pieces(&self) -> Vec<usize> {
        (0..self.islands.len()).filter(|&i| self.isl_sel.get(i).copied().unwrap_or(false)).collect()
    }

    fn start_grab(&mut self, ctx: &egui::Context) {
        let ids = self.selected_pieces();
        if ids.is_empty() {
            return;
        }
        let Some(p) = ctx.pointer_hover_pos() else { return };
        self.push_undo();
        self.modal = Some(Modal::Grab { start: p, orig: ids.iter().map(|&i| (i, self.islands[i].offset)).collect() });
    }

    fn start_rotate(&mut self, ctx: &egui::Context) {
        let ids = self.selected_pieces();
        if ids.is_empty() {
            return;
        }
        let Some(p) = ctx.pointer_hover_pos() else { return };
        self.push_undo();
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        for &i in &ids {
            let (a, b) = self.islands[i].bbox_world();
            lo = [lo[0].min(a[0]), lo[1].min(a[1])];
            hi = [hi[0].max(b[0]), hi[1].max(b[1])];
        }
        let center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        let w = self.uv_to_world(self.uv_rect, p);
        let start = (w[1] - center[1]).atan2(w[0] - center[0]);
        self.modal = Some(Modal::Rotate {
            center,
            start,
            orig: ids.iter().map(|&i| (i, self.islands[i].angle, self.islands[i].offset)).collect(),
        });
    }

    fn mirror_selected(&mut self) {
        let ids = self.selected_pieces();
        if ids.is_empty() {
            return;
        }
        self.push_undo();
        for &i in &ids {
            Self::flip_piece(&mut self.islands[i]);
        }
        self.settle(&ids);
        self.settle_copies(&ids);
        self.message = "Mirrored (for the opposite side, or to cut with the fabric face down)".into();
    }

    /// Mirror a piece in place (and its paper copy).
    fn flip_piece(isl: &mut Island) {
        let (lo, hi) = isl.bbox_world();
        let c0 = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        let copy_c = pattern::copy_of(isl).map(|c| {
            let (lo, hi) = c.bbox_world();
            [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5]
        });
        isl.mirror = !isl.mirror;
        isl.angle = -isl.angle;
        if isl.dir.is_some() {
            isl.dir = Some(isl.angle.to_degrees().rem_euclid(360.0));
        }
        let (lo, hi) = isl.bbox_world();
        isl.offset[0] += c0[0] - (lo[0] + hi[0]) * 0.5;
        isl.offset[1] += c0[1] - (lo[1] + hi[1]) * 0.5;
        if let (Some((a, o)), Some(cc)) = (isl.paper, copy_c) {
            isl.paper = Some((-a, o));
            if let Some(c) = pattern::copy_of(isl) {
                let (lo, hi) = c.bbox_world();
                isl.paper = Some((-a, [o[0] + cc[0] - (lo[0] + hi[0]) * 0.5, o[1] + cc[1] - (lo[1] + hi[1]) * 0.5]));
            }
        }
    }

    fn frame_selected_uv(&mut self) {
        let ids = self.selected_pieces();
        if ids.is_empty() {
            self.frame_uv_pending = true;
            return;
        }
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        for &i in &ids {
            let (a, b) = self.islands[i].bbox_world();
            lo = [lo[0].min(a[0]), lo[1].min(a[1])];
            hi = [hi[0].max(b[0]), hi[1].max(b[1])];
        }
        self.uv_center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0);
        self.uv_zoom = (self.uv_rect.height() as f64 * 0.8) / size;
    }

    fn uv_to_screen(&self, r: Rect, p: V2) -> Pos2 {
        let c = r.center();
        Pos2::new(
            c.x + ((p[0] - self.uv_center[0]) * self.uv_zoom) as f32,
            c.y - ((p[1] - self.uv_center[1]) * self.uv_zoom) as f32,
        )
    }

    fn uv_to_world(&self, r: Rect, s: Pos2) -> V2 {
        let c = r.center();
        [
            self.uv_center[0] + (s.x - c.x) as f64 / self.uv_zoom,
            self.uv_center[1] - (s.y - c.y) as f64 / self.uv_zoom,
        ]
    }
}

pub fn setup_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = C_BG;
    v.window_fill = Color32::from_rgb(0x2b, 0x2b, 0x2b);
    v.extreme_bg_color = Color32::from_rgb(0x1d, 0x1d, 0x1d);
    v.faint_bg_color = Color32::from_rgb(0x36, 0x36, 0x36);
    v.selection.bg_fill = C_BLUE;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x54, 0x54, 0x54);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x4a, 0x4a, 0x4a);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x65, 0x65, 0x65);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x5a, 0x5a, 0x5a);
    v.widgets.active.bg_fill = C_BLUE;
    v.widgets.active.weak_bg_fill = C_BLUE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0xd9, 0xd9, 0xd9));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0xe6, 0xe6, 0xe6));
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(6.0, 5.0);
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
    });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_keys(&ctx);
        self.sync_tool_mode();
        // dropped files open directly
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if let Some(p) = dropped.first() {
            self.open_path(p);
        }

        egui::Panel::top("topbar")
            .frame(egui::Frame::new().fill(C_HEADER).inner_margin(egui::Margin::symmetric(6, 3)))
            .show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status")
            .frame(egui::Frame::new().fill(C_HEADER).inner_margin(egui::Margin::symmetric(8, 3)))
            .show(ui, |ui| self.status_bar(ui));
        if self.show_sidebar {
            egui::Panel::right("sidebar")
                .resizable(true)
                .default_size(310.0)
                .min_size(250.0)
                .max_size(520.0)
                .frame(egui::Frame::new().fill(C_BG).inner_margin(egui::Margin::same(8)))
                .show(ui, |ui| self.sidebar(ui));
        }
        if self.show_tools {
            egui::Panel::left("tools")
                .resizable(false)
                .exact_size(46.0)
                .frame(egui::Frame::new().fill(C_BG).inner_margin(egui::Margin::same(4)))
                .show(ui, |ui| self.tool_shelf(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(0x1d, 0x1d, 0x1d)))
            .show(ui, |ui| self.editors(ui));

        self.popup_menu(&ctx);
        self.rename_window(&ctx);
        self.color_window(&ctx);
        self.dir_window(&ctx);
        self.screenshot_step(&ctx);
    }
}

impl App {
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            let logo = self
                .logo
                .get_or_insert_with(|| {
                    let rgba = include_bytes!(concat!(env!("OUT_DIR"), "/icon_256.rgba"));
                    let img = egui::ColorImage::from_rgba_unmultiplied([256, 256], rgba);
                    ui.ctx().load_texture("app_logo", img, egui::TextureOptions::LINEAR)
                })
                .clone();
            ui.add(egui::Image::new((logo.id(), Vec2::splat(20.0))));
            ui.label(egui::RichText::new("Ferret Pattern").color(C_ACCENT).strong());
            ui.add_space(6.0);
            ui.menu_button("File", |ui| {
                if ui.button("Open project or model…    Ctrl O").clicked() {
                    ui.close();
                    self.open_any();
                }
                ui.menu_button("Open sample", |ui| {
                    for s in Sample::ALL {
                        if ui.button(s.label()).clicked() {
                            ui.close();
                            let (m, seams) = mesh::sample(s);
                            self.set_mesh(m, seams);
                        }
                    }
                });
                ui.separator();
                if ui.button("Save project    Ctrl S").clicked() {
                    ui.close();
                    self.save_project(false);
                }
                if ui.button("Save project as…    Ctrl Shift S").clicked() {
                    ui.close();
                    self.save_project(true);
                }
                ui.separator();
                if ui.button("Export pattern SVG (true size)…").clicked() {
                    ui.close();
                    self.export("svg");
                }
                if ui.button("Export pattern DXF…").clicked() {
                    ui.close();
                    self.export("dxf");
                }
                if ui.button("Export OBJ with pattern UVs…").clicked() {
                    ui.close();
                    self.export("obj");
                }
                let any_paper = self.fabrics.iter().any(|f| f.is_paper() || f.has_preview());
                if ui.add_enabled(any_paper, egui::Button::new("Export printer sheets (one SVG per sheet)…")).on_disabled_hover_text("Set a fabric to Paper, or turn on Export to paper").clicked() {
                    ui.close();
                    self.export_sheets();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo    Ctrl Z")).clicked() {
                    ui.close();
                    self.do_undo();
                }
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo    Ctrl Shift Z")).clicked() {
                    ui.close();
                    self.do_redo();
                }
                ui.separator();
                if ui.button("Rename piece    F2").clicked() {
                    ui.close();
                    self.start_rename();
                }
            });
            ui.menu_button("View", |ui| {
                for (label, yaw, pitch) in [
                    ("Front    1", 0.0, 0.0),
                    ("Back    Ctrl 1", 180.0, 0.0),
                    ("Right    3", 90.0, 0.0),
                    ("Left    Ctrl 3", -90.0, 0.0),
                    ("Top    7", 0.0, 90.0),
                    ("Bottom    Ctrl 7", 0.0, -90.0),
                ] {
                    if ui.button(label).clicked() {
                        ui.close();
                        self.cam.set_view(yaw, pitch);
                    }
                }
                ui.separator();
                if ui.button(if self.cam.ortho { "Perspective    5" } else { "Orthographic    5" }).clicked() {
                    ui.close();
                    self.cam.ortho = !self.cam.ortho;
                }
                if ui.button("Frame all    Home").clicked() {
                    ui.close();
                    let (lo, hi) = self.mesh.bounds();
                    self.cam.frame(lo, hi);
                    self.frame_uv_pending = true;
                }
                ui.separator();
                ui.checkbox(&mut self.show_grain3d, "Grain arrows in 3D");
                ui.checkbox(&mut self.show_letters3d, "Seam letters in 3D");
                ui.checkbox(&mut self.show_tools, "Tool shelf    T");
                ui.checkbox(&mut self.show_sidebar, "Sidebar    N");
                if ui.button("Maximize 3D view / restore    Ctrl Space").clicked() {
                    ui.close();
                    self.maximized = if self.maximized.is_some() { None } else { Some(Area::View3D) };
                }
                if ui.button("Maximize pattern / restore").clicked() {
                    ui.close();
                    self.maximized = if self.maximized.is_some() { None } else { Some(Area::Pattern) };
                }
            });
            ui.menu_button("Select", |ui| {
                if ui.button("Edges mode    Tab").clicked() {
                    ui.close();
                    self.sel_mode = SelMode::Edge;
                }
                if ui.button("Pieces mode    Tab").clicked() {
                    ui.close();
                    self.sel_mode = SelMode::Piece;
                }
                ui.separator();
                if ui.button("All    A").clicked() {
                    ui.close();
                    self.select_all_toggle(Area::View3D);
                }
                if ui.button("None    Alt A").clicked() {
                    ui.close();
                    self.deselect(Area::View3D);
                }
                if ui.button("Seam edges").clicked() {
                    ui.close();
                    self.sel = self.seams.clone();
                }
            });
            ui.menu_button("Seams", |ui| {
                if ui.button("Mark seam    Ctrl E").clicked() {
                    ui.close();
                    self.mark_selected(true);
                }
                if ui.button("Clear seam").clicked() {
                    ui.close();
                    self.mark_selected(false);
                }
                if ui.button("Auto seams by angle").clicked() {
                    ui.close();
                    self.auto_seams();
                }
                ui.separator();
                ui.checkbox(&mut self.sym_on, "Mirror cuts (symmetry)");
                if ui.button("Copy seams to the mirrored side").clicked() {
                    ui.close();
                    self.mirror_all_seams();
                }
                ui.separator();
                if ui.button("Clear all seams").clicked() {
                    ui.close();
                    self.clear_all_seams();
                }
            });
            ui.menu_button("Unwrap", |ui| {
                if ui.button("Unwrap    U").clicked() {
                    ui.close();
                    self.unwrap_all(true);
                }
                if ui.button("Optimize (keep true lengths)").clicked() {
                    ui.close();
                    self.optimize_all();
                }
                if ui.button("Pack on fabric    Ctrl P").clicked() {
                    ui.close();
                    self.pack_all();
                }
                ui.separator();
                ui.checkbox(&mut self.live_unwrap, "Live unwrap");
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("unit_top").selected_text(self.unit.label()).width(56.0).show_ui(ui, |ui| {
                    for u in Unit::ALL {
                        ui.selectable_value(&mut self.unit, u, u.name());
                    }
                });
                ui.label(egui::RichText::new("Real Space").color(Color32::from_rgb(0x9f, 0xd0, 0x8a)).strong());
                let title = match &self.project_path {
                    Some(p) => p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                    None => self.mesh.name.clone(),
                };
                ui.label(egui::RichText::new(title).weak());
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let hints = match (self.hover_area, &self.modal) {
                (_, Some(Modal::Grab { .. })) => "Move pieces · LMB / Enter confirm · RMB / Esc cancel".to_string(),
                (_, Some(Modal::Rotate { .. })) => "Rotate pieces · Ctrl snaps 15° · LMB / Enter confirm · RMB / Esc cancel".to_string(),
                (Area::View3D, _) => format!(
                    "{} · LMB drag empty space orbit · LMB drag on model box select · RMB drag pan · Wheel zoom · Tab edges/pieces · Shift LMB path · Ctrl LMB add/remove · Alt LMB or triple click loop · Ctrl E seam · U unwrap",
                    match (self.tool, self.sel_mode) {
                        (Tool::SeamBrush, _) => "Seam tool: LMB paint cut · Ctrl LMB erase · Shift LMB path (along existing seams it clears them)",
                        (_, SelMode::Edge) => "LMB select edge",
                        (_, SelMode::Piece) => "LMB select piece · F2 rename · F3 fabric · F4 direction",
                    }
                ),
                (Area::Pattern, _) => {
                    "LMB select / drag piece (or its paper copy) · LMB drag empty space box select · RMB drag pan · G move · R rotate · F2 rename · F3 fabric · F4 direction · Ctrl M mirror · Ctrl P pack · Wheel zoom".to_string()
                }
                _ => "N sidebar · T tools · Ctrl Z undo · Ctrl S save · Ctrl Space maximize".to_string(),
            };
            ui.label(egui::RichText::new(hints).size(12.0).color(Color32::from_gray(170)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let seams = self.seams.iter().filter(|&&s| s).count();
                ui.label(
                    egui::RichText::new(format!(
                        "Faces {} · Seam edges {} · Pieces {} · {}",
                        self.mesh.polys.len(),
                        seams,
                        self.islands.len(),
                        if self.unfolded { self.fabric_size_text() } else { "—".into() }
                    ))
                    .size(12.0)
                    .color(Color32::from_gray(200)),
                );
            });
        });
        ui.horizontal(|ui| {
            if let Some(w) = self.layout_warning() {
                ui.label(egui::RichText::new(format!("⚠ {w}")).size(12.0).color(C_WARN));
                if ui.small_button("Pack").clicked() {
                    self.pack_all();
                }
            }
            if !self.message.is_empty() {
                ui.label(egui::RichText::new(&self.message).size(12.0).color(Color32::from_rgb(0xe8, 0xc8, 0x90)));
            }
        });
    }

    fn layout_warning(&self) -> Option<String> {
        if let Some(&(a, b)) = self.overlaps.first() {
            return Some(format!(
                "{} and {} overlap (seam allowances touch){}",
                self.piece_label(a),
                self.piece_label(b),
                if self.overlaps.len() > 1 { format!(" · {} overlaps", self.overlaps.len()) } else { String::new() }
            ));
        }
        if let Some(&i) = self.outside.first() {
            return Some(format!("{} goes past the fabric edge or margin", self.piece_label(i)));
        }
        None
    }

    fn tool_shelf(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            let b = |ui: &mut egui::Ui, on: bool, icon: &str, tip: &str| -> bool {
                let btn = egui::Button::new(egui::RichText::new(icon).size(18.0))
                    .min_size(Vec2::new(36.0, 34.0))
                    .fill(if on { C_BLUE } else { Color32::from_rgb(0x3a, 0x3a, 0x3a) });
                ui.add(btn).on_hover_text(tip).clicked()
            };
            if b(ui, self.tool == Tool::Select, "⬚", "Select: click edges or pieces (Tab switches edges / pieces)") {
                self.tool = Tool::Select;
            }
            if b(ui, self.tool == Tool::SeamBrush, "✂", "Seam tool: click or drag over edges to cut; Ctrl to erase; Alt click cuts a whole loop") {
                self.tool = Tool::SeamBrush;
            }
            if b(ui, self.sym_on, "⇋", "Mirror cuts: every cut is copied to the other side of the model") {
                self.sym_on = !self.sym_on;
                if self.sym_on {
                    self.sym_map = mesh::mirror_map(&self.mesh, self.sym_axis);
                }
            }
            ui.separator();
            if b(ui, false, "⟳", "Unwrap (U)") {
                self.unwrap_all(true);
            }
            if b(ui, false, "◎", "Optimize: bring every piece back to its true lengths") {
                self.optimize_all();
            }
            if b(ui, false, "▦", "Pack pieces on the fabric (Ctrl P)") {
                self.pack_all();
            }
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (t, l) in [(Tab::Pieces, "Pieces"), (Tab::Fabric, "Fabric"), (Tab::Unfold, "Unfold"), (Tab::Geo, "Geo"), (Tab::View, "View")] {
                ui.selectable_value(&mut self.tab, t, l);
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
            Tab::Unfold => self.tab_unfold(ui),
            Tab::Fabric => self.tab_fabric(ui),
            Tab::Pieces => self.tab_pieces(ui),
            Tab::Geo => self.tab_geo(ui),
            Tab::View => self.tab_view(ui),
        });
    }

    fn section(ui: &mut egui::Ui, title: &str) {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).strong().color(Color32::from_gray(235)));
    }

    fn tab_unfold(&mut self, ui: &mut egui::Ui) {
        Self::section(ui, "Model");
        let (lo, hi) = self.mesh.bounds();
        let size = format!("{} × {} × {}", self.fmt_len(hi[0] - lo[0]), self.fmt_len(hi[1] - lo[1]), self.fmt_len(hi[2] - lo[2]));
        let surf = self.mesh.total_area() / (self.unit.to_cm() * self.unit.to_cm());
        egui::Grid::new("model_grid").num_columns(2).show(ui, |ui| {
            ui.label("File unit");
            egui::ComboBox::from_id_salt("model_unit").selected_text(self.model_unit.name()).show_ui(ui, |ui| {
                for u in Unit::ALL {
                    ui.selectable_value(&mut self.model_unit, u, u.name());
                }
            });
            ui.end_row();
            ui.label("Size");
            ui.label(size);
            ui.end_row();
            ui.label("Surface");
            ui.label(format!("{:.1} {}²", surf, self.unit.label()));
            ui.end_row();
        });
        ui.label(egui::RichText::new("OBJ and STL carry no unit: pick it before opening. FBX uses its own unit.").small().weak());
        if ui.button("Open project or model…").clicked() {
            self.open_any();
        }

        Self::section(ui, "Seams");
        ui.horizontal(|ui| {
            if ui.button("Mark").on_hover_text("Ctrl E").clicked() {
                self.mark_selected(true);
            }
            if ui.button("Clear").clicked() {
                self.mark_selected(false);
            }
            if ui.button("Clear all").clicked() {
                self.clear_all_seams();
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Auto seams").on_hover_text("Cut every edge sharper than the angle").clicked() {
                self.auto_seams();
            }
            ui.add(egui::Slider::new(&mut self.auto_angle, 10.0..=150.0).suffix("°"));
        });
        Self::section(ui, "Mirror");
        ui.horizontal(|ui| {
            if ui.checkbox(&mut self.sym_on, "Mirror cuts across").changed() && self.sym_on {
                self.sym_map = mesh::mirror_map(&self.mesh, self.sym_axis);
            }
            for (i, l) in ["X", "Y", "Z"].iter().enumerate() {
                if ui.selectable_label(self.sym_axis == i, *l).clicked() {
                    self.sym_axis = i;
                    self.sym_map = mesh::mirror_map(&self.mesh, i);
                }
            }
        });
        if ui.button("Copy existing seams to the other side").clicked() {
            self.mirror_all_seams();
        }

        Self::section(ui, "Unwrap");
        ui.checkbox(&mut self.live_unwrap, "Live unwrap (update when seams change)");
        egui::Grid::new("unwrap_grid").num_columns(2).show(ui, |ui| {
            ui.label("Optimize passes");
            ui.add(egui::Slider::new(&mut self.flat.iterations, 0..=200));
            ui.end_row();
            ui.label("Keep");
            ui.horizontal(|ui| {
                ui.label("angles");
                ui.add(egui::Slider::new(&mut self.flat.mix, 0.0..=1.0).show_value(false));
                ui.label("lengths");
            });
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("⟳ Unwrap").clicked() {
                self.unwrap_all(true);
            }
            if ui.button("◎ Optimize").clicked() {
                self.optimize_all();
            }
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Pieces keep their real size: each one has exactly the surface area it covers on the model, so the pattern can be cut as is.")
                .small()
                .weak(),
        );
        if self.unfolded {
            Self::section(ui, "Result");
            ui.label(format!("{} pieces · largest length change {:.1}%", self.islands.len(), self.worst_stretch() * 100.0));
            if self.dirty {
                ui.colored_label(C_SEL, "Seams changed since the last unwrap");
            }
        }
    }

    fn len_field(ui: &mut egui::Ui, value_cm: &mut f64, unit: Unit, range_cm: (f64, f64)) -> bool {
        let k = unit.to_cm();
        let mut v = *value_cm / k;
        let speed = match unit {
            Unit::Mm => 1.0,
            Unit::Cm => 0.1,
            Unit::M => 0.001,
            Unit::In => 0.05,
        };
        let r = ui.add(
            egui::DragValue::new(&mut v)
                .speed(speed)
                .range(range_cm.0 / k..=range_cm.1 / k)
                .suffix(format!(" {}", unit.label()))
                .max_decimals(3),
        );
        if r.changed() {
            *value_cm = v * k;
            return true;
        }
        false
    }

    fn swatch(ui: &mut egui::Ui, c: [u8; 3], size: f32, active: bool) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
        ui.painter().rect_filled(r, 3, Color32::from_rgb(c[0], c[1], c[2]));
        let st = if active { Stroke::new(2.0, Color32::WHITE) } else { Stroke::new(1.0, Color32::from_gray(20)) };
        ui.painter().rect_stroke(r, 3, st, egui::StrokeKind::Inside);
        resp
    }

    fn repack_all(&mut self) {
        if self.unfolded {
            self.sync_fabrics();
            self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, None);
            self.after_islands_changed();
        }
    }

    /// Repack only the pieces of one fabric (its canvas changed).
    fn repack_fabric(&mut self, k: usize) {
        if !self.unfolded {
            self.after_islands_changed();
            return;
        }
        self.sync_fabrics();
        let only: Vec<bool> = self.islands.iter().map(|i| i.fabric == k).collect();
        self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, Some(&only));
        self.after_islands_changed();
    }

    /// Unwrap only one fabric's pieces again and arrange them on its canvas.
    fn unwrap_fabric(&mut self, k: usize) {
        if !self.unfolded {
            self.unwrap_all(true);
            return;
        }
        self.push_undo();
        let only: Vec<bool> = self.islands.iter().map(|i| i.fabric == k).collect();
        let n = only.iter().filter(|&&o| o).count();
        for (i, isl) in self.islands.iter_mut().enumerate() {
            if only[i] {
                unfold::flatten(&self.mesh, isl, &self.flat);
                isl.paper = None;
            }
        }
        self.sync_fabrics();
        self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, Some(&only));
        self.after_islands_changed();
        self.message = format!("Unwrapped {n} piece{} of {} · {}", if n == 1 { "" } else { "s" }, self.fabrics[k].name, self.canvas_text(k, &self.fabrics[k]));
    }

    /// Paper size and direction pickers. Returns true when they changed.
    fn paper_picker(ui: &mut egui::Ui, fb: &mut Fabric, k: usize) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt(("paper", k))
                .selected_text(fb.paper_name())
                .show_ui(ui, |ui| {
                    for (pi, (name, w, h)) in pattern::PAPERS.iter().enumerate() {
                        let label = format!("{name}  ·  {w:.1} × {h:.1} cm");
                        if ui.selectable_label(fb.paper == pi, label).clicked() {
                            fb.paper = pi;
                            changed = true;
                        }
                    }
                });
            if ui.selectable_label(!fb.landscape, "Portrait").clicked() && fb.landscape {
                fb.landscape = false;
                changed = true;
            }
            if ui.selectable_label(fb.landscape, "Landscape").clicked() && !fb.landscape {
                fb.landscape = true;
                changed = true;
            }
        });
        changed
    }

    fn sheets_note(ui: &mut egui::Ui, n: usize, fb: &Fabric) {
        let (pw, ph) = fb.sheet();
        ui.label(
            egui::RichText::new(format!(
                "{} sheet{} of {:.1} × {:.1} cm. Print at 100%, trim at the grey line and tape sheets so the blue marks meet.",
                n.max(1),
                if n == 1 { "" } else { "s" },
                pw,
                ph
            ))
            .small()
            .weak(),
        );
    }

    /// Canvas settings of one fabric. Returns (repack its pieces, canvas resized only,
    /// lay its paper copy out again).
    fn fabric_canvas_ui(&mut self, ui: &mut egui::Ui, k: usize) -> (bool, bool, bool) {
        let mut repack = false;
        let mut resized = false;
        let mut copies = false;
        let metric = if self.unit == Unit::In { Unit::Cm } else { self.unit };
        let sheets = self.sheets.get(k).map(|s| s.len()).unwrap_or(0);
        let copy_sheets = self.copy_sheets.get(k).map(|s| s.len()).unwrap_or(0);
        let fb = &mut self.fabrics[k];
        repack |= ui
            .checkbox(&mut fb.force, "Force fabric size")
            .on_hover_text("Lay the pieces on the exact piece of fabric you have")
            .changed();
        if fb.force {
            egui::Grid::new(("force_grid", k)).num_columns(2).show(ui, |ui| {
                ui.label("Width");
                repack |= Self::len_field(ui, &mut fb.force_w, metric, (5.0, 2000.0));
                ui.end_row();
                ui.label("Length");
                resized |= Self::len_field(ui, &mut fb.force_l, metric, (5.0, 5000.0));
                ui.end_row();
                ui.label("Selvage margin");
                repack |= Self::len_field(ui, &mut fb.margin, metric, (0.0, 20.0));
                ui.end_row();
            });
        } else {
            ui.label(egui::RichText::new("Canvas size").small().color(Color32::from_gray(200)));
            ui.horizontal(|ui| {
                for (kind, label) in [(CanvasKind::Meters, "Meters"), (CanvasKind::Yards, "Yards"), (CanvasKind::Paper, "Paper")] {
                    if ui.selectable_label(fb.kind == kind, label).clicked() && fb.kind != kind {
                        // each system remembers the roll it had last time
                        fb.switch_kind(kind);
                        repack = true;
                    }
                }
            });
            match fb.kind {
                CanvasKind::Meters | CanvasKind::Yards => {
                    let yards = fb.kind == CanvasKind::Yards;
                    let u = if yards { Unit::In } else { metric };
                    let step = fb.step();
                    egui::Grid::new(("canvas_grid", k)).num_columns(2).show(ui, |ui| {
                        ui.label("Width");
                        repack |= Self::len_field(ui, &mut fb.roll_width, u, (5.0, 2000.0));
                        ui.end_row();
                        ui.label("Length");
                        ui.horizontal(|ui| {
                            resized |= Self::len_field(ui, &mut fb.length, u, (step, 100000.0));
                            let half = if yards { "½ yd" } else { "½ m" };
                            if ui.small_button(format!("− {half}")).clicked() {
                                fb.length = ((fb.length - step) / step).round().max(1.0) * step;
                                resized = true;
                            }
                            if ui.small_button(format!("+ {half}")).clicked() {
                                fb.length = ((fb.length + step) / step).round().max(1.0) * step;
                                resized = true;
                            }
                        });
                        ui.end_row();
                        ui.label("Selvage margin");
                        repack |= Self::len_field(ui, &mut fb.margin, u, (0.0, 20.0));
                        ui.end_row();
                    });
                    let total = if yards { format!("{:.2} yd", fb.length / 91.44) } else { format!("{:.2} m", fb.length / 100.0) };
                    ui.label(egui::RichText::new(format!("Fabric to buy: {total}")).small().weak());
                    let rolls: &[(&str, f64)] = if yards {
                        &[("36 in", 36.0 * 2.54), ("44/45 in", 45.0 * 2.54), ("54 in", 54.0 * 2.54), ("58/60 in", 60.0 * 2.54)]
                    } else {
                        &[("90 cm", 90.0), ("110 cm", 110.0), ("140 cm", 140.0), ("150 cm", 150.0), ("160 cm", 160.0)]
                    };
                    ui.horizontal_wrapped(|ui| {
                        for &(label, w) in rolls {
                            if ui.selectable_label((fb.roll_width - w).abs() < 0.05, label).on_hover_text("Common roll width").clicked() {
                                fb.roll_width = w;
                                repack = true;
                            }
                        }
                    });
                }
                CanvasKind::Paper => {
                    repack |= Self::paper_picker(ui, fb, k);
                    ui.add_enabled_ui(false, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Selvage margin");
                            ui.label("— (not used on paper)");
                        });
                    });
                    Self::sheets_note(ui, sheets, fb);
                }
            }
        }
        if !fb.is_paper() {
            ui.separator();
            if ui
                .checkbox(&mut fb.to_paper, "Export to paper")
                .on_hover_text("Also lay a copy of these pieces on printer sheets above the fabric, to print the pattern at home")
                .changed()
            {
                copies = true;
            }
            if fb.to_paper {
                if Self::paper_picker(ui, fb, k) {
                    copies = true;
                }
                Self::sheets_note(ui, copy_sheets, fb);
                if ui.button("▦ Arrange paper copy").on_hover_text("Lay the paper copies out again on as few sheets as possible").clicked() {
                    copies = true;
                }
            }
        }
        (repack, resized, copies)
    }
    /// Canvas settings of one fabric. Returns (repack its pieces, canvas resized only).

    fn tab_fabric(&mut self, ui: &mut egui::Ui) {
        Self::section(ui, "Fabrics");
        ui.label(egui::RichText::new("Each fabric is a colour for the pieces (Pieces tab or F3) and has its own canvas.").small().weak());
        let unit = self.unit;
        let n = self.fabrics.len();
        let sel = self.selected_pieces();
        let mut remove = None;
        let mut assign = None;
        let mut allow_changed = false;
        let mut repack_k = None;
        let mut copies_k = None;
        let mut flip_k = None;
        let mut unwrap_k = None;
        let mut resized = false;
        for k in 0..n {
            let count = self.islands.iter().filter(|i| i.fabric == k).count();
            let open = self.fab_open == Some(k);
            let size_text = self.canvas_text(k, &self.fabrics[k]);
            egui::Frame::new()
                .fill(if open { Color32::from_rgb(0x3a, 0x3f, 0x48) } else { Color32::from_rgb(0x38, 0x38, 0x38) })
                .corner_radius(4)
                .inner_margin(5)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(&mut self.fabrics[k].color).on_hover_text("Fabric colour");
                        let w = (ui.available_width() - 90.0).max(60.0);
                        ui.add(egui::TextEdit::singleline(&mut self.fabrics[k].name).desired_width(w));
                        ui.label(egui::RichText::new(format!("{count}")).weak()).on_hover_text("Pieces cut from this fabric");
                        if ui.small_button(if open { "▾" } else { "▸" }).on_hover_text("Fabric and canvas settings").clicked() {
                            self.fab_open = if open { None } else { Some(k) };
                        }
                    });
                    if !open {
                        ui.label(egui::RichText::new(size_text).small().weak());
                        return;
                    }
                    egui::Grid::new(("fab_grid", k)).num_columns(2).show(ui, |ui| {
                        ui.label("Seam allowance");
                        allow_changed |= Self::len_field(ui, &mut self.fabrics[k].allowance, unit, (0.0, 10.0));
                        ui.end_row();
                        ui.label("Notes");
                        ui.add(egui::TextEdit::singleline(&mut self.fabrics[k].notes).hint_text("e.g. cotton twill, pre-washed").desired_width(160.0));
                        ui.end_row();
                    });
                    if ui
                        .checkbox(&mut self.fabrics[k].auto_flip, "Flip pieces when added")
                        .on_hover_text("Pieces are mirrored the first time they land on this fabric (fabric cut face down). You can still flip each one in the Pieces tab.")
                        .changed()
                    {
                        flip_k = Some(k);
                    }
                    ui.separator();
                    let (rp, rs, cp) = self.fabric_canvas_ui(ui, k);
                    if rp {
                        repack_k = Some(k);
                    }
                    if cp {
                        copies_k = Some(k);
                    }
                    resized |= rs;
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("⟳ Unwrap").on_hover_text("Unwrap and arrange only this fabric's pieces").clicked() {
                            unwrap_k = Some(k);
                        }
                        if !sel.is_empty() && ui.button(format!("Use for {} selected", sel.len())).clicked() {
                            assign = Some(k);
                        }
                        if n > 1 && ui.button("Delete fabric").on_hover_text("Its pieces move to the first fabric").clicked() {
                            remove = Some(k);
                        }
                    });
                });
        }
        if ui.button("+ Add fabric").clicked() {
            self.push_undo();
            let used: Vec<[u8; 3]> = self.fabrics.iter().map(|f| f.color).collect();
            let color = PALETTE.iter().copied().find(|c| !used.contains(c)).unwrap_or(PALETTE[self.fabrics.len() % PALETTE.len()]);
            let allowance = self.fabrics.last().map(|f| f.allowance).unwrap_or(1.0);
            let mut fb = self.fabrics.last().cloned().unwrap_or_else(|| Fabric::new("", color, allowance));
            fb.name = format!("Fabric {}", self.fabrics.len() + 1);
            fb.color = color;
            fb.notes.clear();
            self.fabrics.push(fb);
            self.fab_open = Some(self.fabrics.len() - 1);
            self.after_islands_changed();
        }
        // fabric edits can be undone: one step per drag or click, not one per frame
        let changed_any = repack_k.is_some() || resized || allow_changed;
        if changed_any && !self.fab_undo_open {
            self.push_undo();
            self.fab_undo_open = true;
        }
        if !changed_any && !ui.input(|i| i.pointer.any_down()) {
            self.fab_undo_open = false;
        }
        if let Some(k) = remove {
            self.push_undo();
            self.fabrics.remove(k);
            for isl in self.islands.iter_mut() {
                if isl.fabric == k {
                    isl.fabric = 0;
                } else if isl.fabric > k {
                    isl.fabric -= 1;
                }
            }
            self.fab_open = None;
            self.canvases.clear();
            self.repack_all();
        } else if let Some(k) = assign {
            self.set_pieces_fabric(&sel, k);
        } else if let Some(k) = unwrap_k {
            self.unwrap_fabric(k);
        } else if let Some(k) = flip_k {
            // the pieces already on this fabric follow the new setting
            self.push_undo();
            let want = self.fabrics[k].auto_flip;
            let ids: Vec<usize> = (0..self.islands.len()).filter(|&i| self.islands[i].fabric == k && self.islands[i].mirror != want).collect();
            for &i in &ids {
                Self::flip_piece(&mut self.islands[i]);
            }
            self.settle(&ids);
            self.settle_copies(&ids);
        } else if let Some(k) = copies_k {
            self.push_undo();
            for isl in self.islands.iter_mut().filter(|i| i.fabric == k) {
                isl.paper = None;
            }
            self.refresh_canvases();
            pattern::pack_copies(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, k, false);
            self.after_islands_changed();
            self.frame_uv_pending = true;
        } else if allow_changed {
            self.repack_all();
        } else if let Some(k) = repack_k {
            self.repack_fabric(k);
            self.frame_uv_pending = true;
        } else if resized {
            self.after_islands_changed();
        } else {
            self.sync_fabrics();
        }

        Self::section(ui, "Layout");
        let mut changed = false;
        egui::Grid::new("layout_grid").num_columns(2).show(ui, |ui| {
            ui.label("Gap between pieces");
            changed |= Self::len_field(ui, &mut self.fabric.gap, unit, (0.0, 20.0));
            ui.end_row();
            ui.label("Piece direction");
            egui::ComboBox::from_id_salt("orient")
                .selected_text(match self.fabric.orient {
                    Orient::KeepGrain => "Upright (grain)",
                    Orient::BestFit => "Best fit (saves fabric)",
                })
                .show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut self.fabric.orient, Orient::KeepGrain, "Upright (grain)").changed();
                    changed |= ui.selectable_value(&mut self.fabric.orient, Orient::BestFit, "Best fit (saves fabric)").changed();
                });
            ui.end_row();
        });
        if ui.button("▦ Pack pieces on their fabrics").clicked() {
            self.pack_all();
        } else if changed {
            self.repack_all();
        }
        if self.unfolded {
            ui.add_space(4.0);
            egui::Frame::new().fill(Color32::from_rgb(0x26, 0x33, 0x26)).corner_radius(4).inner_margin(6).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Fabric needed").strong());
                for (k, fb) in self.fabrics.iter().enumerate() {
                    let used: f64 = self.islands.iter().filter(|i| i.fabric == k).map(|i| i.area3d).sum::<f64>() / 10000.0;
                    let canvas = match self.canvases.get(k) {
                        Some(cv) if cv.tile.is_some() => {
                            let (w, h) = fb.sheet();
                            self.sheets.get(k).map(|s| s.len()).unwrap_or(1) as f64 * w * h / 10000.0
                        }
                        Some(cv) => cv.width * cv.length / 10000.0,
                        None => 0.0,
                    };
                    ui.horizontal(|ui| {
                        Self::swatch(ui, fb.color, 12.0, false);
                        ui.label(egui::RichText::new(self.canvas_text(k, fb)).small());
                    });
                    ui.label(egui::RichText::new(format!("    pieces use {:.2} of {:.2} m² ({:.0}%)", used, canvas, used / canvas.max(1e-9) * 100.0)).small().weak());
                }
            });
            if let Some(w) = self.layout_warning() {
                ui.colored_label(C_WARN, format!("⚠ {w}"));
            }
        }
        if !self.chains.is_empty() {
            ui.add_space(4.0);
            egui::CollapsingHeader::new(format!("Seams to sew ({})", self.chains.len())).default_open(false).show(ui, |ui| {
                let rows: Vec<String> = self.chains.iter().map(|c| format!("{}  ·  {}", c.label, self.fmt_len(c.length))).collect();
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for r in rows {
                        ui.label(r);
                    }
                });
            });
        }
    }

    fn tab_pieces(&mut self, ui: &mut egui::Ui) {
        Self::section(ui, "Pieces");
        if self.islands.is_empty() {
            ui.label("No pieces yet: cut seams and unwrap (U).");
            return;
        }
        ui.label(egui::RichText::new("Click to select · F2 rename · F3 fabric · F4 direction").small().weak());
        enum Act {
            Select(usize),
            Rot90(usize),
            Mirror(usize),
            Dir(usize, Option<f64>, bool),
            Fabric(usize, usize),
            Rename(usize, String),
            Pick(usize),
        }
        let mut act: Option<Act> = None;
        for i in 0..self.islands.len() {
            let isl = &self.islands[i];
            let worst = isl.stretch.iter().map(|s| (s - 1.0).abs()).fold(0.0, f64::max);
            let a = isl.area3d / (self.unit.to_cm() * self.unit.to_cm());
            let (lo, hi) = isl.bbox_world();
            let selected = self.isl_sel.get(i).copied().unwrap_or(false);
            let col = piece_color_of(i, isl);
            let info = format!(
                "{} × {} · {:.1} {}² · {:.1}%{}",
                self.fmt_len(hi[0] - lo[0]),
                self.fmt_len(hi[1] - lo[1]),
                a,
                self.unit.label(),
                worst * 100.0,
                if isl.mirror { " · mirrored" } else { "" }
            );
            let mut name = self.piece_label(i);
            let dir = isl.dir;
            let cur_deg = isl.angle.to_degrees().rem_euclid(360.0);
            let fab = isl.fabric;
            let warn = self.overlaps.iter().any(|&(x, y)| x == i || y == i) || self.outside.contains(&i);
            let card = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| egui::Frame::new()
                .fill(if selected { Color32::from_rgb(0x3d, 0x4a, 0x5e) } else { Color32::from_rgb(0x38, 0x38, 0x38) })
                .stroke(if warn { Stroke::new(1.0, C_WARN) } else { Stroke::NONE })
                .corner_radius(4)
                .inner_margin(5)
                .show(ui, |ui| {
                    // every card has the same width, whatever is inside
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let fname = self.fabrics.get(fab).map(|f| f.name.clone()).unwrap_or_default();
                        if Self::swatch(ui, [col.r(), col.g(), col.b()], 18.0, false).on_hover_text(format!("{fname} · click to change (F3)")).clicked() {
                            act = Some(Act::Pick(i));
                        }
                        let w = (ui.available_width() - 165.0).max(70.0);
                        let te = ui.add(egui::TextEdit::singleline(&mut name).desired_width(w));
                        if te.changed() {
                            act = Some(Act::Rename(i, name.clone()));
                        }
                        if te.gained_focus() && !selected {
                            act = Some(Act::Select(i));
                        }
                        // the piece's colour (its fabric), in small text
                        let short: String = if fname.chars().count() > 11 { fname.chars().take(10).collect::<String>() + "…" } else { fname.clone() };
                        let light = Color32::from_rgb(col.r().max(110), col.g().max(110), col.b().max(110));
                        ui.add_sized(Vec2::new(72.0, 18.0), egui::Label::new(egui::RichText::new(short).small().color(light)).truncate()).on_hover_text(&fname);
                        if ui.small_button("⟲").on_hover_text("Rotate 90°").clicked() {
                            act = Some(Act::Rot90(i));
                        }
                        let mirrored = self.islands[i].mirror;
                        if ui
                            .add(egui::Button::new("⇄").small().selected(mirrored))
                            .on_hover_text(if mirrored { "Mirrored · click to flip back" } else { "Mirror" })
                            .clicked()
                        {
                            act = Some(Act::Mirror(i));
                        }
                    });
                    if selected {
                        ui.horizontal(|ui| {
                            ui.label("Direction");
                            let mut deg = cur_deg;
                            let r = ui.add(egui::DragValue::new(&mut deg).speed(1.0).suffix("°").max_decimals(1));
                            if r.changed() {
                                act = Some(Act::Dir(i, Some(deg), r.drag_started() || !r.dragged()));
                            } else if r.drag_started() {
                                act = Some(Act::Dir(i, Some(cur_deg), true));
                            }
                            if dir.is_some() && ui.small_button("×").on_hover_text("Back to the automatic direction").clicked() {
                                act = Some(Act::Dir(i, None, true));
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                            for (k, fb) in self.fabrics.iter().enumerate() {
                                if Self::swatch(ui, fb.color, 16.0, k == fab).on_hover_text(&fb.name).clicked() {
                                    act = Some(Act::Fabric(i, k));
                                }
                            }
                        });
                        ui.label(egui::RichText::new(info).small());
                    }
                }));
            // the card sits under its buttons, so a click on a swatch still reaches the swatch
            if act.is_none() && card.response.clicked() {
                act = Some(Act::Select(i));
            }
        }
        match act {
            Some(Act::Select(i)) => {
                self.isl_sel.iter_mut().for_each(|s| *s = false);
                self.isl_sel[i] = true;
            }
            Some(Act::Rot90(i)) => self.rotate_piece_90(i),
            Some(Act::Mirror(i)) => {
                let keep = self.isl_sel.clone();
                self.isl_sel.iter_mut().for_each(|s| *s = false);
                self.isl_sel[i] = true;
                self.mirror_selected();
                self.isl_sel = keep;
            }
            Some(Act::Dir(i, d, undo)) => {
                if undo {
                    self.push_undo();
                }
                self.set_piece_dir(i, d);
            }
            Some(Act::Fabric(i, k)) => self.set_pieces_fabric(&[i], k),
            Some(Act::Rename(i, n)) => {
                self.islands[i].name = n;
            }
            Some(Act::Pick(i)) => {
                self.isl_sel.iter_mut().for_each(|s| *s = false);
                self.isl_sel[i] = true;
                self.color_pick = Some(vec![i]);
            }
            None => {}
        }
    }

    fn tab_geo(&mut self, ui: &mut egui::Ui) {
        if self.mesh.polys.is_empty() {
            Self::section(ui, "Geo");
            ui.label(egui::RichText::new("Open a model to change its shape or size.").weak());
            return;
        }
        Self::section(ui, "Subdivision");
        ui.label(format!("Level {} · {} faces", self.subd_stack.len(), self.mesh.polys.len()));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.subd_smooth, true, "Smooth").on_hover_text("Rounds the shape (Catmull-Clark)");
            ui.selectable_value(&mut self.subd_smooth, false, "Simple").on_hover_text("Splits every face, keeps the shape exactly");
        });
        let mut act = 0;
        ui.horizontal(|ui| {
            if ui.button("▲ Subdivide").on_hover_text("Split every face into smaller ones").clicked() {
                act = 1;
            }
            if ui
                .add_enabled(!self.subd_stack.is_empty(), egui::Button::new("▼ Unsubdivide"))
                .on_hover_text("Back to the level below")
                .on_disabled_hover_text("Only levels made with Subdivide can be undone this way")
                .clicked()
            {
                act = 2;
            }
        });
        ui.label(egui::RichText::new("Seams follow the model up and down the levels; pieces keep their names, fabrics and directions.").small().weak());

        Self::section(ui, "Size (bounding box)");
        let unit = self.unit;
        let before = self.scale_target;
        let mut edited = None;
        egui::Grid::new("scale_grid").num_columns(2).show(ui, |ui| {
            for (k, axis) in ["Width (X)", "Depth (Y)", "Height (Z)"].iter().enumerate() {
                ui.label(*axis);
                if Self::len_field(ui, &mut self.scale_target[k], unit, (0.01, 100000.0)) {
                    edited = Some(k);
                }
                ui.end_row();
            }
        });
        if let (Some(k), true) = (edited, self.scale_lock) {
            // keep the proportions: the other sides follow
            if before[k] > 1e-9 {
                let r = self.scale_target[k] / before[k];
                for j in 0..3 {
                    if j != k {
                        self.scale_target[j] = before[j] * r;
                    }
                }
            }
        }
        ui.checkbox(&mut self.scale_lock, "Keep proportions");
        let (lo, hi) = self.mesh.bounds();
        let cur = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        ui.horizontal(|ui| {
            for (label, f) in [("× ½", 0.5), ("× 2", 2.0)] {
                if ui.small_button(label).clicked() {
                    self.scale_target = [cur[0] * f, cur[1] * f, cur[2] * f];
                }
            }
            if ui.button("Apply size").clicked() {
                act = 3;
            }
            if ui.button("Reset").on_hover_text("Back to the model's current size").clicked() {
                self.scale_target = cur;
            }
        });
        ui.label(egui::RichText::new(format!("Now {} × {} × {}. The pattern is unwrapped again at the new size.", self.fmt_len(cur[0]), self.fmt_len(cur[1]), self.fmt_len(cur[2]))).small().weak());
        match act {
            1 => self.subdivide(),
            2 => self.unsubdivide(),
            3 => self.apply_scale(),
            _ => {}
        }
    }

    fn tab_view(&mut self, ui: &mut egui::Ui) {
        Self::section(ui, "3D viewport");
        ui.horizontal(|ui| {
            ui.label("Path preview colour");
            let mut c = [self.path_color.r(), self.path_color.g(), self.path_color.b()];
            if ui.color_edit_button_srgb(&mut c).on_hover_text("Colour of the Shift path preview").changed() {
                self.path_color = Color32::from_rgb(c[0], c[1], c[2]);
            }
        });
        ui.checkbox(&mut self.cam.ortho, "Orthographic (5)");
        ui.checkbox(&mut self.emulate_mmb, "Emulate 3 button mouse (Alt LMB orbits)");
        Self::section(ui, "Measurements");
        ui.horizontal(|ui| {
            ui.toggle_value(&mut self.show_side_len, "Side lengths").on_hover_text("Length of every side of every piece (stitch line)");
            ui.toggle_value(&mut self.show_bbox, "Piece sizes").on_hover_text("Bounding box of each piece, without and with seam allowance");
        });
        Self::section(ui, "2D viewport");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.shade2, Shade2::Pieces, "Fabric colours");
            ui.selectable_value(&mut self.shade2, Shade2::Stretch, "Stretch");
        });
        ui.checkbox(&mut self.show_allowance, "Show seam allowance (cut line)");
        ui.checkbox(&mut self.show_labels, "Show seam letters");
        ui.checkbox(&mut self.show_grid, "Show grid and ruler");
        ui.checkbox(&mut self.show_wire2d, "Show mesh lines on pieces");
        Self::section(ui, "Stretch colours");
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(240.0), 14.0), Sense::hover());
        let n = 48;
        for k in 0..n {
            let t = k as f64 / (n - 1) as f64;
            let v = 0.8 + t * 0.4;
            let x0 = r.left() + r.width() * k as f32 / n as f32;
            let x1 = r.left() + r.width() * (k + 1) as f32 / n as f32;
            ui.painter().rect_filled(Rect::from_min_max(Pos2::new(x0, r.top()), Pos2::new(x1 + 0.5, r.bottom())), 0, rgb(unfold::stretch_color(v)));
        }
        ui.label(egui::RichText::new("−20%   red: fabric squeezed · grey: true length · blue: stretched   +20%").small().weak());
    }

    fn targets_title(&self, ids: &[usize]) -> String {
        if ids.len() == 1 {
            self.piece_label(ids[0])
        } else {
            format!("{} pieces", ids.len())
        }
    }

    /// F3: choose the fabric (colour) of the selected pieces.
    fn color_window(&mut self, ctx: &egui::Context) {
        let Some(ids) = self.color_pick.clone() else { return };
        let ids: Vec<usize> = ids.into_iter().filter(|&i| i < self.islands.len()).collect();
        if ids.is_empty() {
            self.color_pick = None;
            return;
        }
        let cur = self.islands[ids[0]].fabric;
        let mut pick = None;
        let mut close = false;
        let mut edit = false;
        egui::Window::new(format!("Fabric · {}", self.targets_title(&ids)))
            .id(egui::Id::unique("color_pick_window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(220.0);
                for (k, fb) in self.fabrics.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if Self::swatch(ui, fb.color, 18.0, k == cur).clicked() {
                            pick = Some(k);
                        }
                        let label = if k < 9 { format!("{}  {}", k + 1, fb.name) } else { fb.name.clone() };
                        if ui.selectable_label(k == cur, label).clicked() {
                            pick = Some(k);
                        }
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Edit fabrics…").clicked() {
                        edit = true;
                    }
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
        let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        ctx.input(|i| {
            for (k, key) in keys.iter().enumerate() {
                if i.key_pressed(*key) && k < self.fabrics.len() {
                    pick = Some(k);
                }
            }
            if i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter) {
                close = true;
            }
        });
        if let Some(k) = pick {
            self.set_pieces_fabric(&ids, k);
            close = true;
        }
        if edit {
            self.tab = Tab::Fabric;
            self.show_sidebar = true;
            close = true;
        }
        if close {
            self.color_pick = None;
        }
    }

    /// F4: set the direction (any angle) of the selected pieces.
    fn dir_window(&mut self, ctx: &egui::Context) {
        let Some((ids, _)) = self.dir_pick.clone() else { return };
        let ids: Vec<usize> = ids.into_iter().filter(|&i| i < self.islands.len()).collect();
        if ids.is_empty() {
            self.dir_pick = None;
            return;
        }
        let cur = self.islands[ids[0]].angle.to_degrees().rem_euclid(360.0);
        let mut set: Option<Option<f64>> = None;
        let mut done = false;
        let mut cancel = false;
        egui::Window::new(format!("Direction · {}", self.targets_title(&ids)))
            .id(egui::Id::unique("dir_pick_window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let mut deg = cur;
                    // not focused on open: drag it right away
                    let r = ui.add(egui::DragValue::new(&mut deg).speed(1.0).suffix("°").max_decimals(1));
                    if r.changed() {
                        set = Some(Some(deg));
                    }
                    for d in [-10.0, 10.0] {
                        if ui.small_button(format!("{d:+.0}°")).clicked() {
                            set = Some(Some(cur + d));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    for d in [-90.0, 0.0, 90.0, 180.0] {
                        if ui.selectable_label((cur - f64::rem_euclid(d, 360.0)).abs() < 0.05, format!("{d:.0}°")).clicked() {
                            set = Some(Some(d));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Automatic").on_hover_text("Follow the layout setting again").clicked() {
                        set = Some(None);
                    }
                    if ui.button("OK").clicked() {
                        done = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        ctx.input(|i| {
            if i.key_pressed(Key::Enter) {
                done = true;
            }
            if i.key_pressed(Key::Escape) {
                cancel = true;
            }
        });
        if let Some(d) = set {
            for &i in &ids {
                self.set_piece_dir(i, d);
            }
        }
        if cancel {
            if let Some(s) = self.undo.pop() {
                let sel = self.isl_sel.clone();
                self.restore(s);
                self.isl_sel = sel;
            }
            self.dir_pick = None;
        } else if done {
            self.dir_pick = None;
        } else {
            self.dir_pick = Some((ids, false));
        }
    }

    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some((i, mut text, focus)) = self.rename.take() else { return };
        if i >= self.islands.len() {
            return;
        }
        let mut done = false;
        let mut cancel = false;
        egui::Window::new("Rename piece")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(220.0));
                if focus {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = true;
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        done = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if done {
            self.islands[i].name = text;
            self.message = format!("Renamed to {}", self.piece_label(i));
        } else if !cancel {
            self.rename = Some((i, text, false));
        }
    }
}
