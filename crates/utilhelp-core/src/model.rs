use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Двуязычный текст. Русский — основной, английский — запасной.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalizedText {
    #[serde(default)]
    pub ru: String,
    #[serde(default)]
    pub en: String,
}

impl LocalizedText {
    pub fn new(ru: impl Into<String>, en: impl Into<String>) -> Self {
        Self { ru: ru.into(), en: en.into() }
    }

    /// Возвращает текст на запрошенном языке с симметричным запасным вариантом:
    /// если перевод пуст, берётся текст на другом языке.
    pub fn get(&self, lang: &str) -> &str {
        if lang == "en" {
            if !self.en.trim().is_empty() { &self.en } else { &self.ru }
        } else if lang == "ru" {
            if !self.ru.trim().is_empty() { &self.ru } else { &self.en }
        } else if !self.ru.trim().is_empty() {
            &self.ru
        } else {
            &self.en
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Program,
    Driver,
}

/// Правила определения установленной версии.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MatchRules {
    /// Регулярные выражения по DisplayName / DriverDesc / имени компонента.
    #[serde(default)]
    pub names: Vec<String>,
    /// Запасное сопоставление по имени исполняемого файла в папке установки.
    #[serde(default)]
    pub exe: Vec<String>,
}

/// Описание источника Auto-Discovery. Тег `type` в JSON.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SourceSpec {
    Github {
        repo: String,
        asset: String,
        #[serde(default)]
        tag: Option<String>,
        #[serde(default)]
        prerelease: bool,
    },
    Winget {
        id: String,
        #[serde(default = "default_arch")]
        arch: String,
        #[serde(default)]
        installer_type: Option<String>,
    },
    Scoop {
        bucket: String,
        manifest: String,
        #[serde(default = "default_scoop_arch")]
        arch: String,
        #[serde(default)]
        installer: Option<String>,
    },
    JsonApi {
        url: String,
        version_path: String,
        url_path: String,
        #[serde(default)]
        sha256_path: Option<String>,
        #[serde(default)]
        filename_path: Option<String>,
    },
    Html {
        url: String,
        regex: String,
        /// Номер группы с версией. None или 0 — версия не извлекается.
        #[serde(default)]
        version_group: Option<usize>,
        /// Номер группы с URL. 0 — всё совпадение.
        #[serde(default)]
        url_group: usize,
        #[serde(default)]
        filename: Option<String>,
    },
    HttpLatest {
        url: String,
        #[serde(default)]
        filename: Option<String>,
        #[serde(default)]
        version_regex: Option<String>,
    },
    Static {
        url: String,
        #[serde(default)]
        version: Option<String>,
        #[serde(default)]
        filename: Option<String>,
        #[serde(default)]
        sha256: Option<String>,
    },
}

fn default_arch() -> String {
    "x64".to_string()
}

fn default_scoop_arch() -> String {
    "64bit".to_string()
}

/// Резервная ссылка из каталога. Используется, когда все источники недоступны.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FallbackRelease {
    pub url: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogItem {
    pub id: String,
    pub kind: ItemKind,
    pub name: LocalizedText,
    pub category: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    pub description: LocalizedText,
    /// Короткое описание для карточки и списка. Если пусто — UI показывает description.
    #[serde(default)]
    pub summary: Option<LocalizedText>,
    /// Лицензия (например, GPL-3.0, Freeware, Proprietary).
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default, rename = "match")]
    pub match_rules: MatchRules,
    #[serde(default)]
    pub sources: Vec<SourceSpec>,
    #[serde(default)]
    pub fallback: Option<FallbackRelease>,
    /// Например: ["gpu:nvidia", "gpu:amd", "cpu:amd"].
    #[serde(default)]
    pub recommended_for: Vec<String>,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Скрыть запись из публичного каталога. При слиянии скрывает и встроенную запись.
    #[serde(default)]
    pub hidden: bool,
    /// Время последнего изменения (RFC3339, UTC). Заполняет сервер.
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// Порядок отображения справочников по умолчанию (если поле не передано).
fn default_sort_order() -> i32 {
    100
}

/// Элемент справочника категорий каталога.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CategoryDef {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default = "default_sort_order")]
    pub sort_order: i32,
}

/// Элемент справочника тегов каталога.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TagDef {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default = "default_sort_order")]
    pub sort_order: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedRelease {
    pub item_id: String,
    pub version: Option<String>,
    pub url: String,
    pub filename: Option<String>,
    pub size: Option<u64>,
    pub sha256: Option<String>,
    /// github | winget | scoop | json_api | html | http_latest | static | cache
    pub source: String,
    pub resolved_at: String,
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub note: Option<String>,
}

