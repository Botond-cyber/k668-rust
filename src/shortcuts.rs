//! KDE Plasma global shortcuts (`~/.config/kglobalshortcutsrc`).
//!
//! ```
//! use k668::shortcuts::parse_kde;
//! let s = parse_kde("[kwin]\nWindow Close=Alt+F4,Alt+F4,Close Window\n");
//! assert_eq!(s[0].key.name(), "F4");
//! assert!(s[0].mods.alt);
//! ```

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::layout::Key;

/// A side-independent set of modifiers, as used in desktop shortcuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ModSet {
    /// Ctrl.
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt.
    pub alt: bool,
    /// Meta / Super.
    pub meta: bool,
}

impl ModSet {
    fn bits(self) -> u8 {
        u8::from(self.ctrl) | u8::from(self.shift) << 1 | u8::from(self.alt) << 2 | u8::from(self.meta) << 3
    }

    /// From the modifier byte of a USB boot-keyboard report (left and right sides merged).
    #[must_use]
    pub fn from_report(b: u8) -> Self {
        ModSet { ctrl: b & 0x11 != 0, shift: b & 0x22 != 0, alt: b & 0x44 != 0, meta: b & 0x88 != 0 }
    }
    /// True if every modifier in `self` is also in `other`.
    #[must_use]
    pub fn is_subset(self, other: ModSet) -> bool {
        self.bits() & !other.bits() == 0
    }
    /// The same set with Meta removed.
    #[must_use]
    pub fn without_meta(self) -> Self {
        ModSet { meta: false, ..self }
    }
}

/// One shortcut that ends in a key of the K668.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    /// Modifiers to hold.
    pub mods: ModSet,
    /// The key to press.
    pub key: Key,
    /// Action description and component, e.g. `"Lock Session (ksmserver)"`.
    pub description: String,
}

/// Path of `kglobalshortcutsrc` (`$XDG_CONFIG_HOME`, or `~/.config`).
#[must_use]
pub fn kde_file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default()
        .join("kglobalshortcutsrc")
}

#[rustfmt::skip]
const QT_KEYS: &[(&str, &str)] = &[
    ("ESC", "ESC"), ("ESCAPE", "ESC"), ("TAB", "TAB"), ("BACKTAB", "TAB"), ("BACKSPACE", "BACKSPACE"),
    ("RETURN", "ENTER"), ("ENTER", "ENTER"), ("INS", "INSERT"), ("INSERT", "INSERT"), ("DEL", "DELETE"),
    ("DELETE", "DELETE"), ("PAUSE", "PAUSE"), ("PRINT", "PRINTSCREEN"), ("SYSREQ", "PRINTSCREEN"),
    ("HOME", "HOME"), ("END", "END"), ("LEFT", "LEFT"), ("UP", "UP"), ("RIGHT", "RIGHT"), ("DOWN", "DOWN"),
    ("PGUP", "PGUP"), ("PAGEUP", "PGUP"), ("PGDOWN", "PGDN"), ("PAGEDOWN", "PGDN"), ("SPACE", "SPACE"),
    ("CAPSLOCK", "CAPSLOCK"), ("NUMLOCK", "NUMLOCK"), ("SCROLLLOCK", "SCROLLLOCK"), ("MENU", "APP"),
    ("VOLUME MUTE", "MUTE"), ("CALCULATOR", "CALC"),
    ("`", "GRAVE"), ("-", "MINUS"), ("=", "EQUAL"), ("[", "LBRACKET"), ("]", "RBRACKET"), ("\\", "BACKSLASH"),
    (";", "SEMICOLON"), ("'", "QUOTE"), (",", "COMMA"), (".", "PERIOD"), ("/", "SLASH"),
];
#[rustfmt::skip]
const SHIFTED: &[(&str, &str)] = &[
    ("~", "GRAVE"), ("!", "1"), ("@", "2"), ("#", "3"), ("$", "4"), ("%", "5"), ("^", "6"), ("&", "7"),
    ("*", "8"), ("(", "9"), (")", "0"), ("_", "MINUS"), ("+", "EQUAL"), ("{", "LBRACKET"), ("}", "RBRACKET"),
    ("|", "BACKSLASH"), (":", "SEMICOLON"), ("\"", "QUOTE"), ("<", "COMMA"), (">", "PERIOD"), ("?", "SLASH"),
];
#[rustfmt::skip]
const KEYPAD: &[(&str, &str)] = &[
    ("0", "KP_0"), ("1", "KP_1"), ("2", "KP_2"), ("3", "KP_3"), ("4", "KP_4"), ("5", "KP_5"), ("6", "KP_6"),
    ("7", "KP_7"), ("8", "KP_8"), ("9", "KP_9"), ("/", "KP_DIVIDE"), ("*", "KP_MULTIPLY"), ("-", "KP_MINUS"),
    ("+", "KP_PLUS"), (".", "KP_DECIMAL"), ("ENTER", "KP_ENTER"),
];

