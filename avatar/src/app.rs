//! The window: client on the left, 3D view in the middle, outfit on the right.
//! The side panels are in `panels.rs`.

use crate::Args;
use crate::export::{self, ExportOptions, Item};
use crate::fmt_name;
use crate::geom::*;
use crate::link::{self, Link};
use crate::paws;
use crate::pieces::{Hot, Shown, Turntable, tag};
use crate::project::{self, Built, Opened, Packer, Setup, State, Worker, base_name, build};
use crate::render::{self, Camera, DrawMesh, Line3, SOLID};
use crate::theme::{self, ACCENT, HEADER, MESSAGE, SEAM, SELECT};
use eframe::egui;
use egui::{Color32, Key, Modifiers, RichText, Vec2};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct Shot {
    path: PathBuf,
    frames: u32,
    requested: bool,
    done: Arc<AtomicBool>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Outfit,
    Colors,
    Padding,
    Tail,
    Paws,
    Filling,
    Check,
    Export,
}

/// What to look at from nearby.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Near {
    Hand,
    Palm,
    Foot,
    Sole,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Closing {
    No,
    /// there are changes that are not in a file
    Asking,
    Yes,
}

/// What the 3D view shows.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Layers {
    pub avatar: bool,
    pub padding: bool,
    pub garments: bool,
    pub seams: bool,
    pub fur: bool,
    pub tapes: bool,
    pub panels: bool,
    pub see_through: bool,
}

/// What the export window asks before anything is written.
pub struct Asking {
    pub dir: Option<PathBuf>,
    /// files begin with this
    pub name: String,
    /// where a garment that is sent would go, or why it cannot
    pub to: Result<&'static str, &'static str>,
}

/// Hands are shown like this at first: comfortably open, as one holds them up.
pub const OPEN_HAND: f32 = crate::paws::EASY_OPEN;

pub struct FitApp {
    pub st: State,
    pub built: Built,
    worker: Worker,
    pub packer: Packer,
    /// the build whose pieces were last sent to be laid out
    packed: u64,
    /// counts finished builds, so the view knows when to redraw
    serial: u64,
    failed: Option<State>,
    undo: Vec<State>,
    redo: Vec<State>,
    committed: State,
    /// as it is in the file
    saved: State,
    pub closing: Closing,
    title: String,
    pub cam: Camera,
    pub layers: Layers,
    pub tab: Tab,
    /// the tail that was taken off, to put it on again
    /// the Paws tab shows the feet, not the hands
    pub on_feet: bool,
    /// how far the hands in hand paws are shown open: 1 = as wide as the paws are cut
    pub open_hand: f32,
    pub inch: bool,
    pub hovered_tape: Option<&'static str>,
    pub selected_seam: Option<(usize, usize)>,
    /// foam piece or join to point out in the 3D view
    pub hot: Hot,
    pub hot_piece: Option<usize>,
    /// part to print that the mouse points at in the list
    pub hot_part: Option<String>,
    /// which preview of the filling is shown, and whether it is in its own large window
    pub shown: Shown,
    pub pieces_open: bool,
    pub pieces_zoom: f32,
    pub small_view: Turntable,
    pub large_view: Turntable,
    /// letters of the foam joins in the 3D view: number of the join and place, in points
    tags: Vec<(usize, (f32, f32))>,
    pub export_opt: ExportOptions,
    pub asking: Option<Asking>,
    /// menu to open once, for a picture
    open_menu: Option<String>,
    pub last_dir: Option<PathBuf>,
    pub status: String,
    tex: Option<egui::TextureHandle>,
    logo: Option<egui::TextureHandle>,
    render_key: String,
    shot: Option<Shot>,
    pub return_to: Option<PathBuf>,
    /// the way to Ferret Pattern, once there is one
    pub link: Option<Link>,
    /// Ferret Pattern is not on this computer: what is made here goes to the maker as a file
    pub alone: bool,
    /// as it was sent last
    sent: Option<State>,
    auto_send: bool,
    /// Ferret Pattern is closing and waits for this window
    leaving: bool,
    pub file: Option<PathBuf>,
}

pub fn default_cam(h: f32) -> Camera {
    Camera { yaw: 0.55, pitch: 0.06, dist: 2.05 * h, target: v3(0.0, h * 0.50, 0.0), fov: 30f32.to_radians(), clip: render::FAR, close: render::FAR }
}

