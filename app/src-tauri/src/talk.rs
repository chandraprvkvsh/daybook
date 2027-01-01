//! Speaking to the app and hearing it. One thread owns the devices, the turn and the program that speaks; everything
//! else sends it messages.

use crate::places;
use daybook_core::converse::{Conversation, Do, Event as Turned, Phase};
use daybook_core::voice::{Heard, RATE, Spoken, Turn, Voice, aloud, is_echo};
use daybook_core::wire::{Ask, Say, Tell};
use daybook_core::{Engine, Source, UtteranceState};
use daybook_sound::{Event as Sounded, Sound, Use};
use daybook_speech::{LONGEST, LocalVoice};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::io::BufReader;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Sound from before the speech detector was sure.
const BEFORE: usize = RATE * 7 / 10;
/// How often the level is shown.
const SHOW: Duration = Duration::from_millis(50);
/// How long after a reply its echo may still be taken for the user.
const ECHO: Duration = Duration::from_millis(1500);
/// The program that speaks takes half a gigabyte, so it ends when nobody has talked for this long.
const REST: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wish {
    /// Push to talk.
    Press,
    Release,
    /// Throw away what is being said.
    Cancel,
    /// Hands-free.
    Converse,
    /// End the conversation, or stop speaking.
    Stop,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    /// `idle`, `listening`, `hearing`, `thinking` or `speaking`.
    pub phase: &'static str,
    pub hands_free: bool,
    /// From 0 to 1.
    pub level: f32,
    pub seconds: u64,
    /// The last words that were made out.
    pub heard: Option<String>,
    /// What the app says.
    pub saying: Option<String>,
    pub note: Option<String>,
    pub error: Option<String>,
}

enum Message {
    Wish(Wish),
    Toggle,
    /// With the number of the devices it comes from: old ones may still send.
    Sound(u32, Sounded),
    Told(Tell),
    Heard(Heard, From),
    Filed(i64, Spoken),
    VoiceGone,
    End,
}

/// Which sound the words are from.
#[derive(Debug, Clone)]
struct From {
    /// Said just now, not in an earlier run.
    live: bool,
    /// What the app was saying when the turn began, or had just said.
    over: Option<String>,
}

type Show = Arc<dyn Fn(Shown) + Send + Sync>;

pub struct Talk {
    to: Mutex<Sender<Message>>,
    shown: Arc<Mutex<Shown>>,
}

impl Talk {
    pub fn start(engine: Arc<Engine>, show: Show) -> Result<Self, String> {
        let e = engine.clone();
        let language = Arc::new(move || e.with(|s| s.settings()).map(|s| s.language).unwrap_or_default());
        let voice = LocalVoice::new(places::speech_model(), places::data()?.join("clips"), language);
        let (to, from) = channel();
        let shown: Arc<Mutex<Shown>> = Arc::new(Mutex::new(Shown {
            phase: "idle",
            ..Shown::default()
        }));
        let desk = Desk::new(engine, to.clone(), show, shown.clone());
        // Speech that an earlier run did not get to.
        voice.catch_up(&desk.report(false, None));
        std::thread::spawn(move || desk.run(&voice, &from));
        Ok(Self {
            to: Mutex::new(to),
            shown,
        })
    }

    fn send(&self, m: Message) {
        let _ = self.to.lock().unwrap_or_else(|e| e.into_inner()).send(m);
    }

    pub fn wish(&self, w: Wish) {
        self.send(Message::Wish(w));
    }

    /// For a single key: begin, or end and file.
    pub fn toggle(&self) {
        self.send(Message::Toggle);
    }

    pub fn filed(&self, utterance: i64, spoken: Spoken) {
        self.send(Message::Filed(utterance, spoken));
    }

    pub fn end(&self) {
        self.send(Message::End);
    }

