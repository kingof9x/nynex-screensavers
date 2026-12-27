//! Painting a [`DrawList`] on the CPU, for still images (wallpaper / lock screen
//! PNGs) and for the tests.
//!
//! This uses `tiny-skia`, a small library that draws 2-D graphics into a block of
//! memory. It is slower than the graphics card but works everywhere, needs no
//! window, and gives the exact same picture every time.

use crate::draw::{DrawList, ImageKey, RgbaImage};
use crate::scene::Scene;
use std::collections::HashMap;
use tiny_skia::{FilterQuality, Paint, Pattern, Pixmap, Rect, SpreadMode, Transform};

/// Remembers the pictures already converted for tiny-skia, so painting many
/// frames does not convert them again each time.
#[derive(Default)]
pub struct CpuPainter {
    /// key -> (revision, converted picture)
    cache: HashMap<ImageKey, (u64, Pixmap)>,
}

impl CpuPainter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Paint `list` using the pictures held by `scene`. Returns straight-alpha
    /// RGBA pixels (the whole picture is opaque anyway, since the background is
    /// filled first).
    pub fn paint(&mut self, scene: &Scene, list: &DrawList) -> RgbaImage {
        let mut canvas = Pixmap::new(list.width.max(1), list.height.max(1)).expect("picture size is not zero");
        let [r, g, b] = list.clear;
        canvas.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));

        for quad in &list.quads {
            let Some(shared) = scene.image(&quad.image) else { continue };
            // (Re)convert the picture if it is new or has been repainted.
            let fresh = match self.cache.get(&quad.image) {
                Some((rev, _)) => *rev != shared.revision,
                None => true,
            };
            if fresh {
                self.cache.insert(quad.image, (shared.revision, to_pixmap(&shared.image)));
            }
            let pixmap = &self.cache[&quad.image].1;

            let [sx, sy, sw, sh] = quad.src;
            let t = quad.transform;
            // The shape to fill: the source rectangle, with its top-left at 0,0 ...
            let Some(rect) = Rect::from_xywh(0.0, 0.0, sw as f32, sh as f32) else { continue };
            // ... filled with the picture, shifted so pixel (sx, sy) sits at 0,0.
            let paint = Paint {
                anti_alias: true,
                shader: Pattern::new(
                    pixmap.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Bilinear,
                    1.0,
                    Transform::from_translate(-sx as f32, -sy as f32),
                ),
                ..Paint::default()
            };
            let transform = Transform::from_row(t.a as f32, t.b as f32, t.c as f32, t.d as f32, t.e as f32, t.f as f32);
            canvas.fill_rect(rect, &paint, transform, None);
        }

        // tiny-skia stores "premultiplied" colours; turn them back into straight ones.
        let mut out = RgbaImage::new(canvas.width(), canvas.height());
        for (i, px) in canvas.pixels().iter().enumerate() {
            let c = px.demultiply();
            out.pixels[i * 4..i * 4 + 4].copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        out
    }
}

/// Convert a straight-alpha picture into tiny-skia's premultiplied form
/// (each colour channel multiplied by alpha / 255).
fn to_pixmap(img: &RgbaImage) -> Pixmap {
    let mut data = img.pixels.clone();
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        for c in &mut px[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(img.width, img.height).expect("picture size is not zero"))
        .expect("pixel count matches the size")
}

/// Render one still frame of `scene` at `width x height` and return it.
pub fn render_still(scene: &mut Scene, width: u32, height: u32) -> RgbaImage {
    let list = scene.frame(width, height);
    CpuPainter::new().paint(scene, &list)
}

/// Save a picture as a PNG file.
pub fn save_png(img: &RgbaImage, path: &std::path::Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("could not create {}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&img.pixels).map_err(|e| e.to_string())
}
