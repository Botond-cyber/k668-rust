//! Macros stored on the keyboard: 32 slots of 128 bytes.
//!
//! ```
//! use k668::Macro;
//! let copy_paste = Macro::parse("ctrl+c, 200ms, ctrl+v").unwrap();
//! let greeting = Macro::text("Hi!").unwrap().with_repeat(2);
//! let bytes = copy_paste.encode().unwrap();
//! assert_eq!(Macro::decode(&bytes), Some(copy_paste));
//! # let _ = greeting;
//! ```
//!
//! # Byte format
//!
//! `[0x00, repeat, event…]`, zero-padded. A short event is `[0x80 × released | delay, usage]` with the delay
//! in 3..=127 ms. A longer delay `d` takes six bytes:
//! `[0x80 × released | max(d % 100, 3), usage, 0x00, 0x03, (d / 100) >> 8, (d / 100) & 0xff]`.
//! This matches `StMacro_To_HdMacro` in the vendor driver. Delays are therefore stored with about 3 ms of
//! precision; the minimum is 3 ms and the maximum about 109 minutes.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{invalid, Error, Result};
use crate::keys::{usage_name, usage_of, MouseButton};

/// Size of one macro slot in bytes.
pub const MACRO_SIZE: usize = 128;
/// Number of macro slots.
pub const MAX_MACROS: usize = 32;
/// Size of all macro slots together in bytes.
pub const MACRO_BLOB_LEN: usize = MACRO_SIZE * MAX_MACROS;
/// Shortest delay the firmware format stores.
pub const MIN_DELAY_MS: u32 = 3;
/// Longest delay the firmware format stores.
pub const MAX_DELAY_MS: u32 = 0xFFFF * 100 + 99;

const HEADER_LEN: usize = 2;
const SHORT_LIMIT: usize = 0x7E;
const LONG_LIMIT: usize = 0x7A;

/// A key or mouse button inside a macro. Serializes as `"A"`, `"LSHIFT"` or `"mouse:left"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MacroKey {
    /// A HID keyboard usage ([`usage_of`]).
    Key(u8),
    /// A mouse button.
    Mouse(MouseButton),
}

impl MacroKey {
    fn code(self) -> u8 {
        match self {
            MacroKey::Key(u) => u,
            MacroKey::Mouse(b) => b.code(),
        }
    }

    fn from_code(c: u8) -> Self {
        MouseButton::from_code(c).map_or(MacroKey::Key(c), MacroKey::Mouse)
    }
}

impl FromStr for MacroKey {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let t = s.trim();
        if let Some((p, b)) = t.split_once(':') {
            if p.eq_ignore_ascii_case("mouse") {
                return MouseButton::from_name(b)
                    .map(MacroKey::Mouse)
                    .ok_or_else(|| Error::Invalid(format!("unknown mouse button {s:?}")));
            }
        }
        usage_of(t).map(MacroKey::Key).ok_or_else(|| Error::Invalid(format!("unknown key {s:?}")))
    }
}

impl fmt::Display for MacroKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            MacroKey::Mouse(b) => write!(f, "mouse:{}", b.name()),
            MacroKey::Key(u) => match usage_name(*u) {
                Some(n) => f.write_str(n),
                None => write!(f, "usage_{u:#04x}"),
            },
        }
    }
}

impl Serialize for MacroKey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for MacroKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Press or release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyState {
    /// Pressed.
    Down,
    /// Released.
    Up,
}

/// One step of a macro: press or release a key, then wait `delay_ms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MacroEvent {
    /// Press or release.
    pub action: KeyState,
    /// The key or button.
    pub key: MacroKey,
    /// Pause after this event.
    pub delay_ms: u32,
}

impl MacroEvent {
    /// A press.
    #[must_use]
    pub fn down(key: MacroKey, delay_ms: u32) -> Self {
        MacroEvent { action: KeyState::Down, key, delay_ms }
    }

    /// A release.
    #[must_use]
    pub fn up(key: MacroKey, delay_ms: u32) -> Self {
        MacroEvent { action: KeyState::Up, key, delay_ms }
    }

