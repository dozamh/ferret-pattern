//! --play file: run a list of mouse and key actions through the real window, to check drawing
//! and editing without a person at the mouse. One action per line:
//!
//!   wait N · await message · click X Y · dbl X Y · right X Y · move X Y · drag X Y X Y ... · hold X Y X Y ...
//!   wheel X Y NOTCHES (up: closer) · release · mods ctrl+shift+alt · key K · shot file.png · log text · view YAW PITCH · open file · close (asks) · quit

use super::*;
use egui::{Event, Modifiers, PointerButton};

pub(super) struct Play {
    steps: std::collections::VecDeque<Step>,
    mods: Modifiers,
    at: Pos2,
    shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    waiting: Option<std::path::PathBuf>,
}

enum Step {
    Wait,
    /// until the message holds this text, or 30 seconds
    Await(String, Option<std::time::Instant>),
    Move(Pos2),
    Button(PointerButton, bool),
    Wheel(f32),
    Key(Key),
    Mods(Modifiers),
    Shot(std::path::PathBuf),
    Log(String),
    /// open a file, as if it was dropped on the window
    Open(std::path::PathBuf),
    View(f64, f64),
    Close,
    Quit,
}

impl Play {
    pub(super) fn load(path: &str) -> Option<Play> {
        let text = std::fs::read_to_string(path).map_err(|e| eprintln!("--play {path}: {e}")).ok()?;
        let mut steps = std::collections::VecDeque::new();
        for line in text.lines() {
            let w: Vec<&str> = line.split_whitespace().collect();
            let Some((&cmd, rest)) = w.split_first() else { continue };
            let n: Vec<f32> = rest.iter().filter_map(|x| x.parse().ok()).collect();
            let pts: Vec<Pos2> = n.chunks_exact(2).map(|c| Pos2::new(c[0], c[1])).collect();
            let click = |steps: &mut std::collections::VecDeque<Step>, p: Pos2, b: PointerButton| {
                steps.extend([Step::Move(p), Step::Wait, Step::Button(b, true), Step::Button(b, false)]);
            };
            match cmd {
                "wait" => (0..n.first().copied().unwrap_or(1.0) as usize).for_each(|_| steps.push_back(Step::Wait)),
                // a pause after each click, so two of them do not count as a double click
                "await" => steps.push_back(Step::Await(rest.join(" "), None)),
                "click" => pts.iter().for_each(|&p| {
                    click(&mut steps, p, PointerButton::Primary);
                    (0..30).for_each(|_| steps.push_back(Step::Wait));
                }),
                "right" => pts.iter().for_each(|&p| click(&mut steps, p, PointerButton::Secondary)),
                "dbl" => pts.iter().for_each(|&p| {
                    click(&mut steps, p, PointerButton::Primary);
                    click(&mut steps, p, PointerButton::Primary);
                }),
                "move" => pts.iter().for_each(|&p| steps.push_back(Step::Move(p))),
                "drag" | "hold" => {
                    let Some(&a) = pts.first() else { continue };
                    steps.extend([Step::Move(a), Step::Button(PointerButton::Primary, true)]);
                    for s in pts.windows(2) {
                        let k = (s[0].distance(s[1]) / 9.0).ceil().max(1.0) as usize;
                        (1..=k).for_each(|i| steps.push_back(Step::Move(s[0] + (s[1] - s[0]) * (i as f32 / k as f32))));
                    }
                    steps.push_back(Step::Wait);
                    if cmd == "drag" {
                        steps.push_back(Step::Button(PointerButton::Primary, false));
                    }
                }
                "wheel" if n.len() == 3 => {
                    steps.push_back(Step::Move(pts[0]));
                    (0..n[2].abs() as usize).for_each(|_| steps.extend([Step::Wheel(n[2].signum()), Step::Wait, Step::Wait]));
                }
                "release" => steps.push_back(Step::Button(PointerButton::Primary, false)),
                "mods" => {
                    let has = |k: &str| rest.first().is_some_and(|m| m.contains(k));
                    steps.push_back(Step::Mods(Modifiers { ctrl: has("ctrl"), command: has("ctrl"), shift: has("shift"), alt: has("alt"), mac_cmd: false }));
                }
                "key" => match rest.first().and_then(|k| Key::from_name(k)) {
                    Some(k) => steps.push_back(Step::Key(k)),
                    None => eprintln!("--play: unknown key in {line}"),
                },
                "shot" => steps.push_back(Step::Shot(rest.join(" ").into())),
                "open" => steps.push_back(Step::Open(rest.join(" ").into())),
                "log" => steps.push_back(Step::Log(rest.join(" "))),
                "view" if n.len() == 2 => steps.push_back(Step::View(n[0] as f64, n[1] as f64)),
                "close" => steps.push_back(Step::Close),
                "quit" => steps.push_back(Step::Quit),
                _ if cmd.starts_with('#') => {}
                _ => eprintln!("--play: what is {line}?"),
            }
        }
        Some(Play { steps, mods: Modifiers::NONE, at: Pos2::ZERO, shot: Default::default(), waiting: None })
    }
}

