//! The pictures and numbers the scene is built from.
//!
//! All of these were cut out of the demo page (see `tools/extract_demo_assets.py`)
//! and live in the repository's `assets/` folder. `include_bytes!` copies each
//! file *into the program itself* when it is compiled, so the finished `.exe` /
//! `.scr` / Linux binary is a single file that needs nothing else to run.
//!
//! ## What is in the atlas?
//! The woodland print was cut into 104 shapes ("sprites"). They are packed side
//! by side into `atlas.png`. In that picture:
//! * the **red** channel is the shape itself,
//! * the **green** channel marks the curl lines and holes inside a shape, which
//!   are painted in the background colour.
//!
//! The shapes have no colour of their own; `paint.rs` colours them in the palette.

use crate::draw::RgbaImage;
use crate::palette::PaletteBook;
use serde::Deserialize;

// `const NAME: &[u8] = include_bytes!(path)` - a fixed list of bytes baked into
// the program. The path is relative to this source file.
const ATLAS_PNG: &[u8] = include_bytes!("../../../assets/atlas.png");
const LEAVES_PNG: &[u8] = include_bytes!("../../../assets/leaves.png");
const PLANTS_PNG: &[u8] = include_bytes!("../../../assets/plants.png");
const SCENE_JSON: &str = include_str!("../../../assets/scene.json");
const PALETTES_JSON: &str = include_str!("../../../assets/palettes.json");

/// The four kinds ("classes") of shape in the print, which decide the colour and
/// the drawing order: green under brown under dark.
pub const CLASS_GREEN: u8 = 1;
pub const CLASS_BROWN: u8 = 2;
pub const CLASS_DARK: u8 = 3;

/// One shape cut from the print (the demo's `SP` entries).
#[derive(Clone, Debug)]
pub struct Sprite {
    /// Its number in the demo (`s.i`), used for "the dragon is shape 1" etc.
    pub id: usize,
    /// 1 = green, 2 = brown, 3 = dark.
    pub class: u8,
    /// Where it sits in the print (top-left corner), in print pixels.
    pub x: f64,
    pub y: f64,
    /// Where it is stored in the atlas.
    pub ax: u32,
    pub ay: u32,
    /// Its size.
    pub w: u32,
    pub h: u32,
    /// Its middle in the print (used by the drift current).
    pub cx: f64,
    pub cy: f64,
    /// True if the print's left or right edge cuts through it: these never drift
    /// sideways so they stay against the edge.
    pub edge: bool,
}

/// One cannabis leaf picture in `leaves.png`: its left edge, width and height.
#[derive(Clone, Copy, Debug)]
pub struct StripEntry {
    pub ax: u32,
    pub w: u32,
    pub h: u32,
}

/// One pagoda model: a filled silhouette plus the points that matter.
#[derive(Clone, Debug)]
pub struct PagodaModel {
    /// Size of its picture.
    pub w: u32,
    pub h: u32,
    /// The foot: where it stands on its cloud.
    pub bx: f64,
    pub by: f64,
    /// The tip of the spire.
    pub tx: f64,
    pub ty: f64,
    /// Distance from foot to tip (the demo's `M.L`).
    pub len: f64,
    /// For two of the models: the two ends of the base, which must both rest on
    /// the brown cloud.
    pub base: Option<[(f64, f64); 2]>,
    /// The silhouette: one byte per pixel, 255 inside the pagoda, 0 outside.
    pub mask: Vec<u8>,
}

impl PagodaModel {
    /// Is pixel (u, v) inside the silhouette?
    pub fn inside(&self, u: i64, v: i64) -> bool {
        u >= 0 && v >= 0 && (u as u32) < self.w && (v as u32) < self.h && self.mask[(v as u32 * self.w + u as u32) as usize] > 100
    }

    /// How far along the pagoda a point is: 0 at its foot, 1 at the spire's tip
    /// (the demo's `pagT`).
    pub fn along(&self, u: f64, v: f64) -> f64 {
        ((u - self.bx) * (self.tx - self.bx) + (v - self.by) * (self.ty - self.by)) / (self.len * self.len)
    }
}

