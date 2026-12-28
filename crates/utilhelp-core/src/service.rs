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
use crate::library::{self, list_library};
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

    /// Проверка драйверов: свежий срез системы, WUA и обновления каталога.
    /// WUA-ошибки не валят скан целиком, а попадают в `warnings`.
    pub async fn scan_driver_updates(&self) -> Result<DriverScanReport> {
        if self.driver_scanning.swap(true, Ordering::SeqCst) {
            return Err(UtilError::Busy("проверка драйверов".to_string()));
        }
        if self.driver_job_running.load(Ordering::SeqCst) {
            self.driver_scanning.store(false, Ordering::SeqCst);
            return Err(UtilError::Busy("установка драйверов".to_string()));
        }
        let _guard = DriverScanFlagGuard {
            flag: &self.driver_scanning,
            state: &self.driver_updater,
        };
        self.driver_updater.write().scanning = true;
        self.bus.emit(AppEvent::DriverScanProgress { stage: "devices".to_string() });

        let catalog = self.catalog.read().clone();
        let scan_report = match tokio::task::spawn_blocking(move || scan::scan_system(&catalog)).await {
            Ok(report) => report,
            Err(err) => {
                let message = format!("не удалось собрать сведения об устройствах: {err}");
                self.bus.emit(AppEvent::Toast {
                    level: "error".to_string(),
                    title: "Драйверы".to_string(),
                    message: message.clone(),
                });
                return Err(UtilError::other(message));
            }
        };
        let installed_drivers = scan_report.installed_drivers.clone();
        let installed_count = installed_drivers.len();
        let _ = scan::save_scan_cache(&self.paths, &scan_report);
        *self.scan.write() = scan_report;

        self.bus.emit(AppEvent::DriverScanProgress { stage: "windows_update".to_string() });
        let mut warnings = Vec::new();
        let wua_updates = match driver_updates::wua::search_driver_updates(&self.paths.data_dir, &self.paths.cache_dir).await {
            Ok(updates) => updates,
            Err(err) => {
                warnings.push(format!("wua_unavailable: {err}"));
                Vec::new()
            }
        };

        self.bus.emit(AppEvent::DriverScanProgress { stage: "catalog".to_string() });
        let mut items: Vec<DriverUpdateItem> = wua_updates
            .iter()
            .filter_map(|raw| driver_updates::normalize_wua_update(raw, &installed_drivers))
            .collect();
        items.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then(a.id.cmp(&b.id))
        });
        let lang = self.settings.read().language.clone();
        let mut catalog_items: Vec<DriverUpdateItem> = self
            .catalog_views(Some(ItemKind::Driver))
            .iter()
            .filter_map(|item| driver_updates::catalog_update_item(item, &lang))
            .collect();
        catalog_items.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then(a.id.cmp(&b.id))
        });
        items.extend(catalog_items);

        let report = DriverScanReport {
            scanned_at: now_iso(),
            installed_count,
            items,
            warnings,
        };
        if let Ok(json) = serde_json::to_vec(&report) {
            let _ = crate::util::atomic_write(&self.paths.driver_scan_cache_file(), &json);
        }
        {
            let mut state = self.driver_updater.write();
            state.report = report.clone();
            // Новый отчёт не должен смешиваться со статусами прошлого задания.
            state.job = None;
        }
        drop(_guard);
        self.bus.emit(AppEvent::DriverScanFinished { report: report.clone() });
        Ok(report)
    }

    /// Запуск пакетного обновления выбранных драйверов в фоне.
    pub async fn start_driver_update(self: &Arc<Self>, ids: Vec<String>) -> Result<DriverUpdateJob> {
        if self.driver_job_running.swap(true, Ordering::SeqCst) {
            return Err(UtilError::Busy("установка драйверов".to_string()));
        }
        if self.driver_scanning.load(Ordering::SeqCst) {
            self.driver_job_running.store(false, Ordering::SeqCst);
            return Err(UtilError::Busy("проверка драйверов".to_string()));
        }
        let report = self.driver_updater.read().report.clone();
        let items = match driver_updates::select_items_for_job(&report, &ids) {
            Ok(items) => items,
            Err(message) => {
                self.driver_job_running.store(false, Ordering::SeqCst);
                return Err(UtilError::other(message));
            }
        };
        let job = DriverUpdateJob {
            id: format!("driver-{}", chrono::Utc::now().timestamp_millis()),
            running: true,
            started_at: now_iso(),
            finished_at: None,
            items,
            error: None,
        };
        self.driver_updater.write().job = Some(job.clone());
        // Каждый пакет получает свежий токен отмены (старый мог быть уже отменён).
        *self.driver_job_cancel.lock() = CancellationToken::new();
        self.bus.emit(AppEvent::DriverUpdateState { job: job.clone() });

        let service = self.clone();
        let job_id = job.id.clone();
        tokio::spawn(async move {
            // Флаг снимается и при панике внутри задачи.
            let _guard = scopeguard(&service.driver_job_running);
            service.run_driver_update_job(job_id).await;
        });
        Ok(job)
    }

    /// Обновляет job по id и эмитит событие только при значимом изменении.
    fn update_driver_job<F>(&self, job_id: &str, mutate: F)
    where
        F: FnOnce(&mut DriverUpdateJob),
    {
        let updated = {
            let mut state = self.driver_updater.write();
            let Some(job) = state.job.as_mut() else { return };
            if job.id != job_id {
                return;
            }
            let before_items = job.items.clone();
            let before_running = job.running;
            let before_finished = job.finished_at.clone();
            let before_error = job.error.clone();
            mutate(job);
            if job.items == before_items
                && job.running == before_running
                && job.finished_at == before_finished
                && job.error == before_error
            {
                None
            } else {
                Some(job.clone())
            }
        };
        if let Some(job) = updated {
            self.bus.emit(AppEvent::DriverUpdateState { job });
        }
    }

    /// Внутренняя каталожная загрузка для пакетного обновления: всегда без автоустановки,
    /// чтобы установщик не запустился дважды (его запускает сама задача обновления).
    /// Возвращает представление задания и проверенный нормализованный SHA-256 из манифеста
    /// (если источник его дал — именно этот хэш сверялся при скачивании).
    async fn start_catalog_update_download(&self, id: &str) -> Result<(DownloadJobView, Option<String>)> {
        // Не создаём второе задание для уже скачиваемого драйвера: иначе его установщик
        // может запуститься дважды (обычная загрузка с автоустановкой + пакетная задача).
        let already_active = || {
            UtilError::other(
                "драйвер уже загружается другим заданием — дождитесь завершения загрузки и повторите"
                    .to_string(),
            )
        };
        if self.downloads.active_for_item(id).is_some() {
            return Err(already_active());
        }
        let (item, release) = self.resolve_for_download(id).await?;
        if self.downloads.active_for_item(id).is_some() {
            return Err(already_active());
        }
        let lang = self.settings.read().language.clone();
        let name = item_display_name(&item, &lang);
        let fallback_name = format!("{}-setup.exe", item.id);
        let filename = release.filename_or_default(&fallback_name);
        let target_dir = self.downloads_dir();
        let expected_sha = release.sha256.as_deref().and_then(crate::util::normalize_sha256);
        let req = DownloadRequest::for_item(
            &item.id,
            &name,
            release.version.as_deref(),
            &release.url,
            &filename,
            expected_sha.as_deref(),
            Some(&release.source),
            false,
            &target_dir,
        );
        let view = self.downloads.start(req)?;
        Ok((view, expected_sha))
    }

    /// Публичный признак активного пакетного задания драйверов (используется из `src-tauri`).
    pub fn is_driver_job_running(&self) -> bool {
        self.driver_job_running.load(Ordering::SeqCst)
    }

    /// Запросить отмену текущего пакетного задания драйверов.
    /// Возвращает `true`, если задание действительно выполнялось.
    pub fn cancel_driver_update_job(&self) -> bool {
        if !self.driver_job_running.load(Ordering::SeqCst) {
            return false;
        }
        self.driver_job_cancel.lock().cancel();
        // Если сейчас качается каталожный пункт задания — отменяем и его скачивание сразу.
        let downloading_item = {
            let state = self.driver_updater.read();
            state.job.as_ref().and_then(|job| {
                job.items
                    .iter()
                    .find(|item| item.source == SOURCE_CATALOG && item.state == "downloading")
                    .map(|item| item.source_id.clone())
            })
        };
        if let Some(source_id) = downloading_item
            && let Some(view) = self.downloads.active_for_item(&source_id) {
                let _ = self.downloads.cancel(&view.id);
            }
        true
    }

    async fn run_driver_update_job(&self, job_id: String) {
        let cancel = self.driver_job_cancel.lock().clone();
        let items = {
            let state = self.driver_updater.read();
            match state.job.as_ref() {
                Some(job) if job.id == job_id => Some(job.items.clone()),
                _ => None,
            }
        };
        let Some(items) = items else { return };

        // 1. Драйверы Windows Update — одним elevated-вызовом helper-скрипта.
        // Отмена во время самого WUA-вызова не обрывает named pipe и не убивает elevated-процесс
        // (это повредило бы установку на полпути): запрос применяется сразу после завершения вызова.
        let wua_targets: Vec<(String, String)> = items
            .iter()
            .filter(|item| item.source == SOURCE_WINDOWS_UPDATE)
            .filter(|item| !driver_updates::is_manual_report_item(item))
            .filter(|&item| driver_updates::is_valid_wua_guid(&item.source_id)).map(|item| (item.id.clone(), item.source_id.clone()))
            .collect();
        if !wua_targets.is_empty() && !cancel.is_cancelled() {
            let result = driver_updates::wua::apply_driver_updates(
                &self.paths.data_dir,
                &self.paths.cache_dir,
                &job_id,
                &wua_targets,
                |helper_state| {
                    self.update_driver_job(&job_id, |job| {
                        driver_updates::apply_helper_state(job, helper_state);
                    });
                },
            )
            .await;
            if let Err(message) = result {
                let cancelled = cancel.is_cancelled();
                self.update_driver_job(&job_id, |job| {
                    for item in job
                        .items
                        .iter_mut()
                        .filter(|item| item.source == SOURCE_WINDOWS_UPDATE)
                    {
                        if !driver_updates::is_terminal_state(&item.state) {
                            item.progress = 100;
                            if cancelled {
                                item.state = driver_updates::STATE_CANCELLED.to_string();
                                item.error = None;
                            } else {
                                item.state = "error".to_string();
                                item.error = Some(message.clone());
                            }
                        }
                    }
                });
            }
        }

        // 2. Обновления каталога: последовательная загрузка, проверка SHA-256 и ожидание установщика.
        let catalog_items: Vec<DriverUpdateItem> = items
            .iter()
            .filter(|item| item.source == SOURCE_CATALOG)
            .filter(|item| !driver_updates::is_manual_report_item(item))
            .cloned()
            .collect();
        for target in catalog_items {
            if cancel.is_cancelled() {
                break;
            }

            self.update_driver_job(&job_id, |job| {
                if let Some(item) = job.items.iter_mut().find(|item| item.id == target.id) {
                    item.state = "downloading".to_string();
                    item.progress = 5;
                    item.error = None;
                }
            });

            let started = std::time::Instant::now();
            let resolved = self.start_catalog_update_download(&target.source_id).await;
            let download_result: std::result::Result<(DownloadJobView, Option<String>), String> = match resolved {
                Ok((dl_job, expected_sha)) => {
                    let timeout = std::time::Duration::from_secs(30 * 60);
                    loop {
                        if cancel.is_cancelled() {
                            let _ = self.downloads.cancel(&dl_job.id);
                            break Err("загрузка отменена пользователем".to_string());
                        }
                        if started.elapsed() > timeout {
                            let _ = self.downloads.cancel(&dl_job.id);
                            break Err("превышен таймаут загрузки драйвера из каталога".to_string());
                        }
                        let Some(view) = self.downloads.get(&dl_job.id) else {
                            break Err("задание загрузки драйвера пропало".to_string());
                        };
                        let state = view.state.clone();
                        match state.as_str() {
                            "completed" => break Ok((view, expected_sha)),
                            "error" => {
                                break Err(view
                                    .error
                                    .clone()
                                    .unwrap_or_else(|| "ошибка загрузки драйвера из каталога".to_string()))
                            }
                            "cancelled" => break Err("загрузка драйвера отменена".to_string()),
                            _ => {
                                let progress = match view.total {
                                    Some(total) if total > 0 => {
                                        5 + ((view.received.min(total) * 80) / total) as u8
                                    }
                                    _ => 5,
                                };
                                self.update_driver_job(&job_id, |job| {
                                    if let Some(item) =
                                        job.items.iter_mut().find(|item| item.id == target.id)
                                        && (item.state != "downloading" || item.progress != progress) {
                                            item.state = "downloading".to_string();
                                            item.progress = progress;
                                        }
                                });
                                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                            }
                        }
                    }
                }
                Err(err) => Err(err.to_string()),
            };

            match download_result {
                Ok((view, expected_sha)) if !cancel.is_cancelled() => {
                    let file_path = view.file_path.as_deref().map(PathBuf::from).filter(|p| p.is_file());
                    let can_auto = expected_sha.is_some()
                        && library::is_batch_installer_filename(&view.filename)
                        && file_path.is_some();
                    if !can_auto {
                        self.update_driver_job(&job_id, |job| {
                            if let Some(item) = job.items.iter_mut().find(|item| item.id == target.id) {
                                item.state = driver_updates::STATE_MANUAL_REQUIRED.to_string();
                                item.progress = 100;
                                item.error = Some(
                                    "Файл скачан без проверенного SHA-256 или не является установщиком (.exe/.msi) — запустите его вручную из Библиотеки"
                                        .to_string(),
                                );
                            }
                        });
                        continue;
                    }
                    self.update_driver_job(&job_id, |job| {
                        if let Some(item) = job.items.iter_mut().find(|item| item.id == target.id) {
                            item.state = "installing".to_string();
                            item.progress = 90;
                            item.error = None;
                        }
                    });
                    let file_path = file_path.expect("проверено в can_auto");
                    // Пользователь видит окно установщика и сам подтверждает шаги; мы ждём код выхода.
                    // Отмена задания во время уже запущенного GUI-установщика его НЕ убивает:
                    // установщик доводит запись драйвера до конца, а следующий пункт мы не начнём.
                    let wait_result = library::install_file_and_wait(
                        &file_path,
                        std::time::Duration::from_secs(20 * 60),
                    )
                    .await;
                    self.update_driver_job(&job_id, |job| {
                        if let Some(item) = job.items.iter_mut().find(|item| item.id == target.id) {
                            item.progress = 100;
                            match wait_result {
                                Ok(0) => {
                                    item.state = "installed".to_string();
                                    item.error = None;
                                }
                                Ok(3010) => {
                                    item.state = "reboot_required".to_string();
                                    item.requires_reboot = true;
                                    item.error = None;
                                }
                                Ok(1602) => {
                                    item.state = "error".to_string();
                                    item.error = Some("установка отменена пользователем (код 1602)".to_string());
                                }
                                Ok(code) => {
                                    item.state = "error".to_string();
                                    item.error = Some(format!("установщик завершился с кодом {code}"));
                                }
                                Err(err) => {
                                    item.state = "error".to_string();
                                    item.error = Some(format!("не удалось установить драйвер: {err}"));
                                }
                            }
                        }
                    });
                }
                Ok(_) => {
                    // Отмена пришла сразу после завершения скачивания — установщик не запускаем.
                    self.update_driver_job(&job_id, |job| {
                        if let Some(item) = job.items.iter_mut().find(|item| item.id == target.id) {
                            item.state = driver_updates::STATE_CANCELLED.to_string();
                            item.progress = 100;
                            item.error = None;
                        }
                    });
                }
                Err(message) => {
                    let cancelled = cancel.is_cancelled() || message.contains("отменен");
                    self.update_driver_job(&job_id, |job| {
                        if let Some(item) = job.items.iter_mut().find(|item| item.id == target.id) {
                            item.progress = 100;
                            if cancelled {
                                item.state = driver_updates::STATE_CANCELLED.to_string();
                                item.error = None;
                            } else {
                                item.state = "error".to_string();
                                item.error = Some(format!("не удалось установить драйвер: {message}"));
                            }
                        }
                    });
                }
            }
        }

        // Оставшиеся нетронутыми (например при отмене в очереди) переводим в cancelled.
        if cancel.is_cancelled() {
            self.update_driver_job(&job_id, driver_updates::cancel_incomplete_items);
        }

        // Снимаем флаг выполнения и закрываем задание.
        self.update_driver_job(&job_id, |job| {
            job.running = false;
            job.finished_at = Some(now_iso());
        });

        // Чистим отчёт от подтверждённо установленных пунктов и синхронизируем кэш,
        // чтобы счётчики «Найдено обновлений» не показывали уже установленное до следующего скана.
        // Каталожные карточки получают обновлённую установленную версию в scan (иначе после сброса
        // job фронт снова посчитает их update_available). Событие DriverScanFinished здесь НЕ шлём:
        // оно в App.tsx сбрасывает `job: null` и стёрло бы итоговую карточку результата задания.
        let finished_job = self.driver_updater.read().job.clone();
        if let Some(job) = finished_job {
            let done: Vec<DriverUpdateItem> = job
                .items
                .iter()
                .filter(|i| matches!(i.state.as_str(), "installed" | "reboot_required"))
                .cloned()
                .collect();
            if !done.is_empty() {
                let report_snapshot = {
                    let mut state = self.driver_updater.write();
                    for d in &done {
                        state.report.items.retain(|r| {
                            r.id != d.id && !(r.source == d.source && r.source_id == d.source_id)
                        });
                    }
                    state.report.clone()
                };
                {
                    let mut scan_report = self.scan.write();
                    for d in done.iter().filter(|i| i.source == SOURCE_CATALOG) {
                        if let Some(version) = &d.version
                            && let Some(m) = scan_report.drivers.get_mut(&d.source_id) {
                                m.installed = true;
                                m.version = Some(version.clone());
                            }
                    }
                    let _ = scan::save_scan_cache(&self.paths, &scan_report);
                }
                if let Ok(json) = serde_json::to_vec(&report_snapshot) {
                    let _ = crate::util::atomic_write(&self.paths.driver_scan_cache_file(), &json);
                }
                // Дополнительно шлём CatalogReloaded: фронт перечитает bootstrap и увидит новые
                // версии установленных драйверов в `drivers`, не теряя завершённый `job`.
                self.bus.emit(AppEvent::CatalogReloaded {
                    generated_at: self.catalog.read().generated_at.clone(),
                });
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

    pub fn library_list(&self) -> LibraryListing {
        list_library(&self.library_dir())
    }

    /// Задать каталог библиотеки (override). Разрешена только существующая папка.
    pub fn library_set_dir(&self, dir: Option<String>) -> Result<LibraryListing> {
        let new_override = match dir {
            Some(d) => {
                let trimmed = d.trim().trim_matches('"').trim().to_string();
                if trimmed.is_empty() {
                    None
                } else {
                    let path = PathBuf::from(trimmed);
                    if !path.is_dir() {
                        return Err(UtilError::NotFound(format!("папка не найдена: {}", path.display())));
                    }
                    Some(path)
                }
            }
            None => None,
        };
        *self.library_override.write() = new_override;
        Ok(self.library_list())
    }

    pub fn library_delete(&self, filename: &str) -> Result<LibraryListing> {
        let dir = self.library_dir();
        library::delete_library_file(&dir, filename)?;
        let listing = list_library(&dir);
        self.bus.emit(AppEvent::LibraryChanged { listing: listing.clone() });
        Ok(listing)
    }

    /// Удалить все файлы, скачанные UTILHELP, в стандартном UHDOWNLOAD.
    /// Для папки, открытой через CLI (library_override), и нестандартного каталога загрузок запрещено.
    pub fn library_delete_all(&self) -> Result<LibraryListing> {
        if self.library_override.read().is_some() {
            return Err(UtilError::other(
                "удаление всех файлов недоступно для папки, открытой через CLI",
            ));
        }
        let dir = self.library_dir();
        if !same_dir(&dir, &self.paths.default_downloads_dir) {
            return Err(UtilError::other(
                "удаление всех файлов доступно только в стандартном UHDOWNLOAD",
            ));
        }
        library::delete_all_library_files(&dir)?;
        let listing = list_library(&dir);
        self.bus.emit(AppEvent::LibraryChanged { listing: listing.clone() });
        Ok(listing)
    }

    pub fn library_open(&self, filename: &str) -> Result<()> {
        let path = self.library_file_path(filename)?;
        library::launch_file(&path)
    }

    fn library_file_path(&self, filename: &str) -> Result<PathBuf> {
        let safe = library::safe_library_name(filename)
            .map_err(|_| UtilError::other("недопустимое имя файла"))?;
        let dir = self.library_dir();
        let path = dir.join(&safe);
        if !path_within(&dir, &path) {
            return Err(UtilError::other("недопустимый путь файла"));
        }
        if !path.is_file() {
            return Err(UtilError::NotFound(format!("файл не найден в библиотеке: {filename}")));
        }
        Ok(path)
    }

    pub fn library_reveal(&self, filename: &str) -> Result<bool> {
        let path = self.library_file_path(filename)?;
        let exe = rustyfiles::detect_rustyfiles(&self.settings.read());
        rustyfiles::reveal_file_preferred(exe.as_deref(), &path)
    }

    pub fn library_extract(&self, filename: &str) -> Result<PathBuf> {
        if self
            .extract_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(UtilError::Busy("распаковка архива".to_string()));
        }
        let _running_guard = scopeguard(&self.extract_running);
        let path = self.library_file_path(filename)?;
        let dest_root = self.library_dir().join("Extracted");
        let cancel = Arc::new(AtomicBool::new(false));
        *self.extract_cancel.lock() = Some(cancel.clone());
        struct ExtractSlotGuard<'a>(&'a Mutex<Option<Arc<AtomicBool>>>);
        impl Drop for ExtractSlotGuard<'_> {
            fn drop(&mut self) {
                *self.0.lock() = None;
            }
        }
        let _slot_guard = ExtractSlotGuard(&self.extract_cancel);
        // Уведомление показывает фронтенд после успешного ответа команды.
        rarchive_extract::extract_archive_cancellable(&path, &dest_root, cancel.as_ref())
    }

    /// Запросить отмену текущей распаковки архива. Возвращает true, если распаковка шла.
    pub fn cancel_library_extract(&self) -> bool {
        if let Some(flag) = self.extract_cancel.lock().clone() {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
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
        && library::is_installer_filename(filename)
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

/// Сбрасывает и атомарный `driver_scanning`, и флаг `driver_updater.scanning` даже при drop future.
struct DriverScanFlagGuard<'a> {
    flag: &'a AtomicBool,
    state: &'a RwLock<DriverUpdaterState>,
}

impl Drop for DriverScanFlagGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
        self.state.write().scanning = false;
    }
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
mod tests {
    use super::*;