    /// Bytes this event takes in the firmware format.
    fn encoded_len(&self) -> usize {
        if self.delay_ms <= 0x7F {
            2
        } else {
            6
        }
    }
}

/// A macro: a list of events played `repeat` times.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    /// Times to play per trigger, 1..=255.
    pub repeat: u8,
    /// The events, in order.
    pub events: Vec<MacroEvent>,
}

impl Default for Macro {
    fn default() -> Self {
        Macro { repeat: 1, events: Vec::new() }
    }
}

#[rustfmt::skip]
const SHIFTED: &[(char, &str)] = &[
    ('!', "1"), ('@', "2"), ('#', "3"), ('$', "4"), ('%', "5"), ('^', "6"), ('&', "7"), ('*', "8"), ('(', "9"),
    (')', "0"), ('_', "MINUS"), ('+', "EQUAL"), ('{', "LBRACKET"), ('}', "RBRACKET"), ('|', "BACKSLASH"),
    (':', "SEMICOLON"), ('"', "QUOTE"), ('<', "COMMA"), ('>', "PERIOD"), ('?', "SLASH"), ('~', "GRAVE"),
];
#[rustfmt::skip]
const PLAIN: &[(char, &str)] = &[
    (' ', "SPACE"), ('\n', "ENTER"), ('\t', "TAB"), ('-', "MINUS"), ('=', "EQUAL"), ('[', "LBRACKET"),
    (']', "RBRACKET"), ('\\', "BACKSLASH"), (';', "SEMICOLON"), ('\'', "QUOTE"), (',', "COMMA"), ('.', "PERIOD"),
    ('/', "SLASH"), ('`', "GRAVE"),
];

/// Key for a built-in name. Only called with names from the tables above.
fn known(name: &str) -> MacroKey {
    MacroKey::Key(usage_of(name).unwrap_or_else(|| unreachable!("{name} is in the usage table")))
}

impl Macro {
    /// An empty macro that plays once.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set how many times the macro plays per trigger (0 is treated as 1).
    #[must_use]
    pub fn with_repeat(mut self, n: u8) -> Self {
        self.repeat = n.max(1);
        self
    }

    /// Append a press and release of `k`, with `delay_ms` after each.
    #[must_use]
    pub fn tap(mut self, k: MacroKey, delay_ms: u32) -> Self {
        self.events.push(MacroEvent::down(k, delay_ms));
        self.events.push(MacroEvent::up(k, delay_ms));
        self
    }

    /// Append one event.
    #[must_use]
    pub fn push(mut self, ev: MacroEvent) -> Self {
        self.events.push(ev);
        self
    }

    /// A macro that types `s` on a US layout (letters, digits, punctuation, space, newline, tab), 10 ms per event.
    ///
    /// # Errors
    /// [`Error::Invalid`] for characters a US keyboard can't type.
    pub fn text(s: &str) -> Result<Self> {
        Self::text_with_delay(s, 10)
    }

    /// Like [`Macro::text`] with a custom delay per event.
    ///
    /// # Errors
    /// [`Error::Invalid`] for characters a US keyboard can't type.
    pub fn text_with_delay(s: &str, delay_ms: u32) -> Result<Self> {
        let mut m = Macro::new();
        for ch in s.chars() {
            let keys: Vec<MacroKey> = if ch.is_ascii_alphanumeric() {
                let k = known(&ch.to_ascii_uppercase().to_string());
                if ch.is_ascii_uppercase() {
                    vec![known("LSHIFT"), k]
                } else {
                    vec![k]
                }
            } else if let Some((_, n)) = SHIFTED.iter().find(|(c, _)| *c == ch) {
                vec![known("LSHIFT"), known(n)]
            } else if let Some((_, n)) = PLAIN.iter().find(|(c, _)| *c == ch) {
                vec![known(n)]
            } else {
                return invalid(format!("cannot type {ch:?} with a macro"));
            };
            m.push_chord(&keys, delay_ms);
        }
        Ok(m)
    }

