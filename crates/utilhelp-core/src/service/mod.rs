use crate::autostart;
use crate::catalog::{catalog_fingerprint, changed_item_ids, item_display_name, Catalog};
use crate::discovery::cache::{build_client, HttpCache};
use crate::discovery::{Discovery, ResolveOutcome};
use crate::downloads::{DownloadManager, DownloadRequest};
use crate::driver_updates::{
    self, DriverScanReport, DriverUpdateItem, DriverUpdateJob, DriverUpdaterState,
    SOURCE_CATALOG, SOURCE_WINDOWS_UPDATE,
};
use crate::error::{Result, UtilError};
use crate::events::{AppEvent, CliCommand, DownloadJobView, EventBus};
use crate::integrations::hyperdownload::{self, HyperDownloadClient};
use crate::integrations::{rarchive_extract, register, rustyfiles};
use crate::library::list_library;
use crate::model::*;
use crate::news;
use crate::paths::{
    catalog_remote_cache_file, catalog_remote_meta_file, news_cache_file_for_url, AppPaths,
};
use crate::scan;
use crate::settings::AppSettings;
use crate::updates;
use crate::util::{
    normalize_sha256, now_iso, path_within, sanitize_filename, validate_http_url,
    validate_https_download_url,
};
use crate::version;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio_util::sync::CancellationToken;

mod drivers;
mod library;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CatalogProgress {
    pub running: bool,
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PathsInfo {
    pub data_dir: String,
    pub downloads_dir: String,
    pub log_file: String,
    pub catalog_local: String,
}

/// Источник и время последнего обновления каталога для UI.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogMeta {
    pub source: String,
    pub generated_at: Option<String>,
    pub fetched_at: Option<String>,
    pub remote_loaded: bool,
    pub local_loaded: bool,
    /// Последняя ошибка получения каталога с сервера (если была).
    #[serde(default)]
    pub error: Option<String>,
}

impl Default for CatalogMeta {
    fn default() -> Self {
        Self {
            source: "builtin".to_string(),
            generated_at: None,
            fetched_at: None,
            remote_loaded: false,
            local_loaded: false,
            error: None,
        }
    }
}

