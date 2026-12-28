use crate::model::InstalledProgram;
use crate::util::clean_quoted;
use std::collections::HashMap;
use std::path::Path;
use winreg::enums::*;
use winreg::RegKey;

/// Три ветки Uninstall: HKLM 64-bit, HKLM 32-bit (WOW6432Node), HKCU.
const UNINSTALL_PATHS: [(winreg::HKEY, &str); 3] = [
    (
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ),
    (
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ),
    (
        HKEY_CURRENT_USER,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ),
];

/// Сканирование установленных программ через реестр (winreg, без PowerShell).
pub fn scan_installed_programs() -> Vec<InstalledProgram> {
    let mut found: HashMap<String, InstalledProgram> = HashMap::new();
    for (hkey, path) in UNINSTALL_PATHS {
        scan_view(hkey, path, &mut found);
    }
    let mut programs: Vec<InstalledProgram> = found.into_values().collect();
    programs.sort_by_key(|a| a.name.to_ascii_lowercase());
    programs
}

fn scan_view(hive: winreg::HKEY, path: &str, out: &mut HashMap<String, InstalledProgram>) {
    let root = RegKey::predef(hive);
    let Ok(key) = root.open_subkey_with_flags(path, KEY_READ) else { return };
    for sub_name in key.enum_keys().flatten() {
        let Ok(sub) = key.open_subkey_with_flags(&sub_name, KEY_READ) else { continue };
        let name = sub
            .get_value::<String, _>("DisplayName")
            .unwrap_or_default()
            .trim()
            .to_string();
        if name.chars().count() < 2 {
            continue;
        }
        let system_component = sub.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1
            || sub
                .get_value::<String, _>("SystemComponent")
                .map(|s| s.trim() == "1")
                .unwrap_or(false);
        let parent = sub.get_value::<String, _>("ParentKeyName").unwrap_or_default();
        let release_type = sub.get_value::<String, _>("ReleaseType").unwrap_or_default();
        if !should_include_program(&name, system_component, &parent, &release_type) {
            continue;
        }
        let version = sub
            .get_value::<String, _>("DisplayVersion")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let publisher = sub
            .get_value::<String, _>("Publisher")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let display_icon = sub
            .get_value::<String, _>("DisplayIcon")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let uninstall_string = sub
            .get_value::<String, _>("UninstallString")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let raw_location = sub
            .get_value::<String, _>("InstallLocation")
            .ok()
            .map(|s| clean_quoted(&s))
            .filter(|s| !s.is_empty());
        let install_location = resolve_install_location(
            raw_location.as_deref(),
            display_icon.as_deref(),
            uninstall_string.as_deref(),
        );
        let estimated_size_kb = sub.get_value::<u32, _>("EstimatedSize").ok().map(|v| v as u64);

        let program = InstalledProgram {
            name: name.clone(),
            version: version.clone(),
            publisher,
            install_location,
            uninstall_string,
            display_icon,
            estimated_size_kb,
            registry_key: format!("{path}\\{sub_name}"),
        };

        // Одинаковые имена из разных веток схлопываем, оставляя более новую версию.
        let key = name.to_ascii_lowercase();
        match out.get(&key) {
            Some(existing) => {
                let replace = match (&existing.version, &program.version) {
                    (Some(old), Some(new)) => crate::version::compare(new, old) == Some(std::cmp::Ordering::Greater),
                    (None, Some(_)) => true,
                    _ => existing.install_location.is_none() && program.install_location.is_some(),
                };
                if replace {
                    out.insert(key, program);
                }
            }
            None => {
                out.insert(key, program);
            }
        }
    }
}

