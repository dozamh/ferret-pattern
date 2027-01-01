#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod body;
mod cover;
mod cut;
mod drawing;
mod export;
mod face;
mod field;
mod flat;
mod foam;
mod fur;
mod garment;
mod geom;
mod legs;
mod link;
mod marks;
mod measure;
mod nest;
mod palette;
mod panels;
mod paws;
mod pdf;
mod pieces;
mod project;
mod render;
mod sheets;
mod suit;
mod tail;
#[cfg(test)]
mod tests;
mod theme;

use eframe::egui;
use std::path::{Path, PathBuf};

/// 256 x 256 points, RGBA.
pub const LOGO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_256.rgba"));

#[derive(Default, Clone)]
pub struct Args {
    pub screenshot: Option<PathBuf>,
    pub client: Option<PathBuf>,
    /// a project given without a word before it: dropped on the program, or "Open with"
    pub file: Option<PathBuf>,
    pub top: Option<String>,
    pub bottom: Option<String>,
    pub return_to: Option<PathBuf>,
    /// the folder shared with the Ferret Pattern window that opened this one, and its number
    pub ferret: Option<(PathBuf, u32)>,
    /// send as soon as everything is built
    pub auto_send: bool,
    pub window: Option<[f32; 2]>,
    pub export: Option<PathBuf>,
    pub separate: bool,
    pub yaw: Option<f32>,
    pub male: bool,
    pub size: Option<String>,
    pub dist: Option<f32>,
    pub ty: Option<f32>,
    pub tail: Option<String>,
    pub empty_tail: bool,
    pub covers: Option<String>,
    pub chest: Option<String>,
    pub pads: Option<String>,
    pub digi: bool,
    pub no_calves: bool,
    pub filling: Option<String>,
    pub hands: Option<String>,
    pub feet: Option<String>,
    pub show: Option<String>,
    pub open: Option<f32>,
    pub inch: bool,
}

