//! Device discovery, the hidraw transport and the high-level [`K668`] handle.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::thread::sleep;
use std::time::Duration;

use crate::backup::Backup;
use crate::color::Rgb;
use crate::error::{invalid, Error, Result};
use crate::keys::{KeyAction, KeyBinding, KeyMatrix, Layer, KEY_MATRIX_LEN};
use crate::layout::Key;
use crate::lighting::{ColorChoice, Config, Effect, EffectSettings, LedMap, Lighting, Palettes, LEDMAP_LEN};
use crate::live::Frame;
use crate::macros::{Macro, MACRO_BLOB_LEN, MACRO_SIZE, MAX_MACROS};
use crate::sys;

/// USB vendor ID (shared by many Sinowealth-based keyboards).
pub const VID: u16 = 0x258A;
/// USB product ID (shared by many Sinowealth-based keyboards).
pub const PID: u16 = 0x0049;
/// Device signature ("PSD") of the K668 firmware, from the vendor `KB.ini` (`Psd=2,0,0,0`).
pub const SIGNATURE: [u8; 4] = [0x02, 0x00, 0x00, 0x00];

const CMD_CFG: (u8, u8) = (0x03, 0xB6);
const CMD_KEYS: (u8, u8) = (0x04, 0xD4);
const CMD_MACRO: u8 = 0x05;
const CMD_RGBTAB: (u8, u8) = (0x08, 0xB8);
const CMD_LEDMAP: u8 = 0x09;
const MACRO_PAGES: [u8; 4] = [0xDC, 0xE0, 0xE4, 0xE8];
const LEDMAP_PAGES: [u8; 2] = [0xBC, 0xC0];
const PAGE_LEN: usize = 1024;

const REPORT_CMD: u8 = 0x05;
const REPORT_CMD_LEN: usize = 6;
const REPORT_DATA: u8 = 0x06;
const REPORT_DATA_LEN: usize = 8 + PAGE_LEN;
const REPORT_FRAME: u8 = 0x08;
const REPORT_FRAME_LEN: usize = 0x17E;
const READ_FLAG: u8 = 0x80;

const RETRIES: usize = 3;
const RETRY_DELAY: Duration = Duration::from_millis(200);
const READ_DELAY: Duration = Duration::from_millis(30);
const WRITE_DELAY: Duration = Duration::from_millis(50);

fn hidraw_nodes() -> Vec<(PathBuf, Vec<u8>)> {
    let Ok(dir) = fs::read_dir("/sys/class/hidraw") else { return Vec::new() };
    let mut entries: Vec<_> = dir.flatten().map(|e| e.path()).collect();
    entries.sort();
    let id = format!("0000{VID:04X}:0000{PID:04X}");
    entries
        .into_iter()
        .filter(|p| fs::read_to_string(p.join("device/uevent")).is_ok_and(|ue| ue.contains(&id)))
        .filter_map(|p| {
            let rd = fs::read(p.join("device/report_descriptor")).ok()?;
            Some((Path::new("/dev").join(p.file_name()?), rd))
        })
        .collect()
}

/// Path of the vendor (configuration) hidraw node, if a `258a:0049` keyboard is plugged in.
///
/// That's the interface whose report descriptor declares report ID 6. It doesn't check the signature;
/// [`K668::open`] does.
#[must_use]
pub fn find() -> Option<PathBuf> {
    hidraw_nodes().into_iter().find(|(_, rd)| rd.windows(2).any(|w| w == [0x85, REPORT_DATA])).map(|(p, _)| p)
}

/// Path of the boot-keyboard hidraw node (plain key reports), used to watch modifier state.
#[must_use]
pub fn find_input() -> Option<PathBuf> {
    hidraw_nodes()
        .into_iter()
        .find(|(_, rd)| rd.starts_with(&[0x05, 0x01, 0x09, 0x06]) && !rd[..rd.len().min(8)].contains(&0x85))
        .map(|(p, _)| p)
}

