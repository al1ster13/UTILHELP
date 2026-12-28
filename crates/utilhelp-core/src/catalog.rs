use crate::error::{Result, UtilError};
use crate::model::{CatalogItem, CategoryDef, ItemKind, LocalizedText, MatchRules, SourceSpec, TagDef};
use crate::paths::AppPaths;
use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;

pub const BUILTIN_CATALOG: &str = include_str!("../../../catalog/catalog.json");
/// Максимальная поддерживаемая версия формата каталога.
pub const SUPPORTED_CATALOG_VERSION: u32 = 2;

#[derive(Clone, Debug, Deserialize)]
struct CatalogFile {
    /// Версия формата: 0/1 — встроенный/старый формат, 2 — с сервера. Новее 2 отклоняется.
    #[serde(default)]
    version: u32,
    #[serde(default)]
    generated_at: Option<String>,
    #[serde(default)]
    categories: Vec<CategoryDef>,
    #[serde(default)]
    tags: Vec<TagDef>,
    #[serde(default)]
    items: Vec<CatalogItem>,
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub items: Vec<CatalogItem>,
    index: HashMap<String, usize>,
    pub categories: Vec<CategoryDef>,
    pub tags: Vec<TagDef>,
    pub remote_loaded: bool,
    pub local_loaded: bool,
    pub generated_at: Option<String>,
}

impl Catalog {
    /// Каталог с сервера (если он загружен) или встроенный каталог как fallback.
    /// Локальный `catalog.local.json` накладывается поверх.
    pub fn load(paths: &AppPaths, remote_url: Option<&str>) -> Result<Self> {
        let mut catalog = match remote_url.map(str::trim).filter(|u| !u.is_empty()) {
            Some(url) => match read_remote_catalog(paths, url) {
                Some(text) => match Self::from_json_str(&text) {
                    Ok(mut remote) => {
                        remote.remote_loaded = true;
                        remote
                    }
                    Err(err) => {
                        crate::paths::append_log(paths, &format!("remote catalog skipped: {err}"));
                        Self::from_json_str(BUILTIN_CATALOG)?
                    }
                },
                None => Self::from_json_str(BUILTIN_CATALOG)?,
            },
            None => Self::from_json_str(BUILTIN_CATALOG)?,
        };
        let local = paths.catalog_local_file();
        if local.exists() {
            match std::fs::read_to_string(&local).map_err(UtilError::from).and_then(|text| catalog.merge_json(&text)) {
                Ok(()) => catalog.local_loaded = true,
                Err(err) => crate::paths::append_log(paths, &format!("local catalog skipped: {err}")),
            }
        }
        Ok(catalog)
    }

    pub fn from_json_str(text: &str) -> Result<Self> {
        let file: CatalogFile = serde_json::from_str(text)?;
        let mut catalog = Self {
            items: Vec::new(),
            index: HashMap::new(),
            categories: Vec::new(),
            tags: Vec::new(),
            remote_loaded: false,
            local_loaded: false,
            generated_at: None,
        };
        catalog.apply_file(file)?;
        Ok(catalog)
    }

    /// Слияние по id: существующая запись заменяется, новая добавляется.
    /// Справочники categories/tags и generated_at заменяются, если присутствуют в файле.
    /// Файл проверяется целиком до применения: при ошибке каталог не меняется.
    pub fn merge_json(&mut self, text: &str) -> Result<()> {
        let file: CatalogFile = serde_json::from_str(text)?;
        self.apply_file(file)
    }

