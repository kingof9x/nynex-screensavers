//! Where the extra elements go: cannabis plants, cannabis leaves and pagodas.
//!
//! The woodland print repeats forever as it scrolls up. Each repeat is numbered
//! `n` (repeat 0, 1, 2, ... and negative numbers above the start). Every repeat
//! gets **one plant, one leaf and one pagoda**, each in a different place.
//!
//! This happens in two stages, exactly like the demo:
//!
//! 1. **Once, at start-up** ([`Placement::new`], the demo's `placePlants`):
//!    look at every brown cloud and work out *every* spot where a plant or a
//!    pagoda could grow without breaking the rules (a plant's stem never crosses a
//!    dark cloud, a pagoda's top roofs stand in the open, ...). These are the
//!    "candidates".
//! 2. **Per repeat, when it first comes on screen** ([`Placement::plant`],
//!    [`Placement::leaf`], [`Placement::pagoda`], the demo's `plantOf`, `leafOf`
//!    and `pagodaOf`): pick one candidate using a random generator seeded with
//!    `n`, skipping any that would touch the trees, the mountain or the dragon in
//!    that repeat. The answer is remembered so the repeat never changes.
//!
//! Numbers like `0.07` or `12` below are copied from the demo; they are the
//! artist's tuning, not anything magic.

use crate::assets::{Assets, Sprite, CLASS_BROWN, CLASS_DARK};
use crate::rng::{js_round, wrap, Mulberry32, ParkMiller};
use std::collections::HashMap;

/// The dragon is shape number 1 (the big dark shape it is part of).
pub const DRAGON: usize = 1;
/// The four bonsai trees (every other dark shape is a cloud).
pub const TREES: [usize; 4] = [26, 35, 39, 41];
/// The mountain (Fuji's slopes and outline): it never reacts to the music.
pub const MOUNTAIN: [usize; 4] = [25, 50, 52, 62];

/// The dragon's long axis (radians) and middle, in its own pixels. It is mirrored
/// across this axis in the repeats where it faces the other way.
pub const DRAGON_AXIS: f64 = -0.895;
pub const DRAGON_CX: f64 = 321.0;
pub const DRAGON_CY: f64 = 506.0;

/// Stalk width at the base, as a fraction of plant height (the demo's `PSW`;
/// kept for reference - the stalks are part of the plant pictures now).
pub const PLANT_STALK_WIDTH: [f64; 4] = [0.05, 0.05, 0.032, 0.032];

/// Does a dark shape count as a bonsai tree?
pub fn is_tree(s: &Sprite) -> bool {
    s.class == CLASS_DARK && TREES.contains(&s.id)
}

/// Does the dragon face the other way in repeat `n`? (About 45% of repeats.)
pub fn dragon_flipped(n: i64) -> bool {
    Mulberry32::new(n as f64 * 92821.0 + 17.0).next_f64() < 0.45
}

/// Which pagoda model repeat `n` shows: shuffled in threes, and never the same as
/// the repeat before (the demo's `pagModel`).
pub fn pagoda_model(n: i64) -> usize {
    const PERMS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let pick = |m: i64| {
        // `div_euclid` is division that rounds down, like Math.floor(m / 3).
        let r = Mulberry32::new((m.div_euclid(3) * 7919 + 5) as f64).next_f64();
        PERMS[(r * 6.0).floor() as usize][m.rem_euclid(3) as usize]
    };
    let k = pick(n);
    if k == pick(n - 1) {
        (k + 1) % 3
    } else {
        k
    }
}

/// A coarse yes/no map of the print, 8 x 8 print pixels per cell. Used for quick
/// "is anything here?" questions.
#[derive(Clone)]
pub struct Grid {
    pub cell: f64,
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<u8>,
}

impl Grid {
    fn new(print_w: f64, print_h: f64) -> Grid {
        let cell = 8.0;
        let cols = (print_w / cell).ceil() as usize;
        let rows = (print_h / cell).ceil() as usize;
        Grid { cell, cols, rows, cells: vec![0; cols * rows] }
    }

