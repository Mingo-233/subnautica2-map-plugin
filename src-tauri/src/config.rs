//! Config file: `<app_config_dir>/config.json`
//! (Windows: `%APPDATA%\com.mingo.subnautica-map\config.json`).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::RwLock;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// Key that toggles the overlay (Windows low-level hook). e.g. "M", "F8", "`".
    pub toggle_key: String,
    /// Key that toggles view / interact mode.
    pub interact_key: String,
    /// Swallow the toggle key while the game is in the foreground (game won't see it).
    pub swallow_toggle_key: bool,
    /// Game process exe names (case-insensitive).
    pub game_exe: Vec<String>,
    /// Overlay opacity, 0.1 ..= 1.0
    pub opacity: f64,
    /// macOS testing only: while one of these apps is frontmost, the bare `toggleKey` /
    /// `interactKey` work like on Windows. Matches bundle id or app name (case-insensitive).
    pub mac_game_apps: Vec<String>,
    /// Enable live player position tracking via UE4SS Lua bridge temp JSON.
    pub player_tracking: bool,
    /// Optional Subnautica 2 install directory (or Binaries/Win64 directory).
    pub game_dir: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            toggle_key: "M".into(),
            interact_key: "F9".into(),
            swallow_toggle_key: false,
            game_exe: vec![
                "Subnautica2-Win64-Shipping.exe".into(),
                "Subnautica2-WinGDK-Shipping.exe".into(),
                "Subnautica2.exe".into(),
            ],
            opacity: 1.0,
            mac_game_apps: Vec::new(),
            player_tracking: false,
            game_dir: String::new(),
        }
    }
}

impl Config {
    pub fn clamped_opacity(&self) -> f64 {
        self.opacity.clamp(0.1, 1.0)
    }

    pub fn validate_and_normalize(mut self) -> Result<Self, String> {
        self.toggle_key = self.toggle_key.trim().to_string();
        if key_to_vk(&self.toggle_key).is_none() {
            return Err(format!("不支持的显示/隐藏快捷键：{}", self.toggle_key));
        }

        self.interact_key = self.interact_key.trim().to_string();
        if key_to_vk(&self.interact_key).is_none() {
            return Err(format!("不支持的小地图模式快捷键：{}", self.interact_key));
        }

        if self.toggle_key.eq_ignore_ascii_case(&self.interact_key) {
            return Err("显示/隐藏快捷键与小地图模式快捷键不能相同".into());
        }

        if !self.opacity.is_finite() {
            self.opacity = 1.0;
        }
        self.opacity = self.opacity.clamp(0.1, 1.0);

        self.game_exe = self
            .game_exe
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if self.game_exe.is_empty() {
            return Err("请至少填写一个游戏进程名".into());
        }

        self.mac_game_apps = self
            .mac_game_apps
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        self.game_dir = self.game_dir.trim().to_string();

        Ok(self)
    }

    #[allow(dead_code)]
    pub fn toggle_vk(&self) -> u32 {
        key_to_vk(&self.toggle_key).unwrap_or(0x4D) // 'M'
    }

    #[allow(dead_code)]
    pub fn interact_vk(&self) -> u32 {
        key_to_vk(&self.interact_key).unwrap_or(0x78) // F9
    }
}

pub fn config_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_config_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("config.json")
}

/// Load config; writes defaults if the file does not exist. Never fails —
/// a broken file falls back to defaults (and is left untouched for the user to fix).
pub fn load(app: &AppHandle) -> Config {
    let path = config_path(app);
    let cfg = match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str::<Config>(&s).unwrap_or_else(|e| {
            eprintln!("config parse error ({}): {e}; using defaults", path.display());
            Config::default()
        }),
        Err(_) => {
            let c = Config::default();
            if let Err(e) = save(app, &c) {
                eprintln!("failed to write default config: {e}");
            }
            c
        }
    };
    set_game_exes(&cfg.game_exe);
    cfg
}

pub fn save(app: &AppHandle, cfg: &Config) -> std::io::Result<()> {
    let path = config_path(app);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let s = serde_json::to_string_pretty(cfg).expect("serialize config");
    std::fs::write(path, s)
}

// ---- game exe list, readable from the Win32 hook thread without touching AppState ----

static GAME_EXES: RwLock<Vec<String>> = RwLock::new(Vec::new());

pub fn set_game_exes(list: &[String]) {
    if let Ok(mut g) = GAME_EXES.write() {
        *g = list.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
    }
}

#[allow(dead_code)]
pub fn is_game_exe(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    GAME_EXES
        .read()
        .map(|g| g.contains(&name))
        .unwrap_or(false)
}

/// Map a key name to a Windows virtual-key code.
/// Supports A-Z, 0-9, F1-F24, "`" / "Backquote" / "Tilde", and "0x.." hex literals.
pub fn key_to_vk(key: &str) -> Option<u32> {
    let k = key.trim();
    if let Some(hex) = k.strip_prefix("0x").or_else(|| k.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }
    let upper = k.to_ascii_uppercase();
    if upper.len() == 1 {
        let c = upper.as_bytes()[0];
        return match c {
            b'A'..=b'Z' | b'0'..=b'9' => Some(c as u32),
            b'`' | b'~' => Some(0xC0), // VK_OEM_3
            _ => None,
        };
    }
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1); // VK_F1 = 0x70
        }
    }
    match upper.as_str() {
        "BACKQUOTE" | "TILDE" | "GRAVE" => Some(0xC0),
        "INSERT" => Some(0x2D),
        "HOME" => Some(0x24),
        "PAUSE" => Some(0x13),
        "SCROLLLOCK" => Some(0x91),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vk_mapping() {
        assert_eq!(key_to_vk("M"), Some(0x4D));
        assert_eq!(key_to_vk("m"), Some(0x4D));
        assert_eq!(key_to_vk("F9"), Some(0x78));
        assert_eq!(key_to_vk("F1"), Some(0x70));
        assert_eq!(key_to_vk("`"), Some(0xC0));
        assert_eq!(key_to_vk("0x4D"), Some(0x4D));
        assert_eq!(key_to_vk("F25"), None);
        assert_eq!(key_to_vk("??"), None);
    }

    #[test]
    fn config_defaults_fill_missing_fields() {
        // Unknown legacy fields (e.g. old `mapUrl`) are ignored.
        let c: Config =
            serde_json::from_str(r#"{"opacity":0.5,"mapUrl":"https://x"}"#).unwrap();
        assert_eq!(c.opacity, 0.5);
        assert_eq!(c.toggle_key, "M");
        assert_eq!(Config::default().opacity, 1.0);
    }

    #[test]
    fn config_validation_rejects_invalid_keys_and_duplicates() {
        let mut c = Config::default();
        c.toggle_key = "??".into();
        assert!(c.validate_and_normalize().is_err());

        let mut dup = Config::default();
        dup.interact_key = "m".into();
        assert!(dup.validate_and_normalize().is_err());

        let mut ok = Config::default();
        ok.toggle_key = " F8 ".into();
        ok.opacity = 2.5;
        ok.game_exe = vec!["  Subnautica2.exe  ".into(), "".into()];
        let normalized = ok.validate_and_normalize().unwrap();
        assert_eq!(normalized.toggle_key, "F8");
        assert_eq!(normalized.opacity, 1.0);
        assert_eq!(normalized.game_exe, vec!["Subnautica2.exe"]);
    }
}
