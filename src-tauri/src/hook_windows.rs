//! Windows: low-level keyboard hook (WH_KEYBOARD_LL) + foreground window tracking.
//!
//! - A dedicated thread installs both hooks and pumps messages (hooks need a message loop).
//! - Foreground events cache the matching HWND for optional key suppression. Hotkey
//!   actions validate the window captured at key-down on the main thread.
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
    CallNextHookEx, DispatchMessageW, GetAncestor, GetForegroundWindow, GetMessageW,
    PeekMessageW, PostThreadMessageW, SetForegroundWindow, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, EVENT_SYSTEM_FOREGROUND, GA_ROOTOWNER, HC_ACTION, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT, WM_KEYDOWN,
    WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::state::hotkeys_suppressed;

static APP: OnceLock<AppHandle> = OnceLock::new();
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);

static TOGGLE_VK: AtomicU32 = AtomicU32::new(0x4D); // 'M'
static INTERACT_VK: AtomicU32 = AtomicU32::new(0x78); // F9
static SWALLOW: AtomicBool = AtomicBool::new(false);

static TOGGLE_HELD: AtomicBool = AtomicBool::new(false);
static INTERACT_HELD: AtomicBool = AtomicBool::new(false);
static SWALLOWED_KEY: AtomicU32 = AtomicU32::new(0);

/// Last confirmed game or overlay HWND. Used only to suppress a key synchronously.
static MATCHED_FOREGROUND: AtomicIsize = AtomicIsize::new(0);
/// Overlay HWND (raw pointer value) — set after the window is created.
pub static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(PartialEq, Eq)]
pub enum Foreground {
    Game(HWND),
    Overlay,
    Other,
}

pub fn foreground() -> Option<Foreground> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.0.is_null()).then(|| classify(hwnd))
}

fn classify(hwnd: HWND) -> Foreground {
    let owner = unsafe { GetAncestor(hwnd, GA_ROOTOWNER) };
    let overlay = OVERLAY_HWND.load(Ordering::Relaxed);
    if overlay != 0 && (hwnd.0 as isize == overlay || owner.0 as isize == overlay) {
        return Foreground::Overlay;
    }
    let matches_game = |window| {
        crate::win_util::exe_path_of(window).is_some_and(|path| {
            let matched = path
                .rsplit(['\\', '/'])
                .next()
                .is_some_and(crate::config::is_game_exe);
            if matched {
                crate::player_position::remember_game_exe_path(&path);
            }
            matched
        })
    };
    if matches_game(hwnd) || (owner != hwnd && matches_game(owner)) {
        Foreground::Game(hwnd)
    } else {
        Foreground::Other
    }
}

pub fn restore_game_foreground(game: HWND) {
    if !matches!(classify(game), Foreground::Game(_)) || foreground() != Some(Foreground::Overlay) {
        return;
    }
    if !unsafe { SetForegroundWindow(game) }.as_bool() {
        eprintln!("could not return foreground focus to the game");
    }
}

pub fn start(app: AppHandle, toggle_vk: u32, interact_vk: u32, swallow: bool) {
    APP.set(app).ok();
    update(toggle_vk, interact_vk, swallow);

    std::thread::Builder::new()
        .name("kb-hook".into())
        .spawn(|| unsafe {
            let mut msg = MSG::default();
            // Create the message queue before publishing the thread ID for stop().
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            HOOK_THREAD_ID.store(GetCurrentThreadId(), Ordering::Relaxed);

            let hmod = GetModuleHandleW(None).ok();
            let kb = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), hmod.map(Into::into), 0) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("SetWindowsHookExW failed: {e}");
                    HOOK_THREAD_ID.store(0, Ordering::Relaxed);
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
            if fg.is_invalid() {
                eprintln!("SetWinEventHook failed: {}", windows::core::Error::from_thread());
            }
            update_foreground();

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
    update_foreground();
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

fn post(f: impl FnOnce(&AppHandle) + Send + 'static) {
    if let Some(app) = APP.get() {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || f(&h));
    }
}

fn post_hotkey(hwnd: isize, action: fn(&AppHandle)) {
    if hwnd == 0 {
        return;
    }
    post(move |app| {
        let current = unsafe { GetForegroundWindow() };
        if current.0 as isize != hwnd || hotkeys_suppressed() {
            return;
        }
        let matched = classify(current) != Foreground::Other;
        MATCHED_FOREGROUND.store(if matched { hwnd } else { 0 }, Ordering::Relaxed);
        if matched {
            action(app);
        }
    });
}

unsafe extern "system" fn kb_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let injected = (kb.flags & LLKHF_INJECTED).0 != 0;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        if !injected {
            // A suppressed key-down must have a suppressed key-up even if focus changed.
            let swallowed = SWALLOWED_KEY.load(Ordering::Relaxed);
            if swallowed != 0 && kb.vkCode == swallowed {
                if up {
                    SWALLOWED_KEY.store(0, Ordering::Relaxed);
                    TOGGLE_HELD.store(false, Ordering::Relaxed);
                }
                return LRESULT(1);
            }

            if kb.vkCode == TOGGLE_VK.load(Ordering::Relaxed) {
                if up {
                    TOGGLE_HELD.store(false, Ordering::Relaxed);
                }
                if down && !hotkeys_suppressed()
                    && !TOGGLE_HELD.swap(true, Ordering::Relaxed)
                {
                    let hwnd = GetForegroundWindow().0 as isize;
                    let swallow = hwnd != 0 && hwnd == MATCHED_FOREGROUND.load(Ordering::Relaxed)
                        && SWALLOW.load(Ordering::Relaxed)
                        && swallowed == 0;
                    post_hotkey(hwnd, crate::overlay::toggle);
                    if swallow {
                        SWALLOWED_KEY.store(kb.vkCode, Ordering::Relaxed);
                        return LRESULT(1);
                    }
                }
            } else if kb.vkCode == INTERACT_VK.load(Ordering::Relaxed) {
                if up {
                    INTERACT_HELD.store(false, Ordering::Relaxed);
                }
                if down && !hotkeys_suppressed()
                    && !INTERACT_HELD.swap(true, Ordering::Relaxed)
                {
                    post_hotkey(GetForegroundWindow().0 as isize, crate::overlay::toggle_interact);
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn fg_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    update_foreground();
}

fn update_foreground() {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return; // A transient gap between foreground windows should not hide the map.
    }
    let matched = if classify(hwnd) == Foreground::Other { 0 } else { hwnd.0 as isize };
    MATCHED_FOREGROUND.store(matched, Ordering::Relaxed);
    post(crate::overlay::sync_game_foreground);
}
