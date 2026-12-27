//! Listening to what the computer plays, or to the microphone.
//!
//! The sound is only measured (see `music.rs`); it is never kept or sent anywhere.
//! Listening runs on a thread of its own and leaves what it heard in a shared slot,
//! which the drawing code reads each frame.

use crate::music::Heard;
use crate::settings::SoundSource;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Shared {
    heard: Mutex<Heard>,
    error: Mutex<Option<String>>,
    stop: AtomicBool,
}

/// Dropping it stops listening.
pub struct Listener {
    source: SoundSource,
    shared: Arc<Shared>,
}

impl Listener {
    pub fn start(source: SoundSource) -> Listener {
        let shared = Arc::new(Shared::default());
        if source != SoundSource::Off {
            let s = shared.clone();
            std::thread::spawn(move || {
                let r = platform::listen(source, &s);
                // Whatever was last heard must not hang on after the sound stops.
                *s.heard.lock().unwrap() = Heard::default();
                *s.error.lock().unwrap() = r.err();
            });
        }
        Listener { source, shared }
    }

    pub fn source(&self) -> SoundSource {
        self.source
    }

    /// What was heard lately; `None` when not listening.
    pub fn heard(&self) -> Option<Heard> {
        (self.source != SoundSource::Off).then(|| self.shared.heard.lock().unwrap().clone())
    }

    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().unwrap().clone()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use crate::music::Analyser;
    use libpulse_binding::def::BufferAttr;
    use libpulse_binding::sample::{Format, Spec};
    use libpulse_binding::stream::Direction;
    use libpulse_simple_binding::Simple;

    /// Record from PipeWire or PulseAudio until asked to stop.
    pub fn listen(source: SoundSource, shared: &Arc<Shared>) -> Result<(), String> {
        let spec = Spec { format: Format::F32le, channels: 1, rate: 44_100 };
        // The speakers' "monitor" is what is playing; `None` is the usual microphone.
        let device = (source == SoundSource::Computer).then_some("@DEFAULT_MONITOR@");
        // Small chunks (512 samples, 12 ms) so the picture keeps time.
        let attr = BufferAttr { maxlength: u32::MAX, tlength: u32::MAX, prebuf: u32::MAX, minreq: u32::MAX, fragsize: 2048 };
        let input = Simple::new(None, "Rusty Media", Direction::Record, device, "moving to music", &spec, None, Some(&attr))
            .map_err(|e| format!("could not open the sound input: {e}"))?;
        let mut an = Analyser::new(spec.rate as f32);
        let mut bytes = [0u8; 2048];
        while !shared.stop.load(Ordering::Relaxed) {
            input.read(&mut bytes).map_err(|e| format!("the sound input stopped: {e}"))?;
            for b in bytes.as_chunks().0 {
                if an.push(f32::from_le_bytes(*b)) {
                    *shared.heard.lock().unwrap() = an.heard.clone();
                }
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use crate::music::Analyser;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::time::{Duration, Instant};

    /// Record with WASAPI until asked to stop.
    pub fn listen(source: SoundSource, shared: &Arc<Shared>) -> Result<(), String> {
        let host = cpal::default_host();
        // Recording from the *output* device gives what the speakers are playing.
        let (device, config) = if source == SoundSource::Computer {
            let d = host.default_output_device().ok_or("no speakers found")?;
            let c = d.default_output_config().map_err(|e| e.to_string())?;
            (d, c)
        } else {
            let d = host.default_input_device().ok_or("no microphone found")?;
            let c = d.default_input_config().map_err(|e| e.to_string())?;
            (d, c)
        };
        let channels = config.channels().max(1) as usize;
        let format = config.sample_format();
        let mut an = Analyser::new(config.sample_rate() as f32);
        // Windows sends nothing at all while nothing plays, so note when sound last came.
        let last = Arc::new(Mutex::new(Instant::now()));
        let (out, came) = (shared.clone(), last.clone());
        let mut push = move |x: f32| {
            if an.push(x) {
                *out.heard.lock().unwrap() = an.heard.clone();
                *came.lock().unwrap() = Instant::now();
            }
        };
        let problem = shared.clone();
        let err = move |e: cpal::Error| *problem.error.lock().unwrap() = Some(e.to_string());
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
        while !shared.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
            if last.lock().unwrap().elapsed() > Duration::from_millis(300) {
                let mut h = shared.heard.lock().unwrap();
                *h = Heard { hits: h.hits, ..Default::default() };
            }
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    pub fn listen(_: super::SoundSource, _: &std::sync::Arc<super::Shared>) -> Result<(), String> {
        Err("sound input is not supported on this system".into())
    }
}
