//! Finds speech in the sound of the microphone and speaks. The app starts it for a conversation and talks to it through
//! `daybook_core::wire`. It opens no sound device itself.
//!
//! daybook-voice pull DIR                     fetch the voice and the speech detector
//! daybook-voice pull-speech DIR              fetch the speech model (3 GB, 1 GB when it is ready)
//! daybook-voice serve DIR VAD.onnx THREADS   for the app
//! daybook-voice wav DIR VOICE OUT.wav        speak standard input into a file

mod models;
mod say;

use daybook_core::wire::{Ask, SPOKEN_RATE, Say, Tell};
use ew_audio::has_voice;
use say::Speaker;
use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

// Linked for its build script, which refuses a sherpa-onnx archive that is not the pinned one.
use ew_voice as _;

type Failure = Box<dyn std::error::Error>;

fn main() -> Result<(), Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match &args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["pull", dir] => models::pull(Path::new(dir)),
        ["pull-speech", dir] => models::pull_speech(Path::new(dir)),
        ["serve", dir, vad, threads] => serve(Path::new(dir), Path::new(vad), threads.parse()?),
        ["wav", dir, voice, out] => wav(Path::new(dir), voice, out),
        _ => Err(
            "usage: daybook-voice pull DIR | pull-speech DIR | serve DIR VAD.onnx THREADS | wav DIR VOICE OUT.wav"
                .into(),
        ),
    }
}

fn wav(dir: &Path, voice: &str, out: &str) -> Result<(), Failure> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    let speaker = Speaker::load(&models::voice_dir(dir), 4).ok_or("the voice is missing or damaged: run pull")?;
    let mut all: Vec<f32> = Vec::new();
    let begin = std::time::Instant::now();
    let mut first = None;
    speaker.say(&text, voice.starts_with('h'), voice, 1.0, &Arc::default(), &mut |s| {
        first.get_or_insert_with(|| begin.elapsed());
        all.extend(s.iter().map(|s| f32::from(*s) / 32768.0));
    })?;
    eprintln!(
        "first {:.2} s, all {:.2} s, sound {:.2} s",
        first.unwrap_or_default().as_secs_f32(),
        begin.elapsed().as_secs_f32(),
        all.len() as f32 / speaker.rate() as f32
    );
    sherpa_onnx::write(out, &all, speaker.rate())
        .then_some(())
        .ok_or_else(|| "cannot write the file".into())
}

fn serve(dir: &Path, vad: &Path, threads: i32) -> Result<(), Failure> {
    let out = Arc::new(Mutex::new(io::stdout()));
    let tell = {
        let out = out.clone();
        move |t: Tell| {
            let mut out = out.lock().unwrap_or_else(|e| e.into_inner());
            // The app is gone.
            if t.write(&mut *out).is_err() {
                std::process::exit(0);
            }
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (say, to_say) = channel::<(Say, Arc<AtomicBool>)>();
    let speaking = {
        let (dir, tell) = (models::voice_dir(dir), tell.clone());
        std::thread::spawn(move || speak(&dir, threads, &to_say, &tell))
    };
    let mut ear = Ear::new(vad)?;
    let mut stop = stop;
    let mut from = io::BufReader::new(io::stdin());
    while let Some(ask) = Ask::read(&mut from)? {
        match ask {
            Ask::Sound(s) => ear.hear(&s, &mut |on| tell(Tell::Speech(on))),
            Ask::Reset => ear.reset(),
            Ask::Say(s) => {
                let _ = say.send((s, stop.clone()));
            }
            Ask::Hush => {
                // For everything asked for until now.
                stop.store(true, Ordering::Relaxed);
                stop = Arc::default();
            }
        }
    }
    drop(say);
    let _ = speaking.join();
    io::stdout().flush()?;
    Ok(())
}

fn speak(dir: &Path, threads: i32, to_say: &Receiver<(Say, Arc<AtomicBool>)>, tell: &dyn Fn(Tell)) {
    let speaker = Speaker::load(dir, threads).filter(|s| s.rate() as usize == SPOKEN_RATE);
    if speaker.is_none() {
        tell(Tell::Failed("the voice is not installed".into()));
    }
    for (s, stop) in to_say {
        if let Some(speaker) = &speaker
            && let Err(why) = speaker.say(&s.text, s.hindi, &s.voice, s.speed, &stop, &mut |sound| {
                tell(Tell::Piece(s.id, sound))
            })
        {
            tell(Tell::Failed(why.into()));
        }
        tell(Tell::Said(s.id));
    }
}

/// Silero VAD, and a look for a pitch before a knock may count as the beginning of a turn.
struct Ear {
    vad: VoiceActivityDetector,
    rest: Vec<i16>,
    recent: Vec<i16>,
    on: bool,
}

const WINDOW: usize = 512;

impl Ear {
    fn new(model: &Path) -> Result<Self, Failure> {
        let config = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: Some(model.to_string_lossy().into_owned()),
                threshold: 0.5,
                // People pause to think. Shorter would cut them off.
                min_silence_duration: 0.9,
                min_speech_duration: 0.25,
                window_size: WINDOW as i32,
                max_speech_duration: 300.0,
            },
            sample_rate: 16_000,
            num_threads: 1,
            provider: Some("cpu".into()),
            ..VadModelConfig::default()
        };
        let vad = VoiceActivityDetector::create(&config, 30.0).ok_or("the speech detector is missing or damaged")?;
        Ok(Self {
            vad,
            rest: Vec::new(),
            recent: Vec::new(),
            on: false,
        })
    }

    fn hear(&mut self, sound: &[i16], tell: &mut dyn FnMut(bool)) {
        self.recent.extend(sound);
        let over = self.recent.len().saturating_sub(16_000);
        self.recent.drain(..over);
        self.rest.extend(sound);
        while self.rest.len() >= WINDOW {
            let window: Vec<f32> = self.rest.drain(..WINDOW).map(|s| f32::from(s) / 32768.0).collect();
            self.vad.accept_waveform(&window);
            while !self.vad.is_empty() {
                self.vad.pop();
            }
            let now = self.vad.detected();
            if now != self.on && (!now || has_voice(&self.recent)) {
                self.on = now;
                tell(now);
            }
        }
    }

    fn reset(&mut self) {
        self.vad.reset();
        (self.on, self.rest, self.recent) = (false, Vec::new(), Vec::new());
    }
}