    /// Mark the cell under print point (px, py). y wraps around the print height.
    fn mark(&mut self, px: f64, py: f64, print_w: f64, print_h: f64) {
        if px < 0.0 || px >= print_w {
            return;
        }
        let yy = wrap(py, print_h);
        let i = (yy / self.cell).floor() as usize * self.cols + (px / self.cell).floor() as usize;
        self.cells[i] = 1;
    }

    /// Is the cell under (x, y) marked? (Caller checks x is inside the print.)
    fn at(&self, x: f64, y: f64, print_h: f64) -> bool {
        let yy = wrap(y, print_h);
        self.cells[(yy / self.cell).floor() as usize * self.cols + (x / self.cell).floor() as usize] != 0
    }

    /// Grow every marked area by 3 cells (24 print pixels), as a safety margin for
    /// the drift. Rows wrap around (the print repeats top to bottom); columns do not.
    fn dilate(&self) -> Grid {
        let mut b = self.clone();
        for _ in 0..3 {
            let mut c = b.clone();
            for j in 0..b.rows {
                for i in 0..b.cols {
                    if b.cells[j * b.cols + i] == 0 {
                        continue;
                    }
                    for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                        let ii = i as i64 + di;
                        let jj = (j as i64 + dj).rem_euclid(b.rows as i64) as usize;
                        if ii >= 0 && (ii as usize) < b.cols {
                            c.cells[jj * b.cols + ii as usize] = 1;
                        }
                    }
                }
            }
            b = c;
        }
        b
    }
}

/// One place a plant could grow (a demo `PCAND` entry).
#[derive(Clone, Debug)]
pub struct PlantSpot {
    /// Index into `Assets::sprites` of the brown cloud it grows from.
    pub host: usize,
    /// Which of the four plant pictures.
    pub k: usize,
    /// Height in print pixels.
    pub h: f64,
    /// Where its stem meets the cloud (print pixels).
    pub bx: f64,
    pub by: f64,
    /// Lean angle (radians) and mirror (+1 or -1).
    pub a: f64,
    pub flip: f64,
    /// Its stalks with a little random wobble (fractions of the picture).
    pub stalks: Vec<Vec<(f64, f64)>>,
    /// Points covering the picture (print pixels), to test what it would touch.
    pub footprint: Vec<(f64, f64)>,
    /// The box round the picture's four corners `[x0, y0, x1, y1]` (the demo's `plantBox`).
    pub corner_box: [f64; 4],
}

/// The plant chosen for one repeat.
#[derive(Clone, Debug)]
pub struct PlantPick {
    /// Which candidate (index into `Placement::plant_spots`).
    pub spot: usize,
    pub n: i64,
    /// Sway phase, so plants don't all sway in step.
    pub phase: f64,
    /// Bounding box `[x0, y0, x1, y1]` in print pixels (repeat-relative).
    pub bbox: [f64; 4],
}

/// One place a pagoda could stand (a demo `PGCAND` entry).
#[derive(Clone, Debug)]
pub struct PagodaSpot {
    pub host: usize,
    /// Model 0 = traced from the print, 1 = Japanese five-storey, 2 = silhouette.
    pub model: usize,
    /// Where its foot stands (print pixels).
    pub x: f64,
    pub y: f64,
    /// Height in print pixels, and the scale from model pixels.
    pub h: f64,
    pub scale: f64,
    /// Lean angle (radians).
    pub a: f64,
    /// Points covering the pagoda (print pixels), and the box round them.
    pub footprint: Vec<(f64, f64)>,
    pub bbox: [f64; 4],
}

/// The pagoda chosen for one repeat.
#[derive(Clone, Debug)]
pub struct PagodaPick {
    pub spot: usize,
    pub n: i64,
}

