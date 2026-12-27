//! The settings file shared by every part of the app.
//!
//! The settings window writes it; the screensaver and motion wallpaper read it.
//! It is a small JSON text file, so it can also be edited by hand:
//!
//! * Windows: `%APPDATA%\rusty-camo\settings.json`
//! * Linux:   `~/.config/rusty-camo/settings.json`
//!
//! `#[derive(Serialize, Deserialize)]` lets the serde library turn the struct into
//! JSON and back. `#[serde(default)]` means "if a value is missing from the file,
//! use the default" - so older files keep working when new settings are added.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Where the clouds' music reaction listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AudioSource {
    /// No listening: the scene never swells (the screensaver default).
    #[default]
    Off,
    /// Whatever the computer is playing (Windows "loopback", or the PipeWire /
    /// PulseAudio "monitor" of the speakers on Linux).
    Computer,
    /// The default microphone / line-in.
    Microphone,
}

/// One "Recolour an element" choice: which palette colour (0-3) and which shade.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recolour {
    pub slot: usize,
    pub shade: f64,
}

/// Every setting. The numbers use the same ranges as the demo's sliders.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Palette name, e.g. "Woodland".
    pub palette: String,
    /// Scroll speed, 0..=400 (100 = normal).
    pub speed: f64,
    /// How far shapes wander ("Drift"), 0..=300 (100 = normal, 0 = completely still).
    pub drift: f64,
    /// Show the cannabis fan leaves.
    pub leaves: bool,
    /// Show the cannabis plants.
    pub plants: bool,
    /// Where to listen for music (the demo's "Beat" switch).
    pub audio: AudioSource,
    /// How strongly the sound level is read, 0..=300.
    pub sensitivity: f64,
    /// How much the clouds swell, 0..=300.
    pub reaction: f64,
    /// Recolours, saved per palette: palette name -> (element key -> choice).
    /// Element keys are the demo's: `s12` = shape 12, `p3` = the plant in repeat 3,
    /// `l3` = the leaf in repeat 3, `g3` = the pagoda in repeat 3.
    ///
    /// `BTreeMap` is a dictionary kept in sorted order (so the file is tidy).
    pub recolours: BTreeMap<String, BTreeMap<String, Recolour>>,
    /// Frames per second for the motion wallpaper (lower = less power used).
    pub wallpaper_fps: u32,
    /// Frames per second for the screensaver (0 = match the screen).
    pub screensaver_fps: u32,
    /// Size of exported still images. 0 = the size of the main monitor.
    pub still_width: u32,
    pub still_height: u32,
    /// Folder for exported still images ("" = the Pictures folder).
    pub still_folder: String,
}

// `impl Default for Settings` says what a brand-new settings file contains.
impl Default for Settings {
    fn default() -> Self {
        Settings {
            palette: "Woodland".into(),
            speed: 100.0,
            drift: 100.0,
            leaves: true,
            plants: true,
            audio: AudioSource::Off,
            sensitivity: 100.0,
            reaction: 100.0,
            recolours: BTreeMap::new(),
            wallpaper_fps: 30,
            screensaver_fps: 0,
            still_width: 0,
            still_height: 0,
            still_folder: String::new(),
        }
    }
}

impl Settings {
    /// The settings file's location, or `None` if the system has no config folder.
    pub fn path() -> Option<PathBuf> {
        // `?` after an Option means "if this is None, return None right away".
        Some(dirs::config_dir()?.join("rusty-camo").join("settings.json"))
    }

    /// Read the settings file. Any problem (no file yet, broken JSON) gives the
    /// defaults, so the app always starts.
    pub fn load() -> Settings {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    /// Write the settings file, creating its folder if needed.
    ///
    /// `Result<(), String>` means: either success with nothing to report (`()`),
    /// or an error described in a `String`.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("no config folder on this system")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Write to a temporary file then rename it over the old one, so a crash in
        // the middle of saving never leaves a half-written settings file.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    /// The recolours for the current palette (empty if there are none).
    pub fn current_recolours(&self) -> BTreeMap<String, Recolour> {
        self.recolours.get(&self.palette).cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_through_json() {
        let mut s = Settings::default();
        s.recolours.entry("Woodland".into()).or_default().insert("s12".into(), Recolour { slot: 2, shade: 0.35 });
        let text = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"palette":"Nord"}"#).unwrap();
        assert_eq!(s.palette, "Nord");
        assert_eq!(s.speed, 100.0);
        assert!(s.leaves);
    }
}
