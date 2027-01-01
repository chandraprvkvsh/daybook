//! Keeps, sorts, answers, writes and reminds. One thread works through what waits; when the server cannot be reached
//! everything stays as it is and is tried again later.

use crate::model::{Change, Item, Kind, Need, Page, Source, Utterance};
use crate::sort::{self, Context};
use crate::store::{Settings, Store};
use crate::voice::{self, Spoken};
use crate::when::{Date, Moment};
use crate::{Error, Fault, Model, Result, ask, page};
use chrono::Days;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// What the engine needs from outside. Tests give it stand-ins.
#[allow(clippy::type_complexity, reason = "each is used once, here")]
pub struct Hooks {
    /// The model, made anew for each use, so that changed settings count at once.
    pub model: Box<dyn Fn(&Settings) -> std::result::Result<Box<dyn Model>, Fault> + Send + Sync>,
    pub now: Box<dyn Fn() -> Moment + Send + Sync>,
    /// Something in the database changed.
    pub changed: Box<dyn Fn() + Send + Sync>,
    /// A reminder goes off.
    pub ring: Box<dyn Fn(&Item, bool) + Send + Sync>,
    /// Something was filed or answered: the utterance, its items, and what to say about it.
    pub filed: Box<dyn Fn(i64, &[Item], Spoken) + Send + Sync>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub waiting: i64,
    pub sorting: bool,
    /// Why the language model cannot be used now.
    pub server: Option<String>,
}

/// An item with what the page shows about it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    #[serde(flatten)]
    pub item: Item,
    pub need: Option<Need>,
    pub rings: Option<Moment>,
    pub said: Option<String>,
    pub source: Option<Source>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub now: Moment,
    pub open: Vec<Shown>,
    /// Marked to be looked at, of any kind.
    pub check: Vec<Shown>,
    /// Said today, newest first, with what became of it.
    pub today: Vec<Shown>,
    pub unsorted: Vec<Utterance>,
    pub done_today: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    pub day: Date,
    pub items: Vec<Shown>,
    pub page: Option<Page>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Work {
    Did,
    Nothing,
    /// The server cannot be used. Try later.
    Later,
}

#[derive(Default)]
struct State {
    status: Status,
    woken: bool,
    stop: bool,
    /// Questions the model gave no usable answer to. They are not tried again until the next start or a retry.
    given_up: HashSet<i64>,
    pages_tried: HashSet<Date>,
}

pub struct Engine {
    store: Mutex<Store>,
    state: Mutex<State>,
    wake: Condvar,
    hooks: Hooks,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn new(store: Store, hooks: Hooks) -> Arc<Self> {
        Arc::new(Self {
            store: Mutex::new(store),
            state: Mutex::default(),
            wake: Condvar::new(),
            hooks,
        })
    }

    /// Look something up or change it. Everything the page asks for goes through here.
    pub fn with<T>(&self, f: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        f(&mut lock(&self.store))
    }

    fn touched(&self) {
        (self.hooks.changed)();
        lock(&self.state).woken = true;
        self.wake.notify_all();
    }

    fn update<T>(&self, f: impl FnOnce(&mut Store, Moment) -> Result<T>) -> Result<T> {
        let out = f(&mut lock(&self.store), (self.hooks.now)())?;
        self.touched();
        Ok(out)
    }

    pub fn now(&self) -> Moment {
        (self.hooks.now)()
    }

    pub fn status(&self) -> Status {
        let mut status = lock(&self.state).status.clone();
        status.waiting = self.with(|s| s.waiting()).unwrap_or(0);
        status
    }

    /// Something was said or typed. It is safe when this returns.
    pub fn hear(&self, text: &str, source: Source, unsure: bool) -> Result<i64> {
        let (forced, text) = match source {
            Source::Typed => sort::prefix(text),
            Source::Voice => (None, text),
        };
        self.hear_as(text, source, unsure, forced)
    }

    pub fn hear_as(&self, text: &str, source: Source, unsure: bool, forced: Option<Kind>) -> Result<i64> {
        self.update(|s, now| {
            let u = s.hear(text, source, unsure, forced, now)?;
            // These need no model: they have no date.
            if let Some(kind @ (Kind::Note | Kind::Journal | Kind::Question)) = forced {
                s.file_by_hand(u.id, kind)?;
            }
            Ok(u.id)
        })
    }

    /// The form of a realtime model, for words it heard itself. A bad form is dropped and the words are sorted as usual.
    pub fn propose(&self, text: &str, form: Value) -> Result<i64> {
        let id = self.update(|s, now| {
            let u = s.hear(text, Source::Voice, false, None, now)?;
            let context = Context {
                open: s.open_tasks()?,
                ..Context::default()
            };
            if let Ok(items) = sort::check(form, &u.text, now, &context) {
                s.file(u.id, &items, now)?;
            }
            Ok(u.id)
        })?;
        Ok(id)
    }

    pub fn change(&self, id: i64, change: &Change) -> Result<()> {
        self.update(|s, now| s.change(id, change, now))
    }

