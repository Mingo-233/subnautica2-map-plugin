//! Live player position tracking via UE4SS Lua bridge + temp JSON file.
//!
//! - Steam installation discovery (Windows registry + `libraryfolders.vdf`).
//! - UE4SS detection and `SubnauticaMapBridge` Lua script install / update / removal.
//! - Lightweight background polling of `%TEMP%\subnautica-map-pos.json` while the
//!   overlay is visible and tracking is enabled.

use crate::config::Config;
use crate::overlay;
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub const BRIDGE_MOD_NAME: &str = "SubnauticaMapBridge";
pub const POSITION_FILE_NAME: &str = "subnautica-map-pos.json";
pub const UE4SS_RELEASES_URL: &str = "https://github.com/UE4SS-RE/RE-UE4SS/releases";
const BRIDGE_LUA: &str = include_str!("../bridge/main.lua");
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Last game exe path observed by the Windows foreground hook (if any).
static OBSERVED_GAME_EXE: Mutex<Option<String>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlayerPosition {
    pub x: f64,
    pub y: f64,
    pub z: Option<f64>,
    pub yaw: Option<f64>,
    pub updated_at: Option<u64>,
}

impl PlayerPosition {
    fn is_valid(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.z.is_none_or(f64::is_finite)
            && self.yaw.is_none_or(f64::is_finite)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub enabled: bool,
    pub game_dir: String,
    pub detected_game_dir: Option<String>,
    pub binaries_dir: Option<String>,
    pub ue4ss_installed: bool,
    pub mod_installed: bool,
    pub mod_up_to_date: bool,
    pub position_file: String,
    pub ue4ss_url: &'static str,
}

#[derive(Debug, Clone)]
struct Ue4ssLayout {
    mods_dir: PathBuf,
}

pub fn position_file_path() -> PathBuf {
    std::env::temp_dir().join(POSITION_FILE_NAME)
}

#[allow(dead_code)]
pub fn remember_game_exe_path(path: &str) {
    if let Ok(mut slot) = OBSERVED_GAME_EXE.lock() {
        if slot.as_deref() != Some(path) {
            *slot = Some(path.to_string());
        }
    }
}

fn observed_game_dir() -> Option<PathBuf> {
    let exe_path = OBSERVED_GAME_EXE.lock().ok()?.clone()?;
    let exe = Path::new(&exe_path);
    let bin_dir = exe.parent()?;
    // Walk up from `<root>/Subnautica2/Binaries/Win64` to `<root>` when possible.
    if let Some(root) = bin_dir
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .filter(|p| p.exists())
    {
        return Some(root.to_path_buf());
    }
    Some(bin_dir.to_path_buf())
}

/// Read and parse the current temp JSON position file if valid.
pub fn read_current_position() -> Option<PlayerPosition> {
    let raw = fs::read_to_string(position_file_path()).ok()?;
    parse_position_json(&raw)
}

fn parse_position_json(raw: &str) -> Option<PlayerPosition> {
    let pos: PlayerPosition = serde_json::from_str(raw.trim()).ok()?;
    pos.is_valid().then_some(pos)
}

/// Automatically detect Subnautica 2's install directory (Steam registry + observed exe).
pub fn detect_game_dir() -> Option<PathBuf> {
    if let Some(dir) = detect_steam_game_dir() {
        return Some(dir);
    }
    observed_game_dir()
}

/// Inspect the UE4SS and bridge mod installation status for the given game directory.
pub fn inspect_bridge(enabled: bool, configured_dir: &str) -> BridgeStatus {
    let detected = detect_game_dir();
    let effective_dir = if !configured_dir.trim().is_empty() {
        Some(PathBuf::from(configured_dir.trim()))
    } else {
        detected.clone()
    };

    let binaries_dir = effective_dir.as_deref().and_then(resolve_binaries_dir);
    let layout = binaries_dir.as_deref().and_then(detect_ue4ss_layout);

    let (ue4ss_installed, mod_installed, mod_up_to_date) = match layout {
        Some(ref l) => {
            let script = mod_script_path(&l.mods_dir);
            let installed = script.is_file();
            let up_to_date = installed
                && l.mods_dir.join(BRIDGE_MOD_NAME).join("enabled.txt").is_file()
                && bridge_enabled_in_mods_txt(&l.mods_dir)
                && fs::read_to_string(&script)
                    .map(|content| content == BRIDGE_LUA)
                    .unwrap_or(false);
            (true, installed, up_to_date)
        }
        None => (false, false, false),
    };

    BridgeStatus {
        enabled,
        game_dir: configured_dir.trim().to_string(),
        detected_game_dir: detected.map(|p| p.to_string_lossy().into_owned()),
        binaries_dir: binaries_dir.map(|p| p.to_string_lossy().into_owned()),
        ue4ss_installed,
        mod_installed,
        mod_up_to_date,
        position_file: position_file_path().to_string_lossy().into_owned(),
        ue4ss_url: UE4SS_RELEASES_URL,
    }
}

/// Install or update `SubnauticaMapBridge` inside the game's UE4SS `Mods` directory.
pub fn install_bridge(enabled: bool, configured_dir: &str) -> Result<BridgeStatus, String> {
    let effective_dir = resolve_effective_dir(configured_dir)?;
    let binaries_dir = resolve_binaries_dir(&effective_dir).ok_or_else(|| {
        format!(
            "未在「{}」下找到游戏的 Binaries\\Win64 或 WinGDK 目录，请确认游戏目录是否正确。",
            effective_dir.display()
        )
    })?;
    let layout = detect_ue4ss_layout(&binaries_dir).ok_or_else(|| {
        format!(
            "未在「{}」中检测到 UE4SS。请先安装 UE4SS 后再点击写入联动脚本。",
            binaries_dir.display()
        )
    })?;

    write_bridge_files(&layout.mods_dir)
        .map_err(|e| format!("写入联动脚本失败：{e}"))?;

    Ok(inspect_bridge(enabled, &effective_dir.to_string_lossy()))
}

/// Install the selected UE4SS archive and enable the position bridge in the same directory.
pub fn install_ue4ss_and_bridge(configured_dir: &str, archive: &Path) -> Result<BridgeStatus, String> {
    let effective_dir = resolve_effective_dir(configured_dir)?;
    let binaries_dir = resolve_binaries_dir(&effective_dir)
        .ok_or_else(|| "未找到游戏的 Binaries\\Win64 或 WinGDK 目录，请重新扫描。".to_string())?;
    crate::ue4ss::install_archive(archive, &binaries_dir)
        .map_err(|e| format!("UE4SS 安装失败（{}）：{e}", binaries_dir.display()))?;
    install_bridge(true, &effective_dir.to_string_lossy())
        .map_err(|e| format!("UE4SS 已安装，但定位脚本写入失败：{e}"))
}

/// Remove `SubnauticaMapBridge` from the game's UE4SS `Mods` directory.
pub fn remove_bridge(enabled: bool, configured_dir: &str) -> Result<BridgeStatus, String> {
    let effective_dir = resolve_effective_dir(configured_dir)?;
    let binaries_dir = resolve_binaries_dir(&effective_dir).ok_or_else(|| {
        format!(
            "未在「{}」下找到游戏的 Binaries\\Win64 或 WinGDK 目录。",
            effective_dir.display()
        )
    })?;
    if let Some(layout) = detect_ue4ss_layout(&binaries_dir) {
        let mod_dir = layout.mods_dir.join(BRIDGE_MOD_NAME);
        if mod_dir.exists() {
            fs::remove_dir_all(&mod_dir).map_err(|e| format!("移除联动脚本失败：{e}"))?;
        }
        let _ = remove_from_mods_txt(&layout.mods_dir);
    }

    Ok(inspect_bridge(enabled, &effective_dir.to_string_lossy()))
}

/// On startup, keep an already-installed bridge script up to date when tracking is enabled.
pub fn sync_if_installed(cfg: &Config) {
    if !cfg.player_tracking {
        return;
    }
    let Some(dir) = resolve_effective_dir(&cfg.game_dir).ok() else {
        return;
    };
    let Some(bin_dir) = resolve_binaries_dir(&dir) else {
        return;
    };
    let Some(layout) = detect_ue4ss_layout(&bin_dir) else {
        return;
    };
    let script = mod_script_path(&layout.mods_dir);
    if !script.is_file() {
        return;
    }
    let current = fs::read_to_string(&script).unwrap_or_default();
    if current != BRIDGE_LUA {
        if let Err(err) = write_bridge_files(&layout.mods_dir) {
            eprintln!("failed to auto-update {BRIDGE_MOD_NAME}: {err}");
        } else {
            eprintln!("updated {BRIDGE_MOD_NAME} script at {}", script.display());
        }
    }
}

/// Spawn the lightweight background poller that pushes position updates to the overlay.
pub fn start_polling(app: AppHandle) {
    std::thread::Builder::new()
        .name("pos-poller".into())
        .spawn(move || {
            let path = position_file_path();
            let mut last_raw = String::new();
            let mut was_active = false;

            loop {
                std::thread::sleep(POLL_INTERVAL);

                let tracking = app.state::<AppState>().config().player_tracking;
                let active = tracking && overlay::is_visible(&app);
                if !active {
                    was_active = false;
                    continue;
                }

                let Ok(raw) = fs::read_to_string(&path) else {
                    continue;
                };

                // Re-emit once when becoming active again, otherwise only on file change.
                if was_active && raw == last_raw {
                    continue;
                }

                if let Some(pos) = parse_position_json(&raw) {
                    last_raw = raw;
                    was_active = true;
                    let _ = app.emit_to(overlay::LABEL, "player-position", &pos);
                }
            }
        })
        .expect("spawn position poller");
}

fn resolve_effective_dir(configured_dir: &str) -> Result<PathBuf, String> {
    let trimmed = configured_dir.trim();
    if !trimmed.is_empty() {
        return Ok(PathBuf::from(trimmed));
    }
    detect_game_dir().ok_or_else(|| "未能自动检测到游戏目录，请手动填写《深海迷航 2》安装路径。".into())
}

fn mod_script_path(mods_dir: &Path) -> PathBuf {
    mods_dir
        .join(BRIDGE_MOD_NAME)
        .join("scripts")
        .join("main.lua")
}

fn bridge_enabled_in_mods_txt(mods_dir: &Path) -> bool {
    let mods_txt = mods_dir.join("mods.txt");
    if !mods_txt.is_file() {
        return true;
    }
    fs::read_to_string(mods_txt).is_ok_and(|content| {
        content.lines().any(|line| {
            line.split_once(':').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case(BRIDGE_MOD_NAME) && value.trim() == "1"
            })
        })
    })
}

