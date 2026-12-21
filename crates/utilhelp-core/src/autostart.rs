//! Автозапуск UTILHELP вместе с Windows через ветку реестра HKCU Run.
//! Используется текущим пользователем, поэтому права администратора не нужны.

use crate::error::{Result, UtilError};
use std::path::Path;

#[cfg(windows)]
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Имя значения в ветке автозагрузки.
pub const AUTOSTART_VALUE_NAME: &str = "UTILHELP";

/// Командная строка автозапуска: exe в кавычках и флаг тихого старта в трей.
pub fn autostart_command(exe: &Path) -> String {
    format!("\"{}\" --minimized", exe.display())
}

/// Запущен ли exe из папки сборки (target\debug|release), а не установленная копия.
pub fn is_dev_executable() -> bool {
    std::env::current_exe()
        .ok()
        .map(|path| {
            let text = path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
            text.contains("\\target\\debug\\") || text.contains("\\target\\release\\")
        })
        .unwrap_or(false)
}

/// Включён ли автозапуск UTILHELP в реестре пользователя.
#[cfg(windows)]
pub fn is_enabled() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(AUTOSTART_VALUE_NAME))
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn is_enabled() -> bool {
    false
}

/// Прописать UTILHELP в автозагрузку текущего пользователя.
#[cfg(windows)]
pub fn enable(exe: &Path) -> Result<()> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(RUN_KEY)
        .map_err(|e| UtilError::other(format!("не удалось открыть ветку автозапуска: {e}")))?
        .0;
    key.set_value(AUTOSTART_VALUE_NAME, &autostart_command(exe))
        .map_err(|e| UtilError::other(format!("не удалось записать автозапуск: {e}")))
}

#[cfg(not(windows))]
pub fn enable(_exe: &Path) -> Result<()> {
    Err(UtilError::other("автозапуск поддерживается только в Windows"))
}

/// Убрать UTILHELP из автозагрузки текущего пользователя.
#[cfg(windows)]
pub fn disable() -> Result<()> {
    let key = match winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey_with_flags(
        RUN_KEY,
        winreg::enums::KEY_SET_VALUE,
    ) {
        Ok(key) => key,
        Err(_) => return Ok(()),
    };
    match key.delete_value(AUTOSTART_VALUE_NAME) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(UtilError::other(format!("не удалось удалить автозапуск: {err}"))),
    }
}

#[cfg(not(windows))]
pub fn disable() -> Result<()> {
    Ok(())
}

/// Применить желаемое состояние автозапуска к текущему exe.
pub fn apply(enabled: bool) -> Result<()> {
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| UtilError::other(format!("не удалось определить путь exe: {e}")))?;
        enable(&exe)
    } else {
        disable()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_quotes_exe_and_starts_minimized() {
        let cmd = autostart_command(Path::new(r"C:\Program Files\UTILHELP\utilhelp.exe"));
        assert_eq!(cmd, r#""C:\Program Files\UTILHELP\utilhelp.exe" --minimized"#);
    }
}