    /// Parse a sequence such as `"ctrl+c, 200ms, ctrl+v"`, with 15 ms between events.
    ///
    /// Comma-separated tokens:
    /// - `ctrl+c`: keys pressed in order and released in reverse
    /// - `down:KEY`, `up:KEY`: a single press or release
    /// - `mouse:left`: a click
    /// - `200ms`: sets the delay after the previous event
    ///
    /// # Errors
    /// [`Error::Invalid`] for unknown keys or a delay with no event before it.
    pub fn parse(s: &str) -> Result<Self> {
        Self::parse_with_delay(s, 15)
    }

    /// Like [`Macro::parse`] with a custom default delay.
    ///
    /// # Errors
    /// [`Error::Invalid`] for unknown keys or a delay with no event before it.
    pub fn parse_with_delay(s: &str, delay_ms: u32) -> Result<Self> {
        let mut m = Macro::new();
        for tok in s.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            let low = tok.to_ascii_lowercase();
            if let Some(Ok(d)) = low.strip_suffix("ms").map(|n| n.trim().parse::<u32>()) {
                match m.events.last_mut() {
                    Some(e) => e.delay_ms = d,
                    None => return invalid("a delay must follow an action"),
                }
            } else if let Some(k) = low.strip_prefix("down:") {
                m.events.push(MacroEvent::down(k.parse()?, delay_ms));
            } else if let Some(k) = low.strip_prefix("up:") {
                m.events.push(MacroEvent::up(k.parse()?, delay_ms));
            } else if low.starts_with("mouse:") {
                m.push_chord(&[tok.parse()?], delay_ms);
            } else {
                let keys = tok.split('+').map(str::parse).collect::<Result<Vec<MacroKey>>>()?;
                m.push_chord(&keys, delay_ms);
            }
        }
        Ok(m)
    }

    fn push_chord(&mut self, keys: &[MacroKey], delay_ms: u32) {
        self.events.extend(keys.iter().map(|k| MacroEvent::down(*k, delay_ms)));
        self.events.extend(keys.iter().rev().map(|k| MacroEvent::up(*k, delay_ms)));
    }

    /// Whether the macro fits in one 128-byte slot.
    #[must_use]
    pub fn fits(&self) -> bool {
        self.encode().is_ok()
    }

    /// Encode into the 128-byte firmware format (see the [module docs](self)).
    ///
    /// # Errors
    /// [`Error::Invalid`] if the macro is empty or doesn't fit in one slot (about 62 short events).
    pub fn encode(&self) -> Result<[u8; MACRO_SIZE]> {
        if self.events.is_empty() {
            return invalid("a macro needs at least one event");
        }
        let mut out = [0u8; MACRO_SIZE];
        out[1] = self.repeat.max(1);
        let mut p = HEADER_LEN;
        for e in &self.events {
            let limit = if e.encoded_len() == 2 { SHORT_LIMIT } else { LONG_LIMIT };
            if p + 2 > limit {
                return invalid("macro too long for one slot (about 62 events)");
            }
            let flag = if e.action == KeyState::Up { 0x80 } else { 0 };
            let d = e.delay_ms.clamp(MIN_DELAY_MS, MAX_DELAY_MS);
            out[p + 1] = e.key.code();
            if e.encoded_len() == 2 {
                out[p] = flag | low_byte(d);
            } else {
                let [lo, hi, ..] = (d / 100).to_le_bytes();
                out[p] = flag | low_byte((d % 100).max(MIN_DELAY_MS));
                out[p + 2..p + 6].copy_from_slice(&[0x00, 0x03, hi, lo]);
            }
            p += e.encoded_len();
        }
        Ok(out)
    }

    /// Decode a 128-byte slot. Returns `None` for an empty slot or input shorter than 128 bytes.
    ///
    /// An extended-delay block is `00 tt hi lo`. The vendor driver always writes `tt = 03`, meaning units of
    /// 100 ms. Factory data also contains `tt = 04`, whose meaning is unknown; it's decoded the same way.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Macro> {
        let b = b.get(..MACRO_SIZE)?;
        let mut m = Macro { repeat: b[1].max(1), events: Vec::new() };
        let mut p = HEADER_LEN;
        while p + 1 < MACRO_SIZE {
            let (b0, usage) = (b[p], b[p + 1]);
            if b0 == 0 && usage == 0 {
                break;
            }
            let action = if b0 & 0x80 == 0 { KeyState::Down } else { KeyState::Up };
            let low = u32::from(b0 & 0x7F);
            let delay_ms = if p + 5 < MACRO_SIZE && b[p + 2] == 0 && b[p + 3] != 0 {
                let hundreds = u32::from(u16::from_be_bytes([b[p + 4], b[p + 5]]));
                p += 6;
                // the encoder writes max(d % 100, 3), so a low part of 3 most likely meant 0..=3
                hundreds * 100 + if low == MIN_DELAY_MS && hundreds > 0 { 0 } else { low }
            } else {
                p += 2;
                low
            };
            m.events.push(MacroEvent { action, key: MacroKey::from_code(usage), delay_ms });
        }
        (!m.events.is_empty()).then_some(m)
    }
}

