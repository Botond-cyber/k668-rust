//! Key functions (what a key does) and the key matrix stored on the keyboard.
//!
//! A [`KeyAction`] parses from and prints as a small text grammar:
//!
//! | Text | Meaning |
//! |---|---|
//! | `A`, `F5`, `KP_1`, `ESC` | a key |
//! | `ctrl+c`, `ctrl+shift+esc` | a key with modifiers |
//! | `LSHIFT`, `RALT` | a modifier on its own |
//! | `media:volup`, `media:calc` | a media / consumer function ([`media_names`]) |
//! | `mouse:left` … `mouse:forward` | a mouse button |
//! | `macro:3`, `macro:3:hold` | on-board macro slot 1..=32, mode `once` (default), `hold` or `toggle` |
//! | `builtin:winlock` | a built-in keyboard function ([`builtin_names`]) |
//! | `fn`, `disabled`, `raw:0x0500000e` | the Fn key, no function, a raw firmware code |
//!
//! ```
//! use k668::KeyAction;
//! let a: KeyAction = "ctrl+shift+esc".parse().unwrap();
//! assert_eq!(a.to_string(), "LCTRL+LSHIFT+ESC");
//! assert_eq!(KeyAction::from_code(a.code()), a);
//! ```

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{invalid, Error, Result};
use crate::layout::Key;
use crate::macros::MAX_MACROS;
use crate::tables::{BUILTIN, MEDIA, MOD_BITS, MOUSE, USAGE};

#[rustfmt::skip]
const MOD_ALIASES: &[(&str, &str)] = &[
    ("CTRL", "LCTRL"), ("CONTROL", "LCTRL"), ("SHIFT", "LSHIFT"), ("ALT", "LALT"),
    ("WIN", "LWIN"), ("SUPER", "LWIN"), ("META", "LWIN"), ("GUI", "LWIN"), ("ALTGR", "RALT"),
];
#[rustfmt::skip]
const KEY_ALIASES: &[(&str, &str)] = &[
    ("RETURN", "ENTER"), ("ESCAPE", "ESC"), ("BKSP", "BACKSPACE"), ("DEL", "DELETE"),
    ("INS", "INSERT"), ("PAGEUP", "PGUP"), ("PAGEDOWN", "PGDN"), ("CAPS", "CAPSLOCK"),
    ("MENU", "APP"), ("PRTSC", "PRINTSCREEN"), ("`", "GRAVE"), ("-", "MINUS"), ("=", "EQUAL"),
    ("[", "LBRACKET"), ("]", "RBRACKET"), ("\\", "BACKSLASH"), (";", "SEMICOLON"),
    ("'", "QUOTE"), (",", "COMMA"), (".", "PERIOD"), ("/", "SLASH"),
];

fn lookup<V: Copy>(t: &[(&str, V)], k: &str) -> Option<V> {
    t.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)
}

fn rlookup<V: PartialEq>(t: &'static [(&'static str, V)], v: V) -> Option<&'static str> {
    t.iter().find(|(_, x)| *x == v).map(|(n, _)| *n)
}

/// Canonical upper-case key name, with aliases resolved (`"caps"` → `"CAPSLOCK"`, `"meta"` → `"LWIN"`).
#[must_use]
pub fn norm_key(name: &str) -> String {
    let raw = name.trim();
    let up = raw.to_ascii_uppercase();
    let n = lookup(MOD_ALIASES, &up).map_or(up, str::to_string);
    lookup(KEY_ALIASES, raw).or_else(|| lookup(KEY_ALIASES, &n)).map_or(n, str::to_string)
}

/// HID keyboard usage of a key name (`"A"` → `0x04`).
#[must_use]
pub fn usage_of(name: &str) -> Option<u8> {
    lookup(USAGE, &norm_key(name))
}

/// Name of a HID keyboard usage (`0x04` → `"A"`).
#[must_use]
pub fn usage_name(usage: u8) -> Option<&'static str> {
    rlookup(USAGE, usage)
}

