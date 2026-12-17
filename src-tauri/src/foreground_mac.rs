//! macOS (testing only): track the frontmost app, mimicking the Windows foreground hook.
//!
//! A timer thread asks the main thread every 200 ms for `NSWorkspace.frontmostApplication`.
//! When the front app matches `macGameApps` (or is this app itself, i.e. the overlay is
//! focused in interact mode), the bare toggle / interact keys are registered as global
//! shortcuts; otherwise they are unregistered so typing in other apps is unaffected.
//!
//! Difference from Windows: a registered global shortcut is swallowed, so while the test
//! app is frontmost it does not receive `M` (≈ `swallowToggleKey = true`).

use crate::state::{AppState, PAUSED};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};

const POLL: Duration = Duration::from_millis(200);

/// Last seen front app (bundle id) — only used to log changes.
static LAST_FRONT: Mutex<String> = Mutex::new(String::new());

struct FrontApp {
    pid: i32,
    bundle: String,
    name: String,
}

/// Must run on the main thread.
fn front_app() -> Option<FrontApp> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(FrontApp {
            pid: app.processIdentifier(),
            bundle: app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default(),
            name: app.localizedName().map(|s| s.to_string()).unwrap_or_default(),
        })
    })
}

pub fn start(app: AppHandle) {
    std::thread::Builder::new()
        .name("fg-poll".into())
        .spawn(move || loop {
            std::thread::sleep(POLL);
            let h = app.clone();
            if app.run_on_main_thread(move || tick(&h)).is_err() {
                break; // event loop gone
            }
        })
        .expect("spawn fg-poll thread");
}

fn tick(app: &AppHandle) {
    let Some(front) = front_app() else { return };
    let is_self = front.pid as u32 == std::process::id();
    let is_game = is_self || {
        let state = app.state::<AppState>();
        let cfg = state.config.lock().unwrap();
        cfg.mac_game_apps
            .iter()
            .any(|a| a.eq_ignore_ascii_case(&front.bundle) || a.eq_ignore_ascii_case(&front.name))
    };

    {
        let mut last = LAST_FRONT.lock().unwrap();
        if *last != front.bundle {
            eprintln!("foreground: {} ({}) game={is_game}", front.name, front.bundle);
            *last = front.bundle.clone();
        }
    }

    let active = is_game && !PAUSED.load(Ordering::Relaxed);
    crate::hotkey_fallback::set_game_keys_active(app, active);
}
