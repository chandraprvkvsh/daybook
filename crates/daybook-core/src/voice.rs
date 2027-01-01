//! Where a voice model is plugged in. Today sound becomes text on this computer when the user stops speaking. A
//! realtime model would hear the sound while it comes and talk back; it implements [`Voice`] and nothing else changes,
//! because all it can do is report what it heard, say something, or hand in the same form as the text model, which
//! goes through the same checks ([`crate::Engine::propose`]).

use crate::model::{Item, Kind};
use crate::when::{Moment, Time};
use chrono::Timelike;
use serde_json::Value;
use std::sync::Arc;

/// Samples per second of all sound that goes to a voice model: 16-bit, one channel.
pub const RATE: usize = 16_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// The words so far. They may still change.
    Partial(String),
    /// The turn is over, and these are the words.
    Words {
        text: String,
        unsure: bool,
    },
    /// A realtime model also sorted the words itself. The form is that of [`crate::sort`].
    Form {
        text: String,
        form: Value,
    },
    /// A realtime model answers aloud.
    Say(String),
    /// There was no speech.
    Nothing,
    Failed(String),
}

pub type Report = Arc<dyn Fn(Heard) + Send + Sync>;

pub trait Voice: Send + Sync {
    /// The user begins to speak. `report` may be called at any time until the turn has ended with `Words`, `Form`,
    /// `Nothing` or `Failed`.
    fn listen(&self, report: Report) -> Result<Box<dyn Turn>, String>;
}

/// One turn of the user. Dropping it without `finish` throws it away.
pub trait Turn: Send {
    fn hear(&mut self, sound: &[i16]);
    /// The user stopped. Does not wait for the result.
    fn finish(self: Box<Self>);
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spoken {
    pub text: String,
    pub hindi: bool,
}

fn is_hindi(s: &str) -> bool {
    let (mut hindi, mut latin) = (0, 0);
    for c in s.chars() {
        hindi += usize::from(matches!(c, '\u{900}'..='\u{97f}'));
        latin += usize::from(c.is_ascii_alphabetic());
    }
    hindi > latin
}

fn clock(t: Time) -> String {
    let (h, half) = (t.hour12().1, if t.hour12().0 { "PM" } else { "AM" });
    match t.minute() {
        0 => format!("{h} {half}"),
        m => format!("{h}:{m:02} {half}"),
    }
}

fn day(i: &Item, now: Moment) -> Option<String> {
    let days = (i.date? - now.date()).num_days();
    let name = match days {
        0 => "today".into(),
        1 => "tomorrow".into(),
        2..=6 => i.date?.format("%A").to_string(),
        _ => i.date?.format("%-d %B").to_string(),
    };
    Some(i.time.map_or(name.clone(), |t| format!("{name} at {}", clock(t))))
}

/// What the app says after filing. Code writes it from what is in the database, so it cannot claim what was not done.
pub fn confirmation(said: &str, items: &[Item], now: Moment) -> Spoken {
    let hindi = is_hindi(said);
    if hindi {
        let line = |i: &Item| {
            let what = i.quote.as_deref().filter(|q| is_hindi(q)).unwrap_or(&i.text);
            match i.kind {
                _ if i.done.is_some() => "एक काम पूरा हुआ".to_owned(),
                Kind::Task => format!("काम जोड़ दिया: {what}"),
                Kind::Note => "नोट कर लिया".to_owned(),
                Kind::Journal => "डायरी में लिख लिया".to_owned(),
                Kind::Reminder if i.rings().is_none() => "याद कब दिलाना है? समय चुन लीजिए".to_owned(),
                Kind::Reminder => format!("याद दिला दूँगी: {what}"),
                Kind::Question => "सवाल लिख लिया".to_owned(),
                Kind::Action => "यह काम मैं खुद नहीं करूँगी, आपकी पुष्टि के लिए रखा है".to_owned(),
            }
        };
        let text = match items {
            [] => "इसमें लिखने लायक कुछ नहीं मिला".to_owned(),
            _ if items.len() > 3 => format!("{} चीज़ें लिख लीं", items.len()),
            _ => items.iter().map(line).collect::<Vec<_>>().join("। "),
        };
        return Spoken {
            text: format!("{text}।"),
            hindi,
        };
    }
    let line = |i: &Item| {
        let when = day(i, now).map(|d| format!(", {d}")).unwrap_or_default();
        match i.kind {
            _ if i.done.is_some() => format!("Marked as done: {}", i.text),
            Kind::Task => format!("Task: {}{when}", i.text),
            Kind::Note => format!("Noted: {}", i.text),
            Kind::Journal => "Added to your journal".to_owned(),
            Kind::Reminder if i.rings().is_none() => {
                format!("When should I remind you: {}? Please pick a time", i.text)
            }
            Kind::Reminder => format!("I will remind you{when}: {}", i.text),
            Kind::Question => format!("Kept your question: {}", i.text),
            Kind::Action => format!("I can't do that myself, it waits for you: {}", i.text),
        }
    };
    let text = match items {
        [] => "I found nothing to file in that".to_owned(),
        _ if items.len() > 3 => format!("Filed {} things", items.len()),
        _ => items.iter().map(line).collect::<Vec<_>>().join(". "),
    };
    Spoken {
        text: format!("{text}."),
        hindi,
    }
}

/// An answer as it is spoken.
pub fn aloud(text: &str) -> Spoken {
    Spoken {
        text: text.to_owned(),
        hindi: is_hindi(text),
    }
}

/// Whether the words are what the app itself said just before, so that it never files or answers its own voice when the
/// echo canceller fails. The recogniser makes mistakes, so most of the words are enough.
pub fn is_echo(heard: &str, said: &str) -> bool {
    // The vowel signs of Devanagari are not letters for Unicode; its full stop is no part of a word.
    let part = |c: char| c.is_alphanumeric() || c == '\'' || ('\u{900}'..='\u{963}').contains(&c);
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c| !part(c))
            .filter(|w| !w.is_empty())
            .map(Into::into)
            .collect()
    };
    let (heard, said) = (words(heard), words(said));
    let same = heard.iter().filter(|w| said.contains(w)).count();
    !heard.is_empty() && same * 10 >= heard.len() * 7
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The echoes are from a run in which the echo canceller had failed.
    #[test]
    fn the_app_does_not_take_its_own_voice_for_the_user() {
        let done = "Marked as done: send the pricing draft to a shaft.";
        assert!(is_echo("marked is done send the pricing draft to a shaft।", done));
        assert!(is_echo(
            "can't do that myself it waits for you",
            "I can't do that myself, it waits for you: call."
        ));
        assert!(is_echo(
            "फ़ाउंड nothing to file in that।",
            "I found nothing to file in that."
        ));
        assert!(!is_echo("wait stop who do I have to send it to", done));
        assert!(!is_echo("", done));
    }
}
