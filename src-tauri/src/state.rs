//! Shared runtime state.
//!
//! Flags that the Win32 hook thread needs are plain atomics (no AppHandle / lock
//! lookups inside the keyboard hook callback — it must return fast).

use crate::config::Config;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

/// Interact mode (true) vs view mode (false, click-through, no focus).
pub static INTERACT: AtomicBool = AtomicBool::new(false);
/// Hotkeys paused (e.g. while typing a name / chatting in game).
pub static PAUSED: AtomicBool = AtomicBool::new(false);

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
