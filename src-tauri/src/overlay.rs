//! Overlay window: creation, show/hide, view/interact mode, opacity.
//!
//! The overlay displays the locally built interactive map.
//! Navigation to any non-local URL is blocked.

use crate::config::{self, Config};
use crate::state::{AppState, INTERACT};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Url, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window,
};
use tauri_plugin_opener::OpenerExt;

#[cfg(windows)]
use crate::hook_windows::{foreground, Foreground};
#[cfg(windows)]
use std::sync::atomic::AtomicIsize;
#[cfg(windows)]
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::ClipCursor};

pub const LABEL: &str = "overlay";

const MINIMAP_WIDTH: f64 = 340.0;
const MINIMAP_HEIGHT: f64 = 260.0;
const MINIMAP_MARGIN: f64 = 20.0;

#[derive(Clone, Copy)]
struct SavedBounds {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
}

/// Normal-mode window geometry saved before shrinking to the top-right minimap.
static SAVED_BOUNDS: Mutex<Option<SavedBounds>> = Mutex::new(None);

/// Game window to reactivate when the map gives up input.
#[cfg(windows)]
static GAME_HWND: AtomicIsize = AtomicIsize::new(0);

/// Entry page inside `frontendDist` (`dist/`).
const ENTRY: &str = "index.html";

const INJECT_CSS: &str = include_str!("../inject/inject.css");
const INJECT_JS: &str = include_str!("../inject/inject.js");

/// Allowed: Tauri's own asset protocol (`tauri://localhost` on macOS/Linux,
/// `http(s)://tauri.localhost` on Windows) and, in dev builds only, the dev server origin
/// (`tauri dev` serves `frontendDist` from a built-in server, e.g. `http://127.0.0.1:1430`).
fn is_local(url: &Url, dev_origin: Option<&str>) -> bool {
    match url.scheme() {
        "tauri" | "asset" | "about" | "data" | "blob" => true,
        "http" | "https" => {
            url.host_str() == Some("tauri.localhost")
                || dev_origin == Some(url.origin().ascii_serialization().as_str())
        }
        _ => false,
    }
}

fn init_script(cfg: &Config) -> String {
    // CSS is appended as early as possible (documentElement exists before <head>).
    format!(
        r#"(() => {{
  const css = {css:?};
  const add = () => {{
    if (document.getElementById('__sn-overlay-css')) return;
    const s = document.createElement('style');
    s.id = '__sn-overlay-css';
    s.textContent = css;
    (document.head || document.documentElement).appendChild(s);
  }};
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', add);
  else add();
}})();
window.__SN_INITIAL__ = {{ opacity: {opacity}, mode: "interact" }};
{js}"#,
        css = INJECT_CSS,
        opacity = cfg.clamped_opacity(),
        js = INJECT_JS,
    )
}

pub fn get(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

/// Runs on the realized native window before the window-state plugin restores saved bounds.
pub fn center_initial_window(window: Window) {
    if window.label() != LABEL {
        return;
    }
    if let Err(err) = center_on_primary_monitor(&window) {
        eprintln!("could not center initial map window: {err}");
    }
}

fn center_on_primary_monitor(window: &Window) -> tauri::Result<()> {
    let monitor = window
        .primary_monitor()?
        .or_else(|| window.current_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return Ok(());
    };
    let area = monitor.work_area();
    let centered_position = |size: PhysicalSize<u32>| {
        PhysicalPosition::new(
            area.position.x + (area.size.width as i32 - size.width as i32) / 2,
            area.position.y + (area.size.height as i32 - size.height as i32) / 2,
        )
    };

    // Use actual outer bounds and physical pixels, including native decorations.
    let size = window.outer_size()?;
    window.set_position(centered_position(size))?;

    // Moving between monitors can change the native window size due to DPI scaling.
    let actual_size = window.outer_size()?;
    if actual_size != size {
        window.set_position(centered_position(actual_size))?;
    }
    Ok(())
}

pub fn create(app: &AppHandle, cfg: &Config) -> tauri::Result<()> {
    let dev_origin = if cfg!(debug_assertions) {
        app.config().build.dev_url.as_ref().map(|u| u.origin().ascii_serialization())
    } else {
        None
    };

    let app_for_links = app.clone();
    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(ENTRY.into()))
        .title("Subnautica Map")
        .decorations(true)
        .transparent(true)
        .always_on_top(!cfg!(windows))
        .skip_taskbar(true)
        .visible(false) // shown after setup completes
        .focused(false)
        .focusable(true)
        .resizable(true)
        .inner_size(900.0, 700.0)
        .center() // initial placement on the primary monitor before native centering
        .min_inner_size(240.0, 180.0)
        .initialization_script(init_script(cfg))
        .on_navigation(move |url| {
            let ok = is_local(url, dev_origin.as_deref());
            if !ok {
                eprintln!("blocked navigation to external url: {url}");
            }
            ok
        })
        .on_new_window(move |url, _| {
            if matches!(
                url.as_str(),
                "https://wiki.subnautica.com/sn2/Proteus_Map"
                    | "https://map.subnauticawiki.com/"
                    | crate::player_position::UE4SS_RELEASES_URL
            ) {
                if let Err(err) = app_for_links.opener().open_url(url.as_str(), None::<&str>) {
                    eprintln!("could not open map source: {err}");
                }
            }
            NewWindowResponse::Deny
        })
        .on_page_load(|w, payload| {
            if payload.event() == PageLoadEvent::Finished {
                sync_page(&w);
            }
        })
        .build()?;

    #[cfg(windows)]
    if let Ok(h) = win.hwnd() {
        crate::hook_windows::OVERLAY_HWND.store(h.0 as isize, Ordering::Relaxed);
    }

    apply_mode(&win, INTERACT.load(Ordering::Relaxed));
    sync_page(&win);
    Ok(())
}