impl CatalogMeta {
    /// Собирает метаданные из загруженного каталога.
    pub fn from_catalog(catalog: &Catalog, fetched_at: Option<String>) -> Self {
        let source = match (catalog.remote_loaded, catalog.local_loaded) {
            (true, true) => "mixed",
            (true, false) => "remote",
            (false, true) => "local",
            (false, false) => "builtin",
        };
        Self {
            source: source.to_string(),
            generated_at: catalog.generated_at.clone(),
            fetched_at,
            remote_loaded: catalog.remote_loaded,
            local_loaded: catalog.local_loaded,
            error: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bootstrap {
    pub app_version: String,
    pub settings: AppSettings,
    pub programs: Vec<ItemView>,
    pub drivers: Vec<ItemView>,
    pub library: LibraryListing,
    pub scan: ScanReport,
    pub news: NewsFeed,
    pub downloads: Vec<DownloadJobView>,
    pub tools: ToolsStatus,
    pub app_update: Option<AppUpdateInfo>,
    pub catalog_progress: CatalogProgress,
    pub catalog_meta: CatalogMeta,
    pub catalog_categories: Vec<CategoryDef>,
    pub catalog_tags: Vec<TagDef>,
    #[serde(default)]
    pub driver_updater: DriverUpdaterState,
    pub library_override: Option<String>,
    pub pending_cli: Option<CliCommand>,
    pub paths: PathsInfo,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogRefreshResult {
    pub resolved: usize,
    pub failed: usize,
    pub total: usize,
    pub errors: HashMap<String, String>,
}

/// Итог немедленной перезагрузки после смены URL сервера/каталога/новостей.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UrlReloadResult {
    /// Удалённый каталог и новости получены без ошибок.
    pub ok: bool,
    /// Текст ошибки (сервер недоступен, некорректный фид и т. п.).
    pub error: Option<String>,
    /// id новых/изменившихся записей для фонового Auto-Discovery.
    pub changed_ids: Vec<String>,
    /// Новости показаны из кэша или встроенного списка.
    pub news_offline: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadStartResult {
    pub mode: String,
    pub job: Option<DownloadJobView>,
    pub gid: Option<String>,
}

/// Скачанный установщик обновления, разрешённый к запуску.
#[derive(Clone, Debug)]
struct UpdateInstaller {
    path: PathBuf,
    sha256: Option<String>,
}

/// Фасад ядра для Tauri-команд и CLI.
pub struct AppService {
    pub paths: AppPaths,
    pub bus: EventBus,
    pub settings: RwLock<AppSettings>,
    pub catalog: RwLock<Catalog>,
    pub discovery: RwLock<Discovery>,
    pub downloads: DownloadManager,
    pub scan: RwLock<ScanReport>,
    pub library_override: RwLock<Option<PathBuf>>,
    pub news: RwLock<NewsFeed>,
    pub app_update: RwLock<Option<AppUpdateInfo>>,
    pub catalog_progress: RwLock<CatalogProgress>,
    pub catalog_meta: RwLock<CatalogMeta>,
    pub tools: RwLock<ToolsStatus>,
    /// Состояние центра обновления драйверов: последний отчёт, задание и флаг скана.
    pub driver_updater: RwLock<DriverUpdaterState>,
    pub current_version: String,
    pending_cli: Mutex<Option<CliCommand>>,
    scanning: AtomicBool,
    refreshing: AtomicBool,
    driver_scanning: AtomicBool,
    driver_job_running: AtomicBool,
    resolving: RwLock<HashSet<String>>,
    discovery_errors: RwLock<HashMap<String, String>>,
    /// Сериализует изменения настроек и избранного.
    settings_mutex: Mutex<()>,
    /// Сериализует перезагрузку каталога и Auto-Discovery.
    catalog_mutex: tokio::sync::Mutex<()>,
    /// Сериализует скачивание установщика обновления.
    update_download_mutex: tokio::sync::Mutex<()>,
    /// Последний успешно скачанный установщик обновления (единственный разрешённый к запуску).
    last_update_installer: RwLock<Option<UpdateInstaller>>,
    /// Флаг отмены текущей распаковки архива.
    extract_cancel: Mutex<Option<Arc<AtomicBool>>>,
    /// Защита от одновременного запуска двух распаковок (общий токен затирался бы).
    extract_running: AtomicBool,
    /// Токен отмены текущего скачивания установщика самообновления.
    update_download_cancel: Mutex<Option<CancellationToken>>,
    /// Токен отмены текущего пакетного задания обновления драйверов.
    driver_job_cancel: Mutex<CancellationToken>,
}

impl AppService {
    pub fn new(current_version: &str) -> Arc<Self> {
        let paths = AppPaths::discover();
        let mut settings = AppSettings::load(&paths);
        let downloads_dir = settings.effective_downloads_dir(&paths);
        if let Err(err) = paths.ensure(&downloads_dir) {
            crate::paths::append_log(&paths, &format!("ensure dirs failed: {err}"));
        }

        // Необязательный удалённый фид каталога (server_url).
        // На старте читаем только локальный кэш/встроенный каталог: окно должно
        // появиться сразу, а сетевую проверку сервера выполняет фоновая задача.
        let catalog_url = settings.effective_catalog_url();
        let remote_url = if catalog_url.is_empty() { None } else { Some(catalog_url.as_str()) };
        let catalog = Catalog::load(&paths, remote_url).unwrap_or_else(|_| Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).expect("встроенный каталог"));
        let catalog_meta = catalog_meta_for_loaded(&paths, &catalog, &catalog_url);
        // Миграция старых избранных по именам.
        if settings.legacy_detected && !settings.legacy_favorites.is_empty() {
            let mut changed = false;
            for legacy in settings.legacy_favorites.clone() {
                if let Some(id) = catalog.resolve_legacy_favorite(&legacy)
                    && !settings.favorites.contains(&id) {
                        settings.favorites.push(id);
                        changed = true;
                    }
            }
            settings.legacy_favorites.clear();
            settings.legacy_detected = false;
            settings.favorites.sort();
            settings.favorites.dedup();
            if changed || !paths.settings_file().exists() {
                let _ = settings.save(&paths);
            }
        } else if !paths.settings_file().exists() {
            let _ = settings.save(&paths);
        }

        // Автозапуск: источник правды — запись в HKCU Run. Так подхватывается выбор
        // пользователя при установке, а ручное удаление из автозагрузки не отменяется.
        let registry_autostart = autostart::is_enabled();
        if registry_autostart != settings.autostart {
            settings.autostart = registry_autostart;
            let _ = settings.save(&paths);
        }
        if registry_autostart && !autostart::is_dev_executable() {
            // Нормализуем путь к установленному exe после переустановки или обновления.
            // Dev-сборка не должна перезаписывать автозапуск установленной копии.
            if let Err(err) = autostart::apply(true) {
                crate::paths::append_log(&paths, &format!("autostart sync failed: {err}"));
            }
        }

        let ttl = settings.catalog_ttl_hours as f64;
        let discovery = Discovery::new(paths.discovery_dir(), paths.resolved_file(), ttl);
        let bus = EventBus::new();
        let downloads = DownloadManager::new(bus.clone(), settings.max_concurrent_downloads as usize);
        let scan = scan::load_scan_cache(&paths).unwrap_or_else(ScanReport::empty);
        let lang = settings.language.clone();
        // Показываем сохранённые новости из кэша сразу, не дожидаясь сети.
        let news_cache = news_cache_file_for_url(&paths, &settings.effective_news_url());
        let news_feed = news::load_cached_feed(&news_cache).unwrap_or_else(|| news::builtin_feed(&lang));
        // HyperDownload не пингуем синхронно на старте: окно должно появляться сразу.
        // Актуальный статус инструментов обновит фоновая задача refresh_tools().
        let tools = hyperdownload::detect_tools(&settings, &paths, &downloads_dir, false);
        let driver_updater = DriverUpdaterState {
            report: load_driver_scan_cache(&paths).unwrap_or_default(),
            job: None,
            scanning: false,
        };

        Arc::new(Self {
            paths,
            bus,
            settings: RwLock::new(settings),
            catalog: RwLock::new(catalog),
            discovery: RwLock::new(discovery),
            downloads,
            scan: RwLock::new(scan),
            library_override: RwLock::new(None),
            news: RwLock::new(news_feed),
            app_update: RwLock::new(None),
            catalog_progress: RwLock::new(CatalogProgress::default()),
            catalog_meta: RwLock::new(catalog_meta),
            tools: RwLock::new(tools),
            driver_updater: RwLock::new(driver_updater),
            current_version: current_version.to_string(),
            pending_cli: Mutex::new(None),
            scanning: AtomicBool::new(false),
            refreshing: AtomicBool::new(false),
            driver_scanning: AtomicBool::new(false),
            driver_job_running: AtomicBool::new(false),
            resolving: RwLock::new(HashSet::new()),
            discovery_errors: RwLock::new(HashMap::new()),
            settings_mutex: Mutex::new(()),
            catalog_mutex: tokio::sync::Mutex::new(()),
            update_download_mutex: tokio::sync::Mutex::new(()),
            last_update_installer: RwLock::new(None),
            extract_cancel: Mutex::new(None),
            extract_running: AtomicBool::new(false),
            update_download_cancel: Mutex::new(None),
            driver_job_cancel: Mutex::new(CancellationToken::new()),
        })
    }

    pub fn downloads_dir(&self) -> PathBuf {
        let settings = self.settings.read();
        settings.effective_downloads_dir(&self.paths)
    }

    pub fn library_dir(&self) -> PathBuf {
        if let Some(dir) = self.library_override.read().clone() {
            return dir;
        }
        self.downloads_dir()
    }

    pub fn catalog_views(&self, kind: Option<ItemKind>) -> Vec<ItemView> {
        let catalog = self.catalog.read();
        let scan = self.scan.read();
        let settings = self.settings.read();
        let snapshots = self.discovery.read().all_snapshots();
        let resolving = self.resolving.read();
        let errors = self.discovery_errors.read();
        let mut out = Vec::new();
        for item in &catalog.items {
            if let Some(k) = kind
                && item.kind != k {
                    continue;
                }
            let resolved = snapshots.get(&item.id).cloned();
            let installed = match item.kind {
                ItemKind::Program => scan.programs.get(&item.id).cloned().unwrap_or_default(),
                ItemKind::Driver => scan.drivers.get(&item.id).cloned().unwrap_or_default(),
            };
            let update_available = installed.installed
                && version::is_newer(
                    resolved.as_ref().and_then(|r| r.version.as_deref()),
                    installed.version.as_deref(),
                );
            let recommended = item.recommended_for.iter().any(|r| {
                r == "all"
                    || r == &format!("gpu:{}", scan.hardware.gpu_vendor)
                    || r == &format!("cpu:{}", scan.hardware.cpu_vendor)
            });
            out.push(ItemView {
                item: item.clone(),
                resolved,
                installed,
                update_available,
                favorite: settings.favorites.contains(&item.id),
                recommended,
                resolving: resolving.contains(&item.id),
                discovery_error: errors.get(&item.id).cloned(),
            });
        }
        out
    }

    pub fn bootstrap(&self) -> Bootstrap {
        let settings = self.settings.read().clone();
        let library_dir = self.library_dir();
        let library = list_library(&library_dir);
        let downloads = self.downloads.list();
        let tools = self.tools.read().clone();
        let catalog_progress = self.catalog_progress.read().clone();
        let catalog_meta = self.catalog_meta.read().clone();
        let (catalog_categories, catalog_tags) = {
            let catalog = self.catalog.read();
            (catalog.categories.clone(), catalog.tags.clone())
        };
        let library_override = self.library_override.read().as_ref().map(|p| p.to_string_lossy().to_string());
        let app_update = self.app_update.read().clone();
        let driver_updater = self.driver_updater.read().clone();
        let paths = PathsInfo {
            data_dir: self.paths.data_dir.to_string_lossy().to_string(),
            downloads_dir: self.downloads_dir().to_string_lossy().to_string(),
            log_file: self.paths.log_file().to_string_lossy().to_string(),
            catalog_local: self.paths.catalog_local_file().to_string_lossy().to_string(),
        };
        Bootstrap {
            app_version: self.current_version.clone(),
            programs: self.catalog_views(Some(ItemKind::Program)),
            drivers: self.catalog_views(Some(ItemKind::Driver)),
            settings,
            library,
            scan: self.scan.read().clone(),
            news: self.news.read().clone(),
            downloads,
            tools,
            app_update,
            catalog_progress,
            catalog_meta,
            catalog_categories,
            catalog_tags,
            driver_updater,
            library_override,
            pending_cli: self.pending_cli.lock().take(),
            paths,
        }
    }

    /// Команда CLI, которую нужно выполнить фронтенду после первого bootstrap.
    pub fn set_pending_cli(&self, command: CliCommand) {
        *self.pending_cli.lock() = Some(command);
    }

    pub fn save_settings(&self, incoming: AppSettings) -> Result<AppSettings> {
        Ok(self.save_settings_with_url_check(incoming)?.0)
    }

    /// Сохраняет настройки под мьютексом и сообщает, изменились ли эффективные URL сервера.
    pub fn save_settings_with_url_check(&self, mut incoming: AppSettings) -> Result<(AppSettings, bool)> {
        let _guard = self.settings_mutex.lock();
        let current = self.settings.read().clone();
        incoming.legacy_favorites = current.legacy_favorites.clone();
        incoming.legacy_detected = current.legacy_detected;
        // Избранное меняется только через toggle_favorite: устаревшая копия UI не должна его перезаписать.
        incoming.favorites = current.favorites.clone();
        // Автозапуск меняется только через set_autostart: устаревшая копия UI не должна
        // перезаписать состояние, переключённое из трея.
        incoming.autostart = current.autostart;
        incoming.sanitize();
        let urls_changed = urls_changed(&current, &incoming);
        let old_ttl = current.catalog_ttl_hours;
        let old_downloads = current.effective_downloads_dir(&self.paths);
        let new_downloads = incoming.effective_downloads_dir(&self.paths);
        if let Err(err) = std::fs::create_dir_all(&new_downloads) {
            return Err(UtilError::other(format!("не удалось создать каталог загрузок: {err}")));
        }
        incoming.save(&self.paths)?;
        *self.settings.write() = incoming.clone();
        if old_ttl != incoming.catalog_ttl_hours {
            // Обновляем TTL на месте: пересоздание Discovery потеряло бы несохранённый снимок.
            self.discovery.write().set_ttl_hours(incoming.catalog_ttl_hours as f64);
        }
        self.downloads
            .set_max_concurrent(incoming.max_concurrent_downloads as usize);
        let running = self.tools.read().hyperdownload_running;
        let tools = hyperdownload::detect_tools(&incoming, &self.paths, &new_downloads, running);
        *self.tools.write() = tools.clone();
        self.bus.emit(AppEvent::ToolsChanged { tools });
        if old_downloads != new_downloads {
            self.bus.emit(AppEvent::LibraryChanged { listing: list_library(&self.library_dir()) });
        }
        Ok((incoming, urls_changed))
    }

    /// Переключает автозапуск из UI или трея: реестр, настройки и уведомление фронтенда.
    pub fn set_autostart(&self, enabled: bool) -> Result<AppSettings> {
        let _guard = self.settings_mutex.lock();
        autostart::apply(enabled)?;
        let mut settings = self.settings.read().clone();
        settings.autostart = enabled;
        if let Err(err) = settings.save(&self.paths) {
            // Откатываем реестр, чтобы он не разошёлся с сохранёнными настройками.
            let _ = autostart::apply(!enabled);
            return Err(err.into());
        }
        *self.settings.write() = settings.clone();
        self.bus.emit(AppEvent::SettingsChanged { settings: settings.clone() });
        Ok(settings)
    }

    pub fn toggle_favorite(&self, id: &str) -> Result<Vec<String>> {
        let _guard = self.settings_mutex.lock();
        let exists = self.catalog.read().get(id).is_some();
        if !exists {
            return Err(UtilError::NotFound(format!("нет записи каталога {id}")));
        }
        let mut settings = self.settings.read().clone();
        settings.toggle_favorite(id);
        settings.save(&self.paths)?;
        *self.settings.write() = settings.clone();
        Ok(settings.favorites)
    }

    /// Обновить удалённый фид каталога (по эффективному URL) и перечитать каталог.
    pub async fn refresh_remote_catalog(&self, force: bool) -> bool {
        let _guard = self.catalog_mutex.lock().await;
        self.reload_remote_catalog_inner(force).await.0
    }

    /// Перечитать удалённый фид по эффективному URL, пересчитать каталог и метаданные.
    /// Эмитит `CatalogReloaded` при изменении содержимого и возвращает id новых/изменившихся записей.
    pub async fn reload_remote_catalog(&self, force: bool) -> Vec<String> {
        let _guard = self.catalog_mutex.lock().await;
        self.reload_remote_catalog_inner(force).await.1
    }

    /// Перезагрузка каталога и новостей после смены URL.
    /// Ошибки получения фида возвращаются в результате и показываются тостом.
    /// Auto-Discovery для новых/изменившихся записей запускается в фоне и не блокирует сохранение настроек.
    pub async fn reload_for_url_change(self: &Arc<Self>) -> UrlReloadResult {
        // Каталог и новости грузим параллельно, чтобы ожидание не суммировалось.
        // Перезагрузка каталога сериализована с refresh_catalog через catalog_mutex.
        let reload_future = async {
            let _guard = self.catalog_mutex.lock().await;
            self.reload_remote_catalog_inner(true).await
        };
        let ((_loaded, changed_ids, catalog_error), feed) =
            tokio::join!(reload_future, self.fetch_news(true));
        let news_url = self.settings.read().effective_news_url();
        let news_failed = !news_url.trim().is_empty() && (feed.offline || feed.source != "remote");
        let mut errors = Vec::new();
        if let Some(err) = catalog_error {
            errors.push(format!("каталог: {err}"));
        }
        if news_failed {
            errors.push(
                "новости: сервер недоступен, использованы кэш или встроенные новости".to_string(),
            );
        }
        let error = if errors.is_empty() {
            None
        } else {
            Some(errors.join("; "))
        };
        if let Some(err) = &error {
            self.bus.emit(AppEvent::Toast {
                level: "error".to_string(),
                title: "Сервер UTILHELP".to_string(),
                message: format!(
                    "Не удалось обновить данные с сервера: {err}. Показаны кэш или встроенные данные."
                ),
            });
        }
        if !changed_ids.is_empty() {
            let service = Arc::clone(self);
            let ids = changed_ids.clone();
            tokio::spawn(async move {
                // Если в этот момент идёт другое обновление каталога, ждём его
                // завершения и повторяем, чтобы не потерять изменившиеся карточки.
                for _ in 0..120u32 {
                    match service.refresh_catalog(true, Some(ids.clone())).await {
                        Ok(_) => return,
                        Err(UtilError::Busy(_)) => {
                            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                        }
                        Err(err) => {
                            crate::paths::append_log(
                                &service.paths,
                                &format!("фоновый Auto-Discovery после смены URL пропущен: {err}"),
                            );
                            return;
                        }
                    }
                }
                crate::paths::append_log(
                    &service.paths,
                    "фоновый Auto-Discovery после смены URL не дождался освобождения очереди",
                );
            });
        }
        UrlReloadResult {
            ok: error.is_none(),
            error,
            changed_ids,
            news_offline: feed.offline,
        }
    }

    /// Возвращает (каталог перечитан, id новых/изменившихся записей, ошибка получения фида).
    async fn reload_remote_catalog_inner(&self, force: bool) -> (bool, Vec<String>, Option<String>) {
        let settings = self.settings.read().clone();
        let url = settings.effective_catalog_url();
        let prev: HashMap<String, String> = {
            let catalog = self.catalog.read();
            catalog
                .items
                .iter()
                .map(|item| (item.id.clone(), catalog_fingerprint(item)))
                .collect()
        };
        if url.is_empty() {
            // Сервер отключён: перечитываем только builtin+local, чтобы не показывать записи старого сервера.
            let Ok(catalog) = Catalog::load(&self.paths, None) else {
                return (false, Vec::new(), None);
            };
            let prev_meta = self.catalog_meta.read().clone();
            let changed = changed_item_ids(&prev, &catalog);
            let removed = prev.keys().any(|id| catalog.get(id).is_none());
            // Источник сменился с удалённого на локальный — UI нужно уведомить даже без diff записей.
            let source_changed = prev_meta.remote_loaded && !catalog.remote_loaded;
            let should_emit = !changed.is_empty() || removed || source_changed;
            let fetched_at = if should_emit {
                Some(now_iso())
            } else {
                // Ничего не изменилось: не сбрасываем время последнего успешного получения.
                prev_meta.fetched_at.clone()
            };
            let meta = CatalogMeta::from_catalog(&catalog, fetched_at);
            let generated_at = catalog.generated_at.clone();
            *self.catalog.write() = catalog;
            *self.catalog_meta.write() = meta;
            if should_emit {
                self.bus.emit(AppEvent::CatalogReloaded { generated_at });
            }
            return (true, changed, None);
        }
        let refresh = refresh_remote_catalog_file(&self.paths, &settings, force).await;
        let fetched = refresh.updated;
        if !fetched && !force {
            return (false, Vec::new(), refresh.error);
        }
        let Ok(catalog) = Catalog::load(&self.paths, Some(&url)) else {
            return (
                false,
                Vec::new(),
                refresh
                    .error
                    .or_else(|| Some("не удалось загрузить каталог".to_string())),
            );
        };
        let prev_meta = self.catalog_meta.read().clone();
        let changed = changed_item_ids(&prev, &catalog);
        let removed = prev.keys().any(|id| catalog.get(id).is_none());
        // Время получения берём из метаданных кэша именно этого URL,
        // чтобы при переключении A → B не унаследовать время сервера A.
        let fetched_at = if catalog.remote_loaded {
            read_remote_fetched_at(&self.paths, &url)
        } else {
            None
        };
        let mut meta = CatalogMeta::from_catalog(&catalog, fetched_at);
        meta.error = refresh.error.clone();
        let source_changed = prev_meta.source != meta.source
            || prev_meta.remote_loaded != meta.remote_loaded
            || prev_meta.local_loaded != meta.local_loaded;
        let generated_at = catalog.generated_at.clone();
        let should_emit = !changed.is_empty() || removed || source_changed || fetched;
        *self.catalog.write() = catalog;
        *self.catalog_meta.write() = meta;
        if should_emit {
            self.bus.emit(AppEvent::CatalogReloaded { generated_at });
        }
        (true, changed, refresh.error)
    }

    /// Идёт ли сейчас обновление каталога или Auto-Discovery.
    pub fn is_refreshing(&self) -> bool {
        self.refreshing.load(Ordering::SeqCst)
    }

    /// Проверка доступности сервера UTILHELP: GET /healthz, затем GET /api/v1/catalog.
    pub async fn probe_server(&self, url: &str) -> ServerProbe {
        probe_server_url(url).await
    }

    /// Auto-Discovery для всех или выбранных записей. `force = true` игнорирует свежий кэш.
    pub async fn refresh_catalog(&self, force: bool, only_ids: Option<Vec<String>>) -> Result<CatalogRefreshResult> {
        if self.refreshing.swap(true, Ordering::SeqCst) {
            return Err(UtilError::Busy("обновление каталога".to_string()));
        }
        let _guard = scopeguard(&self.refreshing);
        // Ждём завершения чужой перезагрузки каталога (например, после смены URL).
        let _catalog_guard = self.catalog_mutex.lock().await;
        // Новые/изменившиеся записи каталога всегда разрешаем принудительно,
        // даже если старый снимок ещё не протух (например, сменился источник).
        let changed_ids = self.reload_remote_catalog_inner(force).await.1;
        let changed: HashSet<String> = changed_ids.iter().cloned().collect();
        let mut target_ids: Option<HashSet<String>> =
            only_ids.map(|ids| ids.into_iter().collect());
        if !changed.is_empty()
            && let Some(set) = &mut target_ids { set.extend(changed.iter().cloned()) }

        let items: Vec<CatalogItem> = {
            let catalog = self.catalog.read();
            match &target_ids {
                Some(ids) => catalog.items.iter().filter(|i| ids.contains(&i.id)).cloned().collect(),
                None => catalog.items.clone(),
            }
        };
        let total = items.len();
        if total == 0 {
            *self.catalog_progress.write() = CatalogProgress { running: false, done: 0, total: 0 };
            self.bus.emit(AppEvent::CatalogFinished { resolved: 0, failed: 0, total: 0 });
            return Ok(CatalogRefreshResult { resolved: 0, failed: 0, total: 0, errors: HashMap::new() });
        }
        *self.catalog_progress.write() = CatalogProgress { running: true, done: 0, total };
        {
            let mut resolving = self.resolving.write();
            resolving.clear();
            for item in &items {
                resolving.insert(item.id.clone());
            }
        }
        self.bus.emit(AppEvent::CatalogProgress {
            done: 0,
            total,
            item_id: String::new(),
            name: String::new(),
            version: None,
            error: None,
        });

        let discovery = self.discovery.read().clone();
        let lang = self.settings.read().language.clone();
        let mut resolved_count = 0usize;
        let mut failed = 0usize;
        let mut errors = HashMap::new();
        let mut done = 0usize;

        // Небольшая конкурентность (6), чтобы не упираться в лимиты GitHub.
        use futures_util::stream::{self, StreamExt};
        let mut stream = stream::iter(items.into_iter().map(|item| {
            let discovery = discovery.clone();
            let item_force = force || changed.contains(&item.id);
            async move {
                let outcome = discovery.resolve(&item, item_force).await;
                (item, outcome)
            }
        }))
        .buffer_unordered(6);

        while let Some((item, outcome)) = stream.next().await {
            done += 1;
            self.resolving.write().remove(&item.id);
            let name = item_display_name(&item, &lang);
            match &outcome.release {
                Some(release) => {
                    resolved_count += 1;
                    self.discovery_errors.write().remove(&item.id);
                    self.bus.emit(AppEvent::CatalogProgress {
                        done,
                        total,
                        item_id: item.id.clone(),
                        name,
                        version: release.version.clone(),
                        error: outcome.error.clone(),
                    });
                }
                None => {
                    failed += 1;
                    let message = outcome.error.clone().unwrap_or_else(|| "не удалось найти ссылку".to_string());
                    errors.insert(item.id.clone(), message.clone());
                    self.discovery_errors.write().insert(item.id.clone(), message.clone());
                    self.bus.emit(AppEvent::CatalogProgress {
                        done,
                        total,
                        item_id: item.id.clone(),
                        name,
                        version: None,
                        error: Some(message),
                    });
                }
            }
        }
        *self.catalog_progress.write() = CatalogProgress { running: false, done, total };
        self.bus.emit(AppEvent::CatalogFinished { resolved: resolved_count, failed, total });
        Ok(CatalogRefreshResult { resolved: resolved_count, failed, total, errors })
    }

    pub async fn resolve_item(&self, id: &str) -> Result<ResolveOutcome> {
        let item = self
            .catalog
            .read()
            .get(id)
            .cloned()
            .ok_or_else(|| UtilError::NotFound(format!("нет записи каталога {id}")))?;
        self.resolving.write().insert(id.to_string());
        let lang = self.settings.read().language.clone();
        let name = item_display_name(&item, &lang);
        self.bus.emit(AppEvent::CatalogProgress {
            done: 0,
            total: 1,
            item_id: id.to_string(),
            name: name.clone(),
            version: None,
            error: None,
        });
        let discovery = self.discovery.read().clone();
        let outcome = discovery.resolve(&item, true).await;
        self.resolving.write().remove(id);
        match &outcome.release {
            Some(release) => {
                self.discovery_errors.write().remove(id);
                self.bus.emit(AppEvent::CatalogProgress {
                    done: 1,
                    total: 1,
                    item_id: id.to_string(),
                    name,
                    version: release.version.clone(),
                    error: outcome.error.clone(),
                });
            }
            None => {
                let message = outcome.error.clone().unwrap_or_else(|| "не удалось найти ссылку".to_string());
                self.discovery_errors.write().insert(id.to_string(), message.clone());
                self.bus.emit(AppEvent::CatalogProgress {
                    done: 1,
                    total: 1,
                    item_id: id.to_string(),
                    name,
                    version: None,
                    error: Some(message),
                });
            }
        }
        self.bus.emit(AppEvent::CatalogFinished { resolved: usize::from(outcome.release.is_some()), failed: usize::from(outcome.release.is_none()), total: 1 });
        Ok(outcome)
    }

    /// Нативный скан системы в фоне (spawn_blocking), с сохранением кэша.
    pub async fn scan_system(&self) -> Result<ScanReport> {
        if self.scanning.swap(true, Ordering::SeqCst) {
            return Err(UtilError::Busy("сканирование".to_string()));
        }
        // Сбрасывает флаг и при ошибке, и при drop future (отмене задачи).
        let _guard = scopeguard(&self.scanning);
        self.bus.emit(AppEvent::ScanStarted);
        let catalog = self.catalog.read().clone();
        let result = tokio::task::spawn_blocking(move || scan::scan_system(&catalog)).await;
        match result {
            Ok(report) => {
                let _ = scan::save_scan_cache(&self.paths, &report);
                *self.scan.write() = report.clone();
                self.bus.emit(AppEvent::ScanFinished { report: report.clone() });
                Ok(report)
            }
            Err(err) => {
                let message = format!("сканер завершился с ошибкой: {err}");
                self.bus.emit(AppEvent::Toast { level: "error".to_string(), title: "Сканирование".to_string(), message: message.clone() });
                Err(UtilError::other(message))
            }
        }
    }

    async fn resolve_for_download(&self, id: &str) -> Result<(CatalogItem, ResolvedRelease)> {
        let item = self
            .catalog
            .read()
            .get(id)
            .cloned()
            .ok_or_else(|| UtilError::NotFound(format!("нет записи каталога {id}")))?;
        if let Some(url) = driver_updates::manual_download_url(&item) {
            return Err(UtilError::other(format!(
                "AMD не разрешает автоматическую загрузку драйверов со сторонних программ. Скачайте файл вручную с официальной страницы AMD: {url}"
            )));
        }
        let discovery = self.discovery.read().clone();
        let outcome = discovery.resolve(&item, false).await;
        match outcome.release {
            Some(release) => {
                validate_https_download_url(&release.url)?;
                Ok((item, release))
            }
            None => Err(UtilError::other(outcome.error.unwrap_or_else(|| "не удалось найти ссылку на загрузку".to_string()))),
        }
    }

    pub async fn download_item(&self, id: &str) -> Result<DownloadStartResult> {
        let engine = self.settings.read().download_engine.clone();
        if engine == "hyperdownload" {
            let gid = self.send_to_hyperdownload(id).await?;
            return Ok(DownloadStartResult { mode: "hyperdownload".to_string(), job: None, gid: Some(gid) });
        }
        // Повторный клик или команда CLI по уже скачиваемому элементу возвращает текущее задание.
        if let Some(existing) = self.downloads.active_for_item(id) {
            return Ok(DownloadStartResult { mode: "builtin".to_string(), job: Some(existing), gid: None });
        }
        let (item, release) = self.resolve_for_download(id).await?;
        // Повторная проверка после await: пока шёл resolve, могла стартовать другая загрузка.
        if let Some(existing) = self.downloads.active_for_item(id) {
            return Ok(DownloadStartResult { mode: "builtin".to_string(), job: Some(existing), gid: None });
        }
        let lang = self.settings.read().language.clone();
        let name = item_display_name(&item, &lang);
        let fallback_name = format!("{}-setup.exe", item.id);
        let filename = release.filename_or_default(&fallback_name);
        let target_dir = self.downloads_dir();
        let expected_sha = release.sha256.as_deref().and_then(crate::util::normalize_sha256);
        let auto_install = auto_install_allowed(
            self.settings.read().auto_install_after_download,
            expected_sha.as_deref(),
            &filename,
        );
        let req = DownloadRequest::for_item(
            &item.id,
            &name,
            release.version.as_deref(),
            &release.url,
            &filename,
            expected_sha.as_deref(),
            Some(&release.source),
            auto_install,
            &target_dir,
        );
        let job = self.downloads.start(req)?;
        Ok(DownloadStartResult { mode: "builtin".to_string(), job: Some(job), gid: None })
    }

    /// Скачать произвольный URL (CLI `--download`).
    pub fn download_url(&self, url: &str, filename_hint: Option<&str>) -> Result<DownloadJobView> {
        validate_https_download_url(url)?;
        let derived = filename_hint
            .map(|s| s.to_string())
            .or_else(|| crate::discovery::filename_from_url(url))
            .unwrap_or_else(|| "download.bin".to_string());
        let filename = sanitize_filename(&derived, "download.bin");
        let target_dir = self.downloads_dir();
        let req = DownloadRequest {
            item_id: None,
            name: filename.clone(),
            version: None,
            url: url.to_string(),
            filename,
            sha256: None,
            source: Some("url".to_string()),
            auto_install: false,
            target_dir,
        };
        self.downloads.start(req)
    }

    pub fn pause_download(&self, id: &str) -> Option<DownloadJobView> {
        self.downloads.pause(id)
    }

    pub fn resume_download(&self, id: &str) -> Option<DownloadJobView> {
        self.downloads.resume(id)
    }

    pub fn cancel_download(&self, id: &str) -> Option<DownloadJobView> {
        self.downloads.cancel(id)
    }

    /// Открыть папку: в rustyfiles, если он установлен, иначе в стандартном Проводнике.
    /// Имя команды сохранено для совместимости с фронтендом.
    pub async fn open_folder_in_rustyfiles(&self, path: Option<String>) -> Result<bool> {
        let folder = match path {
            Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim().trim_matches('"')),
            _ => self.downloads_dir(),
        };
        let exe = rustyfiles::detect_rustyfiles(&self.settings.read());
        rustyfiles::open_folder_preferred(exe.as_deref(), &folder)
    }

    pub fn open_install_dir(&self, id: &str) -> Result<bool> {
        let installed = {
            let scan = self.scan.read();
            scan.programs
                .get(id)
                .or_else(|| scan.drivers.get(id))
                .cloned()
                .unwrap_or_default()
        };
        let Some(location) = installed.location.filter(|p| Path::new(p).is_dir()) else {
            return Err(UtilError::other(
                "Папка установки не найдена. Нажмите «Сканировать» или проверьте запись в реестре.",
            ));
        };
        let exe = rustyfiles::detect_rustyfiles(&self.settings.read());
        rustyfiles::open_folder_preferred(exe.as_deref(), Path::new(&location))
    }

    pub async fn send_to_hyperdownload(&self, id: &str) -> Result<String> {
        let settings = self.settings.read().clone();
        let exe = hyperdownload::detect_hyperdownload(&settings)
            .ok_or_else(|| UtilError::NotFound("HyperDownload не найден. Установите аддон в rustyfiles › Настройки › Аддоны.".to_string()))?;
        let (item, release) = self.resolve_for_download(id).await?;
        let lang = settings.language.clone();
        let name = item_display_name(&item, &lang);
        let filename = release.filename_or_default(&format!("{}-setup.exe", item.id));
        let target_dir = self.downloads_dir();
        let client = HyperDownloadClient::connect(&exe, &target_dir).await?;
        let normalized_sha = release.sha256.as_deref().and_then(normalize_sha256);
        let gid = client.add_uri(&release.url, &target_dir, &filename, normalized_sha.as_deref()).await?;
        self.refresh_tools().await;
        self.bus.emit(AppEvent::Toast {
            level: "success".to_string(),
            title: "HyperDownload".to_string(),
            message: format!("«{name}» передано в HyperDownload (GID {gid})."),
        });
        Ok(gid)
    }

    pub async fn follow_hyperdownload(&self, gid: &str) -> Result<()> {
        if gid.is_empty() || !gid.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(UtilError::other("некорректный GID HyperDownload"));
        }
        if let Some(exe) = rustyfiles::detect_rustyfiles(&self.settings.read())
            && rustyfiles::follow_hyperdownload_in_rustyfiles(&exe, gid).is_ok() {
                return Ok(());
            }
        // rustyfiles недоступен — открываем папку загрузок в Проводнике.
        rustyfiles::open_folder_in_explorer(&self.downloads_dir())
    }

    pub async fn refresh_tools(&self) -> ToolsStatus {
        let settings = self.settings.read().clone();
        let downloads_dir = self.downloads_dir();
        let hyper_exe = hyperdownload::detect_hyperdownload(&settings);
        let running = hyperdownload::is_running(hyper_exe.as_deref()).await;
        let tools = hyperdownload::detect_tools(&settings, &self.paths, &downloads_dir, running);
        *self.tools.write() = tools.clone();
        self.bus.emit(AppEvent::ToolsChanged { tools: tools.clone() });
        tools
    }

    pub async fn fetch_news(&self, force: bool) -> NewsFeed {
        let url = self.settings.read().effective_news_url();
        let parsed_cache_file = news_cache_file_for_url(&self.paths, &url);
        let feed = news::fetch_news(&url, &self.paths.cache_dir, &parsed_cache_file, force).await;
        *self.news.write() = feed.clone();
        self.bus.emit(AppEvent::NewsUpdated);
        feed
    }

    pub async fn check_app_update(&self) -> AppUpdateInfo {
        let info = updates::check_app_update(&self.current_version).await;
        *self.app_update.write() = Some(info.clone());
        self.bus.emit(AppEvent::AppUpdate { info: info.clone() });
        info
    }

    pub async fn download_app_update(&self) -> Result<PathBuf> {
        let _guard = self.update_download_mutex.lock().await;
        let token = CancellationToken::new();
        *self.update_download_cancel.lock() = Some(token.clone());
        struct CancelTokenGuard<'a>(&'a Mutex<Option<CancellationToken>>);
        impl Drop for CancelTokenGuard<'_> {
            fn drop(&mut self) {
                *self.0.lock() = None;
            }
        }
        let _token_guard = CancelTokenGuard(&self.update_download_cancel);