/// A polyline: a list of points joined by straight lines.
pub type Line = Vec<(f64, f64)>;

/// Everything loaded from `assets/`.
pub struct Assets {
    /// Width and height of one repeat of the print (1711 x 1839).
    pub print_w: f64,
    pub print_h: f64,
    /// The shapes in *drawing order* (the demo sorts them: green, brown, dark,
    /// and within a class the biggest first).
    pub sprites: Vec<Sprite>,
    pub atlas: RgbaImage,
    pub leaves: RgbaImage,
    pub leaf_meta: Vec<StripEntry>,
    pub plants: RgbaImage,
    pub plant_meta: Vec<StripEntry>,
    /// For each plant model: its stalks (main stalk first), as fractions of the
    /// plant picture's width and height.
    pub plant_stalks: Vec<Vec<Line>>,
    pub pagodas: Vec<PagodaModel>,
    pub palettes: PaletteBook,
}

// The shape of `scene.json`, used only while loading. `#[derive(Deserialize)]`
// lets the serde library fill these structs straight from JSON text.
#[derive(Deserialize)]
struct SceneFile {
    print_w: f64,
    print_h: f64,
    sprites: Vec<[i64; 10]>,
    leaves: Vec<[u32; 3]>,
    plants: Vec<[u32; 3]>,
    plant_stalks: Vec<Vec<Vec<[f64; 2]>>>,
    pagodas: Vec<PagodaFile>,
}

#[derive(Deserialize)]
#[allow(non_snake_case)] // the JSON uses capital W and H; Rust normally wants lower case
struct PagodaFile {
    W: u32,
    H: u32,
    bx: f64,
    by: f64,
    tx: f64,
    ty: f64,
    base: Option<[[f64; 2]; 2]>,
    rle: String,
}

impl Assets {
    /// Load (decode) everything. This takes a fraction of a second.
    ///
    /// `-> Assets` means the function returns an `Assets`. If the embedded files
    /// were broken the program could not work at all, so instead of returning an
    /// error we stop with a clear message (`expect`). They are checked by the tests.
    pub fn load() -> Assets {
        let file: SceneFile = serde_json::from_str(SCENE_JSON).expect("assets/scene.json is valid");

        // Build the sprite list, then sort it into drawing order exactly as the demo:
        // `SP.sort((a,b)=>a.c-b.c||b.w*b.h-a.w*a.h)` - by class, then biggest first.
        // Rust's `sort_by` is "stable" like JavaScript's: equal items keep their order.
        let mut sprites: Vec<Sprite> = file
            .sprites
            .iter()
            .enumerate() // gives (index, item) pairs
            .map(|(i, s)| Sprite {
                id: i,
                class: s[0] as u8,
                x: s[1] as f64,
                y: s[2] as f64,
                ax: s[3] as u32,
                ay: s[4] as u32,
                w: s[5] as u32,
                h: s[6] as u32,
                cx: s[7] as f64,
                cy: s[8] as f64,
                edge: s[9] != 0,
            })
            .collect();
        sprites.sort_by(|a, b| a.class.cmp(&b.class).then((b.w * b.h).cmp(&(a.w * a.h))));

        let pagodas = file
            .pagodas
            .iter()
            .map(|p| {
                let len = ((p.tx - p.bx).powi(2) + (p.ty - p.by).powi(2)).sqrt();
                PagodaModel {
                    w: p.W,
                    h: p.H,
                    bx: p.bx,
                    by: p.by,
                    tx: p.tx,
                    ty: p.ty,
                    len,
                    base: p.base.map(|b| [(b[0][0], b[0][1]), (b[1][0], b[1][1])]),
                    mask: decode_rle(&p.rle, p.W, p.H),
                }
            })
            .collect();

        let strip = |v: &Vec<[u32; 3]>| v.iter().map(|e| StripEntry { ax: e[0], w: e[1], h: e[2] }).collect::<Vec<_>>();

        Assets {
            print_w: file.print_w,
            print_h: file.print_h,
            sprites,
            atlas: decode_png(ATLAS_PNG),
            leaves: decode_png(LEAVES_PNG),
            leaf_meta: strip(&file.leaves),
            plants: decode_png(PLANTS_PNG),
            plant_meta: strip(&file.plants),
            plant_stalks: file
                .plant_stalks
                .iter()
                .map(|lines| lines.iter().map(|l| l.iter().map(|p| (p[0], p[1])).collect()).collect())
                .collect(),
            pagodas,
            palettes: PaletteBook::from_json(PALETTES_JSON).expect("assets/palettes.json is valid"),
        }
    }

