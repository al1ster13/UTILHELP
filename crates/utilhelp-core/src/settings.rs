use crate::paths::{detect_system_language, AppPaths};
use crate::util::atomic_write;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SETTINGS_VERSION: u32 = 2;

fn default_language() -> String {
    detect_system_language().to_string()
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_scan_interval() -> u32 {
    30
}

fn default_catalog_ttl() -> u32 {
    12
}

fn default_view() -> String {
    "grid".to_string()
}

fn default_download_engine() -> String {
    "builtin".to_string()
}

/// Базовый адрес собственного сервера UTILHELP.
fn default_server_url() -> String {
    "https://utilhelp.ru".to_string()
}

fn default_notification_sounds() -> bool {
    true
}

fn default_max_concurrent_downloads() -> u32 {
    2
}

/// Пользовательские настройки. Хранятся в settings.json и переживают обновления.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub version: u32,
    pub language: String,
    pub theme: String,
    /// id палитры из каталога тем; пусто — палитра по умолчанию для темы.
    pub palette: String,
    pub mica: bool,
    /// Материал фона окна: none, mica, mica-alt (Tabbed) или glass (глубокий Acrylic).
    /// Пустая строка в старых settings.json — наследовать флаг `mica`.
    #[serde(default)]
    pub backdrop: String,
    pub reduce_motion: bool,
    /// Пустой путь означает каталог по умолчанию (UHDOWNLOAD).
    pub downloads_dir: String,
    pub view_programs: String,
    pub view_drivers: String,
    pub view_library: String,
    /// Стабильные id записей каталога.
    pub favorites: Vec<String>,
    pub auto_scan: bool,
    pub scan_interval_minutes: u32,
    pub auto_catalog_refresh: bool,
    pub catalog_ttl_hours: u32,
    pub auto_check_updates: bool,
    pub auto_install_after_download: bool,
    pub notifications_enabled: bool,
    pub notification_sounds: bool,
    /// Сворачивать окно в системный трей при закрытии или сворачивании.
    pub close_to_tray: bool,
    /// Запускать UTILHELP при входе в Windows (HKCU Run).
    pub autostart: bool,
    /// Периодическая проверка обновлений в фоне каждые 2 часа.
    pub background_update_check: bool,
    pub download_engine: String,
    pub max_concurrent_downloads: u32,
    pub rustyfiles_path: String,
    pub hyperdownload_path: String,
    /// Базовый URL сервера UTILHELP; пусто — только встроенные данные.
    pub server_url: String,

    pub window_width: Option<u32>,
    pub window_height: Option<u32>,
    /// Имена из старого favorites.json, ещё не сопоставленные с id.
    #[serde(skip)]
    pub legacy_favorites: Vec<String>,
    #[serde(skip)]
    pub legacy_detected: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            language: default_language(),
            theme: default_theme(),
            palette: String::new(),
            mica: true,
            backdrop: "mica".to_string(),
            reduce_motion: false,
            downloads_dir: String::new(),
            view_programs: default_view(),
            view_drivers: default_view(),
            view_library: "list".to_string(),
            favorites: Vec::new(),
            auto_scan: true,
            scan_interval_minutes: default_scan_interval(),
            auto_catalog_refresh: true,
            catalog_ttl_hours: default_catalog_ttl(),
            auto_check_updates: true,
            // Автоустановка без проверенного SHA-256 запрещена, поэтому по умолчанию выключена.
            auto_install_after_download: false,
            notifications_enabled: true,
            notification_sounds: default_notification_sounds(),
            close_to_tray: true,
            autostart: false,
            background_update_check: true,
            download_engine: default_download_engine(),
            max_concurrent_downloads: default_max_concurrent_downloads(),
            rustyfiles_path: String::new(),
            hyperdownload_path: String::new(),
            server_url: default_server_url(),
            window_width: None,
            window_height: None,
            legacy_favorites: Vec::new(),
            legacy_detected: false,
        }
    }
}

