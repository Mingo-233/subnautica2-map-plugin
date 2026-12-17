# Subnautica Map Overlay — 方案总结

> 一个用 **Tauri 2** 写的 Windows 小工具：在《深海迷航 2》游戏中按 **M** 键，把互动地图
> [map.subnauticawiki.com](https://map.subnauticawiki.com/) 以置顶悬浮窗的形式叠加在游戏画面上；再按一次隐藏。
>
> - 开发环境：macOS
> - 运行环境：Windows 10 / 11
> - 不修改游戏文件、不注入游戏进程

---

## 1. 目标与非目标

**目标**
- 按 M 在游戏上方显示 / 隐藏地图悬浮窗
- **只在游戏窗口在前台时**响应 M，其他场景（聊天软件、浏览器打字）不受影响
- 两种模式：
  - **查看模式**：鼠标点击穿透，不抢游戏焦点，只看地图
  - **操作模式**：可拖动、缩放、点击地图
- 可调透明度、记住窗口位置和大小、去掉网页中多余的 UI
- 体积小、占用低

**非目标（第一版不做）**
- 在游戏引擎内部渲染（无需 UE4SS / DLL 注入）
- 实时显示玩家位置（留作后续扩展，见第 9 节）

---

## 2. 整体架构

```mermaid
flowchart LR
    subgraph Windows
        KB[键盘] --> LL["低级键盘钩子<br/>WH_KEYBOARD_LL"]
        LL -->|"CallNextHookEx 放行"| GAME["游戏 Subnautica 2"]
        FG["前台窗口监听<br/>SetWinEventHook"] --> STATE[("GAME_FOREGROUND<br/>AtomicBool")]
        LL -->|"M 按下 且 游戏在前台"| MAIN["Tauri 主线程<br/>toggle overlay"]
        STATE -.读取.-> LL
        MAIN --> WIN["悬浮窗 WebView2<br/>加载地图网站 + 注入 CSS/JS"]
        TRAY[系统托盘] --> MAIN
    end
```

**为什么用低级键盘钩子而不是 Tauri 的全局快捷键插件？**

| 方式 | 底层 API | 问题 |
|---|---|---|
| `tauri-plugin-global-shortcut` | `RegisterHotKey` | 会**全局吞掉** M：游戏收不到，任何地方都打不出字母 m ❌ |
| 低级键盘钩子 | `SetWindowsHookExW(WH_KEYBOARD_LL)` | 只**监听**、默认放行；可自行判断前台窗口；可选择性拦截 ✅ |

按键在 Windows 中的流向：`键盘 → 驱动 → 系统输入线程 → 低级钩子 → (热键 / Raw Input / 消息队列) → 前台窗口`。
低级钩子位于最前端，不论游戏用 Raw Input、DirectInput 还是窗口消息读键盘，钩子都能先收到。

---

## 3. 技术栈

| 部分 | 选择 |
|---|---|
| 框架 | Tauri 2（Rust 后端 + WebView2） |
| 前端 | 无独立前端页面；窗口直接加载远程地图网址，通过 `initialization_script` 注入 CSS/JS |
| Win32 调用 | [`windows`](https://crates.io/crates/windows) crate（仅 `cfg(windows)` 编译） |
| 插件 | `tauri-plugin-window-state`（记住位置大小）、`tauri-plugin-single-instance`（防多开）、`tauri-plugin-store` 或自写 JSON（配置） |
| macOS 调试替代 | `tauri-plugin-global-shortcut`（仅 `cfg(not(windows))`，用 `Cmd+Shift+M` 模拟） |
| 打包 | GitHub Actions `windows-latest` 产出 NSIS / MSI 安装包 |

---

## 4. 项目结构（规划）

```
subnautica-map/
├── DESIGN.md                 # 本文档
├── package.json              # 仅用于 tauri-cli
├── src/                      # 可为空或放一个本地 settings 页面（可选）
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/
│   │   └── default.json      # 注意：不给远程地图网址开放 IPC
│   ├── inject/
│   │   ├── inject.css        # 隐藏网站头部/广告/侧栏等
│   │   └── inject.js         # 透明度滑块等页面内小工具（纯前端，不调 IPC）
│   └── src/
│       ├── main.rs
│       ├── lib.rs            # Builder、setup、托盘
│       ├── overlay.rs        # 创建窗口、toggle、模式切换、透明度
│       ├── config.rs         # 读写配置
│       ├── hook_windows.rs   # #[cfg(windows)] 低级键盘钩子 + 前台窗口监听
│       └── hotkey_fallback.rs# #[cfg(not(windows))] macOS 调试用快捷键
└── .github/workflows/
    └── build-windows.yml
```

---

## 5. 关键实现

### 5.1 Cargo 依赖

```toml
[dependencies]
tauri = { version = "2", features = ["tray-icon"] }
tauri-plugin-window-state = "2"
tauri-plugin-single-instance = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[target.'cfg(windows)'.dependencies]
windows = { version = "0.61", features = [
  "Win32_Foundation",
  "Win32_UI_WindowsAndMessaging",
  "Win32_UI_Accessibility",          # SetWinEventHook
  "Win32_UI_Input_KeyboardAndMouse",
  "Win32_System_LibraryLoader",      # GetModuleHandleW
  "Win32_System_Threading",          # OpenProcess / QueryFullProcessImageNameW
] }

[target.'cfg(not(windows))'.dependencies]
tauri-plugin-global-shortcut = "2"
```

> `windows` crate 不同版本的函数签名（`Option<HINSTANCE>`、`BOOL` 等）略有差异，以下代码为**示意**，以实际版本为准。

### 5.2 创建悬浮窗

```rust
// overlay.rs
use tauri::{WebviewUrl, WebviewWindowBuilder};

const INJECT_CSS: &str = include_str!("../inject/inject.css");
const INJECT_JS: &str  = include_str!("../inject/inject.js");

pub fn create(app: &tauri::AppHandle, url: &str) -> tauri::Result<()> {
    let init = format!(
        r#"(() => {{
            const s = document.createElement('style');
            s.textContent = {css:?};
            document.addEventListener('DOMContentLoaded', () => document.head.appendChild(s));
        }})();
        {js}"#,
        css = INJECT_CSS, js = INJECT_JS
    );

    WebviewWindowBuilder::new(app, "overlay", WebviewUrl::External(url.parse().unwrap()))
        .title("Subnautica Map")
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)      // 启动隐藏，按 M 才出现
        .focused(false)
        .inner_size(900.0, 700.0)
        .initialization_script(&init)
        .build()?;
    Ok(())
}
```

- `tauri.conf.json` 中 `app.windows` 留空，窗口统一在 `setup` 里用代码创建（因为需要 `initialization_script`）。
- macOS 调试时 `transparent(true)` 需要在配置里开启 `"macOSPrivateApi": true`（仅影响 mac 调试，Windows 无需）。

### 5.3 低级键盘钩子 + 前台窗口检测（Windows）

思路：
1. 开一个**专用线程**，安装 `WH_KEYBOARD_LL` 钩子和 `EVENT_SYSTEM_FOREGROUND` 事件钩子，并运行 `GetMessageW` 消息循环（**没有消息循环钩子不会被调用**）。
2. 前台窗口变化时，在事件回调里查询进程 exe 名，结果存到 `AtomicBool GAME_FOREGROUND`。
   这样键盘钩子回调里只读一个原子变量，**极快返回**（Win10+ 回调超时会被系统静默卸载钩子）。
3. 键盘回调中：是 M、非注入事件、非自动重复、游戏在前台 → 通过 `run_on_main_thread` 切换窗口。
4. 默认调用 `CallNextHookEx` 放行；若配置 `swallowToggleKey = true` 且游戏在前台，则返回 `LRESULT(1)` 拦截（按下和抬起都要拦截，保持一致）。

```rust
// hook_windows.rs  —— 示意代码
#![cfg(windows)]
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::OnceLock;
use tauri::AppHandle;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

static APP: OnceLock<AppHandle> = OnceLock::new();
static KEY_HELD: AtomicBool = AtomicBool::new(false);
static SWALLOW: AtomicBool = AtomicBool::new(false);
pub static GAME_FOREGROUND: AtomicBool = AtomicBool::new(false);
pub static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);
static TOGGLE_VK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x4D); // 'M'

pub fn start(app: AppHandle, vk: u32, swallow: bool) {
    APP.set(app).ok();
    TOGGLE_VK.store(vk, Ordering::Relaxed);
    SWALLOW.store(swallow, Ordering::Relaxed);

    std::thread::spawn(|| unsafe {
        let hmod = GetModuleHandleW(None).unwrap();
        let _kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), Some(hmod.into()), 0).unwrap();
        let _fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND,
            None, Some(fg_proc), 0, 0, WINEVENT_OUTOFCONTEXT,
        );
        update_foreground(GetForegroundWindow()); // 初始化一次

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

unsafe extern "system" fn kb_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let injected = (kb.flags & LLKHF_INJECTED).0 != 0;

        if kb.vkCode == TOGGLE_VK.load(Ordering::Relaxed) && !injected {
            let in_game = GAME_FOREGROUND.load(Ordering::Relaxed);
            let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let up   = msg == WM_KEYUP   || msg == WM_SYSKEYUP;

            // 只在首次按下时触发，忽略按住产生的自动重复
            if down && !KEY_HELD.swap(true, Ordering::Relaxed) && in_game {
                if let Some(app) = APP.get() {
                    let h = app.clone();
                    let _ = app.run_on_main_thread(move || crate::overlay::toggle(&h));
                }
            }
            if up { KEY_HELD.store(false, Ordering::Relaxed); }

            if in_game && SWALLOW.load(Ordering::Relaxed) {
                return LRESULT(1); // 拦截：游戏收不到这次 M
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn fg_proc(
    _h: HWINEVENTHOOK, _ev: u32, hwnd: HWND, _id_obj: i32, _id_child: i32, _tid: u32, _t: u32,
) {
    update_foreground(hwnd);
}

unsafe fn update_foreground(hwnd: HWND) {
    // 悬浮窗自己在前台（操作模式）也视为"游戏中"，保证能用 M 关掉它
    let is_overlay = hwnd.0 as isize == OVERLAY_HWND.load(Ordering::Relaxed);
    let is_game = is_overlay || crate::win_util::exe_name_of(hwnd)
        .map(|n| crate::config::is_game_exe(&n))
        .unwrap_or(false);
    GAME_FOREGROUND.store(is_game, Ordering::Relaxed);
}
```

`exe_name_of(hwnd)`：`GetWindowThreadProcessId` → `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` → `QueryFullProcessImageNameW` → 取文件名，小写比较。

> **游戏 exe 名待实测确认**。UE5 游戏通常是 `<项目名>-Win64-Shipping.exe`，推测为 `Subnautica2-Win64-Shipping.exe`（位于 `Subnautica2\Binaries\Win64\`）。做成可配置列表，用任务管理器确认后填入。

### 5.4 显示窗口但不抢焦点

UE 游戏失去焦点时可能会暂停、释放鼠标或降低帧率，所以**查看模式**下显示窗口不能激活它：

- 通过 `window.hwnd()` 拿到 HWND，用 `ShowWindow(hwnd, SW_SHOWNOACTIVATE)` 代替 `window.show()`
- 查看模式下给窗口加扩展样式 `WS_EX_NOACTIVATE`，切到操作模式时去掉
- 隐藏用 `window.hide()` 即可

### 5.5 两种模式

| | 查看模式（默认） | 操作模式 |
|---|---|---|
| 点击穿透 | `set_ignore_cursor_events(true)` | `false` |
| 焦点 | `WS_EX_NOACTIVATE`，不抢焦点 | 可获得焦点 |
| 拖动 / 缩放窗口 | — | 临时 `set_decorations(true)` 显示原生标题栏，或按住 Alt 拖动 |
| 切换方式 | 第二个钩子热键（如 `F9`），同样只在游戏/悬浮窗前台时生效 | |

> 用"切换原生标题栏"来拖动和缩放窗口，可以**不给远程网站开放任何 IPC 权限**。
> 若想要自定义拖动条（`data-tauri-drag-region`），需要在 capability 里给远程网址开放 `core:window:allow-start-dragging`，权限最小化即可。

### 5.6 透明度与网页精简

- **透明度**：窗口是透明的，在 Rust 里执行 `window.eval("document.documentElement.style.opacity='0.85'")` 即可；
  也可以在 `inject.js` 里放一个页面内滑块，值存 `localStorage`，**完全不需要 IPC**。
- **精简网页**：`inject.css` 隐藏站点头部、页脚、广告、侧边栏等。具体选择器需要打开网站看 DOM 后确定；网站改版后要跟着更新。

### 5.7 安全

- 远程地图网站**不加入任何 capability**（`capabilities/*.json` 里不写 `remote.urls`），它就无法调用 Tauri 命令，等同于一个普通浏览器标签页。
- 所有控制都在 Rust 侧（钩子、托盘）完成，与网页隔离。

### 5.8 托盘与配置

托盘菜单：显示/隐藏、切换模式、透明度（100% / 85% / 70% / 50%）、打开配置文件、重新加载地图、开机启动（可选）、退出。

配置文件（`%APPDATA%\<identifier>\config.json`）：

```json
{
  "mapUrl": "https://map.subnauticawiki.com/",
  "toggleKey": "M",
  "interactKey": "F9",
  "swallowToggleKey": false,
  "gameExe": ["Subnautica2-Win64-Shipping.exe", "Subnautica2.exe"],
  "opacity": 0.85
}
```

---

## 6. macOS 开发 / Windows 使用 的工作流

```mermaid
flowchart LR
    A["Mac：写代码<br/>npm run tauri dev"] -->|"UI、注入、托盘、配置"| B["Mac 上验证<br/>Cmd+Shift+M 模拟切换"]
    A --> C["git push"]
    C --> D["GitHub Actions<br/>windows-latest 编译"]
    D --> E["下载 NSIS 安装包"]
    E --> F["Windows 上实测<br/>钩子 / 前台检测 / 游戏叠加"]
```

### 6.1 条件编译

```rust
// lib.rs
#[cfg(windows)]     mod hook_windows;
#[cfg(not(windows))] mod hotkey_fallback;

// setup 中
#[cfg(windows)]
hook_windows::start(app.handle().clone(), cfg.toggle_vk(), cfg.swallow_toggle_key);
#[cfg(not(windows))]
hotkey_fallback::register(app.handle())?; // Cmd+Shift+M，不判断前台窗口
```

- Mac 上能验证：窗口创建、地图加载、CSS/JS 注入、透明度、托盘、配置读写、模式切换逻辑
- 只能在 Windows 上验证：低级钩子、前台窗口检测、`SW_SHOWNOACTIVATE`、`WS_EX_NOACTIVATE`、实际叠加在游戏上的效果
- 写完 Windows 专属代码后，可以在 Mac 上用 `cargo check --target x86_64-pc-windows-msvc` 做语法和类型检查（需 `rustup target add x86_64-pc-windows-msvc`；纯 `check` 一般不需要链接器）

### 6.2 Windows 打包（推荐 GitHub Actions）

```yaml
# .github/workflows/build-windows.yml
name: build-windows
on:
  workflow_dispatch:
  push:
    tags: ["v*"]

jobs:
  build:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-node@v4
        with: { node-version: 20 }
      - uses: dtolnay/rust-toolchain@stable
      - uses: swatinem/rust-cache@v2
        with: { workspaces: "./src-tauri -> target" }
      - run: npm ci
      - run: npm run tauri build
      - uses: actions/upload-artifact@v4
        with:
          name: subnautica-map-windows
          path: src-tauri/target/release/bundle/**
```

备选：在 Mac 上用 `cargo-xwin` 交叉编译（`npm run tauri build -- --runner cargo-xwin --target x86_64-pc-windows-msvc`），只能产出 NSIS，属于实验性方案。

### 6.3 WebView2

Win10/11 基本都已预装。NSIS 安装包默认的 `webviewInstallMode` 为 `downloadBootstrapper`，缺失时会自动下载安装。

---

## 7. 已知风险与注意事项

| 风险 | 说明 / 对策 |
|---|---|
| 必须用**无边框窗口**模式 | 独占全屏下普通窗口无法叠加到游戏上。游戏设置里改为"无边框窗口 / Borderless" |
| 游戏以管理员权限运行 | UIPI 会让钩子收不到按键。对策：本程序也以管理员运行（正常情况下游戏不需要管理员权限） |
| 钩子回调超时 | 回调里只读原子变量 + post 到主线程，不做 IO / 进程查询 |
| 游戏自身也用 M 键 | 两边会同时触发。对策：改用别的键（F8、`` ` ``），或开启 `swallowToggleKey` |
| 游戏内打字（命名、合作聊天） | 输入 m 也会弹出地图。对策：加一个"暂停热键"的托盘选项 / 热键 |
| 反作弊 | 本方案不注入游戏进程，风险低；若未来游戏加入内核反作弊需要重新评估 |
| 杀毒软件 / SmartScreen | 未签名且带键盘钩子的 exe 可能被误报。对策：开源 + 代码签名（可选），或添加信任 |
| 网站改版 | 注入的 CSS 选择器失效，只影响"精简"效果，不影响基本使用 |
| 多显示器 / 高 DPI | 使用 `tauri-plugin-window-state` 记录位置大小；Tauri 默认支持 Per-Monitor DPI |
| 游戏 exe 名不确定 | 配置成列表，首次在任务管理器中确认 |

---

## 8. 开发里程碑

| 阶段 | 内容 | 在哪验证 |
|---|---|---|
| M0 | `npm create tauri-app@latest` 初始化项目，去掉默认前端 | Mac |
| M1 | 代码创建悬浮窗，加载地图，注入 CSS，透明度 | Mac |
| M2 | macOS 替代热键 + toggle 逻辑；托盘菜单；配置读写 | Mac |
| M3 | `hook_windows.rs`：低级键盘钩子 + 前台窗口检测 | Windows |
| M4 | 查看 / 操作模式：点击穿透、`SW_SHOWNOACTIVATE`、`WS_EX_NOACTIVATE`、拖动缩放 | Windows |
| M5 | window-state、single-instance、GitHub Actions 打包 | CI + Windows |
| M6 | 进游戏实测，调整按键、exe 名、CSS | Windows + 游戏 |

**Windows 实测清单**
- [ ] 游戏在前台时按 M：地图出现，游戏**不失焦**、不暂停
- [ ] 再按 M：地图隐藏
- [ ] 切到记事本按 M：正常输入 m，地图不出现
- [ ] 查看模式下点击地图区域：点击落在游戏上
- [ ] F9 进入操作模式：可拖动、缩放、点击地图；再按 F9 恢复
- [ ] 长按 M 不会反复闪烁
- [ ] `swallowToggleKey=true` 时游戏收不到 M
- [ ] 重启程序后窗口位置、大小、透明度保持
- [ ] 托盘退出后钩子已卸载（键盘无异常）

---

## 9. 后续扩展：实时玩家位置（可选）

```mermaid
flowchart LR
    G["游戏 + UE4SS Lua 模组<br/>定时读取玩家坐标"] -->|"写文件 / 本地 HTTP / WebSocket"| R["Tauri Rust 侧"]
    R -->|"window.eval 注入"| M["地图网页<br/>绘制'我的位置'标记"]
```

- 深海迷航 2 基于 UE5，社区已有 UE4SS 加载器，Lua 脚本可以读取玩家 Pawn 的坐标
- 需要确认：地图网站使用的地图库（是否为 Leaflet 等可注入标记的库），以及游戏坐标到地图坐标的换算关系
- 这一步需要往游戏里装 UE4SS，属于"模组"范畴，与第一版的"纯外部悬浮窗"相互独立