impl App {
    /// Replace the real mouse and keyboard with the next action of the script.
    pub(super) fn play_step(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(mut pl) = self.play.take() else { return };
        ctx.request_repaint();
        raw.events.clear();
        // the script is over: leave without questions
        self.quit_ok |= matches!(pl.steps.front(), Some(Step::Quit));
        raw.events.push(Event::ModifiersChanged(pl.mods));
        if let Some(path) = pl.waiting.clone() {
            if let Some(img) = pl.shot.lock().unwrap().take() {
                editors::save_image(&img, &path);
                pl.waiting = None;
            }
        } else if let Some(s) = pl.steps.pop_front() {
            match s {
                Step::Wait => {}
                Step::Await(t, since) => {
                    let t0 = since.unwrap_or_else(std::time::Instant::now);
                    if !self.message.contains(&t) && t0.elapsed().as_secs() < 30 {
                        pl.steps.push_front(Step::Await(t, Some(t0)));
                    }
                }
                Step::Move(p) => {
                    pl.at = p;
                    raw.events.push(Event::PointerMoved(p));
                }
                Step::Button(button, pressed) => raw.events.push(Event::PointerButton { pos: pl.at, button, pressed, modifiers: pl.mods }),
                Step::Wheel(y) => raw.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: Vec2::new(0.0, y), modifiers: pl.mods, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }),
                Step::Key(key) => {
                    for pressed in [true, false] {
                        raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: pl.mods });
                    }
                }
                Step::Mods(m) => {
                    pl.mods = m;
                    raw.events.push(Event::ModifiersChanged(m));
                }
                Step::Shot(path) => {
                    let slot = pl.shot.clone();
                    ctx.request_screenshot(move |img| *slot.lock().unwrap() = Some(img));
                    pl.waiting = Some(path);
                }
                Step::Log(t) => eprintln!(
                    "[{t}] {} | pieces {} shown {} · curves {} (points {:?}) · openings {} · loose {} · faces {} · recut {:.0} ms · undo {}{}",
                    self.message,
                    self.pieces_n,
                    self.islands.len(),
                    self.cs.curves.len(),
                    self.cs.curves.iter().map(|c| c.pts.len()).collect::<Vec<_>>(),
                    self.cs.openings.len(),
                    self.loose.len(),
                    self.mesh.polys.len(),
                    self.recut_ms,
                    self.undo.len(),
                    // the grain of each piece as an arrow on the model, where it is shown
                    (0..self.islands.len())
                        .filter_map(|i| {
                            let l = self.grain_line(i)?;
                            let k = l.len() / 2;
                            let d = mesh::norm(mesh::sub(l[k + 1].0, l[k - 1].0));
                            Some(format!(" · grain {}: at {:.0} {:.0} {:.0} runs {:.2} {:.2} {:.2}", self.piece_label(i), l[k].0[0], l[k].0[1], l[k].0[2], d[0], d[1], d[2]))
                        })
                        .collect::<String>()
                ),
                Step::Open(p) => self.open_path(&p),
                Step::View(y, p) => self.cam.set_view(y, p),
                // as the X of the window does it, with its questions
                Step::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Step::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
        self.play = Some(pl);
    }
}