/// Every key name accepted in a key action (for pickers in a UI).
pub fn key_names() -> impl Iterator<Item = &'static str> {
    USAGE.iter().map(|(n, _)| *n)
}

/// Media / consumer function names (`play`, `volup`, `calc` ...), as used after `media:`.
pub fn media_names() -> impl Iterator<Item = String> {
    MEDIA.iter().map(|(n, _)| n.to_ascii_lowercase())
}

/// Built-in keyboard function names (`winlock`, `brightness-up`, `group-1` ...), as used after `builtin:`.
///
/// They were found on the factory Fn layer. Some names are inferred from the key they sit on.
pub fn builtin_names() -> impl Iterator<Item = &'static str> {
    BUILTIN.iter().map(|(n, _)| *n)
}

/// Side-specific modifier bitmask, as used by the firmware and in USB boot reports.
///
/// For side-independent modifier sets (as in desktop shortcuts) see [`crate::shortcuts::ModSet`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods(pub u8);

impl Mods {
    /// No modifiers.
    pub const NONE: Mods = Mods(0);
    /// Left Ctrl.
    pub const LCTRL: Mods = Mods(0x01);
    /// Left Shift.
    pub const LSHIFT: Mods = Mods(0x02);
    /// Left Alt.
    pub const LALT: Mods = Mods(0x04);
    /// Left Meta / Super / Windows.
    pub const LWIN: Mods = Mods(0x08);
    /// Right Ctrl.
    pub const RCTRL: Mods = Mods(0x10);
    /// Right Shift.
    pub const RSHIFT: Mods = Mods(0x20);
    /// Right Alt / AltGr.
    pub const RALT: Mods = Mods(0x40);
    /// Right Meta / Super / Windows.
    pub const RWIN: Mods = Mods(0x80);

    /// True if every bit of `o` is set.
    #[must_use]
    pub fn contains(self, o: Mods) -> bool {
        self.0 & o.0 == o.0
    }
    /// Either Ctrl.
    #[must_use]
    pub fn ctrl(self) -> bool {
        self.0 & 0x11 != 0
    }
    /// Either Shift.
    #[must_use]
    pub fn shift(self) -> bool {
        self.0 & 0x22 != 0
    }
    /// Either Alt.
    #[must_use]
    pub fn alt(self) -> bool {
        self.0 & 0x44 != 0
    }
    /// Either Meta.
    #[must_use]
    pub fn meta(self) -> bool {
        self.0 & 0x88 != 0
    }
    /// Names of the set modifiers (`"LCTRL"`, `"RSHIFT"` ...), in a fixed order.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        MOD_BITS.iter().filter(move |(_, b)| self.0 & b != 0).map(|(n, _)| *n)
    }
}

impl std::ops::BitOr for Mods {
    type Output = Mods;
    fn bitor(self, o: Mods) -> Mods {
        Mods(self.0 | o.0)
    }
}

/// A mouse button a key can emulate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl MouseButton {
    /// All buttons.
    pub const ALL: [MouseButton; 5] = [Self::Left, Self::Right, Self::Middle, Self::Back, Self::Forward];

    /// Code used in the matrix and in macro events (`0xF0..=0xF4`).
    #[must_use]
    pub fn code(self) -> u8 {
        0xF0 + self as u8
    }

    /// Inverse of [`MouseButton::code`].
    #[must_use]
    pub fn from_code(c: u8) -> Option<Self> {
        Self::ALL.get(usize::from(c.wrapping_sub(0xF0))).copied()
    }

    /// `"left"`, `"right"`, `"middle"`, `"back"` or `"forward"`.
    #[must_use]
    pub fn name(self) -> &'static str {
        ["left", "right", "middle", "back", "forward"][self as usize]
    }

    /// Inverse of [`MouseButton::name`] (case-insensitive).
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        Self::from_code(lookup(MOUSE, &s.trim().to_ascii_uppercase())?)
    }
}

