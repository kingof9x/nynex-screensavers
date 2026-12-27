//! Palettes: the colour sets the camo can be painted in.
//!
//! Every palette has exactly four colours, always in this order:
//! `[background, green, brown, dark]`. The camo print has four "classes" of
//! shape and each class takes one of these colours.
//!
//! The palettes live in `assets/palettes.json` (copied out of the demo), grouped
//! the same way the demo groups them: Camo, Toaster themes, Terminal schemes and
//! "From the patterns".

use serde::Deserialize;

/// One colour as red, green, blue, each 0..=255.
///
/// `#[derive(...)]` asks the compiler to write some standard code for us:
/// `Clone, Copy` let us copy a colour freely, `Debug` lets us print it,
/// `PartialEq, Eq, Hash` let us compare colours and use them as keys in a map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    /// Read a colour written like `#87806d`.
    /// Returns black if the text is not a valid colour (the demo does much the same).
    pub fn from_hex(hex: &str) -> Rgb {
        let h = hex.trim_start_matches('#');
        // `u8::from_str_radix(text, 16)` reads a base-16 (hexadecimal) number.
        // `.unwrap_or(0)` means "if that failed, use 0".
        let byte = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok()).unwrap_or(0);
        Rgb([byte(0), byte(2), byte(4)])
    }

    /// Write the colour back as `#rrggbb`.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0[0], self.0[1], self.0[2])
    }

    /// The colours as three decimals, handy for maths.
    pub fn f(self) -> [f64; 3] {
        [self.0[0] as f64, self.0[1] as f64, self.0[2] as f64]
    }

    /// Mix this colour with `other`: `t = 0` gives this colour, `t = 1` gives `other`.
    /// Matches the demo's `mixHex`, which rounds each channel.
    pub fn mix(self, other: Rgb, t: f64) -> Rgb {
        let a = self.f();
        let b = other.f();
        Rgb([0, 1, 2].map(|i| crate::rng::js_round(a[i] + (b[i] - a[i]) * t).clamp(0.0, 255.0) as u8))
    }

    /// A lighter or darker shade: negative `v` moves toward black, positive toward
    /// white (the demo's `shadeHex`).
    pub fn shade(self, v: f64) -> Rgb {
        let target = if v < 0.0 { Rgb([0, 0, 0]) } else { Rgb([255, 255, 255]) };
        self.mix(target, v.abs())
    }

    /// Straight-line distance between two colours (used to pick a plant colour
    /// that stands out from the palette).
    pub fn distance(self, other: Rgb) -> f64 {
        let a = self.f();
        let b = other.f();
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }
}

/// The nine shades the "Recolour an element" panel offers for each palette colour,
/// darkest on the left, the colour itself in the middle, lightest on the right.
pub const SHADES: [f64; 9] = [-0.75, -0.55, -0.35, -0.18, 0.0, 0.18, 0.35, 0.55, 0.75];

/// Names of the four colour slots, in order.
pub const SLOT_NAMES: [&str; 4] = ["Background", "Green", "Brown", "Dark"];

/// One named palette.
#[derive(Clone, Debug, Deserialize)]
pub struct Palette {
    pub name: String,
    /// The four colours as `#rrggbb` text, in slot order.
    pub colors: Vec<String>,
}

impl Palette {
    /// The four colours, decoded. `[Rgb; 4]` is a fixed-size list of exactly 4.
    pub fn rgb(&self) -> [Rgb; 4] {
        // `std::array::from_fn` builds an array by calling the closure for 0, 1, 2, 3.
        std::array::from_fn(|i| Rgb::from_hex(self.colors.get(i).map(String::as_str).unwrap_or("#000000")))
    }
}

/// A group of palettes with a heading and a note, as shown under "Palettes".
#[derive(Clone, Debug, Deserialize)]
pub struct PaletteGroup {
    pub group: String,
    pub note: String,
    pub pals: Vec<Palette>,
}

/// Every palette the app knows about.
#[derive(Clone, Debug, Deserialize)]
pub struct PaletteBook {
    pub groups: Vec<PaletteGroup>,
}

impl PaletteBook {
    /// Read the palettes from the JSON text in `assets/palettes.json`.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// Find a palette by name, falling back to "Woodland" like the demo does
    /// (`PALS[palSel.value] || PALS.Woodland`).
    pub fn get(&self, name: &str) -> &Palette {
        self.find(name).or_else(|| self.find("Woodland")).expect("the Woodland palette is always present")
    }

    /// Find a palette by name, or `None` if there is no such palette.
    /// `Option<T>` is Rust's way of saying "maybe a T, maybe nothing".
    pub fn find(&self, name: &str) -> Option<&Palette> {
        self.groups.iter().flat_map(|g| g.pals.iter()).find(|p| p.name == name)
    }

    /// Every palette name in display order.
    pub fn names(&self) -> Vec<String> {
        self.groups.iter().flat_map(|g| g.pals.iter().map(|p| p.name.clone())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let c = Rgb::from_hex("#87806d");
        assert_eq!(c.0, [0x87, 0x80, 0x6d]);
        assert_eq!(c.to_hex(), "#87806d");
    }

    #[test]
    fn shade_moves_toward_black_and_white() {
        let c = Rgb([100, 100, 100]);
        assert_eq!(c.shade(-1.0).0, [0, 0, 0]);
        assert_eq!(c.shade(1.0).0, [255, 255, 255]);
        assert_eq!(c.shade(0.0), c);
    }
}
