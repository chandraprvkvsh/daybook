//! One pipeline for both directions, so that the echo canceller has a common clock.

use crate::queue::Queue;
use crate::{Event, HEARD_RATE, SPOKEN_RATE, Use};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app::{AppSink, AppSinkCallbacks, AppSrc};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

type On = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Devices {
    pipeline: gst::Pipeline,
    queue: Arc<Queue>,
    ending: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
    cancels: bool,
}

/// What is played at once: 20 ms.
const STEP: usize = SPOKEN_RATE / 50;

impl Devices {
    pub fn open(what: Use, on: On) -> Result<Self, String> {
        gst::init().map_err(|e| e.to_string())?;
        let cancels =
            what == Use {
                microphone: true,
                loudspeaker: true,
            } && gst::ElementFactory::find("webrtcdsp").is_some();
        let mut parts = Vec::new();
        if what.loudspeaker {
            let probe = if cancels {
                "! audio/x-raw,rate=48000,channels=1,format=S16LE ! webrtcechoprobe name=daybook-echo"
            } else {
                ""
            };
            parts.push(format!(
                "appsrc name=out is-live=true format=time block=true max-bytes={} \
                   caps=audio/x-raw,format=S16LE,rate={SPOKEN_RATE},channels=1,layout=interleaved \
                 ! audioconvert ! audioresample {probe} ! audioconvert \
                 ! pulsesink name=sink buffer-time=100000 latency-time=20000 async=false",
                STEP * 2 * 3
            ));
        }
        if what.microphone {
            // The rest of the processing would only change how the voice sounds to the speech model.
            let cancel = if cancels {
                "! audio/x-raw,rate=48000,channels=1,format=S16LE ! webrtcdsp probe=daybook-echo echo-cancel=true \
                   noise-suppression=false gain-control=false high-pass-filter=true"
            } else {
                ""
            };
            parts.push(format!(
                "pulsesrc name=src buffer-time=100000 latency-time=20000 ! audioconvert ! audioresample {cancel} \
                 ! audioconvert ! audioresample ! audio/x-raw,rate={HEARD_RATE},channels=1,format=S16LE \
                 ! appsink name=in sync=false max-buffers=500 drop=false"
            ));
        }
        let pipeline = gst::parse::launch(&parts.join(" "))
            .map_err(|e| format!("sound: {e}"))?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "sound: no pipeline")?;
        for name in ["src", "sink"] {
            if let Some(e) = pipeline.by_name(name) {
                let properties = gst::Structure::builder("properties")
                    .field("application.name", "Daybook")
                    .build();
                e.set_property("stream-properties", properties);
            }
        }
        if let Some(sink) = pipeline.by_name("in").and_then(|e| e.downcast::<AppSink>().ok()) {
            let on = on.clone();
            sink.set_callbacks(
                AppSinkCallbacks::builder()
                    .new_sample(move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        if let Some(map) = sample.buffer().and_then(|b| b.map_readable().ok()) {
                            on(Event::Sound(
                                map.as_chunks::<2>()
                                    .0
                                    .iter()
                                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                                    .collect(),
                            ));
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            );
        }
        let mut devices = Self {
            pipeline,
            queue: Arc::default(),
            ending: Arc::default(),
            threads: Vec::new(),
            cancels,
        };
        if devices.pipeline.set_state(gst::State::Playing).is_err() {
            return Err(devices.why());
        }
        let (state, _, _) = devices.pipeline.state(gst::ClockTime::from_seconds(5));
        if state.is_err() {
            return Err(devices.why());
        }
        if let Some(out) = devices
            .pipeline
            .by_name("out")
            .and_then(|e| e.downcast::<AppSrc>().ok())
        {
            let (queue, on) = (devices.queue.clone(), on.clone());
            devices
                .threads
                .push(std::thread::spawn(move || play(&out, &queue, &on, cancels)));
        }
        devices.watch(on);
        Ok(devices)
    }

    /// The first error on the bus, in words.
    fn why(&self) -> String {
        let message = self
            .pipeline
            .bus()
            .and_then(|b| b.timed_pop_filtered(gst::ClockTime::from_mseconds(200), &[gst::MessageType::Error]));
        match message.as_ref().map(|m| m.view()) {
            Some(gst::MessageView::Error(e)) => format!("the sound device cannot be used: {}", e.error()),
            _ => "the sound device cannot be used".into(),
        }
    }

    fn watch(&mut self, on: On) {
        let Some(bus) = self.pipeline.bus() else { return };
        let ending = self.ending.clone();
        self.threads.push(std::thread::spawn(move || {
            while !ending.load(Ordering::Relaxed) {
                if let Some(m) = bus.timed_pop_filtered(gst::ClockTime::from_mseconds(200), &[gst::MessageType::Error])
                    && let gst::MessageView::Error(e) = m.view()
                {
                    on(Event::Failed(format!("the sound device stopped: {}", e.error())));
                    return;
                }
            }
        }));
    }

    pub fn play(&self, sound: Vec<i16>) {
        self.queue.add(sound);
    }

    pub fn hush(&self) {
        self.queue.clear();
    }

    pub fn cancels_echo(&self) -> bool {
        self.cancels
    }
}

/// `always`: play silence when there is nothing to say. The echo canceller counts what is played against what is heard,
/// so a gap in the one would make it lose its place, and it would hear the beginning of the next reply.
fn play(out: &AppSrc, queue: &Queue, on: &On, always: bool) {
    /// A little ahead of the clock, or the beginning would come too late to be played.
    const AHEAD: gst::ClockTime = gst::ClockTime::from_mseconds(60);
    /// What the device itself still holds back.
    const AFTER: gst::ClockTime = gst::ClockTime::from_mseconds(150);
    let length = gst::ClockTime::from_mseconds(20);
    let mut next = gst::ClockTime::ZERO;
    // When the last sound will have been played.
    let mut end: Option<gst::ClockTime> = None;
    while if always { queue.is_open() } else { queue.wait() } {
        loop {
            let mut step = queue.take(STEP);
            if step.is_empty() {
                if !always {
                    break;
                }
                let now = out.current_running_time().unwrap_or_default();
                if end.is_some_and(|e| now > e) {
                    end = None;
                    on(Event::Quiet);
                }
                if !queue.is_open() {
                    return;
                }
            } else {
                end = Some(next + length + AFTER);
            }
            step.resize(STEP, 0);
            let bytes: Vec<u8> = step.iter().flat_map(|s| s.to_le_bytes()).collect();
            // Waits while enough is on its way.
            let mut buffer = gst::Buffer::from_mut_slice(bytes);
            if let Some(b) = buffer.get_mut() {
                let now = out.current_running_time().unwrap_or_default();
                next = next.max(now + AHEAD);
                b.set_pts(next);
                b.set_duration(length);
                next += length;
            }
            if out.push_buffer(buffer).is_err() {
                return;
            }
        }
        // What is still in the buffers of the device.
        let now = out.current_running_time().unwrap_or_default();
        std::thread::sleep(Duration::from(next.saturating_sub(now) + AFTER));
        if queue.is_empty() {
            on(Event::Quiet);
        }
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        self.ending.store(true, Ordering::Relaxed);
        self.queue.close();
        let _ = self.pipeline.set_state(gst::State::Null);
        for t in self.threads.drain(..) {
            // The last reference can be let go by one of them.
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}