    fn test_service(
        paths: &AppPaths,
        settings: AppSettings,
        catalog: Catalog,
        meta: CatalogMeta,
    ) -> (AppService, tokio::sync::broadcast::Receiver<AppEvent>) {
        let bus = EventBus::new();
        let rx = bus.subscribe();
        let service = AppService {
            paths: paths.clone(),
            bus: bus.clone(),
            settings: RwLock::new(settings),
            catalog: RwLock::new(catalog),
            discovery: RwLock::new(Discovery::new(paths.discovery_dir(), paths.resolved_file(), 12.0)),
            downloads: DownloadManager::new(bus.clone(), 2),
            scan: RwLock::new(ScanReport::empty()),
            library_override: RwLock::new(None),
            news: RwLock::new(news::builtin_feed("ru")),
            app_update: RwLock::new(None),
            catalog_progress: RwLock::new(CatalogProgress::default()),
            catalog_meta: RwLock::new(meta),
            tools: RwLock::new(ToolsStatus {
                rustyfiles_path: None,
                rustyfiles_found: false,
                hyperdownload_path: None,
                hyperdownload_found: false,
                hyperdownload_running: false,
                rarchive_bundled: true,
                external_tool_registered: false,
                downloads_dir: paths.default_downloads_dir.to_string_lossy().to_string(),
            }),
            driver_updater: RwLock::new(DriverUpdaterState {
                report: load_driver_scan_cache(paths).unwrap_or_default(),
                job: None,
                scanning: false,
            }),
            current_version: "2.1.0".into(),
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
        };
        (service, rx)
    }