    /// Find a sprite by its demo number.
    pub fn sprite_by_id(&self, id: usize) -> Option<&Sprite> {
        self.sprites.iter().find(|s| s.id == id)
    }

    /// Is the atlas red channel above `threshold` at (x, y) inside sprite `s`?
    /// (The demo's `on(s,x,y)` uses 128, `onS` and the masks use 100.)
    #[inline]
    pub fn sprite_on(&self, s: &Sprite, x: i64, y: i64, threshold: u8) -> bool {
        x >= 0
            && y >= 0
            && (x as u32) < s.w
            && (y as u32) < s.h
            && self.atlas.pixels[self.atlas.index(s.ax + x as u32, s.ay + y as u32)] > threshold
    }
}

/// Decode a PNG into straight RGBA bytes (RGB pictures get alpha 255).
fn decode_png(bytes: &[u8]) -> RgbaImage {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    // Ask the decoder to expand palette images etc. into plain 8-bit channels.
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().expect("embedded PNG header is valid");
    let mut buf = vec![0; reader.output_buffer_size().expect("PNG size fits in memory")];
    let info = reader.next_frame(&mut buf).expect("embedded PNG data is valid");
    let (w, h) = (info.width, info.height);
    let channels = info.color_type.samples();
    let mut img = RgbaImage::new(w, h);
    for i in 0..(w * h) as usize {
        let src = &buf[i * channels..i * channels + channels];
        let dst = &mut img.pixels[i * 4..i * 4 + 4];
        match channels {
            4 => dst.copy_from_slice(src),
            3 => {
                dst[..3].copy_from_slice(src);
                dst[3] = 255;
            }
            2 => dst.copy_from_slice(&[src[0], src[0], src[0], src[1]]),
            _ => dst.copy_from_slice(&[src[0], src[0], src[0], 255]),
        }
    }
    img
}

/// Turn the demo's run-length text into a mask.
///
/// The text has one section per row, separated by `;`. Each section is pairs of
/// numbers `start,length`: "fill `length` pixels starting at `start`".
fn decode_rle(text: &str, w: u32, h: u32) -> Vec<u8> {
    let mut mask = vec![0u8; (w * h) as usize];
    for (y, row) in text.split(';').enumerate() {
        if row.is_empty() || y as u32 >= h {
            continue;
        }
        let nums: Vec<u32> = row.split(',').filter_map(|n| n.parse().ok()).collect();
        // `chunks_exact(2)` walks the list two numbers at a time.
        for pair in nums.chunks_exact(2) {
            for x in pair[0]..(pair[0] + pair[1]).min(w) {
                mask[(y as u32 * w + x) as usize] = 255;
            }
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_load_and_match_the_demo_order() {
        let a = Assets::load();
        assert_eq!(a.sprites.len(), 104);
        assert_eq!((a.print_w, a.print_h), (1711.0, 1839.0));
        assert_eq!((a.atlas.width, a.atlas.height), (4096, 2784));
        // The drawing order read out of the demo page.
        let want: Vec<usize> = serde_json::from_str::<serde_json::Value>(include_str!("../tests/demo_reference.json")).unwrap()["sp_order"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as usize)
            .collect();
        let got: Vec<usize> = a.sprites.iter().map(|s| s.id).collect();
        assert_eq!(got, want);
        assert_eq!(a.pagodas.len(), 3);
        assert!(a.palettes.find("Woodland").is_some());
    }
}
