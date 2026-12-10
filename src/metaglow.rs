//! Meta-key shortcut overlay: while Meta is held, only the keys that complete a KDE shortcut light up.
//!
//! - **Meta held:** keys of `Meta+X` shortcuts get [`Colors::key`], and Meta gets [`Colors::modifier`].
//!   Alt, Ctrl and Shift get [`Colors::hint`] when longer shortcuts (`Meta+Alt+X`) exist.
//! - **Meta plus other modifiers held:** only the keys of shortcuts with exactly those modifiers light up.
//! - **Meta released:** the stored effect comes back.
//!
//! Use [`run`] for the whole thing, or combine [`ModifierWatcher`] and [`Overlay`] to build your own.
//!
//! ```no_run
//! use std::sync::atomic::AtomicBool;
//! let stop = AtomicBool::new(false);
//! k668::metaglow::run(&k668::metaglow::Colors::default(), &stop, |msg| eprintln!("{msg}"))?;
//! # Ok::<(), k668::Error>(())
//! ```

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::color::Rgb;
use crate::device::{find_input, K668};
use crate::error::{Error, Result};
use crate::layout::Key;
use crate::live::Frame;
use crate::shortcuts::{kde_file, parse_kde, ModSet, Shortcut};
use crate::sys::{self, Poll};

/// Overlay colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colors {
    /// Keys that complete a shortcut.
    pub key: Rgb,
    /// Meta and the modifiers being held.
    pub modifier: Rgb,
    /// Modifiers that lead to longer shortcuts.
    pub hint: Rgb,
}

impl Default for Colors {
    /// White keys, blue modifiers, orange hints.
    fn default() -> Self {
        Colors { key: Rgb::WHITE, modifier: Rgb::new(0, 120, 255), hint: Rgb::new(255, 120, 0) }
    }
}

fn mod_keys(m: ModSet) -> impl Iterator<Item = Key> {
    let groups: [(bool, &[&str]); 4] = [
        (m.ctrl, &["LCTRL", "RCTRL"]),
        (m.shift, &["LSHIFT", "RSHIFT"]),
        (m.alt, &["LALT", "RALT"]),
        (m.meta, &["LWIN"]),
    ];
    groups.into_iter().filter(|(on, _)| *on).flat_map(|(_, names)| names.iter().filter_map(|n| Key::from_name(n)))
}

/// Builds overlay frames from a list of Meta shortcuts.
#[derive(Debug, Clone)]
pub struct Overlay {
    /// Colours used for new frames.
    pub colors: Colors,
    shortcuts: Vec<Shortcut>,
    mtime: Option<SystemTime>,
}

impl Overlay {
    /// An overlay for the current user's KDE shortcuts.
    #[must_use]
    pub fn new(colors: Colors) -> Self {
        let mut o = Overlay { colors, shortcuts: Vec::new(), mtime: None };
        o.reload();
        o
    }

    /// An overlay for a fixed list of shortcuts (only the ones using Meta are used). [`Overlay::reload`]
    /// replaces them with the KDE ones.
    #[must_use]
    pub fn with_shortcuts(colors: Colors, shortcuts: Vec<Shortcut>) -> Self {
        Overlay { colors, shortcuts: shortcuts.into_iter().filter(|s| s.mods.meta).collect(), mtime: None }
    }

    /// Re-read `kglobalshortcutsrc` if its modification time changed. Returns true if it was reloaded.
    pub fn reload(&mut self) -> bool {
        let path = kde_file();
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if mt.is_some() && mt == self.mtime {
            return false;
        }
        self.mtime = mt;
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        self.shortcuts = parse_kde(&text).into_iter().filter(|s| s.mods.meta).collect();
        true
    }

    /// The Meta shortcuts in use.
    #[must_use]
    pub fn shortcuts(&self) -> &[Shortcut] {
        &self.shortcuts
    }

    /// The frame for Meta plus `held` (`held.meta` is ignored).
    #[must_use]
    pub fn frame(&self, held: ModSet) -> Frame {
        let held = held.without_meta();
        let mut lit: HashMap<Key, Rgb> =
            mod_keys(ModSet { meta: true, ..held }).map(|k| (k, self.colors.modifier)).collect();
        for s in &self.shortcuts {
            let m = s.mods.without_meta();
            if m == held {
                lit.insert(s.key, self.colors.key);
            } else if held.is_subset(m) {
                let extra = ModSet {
                    ctrl: m.ctrl && !held.ctrl,
                    shift: m.shift && !held.shift,
                    alt: m.alt && !held.alt,
                    meta: false,
                };
                for k in mod_keys(extra) {
                    lit.entry(k).or_insert(self.colors.hint);
                }
            }
        }
        let mut f = Frame::new();
        for (k, c) in lit {
            f.set(k, c);
        }
        f
    }
}

/// Reads modifier state, read-only, from the keyboard's boot-keyboard hidraw node.
///
/// It doesn't grab the keyboard, so typing keeps working normally, and it needs only the udev rule.
#[derive(Debug)]
pub struct ModifierWatcher {
    file: File,
}

