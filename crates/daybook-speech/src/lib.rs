//! Speech to text on this computer, with the speech model and the decoding rules of Earwitness, behind
//! [`daybook_core::voice::Voice`]. The model is loaded when the user begins to speak and let go when it is not used.

use daybook_core::voice::{Heard, RATE, Report, Turn, Voice};
use ew_audio::has_voice;
use ew_audio::plan::{FRAME_MS, MAX_CHUNK_MS, Span, loudness, quietest};
use ew_speech::{Language, ModelProfile, Recogniser, SpeechModel, careful, choose_gpu, gpus};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The model takes about a gigabyte.
const KEEP: Duration = Duration::from_secs(300);
/// Less than this is a slip of the finger.
const SHORTEST: usize = RATE * 2 / 5;
/// What a turn may last. The rest is not heard.
pub const LONGEST: usize = RATE * 300;

enum Job {
    /// The user begins to speak: have the model ready.
    Warm,
    Text {
        sound: Vec<i16>,
        file: Option<PathBuf>,
        report: Report,
    },
}

pub type Language3 = Arc<dyn Fn() -> String + Send + Sync>;

/// The model or a stand-in.
type Load = Box<dyn Fn() -> Result<Box<dyn Recognise>, String> + Send>;

pub trait Recognise {
    fn text(&mut self, sound: &[f32], language: Language) -> Result<(String, bool), String>;
}

struct Model<R>(R);
impl<R: Recogniser> Recognise for Model<R> {
    fn text(&mut self, sound: &[f32], language: Language) -> Result<(String, bool), String> {
        let t = careful(&mut self.0, sound, language).map_err(|e| e.to_string())?;
        Ok((t.text, !t.flags.is_empty()))
    }
}

pub struct LocalVoice {
    jobs: Mutex<Sender<Job>>,
    clips: PathBuf,
}

/// Load the model onto the only good GPU, otherwise onto the processor.
fn load(path: &Path) -> Result<Box<dyn Recognise>, String> {
    if !path.exists() {
        return Err("the speech model is not installed: run `earwitness-cli models pull`".into());
    }
    let profile = ModelProfile::builtin("tara").map_err(|e| e.to_string())?;
    let gpu = choose_gpu(&gpus(), None).ok().flatten();
    let on = |gpu: Option<i32>| SpeechModel::load(path, profile.clone(), 4, gpu);
    let model = match gpu {
        // Another program may have taken its memory.
        Some(g) => on(Some(g.number)).or_else(|_| on(None)),
        None => on(None),
    };
    Ok(Box::new(Model(model.map_err(|e| e.to_string())?)))
}

impl LocalVoice {
    /// `clips` keeps the sound of a turn until it has become text, so that a crash loses nothing.
    pub fn new(model: PathBuf, clips: PathBuf, language: Language3) -> Self {
        ew_speech::quiet();
        Self::with(Box::new(move || load(&model)), clips, language)
    }