    #[test]
    fn url_change_detection_compares_effective_urls() {
        let mut a = AppSettings::default();
        let mut b = AppSettings::default();
        assert!(!urls_changed(&a, &b));
        b.server_url = "https://uh.example.com".into();
        assert!(urls_changed(&a, &b));
        let _ = &mut a;
    }

    #[tokio::test]
    async fn clearing_server_url_reloads_builtin_catalog_and_emits_reloaded() {
        let root = std::env::temp_dir().join(format!("uh-service-url-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let url_a = "https://a.example/api/v1/catalog";
        let json = r#"{"version":2,"items":[{"id":"server-a-app","kind":"program","name":{"ru":"A","en":"A"},"category":"system","description":{"ru":"x","en":"x"},"fallback":{"url":"https://a.example/app.exe"},"updated_at":"2026-12-19T10:00:00Z"}]}"#;
        std::fs::write(catalog_remote_cache_file(&paths, url_a), json).unwrap();
        let catalog = Catalog::load(&paths, Some(url_a)).unwrap();
        assert!(catalog.get("server-a-app").is_some());
        let meta = CatalogMeta::from_catalog(&catalog, Some(now_iso()));
        assert!(meta.remote_loaded);

        let mut settings = AppSettings::default();
        settings.server_url = "https://a.example".into();
        let (service, mut rx) = test_service(&paths, settings, catalog, meta);

        // Пользователь очистил server_url — каталог должен вернуться к builtin+local.
        service.settings.write().server_url.clear();
        let _changed = service.reload_remote_catalog(true).await;

        {
            let catalog = service.catalog.read();
            assert!(catalog.get("server-a-app").is_none());
            assert!(!catalog.remote_loaded);
            assert!(catalog.get("chrome").is_some());
        }
        let meta = service.catalog_meta.read().clone();
        assert_eq!(meta.source, "builtin");
        assert!(!meta.remote_loaded);
        assert!(meta.fetched_at.is_some());
        let event = rx.try_recv().expect("должно быть событие CatalogReloaded");
        assert!(matches!(event, AppEvent::CatalogReloaded { .. }));

        // Повторная проверка без изменений: событий нет, fetched_at сохраняется.
        let first_fetched_at = meta.fetched_at.clone();
        let changed = service.reload_remote_catalog(true).await;
        assert!(changed.is_empty());
        assert!(rx.try_recv().is_err());
        assert_eq!(service.catalog_meta.read().fetched_at, first_fetched_at);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn empty_url_without_changes_does_not_emit_or_reset_fetched_at() {
        let root = std::env::temp_dir().join(format!("uh-service-url-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let old_fetched_at = "2020-01-01T00:00:00Z".to_string();
        let meta = CatalogMeta::from_catalog(&catalog, Some(old_fetched_at.clone()));
        assert!(!meta.remote_loaded);
        let mut settings = AppSettings::default();
        settings.server_url.clear();
        let (service, mut rx) = test_service(&paths, settings, catalog, meta);

        let changed = service.reload_remote_catalog(true).await;
        assert!(changed.is_empty());
        assert!(rx.try_recv().is_err(), "без изменений CatalogReloaded не эмитится");
        let meta = service.catalog_meta.read().clone();
        assert_eq!(meta.fetched_at.as_deref(), Some("2020-01-01T00:00:00Z"));
        assert!(!meta.remote_loaded);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn is_refreshing_reflects_busy_flag_and_refresh_catalog_rejects_overlap() {
        let root = std::env::temp_dir().join(format!("uh-service-busy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, Some(now_iso()));
        let (service, _rx) = test_service(&paths, AppSettings::default(), catalog, meta);

        assert!(!service.is_refreshing());
        service.refreshing.store(true, Ordering::SeqCst);
        assert!(service.is_refreshing());
        let err = service
            .refresh_catalog(false, None)
            .await
            .expect_err("повторное обновление при busy должно вернуть ошибку");
        assert!(err.to_string().contains("уже выполняется"), "{err}");
        service.refreshing.store(false, Ordering::SeqCst);
        assert!(!service.is_refreshing());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn reload_remote_catalog_uses_etag_and_skips_event_on_304() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let json = r#"{"version":2,"items":[{"id":"server-card","kind":"program","name":{"ru":"S","en":"S"},"category":"system","description":{"ru":"x","en":"x"},"fallback":{"url":"https://example.com/app.exe"},"updated_at":"2026-12-19T10:00:00Z"}]}"#;
        let body = json.to_string();
        let server = tokio::spawn(async move {
            for i in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let lower = req.to_ascii_lowercase();
                let resp = if i == 0 {
                    assert!(req.starts_with("GET /api/v1/catalog"));
                    assert!(!lower.contains("if-none-match"));
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    // force=true обходит TTL, но всё равно шлёт If-None-Match.
                    assert!(lower.contains("if-none-match: \"v1\""), "нет If-None-Match: {req}");
                    "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n".to_string()
                };
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let root = std::env::temp_dir().join(format!("uh-service-etag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, Some(now_iso()));
        let mut settings = AppSettings::default();
        settings.server_url = format!("http://{addr}");
        let (service, mut rx) = test_service(&paths, settings, catalog, meta);

        let changed = service.reload_remote_catalog(true).await;
        assert_eq!(changed, vec!["server-card".to_string()]);
        assert!(matches!(rx.try_recv(), Ok(AppEvent::CatalogReloaded { .. })));
        let fetched_at = service.catalog_meta.read().fetched_at.clone();
        assert!(fetched_at.is_some());

        // Повторный принудительный запрос получает 304: id не меняются, событие не эмитится.
        let changed = service.reload_remote_catalog(true).await;
        assert!(changed.is_empty());
        assert!(rx.try_recv().is_err());
        assert_eq!(service.catalog_meta.read().fetched_at, fetched_at);

        server.await.unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn refresh_syncs_remote_file_from_http_cache_when_target_is_stale() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let json = r#"{"version":2,"items":[{"id":"sync-card","kind":"program","name":{"ru":"S","en":"S"},"category":"system","description":{"ru":"x","en":"x"},"fallback":{"url":"https://example.com/app.exe"},"updated_at":"2026-12-19T10:00:00Z"}]}"#;
        let body = json.to_string();
        let body_for_server = body.clone();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let _ = socket.read(&mut buf).await.unwrap();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n{body_for_server}",
                body_for_server.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        });

        let root = std::env::temp_dir().join(format!("uh-service-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let mut settings = AppSettings::default();
        settings.server_url = format!("http://{addr}");

        let first = refresh_remote_catalog_file(&paths, &settings, true).await;
        assert!(first.updated);
        let url = settings.effective_catalog_url();
        let target = catalog_remote_cache_file(&paths, &url);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), body);

        // Имитируем рассинхрон: файл каталога пустой, а HTTP-кэш содержит актуальный ответ.
        std::fs::write(&target, r#"{"version":2,"items":[]}"#).unwrap();
        let second = refresh_remote_catalog_file(&paths, &settings, false).await;
        assert!(second.updated, "файл каталога должен восстановиться из HTTP-кэша");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), body);

        server.await.unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    async fn spawn_mock_content_server(
        catalog_body: String,
        news_body: String,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 8192];
                let n = match socket.read(&mut buf).await {
                    Ok(0) | Err(_) => continue,
                    Ok(n) => n,
                };
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = req.lines().next().unwrap_or("");
                let (status, etag, body) = if first.starts_with("GET /api/v1/catalog") {
                    ("200 OK", "\"cat-v1\"", catalog_body.clone())
                } else if first.starts_with("GET /api/v1/news") {
                    ("200 OK", "\"news-v1\"", news_body.clone())
                } else {
                    ("404 Not Found", "\"none\"", String::new())
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        (addr, handle)
    }

    #[tokio::test]
    async fn app_side_server_url_reload_resolve_news_and_cache_isolation() {
        let catalog_body = r##"{
          "version": 2,
          "generated_at": "2026-12-19T10:00:00Z",
          "categories": [{"id":"system","name":{"ru":"Системные","en":"System"},"sort_order":1}],
          "tags": [{"id":"smoke-tag","name":{"ru":"Дым","en":"Smoke"},"color":"#4caf50","sort_order":10}],
          "items": [{
            "id": "admin-created-app",
            "kind": "program",
            "name": {"ru":"Новое приложение","en":"New App"},
            "category": "system",
            "tags": ["smoke-tag"],
            "description": {"ru":"Описание","en":"Description"},
            "sources": [{"type":"static","url":"https://example.com/new-app.exe","version":"1.2.3"}],
            "updated_at": "2026-12-19T10:00:00Z"
          }]
        }"##
        .to_string();
        let news_body = r#"{
          "version": 2,
          "generated_at": "2026-12-19T10:00:00Z",
          "items": [
            {"id":"remote-new","title":{"ru":"Новая","en":"New"},"summary":{"ru":"Кратко","en":"Short"},"content_html":{"ru":"<p>Свежая</p>","en":"<p>Fresh</p>"},"published_at":"2026-12-19T12:00:00Z","sort_key":"2026-12-19T12:00:00Z","tags":[],"pinned":false},
            {"id":"remote-pinned","title":{"ru":"Закреп","en":"Pinned"},"content_html":{"ru":"<p><strong>Важно</strong></p><script>alert(1)</script>","en":"<p><strong>Important</strong></p>"},"published_at":"2026-12-19T10:00:00Z","sort_key":"2026-12-19T10:00:00Z","tags":["smoke-tag"],"pinned":true}
          ]
        }"#
        .to_string();
        let (addr, server) = spawn_mock_content_server(catalog_body, news_body).await;

        let root = std::env::temp_dir().join(format!("uh-service-app-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, Some(now_iso()));
        let mut settings = AppSettings::default();
        settings.server_url = format!("http://{addr}/");
        assert_eq!(settings.effective_catalog_url(), format!("http://{addr}/api/v1/catalog"));
        assert_eq!(settings.effective_news_url(), format!("http://{addr}/api/v1/news"));
        let (service, mut rx) = test_service(&paths, settings, catalog, meta);

        // 1. Загрузка каталога с сервера: новая карточка, локализованные теги и категории.
        let changed = service.reload_remote_catalog(true).await;
        assert_eq!(changed, vec!["admin-created-app".to_string()]);
        assert!(matches!(rx.try_recv(), Ok(AppEvent::CatalogReloaded { .. })));
        {
            let catalog = service.catalog.read();
            let item = catalog.get("admin-created-app").expect("новая карточка из сервера");
            assert_eq!(item.name.get("ru"), "Новое приложение");
            assert_eq!(item.name.get("en"), "New App");
            assert_eq!(item.tags, vec!["smoke-tag".to_string()]);
            let tag = catalog.tags.iter().find(|t| t.id == "smoke-tag").expect("тег из сервера");
            assert_eq!(tag.name.get("ru"), "Дым");
            assert_eq!(tag.name.get("en"), "Smoke");
            let category = catalog.categories.iter().find(|c| c.id == "system").expect("категория из сервера");
            assert_eq!(category.name.get("ru"), "Системные");
            assert_eq!(category.name.get("en"), "System");
        }
        let bootstrap = service.bootstrap();
        assert!(bootstrap
            .catalog_tags
            .iter()
            .any(|t| t.id == "smoke-tag" && t.name.get("en") == "Smoke"));
        assert!(bootstrap.programs.iter().any(|v| v.item.id == "admin-created-app"));

        // 2. Автоматический resolve только новых id: static-источник без обращения к сети.
        let result = service.refresh_catalog(false, Some(changed)).await.unwrap();
        assert_eq!((result.resolved, result.failed, result.total), (1, 0, 1));
        let mut finished = None;
        while let Ok(event) = rx.try_recv() {
            if let AppEvent::CatalogFinished { resolved, failed, total } = event {
                finished = Some((resolved, failed, total));
            }
        }
        assert_eq!(finished, Some((1, 0, 1)));
        let view = service
            .catalog_views(Some(ItemKind::Program))
            .into_iter()
            .find(|v| v.item.id == "admin-created-app")
            .expect("представление новой карточки");
        let release = view.resolved.expect("release новой карточки");
        assert_eq!(release.source, "static");
        assert_eq!(release.url, "https://example.com/new-app.exe");
        assert_eq!(release.version.as_deref(), Some("1.2.3"));

        // 3. Новости v2 с сервера: оба языка, теги, pinned первым, HTML очищен.
        let feed = service.fetch_news(true).await;
        assert_eq!(feed.source, "remote");
        assert!(!feed.offline);
        assert_eq!(
            feed.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            vec!["remote-pinned", "remote-new"]
        );
        let pinned = &feed.items[0];
        assert_eq!(pinned.title.get("ru"), "Закреп");
        assert_eq!(pinned.title.get("en"), "Pinned");
        assert!(pinned.pinned);
        assert_eq!(pinned.tags, vec!["smoke-tag".to_string()]);
        assert!(pinned.content_html.ru.contains("<strong>Важно</strong>"));
        assert!(!pinned.content_html.ru.contains("script"));
        assert!(pinned.content_html.en.contains("<strong>Important</strong>"));
        assert_eq!(pinned.published_at.as_deref(), Some("2026-12-19T10:00:00Z"));
        assert_eq!(service.news.read().items[0].id, "remote-pinned");
        assert!(matches!(rx.try_recv(), Ok(AppEvent::NewsUpdated)));

        // 4. Сервер остановлен: каталог и новости остаются из кэша, без паники.
        server.abort();
        let _ = server.await;
        let changed_offline = service.reload_remote_catalog(true).await;
        assert!(changed_offline.is_empty());
        {
            let catalog = service.catalog.read();
            assert!(catalog.get("admin-created-app").is_some());
            assert!(catalog.remote_loaded);
        }
        let offline_feed = service.fetch_news(true).await;
        assert!(offline_feed.offline);
        assert_eq!(offline_feed.items[0].id, "remote-pinned");
        while rx.try_recv().is_ok() {}

        // 5. Переключение server_url на недоступный B: кэш A не показывается, откат к builtin.
        let unreachable = "http://127.0.0.1:1";
        service.settings.write().server_url = unreachable.to_string();
        let _changed_b = service.reload_remote_catalog(true).await;
        {
            let catalog = service.catalog.read();
            assert!(
                catalog.get("admin-created-app").is_none(),
                "кэш сервера A не должен показываться для B"
            );
            assert!(!catalog.remote_loaded);
            assert!(catalog.get("chrome").is_some());
        }
        let meta_b = service.catalog_meta.read().clone();
        assert_eq!(meta_b.source, "builtin");
        assert!(
            meta_b.fetched_at.is_none(),
            "время получения сервера A не должно переноситься на B"
        );
        let mut saw_reloaded = false;
        while let Ok(event) = rx.try_recv() {
            if matches!(event, AppEvent::CatalogReloaded { .. }) {
                saw_reloaded = true;
            }
        }
        assert!(
            saw_reloaded,
            "смена источника remote→builtin должна эмитить CatalogReloaded"
        );
        let feed_b = service.fetch_news(true).await;
        assert_eq!(feed_b.source, "builtin");
        assert!(feed_b.offline);
        assert!(!feed_b.items.iter().any(|i| i.id == "remote-pinned"));
        assert!(feed_b.items.len() >= 3);
        assert_eq!(service.bootstrap().news.source, "builtin");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn url_switch_to_cached_server_uses_that_cache_fetched_at_and_emits_reloaded() {
        let root = std::env::temp_dir().join(format!("uh-service-cached-b-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let server_a = "https://a.example/api/v1/catalog";
        let json_a = r#"{"version":2,"items":[{"id":"server-a-app","kind":"program","name":{"ru":"A","en":"A"},"category":"system","description":{"ru":"x","en":"x"},"fallback":{"url":"https://a.example/app.exe"},"updated_at":"2026-12-19T10:00:00Z"}]}"#;
        std::fs::write(catalog_remote_cache_file(&paths, server_a), json_a).unwrap();
        let catalog_a = Catalog::load(&paths, Some(server_a)).unwrap();
        assert!(catalog_a.get("server-a-app").is_some());
        let meta_a = CatalogMeta::from_catalog(&catalog_a, Some("2020-01-01T00:00:00Z".to_string()));

        // Сервер B недоступен, но для его URL есть кэш с собственным временем получения.
        let server_b = "http://127.0.0.1:1";
        let url_b = format!("{server_b}/api/v1/catalog");
        let json_b = r#"{"version":2,"items":[{"id":"server-b-app","kind":"program","name":{"ru":"B","en":"B"},"category":"system","description":{"ru":"x","en":"x"},"fallback":{"url":"https://b.example/app.exe"},"updated_at":"2026-12-20T10:00:00Z"}]}"#;
        std::fs::write(catalog_remote_cache_file(&paths, &url_b), json_b).unwrap();
        write_remote_fetched_at(&paths, &url_b, "2021-02-03T04:05:06Z");

        let mut settings = AppSettings::default();
        settings.server_url = server_b.to_string();
        let (service, mut rx) = test_service(&paths, settings, catalog_a, meta_a);

        let changed = service.reload_remote_catalog(true).await;
        assert!(changed.contains(&"server-b-app".to_string()));
        {
            let catalog = service.catalog.read();
            assert!(catalog.remote_loaded);
            assert!(catalog.get("server-b-app").is_some());
            assert!(catalog.get("server-a-app").is_none());
        }
        let meta_b = service.catalog_meta.read().clone();
        assert_eq!(meta_b.source, "remote");
        assert_eq!(meta_b.fetched_at.as_deref(), Some("2021-02-03T04:05:06Z"));
        let mut saw_reloaded = false;
        while let Ok(event) = rx.try_recv() {
            if matches!(event, AppEvent::CatalogReloaded { .. }) {
                saw_reloaded = true;
            }
        }
        assert!(saw_reloaded);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn loaded_catalog_meta_does_not_stamp_now_for_cache_without_timestamp() {
        let root = std::env::temp_dir().join(format!("uh-service-meta-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let url = "https://a.example/api/v1/catalog";
        let json = r#"{"version":2,"items":[{"id":"cached-app","kind":"program","name":{"ru":"C","en":"C"},"category":"system","description":{"ru":"x","en":"x"},"fallback":{"url":"https://a.example/app.exe"}}]}"#;
        std::fs::write(catalog_remote_cache_file(&paths, url), json).unwrap();

        let catalog = Catalog::load(&paths, Some(url)).unwrap();
        assert!(catalog.remote_loaded);
        let meta = catalog_meta_for_loaded(&paths, &catalog, url);
        assert!(
            meta.fetched_at.is_none(),
            "непроверенный кэш без метаданных не должен получать now()"
        );

        write_remote_fetched_at(&paths, url, "2022-03-04T05:06:07Z");
        let meta = catalog_meta_for_loaded(&paths, &catalog, url);
        assert_eq!(meta.fetched_at.as_deref(), Some("2022-03-04T05:06:07Z"));

        let builtin = Catalog::load(&paths, None).unwrap();
        let meta = catalog_meta_for_loaded(&paths, &builtin, url);
        assert!(meta.fetched_at.is_none());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn url_change_reload_reports_unreachable_server_and_emits_error_toast() {
        let root = std::env::temp_dir().join(format!("uh-service-url-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let mut settings = AppSettings::default();
        settings.server_url = "http://127.0.0.1:1".to_string();
        let (service, mut rx) = test_service(&paths, settings, catalog, meta);
        let service = Arc::new(service);

        let result = service.reload_for_url_change().await;
        assert!(!result.ok);
        let err = result.error.expect("должна быть ошибка загрузки");
        assert!(err.contains("каталог"), "{err}");
        assert!(err.contains("новости"), "{err}");
        assert!(result.changed_ids.is_empty());
        assert!(result.news_offline);
        assert_eq!(service.catalog_meta.read().source, "builtin");
        assert!(service.catalog_meta.read().fetched_at.is_none());

        let mut saw_error_toast = false;
        while let Ok(event) = rx.try_recv() {
            if let AppEvent::Toast { level, title, message } = event
                && level == "error"
                    && title == "Сервер UTILHELP"
                    && message.contains("Не удалось обновить данные с сервера")
                {
                    saw_error_toast = true;
                }
        }
        assert!(saw_error_toast, "должен быть error-тост о недоступном сервере");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bootstrap_serializes_and_contains_required_sections() {
        let root = std::env::temp_dir().join(format!("uh-service-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        let settings = AppSettings::default();
        let bootstrap = Bootstrap {
            app_version: "2.0.0".into(),
            settings,
            programs: vec![],
            drivers: vec![],
            library: list_library(&paths.default_downloads_dir),
            scan: ScanReport::empty(),
            news: news::builtin_feed("ru"),
            downloads: vec![],
            tools: ToolsStatus {
                rustyfiles_path: None,
                rustyfiles_found: false,
                hyperdownload_path: None,
                hyperdownload_found: false,
                hyperdownload_running: false,
                rarchive_bundled: true,
                external_tool_registered: false,
                downloads_dir: paths.default_downloads_dir.to_string_lossy().to_string(),
            },
            app_update: None,
            catalog_progress: CatalogProgress::default(),
            catalog_meta: CatalogMeta::default(),
            catalog_categories: vec![],
            catalog_tags: vec![],
            driver_updater: DriverUpdaterState::default(),
            library_override: None,
            pending_cli: None,
            paths: PathsInfo {
                data_dir: paths.data_dir.to_string_lossy().to_string(),
                downloads_dir: paths.default_downloads_dir.to_string_lossy().to_string(),
                log_file: paths.log_file().to_string_lossy().to_string(),
                catalog_local: paths.catalog_local_file().to_string_lossy().to_string(),
            },
        };
        let json = serde_json::to_value(&bootstrap).unwrap();
        for key in ["settings", "programs", "drivers", "library", "scan", "news", "downloads", "tools", "paths", "catalog_meta", "catalog_categories", "catalog_tags", "driver_updater"] {
            assert!(json.get(key).is_some(), "нет поля {key}");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn probe_server_rejects_non_http_url() {
        let probe = probe_server_url("ftp://example.com").await;
        assert!(!probe.ok);
        assert!(probe.items.is_none());
        assert!(probe.error.is_some());
    }

    #[tokio::test]
    async fn probe_server_reads_catalog_item_count() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.starts_with("GET /healthz") {
                    "ok".to_string()
                } else if req.starts_with("GET /api/v1/catalog") {
                    r#"{"version":2,"items":[{"id":"a"},{"id":"b"},{"id":"c"}]}"#.to_string()
                } else {
                    "not found".to_string()
                };
                let status = if body == "not found" { "404 Not Found" } else { "200 OK" };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        let probe = probe_server_url(&format!("http://{addr}/")).await;
        server.await.unwrap();
        assert!(probe.ok, "probe error: {:?}", probe.error);
        assert_eq!(probe.items, Some(3));
        assert!(probe.error.is_none());
    }

    #[test]
    fn auto_install_allowed_requires_normalized_sha256() {
        assert!(auto_install_allowed(true, Some(&"a".repeat(64)), "setup.exe"));
        assert!(!auto_install_allowed(true, None, "setup.exe"));
        assert!(!auto_install_allowed(true, Some("not-a-hash"), "setup.exe"));
        assert!(!auto_install_allowed(false, Some(&"a".repeat(64)), "setup.exe"));
        assert!(!auto_install_allowed(true, Some(&"a".repeat(64)), "archive.zip"));
    }

    #[tokio::test]
    async fn manual_amd_downloads_are_rejected_before_network() {
        let root = std::env::temp_dir().join(format!("uh-manual-amd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let (service, _rx) = test_service(&paths, AppSettings::default(), catalog, meta);

        for id in ["amd-adrenalin", "amd-ryzen-master"] {
            let err = service
                .resolve_for_download(id)
                .await
                .expect_err("AMD-драйверы нельзя скачивать программно");
            let text = err.to_string();
            assert!(text.contains("AMD"), "{text}");
            assert!(text.contains("вручную"), "{text}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn driver_scan_rejects_overlap_and_job_rejects_empty_or_unknown_ids() {
        let root = std::env::temp_dir().join(format!("uh-driver-service-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let (service, mut rx) = test_service(&paths, AppSettings::default(), catalog, meta);
        let service = Arc::new(service);

        // Пустой и неизвестный выбор не запускают job и не оставляют флаг занятости.
        assert!(service.start_driver_update(vec![]).await.is_err());
        assert!(!service.driver_job_running.load(Ordering::SeqCst));
        assert!(service.start_driver_update(vec!["missing".into()]).await.is_err());
        assert!(!service.driver_job_running.load(Ordering::SeqCst));
        assert!(service.driver_updater.read().job.is_none());

        // Занятый скан не даёт запустить второй скан.
        service.driver_scanning.store(true, Ordering::SeqCst);
        let err = service.scan_driver_updates().await.expect_err("скан должен вернуть Busy");
        assert!(err.to_string().contains("уже выполняется"), "{err}");
        // И не даёт запустить установку.
        assert!(service.start_driver_update(vec!["wua:00000000-0000-0000-0000-000000000000".into()]).await.is_err());
        service.driver_scanning.store(false, Ordering::SeqCst);

        // Занятое задание не даёт запустить новый скан или второе задание.
        service.driver_job_running.store(true, Ordering::SeqCst);
        let err = service.scan_driver_updates().await.expect_err("скан должен вернуть Busy");
        assert!(err.to_string().contains("уже выполняется"), "{err}");
        assert!(service.start_driver_update(vec!["x".into()]).await.is_err());
        service.driver_job_running.store(false, Ordering::SeqCst);

        // События до подписки могли быть не отправлены; проверяем, что очередь пуста.
        while rx.try_recv().is_ok() {}
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn driver_scan_cache_roundtrip_loads_report() {
        let root = std::env::temp_dir().join(format!("uh-driver-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        let report = DriverScanReport {
            scanned_at: now_iso(),
            installed_count: 3,
            items: vec![],
            warnings: vec!["wua_unavailable: test".into()],
        };
        let json = serde_json::to_vec(&report).unwrap();
        crate::util::atomic_write(&paths.driver_scan_cache_file(), &json).unwrap();
        let loaded = load_driver_scan_cache(&paths).expect("кэш должен прочитаться");
        assert_eq!(loaded, report);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn driver_scan_cache_rejects_stale_and_manual_items() {
        let root = std::env::temp_dir().join(format!("uh-driver-cache-ttl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(paths.driver_scan_cache_file().parent().unwrap()).unwrap();

        // Свежий кэш с AMD-пунктом: AMD отфильтровывается при загрузке.
        let mut manual_item = driver_updates::normalize_wua_update(
            &driver_updates::RawWuaUpdate {
                update_id: "12345678-1234-1234-1234-1234567890ab".into(),
                title: "Acme - USB - 1.0.0".into(),
                ..Default::default()
            },
            &[],
        )
        .unwrap();
        manual_item.id = "catalog:amd-adrenalin".into();
        manual_item.source = SOURCE_CATALOG.into();
        manual_item.source_id = "amd-adrenalin".into();
        let fresh = DriverScanReport {
            scanned_at: now_iso(),
            installed_count: 1,
            items: vec![manual_item],
            warnings: vec![],
        };
        let json = serde_json::to_vec(&fresh).unwrap();
        crate::util::atomic_write(&paths.driver_scan_cache_file(), &json).unwrap();
        let loaded = load_driver_scan_cache(&paths).unwrap();
        assert!(loaded.items.is_empty());

        // Старый кэш (>24 ч) игнорируется.
        let stale = DriverScanReport {
            scanned_at: "2020-01-01T00:00:00Z".into(),
            ..fresh
        };
        let json = serde_json::to_vec(&stale).unwrap();
        crate::util::atomic_write(&paths.driver_scan_cache_file(), &json).unwrap();
        assert!(load_driver_scan_cache(&paths).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn is_inside_dir_matches_direct_children_only() {
        let root = std::env::temp_dir().join(format!("uh-inside-dir-{}", std::process::id()));
        let app_dir = root.join("App");
        std::fs::create_dir_all(app_dir.join("sub")).unwrap();
        let exe = app_dir.join("utilhelp.exe");
        std::fs::write(&exe, b"x").unwrap();
        assert!(is_inside_dir(&exe, &app_dir));
        assert!(!is_inside_dir(&app_dir.join("sub").join("utilhelp.exe"), &app_dir));
        assert!(!is_inside_dir(&root.join("utilhelp.exe"), &app_dir));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Живой скан центра драйверов: cargo test -p utilhelp-core driver_scan_live -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn driver_scan_live_finds_wua_and_classifies() {
        let root = std::env::temp_dir().join(format!("uh-driver-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let mut settings = AppSettings::default();
        settings.server_url.clear();
        let (service, mut rx) = test_service(&paths, settings, catalog, meta);
        let report = service.scan_driver_updates().await.expect("живой скан драйверов");
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        assert!(report.installed_count > 10, "скан должен найти установленные драйверы");
        assert!(report.warnings.is_empty(), "WUA доступен: {:?}", report.warnings);
        let wua: Vec<_> = report.items.iter().filter(|i| i.source == "windows_update").collect();
        if wua.is_empty() {
            println!("pending WUA-обновлений сейчас нет — проверена только каталожная часть");
        } else {
            println!("WUA-обновлений: {}", wua.len());
            for item in &wua {
                assert_eq!(item.kind, "outdated");
            }
            if let Some(voice) = wua.iter().find(|i| i.name.contains("Voice Clarity")) {
                assert_eq!(voice.kind, "outdated");
                assert!(voice.installed_version.is_some(), "установленная версия Voice Clarity должна определиться");
            }
        }
        let mut saw_finished = false;
        while let Ok(event) = rx.try_recv() {
            if matches!(event, AppEvent::DriverScanFinished { .. }) {
                saw_finished = true;
            }
        }
        assert!(saw_finished, "должно прийти DriverScanFinished");
        assert!(service.driver_updater.read().job.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn library_override_must_exist_and_blocks_delete_all() {
        let root = std::env::temp_dir().join(format!("uh-service-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        paths.ensure(&paths.default_downloads_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let (service, _rx) = test_service(&paths, AppSettings::default(), catalog, meta);

        // Несуществующая папка не становится override.
        assert!(service.library_set_dir(Some(root.join("missing").to_string_lossy().to_string())).is_err());
        assert!(service.library_override.read().is_none());

        // Стандартный UHDOWNLOAD: удаляются только файлы из downloads.json.
        std::fs::write(paths.default_downloads_dir.join("owned.exe"), b"x").unwrap();
        std::fs::write(paths.default_downloads_dir.join("foreign.txt"), b"keep").unwrap();
        library::record_download(
            &paths.default_downloads_dir,
            &library::meta_for_download("owned.exe", None, "Owned", None, None, None, 1),
        )
        .unwrap();
        let listing = service.library_delete_all().unwrap();
        assert!(!paths.default_downloads_dir.join("owned.exe").exists());
        assert!(paths.default_downloads_dir.join("foreign.txt").exists());
        assert!(listing.files.iter().any(|f| f.filename == "foreign.txt"));

        // Override на существующую папку: delete_all запрещён, файлы не трогаются.
        let extra = root.join("extra");
        std::fs::create_dir_all(&extra).unwrap();
        std::fs::write(extra.join("user.txt"), b"keep").unwrap();
        library::record_download(
            &extra,
            &library::meta_for_download("user.txt", None, "User", None, None, None, 1),
        )
        .unwrap();
        service.library_set_dir(Some(extra.to_string_lossy().to_string())).unwrap();
        assert!(service.library_delete_all().is_err());
        assert!(extra.join("user.txt").exists());
        assert!(service.library_set_dir(None).is_ok());

        // Нестандартный каталог загрузок: delete_all тоже запрещён.
        let custom = root.join("custom");
        std::fs::create_dir_all(&custom).unwrap();
        std::fs::write(custom.join("custom.exe"), b"x").unwrap();
        service.settings.write().downloads_dir = custom.to_string_lossy().to_string();
        assert!(service.library_delete_all().is_err());
        assert!(custom.join("custom.exe").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn settings_save_preserves_favorites_and_serializes_mutations() {
        let root = std::env::temp_dir().join(format!("uh-service-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        paths.ensure(&paths.default_downloads_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let ids: Vec<String> = catalog.items.iter().take(8).map(|i| i.id.clone()).collect();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let (service, _rx) = test_service(&paths, AppSettings::default(), catalog, meta);
        let service = Arc::new(service);

        // Устаревшая копия настроек с пустым favorites не должна стирать избранное.
        service.toggle_favorite(&ids[0]).unwrap();
        let mut stale = service.settings.read().clone();
        stale.favorites.clear();
        stale.theme = "light".into();
        let saved = service.save_settings(stale).unwrap();
        assert_eq!(saved.theme, "light");
        assert_eq!(saved.favorites, vec![ids[0].clone()]);

        // Смена TTL обновляет Discovery на месте, не пересоздавая снимок.
        let mut with_ttl = service.settings.read().clone();
        with_ttl.catalog_ttl_hours = 24;
        service.save_settings(with_ttl).unwrap();
        assert_eq!(service.discovery.read().ttl_hours, 24.0);

        // Параллельные toggle_favorite не теряют изменения.
        let mut handles = Vec::new();
        for id in ids.iter().skip(1).cloned().collect::<Vec<_>>() {
            let svc = service.clone();
            handles.push(std::thread::spawn(move || svc.toggle_favorite(&id).unwrap()));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        let mut expected = ids.clone();
        expected.sort();
        assert_eq!(service.settings.read().favorites, expected);
        let reloaded = AppSettings::load(&paths);
        assert_eq!(reloaded.favorites, expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn catalog_reload_waits_for_catalog_mutex_and_busy_is_typed() {
        let root = std::env::temp_dir().join(format!("uh-service-catalog-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        paths.ensure(&paths.default_downloads_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let (service, _rx) = test_service(&paths, AppSettings::default(), catalog, meta);

        service.refreshing.store(true, Ordering::SeqCst);
        let err = service.refresh_catalog(false, None).await.unwrap_err();
        assert!(matches!(err, UtilError::Busy(_)), "ожидалась Busy, получено: {err}");
        service.refreshing.store(false, Ordering::SeqCst);

        // Пока мьютекс каталога занят, reload ждёт, а не меняет состояние параллельно.
        let guard = service.catalog_mutex.lock().await;
        let waiting = tokio::time::timeout(
            std::time::Duration::from_millis(50),
            service.reload_remote_catalog(true),
        )
        .await;
        assert!(waiting.is_err(), "reload должен ждать освобождения catalog_mutex");
        drop(guard);
        let _changed = service.reload_remote_catalog(true).await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_installer_must_be_last_downloaded_and_hash_matches() {
        let root = std::env::temp_dir().join(format!("uh-service-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        paths.ensure(&paths.default_downloads_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let (service, _rx) = test_service(&paths, AppSettings::default(), catalog, meta);

        let installer = paths.default_downloads_dir.join("UTILHELP_Setup.exe");
        std::fs::write(&installer, b"installer-bytes").unwrap();
        let other = paths.default_downloads_dir.join("other.exe");
        std::fs::write(&other, b"other-bytes").unwrap();
        let outside = root.join("outside.exe");
        std::fs::write(&outside, b"outside-bytes").unwrap();
        let good_hash = crate::util::sha256_file(&installer).unwrap();

        // Без записи о скачанном обновлении запуск запрещён.
        assert!(service.verify_update_installer(&installer.to_string_lossy()).is_err());
        *service.last_update_installer.write() = Some(UpdateInstaller {
            path: installer.clone(),
            sha256: Some(good_hash.clone()),
        });
        assert!(service.verify_update_installer(&installer.to_string_lossy()).is_ok());
        assert!(service.verify_update_installer(&other.to_string_lossy()).is_err());
        assert!(service.verify_update_installer(&outside.to_string_lossy()).is_err());

        // Подмена файла после скачивания ломает проверку хеша.
        std::fs::write(&installer, b"tampered-bytes").unwrap();
        assert!(service.verify_update_installer(&installer.to_string_lossy()).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn handle_cli_clears_matching_pending_command() {
        let root = std::env::temp_dir().join(format!("uh-service-pending-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        paths.ensure(&paths.default_downloads_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let (service, _rx) = test_service(&paths, AppSettings::default(), catalog, meta);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        service.set_pending_cli(CliCommand::Show);
        rt.block_on(service.handle_cli(CliCommand::Show)).unwrap();
        assert!(service.pending_cli.lock().is_none(), "обработанная команда снимается из очереди");
        assert!(!service.cancel_library_extract(), "без активной распаковки отменять нечего");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn open_path_scope_limited_to_data_and_downloads() {
        let root = std::env::temp_dir().join(format!("uh-service-openpath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        paths.ensure(&paths.default_downloads_dir).unwrap();
        let catalog = Catalog::load(&paths, None).unwrap();
        let meta = CatalogMeta::from_catalog(&catalog, None);
        let (service, _rx) = test_service(&paths, AppSettings::default(), catalog, meta);

        let data_file = paths.data_dir.join("settings.json");
        let download_file = paths.default_downloads_dir.join("app.exe");
        let outside = root.join("outside.txt");
        std::fs::write(&data_file, b"{}").unwrap();
        std::fs::write(&download_file, b"x").unwrap();
        std::fs::write(&outside, b"x").unwrap();
        assert!(service.is_open_path_allowed(&data_file));
        assert!(service.is_open_path_allowed(&download_file));
        assert!(!service.is_open_path_allowed(&outside));
        assert!(service.open_path(&outside.to_string_lossy()).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
