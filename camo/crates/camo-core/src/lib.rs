//! # camo-core: the bonsai camo scene engine
//!
//! This file is the "front door" of the library. In Rust, a library crate starts
//! at `src/lib.rs`. Each `pub mod name;` line below pulls in the file
//! `src/name.rs` as a *module* (a named group of code) and `pub` makes it usable
//! from other crates, such as the `rusty-camo` program.
//!
//! Lines starting with `//!` document the module they are in; lines starting with
//! `///` document the item right below them; `//` is an ordinary comment.
//!
//! ## How the pieces fit together
//!
//! ```text
//!   assets.rs     the pictures and numbers cut out of the demo page (embedded in the program)
//!       |
//!   placement.rs  works out, once, every spot a plant / pagoda can grow, then picks
//!       |         one plant, one leaf and one pagoda for each repeat of the print
//!       |
//!   paint.rs      colours the grey-scale pictures in the chosen palette
//!       |
//!   scene.rs      the clock: scroll, drift, music swell -> a DrawList for one frame
//!       |
//!   draw.rs       the DrawList type: "draw this part of that picture, here, like this"
//!       |
//!   cpu.rs        paints a DrawList into a PNG on the CPU (still images)
//!   (camo-gpu)    paints a DrawList on the graphics card (screensaver, wallpaper)
//! ```
//!
//! The web demo (`Bonsai camo demo`) is the reference. Function and variable names
//! in comments such as `plantOf` or `drift()` point at the matching JavaScript in
//! that page, so the two can be compared side by side.

pub mod assets;
pub mod cpu;
pub mod draw;
pub mod paint;
pub mod palette;
pub mod placement;
pub mod rng;
pub mod scene;
pub mod settings;

// `pub use` re-exports a few names so users can write `camo_core::Scene`
// instead of `camo_core::scene::Scene`.
pub use assets::Assets;
pub use draw::{Affine, DrawList, ImageKey, Quad, RgbaImage};
pub use scene::{FrameInput, Hit, Scene};
pub use settings::{AudioSource, Settings};