/// How a macro bound to a key runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MacroMode {
    /// Play the macro (its repeat count) once per press.
    #[default]
    Once,
    /// Repeat while the key is held.
    Hold,
    /// Repeat until any key is pressed.
    Toggle,
}

impl MacroMode {
    fn bits(self) -> u8 {
        match self {
            Self::Once => 1,
            Self::Hold => 2,
            Self::Toggle => 4,
        }
    }

    fn from_bits(b: u8) -> Option<Self> {
        match b {
            1 => Some(Self::Once),
            2 => Some(Self::Hold),
            4 => Some(Self::Toggle),
            _ => None,
        }
    }

    /// `"once"`, `"hold"` or `"toggle"`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Hold => "hold",
            Self::Toggle => "toggle",
        }
    }
}

/// What a key does. Parses from and serializes as the text grammar in the [module docs](self).
///
/// Every 32-bit firmware code maps to exactly one `KeyAction` ([`KeyAction::from_code`]); codes without a
/// friendlier meaning become [`KeyAction::Raw`], so nothing is lost when reading and writing back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyAction {
    /// The key does nothing.
    Disabled,
    /// A normal key, optionally with modifiers (`ctrl+shift+esc`).
    Key {
        /// Modifiers sent with the key.
        mods: Mods,
        /// HID keyboard usage of the key ([`usage_of`]).
        usage: u8,
    },
    /// A modifier key on its own (usage `0xE0..=0xE7`).
    Modifier(u8),
    /// A consumer-page usage (media keys, calculator, browser ...).
    Media(u16),
    /// A mouse button.
    Mouse(MouseButton),
    /// An on-board macro.
    Macro {
        /// Macro slot, 1..=32.
        slot: u8,
        /// How the macro runs.
        mode: MacroMode,
    },
    /// The Fn key.
    Fn,
    /// A built-in keyboard function (Win lock, brightness, colour group ...), as its raw firmware code.
    Builtin(u32),
    /// Any other firmware code, kept verbatim.
    Raw(u32),
}

impl KeyAction {
    /// A macro binding. Shorthand for `KeyAction::Macro { slot, mode }`.
    #[must_use]
    pub fn macro_slot(slot: u8, mode: MacroMode) -> Self {
        KeyAction::Macro { slot, mode }
    }

    /// True for [`KeyAction::Macro`].
    #[must_use]
    pub fn is_macro(&self) -> bool {
        matches!(self, KeyAction::Macro { .. })
    }

    /// Check that a hand-built action is encodable (macro slot, modifier and key usages in range).
    ///
    /// # Errors
    /// [`Error::Invalid`] describing the problem.
    pub fn validate(&self) -> Result<()> {
        match *self {
            KeyAction::Macro { slot, .. } if !(1..=MAX_MACROS).contains(&usize::from(slot)) => {
                invalid(format!("macro slot {slot} out of range 1..=32"))
            }
            KeyAction::Modifier(u) if !(0xE0..=0xE7).contains(&u) => {
                invalid(format!("usage {u:#04x} is not a modifier (0xe0..=0xe7)"))
            }
            KeyAction::Key { usage: 0, .. } => invalid("key usage 0 is not a key"),
            _ => Ok(()),
        }
    }

    /// The 32-bit firmware code.
    ///
    /// Layout (low byte = type): `0x00` key `usage<<24 | mods<<16`; `0x04` consumer `lo<<24 | hi<<16`;
    /// `0x06` modifier `usage<<24`; `0x07` mouse `button<<24`; `0x10` macro `(slot-1)<<24 | mode<<16`;
    /// `0x20` Fn. Built-in functions use types `0x0b`–`0x0e` and `0x12`.
    #[must_use]
    pub fn code(&self) -> u32 {
        match *self {
            KeyAction::Disabled => 0,
            KeyAction::Key { mods, usage } => u32::from(usage) << 24 | u32::from(mods.0) << 16,
            KeyAction::Modifier(u) => u32::from(u) << 24 | 0x06,
            KeyAction::Media(u) => u32::from(u & 0xFF) << 24 | u32::from(u >> 8) << 16 | 0x04,
            KeyAction::Mouse(b) => u32::from(b.code()) << 24 | 0x07,
            KeyAction::Macro { slot, mode } => {
                u32::from(slot.saturating_sub(1)) << 24 | u32::from(mode.bits()) << 16 | 0x10
            }
            KeyAction::Fn => 0x20,
            KeyAction::Builtin(c) | KeyAction::Raw(c) => c,
        }
    }

