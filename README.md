# Subnautica Map Overlay

在《深海迷航 2》上按 **M** 弹出置顶悬浮的离线互动地图（Tauri 2，Windows 用）。

- **玩家使用指南**：安装、快捷键、小地图模式与实时定位配置见 [使用指南 (GUIDE.md)](GUIDE.md)
- **地图功能与数据来源**：分类筛选、中英文搜索、A/B 测距、自定义标记、已去过记录见 [地图说明 (MAP.md)](MAP.md)

## 开发（macOS）

需要 Rust 工具链，以及 Node.js 20.19+ 或 22.12+。

```bash
npm ci
npm run dev            # = tauri dev
```

- macOS 没有低级键盘钩子，用全局快捷键代替：`Cmd+Shift+M` 显示/隐藏，`Cmd+Shift+9` 切换操作模式（随时可用）
- 如需模拟游戏前台行为，可在 `config.json` 的 `macGameApps` 中指定测试应用。指定的应用在前台时，直接按 `M` / `F9` 生效，切到别的应用即失效。
  与 Windows 的区别：mac 上是动态注册全局快捷键，所以该 App 在前台时收不到 `m`（相当于 `swallowToggleKey: true`）。终端会打印 `foreground: ... game=true/false` 和 `game keys ON/OFF` 便于观察
- 程序只有托盘图标（没有 Dock 图标），透明度、暂停热键、重新加载、退出都在托盘菜单里
- 配置文件：`~/Library/Application Support/com.mingo.subnautica-map/config.json`
  （Windows：`%APPDATA%\com.mingo.subnautica-map\config.json`）

## 地图前端

- `npm run dev:map` 在浏览器里启动 Vite 地图开发服务。
- Tauri 开发和打包时自动构建地图到 `dist/`，并从该目录加载入口和资源。
- 悬浮窗的透明度和鼠标交互模式由 Rust 注入脚本控制。

检查 Windows 专属代码能否编译：

```bash
rustup target add x86_64-pc-windows-msvc
npm run check:win
```

> 如果报 `NotAttempted("llvm-rc")`，说明要编译 Windows 资源文件但缺 `llvm-rc`：
> `brew install llvm` 后把 `$(brew --prefix llvm)/bin` 加到 PATH 即可。

## 打包（Windows）

Windows 默认匹配《深海迷航 2》的 `Subnautica2-Win64-Shipping.exe`、`Subnautica2-WinGDK-Shipping.exe` 和 `Subnautica2.exe`。安装后启动程序会直接打开可操作的地图主界面。切回游戏后，按 `M` 可以打开或收起地图。想让地图留在屏幕上并继续控制游戏时，按 `F9` 切换到小地图模式，鼠标操作会直接传给游戏。启用实时定位后，小地图会自动缩放到玩家附近并随玩家移动。再次按 `F9` 可恢复地图操作。

切到其他应用时，游戏上方的地图会自动收起。也可以通过系统托盘菜单里的「隐藏地图」直接收起窗口。

### 方式一：在 macOS 上本地交叉编译（推荐，产出单个 NSIS `.exe` 安装包）

首次在当前机器上安装工具链：

```bash
rustup target add x86_64-pc-windows-msvc
brew install llvm lld nsis
cargo install --locked cargo-xwin
```

执行打包：

```bash
npm run build:win
```

- 首次运行会自动下载并缓存 MSVC CRT 和 Windows SDK（缓存位于 `~/Library/Caches/cargo-xwin`），后续增量打包很快
- 脚本会自动将 `$(brew --prefix llvm)/bin` 加入 `PATH`，无需手动修改环境变量
- 产物路径：`src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Subnautica Map_<version>_x64-setup.exe`（复制到 Windows 双击安装即可）

### 方式二：GitHub Actions

推送 `v*` tag 或手动触发 GitHub Actions 里的 `build-windows`，在 Artifacts 下载 NSIS 安装包。

Windows 卸载时默认保留应用数据，包括自定义标记、已去过记录和设置。重新安装后可继续使用。若要彻底删除本地应用数据，请在卸载确认页勾选「删除应用程序数据」。

## 目录

```
GUIDE.md                          玩家使用指南
MAP.md                            地图功能与数据来源说明
AGENTS.md                         AI 编码助手项目说明
index.html                        互动地图入口
src/                              地图逻辑、点位、测距、实时定位与设置界面
public/map/                       离线地形与点位数据
tools/ue4ss/                      UE4SS 安装包与说明（不打入应用安装包）
src-tauri/inject/                 注入页面的 CSS / JS（透明度、操作模式提示）
src-tauri/bridge/main.lua         UE4SS 玩家坐标采集脚本
src-tauri/src/lib.rs              Builder、插件、setup 与 Tauri 命令
src-tauri/src/overlay.rs          悬浮窗：创建、显示/隐藏、小地图/操作模式、透明度
src-tauri/src/tray.rs             托盘菜单
src-tauri/src/config.rs           配置读写、按键名 → VK
src-tauri/src/state.rs            运行时共享状态
src-tauri/src/map_progress.rs     自定义标记与已去过点位持久化
src-tauri/src/ue4ss.rs            游戏目录扫描、UE4SS 解压安装与脚本写入
src-tauri/src/player_position.rs  实时玩家坐标轮询与事件推送
src-tauri/src/hook_windows.rs     Windows 低级键盘钩子 + 前台窗口检测
src-tauri/src/win_util.rs         从 Win32 窗口查询进程 exe 名与路径
src-tauri/src/foreground_mac.rs   macOS 调试用前台应用检测
src-tauri/src/hotkey_fallback.rs  macOS 调试用快捷键
scripts/import-map.py             底图与点位快照更新脚本
scripts/gen_icon.py               生成占位图标（之后 `npx tauri icon scripts/app-icon.png`）
```

## 当前是占位的部分

- 图标是脚本生成的占位图