impl ModifierWatcher {
    /// Open the keyboard's key-report interface.
    ///
    /// # Errors
    /// [`Error::NotFound`] or [`Error::Permission`], otherwise an I/O error.
    pub fn open() -> Result<Self> {
        let p = find_input().ok_or(Error::NotFound)?;
        let file = File::open(&p).map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied => Error::Permission(p.clone()),
            _ => Error::Io(e),
        })?;
        Ok(ModifierWatcher { file })
    }

    /// Wait up to `timeout` for the next key report and return its modifiers. `Ok(None)` on timeout.
    ///
    /// # Errors
    /// [`Error::Disconnected`] when the keyboard is unplugged, otherwise I/O errors.
    pub fn next(&mut self, timeout: Duration) -> Result<Option<ModSet>> {
        match sys::poll_readable(&self.file, timeout)? {
            Poll::Timeout => Ok(None),
            Poll::Hangup => Err(Error::Disconnected),
            Poll::Readable => {
                let mut buf = [0u8; 64];
                match self.file.read(&mut buf) {
                    Ok(n) if n >= 8 => Ok(Some(ModSet::from_report(buf[0]))),
                    Ok(_) => Ok(None),
                    Err(e) if e.raw_os_error() == Some(libc::ENODEV) => Err(Error::Disconnected),
                    Err(e) => Err(e.into()),
                }
            }
        }
    }
}

/// Run the overlay until `stop` is set. It reconnects when the keyboard is unplugged and plugged back in.
///
/// `stop` is checked at least once a second. `log` receives status messages.
///
/// # Errors
/// Only unrecoverable errors: [`Error::Permission`] or [`Error::WrongDevice`].
pub fn run(colors: &Colors, stop: &AtomicBool, log: impl Fn(&str)) -> Result<()> {
    let mut ov = Overlay::new(*colors);
    let mut waiting_logged = false;
    while !stop.load(Ordering::Relaxed) {
        match session(&mut ov, stop, &log) {
            Ok(()) => {}
            Err(e @ (Error::Permission(_) | Error::WrongDevice(_))) => return Err(e),
            Err(Error::NotFound) => {
                if !waiting_logged {
                    log("waiting for the keyboard");
                    waiting_logged = true;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(e) => {
                log(&format!("connection lost ({e}), retrying"));
                waiting_logged = false;
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    Ok(())
}

fn session(ov: &mut Overlay, stop: &AtomicBool, log: &impl Fn(&str)) -> Result<()> {
    let mut watcher = ModifierWatcher::open()?;
    let kb = K668::open()?;
    log(&format!("watching {}, {} Meta shortcuts", kb.path().display(), ov.shortcuts().len()));
    let mut active: Option<ModSet> = None;
    let res = (|| -> Result<()> {
        while !stop.load(Ordering::Relaxed) {
            match watcher.next(Duration::from_secs(1))? {
                // re-send periodically so the overlay survives anything that reset it
                None => {
                    if let Some(h) = active {
                        kb.send_frame(&ov.frame(h))?;
                    }
                }
                Some(m) if m.meta => {
                    if active.is_none() && ov.reload() {
                        log(&format!("reloaded {} Meta shortcuts", ov.shortcuts().len()));
                    }
                    let held = m.without_meta();
                    if active != Some(held) {
                        active = Some(held);
                        kb.send_frame(&ov.frame(held))?;
                    }
                }
                Some(_) => {
                    if active.take().is_some() {
                        kb.restore_lighting()?;
                    }
                }
            }
        }
        Ok(())
    })();
    if active.is_some() {
        let _ = kb.restore_lighting();
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(chord: &str) -> Shortcut {
        let (mods, key) = crate::shortcuts::parse_chord(chord).unwrap();
        Shortcut { mods, key, description: chord.into() }
    }

    #[test]
    fn frames_follow_the_held_modifiers() {
        let c = Colors::default();
        let ov = Overlay::with_shortcuts(c, vec![sc("Meta+L"), sc("Meta+Alt+K"), sc("Ctrl+Q")]);
        assert_eq!(ov.shortcuts().len(), 2);
        let key = |n: &str| Key::from_name(n).unwrap();

        let f = ov.frame(ModSet::default());
        assert_eq!(f.get(key("L")), c.key);
        assert_eq!(f.get(key("K")), Rgb::BLACK);
        assert_eq!(f.get(key("LWIN")), c.modifier);
        assert_eq!(f.get(key("LALT")), c.hint);
        assert_eq!(f.get(key("Q")), Rgb::BLACK);
        assert_eq!(f.get(key("LCTRL")), Rgb::BLACK);

        let f = ov.frame(ModSet { alt: true, meta: true, ..Default::default() });
        assert_eq!(f.get(key("K")), c.key);
        assert_eq!(f.get(key("L")), Rgb::BLACK);
        assert_eq!(f.get(key("LALT")), c.modifier);
        assert_eq!(f.get(key("RALT")), c.modifier);
    }
}
