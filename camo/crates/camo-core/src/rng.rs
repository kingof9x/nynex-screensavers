//! Random numbers that match the demo exactly.
//!
//! The demo does not use truly random numbers: it uses two small formulas that
//! always produce the same sequence from the same starting number (a "seed").
//! That is why the same plant appears in the same place every time you watch.
//! To get the very same scene, we copy those formulas bit for bit.
//!
//! ## A note on Rust integer types
//! * `u32` is a whole number from 0 to 4,294,967,295 (32 bits, no sign).
//! * `u64` is the same with 64 bits. `f64` is a decimal ("floating point") number.
//! * `wrapping_add` / `wrapping_mul` mean "if the answer is too big, wrap around
//!   like a car odometer" - this is what JavaScript's `>>>0` and `Math.imul` do.
//!   (Plain `+` in Rust would stop the program in a debug build on overflow.)

/// The Park-Miller generator used by `placePlants` in the demo:
/// `sd = (sd * 16807) % 2147483647`.
///
/// `pub struct` declares a new type that other files may use. This one holds a
/// single number, the generator's current state.
pub struct ParkMiller {
    state: u64,
}

// `impl` blocks attach functions ("methods") to a type.
impl ParkMiller {
    /// Start a new generator from `seed`. (`Self` means "this type", ParkMiller.)
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// The next number, between 0 and 1.
    ///
    /// `&mut self` means this method borrows the generator and may change it
    /// (it has to, to move on to the next number).
    pub fn next_f64(&mut self) -> f64 {
        // 16807 * 2147483647 fits easily in 64 bits, so no wrapping is needed.
        self.state = (self.state * 16807) % 2_147_483_647;
        self.state as f64 / 2_147_483_647.0
    }
}

/// The "mulberry32" generator from the demo's `rngOf(seed)`.
///
/// Each repeat of the print (`n`) gets its own generator seeded from `n`, so a
/// repeat always gets the same plant, leaf and pagoda no matter what order the
/// repeats are looked at in.
pub struct Mulberry32 {
    a: u32,
}

impl Mulberry32 {
    /// JavaScript: `let a = (Math.floor(seed) ^ 0x9e3779b9) >>> 0`.
    pub fn new(seed: f64) -> Self {
        // `as i64` turns the decimal into a whole number (dropping the fraction after
        // `floor`), and `as u32` keeps the lowest 32 bits - the same as JavaScript's
        // conversion of a number before `^`.
        let s = seed.floor() as i64 as u32;
        Self { a: s ^ 0x9e37_79b9 }
    }

    /// The next number, between 0 (included) and 1 (not included).
    pub fn next_f64(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6D2B_79F5);
        let mut z = self.a;
        z = (z ^ (z >> 15)).wrapping_mul(z | 1);
        z ^= z.wrapping_add((z ^ (z >> 7)).wrapping_mul(z | 61));
        ((z ^ (z >> 14)) as f64) / 4_294_967_296.0
    }
}

/// JavaScript's `Math.round`, which rounds .5 *up* (towards +infinity).
/// Rust's own `f64::round` rounds .5 *away from zero*, which differs for
/// negative numbers (-2.5 becomes -3 in Rust but -2 in JavaScript).
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// JavaScript's `((x % m) + m) % m`: the remainder, but never negative.
/// Rust's `rem_euclid` does exactly that.
pub fn wrap(x: f64, m: f64) -> f64 {
    x.rem_euclid(m)
}

// `#[cfg(test)]` means "only compile this when running `cargo test`".
#[cfg(test)]
mod tests {
    use super::*; // bring everything from the file above into scope

    #[test]
    fn mulberry_matches_the_demo() {
        // These four numbers were read out of the demo page with rngOf(12345).
        let mut r = Mulberry32::new(12345.0);
        let want = [0.5975837109144777, 0.6314287825953215, 0.6228211561683565, 0.4621145336423069];
        for w in want {
            assert_eq!(r.next_f64(), w);
        }
    }

    #[test]
    fn js_round_rounds_half_up() {
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(2.5), 3.0);
    }
}
