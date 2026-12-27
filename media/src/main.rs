//! # Rusty Media
//!
//! A screensaver and live wallpaper made from your own pictures, GIFs and videos,
//! using the six "Your media" backgrounds from Toast. One program does everything;
//! the words after its name pick what (see [`HELP`]).
//!
//! Windows screensavers are ordinary programs renamed to `.scr`. Windows starts them
//! with `/s` (run), `/c` (settings) or `/p <number>` (draw in the little preview box).

// On Windows, a release build opens no black console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod gpu;
mod live;
mod looks;
mod media;
mod music;
mod settings;
mod settings_ui;
mod show;
mod sound;
mod still;
mod video;
mod windowed;

#[cfg(target_os = "linux")]
mod hyprland;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod win32;

use windowed::{Launch, Purpose};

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
    Still(still::Request),
    Help,
}

const HELP: &str = "rusty-media - a screensaver made from your own pictures and videos

  rusty-media                    open the settings window (Windows: /c)
  rusty-media --screensaver      run the screensaver on every monitor (Windows: /s)
  rusty-media --window           run it in a normal window (Right arrow: next, Esc: close)
  rusty-media --wallpaper        run it as the wallpaper, behind the desktop icons
  rusty-media --stop-wallpaper   stop the wallpaper
  rusty-media --still FILE.png [--look plain|wet|oil|ridge|pins|shards]
              [--picture FILE] [--size 1920x1080] [--time SECONDS]
                                 save one frame as a picture
";

/// Work out the mode from the words after the program's name.
fn parse_args(args: &[String]) -> Result<(Mode, Launch), String> {
    let mut launch = Launch::default();
    let Some(first) = args.first() else { return Ok((Mode::Settings, launch)) };
    // Windows writes these as "/s", "/S", "/c:12345", "/p 12345" or "/p:12345".
    let lower = first.to_ascii_lowercase();
    let (flag, inline) = lower.split_once(':').map_or((lower.as_str(), None), |(f, v)| (f, Some(v.to_string())));
    let mode = match flag {
        "/s" | "-s" | "--screensaver" => Mode::Screensaver,
        "--screensaver-window" => Mode::ScreensaverWindow,
        "/c" | "-c" | "--settings" => return Ok((Mode::Settings, launch)),
        "/p" | "-p" | "--preview" => {
            let value = inline.or_else(|| args.get(1).cloned()).ok_or("/p needs a window handle")?;
            let handle = value.trim().parse().map_err(|_| format!("bad window handle: {value}"))?;
            return Ok((Mode::Preview(handle), launch));
        }
        "--window" => Mode::Window,
        "--wallpaper" => Mode::Wallpaper,
        "--stop-wallpaper" => Mode::StopWallpaper,
        "--still" => return Ok((Mode::Still(still::Request::parse(&args[1..])?), launch)),
        "-h" | "--help" | "/?" => Mode::Help,
        _ => return Err(format!("unknown option: {first}")),
    };
    let mut rest = args[1..].iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--seed" => launch.seed = Some(value.parse().map_err(|_| "--seed is a number")?),
            "--monitor" => launch.monitor = value.parse().map_err(|_| "--monitor is a number")?,
            "--app-id" => launch.app_id = Some(value.clone()),
            _ => return Err(format!("unknown option: {flag}")),
        }
    }
    Ok((mode, launch))
}

fn main() {
    // If the program crashes, write down where, next to the settings.
    std::panic::set_hook(Box::new(|info| {
        live::control::log("crash.log", &format!("version {}: {info}", env!("CARGO_PKG_VERSION")));
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mode, launch) = match parse_args(&args) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(mode, launch) {
        live::control::log("crash.log", &format!("rusty-media {}: {e:#}", args.join(" ")));
        std::process::exit(1);
    }
}

fn run(mode: Mode, launch: Launch) -> anyhow::Result<()> {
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
                return hyprland::screensaver_all_monitors(launch.app_id.as_deref());
            }
            windowed::run(Purpose::ScreensaverAllMonitors, launch)
        }
        Mode::ScreensaverWindow => windowed::run(Purpose::ScreensaverOneMonitor, launch),
        Mode::Window => windowed::run(Purpose::Window, launch),
        Mode::Preview(parent) => windowed::run(Purpose::Preview(parent), launch),
        Mode::Wallpaper => {
            #[cfg(target_os = "linux")]
            return hyprland::run_wallpaper();
            #[cfg(not(target_os = "linux"))]
            windowed::run(Purpose::Wallpaper, launch)
        }
        Mode::StopWallpaper => {
            live::control::request_stop();
            Ok(())
        }
        Mode::Still(r) => {
            still::save(&r).map_err(anyhow::Error::msg)?;
            println!("saved {}", r.out.display());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(s: &str) -> Result<(Mode, Launch), String> {
        parse_args(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn windows_screensaver_arguments() {
        assert_eq!(mode("").unwrap().0, Mode::Settings);
        assert_eq!(mode("/S").unwrap().0, Mode::Screensaver);
        assert_eq!(mode("/c:1234").unwrap().0, Mode::Settings);
        assert_eq!(mode("/p 4567").unwrap().0, Mode::Preview(4567));
        assert_eq!(mode("/P:4567").unwrap().0, Mode::Preview(4567));
        assert!(mode("/x").is_err());
    }

    #[test]
    fn omarchy_arguments() {
        let (m, l) = mode("--screensaver-window --seed 9 --monitor 1 --app-id org.omarchy.screensaver").unwrap();
        assert_eq!(m, Mode::ScreensaverWindow);
        assert_eq!(l, Launch { seed: Some(9), monitor: 1, app_id: Some("org.omarchy.screensaver".into()) });
    }
}
