//! What the user chose, kept as one JSON file that the settings window writes and
//! the screensaver and wallpaper read.
//!
//! `#[derive(Serialize, Deserialize)]` lets the serde library turn the struct into
//! JSON and back. `#[serde(default)]` fills in anything missing from an older file.

use crate::looks::{self, Look, LOOKS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// What the pictures move to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SoundSource {
    /// No sound: the pictures move by themselves.
    #[default]
    Off,
    /// Whatever the computer is playing.
    Computer,
    Microphone,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folders to show as well as our own media folder.
    pub folders: Vec<PathBuf>,
    /// Pictures and videos the user unticked, by full path.
    pub hidden: Vec<PathBuf>,
    /// Looks the user unticked, by key.
    pub looks_off: Vec<String>,
    /// The sliders the user moved, by look.
    pub knobs: BTreeMap<String, [f32; 4]>,
    /// Seconds before the next picture and look.
    pub seconds: f32,
    /// Seconds the change takes.
    pub fade: f32,
    pub shuffle: bool,
    /// A different picture on every monitor.
    pub different_monitors: bool,
    /// How fast everything moves and how lively it is without sound (1 = normal).
    pub speed: f32,
    pub lively: f32,
    pub sound: SoundSource,
    /// How much sound it takes, and how strongly the picture answers.
    pub sensitivity: f32,
    pub reaction: f32,
    pub wallpaper_fps: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            folders: vec![],
            hidden: vec![],
            looks_off: vec![],
            knobs: BTreeMap::new(),
            seconds: 60.0,
            fade: 3.0,
            shuffle: true,
            different_monitors: false,
            speed: 1.0,
            lively: 1.0,
            sound: SoundSource::Off,
            sensitivity: 1.0,
            reaction: 1.0,
            wallpaper_fps: 30,
        }
    }
}

/// The folder our settings, logs and media live in.
pub fn dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("rusty-media"))
}

/// The media folder: files added in the settings window are copied here.
pub fn media_dir() -> Option<PathBuf> {
    Some(dir()?.join("media"))
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        Some(dir()?.join("settings.json"))
    }

    /// Read the settings file. Any problem gives the defaults, so the app always starts.
    pub fn load() -> Settings {
        let text = Self::path().and_then(|p| std::fs::read_to_string(p).ok());
        text.and_then(|t| serde_json::from_str::<Settings>(&t).ok()).unwrap_or_default().checked()
    }

    /// Numbers typed into the file by hand are kept within what the program can use.
    fn checked(mut self) -> Settings {
        let fit = |x: &mut f32, lo: f32, hi: f32| *x = if x.is_finite() { x.clamp(lo, hi) } else { lo };
        fit(&mut self.seconds, 3.0, 3600.0);
        fit(&mut self.fade, 0.0, 10.0);
        fit(&mut self.speed, 0.0, 4.0);
        for x in [&mut self.lively, &mut self.sensitivity, &mut self.reaction] {
            fit(x, 0.0, 3.0);
        }
        for look in &LOOKS {
            if let Some(k) = self.knobs.get_mut(look.key) {
                for (x, knob) in k.iter_mut().zip(&look.knobs) {
                    fit(x, knob.min, knob.max);
                }
            }
        }
        self.wallpaper_fps = self.wallpaper_fps.clamp(5, 60);
        self
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("no config folder on this system")?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Written beside the old file, then swapped in, so it is never half-written.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    /// The looks to show: the ticked ones, or all of them if none is ticked.
    pub fn looks(&self) -> Vec<&'static Look> {
        let on: Vec<_> = LOOKS.iter().filter(|l| !self.looks_off.iter().any(|k| k == l.key)).collect();
        if on.is_empty() {
            LOOKS.iter().collect()
        } else {
            on
        }
    }

    pub fn knobs_of(&self, look: &Look) -> [f32; 4] {
        self.knobs.get(look.key).copied().unwrap_or_else(|| look.start_knobs())
    }

    pub fn set_look_on(&mut self, key: &str, on: bool) {
        self.looks_off.retain(|k| k != key && looks::find(k).is_some());
        if !on {
            self.looks_off.push(key.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_and_odd_files_still_load() {
        let s: Settings =
            serde_json::from_str(r#"{"seconds": 0, "knobs": {"oil": [99, 1, 1, 1], "gone": [1,1,1,1]}, "looks_off": ["oil"]}"#).unwrap();
        let s = s.checked();
        assert_eq!(s.seconds, 3.0);
        assert_eq!(s.knobs["oil"][0], 3.0);
        assert_eq!(s.fade, 3.0);
        assert_eq!(s.looks().len(), LOOKS.len() - 1);
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn unticking_every_look_shows_them_all() {
        let mut s = Settings::default();
        for l in &LOOKS {
            s.set_look_on(l.key, false);
        }
        assert_eq!(s.looks().len(), LOOKS.len());
        s.set_look_on("wet", true);
        assert_eq!(s.looks().len(), 1);
    }
}