    /// Decode a 32-bit firmware code. Never fails: unknown codes become [`KeyAction::Raw`].
    #[must_use]
    pub fn from_code(code: u32) -> Self {
        let [t, _, b2, b3] = code.to_le_bytes();
        let raw = KeyAction::Raw(code);
        if code == 0 {
            return KeyAction::Disabled;
        }
        if rlookup(BUILTIN, code).is_some() {
            return KeyAction::Builtin(code);
        }
        match t {
            0x00 if code & 0xFF00 == 0 && usage_name(b3).is_some() => KeyAction::Key { mods: Mods(b2), usage: b3 },
            0x06 if (0xE0..=0xE7).contains(&b3) && code & 0x00FF_FF00 == 0 => KeyAction::Modifier(b3),
            0x04 if code & 0xFF00 == 0 => {
                let u = u16::from(b3) | u16::from(b2) << 8;
                if rlookup(MEDIA, u).is_some() {
                    KeyAction::Media(u)
                } else {
                    raw
                }
            }
            0x07 if code & 0x00FF_FF00 == 0 => MouseButton::from_code(b3).map_or(raw, KeyAction::Mouse),
            0x10 if code & 0xFF00 == 0 && usize::from(b3) < MAX_MACROS => {
                MacroMode::from_bits(b2).map_or(raw, |mode| KeyAction::Macro { slot: b3 + 1, mode })
            }
            0x20 if code == 0x20 => KeyAction::Fn,
            _ => raw,
        }
    }
}

impl fmt::Display for KeyAction {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let raw = |f: &mut fmt::Formatter| write!(f, "raw:{:#010x}", self.code());
        match *self {
            KeyAction::Disabled => f.write_str("disabled"),
            KeyAction::Key { mods, usage } => match usage_name(usage) {
                Some(n) => {
                    for m in mods.names() {
                        write!(f, "{m}+")?;
                    }
                    f.write_str(n)
                }
                None => raw(f),
            },
            KeyAction::Modifier(u) => match usage_name(u).filter(|_| (0xE0..=0xE7).contains(&u)) {
                Some(n) => f.write_str(n),
                None => raw(f),
            },
            KeyAction::Media(u) => match rlookup(MEDIA, u) {
                Some(n) => write!(f, "media:{}", n.to_ascii_lowercase()),
                None => raw(f),
            },
            KeyAction::Mouse(b) => write!(f, "mouse:{}", b.name()),
            KeyAction::Macro { slot, mode } => write!(f, "macro:{slot}:{}", mode.name()),
            KeyAction::Fn => f.write_str("fn"),
            KeyAction::Builtin(c) => match rlookup(BUILTIN, c) {
                Some(n) => write!(f, "builtin:{n}"),
                None => raw(f),
            },
            KeyAction::Raw(_) => raw(f),
        }
    }
}

fn parse_raw(r: &str) -> Result<u32> {
    let v = match r.strip_prefix("0x").or_else(|| r.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16),
        None => r.parse(),
    };
    v.map_err(|_| Error::Invalid(format!("bad raw code {r:?}")))
}

