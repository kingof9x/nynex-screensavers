//! What the pictures move to.
//!
//! [`Analyser`] runs beside the sound input. Every 512 samples it splits the sound
//! into 64 bands of pitch (a "Fourier transform") and looks for sudden rises: in the
//! lowest bands that is a kick drum, in the middle a clap, at the top a hi-hat.
//!
//! [`Mover`] runs beside the drawing. It turns those hits into numbers that jump up
//! and fall away, which the shaders use. With no sound it makes up slow, gentle
//! movement of its own, so the screensaver is never still.

use crate::settings::Settings;

pub const BANDS: usize = 64;
const FFT: usize = 1024;
const HOP: usize = 512;

/// What was heard lately.
#[derive(Clone, Debug)]
pub struct Heard {
    /// How many of each hit so far: kick, hi-hat, clap.
    pub hits: [u32; 3],
    /// Loudness of the bass and of everything, 0..1 compared with the last while.
    pub bass: f32,
    pub level: f32,
    /// Loudness as it is (0 = silence, about 0.3 = loud music).
    pub rms: f32,
    /// The bands from low to high, 0..1.
    pub bands: [f32; BANDS],
}

impl Default for Heard {
    fn default() -> Self {
        Heard { hits: [0; 3], bass: 0.0, level: 0.0, rms: 0.0, bands: [0.0; BANDS] }
    }
}

/// Finds sudden rises in one part of the sound.
struct Onset {
    last: f32,
    usual: f32,
    wait: f32,
}

impl Onset {
    /// `x`: this part's loudness now (0..1); `gap`: the shortest time between two hits.
    fn hit(&mut self, x: f32, dt: f32, gap: f32) -> bool {
        let rise = (x - self.last).max(0.0);
        self.last = x;
        self.wait -= dt;
        let hit = self.wait <= 0.0 && rise > 0.08 && rise > self.usual * 3.0;
        self.usual += (rise - self.usual) * (dt * 1.5).min(1.0);
        if hit {
            self.wait = gap;
        }
        hit
    }
}

pub struct Analyser {
    rate: f32,
    /// The last FFT samples, oldest first, and how many are new since the last look.
    ring: Vec<f32>,
    fresh: usize,
    window: Vec<f32>,
    onsets: [Onset; 3],
    /// The loudest lately, so quiet and loud songs move the picture alike.
    peak: f32,
    pub heard: Heard,
}

impl Analyser {
    pub fn new(rate: f32) -> Analyser {
        let onset = || Onset { last: 0.0, usual: 0.0, wait: 0.0 };
        Analyser {
            rate,
            ring: vec![0.0; FFT],
            fresh: 0,
            // Fading the ends of each slice to nothing keeps the bands clean.
            window: (0..FFT).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos()).collect(),
            onsets: [onset(), onset(), onset()],
            peak: 0.05,
            heard: Heard::default(),
        }
    }

    /// One more sample. True when `heard` has changed.
    pub fn push(&mut self, x: f32) -> bool {
        self.ring.push(if x.is_finite() { x } else { 0.0 });
        self.fresh += 1;
        if self.fresh < HOP {
            return false;
        }
        self.fresh = 0;
        let old = self.ring.len() - FFT;
        self.ring.drain(..old);
        self.look();
        true
    }

    fn look(&mut self) {
        let dt = HOP as f32 / self.rate;
        let rms = (self.ring.iter().map(|x| x * x).sum::<f32>() / FFT as f32).sqrt();
        self.peak = (self.peak * (1.0 - dt * 0.08)).max(rms).max(0.02);
        let mut re: Vec<f32> = self.ring.iter().zip(&self.window).map(|(x, w)| x * w).collect();
        let mut im = vec![0.0; FFT];
        fft(&mut re, &mut im);
        let hz = self.rate / FFT as f32;
        // 1.0 for a full-volume tone.
        let mag: Vec<f32> = (0..FFT / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt() * 4.0 / FFT as f32).collect();
        // Loudness between two pitches, 0 (60 dB below the loudest lately) to 1.
        let peak = self.peak;
        let part = |lo: f32, hi: f32| {
            let a = ((lo / hz) as usize).clamp(1, FFT / 2 - 1);
            let b = ((hi / hz).ceil() as usize).clamp(a + 1, FFT / 2);
            let m = mag[a..b].iter().copied().fold(0.0, f32::max);
            (1.0 + (m / (peak * 1.5) + 1e-6).log10() / 3.0).clamp(0.0, 1.0)
        };
        let h = &mut self.heard;
        for (i, b) in h.bands.iter_mut().enumerate() {
            let f = |i: usize| 40.0 * 350.0f32.powf(i as f32 / BANDS as f32);
            *b = part(f(i), f(i + 1)).powi(3);
        }
        h.bass = part(40.0, 140.0).powi(4);
        h.rms = rms;
        h.level = (rms / self.peak).min(1.0);
        let parts = [(part(40.0, 120.0), 0.16), (part(7000.0, 14000.0), 0.07), (part(1200.0, 4000.0), 0.16)];
        for (i, (x, gap)) in parts.into_iter().enumerate() {
            // (squared: rises among the loud count for more)
            if self.onsets[i].hit(x * x, dt, gap) && rms > 0.002 {
                h.hits[i] = h.hits[i].wrapping_add(1);
            }
        }
    }
}

/// The fast Fourier transform, in place. The length must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let turn = -std::f32::consts::TAU / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (turn * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        len *= 2;
    }
}

