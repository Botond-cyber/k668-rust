//! # k668: Redragon K668 keyboard control for Linux
//!
//! A driver library for the Redragon K668 (Trundle), USB ID `258a:0049`. It talks to the keyboard through
//! `/dev/hidraw*`, so it needs no root and no kernel module, only a udev rule (see the README).
//!
//! | Feature | API |
//! |---|---|
//! | Built-in effects, speed, brightness, palettes | [`K668::set_effect`], [`K668::set_brightness`], [`K668::set_palette_color`] |
//! | Per-key colours (5 groups) | [`K668::set_custom_colors`] |
//! | Key remapping on both layers | [`K668::set_key_action`], [`KeyAction`] |
//! | On-board macros | [`K668::set_macro`], [`Macro`] |
//! | Software lighting at any frame rate | [`K668::send_frame`], [`K668::run_live`], [`live`] |
//! | Backups (same JSON as the Python tool) | [`K668::backup`], [`Backup`] |
//! | KDE Meta-shortcut overlay | [`metaglow`] |
//! | Auto-reconnecting handle for apps | [`Connection`] |
//!
//! ```no_run
//! use k668::{K668, Effect, Key, KeyAction, Layer, Macro, MacroMode, Rgb};
//!
//! let kb = K668::open()?;
//!
//! kb.set_effect(Effect::RainbowCircle)?;
//! kb.set_brightness(4)?;
//!
//! let red = Rgb::new(255, 0, 0);
//! let wasd = ["W", "A", "S", "D"].map(|k| (k.parse::<Key>().unwrap(), red));
//! kb.set_custom_colors(0, Some(Rgb::BLACK), &wasd, true)?;
//!
//! kb.set_key_action("CAPSLOCK".parse()?, Layer::Base, "LCTRL".parse()?)?;
//! kb.set_macro(1, Some(&Macro::text("Best regards")?))?;
//! kb.set_key_action("PAUSE".parse()?, Layer::Base, KeyAction::Macro { slot: 1, mode: MacroMode::Once })?;
//! # Ok::<(), k668::Error>(())
//! ```
//!
//! Data types implement `serde` with friendly JSON: keys as `"ESC"`, colours as `"#rrggbb"`, actions as
//! `"ctrl+c"`, effects as `"rainbow-circle"`. [`Error`] serializes as its message, so results can be returned
//! from Tauri commands directly.
//!
//! The crate is Linux-only: it uses hidraw ioctls.

#[cfg(not(target_os = "linux"))]
compile_error!("the k668 crate only supports Linux (it uses hidraw)");

mod backup;
mod color;
mod connection;
mod device;
mod error;
pub mod keys;
pub mod layout;
pub mod lighting;
pub mod live;
pub mod macros;
pub mod metaglow;
pub mod shortcuts;
mod sys;
mod tables;

pub use backup::Backup;
pub use color::{Rgb, NAMED_COLORS};
pub use connection::Connection;
pub use device::{find, find_input, K668, PID, SIGNATURE, VID};
pub use error::{Error, Result};
pub use keys::{KeyAction, KeyBinding, Layer, MacroMode, Mods, MouseButton};
pub use layout::{Key, KeyInfo};
pub use lighting::{ColorChoice, Effect, EffectSettings, Lighting};
pub use live::{Frame, LiveEffect};
pub use macros::{KeyState, Macro, MacroEvent, MacroKey};
