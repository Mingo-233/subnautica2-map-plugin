//! System tray icon + menu.

use crate::overlay;
use crate::state::{AppState, INTERACT, PAUSED};
use std::sync::atomic::Ordering;
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

const OPACITY_LEVELS: [u32; 4] = [100, 85, 70, 50];

/// Menu items whose checked state must follow runtime changes (hotkeys, config reload).
pub struct TrayHandles {
    interact: CheckMenuItem<Wry>,
    paused: CheckMenuItem<Wry>,
    opacity: Vec<(u32, CheckMenuItem<Wry>)>,
}

fn hotkey_hint(app: &AppHandle) -> (String, String) {
    #[cfg(windows)]
    {
        let c = app.state::<AppState>().config();
        (c.toggle_key, c.interact_key)
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        (
            crate::hotkey_fallback::TOGGLE.to_string(),
            crate::hotkey_fallback::INTERACT.to_string(),
        )
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let cfg = app.state::<AppState>().config();
    let (toggle_key, interact_key) = hotkey_hint(app);
    let current = (cfg.clamped_opacity() * 100.0).round() as u32;

    let show = MenuItem::with_id(app, "show", "显示地图", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "隐藏地图", true, None::<&str>)?;
    let interact = CheckMenuItem::with_id(
        app,
        "interact",
        format!("操作模式（可拖动 / 点击）\t{interact_key}"),
        true,
        INTERACT.load(Ordering::Relaxed),
        None::<&str>,
    )?;

    let opacity: Vec<(u32, CheckMenuItem<Wry>)> = OPACITY_LEVELS
        .iter()
        .map(|&p| {
            CheckMenuItem::with_id(app, format!("opacity:{p}"), format!("{p}%"), true, p == current, None::<&str>)
                .map(|item| (p, item))
        })
        .collect::<tauri::Result<_>>()?;
    let opacity_refs: Vec<&dyn tauri::menu::IsMenuItem<Wry>> =
        opacity.iter().map(|(_, i)| i as &dyn tauri::menu::IsMenuItem<Wry>).collect();
    let opacity_menu = Submenu::with_id_and_items(app, "opacity", "透明度", true, &opacity_refs)?;

    let paused = CheckMenuItem::with_id(app, "pause", "暂停热键", true, PAUSED.load(Ordering::Relaxed), None::<&str>)?;
    let reload = MenuItem::with_id(app, "reload", "重新加载配置与页面", true, None::<&str>)?;
    let open_cfg = MenuItem::with_id(app, "open_config", "打开配置文件", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show,
            &hide,
            &interact,
            &opacity_menu,
            &PredefinedMenuItem::separator(app)?,
            &paused,
            &reload,
            &open_cfg,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip(format!("Subnautica Map — {toggle_key} 显示/隐藏，{interact_key} 操作模式"))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(on_menu_event)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                overlay::toggle(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;

    app.manage(TrayHandles { interact, paused, opacity });
    Ok(())
}

fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref();
    match id {
        "show" => overlay::show(app),
        "hide" => overlay::hide(app),
        "interact" => overlay::toggle_interact(app),
        "pause" => {
            let now = !PAUSED.load(Ordering::Relaxed);
            PAUSED.store(now, Ordering::Relaxed);
            sync(app);
        }
        "reload" => overlay::reload_config(app),
        "open_config" => open_config(app),
        "quit" => quit(app),
        _ => {
            if let Some(p) = id.strip_prefix("opacity:").and_then(|p| p.parse::<u32>().ok()) {
                overlay::set_opacity(app, p as f64 / 100.0);
            }
        }
    }
}

/// Make every check item reflect the real state (native check items toggle themselves on click).
pub fn sync(app: &AppHandle) {
    let Some(h) = app.try_state::<TrayHandles>() else { return };
    let _ = h.interact.set_checked(INTERACT.load(Ordering::Relaxed));
    let _ = h.paused.set_checked(PAUSED.load(Ordering::Relaxed));
    let current = (app.state::<AppState>().config().clamped_opacity() * 100.0).round() as u32;
    for (p, item) in &h.opacity {
        let _ = item.set_checked(*p == current);
    }
}

fn open_config(app: &AppHandle) {
    use tauri_plugin_opener::OpenerExt;
    let path = crate::config::config_path(app);
    if !path.exists() {
        let cfg = app.state::<AppState>().config();
        let _ = crate::config::save(app, &cfg);
    }
    #[cfg(windows)]
    let with = Some("notepad.exe");
    #[cfg(not(windows))]
    let with: Option<&str> = None;
    if let Err(e) = app.opener().open_path(path.to_string_lossy(), with) {
        eprintln!("open config failed: {e}");
    }
}

fn quit(app: &AppHandle) {
    use tauri_plugin_window_state::AppHandleExt;
    let _ = app.save_window_state(crate::window_state_flags());
    app.exit(0);
}