    pub fn file_by_hand(&self, id: i64, kind: Kind) -> Result<()> {
        self.update(|s, _| s.file_by_hand(id, kind))
    }

    pub fn retry(&self, id: i64) -> Result<()> {
        self.update(|s, _| s.retry(id))
    }

    pub fn ask_again(&self, id: i64) {
        lock(&self.state).given_up.remove(&id);
        self.touched();
    }

    pub fn merge_back(&self, id: i64) -> Result<()> {
        self.update(|s, _| s.merge_back(id))
    }

    pub fn delete_item(&self, id: i64) -> Result<()> {
        self.update(|s, _| s.delete_item(id))
    }

    pub fn delete_utterance(&self, id: i64) -> Result<()> {
        self.update(|s, _| s.delete_utterance(id))
    }

    pub fn undo(&self, again: bool) -> Result<Option<String>> {
        self.update(|s, _| s.undo(again))
    }

    pub fn save_settings(&self, new: &Settings) -> Result<()> {
        self.update(|s, _| s.save_settings(new))
    }

    pub fn edit_page(&self, day: Date, journal: Option<&str>, standup: Option<&str>) -> Result<()> {
        self.update(|s, now| s.edit_page(day, journal, standup, now))
    }

    fn shown(store: &Store, items: Vec<Item>) -> Result<Vec<Shown>> {
        items
            .into_iter()
            .map(|item| {
                let u = item.utterance.map(|id| store.utterance(id)).transpose()?.flatten();
                Ok(Shown {
                    need: item.need(),
                    rings: item.rings(),
                    source: u.as_ref().map(|u| u.source),
                    said: u.map(|u| u.text),
                    item,
                })
            })
            .collect()
    }

    pub fn board(&self) -> Result<Board> {
        let now = self.now();
        let today = now.date();
        self.with(|s| {
            let mut day = s.between(today, today)?;
            let done_today = day.iter().filter(|i| i.done.is_some_and(|d| d.date() == today)).count() as i64;
            day.retain(|i| i.created.date() == today);
            day.reverse();
            Ok(Board {
                now,
                open: Self::shown(s, s.open_items()?)?,
                check: Self::shown(s, s.doubted()?)?,
                today: Self::shown(s, day)?,
                unsorted: s.unsorted()?,
                done_today,
            })
        })
    }

    pub fn list(&self, kind: Option<Kind>, search: &str) -> Result<Vec<Shown>> {
        self.with(|s| {
            let found = if search.trim().is_empty() {
                s.list(kind, 500)?
            } else {
                let mut found = s.search(search, true, 300)?;
                found.retain(|i| kind.is_none_or(|k| i.kind == k));
                found
            };
            Self::shown(s, found)
        })
    }

    pub fn day(&self, day: Date) -> Result<Day> {
        self.with(|s| {
            let stamp = page::material(s, day)?.stamp();
            Ok(Day {
                day,
                items: Self::shown(s, s.between(day, day)?)?,
                page: s.page(day, &stamp)?,
            })
        })
    }

    fn model(&self) -> std::result::Result<Box<dyn Model>, Fault> {
        let settings = self.with(|s| s.settings()).unwrap_or_default();
        (self.hooks.model)(&settings)
    }

    /// Write the page of a day now. Without the server it becomes a plain list. `over` also replaces what the user wrote.
    pub fn write_page(&self, day: Date, over: bool) -> Result<Day> {
        let material = self.with(|s| page::material(s, day))?;
        if material.is_empty() {
            return crate::refused("nothing was said or done on that day");
        }
        let written = match self.model().and_then(|m| page::write(&*m, &material)) {
            Ok(w) => w,
            Err(e) => {
                self.server(Some(&e));
                material.plain()
            }
        };
        self.update(|s, now| {
            s.save_page(
                day,
                &written.journal,
                &written.standup,
                written.plain,
                &material.stamp(),
                now,
                over,
            )
        })?;
        self.day(day)
    }

    fn server(&self, fault: Option<&Fault>) {
        let text = match fault {
            Some(Fault::Unavailable(_) | Fault::Settings(_)) => fault.map(ToString::to_string),
            _ => None,
        };
        let mut state = lock(&self.state);
        if state.status.server != text {
            state.status.server = text;
            drop(state);
            (self.hooks.changed)();
        }
    }

    /// Do the next thing that waits. The database is not locked while the model works.
    pub fn work(&self) -> Result<Work> {
        if let Some(u) = self.with(|s| s.next_waiting())? {
            return self.sort_one(&u);
        }
        let given_up = lock(&self.state).given_up.clone();
        let question = self.with(|s| s.unanswered())?.filter(|q| !given_up.contains(&q.id));
        if let Some(q) = question {
            return self.answer_one(&q);
        }
        self.write_yesterday()
    }

