//! Text to sound with Kokoro. Sounds of the language come from the program espeak-ng, which is asked for each clause and
//! is not a part of this one (it is GPL-3.0). Without it English still works from the model's own word list.

use sherpa_onnx::{GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig, OfflineTtsModelConfig};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The voices of Kokoro 1.0 that are offered, with their numbers in the model.
pub const VOICES: [(&str, i32); 10] = [
    ("af_bella", 2),
    ("af_heart", 3),
    ("af_nicole", 6),
    ("am_fenrir", 14),
    ("am_michael", 16),
    ("bf_emma", 21),
    ("hf_alpha", 31),
    ("hf_beta", 32),
    ("hm_omega", 33),
    ("hm_psi", 34),
];

pub struct Speaker {
    tts: OfflineTts,
}

impl Speaker {
    pub fn load(dir: &Path, threads: i32) -> Option<Self> {
        let file = |name: &str| Some(dir.join(name).to_string_lossy().into_owned());
        if !dir.join("tokens.txt").exists() {
            return None;
        }
        let tts = OfflineTts::create(&OfflineTtsConfig {
            model: OfflineTtsModelConfig {
                kokoro: OfflineTtsKokoroModelConfig {
                    model: file("model.onnx"),
                    voices: file("voices.bin"),
                    tokens: file("tokens.txt"),
                    lexicon: file("lexicon-us-en.txt"),
                    ..Default::default()
                },
                num_threads: threads,
                provider: Some("cpu".into()),
                ..Default::default()
            },
            max_num_sentences: 1,
            ..Default::default()
        })?;
        Some(Self { tts })
    }

    /// `piece` gets the sound sentence by sentence. Stops soon after `stop` is set.
    pub fn say(
        &self,
        text: &str,
        hindi: bool,
        voice: &str,
        speed: f32,
        stop: &Arc<AtomicBool>,
        piece: &mut dyn FnMut(Vec<i16>),
    ) -> Result<(), &'static str> {
        let sid = VOICES
            .iter()
            .find(|(n, _)| *n == voice)
            .map_or(if hindi { 31 } else { 3 }, |(_, id)| *id);
        for sentence in sentences(text) {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            let sounds = phonemes(&sentence, hindi);
            if hindi && sounds.is_none() {
                return Err("espeak-ng is needed to speak Hindi");
            }
            let config = GenerationConfig {
                sid,
                speed: speed.clamp(0.5, 2.0),
                phoneme_codepoints: sounds.map(|s| vec![s.chars().map(|c| c as i32).collect()]),
                ..Default::default()
            };
            let stop = stop.clone();
            let made = self.tts.generate_with_config(
                &sentence,
                &config,
                Some(move |_: &[f32], _| !stop.load(Ordering::Relaxed)),
            );
            let made = made.ok_or("the voice model failed")?;
            piece(
                made.samples()
                    .iter()
                    .map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16)
                    .collect(),
            );
        }
        Ok(())
    }

    pub fn rate(&self) -> i32 {
        self.tts.sample_rate()
    }
}

/// Short stretches, so that the first is heard soon. Not so short that the voice suffers.
pub fn sentences(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut now = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        now.push(if c == '\n' { ' ' } else { c });
        let ends = matches!(c, '.' | '!' | '?' | '।' | '\n') && chars.peek().is_none_or(|n| n.is_whitespace());
        // The first stretch may end at a comma, because the user waits for it.
        let soon = out.is_empty() && matches!(c, ',' | ':' | ';') && chars.peek().is_some_and(|n| n.is_whitespace());
        if ((ends || soon) && now.trim().chars().count() >= 25) || now.chars().count() >= 350 && c.is_whitespace() {
            out.push(std::mem::take(&mut now));
        }
    }
    out.push(now);
    out.iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .collect()
}

