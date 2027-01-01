//! The tray and the notifications.

use crate::App;
use daybook_core::{Change, Item, when};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, Wry};

struct Tray(#[allow(dead_code, reason = "it is shown as long as it lives")] TrayIcon<Wry>);

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Whether the user can get back to a hidden window. The icon can be made without an error on a desktop that shows none,
/// such as GNOME without an extension.
pub fn has_tray(app: &AppHandle) -> bool {
    app.try_state::<Tray>().is_some() && tray_is_shown()
}

#[cfg(target_os = "linux")]
fn tray_is_shown() -> bool {
    let ask = async {
        let bus = zbus::connection::Builder::session()
            .method_timeout(std::time::Duration::from_secs(1))
            .build()
            .await?;
        let name = "org.kde.StatusNotifierWatcher".try_into()?;
        zbus::Result::Ok(zbus::fdo::DBusProxy::new(&bus).await?.name_has_owner(name).await?)
    };
    zbus::block_on(ask).unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn tray_is_shown() -> bool {
    true
}

pub fn start(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = notify_rust::set_application(&app.config().identifier);
    match tray(app) {
        Ok(tray) => {
            app.manage(Tray(tray));
        }
        // Closing the window then ends the app.
        Err(e) => eprintln!("warning: no tray icon: {e}"),
    }
}

fn tray(app: &AppHandle) -> tauri::Result<TrayIcon<Wry>> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("show", "Open Daybook")?,
            &item("talk", "Start or stop speaking")?,
            &item("quit", "Quit (reminders stop)")?,
        ],
    )?;
    let mut tray = TrayIconBuilder::with_id("daybook")
        .menu(&menu)
        .tooltip("Daybook")
        .on_menu_event(|app, e| match e.id().as_ref() {
            "show" => show(app),
            "talk" => app.state::<App>().talk.toggle(),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)
}

/// Tell about a reminder. It can be done or put off from the notification, where the desktop has buttons.
pub fn ring(app: &AppHandle, item: &Item, late: bool) {
    let (app, id, text) = (app.clone(), item.id, item.text.clone());
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        // Some desktops read markup in the body, so the words go through as text.
        let safe = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        n.appname("Daybook")
            .summary(if late {
                "Reminder, late: Daybook was closed"
            } else {
                "Reminder"
            })
            .body(&safe);
        #[cfg(target_os = "linux")]
        {
            n.action("default", "Open")
                .action("done", "Done")
                .action("later", "In 10 minutes")
                .timeout(0);
            match n.show() {
                Ok(shown) => shown.wait_for_action(|what| act(&app, id, what)),
                Err(e) => eprintln!("warning: a notification could not be shown: {e}"),
            }
        }
        #[cfg(not(target_os = "linux"))]
        if let Err(e) = n.show() {
            eprintln!("warning: a notification could not be shown: {e}");
        }
        let _ = (&app, id);
    });
}

#[cfg(target_os = "linux")]
fn act(app: &AppHandle, id: i64, what: &str) {
    let engine = &app.state::<App>().engine;
    let change = match what {
        "done" => Change {
            done: Some(true),
            ..Change::default()
        },
        "later" => {
            let at = when::now() + std::time::Duration::from_secs(600);
            Change {
                date: Some(at.format("%Y-%m-%d").to_string()),
                time: Some(at.format("%H:%M").to_string()),
                ..Change::default()
            }
        }
        "default" => {
            show(app);
            let _ = app.emit("go", "/reminders");
            return;
        }
        _ => return,
    };
    if let Err(e) = engine.change(id, &change) {
        eprintln!("warning: {e}");
    }
}