    fn sort_one(&self, u: &Utterance) -> Result<Work> {
        lock(&self.state).status.sorting = true;
        (self.hooks.changed)();
        let context = self.with(|s| {
            Ok(Context {
                open: s.open_tasks()?,
                corrections: s.corrections()?,
                forced: u.forced,
            })
        })?;
        let sorted = self.model().and_then(|m| sort::sort(&*m, &u.text, u.created, &context));
        lock(&self.state).status.sorting = false;
        self.server(sorted.as_ref().err());
        match sorted {
            Ok(proposals) => {
                let filed = self.update(|s, now| s.file(u.id, &proposals, now))?;
                if let Some(items) = filed {
                    // The answer is what is worth saying about a question.
                    if !matches!(&items[..], [only] if only.kind == Kind::Question) {
                        let told: Vec<Item> = items.iter().filter(|i| i.kind != Kind::Question).cloned().collect();
                        let told = if told.is_empty() { &items } else { &told };
                        (self.hooks.filed)(u.id, &items, voice::confirmation(&u.text, told, self.now()));
                    } else {
                        (self.hooks.filed)(u.id, &items, voice::aloud(""));
                    }
                }
                Ok(Work::Did)
            }
            Err(Fault::Unavailable(_) | Fault::Settings(_)) => {
                (self.hooks.changed)();
                Ok(Work::Later)
            }
            Err(e) => {
                self.update(|s, _| s.hold(u.id, &e.to_string()))?;
                Ok(Work::Did)
            }
        }
    }

    fn answer_one(&self, q: &Item) -> Result<Work> {
        let now = self.now();
        let items = self.with(|s| ask::sources(s, q, now))?;
        let answered = self.model().and_then(|m| ask::answer(&*m, &q.text, &items, now));
        self.server(answered.as_ref().err());
        match answered {
            Ok(a) => {
                self.update(|s, _| s.answer(q.id, &q.text, &a.text, &a.cites))?;
                if let Some(item) = self.with(|s| s.item(q.id))? {
                    (self.hooks.filed)(q.utterance.unwrap_or(0), &[item], voice::aloud(&a.text));
                }
                Ok(Work::Did)
            }
            Err(Fault::Unavailable(_) | Fault::Settings(_)) => Ok(Work::Later),
            Err(_) => {
                lock(&self.state).given_up.insert(q.id);
                (self.hooks.changed)();
                Ok(Work::Did)
            }
        }
    }

    /// The page of the last day that is over and had something in it, once per start.
    fn write_yesterday(&self) -> Result<Work> {
        let today = self.now().date();
        let Some(day) = self
            .with(|s| s.days(5))?
            .into_iter()
            .find(|d| *d < today && *d >= today - Days::new(7))
        else {
            return Ok(Work::Nothing);
        };
        if !lock(&self.state).pages_tried.insert(day) || self.day(day)?.page.is_some_and(|p| !p.plain) {
            return Ok(Work::Nothing);
        }
        match self.write_page(day, false) {
            Ok(_) => Ok(Work::Did),
            Err(Error::Refused(_)) => Ok(Work::Nothing),
            Err(e) => Err(e),
        }
    }

    /// Let reminders go off that are due. `late` tells that it should have been earlier, because the app was closed.
    pub fn ring(&self) -> Result<usize> {
        let now = self.now();
        let due = self.with(|s| s.ring(now))?;
        for item in &due {
            let late = item.rings().is_some_and(|at| now - at > chrono::Duration::minutes(5));
            (self.hooks.ring)(item, late);
        }
        if !due.is_empty() {
            (self.hooks.changed)();
        }
        Ok(due.len())
    }

    /// Start the two threads. They end with [`Engine::stop`].
    pub fn run(self: &Arc<Self>) -> Vec<std::thread::JoinHandle<()>> {
        let (worker, clock) = (self.clone(), self.clone());
        vec![
            std::thread::spawn(move || worker.work_loop()),
            std::thread::spawn(move || {
                while !clock.rest(Duration::from_secs(5), false) {
                    if let Err(e) = clock.ring() {
                        eprintln!("warning: reminders: {e}");
                    }
                }
            }),
        ]
    }

    fn work_loop(&self) {
        const LONGEST: Duration = Duration::from_secs(300);
        let mut pause = Duration::from_secs(5);
        loop {
            let wait = match self.work() {
                Ok(Work::Did) => {
                    pause = Duration::from_secs(5);
                    Duration::ZERO
                }
                Ok(Work::Nothing) => LONGEST,
                Ok(Work::Later) => {
                    pause = (pause * 2).min(LONGEST);
                    pause
                }
                Err(e) => {
                    eprintln!("warning: {e}");
                    LONGEST
                }
            };
            if self.rest(wait, true) {
                return;
            }
        }
    }

    /// Wait, or until something new comes in. True when the app ends.
    fn rest(&self, wait: Duration, wakes: bool) -> bool {
        let until = Instant::now() + wait;
        let mut state = lock(&self.state);
        loop {
            if state.stop {
                return true;
            }
            if wakes && std::mem::take(&mut state.woken) {
                return false;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            state = self.wake.wait_timeout(state, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    pub fn stop(&self) {
        lock(&self.state).stop = true;
        self.wake.notify_all();
    }
}
