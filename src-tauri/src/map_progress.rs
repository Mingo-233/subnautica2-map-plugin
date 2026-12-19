//! Personal map data, stored separately from the bundled catalog.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CustomMarker {
    id: i64,
    name: String,
    x: f64,
    y: f64,
    z: Option<f64>,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MapProgress {
    custom_markers: Vec<CustomMarker>,
    visited_keys: Vec<String>,
    exclude_visited: bool,
}

fn progress_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("map-progress.json"))
        .map_err(|err| err.to_string())
}

fn read(path: &Path) -> io::Result<Option<MapProgress>> {
    match fs::read_to_string(path) {
        Ok(data) => serde_json::from_str(&data).map(Some).map_err(io::Error::other),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn write(path: &Path, progress: &MapProgress) -> io::Result<()> {
    let dir = path.parent().expect("map progress has a parent directory");
    fs::create_dir_all(dir)?;
    // Replace the previous file only after the new record is completely written.
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(temp.as_file_mut(), progress)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

#[tauri::command]
pub fn load_map_progress(app: AppHandle) -> Result<Option<MapProgress>, String> {
    read(&progress_path(&app)?).map_err(|err| format!("读取地图记录失败：{err}"))
}

#[tauri::command]
pub fn save_map_progress(app: AppHandle, progress: MapProgress) -> Result<(), String> {
    write(&progress_path(&app)?, &progress).map_err(|err| format!("保存地图记录失败：{err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_survives_reload_and_can_be_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile/map-progress.json");
        assert_eq!(read(&path).unwrap(), None);
        let mut progress: MapProgress = serde_json::from_str(
            r#"{"customMarkers":[{"id":-1,"name":"基地","x":-2000,"y":3500,"z":null}],"visitedKeys":["custom:-1"],"excludeVisited":true}"#,
        ).unwrap();
        write(&path, &progress).unwrap();
        assert_eq!(read(&path).unwrap(), Some(progress));

        progress = MapProgress::default();
        write(&path, &progress).unwrap();
        assert_eq!(read(&path).unwrap(), Some(progress));
    }
}