fn parse_macro(spec: &str, rest: &str) -> Result<KeyAction> {
    let mut it = rest.split(':');
    let slot: u8 = it
        .next()
        .unwrap_or("")
        .trim()
        .trim_start_matches('#')
        .parse()
        .map_err(|_| Error::Invalid(format!("bad macro slot in {spec:?} (use macro:1..32[:once|hold|toggle])")))?;
    let mode = match it.next().map(|m| m.trim().to_ascii_lowercase()).as_deref() {
        None | Some("once") => MacroMode::Once,
        Some("hold") => MacroMode::Hold,
        Some("toggle") => MacroMode::Toggle,
        Some(m) => return invalid(format!("unknown macro mode {m:?} (use once, hold or toggle)")),
    };
    if it.next().is_some() {
        return invalid(format!("bad macro binding {spec:?}"));
    }
    let a = KeyAction::Macro { slot, mode };
    a.validate()?;
    Ok(a)
}

fn parse_combo(s: &str) -> Result<KeyAction> {
    let parts: Vec<String> = s.split('+').map(norm_key).collect();
    let (key, mods) = parts.split_last().ok_or_else(|| Error::Invalid("empty key action".into()))?;
    if key.is_empty() {
        return invalid(format!("missing key in {s:?}"));
    }
    if mods.is_empty() {
        if let Some(u) = lookup(USAGE, key).filter(|u| (0xE0..=0xE7).contains(u)) {
            return Ok(KeyAction::Modifier(u));
        }
    }
    let mut mask = 0;
    for m in mods {
        mask |= lookup(MOD_BITS, m).ok_or_else(|| Error::Invalid(format!("unknown modifier {m:?}")))?;
    }
    let usage = lookup(USAGE, key).ok_or_else(|| Error::Invalid(format!("unknown key {key:?}")))?;
    Ok(KeyAction::Key { mods: Mods(mask), usage })
}

impl FromStr for KeyAction {
    type Err = Error;

    fn from_str(spec: &str) -> Result<Self> {
        let s = spec.trim();
        let (prefix, rest) = match s.split_once(':') {
            Some((p, r)) => (p.trim().to_ascii_lowercase(), r.trim()),
            None => (String::new(), s),
        };
        match prefix.as_str() {
            "" => match s.to_ascii_lowercase().as_str() {
                "disabled" | "none" | "off" => Ok(KeyAction::Disabled),
                "fn" => Ok(KeyAction::Fn),
                _ => parse_combo(s),
            },
            "builtin" => lookup(BUILTIN, &rest.to_ascii_lowercase())
                .map(KeyAction::Builtin)
                .ok_or_else(|| Error::Invalid(format!("unknown builtin {rest:?}"))),
            "raw" => parse_raw(rest).map(KeyAction::from_code),
            "media" => lookup(MEDIA, &rest.to_ascii_uppercase())
                .map(KeyAction::Media)
                .ok_or_else(|| Error::Invalid(format!("unknown media function {rest:?}"))),
            "mouse" => MouseButton::from_name(rest)
                .map(KeyAction::Mouse)
                .ok_or_else(|| Error::Invalid(format!("unknown mouse button {rest:?}"))),
            "macro" => parse_macro(s, rest),
            // `;` and other punctuation keys can't contain ':', so anything else is an unknown prefix
            _ => invalid(format!("unknown key action {spec:?}")),
        }
    }
}

impl Serialize for KeyAction {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for KeyAction {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Which layer of a key: what it does normally, or with Fn held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    /// The normal function.
    #[default]
    Base,
    /// The function with Fn held.
    Fn,
}

/// One key's functions, as returned by [`crate::K668::key_bindings`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBinding {
    /// The physical key.
    pub key: Key,
    /// Its normal function.
    pub base: KeyAction,
    /// Its Fn-layer function, or `None` when it has none.
    pub fn_layer: Option<KeyAction>,
}

/// Start of the table of normal functions for keys that also have an Fn function.
pub const FN_BASE: usize = 0x84;
/// Start of the table of Fn-layer functions.
pub const FN_LAYER: usize = 0xB4;
/// Number of entries in each Fn table.
pub const FN_SLOTS: usize = 0x30;
/// Size of the key matrix block in bytes.
pub const KEY_MATRIX_LEN: usize = 1024;

