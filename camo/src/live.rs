//! The moving scene shared by the screensaver, the motion wallpaper and the
//! Windows preview box.
//!
//! [`Live`] wraps a [`Scene`] with the things every animated mode needs:
//! * a clock, so the scene moves at the same speed whatever the frame rate,
//! * the sound listener (if the settings ask for one),
//! * a watch on the settings file, so changes made in the settings window show
//!   up in a running wallpaper within a couple of seconds,
//! * a "please stop" file, which lets the settings window stop a running
//!   wallpaper cleanly on any system.

use crate::audio::AudioListener;
use camo_core::{Assets, Scene, Settings};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub struct Live {
    pub scene: Scene,
    audio: AudioListener,
    last_tick: Instant,
    /// When we last looked at the settings file, and its "modified" time then.
    last_check: Instant,
    settings_modified: Option<SystemTime>,
    /// If set, this file appearing means "stop now".
    stop_file: Option<PathBuf>,
    pub stop_requested: bool,
}

impl Live {
    /// Load the assets and settings and start the clock.
    pub fn new(stop_file: Option<PathBuf>) -> Live {
        let settings = Settings::load();
        let mut scene = Scene::new(Arc::new(Assets::load()), &settings);
        // Start somewhere different each time, so the screensaver does not always
        // open on the same view. (The demo starts at 0; any time is valid.)
        scene.t = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| (d.as_secs() % 100_000) as f64).unwrap_or(0.0);
        if let Some(f) = &stop_file {
            let _ = std::fs::remove_file(f); // an old request must not stop us at once
        }
        Live {
            audio: AudioListener::start(settings.audio),
            scene,
            last_tick: Instant::now(),
            last_check: Instant::now(),
            settings_modified: modified_time(),
            stop_file,
            stop_requested: false,
        }
    }

    /// Move the clock on to "now". Call once per frame, before drawing.
    pub fn tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f64();
        self.last_tick = now;
        self.scene.advance(dt);
        self.scene.feed_audio(self.audio.level(), dt);

        // Every two seconds: did the settings change, or were we asked to stop?
        if now - self.last_check > Duration::from_secs(2) {
            self.last_check = now;
            let m = modified_time();
            if m != self.settings_modified {
                self.settings_modified = m;
                let s = Settings::load();
                if s.audio != self.audio.source() {
                    self.audio = AudioListener::start(s.audio);
                }
                self.scene.apply_settings(&s);
            }
            if let Some(f) = &self.stop_file {
                if f.exists() {
                    let _ = std::fs::remove_file(f);
                    self.stop_requested = true;
                }
            }
        }
    }
}

/// When the settings file was last changed (`None` if there is no file).
fn modified_time() -> Option<SystemTime> {
    std::fs::metadata(Settings::path()?).ok()?.modified().ok()
}

/// Files used to control a running motion wallpaper from the settings window.
pub mod control {
    use camo_core::Settings;
    use std::path::PathBuf;

    /// The folder the settings, logs and control files live in.
    pub fn dir() -> Option<PathBuf> {
        Settings::path().and_then(|p| p.parent().map(|d| d.to_path_buf()))
    }

    /// Creating this file asks a running wallpaper to stop.
    pub fn stop_file() -> Option<PathBuf> {
        dir().map(|d| d.join("wallpaper.stop"))
    }

    /// A running wallpaper writes its process number here.
    pub fn pid_file() -> Option<PathBuf> {
        dir().map(|d| d.join("wallpaper.pid"))
    }

    /// Add a line to a log file in the settings folder. On Windows the program has
    /// no console to print to, so this is where problems can be looked up.
    pub fn log(file: &str, line: &str) {
        use std::io::Write;
        eprintln!("{line}");
        let Some(d) = dir() else { return };
        let _ = std::fs::create_dir_all(&d);
        let path = d.join(file);
        // Start again once the file is large, so it can never fill the disk.
        let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 200_000);
        let mut options = std::fs::OpenOptions::new();
        options.create(true).write(true).append(!big).truncate(big);
        if let Ok(mut f) = options.open(path) {
            let _ = writeln!(f, "{line}");
        }
    }

    /// Ask a running wallpaper to stop.
    pub fn request_stop() {
        if let Some(f) = stop_file() {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(f, b"stop");
        }
    }

    /// Is a wallpaper process running? (Checks the process number it saved.)
    pub fn wallpaper_running() -> bool {
        let Some(pid) = pid_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| s.trim().parse::<u32>().ok()) else {
            return false;
        };
        // The number can be left over from an earlier wallpaper and be ours by now.
        pid != std::process::id() && process_alive(pid)
    }

    #[cfg(target_os = "linux")]
    fn process_alive(pid: u32) -> bool {
        // On Linux every running process has a folder /proc/<number>. Check it is ours.
        std::fs::read_to_string(format!("/proc/{pid}/cmdline")).map(|c| c.contains("--wallpaper")).unwrap_or(false)
    }

    #[cfg(windows)]
    fn process_alive(pid: u32) -> bool {
        crate::win32::process_alive(pid)
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn process_alive(_pid: u32) -> bool {
        false
    }

    /// Record that this process is the wallpaper.
    pub fn write_pid() {
        if let Some(f) = pid_file() {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(f, std::process::id().to_string());
        }
    }
}
