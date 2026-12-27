//! The running show: which picture is up in which look, when to change, and the
//! crossfade between one and the next.

use crate::looks::Look;
use crate::media::{items, Item, Media, Picture};
use crate::music::{Heard, Motion, Mover};
use crate::settings::Settings;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// A tiny random number maker: the same seed always gives the same show.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        // (splitmix64)
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }
}

/// Goes round a list: in order, or shuffled so everything is seen before a repeat.
#[derive(Default)]
struct Round {
    left: Vec<usize>,
    last: Option<usize>,
    of: usize,
}

impl Round {
    fn next(&mut self, n: usize, shuffle: bool, dice: &mut Dice) -> usize {
        if n <= 1 {
            return 0;
        }
        let i = if shuffle {
            if self.of != n || self.left.is_empty() {
                (self.of, self.left) = (n, (0..n).collect());
            }
            let mut at = dice.roll(self.left.len());
            if Some(self.left[at]) == self.last {
                // Not the same one twice running, where a new round begins.
                at = (at + 1) % self.left.len();
            }
            self.left.swap_remove(at)
        } else {
            self.last.map_or(0, |l| (l + 1) % n)
        };
        self.last = Some(i);
        i
    }
}

/// One picture in one look.
pub struct Layer {
    /// Different for every layer, so the drawing code can keep its textures apart.
    pub id: u64,
    pub look: &'static Look,
    pub media: Media,
    age: f64,
}

impl Layer {
    fn new(item: Item, look: &'static Look) -> Layer {
        static IDS: AtomicU64 = AtomicU64::new(1);
        Layer { id: IDS.fetch_add(1, Ordering::Relaxed), look, media: Media::open(item), age: 0.0 }
    }
    fn ready(&self) -> bool {
        self.media.picture().is_some()
    }
}

/// What to draw this frame: one of these, or two during a crossfade (the second on top).
pub struct Shot {
    pub layer: u64,
    pub look: &'static Look,
    pub picture: Arc<Picture>,
    pub knobs: [f32; 4],
    pub fade: f32,
    /// Seconds this layer has been up.
    pub age: f64,
}

pub struct Show {
    settings: Settings,
    dice: Dice,
    pictures: Round,
    looks: Round,
    now: Option<Layer>,
    /// The next one: being read, then fading in.
    next: Option<Layer>,
    /// How far the crossfade is, 0..1.
    fade: f32,
    /// The settings window can hold one picture or one look.
    held_item: Option<Item>,
    held_look: Option<&'static Look>,
    hurry: bool,
    problem: Option<String>,
    mover: Mover,
    /// Steps of 1/60 second for the simulations.
    pub steps: u64,
    step_time: f64,
}

impl Show {
    pub fn new(settings: Settings, seed: u64) -> Show {
        let mut dice = Dice(seed);
        let mover = Mover::new(dice.roll(3000) as f64);
        Show {
            dice,
            pictures: Round::default(),
            looks: Round::default(),
            now: None,
            next: None,
            fade: 0.0,
            held_item: None,
            held_look: None,
            hurry: false,
            problem: None,
            mover,
            steps: 0,
            step_time: 0.0,
            settings,
        }
    }

    pub fn motion(&self) -> &Motion {
        &self.mover.now
    }

    pub fn set_settings(&mut self, s: &Settings) {
        self.settings = s.clone();
    }

    /// Change now.
    pub fn skip(&mut self) {
        self.hurry = true;
    }

    /// Keep to this picture and/or this look, until told otherwise (settings preview).
    pub fn hold(&mut self, item: Option<Item>, look: Option<&'static Look>) {
        self.held_item = item;
        self.held_look = look;
        if self.held_item.is_some() || self.held_look.is_some() {
            self.hurry = true;
        }
    }

