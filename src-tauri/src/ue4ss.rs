use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Component, Path};

const SETTINGS: &str = "ue4ss/UE4SS-settings.ini";
const MOD_LIST: &str = "ue4ss/Mods/mods.txt";

/// Validate and extract the entire package before changing any installed files.
pub fn install_archive(archive: &Path, binaries_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let staging = tempfile::tempdir_in(binaries_dir)?;
    let root = staging.path();
    let mut zip = zip::ZipArchive::new(File::open(archive)?)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let relative = entry.enclosed_name().ok_or("压缩包包含不安全的文件路径")?;
        if entry.is_symlink() || relative.components().any(|part| {
            !matches!(part, Component::Normal(name) if !name.to_string_lossy().contains([':', '\\']))
        }) {
            return Err("压缩包包含不安全的文件路径".into());
        }
        if relative != Path::new("dwmapi.dll") && !relative.starts_with("ue4ss") {
            continue;
        }
        let target = root.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(target)?;
        } else if entry.is_file() {
            fs::create_dir_all(target.parent().ok_or("压缩包路径无效")?)?;
            let mut output = File::options().write(true).create_new(true).open(target)?;
            io::copy(&mut entry, &mut output)?;
        }
    }

    for required in ["dwmapi.dll", "ue4ss/UE4SS.dll", SETTINGS] {
        if !root.join(required).is_file() {
            return Err(format!("压缩包缺少 {required}，请选择 UE4SS_v4.0.0.zip").into());
        }
    }

    // Check destination types before merging, including the existing configuration paths.
    validate_destination(&root.join("ue4ss"), &binaries_dir.join("ue4ss"))?;
    validate_destination(&root.join("dwmapi.dll"), &binaries_dir.join("dwmapi.dll"))?;

    // Keep user settings and enabled mods when reinstalling UE4SS.
    for relative in [SETTINGS, MOD_LIST] {
        let installed = binaries_dir.join(relative);
        if installed.is_file() && root.join(relative).is_file() {
            fs::copy(installed, root.join(relative))?;
        }
    }
    let settings = root.join(SETTINGS);
    let content = fs::read_to_string(&settings)?;
    fs::write(settings, disable_gui_console(&content)?)?;

    // Move complete files on the same volume. Install the loader DLL last.
    merge_files(&root.join("ue4ss"), &binaries_dir.join("ue4ss"))?;
    merge_files(&root.join("dwmapi.dll"), &binaries_dir.join("dwmapi.dll"))?;
    Ok(())
}

fn disable_gui_console(content: &str) -> Result<String, &'static str> {
    let mut found = false;
    let mut result = String::with_capacity(content.len());
    for line in content.split_inclusive('\n') {
        if line.split_once('=').is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("GuiConsoleEnabled")) {
            found = true;
            result.push_str("GuiConsoleEnabled = 0");
            if line.ends_with("\r\n") {
                result.push_str("\r\n");
            } else if line.ends_with('\n') {
                result.push('\n');
            }
        } else {
            result.push_str(line);
        }
    }
    if !found {
        return Err("UE4SS-settings.ini 中缺少 GuiConsoleEnabled 配置项");
    }
    Ok(result)
}

fn validate_destination(source: &Path, target: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(target) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let file_type = metadata.file_type();
    if (source.is_dir() && !file_type.is_dir()) || (source.is_file() && !file_type.is_file()) {
        return Err(io::Error::new(ErrorKind::InvalidData, format!("目标路径类型冲突：{}", target.display())));
    }
    if source.is_dir() {
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            validate_destination(&entry.path(), &target.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn merge_files(source: &Path, target: &Path) -> io::Result<()> {
    if source.is_dir() && target.is_dir() {
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            merge_files(&entry.path(), &target.join(entry.file_name()))?;
        }
    } else {
        fs::rename(source, target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn rejects_incomplete_archive_before_installing_files() {
        let root = tempfile::tempdir().unwrap();
        let archive = root.path().join("invalid.zip");
        let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
        zip.start_file("dwmapi.dll", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"test").unwrap();
        zip.finish().unwrap();
        let binaries = root.path().join("Win64");
        fs::create_dir(&binaries).unwrap();

        assert!(install_archive(&archive, &binaries).is_err());
        assert_eq!(fs::read_dir(&binaries).unwrap().count(), 0);
    }
}
