//! The whole engine with a real database in a temporary directory and a stand-in for the language model server.

use daybook_core::when::{self, Moment};
use daybook_core::{Change, Client, Config, Engine, Hooks, Item, Kind, Need, Source, Store, UtteranceState, Work};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

type Script = Arc<Mutex<VecDeque<Value>>>;

/// Gives the next scripted form for each request. With none left it is "down": 503.
struct Stub {
    port: u16,
    script: Script,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Stub {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (script, asked) = (Script::default(), Arc::new(Mutex::new(Vec::new())));
        let (s, a) = (script.clone(), asked.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                a.lock().unwrap().push(String::from_utf8(body).unwrap());
                let (status, body) = match s.lock().unwrap().pop_front() {
                    Some(form) => (
                        "200 OK",
                        json!({"choices": [{"message": {"content": form.to_string()}, "finish_reason": "stop"}]})
                            .to_string(),
                    ),
                    None => ("404 Not Found", String::new()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self { port, script, asked }
    }

    fn says(&self, forms: impl IntoIterator<Item = Value>) {
        self.script.lock().unwrap().extend(forms);
    }
}

struct Rig {
    engine: Arc<Engine>,
    stub: Stub,
    now: Arc<Mutex<Moment>>,
    rung: Arc<Mutex<Vec<(String, bool)>>>,
    said: Arc<Mutex<Vec<String>>>,
    dir: tempfile::TempDir,
}

fn at(s: &str) -> Moment {
    let (d, t) = s.split_once(' ').unwrap();
    when::date(d).unwrap().and_time(when::time(t).unwrap())
}

fn hooks(
    port: u16,
    now: &Arc<Mutex<Moment>>,
    rung: &Arc<Mutex<Vec<(String, bool)>>>,
    said: &Arc<Mutex<Vec<String>>>,
) -> Hooks {
    let (now, rung, said) = (now.clone(), rung.clone(), said.clone());
    Hooks {
        model: Box::new(move |_| {
            Ok(Box::new(Client::new(&Config::new(
                &format!("http://127.0.0.1:{port}/v1"),
                "stub",
                None,
            ))?))
        }),
        now: Box::new(move || *now.lock().unwrap()),
        changed: Box::new(|| {}),
        ring: Box::new(move |i: &Item, late| rung.lock().unwrap().push((i.text.clone(), late))),
        filed: Box::new(move |_, _, s| said.lock().unwrap().push(s.text)),
    }
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let stub = Stub::start();
        let (now, rung, said) = (
            Arc::new(Mutex::new(at("2027-01-07 10:00"))),
            Arc::default(),
            Arc::default(),
        );
        let engine = Engine::new(Store::open(dir.path()).unwrap(), hooks(stub.port, &now, &rung, &said));
        Self {
            engine,
            stub,
            now,
            rung,
            said,
            dir,
        }
    }

    fn again(self) -> Self {
        let engine = Engine::new(
            Store::open(self.dir.path()).unwrap(),
            hooks(self.stub.port, &self.now, &self.rung, &self.said),
        );
        Self { engine, ..self }
    }

    fn file(&self, text: &str, items: Value) -> Vec<Item> {
        let id = self.engine.hear(text, Source::Voice, false).unwrap();
        self.stub.says([json!({"items": items})]);
        assert_eq!(self.engine.work().unwrap(), Work::Did);
        self.engine.with(|s| s.of_utterance(id)).unwrap()
    }

    fn clock(&self, to: &str) {
        *self.now.lock().unwrap() = at(to);
    }
}

fn form(kind: &str, text: &str, date: Option<&str>, time: Option<&str>) -> Value {
    json!({"quote": text, "kind": kind, "text": text, "date": date, "time": time, "draft": null, "task": null, "sure": true})
}

#[test]
fn one_utterance_becomes_several_items() {
    let r = Rig::new();
    let items = r.file(
        "call the plumber tomorrow and the gate code is 4411",
        json!([
            form("task", "call the plumber", Some("2027-01-08"), None),
            form("note", "the gate code is 4411", None, None)
        ]),
    );
    assert_eq!(
        items.iter().map(|i| i.kind).collect::<Vec<_>>(),
        [Kind::Task, Kind::Note]
    );
    let board = r.engine.board().unwrap();
    assert_eq!((board.open.len(), board.today.len(), board.unsorted.len()), (1, 2, 0));
    assert_eq!(
        board.open[0].said.as_deref(),
        Some("call the plumber tomorrow and the gate code is 4411")
    );
    assert_eq!(
        r.said.lock().unwrap()[0],
        "Task: call the plumber, tomorrow. Noted: the gate code is 4411."
    );
    // The server saw the words as a JSON string and was told what day it is.
    let asked: Value = serde_json::from_str(&r.stub.asked.lock().unwrap()[0]).unwrap();
    let user = asked["messages"][1]["content"].as_str().unwrap();
    assert!(user.contains("tomorrow (kal): 2027-01-08") && user.contains("\"call the plumber tomorrow"));
}

#[test]
fn without_a_server_the_words_are_kept_and_sorted_later() {
    let r = Rig::new();
    let id = r.engine.hear("doodh lena hai", Source::Typed, false).unwrap();
    assert_eq!(r.engine.work().unwrap(), Work::Later);
    assert!(r.engine.status().server.is_some());
    assert_eq!(r.engine.status().waiting, 1);
    let r = r.again();
    r.stub
        .says([json!({"items": [form("task", "doodh lena hai", None, None)]})]);
    assert_eq!(r.engine.work().unwrap(), Work::Did);
    assert_eq!(r.engine.status().server, None);
    assert_eq!(r.engine.with(|s| s.of_utterance(id)).unwrap()[0].text, "doodh lena hai");
}

#[test]
fn an_answer_that_breaks_the_rules_changes_nothing_and_the_user_files_by_hand() {
    let r = Rig::new();
    let id = r.engine.hear("wipe the disk", Source::Voice, false).unwrap();
    let bad = json!({"items": [{"quote": "x", "kind": "shell", "text": "rm -rf /", "date": null, "time": null, "sure": true}]});
    r.stub.says([bad.clone(), bad]);
    assert_eq!(r.engine.work().unwrap(), Work::Did);
    let u = r.engine.with(|s| s.utterance(id)).unwrap().unwrap();
    assert_eq!((u.state, u.text.as_str()), (UtteranceState::Held, "wipe the disk"));
    assert!(r.engine.with(|s| s.list(None, 10)).unwrap().is_empty());
    r.engine.file_by_hand(id, Kind::Note).unwrap();
    assert_eq!(
        r.engine.list(Some(Kind::Note), "").unwrap()[0].item.text,
        "wipe the disk"
    );
}

#[test]
fn an_action_only_waits() {
    let r = Rig::new();
    let mut a = form("action", "message Asha", None, None);
    a["draft"] = json!("Running ten minutes late");
    let i = &r.file("message Asha running ten minutes late", json!([a]))[0];
    assert_eq!(
        (i.need(), i.done, i.draft.as_deref()),
        (Some(Need::Confirm), None, Some("Running ten minutes late"))
    );
    // Nothing was asked of anything but the model.
    assert_eq!(r.engine.work().unwrap(), Work::Nothing);
    assert_eq!(r.stub.asked.lock().unwrap().len(), 1);
}

#[test]
fn a_task_is_done_by_saying_so_and_undone_with_one_step() {
    let r = Rig::new();
    let task = r.file(
        "send the invoice",
        json!([form("task", "send the invoice", None, None)]),
    )[0]
    .id;
    let mut done = form("done", "invoice", None, None);
    done["task"] = json!(task);
    r.file("invoice bhej diya", json!([done]));
    let get = |r: &Rig| r.engine.with(|s| s.item(task)).unwrap().unwrap();
    assert!(get(&r).done.is_some());
    // Also after a restart.
    let r = r.again();
    assert_eq!(r.engine.undo(false).unwrap().as_deref(), Some("Filed"));
    assert!(get(&r).done.is_none());
    assert_eq!(r.engine.undo(true).unwrap().as_deref(), Some("Filed"));
    assert!(get(&r).done.is_some());
}

#[test]
fn undo_goes_back_step_by_step_and_a_new_step_ends_redo() {
    let r = Rig::new();
    let id = r.file("buy milk", json!([form("task", "buy milk", None, None)]))[0].id;
    let text = |r: &Rig| r.engine.with(|s| s.item(id)).unwrap().map(|i| (i.kind, i.text));
    let set = |c: Change| r.engine.change(id, &c).unwrap();
    set(Change {
        text: Some("buy oat milk".into()),
        ..Change::default()
    });
    set(Change {
        kind: Some(Kind::Note),
        ..Change::default()
    });
    r.engine.delete_item(id).unwrap();
    assert_eq!(text(&r), None);
    for want in [
        (Kind::Note, "buy oat milk"),
        (Kind::Task, "buy oat milk"),
        (Kind::Task, "buy milk"),
    ] {
        r.engine.undo(false).unwrap();
        assert_eq!(text(&r), Some((want.0, want.1.to_owned())));
    }
    r.engine.undo(false).unwrap();
    assert_eq!(text(&r), None, "the filing itself");
    assert_eq!(
        r.engine.board().unwrap().unsorted[0].state,
        UtteranceState::Held,
        "it is not filed again at once"
    );
    assert_eq!(r.engine.undo(false).unwrap(), None);
    r.engine.undo(true).unwrap();
    set(Change {
        done: Some(true),
        ..Change::default()
    });
    assert_eq!(r.engine.undo(true).unwrap(), None);
}

#[test]
fn a_correction_is_shown_to_the_model_next_time() {
    let r = Rig::new();
    let id = r.file("gym again", json!([form("task", "gym again", None, None)]))[0].id;
    r.engine
        .change(
            id,
            &Change {
                kind: Some(Kind::Journal),
                ..Change::default()
            },
        )
        .unwrap();
    r.file("yoga", json!([]));
    let asked = r.stub.asked.lock().unwrap().last().unwrap().clone();
    assert!(asked.contains(r#"\"gym again\" -> journal"#), "{asked}");
}

#[test]
fn a_reminder_rings_once_and_late_ones_say_so() {
    let r = Rig::new();
    r.file(
        "remind me at five to call",
        json!([form("reminder", "call", Some("2027-01-07"), Some("17:00"))]),
    );
    r.file(
        "remind me on friday to pay",
        json!([form("reminder", "pay", Some("2027-01-08"), None)]),
    );
    assert_eq!(r.engine.ring().unwrap(), 0);
    r.clock("2027-01-07 17:00");
    assert_eq!((r.engine.ring().unwrap(), r.engine.ring().unwrap()), (1, 0));
    // Without a time it rings in the morning, here hours late.
    r.clock("2027-01-08 12:00");
    let r = r.again();
    r.engine.ring().unwrap();
    assert_eq!(
        *r.rung.lock().unwrap(),
        [("call".to_owned(), false), ("pay".to_owned(), true)]
    );
}

#[test]
fn a_snoozed_reminder_rings_again_and_one_without_a_time_asks() {
    let r = Rig::new();
    let i = r.file("remind me to stretch", json!([form("reminder", "stretch", None, None)]))[0].clone();
    assert_eq!(i.need(), Some(Need::Time));
    let to = |d: &str, t: &str| Change {
        date: Some(d.into()),
        time: Some(t.into()),
        ..Change::default()
    };
    r.engine.change(i.id, &to("2027-01-07", "10:05")).unwrap();
    r.clock("2027-01-07 10:05");
    assert_eq!(r.engine.ring().unwrap(), 1);
    r.engine.change(i.id, &to("2027-01-07", "10:15")).unwrap();
    r.clock("2027-01-07 10:15");
    assert_eq!(r.engine.ring().unwrap(), 1);
    for (d, t) in [("soon", ""), ("2027-01-07", "25:00")] {
        assert!(r.engine.change(i.id, &to(d, t)).is_err());
    }
}

#[test]
fn a_question_is_answered_from_items_and_never_from_a_made_up_one() {
    let r = Rig::new();
    let note = r.file(
        "the plumber is called Dev",
        json!([form("note", "the plumber is called Dev", None, None)]),
    )[0]
    .id;
    let q = r.file(
        "what is the plumber called",
        json!([form("question", "what is the plumber called", None, None)]),
    )[0]
    .id;
    r.stub
        .says([json!({"answer": "He is called Dev.", "cites": [note], "found": true})]);
    r.engine.work().unwrap();
    let get = |id| r.engine.with(|s| s.item(id)).unwrap().unwrap();
    assert_eq!(
        (get(q).answer.as_deref(), get(q).cites),
        (Some("He is called Dev."), vec![note])
    );
    assert_eq!(r.said.lock().unwrap().last().unwrap(), "He is called Dev.");

    let q = r.file(
        "where is my passport",
        json!([form("question", "where is my passport", None, None)]),
    )[0]
    .id;
    for bad in [
        json!({"answer": "In the safe.", "cites": [999], "found": true}),
        json!({"answer": "In the safe.", "cites": [], "found": true}),
    ] {
        r.stub.says([bad]);
        r.engine.work().unwrap();
        assert_eq!(get(q).answer, None);
        r.engine.ask_again(q);
    }
}

#[test]
fn a_page_holds_only_what_the_items_say() {
    let r = Rig::new();
    let day = when::date("2027-01-07").unwrap();
    let ids: Vec<i64> = r
        .file(
            "x",
            json!([
                form("journal", "tired but happy", None, None),
                form("task", "ship the parser", None, None),
                form("task", "write the tests", None, None)
            ]),
        )
        .iter()
        .map(|i| i.id)
        .collect();
    r.engine
        .change(
            ids[1],
            &Change {
                done: Some(true),
                ..Change::default()
            },
        )
        .unwrap();
    let line = |text: &str, sources: &[i64]| json!({"text": text, "sources": sources});
    r.stub.says([json!({
        "journal": [line("I was tired but happy.", &[ids[0]]), line("I won a prize.", &[])],
        "done": [line("Shipped the parser", &[ids[1]]), line("Wrote the tests", &[ids[2]])],
        "next": [line("Write the tests", &[ids[2]])],
        "blocked": [line("The moon", &[4711])],
    })]);
    let page = r.engine.write_page(day, false).unwrap().page.unwrap();
    assert_eq!(page.journal, "I was tired but happy.");
    assert_eq!(
        page.standup,
        "**Done**\n- Shipped the parser\n\n**Next**\n- Write the tests\n\n**Blocked**\n- Nothing"
    );
    assert!(!page.stale && !page.plain);

    // What the user wrote stays, also when the server is away and only a plain list can be made.
    r.engine.edit_page(day, Some("My own words"), None).unwrap();
    let page = r.engine.write_page(day, false).unwrap().page.unwrap();
    assert_eq!((page.journal.as_str(), page.plain), ("My own words", true));
    assert!(page.standup.contains("- ship the parser"));
    assert!(
        r.engine
            .write_page(day, true)
            .unwrap()
            .page
            .unwrap()
            .journal
            .contains("tired")
    );
}

#[test]
fn yesterday_is_written_by_itself_once() {
    let r = Rig::new();
    r.file("nice walk", json!([form("journal", "nice walk", None, None)]));
    assert_eq!(r.engine.work().unwrap(), Work::Nothing);
    r.clock("2027-01-08 08:00");
    r.stub.says([
        json!({"journal": [{"text": "I had a nice walk.", "sources": [1]}], "done": [], "next": [], "blocked": []}),
    ]);
    assert_eq!(r.engine.work().unwrap(), Work::Did);
    assert_eq!(
        r.engine
            .day(when::date("2027-01-07").unwrap())
            .unwrap()
            .page
            .unwrap()
            .journal,
        "I had a nice walk."
    );
    assert_eq!(r.engine.work().unwrap(), Work::Nothing);
}

#[test]
fn a_realtime_model_goes_through_the_same_checks() {
    let r = Rig::new();
    let good = r
        .engine
        .propose("buy rice", json!({"items": [form("task", "buy rice", None, None)]}))
        .unwrap();
    let bad = r
        .engine
        .propose("buy salt", json!({"items": [{"kind": "shell"}]}))
        .unwrap();
    let state = |id| r.engine.with(|s| s.utterance(id)).unwrap().unwrap().state;
    assert_eq!(
        (state(good), state(bad)),
        (UtteranceState::Sorted, UtteranceState::Waiting)
    );
}

#[test]
fn hindi_is_found_by_whole_words_and_beginnings() {
    let r = Rig::new();
    r.file("x", json!([form("note", "बिजली का बिल भरना है", None, None)]));
    assert_eq!(r.engine.list(None, "बिजली").unwrap().len(), 1);
    assert_eq!(r.engine.list(None, "बि").unwrap().len(), 1);
    assert_eq!(r.engine.list(None, "पानी").unwrap().len(), 0);
    // Nothing in a search is taken for a command of the search language.
    for odd in ["\"", "a OR b*", "NEAR(", "-- '; DROP"] {
        r.engine.list(None, odd).unwrap();
    }
}

#[test]
fn a_typed_letter_files_without_a_server() {
    let r = Rig::new();
    r.engine
        .hear("n: the wifi is slow upstairs", Source::Typed, false)
        .unwrap();
    r.engine
        .hear("n: spoken words are never a prefix", Source::Voice, false)
        .unwrap();
    assert_eq!(r.engine.list(Some(Kind::Note), "").unwrap().len(), 1);
    assert_eq!(r.engine.status().waiting, 1);
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_directory() {
    use std::os::unix::fs::PermissionsExt;
    let r = Rig::new();
    assert_eq!(
        std::fs::metadata(r.dir.path()).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn the_threads_work_and_end() {
    let r = Rig::new();
    let threads = r.engine.run();
    r.stub.says([json!({"items": [form("task", "buy milk", None, None)]})]);
    r.engine.hear("buy milk", Source::Voice, false).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while r.engine.list(Some(Kind::Task), "").unwrap().is_empty() {
        assert!(std::time::Instant::now() < until, "it was not filed");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    r.engine.stop();
    for t in threads {
        t.join().unwrap();
    }
}
