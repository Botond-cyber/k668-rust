//! Software ("live") lighting: stream full-keyboard frames at any rate.
//!
//! ```no_run
//! use std::sync::atomic::AtomicBool;
//! use k668::{K668, Frame, LiveEffect, Rgb};
//!
//! let kb = K668::open()?;
//! kb.send_frame(&Frame::filled(Rgb::new(255, 0, 0)))?;      // one-shot
//! let stop = AtomicBool::new(false);                      // set it from another thread to end
//! kb.run_live(30, &stop, |t| LiveEffect::Wave { speed: 0.25 }.frame(t))?;
//! # Ok::<(), k668::Error>(())
//! ```

use std::collections::BTreeMap;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::color::Rgb;
use crate::device::K668;
use crate::error::{Error, Result};
use crate::layout::{Key, NUM_MATRIX};

/// One frame of software lighting: a colour per key.
///
/// Serializes as a map `{"ESC": "#ff0000", ...}`. When deserializing, missing keys are black.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Colours indexed by [`Key::matrix_index`].
    pub colors: [Rgb; NUM_MATRIX],
}

impl Default for Frame {
    fn default() -> Self {
        Frame { colors: [Rgb::BLACK; NUM_MATRIX] }
    }
}

impl Frame {
    /// All keys off.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// All keys in one colour.
    #[must_use]
    pub fn filled(c: Rgb) -> Self {
        Frame { colors: [c; NUM_MATRIX] }
    }

    /// Build a frame from a function of the key (use [`Key::center`] for its position).
    #[must_use]
    pub fn from_fn(mut f: impl FnMut(Key) -> Rgb) -> Self {
        let mut fr = Frame::new();
        for k in Key::all() {
            fr.set(k, f(k));
        }
        fr
    }

    /// Set one key. Returns `self` for chaining.
    pub fn set(&mut self, k: Key, c: Rgb) -> &mut Self {
        self.colors[k.matrix_index()] = c;
        self
    }

    /// Colour of one key.
    #[must_use]
    pub fn get(&self, k: Key) -> Rgb {
        self.colors[k.matrix_index()]
    }

    /// Set every key. Returns `self` for chaining.
    pub fn fill(&mut self, c: Rgb) -> &mut Self {
        self.colors = [c; NUM_MATRIX];
        self
    }
}

impl Serialize for Frame {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let m: BTreeMap<&str, Rgb> = Key::all().map(|k| (k.name(), self.get(k))).collect();
        m.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Frame {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let m = BTreeMap::<Key, Rgb>::deserialize(d)?;
        let mut f = Frame::new();
        for (k, c) in m {
            f.set(k, c);
        }
        Ok(f)
    }
}

/// Ready-made animations. [`LiveEffect::frame`] takes seconds since the start.
///
/// Serializes with an `"effect"` tag: `{"effect": "wave", "speed": 0.25}`, `{"effect": "cycle"}`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "lowercase")]
pub enum LiveEffect {
    /// A rainbow sweeping left to right.
    Wave {
        /// Turns per second (0.25 looks good).
        speed: f32,
    },
    /// A rainbow rotating around the centre.
    Spiral {
        /// Turns per second (0.25 looks good).
        speed: f32,
    },
    /// One colour fading in and out.
    Breathe {
        /// The colour at full brightness.
        color: Rgb,
    },
    /// The whole keyboard slowly cycling through hues.
    Cycle,
    /// One static colour.
    Solid {
        /// The colour.
        color: Rgb,
    },
}

impl LiveEffect {
    /// The frame at `t` seconds.
    #[must_use]
    pub fn frame(&self, t: f32) -> Frame {
        match *self {
            LiveEffect::Wave { speed } => Frame::from_fn(|k| Rgb::hsv(k.center().0 - t * speed, 1.0, 1.0)),
            LiveEffect::Spiral { speed } => Frame::from_fn(|k| {
                let (x, y) = k.center();
                let angle = (y - 0.5).atan2((x - 0.5) * 2.5) / std::f32::consts::TAU;
                Rgb::hsv(angle + t * speed, 1.0, 1.0)
            }),
            LiveEffect::Breathe { color } => Frame::filled(color.scale(((t * 2.0).sin() + 1.0) / 2.0)),
            LiveEffect::Cycle => Frame::filled(Rgb::hsv(t * 0.1, 1.0, 1.0)),
            LiveEffect::Solid { color } => Frame::filled(color),
        }
    }
}

