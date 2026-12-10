//! Physical layout of the K668: key names, positions (for drawing a keyboard) and the matrix and LED
//! indices the firmware uses.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Result};
use crate::tables::KEYS;

/// Number of LEDs addressed by the custom-colour tables.
pub const NUM_LEDS: usize = 126;
/// Number of entries in a live frame (indexed by key matrix index).
pub const NUM_MATRIX: usize = 126;

/// Static description of one physical key.
///
/// The rectangle is in the pixel space of the vendor's keyboard picture (about 740 × 215).
/// Use [`Key::rect_normalized`] to draw at any size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct KeyInfo {
    /// Canonical name, such as `"ESC"` or `"KP_ENTER"`.
    pub name: &'static str,
    /// Left edge.
    pub x1: u16,
    /// Top edge.
    pub y1: u16,
    /// Right edge.
    pub x2: u16,
    /// Bottom edge.
    pub y2: u16,
    /// Index into the key matrix and live frames.
    pub matrix: u8,
    /// Index into the custom per-key colour tables.
    pub led: u8,
}

/// A key on the K668: a cheap `Copy` handle that serializes as its name (`"ESC"`, `"KP_ENTER"` ...).
///
/// ```
/// use k668::Key;
/// let k: Key = "esc".parse().unwrap();
/// assert_eq!(k.name(), "ESC");
/// assert_eq!("caps".parse::<Key>().unwrap().name(), "CAPSLOCK");
/// assert_eq!(Key::all().count(), 109);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(u8);

/// Bounding box of the whole layout in vendor pixels: `(x0, y0, x1, y1)`.
#[must_use]
pub fn bounds() -> (u16, u16, u16, u16) {
    KEYS.iter().fold((u16::MAX, u16::MAX, 0, 0), |(x0, y0, x1, y1), k| {
        (x0.min(k.x1), y0.min(k.y1), x1.max(k.x2), y1.max(k.y2))
    })
}

impl Key {
    /// Every key, in layout order (rows from the top left).
    #[must_use]
    #[allow(clippy::cast_possible_truncation)] // 109 keys; checked by the `fits_in_u8` test
    pub fn all() -> impl ExactSizeIterator<Item = Key> + Clone {
        (0..KEYS.len() as u8).map(Key)
    }

    /// Look up a key by name. Case-insensitive; also accepts aliases such as `CAPS`, `DEL`, `RETURN`,
    /// `` ` ``, `[`, `WIN` and `META`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Key> {
        let n = crate::keys::norm_key(name);
        Self::all().find(|k| k.name() == n)
    }

    /// The key at a key matrix index.
    #[must_use]
    pub fn from_matrix(idx: u8) -> Option<Key> {
        Self::all().find(|k| k.info().matrix == idx)
    }

    /// The key at an LED index.
    #[must_use]
    pub fn from_led(idx: u8) -> Option<Key> {
        Self::all().find(|k| k.info().led == idx)
    }

    /// Static layout data of this key.
    #[must_use]
    pub fn info(self) -> &'static KeyInfo {
        &KEYS[usize::from(self.0)]
    }

    /// Canonical name, such as `"ESC"`.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// Index into the key matrix and live frames.
    #[must_use]
    pub fn matrix_index(self) -> usize {
        usize::from(self.info().matrix)
    }

    /// Index into the custom-colour tables.
    #[must_use]
    pub fn led_index(self) -> usize {
        usize::from(self.info().led)
    }

    /// Key rectangle scaled to 0..=1 of the keyboard's bounding box: `(x, y, w, h)`.
    #[must_use]
    pub fn rect_normalized(self) -> (f32, f32, f32, f32) {
        let (x0, y0, x1, y1) = bounds();
        let (w, h) = (f32::from(x1 - x0), f32::from(y1 - y0));
        let k = self.info();
        (f32::from(k.x1 - x0) / w, f32::from(k.y1 - y0) / h, f32::from(k.x2 - k.x1) / w, f32::from(k.y2 - k.y1) / h)
    }

    /// Key centre scaled to 0..=1 (x from the left, y from the top).
    #[must_use]
    pub fn center(self) -> (f32, f32) {
        let (x, y, w, h) = self.rect_normalized();
        (x + w / 2.0, y + h / 2.0)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(self.name())
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Key({})", self.name())
    }
}

impl FromStr for Key {
    type Err = Error;

    fn from_str(s: &str) -> Result<Key> {
        Key::from_name(s).ok_or_else(|| Error::Invalid(format!("unknown key {s:?}")))
    }
}

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn indices_are_unique_and_in_range() {
        let m: HashSet<_> = Key::all().map(Key::matrix_index).collect();
        let l: HashSet<_> = Key::all().map(Key::led_index).collect();
        let n: HashSet<_> = Key::all().map(Key::name).collect();
        assert_eq!((m.len(), l.len(), n.len()), (KEYS.len(), KEYS.len(), KEYS.len()));
        assert!(m.iter().all(|&i| i < NUM_MATRIX));
        assert!(l.iter().all(|&i| i < NUM_LEDS));
    }

    #[test]
    fn fits_in_u8() {
        assert!(KEYS.len() < 256);
        assert_eq!(Key::all().len(), KEYS.len());
    }

    #[test]
    fn lookups_agree() {
        for k in Key::all() {
            assert_eq!(Key::from_name(k.name()), Some(k));
            assert_eq!(Key::from_matrix(k.info().matrix), Some(k));
            assert_eq!(Key::from_led(k.info().led), Some(k));
            let (x, y, w, h) = k.rect_normalized();
            assert!(x >= 0.0 && y >= 0.0 && x + w <= 1.0 && y + h <= 1.0 && w > 0.0 && h > 0.0);
        }
        assert!("NOPE".parse::<Key>().is_err());
    }
}