impl AppSettings {
    pub fn load(paths: &AppPaths) -> Self {
        let file = paths.settings_file();
        let mut settings = match std::fs::read_to_string(&file) {
            Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(value) => {
                    let had_favorites = value.get("favorites").is_some();
                    let legacy_url_present = ["news_url", "catalog_url"].iter().any(|key| {
                        value
                            .get(*key)
                            .and_then(|v| v.as_str())
                            .map(|s| !s.trim().is_empty())
                            .unwrap_or(false)
                    });
                    let server_url_empty = value
                        .get("server_url")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().is_empty())
                        .unwrap_or(true);
                    let mut parsed: AppSettings = match serde_json::from_value(value) {
                        Ok(parsed) => parsed,
                        Err(_) => {
                            // Валидный JSON с неверным типом поля: сохраняем копию,
                            // чтобы не потерять данные пользователя при сбросе.
                            let _ = std::fs::copy(&file, file.with_extension("json.broken"));
                            AppSettings::default()
                        }
                    };
                    if legacy_url_present && server_url_empty {
                        parsed.server_url = default_server_url();
                    }
                    if !had_favorites {
                        let legacy = load_legacy_favorites(&paths.data_dir);
                        if !legacy.is_empty() {
                            parsed.legacy_favorites = legacy;
                            parsed.legacy_detected = true;
                        }
                    }
                    parsed
                }
                Err(_) => {
                    // Повреждённый файл сохраняем рядом, чтобы не потерять данные пользователя.
                    let _ = std::fs::copy(&file, file.with_extension("json.broken"));
                    AppSettings::default()
                }
            },
            Err(_) => {
                // Первый запуск после старой версии: settings.json уже лежит по этому пути,
                // но подхватим избранное из favorites.json, если оно есть.
                let mut defaults = AppSettings::default();
                let legacy = load_legacy_favorites(&paths.data_dir);
                if !legacy.is_empty() {
                    defaults.legacy_favorites = legacy;
                    defaults.legacy_detected = true;
                }
                defaults
            }
        };
        settings.sanitize();
        settings
    }

    pub fn save(&self, paths: &AppPaths) -> std::io::Result<()> {
        let mut copy = self.clone();
        copy.version = SETTINGS_VERSION;
        copy.legacy_favorites.clear();
        copy.legacy_detected = false;
        let json = serde_json::to_vec_pretty(&copy).unwrap_or_else(|_| b"{}".to_vec());
        atomic_write(&paths.settings_file(), &json)
    }

    pub fn sanitize(&mut self) {
        if self.language != "ru" && self.language != "en" {
            self.language = default_language().to_string();
        }
        if !matches!(self.theme.as_str(), "dark" | "light" | "system") {
            self.theme = "dark".to_string();
        }
        self.palette = self.palette.trim().to_ascii_lowercase();
        if self.palette.len() > 32
            || !self.palette.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            self.palette.clear();
        }
        self.backdrop = self.backdrop.trim().to_ascii_lowercase();
        if self.backdrop == "hyperglass" {
            self.backdrop = "glass".to_string();
        }
        if !matches!(self.backdrop.as_str(), "none" | "mica" | "mica-alt" | "glass") {
            self.backdrop = if self.mica { "mica".to_string() } else { "none".to_string() };
        }
        self.mica = self.backdrop != "none";
        for view in [&mut self.view_programs, &mut self.view_drivers, &mut self.view_library] {
            if !matches!(view.as_str(), "grid" | "list") {
                *view = "grid".to_string();
            }
        }
        if self.view_library == "grid" {
            // Библиотека по умолчанию — список; grid допустим, если выбрал пользователь.
        }
        if self.scan_interval_minutes < 5 {
            self.scan_interval_minutes = 5;
        }
        if self.scan_interval_minutes > 1440 {
            self.scan_interval_minutes = 1440;
        }
        if self.catalog_ttl_hours < 1 {
            self.catalog_ttl_hours = 1;
        }
        if self.catalog_ttl_hours > 168 {
            self.catalog_ttl_hours = 168;
        }
        self.max_concurrent_downloads = self.max_concurrent_downloads.clamp(1, 4);
        if self.download_engine != "hyperdownload" {
            self.download_engine = "builtin".to_string();
        }
        // server_url: только http(s) с хостом; завершающий «/» снимаем.
        // HTTP допустим только для loopback/localhost, удалённый сервер — только HTTPS.
        // Некорректный или небезопасный URL очищается.
        let trimmed_server = self.server_url.trim().trim_end_matches('/').to_string();
        self.server_url = match url::Url::parse(&trimmed_server) {
            Ok(parsed) if is_allowed_server_url(&parsed) => trimmed_server,
            _ => String::new(),
        };
        self.favorites.sort();
        self.favorites.dedup();
    }

    /// URL каталога на сервере UTILHELP; пусто — только встроенный каталог.
    pub fn effective_catalog_url(&self) -> String {
        let server = self.server_url.trim().trim_end_matches('/');
        if server.is_empty() {
            return String::new();
        }
        format!("{server}/api/v1/catalog")
    }

    /// URL новостей на сервере UTILHELP; пусто — только встроенные новости.
    pub fn effective_news_url(&self) -> String {
        let server = self.server_url.trim().trim_end_matches('/');
        if server.is_empty() {
            return String::new();
        }
        format!("{server}/api/v1/news")
    }

    /// Фактический каталог загрузок с учётом настройки.
    pub fn effective_downloads_dir(&self, paths: &AppPaths) -> std::path::PathBuf {
        let custom = self.downloads_dir.trim();
        if !custom.is_empty() {
            return std::path::PathBuf::from(custom);
        }
        paths.default_downloads_dir.clone()
    }

    pub fn toggle_favorite(&mut self, id: &str) -> bool {
        if let Some(pos) = self.favorites.iter().position(|x| x == id) {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.push(id.to_string());
            self.favorites.sort();
            true
        }
    }
}

