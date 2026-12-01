mod audio_engine;
mod commands;
mod volume_sync;

use audio_engine::AudioEngineState;
use tauri::{
    menu::{MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, RunEvent, WindowEvent,
};

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .manage(AudioEngineState::new())
        .setup(|app| {
            let show_item =
                MenuItem::with_id(app, "show", "Afficher DualAudio", true, None::<&str>)?;
            let stop_item =
                MenuItem::with_id(app, "stop", "Arrêter le routage", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;

            let tray_menu = MenuBuilder::new(app)
                .item(&show_item)
                .item(&stop_item)
                .separator()
                .item(&quit_item)
                .build()?;

            let mut tray_builder = TrayIconBuilder::with_id("dualaudio-tray")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .tooltip("DualAudio — Sortie Windows + Miroir");

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            let _tray = tray_builder
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main_window(app),
                    "stop" => {
                        let status = {
                            let state = app.state::<AudioEngineState>();
                            let res = match state.0.lock() {
                                Ok(mut engine) => Some(engine.stop()),
                                Err(_) => None,
                            };
                            res
                        };
                        if let Some(status) = status {
                            let _ = app.emit("routing-state-changed", status);
                        }
                    }
                    "quit" => {
                        if let Ok(mut engine) = app.state::<AudioEngineState>().0.lock() {
                            engine.stop();
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    // Minimize to tray on close so mirror audio keeps playing.
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_output_devices,
            commands::start_routing,
            commands::stop_routing,
            commands::set_primary_device,
            commands::set_mirror_device,
            commands::set_channel_volume,
            commands::set_channel_mute,
            commands::set_channel_delay,
            commands::set_link_volumes,
            commands::get_primary_volume,
            commands::get_audio_levels,
            commands::get_routing_status,
        ])
        .build(tauri::generate_context!())
        .expect("Erreur lors de l'initialisation de DualAudio");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Ok(mut engine) = app_handle.state::<AudioEngineState>().0.lock() {
                engine.stop();
            }
        }
    });
}