impl FitApp {
    pub fn new(ctx: &egui::Context, args: Args) -> Self {
        theme::setup(ctx);
        let st = State::from_args(&args);
        let built = build(&st, false, None);
        let mut app = FitApp {
            cam: default_cam(st.m.height),
            committed: st.clone(),
            saved: st.clone(),
            closing: Closing::No,
            title: String::new(),
            st,
            built,
            worker: Worker::new(ctx.clone()),
            packer: Packer::default(),
            packed: 0,
            serial: 1,
            failed: None,
            undo: vec![],
            redo: vec![],
            layers: Layers { avatar: true, padding: false, garments: true, seams: true, fur: false, tapes: false, panels: false, see_through: false },
            tab: Tab::Outfit,
            on_feet: false,
            open_hand: OPEN_HAND,
            inch: args.inch,
            hovered_tape: None,
            selected_seam: None,
            hot: Hot::default(),
            hot_piece: None,
            hot_part: None,
            shown: Shown::Padding,
            pieces_open: false,
            pieces_zoom: 7.0,
            small_view: Turntable::default(),
            large_view: Turntable::default(),
            tags: vec![],
            export_opt: ExportOptions::default(),
            asking: None,
            open_menu: None,
            last_dir: None,
            status: "Type the client's measurements. Everything else follows.".into(),
            tex: None,
            logo: None,
            render_key: String::new(),
            shot: args.screenshot.map(|p| Shot { path: p, frames: 0, requested: false, done: Arc::new(AtomicBool::new(false)) }),
            return_to: args.return_to,
            // (the tests say it themselves: what is built on this computer does not matter to them)
            alone: !cfg!(test) && args.ferret.is_none() && link::pattern_app().is_none(),
            link: args.ferret.map(|(dir, pid)| Link::from_opener(dir, pid)),
            sent: None,
            auto_send: args.auto_send,
            leaving: false,
            file: None,
        };
        if let Some(o) = args.open {
            app.open_hand = o.clamp(0.0, 1.0);
        }
        app.built.open_hands(app.open_hand);
        for l in args.show.iter().flat_map(|s| s.split(',')) {
            match l {
                "padding" => app.layers.padding = true,
                "fur" => app.layers.fur = true,
                "tapes" => app.layers.tapes = true,
                "panels" => app.layers.panels = true,
                "through" => app.layers.see_through = true,
                "noavatar" => app.layers.avatar = false,
                "nogarment" => app.layers.garments = false,
                "noseams" => app.layers.seams = false,
                "pieces" => app.pieces_open = true,
                "liner" => app.shown = Shown::Liner,
                "shells" => app.shown = Shown::Shells,
                "asking" => app.ask_export(),
                "menu-file" | "menu-edit" | "menu-view" | "menu-visibility" => app.open_menu = Some(l.to_string()),
                "outfit" => app.tab = Tab::Outfit,
                "colors" => app.tab = Tab::Colors,
                "pads" => app.tab = Tab::Padding,
                "tail" => app.tab = Tab::Tail,
                "paws" => app.tab = Tab::Paws,
                "hand" => app.look_near(Near::Hand),
                "palm" => app.look_near(Near::Palm),
                "foot" => app.look_near(Near::Foot),
                "sole" => app.look_near(Near::Sole),
                "filling" => app.tab = Tab::Filling,
                "check" => app.tab = Tab::Check,
                "export" => app.tab = Tab::Export,
                _ => {}
            }
        }
        if let Some(y) = args.yaw {
            app.cam.yaw = y;
        }
        if let Some(d) = args.dist {
            app.cam.dist = d;
        }
        if let Some(ty) = args.ty {
            app.cam.target.y = ty;
        }
        if app.alone {
            app.status = "Type the measurements and pick an outfit. When it is ready, save the design on the Export tab and send that file.".into();
        }
        if let Some(p) = args.file {
            app.open(&p);
        }
        if app.from_pattern() {
            app.export_opt = ExportOptions::only_send();
            app.status = "Opened from Ferret Pattern. When the outfit is ready, send it from the Export tab.".into();
        }
        app.open_from_pattern();
        if app.tab == Tab::Paws {
            app.on_feet |= !app.st.paws.hands.on;
        }
        if app.return_to.is_some() {
            app.status = "Opened from the pattern app. Adjust the garment, then send it back from the Export tab.".into();
        }
        app
    }

    // ------------------------------------------------------------ state

