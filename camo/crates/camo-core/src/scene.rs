//! The scene: the clock, the motion, and turning one moment into a [`DrawList`].
//!
//! ## How the picture moves
//! * **Scroll**: the woodland print slides up the screen at 7 print pixels per
//!   second (times the Speed setting). It repeats top to bottom forever.
//! * **Drift**: every shape wanders on a slow, smooth "current" that changes
//!   across the print, so shapes that touch move together (trees stay on their
//!   clouds). The Drift setting scales how far they wander; at 0 nothing moves.
//! * **Swell**: when sound is playing, clouds and the pagoda swell a little with
//!   the loudness (Reaction sets how much). The mountain and the trees never
//!   swell; the dragon only joins in now and then.
//!
//! ## Coordinates
//! The engine works in *print pixels* (the print is 1711 wide). The print's full
//! width always fills the screen width, so one print pixel is `sc = screen_width /
//! 1711` screen pixels, and the screen shows `view_h = screen_height / sc` print
//! pixels of height.

use crate::assets::{Assets, Sprite, CLASS_BROWN, CLASS_DARK};
use crate::draw::{Affine, DrawList, ImageKey, Quad, SharedImage};
use crate::paint;
use crate::palette::{Rgb, SHADES};
use crate::placement::{self, Placement, DRAGON, DRAGON_AXIS, DRAGON_CX, DRAGON_CY, MOUNTAIN};
use crate::rng::wrap;
use crate::settings::{Recolour, Settings};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Print pixels per second, up the screen, at Speed 100.
pub const SCROLL_SPEED: f64 = 7.0;

/// What a click in "Recolour an element" landed on.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// The element's recolour key: `s12`, `p3`, `l3` or `g3` (see `Settings`).
    pub key: String,
    /// A friendly name: "Tree", "Dragon", "Brown cloud", "Plant", ...
    pub name: &'static str,
    /// Its palette slot when not recoloured (`None` = the automatic plant colour).
    pub default_slot: Option<usize>,
    pub target: HitTarget,
}

/// Which object was hit, so its outline can be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HitTarget {
    /// Index into `Assets::sprites`.
    Sprite(usize),
    /// The plant / leaf / pagoda of repeat `n`.
    Plant(i64),
    Leaf(i64),
    Pagoda(i64),
}

/// Extra per-frame facts painters may want.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInput {
    pub width: u32,
    pub height: u32,
}

/// The live scene.
pub struct Scene {
    /// The pictures and numbers (shared, read-only).
    pub assets: Arc<Assets>,
    pub placement: Placement,
    /// The current settings (a copy; call [`Scene::apply_settings`] to change).
    settings: Settings,
    /// The four palette colours currently in use.
    palette: [Rgb; 4],
    /// The current recolours for this palette.
    recolours: BTreeMap<String, Recolour>,
    /// Scene time in seconds (already multiplied by Speed).
    pub t: f64,
    /// Smoothed loudness, 0..=1 (the demo's `pulse`).
    pulse: f64,
    /// Coloured pictures, made when first needed and kept until colours change.
    images: HashMap<ImageKey, SharedImage>,
    /// Counts up every time a picture is (re)painted, so painters notice.
    next_revision: u64,
    /// What the atlas was last painted with (palette + recolours), to spot changes.
    atlas_painted_for: Option<(String, BTreeMap<String, Recolour>)>,
}

impl Scene {
    /// Build the scene. Working out the placement candidates takes a moment
    /// (about a second in a debug build), so do it once and keep the scene.
    pub fn new(assets: Arc<Assets>, settings: &Settings) -> Scene {
        let placement = Placement::new(&assets);
        let mut scene = Scene {
            palette: assets.palettes.get(&settings.palette).rgb(),
            assets,
            placement,
            settings: settings.clone(),
            recolours: settings.current_recolours(),
            t: 0.0,
            pulse: 0.0,
            images: HashMap::new(),
            next_revision: 1,
            atlas_painted_for: None,
        };
        scene.apply_settings(settings);
        scene
    }

