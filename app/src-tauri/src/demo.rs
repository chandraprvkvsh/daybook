//! `--demo DIR` fills an empty folder with made-up data for the pictures. Everybody and everything in it is invented.

use daybook_core::sort::{Draft, Proposal};
use daybook_core::when::{self, Moment};
use daybook_core::{Engine, Fault, Form, Hooks, Kind, Model, Source, Store};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

/// Words the page of the day from what is there, like the language model would.
struct Writer;

impl Model for Writer {
    fn fill(&self, form: &Form<'_>) -> Result<Value, Fault> {
        let id = |words: &str| -> Option<i64> {
            form.user
                .lines()
                .find(|l| l.contains(words))
                .and_then(|l| l.split(' ').next()?.parse().ok())
        };
        let line = |text: &str, from: &str| id(from).map(|i| json!({"text": text, "sources": [i]}));
        let some = |all: Vec<Option<Value>>| all.into_iter().flatten().collect::<Vec<_>>();
        Ok(json!({
            "journal": some(vec![
                line("The demo went better than I feared. Two people stayed afterwards to ask real questions, and I left with a light head.", "demo went better"),
                line("I walked home by the lake instead of taking the bus. Thoda thak gaya, but it cleared my mind.", "lake"),
            ]),
            "done": some(vec![line("Fix the export that dropped the last row", "export"), line("Prepare the demo data", "demo data")]),
            "next": some(vec![
                line("Send the pricing draft to Asha by 17:00", "pricing draft"),
                line("Book the train for the workshop", "train"),
                line("Try the new cache on the test server", "cache"),
            ]),
            "blocked": [],
        }))
    }
}

pub fn make(root: &Path) -> Result<(), crate::Failure> {
    let mut store = Store::open(root)?;
    let now = when::now();
    fill(&mut store, now)?;
    let engine = Engine::new(
        store,
        Hooks {
            model: Box::new(|_| Ok(Box::new(Writer))),
            now: Box::new(when::now),
            changed: Box::new(|| {}),
            ring: Box::new(|_, _| {}),
            filed: Box::new(|_, _, _| {}),
        },
    );
    engine.write_page(now.date(), false)?;
    Ok(())
}

struct New<'a> {
    kind: Kind,
    text: &'a str,
    /// Days from today, and the time.
    due: Option<(u64, Option<&'a str>)>,
    draft: Option<&'a str>,
    doubt: bool,
}

const fn new(kind: Kind, text: &str) -> New<'_> {
    New {
        kind,
        text,
        due: None,
        draft: None,
        doubt: false,
    }
}

fn fill(store: &mut Store, now: Moment) -> daybook_core::Result<()> {
    let ago = |minutes: u64| now - Duration::from_secs(minutes * 60);
    let mut say = |at: Moment, source, words: &str, items: &[New<'_>]| -> daybook_core::Result<Vec<i64>> {
        let u = store.hear(words, source, false, None, at)?;
        let items: Vec<Proposal> = items
            .iter()
            .map(|n| {
                Proposal::New(Draft {
                    kind: n.kind,
                    text: n.text.into(),
                    quote: words.into(),
                    date: n.due.map(|(days, _)| (now + Duration::from_secs(days * 86_400)).date()),
                    time: n.due.and_then(|(_, t)| t).and_then(when::time),
                    draft: n.draft.map(Into::into),
                    doubt: n.doubt,
                })
            })
            .collect();
        Ok(store
            .file(u.id, &items, at)?
            .unwrap_or_default()
            .iter()
            .map(|i| i.id)
            .collect())
    };
    use Kind::{Action, Journal, Note, Question, Reminder, Task};
    use Source::{Typed, Voice};
    let day = 24 * 60;
    say(
        ago(2 * day + 90),
        Voice,
        "The workshop room has no projector, only a screen with HDMI",
        &[new(Note, "The workshop room has no projector, only a screen with HDMI")],
    )?;
    let export = say(
        ago(day + 200),
        Voice,
        "need to fix the export, it drops the last row, and prepare the demo data",
        &[
            new(Task, "Fix the export that drops the last row"),
            new(Task, "Prepare the demo data"),
        ],
    )?;
    say(
        ago(day + 60),
        Voice,
        "slept badly but the morning run helped",
        &[new(Journal, "Slept badly, but the morning run helped")],
    )?;
    say(
        ago(330),
        Voice,
        "Asha ko pricing draft bhejna hai aaj paanch baje tak, aur workshop ke liye train book karni hai",
        &[
            New {
                due: Some((0, Some("17:00"))),
                ..new(Task, "Send the pricing draft to Asha")
            },
            New {
                due: Some((2, None)),
                ..new(Task, "Book the train for the workshop")
            },
        ],
    )?;
    say(
        ago(290),
        Typed,
        "idea: cache results per question, not per page",
        &[new(Note, "Idea: cache results per question, not per page")],
    )?;
    say(
        ago(250),
        Voice,
        "try the new cache on the test server, today if possible",
        &[New {
            due: Some((0, None)),
            ..new(Task, "Try the new cache on the test server")
        }],
    )?;
    say(
        ago(180),
        Voice,
        "kal subah nau baje yaad dilana, dentist ko call karna hai",
        &[New {
            due: Some((1, Some("09:00"))),
            ..new(Reminder, "Call the dentist")
        }],
    )?;
    say(
        ago(150),
        Voice,
        "demo went better than I feared, two people stayed to ask questions",
        &[new(
            Journal,
            "The demo went better than I feared, two people stayed to ask questions",
        )],
    )?;
    let asked = say(
        ago(95),
        Voice,
        "does the workshop room have a projector?",
        &[new(Question, "Does the workshop room have a projector?")],
    )?;
    say(
        ago(60),
        Voice,
        "walked home by the lake, thoda thak gaya but my head is clear",
        &[new(
            Journal,
            "Walked home by the lake, thoda thak gaya but my head is clear",
        )],
    )?;
    say(
        ago(40),
        Voice,
        "remind me to water the plants",
        &[new(Reminder, "Water the plants")],
    )?;
    say(
        ago(12),
        Voice,
        "tell Ravi I will be ten minutes late",
        &[New {
            draft: Some("Hi Ravi, I will be ten minutes late. Sorry!"),
            ..new(Action, "Tell Ravi I will be ten minutes late")
        }],
    )?;
    for id in export {
        store.change(
            id,
            &daybook_core::Change {
                done: Some(true),
                ..Default::default()
            },
            ago(200),
        )?;
    }
    for id in asked {
        store.answer(
            id,
            "Does the workshop room have a projector?",
            "No. It has only a screen with HDMI.",
            &[1],
        )?;
    }
    Ok(())
}
