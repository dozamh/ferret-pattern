#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cut;
mod scan;
mod solve;
mod drawn;
mod fit;
mod io;
mod mesh;
mod nest;
mod pattern;
mod pdf;
mod surface;
mod unfold;
mod view3d;

use std::sync::{Arc, Mutex};

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let shot_path = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);

    // the icon is prepared by build.rs from assets/icon.png
    let icon = egui::IconData { rgba: include_bytes!(concat!(env!("OUT_DIR"), "/icon_256.rgba")).to_vec(), width: 256, height: 256 };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Ferret Pattern — 3D to fabric patterns")
        .with_icon(Arc::new(icon))
        .with_inner_size([1600.0, 920.0])
        .with_min_inner_size([900.0, 560.0]);
    let quiet = shot_path.is_some() || args.iter().any(|a| a == "--play");
    if quiet {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    if shot_path.is_some() {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }

    let shot = shot_path.map(|path| app::Shot {
        path,
        frames: 0,
        requested: false,
        image: Arc::new(Mutex::new(None)),
        done: false,
    });
    eframe::run_native(
        "Ferret Pattern",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, shot)))),
    )
}