fn find(t: &[(&str, &'static str)], k: &str) -> Option<&'static str> {
    t.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)
}

/// Parse one Qt key chord: `"Meta+Alt+K"` → (meta + alt, `K`).
///
/// Returns `None` for multi-chord sequences, `none`, and keys the K668 doesn't have. Shifted symbols such as
/// `Meta+!` become `Meta+Shift+1`.
#[must_use]
pub fn parse_chord(chord: &str) -> Option<(ModSet, Key)> {
    let chord = chord.trim();
    if chord.is_empty() || chord.eq_ignore_ascii_case("none") || chord.contains(", ") {
        return None;
    }
    let mut parts: Vec<&str> = chord.split('+').collect();
    if chord.ends_with("++") {
        parts.truncate(parts.len() - 2);
        parts.push("+");
    }
    let mut mods = ModSet::default();
    let mut rest: Vec<&str> = Vec::new();
    for p in parts {
        let up = p.to_ascii_uppercase();
        match (rest.is_empty(), up.as_str()) {
            (true, "META" | "SUPER" | "WIN") => mods.meta = true,
            (true, "ALT") => mods.alt = true,
            (true, "CTRL" | "CONTROL") => mods.ctrl = true,
            (true, "SHIFT") => mods.shift = true,
            _ => rest.push(p),
        }
    }
    if rest.is_empty() {
        return None;
    }
    let keypad = rest.len() > 1 && rest[0].eq_ignore_ascii_case("NUM");
    if keypad {
        rest.remove(0);
    }
    let key = rest.join("+");
    let ku = key.to_ascii_uppercase();
    let name: String = if keypad {
        find(KEYPAD, &ku)?.into()
    } else if key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) {
        ku
    } else if let Some(n) = find(QT_KEYS, &ku).or_else(|| find(QT_KEYS, &key)) {
        n.into()
    } else if let Some(n) = find(SHIFTED, &key) {
        mods.shift = true;
        n.into()
    } else if ku.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n)) {
        ku
    } else {
        return None;
    };
    Some((mods, Key::from_name(&name)?))
}

