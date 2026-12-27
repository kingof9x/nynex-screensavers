//! Checks that the Rust engine makes the same choices as the web demo.
//!
//! `demo_reference.json` was read out of the demo page in a browser (see
//! `tools/capture_demo_reference.js`). Files in a crate's `tests/` folder are
//! "integration tests": they use the library from the outside, like any user would.

use camo_core::placement::{dragon_flipped, pagoda_model, Placement};
use camo_core::Assets;
use serde_json::Value;

fn reference() -> Value {
    serde_json::from_str(include_str!("demo_reference.json")).unwrap()
}

/// Two decimals are "the same" if they differ by less than `tol`.
fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() < tol
}

#[test]
fn candidate_counts_match() {
    let assets = Assets::load();
    let p = Placement::new(&assets);
    let r = reference();
    assert_eq!(p.plant_spots.len() as u64, r["pcand"].as_u64().unwrap(), "plant spots");
    assert_eq!(p.pagoda_spots.len() as u64, r["pgcand"].as_u64().unwrap(), "pagoda spots");
}

#[test]
fn per_repeat_choices_match() {
    let assets = Assets::load();
    let mut p = Placement::new(&assets);
    let r = reference();
    for n in -3i64..=12 {
        let key = n.to_string();
        assert_eq!(dragon_flipped(n), r["flips"][&key].as_bool().unwrap(), "dragon flip {n}");
        assert_eq!(pagoda_model(n) as u64, r["models"][&key].as_u64().unwrap(), "pagoda model {n}");

        let want = &r["plants"][&key];
        let got = p.plant(n);
        match got {
            None => assert!(want.is_null(), "plant {n} missing"),
            Some(pick) => {
                let s = &p.plant_spots[pick.spot];
                assert_eq!(s.k as u64, want["k"].as_u64().unwrap(), "plant {n} model");
                assert!(close(s.bx, want["bx"].as_f64().unwrap(), 1e-6), "plant {n} x");
                assert!(close(s.by, want["by"].as_f64().unwrap(), 1e-6), "plant {n} y");
                assert!(close(s.a, want["a"].as_f64().unwrap(), 1e-9), "plant {n} angle");
                assert_eq!(assets.sprites[s.host].id as u64, want["host"].as_u64().unwrap());
                assert!(close(pick.phase, want["ph"].as_f64().unwrap(), 1e-12));
            }
        }

        let want = &r["pagodas"][&key];
        match p.pagoda(n) {
            None => assert!(want.is_null(), "pagoda {n} missing"),
            Some(pick) => {
                let g = &p.pagoda_spots[pick.spot];
                assert_eq!(g.model as u64, want["mi"].as_u64().unwrap(), "pagoda {n} model");
                assert!(close(g.x, want["x"].as_f64().unwrap(), 1e-6), "pagoda {n} x");
                assert!(close(g.y, want["y"].as_f64().unwrap(), 1e-6), "pagoda {n} y");
            }
        }

        let want = &r["leaves"][&key];
        match p.leaf(n, assets.leaf_meta.len()) {
            None => assert!(want.is_null(), "leaf {n} missing"),
            Some(l) => {
                assert_eq!(l.k as u64, want["k"].as_u64().unwrap(), "leaf {n} picture");
                assert!(close(l.cx, want["cx"].as_f64().unwrap(), 1e-6), "leaf {n} x");
                assert!(close(l.cy, want["cy"].as_f64().unwrap(), 1e-6), "leaf {n} y");
                assert_eq!(l.class as u64, want["c"].as_u64().unwrap(), "leaf {n} colour");
            }
        }
    }
}

/// Read a PNG file into raw RGBA bytes.
fn load_png(path: &str) -> (u32, u32, Vec<u8>) {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    dec.set_transformations(png::Transformations::ALPHA);
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    (info.width, info.height, buf)
}

/// Render the same moments the demo was captured at and compare every pixel.
/// Smoothing at shape edges differs a tiny bit between the browser and tiny-skia,
/// so we allow a small average difference, but no big differences anywhere.
#[test]
fn still_frames_look_like_the_demo() {
    use camo_core::{cpu, Scene, Settings};
    use std::sync::Arc;
    let assets = Arc::new(Assets::load());
    for (palette, t) in [("Woodland", 100.0), ("Nord", 250.0)] {
        let settings = Settings { palette: palette.into(), ..Settings::default() };
        let mut scene = Scene::new(assets.clone(), &settings);
        scene.t = t;
        let ours = cpu::render_still(&mut scene, 640, 360);
        let path = format!("{}/tests/demo_{palette}_{t}_640.png", env!("CARGO_MANIFEST_DIR"));
        let (w, h, theirs) = load_png(&path);
        assert_eq!((w, h), (ours.width, ours.height));
        let mut total = 0u64;
        let mut big = 0u64;
        for i in (0..theirs.len()).step_by(4) {
            for c in 0..3 {
                let d = (theirs[i + c] as i32 - ours.pixels[i + c] as i32).unsigned_abs() as u64;
                total += d;
                if d > 60 {
                    big += 1;
                }
            }
        }
        let mean = total as f64 / (w * h * 3) as f64;
        assert!(mean < 1.0, "{palette}: mean difference {mean}");
        assert!((big as f64) < (w * h) as f64 * 0.001, "{palette}: {big} very different pixels");
    }
}

/// Clicking the picture finds the element under the pointer, and recolouring it
/// changes its colour.
#[test]
fn hit_test_finds_elements() {
    use camo_core::{Scene, Settings};
    use std::sync::Arc;
    let mut scene = Scene::new(Arc::new(Assets::load()), &Settings::default());
    scene.t = 100.0;
    let mut found = std::collections::HashSet::new();
    for y in (0..720).step_by(20) {
        for x in (0..1280).step_by(20) {
            if let Some(hit) = scene.hit_test(x as f64, y as f64, 1280, 720) {
                found.insert(hit.name);
                assert!(!scene.selection_boxes(&hit, 1280).is_empty());
            }
        }
    }
    for want in ["Tree", "Dark shape", "Brown cloud", "Green cloud"] {
        assert!(found.contains(want), "never hit a {want}: {found:?}");
    }
}
