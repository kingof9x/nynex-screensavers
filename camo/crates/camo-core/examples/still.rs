//! Render a still image from the command line, for checking the engine:
//!
//! ```text
//! cargo run -p camo-core --example still -- out.png 1280 720 100 [palette]
//! ```
//! (file, width, height, scene time in seconds, optional palette name)

use camo_core::{cpu, Assets, Scene, Settings};
use std::sync::Arc;

fn main() {
    // `std::env::args()` gives the words typed after the program name.
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).map(String::as_str).unwrap_or("still.png");
    let w: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1280);
    let h: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(720);
    let t: f64 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let mut settings = Settings::default();
    if let Some(p) = args.get(5) {
        settings.palette = p.clone();
    }
    let mut scene = Scene::new(Arc::new(Assets::load()), &settings);
    scene.t = t;
    let img = cpu::render_still(&mut scene, w, h);
    cpu::save_png(&img, std::path::Path::new(path)).unwrap();
    println!("wrote {path}");
}