    pub fn shown(&self) -> Shown {
        self.shown.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

enum State {
    Idle,
    /// Push to talk.
    Talking {
        turn: Box<dyn Turn>,
        samples: usize,
    },
    Conversing {
        talk: Conversation,
        turn: Option<Box<dyn Turn>>,
        recent: VecDeque<i16>,
        samples: usize,
        thinking: Instant,
    },
}

struct Program {
    child: Child,
    to: ChildStdin,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Desk {
    engine: Arc<Engine>,
    to: Sender<Message>,
    show: Show,
    shown: Arc<Mutex<Shown>>,
    sound: Option<Sound>,
    opened: u32,
    /// Loudspeaker only, for answers after push-to-talk.
    speaker: Option<Sound>,
    state: State,
    /// Utterances spoken here, whose results are said aloud.
    ours: HashSet<i64>,
    program: Option<Program>,
    saying: u32,
    /// The last piece of it came.
    said: bool,
    /// The last piece was played.
    quiet: bool,
    told: Instant,
    used: Instant,
    /// The last reply, and when it ended.
    reply: String,
    ended: Instant,
    next: Shown,
}

fn level(sound: &[i16]) -> f32 {
    let sum: f32 = sound.iter().map(|s| (f32::from(*s) / 32768.0).powi(2)).sum();
    let db = 10.0 * (sum / sound.len().max(1) as f32).max(1e-9).log10();
    ((db + 55.0) / 45.0).clamp(0.0, 1.0)
}

impl Desk {
    fn new(engine: Arc<Engine>, to: Sender<Message>, show: Show, shown: Arc<Mutex<Shown>>) -> Self {
        Self {
            engine,
            to,
            show,
            shown,
            sound: None,
            opened: 0,
            speaker: None,
            state: State::Idle,
            ours: HashSet::new(),
            program: None,
            saying: 0,
            said: true,
            quiet: true,
            told: Instant::now(),
            used: Instant::now(),
            reply: String::new(),
            ended: Instant::now(),
            next: Shown {
                phase: "idle",
                ..Shown::default()
            },
        }
    }

    fn run(mut self, voice: &dyn Voice, from: &Receiver<Message>) {
        loop {
            match from.recv_timeout(Duration::from_millis(500)) {
                Ok(Message::End) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(m) => self.on(m, voice),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if !matches!(self.state, State::Idle) || self.next.saying.is_some() {
                self.used = Instant::now();
            } else if self.program.is_some() && self.used.elapsed() > REST {
                self.program = None;
            }
            self.impatient(voice);
        }
    }

    fn on(&mut self, m: Message, voice: &dyn Voice) {
        match m {
            Message::Wish(w) => self.wish(w, voice),
            Message::Toggle => {
                let w = match self.state {
                    State::Idle => Wish::Press,
                    State::Talking { .. } => Wish::Release,
                    State::Conversing { .. } => Wish::Stop,
                };
                self.wish(w, voice);
            }
            Message::Sound(n, e) if n == self.opened => self.sounded(e, voice),
            Message::Sound(..) | Message::End => {}
            Message::Told(t) => self.told(t, voice),
            Message::Heard(h, from) => self.heard(h, &from, voice),
            Message::Filed(id, spoken) => {
                if self.ours.contains(&id) {
                    self.reply(spoken, voice);
                }
            }
            Message::VoiceGone => {
                self.program = None;
                if matches!(self.state, State::Conversing { .. }) {
                    self.finish();
                    self.stop();
                    self.fail("The voice program ended. Start the conversation again.".into());
                }
            }
        }
    }

    fn wish(&mut self, w: Wish, voice: &dyn Voice) {
        self.next.error = None;
        self.next.note = None;
        match (w, &self.state) {
            (Wish::Press, State::Idle) => {
                self.hush();
                self.next.heard = None;
                if let Err(e) = self.press(voice) {
                    self.sound = None;
                    self.fail(e);
                }
            }
            (Wish::Release, State::Talking { .. }) => self.release(),
            (Wish::Converse, State::Idle) => {
                self.hush();
                self.next.heard = None;
                if let Err(e) = self.converse() {
                    self.stop();
                    self.fail(e);
                }
            }
            // The turn is dropped with what was said.
            (Wish::Cancel | Wish::Stop, _) => self.stop(),
            _ => {}
        }
    }

    fn open(&mut self, what: Use) -> Result<Sound, String> {
        self.opened += 1;
        let (to, n) = (Mutex::new(self.to.clone()), self.opened);
        Sound::open(what, move |e| {
            let _ = to.lock().unwrap_or_else(|e| e.into_inner()).send(Message::Sound(n, e));
        })
    }

    fn report(&self, live: bool, over: Option<String>) -> daybook_core::voice::Report {
        let (to, from) = (Mutex::new(self.to.clone()), From { live, over });
        Arc::new(move |h| {
            let _ = to
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .send(Message::Heard(h, from.clone()));
        })
    }

    fn press(&mut self, voice: &dyn Voice) -> Result<(), String> {
        if !places::speech_model().exists() {
            return Err("The speech model is not installed. Get it in Settings, or type.".into());
        }
        let turn = voice.listen(self.report(true, None))?;
        self.sound = Some(self.open(Use {
            microphone: true,
            loudspeaker: false,
        })?);
        self.state = State::Talking { turn, samples: 0 };
        self.phase("hearing");
        Ok(())
    }

    fn release(&mut self) {
        self.sound = None;
        if let State::Talking { turn, .. } = std::mem::replace(&mut self.state, State::Idle) {
            turn.finish();
            self.phase("thinking");
        }
    }

    fn converse(&mut self) -> Result<(), String> {
        for (here, what) in [
            (places::speech_model().exists(), "speech model"),
            (places::voice_is_here(), "voice"),
        ] {
            if !here {
                return Err(format!("The {what} is not installed. Get it in Settings."));
            }
        }
        self.program()?;
        let sound = self.open(Use {
            microphone: true,
            loudspeaker: true,
        })?;
        if !sound.cancels_echo() {
            self.next.note =
                Some("No echo canceller is installed, so you cannot interrupt while Daybook speaks.".into());
        }
        self.ask(&Ask::Reset);
        self.sound = Some(sound);
        self.state = State::Conversing {
            talk: Conversation::default(),
            turn: None,
            recent: VecDeque::new(),
            samples: 0,
            thinking: Instant::now(),
        };
        self.phase("listening");
        Ok(())
    }

    /// File what is being said in a conversation that cannot go on.
    fn finish(&mut self) {
        if let State::Conversing { turn, .. } = &mut self.state
            && let Some(t) = turn.take()
        {
            t.finish();
        }
    }

    fn stop(&mut self) {
        self.state = State::Idle;
        self.hush();
        self.sound = None;
        self.speaker = None;
        self.ours.clear();
        self.phase("idle");
    }

    fn program(&mut self) -> Result<(), String> {
        if self.program.is_some() {
            return Ok(());
        }
        let mut child = Command::new(places::voice_program())
            .arg("serve")
            .arg(places::models())
            .arg(places::model("silero_vad.onnx"))
            .arg("4")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "The program daybook-voice is missing next to the app.")?;
        let (Some(to), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("The voice program did not start.".into());
        };
        let tell = self.to.clone();
        std::thread::spawn(move || {
            let mut out = BufReader::new(out);
            while let Ok(Some(t)) = Tell::read(&mut out) {
                if tell.send(Message::Told(t)).is_err() {
                    return;
                }
            }
            let _ = tell.send(Message::VoiceGone);
        });
        self.program = Some(Program { child, to });
        Ok(())
    }

    fn ask(&mut self, a: &Ask) {
        if let Some(p) = &mut self.program
            && a.write(&mut p.to).is_err()
        {
            self.program = None;
        }
    }

    fn sounded(&mut self, e: Sounded, voice: &dyn Voice) {
        match e {
            Sounded::Sound(s) => {
                self.next.level = level(&s);
                match &mut self.state {
                    State::Idle => {}
                    State::Talking { turn, samples } => {
                        turn.hear(&s);
                        *samples += s.len();
                        self.next.seconds = (*samples / RATE) as u64;
                        if *samples >= LONGEST {
                            self.release();
                            self.next.note = Some("Five minutes is the most at once. It is being filed.".into());
                        }
                    }
                    State::Conversing {
                        talk,
                        turn,
                        recent,
                        samples,
                        ..
                    } => {
                        recent.extend(&s);
                        let over = recent.len().saturating_sub(BEFORE);
                        recent.drain(..over);
                        if let Some(turn) = turn {
                            turn.hear(&s);
                            *samples += s.len();
                            self.next.seconds = (*samples / RATE) as u64;
                        }
                        // It would hear itself.
                        let deaf =
                            talk.phase == Phase::Speaking && !self.sound.as_ref().is_some_and(Sound::cancels_echo);
                        if !deaf {
                            self.ask(&Ask::Sound(s));
                        }
                    }
                }
                self.show(false);
            }
            Sounded::Quiet => {
                self.quiet = true;
                self.played(voice);
            }
            Sounded::Failed(e) => {
                // What was said until then is not lost.
                if matches!(self.state, State::Talking { .. }) {
                    self.release();
                } else {
                    self.finish();
                    self.stop();
                }
                self.fail(e);
            }
        }
    }

    fn told(&mut self, t: Tell, voice: &dyn Voice) {
        match t {
            Tell::Speech(on) => self.turned(Turned::Speech(on), voice),
            Tell::Piece(id, sound) if id == self.saying => {
                self.quiet = false;
                if let Some(s) = self
                    .sound
                    .as_ref()
                    .filter(|_| matches!(self.state, State::Conversing { .. }))
                    .or(self.speaker.as_ref())
                {
                    s.play(sound);
                }
            }
            Tell::Said(id) if id == self.saying => {
                self.said = true;
                self.played(voice);
            }
            Tell::Piece(..) | Tell::Said(_) => {}
            Tell::Failed(why) => {
                self.next.error = Some(format!("Speaking failed: {why}."));
                self.show(true);
            }
        }
    }

    fn played(&mut self, voice: &dyn Voice) {
        if !(self.said && self.quiet) || self.next.saying.is_none() {
            return;
        }
        self.next.saying = None;
        self.ended = Instant::now();
        self.speaker = None;
        if matches!(self.state, State::Idle) {
            self.phase("idle");
        }
        self.turned(Turned::Played, voice);
    }

    fn heard(&mut self, h: Heard, from: &From, voice: &dyn Voice) {
        let live = from.live;
        let quiet = |desk: &mut Self| {
            if matches!(desk.state, State::Idle) && live {
                desk.phase("idle");
            }
        };
        match h {
            Heard::Partial(text) => self.next.heard = Some(text),
            Heard::Words { text, .. } | Heard::Form { text, .. }
                if from.over.as_ref().is_some_and(|said| is_echo(&text, said)) =>
            {
                self.turned(Turned::Nothing, voice);
            }
            Heard::Words { text, unsure } => {
                self.keep(&text, live, |e| e.hear(&text, Source::Voice, unsure));
                quiet(self);
            }
            Heard::Form { text, form } => {
                self.keep(&text, live, |e| e.propose(&text, form));
                quiet(self);
            }
            Heard::Say(text) => self.reply(aloud(&text), voice),
            Heard::Nothing => {
                if live && matches!(self.state, State::Idle) {
                    self.next.note = Some("Didn't catch anything.".into());
                }
                quiet(self);
                self.turned(Turned::Nothing, voice);
            }
            Heard::Failed(why) => {
                quiet(self);
                self.turned(Turned::Nothing, voice);
                self.fail(format!("{why}. The sound is kept and tried again at the next start."));
            }
        }
        self.show(true);
    }

    fn keep(&mut self, text: &str, live: bool, how: impl FnOnce(&Engine) -> daybook_core::Result<i64>) {
        match how(&self.engine) {
            Ok(id) => {
                if live {
                    self.next.heard = Some(text.to_owned());
                    let aloud = matches!(self.state, State::Conversing { .. })
                        || self.engine.with(|s| s.settings()).is_ok_and(|s| s.speak);
                    if aloud {
                        self.ours.insert(id);
                    }
                }
            }
            // The words must not be lost: they stay on the screen, where they can be copied.
            Err(e) => {
                self.next.heard = Some(text.to_owned());
                self.fail(format!("This could not be saved: {e}"));
            }
        }
    }

    fn reply(&mut self, spoken: Spoken, voice: &dyn Voice) {
        match self.state {
            State::Conversing { .. } => self.turned(Turned::Reply(spoken), voice),
            State::Idle if !spoken.text.is_empty() && places::voice_is_here() => {
                if self.program().is_err() {
                    return;
                }
                let (to, n) = (Mutex::new(self.to.clone()), self.opened);
                let speaker = Sound::open(
                    Use {
                        microphone: false,
                        loudspeaker: true,
                    },
                    move |e| {
                        let _ = to.lock().unwrap_or_else(|e| e.into_inner()).send(Message::Sound(n, e));
                    },
                );
                if let Ok(s) = speaker {
                    self.speaker = Some(s);
                    self.say(spoken);
                    self.phase("speaking");
                }
            }
            _ => {}
        }
    }

    fn say(&mut self, spoken: Spoken) {
        let s = self.engine.with(|s| s.settings()).unwrap_or_default();
        self.saying += 1;
        (self.said, self.quiet) = (false, true);
        self.next.saying = Some(spoken.text.clone());
        self.reply.clone_from(&spoken.text);
        self.ask(&Ask::Say(Say {
            id: self.saying,
            voice: if spoken.hindi { s.voice_hindi } else { s.voice_english },
            text: spoken.text,
            hindi: spoken.hindi,
            speed: s.speed,
        }));
    }

    fn hush(&mut self) {
        self.saying += 1;
        self.next.saying = None;
        self.ask(&Ask::Hush);
        self.speaker = None;
        if let Some(s) = &self.sound {
            s.hush();
        }
    }

    fn turned(&mut self, e: Turned, voice: &dyn Voice) {
        let State::Conversing { talk, .. } = &mut self.state else {
            return;
        };
        let over = talk.phase == Phase::Speaking || self.ended.elapsed() < ECHO;
        let over = over.then(|| self.reply.clone());
        let todo = talk.on(e);
        let phase = talk.phase;
        for d in todo {
            match d {
                Do::Hush => self.hush(),
                Do::Say(s) => self.say(s),
                Do::Begin => match voice.listen(self.report(true, over.clone())) {
                    Ok(mut new) => {
                        if let State::Conversing {
                            turn, recent, samples, ..
                        } = &mut self.state
                        {
                            new.hear(recent.make_contiguous());
                            *samples = recent.len();
                            *turn = Some(new);
                        }
                    }
                    Err(e) => self.fail(e),
                },
                Do::End => {
                    if let State::Conversing { turn, thinking, .. } = &mut self.state {
                        *thinking = Instant::now();
                        if let Some(t) = turn.take() {
                            t.finish();
                        }
                    }
                }
            }
        }
        self.phase(match phase {
            Phase::Listening => "listening",
            Phase::Hearing => "hearing",
            Phase::Thinking => "thinking",
            Phase::Speaking => "speaking",
        });
    }

    /// When no answer comes, say why instead of being silent.
    fn impatient(&mut self, voice: &dyn Voice) {
        let State::Conversing { talk, thinking, .. } = &self.state else {
            return;
        };
        if talk.phase != Phase::Thinking || thinking.elapsed() < Duration::from_secs(2) {
            return;
        }
        let last = self.ours.iter().max().copied();
        let held = last.is_some_and(|id| {
            self.engine
                .with(|s| s.utterance(id))
                .ok()
                .flatten()
                .is_some_and(|u| u.state == UtteranceState::Held)
        });
        let why = if last.is_some() && self.engine.status().server.is_some() {
            "I kept that, but I can't reach the language model. I will sort it later."
        } else if held {
            "I kept that, but I could not sort it. Please look at it on the screen."
        } else if thinking.elapsed() > Duration::from_secs(45) {
            "This takes too long. It is kept."
        } else {
            return;
        };
        self.turned(Turned::Reply(aloud(why)), voice);
    }

    fn phase(&mut self, phase: &'static str) {
        if self.next.phase != phase {
            self.next.phase = phase;
            self.next.seconds = 0;
            self.next.level = 0.0;
        }
        self.show(true);
    }

    fn fail(&mut self, why: String) {
        if matches!(self.state, State::Idle) {
            self.next.phase = "idle";
        }
        self.next.error = Some(why);
        self.show(true);
    }

    fn show(&mut self, now: bool) {
        if !now && self.told.elapsed() < SHOW {
            return;
        }
        self.told = Instant::now();
        self.next.hands_free = matches!(self.state, State::Conversing { .. });
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        if *shown != self.next {
            *shown = self.next.clone();
            drop(shown);
            (self.show)(self.next.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use daybook_core::{Hooks, Store, when};

    /// Tells how each turn ended, and lets the test report its words. No device and no model is used.
    #[derive(Default)]
    struct Fake {
        reports: Mutex<Vec<daybook_core::voice::Report>>,
        finished: Arc<Mutex<usize>>,
    }
    struct FakeTurn(Arc<Mutex<usize>>);
    impl Voice for Fake {
        fn listen(&self, report: daybook_core::voice::Report) -> Result<Box<dyn Turn>, String> {
            self.reports.lock().unwrap().push(report);
            Ok(Box::new(FakeTurn(self.finished.clone())))
        }
    }
    impl Turn for FakeTurn {
        fn hear(&mut self, _: &[i16]) {}
        fn finish(self: Box<Self>) {
            *self.0.lock().unwrap() += 1;
        }
    }

    const REPLY: &str = "Task: send the pricing draft.";

    fn rig() -> (Desk, Receiver<Message>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let hooks = Hooks {
            model: Box::new(|_| Err(daybook_core::Fault::Unavailable("none".into()))),
            now: Box::new(when::now),
            changed: Box::new(|| {}),
            ring: Box::new(|_, _| {}),
            filed: Box::new(|_, _, _| {}),
        };
        let engine = Engine::new(Store::open(dir.path()).unwrap(), hooks);
        let (to, from) = channel();
        let desk = Desk::new(engine, to, Arc::new(|_| {}), Arc::default());
        (desk, from, dir)
    }

    fn conversing(desk: &mut Desk, phase: Phase) {
        desk.reply = REPLY.into();
        desk.state = State::Conversing {
            talk: Conversation { phase },
            turn: None,
            recent: VecDeque::new(),
            samples: 0,
            thinking: Instant::now(),
        };
    }

    fn says(desk: &mut Desk, from: &Receiver<Message>, voice: &Fake, turn: usize, text: &str) {
        let report = voice.reports.lock().unwrap()[turn].clone();
        report(Heard::Words {
            text: text.into(),
            unsure: false,
        });
        desk.on(from.try_recv().unwrap(), voice);
    }

    fn kept(desk: &Desk) -> usize {
        desk.engine.with(|s| s.unsorted()).unwrap().len()
    }

    #[test]
    fn an_echo_is_dropped_but_the_same_words_with_the_key_held_are_kept() {
        let ((mut desk, from, _dir), voice) = (rig(), Fake::default());
        conversing(&mut desk, Phase::Speaking);
        desk.turned(Turned::Speech(true), &voice);
        desk.turned(Turned::Speech(false), &voice);
        says(&mut desk, &from, &voice, 0, "send the pricing draft");
        assert_eq!(kept(&desk), 0, "it heard itself");
        desk.stop();
        // As `press` does, without the microphone.
        voice.listen(desk.report(true, None)).unwrap();
        says(&mut desk, &from, &voice, 1, "send the pricing draft");
        assert_eq!(kept(&desk), 1);
    }

    #[test]
    fn a_later_turn_does_not_change_whether_an_earlier_one_was_an_echo() {
        let ((mut desk, from, _dir), voice) = (rig(), Fake::default());
        conversing(&mut desk, Phase::Speaking);
        desk.turned(Turned::Speech(true), &voice);
        desk.turned(Turned::Speech(false), &voice);
        desk.ended = Instant::now().checked_sub(ECHO * 2).unwrap();
        desk.turned(Turned::Speech(true), &voice);
        says(&mut desk, &from, &voice, 0, "send the pricing draft");
        assert_eq!(kept(&desk), 0);
        says(&mut desk, &from, &voice, 1, "send the pricing draft");
        assert_eq!(kept(&desk), 1);
    }

    #[test]
    fn what_was_being_said_is_filed_when_the_devices_or_the_voice_fail() {
        for fault in [Message::Sound(0, Sounded::Failed("gone".into())), Message::VoiceGone] {
            let ((mut desk, _from, _dir), voice) = (rig(), Fake::default());
            conversing(&mut desk, Phase::Listening);
            desk.turned(Turned::Speech(true), &voice);
            desk.on(fault, &voice);
            assert_eq!(*voice.finished.lock().unwrap(), 1);
            assert!(desk.next.error.is_some() && matches!(desk.state, State::Idle));
        }
    }

    #[test]
    fn stopping_throws_away_what_is_being_said() {
        let ((mut desk, _from, _dir), voice) = (rig(), Fake::default());
        conversing(&mut desk, Phase::Listening);
        desk.turned(Turned::Speech(true), &voice);
        desk.wish(Wish::Stop, &voice);
        assert_eq!(*voice.finished.lock().unwrap(), 0);
    }
}
