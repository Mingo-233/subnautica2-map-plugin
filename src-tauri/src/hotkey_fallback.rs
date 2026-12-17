//! Non-Windows fallback hotkeys via tauri-plugin-global-shortcut.
//!
//! - `Cmd+Shift+M` / `Cmd+Shift+9`: always registered, no foreground check (dev convenience).
//! - Bare `toggleKey` / `interactKey` (default `M` / `F9`): registered only while a
//!   "game" app is frontmost — driven by `foreground_mac` on macOS — to mimic the Windows hook.

use crate::state::{AppState, PAUSED};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub const TOGGLE: &str = "CmdOrCtrl+Shift+M";
pub const INTERACT: &str = "CmdOrCtrl+Shift+9";

/// Bare game keys currently registered: (toggle, interact).
static GAME_KEYS: Mutex<Option<(Shortcut, Shortcut)>> = Mutex::new(None);
/// Shortcut ids currently held down (ignore auto-repeat presses).
static HELD: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

fn parse(s: &str) -> Shortcut {
    s.parse().expect("valid shortcut")
}

/// Config key name ("M", "F9", "`") → bare shortcut, falling back to `default`.
fn key_shortcut(key: &str, default: &str) -> Shortcut {
    let k = key.trim();
    let name = match k {
        "`" | "~" => "Backquote",
        _ => k,
    };
    name.parse().unwrap_or_else(|_| {
        eprintln!("unsupported key {key:?} on this platform, using {default}");
        parse(default)
    })
}

#[derive(PartialEq)]
enum Action {
    Toggle,
    Interact,
}

fn action_for(shortcut: &Shortcut) -> Option<Action> {
    if *shortcut == parse(TOGGLE) {
        return Some(Action::Toggle);
    }
    if *shortcut == parse(INTERACT) {
        return Some(Action::Interact);
    }
    let keys = GAME_KEYS.lock().unwrap();
    match keys.as_ref() {
        Some((t, _)) if t == shortcut => Some(Action::Toggle),
        Some((_, i)) if i == shortcut => Some(Action::Interact),
        _ => None,
    }
}

pub fn plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            {
                let mut held = HELD.lock().unwrap();
                let held = held.get_or_insert_with(HashSet::new);
                match event.state() {
                    ShortcutState::Released => {
                        held.remove(&shortcut.id());
                        return;
                    }
                    ShortcutState::Pressed => {
                        if !held.insert(shortcut.id()) {
                            return; // auto-repeat
                        }
                    }
                }
            }
            if PAUSED.load(Ordering::Relaxed) {
                return;
            }
            match action_for(shortcut) {
                Some(Action::Toggle) => crate::overlay::toggle(app),
                Some(Action::Interact) => crate::overlay::toggle_interact(app),
                None => {}
            }
        })
        .build()
}

pub fn register(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let gs = app.global_shortcut();
    gs.register(parse(TOGGLE))?;
    gs.register(parse(INTERACT))?;
    Ok(())
}

/// Register / unregister the bare game keys. Idempotent; cheap when nothing changes.
#[allow(dead_code)]
pub fn set_game_keys_active(app: &AppHandle, active: bool) {
    let mut keys = GAME_KEYS.lock().unwrap();
    if active == keys.is_some() {
        return;
    }
    let gs = app.global_shortcut();
    if active {
        let cfg = app.state::<AppState>().config();
        let t = key_shortcut(&cfg.toggle_key, "M");
        let i = key_shortcut(&cfg.interact_key, "F9");
        for s in [t, i] {
            if let Err(e) = gs.register(s) {
                eprintln!("register game key failed: {e}");
            }
        }
        *keys = Some((t, i));
        eprintln!("game keys ON ({} / {})", cfg.toggle_key, cfg.interact_key);
    } else if let Some((t, i)) = keys.take() {
        let _ = gs.unregister(t);
        let _ = gs.unregister(i);
        eprintln!("game keys OFF");
    }
}

/// Config reloaded: drop the bare keys; the foreground poller re-registers them with new names.
pub fn refresh(app: &AppHandle) {
    set_game_keys_active(app, false);
}
