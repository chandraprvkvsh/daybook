//! The desktop app. The page (app/ui) shows and asks; `daybook-core` decides. The page can call the commands in
//! `commands.rs` and nothing else: it cannot run programs, open files or addresses, or reach the network.

mod commands;
#[cfg(feature = "shots")]
mod demo;
mod desk;
#[cfg(test)]
mod names;
mod places;
#[cfg(feature = "shots")]
mod shots;
mod talk;

use daybook_core::{Client, Engine, Hooks, Store, load_server, when};
use std::sync::Arc;
use tauri::utils::config::Csp;
use tauri::{Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub struct App {
    pub engine: Arc<Engine>,
    pub talk: talk::Talk,
    pub install: Arc<commands::Install>,
}

type Failure = Box<dyn std::error::Error>;

/// Only our own page: no inline script or style, and nothing from the network.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; \
    connect-src ipc: http://ipc.localhost; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'";

fn main() -> Result<(), Failure> {
    #[cfg(feature = "shots")]
    if let Some(root) = std::env::args_os().skip_while(|a| a != "--demo").nth(1) {
        return demo::make(root.as_ref());
    }
    let mut context = tauri::generate_context!();
    context.config_mut().app.security.csp = Some(Csp::Policy(POLICY.into()));
    let app = tauri::Builder::default()
        // First, so that a second start only brings this window to the front. `daybook --talk` begins or ends speaking,
        // for a shortcut of the desktop.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if args.iter().any(|a| a == "--talk") {
                app.state::<App>().talk.toggle();
            } else {
                desk::show(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(commands::handler())
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(start(&handle)?);
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("Daybook")
                .inner_size(1120.0, 760.0)
                .min_inner_size(480.0, 480.0)
                .disable_drag_drop_handler()
                .on_navigation(|url| {
                    // tauri://localhost, and http(s)://tauri.localhost on other systems.
                    url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost")
                })
                .build()?;
            desk::start(app.handle());
            #[cfg(feature = "shots")]
            shots::start(app.handle());
            // The first press of the shortcut may also be what starts the app.
            if std::env::args().any(|a| a == "--talk") {
                app.state::<App>().talk.toggle();
            }
            Ok(())
        })
        .build(context)?;
    app.run(|app, event| match event {
        RunEvent::WindowEvent {
            event: WindowEvent::CloseRequested { api, .. },
            ..
        } if desk::has_tray(app) => {
            // Reminders still go off.
            api.prevent_close();
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => desk::show(app),
        RunEvent::Exit => {
            let app = app.state::<App>();
            app.engine.stop();
            app.talk.end();
        }
        _ => {}
    });
    Ok(())
}

fn start(app: &tauri::AppHandle) -> Result<App, Failure> {
    let mut store = Store::open(&places::data()?)?;
    store.empty_trash(when::now())?;
    let opencode = places::opencode();
    let (changed, ring, filed) = (app.clone(), app.clone(), app.clone());
    let engine = Engine::new(
        store,
        Hooks {
            model: Box::new(move |s| Ok(Box::new(Client::new(&load_server(&s.server, &opencode)?)?))),
            now: Box::new(when::now),
            changed: Box::new(move || {
                let _ = changed.emit("changed", ());
            }),
            ring: Box::new(move |item, late| desk::ring(&ring, item, late)),
            filed: Box::new(move |utterance, items, spoken| {
                let ids: Vec<i64> = items.iter().map(|i| i.id).collect();
                let _ = filed.emit("filed", (utterance, ids));
                if let Some(app) = filed.try_state::<App>() {
                    app.talk.filed(utterance, spoken);
                }
            }),
        },
    );
    let talk = talk::Talk::start(
        engine.clone(),
        Arc::new({
            let app = app.clone();
            move |state| {
                let _ = app.emit("talk", state);
            }
        }),
    )?;
    engine.run();
    Ok(App {
        engine,
        talk,
        install: Arc::default(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_policy_allows_no_inline_code_and_no_other_place() {
        assert!(!super::POLICY.contains("unsafe") && !super::POLICY.contains('*'));
    }

    /// A command without a permission would fail only when it is used.
    #[test]
    fn every_command_has_a_permission_and_nothing_else_has() {
        let capability: serde_json::Value = serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        let mut have: Vec<&str> = capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p.as_str())
            .collect();
        let mut want: Vec<String> = super::names::COMMANDS
            .iter()
            .map(|c| format!("allow-{}", c.replace('_', "-")))
            .collect();
        want.extend(["core:event:allow-listen", "core:event:allow-unlisten"].map(String::from));
        have.sort_unstable();
        want.sort();
        assert_eq!(have, want);
    }
}
