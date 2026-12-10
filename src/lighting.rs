//! Built-in lighting effects, and the config, palette and custom-colour blocks.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::color::Rgb;
use crate::error::{invalid, Error, Result};
use crate::layout::{Key, NUM_LEDS};

/// The keyboard's built-in lighting effects (hardware codes 0..=21).
///
/// Serializes as its kebab-case name (`"rainbow-circle"`); parses from that name, from its code, or with `_` or
/// spaces instead of `-`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
#[allow(missing_docs)]
pub enum Effect {
    Off = 0,
    Static,
    Respire,
    Neon,
    EscapeBeam,
    Raindrops,
    RainbowCircle,
    Shockwave,
    Stars,
    SingleKeyOff,
    Snake,
    Prismo,
    SingleKeyOn,
    SineWave,
    Scanning,
    Radar,
    SoaringRainbow,
    BloomingFlower,
    SwirlingStorm,
    Crusher,
    Perfect,
    /// Per-key colours from one of the 5 custom groups.
    Custom,
}

#[rustfmt::skip]
const NAMES: [&str; 22] = [
    "off", "static", "respire", "neon", "escape-beam", "raindrops", "rainbow-circle", "shockwave", "stars",
    "single-key-off", "snake", "prismo", "single-key-on", "sine-wave", "scanning", "radar", "soaring-rainbow",
    "blooming-flower", "swirling-storm", "crusher", "perfect", "custom",
];

impl Effect {
    /// Every effect, in code order.
    #[rustfmt::skip]
    pub const ALL: [Effect; 22] = [
        Effect::Off, Effect::Static, Effect::Respire, Effect::Neon, Effect::EscapeBeam, Effect::Raindrops,
        Effect::RainbowCircle, Effect::Shockwave, Effect::Stars, Effect::SingleKeyOff, Effect::Snake, Effect::Prismo,
        Effect::SingleKeyOn, Effect::SineWave, Effect::Scanning, Effect::Radar, Effect::SoaringRainbow,
        Effect::BloomingFlower, Effect::SwirlingStorm, Effect::Crusher, Effect::Perfect, Effect::Custom,
    ];

    /// Hardware code.
    #[must_use]
    pub fn code(self) -> u8 {
        self as u8
    }

    /// Inverse of [`Effect::code`].
    #[must_use]
    pub fn from_code(c: u8) -> Option<Effect> {
        Self::ALL.get(usize::from(c)).copied()
    }

    /// Kebab-case name (`"rainbow-circle"`).
    #[must_use]
    pub fn name(self) -> &'static str {
        NAMES[self as usize]
    }

    /// Human-readable label (`"Rainbow circle"`).
    #[must_use]
    pub fn label(self) -> String {
        let n = self.name().replace('-', " ");
        n[..1].to_ascii_uppercase() + &n[1..]
    }

    /// Whether the speed setting does anything.
    #[must_use]
    pub fn has_speed(self) -> bool {
        !matches!(self, Effect::Off | Effect::Static | Effect::Custom)
    }

    /// Whether the brightness setting does anything.
    #[must_use]
    pub fn has_brightness(self) -> bool {
        self != Effect::Off
    }

    /// Whether a palette colour (or rainbow) can be chosen.
    #[must_use]
    pub fn has_color(self) -> bool {
        !matches!(
            self,
            Effect::Off
                | Effect::Neon
                | Effect::Radar
                | Effect::SoaringRainbow
                | Effect::BloomingFlower
                | Effect::Custom
        )
    }

    /// Offset of this effect's (colour, speed/brightness) pair in the config block.
    fn pair_offset(self) -> Option<usize> {
        (self != Effect::Off).then(|| OFF_PAIRS + 2 * (usize::from(self.code()) - 1))
    }
}

impl fmt::Display for Effect {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(self.name())
    }
}

impl FromStr for Effect {
    type Err = Error;

    fn from_str(s: &str) -> Result<Effect> {
        let t = s.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        if let Ok(n) = t.parse::<u8>() {
            return Effect::from_code(n).ok_or_else(|| Error::Invalid(format!("no effect with code {n}")));
        }
        NAMES
            .iter()
            .position(|n| *n == t)
            .map(|i| Effect::ALL[i])
            .ok_or_else(|| Error::Invalid(format!("unknown effect {s:?}; known: {}", NAMES.join(", "))))
    }
}

