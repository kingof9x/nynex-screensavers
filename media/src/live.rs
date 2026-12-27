//! What the screensaver, the wallpaper and the Windows preview box have in common:
//! the clock, the sound, one [`Show`] for all monitors (or one each), and an eye on the
//! settings file, so changes show up in a running wallpaper within a couple of seconds.

use crate::settings::Settings;
use crate::show::Show;
use crate::sound::Listener;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

pub struct Live {
    pub settings: Settings,
    shows: Vec<Show>,
    seed: u64,
    sound: Listener,
    last_tick: Instant,
    last_check: Instant,
    settings_modified: Option<SystemTime>,
    /// If set, this file appearing means "stop now".
    stop_file: Option<PathBuf>,
    pub stop_requested: bool,
}

/// A number that is different every time the program starts.
pub fn new_seed() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

impl Live {
    /// `seed`: two programs given the same one show the same things (Omarchy runs one
    /// program per monitor).
    pub fn new(seed: u64, stop_file: Option<PathBuf>) -> Live {
        let settings = Settings::load();
        if let Some(f) = &stop_file {
            let _ = std::fs::remove_file(f); // an old request must not stop us at once
        }
        Live {
            sound: Listener::start(settings.sound),
            shows: vec![],
            seed,
            settings,
            last_tick: Instant::now(),
            last_check: Instant::now(),
            settings_modified: modified_time(),
            stop_file,
            stop_requested: false,
        }
    }

    /// The show for monitor number `i`.
    pub fn show(&mut self, i: usize) -> &mut Show {
        let i = if self.settings.different_monitors { i } else { 0 };
        while self.shows.len() <= i {
            let seed = self.seed.wrapping_add(self.shows.len() as u64);
            self.shows.push(Show::new(self.settings.clone(), seed));
        }
        &mut self.shows[i]
    }

    /// Move the clock on to now. Call once per frame, before drawing.
    pub fn tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f64();
        self.last_tick = now;
        let heard = self.sound.heard();
        for show in &mut self.shows {
            show.advance(dt, heard.as_ref());
        }

        // Every two seconds: did the settings change, or were we asked to stop?
        if now - self.last_check > Duration::from_secs(2) {
            self.last_check = now;
            let m = modified_time();
            if m != self.settings_modified {
                self.settings_modified = m;
                self.settings = Settings::load();
                if self.settings.sound != self.sound.source() {
                    self.sound = Listener::start(self.settings.sound);
                }
                if !self.settings.different_monitors {
                    self.shows.truncate(1);
                }
                for show in &mut self.shows {
                    show.set_settings(&self.settings);
                }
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
    use std::path::PathBuf;

    /// The folder the settings, logs and control files live in.
    pub fn dir() -> Option<PathBuf> {
        crate::settings::dir()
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