/// Push current opacity / mode into the page (re-run after every navigation).
fn sync_page(w: &WebviewWindow) {
    let app = w.app_handle();
    let opacity = app.state::<AppState>().config().clamped_opacity();
    let mode = if INTERACT.load(Ordering::Relaxed) { "interact" } else { "view" };
    let viewport = match (w.inner_size(), w.scale_factor()) {
        (Ok(size), Ok(scale)) => format!(
            "{{width: {}, height: {}}}",
            f64::from(size.width) / scale,
            f64::from(size.height) / scale
        ),
        _ => "null".to_string(),
    };
    let _ = w.eval(format!(
        "window.__snOverlay && (window.__snOverlay.setOpacity({opacity}), window.__snOverlay.setMode('{mode}', {viewport}));"
    ));
}

pub fn is_visible(app: &AppHandle) -> bool {
    get(app).and_then(|w| w.is_visible().ok()).unwrap_or(false)
}

pub fn toggle(app: &AppHandle) {
    if is_visible(app) {
        hide(app);
    } else {
        show(app);
    }
}

pub fn show(app: &AppHandle) {
    let Some(w) = get(app) else { return };
    if !INTERACT.load(Ordering::Relaxed) {
        set_interact(app, true);
    }
    let interact = INTERACT.load(Ordering::Relaxed);

    #[cfg(windows)]
    if let Some(Foreground::Game(hwnd)) = foreground() {
        if interact {
            GAME_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        }
        let _ = w.set_always_on_top(true);
    }

    let _ = w.show();
    if w.is_minimized().unwrap_or(false) {
        let _ = w.unminimize();
    }
    if interact {
        let _ = w.set_focus();
    }
}

pub fn hide(app: &AppHandle) {
    crate::state::SETTINGS_OPEN.store(false, Ordering::Relaxed);
    if let Some(w) = get(app) {
        #[cfg(windows)]
        restore_game_focus();
        let _ = w.hide();
        #[cfg(windows)]
        let _ = w.set_always_on_top(false);
    }
}

#[cfg(windows)]
fn restore_game_focus() {
    let hwnd = GAME_HWND.swap(0, Ordering::Relaxed);
    if hwnd != 0 {
        crate::hook_windows::restore_game_foreground(HWND(hwnd as *mut _));
    }
}

#[cfg(windows)]
pub fn sync_game_foreground(app: &AppHandle) {
    let Some(w) = get(app) else { return };
    if !w.is_visible().unwrap_or(false) {
        return;
    }

    match foreground() {
        Some(Foreground::Game(_)) => {
            let _ = w.set_always_on_top(true);
        }
        Some(Foreground::Overlay) if GAME_HWND.load(Ordering::Relaxed) != 0 => {
            // Release any game cursor confinement once the map is in the foreground.
            if let Err(err) = unsafe { ClipCursor(None) } {
                eprintln!("could not release cursor confinement: {err}");
            }
        }
        Some(Foreground::Other) if w.is_always_on_top().unwrap_or(false) => hide(app),
        _ => {}
    }
}