fn write_bridge_files(mods_dir: &Path) -> std::io::Result<()> {
    let mod_dir = mods_dir.join(BRIDGE_MOD_NAME);
    let scripts_dir = mod_dir.join("scripts");
    fs::create_dir_all(&scripts_dir)?;
    fs::write(scripts_dir.join("main.lua"), BRIDGE_LUA)?;
    fs::write(mod_dir.join("enabled.txt"), "")?;
    ensure_in_mods_txt(mods_dir)?;
    Ok(())
}

/// If a legacy `mods.txt` exists in `mods_dir`, ensure our mod entry is enabled.
fn ensure_in_mods_txt(mods_dir: &Path) -> std::io::Result<()> {
    let mods_txt = mods_dir.join("mods.txt");
    if !mods_txt.is_file() {
        return Ok(());
    }
    let content = fs::read_to_string(&mods_txt)?;
    let mut found = false;
    let mut lines: Vec<String> = content
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if let Some((name, _)) = trimmed.split_once(':') {
                if name.trim().eq_ignore_ascii_case(BRIDGE_MOD_NAME) {
                    found = true;
                    return format!("{BRIDGE_MOD_NAME} : 1");
                }
            }
            line.to_string()
        })
        .collect();
    if !found {
        lines.push(format!("{BRIDGE_MOD_NAME} : 1"));
    }
    let mut out = lines.join("\n");
    out.push('\n');
    fs::write(mods_txt, out)
}

