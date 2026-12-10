//! RGB colours.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{invalid, Error, Result};

/// An RGB colour.
///
/// Parses from `#rrggbb`, `rrggbb`, `#rgb` or a name from [`NAMED_COLORS`], and serializes as `"#rrggbb"`.
///
/// ```
/// use k668::Rgb;
/// assert_eq!("#ff6000".parse::<Rgb>().unwrap(), Rgb::new(255, 96, 0));
/// assert_eq!("orange".parse::<Rgb>().unwrap(), Rgb::new(255, 96, 0));
/// assert_eq!(Rgb::new(0, 128, 255).to_string(), "#0080ff");
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red, 0..=255.
    pub r: u8,
    /// Green, 0..=255.
    pub g: u8,
    /// Blue, 0..=255.
    pub b: u8,
}

/// Colour names accepted by [`Rgb::from_str`] (case-insensitive).
pub const NAMED_COLORS: &[(&str, Rgb)] = &[
    ("black", Rgb::new(0, 0, 0)),
    ("off", Rgb::new(0, 0, 0)),
    ("white", Rgb::new(255, 255, 255)),
    ("red", Rgb::new(255, 0, 0)),
    ("green", Rgb::new(0, 255, 0)),
    ("blue", Rgb::new(0, 0, 255)),
    ("yellow", Rgb::new(255, 255, 0)),
    ("cyan", Rgb::new(0, 255, 255)),
    ("magenta", Rgb::new(255, 0, 255)),
    ("purple", Rgb::new(128, 0, 255)),
    ("orange", Rgb::new(255, 96, 0)),
    ("pink", Rgb::new(255, 64, 160)),
];

/// Converts 0..=1 to 0..=255, clamping out-of-range values.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn unit_to_u8(x: f32) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Rgb {
    /// All channels off.
    pub const BLACK: Rgb = Rgb::new(0, 0, 0);
    /// All channels full.
    pub const WHITE: Rgb = Rgb::new(255, 255, 255);

    /// A colour from its three channels.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Rgb { r, g, b }
    }

    /// A colour from HSV: hue `h` in turns (wraps, so 0.0 and 1.0 are both red), saturation and value 0..=1.
    ///
    /// ```
    /// use k668::Rgb;
    /// assert_eq!(Rgb::hsv(0.0, 1.0, 1.0), Rgb::new(255, 0, 0));
    /// assert_eq!(Rgb::hsv(1.0 / 3.0, 1.0, 1.0), Rgb::new(0, 255, 0));
    /// ```
    #[must_use]
    pub fn hsv(h: f32, s: f32, v: f32) -> Self {
        let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
        let h6 = h.rem_euclid(1.0) * 6.0;
        let sector = h6.floor();
        let f = h6 - sector;
        let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
        #[allow(clippy::cast_possible_truncation)]
        let (r, g, b) = match sector as i32 {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        Rgb::from_f32(r, g, b)
    }

    /// A colour from channels in 0..=1 (out-of-range values are clamped).
    #[must_use]
    pub fn from_f32(r: f32, g: f32, b: f32) -> Self {
        Rgb::new(unit_to_u8(r), unit_to_u8(g), unit_to_u8(b))
    }

    /// Multiply every channel by `f` (0..=1 dims, values above 1 brighten and saturate at 255).
    #[must_use]
    pub fn scale(self, f: f32) -> Self {
        let c = |x: u8| unit_to_u8(f32::from(x) / 255.0 * f);
        Rgb::new(c(self.r), c(self.g), c(self.b))
    }

    /// Linear blend: `t = 0` gives `self`, `t = 1` gives `other`.
    #[must_use]
    pub fn lerp(self, other: Rgb, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| unit_to_u8((f32::from(a) + (f32::from(b) - f32::from(a)) * t) / 255.0);
        Rgb::new(m(self.r, other.r), m(self.g, other.g), m(self.b, other.b))
    }

    /// `"#rrggbb"`.
    #[must_use]
    pub fn to_hex(self) -> String {
        self.to_string()
    }
}

impl From<(u8, u8, u8)> for Rgb {
    fn from((r, g, b): (u8, u8, u8)) -> Self {
        Rgb::new(r, g, b)
    }
}

impl From<[u8; 3]> for Rgb {
    fn from([r, g, b]: [u8; 3]) -> Self {
        Rgb::new(r, g, b)
    }
}

impl From<Rgb> for [u8; 3] {
    fn from(c: Rgb) -> Self {
        [c.r, c.g, c.b]
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl FromStr for Rgb {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let t = s.trim();
        if let Some((_, c)) = NAMED_COLORS.iter().find(|(n, _)| n.eq_ignore_ascii_case(t)) {
            return Ok(*c);
        }
        let h = t.strip_prefix('#').unwrap_or(t);
        let digits: Option<Vec<u8>> = h.chars().map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok())).collect();
        match digits.as_deref() {
            Some(&[r1, r0, g1, g0, b1, b0]) => Ok(Rgb::new(r1 << 4 | r0, g1 << 4 | g0, b1 << 4 | b0)),
            Some(&[r, g, b]) => Ok(Rgb::new(r * 17, g * 17, b * 17)),
            _ => invalid(format!("bad colour {s:?} (use #rrggbb, #rgb or a name)")),
        }
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_forms() {
        assert_eq!("#FF6000".parse::<Rgb>().unwrap(), Rgb::new(255, 96, 0));
        assert_eq!(" ff6000 ".parse::<Rgb>().unwrap(), Rgb::new(255, 96, 0));
        assert_eq!("#f60".parse::<Rgb>().unwrap(), Rgb::new(255, 102, 0));
        assert_eq!("WHITE".parse::<Rgb>().unwrap(), Rgb::WHITE);
        for bad in ["", "#", "#12345", "#1234567", "#gg0000", "ff00ü0", "nope"] {
            assert!(bad.parse::<Rgb>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn hsv_primaries_and_wrap() {
        assert_eq!(Rgb::hsv(0.0, 1.0, 1.0), Rgb::new(255, 0, 0));
        assert_eq!(Rgb::hsv(2.0 / 3.0, 1.0, 1.0), Rgb::new(0, 0, 255));
        assert_eq!(Rgb::hsv(-1.0, 1.0, 1.0), Rgb::hsv(0.0, 1.0, 1.0));
        assert_eq!(Rgb::hsv(0.3, 0.0, 1.0), Rgb::WHITE);
        assert_eq!(Rgb::hsv(0.3, 1.0, 0.0), Rgb::BLACK);
    }

    #[test]
    fn scale_and_lerp() {
        assert_eq!(Rgb::new(200, 100, 0).scale(0.5), Rgb::new(100, 50, 0));
        assert_eq!(Rgb::new(200, 100, 0).scale(2.0), Rgb::new(255, 200, 0));
        assert_eq!(Rgb::BLACK.lerp(Rgb::WHITE, 0.5), Rgb::new(128, 128, 128));
        assert_eq!(Rgb::BLACK.lerp(Rgb::WHITE, 7.0), Rgb::WHITE);
    }

    #[test]
    fn serde_round_trip() {
        let c = Rgb::new(1, 2, 3);
        let j = serde_json::to_string(&c).unwrap();
        assert_eq!(j, r##""#010203""##);
        assert_eq!(serde_json::from_str::<Rgb>(&j).unwrap(), c);
    }
}