impl ResolvedRelease {
    pub fn filename_or_default(&self, fallback_name: &str) -> String {
        self.filename
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| fallback_name.to_string())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledMatch {
    pub installed: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledProgram {
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub install_location: Option<String>,
    pub uninstall_string: Option<String>,
    pub display_icon: Option<String>,
    pub estimated_size_kb: Option<u64>,
    pub registry_key: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledDriver {
    pub name: String,
    pub version: Option<String>,
    pub provider: Option<String>,
    pub class: String,
    pub date: Option<String>,
    pub inf: Option<String>,
    pub device_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct OsInfo {
    pub name: String,
    pub display_version: Option<String>,
    pub build: Option<String>,
    pub arch: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CpuInfo {
    pub name: String,
    pub vendor: String,
    pub threads: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryInfo {
    pub total_mb: u64,
    pub available_mb: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub driver_version: Option<String>,
    pub memory_mb: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiskInfo {
    pub mount: String,
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_system: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HardwareInfo {
    pub hostname: String,
    #[serde(default)]
    pub user_name: String,
    pub os: OsInfo,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub gpus: Vec<GpuInfo>,
    pub disks: Vec<DiskInfo>,
    pub gpu_vendor: String,
    pub cpu_vendor: String,
}

impl Default for HardwareInfo {
    fn default() -> Self {
        Self::empty()
    }
}

impl HardwareInfo {
    pub fn empty() -> Self {
        Self {
            hostname: String::new(),
            user_name: String::new(),
            os: OsInfo {
                name: "Windows".to_string(),
                display_version: None,
                build: None,
                arch: std::env::consts::ARCH.to_string(),
            },
            cpu: CpuInfo { name: String::new(), vendor: "unknown".to_string(), threads: 0 },
            memory: MemoryInfo { total_mb: 0, available_mb: 0 },
            gpus: Vec::new(),
            disks: Vec::new(),
            gpu_vendor: "unknown".to_string(),
            cpu_vendor: "unknown".to_string(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScanReport {
    pub scanned_at: String,
    pub installed_programs: Vec<InstalledProgram>,
    pub installed_drivers: Vec<InstalledDriver>,
    pub hardware: HardwareInfo,
    pub programs: HashMap<String, InstalledMatch>,
    pub drivers: HashMap<String, InstalledMatch>,
}

impl ScanReport {
    pub fn empty() -> Self {
        Self {
            scanned_at: String::new(),
            installed_programs: Vec::new(),
            installed_drivers: Vec::new(),
            hardware: HardwareInfo::empty(),
            programs: HashMap::new(),
            drivers: HashMap::new(),
        }
    }
}

/// Карточка каталога для UI: запись + разрешённый релиз + статус установки.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemView {
    #[serde(flatten)]
    pub item: CatalogItem,
    pub resolved: Option<ResolvedRelease>,
    pub installed: InstalledMatch,
    pub update_available: bool,
    pub favorite: bool,
    pub recommended: bool,
    pub resolving: bool,
    #[serde(default)]
    pub discovery_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryFile {
    pub filename: String,
    pub path: String,
    pub size: u64,
    pub modified_at: String,
    pub kind: String,
    pub item_id: Option<String>,
    pub item_name: Option<String>,
    pub version: Option<String>,
    pub source: Option<String>,
    pub sha256: Option<String>,
    pub downloaded_at: Option<String>,
    pub extractable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct LibraryStats {
    pub files: usize,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryListing {
    pub dir: String,
    pub files: Vec<LibraryFile>,
    pub stats: LibraryStats,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewsItem {
    pub id: String,
    pub title: LocalizedText,
    #[serde(default)]
    pub summary: Option<LocalizedText>,
    pub content_html: LocalizedText,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub sort_key: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewsFeed {
    pub items: Vec<NewsItem>,
    pub source: String,
    pub fetched_at: String,
    pub offline: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub available: bool,
    pub release_name: String,
    pub notes: String,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    #[serde(default)]
    pub asset_sha256: Option<String>,
    pub published_at: Option<String>,
    pub error: Option<String>,
}

impl AppUpdateInfo {
    pub fn none(current: &str, error: Option<String>) -> Self {
        Self {
            current_version: current.to_string(),
            latest_version: current.to_string(),
            available: false,
            release_name: String::new(),
            notes: String::new(),
            release_url: "https://github.com/al1ster13/UTILHELP/releases".to_string(),
            asset_name: None,
            asset_url: None,
            asset_size: None,
            asset_sha256: None,
            published_at: None,
            error,
        }
    }
}

/// Результат проверки соединения с сервером UTILHELP.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerProbe {
    pub ok: bool,
    #[serde(default)]
    pub items: Option<usize>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolsStatus {
    pub rustyfiles_path: Option<String>,
    pub rustyfiles_found: bool,
    pub hyperdownload_path: Option<String>,
    pub hyperdownload_found: bool,
    pub hyperdownload_running: bool,
    pub rarchive_bundled: bool,
    pub external_tool_registered: bool,
    pub downloads_dir: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_text_falls_back_both_ways() {
        let ru_only = LocalizedText::new("Привет", "");
        assert_eq!(ru_only.get("en"), "Привет");
        let en_only = LocalizedText::new("", "Hello");
        assert_eq!(en_only.get("ru"), "Hello");
        assert_eq!(LocalizedText::new("", "").get("en"), "");
    }

    #[test]
    fn sort_order_defaults_to_100_but_explicit_zero_is_preserved() {
        let category: CategoryDef = serde_json::from_str(
            r#"{"id":"browsers","name":{"ru":"Браузеры","en":"Browsers"}}"#,
        )
        .unwrap();
        assert_eq!(category.sort_order, 100);
        let category: CategoryDef = serde_json::from_str(
            r#"{"id":"browsers","name":{"ru":"Браузеры","en":"Browsers"},"sort_order":0}"#,
        )
        .unwrap();
        assert_eq!(category.sort_order, 0);
        let tag: TagDef = serde_json::from_str(
            r#"{"id":"release","name":{"ru":"Релиз","en":"Release"}}"#,
        )
        .unwrap();
        assert_eq!(tag.sort_order, 100);
        let tag: TagDef = serde_json::from_str(
            r#"{"id":"release","name":{"ru":"Релиз","en":"Release"},"sort_order":0}"#,
        )
        .unwrap();
        assert_eq!(tag.sort_order, 0);
    }
}