fn remove_from_mods_txt(mods_dir: &Path) -> std::io::Result<()> {
    let mods_txt = mods_dir.join("mods.txt");
    if !mods_txt.is_file() {
        return Ok(());
    }
    let content = fs::read_to_string(&mods_txt)?;
    let lines: Vec<&str> = content
        .lines()
        .filter(|line| {
            line.trim()
                .split_once(':')
                .map(|(name, _)| !name.trim().eq_ignore_ascii_case(BRIDGE_MOD_NAME))
                .unwrap_or(true)
        })
        .collect();
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    fs::write(mods_txt, out)
}

/// Resolve the game's `Binaries/Win64` or `Binaries/WinGDK` directory from either
/// the game root, `Subnautica2/`, `Binaries/`, `Win64/`, or an `.exe` path.
fn resolve_binaries_dir(input: &Path) -> Option<PathBuf> {
    let base = if input.is_file() {
        input.parent()?
    } else {
        input
    };
    if !base.is_dir() {
        return None;
    }

    // Already pointing directly at Win64 / WinGDK (or contains ue4ss / Mods / shipping exe).
    if is_binaries_leaf(base) {
        return Some(base.to_path_buf());
    }

    let candidates = [
        base.join("Subnautica2").join("Binaries").join("Win64"),
        base.join("Subnautica2").join("Binaries").join("WinGDK"),
        base.join("Binaries").join("Win64"),
        base.join("Binaries").join("WinGDK"),
        base.join("Win64"),
        base.join("WinGDK"),
    ];
    candidates.into_iter().find(|p| p.is_dir())
}

