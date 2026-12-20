use crate::error::{Result, UtilError};
use std::path::Path;
use winreg::enums::*;
use winreg::RegKey;

const APP_PATHS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\utilhelp.exe";
const APP_CLASSES: &str = "Software\\Classes\\Applications\\utilhelp.exe";

/// Зарегистрировать UTILHELP как внешний инструмент в HKCU:
/// App Paths (чтобы rustyfiles и Win+R находили `utilhelp`) и Applications (Open with).
pub fn register_external_tool(exe: &Path) -> Result<()> {
    if !exe.is_file() {
        return Err(UtilError::NotFound(format!("exe не найден: {}", exe.display())));
    }
    let exe_str = exe.to_string_lossy().to_string();
    let dir_str = exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    let (app_paths, _) = hkcu
        .create_subkey(APP_PATHS)
        .map_err(|e| UtilError::other(format!("реестр App Paths: {e}")))?;
    app_paths
        .set_value("", &exe_str)
        .map_err(|e| UtilError::other(format!("реестр App Paths: {e}")))?;
    app_paths
        .set_value("Path", &dir_str)
        .map_err(|e| UtilError::other(format!("реестр App Paths: {e}")))?;

    let (classes, _) = hkcu
        .create_subkey(APP_CLASSES)
        .map_err(|e| UtilError::other(format!("реестр Applications: {e}")))?;
    classes.set_value("", &"UTILHELP").ok();
    classes.set_value("FriendlyAppName", &"UTILHELP").ok();
    let (cmd_key, _) = classes
        .create_subkey("shell\\open\\command")
        .map_err(|e| UtilError::other(format!("реестр Applications: {e}")))?;
    cmd_key
        .set_value("", &format!("\"{exe_str}\" \"%1\""))
        .map_err(|e| UtilError::other(format!("реестр Applications: {e}")))?;
    Ok(())
}

/// Зарегистрирован ли внешний инструмент и указывает ли он на этот exe.
pub fn is_external_tool_registered(exe: &Path) -> bool {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(APP_PATHS) else {
        return false;
    };
    let Ok(value) = key.get_value::<String, _>("") else { return false };
    let registered = Path::new(value.trim_matches('"'));
    match (registered.canonicalize(), exe.canonicalize()) {
        (Ok(a), Ok(b)) => a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
        _ => registered.to_string_lossy().eq_ignore_ascii_case(&exe.to_string_lossy()),
    }
}

/// Удалить регистрацию внешнего инструмента (только свои ключи HKCU).
pub fn unregister_external_tool() -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(APP_PATHS);
    let _ = hkcu.delete_subkey_all(APP_CLASSES);
    Ok(())
}

/// Готовый фрагмент Quick Command для rustyfiles (settings.toolbar_commands).
pub fn rustyfiles_quick_command_json(exe: &Path) -> String {
    let exe_str = exe.to_string_lossy().replace('\\', "\\\\");
    format!(
        "{{\n  \"label\": \"UTILHELP: папка\",\n  \"program\": \"{exe_str}\",\n  \"arguments\": \"--folder \\\"{{folder}}\\\"\",\n  \"tooltip\": \"Открыть папку в библиотеке UTILHELP\",\n  \"in_menu\": true\n}}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_command_json_is_valid() {
        let json = rustyfiles_quick_command_json(Path::new(r"C:\Tools\utilhelp.exe"));
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["program"], r"C:\Tools\utilhelp.exe");
        assert!(value["arguments"].as_str().unwrap().contains("{folder}"));
    }

    #[test]
    fn register_requires_existing_exe() {
        assert!(register_external_tool(Path::new("C:\\no\\such\\utilhelp.exe")).is_err());
    }
}
