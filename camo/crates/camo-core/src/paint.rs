//! Painting the pictures in the chosen colours.
//!
//! The pictures in `assets/` carry no colour of their own, only "how much of
//! this, how much of that" in their channels. These functions turn them into
//! real coloured pictures for one palette. They are slow-ish (they touch every
//! pixel), so the scene only calls them when the palette or a recolour changes,
//! and keeps the result.

use crate::assets::Assets;
use crate::draw::RgbaImage;
use crate::palette::Rgb;

/// Turn a decimal colour value into a byte the way the browser canvas does:
/// round to the nearest whole number and keep it within 0..=255.
fn byte(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Paint the shape atlas (the demo's `recolor`).
///
/// `colour_of(sprite_index)` says which colour each shape gets (its class colour,
/// or a recolour the user picked). Inside each shape:
/// * red channel  = the shape -> painted in its colour,
/// * green channel = curl lines and holes -> painted in the background colour,
/// * pixels outside every shape stay transparent.
///
/// `impl Fn(usize) -> Rgb` means "any function that takes a number and gives a
/// colour" - the caller decides how.
pub fn paint_atlas(assets: &Assets, background: Rgb, colour_of: impl Fn(usize) -> Rgb) -> RgbaImage {
    let src = &assets.atlas;
    let mut out = RgbaImage::new(src.width, src.height);
    let bg = background.f();
    for (si, s) in assets.sprites.iter().enumerate() {
        let col = colour_of(si).f();
        for y in s.ay..s.ay + s.h {
            for x in s.ax..s.ax + s.w {
                let k = src.index(x, y);
                let a = src.pixels[k] as f64; // red: the shape
                let b = src.pixels[k + 1] as f64; // green: lines and holes
                let m = a.max(b);
                if m == 0.0 {
                    continue;
                }
                let f = if a + b == 0.0 { 0.0 } else { b / (a + b) };
                out.pixels[k] = byte(col[0] + (bg[0] - col[0]) * f);
                out.pixels[k + 1] = byte(col[1] + (bg[1] - col[1]) * f);
                out.pixels[k + 2] = byte(col[2] + (bg[2] - col[2]) * f);
                out.pixels[k + 3] = m as u8;
            }
        }
    }
    out
}

/// Paint all seven leaves in one colour (the demo's `leafSet`).
/// The darker tone is the colour itself; the lighter tone is 16% of the way
/// toward the background. The red channel says how much of the lighter tone.
pub fn paint_leaves(assets: &Assets, colour: Rgb, background: Rgb) -> RgbaImage {
    let src = &assets.leaves;
    let a = colour.f();
    let b = colour.mix(background, 0.16).f();
    let mut out = RgbaImage::new(src.width, src.height);
    for i in (0..src.pixels.len()).step_by(4) {
        let al = src.pixels[i + 3];
        if al == 0 {
            continue;
        }
        let f = src.pixels[i] as f64 / 255.0;
        for q in 0..3 {
            out.pixels[i + q] = byte(a[q] + (b[q] - a[q]) * f);
        }
        out.pixels[i + 3] = al;
    }
    out
}

/// The automatic plant leaf colour (the demo's `plantCol`): the palette's green
/// pulled part way toward one of the other colours - whichever mix sits furthest
/// from all four palette colours - so the leaves stay in the palette's family but
/// don't vanish into a cloud of the same colour.
pub fn auto_plant_colour(palette: &[Rgb; 4]) -> Rgb {
    let g = palette[1];
    let mut best = g;
    let mut best_score = -1.0;
    for j in [0, 2, 3] {
        for t in [0.3, 0.4, 0.5] {
            let c = g.mix(palette[j], t);
            let score = palette.iter().map(|q| q.distance(c)).fold(f64::INFINITY, f64::min);
            if score > best_score {
                best_score = score;
                best = c;
            }
        }
    }
    best
}

/// Paint the four plants (the demo's `paintPlants`).
/// * blue channel > 127: the plant's own stem, in the palette's dark colour;
/// * otherwise the leaf colour, lightened toward the background by the red
///   channel and blended toward brown by the green channel.
pub fn paint_plants(assets: &Assets, palette: &[Rgb; 4], leaf_colour: Option<Rgb>) -> RgbaImage {
    let src = &assets.plants;
    let a_col = leaf_colour.unwrap_or_else(|| auto_plant_colour(palette));
    let a = a_col.f();
    let b = a_col.mix(palette[0], 0.3).f();
    let brown = palette[2].f();
    let stem = palette[3].0;
    let mut out = RgbaImage::new(src.width, src.height);
    for i in (0..src.pixels.len()).step_by(4) {
        let al = src.pixels[i + 3];
        if al == 0 {
            continue;
        }
        if src.pixels[i + 2] > 127 {
            out.pixels[i..i + 3].copy_from_slice(&stem);
            out.pixels[i + 3] = 255;
            continue;
        }
        let fb = src.pixels[i] as f64 / 255.0;
        let ff = src.pixels[i + 1] as f64 / 255.0;
        for q in 0..3 {
            out.pixels[i + q] = byte((a[q] + (b[q] - a[q]) * fb) * (1.0 - ff) + brown[q] * ff);
        }
        out.pixels[i + 3] = al;
    }
    out
}

/// A pagoda model filled with one colour (the demo's `pagodaImg`).
pub fn paint_pagoda(assets: &Assets, model: usize, colour: Rgb) -> RgbaImage {
    let m = &assets.pagodas[model];
    let mut out = RgbaImage::new(m.w, m.h);
    for (i, &v) in m.mask.iter().enumerate() {
        if v > 0 {
            out.pixels[i * 4..i * 4 + 3].copy_from_slice(&colour.0);
            out.pixels[i * 4 + 3] = v;
        }
    }
    out
}