/// The numbers the shaders get.
#[derive(Clone, Debug)]
pub struct Motion {
    /// Seconds, at the chosen speed.
    pub t: f64,
    /// Kick, hi-hat, clap, bass: each jumps up and falls away.
    pub hits: [f32; 4],
    pub level: f32,
    /// How lively the picture is, 0..1.
    pub energy: f32,
    pub bands: [f32; BANDS],
}

pub struct Mover {
    pub now: Motion,
    seen: Option<[u32; 3]>,
    /// 1 while there is sound, sliding to 0 a few seconds after it stops.
    presence: f32,
    heard_energy: f32,
}

impl Mover {
    /// `t`: where the clock starts, so two runs don't open alike.
    pub fn new(t: f64) -> Mover {
        Mover {
            now: Motion { t, hits: [0.0; 4], level: 0.0, energy: 0.3, bands: [0.0; BANDS] },
            seen: None,
            presence: 0.0,
            heard_energy: 0.3,
        }
    }

    /// `dt` seconds on. `heard` is `None` when not listening.
    pub fn tick(&mut self, dt: f64, s: &Settings, heard: Option<&Heard>) {
        let d = dt as f32;
        self.now.t += dt * s.speed as f64;
        let t = self.now.t as f32;
        let toward = |x: &mut f32, to: f32, rate: f32| *x += (to - *x) * (d * rate).min(1.0);

        let quiet = Heard::default();
        let sound = heard.is_some_and(|h| h.rms * s.sensitivity > 0.003);
        let h = heard.unwrap_or(&quiet);
        toward(&mut self.presence, if sound { 1.0 } else { 0.0 }, if sound { 3.0 } else { 0.4 });
        let on = self.presence;

        // Hits fall away; a new one jumps back up.
        let new = self.seen.map_or([false; 3], |seen| [0, 1, 2].map(|i| h.hits[i] != seen[i]));
        self.seen = heard.map(|h| h.hits);
        for (i, rate) in [6.0, 16.0, 9.0].into_iter().enumerate() {
            self.now.hits[i] *= (-d * rate).exp();
            if new[i] {
                self.now.hits[i] = s.reaction.min(1.5);
            }
        }
        toward(&mut self.now.hits[3], (h.bass * s.reaction).min(1.5) * on, 14.0);
        toward(&mut self.now.level, (h.level * s.reaction * on).min(1.0), 12.0);
        for (b, x) in self.now.bands.iter_mut().zip(h.bands) {
            toward(b, x * on, 12.0);
        }

        // With sound the energy follows how loud it is; without, slow waves that never
        // repeat, going from calm to lively and back over a minute or so.
        let loud = (h.rms * s.sensitivity * 5.0 + 0.2).min(1.0) * (0.55 + 0.45 * h.level);
        toward(&mut self.heard_energy, loud, 1.5);
        let wave = 0.42 + 0.26 * (t * 0.11).sin() + 0.16 * (t * 0.047 + 1.3).sin() + 0.08 * (t * 0.31).sin();
        let own = (wave * s.lively).clamp(0.0, 1.0);
        self.now.energy = own + (self.heard_energy - own) * on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten seconds of a kick drum twice a second over a quiet tone.
    fn song(rate: f32) -> Vec<f32> {
        (0..(rate * 10.0) as usize)
            .map(|i| {
                let t = i as f32 / rate;
                let since = t % 0.5;
                let kick = (std::f32::consts::TAU * 60.0 * since).sin() * (-since * 18.0).exp() * 0.7;
                kick + 0.03 * (std::f32::consts::TAU * 440.0 * t).sin()
            })
            .collect()
    }

    #[test]
    fn kicks_are_counted_at_any_volume() {
        for (rate, gain) in [(44_100.0, 1.0), (48_000.0, 0.15)] {
            let mut a = Analyser::new(rate);
            for x in song(rate) {
                a.push(x * gain);
            }
            let kicks = a.heard.hits[0];
            assert!((18..=21).contains(&kicks), "{kicks} kicks at {rate}, {gain}");
        }
    }

    #[test]
    fn silence_and_a_steady_tone_have_no_hits() {
        let mut a = Analyser::new(48_000.0);
        for _ in 0..48_000 {
            a.push(0.0);
        }
        assert_eq!(a.heard.hits, [0; 3]);
        for i in 0..200_000 {
            a.push(0.2 * (i as f32 * 0.05).sin());
        }
        assert!(a.heard.hits.iter().all(|&n| n <= 1), "{:?}", a.heard.hits);
    }

    #[test]
    fn it_moves_without_sound_and_answers_a_kick() {
        let s = Settings::default();
        let mut m = Mover::new(0.0);
        let mut seen = vec![];
        for _ in 0..60 * 120 {
            m.tick(1.0 / 60.0, &s, None);
            seen.push(m.now.energy);
        }
        let (lo, hi) = seen.iter().fold((1.0f32, 0.0f32), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(lo < 0.25 && hi > 0.6, "{lo} to {hi}");
        let mut h = Heard { rms: 0.2, level: 1.0, ..Default::default() };
        m.tick(0.016, &s, Some(&h));
        assert!(m.now.hits[0] < 0.01, "a hit from before we listened doesn't count");
        h.hits[0] += 1;
        m.tick(0.016, &s, Some(&h));
        assert!(m.now.hits[0] > 0.9);
        for _ in 0..60 {
            m.tick(0.016, &s, Some(&h));
        }
        assert!(m.now.hits[0] < 0.05);
    }
}