    /// Keep the shown result, the undo steps and the background builder up to date.
    fn sync(&mut self, ctx: &egui::Context) {
        let before = (self.st.m.inseam, self.st.m.back_waist_length, self.st.m.underbust);
        self.st.m.sanitize();
        let m = &self.st.m;
        if m.back_waist_length != before.1 {
            self.status = format!("Back waist length was limited to {}: with this height and inseam there is no room for more.", theme::len_text(m.back_waist_length, self.inch));
        } else if m.inseam != before.0 {
            self.status = format!("The inseam was limited to {} for this height.", theme::len_text(m.inseam, self.inch));
        } else if m.underbust != before.2 {
            self.status = "The underbust cannot be bigger than the bust.".into();
        }

        if let Some(r) = self.worker.take() {
            match r {
                Ok(b) => {
                    self.packer.stop();
                    self.built = *b;
                    self.built.open_hands(self.open_hand);
                    self.failed = None;
                    self.serial += 1;
                    if let Some((g, s)) = self.selected_seam {
                        if self.built.views.get(g).is_none_or(|v| s >= v.seams.len()) {
                            self.selected_seam = None;
                        }
                    }
                }
                Err(e) => {
                    self.status = e;
                    self.failed = Some(self.st.clone());
                }
            }
        }
        let held = ctx.input(|i| i.pointer.any_down());
        let changed = self.built.st != self.st;
        if !self.worker.busy && self.failed.as_ref() != Some(&self.st) && (changed || (self.built.draft && !held)) {
            self.packer.stop();
            self.worker.start(&self.st, changed && held);
        }
        // pieces are laid out better while someone looks at them, and before they are exported
        self.packer.take(&mut self.built);
        if self.is_current() && !held && self.packed != self.serial && matches!(self.tab, Tab::Filling | Tab::Check | Tab::Export) {
            self.packed = self.serial;
            self.packer.start(&self.built, ctx.clone());
        }
        // one undo step per finished change, not one per mouse move or key
        if self.st != self.committed && !held && !ctx.egui_wants_keyboard_input() {
            self.undo.push(std::mem::replace(&mut self.committed, self.st.clone()));
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    /// Tells one finished build from the next.
    pub fn stamp(&self) -> u64 {
        self.serial
    }

    pub fn is_current(&self) -> bool {
        self.built.st == self.st && !self.built.draft
    }

    fn step(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(s) = from.pop() {
            to.push(std::mem::replace(&mut self.st, s));
            self.committed = self.st.clone();
            self.status = if back { "Undone." } else { "Done again." }.into();
        }
    }

    pub fn open(&mut self, p: &Path) {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match State::load(p) {
            Ok(Opened::Project(s, setup)) => {
                self.st = *s;
                self.inch = setup.inch.unwrap_or(self.inch);
                self.layers = setup.layers.unwrap_or(self.layers);
                let send = [Item::SendGarment, Item::SendFilling].map(|i| (i, self.export_opt.has(i)));
                self.export_opt = setup.export.unwrap_or(self.export_opt.clone());
                if self.from_pattern() {
                    send.into_iter().for_each(|(i, on)| self.export_opt.set(i, on));
                } else if self.alone {
                    send.into_iter().for_each(|(i, _)| self.export_opt.set(i, false));
                }
                self.saved = self.st.clone();
                self.file = Some(p.to_path_buf());
                self.cam = default_cam(self.st.m.height);
                self.status = format!("Opened {name}.");
            }
            Ok(Opened::Client(m)) => {
                self.st.m = m;
                self.status = format!("Loaded the measurements in {name}.");
            }
            Err(e) => self.status = format!("Could not open {name}: {e}"),
        }
    }

    /// Save to the project's file, or ask for one. True if it is saved now.
    pub fn save(&mut self, ask: bool) -> bool {
        let p = match &self.file {
            Some(p) if !ask => Some(p.clone()),
            _ => rfd::FileDialog::new().add_filter("Avatar project", &["avatar"]).set_file_name(format!("{}.avatar", fmt_name(&self.st.m.client))).save_file(),
        };
        p.is_some_and(|p| self.save_to(p))
    }

    fn setup(&self) -> Setup {
        Setup { inch: Some(self.inch), layers: Some(self.layers), export: Some(self.export_opt.clone()) }
    }

    pub fn save_to(&mut self, p: PathBuf) -> bool {
        match self.st.save(&p, &self.setup()) {
            Ok(()) => {
                self.status = format!("Saved {}", p.display());
                self.saved = self.st.clone();
                self.file = Some(p);
                true
            }
            Err(e) => {
                self.status = format!("Could not save: {e}");
                false
            }
        }
    }

    // ------------------------------------------------------------ Ferret Pattern

    /// Opened from Ferret Pattern, which is still there.
    pub fn from_pattern(&self) -> bool {
        self.link.as_ref().is_some_and(|l| l.opened_here())
    }

    /// Where a garment that is sent would go.
    fn receiver(&mut self) -> Result<&'static str, &'static str> {
        let there = self.link.as_mut().and_then(|l| l.alive().then(|| l.opened_here()));
        match there {
            Some(true) => Ok("The window this one was opened from"),
            Some(false) => Ok("The window opened from here"),
            None if link::pattern_app().is_some() => Ok("Opens in a new window"),
            None => Err(link::NOT_FOUND),
        }
    }

    /// Hand the ticked garment and filling to Ferret Pattern. True if it is on its way.
    pub fn send(&mut self) -> bool {
        let fresh;
        let b = if self.is_current() {
            &self.built
        } else {
            fresh = build(&self.st, false, Some(&self.built.person));
            &fresh
        };
        let text = export::sent_project(b, &self.export_opt, &self.st.to_text(&self.setup()));
        let mut go = || -> Result<(), String> {
            if !self.link.as_mut().is_some_and(|l| l.alive()) {
                self.link = Some(Link::open()?);
            }
            self.link.as_mut().map_or(Ok(()), |l| l.send(&text))
        };
        match go() {
            Ok(()) => {
                self.sent = Some(self.st.clone());
                self.status = "Sending to Ferret Pattern…".into();
                true
            }
            Err(e) => {
                self.status = format!("Not sent: {e}.");
                false
            }
        }
    }

    /// Open the project that Ferret Pattern kept with its pieces, to change it here.
    fn open_from_pattern(&mut self) {
        let Some(p) = self.link.as_ref().and_then(|l| l.to_open()) else { return };
        let before = (self.has_changes(), self.st.clone());
        self.open(&p);
        let _ = std::fs::remove_file(&p);
        if self.file.take_if(|f| *f == p).is_some() {
            self.tab = Tab::Outfit;
            self.status = format!("Opened from Ferret Pattern. Change what you like, then send it from the Export tab.{}", if before.0 && before.1 != self.st { " Ctrl+Z brings back what was here." } else { "" });
        }
    }

    /// What Ferret Pattern says: it took what was sent, wants this window in front, or closes.
    fn poll_link(&mut self, ctx: &egui::Context) {
        if self.auto_send && self.is_current() {
            self.auto_send = false;
            if ![Item::SendGarment, Item::SendFilling].iter().any(|&i| self.export_opt.has(i)) {
                self.export_opt = ExportOptions::only_send();
            }
            self.send();
        }
        let Some(l) = &mut self.link else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        let came = l.arrived();
        if let Some(Err(why)) = came {
            self.sent = None;
            let why = if why.is_empty() { "you chose Not now there".into() } else { why };
            self.status = format!("Ferret Pattern did not take it: {why}. Send it again when you want it.");
        } else if came.is_some() {
            self.status = "Ferret Pattern has it. Change what you like here and send it again: the work done there is kept.".into();
            // Ferret Pattern keeps this project with the pieces, so nothing is lost without a file
            if let Some(s) = self.sent.take().filter(|_| self.file.is_none()) {
                self.saved = s;
            }
        } else if l.waiting() {
            self.status = "Waiting for Ferret Pattern: finish or close what is open there.".into();
        }
        if l.wants_front() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let quit = l.wants_quit();
        self.open_from_pattern();
        let Some(l) = &mut self.link else { return };
        if !l.alive() {
            l.clear();
            self.link = None;
            self.sent = None;
            if !quit {
                self.status = "Ferret Pattern was closed. This window stays open with your work.".into();
            }
            return;
        }
        if quit {
            self.leaving = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub fn has_changes(&self) -> bool {
        self.st != self.saved
    }

    /// The window's title, and a question before closing it would lose something.
    fn window_state(&mut self, ctx: &egui::Context) {
        let name = self.file.as_ref().and_then(|f| f.file_stem()).map_or("New project".into(), |n| n.to_string_lossy().to_string());
        let title = format!("{name}{} - Ferret Fit", if self.has_changes() { "*" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        let quiet = self.shot.is_some() || self.return_to.is_some() || self.closing == Closing::Yes;
        if ctx.input(|i| i.viewport().close_requested()) && !quiet && self.has_changes() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = Closing::Asking;
        }
        if self.closing == Closing::Asking {
            let r = egui::Modal::new(egui::Id::unique("closing")).show(ctx, |ui| {
                ui.label(RichText::new("Save before closing?").strong().size(15.0));
                ui.add_space(4.0);
                ui.label(format!("{name} has changes that are not saved yet."));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() && self.save(false) {
                        self.closing = Closing::Yes;
                    }
                    if ui.button("Close without saving").clicked() {
                        self.closing = Closing::Yes;
                    }
                    if ui.button("Cancel").clicked() {
                        self.closing = Closing::No;
                    }
                });
            });
            if r.should_close() && self.closing == Closing::Asking {
                self.closing = Closing::No;
            }
            if self.closing == Closing::No && std::mem::take(&mut self.leaving) {
                self.link.iter().for_each(|l| l.stay());
            }
            if self.closing == Closing::Yes {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("Avatar project or client", &["avatar", "json"]).pick_file() {
            self.open(&p);
        }
    }

    /// Only the avatar, as OBJ or STL.
    fn export_avatar(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter("OBJ mesh", &["obj"]).add_filter("STL mesh, to print", &["stl"]).set_file_name(format!("{}_avatar.obj", fmt_name(&self.st.m.client)));
        if let Some(p) = &self.last_dir {
            d = d.set_directory(p);
        }
        if let Some(p) = d.save_file() {
            self.write_avatar(&p);
        }
    }

    pub fn write_avatar(&mut self, p: &Path) {
        let fresh;
        let b = if self.is_current() {
            &self.built
        } else {
            fresh = build(&self.st, false, Some(&self.built.person));
            &fresh
        };
        let print = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("stl"));
        match std::fs::write(p, export::avatar(b, &self.export_opt, print)) {
            Ok(()) => {
                self.status = format!("Exported the avatar to {}", p.display());
                self.last_dir = p.parent().map(|d| d.to_path_buf());
            }
            Err(e) => self.status = format!("Export failed: {e}"),
        }
    }

    /// Open the window that shows what would be exported.
    pub fn ask_export(&mut self) {
        let to = self.receiver();
        let what = self.built.garments.first().map_or("avatar", |g| g.name.as_str());
        let dir = self.last_dir.clone().or_else(|| self.file.as_ref()?.parent().map(|p| p.to_path_buf()));
        self.asking = Some(Asking { dir, to, name: fmt_name(&format!("{} {what}", self.st.m.client)) });
    }

    /// Write the ticked items next to `<path>.obj`. True if it worked.
    pub fn do_export(&mut self, path: &Path, opt: &ExportOptions) -> bool {
        // always from a full-quality build of what is on the panels right now
        let fresh;
        let b = if self.is_current() {
            &self.built
        } else {
            fresh = build(&self.st, false, Some(&self.built.person));
            &fresh
        };
        match export::export(path, b, opt) {
            Ok(files) => {
                let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                self.status = format!("Exported {} {} to {}", files.len(), if files.len() == 1 { "file" } else { "files" }, dir.display());
                self.last_dir = Some(dir);
                true
            }
            Err(e) => {
                self.status = format!("Export failed: {e}");
                false
            }
        }
    }

    /// Every file that will be written, and where: nothing is written before this is confirmed.
    fn export_window(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.asking.take() else { return };
        let ready = self.is_current();
        let files: Vec<(String, Item)> = if ready { export::files(&self.built, &fmt_name(&ask.name), &self.export_opt).into_iter().map(|f| (f.name, f.item)).collect() } else { vec![] };
        let sends = if ready { export::sending(&self.built, &self.export_opt) } else { vec![] };
        let to = if sends.is_empty() { Ok("") } else { ask.to };
        let there = ask.dir.as_ref().map_or(0, |d| files.iter().filter(|f| d.join(&f.0).exists()).count());
        let (mut go, mut close) = (false, false);
        let r = egui::Modal::new(egui::Id::unique("export")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(RichText::new(if sends.is_empty() { "Export to a folder" } else if files.is_empty() { "Send to Ferret Pattern" } else { "Send and export" }).strong().size(16.0));
            ui.add_space(4.0);
            theme::group(ui, "Where", |ui| {
                if !sends.is_empty() {
                    theme::row(ui, "Ferret Pattern", "", |ui| match to {
                        Ok(t) => ui.label(t),
                        Err(t) => ui.add(egui::Label::new(RichText::new(t).color(theme::WARN)).wrap()),
                    });
                }
                if files.is_empty() && !sends.is_empty() {
                    return;
                }
                theme::row(ui, "Folder", "", |ui| {
                    if ui.button("Choose…").clicked() {
                        let mut d = rfd::FileDialog::new();
                        if let Some(p) = &ask.dir {
                            d = d.set_directory(p);
                        }
                        ask.dir = d.pick_folder().or(ask.dir.take());
                    }
                    let (t, c) = ask.dir.as_ref().map_or(("No folder chosen yet".to_string(), theme::WARN), |d| (d.display().to_string(), Color32::from_gray(0xd9)));
                    ui.add(egui::Label::new(RichText::new(&t).color(c)).truncate()).on_hover_text(t);
                });
                theme::row(ui, "Files begin with", "", |ui| ui.add(egui::TextEdit::singleline(&mut ask.name).desired_width(ui.available_width() - 8.0)));
            });
            let n = format!("{} {}", files.len(), if files.len() == 1 { "file" } else { "files" });
            let what = match (sends.is_empty(), files.is_empty()) {
                (true, _) => format!("What: {n}"),
                (_, true) => "What".into(),
                _ => format!("What: {n}, and into Ferret Pattern"),
            };
            theme::group(ui, &what, |ui| {
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 360.0).clamp(120.0, 420.0)).auto_shrink([false, true]).show(ui, |ui| {
                    if !ready {
                        theme::note(ui, "Working out the pieces…");
                    }
                    for (item, text) in &sends {
                        ui.label(RichText::new(format!("{}, into Ferret Pattern", item.about().0)).strong());
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(RichText::new(text).color(Color32::from_gray(190)));
                        });
                    }
                    let mut last = None;
                    for (name, item) in &files {
                        if last != Some(*item) {
                            ui.label(RichText::new(item.about().0).strong());
                            last = Some(*item);
                        }
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(RichText::new(name).color(Color32::from_gray(190)));
                        });
                    }
                });
            });
            if there > 0 {
                ui.label(RichText::new(format!("{there} of them {} in that folder already and will be replaced.", if there == 1 { "is" } else { "are" })).color(MESSAGE));
            }
            if !sends.is_empty() {
                theme::note(ui, "The avatar's body stays here. If this outfit was sent before, it is brought up to date there, and the work done on it is kept.");
            }
            if self.packer.busy() {
                theme::note(ui, "Still finding a tighter layout for the pieces. You can wait for it, or export the present one.");
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let (some, there) = (!files.is_empty(), files.is_empty() || ask.dir.is_some());
                go = ui.add_enabled(ready && there && to.is_ok() && (some || !sends.is_empty()), egui::Button::new(RichText::new(if some { "Export" } else { "Send" }).strong())).clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if go {
            let opt = self.export_opt.clone();
            close = match ask.dir.clone().filter(|_| !files.is_empty()) {
                Some(d) => self.do_export(&d.join(format!("{}.obj", fmt_name(&ask.name))), &opt),
                None => true,
            };
            if close && !sends.is_empty() {
                let wrote = std::mem::take(&mut self.status);
                close = self.send();
                if close && !files.is_empty() {
                    self.status = format!("{wrote}. {}", self.status);
                }
            }
        }
        if !close && !r.should_close() {
            self.asking = Some(ask);
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let cmd = Modifiers::COMMAND;
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(cmd, Key::S) {
            self.save(false);
        }
        if pressed(cmd, Key::O) {
            self.open_dialog();
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if pressed(cmd | Modifiers::SHIFT, Key::Z) || pressed(cmd, Key::Y) {
            self.step(false);
        }
        if pressed(cmd, Key::Z) {
            self.step(true);
        }
        for (k, yaw) in [(Key::Num1, 0.0), (Key::Num3, PI / 2.0), (Key::Num9, PI)] {
            if pressed(Modifiers::NONE, k) {
                self.look(yaw);
            }
        }
    }

    pub fn look(&mut self, yaw: f32) {
        self.cam = Camera { yaw, pitch: 0.03, ..default_cam(self.st.m.height) };
    }

    /// Go near one of the paws.
    pub fn look_near(&mut self, n: Near) {
        let hand = matches!(n, Near::Hand | Near::Palm);
        self.on_feet = !hand;
        let mine = |name: &str| paws::is_paw(name) && paws::is_hand(name) == hand && name.ends_with(" L");
        let pts = || self.built.garments.iter().flat_map(|g| &g.panels).filter(|p| mine(&p.name)).flat_map(|p| &p.p);
        let (lo, hi) = pts().fold((v3(1e9, 1e9, 1e9), v3(-1e9, -1e9, -1e9)), |(a, b), p| (v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)), v3(b.x.max(p.x), b.y.max(p.y), b.z.max(p.z))));
        if lo.x > hi.x {
            return;
        }
        let target = (lo + hi) * 0.5;
        let far = pts().map(|p| (*p - target).len()).fold(0.0, f32::max);
        let up = self.built.person.body.hand_frame.up;
        let from = match n {
            // (straight on, so that a line that is level looks level)
            Near::Hand => up,
            Near::Palm => -up,
            Near::Foot => v3(0.55, 0.42, 1.0),
            Near::Sole => v3(0.12, -1.0, 0.30),
        }
        .norm();
        let dist = (far * 4.3).max(60.0);
        self.cam = Camera { yaw: from.x.atan2(from.z), pitch: from.y.asin(), dist, target, clip: far * 1.5, close: dist, ..self.cam };
    }