    /// Take on new settings. Repaints the pictures only if colours changed.
    pub fn apply_settings(&mut self, settings: &Settings) {
        let palette_changed = settings.palette != self.settings.palette;
        self.settings = settings.clone();
        self.palette = self.assets.palettes.get(&settings.palette).rgb();
        self.recolours = settings.current_recolours();
        if palette_changed {
            // Every coloured picture depends on the palette: throw them all away.
            self.images.clear();
            self.atlas_painted_for = None;
        }
        let wanted = (settings.palette.clone(), self.recolours.clone());
        if self.atlas_painted_for.as_ref() != Some(&wanted) {
            self.repaint_atlas();
            self.atlas_painted_for = Some(wanted);
        }
    }

    /// The settings the scene is using.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The four palette colours in use.
    pub fn palette(&self) -> [Rgb; 4] {
        self.palette
    }

    /// Move the clock on by `dt` real seconds (scaled by the Speed setting).
    pub fn advance(&mut self, dt: f64) {
        self.t += dt.min(0.1) * self.settings.speed / 100.0;
    }

    /// Feed in the latest sound loudness (`rms`, the root-mean-square of the
    /// recent samples, 0 = silence) and how many seconds passed since last time.
    /// The swell rises fast and settles slowly (the demo's `audioLevel`).
    pub fn feed_audio(&mut self, rms: f64, dt: f64) {
        let dt = dt.min(0.1);
        let lv = (rms * 2.5 * self.settings.sensitivity / 100.0).min(1.0);
        self.pulse = if lv > self.pulse { self.pulse + (lv - self.pulse) * (dt * 30.0).min(1.0) } else { self.pulse * (-dt * 5.0).exp() };
    }

    /// The smoothed loudness, 0..=1 (for a level meter).
    pub fn pulse(&self) -> f64 {
        self.pulse
    }

    /// A coloured picture by key, if it has been made.
    pub fn image(&self, key: &ImageKey) -> Option<&SharedImage> {
        self.images.get(key)
    }

    // ----------------------------------------------------------------- colours

    fn new_revision(&mut self) -> u64 {
        self.next_revision += 1;
        self.next_revision
    }

    /// The colour of an element: its recolour if there is one, else `default`
    /// (the demo's `colOf`).
    pub fn colour_of(&self, key: &str, default: Rgb) -> Rgb {
        match self.recolours.get(key) {
            Some(r) => self.palette[r.slot.min(3)].shade(r.shade),
            None => default,
        }
    }

    /// The colour an element shows right now (for the "now" swatch in the panel).
    pub fn current_colour(&self, hit: &Hit) -> Rgb {
        match hit.default_slot {
            Some(slot) => self.colour_of(&hit.key, self.palette[slot]),
            None => match self.recolours.get(&hit.key) {
                Some(_) => self.colour_of(&hit.key, Rgb::default()),
                None => paint::auto_plant_colour(&self.palette),
            },
        }
    }

    fn repaint_atlas(&mut self) {
        let assets = self.assets.clone();
        let img = paint::paint_atlas(&assets, self.palette[0], |si| {
            let s = &assets.sprites[si];
            self.colour_of(&format!("s{}", s.id), self.palette[s.class as usize])
        });
        let revision = self.new_revision();
        self.images.insert(ImageKey::Atlas, SharedImage { image: Arc::new(img), revision });
    }

    /// Make sure the picture for `key` exists (painting it if needed).
    fn ensure_image(&mut self, key: ImageKey) {
        if self.images.contains_key(&key) {
            return;
        }
        let img = match key {
            ImageKey::Atlas => return self.repaint_atlas(),
            ImageKey::Leaves(c) => paint::paint_leaves(&self.assets, Rgb(c), self.palette[0]),
            ImageKey::Plants(c) => paint::paint_plants(&self.assets, &self.palette, c.map(Rgb)),
            ImageKey::Pagoda(m, c) => paint::paint_pagoda(&self.assets, m as usize, Rgb(c)),
        };
        let revision = self.new_revision();
        self.images.insert(key, SharedImage { image: Arc::new(img), revision });
    }

