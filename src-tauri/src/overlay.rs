//! Overlay window: creation, show/hide, view/interact mode, opacity.
//!
//! The overlay displays the locally built interactive map.
//! Navigation to any non-local URL is blocked.

use crate::config::{self, Config};
use crate::state::{AppState, INTERACT};
use std::sync::atomic::Ordering;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

pub const LABEL: &str = "overlay";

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
window.__SN_INITIAL__ = {{ opacity: {opacity}, mode: "view" }};
{js}"#,
        css = INJECT_CSS,
        opacity = cfg.clamped_opacity(),
        js = INJECT_JS,
    )
}

pub fn get(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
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
        .decorations(false)
        .transparent(true)
        .always_on_top(!cfg!(windows))
        .skip_taskbar(true)
        .visible(false) // hidden at startup; hotkey shows it
        .focused(false)
        .focusable(!cfg!(windows))
        .resizable(true)
        .inner_size(900.0, 700.0)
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
                "https://wiki.subnautica.com/sn2/Proteus_Map" | "https://map.subnauticawiki.com/"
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

    apply_mode(&win, false);
    Ok(())
}

/// Push current opacity / mode into the page (re-run after every navigation).
fn sync_page(w: &WebviewWindow) {
    let app = w.app_handle();
    let opacity = app.state::<AppState>().config().clamped_opacity();
    let mode = if INTERACT.load(Ordering::Relaxed) { "interact" } else { "view" };
    let _ = w.eval(format!(
        "window.__snOverlay && (window.__snOverlay.setOpacity({opacity}), window.__snOverlay.setMode('{mode}'));"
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
    let interact = INTERACT.load(Ordering::Relaxed);

    #[cfg(windows)]
    let _ = w.set_always_on_top(matches!(
        crate::hook_windows::foreground(),
        Some(crate::hook_windows::Foreground::Game)
    ));

    let _ = w.show();
    if interact {
        let _ = w.set_focus();
    }
}

pub fn hide(app: &AppHandle) {
    if let Some(w) = get(app) {
        let _ = w.hide();
        #[cfg(windows)]
        let _ = w.set_always_on_top(false);
    }
}

#[cfg(windows)]
pub fn sync_game_foreground(app: &AppHandle) {
    use crate::hook_windows::{foreground, Foreground};

    let Some(w) = get(app) else { return };
    if !w.is_visible().unwrap_or(false) {
        return;
    }

    match foreground() {
        Some(Foreground::Game) => {
            let _ = w.set_always_on_top(true);
        }
        Some(Foreground::Other) if w.is_always_on_top().unwrap_or(false) => hide(app),
        _ => {}
    }
}

fn apply_mode(w: &WebviewWindow, interact: bool) {
    let _ = w.set_ignore_cursor_events(!interact);
    // Native title bar in interact mode → drag / resize without giving the page any IPC.
    let _ = w.set_decorations(interact);

    #[cfg(windows)]
    let _ = w.set_focusable(interact);
    sync_page(w);
}

pub fn set_interact(app: &AppHandle, interact: bool) {
    INTERACT.store(interact, Ordering::Relaxed);
    if let Some(w) = get(app) {
        apply_mode(&w, interact);
        if interact && w.is_visible().unwrap_or(false) {
            let _ = w.set_focus();
        }
    }
    crate::tray::sync(app);
}

pub fn toggle_interact(app: &AppHandle) {
    set_interact(app, !INTERACT.load(Ordering::Relaxed));
}

pub fn set_opacity(app: &AppHandle, opacity: f64) {
    let state = app.state::<AppState>();
    let cfg = {
        let mut c = state.config.lock().unwrap();
        c.opacity = opacity.clamp(0.1, 1.0);
        c.clone()
    };
    if let Err(e) = config::save(app, &cfg) {
        eprintln!("save config failed: {e}");
    }
    if let Some(w) = get(app) {
        sync_page(&w);
    }
    crate::tray::sync(app);
}

/// Reload the local page.
pub fn reload_page(app: &AppHandle) {
    if let Some(w) = get(app) {
        let _ = w.eval("location.reload()");
    }
}

/// Re-read config.json from disk and apply everything (hotkeys, exe list, opacity) + reload page.
pub fn reload_config(app: &AppHandle) {
    let cfg = config::load(app);
    *app.state::<AppState>().config.lock().unwrap() = cfg.clone();

    #[cfg(windows)]
    crate::hook_windows::update(cfg.toggle_vk(), cfg.interact_vk(), cfg.swallow_toggle_key);
    #[cfg(not(windows))]
    crate::hotkey_fallback::refresh(app);

    reload_page(app);
    crate::tray::sync(app);
}