    // ------------------------------------------------------------ 3D view

    /// The camera, seeing more in a tall and narrow view so that the arms stay in the picture.
    fn lens(&self, size: Vec2) -> Camera {
        let wide = (0.85 * size.y / size.x.max(1.0)).max(1.0);
        Camera { fov: 2.0 * ((self.cam.fov * 0.5).tan() * wide).atan(), ..self.cam }
    }

    fn render_view(&mut self, ctx: &egui::Context, size: Vec2, interacting: bool) {
        let ppp = ctx.pixels_per_point();
        let w = (size.x * ppp).round().max(16.0) as usize;
        let h = (size.y * ppp).round().max(16.0) as usize;
        let ss = if interacting { 1 } else { 2 };
        let key = format!("{w}x{h}x{ss} {} {:?} {:?} {:?} {:?} {:?} {}", self.open_hand, self.cam, self.layers, self.hovered_tape, self.selected_seam, self.pointed(), self.serial);
        if key == self.render_key && self.tex.is_some() {
            return;
        }
        self.render_key = key;
        let l = self.layers;
        for v in &mut self.built.views {
            v.show_tints(l.panels);
        }
        let hot = self.pointed();
        let b = &self.built;
        let mut meshes = Vec::new();
        if l.avatar {
            meshes.push(DrawMesh { mesh: &b.skin, cloth: false, shininess: 0.10, cover: SOLID, behind: 0.0 });
        }
        if l.padding {
            meshes.push(DrawMesh { mesh: &b.pads_mesh, cloth: false, shininess: 0.0, cover: if l.see_through && l.avatar { 0b0110 } else { SOLID }, behind: if l.garments && !l.see_through { 1.0 } else { 0.0 } });
        }
        if l.garments {
            meshes.push(DrawMesh { mesh: &b.hard_mesh, cloth: false, shininess: 0.35, cover: SOLID, behind: 0.0 });
            for v in &b.views {
                meshes.push(DrawMesh { mesh: &v.mesh, cloth: true, shininess: 0.03, cover: if !l.see_through { SOLID } else if l.padding { 0b0001 } else { 0b0011 }, behind: 0.0 });
            }
        }
        let mut lines = Vec::new();
        for i in -6..=6 {
            let t = i as f32 * 20.0;
            let grey = [0x55; 3];
            let (cx, cz) = if i == 0 { ([0x4a, 0x7a, 0x3a], [0x9a, 0x3f, 0x3a]) } else { (grey, grey) };
            for (a, b, color) in [(v3(t, b.ground, -120.0), v3(t, b.ground, 120.0), cx), (v3(-120.0, b.ground, t), v3(120.0, b.ground, t), cz)] {
                lines.push(Line3 { a, b, color, width: 1.0, dash: 0.0, bias: 0.3 });
            }
        }
        let fur = l.fur && l.garments && !l.panels && !l.see_through;
        if l.garments {
            // seams sink into the fur, so they are drawn a little stronger there
            for (gi, v) in b.views.iter().enumerate() {
                for (si, s) in v.seams.iter().enumerate() {
                    let sel = self.selected_seam == Some((gi, si));
                    if !l.seams && !sel {
                        continue;
                    }
                    let bias = if sel { 1000.0 } else if fur { b.garments[gi].fabrics.iter().fold(0.6, |a: f32, f| a.max(f.pile * 0.8)) } else { 0.6 };
                    for p in s.pts.windows(2) {
                        lines.push(Line3 { a: p[0], b: p[1], color: if sel { SELECT } else { SEAM }, width: if sel { 3.0 } else { 1.5 }, dash: 0.0, bias });
                    }
                }
                for s in &v.slits {
                    let color = if s.dark { [0xd8; 3] } else { [0x16, 0x12, 0x12] };
                    lines.extend(s.pts.windows(2).map(|p| Line3 { a: p[0], b: p[1], color, width: 4.0, dash: 0.0, bias: if fur { 1.4 } else { 0.6 } }));
                }
            }
        }
        // where the foam pieces meet
        let open = l.padding && l.seams && !(l.garments && !l.see_through);
        self.tags = match b.padding.foam.garments.first() {
            Some(g) if open => b.padding.foam.assembly.tags(g, l.avatar.then_some(&b.person.body), &self.lens(size), (size.x, size.y), 22.0),
            _ => vec![],
        };
        if let (Some(g), Some(f)) = (b.padding.foam.garments.first(), b.padding.foam.flats.first()) {
            let rim = hot.piece.and_then(|i| Some((&g.panels.get(i)?.p, &f.get(i)?.as_ref()?.rim)));
            let mut on: Vec<[V3; 2]> = rim.map_or(vec![], |(p, r)| (0..r.len()).map(|k| [p[r[k]], p[r[(k + 1) % r.len()]]]).collect());
            if let Some(s) = hot.join.and_then(|j| g.seams.get(b.padding.foam.assembly.joins.get(j)?.seam)) {
                on.extend(s.a.idx.windows(2).map(|w| [g.panels[s.a.panel].p[w[0]], g.panels[s.a.panel].p[w[1]]]));
            }
            lines.extend(on.into_iter().map(|[a, b]| Line3 { a, b, color: SELECT, width: 3.0, dash: 0.0, bias: 1000.0 }));
        }
        if open {
            lines.extend(b.padding.foam.joins.iter().map(|&[a, b]| Line3 { a, b, color: [0x6b, 0x4a, 0x1c], width: 1.5, dash: 0.0, bias: 0.8 }));
        }
        for (k, pts) in &b.tapes {
            let hot = self.hovered_tape == Some(*k);
            if !l.tapes && !hot {
                continue;
            }
            for p in pts.windows(2) {
                lines.push(Line3 { a: p[0], b: p[1], color: if hot { SELECT } else { [0x6f, 0xa0, 0xe0] }, width: if hot { 3.0 } else { 1.5 }, dash: 0.0, bias: if hot { 1000.0 } else { 0.8 } });
            }
        }
        let mut hair = Vec::new();
        if fur {
            let step = if interacting { 3 } else { 1 };
            for h in b.views.iter().map(|v| &v.hair) {
                hair.extend(h.iter().step_by(step).copied());
            }
        }
        let img = render::render(w, h, ss, &self.lens(size), &render::Scene { meshes, lines, strands: &hair, back: render::VIEW });
        match &mut self.tex {
            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
            None => self.tex = Some(ctx.load_texture("viewport", img, egui::TextureOptions::LINEAR)),
        }
    }

