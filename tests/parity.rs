//! Checks the Rust port against the Python reference implementation (`../k668`).
//!
//! The expected values in `tests/fixtures/*.expected.json` were produced by the Python code from the same
//! inputs. None of these tests touch a keyboard.

use std::collections::HashMap;

use k668::keys::KeyMatrix;
use k668::{Backup, Key, KeyAction, Layer, Macro};

fn factory_matrix() -> KeyMatrix {
    KeyMatrix::from_bytes(Backup::original().keys.as_deref().unwrap()).unwrap()
}

#[test]
fn factory_keys_decode_like_python() {
    let rows: Vec<(String, String, Option<String>)> =
        serde_json::from_str(include_str!("fixtures/factory_keys.expected.json")).unwrap();
    let km = factory_matrix();
    assert_eq!(rows.len(), Key::all().count());
    for (name, base, fn_layer) in rows {
        let k: Key = name.parse().unwrap();
        // Python prints unknown usages as `usage_0x..`; Rust uses the round-trippable `raw:` form.
        if !base.starts_with("usage_") {
            assert_eq!(km.get(k, Layer::Base).unwrap().to_string(), base, "{name} base");
        }
        assert_eq!(km.get(k, Layer::Fn).map(|a| a.to_string()), fn_layer, "{name} fn");
    }
}

#[test]
fn every_factory_code_round_trips_through_text() {
    let km = factory_matrix();
    for &code in &km.raw {
        let a = KeyAction::from_code(code);
        assert_eq!(a.code(), code);
        let again: KeyAction = a.to_string().parse().unwrap();
        assert_eq!(again.code(), code, "{a}");
    }
    assert_eq!(KeyMatrix::from_bytes(&km.to_bytes()).unwrap(), km);
}

#[test]
fn action_encoding_like_python() {
    let m: HashMap<String, u32> = serde_json::from_str(include_str!("fixtures/encode.expected.json")).unwrap();
    for (spec, code) in m {
        assert_eq!(spec.parse::<KeyAction>().unwrap().code(), code, "{spec}");
    }
}

#[test]
fn macro_encoding_like_python() {
    #[derive(serde::Deserialize)]
    struct Expected {
        bytes: String,
    }
    let want: Expected = serde_json::from_str(include_str!("fixtures/macro.expected.json")).unwrap();
    let m = Macro::parse("down:LCTRL, down:C, 200ms, up:C, 1500ms, up:LCTRL, 3ms").unwrap().with_repeat(2);
    let hex: String = m.encode().unwrap().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, want.bytes);
    assert_eq!(Macro::decode(&m.encode().unwrap()).unwrap(), m);
}

#[test]
fn factory_macros_round_trip() {
    let blob = Backup::original().macros.unwrap();
    let mut checked = 0;
    for slot in blob.chunks(128) {
        if slot.windows(2).any(|w| w == [0x00, 0x04]) {
            continue; // undocumented factory delay form, never produced by the encoder
        }
        let Some(m) = Macro::decode(slot) else { continue };
        let again = Macro::decode(&m.encode().unwrap()).unwrap();
        assert_eq!(again.repeat, m.repeat);
        assert_eq!(again.events.len(), m.events.len());
        for (a, b) in again.events.iter().zip(&m.events) {
            assert_eq!((a.action, a.key), (b.action, b.key));
            // the encoder enforces the vendor's 3 ms minimum, and long delays keep about 3 ms of precision
            assert!(a.delay_ms.abs_diff(b.delay_ms) <= 3, "{} vs {}", a.delay_ms, b.delay_ms);
        }
        checked += 1;
    }
    assert!(checked >= 30);
}

#[test]
fn public_types_are_thread_safe() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<k668::K668>();
    assert_send_sync::<k668::Connection>();
    assert_send_sync::<k668::Error>();
}

#[test]
fn json_shapes_for_frontends() {
    let a: KeyAction = "ctrl+shift+esc".parse().unwrap();
    assert_eq!(serde_json::to_string(&a).unwrap(), r#""LCTRL+LSHIFT+ESC""#);
    let s: k668::EffectSettings = serde_json::from_str(r#"{"color":"rainbow","speed":2,"brightness":4}"#).unwrap();
    assert_eq!(s.color, k668::ColorChoice::Rainbow);
    let b = KeyMatrix::from_bytes(&[0; 1024]).unwrap().binding("F1".parse().unwrap());
    assert_eq!(serde_json::to_string(&b).unwrap(), r#"{"key":"F1","base":"disabled","fn_layer":null}"#);
    let e = k668::Error::Invalid("nope".into());
    assert_eq!(serde_json::to_string(&e).unwrap(), r#""nope""#);
}
