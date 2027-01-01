//! Checked by the compiler only; it was never run. There is no echo canceller here, so the microphone is not listened
//! to while the app speaks.

use crate::queue::Queue;
use crate::rate::Resampler;
use crate::{Event, HEARD_RATE, SPOKEN_RATE, Use};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

type On = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Devices {
    queue: Arc<Queue>,
    /// Closing it ends the thread that owns the streams.
    _end: Sender<()>,
}

impl Devices {
    pub fn open(what: Use, on: On) -> Result<Self, String> {
        let queue: Arc<Queue> = Arc::default();
        let (end, ended) = channel::<()>();
        let (ready, is_ready) = channel();
        let q = queue.clone();
        // Streams cannot move between threads on macOS.
        std::thread::spawn(move || {
            let streams = (|| {
                let mic = what.microphone.then(|| microphone(&on)).transpose()?;
                let out = what.loudspeaker.then(|| loudspeaker(&q, &on)).transpose()?;
                for s in [&mic, &out].into_iter().flatten() {
                    s.play().map_err(|e| e.to_string())?;
                }
                Ok::<_, String>((mic, out))
            })();
            let _ = ready.send(streams.as_ref().map(|_| ()).map_err(Clone::clone));
            if streams.is_ok() {
                let _ = ended.recv();
            }
        });
        is_ready.recv().map_err(|e| e.to_string())??;
        Ok(Self { queue, _end: end })
    }

    pub fn play(&self, sound: Vec<i16>) {
        self.queue.add(sound);
    }

    pub fn hush(&self) {
        self.queue.clear();
    }

    pub fn cancels_echo(&self) -> bool {
        false
    }
}

fn microphone(on: &On) -> Result<cpal::Stream, String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("no microphone was found")?;
    let config: cpal::StreamConfig = device.default_input_config().map_err(|e| e.to_string())?.into();
    let channels = usize::from(config.channels);
    let resampler = Mutex::new(Resampler::new(config.sample_rate as usize, HEARD_RATE));
    let (sound, failed) = (on.clone(), on.clone());
    device
        .build_input_stream(
            config,
            move |data: &[f32], _: &_| {
                let mono: Vec<f32> = data
                    .chunks(channels)
                    .map(|c| c.iter().sum::<f32>() / channels as f32)
                    .collect();
                let mut out = Vec::new();
                resampler
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(&mono, &mut out);
                sound(Event::Sound(
                    out.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect(),
                ));
            },
            move |e| failed(Event::Failed(e.to_string())),
            None,
        )
        .map_err(|e| e.to_string())
}

fn loudspeaker(queue: &Arc<Queue>, on: &On) -> Result<cpal::Stream, String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no loudspeaker was found")?;
    let config: cpal::StreamConfig = device.default_output_config().map_err(|e| e.to_string())?.into();
    let (channels, rate) = (usize::from(config.channels), config.sample_rate as usize);
    let mut resampler = Resampler::new(SPOKEN_RATE, rate);
    let mut waiting: Vec<f32> = Vec::new();
    let mut playing = false;
    let (queue, quiet, failed) = (queue.clone(), on.clone(), on.clone());
    device
        .build_output_stream(
            config,
            move |data: &mut [f32], _: &_| {
                let frames = data.len() / channels;
                while waiting.len() < frames {
                    let next = queue.take(SPOKEN_RATE / 50);
                    if next.is_empty() {
                        break;
                    }
                    playing = true;
                    let next: Vec<f32> = next.iter().map(|s| f32::from(*s) / 32768.0).collect();
                    resampler.push(&next, &mut waiting);
                }
                let n = frames.min(waiting.len());
                for (i, frame) in data.chunks_mut(channels).enumerate() {
                    frame.fill(if i < n { waiting[i] } else { 0.0 });
                }
                waiting.drain(..n);
                if playing && waiting.is_empty() && queue.is_empty() {
                    playing = false;
                    quiet(Event::Quiet);
                }
            },
            move |e| failed(Event::Failed(e.to_string())),
            None,
        )
        .map_err(|e| e.to_string())
}