/// Low 7 bits of a delay (callers guarantee `d <= 127`).
fn low_byte(d: u32) -> u8 {
    u8::try_from(d & 0x7F).unwrap_or_else(|_| unreachable!("masked to 7 bits"))
}

impl fmt::Display for Macro {
    /// `down:LSHIFT 10ms, down:H 10ms, ...`
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (i, e) in self.events.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            let a = if e.action == KeyState::Down { "down" } else { "up" };
            write!(f, "{a}:{} {}ms", e.key, e.delay_ms)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_sequence() {
        let m = Macro::parse("ctrl+c, 200ms, mouse:left, down:a, up:A, 5ms").unwrap();
        assert_eq!(
            m.to_string(),
            "down:LCTRL 15ms, down:C 15ms, up:C 15ms, up:LCTRL 200ms, down:mouse:left 15ms, up:mouse:left 15ms, \
             down:A 15ms, up:A 5ms"
        );
        assert!(Macro::parse("100ms, a").is_err());
        assert!(Macro::parse("ctrl+nope").is_err());
    }

    #[test]
    fn text_typing() {
        let m = Macro::text("aB!").unwrap();
        assert_eq!(
            m.to_string(),
            "down:A 10ms, up:A 10ms, down:LSHIFT 10ms, down:B 10ms, up:B 10ms, up:LSHIFT 10ms, \
             down:LSHIFT 10ms, down:1 10ms, up:1 10ms, up:LSHIFT 10ms"
        );
        assert!(Macro::text("é").is_err());
    }

    #[test]
    fn encode_layout_and_round_trip() {
        let a = known("A");
        let m = Macro::new().with_repeat(3).push(MacroEvent::down(a, 1)).push(MacroEvent::up(a, 2500));
        let b = m.encode().unwrap();
        assert_eq!(&b[..10], &[0x00, 3, 0x03, 0x04, 0x83, 0x04, 0x00, 0x03, 0x00, 25]);
        let d = Macro::decode(&b).unwrap();
        assert_eq!(d.events[0].delay_ms, 3); // clamped to the minimum
        assert_eq!(d.events[1].delay_ms, 2500);
        let exact = Macro::new().push(MacroEvent::down(a, 1234)).push(MacroEvent::up(a, 127));
        assert_eq!(Macro::decode(&exact.encode().unwrap()), Some(exact));
    }

    #[test]
    fn limits() {
        let a = known("A");
        assert!(Macro::new().encode().is_err());
        let full = (0..62).fold(Macro::new(), |m, _| m.push(MacroEvent::down(a, 10)));
        assert!(full.fits());
        assert!(!full.clone().push(MacroEvent::down(a, 10)).fits());
        assert!(!(0..21).fold(Macro::new(), |m, _| m.push(MacroEvent::down(a, 1000))).fits());
        assert_eq!(Macro::decode(&[0; MACRO_SIZE]), None);
        assert_eq!(Macro::decode(&[0; 10]), None);
    }

    #[test]
    fn serde_shape() {
        let m = Macro::parse("a").unwrap();
        let j = serde_json::to_string(&m).unwrap();
        assert_eq!(
            j,
            r#"{"repeat":1,"events":[{"action":"down","key":"A","delay_ms":15},{"action":"up","key":"A","delay_ms":15}]}"#
        );
        assert_eq!(serde_json::from_str::<Macro>(&j).unwrap(), m);
    }
}