        let cached = { self.app_update.read().clone() };
        let info = match cached {
            Some(info) => info,
            None => self.check_app_update().await,
        };
        if !info.available {
            return Err(UtilError::other(info.error.unwrap_or_else(|| "Установлена последняя версия UTILHELP".to_string())));
        }
        let dir = self.downloads_dir();
        let bus = self.bus.clone();
        let progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync> = Arc::new(move |received, total| {
            bus.emit(AppEvent::AppUpdateProgress { received, total, state: "downloading".to_string() });
        });
        let result = updates::download_update_cancellable(&info, &dir, progress, &token).await;
        match &result {
            Ok(path) => {
                let expected_sha = info.asset_sha256.as_deref().and_then(normalize_sha256);
                *self.last_update_installer.write() = Some(UpdateInstaller {
                    path: path.clone(),
                    sha256: expected_sha,
                });
                self.bus.emit(AppEvent::AppUpdateProgress {
                    received: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
                    total: info.asset_size,
                    state: "ready".to_string(),
                });
            }
            Err(err) => {
                let text = err.to_string();
                let state = if token.is_cancelled() || text.contains("отменена") {
                    format!("error: скачивание обновления отменено ({text})")
                } else {
                    format!("error: {text}")
                };
                self.bus.emit(AppEvent::AppUpdateProgress {
                    received: 0,
                    total: info.asset_size,
                    state,
                });
            }
        }
        result
    }

    /// Отменить текущее скачивание обновления приложения (если оно идёт).
    pub fn cancel_app_update_download(&self) -> bool {
        if let Some(token) = self.update_download_cancel.lock().as_ref() {
            token.cancel();
            true
        } else {
            false
        }
    }

    /// True, если текущий процесс — установленная копия UTILHELP (не dev-сборка из `target/`)
    /// и запущена именно из зарегистрированной папки установки (`InstallLocation`).
    pub fn can_self_update_in_place() -> bool {
        if autostart::is_dev_executable() {
            return false;
        }
        let Ok(exe) = std::env::current_exe() else { return false };
        let Some(dir) = installed_location() else { return false };
        is_inside_dir(&exe, &dir)
    }

    /// Запуск установщика обновления: только последний скачанный файл, обязательная проверка SHA-256.
    /// Обновление на месте работает только для копии, запущенной из папки установки; dev-сборка и
    /// случайная копия с Рабочего стола получают понятную ошибку (и приложение НЕ закрывается).
    pub fn install_app_update(&self, path: &str) -> Result<()> {
        let path = self.verify_update_installer(path)?;
        if autostart::is_dev_executable() {
            return Err(UtilError::other(
                "Запущена сборка из папки разработки: обновите её через сборку (npx tauri build) или скачайте установщик со страницы релиза",
            ));
        }
        let exe = std::env::current_exe()
            .map_err(|e| UtilError::other(format!("не удалось определить путь текущего exe: {e}")))?;
        let install_dir = installed_location();
        let target_dir = match &install_dir {
            Some(dir) if is_inside_dir(&exe, dir) => Some(dir.clone()),
            _ => None,
        };
        if target_dir.is_none() {
            return Err(UtilError::other(format!(
                "Текущий файл запущен не из установленной папки UTILHELP ({}). Скачайте установщик и запустите его вручную для обновления установленной копии, либо откройте страницу релиза",
                exe.display()
            )));
        }
        updates::launch_update_installer_for(&path, target_dir.as_deref())
    }

    fn verify_update_installer(&self, path: &str) -> Result<PathBuf> {
        let path = PathBuf::from(path);
        if !path_within(&self.downloads_dir(), &path) && !path_within(&self.paths.default_downloads_dir, &path) {
            return Err(UtilError::other("установщик обновления должен находиться в UHDOWNLOAD"));
        }
        let stored = self
            .last_update_installer
            .read()
            .clone()
            .ok_or_else(|| UtilError::other("сначала скачайте обновление"))?;
        if !same_file(&stored.path, &path) {
            return Err(UtilError::other(
                "установка разрешена только для последнего скачанного обновления",
            ));
        }
        if !path.is_file() {
            return Err(UtilError::NotFound(format!("установщик не найден: {}", path.display())));
        }
        // Без подтверждённого SHA-256 запуск установщика обновления запрещён.
        let expected = stored
            .sha256
            .as_deref()
            .and_then(normalize_sha256)
            .ok_or_else(|| UtilError::other("SHA-256 обновления не подтверждён"))?;
        let actual = crate::util::sha256_file(&path)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err(UtilError::other("SHA-256 установщика обновления не совпадает"));
        }
        Ok(path)
    }

    pub async fn handle_cli(&self, command: CliCommand) -> Result<()> {
        // Команда обработана (событием или bootstrap) — снимаем её из очереди pending_cli,
        // чтобы следующий bootstrap не выполнил её повторно.
        {
            let mut pending = self.pending_cli.lock();
            if pending.as_ref() == Some(&command) {
                *pending = None;
            }
        }
        match command {
            CliCommand::Show => {}
            CliCommand::Folder { path } => {
                let listing = self.library_set_dir(Some(path))?;
                self.bus.emit(AppEvent::LibraryChanged { listing });
            }
            CliCommand::Download { url } => {
                if let Ok(job) = self.download_url(&url, None) {
                    self.bus.emit(AppEvent::Toast {
                        level: "info".to_string(),
                        title: "Загрузка".to_string(),
                        message: format!("Начата загрузка: {}", job.filename),
                    });
                } else {
                    return Err(UtilError::InvalidUrl(url));
                }
            }
            CliCommand::OpenItem { .. } | CliCommand::OpenDriverUpdater | CliCommand::SelfUpdate => {
                // Навигацию и самообновление выполняет фронтенд по событию CliCommand/bootstrap.
            }
            CliCommand::Open { path } => {
                let p = PathBuf::from(&path);
                if p.is_dir() {
                    let exe = rustyfiles::detect_rustyfiles(&self.settings.read());
                    rustyfiles::open_folder_preferred(exe.as_deref(), &p)?;
                } else if p.is_file() {
                    let exe = rustyfiles::detect_rustyfiles(&self.settings.read());
                    rustyfiles::reveal_file_preferred(exe.as_deref(), &p)?;
                } else {
                    return Err(UtilError::NotFound(format!("путь не найден: {path}")));
                }
            }
        }
        Ok(())
    }

    pub fn register_external_tool(&self) -> Result<ToolsStatus> {
        let exe = std::env::current_exe().map_err(|e| UtilError::other(format!("не удалось определить путь exe: {e}")))?;
        register::register_external_tool(&exe)?;
        let settings = self.settings.read().clone();
        let running = self.tools.read().hyperdownload_running;
        let tools = hyperdownload::detect_tools(&settings, &self.paths, &self.downloads_dir(), running);
        *self.tools.write() = tools.clone();
        self.bus.emit(AppEvent::ToolsChanged { tools: tools.clone() });
        Ok(tools)
    }

    pub fn unregister_external_tool(&self) -> Result<ToolsStatus> {
        register::unregister_external_tool()?;
        let settings = self.settings.read().clone();
        let running = self.tools.read().hyperdownload_running;
        let tools = hyperdownload::detect_tools(&settings, &self.paths, &self.downloads_dir(), running);
        *self.tools.write() = tools.clone();
        self.bus.emit(AppEvent::ToolsChanged { tools: tools.clone() });
        Ok(tools)
    }

    pub fn quick_command_json(&self) -> String {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("utilhelp.exe"));
        register::rustyfiles_quick_command_json(&exe)
    }

    pub fn open_url(&self, url: &str) -> Result<()> {
        crate::integrations::open_url(url)
    }

    pub fn open_path(&self, path: &str) -> Result<()> {
        let p = Path::new(path);
        if !p.exists() {
            return Err(UtilError::NotFound(format!("путь не найден: {path}")));
        }
        if !self.is_open_path_allowed(p) {
            return Err(UtilError::other(
                "открытие разрешено только для файлов в каталогах данных и загрузок",
            ));
        }
        open::that_detached(p).map_err(|e| UtilError::other(format!("не удалось открыть путь: {e}")))
    }

    /// Разрешённые корни для open_path: каталог данных (включая логи) и каталоги загрузок.
    fn is_open_path_allowed(&self, path: &Path) -> bool {
        if path_within(&self.paths.data_dir, path) || path_within(&self.paths.default_downloads_dir, path) {
            return true;
        }
        let downloads = self.downloads_dir();
        path_within(&downloads, path)
    }
}

