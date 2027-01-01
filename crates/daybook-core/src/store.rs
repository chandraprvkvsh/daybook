//! The database. Every change by the user or by the sorter is one step that can be undone, also after a restart.

use crate::model::{Change, Item, Kind, Page, Source, Utterance, UtteranceState};
use crate::sort::{Draft, Proposal};
use crate::text::clean;
use crate::when::{self, Date, Moment};
use crate::{Result, ServerChoice, refused};
use chrono::Days;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

const STEPS_KEPT: i64 = 100;
const TRASH_DAYS: u64 = 30;

/// Items and utterances are kept as JSON next to the columns that are searched, so that undo can put back whole rows.
const SCHEMA: &str = "
CREATE TABLE utterances (
  id INTEGER PRIMARY KEY, state TEXT NOT NULL, created TEXT NOT NULL, deleted INTEGER NOT NULL, row TEXT NOT NULL);
CREATE INDEX utterances_state ON utterances (state, deleted);
CREATE TABLE items (
  id INTEGER PRIMARY KEY, utterance INTEGER, kind TEXT NOT NULL, created TEXT NOT NULL, done TEXT, date TEXT,
  deleted INTEGER NOT NULL, row TEXT NOT NULL);
CREATE INDEX items_open ON items (deleted, done, kind);
CREATE INDEX items_created ON items (created);
CREATE INDEX items_utterance ON items (utterance);
CREATE VIRTUAL TABLE words USING fts5 (text, tokenize = \"unicode61 categories 'L* N* Co M*'\");
CREATE TABLE steps (id INTEGER PRIMARY KEY, label TEXT NOT NULL, before TEXT NOT NULL, after TEXT NOT NULL, undone INTEGER NOT NULL DEFAULT 0);
CREATE TABLE corrections (id INTEGER PRIMARY KEY, text TEXT NOT NULL, kind TEXT NOT NULL);
CREATE TABLE pages (
  day TEXT PRIMARY KEY, journal TEXT NOT NULL, standup TEXT NOT NULL, journal_edited INTEGER NOT NULL DEFAULT 0,
  standup_edited INTEGER NOT NULL DEFAULT 0, plain INTEGER NOT NULL, made TEXT NOT NULL, made_from TEXT NOT NULL);
CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK (id = 1), value TEXT NOT NULL);
PRAGMA user_version = 1;
";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// `hinglish`, `hindi` or `english`.
    pub language: String,
    /// Shortcuts of a single letter or digit, which some people have to turn off.
    pub letter_keys: bool,
    /// Whether answers are spoken after push-to-talk too, not only in a conversation.
    pub speak: bool,
    pub voice_english: String,
    pub voice_hindi: String,
    pub speed: f32,
    pub server: ServerChoice,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "hinglish".into(),
            letter_keys: true,
            speak: false,
            voice_english: "af_heart".into(),
            voice_hindi: "hf_alpha".into(),
            speed: 1.0,
            server: ServerChoice::default(),
        }
    }
}

/// Rows before or after a step. An id without a row did not exist.
#[derive(Default, Serialize, Deserialize)]
struct Rows {
    items: Vec<(i64, Option<Item>)>,
    utterances: Vec<(i64, Option<Utterance>)>,
}

pub struct Store {
    db: Connection,
}

fn from_row<T: serde::de::DeserializeOwned>(r: &Row<'_>) -> rusqlite::Result<T> {
    let text: String = r.get(0)?;
    serde_json::from_str(&text)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into()))
}

fn state(s: UtteranceState) -> &'static str {
    match s {
        UtteranceState::Waiting => "waiting",
        UtteranceState::Sorted => "sorted",
        UtteranceState::Held => "held",
    }
}

fn get_item(db: &Connection, id: i64) -> rusqlite::Result<Option<Item>> {
    db.query_row("SELECT row FROM items WHERE id = ?1", [id], from_row)
        .optional()
}

fn get_utterance(db: &Connection, id: i64) -> rusqlite::Result<Option<Utterance>> {
    db.query_row("SELECT row FROM utterances WHERE id = ?1", [id], from_row)
        .optional()
}

fn put_item(db: &Connection, i: &Item) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO items (id, utterance, kind, created, done, date, deleted, row) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![i.id, i.utterance, i.kind.as_str(), i.created, i.done, i.date, i.deleted, serde_json::to_string(i)?],
    )?;
    db.execute("DELETE FROM words WHERE rowid = ?1", [i.id])?;
    if !i.deleted {
        let quote = i.quote.as_deref().unwrap_or("");
        let answer = i.answer.as_deref().unwrap_or("");
        db.execute(
            "INSERT INTO words (rowid, text) VALUES (?1, ?2)",
            params![i.id, format!("{}\n{quote}\n{answer}", i.text)],
        )?;
    }
    Ok(())
}

