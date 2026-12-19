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
- 按 M 在游戏上方打开地图并进入操作模式，再按 M 收起地图并回到游戏
- M 在游戏或地图窗口前台时生效，其他应用正常接收按键
- 两种模式：
  - **小地图模式**：鼠标点击穿透，不抢游戏焦点，启用实时定位后自动跟随玩家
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
        LL -->|"M 按下 且 游戏或地图在前台"| MAIN["Tauri 主线程<br/>toggle overlay"]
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
| 打包 | GitHub Actions `windows-latest` 产出带应用数据删除选项的 NSIS 安装包 |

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
        .visible(false)      // 等待 setup 完成后显示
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

[Windows 热键处理](src-tauri/src/hook_windows.rs)在专用线程安装 `WH_KEYBOARD_LL` 和 `EVENT_SYSTEM_FOREGROUND`，并运行消息循环。前台事件缓存最近匹配的窗口句柄，供 `swallowToggleKey` 使用。

首次按下配置键时，键盘回调记录当前 `GetForegroundWindow()` 并将操作投递到主线程。主线程确认该窗口仍在前台，并检查窗口或其根所有者是否属于 `gameExe`，或是否为地图悬浮窗。`exe_name_of` 通过 `GetWindowThreadProcessId`、`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` 和 `QueryFullProcessImageNameW` 获取进程文件名，匹配时忽略大小写。

### 5.4 显示窗口与交接焦点

Windows 上启动已安装程序时，初始化完成后立即显示并聚焦操作模式的地图主界面。程序已有运行实例时，再次启动会显示该实例的主界面。

Windows 上按 M 打开地图时，先开启操作模式，再显示并聚焦地图。地图取得前台焦点后，解除游戏留下的光标活动范围限制。收起地图或切换到小地图模式时，如果地图仍在前台，焦点交回之前的游戏窗口。切到其他应用时，游戏上方的地图自动隐藏。托盘菜单提供单独的「显示地图」和「隐藏地图」入口。

### 5.5 两种模式

| | 小地图模式 | 操作模式（M 打开时） |
|---|---|---|
| 点击穿透 | `set_ignore_cursor_events(true)` | `false` |
| 焦点 | `set_focusable(false)` | 可获得焦点 |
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
- 只能在 Windows 上验证：低级钩子、前台窗口检测、显示时的焦点行为、实际叠加在游戏上的效果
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
| M4 | 小地图 / 操作模式：点击穿透、焦点、拖动缩放 | Windows |
| M5 | window-state、single-instance、GitHub Actions 打包 | CI + Windows |
| M6 | 进游戏实测，调整按键、exe 名、CSS | Windows + 游戏 |

**Windows 实测清单**
- [ ] 安装后启动程序：地图主界面直接显示，且可拖动、缩放并点击
- [ ] 游戏捕获鼠标时按 M：地图出现，鼠标可以拖动、缩放并点击地图
- [ ] 再按 M：地图隐藏，游戏恢复键鼠输入
- [ ] 切到桌面：游戏上方的地图自动隐藏
- [ ] 点击托盘菜单的「隐藏地图」：地图隐藏
- [ ] 切到记事本按 M：正常输入 m，地图不出现
- [ ] 小地图模式下点击地图区域：点击落在游戏上
- [ ] F9 切到小地图模式：地图仍然显示，键鼠回到游戏；再按 F9 可操作地图
- [ ] 长按 M 不会反复闪烁
- [ ] `swallowToggleKey=true` 时游戏收不到 M
- [ ] 重启程序后窗口位置、大小、透明度保持
- [ ] 托盘退出后钩子已卸载（键盘无异常）

---

## 9. 后续扩展：实时玩家位置（可选）

本地悬浮窗已切换为自研 Leaflet 离线地图（[src/main.js](src/main.js)，使用 `L.CRS.Simple` 与游戏世界笛卡尔坐标 `toMap = ({ x, y }) => L.latLng(-y, x)`），实时定位作为**可选增强功能**独立叠加，不影响纯外部悬浮窗模式。

```mermaid
flowchart LR
    G["游戏 + UE4SS Lua 脚本<br/>SubnauticaMapBridge/scripts/main.lua"] -->|"节流写入临时 JSON"| F["%TEMP%\\subnautica-map-pos.json"]
    F -->|"悬浮窗显示时每 250ms 轮询"| R["Tauri Rust 侧"]
    R -->|"Tauri Event 推送"| M["本地 Leaflet 地图<br/>玩家标记 + 朝向 + 深度"]
```

### 9.1 脚本部署与游戏目录定位

