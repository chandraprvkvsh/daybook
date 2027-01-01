//! What the page can ask for.

use crate::talk::{Shown as TalkShown, Wish};
use crate::{App, places};
use daybook_core::when::{self, Date};
use daybook_core::{
    Board, Change, Client, Day, Error, Form, Kind, Model, Settings, Shown, Source, Status, load_server,
};
use serde::Serialize;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use tauri::ipc::Invoke;
use tauri::{AppHandle, Emitter, State, Wry};
use tauri_plugin_dialog::DialogExt;

#[derive(Debug, Serialize)]
pub struct Fail {
    /// `refused` is for the user to put right, `server` is the language model, `other` is a fault.
    kind: &'static str,
    message: String,
}

impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        let kind = match e {
            Error::Refused(_) => "refused",
            Error::Server(_) => "server",
            _ => "other",
        };
        Self {
            kind,
            message: e.to_string(),
        }
    }
}

type Answer<T> = Result<T, Fail>;
type Here<'a> = State<'a, App>;

fn refused(why: &str) -> Fail {
    Fail {
        kind: "refused",
        message: why.into(),
    }
}

fn date(s: &str) -> Answer<Date> {
    when::date(s).ok_or_else(|| refused("that is not a date"))
}

#[tauri::command(async)]
fn status(app: Here<'_>) -> Status {
    app.engine.status()
}

#[tauri::command(async)]
fn board(app: Here<'_>) -> Answer<Board> {
    Ok(app.engine.board()?)
}

#[tauri::command(async)]
fn list(app: Here<'_>, kind: Option<Kind>, search: String) -> Answer<Vec<Shown>> {
    Ok(app.engine.list(kind, &search)?)
}

#[tauri::command(async)]
fn day(app: Here<'_>, day: String) -> Answer<Day> {
    Ok(app.engine.day(date(&day)?)?)
}

#[tauri::command(async)]
fn days(app: Here<'_>) -> Answer<Vec<Date>> {
    Ok(app.engine.with(|s| s.days(400))?)
}

#[tauri::command(async)]
fn hear(app: Here<'_>, text: String, kind: Option<Kind>) -> Answer<i64> {
    Ok(match kind {
        Some(k) => app.engine.hear_as(&text, Source::Typed, false, Some(k))?,
        None => app.engine.hear(&text, Source::Typed, false)?,
    })
}

#[tauri::command(async)]
fn change(app: Here<'_>, id: i64, change: Change) -> Answer<()> {
    Ok(app.engine.change(id, &change)?)
}

#[tauri::command(async)]
fn remove(app: Here<'_>, id: i64) -> Answer<()> {
    Ok(app.engine.delete_item(id)?)
}

#[tauri::command(async)]
fn remove_utterance(app: Here<'_>, id: i64) -> Answer<()> {
    Ok(app.engine.delete_utterance(id)?)
}

#[tauri::command(async)]
fn file(app: Here<'_>, id: i64, kind: Kind) -> Answer<()> {
    Ok(app.engine.file_by_hand(id, kind)?)
}

#[tauri::command(async)]
fn retry(app: Here<'_>, id: i64) -> Answer<()> {
    Ok(app.engine.retry(id)?)
}

#[tauri::command(async)]
fn ask_again(app: Here<'_>, id: i64) {
    app.engine.ask_again(id);
}

#[tauri::command(async)]
fn merge_back(app: Here<'_>, id: i64) -> Answer<()> {
    Ok(app.engine.merge_back(id)?)
}

#[tauri::command(async)]
fn undo(app: Here<'_>, again: bool) -> Answer<Option<String>> {
    Ok(app.engine.undo(again)?)
}

#[tauri::command(async)]
fn write_page(app: Here<'_>, day: String, over: bool) -> Answer<Day> {
    Ok(app.engine.write_page(date(&day)?, over)?)
}

#[tauri::command(async)]
fn edit_page(app: Here<'_>, day: String, journal: Option<String>, standup: Option<String>) -> Answer<()> {
    Ok(app
        .engine
        .edit_page(date(&day)?, journal.as_deref(), standup.as_deref())?)
}

#[tauri::command(async)]
fn talk(app: Here<'_>, wish: Wish) {
    app.talk.wish(wish);
}

#[tauri::command(async)]
fn talk_state(app: Here<'_>) -> TalkShown {
    app.talk.shown()
}

/// The settings as the page sees them: whether a file is chosen, but not where the server is.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsShown {
    #[serde(flatten)]
    settings: Settings,
    folder: String,
    version: &'static str,
    voices: Vec<&'static str>,
}

#[tauri::command(async)]
fn settings(app: Here<'_>) -> Answer<SettingsShown> {
    Ok(SettingsShown {
        settings: app.engine.with(|s| s.settings())?,
        folder: places::data().unwrap_or_default().display().to_string(),
        version: env!("CARGO_PKG_VERSION"),
        voices: vec![
            "af_heart",
            "af_bella",
            "af_nicole",
            "am_michael",
            "am_fenrir",
            "bf_emma",
            "hf_alpha",
            "hf_beta",
            "hm_omega",
            "hm_psi",
        ],
    })
}