fn load_driver_scan_cache(paths: &AppPaths) -> Option<DriverScanReport> {
    let bytes = std::fs::read(paths.driver_scan_cache_file()).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    let mut report = serde_json::from_str::<DriverScanReport>(text).ok()?;
    // Кэш старше 24 часов не подсовываем как актуальную сводку (фронт сделает свежий скан).
    let fresh_enough = crate::util::parse_iso_age_hours(&report.scanned_at)
        .map(|age| (-1.0..=24.0).contains(&age))
        .unwrap_or(true);
    if !fresh_enough {
        return None;
    }
    // Из старого кэша вычищаем ручные позиции (AMD), которые нельзя ставить пакетно.
    report.items.retain(|item| !driver_updates::is_manual_report_item(item));
    Some(report)
}

/// Папка установки UTILHELP из реестра (`InstallLocation`, иначе родитель `UninstallString`).
#[cfg(windows)]
fn installed_location() -> Option<PathBuf> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\UTILHELP")
        .ok()?;
    if let Ok(raw) = key.get_value::<String, _>("InstallLocation") {
        let cleaned = crate::util::clean_quoted(&raw);
        if !cleaned.is_empty() {
            return Some(PathBuf::from(cleaned));
        }
    }
    let unins = key.get_value::<String, _>("UninstallString").ok()?;
    let unins = PathBuf::from(crate::util::clean_quoted(&unins));
    unins.parent().map(Path::to_path_buf)
}