    fn apply_file(&mut self, file: CatalogFile) -> Result<()> {
        if file.version > SUPPORTED_CATALOG_VERSION {
            return Err(UtilError::Data(format!(
                "неподдерживаемая версия каталога {} (поддерживается до {})",
                file.version, SUPPORTED_CATALOG_VERSION
            )));
        }
        for item in &file.items {
            // hidden используется как маркер удаления (в том числе для встроенных записей):
            // минимальная запись без sources/fallback допустима.
            if !item.hidden {
                validate_item(item)?;
            }
        }
        if !file.categories.is_empty() {
            self.categories = file.categories;
        }
        if !file.tags.is_empty() {
            self.tags = file.tags;
        }
        if file.generated_at.is_some() {
            self.generated_at = file.generated_at;
        }
        let hidden_ids: std::collections::HashSet<String> = file
            .items
            .iter()
            .filter(|item| item.hidden)
            .map(|item| item.id.clone())
            .collect();
        if !hidden_ids.is_empty() {
            self.items.retain(|existing| !hidden_ids.contains(&existing.id));
        }
        // Перестраиваем индекс один раз после удалений: дальше обновления O(1).
        self.rebuild_index();
        for item in file.items {
            if item.hidden {
                continue;
            }
            if let Some(&idx) = self.index.get(&item.id) {
                self.items[idx] = item;
            } else {
                self.index.insert(item.id.clone(), self.items.len());
                self.items.push(item);
            }
        }
        Ok(())
    }

    fn rebuild_index(&mut self) {
        self.index.clear();
        for (idx, item) in self.items.iter().enumerate() {
            self.index.insert(item.id.clone(), idx);
        }
    }

    pub fn get(&self, id: &str) -> Option<&CatalogItem> {
        self.index.get(id).and_then(|&i| self.items.get(i))
    }

    pub fn programs(&self) -> impl Iterator<Item = &CatalogItem> {
        self.items.iter().filter(|i| i.kind == ItemKind::Program)
    }

    pub fn drivers(&self) -> impl Iterator<Item = &CatalogItem> {
        self.items.iter().filter(|i| i.kind == ItemKind::Driver)
    }

    /// Сопоставить старые имена из favorites.json с id каталога.
    pub fn resolve_legacy_favorite(&self, legacy_name: &str) -> Option<String> {
        let needle = legacy_name.trim().to_ascii_lowercase();
        self.items
            .iter()
            .find(|item| {
                item.name.ru.trim().to_ascii_lowercase() == needle
                    || item.name.en.trim().to_ascii_lowercase() == needle
            })
            .map(|item| item.id.clone())
    }
}

/// Проверяет запись каталога. Общая валидация для ядра, приложения и сервера.
pub fn validate_item(item: &CatalogItem) -> Result<()> {
    let id = &item.id;
    if id.is_empty()
        || id.len() > 64
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(UtilError::Data(format!("недопустимый id каталога: {id}")));
    }
    if item.name.ru.trim().is_empty() && item.name.en.trim().is_empty() {
        return Err(UtilError::Data(format!("запись {id} без названия")));
    }
    if item.category.trim().is_empty() {
        return Err(UtilError::Data(format!("запись {id} без категории")));
    }
    for pattern in &item.match_rules.names {
        Regex::new(pattern).map_err(|e| {
            UtilError::Data(format!("некорректный шаблон match.names у {id}: {e}"))
        })?;
    }
    for exe in &item.match_rules.exe {
        if exe.trim().is_empty() || exe.contains('/') || exe.contains('\\') {
            return Err(UtilError::Data(format!(
                "некорректное имя файла match.exe у {id}: {exe}"
            )));
        }
    }
    if item.sources.is_empty() && item.fallback.is_none() {
        return Err(UtilError::Data(format!(
            "запись {id} должна иметь хотя бы один источник (sources) или fallback"
        )));
    }
    if let Some(homepage) = &item.homepage {
        validate_http_url(homepage, "homepage", id)?;
    }
    if let Some(fallback) = &item.fallback {
        validate_http_url(&fallback.url, "fallback.url", id)?;
    }
    if let Some(icon) = &item.icon {
        validate_icon(icon, id)?;
    }
    for source in &item.sources {
        match source {
            SourceSpec::Html { url, regex, .. } => {
                validate_http_url(url, "html.url", id)?;
                Regex::new(regex).map_err(|e| {
                    UtilError::Data(format!("некорректный шаблон html.regex у {id}: {e}"))
                })?;
            }
            SourceSpec::Github { repo, asset, tag, .. } => {
                if !is_valid_github_repo(repo) {
                    return Err(UtilError::Data(format!(
                        "некорректный github.repo у {id}: {repo}"
                    )));
                }
                if asset.trim().is_empty() {
                    return Err(UtilError::Data(format!(
                        "пустой github.asset у {id}"
                    )));
                }
                Regex::new(asset).map_err(|e| {
                    UtilError::Data(format!("некорректный шаблон github.asset у {id}: {e}"))
                })?;
                if let Some(pattern) = tag.as_deref() {
                    Regex::new(pattern).map_err(|e| {
                        UtilError::Data(format!("некорректный шаблон github.tag у {id}: {e}"))
                    })?;
                }
            }
            SourceSpec::JsonApi { url, .. } => {
                validate_http_url(url, "json_api.url", id)?;
            }
            SourceSpec::HttpLatest { url, version_regex, .. } => {
                validate_http_url(url, "http_latest.url", id)?;
                if let Some(pattern) = version_regex.as_deref().filter(|p| !p.trim().is_empty()) {
                    Regex::new(pattern).map_err(|e| {
                        UtilError::Data(format!(
                            "некорректный шаблон http_latest.version_regex у {id}: {e}"
                        ))
                    })?;
                }
            }
            SourceSpec::Static { url, .. } => {
                validate_http_url(url, "static.url", id)?;
            }
            SourceSpec::Winget { id: package, .. } => {
                if !is_valid_winget_id(package) {
                    return Err(UtilError::Data(format!(
                        "некорректный winget.id у {id}: {package}"
                    )));
                }
            }
            SourceSpec::Scoop { bucket, manifest, installer, .. } => {
                if !is_valid_slug_segment(bucket) || !is_valid_slug_segment(manifest) {
                    return Err(UtilError::Data(format!(
                        "некорректный scoop-источник у {id}: {bucket}/{manifest}"
                    )));
                }
                if let Some(pattern) = installer.as_deref() {
                    Regex::new(pattern).map_err(|e| {
                        UtilError::Data(format!("некорректный шаблон scoop.installer у {id}: {e}"))
                    })?;
                }
            }
        }
    }
    for entry in &item.recommended_for {
        if !is_valid_recommended_for(entry) {
            return Err(UtilError::Data(format!(
                "некорректное значение recommended_for у {id}: {entry}"
            )));
        }
    }
    Ok(())
}