/// The 1024-byte key matrix block: 256 little-endian `u32` codes.
///
/// Entries `0..0x84` are indexed by [`Key::matrix_index`]. A key that also has an Fn function holds a
/// pointer `n << 24 | 2` there; its normal function then lives at `FN_BASE + n` and its Fn function at
/// `FN_LAYER + n`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyMatrix {
    /// The raw codes.
    pub raw: [u32; 256],
}

impl KeyMatrix {
    /// Parse the block.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `b` is shorter than 1024 bytes.
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let b = b.get(..KEY_MATRIX_LEN).ok_or_else(|| Error::Invalid("key matrix needs 1024 bytes".into()))?;
        let mut raw = [0u32; 256];
        for (dst, c) in raw.iter_mut().zip(b.chunks_exact(4)) {
            *dst = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        }
        Ok(KeyMatrix { raw })
    }

    /// Serialize the block.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.raw.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn fn_slot(&self, key: Key) -> Option<usize> {
        let v = self.raw[key.matrix_index()];
        let n = (v >> 24) as usize;
        (v & 0xFF == 0x02 && n < FN_SLOTS).then_some(n)
    }

    /// True if the key has an Fn-layer function.
    #[must_use]
    pub fn has_fn_layer(&self, key: Key) -> bool {
        self.fn_slot(key).is_some()
    }

    /// Raw code on a layer (`None` for the Fn layer of a key without one).
    #[must_use]
    pub fn code(&self, key: Key, layer: Layer) -> Option<u32> {
        match (self.fn_slot(key), layer) {
            (Some(n), Layer::Base) => Some(self.raw[FN_BASE + n]),
            (Some(n), Layer::Fn) => Some(self.raw[FN_LAYER + n]),
            (None, Layer::Base) => Some(self.raw[key.matrix_index()]),
            (None, Layer::Fn) => None,
        }
    }

    /// Decoded function on a layer (`None` for the Fn layer of a key without one).
    #[must_use]
    pub fn get(&self, key: Key, layer: Layer) -> Option<KeyAction> {
        self.code(key, layer).map(KeyAction::from_code)
    }

    /// Both layers of a key.
    #[must_use]
    pub fn binding(&self, key: Key) -> KeyBinding {
        KeyBinding {
            key,
            base: self.get(key, Layer::Base).unwrap_or(KeyAction::Disabled),
            fn_layer: self.get(key, Layer::Fn),
        }
    }

    /// Set a key's function. Returns `true` if the key's Fn-layer function had to be removed.
    ///
    /// That happens for a macro on the base layer of a key that also has an Fn function: the firmware only
    /// runs macros placed directly in the main matrix, so the pointer to the Fn tables is replaced.
    ///
    /// # Errors
    /// [`Error::Invalid`] if the action fails [`KeyAction::validate`], or if a new Fn-layer function is
    /// needed and all 48 Fn slots are used.
    pub fn set(&mut self, key: Key, layer: Layer, action: KeyAction) -> Result<bool> {
        action.validate()?;
        let m = key.matrix_index();
        let code = action.code();
        match (layer, self.fn_slot(key)) {
            (Layer::Base, Some(_)) if action.is_macro() => {
                self.raw[m] = code;
                return Ok(true);
            }
            (Layer::Base, Some(n)) => self.raw[FN_BASE + n] = code,
            (Layer::Base, None) => self.raw[m] = code,
            (Layer::Fn, Some(n)) => self.raw[FN_LAYER + n] = code,
            (Layer::Fn, None) => {
                let used: Vec<usize> = (0..FN_BASE)
                    .filter_map(|i| Key::from_matrix(u8::try_from(i).ok()?).and_then(|k| self.fn_slot(k)))
                    .collect();
                let n = (0..FN_SLOTS)
                    .find(|i| !used.contains(i))
                    .ok_or_else(|| Error::Invalid("no free Fn slots".into()))?;
                self.raw[FN_BASE + n] = self.raw[m];
                #[allow(clippy::cast_possible_truncation)] // n < FN_SLOTS (48)
                let pointer = (n as u32) << 24 | 0x02;
                self.raw[m] = pointer;
                self.raw[FN_LAYER + n] = code;
            }
        }
        Ok(false)
    }

    /// Copy one key (both layers) from another matrix, such as the factory one.
    pub fn reset_key(&mut self, key: Key, original: &KeyMatrix) {
        let m = key.matrix_index();
        self.raw[m] = original.raw[m];
        if let Some(n) = original.fn_slot(key) {
            self.raw[FN_BASE + n] = original.raw[FN_BASE + n];
            self.raw[FN_LAYER + n] = original.raw[FN_LAYER + n];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(n: &str) -> Key {
        n.parse().unwrap()
    }

    #[test]
    fn grammar() {
        let cases = [
            ("a", "A"),
            ("Ctrl+C", "LCTRL+C"),
            ("win+l", "LWIN+L"),
            ("shift", "LSHIFT"),
            ("ctrl+=", "LCTRL+EQUAL"),
            ("media:VolUp", "media:volup"),
            ("mouse:back", "mouse:back"),
            ("macro:3", "macro:3:once"),
            ("macro:#32:toggle", "macro:32:toggle"),
            ("builtin:winlock", "builtin:winlock"),
            ("FN", "fn"),
            ("none", "disabled"),
            ("raw:0x0500000e", "builtin:fn+esc"),
            ("raw:0xdeadbeef", "raw:0xdeadbeef"),
        ];
        for (input, want) in cases {
            let a: KeyAction = input.parse().unwrap_or_else(|e| panic!("{input}: {e}"));
            assert_eq!(a.to_string(), want, "{input}");
            assert_eq!(a.to_string().parse::<KeyAction>().unwrap(), a);
        }
        for bad in ["", "ctrl+", "foo", "hyper+a", "macro:0", "macro:33", "macro:1:never", "media:nope", "x:y"] {
            assert!(bad.parse::<KeyAction>().is_err(), "{bad:?} should fail");
        }
    }

    #[test]
    fn invalid_hand_built_actions_are_rejected() {
        let mut m = KeyMatrix { raw: [0; 256] };
        assert!(m.set(k("A"), Layer::Base, KeyAction::Macro { slot: 0, mode: MacroMode::Once }).is_err());
        assert!(m.set(k("A"), Layer::Base, KeyAction::Modifier(0x04)).is_err());
        assert_eq!(KeyAction::Modifier(0x04).to_string(), "raw:0x04000006");
    }

    #[test]
    fn fn_layer_allocation_and_reset() {
        let mut m = KeyMatrix { raw: [0; 256] };
        m.raw[k("A").matrix_index()] = "A".parse::<KeyAction>().unwrap().code();
        let orig = m.clone();
        assert!(!m.has_fn_layer(k("A")));
        assert!(!m.set(k("A"), Layer::Fn, "media:play".parse().unwrap()).unwrap());
        assert!(m.has_fn_layer(k("A")));
        assert_eq!(m.binding(k("A")).base.to_string(), "A");
        assert_eq!(m.binding(k("A")).fn_layer.unwrap().to_string(), "media:play");
        // a second key gets a different slot
        m.set(k("B"), Layer::Fn, "media:next".parse().unwrap()).unwrap();
        assert_eq!(m.get(k("A"), Layer::Fn).unwrap().to_string(), "media:play");
        // base-layer remap goes through the pointer
        m.set(k("A"), Layer::Base, "Z".parse().unwrap()).unwrap();
        assert_eq!(m.get(k("A"), Layer::Base).unwrap().to_string(), "Z");
        // macros replace the pointer
        assert!(m.set(k("A"), Layer::Base, "macro:1".parse().unwrap()).unwrap());
        assert!(!m.has_fn_layer(k("A")));
        m.reset_key(k("A"), &orig);
        assert_eq!(m.get(k("A"), Layer::Base).unwrap().to_string(), "A");
        assert_eq!(KeyMatrix::from_bytes(&m.to_bytes()).unwrap(), m);
        assert!(KeyMatrix::from_bytes(&[0; 10]).is_err());
    }
}
