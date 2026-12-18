//! Shared runtime state.
//!
//! Flags that the Win32 hook thread needs are plain atomics (no AppHandle / lock
//! lookups inside the keyboard hook callback — it must return fast).

use crate::config::Config;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Interact mode (true) vs view mode (false, click-through, no focus).
pub static INTERACT: AtomicBool = AtomicBool::new(true);
/// Hotkeys paused (e.g. while typing a name / chatting in game).
pub static PAUSED: AtomicBool = AtomicBool::new(false);
/// Temporarily suppress hotkeys while the Settings modal is open.
pub static SETTINGS_OPEN: AtomicBool = AtomicBool::new(false);

pub fn hotkeys_suppressed() -> bool {
    PAUSED.load(Ordering::Relaxed) || SETTINGS_OPEN.load(Ordering::Relaxed)
}

pub struct AppState {
    pub config: Mutex<Config>,
}

impl AppState {
    pub fn new(cfg: Config) -> Self {
        Self {
            config: Mutex::new(cfg),
        }
    }

    pub fn config(&self) -> Config {
        self.config.lock().unwrap().clone()
    }
}
