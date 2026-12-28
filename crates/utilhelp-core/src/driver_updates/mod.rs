//! Центр обновления драйверов: модели, парсинг заголовков WUA,
//! классификация «отсутствует/устарел» и слияние состояний задания.
//! Чистые функции компилируются на всех ОС; модуль `wua` доступен только в Windows.

use crate::catalog::item_display_name;
use crate::model::{CatalogItem, InstalledDriver, ItemView};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::OnceLock;

pub const SOURCE_WINDOWS_UPDATE: &str = "windows_update";
pub const SOURCE_CATALOG: &str = "catalog";

pub const KIND_MISSING: &str = "missing";
pub const KIND_OUTDATED: &str = "outdated";

pub const STATE_AVAILABLE: &str = "available";
pub const STATE_QUEUED: &str = "queued";
pub const STATE_DOWNLOADING: &str = "downloading";
pub const STATE_DOWNLOADED: &str = "downloaded";
pub const STATE_INSTALLING: &str = "installing";
pub const STATE_INSTALLED: &str = "installed";
pub const STATE_REBOOT_REQUIRED: &str = "reboot_required";
pub const STATE_LAUNCHED: &str = "launched";
pub const STATE_ERROR: &str = "error";
pub const STATE_CANCELLED: &str = "cancelled";
pub const STATE_MANUAL_REQUIRED: &str = "manual_required";

/// Пункт списка обновлений драйверов (из отчёта скана или задания).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DriverUpdateItem {
    pub id: String,
    pub source: String,
    pub source_id: String,
    pub name: String,
    #[serde(default)]
    pub provider: Option<String>,
    pub class: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub installed_version: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    pub kind: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub requires_reboot: bool,
    pub state: String,
    #[serde(default)]
    pub progress: u8,
    #[serde(default)]
    pub error: Option<String>,
}

/// Результат скана обновлений драйверов.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DriverScanReport {
    #[serde(default)]
    pub scanned_at: String,
    #[serde(default)]
    pub installed_count: usize,
    #[serde(default)]
    pub items: Vec<DriverUpdateItem>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Пакетное задание установки драйверов.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DriverUpdateJob {
    pub id: String,
    pub running: bool,
    pub started_at: String,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub items: Vec<DriverUpdateItem>,
    #[serde(default)]
    pub error: Option<String>,
}

/// Состояние центра обновлений драйверов.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DriverUpdaterState {
    #[serde(default)]
    pub report: DriverScanReport,
    #[serde(default)]
    pub job: Option<DriverUpdateJob>,
    #[serde(default)]
    pub scanning: bool,
}

/// Сырое обновление WUA из JSON-ответа helper-скрипта.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RawWuaUpdate {
    #[serde(default)]
    pub update_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub driver_class: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub hardware_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub reboot_required: bool,
    #[serde(default)]
    pub kb: Vec<String>,
}

/// Состояние одного пункта в state-файле helper-скрипта.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HelperItemState {
    pub id: String,
    pub state: String,
    #[serde(default)]
    pub progress: u8,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub reboot_required: bool,
}

/// State-файл helper-скрипта (режим Apply).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HelperStateFile {
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub items: Vec<HelperItemState>,
}

/// Файл результата helper-скрипта (режим Search).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchFile {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub updates: Vec<RawWuaUpdate>,
}

/// Провайдер, класс и версия, разобранные из заголовка обновления WUA.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedWuaTitle {
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

/// Проверка GUID формата WUA: 36 символов, 8-4-4-4-12 hex.
pub fn is_valid_wua_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        let is_dash = matches!(index, 8 | 13 | 18 | 23);
        if is_dash {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// ID пункта WUA: `wua:<guid в нижнем регистре>`.
pub fn wua_item_id(update_id: &str) -> String {
    format!("wua:{}", update_id.trim().to_ascii_lowercase())
}

/// ID каталожного пункта: `catalog:<item_id>`.
pub fn catalog_item_id(item_id: &str) -> String {
    format!("catalog:{item_id}")
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn version_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:^|\s)\(?v?(\d+(?:\.\d+)+)\)?\s*$").expect("корректный regex версии")
    })
}

fn hint_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(audioprocessingobject|audio|sound|media|ports|port|display|network|bluetooth|usb|storage|firmware|camera|printer|chipset|system)\b",
        )
        .expect("корректный regex подсказок класса")
    })
}

/// Подсказка класса по тексту заголовка, когда провайдер и класс не разделены « - ».
fn class_hint(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let m = hint_regex().find(&lower)?;
    let class = match m.as_str() {
        "audioprocessingobject" | "audio" | "sound" | "media" => "Audio",
        "ports" | "port" => "Ports",
        "display" => "Display",
        "network" => "Network",
        "bluetooth" => "Bluetooth",
        "usb" => "USB",
        "storage" => "Storage",
        "firmware" => "Firmware",
        "camera" => "Camera",
        "printer" => "Printer",
        "chipset" => "Chipset",
        "system" => "System",
        _ => return None,
    };
    Some(class.to_string())
}

