use std::path::{Path, PathBuf};

/// Пути приложения: данные в %APPDATA%\UTILHELP\data,
/// загрузки в %USERPROFILE%\Downloads\UHDOWNLOAD.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub default_downloads_dir: PathBuf,
    pub exe_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let data_dir = appdata_dir().join("UTILHELP").join("data");
        let default_downloads_dir = default_downloads_root().join("UHDOWNLOAD");
        Self::from_parts(data_dir, default_downloads_dir, exe_dir)
    }

    pub fn from_parts(
        data_dir: PathBuf,
        default_downloads_dir: PathBuf,
        exe_dir: PathBuf,
    ) -> Self {
        Self {
            cache_dir: data_dir.join("cache"),
            logs_dir: data_dir.join("logs"),
            data_dir,
            default_downloads_dir,
            exe_dir,
        }
    }

    /// Временный набор путей для тестов.
    pub fn for_root(root: &Path) -> Self {
        Self::from_parts(
            root.join("data"),
            root.join("UHDOWNLOAD"),
            root.to_path_buf(),
        )
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    pub fn scan_cache_file(&self) -> PathBuf {
        self.data_dir.join("scan_cache.json")
    }

    /// Кэш последнего отчёта проверки драйверов (WUA + каталог).
    pub fn driver_scan_cache_file(&self) -> PathBuf {
        self.cache_dir.join("driver_updates").join("scan.json")
    }

    pub fn discovery_dir(&self) -> PathBuf {
        self.cache_dir.join("discovery")
    }

    pub fn resolved_file(&self) -> PathBuf {
        self.data_dir.join("resolved.json")
    }

    pub fn catalog_local_file(&self) -> PathBuf {
        self.data_dir.join("catalog.local.json")
    }

    pub fn news_cache_file(&self) -> PathBuf {
        self.cache_dir.join("news.json")
    }

    pub fn log_file(&self) -> PathBuf {
        self.logs_dir.join("utilhelp.log")
    }

    /// Файл с уже отправленными уведомлениями об обновлениях (защита от повторов).
    pub fn notified_updates_file(&self) -> PathBuf {
        self.data_dir.join("notified_updates.json")
    }

    pub fn downloads_metadata_file(&self) -> PathBuf {
        self.default_downloads_dir.join("downloads.json")
    }

    pub fn ensure(&self, downloads_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.cache_dir)?;
        std::fs::create_dir_all(&self.logs_dir)?;
        std::fs::create_dir_all(self.discovery_dir())?;
        std::fs::create_dir_all(downloads_dir)?;
        Ok(())
    }
}

fn appdata_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(dirs::config_dir)
        .unwrap_or_else(std::env::temp_dir)
}

fn default_downloads_root() -> PathBuf {
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
        .unwrap_or_else(std::env::temp_dir)
}

/// Язык интерфейса по локали Windows: ru для русской, иначе en.
/// На не-Windows читает окружение LC_ALL/LANG.
pub fn detect_system_language() -> &'static str {
    #[cfg(windows)]
    {
        if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey("Control Panel\\International")
        {
            if let Ok(locale) = key.get_value::<String, _>("LocaleName") {
                if locale.to_ascii_lowercase().starts_with("ru") {
                    return "ru";
                }
                return "en";
            }
            if let Ok(locale) = key.get_value::<String, _>("Locale")
                && locale.to_ascii_lowercase().starts_with("00000419") {
                    return "ru";
                }
        }
    }
    language_from_env()
}

#[cfg(windows)]
fn language_from_env() -> &'static str {
    let lang = std::env::var("LANG").unwrap_or_default().to_ascii_lowercase();
    if lang.starts_with("ru") { "ru" } else { "en" }
}

#[cfg(not(windows))]
fn language_from_env() -> &'static str {
    for var in ["LC_ALL", "LANG"] {
        let locale = std::env::var(var).unwrap_or_default().to_ascii_lowercase();
        if locale.starts_with("ru") {
            return "ru";
        }
        if !locale.trim().is_empty() {
            return "en";
        }
    }
    "en"
}

/// Первые 32 hex-символа SHA-256 от URL для имени файла кэша.
fn url_cache_hash(url: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let hash = hex::encode(hasher.finalize());
    hash[..32].to_string()
}

/// Файл кэша удалённого каталога для конкретного URL сервера.
pub fn catalog_remote_cache_file(paths: &AppPaths, url: &str) -> PathBuf {
    paths
        .cache_dir
        .join(format!("catalog-remote-{}.json", url_cache_hash(url)))
}

/// Файл метаданных кэша удалённого каталога для конкретного URL сервера
/// (хранит время последнего фактического получения тела ответа).
pub fn catalog_remote_meta_file(paths: &AppPaths, url: &str) -> PathBuf {
    paths
        .cache_dir
        .join(format!("catalog-remote-{}.meta.json", url_cache_hash(url)))
}

/// Файл кэша новостей для конкретного URL сервера.
pub fn news_cache_file_for_url(paths: &AppPaths, url: &str) -> PathBuf {
    paths
        .cache_dir
        .join(format!("news-{}.json", url_cache_hash(url)))
}

/// Локальный путь к логу для диагностики.
pub fn append_log(paths: &AppPaths, line: &str) {
    let _ = std::fs::create_dir_all(&paths.logs_dir);
    let path = paths.log_file();
    // Простая ротация: если файл больше 1 МБ, оставляем только последнюю половину.
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() > 1_048_576
            && let Ok(bytes) = std::fs::read(&path) {
                // Срезаем с начала следующей строки, чтобы не разорвать UTF-8 символ.
                let half = bytes.len() / 2;
                let start = if let Some(pos) = bytes[half..].iter().position(|&b| b == b'\n') {
                    half + pos + 1
                } else {
                    let mut s = half;
                    while s < bytes.len() && (bytes[s] & 0xC0) == 0x80 {
                        s += 1;
                    }
                    s
                };
                if start < bytes.len() {
                    let _ = crate::util::atomic_write(&path, &bytes[start..]);
                }
            }
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(file, "[{stamp}] {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_files_differ_for_different_urls() {
        let root = std::env::temp_dir().join(format!("uh-paths-test-{}", std::process::id()));
        let paths = AppPaths::for_root(&root);
        assert_ne!(catalog_remote_cache_file(&paths, "https://a.example/api/v1/catalog"), catalog_remote_cache_file(&paths, "https://b.example/api/v1/catalog"));
        assert_ne!(news_cache_file_for_url(&paths, "https://a.example/api/v1/news"), news_cache_file_for_url(&paths, "https://b.example/api/v1/news"));
    }

    #[test]
    fn log_rotation_preserves_valid_utf8() {
        let root = std::env::temp_dir().join(format!("uh-log-rotate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.logs_dir).unwrap();
        let line = "строка с кириллицей 🚀\n";
        let repeated = line.repeat(60_000);
        std::fs::write(paths.log_file(), repeated.as_bytes()).unwrap();
        assert!(std::fs::metadata(paths.log_file()).unwrap().len() > 1_048_576);
        append_log(&paths, "после ротации");
        let text = std::fs::read_to_string(paths.log_file()).expect("лог должен оставаться валидным UTF-8");
        assert!(text.contains("после ротации"));
        let _ = std::fs::remove_dir_all(root);
    }
}