/// Разрешён ли URL сервера: HTTPS для любого хоста, HTTP — только для loopback/localhost.
fn is_allowed_server_url(parsed: &url::Url) -> bool {
    match parsed.scheme() {
        "https" => parsed.host_str().is_some(),
        "http" => match parsed.host() {
            Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        },
        _ => false,
    }
}

fn load_legacy_favorites(data_dir: &Path) -> Vec<String> {
    let file = data_dir.join("favorites.json");
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for key in ["programs", "drivers"] {
        if let Some(arr) = value.get(key).and_then(|v| v.as_array()) {
            for v in arr {
                if let Some(s) = v.as_str() {
                    names.push(s.to_string());
                }
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_use_uhdownload_and_dark_theme() {
        let settings = AppSettings::default();
        assert_eq!(settings.theme, "dark");
        assert_eq!(settings.scan_interval_minutes, 30);
        assert!(settings.auto_scan);
        assert!(!settings.auto_install_after_download);
        assert_eq!(settings.download_engine, "builtin");
        assert_eq!(settings.server_url, "https://utilhelp.ru");
        assert_eq!(settings.backdrop, "mica");
        let root = std::env::temp_dir().join(format!("uh-settings-test-{}", std::process::id()));
        let paths = AppPaths::for_root(&root);
        assert!(settings.effective_downloads_dir(&paths).ends_with("UHDOWNLOAD"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn loads_legacy_settings_and_favorites() {
        let root = std::env::temp_dir().join(format!("uh-settings-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        std::fs::write(
            paths.settings_file(),
            r#"{"language":"en","theme":"light","notifications_enabled":false,"auto_scan_enabled":true}"#,
        )
        .unwrap();
        std::fs::write(
            paths.data_dir.join("favorites.json"),
            r#"{"programs":["Google Chrome","Rufus"],"drivers":["DirectX Runtime"]}"#,
        )
        .unwrap();
        let mut settings = AppSettings::load(&paths);
        assert_eq!(settings.language, "en");
        assert_eq!(settings.theme, "light");
        assert!(!settings.notifications_enabled);
        assert_eq!(settings.legacy_favorites.len(), 3);
        assert!(settings.legacy_detected);
        // После сохранения старые имена больше не подтягиваются.
        settings.legacy_favorites.clear();
        settings.save(&paths).unwrap();
        let reloaded = AppSettings::load(&paths);
        assert!(reloaded.legacy_favorites.is_empty());
        assert_eq!(reloaded.language, "en");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sanitize_rejects_bad_values() {
        let mut s = AppSettings::default();
        s.language = "de".into();
        s.theme = "neon".into();
        s.scan_interval_minutes = 0;
        s.catalog_ttl_hours = 999;
        s.max_concurrent_downloads = 99;
        s.download_engine = "idm".into();
        s.palette = "../../evil".into();
        s.sanitize();
        assert!(s.language == "ru" || s.language == "en");
        assert_eq!(s.theme, "dark");
        assert!(s.palette.is_empty());
        s.palette = "Midnight".into();
        s.backdrop = "unknown-material".into();
        s.mica = false;
        s.sanitize();
        assert_eq!(s.backdrop, "none");
        assert!(!s.mica);
        s.backdrop = "Glass".into();
        s.sanitize();
        assert_eq!(s.backdrop, "glass");
        assert!(s.mica);
        s.backdrop = "HyperGlass".into();
        s.sanitize();
        assert_eq!(s.backdrop, "glass");
        s.mica = false;
        s.backdrop = String::new();
        s.sanitize();
        assert_eq!(s.backdrop, "none");
        assert_eq!(s.palette, "midnight");
        assert_eq!(s.scan_interval_minutes, 5);
        assert_eq!(s.catalog_ttl_hours, 168);
        assert_eq!(s.max_concurrent_downloads, 4);
        assert_eq!(s.download_engine, "builtin");
    }

    #[test]
    fn toggle_favorite_is_sorted_and_idempotent() {
        let mut s = AppSettings::default();
        assert!(s.toggle_favorite("rufus"));
        assert!(s.toggle_favorite("chrome"));
        assert_eq!(s.favorites, vec!["chrome", "rufus"]);
        assert!(!s.toggle_favorite("rufus"));
        assert_eq!(s.favorites, vec!["chrome"]);
    }

    #[test]
    fn effective_urls_use_only_server_url() {
        let mut s = AppSettings::default();
        s.server_url = "https://uh.example.com/".into();
        assert_eq!(s.effective_catalog_url(), "https://uh.example.com/api/v1/catalog");
        assert_eq!(s.effective_news_url(), "https://uh.example.com/api/v1/news");
        s.server_url.clear();
        assert!(s.effective_catalog_url().is_empty());
        assert!(s.effective_news_url().is_empty());
    }

    #[test]
    fn legacy_github_news_url_migrates_to_own_server() {
        let root = std::env::temp_dir().join(format!("uh-settings-legacy-url-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        std::fs::write(
            paths.settings_file(),
            r#"{"server_url":"","news_url":"https://al1ster13.github.io/utilhelp-data/news.json"}"#,
        )
        .unwrap();
        let s = AppSettings::load(&paths);
        assert_eq!(s.server_url, "https://utilhelp.ru");
        assert_eq!(s.effective_catalog_url(), "https://utilhelp.ru/api/v1/catalog");
        assert_eq!(s.effective_news_url(), "https://utilhelp.ru/api/v1/news");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sanitize_allows_http_only_for_loopback_server() {
        for ok in [
            "http://localhost:8080",
            "http://127.0.0.1:8080",
            "http://127.1.2.3",
            "http://[::1]:8080",
            "https://uh.example.com",
        ] {
            let mut s = AppSettings::default();
            s.server_url = ok.into();
            s.sanitize();
            assert!(!s.server_url.is_empty(), "URL должен быть разрешён: {ok}");
        }
        for bad in ["http://uh.example.com", "http://192.168.1.10:8080", "http://10.0.0.1"] {
            let mut s = AppSettings::default();
            s.server_url = bad.into();
            s.sanitize();
            assert!(s.server_url.is_empty(), "HTTP для удалённого сервера запрещён: {bad}");
        }
    }

    #[test]
    fn sanitize_normalizes_server_url() {
        let mut s = AppSettings::default();
        s.server_url = "  https://uh.example.com///  ".into();
        s.sanitize();
        assert_eq!(s.server_url, "https://uh.example.com");
        for bad in ["ftp://uh.example.com", "not a url", "https://", "javascript:alert(1)"] {
            s.server_url = bad.into();
            s.sanitize();
            assert!(s.server_url.is_empty(), "server_url = {bad}");
        }
    }
}
