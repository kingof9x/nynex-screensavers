//! # rusty-camo: the program
//!
//! One program does everything; the words after its name pick what it does:
//!
//! | Command                          | What it does                                        |
//! |----------------------------------|-----------------------------------------------------|
//! | `rusty-camo`                     | the settings window (also Windows' `/c`)            |
//! | `rusty-camo --screensaver`       | full-screen screensaver on every monitor (`/s`)     |
//! | `rusty-camo --window`            | the animation in a normal window                    |
//! | `rusty-camo --wallpaper`         | motion wallpaper behind the desktop icons           |
//! | `rusty-camo --stop-wallpaper`    | ask a running motion wallpaper to stop              |
//! | `rusty-camo --still out.png`     | save a still image (see `--help` for options)       |
//!
//! **Windows screensavers** are ordinary programs renamed to `.scr`. Windows
//! starts them with `/s` (run), `/c` (settings) or `/p <number>` (draw in the
//! little preview box). [`parse_args`] understands both styles.
//!
//! ## Rust basics used everywhere in this program
//! * `fn name(arg: Type) -> ReturnType { ... }` defines a function.
//! * `let x = ...;` makes a variable; `let mut x` one that can change.
//! * `match value { Pattern => result, ... }` picks a branch by the value's shape.
//! * `Result<T, E>` is "a T, or an error E"; the `?` after a call means "if this
//!   failed, stop here and pass the error up".
//! * `mod name;` includes the file `src/name.rs`.

// On Windows, a release build is a "GUI" program: no black console window pops
// up behind the screensaver or settings window. (`cfg_attr` = "only when...")
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod export;
mod live;
mod settings_ui;
mod windowed;

#[cfg(target_os = "linux")]
mod hyprland;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod win32;

use windowed::Purpose;

/// Everything the program can be asked to do.
#[derive(Debug, PartialEq)]
enum Mode {
    Settings,
    Screensaver,
    ScreensaverWindow,
    Window,
    /// Windows preview box; the number is the box's window handle.
    Preview(isize),
    Wallpaper,
    StopWallpaper,
    Still(export::StillRequest),
    Help,
}

/// Work out the mode from the command-line words (not counting the program name).
fn parse_args(args: &[String]) -> Result<Mode, String> {
    let Some(first) = args.first() else { return Ok(Mode::Settings) };
    // Windows writes these as "/s", "/S", "/c:12345", "/p 12345" or "/p:12345".
    let lower = first.to_ascii_lowercase();
    let (flag, inline_value) = match lower.split_once(':') {
        Some((f, v)) => (f.to_string(), Some(v.to_string())),
        None => (lower.clone(), None),
    };
    match flag.as_str() {
        "/s" | "-s" | "--screensaver" => Ok(Mode::Screensaver),
        "--screensaver-window" => Ok(Mode::ScreensaverWindow),
        "/c" | "-c" | "--settings" => Ok(Mode::Settings),
        "/p" | "-p" | "--preview" => {
            let value = inline_value.or_else(|| args.get(1).cloned()).ok_or("/p needs a window handle")?;
            value.trim().parse::<isize>().map(Mode::Preview).map_err(|_| format!("bad window handle: {value}"))
        }
        "--window" => Ok(Mode::Window),
        "--wallpaper" => Ok(Mode::Wallpaper),
        "--stop-wallpaper" => Ok(Mode::StopWallpaper),
        "--still" => export::StillRequest::parse(&args[1..]).map(Mode::Still),
        "-h" | "--help" | "/?" => Ok(Mode::Help),
        _ => Err(format!("unknown option: {first}")),
    }
}

const HELP: &str = "rusty-camo - bonsai camo screensaver, motion wallpaper and still images

USAGE:
  rusty-camo                       open the settings window
  rusty-camo --screensaver         run the screensaver on every monitor (Windows: /s)
  rusty-camo --window              run the animation in a normal window (Esc to close)
  rusty-camo --wallpaper           run the motion wallpaper behind the desktop icons
  rusty-camo --stop-wallpaper      stop a running motion wallpaper
  rusty-camo --still FILE.png [--size 3840x2160] [--time SECONDS] [--palette NAME]
                                   save a still image using your saved settings
";

/// The program starts here.
fn main() {
    // If the program crashes ("panics"), write down where, next to the settings.
    std::panic::set_hook(Box::new(|info| {
        live::control::log("crash.log", &format!("version {}: {info}", env!("CARGO_PKG_VERSION")));
    }));
    // `std::env::args()` gives the program name then each word typed after it;
    // `.skip(1)` drops the name.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = match parse_args(&args) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(mode) {
        live::control::log("crash.log", &format!("rusty-camo {}: {e:#}", args.join(" ")));
        std::process::exit(1);
    }
}

/// Do what the mode says. `anyhow::Result` is a Result whose error can be any
/// kind of error, which keeps the code short.
fn run(mode: Mode) -> anyhow::Result<()> {
    match mode {
        Mode::Help => {
            print!("{HELP}");
            Ok(())
        }
        Mode::Settings => settings_ui::run(),
        Mode::Screensaver => {
            // On Omarchy, one window per monitor needs Hyprland's help.
            #[cfg(target_os = "linux")]
            if hyprland::in_hyprland() {
                return hyprland::screensaver_all_monitors();
            }
            windowed::run(Purpose::ScreensaverAllMonitors)
        }
        Mode::ScreensaverWindow => windowed::run(Purpose::ScreensaverOneMonitor),
        Mode::Window => windowed::run(Purpose::Window),
        Mode::Preview(parent) => windowed::run(Purpose::Preview(parent)),
        Mode::Wallpaper => {
            #[cfg(target_os = "linux")]
            return hyprland::run_wallpaper();
            #[cfg(not(target_os = "linux"))]
            windowed::run(Purpose::Wallpaper)
        }
        Mode::StopWallpaper => {
            live::control::request_stop();
            Ok(())
        }
        Mode::Still(req) => {
            let path = export::export_still(&req).map_err(anyhow::Error::msg)?;
            println!("saved {}", path.display());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn windows_screensaver_arguments() {
        assert_eq!(parse_args(&words("")), Ok(Mode::Settings));
        assert_eq!(parse_args(&words("/S")), Ok(Mode::Screensaver));
        assert_eq!(parse_args(&words("/c:1234")), Ok(Mode::Settings));
        assert_eq!(parse_args(&words("/p 4567")), Ok(Mode::Preview(4567)));
        assert_eq!(parse_args(&words("/P:4567")), Ok(Mode::Preview(4567)));
        assert!(parse_args(&words("/x")).is_err());
    }
}
