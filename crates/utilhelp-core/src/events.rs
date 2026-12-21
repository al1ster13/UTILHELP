use crate::driver_updates::{DriverScanReport, DriverUpdateJob};
use crate::model::{AppUpdateInfo, LibraryListing, ResolvedRelease, ScanReport, ToolsStatus};
use crate::settings::AppSettings;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

/// Состояние задания загрузки для UI.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DownloadJobView {
    pub id: String,
    pub item_id: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub filename: String,
    pub state: String,
    pub received: u64,
    pub total: Option<u64>,
    pub speed_bps: u64,
    pub eta_sec: Option<u64>,
    pub file_path: Option<String>,
    pub error: Option<String>,
    pub source: Option<String>,
}

/// События ядра. Tauri-оболочка пересылает их во фронтенд как `utilhelp://event`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AppEvent {
    ScanStarted,
    ScanFinished { report: ScanReport },
    DriverScanProgress { stage: String },
    DriverScanFinished { report: DriverScanReport },
    DriverUpdateState { job: DriverUpdateJob },
    CatalogProgress { done: usize, total: usize, item_id: String, name: String, version: Option<String>, error: Option<String> },
    CatalogFinished { resolved: usize, failed: usize, total: usize },
    CatalogReloaded { generated_at: Option<String> },
    DownloadProgress { job: DownloadJobView },
    DownloadState { job: DownloadJobView },
    LibraryChanged { listing: LibraryListing },
    NewsUpdated,
    ToolsChanged { tools: ToolsStatus },
    AppUpdate { info: AppUpdateInfo },
    AppUpdateProgress { received: u64, total: Option<u64>, state: String },
    Toast { level: String, title: String, message: String },
    /// Информационное сообщение, которое показывается даже при выключенных уведомлениях
    /// (например, итог ручной проверки обновлений из трея).
    Notice { title: String, message: String },
    CliCommand { command: CliCommand },
    /// Настройки изменены из оболочки (например, переключателем автозапуска в трее).
    SettingsChanged { settings: AppSettings },
}

/// Команды, пришедшие из второй копии процесса, CLI или системного уведомления.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum CliCommand {
    Show,
    Folder { path: String },
    Download { url: String },
    Open { path: String },
    /// Открыть карточку продукта или драйвера в каталоге.
    OpenItem { kind: String, id: String },
    /// Открыть центр обновления драйверов (обновление Windows Update).
    OpenDriverUpdater,
    /// Запустить скачивание и установку обновления UTILHELP.
    SelfUpdate,
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<AppEvent>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self { tx }
    }

    pub fn emit(&self, event: AppEvent) {
        // Если получателей нет (например, в юнит-тестах), событие просто отбрасывается.
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.tx.subscribe()
    }
}

/// Вспомогательная функция для сборки события о релизе.
pub fn resolved_toast(release: &ResolvedRelease) -> String {
    match &release.version {
        Some(v) => format!("{} · {}", release.source, v),
        None => release.source.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_reloaded_event_serializes_with_type_tag() {
        let json = serde_json::to_string(&AppEvent::CatalogReloaded { generated_at: Some("2026-12-19T10:00:00Z".into()) }).unwrap();
        assert!(json.contains("\"type\":\"catalog_reloaded\""));
    }

    #[test]
    fn driver_events_serialize_with_type_tags() {
        let progress = serde_json::to_string(&AppEvent::DriverScanProgress { stage: "devices".into() }).unwrap();
        assert!(progress.contains("\"type\":\"driver_scan_progress\""));
        let finished = serde_json::to_string(&AppEvent::DriverScanFinished { report: Default::default() }).unwrap();
        assert!(finished.contains("\"type\":\"driver_scan_finished\""));
        let job = DriverUpdateJob {
            id: "driver-1".into(),
            running: true,
            started_at: "2026-12-20T10:00:00+03:00".into(),
            finished_at: None,
            items: vec![],
            error: None,
        };
        let state = serde_json::to_string(&AppEvent::DriverUpdateState { job }).unwrap();
        assert!(state.contains("\"type\":\"driver_update_state\""));
    }
}