fn retry<T>(mut f: impl FnMut() -> io::Result<T>) -> Result<T> {
    let mut attempt = 1;
    loop {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) if e.raw_os_error() == Some(libc::ENODEV) => return Err(Error::Disconnected),
            Err(e) if attempt >= RETRIES => return Err(e.into()),
            Err(_) => {
                attempt += 1;
                sleep(RETRY_DELAY);
            }
        }
    }
}

/// An open Redragon K668.
///
/// All methods take `&self` and the type is `Send + Sync`, so one handle can be shared between threads
/// (`Arc<K668>`). Every high-level call (one that reads, changes and writes back a block) runs as one
/// transaction, so concurrent calls never undo each other. For apps that must survive unplugging, use
/// [`crate::Connection`].
///
/// Writes go to the keyboard's flash. They persist across power cycles, and nothing is buffered.
///
/// ```no_run
/// use k668::{K668, Effect};
/// let kb = K668::open()?;
/// kb.set_effect(Effect::Stars)?;
/// kb.set_brightness(4)?;
/// kb.set_solid_color("#ff6000".parse()?)?;
/// # Ok::<(), k668::Error>(())
/// ```
pub struct K668 {
    file: File,
    path: PathBuf,
    /// Held for one request/response exchange.
    io: Mutex<()>,
    /// Held for a whole read-modify-write operation.
    txn: Mutex<()>,
}

impl std::fmt::Debug for K668 {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("K668").field("path", &self.path).finish_non_exhaustive()
    }
}

