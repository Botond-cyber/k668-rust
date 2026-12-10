# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate uses [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-11-23

First release.

### Added

- `K668` handle over hidraw:
  - device discovery and signature check
  - built-in effects, speed, brightness and palettes
  - per-key custom colours (5 groups)
  - key remapping on the base and Fn layers
  - 32 on-board macro slots
  - live frames
  - backup and restore
- `Connection`: a lazily opened, auto-reconnecting handle for long-running apps.
- `KeyAction` text grammar (`ctrl+c`, `media:volup`, `macro:1:hold` …), compatible with the Python tool.
- `Macro` builders (`Macro::parse`, `Macro::text`), with encoding and decoding of the firmware format.
- `live`: `Frame`, the `LiveEffect` animations, `run_live`, and the `Spectrum` music visualiser with `run_music`.
- `metaglow`: KDE Meta-shortcut overlay (`run`, `Overlay`, `ModifierWatcher`).
- `shortcuts`: parser for KDE's `kglobalshortcutsrc`.
- `serde` support for all data types, with friendly JSON for Tauri and web frontends.
- Examples: `k668-mini` (CLI) and `paint-preview`.
