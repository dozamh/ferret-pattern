//! The windows that work together with this one: Ferret Capture (paper patterns from photos)
//! and Ferret Fit (garments on a client's avatar). Each is a program of its own; the two talk
//! through a private folder. The other one leaves its pieces there, this side takes them in.

use super::*;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub(super) struct Link {
    pub name: &'static str,
    /// None: that window was there first and opened this one
    child: Option<Child>,
    pub dir: PathBuf,
}

/// Windows only lets the program in front hand the front to another one.
#[cfg(windows)]
fn allow_front(pid: u32) {
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }
    unsafe {
        AllowSetForegroundWindow(pid);
    }
}
#[cfg(not(windows))]
fn allow_front(_: u32) {}

/// Where a program is: named by a setting, beside this app, or in the project's folder for it.
pub(super) fn program(setting: &str, folder: &str, exe: &str) -> Option<PathBuf> {
    let mut places: Vec<PathBuf> = std::env::var_os(setting).map(PathBuf::from).into_iter().collect();
    if let Ok(me) = std::env::current_exe() {
        for d in me.ancestors().skip(1) {
            places.push(d.join(exe));
            places.push(d.join(folder).join(exe));
        }
    }
    places.into_iter().find(|p| p.is_file())
}

/// Put a file into the folder; it gets its name once it is complete, so half of it is never read.
pub(super) fn hand(dir: &Path, name: &str, text: &str) -> std::io::Result<()> {
    let half = dir.join("open.part");
    std::fs::write(&half, text).and_then(|_| std::fs::rename(&half, dir.join(name)))
}

impl Link {
    /// Start the program; `set` adds what it needs besides the folder.
    pub fn start(name: &'static str, exe: &Path, set: impl FnOnce(&mut Command, &Path) -> std::io::Result<()>) -> std::io::Result<Link> {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("ferret-pattern-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut cmd = Command::new(exe);
        cmd.arg("--ferret").arg(&dir);
        // so that it notices when this program is gone, however that happened
        cmd.arg("--parent").arg(std::process::id().to_string());
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        set(&mut cmd, &dir)?;
        Ok(Link { name, child: Some(cmd.spawn()?), dir })
    }

    /// That window opened this one, and made the folder.
    pub fn joined(name: &'static str, dir: PathBuf) -> Link {
        Link { name, child: None, dir }
    }

    pub fn running(&mut self) -> bool {
        // (a window that opened this one takes its folder away when it closes)
        self.child.as_mut().map_or(self.dir.is_dir(), |c| matches!(c.try_wait(), Ok(None)))
    }

    /// It was opened from here, so it closes before this window does.
    pub fn ours(&self) -> bool {
        self.child.is_some()
    }

    fn flag(&self, name: &str) {
        if let Some(c) = &self.child {
            allow_front(c.id());
        }
        let _ = std::fs::write(self.dir.join(name), b"");
    }

    pub fn show(&self) {
        self.flag("show");
    }

    /// It asks about its own unsaved work, then closes.
    pub fn ask_to_close(&self) {
        let _ = std::fs::remove_file(self.dir.join("stay"));
        self.flag("quit");
    }

    /// The person chose to go on working there.
    pub fn stays(&self) -> bool {
        std::fs::remove_file(self.dir.join("stay")).is_ok()
    }

    /// This window stays open after all.
    pub fn never_mind(&self) {
        let _ = std::fs::remove_file(self.dir.join("quit"));
    }

    /// Tell it that what it sent was not taken, and why.
    pub fn refuse(&self, why: &str) {
        let _ = std::fs::write(self.dir.join("no"), why);
    }

    /// The person kept what was open there instead of what it was given to open.
    pub fn kept(&self) -> bool {
        std::fs::remove_file(self.dir.join("kept")).is_ok()
    }

    /// Give it something to open.
    pub fn hand(&self, name: &str, text: &str) -> std::io::Result<()> {
        hand(&self.dir, name, text)
    }

    /// Files it left, oldest first.
    pub fn sent(&self, ext: &str) -> Vec<PathBuf> {
        self.files("send-", ext)
    }

    fn files(&self, start: &str, ext: &str) -> Vec<PathBuf> {
        let named = |p: &PathBuf| p.extension().is_some_and(|e| e == ext) && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(start));
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|f| f.path()).filter(named).collect();
        files.sort();
        files
    }

    /// It is closed: take away the folder made for it, and only when nothing else is in it.
    pub fn tidy(&self) {
        for f in ["show", "quit", "stay", "no", "kept", "open.avatar", "open.json", "open.part"] {
            let _ = std::fs::remove_file(self.dir.join(f));
        }
        self.files("photo-", "img").iter().for_each(|f| drop(std::fs::remove_file(f)));
        let _ = std::fs::remove_dir(&self.dir);
    }
}

pub(super) fn to_front(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

impl App {
    fn links(&self) -> impl Iterator<Item = &Link> {
        [&self.capture, &self.avatar].into_iter().flatten().filter(|l| l.ours())
    }

    /// A window opened from here that is still open.
    pub(super) fn window_open(&self) -> Option<&'static str> {
        self.links().next().map(|l| l.name)
    }

    pub(super) fn show_window(&self) {
        if let Some(l) = self.links().next() {
            l.show();
        }
    }

    pub(super) fn ask_windows_to_close(&self) {
        self.links().for_each(|l| l.ask_to_close());
    }

    /// The window in which the person chose to go on working.
    pub(super) fn window_stays(&self) -> Option<&'static str> {
        self.links().find(|l| l.stays()).map(|l| l.name)
    }

    pub(super) fn never_mind_windows(&self) {
        self.links().for_each(|l| l.never_mind());
    }

    /// While this window is minimized or hidden nothing in it runs but this: look whether pieces
    /// came, and show the window to take them in.
    pub(super) fn look_while_hidden(&mut self, ctx: &egui::Context) {
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true) || i.viewport().visible() == Some(false));
        // closed from the taskbar: the question about unsaved work needs the window
        if hidden && !self.quit_ok && ctx.input(|i| i.viewport().close_requested()) && (self.unsaved() || self.window_open().is_some()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_asked = true;
            to_front(ctx);
        }
        let all = [(&self.capture, "json"), (&self.avatar, "fpat")];
        if !hidden || all.iter().all(|l| l.0.is_none()) {
            return;
        }
        if all.iter().any(|(l, ext)| l.as_ref().is_some_and(|l| !l.sent(ext).is_empty())) {
            to_front(ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }

    /// Whether something that was sent can be taken in now: not in the middle of a drag, or
    /// while a question is open.
    pub(super) fn can_take(&self, ctx: &egui::Context) -> bool {
        self.arrived.is_none() && self.ask.is_none() && self.calib.is_none() && !ctx.input(|i| i.pointer.any_down()) && self.edit.is_none() && (self.modal.is_none() || self.quitting.is_some())
    }
}