    // ------------------------------------------------------------------ motion

    /// How far shapes wander, in print pixels (the demo's `amp`).
    fn amp(&self) -> f64 {
        self.settings.drift / 100.0 * 22.0
    }

    /// A shape's drift at time `t` (the demo's `drift`). `cx, cy` is its middle.
    fn drift_at(&self, cx: f64, cy: f64, is_dragon: bool, edge: bool) -> (f64, f64) {
        if is_dragon {
            return (0.0, 0.0); // the dragon holds its place in the pattern
        }
        let (x, y, t, amp) = (cx, cy, self.t, self.amp());
        let mut dx = (x * 0.0041 + t * 0.045 + 1.7 * (y * 0.0033 + t * 0.021).sin()).sin() + 0.5 * (y * 0.006 - t * 0.07 + x * 0.002).sin();
        let dy = (y * 0.0037 - t * 0.039 + 1.5 * (x * 0.0029 - t * 0.026).sin()).cos() + 0.5 * (x * 0.0055 + t * 0.06).cos();
        if edge {
            dx = 0.0; // shapes cut by the print's side edge stay against the edge
        }
        (dx * amp, dy * amp * 0.8)
    }

    fn drift_sprite(&self, s: &Sprite) -> (f64, f64) {
        self.drift_at(s.cx, s.cy, s.id == DRAGON, s.edge)
    }

    /// How much the dragon joins in with the music right now: 0..1, only during
    /// an occasional spell of a few seconds.
    fn dragon_on(&self) -> f64 {
        (((self.t * 0.23).sin() + (self.t * 0.37 + 1.0).sin() - 1.1) * 2.5).clamp(0.0, 1.0)
    }

    /// How much the music swells this amount: 1 = normal size.
    fn swell(&self) -> f64 {
        self.pulse * 0.06 * self.settings.reaction / 100.0
    }

    /// A sprite's size factor (the demo's `cloudK`).
    fn sprite_k(&self, s: &Sprite) -> f64 {
        let r = self.swell();
        if s.id == DRAGON {
            1.0 + r * self.dragon_on()
        } else if placement::is_tree(s) || MOUNTAIN.contains(&s.id) {
            1.0
        } else {
            1.0 + r
        }
    }

    /// Plants sway only as much as things drift.
    fn sway(&self, phase: f64) -> f64 {
        0.03 * (self.t * 0.6 + phase).sin() * (self.settings.drift / 100.0)
    }

    /// How far the print has scrolled (print pixels, not wrapped).
    fn scrolled(&self) -> f64 {
        self.t * SCROLL_SPEED
    }

    /// The repeats of the print that can show on screen now (the demo's `cyclesOn`).
    fn repeats_on(&self, view_h: f64) -> std::ops::RangeInclusive<i64> {
        let s = self.scrolled();
        let th = self.assets.print_h;
        ((s / th).floor() as i64 - 2)..=(((s + view_h) / th).floor() as i64 + 2)
    }

    // ------------------------------------------------------------------- frame

