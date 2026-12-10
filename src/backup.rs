//! Full-state backups, in the same JSON format as the Python tool's `k668 backup`:
//! `{"cfg": "<hex>", "keys": "<hex>", "rgbtab": "<hex>", "ledmap": "<hex>", "macros": "<hex>"}`.
//! Every part is optional.

use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::Result;
use crate::keys::KeyMatrix;

const ORIGINAL: &str = include_str!("../data/original.json");

/// Raw copies of the keyboard's data blocks. Restore one with [`crate::K668::restore`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    /// Config block (254 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "hex_opt")]
    pub cfg: Option<Vec<u8>>,
    /// Key matrix (1024 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "hex_opt")]
    pub keys: Option<Vec<u8>>,
    /// Effect palettes (462 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "hex_opt")]
    pub rgbtab: Option<Vec<u8>>,
    /// Custom per-key colours (2048 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "hex_opt")]
    pub ledmap: Option<Vec<u8>>,
    /// Macro slots (4096 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "hex_opt")]
    pub macros: Option<Vec<u8>>,
}

impl Backup {
    /// Factory state (config, keys, palettes, macros), as read from a K668 before any change.
    ///
    /// # Panics
    /// Never: the data is embedded at compile time and checked by the test suite.
    #[must_use]
    pub fn original() -> Backup {
        serde_json::from_str(ORIGINAL).expect("embedded data/original.json is valid")
    }

    /// Load a backup file.
    ///
    /// # Errors
    /// I/O errors, or [`crate::Error::Json`] for malformed files.
    pub fn load(path: impl AsRef<Path>) -> Result<Backup> {
        let path = path.as_ref();
        let data = std::fs::read(path).map_err(|e| with_path(e, path))?;
        Ok(serde_json::from_slice(&data)?)
    }

    /// Save to a file (pretty-printed JSON).
    ///
    /// # Errors
    /// I/O errors.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        std::fs::write(path, self.to_json()).map_err(|e| with_path(e, path).into())
    }

    /// Pretty-printed JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| unreachable!("byte strings always serialize"))
    }

    /// Parse JSON.
    ///
    /// # Errors
    /// [`crate::Error::Json`] for malformed input.
    pub fn from_json(s: &str) -> Result<Backup> {
        Ok(serde_json::from_str(s)?)
    }

    pub(crate) fn key_matrix(&self) -> Result<KeyMatrix> {
        KeyMatrix::from_bytes(self.keys.as_deref().unwrap_or_default())
    }
}

/// Prefix an I/O error with the file it's about.
fn with_path(e: std::io::Error, path: &Path) -> std::io::Error {
    std::io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

mod hex_opt {
    use std::fmt::Write;

    use super::{Deserialize, Deserializer, Serializer};

    #[allow(clippy::ref_option)] // signature required by `#[serde(with)]`
    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(b) => s.serialize_str(&b.iter().fold(String::with_capacity(b.len() * 2), |mut out, x| {
                let _ = write!(out, "{x:02x}");
                out
            })),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        let Some(s) = Option::<String>::deserialize(d)? else { return Ok(None) };
        let s = s.trim();
        if s.len() % 2 != 0 || !s.is_ascii() {
            return Err(serde::de::Error::custom("bad hex string"));
        }
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(serde::de::Error::custom))
            .collect::<Result<Vec<u8>, _>>()
            .map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_is_complete() {
        let b = Backup::original();
        assert_eq!(b.cfg.as_ref().map(Vec::len), Some(254));
        assert_eq!(b.keys.as_ref().map(Vec::len), Some(1024));
        assert_eq!(b.rgbtab.as_ref().map(Vec::len), Some(462));
        assert_eq!(b.macros.as_ref().map(Vec::len), Some(4096));
        assert!(b.key_matrix().is_ok());
    }

    #[test]
    fn json_round_trip_and_errors() {
        let b = Backup { cfg: Some(vec![0, 1, 0xab]), ..Default::default() };
        assert_eq!(b.to_json(), "{\n  \"cfg\": \"0001ab\"\n}");
        assert_eq!(Backup::from_json(&b.to_json()).unwrap(), b);
        assert_eq!(Backup::from_json("{}").unwrap(), Backup::default());
        assert!(Backup::from_json(r#"{"cfg": "abc"}"#).is_err());
        assert!(Backup::from_json(r#"{"cfg": "zz"}"#).is_err());
        let e = Backup::load("/nonexistent/backup.json").unwrap_err().to_string();
        assert!(e.contains("/nonexistent/backup.json"), "{e}");
    }
}