fn validate_http_url(url: &str, field: &str, id: &str) -> Result<()> {
    match url::Url::parse(url) {
        Ok(parsed)
            if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() =>
        {
            Ok(())
        }
        _ => Err(UtilError::Data(format!(
            "некорректный URL {field} у {id}: {url}"
        ))),
    }
}

fn is_valid_icon_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn validate_icon(icon: &str, id: &str) -> Result<()> {
    let icon = icon.trim();
    if icon.is_empty() {
        return Ok(());
    }
    if let Some(rest) = icon.strip_prefix("brand:") {
        if is_valid_icon_key(rest) {
            return Ok(());
        }
    } else if let Some(rest) = icon.strip_prefix("url:") {
        return validate_http_url(rest, "icon", id);
    } else if let Some(rest) = icon.strip_prefix("media:") {
        if !rest.trim().is_empty() {
            return Ok(());
        }
    } else if icon.starts_with("http://") || icon.starts_with("https://") {
        // Публичный API сервера отдаёт иконки-URL уже без префикса `url:`.
        return validate_http_url(icon, "icon", id);
    } else if is_valid_icon_key(icon) {
        return Ok(());
    }
    Err(UtilError::Data(format!("некорректная иконка у {id}: {icon}")))
}

/// Сегмент slug для Scoop bucket/manifest: только латиница, цифры, `-`, `_`.
fn is_valid_slug_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// WinGet id: сегменты через точку (`Publisher.Package[.Component]`), без `/`, `..`, пробелов.
fn is_valid_winget_id(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 {
        return false;
    }
    let parts: Vec<&str> = value.split('.').collect();
    if parts.len() < 2 {
        return false;
    }
    parts.iter().all(|part| {
        !part.is_empty()
            && part
                .chars()
                .next()
                .map(|c| c.is_ascii_alphanumeric())
                .unwrap_or(false)
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+'))
    })
}

fn is_valid_github_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 100
        && segment != "."
        && segment != ".."
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn is_valid_github_repo(repo: &str) -> bool {
    match repo.split_once('/') {
        Some((owner, name)) => {
            !name.contains('/') && is_valid_github_segment(owner) && is_valid_github_segment(name)
        }
        None => false,
    }
}

