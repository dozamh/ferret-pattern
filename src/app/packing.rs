//! The Pack buttons: the tightest layout is looked for in the background, and the pieces move
//! once, when it is found.

use super::*;
use crate::nest::Effort;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Where one piece lies: angle, place, fabric, pinned, mirrored, direction, allowances, shape.
type Lie = (f64, V2, usize, bool, bool, Option<f64>, Option<f64>, f64, usize, f64);

/// What packing depends on. When it changes while packing runs, the result is of no use.
#[derive(PartialEq)]
struct Look {
    pieces: Vec<Lie>,
    fabrics: Vec<Fabric>,
    set: (f64, f64, bool, pattern::Printer),
}

pub(super) struct PackJob {
    rx: std::sync::mpsc::Receiver<(Vec<Island>, Vec<Fabric>, Vec<Canvas>)>,
    stop: Arc<AtomicBool>,
    look: Look,
    start: Instant,
    time: Duration,
    /// the fabric being packed (None: all, or the selected pieces)
    fabric: Option<usize>,
}

impl App {
    fn pack_look(&self) -> Look {
        let pieces = self
            .islands
            .iter()
            .map(|i| (i.angle, i.offset, i.fabric, i.pin, i.mirror, i.dir, i.allow, i.relief_allow, i.relief.len(), i.uv.iter().map(|p| p[0] + 1.7 * p[1]).sum()))
            .collect();
        Look { pieces, fabrics: self.fabrics.clone(), set: (self.fabric.gap, self.fabric.allowance, self.fabric.orient == Orient::BestFit, self.fabric.printer) }
    }

    /// Look for the tightest layout of the pieces (`only`: just those, around the others).
    pub(super) fn start_pack(&mut self, only: Option<Vec<bool>>, fabric: Option<usize>) {
        self.stop_pack();
        self.sync_fabrics();
        self.refresh_canvases();
        let n = self.islands.iter().enumerate().filter(|(i, isl)| !isl.pin && only.as_ref().is_none_or(|o| o.get(*i).copied().unwrap_or(false))).count();
        if n == 0 {
            self.message = "Every piece is pinned: nothing to pack".into();
            return;
        }
        // more pieces have more ways to lie
        let time = if n == 1 { Duration::from_millis(300) } else { Duration::from_millis((2000 + 150 * n as u64).min(9000)) };
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (mut islands, mut fabrics, set, old, st) = (self.islands.clone(), self.fabrics.clone(), self.fabric.clone(), self.canvases.clone(), stop.clone());
        std::thread::spawn(move || {
            let eff = Effort { time, stop: &st, note: &|_| {} };
            let cv = pattern::pack_with(&mut islands, &set, &mut fabrics, &old, only.as_deref(), &eff);
            let _ = tx.send((islands, fabrics, cv));
        });
        self.message.clear();
        self.pack_job = Some(PackJob { rx, stop, look: self.pack_look(), start: Instant::now(), time, fabric });
    }

    /// Forget a packing that is still running.
    pub(super) fn stop_pack(&mut self) {
        if let Some(j) = self.pack_job.take() {
            j.stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn poll_pack(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.pack_job else { return };
        ctx.request_repaint_after(Duration::from_millis(50));
        if self.pack_look() != job.look {
            self.stop_pack();
            if self.message.is_empty() {
                self.message = "Packing stopped: the pieces changed".into();
            }
            return;
        }
        let got = match job.rx.try_recv() {
            Ok(g) => Some(g),
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => None,
        };
        let job = self.pack_job.take().unwrap();
        let Some((islands, fabrics, canvases)) = got else {
            self.message = "Packing did not work out: the pieces stay where they were".into();
            return;
        };
        let moved = islands.iter().zip(&self.islands).any(|(a, b)| (a.offset[0] - b.offset[0]).abs() + (a.offset[1] - b.offset[1]).abs() > 0.02);
        (self.islands, self.fabrics, self.canvases) = (islands, fabrics, canvases);
        self.after_islands_changed();
        let ks: Vec<usize> = match job.fabric {
            Some(k) => vec![k],
            None => (0..self.fabrics.len()).filter(|&k| self.islands.iter().any(|i| i.fabric == k)).collect(),
        };
        let parts: Vec<String> = ks
            .iter()
            .filter(|&&k| k < self.fabrics.len())
            .map(|&k| {
                let size = self.canvas_text(k, &self.fabrics[k]);
                if self.fabrics[k].is_paper() {
                    return size;
                }
                let (len, part) = pattern::used(&self.islands, &self.fabric, &self.canvases, k);
                format!("{size}: the pieces take {} of its length, {:.0}% filled", self.fmt_len(len), part * 100.0)
            })
            .collect();
        self.message = format!("{} · {}", if moved { "Packed" } else { "No tighter layout found: the pieces stay" }, parts.join(" · "));
    }

    /// Status bar: packing at work, with a way to end it early.
    pub(super) fn pack_status(&mut self, ui: &mut egui::Ui) {
        let Some(job) = &self.pack_job else { return };
        let part = (job.start.elapsed().as_secs_f32() / job.time.as_secs_f32()).min(1.0);
        ui.label(egui::RichText::new("Packing tight…").size(12.0).color(Color32::from_rgb(0xe8, 0xc8, 0x90)));
        ui.add(egui::ProgressBar::new(part).desired_width(120.0).desired_height(6.0));
        if ui.small_button("Use best so far").on_hover_text("Stop looking and lay the pieces out the best way found so far").clicked() {
            job.stop.store(true, Ordering::Relaxed);
        }
    }
}