fn kconfig_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            if let Some(n) = it.next() {
                match n {
                    '\\' => out.push('\\'),
                    't' => out.push('\t'),
                    'n' => out.push('\n'),
                    's' => out.push(' '),
                    'r' => out.push('\r'),
                    o => {
                        out.push('\\');
                        out.push(o);
                    }
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn split_list(s: &str) -> Vec<String> {
    let (mut items, mut cur) = (Vec::new(), String::new());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some(n) => cur.push(n),
                None => cur.push('\\'),
            },
            ',' => items.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    items.push(cur);
    items
}

/// Parse the text of a `kglobalshortcutsrc`: all active shortcuts that end in a K668 key.
///
/// Each entry is `Action=<active>,<default>,<description>`. `<active>` is a tab-separated list, and fields use
/// `KConfig` escaping.
#[must_use]
pub fn parse_kde(text: &str) -> Vec<Shortcut> {
    let mut out = Vec::new();
    let mut section = "";
    for line in text.lines() {
        if line.starts_with('[') {
            section = line.trim_matches(|c| c == '[' || c == ']');
            continue;
        }
        let Some((action, value)) = line.split_once('=') else { continue };
        if action.starts_with("_k_friendly_name") {
            continue;
        }
        let fields = split_list(&kconfig_unescape(value));
        let desc = fields.get(2).filter(|d| !d.is_empty()).map_or(action, String::as_str);
        for chord in fields.first().map_or("", String::as_str).split('\t') {
            if let Some((mods, key)) = parse_chord(chord) {
                out.push(Shortcut { mods, key, description: format!("{desc} ({section})") });
            }
        }
    }
    out
}

/// All KDE global shortcuts on K668 keys (empty if the file doesn't exist or can't be read).
#[must_use]
pub fn kde_shortcuts() -> Vec<Shortcut> {
    std::fs::read_to_string(kde_file()).map(|t| parse_kde(&t)).unwrap_or_default()
}

/// Only the shortcuts that use Meta.
#[must_use]
pub fn meta_shortcuts() -> Vec<Shortcut> {
    kde_shortcuts().into_iter().filter(|s| s.mods.meta).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/kglobalshortcutsrc");

    #[test]
    fn chords() {
        let k = |n: &str| Key::from_name(n).unwrap();
        let m = |ctrl, shift, alt, meta| ModSet { ctrl, shift, alt, meta };
        assert_eq!(parse_chord("Meta+Alt+K"), Some((m(false, false, true, true), k("K"))));
        assert_eq!(parse_chord("Meta+!"), Some((m(false, true, false, true), k("1"))));
        assert_eq!(parse_chord("Meta++"), Some((m(false, true, false, true), k("EQUAL"))));
        assert_eq!(parse_chord("Ctrl+Num+5"), Some((m(true, false, false, false), k("KP_5"))));
        assert_eq!(parse_chord("Meta+PgDown"), Some((m(false, false, false, true), k("PGDN"))));
        assert_eq!(parse_chord("Meta+F12"), Some((m(false, false, false, true), k("F12"))));
        assert_eq!(parse_chord("Meta+F13"), None);
        assert_eq!(parse_chord("Meta+K, Meta+L"), None);
        assert_eq!(parse_chord("none"), None);
        assert_eq!(parse_chord("Meta"), None);
        assert_eq!(parse_chord("Launch (1)"), None);
    }

    #[test]
    fn fixture_matches_python_reference() {
        // expected output from k668/shortcuts.py on the same fixture
        let want: Vec<(Vec<String>, String, String)> =
            serde_json::from_str(include_str!("../tests/fixtures/kglobalshortcutsrc.expected.json")).unwrap();
        let got: Vec<(Vec<String>, String, String)> = parse_kde(FIXTURE)
            .into_iter()
            .map(|s| {
                let mut mods = Vec::new();
                for (on, n) in
                    [(s.mods.alt, "alt"), (s.mods.ctrl, "ctrl"), (s.mods.meta, "meta"), (s.mods.shift, "shift")]
                {
                    if on {
                        mods.push(n.to_string());
                    }
                }
                (mods, s.key.name().to_string(), s.description)
            })
            .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn subset_logic() {
        let meta = ModSet { meta: true, ..Default::default() };
        let meta_alt = ModSet { alt: true, ..meta };
        assert!(meta.is_subset(meta_alt));
        assert!(!meta_alt.is_subset(meta));
        assert_eq!(meta_alt.without_meta(), ModSet { alt: true, ..Default::default() });
        assert_eq!(ModSet::from_report(0x48), meta_alt); // LWIN | RALT
    }
}