/// The sounds of a sentence in the letters Kokoro was trained with.
fn phonemes(sentence: &str, hindi: bool) -> Option<String> {
    let mut out = String::new();
    let mut clause = String::new();
    let mut add = |clause: &mut String, mark: &str| -> Option<()> {
        if clause.chars().any(char::is_alphanumeric) {
            out += &kokoro(&espeak(clause, hindi)?, hindi);
        }
        out += mark;
        clause.clear();
        Some(())
    };
    for c in sentence.chars() {
        match c {
            ',' | ';' | ':' | '?' | '!' | '।' => {
                // Not in 10:30 or 1,000: espeak reads those.
                let inside = clause.ends_with(|l: char| l.is_ascii_digit()) && matches!(c, ':' | ',');
                if inside {
                    clause.push(c);
                } else {
                    let mark = if c == '।' { '.' } else { c };
                    add(&mut clause, &format!("{mark} "))?;
                }
            }
            _ => clause.push(c),
        }
    }
    add(&mut clause, "")?;
    let out = out.trim().to_owned();
    let out = if out.ends_with(['.', '?', '!', ',', ':', ';']) {
        out
    } else {
        out + "."
    };
    (out.len() > 1).then_some(out)
}

fn espeak(clause: &str, hindi: bool) -> Option<String> {
    let mut child = Command::new("espeak-ng")
        // -q: no sound.
        .args([
            "-q",
            "--ipa",
            "--tie=^",
            "--stdin",
            "-v",
            if hindi { "hi" } else { "en-us" },
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(clause.as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// From the letters of espeak-ng to those of Kokoro, as its own text front end does it.
fn kokoro(ipa: &str, hindi: bool) -> String {
    let mut s = ipa.to_owned();
    let mut change = |pairs: &[(&str, &str)]| pairs.iter().for_each(|(a, b)| s = s.replace(a, b));
    if !hindi {
        change(&[
            ("ʔˌn\u{329}", "tᵊn"),
            ("ʔn", "tn"),
            ("ɚ", "əɹ"),
            ("ɐ", "ə"),
            ("ɜː", "ɜɹ"),
            ("ɹɹ", "ɹ"),
            ("əl", "ᵊl"),
            ("ɪə", "iə"),
            ("ː", ""),
        ]);
    }
    change(&[
        ("a^ɪ", "I"),
        ("a^ʊ", "W"),
        ("d^z", "ʣ"),
        ("d^ʒ", "ʤ"),
        ("e^ɪ", "A"),
        ("o^ʊ", "O"),
        ("ə^ʊ", "Q"),
        ("s^s", "S"),
        ("t^s", "ʦ"),
        ("t^ʃ", "ʧ"),
        ("ɔ^ɪ", "Y"),
        ("^", ""),
        ("-", ""),
        ("\u{329}", ""),
        ("g", "ɡ"),
    ]);
    if !hindi {
        change(&[("r", "ɹ"), ("ɾ", "T"), ("ʔ", "t"), ("o", "ɔ"), ("e", "A")]);
    }
    // Marks of a change of language: (en), (hi).
    let mut out = String::new();
    let mut inside = false;
    for c in s.chars() {
        match c {
            '(' => inside = true,
            ')' => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_at_sentences_but_not_too_short() {
        assert_eq!(
            sentences("Done. I will remind you at 5.30 today. Bye."),
            ["Done. I will remind you at 5.30 today.", "Bye."]
        );
        assert_eq!(
            sentences("I will remind you tomorrow: call the bank, then the landlord."),
            ["I will remind you tomorrow:", "call the bank, then the landlord."]
        );
        assert_eq!(sentences(" ... "), Vec::<String>::new());
        assert!(sentences(&"word ".repeat(300)).iter().all(|s| s.chars().count() < 360));
    }

    #[test]
    fn letters_are_those_the_model_knows() {
        assert_eq!(kokoro("ʃˈɑː^ɹmə d^ʒˈa^ɪ", false), "ʃˈɑɹmə ʤˈI");
        assert_eq!(kokoro("kˈʌl (^e^n)mˈiːtɪŋ(^h^i) hɛː", true), "kˈʌl mˈiːtɪŋ hɛː");
    }
}