    /// Build the draw list for a `width x height` pixel screen at the current time
    /// (the demo's `render`).
    pub fn frame(&mut self, width: u32, height: u32) -> DrawList {
        let assets = self.assets.clone(); // a cheap copy of the `Arc` "pointer"
        let (tw, th) = (assets.print_w, assets.print_h);
        let sc = width as f64 / tw;
        let view_h = height as f64 / sc;
        let off = wrap(self.scrolled(), th);
        let mut quads = Vec::new();

        if self.settings.leaves {
            self.draw_leaves(&mut quads, sc, view_h); // leaves first: the bottom layer
        }
        let mut pagodas_done = false;
        let mut plants_done = !self.settings.plants;
        for (si, s) in assets.sprites.iter().enumerate() {
            if !pagodas_done && s.class >= CLASS_BROWN {
                pagodas_done = true;
                self.draw_pagodas(&mut quads, sc, view_h); // over the green, under the brown
            }
            if !plants_done && s.class >= CLASS_DARK {
                plants_done = true;
                self.draw_plants(&mut quads, sc, view_h); // over green and brown, under the trees
            }
            let (dx, dy) = self.drift_sprite(s);
            let k = self.sprite_k(s);
            // Draw every repeat of the shape that lands on screen.
            let mut yy = wrap(s.y - off + dy, th) - th;
            while yy < view_h {
                if yy + (s.h as f64) >= 0.0 {
                    let x0 = s.x + dx + s.w as f64 / 2.0 * (1.0 - k);
                    let y0 = yy + s.h as f64 / 2.0 * (1.0 - k);
                    let base = Affine::translate(x0 * sc, y0 * sc).then(Affine::scale(k * sc, k * sc));
                    let repeat = crate::rng::js_round((yy - s.y + self.scrolled() - dy) / th) as i64;
                    let transform = if s.id == DRAGON && placement::dragon_flipped(repeat) {
                        // Mirror the dragon across its own long axis, through its middle.
                        let (s2, c2) = (2.0 * DRAGON_AXIS).sin_cos();
                        base.then(Affine::translate(DRAGON_CX, DRAGON_CY))
                            .then(Affine { a: c2, b: s2, c: s2, d: -c2, e: 0.0, f: 0.0 })
                            .then(Affine::translate(-DRAGON_CX, -DRAGON_CY))
                    } else {
                        base
                    };
                    quads.push(sprite_quad(s, transform));
                }
                yy += th;
            }
            let _ = si;
        }
        self.ensure_image(ImageKey::Atlas);
        DrawList { width, height, clear: self.palette[0].0, quads }
    }

    fn draw_leaves(&mut self, quads: &mut Vec<Quad>, sc: f64, view_h: f64) {
        let assets = self.assets.clone();
        let th = assets.print_h;
        for n in self.repeats_on(view_h) {
            let Some(l) = self.placement.leaf(n, assets.leaf_meta.len()) else { continue };
            let (dx, dy) = self.drift_at(l.cx, l.cy, false, false);
            let yy = (l.cy - l.r) + n as f64 * th - self.scrolled() + dy;
            if yy + 2.0 * l.r < 0.0 || yy > view_h {
                continue;
            }
            let col = self.colour_of(&format!("l{n}"), self.palette[l.class as usize]);
            let key = ImageKey::Leaves(col.0);
            self.ensure_image(key);
            let m = assets.leaf_meta[l.k];
            let (lw, lh) = (m.w as f64, m.h as f64);
            let f = 2.0 * l.r / lw.max(lh) * sc;
            let transform = Affine::translate((l.cx + dx) * sc, (yy + l.r) * sc)
                .then(Affine::rotate(l.a))
                .then(Affine::scale(f * l.flip, f))
                .then(Affine::translate(-lw / 2.0, -lh / 2.0));
            quads.push(Quad { image: key, src: [m.ax as f64, 0.0, lw, lh], transform });
        }
    }

    fn draw_pagodas(&mut self, quads: &mut Vec<Quad>, sc: f64, view_h: f64) {
        let assets = self.assets.clone();
        let th = assets.print_h;
        for n in self.repeats_on(view_h + 400.0) {
            let Some(pick) = self.placement.pagoda(n) else { continue };
            let g = self.placement.pagoda_spots[pick.spot].clone();
            let (dx, dy) = self.drift_sprite(&assets.sprites[g.host]);
            let yy = g.y + n as f64 * th - self.scrolled() + dy;
            if yy < -50.0 || yy > view_h + g.h {
                continue;
            }
            let k = 1.0 + self.swell(); // the pagoda swells like a cloud
            let col = self.colour_of(&format!("g{n}"), self.palette[1]);
            let key = ImageKey::Pagoda(g.model as u8, col.0);
            self.ensure_image(key);
            let m = &assets.pagodas[g.model];
            let transform = Affine::translate((g.x + dx) * sc, yy * sc)
                .then(Affine::rotate(g.a))
                .then(Affine::scale(g.scale * k * sc, g.scale * k * sc))
                .then(Affine::translate(-m.bx, -m.by));
            quads.push(Quad { image: key, src: [0.0, 0.0, m.w as f64, m.h as f64], transform });
        }
    }

