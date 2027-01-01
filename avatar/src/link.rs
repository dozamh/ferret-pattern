//! The way to Ferret Pattern: a private folder that both programs watch. Whichever program
//! opened the other one made the folder. What is sent lies there until Ferret Pattern takes it.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

/// The other program, as long as it runs.
enum Other {
    /// it opened this window
    Opener(Program),
    /// this window opened it
    Opened(Child),
}

pub struct Link {
    dir: PathBuf,
    other: Other,
    count: u32,
    /// sent and not taken yet
    last: Option<(PathBuf, Instant)>,
}

impl Link {
    /// Opened from Ferret Pattern, which made the folder.
    pub fn from_opener(dir: PathBuf, pid: u32) -> Link {
        Link { dir, other: Other::Opener(Program::new(pid)), count: 0, last: None }
    }

    /// Open Ferret Pattern from here.
    pub fn open() -> Result<Link, String> {
        let exe = pattern_app().ok_or(NOT_FOUND)?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let dir = std::env::temp_dir().join(format!("ferret-fit-{}-{stamp}", std::process::id()));
        let fail = |e: std::io::Error| format!("could not open Ferret Pattern: {e}");
        std::fs::create_dir_all(&dir).map_err(fail)?;
        let child = Command::new(exe).arg("--avatar-from").arg(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(fail)?;
        Ok(Link { dir, other: Other::Opened(child), count: 0, last: None })
    }

    pub fn alive(&mut self) -> bool {
        match &mut self.other {
            Other::Opener(p) => !p.gone(),
            Other::Opened(c) => matches!(c.try_wait(), Ok(None)),
        }
    }

    /// Whether Ferret Pattern opened this window.
    pub fn opened_here(&self) -> bool {
        matches!(self.other, Other::Opener(_))
    }

    pub fn send(&mut self, text: &str) -> Result<(), String> {
        self.count += 1;
        let to = self.dir.join(format!("send-{:05}.fpat", self.count));
        let half = to.with_extension("part");
        // renamed when complete, so a half-written file is never read
        std::fs::write(&half, text).and_then(|_| std::fs::rename(&half, &to)).map_err(|e| format!("could not reach Ferret Pattern: {e}"))?;
        allow_front(match &self.other {
            Other::Opener(p) => p.pid,
            Other::Opened(c) => c.id(),
        });
        self.last = Some((to, Instant::now()));
        Ok(())
    }

    /// What became of what was sent last, once it is known: Ferret Pattern took it, or it did
    /// not, and why (empty: the person there did not want it).
    pub fn arrived(&mut self) -> Option<Result<(), String>> {
        self.last.take_if(|l| !l.0.exists())?;
        match std::fs::read_to_string(self.dir.join("no")) {
            Ok(why) => {
                self.flag("no");
                Err(why)
            }
            Err(_) => Ok(()),
        }
        .into()
    }

    /// Ferret Pattern asks for something (looked at while this window is minimized).
    pub fn calls(&self) -> bool {
        ["show", "quit", "open.avatar"].iter().any(|f| self.dir.join(f).exists())
    }

    /// Ferret Pattern is gone: take away what nobody will read any more.
    pub fn clear(&mut self) {
        if let Some((f, _)) = self.last.take() {
            let _ = std::fs::remove_file(f);
        }
        for f in ["show", "quit", "stay", "no"] {
            self.flag(f);
        }
        let _ = std::fs::remove_dir(&self.dir);
    }

    /// A project that Ferret Pattern wants to have changed here.
    pub fn to_open(&self) -> Option<PathBuf> {
        Some(self.dir.join("open.avatar")).filter(|p| p.is_file())
    }

    /// Something was sent a while ago and still lies there.
    pub fn waiting(&self) -> bool {
        self.last.as_ref().is_some_and(|l| l.1.elapsed().as_secs() >= 4)
    }

    pub fn wants_front(&self) -> bool {
        self.flag("show")
    }

    /// Ferret Pattern is closing and asks this window to close first.
    pub fn wants_quit(&self) -> bool {
        self.flag("quit")
    }

    /// The person goes on working here, so Ferret Pattern stays open.
    pub fn stay(&self) {
        let _ = std::fs::write(self.dir.join("stay"), b"");
    }

    fn flag(&self, name: &str) -> bool {
        std::fs::remove_file(self.dir.join(name)).is_ok()
    }
}

pub const NOT_FOUND: &str = "Ferret Pattern was not found. Open this window from its Avatar menu, or tick the FPAT file instead";

/// Where Ferret Pattern is: beside this program or its project, or in the project it is part of.
pub fn pattern_app() -> Option<PathBuf> {
    let name = format!("ferret-pattern{}", std::env::consts::EXE_SUFFIX);
    if let Some(p) = std::env::var_os("FERRET_PATTERN").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let built = |d: &Path| ["release", "debug"].map(|k| d.join("target").join(k).join(&name)).into_iter().find(|p| p.is_file());
    let me = std::env::current_exe().ok()?;
    for d in me.ancestors().skip(1).take(6) {
        if let Some(p) = Some(d.join(&name)).filter(|p| p.is_file()).or_else(|| built(d)) {
            return Some(p);
        }
        // a project folder next to this one
        let beside = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path().join("app"));
        if let Some(p) = beside.filter(|p| p.is_dir()).find_map(|p| built(&p)) {
            return Some(p);
        }
    }
    None
}

/// The folder made here goes with this window, unless something still lies in it.
impl Drop for Link {
    fn drop(&mut self) {
        if matches!(self.other, Other::Opened(_)) {
            let _ = std::fs::remove_file(self.dir.join("show"));
            let _ = std::fs::remove_dir(&self.dir);
        }
    }
}

/// Another running program, by its number. The handle is taken once, so a number that is used
/// again later is not mistaken for it.
struct Program {
    pid: u32,
    #[cfg(windows)]
    handle: isize,
}

#[cfg(windows)]
mod win {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        pub fn WaitForSingleObject(handle: isize, ms: u32) -> u32;
        pub fn CloseHandle(handle: isize) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn AllowSetForegroundWindow(pid: u32) -> i32;
    }
}

impl Program {
    fn new(pid: u32) -> Program {
        Program {
            pid,
            // only to see whether it still runs
            #[cfg(windows)]
            handle: unsafe { win::OpenProcess(0x0010_0000, 0, pid) },
        }
    }
    #[cfg(windows)]
    fn gone(&self) -> bool {
        self.handle == 0 || unsafe { win::WaitForSingleObject(self.handle, 0) } == 0
    }
    #[cfg(not(windows))]
    fn gone(&self) -> bool {
        !Command::new("kill").args(["-0", &self.pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    }
}

#[cfg(windows)]
impl Drop for Program {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe { win::CloseHandle(self.handle) };
        }
    }
}

/// Windows only lets the program in front hand the front to another one.
#[cfg(windows)]
fn allow_front(pid: u32) {
    unsafe { win::AllowSetForegroundWindow(pid) };
}
#[cfg(not(windows))]
fn allow_front(_: u32) {}

/// Open the folder of a file, with the file picked in it where that is possible.
pub fn show_file(p: &Path) {
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("explorer");
        c.raw_arg(format!("/select,\"{}\"", p.display()));
        c
    };
    #[cfg(target_os = "macos")]
    let mut c = {
        let mut c = Command::new("open");
        c.arg("-R").arg(p);
        c
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut c = {
        let mut c = Command::new("xdg-open");
        c.arg(p.parent().unwrap_or(p));
        c
    };
    let _ = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}