    fn with(load: Load, clips: PathBuf, language: Language3) -> Self {
        let (jobs, todo) = channel();
        std::thread::spawn(move || {
            let mut model: Option<Box<dyn Recognise>> = None;
            loop {
                match todo.recv_timeout(KEEP) {
                    Ok(Job::Warm) => {
                        if model.is_none() {
                            model = load().ok();
                        }
                    }
                    Ok(Job::Text { sound, file, report }) => {
                        let language = Language::parse(&language()).unwrap_or(Language::Hinglish);
                        let heard = text(&mut model, &load, &sound, language);
                        // After a failure the sound stays and is tried again at the next start.
                        if let Some(file) = file.filter(|_| !matches!(heard, Heard::Failed(_))) {
                            // The words are safe first.
                            report(heard);
                            let _ = std::fs::remove_file(file);
                        } else {
                            report(heard);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => model = None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Self {
            jobs: Mutex::new(jobs),
            clips,
        }
    }

    fn send(&self, job: Job) {
        let _ = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).send(job);
    }

    /// Make text of what an earlier run of the app did not get to. Gives how many there are.
    pub fn catch_up(&self, report: &Report) -> usize {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.clips)
            .into_iter()
            .flatten()
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "pcm"))
            .collect();
        files.sort();
        for file in &files {
            let Ok(bytes) = std::fs::read(file) else { continue };
            let sound = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect();
            self.send(Job::Text {
                sound,
                file: Some(file.clone()),
                report: report.clone(),
            });
        }
        files.len()
    }
}

fn text(model: &mut Option<Box<dyn Recognise>>, load: &Load, sound: &[i16], language: Language) -> Heard {
    if sound.len() < SHORTEST || !has_voice(sound) {
        return Heard::Nothing;
    }
    if model.is_none() {
        match load() {
            Ok(m) => *model = Some(m),
            Err(e) => return Heard::Failed(e),
        }
    }
    let Some(model) = model else { return Heard::Nothing };
    let (mut words, mut unsure) = (Vec::new(), false);
    for part in parts(sound) {
        if !has_voice(part) {
            continue;
        }
        let floats: Vec<f32> = part.iter().map(|s| f32::from(*s) / 32768.0).collect();
        match model.text(&floats, language) {
            Ok((t, doubt)) => {
                words.push(t);
                unsure |= doubt;
            }
            Err(e) => return Heard::Failed(e),
        }
    }
    let text = words.join(" ").trim().to_owned();
    if text.is_empty() {
        Heard::Nothing
    } else {
        Heard::Words { text, unsure }
    }
}

/// The model hears 30 seconds at once. Longer sound is cut where it is quietest.
fn parts(sound: &[i16]) -> Vec<&[i16]> {
    let loud = loudness(sound, RATE);
    let (mut out, mut rest, mut at) = (Vec::new(), sound, 0u64);
    let samples = |ms: u64| ms as usize * RATE / 1000;
    while rest.len() > samples(MAX_CHUNK_MS) {
        let cut = quietest(&loud, Span::new(at + MAX_CHUNK_MS * 6 / 10, at + MAX_CHUNK_MS)) / FRAME_MS * FRAME_MS;
        let (a, b) = rest.split_at(samples(cut - at));
        out.push(a);
        (rest, at) = (b, cut);
    }
    out.push(rest);
    out
}

impl Voice for LocalVoice {
    fn listen(&self, report: Report) -> Result<Box<dyn Turn>, String> {
        self.send(Job::Warm);
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Ok(Box::new(LocalTurn {
            sound: Vec::new(),
            report,
            jobs,
            clips: self.clips.clone(),
        }))
    }
}

struct LocalTurn {
    sound: Vec<i16>,
    report: Report,
    jobs: Sender<Job>,
    clips: PathBuf,
}

impl Turn for LocalTurn {
    fn hear(&mut self, sound: &[i16]) {
        let room = LONGEST.saturating_sub(self.sound.len());
        self.sound.extend(&sound[..room.min(sound.len())]);
    }

    fn finish(self: Box<Self>) {
        let file = if self.sound.len() >= SHORTEST {
            keep(&self.clips, &self.sound).ok()
        } else {
            None
        };
        let _ = self.jobs.send(Job::Text {
            sound: self.sound,
            file,
            report: self.report,
        });
    }
}

fn keep(dir: &Path, sound: &[i16]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let file = dir.join(format!("{:020}.pcm", now.as_nanos()));
    let bytes: Vec<u8> = sound.iter().flat_map(|s| s.to_le_bytes()).collect();
    std::fs::write(&file, bytes)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Arc<Mutex<Vec<usize>>>);
    impl Recognise for Fake {
        fn text(&mut self, sound: &[f32], _: Language) -> Result<(String, bool), String> {
            self.0.lock().unwrap().push(sound.len());
            Ok(("words".into(), false))
        }
    }

    /// A buzz with a pitch, as a voice has.
    fn buzz(seconds: f32) -> Vec<i16> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| if i % 100 < 50 { 6000 } else { -6000 })
            .collect()
    }

    #[allow(clippy::type_complexity, reason = "only for the tests below")]
    fn rig(
        works: bool,
    ) -> (
        LocalVoice,
        Arc<Mutex<Vec<usize>>>,
        Report,
        std::sync::mpsc::Receiver<Heard>,
        tempfile::TempDir,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let sizes: Arc<Mutex<Vec<usize>>> = Arc::default();
        let s = sizes.clone();
        let load: Load = Box::new(move || {
            if works {
                Ok(Box::new(Fake(s.clone())))
            } else {
                Err("no model".into())
            }
        });
        let voice = LocalVoice::with(load, dir.path().join("clips"), Arc::new(|| "english".into()));
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        (
            voice,
            sizes,
            Arc::new(move |h| tx.lock().unwrap().send(h).unwrap()),
            rx,
            dir,
        )
    }

    fn turn(voice: &LocalVoice, report: &Report, sound: &[i16]) {
        let mut turn = voice.listen(report.clone()).unwrap();
        sound.chunks(320).for_each(|c| turn.hear(c));
        turn.finish();
    }

    #[test]
    fn long_speech_is_heard_in_parts_and_nothing_is_lost() {
        let (voice, sizes, report, heard, dir) = rig(true);
        turn(&voice, &report, &buzz(70.0));
        let Heard::Words { text, .. } = heard.recv().unwrap() else {
            panic!()
        };
        let sizes = sizes.lock().unwrap();
        assert_eq!(text.split(' ').count(), sizes.len());
        assert_eq!(sizes.iter().sum::<usize>(), 70 * RATE);
        assert!(sizes.iter().all(|s| *s <= 28 * RATE), "{sizes:?}");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            std::fs::read_dir(dir.path().join("clips")).unwrap().count(),
            0,
            "the sound is not kept"
        );
    }

    #[test]
    fn silence_and_slips_are_nothing() {
        let (voice, sizes, report, heard, _dir) = rig(true);
        turn(&voice, &report, &vec![0; 3 * RATE]);
        turn(&voice, &report, &buzz(0.2));
        assert_eq!(
            (heard.recv().unwrap(), heard.recv().unwrap()),
            (Heard::Nothing, Heard::Nothing)
        );
        assert!(sizes.lock().unwrap().is_empty());
        drop(voice.listen(report).unwrap());
        assert!(heard.recv_timeout(Duration::from_millis(100)).is_err(), "thrown away");
    }

    #[test]
    fn a_failure_keeps_the_sound_for_the_next_start() {
        let (voice, _, report, heard, dir) = rig(false);
        turn(&voice, &report, &buzz(1.0));
        assert_eq!(heard.recv().unwrap(), Heard::Failed("no model".into()));
        let s: Arc<Mutex<Vec<usize>>> = Arc::default();
        let later = LocalVoice::with(
            Box::new(move || Ok(Box::new(Fake(s.clone())))),
            dir.path().join("clips"),
            Arc::new(String::new),
        );
        assert_eq!(later.catch_up(&report), 1);
        assert_eq!(
            heard.recv().unwrap(),
            Heard::Words {
                text: "words".into(),
                unsure: false
            }
        );
    }
}