    fn ui_viewport(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let mut moving = false;
        let d = resp.drag_delta();
        if resp.dragged_by(egui::PointerButton::Primary) {
            self.cam.yaw -= d.x * 0.008;
            self.cam.pitch = (self.cam.pitch + d.y * 0.006).clamp(-1.3, 1.45);
            moving = true;
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            let (_, right, up, _) = self.cam.basis();
            let k = self.cam.dist * (self.lens(rect.size()).fov * 0.5).tan() * 2.0 / rect.height().max(1.0);
            self.cam.target = self.cam.target + right * (-d.x * k) + up * (d.y * k);
            moving = true;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta().y);
            if scroll != 0.0 {
                self.cam.dist = (self.cam.dist * (-scroll * 0.0015).exp()).clamp(40.0, 1200.0);
                moving = true;
            }
        }
        if resp.double_clicked() {
            self.cam = default_cam(self.st.m.height);
        }
        let ctx = ui.ctx().clone();
        let held = ctx.input(|i| i.pointer.any_down());
        self.render_view(&ctx, rect.size(), moving || held || self.built.draft);
        if let Some(t) = &self.tex {
            ui.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        for (j, (x, y)) in &self.tags {
            if let Some(j) = self.built.padding.foam.assembly.joins.get(*j) {
                tag(ui.painter(), rect.min + Vec2::new(*x, *y), &j.letter, j.color, 10.0);
            }
        }
        let text = |pos: egui::Pos2, al: egui::Align2, t: String, size: f32, c: Color32| {
            let f = egui::FontId::proportional(size);
            ui.painter().text(pos + Vec2::splat(1.0), al, &t, f.clone(), Color32::from_black_alpha(130));
            ui.painter().text(pos, al, &t, f, c);
        };
        let view = |yaw: f32| (self.cam.yaw - yaw).abs() < 1e-3 && self.cam.pitch.abs() < 0.05;
        let name = [("Front view", 0.0), ("Left side", PI / 2.0), ("Right side", -PI / 2.0), ("Back view", PI)].iter().find(|v| view(v.1)).map_or("User Perspective", |v| v.0);
        let at = rect.left_top() + Vec2::new(12.0, 10.0);
        text(at, egui::Align2::LEFT_TOP, name.to_string(), 13.0, Color32::from_gray(225));
        let m = &self.st.m;
        text(at + Vec2::new(0.0, 18.0), egui::Align2::LEFT_TOP, format!("{} | {} body, {}", m.client, base_name(m.base), theme::len_text(m.height, self.inch)), 12.0, Color32::from_gray(190));
        if let Some((g, s)) = self.selected_seam {
            if let Some(v) = self.built.views.get(g).and_then(|v| v.seams.get(s)) {
                text(rect.center_top() + Vec2::new(0.0, 12.0), egui::Align2::CENTER_TOP, format!("{}: {}", v.name, theme::len_text(v.len, self.inch)), 14.0, Color32::from_rgb(SELECT[0], SELECT[1], SELECT[2]));
            }
        }
        if self.worker.busy {
            text(rect.right_top() + Vec2::new(-12.0, 10.0), egui::Align2::RIGHT_TOP, "Updating…".into(), 12.0, Color32::from_gray(170));
        }
    }

