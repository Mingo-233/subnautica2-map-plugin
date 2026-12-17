//! Windows: low-level keyboard hook (WH_KEYBOARD_LL) + foreground window tracking.
//!
//! - A dedicated thread installs both hooks and pumps messages (hooks need a message loop).
//! - The foreground-change callback resolves the exe name and stores the result in
//!   `GAME_FOREGROUND`, so the keyboard callback only reads atomics and returns fast
//!   (Win10+ silently removes LL hooks that time out).
//! - Keys are passed through (`CallNextHookEx`) unless `swallowToggleKey` is on and
//!   the game is in the foreground.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::OnceLock;
use tauri::AppHandle;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, EVENT_SYSTEM_FOREGROUND, HC_ACTION,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT, WM_KEYDOWN,
    WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::state::PAUSED;

static APP: OnceLock<AppHandle> = OnceLock::new();
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);

static TOGGLE_VK: AtomicU32 = AtomicU32::new(0x4D); // 'M'
static INTERACT_VK: AtomicU32 = AtomicU32::new(0x78); // F9
static SWALLOW: AtomicBool = AtomicBool::new(false);

static TOGGLE_HELD: AtomicBool = AtomicBool::new(false);
static INTERACT_HELD: AtomicBool = AtomicBool::new(false);

/// Game (or our overlay) is the foreground window.
pub static GAME_FOREGROUND: AtomicBool = AtomicBool::new(false);
/// Overlay HWND (raw pointer value) — set after the window is created.
pub static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn start(app: AppHandle, toggle_vk: u32, interact_vk: u32, swallow: bool) {
    APP.set(app).ok();
    update(toggle_vk, interact_vk, swallow);

    std::thread::Builder::new()
        .name("kb-hook".into())
        .spawn(|| unsafe {
            HOOK_THREAD_ID.store(GetCurrentThreadId(), Ordering::Relaxed);

            let hmod = GetModuleHandleW(None).ok();
            let kb = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), hmod.map(Into::into), 0) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("SetWindowsHookExW failed: {e}");
                    return;
                }
            };
            let fg = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(fg_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            update_foreground(GetForegroundWindow());

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = UnhookWindowsHookEx(kb);
            if !fg.is_invalid() {
                let _ = UnhookWinEvent(fg);
            }
        })
        .expect("spawn hook thread");
}

/// Apply new key settings (config reload). Safe to call any time.
pub fn update(toggle_vk: u32, interact_vk: u32, swallow: bool) {
    TOGGLE_VK.store(toggle_vk, Ordering::Relaxed);
    INTERACT_VK.store(interact_vk, Ordering::Relaxed);
    SWALLOW.store(swallow, Ordering::Relaxed);
}

/// Stop the message loop → hooks are removed on the hook thread.
pub fn stop() {
    let tid = HOOK_THREAD_ID.swap(0, Ordering::Relaxed);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn post(f: fn(&AppHandle)) {
    if let Some(app) = APP.get() {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || f(&h));
    }
}

unsafe extern "system" fn kb_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && !PAUSED.load(Ordering::Relaxed) {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let injected = (kb.flags & LLKHF_INJECTED).0 != 0;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        if !injected {
            let in_game = GAME_FOREGROUND.load(Ordering::Relaxed);

            if kb.vkCode == TOGGLE_VK.load(Ordering::Relaxed) {
                // Only the first key-down fires; auto-repeat is ignored.
                if down && !TOGGLE_HELD.swap(true, Ordering::Relaxed) && in_game {
                    post(crate::overlay::toggle);
                }
                if up {
                    TOGGLE_HELD.store(false, Ordering::Relaxed);
                }
                if in_game && SWALLOW.load(Ordering::Relaxed) {
                    return LRESULT(1); // swallow both down & up so the game never sees it
                }
            } else if kb.vkCode == INTERACT_VK.load(Ordering::Relaxed) {
                if down && !INTERACT_HELD.swap(true, Ordering::Relaxed) && in_game {
                    post(crate::overlay::toggle_interact);
                }
                if up {
                    INTERACT_HELD.store(false, Ordering::Relaxed);
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn fg_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    update_foreground(hwnd);
}

unsafe fn update_foreground(hwnd: HWND) {
    // Overlay in the foreground (interact mode) also counts, so the hotkeys can close it.
    let is_overlay = !hwnd.0.is_null() && hwnd.0 as isize == OVERLAY_HWND.load(Ordering::Relaxed);
    let is_game = is_overlay
        || crate::win_util::exe_name_of(hwnd)
            .map(|n| crate::config::is_game_exe(&n))
            .unwrap_or(false);
    GAME_FOREGROUND.store(is_game, Ordering::Relaxed);
}