/// Colour choice of an effect: one of the 7 palette slots, or rainbow.
///
/// Serializes as a number 0..=6 or the string `"rainbow"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorChoice {
    /// Palette slot 0..=6.
    Slot(u8),
    /// Multicoloured.
    Rainbow,
}

impl Serialize for ColorChoice {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            ColorChoice::Slot(n) => s.serialize_u8(*n),
            ColorChoice::Rainbow => s.serialize_str("rainbow"),
        }
    }
}

impl<'de> Deserialize<'de> for ColorChoice {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            N(u8),
            S(String),
        }
        let slot = |n: u8| {
            if n < 7 {
                Ok(ColorChoice::Slot(n))
            } else {
                Err(serde::de::Error::custom(format!("colour slot {n} out of range 0..=6")))
            }
        };
        match Raw::deserialize(d)? {
            Raw::N(n) => slot(n),
            Raw::S(s) if s.eq_ignore_ascii_case("rainbow") => Ok(ColorChoice::Rainbow),
            Raw::S(s) => slot(s.trim().parse().map_err(serde::de::Error::custom)?),
        }
    }
}

/// Per-effect settings. Speed and brightness are 0..=4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EffectSettings {
    /// Palette slot or rainbow.
    pub color: ColorChoice,
    /// 0..=4.
    pub speed: u8,
    /// 0..=4 (0 is off).
    pub brightness: u8,
}

/// Snapshot of the active lighting, as returned by [`crate::K668::lighting`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lighting {
    /// The active effect.
    pub effect: Effect,
    /// Its settings (`None` for [`Effect::Off`]).
    pub settings: Option<EffectSettings>,
    /// Its 7-colour palette.
    pub palette: Vec<Rgb>,
    /// Active custom-colour group 0..=4 (used by [`Effect::Custom`], switched on the keyboard with Fn+1..5).
    pub custom_group: u8,
}

/// Size of the config block in bytes.
pub const CONFIG_LEN: usize = 254;
const OFF_CUSTOM: usize = 0x0C;
const OFF_MODE: usize = 0x0D;
const OFF_GROUP: usize = 0x0E;
const OFF_PAIRS: usize = 0x1E;
const GROUP_BASE: u8 = 0x20;
const RAINBOW: u8 = 7;
/// Number of custom-colour groups.
pub const NUM_GROUPS: u8 = 5;

/// The 254-byte config block (cmd `0x03`/`0xB6`).
///
/// Known fields: `[0x0c]` custom flag, `[0x0d]` effect code, `[0x0e]` `0x20 +` custom group, and from
/// `[0x1e]` one (colour slot, `speed << 4 | brightness`) pair per effect code 1..=21. Other bytes are kept as is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The raw block.
    pub raw: [u8; CONFIG_LEN],
}

impl Config {
    /// Parse the block.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `b` is shorter than 254 bytes.
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let raw = b.get(..CONFIG_LEN).ok_or_else(|| Error::Invalid("config needs 254 bytes".into()))?;
        let mut c = Config { raw: [0; CONFIG_LEN] };
        c.raw.copy_from_slice(raw);
        Ok(c)
    }

    /// The active effect.
    #[must_use]
    pub fn effect(&self) -> Effect {
        if self.raw[OFF_CUSTOM] != 0 {
            Effect::Custom
        } else {
            Effect::from_code(self.raw[OFF_MODE]).unwrap_or(Effect::Off)
        }
    }

    /// Select the active effect.
    pub fn set_effect(&mut self, e: Effect) {
        self.raw[OFF_MODE] = e.code();
        self.raw[OFF_CUSTOM] = u8::from(e == Effect::Custom);
    }

    /// Active custom group 0..=4.
    #[must_use]
    pub fn custom_group(&self) -> u8 {
        self.raw[OFF_GROUP].checked_sub(GROUP_BASE).map_or(0, |g| g % NUM_GROUPS)
    }

    /// Select the custom group.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `g > 4`.
    pub fn set_custom_group(&mut self, g: u8) -> Result<()> {
        if g >= NUM_GROUPS {
            return invalid("custom group must be 0..=4");
        }
        self.raw[OFF_GROUP] = GROUP_BASE + g;
        Ok(())
    }

    /// Stored settings of an effect (`None` for [`Effect::Off`]).
    #[must_use]
    pub fn settings(&self, e: Effect) -> Option<EffectSettings> {
        let o = e.pair_offset()?;
        let (c, sb) = (self.raw[o], self.raw[o + 1]);
        Some(EffectSettings {
            color: if c == RAINBOW { ColorChoice::Rainbow } else { ColorChoice::Slot((c & 0x0F).min(6)) },
            speed: (sb >> 4).min(4),
            brightness: (sb & 0x0F).min(4),
        })
    }

    /// Store settings for an effect (doesn't activate it).
    ///
    /// # Errors
    /// [`Error::Invalid`] for [`Effect::Off`], or if a value is out of range.
    pub fn set_settings(&mut self, e: Effect, s: EffectSettings) -> Result<()> {
        let Some(o) = e.pair_offset() else { return invalid("the off effect has no settings") };
        if s.speed > 4 || s.brightness > 4 {
            return invalid("speed and brightness must be 0..=4");
        }
        let c = match s.color {
            ColorChoice::Slot(n) if n < 7 => n,
            ColorChoice::Slot(_) => return invalid("colour slot must be 0..=6"),
            ColorChoice::Rainbow => RAINBOW,
        };
        self.raw[o] = c;
        self.raw[o + 1] = s.speed << 4 | s.brightness;
        Ok(())
    }
}