fn is_valid_recommended_for(value: &str) -> bool {
    if value == "all" {
        return true;
    }
    let Some(rest) = value
        .strip_prefix("gpu:")
        .or_else(|| value.strip_prefix("cpu:"))
    else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn read_remote_catalog(paths: &AppPaths, url: &str) -> Option<String> {
    // Кэш удалённого фида скоупится по эффективному URL сервера; обновление выполняет AppService.
    std::fs::read_to_string(crate::paths::catalog_remote_cache_file(paths, url)).ok()
}

/// Стабильная метка `updated_at` для встроенных записей, импортированных сервером.
/// Отсутствующая дата в `catalog/catalog.json` и эта метка дают одинаковый отпечаток,
/// чтобы первое подключение к серверу не считалось изменением всех встроенных записей.
pub const BUILTIN_UPDATED_AT: &str = "2026-01-01T00:00:00Z";

/// Отпечаток записи каталога для обнаружения новых и изменившихся карточек.
/// Включает только поля, влияющие на разрешение и видимость записи.
pub fn catalog_fingerprint(item: &CatalogItem) -> String {
    let updated_at = item
        .updated_at
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != BUILTIN_UPDATED_AT);
    match serde_json::to_vec(&(
        &item.sources,
        &item.fallback,
        &item.match_rules,
        updated_at,
        item.hidden,
    )) {
        Ok(bytes) => crate::util::hex_sha256(&bytes),
        Err(_) => String::new(),
    }
}

/// id записей, которых нет в `prev` или чей отпечаток изменился.
/// Удалённые из каталога записи не возвращаются.
pub fn changed_item_ids(prev: &HashMap<String, String>, catalog: &Catalog) -> Vec<String> {
    let mut out = Vec::new();
    for item in &catalog.items {
        let fingerprint = catalog_fingerprint(item);
        if prev.get(&item.id).map(String::as_str) != Some(fingerprint.as_str()) {
            out.push(item.id.clone());
        }
    }
    out
}

/// Проверка, что запись содержит минимально необходимое для отображения.
pub fn item_display_name(item: &CatalogItem, lang: &str) -> String {
    let name = item.name.get(lang);
    if name.trim().is_empty() { item.name.get("ru").to_string() } else { name.to_string() }
}

/// Единый двуязычный текст для новых записей (например, локального каталога).
pub fn localized(ru: &str, en: &str) -> LocalizedText {
    LocalizedText::new(ru, en)
}