/// The leaf chosen for one repeat.
#[derive(Clone, Debug)]
pub struct LeafPick {
    pub n: i64,
    /// Which of the seven leaf pictures.
    pub k: usize,
    /// Which palette colour it takes by default (1 green, 2 brown, 3 dark).
    pub class: u8,
    /// Radius and middle (print pixels, repeat-relative).
    pub r: f64,
    pub cx: f64,
    pub cy: f64,
    /// Turn (radians) and mirror (+1 / -1).
    pub a: f64,
    pub flip: f64,
}

/// All the placement data: candidates (made once) and per-repeat picks (made on
/// demand and remembered).
pub struct Placement {
    pub print_w: f64,
    pub print_h: f64,
    pub plant_spots: Vec<PlantSpot>,
    pub pagoda_spots: Vec<PagodaSpot>,
    /// "Something is drawn here" map of the whole print (the demo's `COV`).
    coverage: Grid,
    /// Keep-out maps: trees, mountain, dragon facing each way (the demo's `KO`).
    ko_tree: Grid,
    ko_mountain: Grid,
    ko_dragon: [Grid; 2],
    // Remembered answers. `HashMap<i64, Option<..>>`: repeat number -> the pick,
    // or `None` if nothing fitted in that repeat.
    plants: HashMap<i64, Option<PlantPick>>,
    leaves: HashMap<i64, Option<LeafPick>>,
    pagodas: HashMap<i64, Option<PagodaPick>>,
}

