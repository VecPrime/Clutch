mod bench;
mod commands;
mod daemon;
mod games;
mod hotkeys;
mod platform;

use std::sync::{mpsc, Arc};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, WebviewWindowBuilder, WindowEvent};

use daemon::{Daemon, Msg};

/// Builds the window afresh, or brings it forward. The WebView only exists while it is open.
pub(crate) fn show(app: &AppHandle) {
    let app = app.clone();
    // Creating a window from inside an event handler deadlocks on Windows.
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let Some(config) = app.config().app.windows.first().cloned() else { return };
        match WebviewWindowBuilder::from_config(&app, &config).and_then(|b| b.build()) {
            Ok(window) => {
                // If the interface never reports ready, show it anyway.
                std::thread::sleep(Duration::from_secs(3));
                let _ = window.show();
            }
            Err(e) => eprintln!("window: {e}"),
        }
    });
}

/// Stops the recorder and waits, so FFmpeg is never left running.
pub(crate) fn shut_down(daemon: &Daemon) {
    let (tx, rx) = mpsc::channel();
    daemon.send(Msg::Quit(tx));
    let _ = rx.recv_timeout(Duration::from_secs(8));
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(app, &[
        &item("open", "Open Clutch")?,
        &PredefinedMenuItem::separator(app)?,
        &item("short", "Save short replay")?,
        &item("long", "Save long replay")?,
        &item("record", "Start or stop recording")?,
        &item("pause", "Pause or resume")?,
        &PredefinedMenuItem::separator(app)?,
        &item("quit", "Quit")?,
    ])?;
    let mut builder = TrayIconBuilder::with_id("tray")
        .tooltip("Clutch")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| {
            let daemon = app.state::<Arc<Daemon>>();
            match event.id().as_ref() {
                "open" => show(app),
                "quit" => {
                    shut_down(&daemon);
                    app.exit(0);
                }
                name => commands::action(daemon, name.to_string()),
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .invoke_handler(tauri::generate_handler![
            commands::boot, commands::ready, commands::save_settings, commands::set_autostart, commands::listen_hotkeys, commands::action,
            commands::microphones, commands::running_apps, commands::list_clips, commands::card_picture,
            commands::open_clip, commands::set_starred, commands::delete_clip, commands::reveal,
            commands::export_clip, commands::rename_clip, commands::copy_clip, commands::filmstrip, commands::mic_meter,
            commands::test_clip, commands::connect_game, commands::take_recap, commands::montage, commands::start_benchmark, commands::last_benchmark, commands::check_update, commands::install_update,
        ])
        .setup(|app| {
            let handle = app.handle();
            let daemon = daemon::start(handle)?;
            let settings = daemon.settings.lock().unwrap().clone();
            let scope = app.asset_protocol_scope();
            let _ = scope.allow_directory(&settings.folder, true);
            let _ = scope.allow_directory(daemon.data.join("cache"), true);
            app.manage(daemon);
            hotkeys::register(handle, &settings);
            tray(handle)?;
            // Started with Windows: stay in the tray and never load the WebView.
            if !std::env::args().any(|a| a == "--hidden") {
                show(handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Minimising tears the window down too; closing already does.
            if matches!(event, WindowEvent::Resized(_)) && window.is_minimized().unwrap_or(false) {
                let _ = window.destroy();
            }
            if matches!(event, WindowEvent::Destroyed) {
                commands::stop_meter();
                // The window may have closed while a hotkey box was listening.
                let app = window.app_handle();
                let saved = app.state::<Arc<Daemon>>().settings.lock().unwrap().clone();
                hotkeys::register(app, &saved);
            }
        })
        .build(tauri::generate_context!())
        .expect("Clutch could not start")
        .run(|_, event| {
            // Losing the last window is not a reason to quit.
            if let RunEvent::ExitRequested { code: None, api, .. } = event {
                api.prevent_exit();
            }
        });
}
