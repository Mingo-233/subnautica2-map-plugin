mod config;
mod map_progress;
mod overlay;
mod player_position;
mod state;
mod tray;
mod ue4ss;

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
use tauri_plugin_dialog::DialogExt;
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
    #[cfg(windows)]
    if config.player_tracking
        && !player_position::inspect_bridge(true, &config.game_dir).mod_up_to_date
    {
        return Err("请先完成 UE4SS 安装和定位脚本写入，再保存实时定位设置。".into());
    }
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

#[tauri::command]
fn get_bridge_status(
    state: State<'_, state::AppState>,
    game_dir: Option<String>,
) -> player_position::BridgeStatus {
    let cfg = state.config();
    let dir = game_dir.unwrap_or(cfg.game_dir);
    player_position::inspect_bridge(cfg.player_tracking, &dir)
}

#[tauri::command]
fn detect_game_dir() -> Option<String> {
    player_position::detect_game_dir().map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
fn install_position_bridge(
    app: AppHandle,
    game_dir: Option<String>,
) -> Result<player_position::BridgeStatus, String> {
    let cfg = app.state::<state::AppState>().config();
    let dir = game_dir.unwrap_or(cfg.game_dir);
    player_position::install_bridge(cfg.player_tracking, &dir)
}

#[tauri::command]
async fn install_ue4ss_archive(
    app: AppHandle,
    window: tauri::WebviewWindow,
    game_dir: String,
) -> Result<Option<player_position::BridgeStatus>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = app.dialog().file()
            .set_parent(&window)
            .set_title("选择 UE4SS_v4.0.0.zip")
            .add_filter("UE4SS ZIP", &["zip"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = file.into_path().map_err(|e| e.to_string())?;
        let status = player_position::install_ue4ss_and_bridge(&game_dir, &path)?;
        Ok(Some(status))
    })
    .await
    .map_err(|e| format!("安装任务失败：{e}"))?
}

#[tauri::command]
fn remove_position_bridge(
    app: AppHandle,
    game_dir: Option<String>,
) -> Result<player_position::BridgeStatus, String> {
    let cfg = app.state::<state::AppState>().config();
    let dir = game_dir.unwrap_or(cfg.game_dir);
    player_position::remove_bridge(cfg.player_tracking, &dir)
}

#[tauri::command]
fn get_player_position(
    state: State<'_, state::AppState>,
) -> Option<player_position::PlayerPosition> {
    if !state.config().player_tracking {
        return None;
    }
    player_position::read_current_position()
}

/// Only position / size are persisted — never visibility or decorations
/// (startup visibility and interact mode are set by the app).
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
        // Center the actual native window first, then let window-state restore saved geometry.
        .plugin(
            tauri::plugin::Builder::<_, ()>::new("overlay-position")
                .on_window_ready(overlay::center_initial_window)
                .build(),
        )
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(window_state_flags())
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init());

    #[cfg(not(windows))]
    {
        builder = builder.plugin(hotkey_fallback::plugin());
    }

    let app = builder
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            preview_opacity,
            set_settings_open,
            get_bridge_status,
            detect_game_dir,
            install_position_bridge,
            install_ue4ss_archive,
            remove_position_bridge,
            get_player_position,
            map_progress::load_map_progress,
            map_progress::save_map_progress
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
            player_position::sync_if_installed(&cfg);
            player_position::start_polling(handle.clone());

            #[cfg(windows)]
            hook_windows::start(handle.clone(), cfg.toggle_vk(), cfg.interact_vk(), cfg.swallow_toggle_key);
            #[cfg(not(windows))]
            if let Err(e) = hotkey_fallback::register(&handle) {
                eprintln!("register fallback shortcuts failed: {e}");
            }
            #[cfg(target_os = "macos")]
            foreground_mac::start(handle.clone());

            eprintln!("config: {}", config::config_path(&handle).display());

            // Windows launches always open the interactive map, including installed builds.
            // Dev builds on other platforms also show it immediately.
            if cfg!(any(windows, debug_assertions)) {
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
