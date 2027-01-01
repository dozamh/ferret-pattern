//! The window: Blender-style top bar, tool shelf (T), sidebar (N), a 3D viewport for cutting
//! seams and a real-space pattern editor showing the pieces on the fabric.

mod avatar;
mod editors;
mod link;
mod print_preview;
mod capture;
mod curves;
mod play;
mod calibrate;
mod fur;
mod packing;
mod point;
mod shelf;
mod twin;

use crate::io;
use crate::mesh::{self, Mesh, Sample, Unit};
use crate::pattern::{self, Canvas, CanvasKind, Fabric, FabricSettings, Join, Mark, Orient, SeamChain};
use crate::surface::Surf;
use crate::unfold::{self, FlatParams, Island, V2};
use crate::view3d::Camera;
use egui::{Color32, Key, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
enum Shade3 {
    /// no colours
    Solid,
    /// every piece in its own random colour
    Random,
    /// fabric colours (and marking regions)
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
    /// drag on a piece to set which way its grain / fur runs
    Grain,
    /// draw a line on the model: it is cut there
    Seam,
    /// show one place in both views
    Point,
}
/// How the lines are drawn.
#[derive(Clone, Copy, PartialEq)]
enum DrawMode {
    /// drag freehand, or click points for a smooth curve
    Draw,
    /// click points, straight between them
    Straight,
    /// drag across the model: a line all the way around it
    Around,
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
    Model,
    /// a line on the model: its point, or the place on it (leg, share of it)
    Curve { ci: usize, k: Option<usize>, leg: usize, f: f64, cross: Option<crate::drawn::OnCurve> },
}

/// What comes after the question about unsaved work.
#[derive(Clone, PartialEq)]
enum After {
    New,
    Open(std::path::PathBuf),
    Sample(Sample),
    /// the garment that waits in `arrived`, as a project of its own
    Arrived,
    Quit,
}

enum Modal {
    Grab { start: Pos2, orig: Vec<(usize, V2)> },
    Rotate { center: V2, start: f64, orig: Vec<(usize, f64, V2)> },
}

/// Everything an undo step brings back. The models are shared, not copied.
#[derive(Clone)]
struct Snapshot {
    mesh: Arc<Mesh>,
    subd: Vec<Arc<Mesh>>,
    cs: crate::drawn::CurveState,
    seams: Vec<bool>,
    islands: Vec<Island>,
    unfolded: bool,
    fabrics: Vec<Fabric>,
    fit: Option<Arc<crate::fit::Fit>>,
    photos: Vec<Arc<crate::scan::Photo>>,
}

/// A subdivision running in the background: the levels it made, and the model it started from.
pub(super) struct BgSubd {
    rx: std::sync::mpsc::Receiver<Vec<Mesh>>,
    start: Arc<Mesh>,
    smooth: bool,
    auto: bool,
}

/// Models with fewer faces are refined in the background after import so drawn lines cut
/// them cleanly (simple subdivision: the shape and size stay exactly the same).
const AUTO_SUBD_FACES: usize = 3000;

/// Flat shapes of the pieces before the model was cut again, found by geometry, so pieces a
/// new line does not touch keep their shape instead of being unwrapped again.
pub(super) struct GeoKeep {
    q: f64,
    /// triangle centre -> (old piece, corner positions with their flat points, old local triangle)
    map: HashMap<[i64; 3], (usize, [([i64; 3], V2); 3], usize)>,
    counts: Vec<usize>,
    /// flat place on the fabric of each old piece's points and middle, to put it back there
    spots: Vec<(HashMap<[i64; 3], V2>, V2)>,
}

fn qkey(p: mesh::V3, q: f64) -> [i64; 3] {
    [(p[0] / q).round() as i64, (p[1] / q).round() as i64, (p[2] / q).round() as i64]
}

/// How many steps Ctrl Z can go back.
const UNDO_STEPS: usize = 300;
/// Faces kept in undo steps, all together (keeps the memory within bounds on dense models).
const UNDO_FACES: usize = 3_000_000;
/// Strands drawn on the whole model by the fur preview at 100% density.
const FUR_BUDGET: f64 = 40000.0;

enum Drag3 {
    None,
    Orbit,
    Pan,
    Zoom,
    Box(Pos2),
    Gizmo,
    /// grain tool: triangle under the press and where it started
    Grain { tri: usize, from: Pos2 },
    /// freehand line on the surface
    Stroke,
    /// a line across the model, cut all the way around
    Around { from: Pos2 },
    /// moving point k of line ci
    EditPt { ci: usize, k: usize },
    /// moving one end (side 0 in, 1 out) of the handles of point k of line ci
    EditHandle { ci: usize, k: usize, side: usize },
    /// pulling line ci at a place without a point (leg, share of it)
    Pull { ci: usize, leg: usize, f: f64 },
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
    /// the model cut along the seams; `surf` is the uncut one
    mesh: Arc<Mesh>,
    surf: Arc<Surf>,
    seams: Vec<bool>,
    islands: Vec<Island>,
    isl_sel: Vec<bool>,
    tri_island: Vec<(usize, usize)>,
    chains: Vec<SeamChain>,
    marks: Vec<Mark>,
    overlaps: Vec<(usize, usize)>,
    outside: Vec<usize>,
    /// where each piece covers itself when it lies flat, in its own coordinates
    crossed: Vec<Vec<Vec<V2>>>,
    unfolded: bool,
    /// parts closed all around: they have no flat shape until a line opens them
    shut: usize,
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
    /// off: only markings show on the model
    show_seams: bool,
    show_nav_gizmo: bool,
    emulate_mmb: bool,
    tool: Tool,
    sym_on: bool,
    sym_axis: usize,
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
    canvases: Vec<Canvas>,
    sheets: Vec<Vec<(usize, usize)>>,
    joins: Vec<Join>,
    /// paper copy sheets above roll fabrics that are also printed
    previews: Vec<Option<Canvas>>,
    copy_sheets: Vec<Vec<(usize, usize)>>,
    copy_bad: Vec<usize>,
    /// uncut models of the lower subdivision levels, last = one level down
    subd_stack: Vec<Arc<Mesh>>,
    subd_smooth: bool,
    bg_subd: Option<BgSubd>,
    /// packing in the background
    pack_job: Option<packing::PackJob>,
    geo_keep: Option<GeoKeep>,
    /// per triangle of the model cut again: which way the fabric ran there before the cut
    grain_keep: Vec<Option<mesh::V3>>,
    /// a model waiting for its real size to be confirmed before it comes in
    calib: Option<calibrate::Calib>,
    /// target bounding box size of the model (cm) and whether the sides keep their ratio
    scale_target: [f64; 3],
    scale_lock: bool,
    show_side_len: bool,
    show_bbox: bool,
    fab_undo_open: bool,
    printer_dirty: bool,
    show_print: bool,
    show_fur: bool,
    /// lines drawn freely on the model
    cs: crate::drawn::CurveState,
    drawing: Option<curves::Drawing>,
    sel_curve: Option<usize>,
    /// picked point of the picked curve
    sel_point: Option<usize>,
    /// picked stretches of a line: the line, and a place on each of them
    sel_parts: (usize, Vec<crate::mesh::V3>),
    /// where the lines cross, for the line looked at last
    part_cache: std::cell::RefCell<Option<(Vec<crate::drawn::Curve>, usize, Arc<Vec<curves::Part>>)>>,
    /// soft shading: per triangle corner normals, with the model they were made for
    smooth_cache: std::cell::RefCell<(u64, Vec<[[f32; 3]; 3]>)>,
    /// drag of a point, handle or line in progress
    edit: Option<curves::Edit>,
    /// where the dragged point snaps
    magnet: Option<curves::Target>,
    hover_curve: Option<usize>,
    /// picked opening line (added automatically)
    sel_opening: Option<usize>,
    /// ends of seams that stop inside a piece: (line, point)
    loose: Vec<(usize, usize)>,
    pieces_n: usize,
    recut_ms: f32,
    panel_rect: Rect,
    /// the center line on the uncut model, with the axis it was made for
    center_cache: std::cell::RefCell<Option<(usize, Arc<Vec<[mesh::V3; 2]>>)>>,
    /// layers of cloth over each face of the uncut model
    layer_cache: std::cell::RefCell<Option<(usize, Arc<Vec<u8>>)>>,
    path_cache: std::cell::RefCell<Vec<(crate::drawn::Curve, Option<Arc<crate::drawn::CurvePath>>)>>,
    markings: Vec<(usize, V2, V2)>,
    /// Point tool: the place pointed at, and the one left there by a click
    probe: Option<mesh::V3>,
    probe_set: Option<mesh::V3>,
    cut_cache: std::cell::RefCell<Option<Arc<Surf>>>,
    /// ambient light for the fur preview: at the model's own vertices, and at the cut model's
    fur_cache: std::cell::RefCell<(LightOf, LightOf)>,
    /// colour of the fabric being added from the tool shelf
    new_color: Color32,
    /// grain arrows on the model: (piece, places along it with the way the surface faces there)
    grain_lines: Vec<(usize, Vec<(mesh::V3, mesh::V3)>)>,
    draw_mode: DrawMode,
    print_job: usize,
    print_zoom: f64,
    logo: Option<egui::TextureHandle>,
    drag3: Drag3,
    drag2: Drag2,
    hover_piece: Option<usize>,
    hover_area: Area,
    fabric_len: f64,
    frame_uv_pending: bool,
    project_path: Option<std::path::PathBuf>,
    pub shot: Option<Shot>,
    /// the Ferret Capture window opened from here
    capture: Option<link::Link>,
    /// the photos that window had last, as far as known here (photo, its notes)
    capture_has: Vec<(String, String)>,
    /// the photos behind the pieces from photos, to change them in Capture again
    photos: Vec<Arc<crate::scan::Photo>>,
    /// and the Ferret Fit window
    avatar: Option<link::Link>,
    /// the garment from Ferret Fit in this project, as it arrived
    fit: Option<Arc<crate::fit::Fit>>,
    /// another one that waits for an answer: what to do with it
    arrived: Option<Box<avatar::Arrived>>,
    /// the Ferret Fit project that window had last, as far as known here
    avatar_doc: String,
    /// the work as it was last saved or opened
    saved: u64,
    /// the question about unsaved work is up; what follows it
    ask: Option<After>,
    /// waiting for Ferret Capture to close before this window does
    quitting: Option<std::time::Instant>,
    quit_ok: bool,
    /// the window was closed while it was minimized
    close_asked: bool,
    /// scripted input (--play)
    play: Option<play::Play>,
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

/// Light at the vertices of a model.
type LightOf = Option<(Arc<Mesh>, Arc<Vec<f32>>)>;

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

/// A drawing pin.
fn paint_pin(p: &egui::Painter, c: Pos2, k: f32, col: Color32) {
    let at = |x: f32, y: f32| c + Vec2::new(x, y) * k;
    p.add(egui::Shape::convex_polygon(vec![at(-3.5, -7.0), at(3.5, -7.0), at(2.4, -1.5), at(-2.4, -1.5)], col, Stroke::NONE));
    p.line_segment([at(-5.0, -1.0), at(5.0, -1.0)], Stroke::new(1.8 * k, col));
    p.line_segment([at(0.0, -1.0), at(0.0, 7.0)], Stroke::new(1.5 * k, col));
}

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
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
        let (mesh, seam_list) = match which {
            Some(w) => mesh::sample(w),
            None => (Mesh::build("No model", Vec::new(), Vec::new()), Vec::new()),
        };
        let mesh = Arc::new(mesh);
        let mut app = App {
            seams: vec![false; mesh.edges.len()],
            surf: Arc::new(Surf::new(mesh.clone())),
            mesh,
            islands: Vec::new(),
            isl_sel: Vec::new(),
            tri_island: Vec::new(),
            chains: Vec::new(),
            marks: Vec::new(),
            overlaps: Vec::new(),
            outside: Vec::new(),
            crossed: Vec::new(),
            unfolded: false,
            shut: 0,
            live_unwrap: true,
            cam: Camera::default(),
            uv_center: [75.0, -40.0],
            uv_zoom: 4.0,
            uv_rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)),
            model_unit: Unit::Cm,
            unit: Unit::Cm,
            fabric: FabricSettings { width: 150.0, margin: 1.0, allowance: 1.0, gap: 0.0, orient: Orient::KeepGrain, length: None, printer: pattern::Printer::default() },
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
            show_seams: true,
            show_nav_gizmo: true,
            emulate_mmb: false,
            tool: Tool::Select,
            sym_on: true,
            sym_axis: 0,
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
            canvases: Vec::new(),
            sheets: Vec::new(),
            joins: Vec::new(),
            previews: Vec::new(),
            copy_sheets: Vec::new(),
            copy_bad: Vec::new(),
            subd_stack: Vec::new(),
            subd_smooth: true,
            bg_subd: None,
            pack_job: None,
            geo_keep: None,
            grain_keep: Vec::new(),
            calib: None,
            scale_target: [0.0; 3],
            scale_lock: true,
            show_side_len: false,
            show_bbox: false,
            fab_undo_open: false,
            printer_dirty: false,
            show_print: false,
            show_fur: false,
            cs: Default::default(),
            drawing: None,
            sel_curve: None,
            sel_parts: (0, Vec::new()),
            part_cache: Default::default(),
            sel_point: None,
            smooth_cache: Default::default(),
            edit: None,
            magnet: None,
            hover_curve: None,
            sel_opening: None,
            loose: Vec::new(),
            pieces_n: 0,
            recut_ms: 0.0,
            panel_rect: Rect::NOTHING,
            path_cache: Default::default(),
            center_cache: Default::default(),
            layer_cache: Default::default(),
            markings: Vec::new(),
            probe: None,
            probe_set: None,
            cut_cache: Default::default(),
            fur_cache: Default::default(),
            new_color: Color32::from_rgb(PALETTE[6][0], PALETTE[6][1], PALETTE[6][2]),
            grain_lines: Vec::new(),
            draw_mode: DrawMode::Draw,
            print_job: 0,
            print_zoom: 1.0,
            logo: None,
            drag3: Drag3::None,
            drag2: Drag2::None,
            hover_piece: None,
            hover_area: Area::Other,
            fabric_len: 0.0,
            frame_uv_pending: true,
            project_path: None,
            shot,
            capture: None,
            avatar: None,
            fit: None,
            arrived: None,
            avatar_doc: String::new(),
            capture_has: Vec::new(),
            photos: Vec::new(),
            saved: 0,
            ask: None,
            quitting: None,
            quit_ok: false,
            close_asked: false,
            play: None,
        };
        app.set_mesh(app.mesh.clone(), seam_list);
        if auto {
            app.suggest_seams();
        }
        let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        app.play = arg("--play").and_then(|p| play::Play::load(&p));
        if let Some(p) = arg("--open") {
            app.open_path(std::path::Path::new(&p));
        }
        if let Some(d) = arg("--avatar-from") {
            app.avatar = Some(link::Link::joined(avatar::NAME, d.into()));
        }
        if let Some(d) = arg("--capture-from") {
            app.capture = Some(link::Link::joined(capture::NAME, d.into()));
        }
        if let Some(n) = arg("--sync-subd").and_then(|v| v.parse::<usize>().ok()) {
            for _ in 0..n {
                let (new, _) = app.surf.mesh.subdivide(false);
                app.apply_subdivision(new, false, false);
            }
        }
        if args.iter().any(|a| a == "--demo-curves") {
            app.demo_curves();
            app.tool = Tool::Select;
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
        if args.iter().any(|a| a == "--accept-size") {
            app.finish_import();
        }
        if args.iter().any(|a| a == "--demo-calibrate") {
            let (m, _) = mesh::sample(Sample::Beanie);
            app.calib = Some(calibrate::Calib::new(m, "beanie_scan".into(), Unit::Mm));
        }
        if args.iter().any(|a| a == "--demo-grain") {
            app.demo_grain();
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
        if args.iter().any(|a| a == "--print-preview") {
            app.show_print = true;
        }
        if let Some(p) = arg("--export-pdf") {
            app.export_pdf(Some(p.into()));
            eprintln!("{}", app.message);
        }
        if args.iter().any(|a| a == "--fur") {
            for (k, fb) in app.fabrics.iter_mut().enumerate() {
                fb.pile.length = if k == 0 { 1.5 } else { 4.0 };
            }
            app.show_fur = true;
            app.fab_open = Some(0);
        }
        if args.iter().any(|a| a == "--pieces-mode") {
            if let Some(s) = app.isl_sel.first_mut() {
                *s = true;
            }
        }
        app
    }

    // ------------------------------------------------------------ model & state

    /// Start with a new model. `seam_list`: mesh edges to cut (samples), turned into curves.
    fn set_mesh(&mut self, mesh: Arc<Mesh>, seam_list: Vec<usize>) {
        // pieces from photos do not belong to a model: they stay
        let scans: Vec<Island> = self.islands.iter().filter(|i| i.scan.is_some()).cloned().collect();
        self.reset_model(mesh);
        self.islands = scans;
        self.project_path = None;
        self.cs.curves = crate::drawn::from_edges(&self.surf, &seam_list, 0.0, &mut self.cs.next_group);
        let (lo, hi) = self.mesh.bounds();
        if self.mesh.pos.is_empty() {
            self.cam.frame([-30.0, -30.0, 0.0], [30.0, 30.0, 40.0]);
        } else {
            self.cam.frame(lo, hi);
        }
        self.after_islands_changed();
        self.recut(None);
        if self.mesh.polys.is_empty() {
            self.message = "Open a model to start: File ▸ Open (OBJ, STL, FBX or a saved project), or drop a file on the window".into();
        } else {
            self.message = format!("{} is unwrapped as it is · pick Draw (K) and draw on the model where you want to cut it{}", self.mesh.name, self.not_flat());
        }
        self.frame_uv_pending = true;
        // pieces from photos that stayed are still work to save
        self.saved = 0;
        if self.islands.iter().all(|i| i.scan.is_none()) {
            self.mark_saved();
        }
    }

    /// Forget everything about the last model and show this one, uncut.
    fn reset_model(&mut self, mesh: Arc<Mesh>) {
        self.mesh = mesh.clone();
        self.seams = vec![false; mesh.edges.len()];
        self.subd_stack.clear();
        self.fit = None;
        self.cs = Default::default();
        self.cs.poly_base = (0..mesh.polys.len()).collect();
        self.set_base(mesh);
        self.pieces_n = crate::drawn::piece_count(&self.mesh, &self.seams);
        self.loose.clear();
        self.drop_picks();
        self.undo.clear();
        self.redo.clear();
        self.islands.clear();
        self.isl_sel.clear();
        self.probe = None;
        self.probe_set = None;
        self.chains.clear();
        self.marks.clear();
        self.unfolded = false;
        self.shut = 0;
        self.fabric_len = 0.0;
        self.sync_scale_target();
    }

    /// Nothing is being drawn, dragged or picked any more.
    fn drop_picks(&mut self) {
        self.drawing = None;
        self.edit = None;
        self.magnet = None;
        self.sel_curve = None;
        self.sel_point = None;
        self.sel_opening = None;
        self.hover_curve = None;
    }

    fn sync_scale_target(&mut self) {
        let (lo, hi) = self.mesh.bounds();
        self.scale_target = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    }

    /// A direction was given to this piece and it lies flat: every part of it has a clear grain,
    /// which the pieces cut from it inherit.
    fn has_grain_map(isl: &Island) -> bool {
        isl.dir.is_some() && isl.scan.is_none() && isl.uv.len() == isl.vert_global.len() && isl.lies_flat()
    }

    /// Swap in the model cut again (or scaled) with its seams, keeping each piece's name,
    /// fabric, direction and flip. `parent[p]` = polygon of the old model that new polygon p
    /// came from. `show`: whether the pattern is shown.
    fn replace_mesh(&mut self, mesh: Arc<Mesh>, seams: Vec<bool>, parent: Vec<usize>, show: bool) {
        let old = std::mem::replace(&mut self.mesh, mesh);
        self.geo_keep = None;
        if self.unfolded {
            let (lo, hi) = old.bounds();
            let q = (mesh::len(mesh::sub(hi, lo)) * 1e-6).max(1e-9);
            let mut map = HashMap::new();
            let mut spots = Vec::with_capacity(self.islands.len());
            for (ii, isl) in self.islands.iter().enumerate() {
                if isl.uv.len() != isl.vert_global.len() {
                    spots.push((HashMap::new(), isl.offset));
                    continue;
                }
                let (a, b) = isl.bbox_world();
                let pts = isl.vert_global.iter().enumerate().filter_map(|(i, &v)| old.pos.get(v).map(|&p| (qkey(p, q), isl.world_uv(i)))).collect();
                spots.push((pts, [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]));
                for (lt, &t) in isl.tris.iter().enumerate() {
                    let (Some(tv), Some(c)) = (old.tris.get(t), isl.corner.get(lt)) else { continue };
                    let ps = [old.pos[tv[0]], old.pos[tv[1]], old.pos[tv[2]]];
                    let cen = mesh::scale(mesh::add(mesh::add(ps[0], ps[1]), ps[2]), 1.0 / 3.0);
                    map.insert(qkey(cen, q), (ii, [(qkey(ps[0], q), isl.uv[c[0]]), (qkey(ps[1], q), isl.uv[c[1]]), (qkey(ps[2], q), isl.uv[c[2]])], lt));
                }
            }
            self.geo_keep = Some(GeoKeep { q, map, counts: self.islands.iter().map(|i| i.tris.len()).collect(), spots });
        }
        let mut poly_isl = vec![usize::MAX; old.polys.len()];
        let mut poly_up: Vec<Option<mesh::V3>> = vec![None; old.polys.len()];
        for (ii, isl) in self.islands.iter().enumerate() {
            let set = Self::has_grain_map(isl);
            for (lt, &t) in isl.tris.iter().enumerate() {
                if let Some(&p) = old.tri_poly.get(t) {
                    poly_isl[p] = ii;
                    if set && poly_up[p].is_none() {
                        poly_up[p] = isl.up_on(&old, lt);
                    }
                }
            }
        }
        self.grain_keep = self.mesh.tri_poly.iter().map(|&np| parent.get(np).and_then(|&op| poly_up.get(op)).copied().flatten()).collect();
        for isl in self.islands.iter_mut().filter(|i| i.scan.is_none()) {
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
        self.seams = seams;
        self.seams.resize(self.mesh.edges.len(), false);
        if show {
            self.unwrap_all_ex(false, true);
        } else {
            self.geo_keep = None;
            self.grain_keep.clear();
            self.islands.retain(|i| i.scan.is_some());
            self.isl_sel.clear();
            self.unfolded = false;
            self.after_islands_changed();
            self.fabric_len = 0.0;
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
        let smooth = self.subd_smooth;
        self.start_bg_subd(1, smooth, false);
    }

    /// Refine the surface in the background: `levels` subdivisions (auto: until the model is
    /// dense enough for drawn lines to cut it cleanly). The window keeps working meanwhile.
    pub(super) fn start_bg_subd(&mut self, levels: usize, smooth: bool, auto: bool) {
        if self.bg_subd.is_some() || self.mesh.polys.is_empty() {
            return;
        }
        let start = self.surf.mesh.clone();
        let first = start.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let mut cur: Arc<Mesh> = first;
            for _ in 0..levels {
                if auto && cur.polys.len() >= AUTO_SUBD_FACES {
                    break;
                }
                if cur.polys.len() * 4 > 150_000 {
                    break;
                }
                let (new, _) = cur.subdivide(smooth);
                out.push(new.clone());
                cur = Arc::new(new);
            }
            let _ = tx.send(out);
        });
        self.bg_subd = Some(BgSubd { rx, start, smooth, auto });
    }

    /// Apply a finished background subdivision (when the model did not change meanwhile).
    pub(super) fn poll_bg_subd(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.bg_subd else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
        if self.edit.is_some() || self.drawing.as_ref().is_some_and(|d| !d.stroke.is_empty()) {
            return;
        }
        let levels = match job.rx.try_recv() {
            Ok(l) => l,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => Vec::new(),
        };
        let job = self.bg_subd.take().unwrap();
        if !Arc::ptr_eq(&job.start, &self.surf.mesh) {
            // the model changed while refining: start again from the new one
            if job.auto {
                self.start_bg_subd(4, job.smooth, true);
            }
            return;
        }
        if levels.is_empty() {
            if !job.auto {
                self.message = "The model is already very dense: subdividing again would make it too heavy".into();
            }
            return;
        }
        let keep_msg = self.message.clone();
        let clean = job.auto && !self.unsaved();
        for new in levels {
            self.apply_subdivision(new, job.smooth, !job.auto);
        }
        if job.auto {
            self.message = format!("{keep_msg} · surface refined in the background ({} faces)", self.mesh.polys.len());
            if clean {
                self.mark_saved();
            }
        }
    }

    /// Go one level up: the curves move onto the finer model and cut it again.
    fn apply_subdivision(&mut self, new: Mesh, smooth: bool, undo: bool) {
        if undo {
            self.push_undo();
        }
        let old = self.surf.mesh.clone();
        // every corner of an old polygon became one new polygon, in order
        let map: Vec<usize> = old.polys.iter().enumerate().flat_map(|(pi, p)| std::iter::repeat_n(pi, p.len())).collect();
        self.subd_stack.push(old);
        self.rebase(Arc::new(new), &map);
        self.message = format!("Subdivided ({}) · {} faces · seams kept", if smooth { "smooth" } else { "simple" }, self.surf.mesh.polys.len());
    }

    fn unsubdivide(&mut self) {
        let before = self.snapshot();
        let Some(low) = self.subd_stack.pop() else {
            self.message = "Nothing to go back to: unsubdivide returns to levels made with Subdivide".into();
            return;
        };
        self.push_snapshot(before);
        let mut start = 0;
        let map: Vec<usize> = low
            .polys
            .iter()
            .map(|p| {
                let s = start;
                start += p.len();
                s
            })
            .collect();
        self.rebase(low, &map);
        self.message = format!("Back one level · {} faces · seams kept", self.surf.mesh.polys.len());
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
        self.push_undo();
        for m in self.subd_stack.iter_mut() {
            *m = Arc::new(m.scaled(s, c));
        }
        // curves sit on the uncut model by triangle and weights: scaling keeps them in place
        let base = Arc::new(self.surf.mesh.scaled(s, c));
        self.set_base(base);
        if let Some(f) = self.fit.as_mut() {
            let f = Arc::make_mut(f);
            f.mesh = Arc::new(f.mesh.scaled(s, c));
        }
        for h in self.cs.curves.iter_mut().flat_map(|c| c.handles.iter_mut()) {
            if let Some((a, b)) = h.set.as_mut() {
                for k in 0..3 {
                    a[k] *= s[k];
                    b[k] *= s[k];
                }
            }
        }
        for a in self.islands.iter_mut().filter_map(|i| i.grain_at.as_mut()) {
            for k in 0..3 {
                a[k] = c[k] + (a[k] - c[k]) * s[k];
            }
        }
        self.drawing = None;
        self.recut(None);
        self.sync_scale_target();
        let (lo, hi) = self.mesh.bounds();
        self.cam.frame(lo, hi);
        self.message = format!("Model is now {} × {} × {}", self.fmt_len(hi[0] - lo[0]), self.fmt_len(hi[1] - lo[1]), self.fmt_len(hi[2] - lo[2]));
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            mesh: self.mesh.clone(),
            subd: self.subd_stack.clone(),
            cs: self.cs.clone(),
            seams: self.seams.clone(),
            islands: self.islands.clone(),
            unfolded: self.unfolded,
            fabrics: self.fabrics.clone(),
            fit: self.fit.clone(),
            photos: self.photos.clone(),
        }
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
        let mut faces = 0;
        let mut keep = self.undo.len();
        for i in (0..self.undo.len()).rev() {
            if self.undo.get(i + 1).is_none_or(|n| !Arc::ptr_eq(&n.mesh, &self.undo[i].mesh)) {
                faces += self.undo[i].mesh.tris.len();
            }
            if faces > UNDO_FACES && self.undo.len() - i > 20 {
                break;
            }
            keep = i;
        }
        self.undo.drain(..keep);
        self.redo.clear();
    }

    fn restore(&mut self, s: Snapshot) {
        self.drop_picks();
        self.mesh = s.mesh;
        self.subd_stack = s.subd;
        self.cs = s.cs;
        self.fit = s.fit;
        self.photos = s.photos;
        if let Some(b) = self.cs.base.clone().filter(|b| !Arc::ptr_eq(b, &self.surf.mesh)) {
            self.set_base(b);
        }
        self.seams = s.seams;
        self.islands = s.islands;
        self.unfolded = s.unfolded;
        if !s.fabrics.is_empty() {
            self.fabrics = s.fabrics;
        }
        self.isl_sel = vec![false; self.islands.len()];
        // the places of the pieces belong to those fabrics, not to the canvases shown until now
        self.canvases.clear();
        self.sync_scale_target();
        self.curves_restored();
        self.after_islands_changed();
    }

    fn do_undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let cur = self.snapshot();
            self.redo.push(cur);
            self.restore(s);
            self.message = format!("Undo ({} more)", self.undo.len());
        }
    }

    fn do_redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let cur = self.snapshot();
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
        // sides cut along a relief seam have their own allowance
        let mut relief: Vec<bool> = Vec::new();
        for (e, _) in self.cs.seam_tags().filter(|x| x.1 == crate::drawn::Tag::Relief) {
            relief.resize(self.mesh.edges.len(), false);
            if let Some(x) = relief.get_mut(e) {
                *x = true;
            }
        }
        for isl in self.islands.iter_mut() {
            if isl.fabric >= n {
                isl.fabric = 0;
            }
            let fb = &self.fabrics[isl.fabric];
            isl.color = Some(fb.color);
            isl.allow = Some(if isl.scan.as_ref().is_some_and(|s| s.cut) { 0.0 } else { fb.allowance });
            isl.relief_allow = fb.relief;
            isl.relief.clear();
            if !relief.is_empty() {
                isl.relief.extend(isl.bedges.iter().filter(|b| relief.get(b.2) == Some(&true)).map(|b| (b.0, b.1)));
                isl.relief.sort_unstable();
            }
        }
    }

    /// Name for files and printed sheets.
    fn title(&self) -> String {
        if self.mesh.polys.is_empty() { "Photo pattern".into() } else { self.mesh.name.clone() }
    }

    /// There is something on the fabric: pieces of the model, or pieces from photos.
    fn has_pattern(&self) -> bool {
        !self.islands.is_empty()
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
        self.markings = curves::marking_segments(&self.mesh, &self.islands, &self.tri_island, &self.cs.mark);
        self.scan_marks();
        self.grain_lines = (0..self.islands.len()).filter_map(|i| self.grain_line(i).map(|l| (i, l))).collect();
        self.refresh_canvases();
        let (o, out) = pattern::check_layout(&self.islands, &self.fabric, &self.canvases);
        self.overlaps = o;
        self.outside = out;
        self.crossed = self.islands.iter().map(pattern::self_cross).collect();
    }

    /// Unwrap every piece. `keep` keeps pieces whose faces did not change exactly where they
    /// are (live unwrap after a cut), and only lays the new pieces out.
    fn unwrap_all_ex(&mut self, undo: bool, keep: bool) {
        if undo {
            self.push_undo();
        }
        let tm = std::env::var("FP_TIME").is_ok();
        let t0 = std::time::Instant::now();
        if self.cs.open_anyway {
            unfold::ensure_flat_pieces(&self.mesh, &mut self.seams);
        }
        if tm { eprintln!("  ensure_flat {:?}", t0.elapsed()); }
        let geo = self.geo_keep.take().filter(|_| keep);
        let (old, scans): (Vec<Island>, Vec<Island>) = std::mem::take(&mut self.islands).into_iter().partition(|i| i.scan.is_none());
        let mut old_of_tri = vec![usize::MAX; self.mesh.tris.len()];
        let mut up = std::mem::take(&mut self.grain_keep);
        up.resize(self.mesh.tris.len(), None);
        for (oi, isl) in old.iter().enumerate() {
            let set = Self::has_grain_map(isl);
            for (lt, &t) in isl.tris.iter().enumerate() {
                old_of_tri[t] = oi;
                if set {
                    up[t] = isl.up_on(&self.mesh, lt);
                }
            }
        }
        let t0 = std::time::Instant::now();
        let mut islands = unfold::build_islands(&self.mesh, &self.seams);
        // a part closed all around has no flat shape until a line opens it
        let all = islands.len();
        islands.retain(|i| !i.loops.is_empty());
        self.shut = all - islands.len();
        if tm { eprintln!("  build_islands {:?}", t0.elapsed()); }
        let t0 = std::time::Instant::now();
        let mut kept = vec![false; islands.len()];
        let mut matched = vec![false; islands.len()];
        let mut from = vec![usize::MAX; islands.len()];
        let mut stay: Vec<Option<usize>> = vec![None; islands.len()];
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
            let same = (keep || o.pin) && n == islands[ni].tris.len() && n == o.tris.len() && o.uv.len() == islands[ni].uv.len();
            let isl = &mut islands[ni];
            isl.fabric = o.fabric;
            isl.dir = o.dir;
            isl.grain3 = o.grain3;
            isl.grain_at = o.grain_at;
            isl.grain = o.grain;
            isl.pin = o.pin;
            let first = !name_taken[oi];
            if first {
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
                isl.sort_loops();
                kept[ni] = true;
            } else if let Some(g) = geo.as_ref().filter(|g| g.counts.get(oi) == Some(&isl.tris.len())) {
                // same faces after the model was cut again elsewhere: keep its flat shape
                if Self::restore_shape(&self.mesh, isl, oi, g, o) {
                    isl.angle = o.angle;
                    isl.offset = o.offset;
                    isl.mirror = o.mirror;
                    isl.paper = o.paper;
                    isl.sort_loops();
                    kept[ni] = true;
                } else {
                    isl.mirror = o.mirror;
                }
            } else {
                // a piece keeps the side it was flipped to
                isl.mirror = o.mirror;
            }
            if first && !kept[ni] && (geo.is_some() || o.pin) {
                // reshaped: it stays where it was on the fabric
                stay[ni] = Some(oi);
                isl.angle = o.angle;
                isl.offset = o.offset;
                isl.paper = o.paper;
            }
            matched[ni] = true;
            from[ni] = oi;
        }
        for (i, isl) in islands.iter_mut().enumerate() {
            if !matched[i] {
                // a brand new piece: flipped if its fabric asks for it
                isl.mirror = self.fabrics.get(isl.fabric).map(|f| f.auto_flip).unwrap_or(false);
            }
        }
        // the pieces to unwrap are flattened side by side, one per processor core
        {
            let (mesh, flat) = (&self.mesh, &self.flat);
            let mut todo: Vec<&mut Island> = islands.iter_mut().enumerate().filter(|(i, _)| !kept[*i]).map(|(_, isl)| isl).collect();
            todo.sort_by_key(|isl| std::cmp::Reverse(isl.tris.len()));
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
            let mut lanes: Vec<Vec<&mut Island>> = (0..cores).map(|_| Vec::new()).collect();
            let mut load = vec![0usize; cores];
            for isl in todo {
                let k = (0..cores).min_by_key(|&k| load[k]).unwrap();
                load[k] += isl.tris.len();
                lanes[k].push(isl);
            }
            std::thread::scope(|sc| {
                for lane in lanes.into_iter().filter(|l| !l.is_empty()) {
                    sc.spawn(move || {
                        for isl in lane {
                            unfold::flatten(mesh, isl, flat);
                        }
                    });
                }
            });
        }
        // a grain that was set stays on the model: the new flat piece is turned to it
        for (i, isl) in islands.iter_mut().enumerate().filter(|(i, isl)| !kept[*i] && isl.dir.is_some()) {
            let m = &self.mesh;
            let drawn = isl.grain3.and_then(|g| isl.angle_for_grain(m, g, isl.grain_at));
            // where it was drawn it is read there. A piece cut off from that place takes the way
            // the fabric ran along it before the cut
            let here = isl.grain_at.is_some_and(|at| isl.gap_to(m, at) < self.surf.diag * 0.005);
            let ran = if here && drawn.is_some() { None } else { isl.angle_for(m, None, &|t| up[t].filter(|_| old_of_tri[t] == from[i])) };
            let Some(d) = ran.or(drawn) else { continue };
            isl.dir = Some(d);
            isl.angle = d.to_radians();
            if isl.grain3.is_some() && ran.is_some() {
                // its own arrow, in its middle
                if let Some((lt, w)) = isl.spot(m, None) {
                    if let Some(g) = isl.up_on(m, lt) {
                        (isl.grain3, isl.grain_at) = (Some(g), Some(isl.on_model(m, lt, w)));
                    }
                }
            }
        }
        // reshaped pieces go back over their old place, point by point where the shape is the same
        if let Some(g) = &geo {
            for (i, isl) in islands.iter_mut().enumerate() {
                let Some((pts, mid)) = stay[i].and_then(|oi| g.spots.get(oi)) else { continue };
                let (mut d, mut n) = ([0.0, 0.0], 0.0);
                for (k, &v) in isl.vert_global.iter().enumerate() {
                    if let Some(w) = pts.get(&qkey(self.mesh.pos[v], g.q)) {
                        let u = isl.world_uv(k);
                        d = [d[0] + w[0] - u[0], d[1] + w[1] - u[1]];
                        n += 1.0;
                    }
                }
                if n < 3.0 {
                    let (a, b) = isl.bbox_world();
                    d = [mid[0] - (a[0] + b[0]) * 0.5, mid[1] - (a[1] + b[1]) * 0.5];
                    n = 1.0;
                }
                isl.offset = [isl.offset[0] + d[0] / n, isl.offset[1] + d[1] / n];
            }
        }
        // the pieces from photos follow, as they are
        kept.extend(scans.iter().map(|_| true));
        stay.extend(scans.iter().map(|_| None));
        islands.extend(scans);
        if tm { eprintln!("  match+flatten {:?} (kept {}/{})", t0.elapsed(), kept.iter().filter(|k| **k).count(), kept.len()); }
        let t0 = std::time::Instant::now();
        self.islands = islands;
        self.isl_sel = vec![false; self.islands.len()];
        let fresh: Vec<bool> = (0..kept.len()).map(|i| !kept[i] && stay[i].is_none()).collect();
        let any_kept = fresh.iter().any(|&f| !f);
        self.sync_fabrics();
        self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, if keep && any_kept { Some(&fresh) } else { None });
        for i in (0..stay.len()).filter(|&i| stay[i].is_some()) {
            pattern::settle_piece(&mut self.islands, &self.fabric, &self.canvases, i);
        }
        self.unfolded = self.islands.iter().any(|i| i.scan.is_none());
        if tm { eprintln!("  pack {:?}", t0.elapsed()); }
        let t0 = std::time::Instant::now();
        self.after_islands_changed();
        if tm { eprintln!("  after {:?}", t0.elapsed()); }
        let worst = self.worst_stretch();
        self.message = format!(
            "Unwrapped {} piece{} · fabric needed {} · largest length change {:.1}%{}",
            self.islands.len(),
            if self.islands.len() == 1 { "" } else { "s" },
            self.fabric_size_text(),
            worst * 100.0,
            self.not_flat()
        );
    }

    /// Copy the flat shape of old piece `oi` onto `isl` when every face matches by position.
    fn restore_shape(m: &Mesh, isl: &mut Island, oi: usize, g: &GeoKeep, old: &Island) -> bool {
        let mut uv: Vec<Option<V2>> = vec![None; isl.vert_global.len()];
        let mut stretch = vec![1.0; isl.tris.len()];
        for (lt, &t) in isl.tris.iter().enumerate() {
            let tv = m.tris[t];
            let ps = [m.pos[tv[0]], m.pos[tv[1]], m.pos[tv[2]]];
            let cen = mesh::scale(mesh::add(mesh::add(ps[0], ps[1]), ps[2]), 1.0 / 3.0);
            let Some((ii, corners, lt_old)) = g.map.get(&qkey(cen, g.q)) else { return false };
            if *ii != oi {
                return false;
            }
            for k in 0..3 {
                let pk = qkey(ps[k], g.q);
                let Some((_, w)) = corners.iter().find(|c| c.0 == pk) else { return false };
                let v = isl.corner[lt][k];
                match uv[v] {
                    Some(u) if (u[0] - w[0]).abs() + (u[1] - w[1]).abs() > 1e-6 => return false,
                    _ => uv[v] = Some(*w),
                }
            }
            stretch[lt] = old.stretch.get(*lt_old).copied().unwrap_or(1.0);
        }
        if uv.iter().any(|u| u.is_none()) {
            return false;
        }
        isl.uv = uv.into_iter().map(|u| u.unwrap()).collect();
        isl.stretch = stretch;
        true
    }

    /// Unwrap on request, as the model is: only the person's own lines cut it.
    fn unwrap_all(&mut self, undo: bool) {
        if self.mesh.polys.is_empty() {
            return;
        }
        if self.unfolded {
            self.unwrap_all_ex(undo, false);
            return;
        }
        if undo {
            self.push_undo();
        }
        self.unfolded = true;
        self.recut(None);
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
        if !self.has_pattern() {
            return;
        }
        self.push_undo();
        let only = if self.isl_sel.iter().any(|&s| s) && !self.isl_sel.iter().all(|&s| s) {
            Some(self.isl_sel.clone())
        } else {
            None
        };
        self.start_pack(only, None);
    }

    fn worst_stretch(&self) -> f64 {
        self.islands.iter().flat_map(|i| i.stretch.iter()).map(|&s| (s - 1.0).abs()).fold(0.0, f64::max)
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
        if self.has_pattern() {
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
            out.push(Mark { island: mk.island, pos: [d[0] + c.offset[0], d[1] + c.offset[1]], normal: rot(mk.normal), label: mk.label.clone(), edge: mk.edge });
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

    /// Grain tool: the grain of piece i (only that piece) runs along `g` where it was drawn.
    fn set_piece_grain(&mut self, i: usize, g: mesh::V3, at: Option<mesh::V3>) -> Option<f64> {
        let d = self.islands.get(i)?.angle_for_grain(&self.mesh, g, at)?;
        let isl = &mut self.islands[i];
        (isl.grain3, isl.grain_at, isl.grain) = (Some(g), at, true);
        self.set_piece_dir_ex(i, Some(d));
        Some(d)
    }

    /// A direction typed in by hand sets the grain; None goes back to no grain set.
    fn set_piece_dir(&mut self, i: usize, dir: Option<f64>) {
        if let Some(isl) = self.islands.get_mut(i) {
            isl.grain = dir.is_some();
            isl.grain3 = None;
            isl.grain_at = None;
        }
        self.set_piece_dir_ex(i, dir);
    }

    /// The piece was turned on the fabric: a grain that was set turns on the model with it.
    fn grain_follows(&mut self, i: usize) {
        let Some(isl) = self.islands.get(i) else { return };
        let g = isl.grain3.and(isl.spot(&self.mesh, isl.grain_at)).and_then(|(lt, _)| self.grain_dir(isl.tris[lt]));
        self.islands[i].grain3 = g;
    }

    fn set_piece_dir_ex(&mut self, i: usize, dir: Option<f64>) {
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
        // with the mirror on the pieces on the other side follow
        let both = self.with_twins(ids);
        let more = both.len() > ids.len();
        let ids = &both[..];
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
            "{} piece{} now cut from {}{}",
            ids.len(),
            if ids.len() == 1 { "" } else { "s" },
            self.fabrics[k].name,
            if more { " · the other side too (Mirror is on)" } else { "" }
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
        self.set_piece_dir_ex(i, Some(a));
        self.grain_follows(i);
        self.mirror_grain(&[i]);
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

    fn select_all_toggle(&mut self) {
        let all = self.isl_sel.iter().all(|&s| s);
        self.isl_sel.iter_mut().for_each(|s| *s = !all);
    }

    fn deselect(&mut self) {
        self.isl_sel.iter_mut().for_each(|s| *s = false);
        self.sel_curve = None;
        self.sel_point = None;
        self.sel_opening = None;
    }

    // ------------------------------------------------------------ files

    fn open_any(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Projects and models", &["fpat", "pfold", "obj", "fbx", "stl", "json", "avatar"])
            .add_filter("Ferret Pattern project", &["fpat", "pfold"])
            .add_filter("Models (OBJ, FBX, STL)", &["obj", "fbx", "stl"])
            .add_filter("Ferret Capture pieces", &["json"])
            .add_filter("Ferret Fit design", &["avatar"])
            .pick_file()
        else {
            return;
        };
        self.open_path(&path);
    }

    /// Open a file. A project or a model takes the place of the work on screen, so that is saved
    /// first if the person wants to; pieces from photos are added to it.
    fn open_path(&mut self, path: &std::path::Path) {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            self.open_now(path);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("avatar")) {
            // (it opens in Ferret Fit, so nothing here is replaced)
            self.open_design(path);
        } else {
            self.leave_for(After::Open(path.to_path_buf()));
        }
    }

    // ------------------------------------------------------------ unsaved work

    /// Everything in the project file but the pictures.
    fn project_text(&self) -> String {
        let mut text = io::save_project(
            &self.mesh,
            &self.seams,
            if self.has_pattern() { Some(&self.islands) } else { None },
            self.model_unit,
            self.unit,
            &self.fabric,
            &self.flat,
            &self.fabrics,
        );
        text.push_str(&crate::drawn::save_text(&self.cs));
        if let Some(f) = &self.fit {
            text.push_str(&crate::fit::save_text(f, &self.surf.mesh));
        }
        text.push_str(&crate::scan::save_photos(self.used_photos()));
        text
    }

    fn work_mark(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.project_text().hash(&mut h);
        h.finish()
    }

    /// The work as it is now is saved (or there is nothing worth saving yet).
    fn mark_saved(&mut self) {
        self.saved = self.work_mark();
    }

    /// Whether there is work that is not in a file.
    fn unsaved(&self) -> bool {
        self.saved != self.work_mark()
    }

    /// Leave the work on screen for something else: asks first when it is not saved.
    fn leave_for(&mut self, next: After) {
        if self.unsaved() {
            self.popup = None;
            self.ask = Some(next);
        } else {
            self.go_on(next);
        }
    }

    fn go_on(&mut self, next: After) {
        match next {
            After::New => self.new_project(),
            After::Open(p) => self.open_now(&p),
            After::Sample(s) => {
                let (m, seams) = mesh::sample(s);
                self.set_mesh(Arc::new(m), seams);
            }
            After::Arrived => self.open_arrived(),
            After::Quit => self.quit_ok = true,
        }
    }

    /// An empty project: no model, no pieces, one plain fabric. Printer settings stay.
    fn new_project(&mut self) {
        self.islands.clear();
        self.photos.clear();
        self.fabrics = vec![Fabric::new("Main fabric", PALETTE[11], 1.0)];
        self.fab_open = None;
        self.canvases.clear();
        self.bg_subd = None;
        self.modal = None;
        self.popup = None;
        self.set_mesh(Arc::new(Mesh::build("No model", Vec::new(), Vec::new())), Vec::new());
        self.set_tool(Tool::Select);
        self.message = "New project · File ▸ Open a model, Capture ▸ From photos, or Avatar ▸ From measurements".into();
        self.mark_saved();
    }

    /// "Save your work first?"
    fn ask_window(&mut self, ctx: &egui::Context) {
        let Some(next) = self.ask.clone() else { return };
        let what = match &self.project_path {
            Some(p) => p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            None => self.title(),
        };
        let before = match &next {
            After::New => "starting a new project",
            After::Open(_) | After::Sample(_) | After::Arrived => "opening something else",
            After::Quit => "closing",
        };
        let (mut save, mut drop, mut cancel) = (false, false, false);
        egui::Modal::new(egui::Id::unique("ask_save")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(egui::RichText::new(format!("Save {what} before {before}?")).size(15.0).strong());
            ui.add_space(4.0);
            ui.label(egui::RichText::new("It has changes that are not saved. Without saving they are lost.").color(Color32::from_gray(180)));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                save = ui.add(egui::Button::new("Save").fill(C_BLUE).min_size(Vec2::new(90.0, 26.0))).clicked();
                drop = ui.add(egui::Button::new("Don't save").min_size(Vec2::new(90.0, 26.0))).clicked();
                cancel = ui.add(egui::Button::new("Cancel").min_size(Vec2::new(90.0, 26.0))).clicked();
            });
        });
        ctx.input(|i| {
            save |= i.key_pressed(Key::Enter);
            cancel |= i.key_pressed(Key::Escape);
        });
        if save {
            self.save_project(false);
            // the file window was closed without a name: nothing was saved, so stay
            if !self.unsaved() {
                self.ask = None;
                self.go_on(next);
            }
        } else if drop {
            self.ask = None;
            self.go_on(next);
        } else if cancel {
            self.ask = None;
        }
    }

    /// Closing the window: the windows opened from here go first (they may still send), then unsaved
    /// work here is asked about, then the window closes.
    fn poll_quit(&mut self, ctx: &egui::Context) {
        let asked = std::mem::take(&mut self.close_asked);
        if (asked || ctx.input(|i| i.viewport().close_requested())) && !self.quit_ok {
            if self.window_open().is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if self.quitting.is_none() {
                    self.quitting = Some(std::time::Instant::now());
                    self.ask_windows_to_close();
                }
            } else if self.unsaved() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.ask = Some(After::Quit);
            } else {
                self.quit_ok = true;
            }
        }
        if let Some(since) = self.quitting {
            let open = self.window_open();
            if let Some(name) = self.window_stays() {
                self.quitting = None;
                self.never_mind_windows();
                self.message = format!("Still open: you went on working in {name}");
            } else if open.is_none() {
                self.quitting = None;
                self.leave_for(After::Quit);
            } else if let Some(name) = open.filter(|_| since.elapsed().as_millis() > 1500) {
                // still there after a moment: it is asking about its unsaved work
                let mut stay = false;
                egui::Modal::new(egui::Id::unique("wait_window")).show(ctx, |ui| {
                    ui.set_width(340.0);
                    ui.label(egui::RichText::new(format!("Closing {name} first")).size(15.0).strong());
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("It has work that is not saved or sent. Answer in its window, then Ferret Pattern closes too.").color(Color32::from_gray(180)));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(format!("Show {name}")).fill(C_BLUE).min_size(Vec2::new(90.0, 26.0))).clicked() {
                            self.show_window();
                        }
                        stay = ui.add(egui::Button::new("Cancel").min_size(Vec2::new(90.0, 26.0))).clicked();
                    });
                });
                if stay {
                    self.quitting = None;
                    self.never_mind_windows();
                }
            }
        }
        if self.quit_ok {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn open_now(&mut self, path: &std::path::Path) {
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
                Ok(mut p) => {
                    let text = String::from_utf8_lossy(&bytes);
                    if text.lines().any(|l| l == "fromfit") {
                        // a project that Ferret Fit exported
                        avatar::Arrived::inside(&mut p);
                    }
                    let (cs, again) = crate::drawn::load_text(&text, &p.mesh, &p.seams, &p.mesh.name);
                    let fit = cs.base.as_ref().and_then(|b| crate::fit::load_text(&text, b)).map(Arc::new);
                    self.show_project(p, cs, again, fit);
                    self.photos = crate::scan::load_photos(&text);
                    self.project_path = Some(path.to_path_buf());
                    self.message = format!("Opened project {}", path.display());
                    self.mark_saved();
                }
                Err(e) => self.message = format!("Could not open project: {e}"),
            }
            return;
        }
        if ext == "json" {
            self.open_scan(path, &String::from_utf8_lossy(&bytes));
            return;
        }
        let res = match ext.as_str() {
            "fbx" => io::load_fbx(&bytes, &name, self.model_unit),
            "stl" => io::load_stl(&bytes, &name, self.model_unit),
            _ => mesh::load_obj(&String::from_utf8_lossy(&bytes), &name, self.model_unit),
        };
        match res {
            Ok(m) => {
                // the real size is confirmed first (Calibrate size window), then the model comes in
                self.calib = Some(calibrate::Calib::new(m, name.clone(), self.model_unit));
                self.message = format!("{name}: check its real size, then Import");
            }
            Err(e) => self.message = format!("Could not read {name}: {e}"),
        }
    }

    /// Show a project that was read. `again`: its lines have to be cut again.
    fn show_project(&mut self, p: io::ProjectData, cs: crate::drawn::CurveState, again: bool, fit: Option<Arc<crate::fit::Fit>>) {
        self.reset_model(Arc::new(p.mesh));
        self.model_unit = p.model_unit;
        self.unit = p.unit;
        self.fabric = p.fabric;
        self.fabrics = p.fabrics;
        self.flat = p.flat;
        self.seams = p.seams;
        self.seams.resize(self.mesh.edges.len(), false);
        self.cs = cs;
        self.fit = fit;
        self.photos.clear();
        if let Some(b) = self.cs.base.clone() {
            self.set_base(b);
        }
        let (lo, hi) = self.mesh.bounds();
        self.cam.frame(lo, hi);
        // the places of the pieces belong to these fabrics, not to the canvases shown before
        self.canvases.clear();
        self.islands = p.islands.unwrap_or_default();
        self.unfolded = self.islands.iter().any(|i| i.scan.is_none());
        self.isl_sel = vec![false; self.islands.len()];
        self.curves_restored();
        self.after_islands_changed();
        if again || (!self.unfolded && self.live_unwrap) {
            // an older file: its seams along mesh edges are curves now
            self.recut(None);
        }
        self.frame_uv_pending = true;
    }

    fn save_project(&mut self, save_as: bool) {
        let path = match (&self.project_path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let Some(p) = rfd::FileDialog::new()
                    .add_filter("Ferret Pattern project", &["fpat", "pfold"])
                    .set_file_name(format!("{}.fpat", self.title().replace(' ', "_")))
                    .save_file()
                else {
                    return;
                };
                p
            }
        };
        // written beside it first, so that a full disk never costs the version before
        let text = self.project_text() + &crate::scan::save_images(self.used_photos());
        let mut half = path.clone().into_os_string();
        half.push(".part");
        let done = std::fs::write(&half, text).and_then(|_| std::fs::rename(&half, &path));
        if done.is_err() {
            let _ = std::fs::remove_file(&half);
        }
        match done {
            Ok(_) => {
                self.mark_saved();
                self.message = format!("Saved project {}", path.display());
                self.project_path = Some(path);
            }
            Err(e) => self.message = format!("Could not save: {e}"),
        }
    }

    /// One true-size SVG page per printer sheet, for every fabric printed on paper.
    fn export_sheets(&mut self) {
        if !self.has_pattern() {
            self.message = "Nothing to export yet: unwrap first (U)".into();
            return;
        }
        let Some(dir) = rfd::FileDialog::new().set_title("Folder for the printer sheets").pick_folder() else { return };
        let base = self.title().replace(' ', "_");
        let mut written = 0;
        let copies = pattern::copies(&self.islands, &self.fabrics);
        for (k, fb) in self.fabrics.iter().enumerate() {
            let pages = if let Some(cv) = self.canvases.get(k).filter(|c| c.tile.is_some()) {
                pattern::export_sheets(&self.islands, &self.marks, &self.fabric, self.unit, &self.title(), fb, cv, k, &self.markings)
            } else if let Some(Some(cv)) = self.previews.get(k) {
                // the paper copy of a roll fabric, with its seam letters moved along
                let list: Vec<Island> = copies.iter().filter(|(_, c)| c.fabric == k).map(|(_, c)| c.clone()).collect();
                let marks: Vec<Mark> = self.copy_marks(&copies);
                let marks: Vec<Mark> = marks.into_iter().filter_map(|mut m| {
                    let pos = copies.iter().filter(|(_, c)| c.fabric == k).position(|(i, _)| *i == m.island)?;
                    m.island = pos;
                    Some(m)
                }).collect();
                pattern::export_sheets(&list, &marks, &self.fabric, self.unit, &self.title(), fb, cv, k, &self.copy_markings(&copies))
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

    /// Pieces and seam letters of each printed fabric: the fabric itself on paper, or the
    /// paper copy of a roll fabric. (fabric index, pieces, letters, canvas)
    fn print_jobs(&self) -> Vec<(usize, Vec<Island>, Vec<Mark>, pattern::Canvas, Vec<(usize, V2, V2)>)> {
        let copies = pattern::copies(&self.islands, &self.fabrics);
        let mut out = Vec::new();
        for k in 0..self.fabrics.len() {
            if let Some(cv) = self.canvases.get(k).filter(|c| c.tile.is_some()) {
                out.push((k, self.islands.clone(), self.marks.clone(), cv.clone(), self.markings.iter().filter(|m| self.islands.get(m.0).map(|i| i.fabric == k).unwrap_or(false)).cloned().collect()));
            } else if let Some(Some(cv)) = self.previews.get(k) {
                let list: Vec<Island> = copies.iter().filter(|(_, c)| c.fabric == k).map(|(_, c)| c.clone()).collect();
                let marks: Vec<Mark> = self
                    .copy_marks(&copies)
                    .into_iter()
                    .filter_map(|mut m| {
                        m.island = copies.iter().filter(|(_, c)| c.fabric == k).position(|(i, _)| *i == m.island)?;
                        Some(m)
                    })
                    .collect();
                let lines = self.copy_markings(&copies).into_iter().filter(|m| self.islands.get(m.0).map(|i| i.fabric == k).unwrap_or(false)).collect();
                out.push((k, list, marks, cv.clone(), lines));
            }
        }
        out
    }

    /// Every printer sheet of every printed fabric in one PDF, at true size, with the printer
    /// safe zone and calibration applied.
    fn export_pdf(&mut self, path: Option<std::path::PathBuf>) {
        if !self.has_pattern() {
            self.message = "Nothing to export yet: unwrap first (U)".into();
            return;
        }
        let path = match path {
            Some(p) => p,
            None => {
                let Some(p) = rfd::FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .set_file_name(format!("{}_sheets.pdf", self.title().replace(' ', "_")))
                    .save_file()
                else {
                    return;
                };
                p
            }
        };
        let jobs = self.print_jobs();
        let views: Vec<pattern::SheetJob> = jobs
            .iter()
            .map(|(k, isl, mk, cv, ln)| pattern::SheetJob { islands: isl, marks: mk, fabric: &self.fabrics[*k], cv, k: *k, lines: ln })
            .collect();
        let total: usize = views.iter().map(|j| pattern::sheet_count(j, &self.fabric)).sum();
        let mut doc = crate::pdf::Pdf::new(&self.title());
        for j in &views {
            for pg in pattern::pdf_sheet_pages(j, &self.fabric, &self.title(), doc.page_count(), total) {
                doc.add(pg);
            }
        }
        if doc.page_count() == 0 {
            self.message = "No paper sheets to export: set a fabric to Paper, or turn on Export to paper".into();
            return;
        }
        match std::fs::write(&path, doc.to_bytes()) {
            Ok(_) => self.message = format!("Saved {} sheets in {} · print at 100% (actual size)", doc.page_count(), path.display()),
            Err(e) => self.message = format!("Could not save: {e}"),
        }
    }

    /// Printer test page: bars to measure and edge rulers to find the safe zone.
    fn export_calibration(&mut self, paper: (f64, f64)) {
        let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name("printer_test_page.pdf").save_file() else { return };
        let mut doc = crate::pdf::Pdf::new("Printer test page");
        doc.add(pattern::calibration_page(paper, &self.fabric.printer));
        match std::fs::write(&path, doc.to_bytes()) {
            Ok(_) => self.message = format!("Saved the printer test page in {} · print it at 100%", path.display()),
            Err(e) => self.message = format!("Could not save: {e}"),
        }
    }

    fn export(&mut self, kind: &str) {
        if !self.has_pattern() {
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
            .set_file_name(format!("{}_pattern.{}", self.title().replace(' ', "_"), ext))
            .save_file()
        else {
            return;
        };
        let text = match kind {
            "svg" => pattern::export_svg(&self.islands, &self.marks, &self.fabric, self.unit, &self.title(), &self.fabrics, &self.canvases, &self.markings),
            "dxf" => pattern::export_dxf(&self.islands, &self.fabric, self.unit, &self.markings),
            _ => pattern::export_obj(&self.mesh, &self.islands, &self.canvases),
        };
        match std::fs::write(&path, text) {
            Ok(_) => self.message = format!("Saved {}", path.display()),
            Err(e) => self.message = format!("Could not save: {e}"),
        }
    }

    // ------------------------------------------------------------ keyboard

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.rename.is_some() || self.color_pick.is_some() || self.dir_pick.is_some() || self.calib.is_some() || self.ask.is_some() || self.quitting.is_some() {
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
            if self.curve_key(k, mods) {
                continue;
            }
            match k {
                Key::Escape => {
                    self.popup = None;
                    self.probe_set = None;
                }
                Key::Z if mods.command && mods.shift => self.do_redo(),
                Key::Z if mods.command => self.do_undo(),
                Key::Y if mods.command => self.do_redo(),
                Key::O if mods.command => self.open_any(),
                Key::N if mods.command && !mods.shift && !mods.alt => self.leave_for(After::New),
                Key::S if mods.command => self.save_project(mods.shift),
                Key::F2 => self.start_rename(),
                Key::F3 => self.start_color_pick(),
                Key::F4 => self.start_dir_pick(),
                Key::N if !mods.any() => self.show_sidebar = !self.show_sidebar,
                Key::V if !mods.any() => self.set_tool(Tool::Select),
                Key::K if !mods.any() => self.set_tool(Tool::Seam),
                Key::P if !mods.any() => self.set_tool(Tool::Point),
                Key::T if !mods.any() => self.show_tools = !self.show_tools,
                Key::Space if mods.command => {
                    self.maximized = if self.maximized.is_some() || area == Area::Other { None } else { Some(area) };
                }
                Key::A if mods.alt => self.deselect(),
                Key::A if !mods.any() => self.select_all_toggle(),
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
                    Key::Delete | Key::Backspace if !mods.any() => self.remove_scans(),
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
        if let Some(p) = self.sel_curve.and_then(|c| self.cs.curves.get(c)).and_then(|c| self.path(c)) {
            for q in self.surf.path_pos(&p.path) {
                grow(q);
                any = true;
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
        // the outline runs the other way around: nothing else changes on the model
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
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.play_step(ctx, raw);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.look_while_hidden(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_keys(&ctx);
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
                .exact_size(50.0)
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
        self.print_preview_window(&ctx);
        self.poll_bg_subd(&ctx);
        self.poll_pack(&ctx);
        self.poll_capture(&ctx);
        self.poll_avatar(&ctx);
        self.poll_quit(&ctx);
        self.ask_window(&ctx);
        self.arrived_window(&ctx);
        self.calibrate_window(&ctx);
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
                if ui.button("New project    Ctrl N").clicked() {
                    ui.close();
                    self.leave_for(After::New);
                }
                if ui.button("Open project or model…    Ctrl O").clicked() {
                    ui.close();
                    self.open_any();
                }
                ui.menu_button("Open sample", |ui| {
                    for s in Sample::ALL {
                        if ui.button(s.label()).clicked() {
                            ui.close();
                            self.leave_for(After::Sample(s));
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
                if ui.add_enabled(any_paper, egui::Button::new("Export printer sheets (one PDF)…")).on_disabled_hover_text("Set a fabric to Paper, or turn on Export to paper").clicked() {
                    ui.close();
                    self.export_pdf(None);
                }
                if ui.add_enabled(any_paper, egui::Button::new("Print preview…")).clicked() {
                    ui.close();
                    self.show_print = true;
                }
                if ui.button("Printer test page (PDF)…").clicked() {
                    ui.close();
                    let paper = self.fabrics.iter().find(|f| f.is_paper() || f.has_preview()).map(|f| f.sheet()).unwrap_or((21.0, 29.7));
                    self.export_calibration(paper);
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
                ui.checkbox(&mut self.show_seams, "Normal seams in 3D (off: only markings)");
                ui.checkbox(&mut self.show_nav_gizmo, "Navigation gizmos (rotate, pan, zoom)");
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
                if ui.button("All    A").clicked() {
                    ui.close();
                    self.select_all_toggle();
                }
                if ui.button("None    Alt A").clicked() {
                    ui.close();
                    self.deselect();
                }
            });
            ui.menu_button("Seams", |ui| {
                for (label, m) in [("Draw    K", DrawMode::Draw), ("Line (straight)", DrawMode::Straight), ("Ring (all the way around)", DrawMode::Around)] {
                    if ui.button(label).clicked() {
                        ui.close();
                        self.draw_mode = m;
                        self.set_tool(Tool::Seam);
                    }
                }
                ui.separator();
                if ui.button("Suggest seams along sharp edges").clicked() {
                    ui.close();
                    self.suggest_seams();
                }
                let mut on = self.sym_on;
                if ui.checkbox(&mut on, "Mirror (both sides together)").changed() {
                    self.set_mirror(on);
                }
                if ui.button("Copy seams to the other side").clicked() {
                    ui.close();
                    self.mirror_all_seams();
                }
                ui.separator();
                if ui.button("Remove all seams").clicked() {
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
                ui.checkbox(&mut self.live_unwrap, "Unwrap by itself while I draw");
                self.openings_ui(ui);
            });
            ui.menu_button("Capture", |ui| self.capture_menu(ui));
            ui.menu_button("Avatar", |ui| self.avatar_menu(ui));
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
                (Area::View3D, _) => match self.tool {
                    Tool::Seam if self.drawing.is_some() => {
                        "LMB add point · Shift LMB corner · Enter / double click finish · Backspace undo point · Esc cancel · LMB drag orbit · Ctrl no snapping".to_string()
                    }
                    Tool::Seam => match self.draw_mode {
                        DrawMode::Draw => "LMB drag draw freehand · Shift drag straight line · LMB click point by point · LMB drag empty space orbit · RMB drag pan · Wheel zoom · Ctrl no snapping · V select".to_string(),
                        DrawMode::Straight => "LMB drag or click straight lines · LMB drag empty space orbit · RMB drag pan · Wheel zoom · V select".to_string(),
                        DrawMode::Around => "LMB drag across the model to cut all the way around · Shift straight · RMB drag pan · Wheel zoom · V select".to_string(),
                    },
                    Tool::Grain => "LMB drag on a piece sets its grain · near the center line it snaps to it · Ctrl no snapping · LMB drag empty space orbit · RMB drag pan · Wheel zoom".to_string(),
                    Tool::Point => "Move over the model or a flat piece: the same place shows in the other view · LMB click leaves the point · Esc removes it · LMB drag orbit · Wheel zoom · V select".to_string(),
                    Tool::Select => "LMB pick · drag a seam reshape · Shift drag a handle snap · Double click add point · RMB menu · drag empty space orbit · RMB drag pan · Wheel zoom · K draw".to_string(),
                },
                (Area::Pattern, _) if self.tool == Tool::Point => "Move over a flat piece: the same place shows on the model · LMB click leaves the point · Esc removes it · drag pan · Wheel zoom · V select".to_string(),
                (Area::Pattern, _) => {
                    "LMB select / drag piece (or its paper copy) · LMB drag empty space box select · RMB drag pan · G move · R rotate · F2 rename · F3 fabric · F4 direction · Ctrl M mirror · Ctrl P pack · Wheel zoom".to_string()
                }
                _ => "N sidebar · T tools · Ctrl Z undo · Ctrl S save · Ctrl Space maximize".to_string(),
            };
            ui.label(egui::RichText::new(hints).size(12.0).color(Color32::from_gray(170)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let seams = self.cs.curves.iter().filter(|c| c.role == crate::drawn::CurveRole::Seam).count();
                ui.label(
                    egui::RichText::new(format!(
                        "Faces {} · Seams {} · Pieces {} · {}",
                        self.surf.mesh.polys.len(),
                        seams,
                        self.islands.len(),
                        match self.fabrics.len() {
                            _ if !self.has_pattern() => "—".into(),
                            // each fabric's size is on its canvas and in the Fabric tab
                            n if n > 2 => format!("{n} fabrics"),
                            _ => self.fabric_size_text(),
                        }
                    ))
                    .size(12.0)
                    .color(Color32::from_gray(200)),
                );
            });
        });
        ui.horizontal(|ui| {
            if let Some(w) = self.cross_warning() {
                ui.label(egui::RichText::new(format!("⚠ {w}")).size(12.0).color(C_WARN));
            }
            if let Some(w) = self.layout_warning() {
                ui.label(egui::RichText::new(format!("⚠ {w}")).size(12.0).color(C_WARN));
                if ui.small_button("Pack").clicked() {
                    self.pack_all();
                }
            }
            self.pack_status(ui);
            if !self.message.is_empty() {
                ui.label(egui::RichText::new(&self.message).size(12.0).color(Color32::from_rgb(0xe8, 0xc8, 0x90)));
            }
        });
    }

    /// Pieces that cover themselves when they lie flat: they cannot be cut in one go.
    fn crossed_pieces(&self) -> Vec<usize> {
        (0..self.islands.len()).filter(|&i| self.crossed.get(i).is_some_and(|c| !c.is_empty())).collect()
    }

    fn cross_warning(&self) -> Option<String> {
        let l = self.crossed_pieces();
        let first = *l.first()?;
        Some(format!(
            "{} crosses over itself{}: draw a relief seam through the red part to cut it apart",
            self.piece_label(first),
            if l.len() > 1 { format!(" (and {} more)", l.len() - 1) } else { String::new() }
        ))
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
            ui.spacing_mut().item_spacing.y = 3.0;
            let b = |ui: &mut egui::Ui, on: bool, icon: &str, tip: &str| -> bool {
                let btn = egui::Button::new(egui::RichText::new(icon).size(18.0))
                    .min_size(Vec2::new(40.0, 32.0))
                    .fill(if on { C_BLUE } else { Color32::from_rgb(0x3a, 0x3a, 0x3a) });
                ui.add(btn).on_hover_text(tip).clicked()
            };
            let head = |ui: &mut egui::Ui, t: &str| {
                ui.add_space(2.0);
                ui.label(egui::RichText::new(t).size(9.0).color(Color32::from_gray(130)));
            };
            head(ui, "EDIT");
            {
                // Select: a mouse cursor drawn on the button
                let on = self.tool == Tool::Select;
                let btn = egui::Button::new("").min_size(Vec2::new(40.0, 32.0)).fill(if on { C_BLUE } else { Color32::from_rgb(0x3a, 0x3a, 0x3a) });
                let r = ui.add(btn).on_hover_text("Select (V): click pieces and seams; drag a seam or its points to reshape it");
                let c = r.rect.center() + Vec2::new(-3.0, -1.0);
                let pts = [(0.0, -9.0), (0.0, 6.0), (3.6, 2.6), (6.4, 8.6), (8.6, 7.6), (5.8, 1.8), (10.4, 1.4)];
                let poly: Vec<Pos2> = pts.iter().map(|&(x, y)| c + Vec2::new(x - 2.0, y)).collect();
                ui.painter().add(egui::Shape::Path(egui::epaint::PathShape::closed_line(poly.clone(), Stroke::new(1.2, Color32::from_gray(25)))));
                ui.painter().add(egui::Shape::convex_polygon(vec![poly[0], poly[1], poly[2], poly[6]], Color32::WHITE, Stroke::NONE));
                ui.painter().add(egui::Shape::convex_polygon(vec![poly[2], poly[3], poly[4], poly[5]], Color32::WHITE, Stroke::NONE));
                ui.painter().add(egui::Shape::Path(egui::epaint::PathShape::closed_line(poly, Stroke::new(1.0, Color32::from_gray(25)))));
                if r.clicked() {
                    self.set_tool(Tool::Select);
                }
            }
            if b(ui, self.tool == Tool::Grain, "⇡", "Grain: drag on a piece of the model to set which way its grain (and fur) runs. Near the center line it snaps to it") {
                self.set_tool(Tool::Grain);
            }
            {
                // Point: a target on the button
                let on = self.tool == Tool::Point;
                let btn = egui::Button::new("").min_size(Vec2::new(40.0, 32.0)).fill(if on { C_BLUE } else { Color32::from_rgb(0x3a, 0x3a, 0x3a) });
                let r = ui.add(btn).on_hover_text("Point (P): move over the model or over a flat piece and see the same place in the other view. Click to leave the point there");
                let (c, ink) = (r.rect.center(), Stroke::new(1.8, Color32::from_gray(if on { 255 } else { 225 })));
                ui.painter().circle_stroke(c, 6.0, ink);
                ui.painter().circle_filled(c, 2.0, ink.color);
                for d in [Vec2::new(1.0, 0.0), Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(0.0, -1.0)] {
                    ui.painter().line_segment([c + d * 6.0, c + d * 11.0], ink);
                }
                if r.clicked() {
                    self.set_tool(Tool::Point);
                }
            }
            head(ui, "DRAW");
            for (mode, label, tip) in [
                (DrawMode::Draw, "Draw", "Draw (K): drag to draw a cut freehand (hold Shift for a straight line), or click points for a smooth curve. Click the first point to close. Start on the end of a line to continue it"),
                (DrawMode::Straight, "Line", "Line: drag a straight cut, or click points with straight cuts between them. Click the first point to close"),
                (DrawMode::Around, "Ring", "Ring: drag a line across an arm, leg or body. It is cut all the way around there"),
            ] {
                let on = self.tool == Tool::Seam && self.draw_mode == mode;
                let btn = egui::Button::new("").min_size(Vec2::new(40.0, 40.0)).fill(if on { C_BLUE } else { Color32::from_rgb(0x3a, 0x3a, 0x3a) });
                let r = ui.add(btn).on_hover_text(tip);
                let c = r.rect.center() + Vec2::new(0.0, -6.0);
                let p = ui.painter();
                let ink = Stroke::new(2.0, Color32::from_gray(if on { 255 } else { 225 }));
                let at = |x: f32, y: f32| c + Vec2::new(x, y);
                match mode {
                    DrawMode::Draw => {
                        let pts = (0..=16).map(|i| i as f32 / 16.0).map(|t| at(-11.0 + 22.0 * t, -6.0 * (t * std::f32::consts::TAU).sin())).collect();
                        p.add(egui::Shape::line(pts, ink));
                    }
                    DrawMode::Straight => {
                        let pts = vec![at(-11.0, 6.0), at(-2.0, -6.0), at(11.0, 4.0)];
                        p.add(egui::Shape::line(pts.clone(), ink));
                        for q in pts {
                            p.circle_filled(q, 2.6, ink.color);
                        }
                    }
                    DrawMode::Around => {
                        let e = |a: f32| at(11.0 * a.cos(), 5.0 * a.sin());
                        let arc = |a: f32, b: f32| (0..=14).map(|i| e(a + (b - a) * i as f32 / 14.0)).collect::<Vec<_>>();
                        // an arm with the cut running around it
                        let side = Stroke::new(1.2, Color32::from_gray(150));
                        p.line_segment([at(-11.0, -9.0), at(-11.0, 9.0)], side);
                        p.line_segment([at(11.0, -9.0), at(11.0, 9.0)], side);
                        p.extend(egui::Shape::dashed_line(&arc(std::f32::consts::PI, std::f32::consts::TAU), Stroke::new(1.2, side.color), 2.5, 2.5));
                        p.add(egui::Shape::line(arc(0.0, std::f32::consts::PI), ink));
                    }
                }
                p.text(r.rect.center_bottom() - Vec2::new(0.0, 3.0), egui::Align2::CENTER_BOTTOM, label, egui::FontId::proportional(10.0), Color32::from_gray(if on { 255 } else { 200 }));
                if r.clicked() {
                    self.draw_mode = mode;
                    self.drawing = None;
                    self.set_tool(Tool::Seam);
                }
            }
            head(ui, "FABRIC");
            // what is left above the mirror button and the + row
            let room = ui.available_height() - 46.0 - 26.0;
            self.fabric_shelf(ui, room);
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| self.mirror_button(ui));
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
            for (label, m) in [("✂ Draw", DrawMode::Draw), ("Line", DrawMode::Straight), ("Ring", DrawMode::Around)] {
                if ui.button(label).clicked() {
                    self.draw_mode = m;
                    self.set_tool(Tool::Seam);
                }
            }
            if ui.button("Remove all").clicked() {
                self.clear_all_seams();
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Suggest seams").on_hover_text("Seams along every edge of the model sharper than the angle; reshape or delete them afterwards").clicked() {
                self.suggest_seams();
            }
            ui.add(egui::Slider::new(&mut self.auto_angle, 10.0..=150.0).suffix("°"));
        });
        Self::section(ui, "Mirror");
        ui.horizontal(|ui| {
            let mut on = self.sym_on;
            if ui.checkbox(&mut on, "Change both sides").on_hover_text("Lines, fabrics and grain change on both sides together. The same switch is at the bottom of the tool shelf").changed() {
                self.set_mirror(on);
            }
            for (i, l) in ["X", "Y", "Z"].iter().enumerate() {
                ui.selectable_value(&mut self.sym_axis, i, *l);
            }
        });
        if ui.button("Copy existing seams to the other side").clicked() {
            self.mirror_all_seams();
        }

        Self::section(ui, "Unwrap");
        ui.checkbox(&mut self.live_unwrap, "Unwrap by itself while I draw");
        self.openings_ui(ui);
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
            if ui.button("▦ Pack").on_hover_text("Lay the pieces out on their fabrics again (Ctrl P)").clicked() {
                self.pack_all();
            }
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Pieces keep their real size: each one has exactly the surface area it covers on the model, so the pattern can be cut as is.")
                .small()
                .weak(),
        );
        if self.has_pattern() {
            Self::section(ui, "Result");
            ui.label(format!("{} pieces · largest length change {:.1}%", self.islands.len(), self.worst_stretch() * 100.0));
        }
    }

    /// Off unless asked for: the app never cuts the model by itself.
    fn openings_ui(&mut self, ui: &mut egui::Ui) {
        let mut on = self.cs.open_anyway;
        let r = ui.add_enabled(!self.mesh.polys.is_empty(), egui::Checkbox::new(&mut on, "Add opening seams where a piece can't lie flat"));
        if r.on_hover_text("Cuts sleeves and closed shapes open with straight seams (dashed). Off: only the lines you draw cut the model").changed() {
            self.set_openings(on);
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
        if self.has_pattern() {
            self.sync_fabrics();
            self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, None);
            self.after_islands_changed();
        }
    }

    /// Repack only the pieces of one fabric (its canvas changed).
    fn repack_fabric(&mut self, k: usize) {
        if !self.has_pattern() {
            self.after_islands_changed();
            return;
        }
        self.sync_fabrics();
        let only: Vec<bool> = self.islands.iter().map(|i| i.fabric == k).collect();
        self.canvases = pattern::pack(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, Some(&only));
        self.after_islands_changed();
    }

    /// Lay one fabric's pieces out on its canvas. What is not unwrapped yet is unwrapped first;
    /// flat pieces keep their shape, and pinned ones their place.
    fn pack_fabric(&mut self, k: usize) {
        let fresh = !self.mesh.polys.is_empty() && !self.unfolded;
        if fresh {
            self.unwrap_all(true);
        } else {
            self.push_undo();
        }
        if !self.islands.iter().any(|i| i.fabric == k) {
            self.message = format!("No piece is cut from {} yet", self.fabrics[k].name);
            return;
        }
        let only = self.islands.iter().map(|i| i.fabric == k).collect();
        self.start_pack(Some(only), Some(k));
    }

    /// Pin pieces to their place on the fabric, or let them go.
    fn set_pin(&mut self, ids: &[usize], on: bool) {
        if ids.is_empty() {
            self.message = "Select a piece to pin".into();
            return;
        }
        self.push_undo();
        for &i in ids {
            if let Some(isl) = self.islands.get_mut(i) {
                isl.pin = on;
            }
        }
        let s = if ids.len() == 1 { self.piece_label(ids[0]) } else { format!("{} pieces", ids.len()) };
        self.message = if on { format!("{s} pinned: packing works around it") } else { format!("{s} unpinned") };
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
                repack |= Self::type_len(ui, ui.scope_id().with(("fw", k)), &mut fb.force_w, metric, (5.0, 2000.0));
                ui.end_row();
                ui.label("Length");
                resized |= Self::type_len(ui, ui.scope_id().with(("fl", k)), &mut fb.force_l, metric, (5.0, 5000.0));
                ui.end_row();
                ui.label("Selvage margin");
                repack |= Self::type_len(ui, ui.scope_id().with(("fm", k)), &mut fb.margin, metric, (0.0, 20.0));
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
                        repack |= Self::type_len(ui, ui.scope_id().with(("rw", k)), &mut fb.roll_width, u, (5.0, 2000.0));
                        ui.end_row();
                        ui.label("Length");
                        ui.horizontal(|ui| {
                            resized |= Self::type_len(ui, ui.scope_id().with(("rl", k)), &mut fb.length, u, (step, 100000.0));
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
                        repack |= Self::type_len(ui, ui.scope_id().with(("rm", k)), &mut fb.margin, u, (0.0, 20.0));
                        ui.end_row();
                    });
                    let total = if yards { format!("{:.2} yd", fb.length / 91.44) } else { format!("{:.2} m", fb.length / 100.0) };
                    ui.label(egui::RichText::new(format!("Fabric to buy: {total}")).small().weak());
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
                        ui.label("On relief seams").on_hover_text("Seam allowance along lines tagged Relief");
                        allow_changed |= Self::len_field(ui, &mut self.fabrics[k].relief, unit, (0.0, 10.0));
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
                    self.pile_ui(ui, k);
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
                        if ui.button("▦ Pack").on_hover_text("Lay only this fabric's pieces out on its canvas (unwraps them first if needed). Pinned pieces stay where they are").clicked() {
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
            let used: Vec<[u8; 3]> = self.fabrics.iter().map(|f| f.color).collect();
            let color = PALETTE.iter().copied().find(|c| !used.contains(c)).unwrap_or(PALETTE[self.fabrics.len() % PALETTE.len()]);
            self.fab_open = Some(self.add_fabric(color));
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
            self.pack_fabric(k);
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
            ui.label("Gap between pieces").on_hover_text("Space kept between the cut lines. 0: they touch");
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
        self.printer_ui(ui);
        if self.has_pattern() {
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
            if let Some(w) = self.cross_warning() {
                ui.colored_label(C_WARN, format!("⚠ {w}"));
            }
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

    /// Pile (fur) of one fabric: length (0 = no pile) and density. The fur preview, and how the
    /// strands lie, are set from the 3D view (Fur button) and the Grain tool.
    fn pile_ui(&mut self, ui: &mut egui::Ui, k: usize) {
        let id = ui.scope_id().with(("pile_len", k));
        egui::Grid::new(("pile_grid", k)).num_columns(2).show(ui, |ui| {
            ui.label("Pile length").on_hover_text("How long the fur is; 0 = no pile");
            if Self::type_len(ui, id, &mut self.fabrics[k].pile.length, Unit::Cm, (0.0, 30.0)) && self.fabrics[k].pile.length > 0.0 {
                self.show_fur = true;
            }
            ui.end_row();
            if self.fabrics[k].pile.length > 0.0 {
                ui.label("Density");
                ui.add(egui::Slider::new(&mut self.fabrics[k].pile.density, 5.0..=100.0).suffix(" %").max_decimals(0));
                ui.end_row();
            }
        });
    }

    /// A length the person types in (shown in `unit`, kept in cm). Applied on Enter or when
    /// the field loses focus. Returns true when the value changed.
    fn type_len(ui: &mut egui::Ui, id: egui::Id, value_cm: &mut f64, unit: Unit, range_cm: (f64, f64)) -> bool {
        let k = unit.to_cm();
        let shown = {
            let t = format!("{:.3}", *value_cm / k);
            let t = t.trim_end_matches('0').trim_end_matches('.').to_string();
            if t.is_empty() || t == "-" { "0".to_string() } else { t }
        };
        let tid = id.with("text");
        let mut text: String = ui.data_mut(|d| d.get_temp::<String>(tid)).unwrap_or(shown);
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let r = ui.add(egui::TextEdit::singleline(&mut text).id(id).desired_width(64.0).horizontal_align(egui::Align::RIGHT));
            ui.label(egui::RichText::new(unit.label()).weak());
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(tid, text.clone()));
            } else {
                if r.lost_focus() {
                    let clean: String = text.trim().replace(',', ".").chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
                    if let Ok(v) = clean.parse::<f64>() {
                        let cm = (v * k).clamp(range_cm.0, range_cm.1);
                        if (cm - *value_cm).abs() > 1e-9 {
                            *value_cm = cm;
                            changed = true;
                        }
                    }
                }
                ui.data_mut(|d| d.remove::<String>(tid));
            }
        });
        changed
    }

    /// Home printer: safe zone (how close to the paper edge it prints) and calibration.
    fn printer_ui(&mut self, ui: &mut egui::Ui) {
        let any_paper = self.fabrics.iter().any(|f| f.is_paper() || f.has_preview());
        Self::section(ui, "Printer");
        ui.label(egui::RichText::new("Home printers leave a blank border. Pieces are tiled inside this safe zone; print the test page to measure yours.").small().weak());
        let mut margins_changed = false;
        let mut done = false;
        let p = &mut self.fabric.printer;
        egui::Grid::new("printer_grid").num_columns(4).show(ui, |ui| {
            let mut mm = |ui: &mut egui::Ui, label: &str, v: &mut f64| {
                ui.label(label);
                let mut x = *v * 10.0;
                let r = ui.add(egui::DragValue::new(&mut x).speed(0.1).range(0.0..=40.0).suffix(" mm").max_decimals(1));
                if r.changed() {
                    *v = x / 10.0;
                    margins_changed = true;
                }
                done |= r.drag_stopped() || r.lost_focus();
            };
            mm(ui, "Top", &mut p.margin[0]);
            mm(ui, "Right", &mut p.margin[1]);
            ui.end_row();
            mm(ui, "Bottom", &mut p.margin[2]);
            mm(ui, "Left", &mut p.margin[3]);
            ui.end_row();
        });
        ui.label(egui::RichText::new("Calibration: what the 100 mm bars of the test page measure").small());
        egui::Grid::new("printer_cal").num_columns(4).show(ui, |ui| {
            for (axis, s) in ["X bar", "Y bar"].iter().zip(p.scale.iter_mut()) {
                ui.label(*axis);
                let mut measured = 100.0 / *s;
                if ui.add(egui::DragValue::new(&mut measured).speed(0.05).range(80.0..=120.0).suffix(" mm").max_decimals(2)).changed() {
                    *s = 100.0 / measured;
                }
            }
            ui.end_row();
        });
        if p.scale != [1.0, 1.0] {
            ui.label(egui::RichText::new(format!("Sheets print at {:.2}% × {:.2}% to make up for it", p.scale[0] * 100.0, p.scale[1] * 100.0)).small().weak());
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Test page (PDF)…").on_hover_text("A page with bars to measure and rulers to find your printer's border").clicked() {
                let paper = self.fabrics.iter().find(|f| f.is_paper() || f.has_preview()).map(|f| f.sheet()).unwrap_or((21.0, 29.7));
                self.export_calibration(paper);
            }
            if ui.add_enabled(any_paper, egui::Button::new("▤ Print preview")).on_hover_text("See each sheet as it will print, with the border your printer cannot reach").clicked() {
                self.show_print = true;
            }
            if ui.add_enabled(any_paper && self.has_pattern(), egui::Button::new("Export sheets (one PDF)…")).on_disabled_hover_text("Set a fabric to Paper, or turn on Export to paper").clicked() {
                self.export_pdf(None);
            }
        });
        // a new safe zone changes the tile size: re-tile the printed pieces
        if margins_changed {
            self.printer_dirty = true;
        }
        if self.printer_dirty && (done || !ui.input(|i| i.pointer.any_down())) {
            self.printer_dirty = false;
            self.retile_paper();
        }
    }

    /// Lay the printed pieces out again after the printer safe zone changed.
    fn retile_paper(&mut self) {
        if !self.has_pattern() {
            return;
        }
        for k in 0..self.fabrics.len() {
            if self.fabrics[k].is_paper() {
                self.repack_fabric(k);
            }
        }
        for k in 0..self.fabrics.len() {
            if self.fabrics[k].has_preview() {
                for isl in self.islands.iter_mut().filter(|i| i.fabric == k) {
                    isl.paper = None;
                }
                self.refresh_canvases();
                pattern::pack_copies(&mut self.islands, &self.fabric, &mut self.fabrics, &self.canvases, k, false);
            }
        }
        self.after_islands_changed();
    }

    fn tab_pieces(&mut self, ui: &mut egui::Ui) {
        self.piece_list(ui);
        self.scans_ui(ui);
        self.curves_ui(ui);
    }

    fn piece_list(&mut self, ui: &mut egui::Ui) {
        Self::section(ui, "Pieces");
        if self.islands.is_empty() {
            ui.label(if self.mesh.polys.is_empty() {
                "No pieces yet: open a model, or bring in paper pieces with Capture or a garment with Avatar."
            } else if self.shut > 0 {
                "No pieces yet: this model is closed all around. Draw a first line on it."
            } else {
                "No pieces yet: unwrap (U)."
            });
            return;
        }
        let (n, set) = self.islands.iter().filter(|i| i.scan.is_none()).fold((0, 0), |(n, s), i| (n + 1, s + i.grain as usize));
        if set < n {
            ui.label(egui::RichText::new(format!("Grain set on {set} of {n} · use the Grain tool (⇡) on the model")).small().color(Color32::from_rgb(0xe8, 0xc8, 0x90)));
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
            Pin(usize, bool),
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
            let crossed = self.crossed.get(i).is_some_and(|c| !c.is_empty());
            let warn = crossed || self.overlaps.iter().any(|&(x, y)| x == i || y == i) || self.outside.contains(&i);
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
                        let w = (ui.available_width() - 195.0).max(60.0);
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
                        let pin = self.islands[i].pin;
                        let r = ui.add(egui::Button::new(" ").small().min_size(Vec2::new(22.0, 18.0)).selected(pin)).on_hover_text(if pin { "Pinned: packing leaves it where it is · click to let it go" } else { "Pin: packing leaves this piece where it is" });
                        paint_pin(ui.painter(), r.rect.center(), 0.9, if pin { Color32::WHITE } else { Color32::from_gray(190) });
                        if r.clicked() {
                            act = Some(Act::Pin(i, !pin));
                        }
                    });
                    if crossed {
                        ui.label(egui::RichText::new("⚠ crosses over itself: cut it with a relief seam").small().color(C_WARN));
                    }
                    if selected {
                        ui.horizontal(|ui| {
                            ui.label("Grain direction");
                            let mut deg = cur_deg + 0.0;
                            let r = ui.add(egui::DragValue::new(&mut deg).speed(1.0).suffix("°").max_decimals(1));
                            if r.changed() {
                                act = Some(Act::Dir(i, Some(deg), r.drag_started() || !r.dragged()));
                            } else if r.drag_started() {
                                act = Some(Act::Dir(i, Some(cur_deg), true));
                            }
                            if dir.is_some() && ui.small_button("×").on_hover_text("No grain set: back to the automatic direction").clicked() {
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
                self.mirror_grain(&[i]);
            }
            Some(Act::Pin(i, on)) => self.set_pin(&[i], on),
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
        ui.label(format!("Level {} · {} faces", self.subd_stack.len(), self.surf.mesh.polys.len()));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.subd_smooth, true, "Smooth").on_hover_text("Rounds the shape (Catmull-Clark)");
            ui.selectable_value(&mut self.subd_smooth, false, "Simple").on_hover_text("Splits every face, keeps the shape exactly");
        });
        let mut act = 0;
        ui.horizontal(|ui| {
            let busy = self.bg_subd.is_some();
            if ui.add_enabled(!busy, egui::Button::new("▲ Subdivide")).on_hover_text("Split every face into smaller ones (done in the background)").clicked() {
                act = 1;
            }
            if busy {
                ui.spinner();
                ui.label(egui::RichText::new("refining…").weak());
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
        ui.checkbox(&mut self.show_nav_gizmo, "Show rotate, pan and zoom gizmos").on_hover_text("The axis ball and the pan / zoom buttons in the corner of the 3D view; mouse and keys keep working without them");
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
            self.mirror_grain(&ids);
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