/// A name that is safe to use for a file.
pub fn fmt_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    let t = t.split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_");
    if t.is_empty() { "avatar".into() } else { t }
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--screenshot" => a.screenshot = it.next().map(PathBuf::from),
            "--client" => a.client = it.next().map(PathBuf::from),
            "--top" => a.top = it.next(),
            "--bottom" => a.bottom = it.next(),
            "--ferret" => {
                let pid = a.ferret.as_ref().map_or(0, |f| f.1);
                a.ferret = it.next().map(|d| (PathBuf::from(d), pid));
            }
            "--parent" => {
                if let (Some(f), Some(pid)) = (&mut a.ferret, it.next().and_then(|v| v.parse().ok())) {
                    f.1 = pid;
                }
            }
            "--auto-send" => a.auto_send = true,
            "--return-to" => a.return_to = it.next().map(PathBuf::from),
            "--export" => a.export = it.next().map(PathBuf::from),
            "--separate-panels" => a.separate = true,
            "--yaw" => a.yaw = it.next().and_then(|v| v.parse().ok()),
            "--male" => a.male = true,
            "--size" => a.size = it.next(),
            "--dist" => a.dist = it.next().and_then(|v| v.parse().ok()),
            "--tail" => a.tail = it.next(),
            "--empty-tail" => a.empty_tail = true,
            "--covers" => a.covers = it.next(),
            "--chest" => a.chest = it.next(),
            "--padding" => a.pads = it.next(),
            "--filling" => a.filling = it.next(),
            "--hands" => a.hands = it.next(),
            "--feet" => a.feet = it.next(),
            "--show" => a.show = it.next(),
            "--open" => a.open = it.next().and_then(|v| v.parse().ok()),
            "--digitigrade" => a.digi = true,
            "--no-calves" => a.no_calves = true,
            "--inch" => a.inch = true,
            "--window" => a.window = it.next().and_then(|v| v.split_once('x').and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))),
            "--ty" => a.ty = it.next().and_then(|v| v.parse().ok()),
            "--help" | "-h" => {
                println!(
                    "Ferret Fit: a client's body from measurements, with clothes and fursuits fitted on it\n\n\
                     <file.avatar>            open this project\n\
                     --client <file>          open a project (.avatar) or a client's measurements (.json)\n\
                     --top <none|fursuit|spandex|tshirt|longsleeve|tank|dress>\n\
                     --bottom <none|trousers|shorts|skirt>\n\
                     --tail <none|wolf|fox|husky|cat|lion|raccoon|skunk|ferret|bunny|deer|dragon|shark>\n\
                     --empty-tail             no filling for the tail, to stuff it by hand\n\
                     --covers <full-suit|sleeves|legs|sleeves-and-legs>\n\
                     --chest <masculine|feminine|rounded>\n\
                     --padding <list>         pads to put on, like thighs,calves=3,hips (cm) or all\n\
                     --digitigrade            legs like an animal's, with a hock\n\
                     --no-calves              the suit's legs end below the knee\n\
                     --hands <list>           hand paws: four, five or hooves, and any of sewn (into the suit),\n\
                                              slits (finger escapes), wrist (opening), print or no-claws,\n\
                                              hard (printed hooves), no-pads, no-lining, one-piece (no cuff),\n\
                                              claw=4 (cm), pointed=80 (%), filling=1.5 (cm), longer=1 (cm),\n\
                                              right=ffffff (the color of the other paw)\n\
                     --feet <list>            feet paws: low, digitigrade, hooves or sock, and any of sewn,\n\
                                              foam (sole), claws, print, hard, three (toes), no-pads, no-lining,\n\
                                              calf (filled in the paws, not in the suit), claw=, pointed=, right=\n\
                     --male                   start from the male body\n\
                     --size <XS to XXL>       with the measurements of that size\n\
                     --inch                   show lengths in inches\n\
                     --return-to <file.obj>   show 'Send to the pattern app': writes the mesh there and closes\n\
                     --ferret <folder> --parent <number>\n\
                                              opened from Ferret Pattern: what is sent goes to that window\n\
                     --auto-send              send to Ferret Pattern as soon as all is built\n\
                     --export <file.obj>      export without opening a window\n\
                     --filling <print|foam>   parts to print, or pieces to cut from sheet foam\n\
                     --separate-panels        export the pieces apart from each other\n\
                     --screenshot <file.png>  save a picture of the window and exit; for the picture also\n\
                     --window <1500x940>, --yaw (radians), --dist, --ty (cm) for the camera and\n\
                     --open <0 to 1>          how far the hands are open in paws: 0 = fingers together,
                                              0.5 = comfortable, 1 = as they are made\n\
                     --show <list>            any of outfit, colors, pads, paws, tail, filling, check, export (tab), liner,\n\
                                              shells (preview), pieces, asking (windows), menu-file, menu-edit, menu-view,\n\
                                              menu-visibility, padding, fur, tapes, panels, through, nogarment,\n\
                                              noavatar, noseams"
                );
                std::process::exit(0);
            }
            _ if !k.starts_with('-') && Path::new(&k).is_file() => a.file = Some(PathBuf::from(k)),
            _ => {}
        }
    }
    a
}

fn main() -> eframe::Result<()> {
    let args = parse_args();

    if let Some(out) = args.export.clone() {
        let st = project::State::from_args(&args);
        match app::export_state(&st, &out, &export::ExportOptions { separate_panels: args.separate, ..Default::default() }) {
            Ok(files) => {
                for f in files {
                    println!("{}", f.display());
                }
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }

    let shot = args.screenshot.is_some();
    // the logo is prepared by build.rs from assets/icon.png
    let icon = egui::IconData { rgba: LOGO.to_vec(), width: 256, height: 256 };
    let mut vp = egui::ViewportBuilder::default()
        .with_title("Ferret Fit")
        .with_icon(std::sync::Arc::new(icon))
        .with_inner_size(args.window.unwrap_or([1500.0, 940.0]))
        .with_min_inner_size([960.0, 600.0]);
    if shot {
        vp = vp.with_active(false);
        #[cfg(target_os = "windows")]
        {
            vp = vp.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = eframe::NativeOptions { viewport: vp, ..Default::default() };
    if shot {
        options.run_and_return = true;
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }));
        }
    }
    eframe::run_native(
        "Ferret Fit",
        options,
        Box::new(move |cc| Ok(Box::new(app::FitApp::new(&cc.egui_ctx, args)))),
    )
}