impl Placement {
    /// Work out every candidate spot (the demo's `placePlants`, `buildCov`, `buildKO`).
    pub fn new(assets: &Assets) -> Placement {
        let tw = assets.print_w;
        let th = assets.print_h;
        let sprites = &assets.sprites;
        let mut rnd = ParkMiller::new(11);
        // `on(s, x, y)`: is shape `s` there? (threshold 128, as in placePlants)
        let on = |s: &Sprite, x: f64, y: f64| x.fract() == 0.0 && y.fract() == 0.0 && assets.sprite_on(s, x as i64, y as i64, 128);

        // --- Brown clouds that a bonsai tree grows out of -------------------------
        let browns: Vec<usize> = (0..sprites.len()).filter(|&i| sprites[i].class == CLASS_BROWN).collect();
        let mut hosts_with_tree = vec![false; sprites.len()];
        for tr in sprites.iter().filter(|s| is_tree(s)) {
            for y in (0..tr.h).step_by(4) {
                for x in (0..tr.w).step_by(4) {
                    if !on(tr, x as f64, y as f64) {
                        continue;
                    }
                    let px = tr.x + x as f64;
                    let py = tr.y + y as f64;
                    for &b in &browns {
                        let bs = &sprites[b];
                        if !hosts_with_tree[b] && on(bs, px - bs.x, py - bs.y) {
                            hosts_with_tree[b] = true;
                        }
                    }
                }
            }
        }
        // Big brown clouds without a tree: plants may grow from these.
        let mut big: Vec<usize> = browns.iter().copied().filter(|&b| !hosts_with_tree[b] && sprites[b].w * sprites[b].h > 15000).collect();
        big.sort_by(|&a, &b| (sprites[b].w * sprites[b].h).cmp(&(sprites[a].w * sprites[a].h)));

        // --- "Is this point on a dark cloud?" (with a 12 px margin) --------------
        let darks: Vec<&Sprite> = sprites.iter().filter(|s| s.class == CLASS_DARK).collect();
        const MARGIN: f64 = 12.0;
        let in_dark = |x: f64, y: f64| -> bool {
            for yy in [y, y - th, y + th] {
                for s in &darks {
                    if x < s.x - MARGIN || x > s.x + s.w as f64 + MARGIN || yy < s.y - MARGIN || yy > s.y + s.h as f64 + MARGIN {
                        continue;
                    }
                    for (ox, oy) in [(0.0, 0.0), (MARGIN, 0.0), (-MARGIN, 0.0), (0.0, MARGIN), (0.0, -MARGIN)] {
                        if on(s, js_round(x + ox - s.x), js_round(yy + oy - s.y)) {
                            return true;
                        }
                    }
                }
            }
            false
        };

        // --- Plant candidates -------------------------------------------------------
        let mut plant_spots = Vec::new();
        for &si in &big {
            let s = &sprites[si];
            for q in 0..32 {
                let col = (s.w as f64 * (0.02 + 0.03 * q as f64 + rnd.next_f64() * 0.015)).floor();
                // The top of the cloud in that column.
                let Some(top) = (0..s.h).find(|&y| on(s, col, y as f64)) else { continue };
                for k in 0..assets.plant_meta.len() {
                    for _ in 0..6 {
                        if let Some(p) = make_plant(assets, &mut rnd, si, col, top as f64, k, &in_dark) {
                            plant_spots.push(p);
                        }
                    }
                }
            }
        }

        // --- Coverage and keep-out maps ---------------------------------------------
        let mut coverage = Grid::new(tw, th);
        let mut tree = Grid::new(tw, th);
        let mut mountain = Grid::new(tw, th);
        let mut dragon = [Grid::new(tw, th), Grid::new(tw, th)];
        let (s2, c2) = (2.0 * DRAGON_AXIS).sin_cos();
        for s in sprites {
            let is_t = TREES.contains(&s.id);
            let is_m = MOUNTAIN.contains(&s.id);
            let is_d = s.id == DRAGON;
            for y in (0..s.h).step_by(3) {
                for x in (0..s.w).step_by(3) {
                    if !assets.sprite_on(s, x as i64, y as i64, 100) {
                        continue;
                    }
                    let (px, py) = (s.x + x as f64, s.y + y as f64);
                    coverage.mark(px, py, tw, th);
                    if is_t {
                        tree.mark(px, py, tw, th);
                    }
                    if is_m {
                        mountain.mark(px, py, tw, th);
                    }
                    if is_d {
                        dragon[0].mark(px, py, tw, th);
                        // Where this pixel lands when the dragon is mirrored.
                        let u = x as f64 - DRAGON_CX;
                        let v = y as f64 - DRAGON_CY;
                        dragon[1].mark(s.x + DRAGON_CX + c2 * u + s2 * v, s.y + DRAGON_CY + s2 * u - c2 * v, tw, th);
                    }
                }
            }
        }
        let [d0, d1] = dragon;
        let mut placement = Placement {
            print_w: tw,
            print_h: th,
            plant_spots,
            pagoda_spots: Vec::new(),
            coverage,
            ko_tree: tree.dilate(),
            ko_mountain: mountain.dilate(),
            ko_dragon: [d0.dilate(), d1.dilate()],
            plants: HashMap::new(),
            leaves: HashMap::new(),
            pagodas: HashMap::new(),
        };

        // --- Pagoda candidates ------------------------------------------------------
        // Rising out of the top of a brown cloud, leaning up and to the left, in open
        // background: nothing dark under it and hardly anything else.
        let mut pagoda_spots = Vec::new();
        for &si in browns.iter().filter(|&&b| sprites[b].w * sprites[b].h > 8000) {
            let s = &sprites[si];
            for q in 0..48 {
                let col = (s.w as f64 * (0.03 + 0.02 * q as f64 + rnd.next_f64() * 0.01)).floor();
                let Some(top) = (0..s.h).find(|&y| on(s, col, y as f64)) else { continue };
                for (mi, m) in assets.pagodas.iter().enumerate() {
                    for _ in 0..12 {
                        let h = 130.0 + rnd.next_f64() * 50.0;
                        let f = h / m.len;
                        let a = if m.base.is_some() { (rnd.next_f64() - 0.5) * 1.0 } else { (rnd.next_f64() - 0.5) * 0.24 };
                        let x = s.x + col;
                        let y = s.y + top as f64 + h * if m.base.is_some() { 0.1 } else { 0.06 };
                        let (sa, ca) = a.sin_cos();
                        let at = |u: f64, vv: f64| {
                            let lx = (u - m.bx) * f;
                            let ly = (vv - m.by) * f;
                            (x + lx * ca - ly * sa, y + lx * sa + ly * ca)
                        };
                        // A pick's whole base rests on its brown cloud.
                        if let Some([b0, b1]) = m.base {
                            let off = (0..=6).any(|j| {
                                let t = j as f64 / 6.0;
                                let (px, py) = at(b0.0 + (b1.0 - b0.0) * t, b0.1 + (b1.1 - b0.1) * t);
                                !on(s, js_round(px - s.x), js_round(py - s.y))
                            });
                            if off {
                                continue;
                            }
                        }
                        let mut fp = Vec::new();
                        let mut bad = false;
                        let mut cov = 0;
                        'rows: for vv in (2..m.h).step_by(10) {
                            for u in (2..m.w).step_by(10) {
                                if !m.inside(u as i64, vv as i64) {
                                    continue;
                                }
                                let (px, py) = at(u as f64, vv as f64);
                                let tt = m.along(u as f64, vv as f64);
                                fp.push((px, py));
                                if tt < 0.18 {
                                    continue; // the foot, inside its cloud
                                }
                                // The top roofs stand fully clear.
                                if px < 0.0 || px >= tw || in_dark(px, py) || (tt > 0.5 && tt < 0.85 && placement.covered(px, py)) {
                                    bad = true;
                                    break 'rows; // (the candidate is rejected either way)
                                }
                                if placement.covered(px, py)
                                    || placement.covered(px + 20.0, py)
                                    || placement.covered(px - 20.0, py)
                                    || placement.covered(px, py + 20.0)
                                    || placement.covered(px, py - 20.0)
                                {
                                    cov += 1;
                                }
                            }
                        }
                        if bad || cov as f64 > fp.len() as f64 * 0.14 {
                            continue;
                        }
                        pagoda_spots.push(PagodaSpot { host: si, model: mi, x, y, h, scale: f, a, bbox: bounds(&fp), footprint: fp });
                    }
                }
            }
        }
        placement.pagoda_spots = pagoda_spots;
        placement
    }

    /// Is anything drawn at print point (x, y)? Outside the print counts as yes.
    pub fn covered(&self, x: f64, y: f64) -> bool {
        if x < 0.0 || x >= self.print_w {
            return true;
        }
        self.coverage.at(x, y, self.print_h)
    }

    /// Is (x, y) too close to a tree, the mountain or the dragon (as it faces in
    /// repeat `n`)? The demo's `koAt`.
    fn keep_out(&self, x: f64, y: f64, n: i64) -> bool {
        if x < 0.0 || x >= self.print_w {
            return false;
        }
        let d = &self.ko_dragon[dragon_flipped(n) as usize];
        self.ko_tree.at(x, y, self.print_h) || self.ko_mountain.at(x, y, self.print_h) || d.at(x, y, self.print_h)
    }

    /// Do none of these points hit a keep-out area in repeat `n`? (The demo's `clearOf`.)
    fn clear_of(&self, fp: &[(f64, f64)], n: i64) -> bool {
        !fp.iter().any(|&(x, y)| self.keep_out(x, y, n + (y / self.print_h).floor() as i64))
    }

    /// The plant for repeat `n` (the demo's `plantOf`), or `None` if none fits.
    pub fn plant(&mut self, n: i64) -> Option<PlantPick> {
        if let Some(p) = self.plants.get(&n) {
            return p.clone();
        }
        let mut rnd = Mulberry32::new(n as f64 * 7919.0 + 104729.0);
        let k = n.rem_euclid(4) as usize; // next repeat, next model
        let ok: Vec<usize> = (0..self.plant_spots.len()).filter(|&i| self.clear_of(&self.plant_spots[i].footprint, n)).collect();
        let mut c: Vec<usize> = ok.iter().copied().filter(|&i| self.plant_spots[i].k == k).collect();
        if c.is_empty() {
            c = ok;
        }
        // Half the time, a cloud in the middle of the print, so plants cross the
        // middle of the screen too.
        let mid: Vec<usize> = c
            .iter()
            .copied()
            .filter(|&i| self.plant_spots[i].bx > self.print_w * 0.28 && self.plant_spots[i].bx < self.print_w * 0.72)
            .collect();
        if !mid.is_empty() && rnd.next_f64() < 0.5 {
            c = mid;
        }
        // A cloud picked evenly from every cloud that can grow this plant.
        let hosts = unique_in_order(c.iter().map(|&i| self.plant_spots[i].host));
        let pick_host = (rnd.next_f64() * hosts.len() as f64).floor() as usize;
        let host = hosts.get(pick_host).copied();
        c.retain(|&i| Some(self.plant_spots[i].host) == host);
        // The bigger plants that fit there.
        let tallest = c.iter().map(|&i| self.plant_spots[i].h).fold(f64::NEG_INFINITY, f64::max);
        c.retain(|&i| self.plant_spots[i].h >= tallest * 0.8);
        let pick = if c.is_empty() {
            None
        } else {
            let spot = c[(rnd.next_f64() * c.len() as f64).floor() as usize];
            let phase = rnd.next_f64() * 6.3;
            Some(PlantPick { spot, n, phase, bbox: self.plant_box(spot) })
        };
        self.plants.insert(n, pick.clone());
        pick
    }

    /// The box round a plant's picture (worked out once in `make_plant`).
    fn plant_box(&self, spot: usize) -> [f64; 4] {
        self.plant_spots[spot].corner_box
    }

    /// The pagoda for repeat `n` (the demo's `pagodaOf`).
    pub fn pagoda(&mut self, n: i64) -> Option<PagodaPick> {
        if let Some(p) = self.pagodas.get(&n) {
            return p.clone();
        }
        let mut rnd = Mulberry32::new(n as f64 * 65537.0 + 31337.0);
        const M: f64 = 40.0;
        // The plants of this repeat and its neighbours, to stay clear of.
        let near: Vec<([f64; 4], f64)> =
            [n - 1, n, n + 1].iter().filter_map(|&m| self.plant(m).map(|q| (q.bbox, (m - n) as f64 * self.print_h))).collect();
        let c: Vec<usize> = (0..self.pagoda_spots.len())
            .filter(|&i| {
                let g = &self.pagoda_spots[i];
                if !self.clear_of_pagoda(i, n) {
                    return false;
                }
                let [x0, y0, x1, y1] = g.bbox;
                !near.iter().any(|&([a0, b0, a1, b1], sh)| x0 < a1 + M && x1 > a0 - M && y0 < b1 + sh + M && y1 > b0 + sh - M)
            })
            .collect();
        let mi = pagoda_model(n);
        let cm: Vec<usize> = c.iter().copied().filter(|&i| self.pagoda_spots[i].model == mi).collect();
        let c2 = if cm.is_empty() { c } else { cm };
        let pick = if c2.is_empty() {
            None
        } else {
            let hosts = unique_in_order(c2.iter().map(|&i| self.pagoda_spots[i].host));
            let h = hosts[(rnd.next_f64() * hosts.len() as f64).floor() as usize];
            let cc: Vec<usize> = c2.into_iter().filter(|&i| self.pagoda_spots[i].host == h).collect();
            Some(PagodaPick { spot: cc[(rnd.next_f64() * cc.len() as f64).floor() as usize], n })
        };
        self.pagodas.insert(n, pick.clone());
        pick
    }

    fn clear_of_pagoda(&self, i: usize, n: i64) -> bool {
        self.clear_of(&self.pagoda_spots[i].footprint, n)
    }

    /// The leaf for repeat `n` (the demo's `leafOf`): half a repeat away from the
    /// plant, anywhere across, never touching a plant, pagoda, tree, mountain or the
    /// dragon, and mostly in open background.
    pub fn leaf(&mut self, n: i64, leaf_count: usize) -> Option<LeafPick> {
        if let Some(l) = self.leaves.get(&n) {
            return l.clone();
        }
        let mut rnd = Mulberry32::new(n as f64 * 104723.0 + 7907.0);
        let pl = self.plant(n);
        let (tw, th) = (self.print_w, self.print_h);
        const M: f64 = 50.0;
        // Boxes to avoid: plants of nearby repeats and pagodas of nearby repeats,
        // each with its shift (in print pixels) relative to repeat n.
        let plant_boxes: Vec<([f64; 4], f64)> =
            [n - 1, n, n + 1, n + 2].iter().filter_map(|&m| self.plant(m).map(|q| (q.bbox, (m - n) as f64 * th))).collect();
        let pagoda_boxes: Vec<([f64; 4], f64)> = [n - 1, n, n + 1]
            .iter()
            .filter_map(|&m| self.pagoda(m).map(|g| (self.pagoda_spots[g.spot].bbox, (m - n) as f64 * th)))
            .collect();
        let base_y = match &pl {
            Some(p) => self.plant_spots[p.spot].by,
            None => th / 2.0,
        };
        let mut out = None;
        for _ in 0..400 {
            let r = 55.0 + rnd.next_f64() * 30.0;
            let x = 60.0 + rnd.next_f64() * (tw - 120.0);
            let y = base_y + th * (0.5 + (rnd.next_f64() - 0.5) * 0.25);
            let near_box = |&([x0, y0, x1, y1], sh): &([f64; 4], f64)| {
                let cx2 = (x0 - M).max(x.min(x1 + M));
                let cy2 = (y0 + sh - M).max(y.min(y1 + sh + M));
                (x - cx2).hypot(y - cy2) < r
            };
            let mut hit = plant_boxes.iter().any(near_box) || pagoda_boxes.iter().any(near_box);
            for j in 0..9 {
                if hit {
                    break;
                }
                let aa = j as f64 * 0.785;
                let rr = if j == 0 { 0.0 } else { r + 20.0 };
                let py = y + aa.sin() * rr;
                if self.keep_out(x + aa.cos() * rr, py, n + (py / th).floor() as i64) {
                    hit = true;
                }
            }
            if !hit {
                let mut cv = 0;
                for j in 0..17 {
                    let aa = j as f64 * 0.785;
                    let rr = if j == 0 {
                        0.0
                    } else if j < 9 {
                        r * 0.5
                    } else {
                        r * 0.9
                    };
                    cv += self.covered(x + aa.cos() * rr, y + aa.sin() * rr) as i32;
                }
                if cv > 5 {
                    hit = true;
                }
            }
            if hit {
                continue;
            }
            let q = rnd.next_f64();
            let k = (rnd.next_f64() * leaf_count as f64).floor() as usize;
            let class = if q < 0.5 {
                1
            } else if q < 0.82 {
                2
            } else {
                3
            };
            let a = rnd.next_f64() * std::f64::consts::PI * 2.0;
            let flip = if rnd.next_f64() < 0.5 { -1.0 } else { 1.0 };
            out = Some(LeafPick { n, k, class, r, cx: x, cy: y, a, flip });
            break;
        }
        self.leaves.insert(n, out.clone());
        out
    }

    /// Forget every per-repeat pick (they will be picked again, identically).
    pub fn clear_picks(&mut self) {
        self.plants.clear();
        self.leaves.clear();
        self.pagodas.clear();
    }
}

