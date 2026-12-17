# Subnautica Map Overlay

在《深海迷航 2》上按 **M** 弹出置顶悬浮的地图（Tauri 2，Windows 用）。整体方案见 [DESIGN.md](DESIGN.md)。

> 与 DESIGN.md 的差异：**不再加载任何外部网址**。悬浮窗只显示本地页面 `src/index.html`
> （当前是 loading 骨架屏，之后替换成自己构建的页面）。跳转到非本地 URL 会被拦截，CSP 只允许 `'self'` 资源。

## 开发（macOS）

```bash
npm install
npm run dev            # = tauri dev
```

- macOS 没有低级键盘钩子，用全局快捷键代替：`Cmd+Shift+M` 显示/隐藏，`Cmd+Shift+9` 切换操作模式（随时可用）
- **模拟"游戏在前台才响应"**：`config.json` 的 `macGameApps`（默认 Clash Verge）里的 App 在前台时，直接按 `M` / `F9` 生效，切到别的 App 立即失效。
  与 Windows 的区别：mac 上是动态注册全局快捷键，所以该 App 在前台时收不到 `m`（相当于 `swallowToggleKey: true`）。终端会打印 `foreground: ... game=true/false` 和 `game keys ON/OFF` 便于观察
- 程序只有托盘图标（没有 Dock 图标），透明度、暂停热键、重新加载、退出都在托盘菜单里
- 配置文件：`~/Library/Application Support/com.mingo.subnautica-map/config.json`
  （Windows：`%APPDATA%\com.mingo.subnautica-map\config.json`）

## 接入自己的页面

- 把构建产物放进 `src/`（入口必须是 `index.html`），或把 `tauri.conf.json` 的 `build.frontendDist` 指向你的构建目录
- 所有资源都要本地打包（字体、图片、脚本），CSP 会拦截外部请求；如确有需要，在 `tauri.conf.json > app.security.csp` 里放开
- 页面拿不到任何 Tauri IPC；透明度和模式由 Rust 侧通过注入脚本控制（`window.__snOverlay`），页面不用关心

检查 Windows 专属代码能否编译：

```bash
rustup target add x86_64-pc-windows-msvc
npm run check:win
```

> 如果报 `NotAttempted("llvm-rc")`，说明要编译 Windows 资源文件但缺 `llvm-rc`：
> `brew install llvm` 后把 `$(brew --prefix llvm)/bin` 加到 PATH 即可。

## 打包（Windows）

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

推送 `v*` tag 或手动触发 GitHub Actions 里的 `build-windows`，在 Artifacts 下载 NSIS / MSI 安装包。

## 目录

```
src/index.html                本地页面（当前为 loading 骨架屏占位）
src-tauri/inject/             注入页面的 CSS / JS（透明度、操作模式提示）
src-tauri/src/lib.rs          Builder、插件、setup
src-tauri/src/overlay.rs      悬浮窗：创建、显示/隐藏、查看/操作模式、透明度、外链拦截
src-tauri/src/tray.rs         托盘菜单
src-tauri/src/config.rs       配置读写、按键名 → VK
src-tauri/src/hook_windows.rs Windows 低级键盘钩子 + 前台窗口检测
src-tauri/src/win_util.rs     Win32 小工具（exe 名、WS_EX_NOACTIVATE、不抢焦点显示）
src-tauri/src/hotkey_fallback.rs  macOS 调试用快捷键
scripts/gen_icon.py           生成占位图标（之后 `npx tauri icon scripts/app-icon.png`）
```

## 当前是占位的部分

- `src/index.html` 是 loading 骨架屏，等你的页面替换
- 图标是脚本生成的占位图
- 游戏 exe 名（`gameExe`）待在任务管理器里确认