- **UE4SS 本体不内置、不代下**：不打包第三方 DLL，避免安装包膨胀、杀软误报及版本滞后。打开实时定位开关时自动扫描游戏目录并写入定位脚本；未安装 UE4SS 时提供官方下载地址。用户可点击「自动解压安装 UE4SS」选择本地 `UE4SS_v4.0.0.zip`，程序将 `dwmapi.dll` 和 `ue4ss` 文件夹解压到游戏的二进制目录，设置 `GuiConsoleEnabled = 0` 并写入定位脚本。
- **游戏目录定位**：
  1. 优先自动扫描 Windows Steam 注册表并解析 `libraryfolders.vdf`，定位《深海迷航 2》的 `Binaries\Win64`（或 `WinGDK`）目录；
  2. 游戏运行过时，可通过 [win_util.rs](src-tauri/src/win_util.rs) 获取的完整 exe 路径自动记忆目录；
  3. 已配置的 `gameDir` 仍可用于非 Steam 安装目录，自动扫描和脚本写入也可在开启定位后手动重试。
- **写入与生效时机**：
  - 设置页面按扫描游戏目录、安装 UE4SS、写入定位脚本的顺序解锁按钮；UE4SS 已安装时直接允许写入脚本。Windows 下确认脚本已就绪后才能保存启用实时定位的设置。
  - 仅在用户在设置中主动开启「实时定位」时写入，不静默修改游戏目录。
  - 将通过 `include_str!` 内置的 Lua 脚本写入 `<Binaries>/<Win64|WinGDK>/ue4ss/Mods/SubnauticaMapBridge/scripts/main.lua`（并写入 `enabled.txt`）。
  - **游戏未启动时开启**：下次启动游戏直接生效，无需重启；**游戏运行中开启**：提示用户重启游戏后生效。
  - 后续软件升级时，如已启用且检测到旧版 `SubnauticaMapBridge`，自动同步更新脚本。

### 9.2 通信协议与读写策略

- **为何选择临时 JSON 文件**：UE4SS 内置标准 Lua 环境默认不含 `luasocket`/HTTP 库，使用标准库 `io.open` 写临时文件零依赖、最稳定，也便于在 macOS 上用本地模拟文件调试。
- **文件路径**：Windows 为 `%TEMP%\subnautica-map-pos.json`（macOS 调试对应 `$TMPDIR/subnautica-map-pos.json`）。
- **JSON 格式**：
  ```json
  {
    "x": -1234.5,
    "y": 3456.7,
    "z": -85.2,
    "yaw": 120.5,
    "updatedAt": 1734500000
  }
  ```
- **写入节流与容错**：
  - Lua 侧每 **250~500ms** 采样一次，仅在位移超过 **0.5 m** 或朝向变化超过 **3°** 时才通过 `io.open(path, "w")` 一次性写入并关闭（Windows 下 `os.rename` 无法原子覆盖已存在文件，故直接覆盖写）。
  - Rust 侧仅在**悬浮窗可见且实时定位已开启**时每 **250ms** 轻量轮询该文件；若极偶尔遇到文件占用或半写入导致解析失败，直接忽略该帧等待下次轮询。

### 9.3 地图前端展示

- 在 Leaflet 上渲染高对比玫红色圆形玩家标记（带朝向箭头和动态扩散光圈，位于点位图标上层）与当前深度/坐标信息；
- 提供「定位到玩家 / 跟随玩家」开关，用户手动拖动地图时自动取消跟随；
- 启用实时定位时，切换到小地图模式会自动缩放至玩家附近（Leaflet 缩放级别 -0.5），并随坐标更新保持玩家居中。首次坐标尚未到达时，在收到坐标后自动定位。回到操作模式后恢复手动跟随开关的状态；
- 若长时间未收到新坐标或文件不存在，标记灰显/隐藏并在状态栏提示“等待游戏坐标”。

### 9.4 Windows 实机待验证清单

- [ ] 确认当前版本《深海迷航 2》能正常加载 UE4SS，核实 `Win64` / `WinGDK` 目录及 Mod 启用方式（`enabled.txt` / `mods.txt`）
- [ ] 验证主菜单、读档、游泳、进出基地、驾驶载具等状态下读取 `PlayerController` / `Pawn` / `PlayerCameraManager` 坐标与朝向不会报错或卡点
- [ ] 对照 2~3 个已知地标（如救生舱）校准 UE5 坐标到地图坐标的单位换算（默认按厘米 `÷ 100` 转米）、轴向正负号及 `yaw` 零度方向
