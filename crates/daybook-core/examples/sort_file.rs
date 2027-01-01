//! Sorts utterances from a file the way the app does, for eval/score.py. Nothing is stored.
//!
//! sort_file IN.jsonl OUT.jsonl    (IN: id, text, now, and maybe open: the titles of open tasks)

use daybook_core::sort::{Context, Proposal, sort};
use daybook_core::{Client, ServerChoice, load_server, when};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = &args[..] else {
        return Err("usage: sort_file IN.jsonl OUT.jsonl".into());
    };
    let opencode = PathBuf::from(std::env::var_os("HOME").ok_or("no HOME")?).join(".config/opencode");
    let model = Client::new(&load_server(&ServerChoice::default(), &opencode)?)?;
    let mut out = std::fs::File::create(to)?;
    for line in std::fs::read_to_string(from)?.lines() {
        let row: Value = serde_json::from_str(line)?;
        let (text, now) = (row["text"].as_str().ok_or("text")?, row["now"].as_str().ok_or("now")?);
        let now = when::date(&now[..10])
            .zip(when::time(&now[11..16]))
            .map(|(d, t)| d.and_time(t))
            .ok_or("now")?;
        let open = row["open"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let context = Context {
            open: (1..).zip(open.map(Into::into)).collect(),
            ..Context::default()
        };
        let begin = std::time::Instant::now();
        let sorted = sort(&model, text, now, &context);
        let seconds = begin.elapsed().as_secs_f32();
        let answer = match sorted {
            Ok(items) => items
                .into_iter()
                .filter_map(|p| match p {
                    Proposal::New(d) => Some(json!({"type": d.kind, "title": d.text, "doubt": d.doubt, "draft": d.draft,
                        "due": d.date.map(|day| format!("{day}{}", d.time.map(|t| t.format("T%H:%M").to_string()).unwrap_or_default()))})),
                    Proposal::Done(_) => None,
                })
                .collect::<Vec<_>>()
                .into(),
            Err(e) => json!({"error": e.to_string()}),
        };
        writeln!(out, "{}", json!({"id": row["id"], "items": answer, "seconds": seconds}))?;
    }
    Ok(())
}