#[cfg(not(windows))]
fn installed_location() -> Option<PathBuf> {
    None
}

/// Проверка, что `exe` лежит непосредственно внутри `dir` (сравнение canonicalize, регистронезависимое).
fn is_inside_dir(exe: &Path, dir: &Path) -> bool {
    let Ok(exe_canon) = exe.canonicalize() else { return false };
    let Ok(dir_canon) = dir.canonicalize() else { return false };
    exe_canon.starts_with(&dir_canon)
        && exe_canon
            .strip_prefix(&dir_canon)
            .map(|rel| !rel.as_os_str().is_empty() && !rel.to_string_lossy().contains(['\\', '/']))
            .unwrap_or(false)
}

/// Автоустановка разрешена только при включённой настройке, установщике и проверенном SHA-256.
fn auto_install_allowed(enabled: bool, sha256: Option<&str>, filename: &str) -> bool {
    enabled
        && sha256.and_then(crate::util::normalize_sha256).is_some()
        && crate::library::is_installer_filename(filename)
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(left), Ok(right)) => left.to_string_lossy().eq_ignore_ascii_case(&right.to_string_lossy()),
        _ => a == b,
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(left), Ok(right)) => left.to_string_lossy().eq_ignore_ascii_case(&right.to_string_lossy()),
        _ => false,
    }
}