impl K668 {
    /// Stream frames from `f(seconds since start)` at `fps` until `stop` is set, then restore the stored effect
    /// (also after an error).
    ///
    /// # Errors
    /// The first I/O error while streaming or restoring.
    pub fn run_live(&self, fps: u32, stop: &AtomicBool, mut f: impl FnMut(f32) -> Frame) -> Result<()> {
        let period = Duration::from_secs(1) / fps.max(1);
        let t0 = Instant::now();
        let streamed = (|| {
            while !stop.load(Ordering::Relaxed) {
                let start = Instant::now();
                self.send_frame(&f(t0.elapsed().as_secs_f32()))?;
                if let Some(rest) = period.checked_sub(start.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
            Ok(())
        })();
        let restored = self.restore_lighting();
        streamed.and(restored)
    }

    /// Spectrum visualiser fed from the default audio output monitor (`pw-record` from PipeWire, or `parec`
    /// from PulseAudio). Runs until `stop` is set; `stop` is checked about 20 times per second.
    ///
    /// # Errors
    /// [`Error::Invalid`] if neither recorder is installed, otherwise I/O errors (including the recorder exiting).
    pub fn run_music(&self, gain: f32, stop: &AtomicBool) -> Result<()> {
        let mut spec = Spectrum::new(22_050, 1024);
        spec.gain = gain;
        let mut child = capture_audio(spec.rate)?;
        let mut out = child.stdout.take().ok_or_else(|| Error::Invalid("recorder has no stdout".into()))?;
        let mut raw = vec![0u8; spec.size * 2];
        let streamed = (|| {
            while !stop.load(Ordering::Relaxed) {
                out.read_exact(&mut raw)?;
                let samples: Vec<i16> = raw.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
                self.send_frame(&spec.process(&samples))?;
            }
            Ok(())
        })();
        let _ = child.kill();
        let _ = child.wait();
        let restored = self.restore_lighting();
        streamed.and(restored)
    }
}

/// Start recording mono `s16le` audio at `rate` Hz from the default output monitor.
/// Read the samples from the child's stdout, and kill the child when done.
///
/// # Errors
/// [`Error::Invalid`] if neither `pw-record` nor `parec` can be started.
pub fn capture_audio(rate: u32) -> Result<Child> {
    let r = rate.to_string();
    let spawn = |prog: &str, args: &[&str]| {
        Command::new(prog).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
    };
    spawn("pw-record", &["--rate", &r, "--channels", "1", "--format", "s16", "-"])
        .or_else(|_| spawn("parec", &["--rate", &r, "--channels", "1", "--format", "s16le", "--latency-msec", "20"]))
        .map_err(|_| Error::Invalid("need pw-record (PipeWire) or parec (PulseAudio)".into()))
}

const COLS: usize = 22;

/// Turns audio blocks into spectrum-bar frames: 22 log-spaced bands from 40 Hz to 10 kHz across the keyboard,
/// bass on the left. Use it with your own audio source.
#[derive(Debug, Clone)]
pub struct Spectrum {
    /// Sample rate in Hz.
    pub rate: u32,
    /// Samples per block (a power of two).
    pub size: usize,
    /// Sensitivity multiplier (1.0 by default).
    pub gain: f32,
    window: Vec<f32>,
    edges: Vec<usize>,
    peak: Vec<f32>,
    level: Vec<f32>,
}

impl Spectrum {
    /// A new analyser. `size` = 1024 at 22 050 Hz works well.
    ///
    /// # Panics
    /// If `size` isn't a power of two of at least 64.
    #[must_use]
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn new(rate: u32, size: usize) -> Self {
        assert!(size.is_power_of_two() && size >= 64, "Spectrum size must be a power of two >= 64");
        let n = size as f32;
        let window = (0..size).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n).cos()).collect();
        let edges = (0..=COLS)
            .map(|i| {
                let hz = 40.0 * (10_000.0f32 / 40.0).powf(i as f32 / COLS as f32);
                ((hz * n / rate as f32) as usize + 1).min(size / 2)
            })
            .collect();
        Spectrum { rate, size, gain: 1.0, window, edges, peak: vec![1e-3; COLS], level: vec![0.0; COLS] }
    }