    // ------------------------------------------------------------ bars

    fn ui_top_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            let logo = self.logo.get_or_insert_with(|| ui.ctx().load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([256, 256], crate::LOGO), egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))));
            ui.add(egui::Image::new((logo.id(), Vec2::splat(20.0))));
            ui.label(RichText::new("Ferret Fit").strong().size(15.0).color(ACCENT));
            ui.add_space(6.0);
            let entry = |ui: &mut egui::Ui, on: bool, name: &str, keys: &str| ui.add_enabled(on, egui::Button::new(name).shortcut_text(keys).min_size(Vec2::new(150.0, 0.0))).clicked();
            let file = ui.menu_button("File", |ui| {
                if entry(ui, true, "Open…", "Ctrl+O") {
                    self.open_dialog();
                }
                if entry(ui, true, "Save", "Ctrl+S") {
                    self.save(false);
                }
                ui.separator();
                if entry(ui, true, "Export avatar mesh…", "") {
                    self.export_avatar();
                }
            });
            let edit = ui.menu_button("Edit", |ui| {
                if entry(ui, !self.undo.is_empty(), "Undo", "Ctrl+Z") {
                    self.step(true);
                }
                if entry(ui, !self.redo.is_empty(), "Redo", "Ctrl+Shift+Z") {
                    self.step(false);
                }
            });
            let view = ui.menu_button("View", |ui| {
                for (name, yaw, key) in [("Front", 0.0, "1"), ("Side", PI / 2.0, "3"), ("Back", PI, "9")] {
                    if entry(ui, true, name, key) {
                        self.look(yaw);
                    }
                }
                ui.separator();
                if entry(ui, true, "Reset view", "Double-click") {
                    self.cam = default_cam(self.st.m.height);
                }
            });
            ui.separator();
            let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            let (seen, _) = egui::containers::menu::MenuButton::from_button(egui::Button::new("👁 Visibility ▾").fill(Color32::from_gray(0x46))).config(stay).ui(ui, |ui| {
                ui.set_min_width(170.0);
                let l = &mut self.layers;
                let tick = |ui: &mut egui::Ui, on: &mut bool, name: &str, help: &str| ui.checkbox(on, name).on_hover_text(help);
                theme::note(ui, "Show");
                tick(ui, &mut l.avatar, "Avatar", "The client's body");
                tick(ui, &mut l.garments, "Garment", "The outfit");
                ui.separator();
                theme::note(ui, "On the garment");
                tick(ui, &mut l.seams, "Seams", "Where the pieces are sewn together");
                tick(ui, &mut l.panels, "Pieces", "One color per pattern piece");
                ui.separator();
                theme::note(ui, "On the body");
                tick(ui, &mut l.tapes, "Tape lines", "Where every measurement is taken");
            });
            // what is switched all the time is always in reach
            let l = &mut self.layers;
            let quick = |ui: &mut egui::Ui, on: &mut bool, name: &str, help: &str| {
                let b = egui::Button::new(name);
                let r = ui.add(if *on { b.selected(true) } else { b.fill(Color32::from_gray(0x46)) }).on_hover_text(help);
                *on ^= r.clicked();
                r
            };
            if quick(ui, &mut l.padding, "Filling", "The filling between body and suit. See-through comes on with it, or the suit would hide it").clicked() {
                l.see_through |= l.padding && l.garments;
            }
            quick(ui, &mut l.fur, "Fur", "The pile, with the direction it lies in");
            quick(ui, &mut l.see_through, "See-through", "Look through the garment at the filling and the body");
            for (name, r) in [("menu-file", file.response), ("menu-edit", edit.response), ("menu-view", view.response), ("menu-visibility", seen)] {
                if self.open_menu.as_deref() == Some(name) {
                    egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r));
                    self.open_menu = None;
                }
            }
        });
    }

    fn ui_status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Drag: turn   Right-drag: move   Scroll: zoom   Double-click: reset view").size(12.0).color(Color32::from_gray(150)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (p, s): (usize, usize) = self.built.garments.iter().fold((0, 0), |a, g| (a.0 + g.panels.len(), a.1 + g.seams.len()));
                ui.label(RichText::new(format!("{p} pieces, {s} seams")).size(12.0).color(Color32::from_gray(150)));
            });
        });
        ui.label(RichText::new(&self.status).size(12.5).color(MESSAGE));
    }

    /// Automatic picture of the window (`--screenshot`): once everything is built and drawn.
    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let ready = self.is_current() && !self.worker.busy;
        let ready = ready && !self.packer.busy();
        if let Some(shot) = &mut self.shot {
            if ready {
                shot.frames += 1;
            }
            if shot.done.load(Ordering::SeqCst) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if shot.frames >= 25 && !shot.requested {
                shot.requested = true;
                let (path, done, c2) = (shot.path.clone(), shot.done.clone(), ctx.clone());
                ctx.request_screenshot(move |img| {
                    if let Err(e) = save_png(&path, &img) {
                        eprintln!("screenshot failed: {e}");
                    }
                    done.store(true, Ordering::SeqCst);
                    c2.request_repaint();
                });
            }
            ctx.request_repaint();
        }
    }
}

