//! Listening to sound, so the clouds can swell with the music.
//!
//! The user picks the source in the settings window:
//! * **Computer audio** - whatever is playing through the speakers.
//!   - Windows: "WASAPI loopback" (Windows lets a program record what the
//!     speakers are playing). We use the `cpal` audio library for it.
//!   - Linux/Omarchy: the PipeWire (or PulseAudio) "monitor" of the speakers,
//!     through the PulseAudio "simple" API, which PipeWire also speaks.
//! * **Microphone** - the default recording device.
//!
//! Sound arrives in a background thread (a second line of work running at the
//! same time as the drawing). That thread works out the loudness of the last few
//! milliseconds and stores it in a shared number; the drawing code reads it each
//! frame with [`AudioListener::level`]. The sound itself is never stored or sent
//! anywhere.

use camo_core::AudioSource;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// Numbers shared between the listening thread and the drawing code.
///
/// "Atomic" types can be read and written from two threads at once safely. There
/// is no atomic decimal number, so the loudness (an `f32`) is stored as its raw
/// 32 bits in an `AtomicU32`.
#[derive(Default)]
struct Shared {
    level_bits: AtomicU32,
    stop: AtomicBool,
    /// A short description of the last problem, for the settings window.
    error: std::sync::Mutex<Option<String>>,
}

impl Shared {
    fn set_level(&self, rms: f32) {
        self.level_bits.store(rms.to_bits(), Ordering::Relaxed);
    }
    fn set_error(&self, e: String) {
        if let Ok(mut slot) = self.error.lock() {
            *slot = Some(e);
        }
    }
}

/// Root-mean-square loudness of some samples (the same measure the demo's
/// analyser used): square every sample, average, take the square root.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// A running listener. Dropping it (letting it go out of use) stops listening.
pub struct AudioListener {
    source: AudioSource,
    shared: Arc<Shared>,
}

impl AudioListener {
    /// Start listening to `source`. `AudioSource::Off` listens to nothing.
    pub fn start(source: AudioSource) -> AudioListener {
        let shared = Arc::new(Shared::default());
        if source != AudioSource::Off {
            let thread_shared = shared.clone();
            // `std::thread::spawn` starts the background thread. `move` hands the
            // closure its own copy of `thread_shared`.
            let result = std::thread::Builder::new().name("camo-audio".into()).spawn(move || {
                if let Err(e) = platform::listen(source, &thread_shared) {
                    thread_shared.set_error(e);
                }
                thread_shared.set_level(0.0);
            });
            if let Err(e) = result {
                shared.set_error(format!("could not start the audio thread: {e}"));
            }
        }
        AudioListener { source, shared }
    }

    /// Which source this listener is using.
    pub fn source(&self) -> AudioSource {
        self.source
    }

    /// The latest loudness (root-mean-square, 0 = silence, about 0.3 = loud music).
    pub fn level(&self) -> f64 {
        f32::from_bits(self.shared.level_bits.load(Ordering::Relaxed)) as f64
    }

    /// The last problem, if listening failed (for example no microphone).
    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().ok().and_then(|e| e.clone())
    }
}

// `impl Drop` runs automatically when the listener is thrown away.
impl Drop for AudioListener {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// The platform-specific parts. `#[cfg(...)]` includes a block only when building
// for that system, so each build only contains its own version of `platform`.
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
mod platform {
    use super::{rms, Shared};
    use camo_core::AudioSource;
    use libpulse_binding::def::BufferAttr;
    use libpulse_binding::sample::{Format, Spec};
    use libpulse_binding::stream::Direction;
    use libpulse_simple_binding::Simple;
    use std::sync::atomic::Ordering;

    /// Record from PipeWire / PulseAudio until asked to stop.
    pub fn listen(source: AudioSource, shared: &Shared) -> Result<(), String> {
        let spec = Spec { format: Format::F32le, channels: 1, rate: 44_100 };
        // "@DEFAULT_MONITOR@" is the speakers' monitor (what is playing);
        // `None` means the default input (the microphone).
        let device = match source {
            AudioSource::Computer => Some("@DEFAULT_MONITOR@"),
            _ => None,
        };
        // Ask for small chunks (1024 samples, about 23 ms) so the swell keeps time.
        let attr = BufferAttr { maxlength: u32::MAX, tlength: u32::MAX, prebuf: u32::MAX, minreq: u32::MAX, fragsize: 4096 };
        let simple = Simple::new(None, "Rusty Camo", Direction::Record, device, "music reaction", &spec, None, Some(&attr))
            .map_err(|e| format!("could not open the sound input: {e}"))?;
        let mut bytes = vec![0u8; 1024 * 4];
        while !shared.stop.load(Ordering::Relaxed) {
            simple.read(&mut bytes).map_err(|e| format!("sound input stopped: {e}"))?;
            // Four bytes per sample, little-endian 32-bit float.
            let samples: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            shared.set_level(rms(&samples));
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::{rms, Shared};
    use camo_core::AudioSource;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    /// Record with WASAPI until asked to stop.
    pub fn listen(source: AudioSource, shared: &Shared) -> Result<(), String> {
        let host = cpal::default_host();
        // For computer audio we open the *output* device for recording, which
        // cpal turns into a WASAPI loopback recording.
        let (device, config) = match source {
            AudioSource::Computer => {
                let d = host.default_output_device().ok_or("no speakers / output device found")?;
                let c = d.default_output_config().map_err(|e| e.to_string())?;
                (d, c)
            }
            _ => {
                let d = host.default_input_device().ok_or("no microphone / input device found")?;
                let c = d.default_input_config().map_err(|e| e.to_string())?;
                (d, c)
            }
        };
        let channels = config.channels().max(1) as usize;
        let format = config.sample_format();
        // The callback runs on cpal's own thread, so it needs its own handle to
        // the shared numbers. A raw pointer would be unsafe; an `Arc` is not.
        let level = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let level_cb = level.clone();
        let mut window: Vec<f32> = Vec::with_capacity(2048);
        let mut push = move |mono: f32| {
            window.push(mono);
            if window.len() >= 1024 {
                level_cb.store(rms(&window).to_bits(), Ordering::Relaxed);
                window.clear();
            }
        };
        let err = |e: cpal::Error| eprintln!("audio error: {e}");
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_input_stream::<f32, _, _>(
                config.into(),
                move |data: &[f32], _| data.chunks(channels).for_each(|f| push(f.iter().sum::<f32>() / f.len() as f32)),
                err,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream::<i16, _, _>(
                config.into(),
                move |data: &[i16], _| {
                    data.chunks(channels).for_each(|f| push(f.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / f.len() as f32))
                },
                err,
                None,
            ),
            other => return Err(format!("unsupported sound format {other:?}")),
        }
        .map_err(|e| format!("could not open the sound input: {e}"))?;
        stream.play().map_err(|e| e.to_string())?;
        // Keep the stream alive and copy the level across until asked to stop.
        while !shared.stop.load(Ordering::Relaxed) {
            shared.level_bits.store(level.load(Ordering::Relaxed), Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Ok(())
    }
}

// Any other system: no sound input.
#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    pub fn listen(_: camo_core::AudioSource, _: &super::Shared) -> Result<(), String> {
        Err("sound input is not supported on this system".into())
    }
}