/// Size of the palette block in bytes (22 effects × 7 colours × RGB).
pub const PALETTE_LEN: usize = 22 * 21;

/// 7 RGB colours per effect (cmd `0x08`/`0xB8`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palettes {
    /// The raw block, 21 bytes per effect code.
    pub raw: [u8; PALETTE_LEN],
}

impl Palettes {
    /// Parse the block. Short input is zero-padded, longer input truncated.
    #[must_use]
    pub fn from_bytes(b: &[u8]) -> Self {
        let mut raw = [0u8; PALETTE_LEN];
        let n = b.len().min(PALETTE_LEN);
        raw[..n].copy_from_slice(&b[..n]);
        Palettes { raw }
    }

    /// The palette of an effect.
    #[must_use]
    pub fn get(&self, e: Effect) -> [Rgb; 7] {
        let o = usize::from(e.code()) * 21;
        std::array::from_fn(|i| Rgb::new(self.raw[o + 3 * i], self.raw[o + 3 * i + 1], self.raw[o + 3 * i + 2]))
    }

    /// Change one palette slot.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `slot > 6`.
    pub fn set(&mut self, e: Effect, slot: u8, c: Rgb) -> Result<()> {
        if slot > 6 {
            return invalid("palette slot must be 0..=6");
        }
        let o = usize::from(e.code()) * 21 + 3 * usize::from(slot);
        self.raw[o..o + 3].copy_from_slice(&[c.r, c.g, c.b]);
        Ok(())
    }
}

/// Size of the custom-colour block in bytes (two 1024-byte pages).
pub const LEDMAP_LEN: usize = 2048;
const GROUP_SIZE: usize = 3 * NUM_LEDS;

/// Custom per-key colours: 5 groups × (R, G, B planes of 126 bytes) by LED index (cmd `0x09`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedMap {
    /// The raw block, [`LEDMAP_LEN`] bytes.
    pub raw: Vec<u8>,
}

impl LedMap {
    /// Parse the block. Short input is zero-padded, longer input truncated.
    #[must_use]
    pub fn from_bytes(b: &[u8]) -> Self {
        let mut raw = vec![0u8; LEDMAP_LEN];
        let n = b.len().min(LEDMAP_LEN);
        raw[..n].copy_from_slice(&b[..n]);
        LedMap { raw }
    }

    fn idx(group: u8, key: Key) -> Result<[usize; 3]> {
        if group >= NUM_GROUPS {
            return invalid("custom group must be 0..=4");
        }
        let o = usize::from(group) * GROUP_SIZE + key.led_index();
        Ok([o, o + NUM_LEDS, o + 2 * NUM_LEDS])
    }

    /// Colour of a key in a group.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `group > 4`.
    pub fn get(&self, group: u8, key: Key) -> Result<Rgb> {
        let [r, g, b] = Self::idx(group, key)?;
        Ok(Rgb::new(self.raw[r], self.raw[g], self.raw[b]))
    }