/// Фильтр служебных записей: обновления, компоненты, патчи.
pub fn should_include_program(name: &str, system_component: bool, parent_key: &str, release_type: &str) -> bool {
    if name.trim().chars().count() < 2 || system_component {
        return false;
    }
    if !parent_key.trim().is_empty() {
        return false;
    }
    let rt = release_type.to_ascii_lowercase();
    if rt.contains("update") || rt.contains("hotfix") || rt.contains("security") {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    !(lower.starts_with("update for ") || lower.starts_with("security update") || lower.starts_with("hotfix for "))
}

/// Путь к папке установки: InstallLocation → DisplayIcon → UninstallString.
pub fn resolve_install_location(
    raw_location: Option<&str>,
    display_icon: Option<&str>,
    uninstall_string: Option<&str>,
) -> Option<String> {
    if let Some(loc) = raw_location.map(clean_quoted)
        && !loc.is_empty() && Path::new(&loc).is_dir() {
            return Some(loc);
        }
    if let Some(icon) = display_icon
        && let Some(dir) = dir_from_command(icon) {
            return Some(dir);
        }
    if let Some(uninstall) = uninstall_string
        && let Some(dir) = dir_from_command(uninstall) {
            return Some(dir);
        }
    None
}

/// Извлекает родительскую папку из `"C:\App\app.exe",0`, `C:\App\unins000.exe /S` и т.п.
pub fn dir_from_command(command: &str) -> Option<String> {
    let trimmed = command.trim();
    let path_part = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        // Без кавычек: собираем позиции конца расширений с допустимым продолжением.
        // Сначала ищем первый кандидат, который является реальным файлом на диске:
        // для `C:\my.exe tools\setup.exe` папка `C:\my.exe` не является файлом, и путь
        // не обрежется раньше времени.
        let lower = trimmed.to_ascii_lowercase();
        let mut ends: Vec<usize> = Vec::new();
        for ext in [".exe", ".ico", ".dll", ".bat", ".cmd", ".msi"] {
            let mut offset = 0usize;
            while let Some(found) = lower[offset..].find(ext) {
                let end = offset + found + ext.len();
                let next = trimmed[end..].chars().next();
                if matches!(next, None | Some(' ') | Some('\t') | Some(',')) {
                    ends.push(end);
                }
                offset = end;
            }
        }
        ends.sort_unstable();
        ends.dedup();
        let existing_file = ends
            .iter()
            .map(|&end| trimmed[..end].trim())
            .find(|c| Path::new(c).is_file());
        let slice = match existing_file {
            Some(s) => s,
            None => {
                let dir_exists = ends
                    .iter()
                    .map(|&end| trimmed[..end].trim())
                    .find(|c| Path::new(c).parent().is_some_and(Path::is_dir));
                match dir_exists {
                    Some(s) => s,
                    None => &trimmed[..trimmed.find([' ', '\t']).unwrap_or(trimmed.len())],
                }
            }
        };
        slice.trim()
    };
    let cleaned = path_part.trim().trim_matches(',').trim_matches('"').trim();
    if cleaned.is_empty() {
        return None;
    }
    let path = Path::new(cleaned);
    let dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()?.to_path_buf()
    };
    if dir.is_dir() {
        Some(dir.to_string_lossy().to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_updates_and_components() {
        assert!(should_include_program("Google Chrome", false, "", ""));
        assert!(!should_include_program("Google Chrome", true, "", ""));
        assert!(!should_include_program("Security Update for Windows", false, "", ""));
        assert!(!should_include_program("Some Update", false, "", "Update"));
        assert!(!should_include_program("Hotfix", false, "", "Hotfix"));
        assert!(!should_include_program("Child", false, "ParentKey", ""));
        assert!(!should_include_program("X", false, "", ""));
    }

    #[test]
    fn derives_install_location_from_icon_and_uninstall() {
        let temp = std::env::temp_dir().join(format!("uh-scan-loc-{}", std::process::id()));
        let app_dir = temp.join("My App");
        std::fs::create_dir_all(&app_dir).unwrap();
        let exe = app_dir.join("app.exe");
        std::fs::write(&exe, b"x").unwrap();
        let exe_str = exe.to_string_lossy().to_string();
        let dir_str = app_dir.to_string_lossy().to_string();

        assert_eq!(resolve_install_location(Some(&dir_str), None, None).as_deref(), Some(dir_str.as_str()));
        assert_eq!(
            resolve_install_location(None, Some(&format!("\"{exe_str}\",0")), None).as_deref(),
            Some(dir_str.as_str())
        );
        assert_eq!(
            resolve_install_location(None, None, Some(&format!("\"{exe_str}\" /S"))).as_deref(),
            Some(dir_str.as_str())
        );
        // Без кавычек и с аргументами.
        assert_eq!(
            resolve_install_location(None, None, Some(&format!("{exe_str} /S"))).as_deref(),
            Some(dir_str.as_str())
        );
        assert!(resolve_install_location(Some("Z:\\no\\such\\dir"), None, None).is_none());
        let _ = std::fs::remove_dir_all(temp);
    }

    #[test]
    fn unquoted_path_with_exe_folder_is_not_truncated() {
        let root = std::env::temp_dir().join(format!("uh-my-exe-tools-{}", std::process::id()));
        let nested = root.join("my.exe tools");
        std::fs::create_dir_all(&nested).unwrap();
        let setup = nested.join("setup.exe");
        std::fs::write(&setup, b"x").unwrap();
        let raw = format!("{} /S", setup.to_string_lossy());
        assert_eq!(dir_from_command(&raw).as_deref(), Some(nested.to_string_lossy().as_ref()));
        let _ = std::fs::remove_dir_all(root);
    }

    /// Живой скан реестра: cargo test -p utilhelp-core programs_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn programs_live() {
        let programs = scan_installed_programs();
        println!("installed programs: {}", programs.len());
        for p in programs.iter().take(15) {
            println!("  {} {:?} loc={:?}", p.name, p.version, p.install_location);
        }
        assert!(programs.len() > 10, "реестр вернул слишком мало программ");
        assert!(programs.iter().any(|p| p.name.to_ascii_lowercase().contains("rustyfiles")));
    }
}
