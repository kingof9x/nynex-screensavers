//! Still images: save the scene as a PNG for a static wallpaper or a lock
//! screen background.
//!
//! The picture is painted on the CPU (`camo_core::cpu`), so it works without a
//! graphics card and is exactly the same every time for the same settings and
//! time.
//!
//! * Windows: Settings > Personalisation > Background / Lock screen > Browse.
//! * Omarchy: point hyprlock at the file (`path = ...` in
//!   `~/.config/hypr/hyprlock.conf`), or copy it into your theme's
//!   `backgrounds` folder.

use camo_core::{cpu, Assets, Scene, Settings};
use std::path::PathBuf;
use std::sync::Arc;

/// What to export.
#[derive(Debug, PartialEq, Clone)]
pub struct StillRequest {
    /// Where to save. `None` = a new file in the export folder.
    pub path: Option<PathBuf>,
    /// Size in pixels. 0 = use the settings (or 1920 x 1080).
    pub width: u32,
    pub height: u32,
    /// Scene time in seconds (which moment of the endless scroll).
    pub time: f64,
    /// Palette to use instead of the saved one.
    pub palette: Option<String>,
}

impl StillRequest {
    /// Read `FILE.png [--size WxH] [--time T] [--palette NAME]`.
    pub fn parse(args: &[String]) -> Result<StillRequest, String> {
        let mut req = StillRequest { path: None, width: 0, height: 0, time: 0.0, palette: None };
        let mut i = 0;
        while i < args.len() {
            let value = || args.get(i + 1).cloned().ok_or(format!("{} needs a value", args[i]));
            match args[i].as_str() {
                "--size" => {
                    let v = value()?;
                    let (w, h) = v.split_once(['x', 'X']).ok_or("size looks like 3840x2160")?;
                    req.width = w.parse().map_err(|_| "bad width")?;
                    req.height = h.parse().map_err(|_| "bad height")?;
                    i += 1;
                }
                "--time" => {
                    req.time = value()?.parse().map_err(|_| "bad time")?;
                    i += 1;
                }
                "--palette" => {
                    req.palette = Some(value()?);
                    i += 1;
                }
                other if req.path.is_none() && !other.starts_with("--") => req.path = Some(PathBuf::from(other)),
                other => return Err(format!("unknown still-image option: {other}")),
            }
            i += 1;
        }
        Ok(req)
    }
}

/// The folder still images go in by default: the user's Pictures folder, in a
/// "Rusty Camo" subfolder.
pub fn default_folder(settings: &Settings) -> PathBuf {
    if !settings.still_folder.is_empty() {
        return PathBuf::from(&settings.still_folder);
    }
    dirs_pictures().join("Rusty Camo")
}

/// The Pictures folder, else the home folder, else the current folder.
fn dirs_pictures() -> PathBuf {
    dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_default()
}

/// A file name that does not exist yet, like `camo-Woodland-1920x1080-1.png`.
pub fn new_file_name(folder: &std::path::Path, palette: &str, w: u32, h: u32) -> PathBuf {
    let clean: String = palette.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    (1..).map(|n| folder.join(format!("camo-{clean}-{w}x{h}-{n}.png"))).find(|p| !p.exists()).expect("there is always a free number")
}

/// Render and save a still. Returns where it was saved.
pub fn export_still(req: &StillRequest) -> Result<PathBuf, String> {
    let mut settings = Settings::load();
    if let Some(p) = &req.palette {
        settings.palette = p.clone();
    }
    let mut scene = Scene::new(Arc::new(Assets::load()), &settings);
    scene.t = req.time;
    save_scene_still(&mut scene, req.width, req.height, req.path.clone())
}

/// Render `scene` as it is now and save it. Used by the settings window too.
pub fn save_scene_still(scene: &mut Scene, width: u32, height: u32, path: Option<PathBuf>) -> Result<PathBuf, String> {
    let s = scene.settings().clone();
    let (w, h) = match (width, height, s.still_width, s.still_height) {
        (w, h, _, _) if w > 0 && h > 0 => (w, h),
        (_, _, w, h) if w > 0 && h > 0 => (w, h),
        _ => (1920, 1080),
    };
    if w > 16384 || h > 16384 {
        return Err("images are limited to 16384 pixels each way".into());
    }
    let path = match path {
        Some(p) => p,
        None => {
            let folder = default_folder(&s);
            std::fs::create_dir_all(&folder).map_err(|e| format!("could not create {}: {e}", folder.display()))?;
            new_file_name(&folder, &s.palette, w, h)
        }
    };
    let img = cpu::render_still(scene, w, h);
    cpu::save_png(&img, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_still_options() {
        let args: Vec<String> = "out.png --size 800x600 --time 12.5 --palette Nord".split(' ').map(String::from).collect();
        let r = StillRequest::parse(&args).unwrap();
        assert_eq!(r.path, Some(PathBuf::from("out.png")));
        assert_eq!((r.width, r.height, r.time), (800, 600, 12.5));
        assert_eq!(r.palette.as_deref(), Some("Nord"));
    }
}