    fn draw_plants(&mut self, quads: &mut Vec<Quad>, sc: f64, view_h: f64) {
        let assets = self.assets.clone();
        let th = assets.print_h;
        for n in self.repeats_on(view_h + 500.0) {
            let Some(pick) = self.placement.plant(n) else { continue };
            let p = self.placement.plant_spots[pick.spot].clone();
            let host = &assets.sprites[p.host];
            let (dx, dy) = self.drift_sprite(host);
            let yy = p.by + n as f64 * th - self.scrolled() + dy;
            if yy < 0.0 || yy > view_h + p.h {
                continue;
            }
            let key_name = format!("p{n}");
            let col = if self.recolours.contains_key(&key_name) { Some(self.colour_of(&key_name, Rgb::default()).0) } else { None };
            let key = ImageKey::Plants(col);
            self.ensure_image(key);
            let m = assets.plant_meta[p.k];
            let (pw, ph) = (m.w as f64, m.h as f64);
            let f = p.h / ph * sc;
            let m0 = p.stalks[0][0];
            let transform = Affine::translate((p.bx + dx) * sc, yy * sc)
                .then(Affine::rotate(p.a + self.sway(pick.phase)))
                .then(Affine::scale(f * p.flip, f))
                .then(Affine::translate(-m0.0 * pw, -m0.1 * ph));
            quads.push(Quad { image: key, src: [m.ax as f64, 0.0, pw, ph], transform });
            // The plant's own dirt cloud goes back over its roots.
            let k = self.sprite_k(host);
            let x0 = host.x + dx + host.w as f64 / 2.0 * (1.0 - k);
            let y0 = host.y + n as f64 * th - self.scrolled() + dy + host.h as f64 / 2.0 * (1.0 - k);
            quads.push(sprite_quad(host, Affine::translate(x0 * sc, y0 * sc).then(Affine::scale(k * sc, k * sc))));
        }
    }

    // --------------------------------------------------------------- recolour