fn put_utterance(db: &Connection, u: &Utterance) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO utterances (id, state, created, deleted, row) VALUES (?1,?2,?3,?4,?5)",
        params![u.id, state(u.state), u.created, u.deleted, serde_json::to_string(u)?],
    )?;
    Ok(())
}

fn next_id(db: &Connection, table: &str) -> rusqlite::Result<i64> {
    db.query_row(&format!("SELECT 1 + ifnull(max(id), 0) FROM {table}"), [], |r| r.get(0))
}

/// One step: note the rows, change them, note them again.
fn step<T>(
    db: &mut Connection,
    label: &str,
    items: &[i64],
    utterances: &[i64],
    change: impl FnOnce(&Transaction<'_>, &mut Vec<i64>) -> Result<T>,
) -> Result<T> {
    let tx = db.transaction()?;
    let look = |items: &[i64]| -> Result<Rows> {
        let mut rows = Rows::default();
        for id in items {
            rows.items.push((*id, get_item(&tx, *id)?));
        }
        for id in utterances {
            rows.utterances.push((*id, get_utterance(&tx, *id)?));
        }
        Ok(rows)
    };
    let mut touched = items.to_vec();
    let mut before = look(&touched)?;
    let out = change(&tx, &mut touched)?;
    before.items.extend(touched[items.len()..].iter().map(|id| (*id, None)));
    let after = look(&touched)?;
    tx.execute("DELETE FROM steps WHERE undone = 1", [])?;
    tx.execute(
        "INSERT INTO steps (label, before, after) VALUES (?1, ?2, ?3)",
        params![label, serde_json::to_string(&before)?, serde_json::to_string(&after)?],
    )?;
    tx.execute(
        "DELETE FROM steps WHERE id <= (SELECT max(id) FROM steps) - ?1",
        [STEPS_KEPT],
    )?;
    tx.commit()?;
    Ok(out)
}

fn new_item(tx: &Transaction<'_>, utterance: i64, d: &Draft, now: Moment) -> Result<Item> {
    let item = Item {
        id: next_id(tx, "items")?,
        utterance: Some(utterance),
        kind: d.kind,
        text: d.text.clone(),
        quote: Some(d.quote.clone()).filter(|q| !q.is_empty()),
        date: d.date,
        time: d.time,
        doubt: d.doubt,
        draft: d.draft.clone(),
        answer: None,
        cites: Vec::new(),
        created: now,
        done: None,
        fired: None,
        deleted: false,
    };
    put_item(tx, &item)?;
    Ok(item)
}

impl Store {
    /// Open or make the database in this directory, which only the user can read.
    pub fn open(dir: &Path) -> Result<Self> {
        let io = |e: std::io::Error| crate::Error::Refused(format!("{}: {e}", dir.display()));
        std::fs::create_dir_all(dir).map_err(io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(io)?;
        }
        Self::with(Connection::open(dir.join("daybook.db"))?)
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::with(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn with(mut db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match version {
            0 => {
                let tx = db.transaction()?;
                tx.execute_batch(SCHEMA)?;
                tx.commit()?;
            }
            1 => {}
            _ => return refused("this database was made by a newer version of Daybook"),
        }
        Ok(Self { db })
    }

    pub fn settings(&self) -> Result<Settings> {
        let text: Option<String> = self
            .db
            .query_row("SELECT value FROM settings", [], |r| r.get(0))
            .optional()?;
        Ok(text.map(|t| serde_json::from_str(&t)).transpose()?.unwrap_or_default())
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        let known = ["system", "light", "dark"].contains(&s.theme.as_str())
            && ["hinglish", "hindi", "english"].contains(&s.language.as_str())
            && (0.5..=2.0).contains(&s.speed);
        if !known {
            return refused("that setting is not possible");
        }
        self.db.execute(
            "INSERT OR REPLACE INTO settings (id, value) VALUES (1, ?1)",
            [serde_json::to_string(s)?],
        )?;
        Ok(())
    }

    /// Keep what was said. This comes before everything else.
    pub fn hear(
        &mut self,
        text: &str,
        source: Source,
        unsure: bool,
        forced: Option<Kind>,
        now: Moment,
    ) -> Result<Utterance> {
        let text = clean(text);
        if text.is_empty() {
            return refused("there is nothing to keep");
        }
        let tx = self.db.transaction()?;
        let u = Utterance {
            id: next_id(&tx, "utterances")?,
            text,
            source,
            created: now,
            state: UtteranceState::Waiting,
            note: None,
            unsure,
            forced,
            deleted: false,
        };
        put_utterance(&tx, &u)?;
        tx.commit()?;
        Ok(u)
    }

    pub fn utterance(&self, id: i64) -> Result<Option<Utterance>> {
        Ok(get_utterance(&self.db, id)?)
    }

    pub fn item(&self, id: i64) -> Result<Option<Item>> {
        Ok(get_item(&self.db, id)?.filter(|i| !i.deleted))
    }

    fn items(&self, rest: &str, with: impl rusqlite::Params) -> Result<Vec<Item>> {
        let mut q = self
            .db
            .prepare_cached(&format!("SELECT row FROM items WHERE deleted = 0 AND {rest}"))?;
        Ok(q.query_map(with, from_row)?.collect::<rusqlite::Result<_>>()?)
    }

    fn utterances(&self, rest: &str, with: impl rusqlite::Params) -> Result<Vec<Utterance>> {
        let mut q = self
            .db
            .prepare_cached(&format!("SELECT row FROM utterances WHERE deleted = 0 AND {rest}"))?;
        Ok(q.query_map(with, from_row)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn next_waiting(&self) -> Result<Option<Utterance>> {
        Ok(self.utterances("state = 'waiting' ORDER BY id LIMIT 1", [])?.pop())
    }

    pub fn waiting(&self) -> Result<i64> {
        let q = "SELECT count(*) FROM utterances WHERE deleted = 0 AND state = 'waiting'";
        Ok(self.db.query_row(q, [], |r| r.get(0))?)
    }

    pub fn unsorted(&self) -> Result<Vec<Utterance>> {
        self.utterances("state != 'sorted' ORDER BY id DESC LIMIT 200", [])
    }

    pub fn open_items(&self) -> Result<Vec<Item>> {
        self.items(
            "done IS NULL AND kind IN ('task','reminder','question','action') ORDER BY id DESC LIMIT 2000",
            [],
        )
    }

    pub fn open_tasks(&self) -> Result<Vec<(i64, String)>> {
        let tasks = self.items("done IS NULL AND kind = 'task' ORDER BY id DESC LIMIT 60", [])?;
        Ok(tasks.into_iter().map(|i| (i.id, i.text)).collect())
    }

    pub fn doubted(&self) -> Result<Vec<Item>> {
        let mut found = self.items("done IS NULL ORDER BY id DESC LIMIT 500", [])?;
        found.retain(|i| i.doubt);
        Ok(found)
    }

    /// Made or done on these days, oldest first.
    pub fn between(&self, from: Date, to: Date) -> Result<Vec<Item>> {
        self.items(
            "((substr(created, 1, 10) BETWEEN ?1 AND ?2) OR (substr(done, 1, 10) BETWEEN ?1 AND ?2)) ORDER BY id",
            params![from.to_string(), to.to_string()],
        )
    }

    pub fn heard_on(&self, day: Date) -> Result<Vec<Utterance>> {
        self.utterances("substr(created, 1, 10) = ?1 ORDER BY id DESC", [day.to_string()])
    }

    pub fn of_utterance(&self, id: i64) -> Result<Vec<Item>> {
        self.items("utterance = ?1 ORDER BY id", [id])
    }

    pub fn list(&self, kind: Option<Kind>, limit: usize) -> Result<Vec<Item>> {
        self.items(
            "(?1 IS NULL OR kind = ?1) ORDER BY id DESC LIMIT ?2",
            params![kind.map(Kind::as_str), limit as i64],
        )
    }

    /// Items with some of the words, the best first. With `all`, only those with every word.
    pub fn search(&self, text: &str, all: bool, limit: usize) -> Result<Vec<Item>> {
        let words: Vec<String> = text
            .split(|c: char| c.is_whitespace() || c.is_ascii_punctuation() || c == '।')
            .filter(|w| w.chars().count() > 1 || w.chars().any(char::is_numeric))
            .take(24)
            .map(|w| format!("\"{w}\"*"))
            .collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let mut q = self.db.prepare_cached(
            "SELECT i.row FROM words w JOIN items i ON i.id = w.rowid WHERE words MATCH ?1 AND i.deleted = 0 ORDER BY bm25(words) LIMIT ?2",
        )?;
        let want = words.join(if all { " AND " } else { " OR " });
        Ok(q.query_map(params![want, limit as i64], from_row)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn corrections(&self) -> Result<Vec<(String, Kind)>> {
        let mut q = self
            .db
            .prepare_cached("SELECT text, kind FROM corrections ORDER BY id DESC LIMIT 8")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let rows: Vec<_> = rows.collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(t, k)| Some((t, Kind::parse(&k)?)))
            .collect())
    }

    /// Put the sorted items in place. `None` if the utterance was changed or filed by hand meanwhile.
    pub fn file(&mut self, id: i64, proposals: &[Proposal], now: Moment) -> Result<Option<Vec<Item>>> {
        let Some(mut u) = get_utterance(&self.db, id)?.filter(|u| u.state == UtteranceState::Waiting && !u.deleted)
        else {
            return Ok(None);
        };
        let finished: Vec<i64> = proposals
            .iter()
            .filter_map(|p| if let Proposal::Done(id) = p { Some(*id) } else { None })
            .collect();
        let items = step(&mut self.db, "Filed", &finished, &[id], |tx, made| {
            let mut out = Vec::new();
            for p in proposals {
                match p {
                    Proposal::New(d) => {
                        let item = new_item(tx, id, d, u.created)?;
                        made.push(item.id);
                        out.push(item);
                    }
                    Proposal::Done(task) => {
                        if let Some(mut item) = get_item(tx, *task)?.filter(|i| !i.deleted && i.done.is_none()) {
                            item.done = Some(now);
                            put_item(tx, &item)?;
                            out.push(item);
                        }
                    }
                }
            }
            u.state = UtteranceState::Sorted;
            u.note = out.is_empty().then(|| "Nothing to file in it".to_owned());
            put_utterance(tx, &u)?;
            Ok(out)
        })?;
        Ok(Some(items))
    }

    /// The user files it, as one item with the words as they are.
    pub fn file_by_hand(&mut self, id: i64, kind: Kind) -> Result<()> {
        let Some(mut u) = get_utterance(&self.db, id)?.filter(|u| u.state != UtteranceState::Sorted && !u.deleted)
        else {
            return refused("it is already filed");
        };
        let draft = Draft {
            kind,
            text: u.text.clone(),
            quote: u.text.clone(),
            date: None,
            time: None,
            draft: None,
            doubt: false,
        };
        step(&mut self.db, "Filed by hand", &[], &[id], |tx, made| {
            made.push(new_item(tx, id, &draft, u.created)?.id);
            u.state = UtteranceState::Sorted;
            u.note = None;
            put_utterance(tx, &u)
        })
    }

    /// Keep it for the user, with the reason.
    pub fn hold(&mut self, id: i64, why: &str) -> Result<()> {
        if let Some(mut u) = get_utterance(&self.db, id)?.filter(|u| u.state == UtteranceState::Waiting) {
            u.state = UtteranceState::Held;
            u.note = Some(why.to_owned());
            put_utterance(&self.db, &u)?;
        }
        Ok(())
    }

    pub fn retry(&mut self, id: i64) -> Result<()> {
        if let Some(mut u) = get_utterance(&self.db, id)?.filter(|u| u.state == UtteranceState::Held) {
            u.state = UtteranceState::Waiting;
            u.note = None;
            put_utterance(&self.db, &u)?;
        }
        Ok(())
    }

    /// Take the items of an utterance back and keep only the words.
    pub fn merge_back(&mut self, id: i64) -> Result<()> {
        let items = self.of_utterance(id)?;
        let ids: Vec<i64> = items.iter().map(|i| i.id).collect();
        let Some(mut u) = get_utterance(&self.db, id)?.filter(|u| u.state == UtteranceState::Sorted) else {
            return refused("it is not filed");
        };
        step(&mut self.db, "Merged back", &ids, &[id], |tx, _| {
            for mut i in items {
                i.deleted = true;
                put_item(tx, &i)?;
            }
            u.state = UtteranceState::Held;
            u.note = Some("You took the filing back".into());
            put_utterance(tx, &u)
        })
    }

    pub fn delete_utterance(&mut self, id: i64) -> Result<()> {
        let Some(mut u) = get_utterance(&self.db, id)? else {
            return Ok(());
        };
        step(&mut self.db, "Deleted", &[], &[id], |tx, _| {
            u.deleted = true;
            put_utterance(tx, &u)
        })
    }

    pub fn change(&mut self, id: i64, c: &Change, now: Moment) -> Result<()> {
        let Some(mut i) = self.item(id)? else {
            return refused("that item is gone");
        };
        let old = i.clone();
        let mut label = "Edited";
        if let Some(text) = &c.text {
            let text = clean(text);
            if text.is_empty() || text.chars().count() > crate::sort::MAX_UTTERANCE {
                return refused("the text is empty or too long");
            }
            i.text = text;
        }
        for (new, what) in [(&c.date, "date"), (&c.time, "time")] {
            let Some(new) = new else { continue };
            match (what, new.is_empty()) {
                ("date", true) => (i.date, i.time) = (None, None),
                ("date", _) => {
                    i.date = Some(when::date(new).ok_or_else(|| crate::Error::Refused("that is not a date".into()))?)
                }
                (_, true) => i.time = None,
                _ => i.time = Some(when::time(new).ok_or_else(|| crate::Error::Refused("that is not a time".into()))?),
            }
            label = "Changed the time";
        }
        if i.time.is_some() && i.date.is_none() {
            i.date = Some(now.date());
        }
        if (i.date, i.time) != (old.date, old.time) {
            i.fired = None;
        }
        if let Some(kind) = c.kind {
            i.kind = kind;
            if !kind.has_date() {
                (i.date, i.time) = (None, None);
            }
            i.doubt = false;
            label = "Moved";
        }
        if c.checked == Some(true) {
            i.doubt = false;
        }
        if let Some(done) = c.done {
            i.done = done.then_some(now);
            label = if done { "Done" } else { "Opened again" };
        }
        // Asked anew.
        if i.kind == Kind::Question && (i.text != old.text || old.kind != Kind::Question) {
            (i.answer, i.cites) = (None, Vec::new());
        }
        if i == old {
            return Ok(());
        }
        step(&mut self.db, label, &[id], &[], |tx, _| {
            put_item(tx, &i)?;
            if i.kind != old.kind {
                let said = old.quote.as_deref().unwrap_or(&old.text);
                let said: String = said.chars().take(200).collect();
                tx.execute(
                    "INSERT INTO corrections (text, kind) VALUES (?1, ?2)",
                    params![said, i.kind.as_str()],
                )?;
            }
            Ok(())
        })
    }

    pub fn delete_item(&mut self, id: i64) -> Result<()> {
        let Some(mut i) = self.item(id)? else { return Ok(()) };
        step(&mut self.db, "Deleted", &[id], &[], |tx, _| {
            i.deleted = true;
            put_item(tx, &i)
        })
    }

    /// Not a step of the user: an answer of the model, a reminder that went off.
    pub fn answer(&mut self, id: i64, question: &str, answer: &str, cites: &[i64]) -> Result<()> {
        if let Some(mut i) = self
            .item(id)?
            .filter(|i| i.kind == Kind::Question && i.text == question)
        {
            i.answer = Some(answer.to_owned());
            i.cites = cites.to_vec();
            put_item(&self.db, &i)?;
        }
        Ok(())
    }

    /// Reminders whose time has come. Each is given out once.
    pub fn ring(&mut self, now: Moment) -> Result<Vec<Item>> {
        let mut out = self.items(
            "done IS NULL AND kind = 'reminder' AND date <= ?1 ORDER BY date",
            [now.date().to_string()],
        )?;
        out.retain(|i| i.fired.is_none() && i.rings().is_some_and(|at| at <= now));
        for i in &mut out {
            i.fired = Some(now);
            put_item(&self.db, i)?;
        }
        Ok(out)
    }

    pub fn unanswered(&self) -> Result<Option<Item>> {
        Ok(self
            .items("done IS NULL AND kind = 'question' ORDER BY id", [])?
            .into_iter()
            .find(|i| i.answer.is_none()))
    }

    /// Take the last step back, or do it again. Gives its label.
    pub fn undo(&mut self, again: bool) -> Result<Option<String>> {
        let tx = self.db.transaction()?;
        let (which, column) = if again {
            ("undone = 1 ORDER BY id", "after")
        } else {
            ("undone = 0 ORDER BY id DESC", "before")
        };
        let found: Option<(i64, String, String)> = tx
            .query_row(
                &format!("SELECT id, label, {column} FROM steps WHERE {which} LIMIT 1"),
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((id, label, rows)) = found else {
            return Ok(None);
        };
        let rows: Rows = serde_json::from_str(&rows)?;
        for (id, row) in rows.items {
            let now = get_item(&tx, id)?;
            let item = match (row, now) {
                (Some(mut old), Some(now)) => {
                    // What the app did meanwhile stays: a reminder does not ring twice, an answer is not lost.
                    if (old.date, old.time) == (now.date, now.time) {
                        old.fired = now.fired;
                    }
                    if old.text == now.text && old.kind == now.kind {
                        (old.answer, old.cites) = (now.answer, now.cites);
                    }
                    old
                }
                (Some(old), None) => old,
                (None, Some(now)) => Item { deleted: true, ..now },
                (None, None) => continue,
            };
            put_item(&tx, &item)?;
        }
        for (_, row) in rows.utterances {
            if let Some(mut u) = row {
                if u.state == UtteranceState::Waiting && !again {
                    // Otherwise it would be filed again at once.
                    u.state = UtteranceState::Held;
                    u.note = Some("You took the filing back".into());
                }
                put_utterance(&tx, &u)?;
            }
        }
        tx.execute("UPDATE steps SET undone = ?1 WHERE id = ?2", params![!again, id])?;
        tx.commit()?;
        Ok(Some(label))
    }

    pub fn page(&self, day: Date, made_from: &str) -> Result<Option<Page>> {
        let q =
            "SELECT journal, standup, journal_edited, standup_edited, plain, made, made_from FROM pages WHERE day = ?1";
        Ok(self
            .db
            .query_row(q, [day], |r| {
                Ok(Page {
                    day,
                    journal: r.get(0)?,
                    standup: r.get(1)?,
                    journal_edited: r.get(2)?,
                    standup_edited: r.get(3)?,
                    plain: r.get(4)?,
                    made: r.get(5)?,
                    stale: r.get::<_, String>(6)? != made_from,
                })
            })
            .optional()?)
    }

    /// Keeps what the user wrote, unless `over`.
    #[allow(clippy::too_many_arguments, reason = "they are the columns of the row")]
    pub fn save_page(
        &mut self,
        day: Date,
        journal: &str,
        standup: &str,
        plain: bool,
        made_from: &str,
        now: Moment,
        over: bool,
    ) -> Result<()> {
        self.db.execute(
            "INSERT INTO pages (day, journal, standup, plain, made, made_from) VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT (day) DO UPDATE SET
               journal = CASE WHEN journal_edited AND NOT ?7 THEN journal ELSE excluded.journal END,
               standup = CASE WHEN standup_edited AND NOT ?7 THEN standup ELSE excluded.standup END,
               journal_edited = journal_edited AND NOT ?7, standup_edited = standup_edited AND NOT ?7,
               plain = excluded.plain, made = excluded.made, made_from = excluded.made_from",
            params![day, journal, standup, plain, now, made_from, over],
        )?;
        Ok(())
    }

    pub fn edit_page(&mut self, day: Date, journal: Option<&str>, standup: Option<&str>, now: Moment) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO pages (day, journal, standup, plain, made, made_from) VALUES (?1, '', '', 0, ?2, '')",
            params![day, now],
        )?;
        self.db.execute(
            "UPDATE pages SET journal = ifnull(?2, journal), standup = ifnull(?3, standup),
             journal_edited = journal_edited OR ?2 IS NOT NULL, standup_edited = standup_edited OR ?3 IS NOT NULL WHERE day = ?1",
            params![day, journal.map(clean), standup.map(clean)],
        )?;
        Ok(())
    }

    /// Days with something in them, newest first.
    pub fn days(&self, limit: usize) -> Result<Vec<Date>> {
        let mut q = self.db.prepare_cached(
            "SELECT DISTINCT substr(created, 1, 10) AS day FROM items WHERE deleted = 0
             UNION SELECT day FROM pages ORDER BY day DESC LIMIT ?1",
        )?;
        let days = q
            .query_map([limit as i64], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(days.iter().filter_map(|d| when::date(d)).collect())
    }

    /// Remove for good what has been in the trash for long.
    pub fn empty_trash(&mut self, now: Moment) -> Result<()> {
        let before = now - Days::new(TRASH_DAYS);
        for table in ["items", "utterances"] {
            // The last row stays, so that its id is never used again.
            self.db.execute(
                &format!(
                    "DELETE FROM {table} WHERE deleted = 1 AND created < ?1 AND id < (SELECT max(id) FROM {table})"
                ),
                [before],
            )?;
        }
        Ok(())
    }
}