    /// Feed one block of `size` samples (missing samples count as silence) and get the next frame.
    #[must_use]
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn process(&mut self, samples: &[i16]) -> Frame {
        let n = self.size;
        let mut re: Vec<f32> =
            (0..n).map(|i| f32::from(samples.get(i).copied().unwrap_or(0)) / 32768.0 * self.window[i]).collect();
        let mut im = vec![0.0f32; n];
        fft(&mut re, &mut im);
        for b in 0..COLS {
            let lo = self.edges[b].min(n / 2 - 1);
            let hi = self.edges[b + 1].clamp(lo + 1, n / 2);
            let e = (lo..hi).map(|i| re[i].hypot(im[i])).sum::<f32>() / (hi - lo) as f32;
            self.peak[b] = (self.peak[b] * 0.995).max(e).max(1e-3);
            let target = (self.gain * e / self.peak[b]).min(1.0);
            self.level[b] = target.max(self.level[b] * 0.85);
        }
        Frame::from_fn(|k| {
            let (x, y) = k.center();
            let band = ((x * COLS as f32) as usize).min(COLS - 1);
            let height = 1.0 - y;
            if height <= self.level[band] + 0.05 {
                Rgb::hsv(0.66 - 0.66 * height, 1.0, 1.0)
            } else {
                Rgb::BLACK
            }
        })
    }
}

/// In-place iterative radix-2 FFT. `re.len()` must be a power of two.
#[allow(clippy::cast_precision_loss)]
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let step = -std::f32::consts::TAU / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wi, wr) = (step * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - xr;
                im[b] = im[a] - xi;
                re[a] += xr;
                im[a] += xi;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_finds_a_pure_tone() {
        let n = 256;
        let mut re: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 8.0 * i as f32 / n as f32).sin()).collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        let mags: Vec<f32> = (0..n / 2).map(|i| re[i].hypot(im[i])).collect();
        let peak = mags.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(peak, 8);
        assert!((mags[8] - n as f32 / 2.0).abs() < 1e-2);
    }

    #[test]
    fn spectrum_lights_bass_on_the_left() {
        let mut s = Spectrum::new(22_050, 1024);
        let tone: Vec<i16> =
            (0..1024).map(|i| (12000.0 * (std::f32::consts::TAU * 60.0 * i as f32 / 22_050.0).sin()) as i16).collect();
        let f = s.process(&tone);
        assert_ne!(f.get("LCTRL".parse().unwrap()), Rgb::BLACK);
        assert_eq!(s.process(&[]).colors.len(), NUM_MATRIX);
    }

    #[test]
    fn frame_serde_and_effects() {
        let mut f = Frame::new();
        f.set("ESC".parse().unwrap(), Rgb::new(255, 0, 0));
        let j = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<Frame>(&j).unwrap(), f);
        assert_eq!(serde_json::from_str::<Frame>("{}").unwrap(), Frame::new());
        let fx: LiveEffect = serde_json::from_str(r##"{"effect":"breathe","color":"#0096ff"}"##).unwrap();
        assert_eq!(fx, LiveEffect::Breathe { color: Rgb::new(0, 150, 255) });
        assert_eq!(LiveEffect::Solid { color: Rgb::WHITE }.frame(1.0), Frame::filled(Rgb::WHITE));
        assert_ne!(LiveEffect::Wave { speed: 0.25 }.frame(0.0), LiveEffect::Wave { speed: 0.25 }.frame(1.0));
    }
}