/// Гарантированно сбрасывает флаг обновления каталога при выходе из функции.
struct FlagGuard<'a> {
    flag: &'a AtomicBool,
}

impl Drop for FlagGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

fn scopeguard(flag: &AtomicBool) -> FlagGuard<'_> {
    FlagGuard { flag }
}

async fn refresh_remote_catalog_file(paths: &AppPaths, settings: &AppSettings, force: bool) -> RemoteRefresh {
    let url = settings.effective_catalog_url();
    if url.is_empty() {
        return RemoteRefresh { updated: false, error: None };
    }
    let client = build_client();
    let cache = HttpCache::new(paths.cache_dir.join("catalog_http"), settings.catalog_ttl_hours as f64);
    // Ключ кэша включает URL, чтобы ответы разных серверов не смешивались.
    let key = format!("remote-catalog:{url}");
    match cache.get_text(&client, &key, &url, force).await {
        Ok(text) => {
            // Проверяем, что это валидный каталог, прежде чем подменять кэш.
            let parsed = Catalog::from_json_str(&text.body);
            let parsed_ok = parsed.is_ok();
            let target = catalog_remote_cache_file(paths, &url);
            // Файл каталога и HTTP-кэш могли разойтись (например, каталог на сервере
            // изменился, пока HTTP-кэш ещё считался свежим). Синхронизируем файл всегда.
            let target_matches = std::fs::read(&target)
                .map(|existing| existing == text.body.as_bytes())
                .unwrap_or(false);
            if text.from_cache || text.stale {
                let wrote_target = if parsed_ok && !target_matches {
                    let _ = crate::util::atomic_write(&target, text.body.as_bytes());
                    write_remote_fetched_at(paths, &url, &text.fetched_at);
                    true
                } else {
                    // Для старых кэшей без метаданных сохраняем время получения тела.
                    if target.exists() && read_remote_fetched_at(paths, &url).is_none() {
                        write_remote_fetched_at(paths, &url, &text.fetched_at);
                    }
                    false
                };
                let error = if !parsed_ok {
                    // Битый ответ в кэше не должен молча считаться успешным.
                    if !text.stale {
                        cache.remove(&key);
                    }
                    Some("сохранённый ответ сервера содержит некорректный JSON каталога".to_string())
                } else if text.stale {
                    Some("сервер недоступен, используется сохранённая копия каталога".to_string())
                } else {
                    None
                };
                return RemoteRefresh { updated: wrote_target, error };
            }
            if parsed_ok {
                let _ = crate::util::atomic_write(&target, text.body.as_bytes());
                write_remote_fetched_at(paths, &url, &text.fetched_at);
                RemoteRefresh { updated: true, error: None }
            } else {
                // Не оставляем заведомо битый ответ в HTTP-кэше до истечения TTL.
                cache.remove(&key);
                let message = match parsed {
                    Err(err) => format!("некорректный JSON каталога: {err}"),
                    Ok(_) => "некорректный JSON каталога".to_string(),
                };
                RemoteRefresh { updated: false, error: Some(message) }
            }
        }
        Err(err) => RemoteRefresh { updated: false, error: Some(err.to_string()) },
    }
}