    /// What is under the screen point (`px`, `py`) on a screen `width` pixels wide?
    /// (The demo's `hitTest`.) Dark shapes win over pagodas, then plants, then the
    /// green and brown clouds, then leaves - the same order the eye sees them.
    pub fn hit_test(&mut self, px: f64, py: f64, width: u32, height: u32) -> Option<Hit> {
        let assets = self.assets.clone();
        let (tw, th) = (assets.print_w, assets.print_h);
        let sc = width as f64 / tw;
        let (x, y) = (px / sc, py / sc);
        let view_h = height as f64 / sc;
        let off = wrap(self.scrolled(), th);

        // Is (x, y) on any repeat of sprite `s`?
        let on_sprite = |scene: &Scene, s: &Sprite| -> bool {
            let (dx, dy) = scene.drift_sprite(s);
            let k = scene.sprite_k(s);
            let base = wrap(s.y - off + dy, th);
            [base - th, base, base + th].iter().any(|&yy| {
                let x0 = s.x + dx + s.w as f64 / 2.0 * (1.0 - k);
                let y0 = yy + s.h as f64 / 2.0 * (1.0 - k);
                assets.sprite_on(s, ((x - x0) / k).floor() as i64, ((y - y0) / k).floor() as i64, 100)
            })
        };

        // Dark shapes, top-most first.
        let dark: Vec<usize> = (0..assets.sprites.len()).filter(|&i| assets.sprites[i].class >= CLASS_DARK).collect();
        for &i in dark.iter().rev() {
            let s = &assets.sprites[i];
            if on_sprite(self, s) {
                let name = if placement::is_tree(s) {
                    "Tree"
                } else if s.id == DRAGON {
                    "Dragon"
                } else {
                    "Dark shape"
                };
                return Some(Hit { key: format!("s{}", s.id), name, default_slot: Some(s.class as usize), target: HitTarget::Sprite(i) });
            }
        }
        // Pagodas.
        for n in self.repeats_on(view_h + 400.0) {
            let Some(pick) = self.placement.pagoda(n) else { continue };
            let g = &self.placement.pagoda_spots[pick.spot];
            let (dx, dy) = self.drift_sprite(&assets.sprites[g.host]);
            let ux = x - (g.x + dx);
            let uy = y - (g.y + n as f64 * th - self.scrolled() + dy);
            let (sn, c) = (-g.a).sin_cos();
            let m = &assets.pagodas[g.model];
            let u = ((ux * c - uy * sn) / g.scale + m.bx).floor() as i64;
            let v = ((ux * sn + uy * c) / g.scale + m.by).floor() as i64;
            if m.inside(u, v) && !dark.iter().any(|&i| on_sprite(self, &assets.sprites[i])) {
                return Some(Hit { key: format!("g{n}"), name: "Pagoda", default_slot: Some(1), target: HitTarget::Pagoda(n) });
            }
        }
        // Plants.
        if self.settings.plants {
            for n in self.repeats_on(view_h + 500.0) {
                let Some(pick) = self.placement.plant(n) else { continue };
                let p = &self.placement.plant_spots[pick.spot];
                let (dx, dy) = self.drift_sprite(&assets.sprites[p.host]);
                let m = assets.plant_meta[p.k];
                let (pw, ph) = (m.w as f64, m.h as f64);
                let f = p.h / ph;
                let a = p.a + self.sway(pick.phase);
                let m0 = p.stalks[0][0];
                let ux = x - (p.bx + dx);
                let uy = y - (p.by + n as f64 * th - self.scrolled() + dy);
                let (sn, c) = (-a).sin_cos();
                let lx = (ux * c - uy * sn) / f * p.flip + m0.0 * pw;
                let ly = (ux * sn + uy * c) / f + m0.1 * ph;
                if lx >= 0.0 && ly >= 0.0 && lx < pw && ly < ph && assets.plants.get(m.ax + lx as u32, ly as u32)[3] > 100 {
                    return Some(Hit { key: format!("p{n}"), name: "Plant", default_slot: None, target: HitTarget::Plant(n) });
                }
            }
        }
        // Green and brown clouds, top-most first.
        for i in (0..assets.sprites.len()).rev().filter(|&i| assets.sprites[i].class < CLASS_DARK) {
            let s = &assets.sprites[i];
            if on_sprite(self, s) {
                let name = if s.class == CLASS_BROWN { "Brown cloud" } else { "Green cloud" };
                return Some(Hit { key: format!("s{}", s.id), name, default_slot: Some(s.class as usize), target: HitTarget::Sprite(i) });
            }
        }
        // Leaves.
        if self.settings.leaves {
            for n in self.repeats_on(view_h) {
                let Some(l) = self.placement.leaf(n, assets.leaf_meta.len()) else { continue };
                let (dx, dy) = self.drift_at(l.cx, l.cy, false, false);
                let m = assets.leaf_meta[l.k];
                let (lw, lh) = (m.w as f64, m.h as f64);
                let f = 2.0 * l.r / lw.max(lh);
                let ux = x - (l.cx + dx);
                let uy = y - ((l.cy - l.r) + n as f64 * th - self.scrolled() + dy + l.r);
                let (sn, c) = (-l.a).sin_cos();
                let lx = (ux * c - uy * sn) / f * l.flip + lw / 2.0;
                let ly = (ux * sn + uy * c) / f + lh / 2.0;
                if lx >= 0.0 && ly >= 0.0 && lx < lw && ly < lh && assets.leaves.get(m.ax + lx as u32, ly as u32)[3] > 100 {
                    return Some(Hit {
                        key: format!("l{n}"),
                        name: "Leaf",
                        default_slot: Some(l.class as usize),
                        target: HitTarget::Leaf(n),
                    });
                }
            }
        }
        None
    }