/// Разбор заголовка обновления WUA: версия в конце (опционально `v` и/или скобки),
/// префикс с « - » из 2+ частей даёт провайдера и класс; иначе класс ищется по подсказке.
pub fn parse_wua_title(title: &str) -> ParsedWuaTitle {
    let text = title.trim();
    if text.is_empty() {
        return ParsedWuaTitle::default();
    }
    let mut version = None;
    let mut prefix = text;
    if let Some(captures) = version_regex().captures(text) {
        if let Some(m) = captures.get(1) {
            version = Some(m.as_str().to_string());
        }
        let whole = captures.get(0).expect("совпадение целиком");
        // Отделитель « - » перед версией не относится к классу.
        prefix = text[..whole.start()]
            .trim_end()
            .trim_end_matches('-')
            .trim_end();
    }
    let parts: Vec<&str> = prefix.split(" - ").map(str::trim).collect();
    let (provider, class) = if parts.len() >= 2 {
        let provider = non_empty(Some(parts[0]));
        let class = non_empty(Some(&parts[1..].join(" - ")));
        (provider, class)
    } else {
        (None, class_hint(prefix))
    };
    ParsedWuaTitle {
        provider,
        class,
        version,
    }
}

/// Нормализация класса WUA в группу для сопоставления с установленными драйверами.
pub fn class_group(raw: &str) -> &'static str {
    let lower = raw.trim().to_lowercase();
    if lower.is_empty() {
        return "other";
    }
    if lower.contains("audioprocessingobject")
        || lower.contains("audio")
        || lower.contains("media")
        || lower.contains("sound")
    {
        return "audio";
    }
    if lower.contains("display")
        || lower.contains("video")
        || lower.contains("monitor")
        || lower.contains("graphics")
        || lower == "gpu"
    {
        return "display";
    }
    if lower.contains("bluetooth") {
        return "bluetooth";
    }
    if lower.contains("usb") {
        return "usb";
    }
    if lower.contains("network")
        || lower.contains("ethernet")
        || lower.contains("wireless")
        || lower.contains("wi-fi")
        || lower.contains("wifi")
        || lower == "net"
        || lower.contains("net ")
        || lower.starts_with("net")
    {
        return "network";
    }
    if lower.contains("printer") || lower.contains("print") || lower.contains("imaging") {
        return "printer";
    }
    if lower.contains("camera") || lower.contains("webcam") {
        return "camera";
    }
    if lower.contains("firmware") {
        return "firmware";
    }
    if lower.contains("port")
        || lower.contains("serial")
        || lower.contains("communications")
        || lower == "com"
        || lower.starts_with("com")
        || lower.contains("uart")
    {
        return "ports";
    }
    let has_ata_token = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| matches!(token, "ata" | "sata" | "ahci" | "ide"));
    if lower.contains("storage")
        || lower.contains("hdc")
        || lower.contains("disk")
        || lower.contains("scsi")
        || lower.contains("nvme")
        || has_ata_token
        || lower.contains("raid")
        || lower.contains("cdrom")
        || lower.contains("floppy")
        || lower.contains("volume")
    {
        return "storage";
    }
    if lower.contains("hid")
        || lower.contains("keyboard")
        || lower.contains("mouse")
        || lower.contains("input")
        || lower.contains("touch")
    {
        return "input";
    }
    if lower.contains("system")
        || lower.contains("chipset")
        || lower.contains("processor")
        || lower == "cpu"
        || lower.contains("motherboard")
        || lower.contains("smbus")
        || lower.contains("acpi")
        || lower.contains("battery")
    {
        return "system";
    }
    "other"
}