/// Результат обновления файла удалённого каталога.
struct RemoteRefresh {
    /// Записан новый файл каталога (свежий ответ 200).
    updated: bool,
    /// Ошибка получения или валидации фида.
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RemoteCatalogMeta {
    fetched_at: Option<String>,
}

fn read_remote_fetched_at(paths: &AppPaths, url: &str) -> Option<String> {
    let text = std::fs::read_to_string(catalog_remote_meta_file(paths, url)).ok()?;
    let meta: RemoteCatalogMeta = serde_json::from_str(&text).ok()?;
    meta.fetched_at.filter(|value| !value.trim().is_empty())
}

fn write_remote_fetched_at(paths: &AppPaths, url: &str, fetched_at: &str) {
    let meta = RemoteCatalogMeta {
        fetched_at: Some(fetched_at.to_string()),
    };
    if let Ok(json) = serde_json::to_vec(&meta) {
        let _ = crate::util::atomic_write(&catalog_remote_meta_file(paths, url), &json);
    }
}

/// Метаданные для только что загруженного каталога без безусловной метки `now()`:
/// для удалённого кэша берём сохранённое время получения именно этого URL.
fn catalog_meta_for_loaded(paths: &AppPaths, catalog: &Catalog, url: &str) -> CatalogMeta {
    let fetched_at = if catalog.remote_loaded && !url.trim().is_empty() {
        read_remote_fetched_at(paths, url)
    } else {
        None
    };
    CatalogMeta::from_catalog(catalog, fetched_at)
}

/// Проверка сервера по базовому URL: healthz с коротким таймаутом, затем подсчёт записей каталога.
async fn probe_server_url(url: &str) -> ServerProbe {
    let base = url.trim().trim_end_matches('/');
    if base.is_empty() {
        return ServerProbe { ok: false, items: None, error: Some("Укажите URL сервера".to_string()) };
    }
    if validate_http_url(base).is_err() {
        return ServerProbe {
            ok: false,
            items: None,
            error: Some("URL должен начинаться с http:// или https://".to_string()),
        };
    }
    let client = build_client();
    let timeout = std::time::Duration::from_secs(2);

    let health_url = format!("{base}/healthz");
    match tokio::time::timeout(timeout, client.get(&health_url).send()).await {
        Ok(Ok(resp)) if resp.status().is_success() => {}
        Ok(Ok(resp)) => {
            return ServerProbe {
                ok: false,
                items: None,
                error: Some(format!("/healthz вернул статус {}", resp.status().as_u16())),
            };
        }
        Ok(Err(err)) => {
            return ServerProbe { ok: false, items: None, error: Some(format!("сервер недоступен: {err}")) };
        }
        Err(_) => {
            return ServerProbe { ok: false, items: None, error: Some("таймаут проверки /healthz (2 с)".to_string()) };
        }
    }

    let catalog_url = format!("{base}/api/v1/catalog");
    let result = tokio::time::timeout(timeout, async {
        let resp = client
            .get(&catalog_url)
            .send()
            .await
            .map_err(|e| format!("сервер недоступен: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("/api/v1/catalog вернул статус {}", resp.status().as_u16()));
        }
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("некорректный JSON каталога: {e}"))?;
        value
            .get("items")
            .and_then(|v| v.as_array())
            .map(|items| items.len())
            .ok_or_else(|| "в ответе каталога нет поля items".to_string())
    })
    .await;
    match result {
        Ok(Ok(items)) => ServerProbe { ok: true, items: Some(items), error: None },
        Ok(Err(err)) => ServerProbe { ok: false, items: None, error: Some(err) },
        Err(_) => ServerProbe { ok: false, items: None, error: Some("таймаут проверки /api/v1/catalog (2 с)".to_string()) },
    }
}

/// Изменился ли эффективный URL каталога или новостей.
pub fn urls_changed(a: &AppSettings, b: &AppSettings) -> bool {
    a.effective_catalog_url() != b.effective_catalog_url()
        || a.effective_news_url() != b.effective_news_url()
}

#[cfg(test)]
mod tests;
