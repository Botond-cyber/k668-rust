# k668

A Rust library for controlling the **Redragon K668 (Trundle)** keyboard on Linux. Use it to build your own
GUI (such as with Tauri), TUI or CLI for the keyboard.

It covers everything the Windows "Redragon K668-RGB-DE" software does:

- Built-in lighting effects, palettes, speed and brightness.
- Per-key colours in 5 groups.
- Key remapping on both the base and Fn layers.
- The 32 on-board macro slots.
- Live software lighting at any frame rate, including a music visualiser.
- Backups, and restoring the factory state.
- A KDE overlay that shows your Meta shortcuts while Meta is held.

The library talks to the keyboard through `/dev/hidraw*`, using the protocol reverse-engineered from the vendor
driver. It needs no root, no kernel module and no Python, only a udev rule.

> **AI disclosure:** this library was written by an AI model, Claude (Anthropic), working in Claude Code at
> the request and under the direction of the repository owner. That includes the code, the documentation, the
> tests, and the reverse engineering of the USB protocol from the vendor's Windows driver. It was tested on the
> owner's keyboard: the owner checked the lighting and key behaviour by eye, and Claude ran automated
> read-back tests on the device. [What has been tested](#what-has-been-tested) has the details. The code hasn't
> been through an independent human review, so read it before relying on it, and please report anything that
> looks wrong.

> This project isn't affiliated with or endorsed by Redragon. "Redragon" and "K668" are used only to say
> which hardware it works with.

## Setup

1. **Allow access to the keyboard.** Install the udev rule from the repository root once, then unplug and
   replug the keyboard:

   ```sh
   sudo cp ../udev/70-redragon-k668.rules /etc/udev/rules.d/
   sudo udevadm control --reload && sudo udevadm trigger
   ```

   The rule gives the logged-in user access to devices with USB ID `258a:0049`.

2. **Add the dependency:**

   ```toml
   [dependencies]
   k668 = { git = "https://github.com/Botond-cyber/k668-rust" }   # or: { path = "k668-rs" }
   ```

3. **Check that it works:**

   ```sh
   cargo run --example k668-mini -- info
   ```

The minimum supported Rust version is 1.74. The crate is Linux-only.

## Usage

```rust
use k668::{ColorChoice, Effect, EffectSettings, Key, KeyAction, Layer, Macro, MacroMode, Rgb, K668};

fn main() -> k668::Result<()> {
    let kb = K668::open()?; // finds the keyboard and checks its firmware signature

    // Built-in lighting
    kb.set_effect_with(Effect::Stars, EffectSettings { color: ColorChoice::Rainbow, speed: 3, brightness: 4 })?;
    kb.set_brightness(2)?; // of the active effect
    kb.set_solid_color("#ff6000".parse()?)?;
    kb.set_palette_color(Effect::Respire, 0, Rgb::new(0, 255, 170))?;
    println!("{:?}", kb.lighting()?);

    // Per-key colours: group 0, everything black, WASD red, then show it
    let wasd = ["W", "A", "S", "D"].map(|k| (k.parse::<Key>().unwrap(), Rgb::new(255, 0, 0)));
    kb.set_custom_colors(0, Some(Rgb::BLACK), &wasd, true)?;

    // Remapping (actions parse from text)
    kb.set_key_action("CAPSLOCK".parse()?, Layer::Base, "LCTRL".parse()?)?;
    kb.set_key_action("F1".parse()?, Layer::Fn, "media:volup".parse()?)?;
    kb.reset_keys(&["CAPSLOCK".parse()?])?; // back to factory
    for b in kb.key_bindings()? {
        println!("{} -> {} / {:?}", b.key, b.base, b.fn_layer);
    }

    // Macros: store one in a slot, then bind it to a key
    kb.set_macro(1, Some(&Macro::parse("ctrl+c, 200ms, ctrl+v")?))?;
    kb.set_macro(2, Some(&Macro::text("Best regards")?))?;
    kb.set_key_action("PAUSE".parse()?, Layer::Base, KeyAction::Macro { slot: 1, mode: MacroMode::Once })?;

    // Backups
    kb.backup()?.save("my-keyboard.json")?;
    kb.restore(&k668::Backup::load("my-keyboard.json")?)?;
    Ok(())
}
```

The full API reference is in the rustdoc: run `cargo doc --open`.

### Key actions

`KeyAction` parses from, and prints as, this grammar:

| Text | Meaning |
|---|---|
| `A`, `F5`, `KP_1`, `ESC`, `CAPS` | a key (names are case-insensitive and accept aliases) |
| `ctrl+c`, `ctrl+shift+esc`, `win+l` | a key with modifiers |
| `LSHIFT`, `RALT` | a modifier on its own |
| `media:play`, `media:volup`, `media:calc` … | a media or consumer function |
| `mouse:left`, `right`, `middle`, `back`, `forward` | a mouse button |
| `macro:3`, `macro:3:hold`, `macro:3:toggle` | an on-board macro slot (1–32) and its mode (`once` is the default) |
| `builtin:winlock`, `builtin:brightness-up`, `builtin:group-1` … | a built-in keyboard function |
| `fn`, `disabled`, `raw:0x0500000e` | the Fn key, no function, or a raw firmware code |

Use `k668::keys::{key_names, media_names, builtin_names}` to list the valid names, for example to fill UI dropdowns.

The firmware only runs macros that are placed directly in the main key matrix. So if you bind a macro to a
key that also has a factory Fn function, that Fn function is removed. In that case `set_key_action` returns
`true`, so you can tell the user.

### Drawing the keyboard

`Key::all()` yields the 109 keys in layout order. For each key:

- `key.rect_normalized()` gives `(x, y, w, h)` as 0–1 fractions of the keyboard's size. Multiply by your canvas
  size to draw it, whether that's ratatui's `Canvas`, SVG, HTML or egui.
- `key.center()` gives the key's centre in the same units.
- `key.name()` gives its name.

### Live lighting

Frames go to a separate channel that doesn't write flash, so you can send them as often as you like. That
makes them right for previews, animations and visualisers.

```rust
use std::sync::atomic::AtomicBool;
use k668::{Frame, LiveEffect, Rgb};

let mut frame = Frame::new();
frame.set("ESC".parse()?, Rgb::new(255, 0, 0));
kb.send_frame(&frame)?;    // shown immediately
kb.restore_lighting()?;    // back to the stored effect

let stop = AtomicBool::new(false); // set it from another thread
kb.run_live(30, &stop, |t| LiveEffect::Wave { speed: 0.25 }.frame(t))?;
```

[examples/paint-preview.rs](examples/paint-preview.rs) shows the editor pattern: preview with live frames,
then write the result to flash once.

## Building apps

### Threads and reconnecting

`K668` is `Send + Sync`. Each high-level call is one transaction, so calls from different threads never undo
each other.

For apps that run for a long time, use `Connection`. It opens the keyboard on first use. If the keyboard is
unplugged, it drops the handle and reopens it on the next call.

```rust
let conn = k668::Connection::new();
let lighting = conn.with(|kb| kb.lighting())?;
```

### Tauri

`Error` and all data types implement `serde::Serialize`, so Tauri commands can return them directly:

```rust
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use k668::{Connection, Effect, EffectSettings, Key, KeyAction, KeyBinding, Layer, Lighting, LiveEffect, Macro, Rgb};

#[tauri::command]
fn lighting(kb: tauri::State<Connection>) -> Result<Lighting, k668::Error> {
    kb.with(|k| k.lighting())
}

#[tauri::command]
fn set_effect(kb: tauri::State<Connection>, effect: Effect, settings: Option<EffectSettings>) -> Result<(), k668::Error> {
    kb.with(|k| match settings {
        Some(s) => k.set_effect_with(effect, s),
        None => k.set_effect(effect),
    })
}

#[tauri::command]
fn paint(kb: tauri::State<Connection>, group: u8, fill: Option<Rgb>, keys: Vec<(Key, Rgb)>) -> Result<(), k668::Error> {
    kb.with(|k| k.set_custom_colors(group, fill, &keys, true))
}

#[tauri::command]
fn bindings(kb: tauri::State<Connection>) -> Result<Vec<KeyBinding>, k668::Error> {
    kb.with(|k| k.key_bindings())
}

#[tauri::command]
fn bind(kb: tauri::State<Connection>, key: Key, layer: Layer, action: KeyAction) -> Result<bool, k668::Error> {
    kb.with(|k| k.set_key_action(key, layer, action))
}

#[tauri::command]
fn set_macro(kb: tauri::State<Connection>, slot: u8, mac: Option<Macro>) -> Result<(), k668::Error> {
    kb.with(|k| k.set_macro(slot, mac.as_ref()))
}

/// Stop flag of the running live effect.
#[derive(Default)]
struct Live(Mutex<Option<Arc<AtomicBool>>>);

#[tauri::command]
fn start_live(kb: tauri::State<Connection>, live: tauri::State<Live>, effect: LiveEffect) -> Result<(), k668::Error> {
    let k = kb.get()?;
    let stop = Arc::new(AtomicBool::new(false));
    if let Some(old) = live.0.lock().unwrap().replace(Arc::clone(&stop)) {
        old.store(true, Ordering::Relaxed);
    }
    std::thread::spawn(move || k.run_live(30, &stop, |t| effect.frame(t)));
    Ok(())
}

#[tauri::command]
fn stop_live(live: tauri::State<Live>) {
    if let Some(stop) = live.0.lock().unwrap().take() {
        stop.store(true, Ordering::Relaxed);
    }
}

fn main() {
    tauri::Builder::default()
        .manage(Connection::new())
        .manage(Live::default())
        .invoke_handler(tauri::generate_handler![lighting, set_effect, paint, bindings, bind, set_macro, start_live, stop_live])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

This snippet is a sketch: it isn't compiled as part of this crate's tests.

Only one live effect should run at a time. Don't run it alongside the `k668 live` CLI or the metaglow
service: they would fight over the lights.

These are the JSON shapes the frontend sends and receives:

| Rust type | JSON |
|---|---|
| `Key` | `"ESC"`, `"KP_ENTER"` |
| `Rgb` | `"#ff6000"` |
| `Effect` | `"rainbow-circle"` |
| `EffectSettings` | `{"color": 0..6 \| "rainbow", "speed": 0..4, "brightness": 0..4}` |
| `Lighting` | `{"effect", "settings", "palette": ["#rrggbb" × 7], "custom_group"}` |
| `KeyAction` | `"ctrl+c"`, `"media:volup"`, `"macro:1:hold"` |
| `KeyBinding` | `{"key": "F1", "base": "F1", "fn_layer": "media:brightnessdown"}` |
| `Layer` | `"base"` or `"fn"` |
| `Macro` | `{"repeat": 1, "events": [{"action": "down", "key": "LCTRL", "delay_ms": 15}, …]}` |
| `Frame` | `{"ESC": "#ff0000", …}` (missing keys are black) |
| `LiveEffect` | `{"effect": "wave", "speed": 0.25}`, `{"effect": "breathe", "color": "#0096ff"}`, `{"effect": "cycle"}` |
| `Error` | the error message, as a string |

### CLI and TUI

[examples/k668-mini.rs](examples/k668-mini.rs) is a complete small CLI built on the library. Start from it:

```sh
cargo run --example k668-mini -- info
cargo run --example k668-mini -- effect stars 3 4
cargo run --example k668-mini -- paint W,A,S,D=red ESC=white
cargo run --example k668-mini -- bind CAPSLOCK LCTRL
cargo run --example k668-mini -- macro 1 "ctrl+c, 200ms, ctrl+v"
cargo run --example k668-mini -- live wave
```

## Other modules

- `live::Spectrum` turns blocks of audio samples into spectrum frames, so you can use your own audio source.
  `kb.run_music(gain, &stop)` records the desktop audio with PipeWire or PulseAudio.
- `metaglow::run` runs the KDE Meta-shortcut overlay. You can also build your own from
  `metaglow::ModifierWatcher`, which reads the modifier state read-only, and `metaglow::Overlay`, which turns
  shortcuts into frames.
- `shortcuts::kde_shortcuts` parses KDE's `kglobalshortcutsrc`.
- For raw access, use `K668::read_block` and `K668::write_block` with `K668::transaction`. The
  `lighting::Config`, `lighting::Palettes`, `lighting::LedMap` and `keys::KeyMatrix` types decode the blocks.

## Things to know

- **Writes go to the keyboard's flash** and persist across power cycles. Every write except live frames touches
  flash, so don't call `set_*` in a tight loop: use live frames for previews and animations.
- **Recovery.** If something goes wrong, `kb.restore_original()` writes back the factory config, keys, palettes
  and macros. The factory data comes from one K668, read before anything was changed, and is embedded at
  [data/original.json](data/original.json). The `k668-mini restore original` command does the same.
- **Other keyboards are refused.** USB ID `258a:0049` is shared by many unrelated Sinowealth-based keyboards, so
  `K668::open` checks the firmware signature (`02 00 00 00`) and won't talk to anything else.
- **Macro delays** are stored with about 3 ms of precision. The minimum is 3 ms, and the maximum is about 109
  minutes.
- **Built-in names are partly guessed.** Some `builtin:` function names are inferred from the key they sit on in
  the factory Fn layer.

## What has been tested

The unit and parity tests (`cargo test`) never touch a keyboard. The parity tests check this crate against the
Python reference implementation in [../k668](../k668) on these inputs:

- key decoding of the factory matrix
- key-action encoding
- the macro byte format
- KDE shortcut parsing, on a synthetic file

These were checked on a real K668 (firmware signature `02 00 00 00`).

- **By eye:** the owner watched the keyboard while the Python tool used the same protocol.
- **Read-back:** this crate wrote to the device and read the result back, comparing bytes.

| Feature | By eye | Read-back |
|---|---|---|
| Lighting effects, palettes, solid colour, brightness | yes | yes |
| Per-key colours and group switching | yes | yes |
| Key remapping on both layers, reset to factory | yes | yes |
| Macros: writing, reading back, binding to a key | yes | yes |
| A macro typing text (once mode) | yes | n/a |
| Macro hold and toggle modes | no | binding only |
| Macros on the Fn layer | no (the firmware may not run them) | no |
| Live frames and animations | yes | n/a |
| Music visualiser with real audio | no | no |
| Backup → changes → restore | n/a | yes, byte-identical |
| Meta overlay | yes | startup only |
| Which direction of the speed setting is faster | not verified | n/a |

## Protocol notes

These were reverse engineered from the vendor's `OemDrv.exe` (device class `CDev916KB`).

The keyboard uses three HID feature reports:

| Report | Size | Use |
|---|---|---|
| `05` | 6 B | Requests a read: `05 <cmd\|0x80> <arg> 00 00 00`, then GET report `06`. `05 05 81` reads the signature. |
| `06` | 1032 B | Block transfer: `06 <cmd> <arg> 00 40 00 00 00 <1024 data>`. Byte 4 is `00` for the config block. Reads may return a shorter report. |
| `08` | 382 B | Live frame: `08 0a 7a 01` followed by 126 × RGB, by key matrix index. |

The `cmd`/`arg` pairs and the data each one carries:

| cmd/arg | Block |
|---|---|
| `03 b6` | Config, 254 B. `[0x0c]` custom flag; `[0x0d]` effect; `[0x0e]` `0x20` + custom group; `[0x1e + 2(n−1)]` for effect n: colour slot (7 = rainbow), then `speed<<4 \| brightness`. |
| `04 d4` | Key matrix, 256 × u32 LE. `[0..0x84]` hold keys by matrix index. A type-2 entry `n<<24\|2` points to `[0x84+n]` (base function) and `[0xb4+n]` (Fn function). |
| `05 dc/e0/e4/e8` | Macros, 32 × 128 B (see the `macros` module docs). |
| `08 b8` | Palettes, 21 B (7 × RGB) per effect code. |
| `09 bc/c0` | Custom colours, 5 groups × (R[126] G[126] B[126]) by LED index. |

The key layout and indices come from the vendor's `KB.ini`. [tools/gen_tables.py](tools/gen_tables.py) generates
`src/tables.rs` from the Python reference.

## Development

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
python3 tools/gen_tables.py   # after changing ../k668/layout.py or ../k668/keycodes.py
```

All `unsafe` code (the hidraw ioctls and `poll`) is in [src/sys.rs](src/sys.rs). Every other module is checked
with `#![deny(unsafe_code)]`.

## License

MIT. See [LICENSE](LICENSE).