/// Класс WUA из сырого поля, если оно пригодно для показа.
fn usable_raw_class(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // "Other hardware", "OtherHardware", "Other hardware  " — одно и то же пустое значение.
    let compact = trimmed.split_whitespace().collect::<Vec<_>>().join("").to_lowercase();
    if matches!(compact.as_str(), "otherhardware" | "other" | "unknown") {
        return None;
    }
    Some(trimmed.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn effective_provider(raw: &RawWuaUpdate, parsed: &ParsedWuaTitle) -> Option<String> {
    parsed.provider.clone().or_else(|| non_empty(raw.provider.as_deref()))
}

fn effective_class(raw: &RawWuaUpdate, parsed: &ParsedWuaTitle) -> String {
    parsed
        .class
        .as_deref()
        .and_then(usable_raw_class)
        .or_else(|| raw.driver_class.as_deref().and_then(usable_raw_class))
        .unwrap_or_else(|| "Other".to_string())
}

/// Установленная версия не старше предлагаемой в WUA: ложное «обновление» показывать нельзя.
fn is_not_newer_than_installed(wua_version: Option<&str>, installed_version: Option<&str>) -> bool {
    match (wua_version, installed_version) {
        (Some(wua), Some(inst)) => {
            matches!(
                crate::version::compare(wua, inst),
                Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
            )
        }
        _ => false,
    }
}

/// Классификация доступного обновления Windows Update: всегда `kind = "outdated"` (WUA ищет
/// `IsInstalled=0`, то есть обновления существующих устройств, а не «отсутствующее железо»).
/// `installed_version` заполняется ТОЛЬКО при достоверном совпадении (полный HWID или точное имя модели).
/// Возвращает `None`, если точно сопоставленный установленный драйвер уже не старше версии из WUA.
pub fn classify_wua_update(
    raw: &RawWuaUpdate,
    parsed: &ParsedWuaTitle,
    installed: &[InstalledDriver],
) -> Option<(String, Option<String>)> {
    // (1) Полное совпадение HWID: сравниваем строки целиком (список в WUA может быть через `;`),
    // без разбиения по `&` (`usb\vid_0e8d&pid_2000` — единый идентификатор).
    if let Some(hardware_id) = raw.hardware_id.as_deref() {
        let candidates: Vec<&str> = hardware_id
            .split(';')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        for candidate in &candidates {
            for driver in installed {
                let Some(device_id) = driver.device_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                if device_id.eq_ignore_ascii_case(candidate) {
                    if is_not_newer_than_installed(parsed.version.as_deref(), driver.version.as_deref()) {
                        return None;
                    }
                    return Some((KIND_OUTDATED.to_string(), driver.version.clone()));
                }
            }
        }
        // Дополнительно проверяем всю строку целиком на случай, если device_id хранит несколько ID через ';'.
        let whole = hardware_id.trim();
        for driver in installed {
            let Some(device_id) = driver.device_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if device_id.eq_ignore_ascii_case(whole) {
                if is_not_newer_than_installed(parsed.version.as_deref(), driver.version.as_deref()) {
                    return None;
                }
                return Some((KIND_OUTDATED.to_string(), driver.version.clone()));
            }
        }
    }

    // (2) Точное совпадение DriverModel с именем установленного драйвера (не подстрока!).
    if let Some(model) = non_empty(raw.model.as_deref()) {
        for driver in installed {
            let name = driver.name.trim();
            if !name.is_empty() && model.eq_ignore_ascii_case(name) {
                if is_not_newer_than_installed(parsed.version.as_deref(), driver.version.as_deref()) {
                    return None;
                }
                return Some((KIND_OUTDATED.to_string(), driver.version.clone()));
            }
        }
    }

    // Точного устройства не нашли: версию «первого драйвера той же группы» не выдумываем.
    Some((KIND_OUTDATED.to_string(), None))
}

/// Нормализация сырого обновления WUA в пункт отчёта.
/// `None` для пустого/невалидного `update_id` или пустого `title`.
pub fn normalize_wua_update(
    raw: &RawWuaUpdate,
    installed: &[InstalledDriver],
) -> Option<DriverUpdateItem> {
    let update_id = raw.update_id.trim().to_ascii_lowercase();
    if !is_valid_wua_guid(&update_id) {
        return None;
    }
    let title = raw.title.trim();
    if title.is_empty() {
        return None;
    }
    let parsed = parse_wua_title(title);
    let (kind, installed_version) = classify_wua_update(raw, &parsed, installed)?;
    let name = non_empty(raw.model.as_deref()).unwrap_or_else(|| title.to_string());
    let provider = effective_provider(raw, &parsed);
    let class = effective_class(raw, &parsed);
    let description = non_empty(raw.description.as_deref());
    Some(DriverUpdateItem {
        id: wua_item_id(&update_id),
        source: SOURCE_WINDOWS_UPDATE.to_string(),
        source_id: update_id,
        name,
        provider,
        class,
        version: parsed.version,
        installed_version,
        date: non_empty(raw.date.as_deref()),
        size_bytes: raw.size_bytes,
        kind,
        description,
        requires_reboot: raw.reboot_required,
        state: STATE_AVAILABLE.to_string(),
        progress: 0,
        error: None,
    })
}

/// Официальная страница для драйверов, которые вендор запрещает скачивать
/// сторонним программам (AMD отдаёт вместо установщика страницу Download-Incomplete).
/// `None` для обычных автоматически загружаемых позиций.
pub fn manual_download_url(item: &CatalogItem) -> Option<String> {
    let default = match item.id.as_str() {
        "amd-adrenalin" => "https://www.amd.com/en/support/download/drivers.html",
        "amd-ryzen-master" => "https://www.amd.com/en/products/software/ryzen-master.html",
        _ => return None,
    };
    let homepage = item
        .homepage
        .as_deref()
        .map(str::trim)
        .filter(|url| crate::util::validate_http_url(url).is_ok());
    Some(homepage.unwrap_or(default).to_string())
}

pub fn is_manual_download_item(item: &CatalogItem) -> bool {
    manual_download_url(item).is_some()
}

/// Запись каталога с ручной загрузкой по `source_id`/`id` пункта (для фильтрации старого кэша).
pub fn is_manual_download_source_id(source_id: &str, item_id: &str) -> bool {
    matches!(source_id.trim(), "amd-adrenalin" | "amd-ryzen-master")
        || matches!(item_id.trim(), "catalog:amd-adrenalin" | "catalog:amd-ryzen-master")
}

pub fn is_manual_report_item(item: &DriverUpdateItem) -> bool {
    is_manual_download_source_id(&item.source_id, &item.id)
}

/// Пункт отчёта из обновления существующего каталога UTILHELP.
/// `Some` только при `update_available` и наличии версии в `resolved`.
/// Ручные позиции (AMD) в пакетное обновление не попадают: их нельзя скачать программно.
pub fn catalog_update_item(item: &ItemView, lang: &str) -> Option<DriverUpdateItem> {
    if !item.update_available || is_manual_download_item(&item.item) {
        return None;
    }
    let resolved = item.resolved.as_ref()?;
    let version = resolved.version.clone()?;
    let name = item_display_name(&item.item, lang);
    let description = item
        .item
        .summary
        .as_ref()
        .map(|summary| summary.get(lang).to_string())
        .filter(|text| !text.trim().is_empty());
    Some(DriverUpdateItem {
        id: catalog_item_id(&item.item.id),
        source: SOURCE_CATALOG.to_string(),
        source_id: item.item.id.clone(),
        name,
        provider: non_empty(item.item.publisher.as_deref()),
        class: item.item.category.clone(),
        version: Some(version),
        installed_version: item.installed.version.clone(),
        date: None,
        size_bytes: resolved.size,
        kind: KIND_OUTDATED.to_string(),
        description,
        requires_reboot: false,
        state: STATE_AVAILABLE.to_string(),
        progress: 0,
        error: None,
    })
}

/// Выбор пунктов отчёта для нового задания: дедупликация с сохранением порядка,
/// проверка существования ID и GUID для WUA. Возвращает копии в состоянии `queued`.
pub fn select_items_for_job(
    report: &DriverScanReport,
    ids: &[String],
) -> std::result::Result<Vec<DriverUpdateItem>, String> {
    if ids.is_empty() {
        return Err("Не выбрано ни одного драйвера".to_string());
    }
    let mut seen: HashSet<&str> = HashSet::new();
    let mut selected = Vec::new();
    for id in ids {
        let key = id.as_str();
        if !seen.insert(key) {
            continue;
        }
        let item = report
            .items
            .iter()
            .find(|candidate| candidate.id == *id)
            .ok_or_else(|| format!("Неизвестный идентификатор обновления: {id}"))?;
        if is_manual_report_item(item) {
            return Err(format!(
                "«{}» нельзя скачать автоматически — откройте официальную страницу вендора",
                item.name
            ));
        }
        if item.source == SOURCE_WINDOWS_UPDATE && !is_valid_wua_guid(item.source_id.trim()) {
            return Err(format!(
                "Некорректный идентификатор обновления Windows Update: {id}"
            ));
        }
        let mut copy = item.clone();
        copy.state = STATE_QUEUED.to_string();
        copy.progress = 0;
        copy.error = None;
        selected.push(copy);
    }
    Ok(selected)
}

/// Применение state-файла helper-скрипта к заданию: обновляются только совпавшие по `id` пункты.
pub fn apply_helper_state(job: &mut DriverUpdateJob, state: &HelperStateFile) {
    for helper_item in &state.items {
        for item in job.items.iter_mut() {
            if item.id == helper_item.id {
                item.state = helper_item.state.clone();
                item.progress = helper_item.progress;
                item.error = helper_item.error.clone();
                item.requires_reboot |= helper_item.reboot_required;
            }
        }
    }
}

/// Терминальные состояния пункта задания.
pub fn is_terminal_state(state: &str) -> bool {
    matches!(
        state,
        STATE_INSTALLED
            | STATE_REBOOT_REQUIRED
            | STATE_LAUNCHED
            | STATE_ERROR
            | STATE_CANCELLED
            | STATE_MANUAL_REQUIRED
    )
}

/// Пометить отменёнными все незавершённые пункты задания.
pub fn cancel_incomplete_items(job: &mut DriverUpdateJob) {
    for item in job.items.iter_mut() {
        if !is_terminal_state(&item.state) {
            item.state = STATE_CANCELLED.to_string();
            item.progress = 100;
            item.error = None;
        }
    }
}

/// Пометить ошибкой все незавершённые пункты задания (например, отмена UAC или сбой helper).
pub fn fail_incomplete_items(job: &mut DriverUpdateJob, message: &str) {
    for item in job.items.iter_mut() {
        if !is_terminal_state(&item.state) {
            item.state = STATE_ERROR.to_string();
            item.progress = 100;
            item.error = Some(message.to_string());
        }
    }
}

#[cfg(windows)]
pub mod wua;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        CatalogItem, InstalledDriver, InstalledMatch, ItemKind, ItemView, LocalizedText,
        MatchRules, ResolvedRelease,
    };

    fn guid(n: u8) -> String {
        format!("12345678-1234-1234-1234-1234567890{:02x}", n)
    }

    fn driver(
        name: &str,
        version: Option<&str>,
        provider: Option<&str>,
        class: &str,
        device_id: Option<&str>,
    ) -> InstalledDriver {
        InstalledDriver {
            name: name.to_string(),
            version: version.map(str::to_string),
            provider: provider.map(str::to_string),
            class: class.to_string(),
            date: None,
            inf: None,
            device_id: device_id.map(str::to_string),
        }
    }

    fn raw(update_id: &str, title: &str) -> RawWuaUpdate {
        RawWuaUpdate {
            update_id: update_id.to_string(),
            title: title.to_string(),
            description: None,
            driver_class: None,
            provider: None,
            hardware_id: None,
            model: None,
            date: None,
            size_bytes: None,
            reboot_required: false,
            kb: Vec::new(),
        }
    }

    fn view(id: &str, version: Option<&str>, update_available: bool) -> ItemView {
        ItemView {
            item: CatalogItem {
                id: id.to_string(),
                kind: ItemKind::Driver,
                name: LocalizedText::new("Тест", "Test"),
                category: "gpu".to_string(),
                tags: vec![],
                publisher: Some("NVIDIA".to_string()),
                homepage: None,
                description: LocalizedText::new("Описание", "Description"),
                summary: Some(LocalizedText::new("Кратко", "Brief")),
                license: None,
                icon: None,
                match_rules: MatchRules::default(),
                sources: vec![],
                fallback: None,
                recommended_for: vec![],
                featured: false,
                keywords: vec![],
                hidden: false,
                updated_at: None,
            },
            resolved: Some(ResolvedRelease {
                item_id: id.to_string(),
                version: version.map(str::to_string),
                url: "https://example.com/setup.exe".to_string(),
                filename: None,
                size: Some(1024),
                sha256: None,
                source: "static".to_string(),
                resolved_at: "2026-12-20T00:00:00Z".to_string(),
                stale: false,
                note: None,
            }),
            installed: InstalledMatch {
                installed: true,
                name: Some("Тест".to_string()),
                version: Some("1.0".to_string()),
                location: None,
            },
            update_available,
            favorite: false,
            recommended: false,
            resolving: false,
            discovery_error: None,
        }
    }

    #[test]
    fn parse_title_provider_class_version() {
        let p = parse_wua_title("MediaTek Inc. - Ports - 3.0.1511.0");
        assert_eq!(p.provider.as_deref(), Some("MediaTek Inc."));
        assert_eq!(p.class.as_deref(), Some("Ports"));
        assert_eq!(p.version.as_deref(), Some("3.0.1511.0"));

        let p = parse_wua_title(
            "Microsoft Corporation AudioProcessingObject Driver Update (1.0.4.55794)",
        );
        assert_eq!(p.provider, None);
        assert_eq!(p.class.as_deref(), Some("Audio"));
        assert_eq!(p.version.as_deref(), Some("1.0.4.55794"));

        let p = parse_wua_title("Realtek Semiconductor Corp. - Network - 10.10.1.2");
        assert_eq!(p.provider.as_deref(), Some("Realtek Semiconductor Corp."));
        assert_eq!(p.class.as_deref(), Some("Network"));
        assert_eq!(p.version.as_deref(), Some("10.10.1.2"));
    }

    #[test]
    fn parse_title_without_version_and_edge_cases() {
        let p = parse_wua_title("Intel Corporation - Display - Drivers");
        assert_eq!(p.version, None);
        assert_eq!(p.provider.as_deref(), Some("Intel Corporation"));
        // По брифу всё после первого « - » относится к классу.
        assert_eq!(p.class.as_deref(), Some("Display - Drivers"));
        assert_eq!(class_group(p.class.as_deref().unwrap()), "display");

        // Несколько дефисов в классе.
        let p = parse_wua_title("Vendor - Class - Sub - 1.2.3.4");
        assert_eq!(p.provider.as_deref(), Some("Vendor"));
        assert_eq!(p.class.as_deref(), Some("Class - Sub"));
        assert_eq!(p.version.as_deref(), Some("1.2.3.4"));

        // Версия с префиксом v.
        let p = parse_wua_title("Acme - USB - v2.0.1");
        assert_eq!(p.version.as_deref(), Some("2.0.1"));
        assert_eq!(p.class.as_deref(), Some("USB"));

        // Пустой и пробельный заголовок.
        let p = parse_wua_title("");
        assert_eq!(p, ParsedWuaTitle::default());
        let p = parse_wua_title("   ");
        assert_eq!(p, ParsedWuaTitle::default());
    }

    #[test]
    fn class_group_mapping() {
        assert_eq!(class_group("Ports"), "ports");
        assert_eq!(class_group("COM"), "ports");
        assert_eq!(class_group("AudioProcessingObject"), "audio");
        assert_eq!(class_group("MEDIA"), "audio");
        assert_eq!(class_group("Display"), "display");
        assert_eq!(class_group("Net"), "network");
        assert_eq!(class_group("Bluetooth"), "bluetooth");
        assert_eq!(class_group("USB"), "usb");
        assert_eq!(class_group("HDC"), "storage");
        assert_eq!(class_group("Printer"), "printer");
        assert_eq!(class_group("Camera"), "camera");
        assert_eq!(class_group("Firmware"), "firmware");
        assert_eq!(class_group("HIDClass"), "input");
        assert_eq!(class_group("Keyboard"), "input");
        assert_eq!(class_group("System"), "system");
        assert_eq!(class_group("OtherHardware"), "other");
        assert_eq!(class_group("Unknown"), "other");
        assert_eq!(class_group("Мышь"), "other");
        assert_eq!(class_group(""), "other");
    }

    #[test]
    fn classify_wua_unknown_device_is_outdated_without_invented_version() {
        let installed = vec![
            driver(
                "Android ADB Interface",
                Some("2.0.1.0"),
                Some("MediaTek"),
                "AndroidUsbDeviceClass",
                Some("USB\\VID_0E8D&PID_201C"),
            ),
            driver(
                "Communications Port (COM1)",
                Some("10.0.1.0"),
                Some("Microsoft"),
                "Ports",
                None,
            ),
        ];
        let mut r = raw("", "MediaTek Inc. - Ports - 3.0.1511.0");
        r.provider = Some("MediaTek Inc.".to_string());
        r.model = Some("MediaTek PreLoader USB VCOM (Android)".to_string());
        r.hardware_id = Some("usb\\vid_0e8d&pid_2000".to_string());
        let parsed = parse_wua_title(&r.title);
        // HWID отличается (PID_2000 против PID_201C), версии не подставляются от чужого драйвера.
        let (kind, installed_version) = classify_wua_update(&r, &parsed, &installed).unwrap();
        assert_eq!(kind, KIND_OUTDATED);
        assert_eq!(installed_version, None);
    }

    #[test]
    fn classify_microsoft_audio_does_not_borrow_realtek_version() {
        let installed = vec![driver(
            "Realtek(R) Audio",
            Some("6.0.9600.1"),
            Some("Realtek"),
            "MEDIA",
            None,
        )];
        let mut r = raw(
            &guid(1),
            "Microsoft Corporation AudioProcessingObject Driver Update (1.0.4.55794)",
        );
        r.provider = Some("Microsoft Corporation".to_string());
        r.model = Some("Voice Clarity".to_string());
        let parsed = parse_wua_title(&r.title);
        let (kind, installed_version) = classify_wua_update(&r, &parsed, &installed).unwrap();
        assert_eq!(kind, KIND_OUTDATED);
        assert_eq!(installed_version, None);
    }

    #[test]
    fn classify_voice_clarity_matches_exact_model_or_skips_older_update() {
        let mut r = raw(
            &guid(2),
            "Microsoft Corporation AudioProcessingObject Driver Update (1.0.4.55794)",
        );
        r.provider = Some("Microsoft Corporation".to_string());
        r.model = Some("Voice Clarity".to_string());
        let parsed = parse_wua_title(&r.title);

        let older_installed = vec![driver(
            "Voice Clarity",
            Some("1.0.4.10000"),
            Some("Microsoft Corporation"),
            "SoftwareComponent",
            None,
        )];
        let (kind, installed_version) = classify_wua_update(&r, &parsed, &older_installed).unwrap();
        assert_eq!(kind, KIND_OUTDATED);
        assert_eq!(installed_version.as_deref(), Some("1.0.4.10000"));

        // Установленная версия уже новее версии WUA — ложное «обновление» скрывается.
        let newer_installed = vec![driver(
            "Voice Clarity",
            Some("1.0.5.0"),
            Some("Microsoft Corporation"),
            "SoftwareComponent",
            None,
        )];
        assert!(classify_wua_update(&r, &parsed, &newer_installed).is_none());
    }

    #[test]
    fn classify_realtek_network_does_not_guess_by_provider() {
        let installed = vec![driver(
            "Realtek PCIe GbE Family Controller",
            Some("10.10.0.1"),
            Some("Realtek Semiconductor Corp."),
            "Net",
            None,
        )];
        let mut r = raw(&guid(3), "Realtek - Network - 10.10.1.2");
        r.provider = Some("Realtek Semiconductor Corp.".to_string());
        let parsed = parse_wua_title(&r.title);
        let (kind, installed_version) = classify_wua_update(&r, &parsed, &installed).unwrap();
        assert_eq!(kind, KIND_OUTDATED);
        assert_eq!(installed_version, None);
    }

    #[test]
    fn classify_matches_full_hardware_id_only() {
        let installed = vec![driver(
            "USB-устройство ввода",
            Some("5.1.0.0"),
            Some("Fabrikam"),
            "HIDClass",
            Some("USB\\VID_1234&PID_5678"),
        )];
        let mut r = raw(&guid(4), "Contoso - Print - 5.2.0.0");
        r.provider = Some("Contoso".to_string());
        r.hardware_id = Some("USB\\VID_9999;USB\\VID_1234&PID_5678".to_string());
        let parsed = parse_wua_title(&r.title);
        let (kind, installed_version) = classify_wua_update(&r, &parsed, &installed).unwrap();
        assert_eq!(kind, KIND_OUTDATED);
        assert_eq!(installed_version.as_deref(), Some("5.1.0.0"));

        // Без разбиения по `&`: строка `VID_1234` отдельно не должна давать ложный матч.
        r.hardware_id = Some("USB\\VID_1234".to_string());
        let (_, guessed) = classify_wua_update(&r, &parsed, &installed).unwrap();
        assert_eq!(guessed, None);
    }

    #[test]
    fn class_group_and_class_filter_edge_cases() {
        assert_eq!(class_group("CFSMetadataServer"), "other");
        assert_eq!(class_group("SATA AHCI Controller"), "storage");
        assert_eq!(class_group("ATA"), "storage");
        assert_eq!(usable_raw_class("Other hardware").as_deref(), None);
        assert_eq!(usable_raw_class("OtherHardware"), None);
        assert_eq!(usable_raw_class("Other  Hardware"), None);
        let mut r = raw(&guid(40), "Contoso - Other hardware - 1.2.3.4");
        r.driver_class = Some("OtherHardware".to_string());
        let parsed = parse_wua_title(&r.title);
        assert_eq!(effective_class(&r, &parsed), "Other");
    }

    #[test]
    fn select_items_validates_and_marks_queued() {
        let mut item = normalize_wua_update(&{
            let mut r = raw(&guid(5), "Acme - USB - 1.2.3.4");
            r.provider = Some("Acme".to_string());
            r
        }, &[])
        .expect("валидный пункт");
        item.state = "available".to_string();
        let report = DriverScanReport {
            scanned_at: "2026-12-20T00:00:00Z".to_string(),
            installed_count: 1,
            items: vec![item.clone(), catalog_update_item(&view("nvidia", Some("9.0"), true), "ru").unwrap()],
            warnings: vec![],
        };

        // Пустой выбор.
        assert!(select_items_for_job(&report, &[]).is_err());

        // Неизвестный id.
        let err = select_items_for_job(&report, &["wua:unknown".to_string()]).unwrap_err();
        assert!(err.contains("unknown"), "err = {err}");

        // Дубликаты схемы и сохранение порядка.
        let selected = select_items_for_job(
            &report,
            &[
                "catalog:nvidia".to_string(),
                item.id.clone(),
                "catalog:nvidia".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].id, "catalog:nvidia");
        assert_eq!(selected[1].id, item.id);
        assert!(selected.iter().all(|i| i.state == "queued" && i.progress == 0 && i.error.is_none()));

        // WUA-пункт с невалидным GUID в отчёте.
        let mut broken = report.clone();
        broken.items[0].source_id = "not-a-guid".to_string();
        assert!(select_items_for_job(&broken, &[item.id.clone()]).is_err());
    }

    #[test]
    fn apply_helper_state_updates_matching_items() {
        let wua_item = DriverUpdateItem {
            id: format!("wua:{}", guid(7)),
            ..normalize_wua_update(&raw(&guid(7), "Acme - USB - 1.2.3.4"), &[]).unwrap()
        };
        let cat_item = catalog_update_item(&view("nvidia", Some("9.0"), true), "ru").unwrap();
        let mut job = DriverUpdateJob {
            id: "job-1".to_string(),
            running: true,
            started_at: "2026-12-20T00:00:00Z".to_string(),
            finished_at: None,
            items: vec![wua_item.clone(), cat_item.clone()],
            error: None,
        };

        let helper_state = HelperStateFile {
            finished: false,
            error: None,
            items: vec![
                HelperItemState {
                    id: wua_item.id.clone(),
                    state: "downloaded".to_string(),
                    progress: 45,
                    error: None,
                    reboot_required: true,
                },
                HelperItemState {
                    id: "wua:чужой".to_string(),
                    state: "error".to_string(),
                    progress: 100,
                    error: Some("чужая ошибка".to_string()),
                    reboot_required: false,
                },
            ],
        };
        apply_helper_state(&mut job, &helper_state);
        assert_eq!(job.items[0].state, "downloaded");
        assert_eq!(job.items[0].progress, 45);
        assert!(job.items[0].requires_reboot);
        assert_eq!(job.items[0].error, None);
        assert_eq!(job.items[1], cat_item);

        // Повторное состояние с ошибкой не сбрасывает флаг перезагрузки (OR-семантика).
        let error_state = HelperStateFile {
            finished: false,
            error: None,
            items: vec![HelperItemState {
                id: wua_item.id.clone(),
                state: "error".to_string(),
                progress: 100,
                error: Some("boom".to_string()),
                reboot_required: false,
            }],
        };
        apply_helper_state(&mut job, &error_state);
        assert_eq!(job.items[0].state, "error");
        assert_eq!(job.items[0].progress, 100);
        assert_eq!(job.items[0].error.as_deref(), Some("boom"));
        assert!(job.items[0].requires_reboot, "requires_reboot должен сохраняться по OR");
    }

    #[test]
    fn fail_incomplete_marks_only_non_terminal() {
        let mut items = Vec::new();
        for (n, state) in [
            (1u8, "queued"),
            (2u8, "installed"),
            (3u8, "launched"),
            (4u8, "reboot_required"),
            (5u8, "error"),
            (6u8, "downloading"),
        ] {
            let mut it = normalize_wua_update(&raw(&guid(n), "Acme - USB - 1.0.0.0"), &[]).unwrap();
            it.state = state.to_string();
            it.progress = 15;
            items.push(it);
        }
        let mut job = DriverUpdateJob {
            id: "job-2".to_string(),
            running: true,
            started_at: String::new(),
            finished_at: None,
            items,
            error: None,
        };
        fail_incomplete_items(&mut job, "UAC отклонён");
        assert_eq!(job.items[0].state, "error");
        assert_eq!(job.items[0].progress, 100);
        assert_eq!(job.items[0].error.as_deref(), Some("UAC отклонён"));
        assert_eq!(job.items[1].state, "installed");
        assert_eq!(job.items[1].error, None);
        assert_eq!(job.items[2].state, "launched");
        assert_eq!(job.items[3].state, "reboot_required");
        assert_eq!(job.items[4].state, "error");
        assert_eq!(job.items[4].error, None);
        assert_eq!(job.items[5].state, "error");
        assert_eq!(job.items[5].progress, 100);
    }

    #[test]
    fn normalize_wua_update_fields_and_guards() {
        let mut r = raw(&guid(8).to_uppercase(), "MediaTek Inc. - Ports - 3.0.1511.0");
        r.provider = Some("MediaTek Inc.".to_string());
        r.model = Some("MediaTek PreLoader USB VCOM (Android)".to_string());
        r.driver_class = Some("OtherHardware".to_string());
        r.date = Some("2026-01-02".to_string());
        r.size_bytes = Some(131820);
        r.reboot_required = true;
        r.description = Some("Описание".to_string());
        let item = normalize_wua_update(&r, &[]).unwrap();
        assert_eq!(item.id, format!("wua:{}", guid(8)));
        assert_eq!(item.source, SOURCE_WINDOWS_UPDATE);
        assert_eq!(item.source_id, guid(8));
        assert_eq!(item.name, "MediaTek PreLoader USB VCOM (Android)");
        assert_eq!(item.provider.as_deref(), Some("MediaTek Inc."));
        assert_eq!(item.class, "Ports");
        assert_eq!(item.version.as_deref(), Some("3.0.1511.0"));
        assert_eq!(item.installed_version, None);
        assert_eq!(item.date.as_deref(), Some("2026-01-02"));
        assert_eq!(item.size_bytes, Some(131820));
        assert_eq!(item.kind, KIND_OUTDATED);
        assert_eq!(item.description.as_deref(), Some("Описание"));
        assert!(item.requires_reboot);
        assert_eq!(item.state, "available");
        assert_eq!(item.progress, 0);
        assert!(item.error.is_none());

        // Без model имя берётся из title.
        let mut no_model = raw(&guid(9), "Microsoft Corporation AudioProcessingObject Driver Update (1.0.4.55794)");
        no_model.driver_class = Some("OtherHardware".to_string());
        let item = normalize_wua_update(&no_model, &[]).unwrap();
        assert_eq!(item.name, "Microsoft Corporation AudioProcessingObject Driver Update (1.0.4.55794)");
        assert_eq!(item.class, "Audio");
        assert_eq!(item.version.as_deref(), Some("1.0.4.55794"));

        // Пустой/невалидный GUID или пустой title — None.
        assert!(normalize_wua_update(&raw("", "Acme - USB - 1.0"), &[]).is_none());
        assert!(normalize_wua_update(&raw("not-a-guid", "Acme - USB - 1.0"), &[]).is_none());
        assert!(normalize_wua_update(&raw(&guid(10), "   "), &[]).is_none());
    }

    #[test]
    fn catalog_update_item_maps_fields() {
        let v = view("nvidia-app", Some("9.0.1"), true);
        let item = catalog_update_item(&v, "ru").unwrap();
        assert_eq!(item.id, "catalog:nvidia-app");
        assert_eq!(item.source, SOURCE_CATALOG);
        assert_eq!(item.source_id, "nvidia-app");
        assert_eq!(item.name, "Тест");
        assert_eq!(item.kind, KIND_OUTDATED);
        assert_eq!(item.class, "gpu");
        assert_eq!(item.version.as_deref(), Some("9.0.1"));
        assert_eq!(item.installed_version.as_deref(), Some("1.0"));
        assert_eq!(item.size_bytes, Some(1024));
        assert_eq!(item.provider.as_deref(), Some("NVIDIA"));
        assert_eq!(item.description.as_deref(), Some("Кратко"));
        assert_eq!(item.state, "available");
        assert!(!item.requires_reboot);
        assert!(item.error.is_none());

        assert!(catalog_update_item(&view("x", Some("1.0"), false), "ru").is_none());
        assert!(catalog_update_item(&view("x", None, true), "ru").is_none());
    }

    #[test]
    fn manual_amd_items_use_vendor_page_and_skip_batch_updates() {
        let adrenalin = view("amd-adrenalin", Some("26.12.1"), true);
        let url = manual_download_url(&adrenalin.item).expect("AMD Adrenalin — ручная загрузка");
        assert!(url.contains("amd.com"));
        assert!(is_manual_download_item(&adrenalin.item));
        assert!(
            catalog_update_item(&adrenalin, "ru").is_none(),
            "AMD нельзя ставить пакетно: вендор отдаёт HTML вместо установщика"
        );

        let ryzen = view("amd-ryzen-master", Some("3.1.2"), true);
        assert!(manual_download_url(&ryzen.item).unwrap().contains("ryzen-master"));
        assert!(catalog_update_item(&ryzen, "ru").is_none());

        assert!(manual_download_url(&view("nvidia-app", Some("9.0"), true).item).is_none());
    }

    #[test]
    fn ids_and_guid_validation() {
        assert_eq!(
            wua_item_id("12345678-1234-1234-1234-1234567890AB"),
            "wua:12345678-1234-1234-1234-1234567890ab"
        );
        assert_eq!(catalog_item_id("nvidia-app"), "catalog:nvidia-app");
        assert!(is_valid_wua_guid("12345678-1234-1234-1234-1234567890ab"));
        assert!(is_valid_wua_guid("12345678-1234-1234-1234-1234567890AB"));
        assert!(!is_valid_wua_guid("12345678-1234-1234-1234-1234567890a"));
        assert!(!is_valid_wua_guid("123456781234123412341234567890ab"));
        assert!(!is_valid_wua_guid("zzzzzzzz-1234-1234-1234-1234567890ab"));
    }

    #[test]
    fn terminal_states() {
        for s in ["installed", "reboot_required", "launched", "error", "cancelled", "manual_required"] {
            assert!(is_terminal_state(s), "{s}");
        }
        for s in ["available", "queued", "downloading", "downloaded", "installing", ""] {
            assert!(!is_terminal_state(s), "{s}");
        }
    }
}