/// `[x0, y0, x1, y1]`: the smallest box holding all the points.
fn bounds(points: &[(f64, f64)]) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for &(x, y) in points {
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    b
}

/// Keep the first copy of each item, in the order they first appear (like
/// JavaScript's `[...new Set(list)]`).
fn unique_in_order(items: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut seen = Vec::new();
    for i in items {
        if !seen.contains(&i) {
            seen.push(i);
        }
    }
    seen
}

/// Try one plant on cloud `host` at column `col` (the demo's `make`). Returns
/// `None` if its stem would cross a dark cloud. Always uses the same number of
/// random numbers, success or not, so later candidates match the demo.
fn make_plant(
    assets: &Assets,
    rnd: &mut ParkMiller,
    host: usize,
    col: f64,
    top: f64,
    k: usize,
    in_dark: &dyn Fn(f64, f64) -> bool,
) -> Option<PlantSpot> {
    let s = &assets.sprites[host];
    let meta = assets.plant_meta[k];
    let (pw, ph) = (meta.w as f64, meta.h as f64);
    let main = &assets.plant_stalks[k][0];
    let h = 150.0 + rnd.next_f64() * 250.0;
    let flip = if rnd.next_f64() < 0.5 { -1.0 } else { 1.0 };
    let (first, last) = (main[0], main[main.len() - 1]);
    let vx = (last.0 - first.0) * pw * flip;
    let vy = (last.1 - first.1) * ph;
    let a = -0.7 + (rnd.next_f64() - 0.5) * 0.6 - vx.atan2(-vy);
    // Wobble every stalk point except the base of the main stalk and the tips of
    // the main stalk... exactly the demo's condition `i&&i<l.length-1||j&&i`.
    let stalks: Vec<Vec<(f64, f64)>> = assets.plant_stalks[k]
        .iter()
        .enumerate()
        .map(|(j, line)| {
            line.iter()
                .enumerate()
                .map(|(i, &(x, y))| {
                    if (i != 0 && i < line.len() - 1) || (j != 0 && i != 0) {
                        let nx = x + (rnd.next_f64() - 0.5) * 0.03;
                        let ny = y + (rnd.next_f64() - 0.5) * 0.02;
                        (nx, ny)
                    } else {
                        (x, y)
                    }
                })
                .collect()
        })
        .collect();
    let bx = s.x + col;
    let by = s.y + top + h * 0.07;
    let _phase = rnd.next_f64() * 6.3; // the demo picks a phase here too (later replaced)
    let _wf = 0.8 + rnd.next_f64() * 0.5; // and a sway factor it no longer uses

    // Walk along every stalk; give up if any point is on a dark cloud.
    let f = h / ph;
    let (sa, ca) = a.sin_cos();
    let m0 = stalks[0][0];
    for line in &stalks {
        for i in 1..line.len() {
            let mut u = 0.0;
            while u <= 1.0 {
                let lx = ((line[i - 1].0 + (line[i].0 - line[i - 1].0) * u) - m0.0) * pw * f * flip;
                let ly = ((line[i - 1].1 + (line[i].1 - line[i - 1].1) * u) - m0.1) * ph * f;
                if in_dark(bx + lx * ca - ly * sa, by + lx * sa + ly * ca) {
                    return None;
                }
                u += 0.1; // (adds up exactly like the demo's loop, including rounding)
            }
        }
    }

    // Points covering the plant picture, every 12 pixels.
    let mut footprint = Vec::new();
    let mut v = 0;
    while (v as f64) < ph {
        let mut u = 0;
        while (u as f64) < pw {
            if assets.plants.get(meta.ax + u, v)[3] > 100 {
                let lx = (u as f64 - m0.0 * pw) * f * flip;
                let ly = (v as f64 - m0.1 * ph) * f;
                footprint.push((bx + lx * ca - ly * sa, by + lx * sa + ly * ca));
            }
            u += 12;
        }
        v += 12;
    }

    // The picture's four corners, boxed (the demo's `plantBox`).
    let corners: Vec<(f64, f64)> = [(0.0, 0.0), (pw, 0.0), (0.0, ph), (pw, ph)]
        .iter()
        .map(|&(u, v)| {
            let lx = (u - m0.0 * pw) * f * flip;
            let ly = (v - m0.1 * ph) * f;
            (bx + lx * ca - ly * sa, by + lx * sa + ly * ca)
        })
        .collect();

    Some(PlantSpot { host, k, h, bx, by, a, flip, stalks, footprint, corner_box: bounds(&corners) })
}
