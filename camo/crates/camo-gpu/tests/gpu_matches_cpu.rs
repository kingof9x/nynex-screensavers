//! Paint the same frame on the graphics card and on the CPU and compare.
//! Skips (passes with a note) on machines with no graphics card at all.

use camo_core::{cpu, Assets, Scene, Settings};
use std::sync::Arc;

#[test]
fn gpu_frame_matches_cpu_frame() {
    let gpu = match pollster::block_on(camo_gpu::Gpu::new(camo_gpu::Gpu::instance(), None)) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipping: {e}");
            return;
        }
    };
    let mut scene = Scene::new(Arc::new(Assets::load()), &Settings::default());
    scene.t = 100.0;
    let (w, h) = (1280, 720);
    let gpu_img = camo_gpu::render_offscreen(&gpu, &mut scene, w, h);
    let cpu_img = cpu::render_still(&mut scene, w, h);
    if let Ok(dir) = std::env::var("CAMO_TEST_OUT") {
        cpu::save_png(&gpu_img, &std::path::Path::new(&dir).join("gpu.png")).unwrap();
    }
    let mut total = 0u64;
    for i in (0..cpu_img.pixels.len()).step_by(4) {
        for c in 0..3 {
            total += (gpu_img.pixels[i + c] as i32 - cpu_img.pixels[i + c] as i32).unsigned_abs() as u64;
        }
    }
    let mean = total as f64 / (w * h * 3) as f64;
    assert!(mean < 2.0, "GPU and CPU frames differ on average by {mean}");
}