fn is_binaries_leaf(dir: &Path) -> bool {
    let leaf = dir
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    matches!(leaf.as_deref(), Some("win64" | "wingdk"))
        || dir.join("ue4ss").is_dir()
        || dir.join("UE4SS.dll").is_file()
}

fn detect_ue4ss_layout(binaries_dir: &Path) -> Option<Ue4ssLayout> {
    // Modern UE4SS layout: `<Win64>/ue4ss/Mods`
    let ue4ss_dir = binaries_dir.join("ue4ss");
    if binaries_dir.join("dwmapi.dll").is_file()
        && ue4ss_dir.join("UE4SS.dll").is_file()
        && ue4ss_dir.join("UE4SS-settings.ini").is_file()
    {
        return Some(Ue4ssLayout {
            mods_dir: ue4ss_dir.join("Mods"),
        });
    }
    // Legacy UE4SS layout: `<Win64>/Mods` alongside the UE4SS DLL.
    let legacy_mods = binaries_dir.join("Mods");
    if legacy_mods.is_dir()
        && binaries_dir.join("UE4SS.dll").is_file()
    {
        return Some(Ue4ssLayout {
            mods_dir: legacy_mods,
        });
    }
    None
}

// ---- Steam discovery (Windows registry + libraryfolders.vdf) ----

fn detect_steam_game_dir() -> Option<PathBuf> {
    let steam_root = find_steam_root()?;
    find_game_in_steam_root(&steam_root)
}