fn enter_minimap_bounds(w: &WebviewWindow) {
    {
        let mut saved = SAVED_BOUNDS.lock().unwrap();
        if saved.is_none() {
            if let (Ok(position), Ok(size)) = (w.outer_position(), w.inner_size()) {
                *saved = Some(SavedBounds { position, size });
            }
        }
    }

    let monitor = w
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| w.primary_monitor().ok().flatten());

    if let Some(m) = monitor {
        let scale = m.scale_factor();
        let area = m.work_area();
        let width = ((MINIMAP_WIDTH * scale).round() as u32).min(area.size.width);
        let height = ((MINIMAP_HEIGHT * scale).round() as u32).min(area.size.height);
        let margin = (MINIMAP_MARGIN * scale).round() as i32;
        let x = (area.position.x + area.size.width as i32 - width as i32 - margin)
            .max(area.position.x);
        let y = area.position.y + margin;

        let _ = w.set_size(PhysicalSize::new(width, height));
        let _ = w.set_position(PhysicalPosition::new(x, y));
    } else {
        let scale = w.scale_factor().unwrap_or(1.0);
        let width = (MINIMAP_WIDTH * scale).round() as u32;
        let height = (MINIMAP_HEIGHT * scale).round() as u32;
        let _ = w.set_size(PhysicalSize::new(width, height));
    }
}

fn restore_saved_bounds(w: &WebviewWindow) {
    let saved = SAVED_BOUNDS.lock().unwrap().take();
    if let Some(bounds) = saved {
        let _ = w.set_size(bounds.size);
        let _ = w.set_position(bounds.position);
    }
}

/// Restore normal window geometry before persisting window state on app exit.
pub fn restore_bounds_if_minimap(app: &AppHandle) {
    if let Some(w) = get(app) {
        restore_saved_bounds(&w);
    }
}

fn apply_mode(w: &WebviewWindow, interact: bool) {
    let _ = w.set_ignore_cursor_events(!interact);
    // Native title bar in interact mode → drag / resize without giving the page any IPC.
    let _ = w.set_decorations(interact);

    #[cfg(windows)]
    let _ = w.set_focusable(interact);
}

pub fn set_interact(app: &AppHandle, interact: bool) {
    let prev = INTERACT.swap(interact, Ordering::Relaxed);
    if let Some(w) = get(app) {
        let visible = w.is_visible().unwrap_or(false);
        if prev != interact {
            // Cover the page before changing the native window geometry.
            let _ = w.eval("window.__snOverlay?.beginModeTransition();");
        }
        #[cfg(windows)]
        if interact && visible {
            if let Some(Foreground::Game(hwnd)) = foreground() {
                GAME_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
            }
        } else if !interact {
            restore_game_focus();
        }

        if !interact && prev {
            // Save normal bounds before removing decorations and shrinking to minimap.
            {
                let mut saved = SAVED_BOUNDS.lock().unwrap();
                if saved.is_none() {
                    if let (Ok(position), Ok(size)) = (w.outer_position(), w.inner_size()) {
                        *saved = Some(SavedBounds { position, size });
                    }
                }
            }
            apply_mode(&w, false);
            enter_minimap_bounds(&w);
        } else if interact {
            apply_mode(&w, true);
            restore_saved_bounds(&w);
            if visible {
                let _ = w.set_focus();
            }
        } else {
            apply_mode(&w, false);
        }
        // Send the final mode and the target viewport after resizing the window.
        sync_page(&w);
    }
    crate::tray::sync(app);
}

pub fn toggle_interact(app: &AppHandle) {
    set_interact(app, !INTERACT.load(Ordering::Relaxed));
}

pub fn preview_opacity(app: &AppHandle, opacity: f64) {
    let clamped = if opacity.is_finite() {
        opacity.clamp(0.1, 1.0)
    } else {
        1.0
    };
    if let Some(w) = get(app) {
        let _ = w.eval(format!(
            "window.__snOverlay && window.__snOverlay.setOpacity({clamped});"
        ));
    }
}

pub fn apply_config(app: &AppHandle, new_cfg: Config) -> Result<Config, String> {
    let cfg = new_cfg.validate_and_normalize()?;
    config::save(app, &cfg).map_err(|e| format!("保存设置失败：{e}"))?;
    config::set_game_exes(&cfg.game_exe);
    *app.state::<AppState>().config.lock().unwrap() = cfg.clone();

    #[cfg(windows)]
    crate::hook_windows::update(cfg.toggle_vk(), cfg.interact_vk(), cfg.swallow_toggle_key);
    #[cfg(not(windows))]
    crate::hotkey_fallback::refresh(app);

    if let Some(w) = get(app) {
        sync_page(&w);
    }
    crate::tray::sync(app);
    Ok(cfg)
}

pub fn open_settings(app: &AppHandle) {
    show(app);
    if let Some(w) = get(app) {
        let _ = w.eval("window.__snOpenSettings && window.__snOpenSettings();");
    }
}

/// Reload the local page.
pub fn reload_page(app: &AppHandle) {
    if let Some(w) = get(app) {
        let _ = w.eval("location.reload()");
    }
}