    /// Set the colour of a key in a group.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `group > 4`.
    pub fn set(&mut self, group: u8, key: Key, c: Rgb) -> Result<()> {
        let [r, g, b] = Self::idx(group, key)?;
        (self.raw[r], self.raw[g], self.raw[b]) = (c.r, c.g, c.b);
        Ok(())
    }

    /// Set every key of a group.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `group > 4`.
    pub fn fill(&mut self, group: u8, c: Rgb) -> Result<()> {
        Key::all().try_for_each(|k| self.set(group, k, c))
    }

    /// All keys of a group with their colours, in layout order.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `group > 4`.
    pub fn group(&self, group: u8) -> Result<Vec<(Key, Rgb)>> {
        Key::all().map(|k| Ok((k, self.get(group, k)?))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_names_round_trip() {
        for e in Effect::ALL {
            assert_eq!(e.name().parse::<Effect>().unwrap(), e);
            assert_eq!(e.code().to_string().parse::<Effect>().unwrap(), e);
            assert_eq!(serde_json::to_string(&e).unwrap(), format!("\"{}\"", e.name()));
        }
        assert_eq!("Rainbow Circle".parse::<Effect>().unwrap(), Effect::RainbowCircle);
        assert_eq!(Effect::SineWave.label(), "Sine wave");
        assert!("22".parse::<Effect>().is_err());
    }

    #[test]
    fn config_fields() {
        let mut c = Config::from_bytes(&[0; CONFIG_LEN]).unwrap();
        assert_eq!(c.effect(), Effect::Off);
        c.set_effect(Effect::Custom);
        assert_eq!((c.effect(), c.raw[OFF_CUSTOM]), (Effect::Custom, 1));
        c.set_effect(Effect::Stars);
        assert_eq!((c.effect(), c.raw[OFF_CUSTOM], c.raw[OFF_MODE]), (Effect::Stars, 0, 8));
        c.set_custom_group(3).unwrap();
        assert_eq!((c.custom_group(), c.raw[OFF_GROUP]), (3, 0x23));
        assert!(c.set_custom_group(5).is_err());
        let s = EffectSettings { color: ColorChoice::Rainbow, speed: 3, brightness: 2 };
        c.set_settings(Effect::Stars, s).unwrap();
        assert_eq!(c.settings(Effect::Stars), Some(s));
        assert_eq!(&c.raw[0x1e + 14..0x1e + 16], &[7, 0x32]);
        assert!(c.set_settings(Effect::Off, s).is_err());
        assert!(c.set_settings(Effect::Stars, EffectSettings { speed: 5, ..s }).is_err());
        assert!(c.set_settings(Effect::Stars, EffectSettings { color: ColorChoice::Slot(7), ..s }).is_err());
        assert!(Config::from_bytes(&[0; 10]).is_err());
    }

    #[test]
    fn palettes_and_ledmap() {
        let mut p = Palettes::from_bytes(&[]);
        p.set(Effect::Static, 6, Rgb::new(1, 2, 3)).unwrap();
        assert_eq!(p.get(Effect::Static)[6], Rgb::new(1, 2, 3));
        assert_eq!(&p.raw[21 + 18..21 + 21], &[1, 2, 3]);
        assert!(p.set(Effect::Static, 7, Rgb::BLACK).is_err());

        let mut l = LedMap::from_bytes(&[]);
        let esc: Key = "ESC".parse().unwrap();
        l.fill(4, Rgb::new(9, 9, 9)).unwrap();
        l.set(4, esc, Rgb::new(10, 20, 30)).unwrap();
        assert_eq!(l.get(4, esc).unwrap(), Rgb::new(10, 20, 30));
        assert_eq!(l.get(3, esc).unwrap(), Rgb::BLACK);
        assert_eq!(l.group(4).unwrap().iter().filter(|(_, c)| *c == Rgb::new(9, 9, 9)).count(), 108);
        assert!(l.get(5, esc).is_err());
    }

    #[test]
    fn color_choice_serde() {
        assert_eq!(serde_json::from_str::<ColorChoice>("3").unwrap(), ColorChoice::Slot(3));
        assert_eq!(serde_json::from_str::<ColorChoice>("\"RAINBOW\"").unwrap(), ColorChoice::Rainbow);
        assert!(serde_json::from_str::<ColorChoice>("7").is_err());
        assert_eq!(serde_json::to_string(&ColorChoice::Rainbow).unwrap(), "\"rainbow\"");
    }
}
