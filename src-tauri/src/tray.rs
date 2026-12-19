//! System tray icon + menu.

use crate::overlay;
use crate::state::INTERACT;
use std::sync::atomic::Ordering;
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

/// Menu items whose checked state must follow runtime changes (hotkeys, settings).
pub struct TrayHandles {
    interact: CheckMenuItem<Wry>,
}

fn hotkey_hint(app: &AppHandle) -> (String, String) {
    #[cfg(windows)]
    {
        use crate::state::AppState;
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
    let (toggle_key, interact_key) = hotkey_hint(app);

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
    let settings = MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)?;
    let reload = MenuItem::with_id(app, "reload", "重新加载页面", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show,
            &hide,
            &interact,
            &PredefinedMenuItem::separator(app)?,
            &settings,
            &reload,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip(format!("Subnautica Map — {toggle_key} 显示/隐藏，{interact_key} 切换小地图模式"))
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

    app.manage(TrayHandles { interact });
    Ok(())
}

fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        "show" => overlay::show(app),
        "hide" => overlay::hide(app),
        "interact" => overlay::toggle_interact(app),
        "settings" => overlay::open_settings(app),
        "reload" => overlay::reload_page(app),
        "quit" => quit(app),
        _ => {}
    }
}

/// Sync tray item checked state and tooltip after runtime changes.
pub fn sync(app: &AppHandle) {
    let (toggle_key, interact_key) = hotkey_hint(app);
    if let Some(h) = app.try_state::<TrayHandles>() {
        let _ = h.interact.set_text(format!("操作模式（可拖动 / 点击）\t{interact_key}"));
        let _ = h.interact.set_checked(INTERACT.load(Ordering::Relaxed));
    }
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(format!(
            "Subnautica Map — {toggle_key} 显示/隐藏，{interact_key} 切换小地图模式"
        )));
    }
}

fn quit(app: &AppHandle) {
    use tauri_plugin_window_state::AppHandleExt;
    overlay::restore_bounds_if_minimap(app);
    let _ = app.save_window_state(crate::window_state_flags());
    app.exit(0);
}