fn lock(m: &Mutex<()>) -> MutexGuard<'_, ()> {
    // The guarded data is `()`, so a poisoned lock carries no broken state.
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl K668 {
    /// Find the keyboard, open it and check its signature.
    ///
    /// # Errors
    /// - [`Error::NotFound`]: no K668 is plugged in.
    /// - [`Error::Permission`]: the udev rule is missing.
    /// - [`Error::WrongDevice`]: it's a different keyboard with the same USB ID.
    /// - Otherwise an I/O or protocol error.
    pub fn open() -> Result<Self> {
        Self::open_path(find().ok_or(Error::NotFound)?)
    }

    /// Open a specific `/dev/hidrawN` and check its signature.
    ///
    /// # Errors
    /// As for [`K668::open`].
    pub fn open_path(path: impl AsRef<Path>) -> Result<Self> {
        let k = Self::open_unchecked(path)?;
        let sig = k.signature()?;
        if sig != SIGNATURE {
            return Err(Error::WrongDevice(sig));
        }
        Ok(k)
    }

    /// Open without checking the signature.
    ///
    /// Writing to a different keyboard that shares the USB ID could misconfigure it. Prefer [`K668::open`].
    ///
    /// # Errors
    /// [`Error::Permission`], [`Error::NotFound`] or an I/O error.
    pub fn open_unchecked(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = OpenOptions::new().read(true).write(true).open(&path).map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied => Error::Permission(path.clone()),
            io::ErrorKind::NotFound => Error::NotFound,
            _ => Error::Io(e),
        })?;
        Ok(K668 { file, path, io: Mutex::new(()), txn: Mutex::new(()) })
    }

    /// Whether a `258a:0049` keyboard with the vendor interface is plugged in. It doesn't open the device.
    #[must_use]
    pub fn is_connected() -> bool {
        find().is_some()
    }

    /// The hidraw node in use.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    // ------------------------------------------------------------------ raw transport

    fn set_report(&self, data: &[u8]) -> Result<()> {
        let mut buf = data.to_vec();
        retry(|| {
            buf.copy_from_slice(data);
            sys::set_feature(&self.file, &mut buf)
        })
    }

    /// Read feature report `id` into a zero-filled buffer of `len` bytes.
    ///
    /// The firmware may return fewer bytes than the report's declared size (the config block comes back as
    /// 262 bytes, for example); the rest stays zero. At least `min` bytes must arrive.
    fn get_report(&self, id: u8, len: usize, min: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; len];
        let n = retry(|| {
            buf.fill(0);
            buf[0] = id;
            sys::get_feature(&self.file, &mut buf)
        })?;
        if n < min {
            return Err(Error::Protocol(format!("short read of report {id:#04x}: {n} bytes, expected at least {min}")));
        }
        Ok(buf)
    }

    /// Read the 4-byte device signature.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn signature(&self) -> Result<[u8; 4]> {
        let _g = lock(&self.io);
        self.set_report(&[REPORT_CMD, 0x05, 0x81, 0, 0, 0])?;
        sleep(READ_DELAY);
        let r = self.get_report(REPORT_CMD, REPORT_CMD_LEN, REPORT_CMD_LEN)?;
        if r[1] != 0x01 {
            return Err(Error::Protocol(format!("bad signature reply {r:02x?}")));
        }
        Ok([r[2], r[3], r[4], r[5]])
    }

    /// Read one 1024-byte block (raw protocol access; see the crate README's protocol notes).
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn read_block(&self, cmd: u8, arg: u8) -> Result<Vec<u8>> {
        let _g = lock(&self.io);
        self.set_report(&[REPORT_CMD, cmd | READ_FLAG, arg, 0, 0, 0])?;
        sleep(READ_DELAY);
        let mut r = self.get_report(REPORT_DATA, REPORT_DATA_LEN, 8)?;
        if r[1] != cmd | READ_FLAG {
            return Err(Error::Protocol(format!("bad reply to read {cmd:#04x}/{arg:#04x}: {:02x?}", &r[..8])));
        }
        Ok(r.split_off(8))
    }

    /// Write one block of up to 1024 bytes (raw protocol access).
    ///
    /// Writing wrong data to the config or key blocks can make the keyboard behave oddly until it's restored.
    /// Use [`K668::restore_original`] to recover.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `data` is longer than 1024 bytes, otherwise I/O errors.
    pub fn write_block(&self, cmd: u8, arg: u8, data: &[u8]) -> Result<()> {
        if data.len() > PAGE_LEN {
            return invalid("block data longer than 1024 bytes");
        }
        let mut pkt = vec![0u8; REPORT_DATA_LEN];
        // the vendor driver sends 0x00 instead of 0x40 in byte 4 for the config block
        let b4 = if cmd == CMD_CFG.0 { 0x00 } else { 0x40 };
        pkt[..8].copy_from_slice(&[REPORT_DATA, cmd, arg, 0x00, b4, 0, 0, 0]);
        pkt[8..8 + data.len()].copy_from_slice(data);
        let _g = lock(&self.io);
        self.set_report(&pkt)?;
        sleep(WRITE_DELAY);
        Ok(())
    }

    /// Run `f` as one transaction: no other high-level call interleaves with it.
    ///
    /// Use this to group several raw reads and writes. High-level methods called inside `f` would deadlock.
    ///
    /// # Errors
    /// Whatever `f` returns.
    pub fn transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let _g = lock(&self.txn);
        f(self)
    }

    // ------------------------------------------------------------------ typed blocks

    /// Read the config block.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn read_config(&self) -> Result<Config> {
        Config::from_bytes(&self.read_block(CMD_CFG.0, CMD_CFG.1)?)
    }

    /// Write the config block. This also ends live mode.
    ///
    /// # Errors
    /// I/O errors.
    pub fn write_config(&self, c: &Config) -> Result<()> {
        self.write_block(CMD_CFG.0, CMD_CFG.1, &c.raw)
    }

    /// Read the palette block.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn read_palettes(&self) -> Result<Palettes> {
        Ok(Palettes::from_bytes(&self.read_block(CMD_RGBTAB.0, CMD_RGBTAB.1)?))
    }

    /// Write the palette block.
    ///
    /// # Errors
    /// I/O errors.
    pub fn write_palettes(&self, p: &Palettes) -> Result<()> {
        self.write_block(CMD_RGBTAB.0, CMD_RGBTAB.1, &p.raw)
    }

    /// Read the key matrix.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn read_key_matrix(&self) -> Result<KeyMatrix> {
        KeyMatrix::from_bytes(&self.read_block(CMD_KEYS.0, CMD_KEYS.1)?)
    }

    /// Write the key matrix.
    ///
    /// # Errors
    /// I/O errors.
    pub fn write_key_matrix(&self, m: &KeyMatrix) -> Result<()> {
        self.write_block(CMD_KEYS.0, CMD_KEYS.1, &m.to_bytes())
    }

    /// Read the custom-colour block (both pages).
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn read_ledmap(&self) -> Result<LedMap> {
        let mut v = Vec::with_capacity(LEDMAP_LEN);
        for p in LEDMAP_PAGES {
            v.extend(self.read_block(CMD_LEDMAP, p)?);
        }
        Ok(LedMap::from_bytes(&v))
    }

    /// Write the custom-colour block (both pages).
    ///
    /// # Errors
    /// I/O errors.
    pub fn write_ledmap(&self, l: &LedMap) -> Result<()> {
        for (page, data) in LEDMAP_PAGES.iter().zip(l.raw.chunks(PAGE_LEN)) {
            self.write_block(CMD_LEDMAP, *page, data)?;
        }
        Ok(())
    }

    /// Read all 32 macro slots as raw bytes (4096).
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn read_macro_blob(&self) -> Result<Vec<u8>> {
        let mut v = Vec::with_capacity(MACRO_BLOB_LEN);
        for p in MACRO_PAGES {
            v.extend(self.read_block(CMD_MACRO, p)?);
        }
        Ok(v)
    }

    /// Write all 32 macro slots from raw bytes. Shorter input is zero-padded (clearing the remaining slots).
    ///
    /// # Errors
    /// [`Error::Invalid`] if `blob` is longer than 4096 bytes, otherwise I/O errors.
    pub fn write_macro_blob(&self, blob: &[u8]) -> Result<()> {
        if blob.len() > MACRO_BLOB_LEN {
            return invalid("macro data longer than 4096 bytes");
        }
        let mut b = blob.to_vec();
        b.resize(MACRO_BLOB_LEN, 0);
        for (page, data) in MACRO_PAGES.iter().zip(b.chunks(PAGE_LEN)) {
            self.write_block(CMD_MACRO, *page, data)?;
        }
        Ok(())
    }

    fn update_config(&self, f: impl FnOnce(&mut Config) -> Result<()>) -> Result<()> {
        self.transaction(|kb| {
            let mut c = kb.read_config()?;
            f(&mut c)?;
            kb.write_config(&c)
        })
    }

    // ------------------------------------------------------------------ lighting

    /// The active effect, its settings and palette, and the custom group.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn lighting(&self) -> Result<Lighting> {
        self.transaction(|kb| {
            let cfg = kb.read_config()?;
            let effect = cfg.effect();
            let palette = kb.read_palettes()?.get(effect).to_vec();
            Ok(Lighting { effect, settings: cfg.settings(effect), palette, custom_group: cfg.custom_group() })
        })
    }

    /// Switch to a built-in effect, keeping its stored settings.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn set_effect(&self, e: Effect) -> Result<()> {
        self.update_config(|c| {
            c.set_effect(e);
            Ok(())
        })
    }

    /// Switch to an effect with the given settings.
    ///
    /// # Errors
    /// [`Error::Invalid`] for [`Effect::Off`] or out-of-range settings, otherwise I/O or protocol errors.
    pub fn set_effect_with(&self, e: Effect, s: EffectSettings) -> Result<()> {
        self.update_config(|c| {
            c.set_settings(e, s)?;
            c.set_effect(e);
            Ok(())
        })
    }

    /// Stored settings of any effect, not only the active one (`None` for [`Effect::Off`]).
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn effect_settings(&self, e: Effect) -> Result<Option<EffectSettings>> {
        Ok(self.read_config()?.settings(e))
    }

    /// Change the settings of an effect without activating it.
    ///
    /// # Errors
    /// [`Error::Invalid`] for [`Effect::Off`] or out-of-range settings, otherwise I/O or protocol errors.
    pub fn set_effect_settings(&self, e: Effect, s: EffectSettings) -> Result<()> {
        self.update_config(|c| c.set_settings(e, s))
    }

    fn modify_active(&self, f: impl FnOnce(&mut EffectSettings)) -> Result<()> {
        self.update_config(|c| {
            let e = c.effect();
            let mut s = c.settings(e).ok_or_else(|| Error::Invalid("the lighting is off".into()))?;
            f(&mut s);
            c.set_settings(e, s)
        })
    }

    /// Set the brightness (0..=4) of the active effect.
    ///
    /// # Errors
    /// [`Error::Invalid`] if out of range or the lighting is off, otherwise I/O or protocol errors.
    pub fn set_brightness(&self, b: u8) -> Result<()> {
        self.modify_active(|s| s.brightness = b)
    }

    /// Set the speed (0..=4) of the active effect.
    ///
    /// # Errors
    /// [`Error::Invalid`] if out of range or the lighting is off, otherwise I/O or protocol errors.
    pub fn set_speed(&self, v: u8) -> Result<()> {
        self.modify_active(|s| s.speed = v)
    }

    /// Choose a palette slot or rainbow for the active effect.
    ///
    /// # Errors
    /// [`Error::Invalid`] if out of range or the lighting is off, otherwise I/O or protocol errors.
    pub fn set_color_choice(&self, c: ColorChoice) -> Result<()> {
        self.modify_active(|s| s.color = c)
    }

    /// Light the whole keyboard in one colour (the static effect, palette slot 0).
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn set_solid_color(&self, c: Rgb) -> Result<()> {
        self.set_effect_color(Effect::Static, c)
    }

    /// Activate `e` in a single colour: writes `c` to its palette slot 0 and selects that slot.
    ///
    /// # Errors
    /// [`Error::Invalid`] if the effect has no selectable colour ([`Effect::has_color`]), otherwise I/O or
    /// protocol errors.
    pub fn set_effect_color(&self, e: Effect, c: Rgb) -> Result<()> {
        if !e.has_color() {
            return invalid(format!("effect {e} has no selectable colour"));
        }
        self.transaction(|kb| {
            let mut p = kb.read_palettes()?;
            p.set(e, 0, c)?;
            kb.write_palettes(&p)?;
            let mut cfg = kb.read_config()?;
            let s = cfg.settings(e).ok_or_else(|| Error::Invalid(format!("effect {e} has no settings")))?;
            cfg.set_settings(e, EffectSettings { color: ColorChoice::Slot(0), ..s })?;
            cfg.set_effect(e);
            kb.write_config(&cfg)
        })
    }

    /// The 7-colour palette of an effect.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn palette(&self, e: Effect) -> Result<[Rgb; 7]> {
        Ok(self.read_palettes()?.get(e))
    }

    /// Change one palette slot (0..=6) of an effect.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `slot > 6`, otherwise I/O or protocol errors.
    pub fn set_palette_color(&self, e: Effect, slot: u8, c: Rgb) -> Result<()> {
        self.transaction(|kb| {
            let mut p = kb.read_palettes()?;
            p.set(e, slot, c)?;
            kb.write_palettes(&p)
        })
    }

    /// Replace the whole palette of an effect.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn set_palette(&self, e: Effect, colors: &[Rgb; 7]) -> Result<()> {
        self.transaction(|kb| {
            let mut p = kb.read_palettes()?;
            for (slot, c) in (0u8..).zip(colors) {
                p.set(e, slot, *c)?;
            }
            kb.write_palettes(&p)
        })
    }

    // ------------------------------------------------------------------ custom per-key colours

    /// Colours of every key in custom group 0..=4.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `group > 4`, otherwise I/O or protocol errors.
    pub fn custom_colors(&self, group: u8) -> Result<Vec<(Key, Rgb)>> {
        self.read_ledmap()?.group(group)
    }

    /// Paint keys in a custom group. If `fill` is given, every key is set to it first, then `keys` are applied.
    /// If `activate`, switches to the custom effect showing this group.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `group > 4`, otherwise I/O or protocol errors.
    pub fn set_custom_colors(&self, group: u8, fill: Option<Rgb>, keys: &[(Key, Rgb)], activate: bool) -> Result<()> {
        self.transaction(|kb| {
            let mut l = kb.read_ledmap()?;
            if let Some(c) = fill {
                l.fill(group, c)?;
            }
            for (k, c) in keys {
                l.set(group, *k, *c)?;
            }
            kb.write_ledmap(&l)?;
            if activate {
                let mut c = kb.read_config()?;
                c.set_effect(Effect::Custom);
                c.set_custom_group(group)?;
                kb.write_config(&c)?;
            }
            Ok(())
        })
    }

    /// Switch to the custom effect showing group 0..=4.
    ///
    /// # Errors
    /// [`Error::Invalid`] if `group > 4`, otherwise I/O or protocol errors.
    pub fn show_custom_group(&self, group: u8) -> Result<()> {
        self.update_config(|c| {
            c.set_custom_group(group)?;
            c.set_effect(Effect::Custom);
            Ok(())
        })
    }

    // ------------------------------------------------------------------ keys

    /// Every key with its base and Fn-layer function, in layout order.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn key_bindings(&self) -> Result<Vec<KeyBinding>> {
        let m = self.read_key_matrix()?;
        Ok(Key::all().map(|k| m.binding(k)).collect())
    }

    /// One key's function on a layer (`None` for the Fn layer of a key without one).
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn key_action(&self, key: Key, layer: Layer) -> Result<Option<KeyAction>> {
        Ok(self.read_key_matrix()?.get(key, layer))
    }

    /// Remap a key. Returns `true` if the key's Fn-layer function had to be removed (see [`KeyMatrix::set`]).
    ///
    /// Binding a macro doesn't store the macro; write it with [`K668::set_macro`].
    ///
    /// # Errors
    /// [`Error::Invalid`] for an invalid action or when no Fn slot is free, otherwise I/O or protocol errors.
    pub fn set_key_action(&self, key: Key, layer: Layer, action: KeyAction) -> Result<bool> {
        self.transaction(|kb| {
            let mut m = kb.read_key_matrix()?;
            let dropped = m.set(key, layer, action)?;
            kb.write_key_matrix(&m)?;
            Ok(dropped)
        })
    }

    /// Put keys back to their factory functions (both layers).
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn reset_keys(&self, keys: &[Key]) -> Result<()> {
        let orig = Backup::original().key_matrix()?;
        self.transaction(|kb| {
            let mut m = kb.read_key_matrix()?;
            for k in keys {
                m.reset_key(*k, &orig);
            }
            kb.write_key_matrix(&m)
        })
    }

    /// Put the whole key matrix back to factory.
    ///
    /// # Errors
    /// I/O errors.
    pub fn reset_all_keys(&self) -> Result<()> {
        self.write_key_matrix(&Backup::original().key_matrix()?)
    }

    // ------------------------------------------------------------------ macros

    /// All 32 macro slots (index 0 is slot 1). Empty slots are `None`.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn macros(&self) -> Result<Vec<Option<Macro>>> {
        let b = self.read_macro_blob()?;
        Ok(b.chunks(MACRO_SIZE).take(MAX_MACROS).map(Macro::decode).collect())
    }

    /// Store a macro in slot 1..=32, or clear the slot with `None`. Bind it to a key with
    /// [`KeyAction::Macro`] and [`K668::set_key_action`].
    ///
    /// # Errors
    /// [`Error::Invalid`] for a bad slot or a macro that doesn't fit, otherwise I/O or protocol errors.
    pub fn set_macro(&self, slot: u8, m: Option<&Macro>) -> Result<()> {
        if !(1..=MAX_MACROS).contains(&usize::from(slot)) {
            return invalid("macro slot must be 1..=32");
        }
        let bytes = m.map_or(Ok([0u8; MACRO_SIZE]), Macro::encode)?;
        let i = usize::from(slot) - 1;
        let (page, off) = (MACRO_PAGES[i / 8], (i % 8) * MACRO_SIZE);
        self.transaction(|kb| {
            let mut data = kb.read_block(CMD_MACRO, page)?;
            data[off..off + MACRO_SIZE].copy_from_slice(&bytes);
            kb.write_block(CMD_MACRO, page, &data)
        })
    }

    /// The first empty macro slot (1..=32), if any.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn free_macro_slot(&self) -> Result<Option<u8>> {
        Ok(self.macros()?.iter().position(Option::is_none).and_then(|i| u8::try_from(i + 1).ok()))
    }

    // ------------------------------------------------------------------ live

    /// Show a frame immediately (software lighting). It stays until [`K668::restore_lighting`] or any
    /// config write. Frames aren't stored in flash, so they're fine to send at 30+ fps.
    ///
    /// # Errors
    /// I/O errors.
    pub fn send_frame(&self, f: &Frame) -> Result<()> {
        let mut pkt = [0u8; REPORT_FRAME_LEN];
        pkt[..4].copy_from_slice(&[REPORT_FRAME, 0x0A, 0x7A, 0x01]);
        for (dst, c) in pkt[4..].chunks_exact_mut(3).zip(&f.colors) {
            dst.copy_from_slice(&[c.r, c.g, c.b]);
        }
        let _g = lock(&self.io);
        self.set_report(&pkt)
    }

    /// Leave live mode and return to the stored effect (rewrites the config block unchanged).
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn restore_lighting(&self) -> Result<()> {
        self.update_config(|_| Ok(()))
    }

    // ------------------------------------------------------------------ backup

    /// Read everything: config, keys, palettes, custom colours and macros.
    ///
    /// # Errors
    /// I/O or protocol errors.
    pub fn backup(&self) -> Result<Backup> {
        self.transaction(|kb| {
            Ok(Backup {
                cfg: Some(kb.read_config()?.raw.to_vec()),
                keys: Some(kb.read_key_matrix()?.to_bytes()),
                rgbtab: Some(kb.read_palettes()?.raw.to_vec()),
                ledmap: Some(kb.read_ledmap()?.raw),
                macros: Some(kb.read_macro_blob()?),
            })
        })
    }

    /// Write back whatever parts the backup contains. Every part is validated before anything is written.
    ///
    /// # Errors
    /// [`Error::Invalid`] if a part has the wrong size (nothing is written then), otherwise I/O errors.
    pub fn restore(&self, b: &Backup) -> Result<()> {
        let cfg = b.cfg.as_deref().map(Config::from_bytes).transpose()?;
        let keys = b.keys.as_deref().map(KeyMatrix::from_bytes).transpose()?;
        let check = |part: &Option<Vec<u8>>, name: &str, min: usize, max: usize| match part {
            Some(v) if v.len() < min || v.len() > max => invalid(format!("backup part {name:?} has {} bytes", v.len())),
            _ => Ok(()),
        };
        check(&b.rgbtab, "rgbtab", crate::lighting::PALETTE_LEN, PAGE_LEN)?;
        check(&b.ledmap, "ledmap", LEDMAP_LEN, LEDMAP_LEN)?;
        check(&b.macros, "macros", MACRO_BLOB_LEN, MACRO_BLOB_LEN)?;
        check(&b.keys, "keys", KEY_MATRIX_LEN, KEY_MATRIX_LEN)?;
        self.transaction(|kb| {
            if let Some(m) = &b.macros {
                kb.write_macro_blob(m)?;
            }
            if let Some(l) = &b.ledmap {
                kb.write_ledmap(&LedMap::from_bytes(l))?;
            }
            if let Some(r) = &b.rgbtab {
                kb.write_palettes(&Palettes::from_bytes(r))?;
            }
            if let Some(k) = &keys {
                kb.write_key_matrix(k)?;
            }
            if let Some(c) = &cfg {
                kb.write_config(c)?;
            }
            Ok(())
        })
    }

    /// Restore the factory configuration, keys, palettes and macros ([`Backup::original`]).
    /// Custom per-key colours aren't part of it and stay as they are.
    ///
    /// # Errors
    /// I/O errors.
    pub fn restore_original(&self) -> Result<()> {
        self.restore(&Backup::original())
    }
}
