mod config;
mod overlay;
mod state;
mod tray;

#[cfg(windows)]
mod hook_windows;
#[cfg(windows)]
mod win_util;

#[cfg(not(windows))]
mod hotkey_fallback;
#[cfg(target_os = "macos")]
mod foreground_mac;

use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_window_state::StateFlags;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsPayload {
    config: config::Config,
    defaults: config::Config,
    interact: bool,
    paused: bool,
    platform: &'static str,
    is_dev: bool,
}

#[tauri::command]
fn get_settings(state: State<'_, state::AppState>) -> SettingsPayload {
    let platform = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    SettingsPayload {
        config: state.config(),
        defaults: config::Config::default(),
        interact: state::INTERACT.load(Ordering::Relaxed),
        paused: state::PAUSED.load(Ordering::Relaxed),
        platform,
        is_dev: cfg!(debug_assertions),
    }
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    config: config::Config,
    interact: Option<bool>,
    paused: Option<bool>,
) -> Result<config::Config, String> {
    let saved = overlay::apply_config(&app, config)?;
    if let Some(p) = paused {
        state::PAUSED.store(p, Ordering::Relaxed);
    }
    if let Some(mode) = interact {
        overlay::set_interact(&app, mode);
    }
    Ok(saved)
}

#[tauri::command]
fn preview_opacity(app: AppHandle, opacity: f64) {
    overlay::preview_opacity(&app, opacity);
}

#[tauri::command]
fn set_settings_open(app: AppHandle, open: bool) {
    state::SETTINGS_OPEN.store(open, Ordering::Relaxed);
    #[cfg(not(windows))]
    if open {
        hotkey_fallback::set_game_keys_active(&app, false);
    }
    #[cfg(windows)]
    let _ = app;
}

/// Only position / size are persisted — never visibility or decorations
/// (the overlay must start hidden and in interact mode).
pub(crate) fn window_state_flags() -> StateFlags {
    StateFlags::POSITION | StateFlags::SIZE
}

pub fn run() {
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default()
        // Must be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            overlay::show(app);
        }))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(window_state_flags())
                .build(),
        )
        .plugin(tauri_plugin_opener::init());

    #[cfg(not(windows))]
    {
        builder = builder.plugin(hotkey_fallback::plugin());
    }

    let app = builder
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            preview_opacity,
            set_settings_open
        ])
        .setup(|app| {
            // Tray-only app on macOS: no Dock icon.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let cfg = config::load(&handle);
            app.manage(state::AppState::new(cfg.clone()));

            overlay::create(&handle, &cfg)?;
            tray::create(&handle)?;

            #[cfg(windows)]
            hook_windows::start(handle.clone(), cfg.toggle_vk(), cfg.interact_vk(), cfg.swallow_toggle_key);
            #[cfg(not(windows))]
            if let Err(e) = hotkey_fallback::register(&handle) {
                eprintln!("register fallback shortcuts failed: {e}");
            }
            #[cfg(target_os = "macos")]
            foreground_mac::start(handle.clone());

            eprintln!("config: {}", config::config_path(&handle).display());

            // Release builds start hidden (hotkey shows it, see DESIGN.md §5.2).
            // Dev builds show it right away so `npm run dev` visibly does something.
            if cfg!(debug_assertions) {
                overlay::show(&handle);
            }
            #[cfg(not(windows))]
            eprintln!(
                "overlay: {} 显示/隐藏, {} 操作模式, 或点击菜单栏托盘图标; {:?} 在前台时直接按 {} / {}",
                hotkey_fallback::TOGGLE,
                hotkey_fallback::INTERACT,
                cfg.mac_game_apps,
                cfg.toggle_key,
                cfg.interact_key
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the overlay (title bar X in interact mode) only hides it.
            if window.label() == overlay::LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    overlay::hide(window.app_handle());
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|_app, event| match event {
        // Keep running in the tray even with no visible window.
        RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
        RunEvent::Exit => {
            #[cfg(windows)]
            hook_windows::stop();
        }
        _ => {}
    });
}
