use crate::error::{Result, UtilError};
use crate::settings::AppSettings;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Найти rustyfiles.exe: настройка → типовые пути установки → реестр → PATH.
pub fn detect_rustyfiles(settings: &AppSettings) -> Option<PathBuf> {
    let configured = settings.rustyfiles_path.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        if p.is_file() {
            return Some(p);
        }
    }
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    if let Some(local) = &local {
        let candidates = [
            local.join("rustyfiles").join("current").join("rustyfiles.exe"),
            local.join("rustyfiles").join("rustyfiles.exe"),
            local.join("Programs").join("rustyfiles").join("rustyfiles.exe"),
            local.join("Microsoft").join("WindowsApps").join("rustyfiles.exe"),
        ];
        for candidate in candidates {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(from_registry) = rustyfiles_from_registry() {
        return Some(from_registry);
    }
    find_in_path("rustyfiles.exe")
}

fn rustyfiles_from_registry() -> Option<PathBuf> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Classes\\Folder\\shell\\open\\command")
        .ok()?;
    let command = key.get_value::<String, _>("").ok()?;
    let exe = parse_command_exe(&command)?;
    if exe.is_file() && exe.file_name()?.to_string_lossy().to_ascii_lowercase().contains("rustyfiles") {
        Some(exe)
    } else {
        None
    }
}

pub fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Извлечь путь к exe из командной строки реестра: `"C:\App\app.exe" "%1"`.
pub fn parse_command_exe(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }
    let raw = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(pos) = lower.find(".exe") {
            &trimmed[..pos + 4]
        } else {
            trimmed.split_whitespace().next().unwrap_or(trimmed)
        }
    };
    let cleaned = raw.trim().trim_matches('"').trim();
    if cleaned.is_empty() { None } else { Some(PathBuf::from(cleaned)) }
}

fn spawn_rustyfiles(exe: &Path, args: &[&std::ffi::OsStr]) -> Result<()> {
    if !exe.is_file() {
        return Err(UtilError::NotFound(format!("rustyfiles.exe не найден: {}", exe.display())));
    }
    let mut cmd = Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|e| UtilError::other(format!("не удалось запустить rustyfiles: {e}")))?;
    Ok(())
}

/// Открыть папку в rustyfiles. Работающий экземпляр откроет новую вкладку.
pub fn open_folder_in_rustyfiles(exe: &Path, folder: &Path) -> Result<()> {
    if !folder.is_dir() {
        return Err(UtilError::NotFound(format!("папка не найдена: {}", folder.display())));
    }
    spawn_rustyfiles(exe, &[folder.as_os_str()])
}

/// Показать файл в rustyfiles: `rustyfiles.exe --select "<file>"`.
pub fn select_file_in_rustyfiles(exe: &Path, file: &Path) -> Result<()> {
    if !file.exists() {
        return Err(UtilError::NotFound(format!("файл не найден: {}", file.display())));
    }
    spawn_rustyfiles(exe, &[std::ffi::OsStr::new("--select"), file.as_os_str()])
}

/// Открыть страницу загрузок HyperDownload в rustyfiles.
pub fn open_downloads_in_rustyfiles(exe: &Path) -> Result<()> {
    spawn_rustyfiles(exe, &[std::ffi::OsStr::new("--downloads")])
}

/// Показать загрузку HyperDownload по GID.
pub fn follow_hyperdownload_in_rustyfiles(exe: &Path, gid: &str) -> Result<()> {
    if gid.is_empty() || !gid.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(UtilError::other("некорректный GID HyperDownload"));
    }
    let arg = format!("--hd-follow={gid}");
    spawn_rustyfiles(exe, &[std::ffi::OsStr::new(&arg)])
}

fn spawn_explorer(args: &[&std::ffi::OsStr]) -> Result<()> {
    let mut cmd = Command::new("explorer.exe");
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|e| UtilError::other(format!("не удалось открыть проводник: {e}")))?;
    Ok(())
}

/// Открыть папку в стандартном Проводнике Windows.
pub fn open_folder_in_explorer(folder: &Path) -> Result<()> {
    if !folder.is_dir() {
        return Err(UtilError::NotFound(format!("папка не найдена: {}", folder.display())));
    }
    spawn_explorer(&[folder.as_os_str()])
}

/// Показать файл в Проводнике с выделением.
pub fn reveal_in_explorer(path: &Path) -> Result<()> {
    if !path.exists() {
        return Err(UtilError::NotFound(format!("файл не найден: {}", path.display())));
    }
    spawn_explorer(&[std::ffi::OsStr::new("/select,"), path.as_os_str()])
}

/// Открыть папку в rustyfiles, если он доступен, иначе в Проводнике.
/// При ошибке запуска rustyfiles тоже откатывается на Проводник.
pub fn open_folder_preferred(exe: Option<&Path>, folder: &Path) -> Result<bool> {
    if !folder.is_dir() {
        return Err(UtilError::NotFound(format!("папка не найдена: {}", folder.display())));
    }
    if let Some(exe) = exe {
        if exe.is_file() && open_folder_in_rustyfiles(exe, folder).is_ok() {
            return Ok(true);
        }
    }
    open_folder_in_explorer(folder)?;
    Ok(false)
}

/// Показать файл: rustyfiles (`--select`), если доступен, иначе Проводник с выделением.
pub fn reveal_file_preferred(exe: Option<&Path>, file: &Path) -> Result<bool> {
    if !file.exists() {
        return Err(UtilError::NotFound(format!("файл не найден: {}", file.display())));
    }
    if let Some(exe) = exe {
        if exe.is_file() && select_file_in_rustyfiles(exe, file).is_ok() {
            return Ok(true);
        }
    }
    reveal_in_explorer(file)?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_registry_command_lines() {
        assert_eq!(
            parse_command_exe(r#""C:\Users\username\AppData\Local\rustyfiles\current\rustyfiles.exe" "%1""#),
            Some(PathBuf::from(r"C:\Users\username\AppData\Local\rustyfiles\current\rustyfiles.exe"))
        );
        assert_eq!(
            parse_command_exe(r"C:\Program Files\rustyfiles\rustyfiles.exe %1"),
            Some(PathBuf::from(r"C:\Program Files\rustyfiles\rustyfiles.exe"))
        );
        assert_eq!(parse_command_exe("  "), None);
    }

    #[test]
    fn validates_gid_for_follow() {
        assert!(follow_hyperdownload_in_rustyfiles(Path::new("C:\\nonexistent\\rustyfiles.exe"), "abc123").is_err());
        // Сначала проверяется GID, затем существование exe.
        let err = follow_hyperdownload_in_rustyfiles(Path::new("C:\\nonexistent\\rustyfiles.exe"), "../bad").unwrap_err();
        assert!(err.to_string().contains("GID"));
    }

    #[test]
    fn opens_nonexistent_folder_with_error() {
        let exe = Path::new("C:\\nonexistent\\rustyfiles.exe");
        assert!(open_folder_in_rustyfiles(exe, Path::new("C:\\no\\such\\folder\\utilhelp")).is_err());
    }

    #[test]
    fn preferred_helpers_reject_missing_paths() {
        assert!(open_folder_preferred(None, Path::new("C:\\no\\such\\folder\\utilhelp")).is_err());
        assert!(reveal_file_preferred(None, Path::new("C:\\no\\such\\file\\utilhelp.exe")).is_err());
    }
}