    pub fn held_look(&self) -> Option<&'static Look> {
        self.held_look
    }
    pub fn held_item(&self) -> Option<&Item> {
        self.held_item.as_ref()
    }

    /// The layer on its way in, or the one that's up.
    pub fn current(&self) -> Option<&Layer> {
        self.next.as_ref().filter(|n| n.ready()).or(self.now.as_ref())
    }

    /// Hold the look that's up, without changing anything.
    pub fn keep(&mut self) {
        self.held_look = self.current().map(|l| l.look);
    }

    /// Why a picture couldn't be shown, once.
    pub fn take_problem(&mut self) -> Option<String> {
        self.problem.take()
    }

    /// Choose the next picture and look.
    fn pick(&mut self, holding: bool) -> Layer {
        // (a held look keeps the picture that's up, so the two can be compared)
        let same = if holding { self.now.as_ref().map(|l| l.media.item.clone()) } else { None };
        let item = self.held_item.clone().or(same).unwrap_or_else(|| {
            let all = items(&self.settings);
            all[self.pictures.next(all.len(), self.settings.shuffle, &mut self.dice)].clone()
        });
        let look = self.held_look.unwrap_or_else(|| {
            let all = self.settings.looks();
            all[self.looks.next(all.len(), self.settings.shuffle, &mut self.dice)]
        });
        Layer::new(item, look)
    }

    /// `dt` seconds on.
    pub fn advance(&mut self, dt: f64, heard: Option<&Heard>) {
        let dt = dt.clamp(0.0, 0.25);
        self.mover.tick(dt, &self.settings, heard);
        self.step_time += dt;
        while self.step_time >= 1.0 / 60.0 {
            self.step_time -= 1.0 / 60.0;
            self.steps += 1;
        }
        for l in self.now.iter_mut().chain(&mut self.next) {
            l.media.tick(dt);
            if l.ready() {
                l.age += dt;
            }
        }

        let due = self.now.as_ref().is_none_or(|l| l.age >= self.settings.seconds as f64);
        let holding = self.held_item.is_some() || self.held_look.is_some();
        if self.hurry || (due && !holding && self.next.is_none()) {
            // (a change asked for in the middle of a fade: finish that one first)
            if self.next.as_ref().is_some_and(|n| n.ready()) {
                self.now = self.next.take();
            }
            self.hurry = false;
            self.fade = 0.0;
            self.next = Some(self.pick(holding && self.held_look.is_some()));
        }

        let Some(next) = &self.next else { return };
        if let (false, Some(e)) = (next.ready(), &next.media.error) {
            // Couldn't be read: leave it out of this run, and try another.
            let problem = format!("{}: {e}", next.media.item.name());
            crate::live::control::log("media.log", &problem);
            self.problem = Some(problem);
            if let Item::File(p) = &next.media.item {
                if !self.settings.hidden.contains(p) {
                    self.settings.hidden.push(p.clone());
                }
            }
            self.held_item = None;
            self.next = Some(self.pick(false));
        } else if next.ready() {
            let secs = if self.now.is_none() || self.settings.fade <= 0.0 {
                0.0
            } else if holding {
                0.4
            } else {
                self.settings.fade
            };
            self.fade = if secs == 0.0 { 1.0 } else { self.fade + dt as f32 / secs };
            if self.fade >= 1.0 {
                self.now = self.next.take();
                self.fade = 0.0;
            }
        }
    }

    pub fn shots(&self) -> Vec<Shot> {
        let shot = |l: &Layer, fade: f32| {
            Some(Shot {
                layer: l.id,
                look: l.look,
                picture: l.media.picture()?.clone(),
                knobs: self.settings.knobs_of(l.look),
                fade,
                age: l.age,
            })
        };
        // An even ease in and out.
        let f = self.fade;
        let eased = f * f * (3.0 - 2.0 * f);
        let now = self.now.as_ref().and_then(|l| shot(l, 1.0));
        now.into_iter().chain(self.next.as_ref().and_then(|l| shot(l, eased))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(show: &mut Show, secs: f64) {
        for _ in 0..(secs * 60.0) as usize {
            show.advance(1.0 / 60.0, None);
            if show.next.as_ref().is_some_and(|n| !n.ready() && n.media.error.is_none()) {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    #[test]
    fn a_shuffled_round_shows_everything_once() {
        let (mut r, mut d) = (Round::default(), Dice(7));
        let mut last = None;
        for _ in 0..20 {
            let mut seen: Vec<usize> = (0..5).map(|_| r.next(5, true, &mut d)).collect();
            assert_ne!(last, Some(seen[0]), "the same one twice running");
            last = seen.last().copied();
            seen.sort();
            assert_eq!(seen, [0, 1, 2, 3, 4]);
        }
        let mut r = Round::default();
        assert_eq!((0..4).map(|_| r.next(3, false, &mut d)).collect::<Vec<_>>(), [0, 1, 2, 0]);
    }

    #[test]
    fn neighbouring_monitors_get_different_shows() {
        // Each monitor's seed is one more than the last one's.
        let s = Settings::default();
        let first = |seed| {
            let mut show = Show::new(s.clone(), seed);
            let l = show.pick(false);
            (l.media.item.name(), l.look.key)
        };
        let same = (0..100).filter(|&n| first(n) == first(n + 1)).count();
        assert!(same < 10, "{same} of 100 opened alike");
    }

    #[test]
    fn it_changes_with_a_crossfade_and_skips_what_it_cannot_read() {
        let dir = std::env::temp_dir().join(format!("rusty-media-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a bad.png"), b"nope").unwrap();
        for (n, v) in [("b.png", 50), ("c.png", 200)] {
            image::RgbaImage::from_pixel(8, 8, image::Rgba([v, v, v, 255])).save(dir.join(n)).unwrap();
        }
        let s = Settings { folders: vec![dir.clone()], seconds: 3.0, fade: 1.0, shuffle: false, ..Default::default() };
        let mut show = Show::new(s, 1);
        // (our own media folder may hold files on a real computer; only look at ours)
        let mut names = vec![];
        let mut fades = 0;
        for _ in 0..8 {
            run(&mut show, 1.0);
            if show.shots().len() == 2 {
                fades += 1;
            }
            if let Some(l) = &show.now {
                names.push(l.media.item.name());
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(names.contains(&"b.png".into()) && names.contains(&"c.png".into()), "{names:?}");
        assert!(!names.contains(&"a bad.png".into()));
        assert!(fades > 0);
    }
}