    /// Screen rectangles `[x, y, w, h]` round the chosen element, for its dashed
    /// outline (the demo's `selBoxes`).
    pub fn selection_boxes(&mut self, hit: &Hit, width: u32) -> Vec<[f64; 4]> {
        let assets = self.assets.clone();
        let th = assets.print_h;
        let sc = width as f64 / assets.print_w;
        let off = wrap(self.scrolled(), th);
        let mut out = Vec::new();
        match hit.target {
            HitTarget::Sprite(i) => {
                let s = &assets.sprites[i];
                let (dx, dy) = self.drift_sprite(s);
                let k = self.sprite_k(s);
                let base = wrap(s.y - off + dy, th);
                for yy in [base - th, base, base + th] {
                    out.push([s.x + dx + s.w as f64 / 2.0 * (1.0 - k), yy + s.h as f64 / 2.0 * (1.0 - k), s.w as f64 * k, s.h as f64 * k]);
                }
            }
            HitTarget::Leaf(n) => {
                if let Some(l) = self.placement.leaf(n, assets.leaf_meta.len()) {
                    let (dx, dy) = self.drift_at(l.cx, l.cy, false, false);
                    out.push([l.cx + dx - l.r, (l.cy - l.r) + n as f64 * th - self.scrolled() + dy, 2.0 * l.r, 2.0 * l.r]);
                }
            }
            HitTarget::Pagoda(n) => {
                if let Some(pick) = self.placement.pagoda(n) {
                    let g = &self.placement.pagoda_spots[pick.spot];
                    let (dx, dy) = self.drift_sprite(&assets.sprites[g.host]);
                    let sh = n as f64 * th - self.scrolled() + dy;
                    let [x0, y0, x1, y1] = g.bbox;
                    out.push([x0 + dx, y0 + sh, x1 - x0, y1 - y0]);
                }
            }
            HitTarget::Plant(n) => {
                if let Some(pick) = self.placement.plant(n) {
                    let p = &self.placement.plant_spots[pick.spot];
                    let (dx, dy) = self.drift_sprite(&assets.sprites[p.host]);
                    let m = assets.plant_meta[p.k];
                    let (pw, ph) = (m.w as f64, m.h as f64);
                    let f = p.h / ph;
                    let a = p.a + self.sway(pick.phase);
                    let m0 = p.stalks[0][0];
                    let (sn, c) = a.sin_cos();
                    let yy = p.by + n as f64 * th - self.scrolled() + dy;
                    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
                    for (u, v) in [(0.0, 0.0), (pw, 0.0), (0.0, ph), (pw, ph)] {
                        let lx = (u - m0.0 * pw) * f * p.flip;
                        let ly = (v - m0.1 * ph) * f;
                        let (px, py) = (p.bx + dx + lx * c - ly * sn, yy + lx * sn + ly * c);
                        b = [b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)];
                    }
                    out.push([b[0], b[1], b[2] - b[0], b[3] - b[1]]);
                }
            }
        }
        out.into_iter().map(|[x, y, w, h]| [x * sc, y * sc, w * sc, h * sc]).collect()
    }
}

/// The quad for one sprite: its rectangle in the atlas, placed by `transform`.
fn sprite_quad(s: &Sprite, transform: Affine) -> Quad {
    Quad { image: ImageKey::Atlas, src: [s.ax as f64, s.ay as f64, s.w as f64, s.h as f64], transform }
}

/// The nine shades of each palette colour, for the recolour panel:
/// `shade_grid(p)[slot][j]`.
pub fn shade_grid(palette: &[Rgb; 4]) -> [[Rgb; 9]; 4] {
    std::array::from_fn(|slot| std::array::from_fn(|j| palette[slot].shade(SHADES[j])))
}
