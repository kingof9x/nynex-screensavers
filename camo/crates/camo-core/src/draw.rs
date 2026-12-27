//! The draw list: the engine's answer to "what should this frame look like?".
//!
//! Instead of drawing directly, the engine produces a list of [`Quad`]s. Each
//! quad says: "take this rectangle out of that picture, move/rotate/scale/mirror
//! it like so, and paint it on top of everything drawn before it".
//!
//! Keeping the engine's output as plain data means three different painters can
//! use it without the engine caring which one is running:
//! * `cpu.rs` (this crate) paints into a PNG for still images,
//! * the settings window paints it with egui for the live preview,
//! * `camo-gpu` paints it with wgpu for the screensaver and motion wallpaper.

use std::sync::Arc;

/// A picture held in memory: `width * height` pixels, 4 bytes each
/// (red, green, blue, alpha), row after row from the top-left.
///
/// Alpha is *straight* (not "premultiplied"): the colour bytes are the full
/// colour even where the pixel is see-through.
#[derive(Clone, Debug)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// `Vec<u8>` is a growable list of bytes (numbers 0..=255).
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    /// A fully transparent picture of the given size.
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, pixels: vec![0; (width * height * 4) as usize] }
    }

    /// Where pixel (x, y) starts in `pixels`.
    #[inline] // a hint to the compiler: paste this tiny function where it is used
    pub fn index(&self, x: u32, y: u32) -> usize {
        ((y * self.width + x) * 4) as usize
    }

    /// The red/green/blue/alpha bytes of pixel (x, y).
    #[inline]
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = self.index(x, y);
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }
}

/// Which picture a quad is cut from.
///
/// An `enum` is a type that is exactly one of several choices ("variants").
/// Some variants carry extra data in brackets. Painters use the key to keep
/// one uploaded copy of each picture (a "texture" on the graphics card).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageKey {
    /// The big shape atlas, painted in the current palette and recolours.
    Atlas,
    /// The seven cannabis fan leaves side by side, painted in one colour.
    Leaves([u8; 3]),
    /// The four cannabis plants side by side. `None` = the automatic plant colour.
    Plants(Option<[u8; 3]>),
    /// Pagoda model number 0, 1 or 2, filled with one colour.
    Pagoda(u8, [u8; 3]),
}

/// A 2-D "affine transform": a recipe that moves, turns, stretches and mirrors.
///
/// It uses the same six numbers as the browser canvas's `setTransform(a,b,c,d,e,f)`:
///
/// ```text
///   screen_x = a * x + c * y + e
///   screen_y = b * x + d * y + f
/// ```
///
/// Chaining two transforms (do this, then that) is done with [`Affine::then`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Affine {
    /// The transform that changes nothing.
    pub const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub fn translate(x: f64, y: f64) -> Affine {
        Affine { e: x, f: y, ..Affine::IDENTITY } // `..X` = "the rest of the fields from X"
    }

    pub fn scale(sx: f64, sy: f64) -> Affine {
        Affine { a: sx, d: sy, ..Affine::IDENTITY }
    }

    /// Turn by `angle` radians (clockwise on screen, because screen y points down).
    pub fn rotate(angle: f64) -> Affine {
        let (s, c) = angle.sin_cos();
        Affine { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }

    /// Canvas-style chaining. In the demo, `cx.translate(..); cx.rotate(..)` means
    /// "rotate the picture first, then move it". Writing
    /// `Affine::translate(..).then(Affine::rotate(..))` keeps the code in the same
    /// order as the JavaScript, which makes the two easy to compare.
    pub fn then(self, inner: Affine) -> Affine {
        // Matrix multiplication: self * inner.
        Affine {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }

    /// Where the point (x, y) lands after this transform.
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }

    /// The transform that undoes this one (used to turn a mouse click back into
    /// a position inside a picture). Returns `None` if it cannot be undone
    /// (for example when something was scaled to zero size).
    pub fn invert(&self) -> Option<Affine> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 {
            return None;
        }
        let a = self.d / det;
        let b = -self.b / det;
        let c = -self.c / det;
        let d = self.a / det;
        Some(Affine { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) })
    }
}

/// One thing to paint: a rectangle cut from a picture, placed on screen.
#[derive(Clone, Debug)]
pub struct Quad {
    /// Which picture.
    pub image: ImageKey,
    /// The rectangle inside that picture: left, top, width, height, in pixels.
    pub src: [f64; 4],
    /// Moves the rectangle (with its top-left corner at 0,0) onto the screen,
    /// in screen pixels.
    pub transform: Affine,
}

impl Quad {
    /// The four screen corners of this quad, clockwise from the top-left.
    pub fn corners(&self) -> [(f64, f64); 4] {
        let [_, _, w, h] = self.src;
        [self.transform.apply(0.0, 0.0), self.transform.apply(w, 0.0), self.transform.apply(w, h), self.transform.apply(0.0, h)]
    }
}

/// Everything needed to paint one frame.
#[derive(Clone, Debug)]
pub struct DrawList {
    /// Screen size in pixels.
    pub width: u32,
    pub height: u32,
    /// The colour to fill the screen with first (the palette's background).
    pub clear: [u8; 3],
    /// The quads, painted in order: later quads go on top.
    pub quads: Vec<Quad>,
}

/// A picture together with a "revision" number that goes up whenever the picture
/// is repainted. Painters compare the revision with the one they uploaded last
/// to know when to upload it again.
///
/// `Arc` ("atomically reference counted") lets several parts of the program
/// share one picture without copying its pixels; it is freed when the last user
/// lets go of it.
#[derive(Clone, Debug)]
pub struct SharedImage {
    pub image: Arc<RgbaImage>,
    pub revision: u64,
}