/// Пустые правила матчинга (например, для записи без автоопределения).
pub fn empty_match() -> MatchRules {
    MatchRules::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ItemKind;

    #[test]
    fn builtin_catalog_has_programs_and_drivers() {
        let catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        let programs = catalog.programs().count();
        let drivers = catalog.drivers().count();
        assert!(programs >= 36, "programs = {programs}");
        assert!(drivers >= 10, "drivers = {drivers}");
        for item in &catalog.items {
            assert!(!item.sources.is_empty() || item.fallback.is_some(), "{} без источников", item.id);
            assert!(!item.description.ru.trim().is_empty(), "{} без описания", item.id);
            assert!(!item.description.en.trim().is_empty(), "{} без английского описания", item.id);
            assert!(!item.category.trim().is_empty(), "{} без категории", item.id);
        }
        assert!(catalog.get("chrome").is_some());
        assert!(catalog.get("nvidia-app").is_some());
    }

    #[test]
    fn local_catalog_overrides_by_id_and_appends() {
        let mut catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        let before = catalog.items.len();
        let json = r#"{"items":[
            {"id":"chrome","kind":"program","name":{"ru":"Chrome Local","en":"Chrome Local"},"category":"browsers","description":{"ru":"x","en":"x"},"fallback":{"url":"https://example.com/chrome.exe"}},
            {"id":"custom-app","kind":"program","name":{"ru":"Custom","en":"Custom"},"category":"system","description":{"ru":"x","en":"x"},"fallback":{"url":"https://example.com/custom.exe"}}
        ]}"#;
        catalog.merge_json(json).unwrap();
        assert_eq!(catalog.items.len(), before + 1);
        assert_eq!(catalog.get("chrome").unwrap().name.ru, "Chrome Local");
        assert!(catalog.get("custom-app").is_some());
    }

    #[test]
    fn rejects_bad_regex_and_unsafe_id() {
        let mut catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        let bad_regex = r#"{"items":[{"id":"bad-regex","kind":"program","name":{"ru":"X","en":"X"},"category":"system","description":{"ru":"x","en":"x"},"match":{"names":["("]}}]}"#;
        assert!(catalog.merge_json(bad_regex).is_err());
        let bad_id = r#"{"items":[{"id":"../evil","kind":"program","name":{"ru":"X","en":"X"},"category":"system","description":{"ru":"x","en":"x"}}]}"#;
        assert!(catalog.merge_json(bad_id).is_err());
    }

    #[test]
    fn resolves_legacy_favorite_names() {
        let catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        assert_eq!(catalog.resolve_legacy_favorite("Google Chrome").as_deref(), Some("chrome"));
        assert_eq!(catalog.resolve_legacy_favorite("Rufus").as_deref(), Some("rufus"));
        assert_eq!(catalog.resolve_legacy_favorite("DirectX Runtime").as_deref(), Some("directx"));
        assert!(catalog.resolve_legacy_favorite("Неизвестная программа").is_none());
        let _ = ItemKind::Program;
    }

    #[test]
    fn hidden_builtin_item_is_removed_by_remote_override() {
        let mut catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        assert!(catalog.get("chrome").is_some());
        let json = r#"{"version":2,"items":[{"id":"chrome","kind":"program","name":{"ru":"Chrome","en":"Chrome"},"category":"browsers","description":{"ru":"x","en":"x"},"hidden":true}]}"#;
        catalog.merge_json(json).unwrap();
        assert!(catalog.get("chrome").is_none());
        assert!(catalog.items.iter().all(|i| i.id != "chrome"));
    }

    #[test]
    fn parses_categories_and_tags_from_version_2() {
        let json = r##"{"version":2,"categories":[{"id":"browsers","name":{"ru":"Браузеры","en":"Browsers"},"sort_order":10}],"tags":[{"id":"open-source","name":{"ru":"Открытый код","en":"Open source"},"color":"#4caf50","sort_order":5}],"items":[]}"##;
        let catalog = Catalog::from_json_str(json).unwrap();
        assert_eq!(catalog.categories.len(), 1);
        assert_eq!(catalog.tags[0].id, "open-source");
    }

    #[test]
    fn validate_item_rejects_missing_sources_and_bad_icon() {
        let mut item = Catalog::from_json_str(BUILTIN_CATALOG).unwrap().items[0].clone();
        item.sources.clear();
        item.fallback = None;
        assert!(validate_item(&item).is_err());
        let mut item2 = Catalog::from_json_str(BUILTIN_CATALOG).unwrap().items[0].clone();
        item2.icon = Some("url:ftp://example.com/x.png".into());
        assert!(validate_item(&item2).is_err());
    }

    #[test]
    fn validate_item_checks_urls_sources_and_recommended_for() {
        let base = Catalog::from_json_str(BUILTIN_CATALOG).unwrap().items[0].clone();
        assert!(validate_item(&base).is_ok());

        let mut bad_homepage = base.clone();
        bad_homepage.homepage = Some("ftp://example.com".into());
        assert!(validate_item(&bad_homepage).is_err());

        let mut bad_fallback = base.clone();
        bad_fallback.fallback = Some(crate::model::FallbackRelease {
            url: "javascript:alert(1)".into(),
            version: None,
            filename: None,
            sha256: None,
        });
        assert!(validate_item(&bad_fallback).is_err());

        let mut bad_html = base.clone();
        bad_html.sources = vec![SourceSpec::Html {
            url: "https://example.com".into(),
            regex: "(".into(),
            version_group: None,
            url_group: 0,
            filename: None,
        }];
        assert!(validate_item(&bad_html).is_err());

        let mut bad_repo = base.clone();
        bad_repo.sources = vec![SourceSpec::Github {
            repo: "no-slash".into(),
            asset: "x".into(),
            tag: None,
            prerelease: false,
        }];
        assert!(validate_item(&bad_repo).is_err());

        let mut bad_rec = base.clone();
        bad_rec.recommended_for = vec!["gpu:NVIDIA".into()];
        assert!(validate_item(&bad_rec).is_err());

        let mut icon_item = base.clone();
        for icon in ["brand:chrome", "url:https://example.com/i.png", "https://example.com/i.png", "media:abc123", "chrome", ""] {
            icon_item.icon = Some(icon.into());
            assert!(validate_item(&icon_item).is_ok(), "icon = {icon}");
        }
        for icon in ["media:", "brand:", "url:ftp://example.com/i.png"] {
            icon_item.icon = Some(icon.into());
            assert!(validate_item(&icon_item).is_err(), "icon = {icon}");
        }
    }

    #[test]
    fn changed_item_ids_reports_new_and_modified_items() {
        let catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        let mut prev = HashMap::new();
        for item in &catalog.items { prev.insert(item.id.clone(), catalog_fingerprint(item)); }
        let mut modified = catalog.clone();
        let idx = modified.items.iter().position(|i| i.id == "chrome").unwrap();
        modified.items[idx].updated_at = Some("2026-12-19T10:00:00Z".into());
        modified.items.push(CatalogItem { id: "new-app".into(), ..modified.items[idx].clone() });
        let changed = changed_item_ids(&prev, &modified);
        assert!(changed.contains(&"chrome".to_string()));
        assert!(changed.contains(&"new-app".to_string()));
        assert!(!changed.contains(&"vlc".to_string()));
    }

    #[test]
    fn load_reads_only_cache_for_requested_url() {
        let root = std::env::temp_dir().join(format!("uh-catalog-url-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let url_a = "https://a.example/api/v1/catalog";
        let url_b = "https://b.example/api/v1/catalog";
        let json = r#"{"version":2,"items":[{"id":"server-a-app","kind":"program","name":{"ru":"A","en":"A"},"category":"system","description":{"ru":"x","en":"x"},"fallback":{"url":"https://a.example/app.exe"},"updated_at":"2026-12-19T10:00:00Z"}]}"#;
        std::fs::write(crate::paths::catalog_remote_cache_file(&paths, url_a), json).unwrap();
        let loaded_a = Catalog::load(&paths, Some(url_a)).unwrap();
        assert!(loaded_a.get("server-a-app").is_some());
        assert!(loaded_a.get("chrome").is_none(), "каталог сервера заменяет встроенный");
        assert_eq!(loaded_a.items.len(), 1);
        assert!(loaded_a.remote_loaded);
        let loaded_b = Catalog::load(&paths, Some(url_b)).unwrap();
        assert!(loaded_b.get("server-a-app").is_none());
        assert!(!loaded_b.remote_loaded);
        let loaded_none = Catalog::load(&paths, None).unwrap();
        assert!(loaded_none.get("server-a-app").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_json_is_atomic_when_any_item_is_invalid() {
        let mut catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        let before_ids: Vec<String> = catalog.items.iter().map(|i| i.id.clone()).collect();
        let before_categories = catalog.categories.clone();
        let before_tags = catalog.tags.clone();
        let before_generated = catalog.generated_at.clone();
        let json = r##"{
            "version": 2,
            "generated_at": "2026-12-19T10:00:00Z",
            "categories": [{"id":"new-cat","name":{"ru":"Новая","en":"New"},"sort_order":1}],
            "tags": [{"id":"new-tag","name":{"ru":"Тег","en":"Tag"},"sort_order":1}],
            "items": [
                {"id":"valid-new","kind":"program","name":{"ru":"Ок","en":"Ok"},"category":"new-cat","description":{"ru":"x","en":"x"},"fallback":{"url":"https://example.com/a.exe"}},
                {"id":"invalid-new","kind":"program","name":{"ru":"Плохо","en":"Bad"},"category":"new-cat","description":{"ru":"x","en":"x"},"match":{"names":["("]},"fallback":{"url":"https://example.com/b.exe"}}
            ]
        }"##;
        assert!(catalog.merge_json(json).is_err());
        assert_eq!(catalog.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>(), before_ids);
        assert!(catalog.get("valid-new").is_none());
        assert_eq!(catalog.categories, before_categories);
        assert_eq!(catalog.tags, before_tags);
        assert_eq!(catalog.generated_at, before_generated);
    }

    #[test]
    fn validate_item_checks_category_exe_and_source_urls() {
        let base = Catalog::from_json_str(BUILTIN_CATALOG).unwrap().items[0].clone();

        let mut no_category = base.clone();
        no_category.category = "  ".into();
        assert!(validate_item(&no_category).is_err());

        let mut bad_exe = base.clone();
        bad_exe.match_rules.exe = vec!["C:\\Program Files\\app.exe".into()];
        assert!(validate_item(&bad_exe).is_err());

        let mut empty_exe = base.clone();
        empty_exe.match_rules.exe = vec!["  ".into()];
        assert!(validate_item(&empty_exe).is_err());

        let mut bad_json_api = base.clone();
        bad_json_api.sources = vec![SourceSpec::JsonApi {
            url: "ftp://example.com/feed.json".into(),
            version_path: "version".into(),
            url_path: "url".into(),
            sha256_path: None,
            filename_path: None,
        }];
        assert!(validate_item(&bad_json_api).is_err());

        let mut bad_http_latest = base.clone();
        bad_http_latest.sources = vec![SourceSpec::HttpLatest {
            url: "javascript:alert(1)".into(),
            filename: None,
            version_regex: Some("(".into()),
        }];
        assert!(validate_item(&bad_http_latest).is_err());

        let mut bad_static = base.clone();
        bad_static.sources = vec![SourceSpec::Static {
            url: "ftp://example.com/app.exe".into(),
            version: None,
            filename: None,
            sha256: None,
        }];
        assert!(validate_item(&bad_static).is_err());

        let mut bad_winget = base.clone();
        bad_winget.sources = vec![SourceSpec::Winget {
            id: " ".into(),
            arch: "x64".into(),
            installer_type: None,
        }];
        assert!(validate_item(&bad_winget).is_err());
    }

    #[test]
    fn builtin_to_server_transition_only_reports_new_or_changed_items() {
        let builtin = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        let prev: HashMap<String, String> = builtin
            .items
            .iter()
            .map(|item| (item.id.clone(), catalog_fingerprint(item)))
            .collect();

        // Сервер при импорте проставляет встроенным записям стабильную метку updated_at.
        let mut server = builtin.clone();
        for item in &mut server.items {
            item.updated_at = Some(BUILTIN_UPDATED_AT.to_string());
        }
        assert!(changed_item_ids(&prev, &server).is_empty());

        // Настоящие изменения (правила матчинга и новая запись) всё ещё обнаруживаются.
        let mut changed = server.clone();
        let idx = changed.items.iter().position(|item| item.id == "chrome").unwrap();
        changed.items[idx].match_rules.names.push("^Chrome Beta$".into());
        changed.items.push(CatalogItem { id: "server-new".into(), ..changed.items[idx].clone() });
        let ids = changed_item_ids(&prev, &changed);
        assert!(ids.contains(&"chrome".to_string()));
        assert!(ids.contains(&"server-new".to_string()));
        assert!(!ids.contains(&"vlc".to_string()));
    }

    #[test]
    fn visible_override_restores_hidden_item_and_index_stays_valid() {
        let mut catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        let before = catalog.items.len();
        let hidden = r#"{"items":[{"id":"chrome","kind":"program","name":{"ru":"Chrome","en":"Chrome"},"category":"browsers","description":{"ru":"x","en":"x"},"hidden":true}]}"#;
        catalog.merge_json(hidden).unwrap();
        assert!(catalog.get("chrome").is_none());
        assert_eq!(catalog.items.len(), before - 1);
        let visible = r#"{"items":[{"id":"chrome","kind":"program","name":{"ru":"Chrome","en":"Chrome"},"category":"browsers","description":{"ru":"x","en":"x"},"fallback":{"url":"https://example.com/chrome.exe"}}]}"#;
        catalog.merge_json(visible).unwrap();
        assert_eq!(catalog.get("chrome").unwrap().name.ru, "Chrome");
        assert_eq!(catalog.items.len(), before);
        for (idx, item) in catalog.items.iter().enumerate() {
            assert_eq!(catalog.index.get(&item.id), Some(&idx));
        }
    }

    #[test]
    fn rejects_unsupported_catalog_version() {
        let future = r#"{"version":3,"items":[]}"#;
        let err = Catalog::from_json_str(future).unwrap_err();
        assert!(err.to_string().contains("версия каталога"), "{err}");
        let mut catalog = Catalog::from_json_str(BUILTIN_CATALOG).unwrap();
        let before = catalog.items.len();
        assert!(catalog.merge_json(future).is_err());
        assert_eq!(catalog.items.len(), before, "отклонённый файл не должен менять каталог");
        assert!(Catalog::from_json_str(r#"{"version":2,"items":[]}"#).is_ok());
        assert!(Catalog::from_json_str(r#"{"items":[]}"#).is_ok());
    }

    #[test]
    fn validates_winget_and_scoop_slugs() {
        let base = Catalog::from_json_str(BUILTIN_CATALOG).unwrap().items[0].clone();
        let with_source = |source: SourceSpec| {
            let mut item = base.clone();
            item.sources = vec![source];
            item.fallback = None;
            item
        };
        for valid in ["Google.Chrome", "Microsoft.VCRedist.2015+.x64", "7zip.7zip"] {
            assert!(
                validate_item(&with_source(SourceSpec::Winget { id: valid.into(), arch: "x64".into(), installer_type: None })).is_ok(),
                "winget id должен приниматься: {valid}"
            );
        }
        for bad in ["Google.Chrome/../evil", "Google..Chrome", "Google Chrome", "Google", "../x.y", "Google.Chrome?x=1", "Google/Chrome"] {
            assert!(
                validate_item(&with_source(SourceSpec::Winget { id: bad.into(), arch: "x64".into(), installer_type: None })).is_err(),
                "некорректный winget id должен отклоняться: {bad}"
            );
        }
        let scoop = |bucket: &str, manifest: &str, installer: Option<&str>| SourceSpec::Scoop {
            bucket: bucket.into(),
            manifest: manifest.into(),
            arch: "64bit".into(),
            installer: installer.map(str::to_string),
        };
        assert!(validate_item(&with_source(scoop("Extras", "qbittorrent", Some(r"setup\.exe$")))).is_ok());
        for (bucket, manifest) in [("../Extras", "app"), ("Extra s", "app"), ("Extras", "../app"), ("Extras", "a/b"), ("Extras", "a b"), ("", "app"), ("Extras", "app?x=1")] {
            assert!(
                validate_item(&with_source(scoop(bucket, manifest, None))).is_err(),
                "некорректный scoop-источник должен отклоняться: {bucket}/{manifest}"
            );
        }
        assert!(validate_item(&with_source(scoop("Extras", "app", Some("(")))).is_err());
    }

    #[test]
    fn validates_github_repo_asset_and_tag_regex() {
        let base = Catalog::from_json_str(BUILTIN_CATALOG).unwrap().items[0].clone();
        let github = |repo: &str, asset: &str, tag: Option<&str>| SourceSpec::Github {
            repo: repo.into(),
            asset: asset.into(),
            tag: tag.map(str::to_string),
            prerelease: false,
        };
        let check = |source: SourceSpec| {
            let mut item = base.clone();
            item.sources = vec![source];
            item.fallback = None;
            validate_item(&item)
        };
        assert!(check(github("owner/repo", r"(?i)^app-[\d.]+\.exe$", Some(r"^v[\d.]+$"))).is_ok());
        assert!(check(github("org/.github", "app.exe", None)).is_ok());
        for (repo, asset, tag) in [
            ("../x", "app.exe", None),
            ("owner/repo/extra", "app.exe", None),
            ("own er/repo", "app.exe", None),
            ("owner/..", "app.exe", None),
            ("owner/repo", "", None),
            ("owner/repo", "(", None),
            ("owner/repo", "app.exe", Some("[")),
        ] {
            assert!(
                check(github(repo, asset, tag)).is_err(),
                "некорректный github-источник должен отклоняться: {repo} / {asset} / {tag:?}"
            );
        }
    }
}
