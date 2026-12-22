# AGENTS.md

Guidelines for AI coding agents working in this repository.

## Project Overview

**Subnautica Map Overlay** is a Tauri 2 desktop overlay for *Subnautica 2* (developed on macOS, targeted at Windows 10/11). It renders an offline Leaflet interactive map (`src/` + `public/map/`) on top of the game window, controlled via a Windows low-level keyboard hook (`WH_KEYBOARD_LL`), with optional real-time player position via a UE4SS Lua bridge.

## Architecture & Key Paths

- `index.html`, `src/`: Vite + Leaflet offline interactive map UI (filtering, search, A/B distance measurement, custom markers, visited tracking, live player marker, settings).
- `public/map/`: Offline terrain WebP, `points.json`, and upstream license (`UNLICENSE`).
- `src-tauri/src/`:
  - `lib.rs`: Tauri builder, plugins, setup, IPC commands.
  - `overlay.rs`: Overlay window creation, show/hide, minimap (click-through) vs interactive mode, opacity, focus handoff.
  - `hook_windows.rs` / `win_util.rs`: Windows-only (`#[cfg(windows)]`) `WH_KEYBOARD_LL` hook, foreground window detection, process exe lookup.
  - `hotkey_fallback.rs` / `foreground_mac.rs`: macOS-only (`#[cfg(not(windows))]`) development shortcuts and foreground app simulation.
  - `config.rs`, `state.rs`: Persistent app config (`config.json`) and shared runtime state.
  - `map_progress.rs`: Persistent custom markers and visited points (`map-progress.json`).
  - `ue4ss.rs`, `player_position.rs`: Steam/game directory discovery, UE4SS zip extraction, `SubnauticaMapBridge` Lua script deployment, and `%TEMP%/subnautica-map-pos.json` polling.
  - `tray.rs`: System tray menu.
- `src-tauri/inject/`: Injected CSS/JS for opacity and mode indicator.
- `src-tauri/bridge/main.lua`: Embedded UE4SS Lua script for player coordinates.
- `tools/ue4ss/`: Reference `UE4SS_v4.0.0.zip` and instructions (not bundled into the installer).
- `.github/workflows/build-windows.yml`: Windows CI build, Rust unit tests, NSIS bundling, and GitHub Release publishing on `v*` tags.

## Common Commands

```bash
# Install frontend dependencies (Node.js 20.19+ or 22.12+)
npm ci

# Run Tauri app in dev mode (macOS)
npm run dev

# Run map frontend only in browser (http://127.0.0.1:5173)
npm run dev:map

# Build map frontend to dist/
npm run build:map

# Type-check Windows-specific Rust code from macOS
npm run check:win

# Run Rust unit tests
cd src-tauri && cargo test --lib

# Cross-compile Windows NSIS installer from macOS (requires cargo-xwin, llvm, lld, nsis)
npm run build:win
```

## Development Conventions & Constraints

- **Platform guards**: Keep Win32 APIs strictly behind `#[cfg(windows)]` and macOS fallbacks behind `#[cfg(not(windows))]`. After editing Rust code, run both `cargo test --lib` and `npm run check:win` when possible.
- **Hook callback safety**: Never perform file I/O, heavy work, or process queries directly inside the `WH_KEYBOARD_LL` callback; read atomics and dispatch to the main thread.
- **No silent game modification**: Never bundle UE4SS DLLs into the app installer and never write to the game directory unless the user explicitly triggers it in Settings.
- **Data attribution**: Preserve map and point-of-interest attribution/licenses in `MAP.md` and `public/map/UNLICENSE`.
- **Release versioning**: When bumping versions, keep `package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml` in sync.