#[tauri::command(async)]
fn save_settings(app: Here<'_>, settings: Settings) -> Answer<()> {
    let old = app.engine.with(|s| s.settings())?;
    // A file is chosen with the dialog of the desktop, never by the page.
    let mut new = settings;
    new.server.env_file = old.server.env_file;
    Ok(app.engine.save_settings(&new)?)
}

#[tauri::command]
async fn choose_env_file(handle: AppHandle, app: Here<'_>) -> Answer<bool> {
    let (tx, rx) = std::sync::mpsc::channel();
    handle
        .dialog()
        .file()
        .set_title("Settings of the language model server")
        .pick_file(move |f| {
            let _ = tx.send(f);
        });
    let Some(file) = rx.recv().ok().flatten().and_then(|f| f.into_path().ok()) else {
        return Ok(false);
    };
    let mut s = app.engine.with(|s| s.settings())?;
    s.server.env_file = Some(file);
    load_server(&s.server, &places::opencode()).map_err(Error::from)?;
    app.engine.save_settings(&s)?;
    Ok(true)
}

#[tauri::command(async)]
fn forget_env_file(app: Here<'_>) -> Answer<()> {
    let mut s = app.engine.with(|s| s.settings())?;
    s.server.env_file = None;
    Ok(app.engine.save_settings(&s)?)
}

/// Ask the server for something small. Gives the milliseconds it took.
#[tauri::command(async)]
fn check_server(app: Here<'_>) -> Answer<u64> {
    let s = app.engine.with(|s| s.settings())?;
    let begin = std::time::Instant::now();
    let schema = serde_json::json!({"type": "object", "properties": {"ok": {"type": "boolean"}}, "required": ["ok"], "additionalProperties": false});
    let form = Form {
        name: "check",
        system: "Fill in the form: ok is true.",
        user: "ok?",
        schema,
        max_tokens: 50,
    };
    load_server(&s.server, &places::opencode())
        .and_then(|c| Client::new(&c))
        .and_then(|c| c.fill(&form))
        .map_err(Error::from)?;
    Ok(begin.elapsed().as_millis() as u64)
}

/// A download that the user asked for.
#[derive(Default)]
pub struct Install(Mutex<Progress>);

#[derive(Default, Clone, Serialize)]
struct Progress {
    running: bool,
    line: String,
    error: Option<String>,
}

#[derive(Serialize)]
struct Models {
    speech: bool,
    voice: bool,
    install: Progress,
}

#[tauri::command(async)]
fn models(app: Here<'_>) -> Models {
    Models {
        speech: places::speech_model().exists(),
        voice: places::voice_is_here(),
        install: app.install.0.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    }
}

impl Install {
    fn change(&self, f: impl FnOnce(&mut Progress)) {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()));
    }

    /// Only one at a time: two would write to the same files. Looked up and marked in one go.
    fn begin(&self) -> bool {
        let mut p = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if p.running {
            return false;
        }
        *p = Progress {
            running: true,
            line: "Downloading…".into(),
            error: None,
        };
        true
    }
}

/// Fetch the voice, or the speech model. Our own program does it; the page can only say which of the two.
#[tauri::command(async)]
fn install(handle: AppHandle, app: Here<'_>, speech: bool) -> Answer<()> {
    let install = app.install.clone();
    let set = move |f: &dyn Fn(&mut Progress)| {
        install.change(f);
        let _ = handle.emit("changed", ());
    };
    if !app.install.begin() {
        return Err(refused("a download is already running"));
    }
    let mut child = Command::new(places::voice_program())
        .arg(if speech { "pull-speech" } else { "pull" })
        .arg(places::models())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| {
            app.install.change(|p| *p = Progress::default());
            refused("the program daybook-voice is missing next to the app")
        })?;
    set(&|_| {});
    let out = child.stdout.take();
    std::thread::spawn(move || {
        for line in out
            .into_iter()
            .flat_map(|o| BufReader::new(o).lines())
            .map_while(Result::ok)
        {
            set(&|p| p.line.clone_from(&line));
        }
        let fine = child.wait().is_ok_and(|s| s.success());
        set(&|p| {
            p.running = false;
            p.error = (!fine).then(|| "The download failed. Nothing was installed; try again.".into());
        });
    });
    Ok(())
}

pub fn handler() -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        ask_again,
        board,
        change,
        check_server,
        choose_env_file,
        day,
        days,
        edit_page,
        file,
        forget_env_file,
        hear,
        install,
        list,
        merge_back,
        models,
        remove,
        remove_utterance,
        retry,
        save_settings,
        settings,
        status,
        talk,
        talk_state,
        undo,
        write_page
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_download_waits_for_the_first() {
        let install = Install::default();
        assert!(install.begin());
        assert!(!install.begin());
        install.change(|p| p.running = false);
        assert!(install.begin());
    }
}