#[cfg(windows)]
fn find_steam_root() -> Option<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, REG_VALUE_TYPE,
    };

    fn read_reg_string(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
        let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let value_w: Vec<u16> = value_name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();
        let open_res = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(subkey_w.as_ptr()),
                Some(0),
                KEY_READ,
                &mut hkey,
            )
        };
        if open_res.is_err() {
            return None;
        }

        let mut value_type = REG_VALUE_TYPE::default();
        let mut byte_len: u32 = 0;
        let size_res = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(value_w.as_ptr()),
                None,
                Some(&mut value_type),
                None,
                Some(&mut byte_len),
            )
        };
        if size_res.is_err() || value_type != REG_SZ || byte_len == 0 {
            unsafe {
                let _ = RegCloseKey(hkey);
            }
            return None;
        }

        let mut buf = vec![0u8; byte_len as usize];
        let read_res = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(value_w.as_ptr()),
                None,
                Some(&mut value_type),
                Some(buf.as_mut_ptr()),
                Some(&mut byte_len),
            )
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if read_res.is_err() {
            return None;
        }

        let u16s: Vec<u16> = buf[..byte_len as usize]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&ch| ch != 0)
            .collect();
        let s = String::from_utf16_lossy(&u16s).trim().to_string();
        (!s.is_empty()).then_some(s)
    }

    let candidates = [
        (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
    ];

    for (root, subkey, name) in candidates {
        if let Some(path) = read_reg_string(root, subkey, name) {
            let p = PathBuf::from(path);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn find_steam_root() -> Option<PathBuf> {
    None
}

fn find_game_in_steam_root(steam_root: &Path) -> Option<PathBuf> {
    let mut libraries = vec![steam_root.to_path_buf()];
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(content) = fs::read_to_string(&vdf_path) {
        for lib in parse_vdf_library_paths(&content) {
            let p = PathBuf::from(lib);
            if !libraries.iter().any(|existing| existing == &p) {
                libraries.push(p);
            }
        }
    }

    for lib in &libraries {
        let steamapps = lib.join("steamapps");
        // First check appmanifest_*.acf for an exact installdir match.
        if let Some(dir) = find_game_via_appmanifests(&steamapps) {
            return Some(dir);
        }
        // Fallback: common folder names.
        for name in ["Subnautica 2", "Subnautica2"] {
            let candidate = steamapps.join("common").join(name);
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_game_via_appmanifests(steamapps: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(steamapps).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(install_dir) = parse_subnautica2_installdir(&content) {
            let candidate = steamapps.join("common").join(install_dir);
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Extract `"path"` values from Steam's `libraryfolders.vdf`.
fn parse_vdf_library_paths(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in content.lines() {
        if let Some((key, val)) = parse_vdf_kv(line) {
            if key.eq_ignore_ascii_case("path") && !val.is_empty() {
                out.push(val);
            }
        }
    }
    out
}

/// If an `appmanifest_*.acf` describes Subnautica 2, return its `"installdir"`.
fn parse_subnautica2_installdir(content: &str) -> Option<String> {
    let mut is_sn2 = false;
    let mut installdir = None;
    for line in content.lines() {
        if let Some((key, val)) = parse_vdf_kv(line) {
            if key.eq_ignore_ascii_case("name") {
                let lower = val.to_ascii_lowercase();
                if lower.contains("subnautica 2") || lower == "subnautica2" {
                    is_sn2 = true;
                }
            } else if key.eq_ignore_ascii_case("installdir") && !val.is_empty() {
                installdir = Some(val);
            }
        }
    }
    is_sn2.then_some(installdir).flatten()
}

/// Parse a single VDF line of the form `"key" "value"` (with `\\` unescaping).
fn parse_vdf_kv(line: &str) -> Option<(String, String)> {
    let mut parts = Vec::with_capacity(2);
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            let mut buf = String::new();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(next) = chars.next() {
                        buf.push(next);
                    }
                } else if c == '"' {
                    break;
                } else {
                    buf.push(c);
                }
            }
            parts.push(buf);
            if parts.len() == 2 {
                break;
            }
        }
    }
    if parts.len() == 2 {
        Some((parts.remove(0), parts.remove(0)))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("sn-map-test-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_vdf_library_paths_and_unescapes() {
        let vdf = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
    }
    "1"
    {
        "path"      "D:\\Games\\SteamLibrary"
    }
}
"#;
        assert_eq!(
            parse_vdf_library_paths(vdf),
            vec![
                r"C:\Program Files (x86)\Steam".to_string(),
                r"D:\Games\SteamLibrary".to_string()
            ]
        );
    }

    #[test]
    fn parses_subnautica2_manifest() {
        let acf = r#"
"AppState"
{
    "appid"         "1962700"
    "name"          "Subnautica 2"
    "installdir"    "Subnautica 2"
}
"#;
        assert_eq!(
            parse_subnautica2_installdir(acf),
            Some("Subnautica 2".to_string())
        );

        let other = r#"
"AppState"
{
    "name"          "Subnautica"
    "installdir"    "Subnautica"
}
"#;
        assert_eq!(parse_subnautica2_installdir(other), None);
    }

    #[test]
    fn parses_player_position_json() {
        let ok = parse_position_json(r#"{"x":-1200.5,"y":3400.2,"z":-85.0,"yaw":90.5,"updatedAt":123}"#);
        assert_eq!(
            ok,
            Some(PlayerPosition {
                x: -1200.5,
                y: 3400.2,
                z: Some(-85.0),
                yaw: Some(90.5),
                updated_at: Some(123),
            })
        );
        assert!(parse_position_json(r#"{"x":10,"y":20}"#).is_some());
        assert!(parse_position_json(r#"{"x":"bad"}"#).is_none());
    }

    #[test]
    fn install_and_remove_bridge_roundtrip() {
        let root = unique_temp_dir("bridge");
        let ue4ss = root.join("Subnautica2").join("Binaries").join("Win64").join("ue4ss");
        fs::create_dir_all(&ue4ss).unwrap();
        fs::write(ue4ss.join("UE4SS.dll"), "test").unwrap();
        fs::write(ue4ss.join("UE4SS-settings.ini"), "GuiConsoleEnabled = 0").unwrap();
        fs::write(ue4ss.parent().unwrap().join("dwmapi.dll"), "test").unwrap();

        let root_str = root.to_string_lossy().into_owned();
        let before = inspect_bridge(true, &root_str);
        assert!(before.ue4ss_installed);
        assert!(!before.mod_installed);

        let after = install_bridge(true, &root_str).unwrap();
        assert!(after.mod_installed);
        assert!(after.mod_up_to_date);
        assert!(ue4ss.join("Mods").join(BRIDGE_MOD_NAME).join("enabled.txt").is_file());

        let removed = remove_bridge(true, &root_str).unwrap();
        assert!(removed.ue4ss_installed);
        assert!(!removed.mod_installed);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn incomplete_ue4ss_blocks_position_bridge_installation() {
        let root = tempfile::tempdir().unwrap();
        let binaries = root.path().join("Subnautica2/Binaries/Win64");
        let ue4ss = binaries.join("ue4ss");
        fs::create_dir_all(&ue4ss).unwrap();
        let game_dir = root.path().to_string_lossy();

        assert!(!inspect_bridge(true, &game_dir).ue4ss_installed);
        assert!(install_bridge(true, &game_dir).is_err());

        fs::write(ue4ss.join("UE4SS.dll"), "test").unwrap();
        fs::write(ue4ss.join("UE4SS-settings.ini"), "GuiConsoleEnabled = 0").unwrap();
        assert!(!inspect_bridge(true, &game_dir).ue4ss_installed);
        assert!(install_bridge(true, &game_dir).is_err());
        assert!(!ue4ss.join("Mods").exists());

        fs::write(binaries.join("dwmapi.dll"), "test").unwrap();
        assert!(inspect_bridge(true, &game_dir).ue4ss_installed);
        assert!(install_bridge(true, &game_dir).unwrap().mod_up_to_date);
    }

    #[test]
    fn install_ue4ss_package_and_bridge() {
        let archive = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tools/ue4ss/UE4SS_v4.0.0.zip");
        for platform in ["Win64", "WinGDK"] {
            let root = tempfile::tempdir().unwrap();
            let binaries = root.path().join("Subnautica2/Binaries").join(platform);
            fs::create_dir_all(&binaries).unwrap();
            let game_dir = root.path().to_string_lossy();
            let status = install_ue4ss_and_bridge(&game_dir, &archive).unwrap();
            assert!(status.ue4ss_installed && status.mod_up_to_date);
            assert!(binaries.join("dwmapi.dll").is_file());
            assert!(binaries.join("ue4ss/UE4SS.dll").is_file());

            // Reinstall an existing copy with a previously enabled GUI and custom mods.
            let ini = binaries.join("ue4ss/UE4SS-settings.ini");
            let content = fs::read_to_string(&ini).unwrap();
            assert!(content.contains("GuiConsoleEnabled = 0"));
            fs::write(&ini, content.replace("GuiConsoleEnabled = 0", "GuiConsoleEnabled = 1") + "; custom setting\r\n").unwrap();
            let mods = binaries.join("ue4ss/Mods/mods.txt");
            fs::write(&mods, "CustomMod : 1\n").unwrap();
            let status = install_ue4ss_and_bridge(&game_dir, &archive).unwrap();
            assert!(status.mod_up_to_date);
            let content = fs::read_to_string(&ini).unwrap();
            assert!(content.contains("GuiConsoleEnabled = 0\r\n"));
            assert!(content.contains("; custom setting\r\n"));
            assert!(!content.contains("GuiConsoleEnabled = 1"));
            assert!(fs::read_to_string(&mods).unwrap().contains("CustomMod : 1"));
        }
    }
}