impl FitApp {
    /// One picture of the window.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.keys(&ctx);
        let dropped: Option<PathBuf> = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())).filter(|p| !p.as_os_str().is_empty());
        if let Some(p) = dropped {
            self.open(&p);
        }
        let side = egui::Frame::new().fill(theme::SIDE).inner_margin(egui::Margin::same(8));
        egui::Panel::top("topbar").frame(egui::Frame::new().fill(HEADER).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| self.ui_top_bar(ui));
        egui::Panel::bottom("status").frame(egui::Frame::new().fill(HEADER).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| self.ui_status(ui));
        egui::Panel::left("client").default_size(292.0).size_range(260.0..=420.0).frame(side).show(ui, |ui| self.ui_client(ui));
        egui::Panel::right("outfit").default_size(376.0).size_range(360.0..=540.0).frame(side).show(ui, |ui| self.ui_outfit(ui));
        self.sync(&ctx);
        self.poll_link(&ctx);
        egui::CentralPanel::no_frame().show(ui, |ui| self.ui_viewport(ui));
        self.pieces_window(&ctx);
        self.export_window(&ctx);
        self.window_state(&ctx);
        self.screenshot_step(&ctx);
    }
}

impl eframe::App for FitApp {
    /// While the window is minimized nothing else runs: show it when Ferret Pattern calls.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.look_while_hidden(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

impl FitApp {
    /// While the window is minimized nothing is drawn, and only this runs.
    pub fn look_while_hidden(&mut self, ctx: &egui::Context) {
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true) || i.viewport().visible() == Some(false));
        // closed from the taskbar: the question about unsaved work needs the window
        let quiet = self.shot.is_some() || self.return_to.is_some() || self.closing == Closing::Yes;
        if hidden && !quiet && ctx.input(|i| i.viewport().close_requested()) && self.has_changes() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = Closing::Asking;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let Some(l) = self.link.as_ref().filter(|_| hidden) else { return };
        if l.calls() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }
}

/// Export without a window.
pub fn export_state(st: &State, path: &Path, opt: &ExportOptions) -> Result<Vec<PathBuf>, String> {
    let mut b = project::build(st, false, None);
    b.pack();
    export::export(path, &b, opt)
}

pub fn save_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(path, png_of(img)?).map_err(|e| e.to_string())
}

/// A picture as a PNG file.
pub fn png_of(img: &egui::ColorImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let size = img.resolution();
    let mut enc = png::Encoder::new(&mut out, size[0] as u32, size[1] as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = img.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    wr.write_image_data(&data).map_err(|e| e.to_string())?;
    wr.finish().map_err(|e| e.to_string())?;
    Ok(out)
}
