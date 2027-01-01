//! Pictures of the page as WebKitGTK draws it, for tests/shots.py and tests/talk.py. It sees only this app's own page, never the screen.
//! Not part of a normal build.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Listener, Manager};
use webkit2gtk::gio::Cancellable;
use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};

#[derive(Deserialize)]
struct Step {
    name: String,
    /// JavaScript to run first.
    #[serde(default)]
    run: String,
    /// An event to send, as the app would.
    event: Option<(String, serde_json::Value)>,
    #[serde(default)]
    wait_ms: u64,
    size: Option<(f64, f64)>,
}

/// `DAYBOOK_SHOTS`: a directory with `steps.json`. Takes the pictures and ends the app.
pub fn start(app: &AppHandle) {
    let Some(dir) = std::env::var_os("DAYBOOK_SHOTS").map(PathBuf::from) else {
        return;
    };
    // For tests/talk.py, which speaks when it is asked to.
    app.listen_any("talk", |e| eprintln!("talk: {}", e.payload()));
    let app = app.clone();
    std::thread::spawn(move || {
        let steps = std::fs::read(dir.join("steps.json")).expect("steps.json");
        let steps: Vec<Step> = serde_json::from_slice(&steps).expect("steps.json");
        std::thread::sleep(Duration::from_secs(4));
        for step in steps {
            take(&app, &dir, &step);
        }
        app.exit(0);
    });
}

fn take(app: &AppHandle, dir: &Path, step: &Step) {
    let window = app.get_webview_window("main").expect("the window");
    if let Some((w, h)) = step.size {
        let _ = window.unmaximize();
        std::thread::sleep(Duration::from_millis(400));
        let _ = window.set_size(tauri::LogicalSize::new(w, h));
        std::thread::sleep(Duration::from_millis(400));
    }
    if !step.run.is_empty() {
        window.eval(&step.run).expect("the page runs scripts");
    }
    if let Some((name, value)) = &step.event {
        app.emit(name, value).expect("events work");
    }
    std::thread::sleep(Duration::from_millis(step.wait_ms.max(500)));
    // What a step found out is in the title.
    let title = window.with_webview(|view| {
        if let Some(title) = view.inner().title().filter(|t| t.as_str() != "Daybook") {
            eprintln!("page: {title}");
        }
    });
    title.expect("the window is there");
    if step.name.is_empty() {
        return;
    }
    let path = dir.join(format!("{}.png", step.name));
    let (done, wait) = channel();
    let asked = window.with_webview(move |view| {
        view.inner().snapshot(
            SnapshotRegion::Visible,
            SnapshotOptions::NONE,
            None::<&Cancellable>,
            move |picture| {
                let saved = picture.map_err(|e| e.to_string()).and_then(|surface| {
                    let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
                    surface.write_to_png(&mut file).map_err(|e| e.to_string())
                });
                let _ = done.send(saved);
            },
        );
    });
    asked.expect("the window is there");
    match wait.recv_timeout(Duration::from_secs(20)) {
        Ok(Ok(())) => {}
        other => eprintln!("page: {}: {other:?}", step.name),
    }
}
