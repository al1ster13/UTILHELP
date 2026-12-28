//! Фоновая проверка обновлений (каждые 2 часа) и системные уведомления Windows.
//! Защита от спама: одна и та же версия продукта/драйвера/UTILHELP уведомляется один раз
//! и сохраняется в data/notified_updates.json, чтобы не повторяться после перезапуска.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use utilhelp_core::catalog::item_display_name;
use utilhelp_core::driver_updates::{SOURCE_CATALOG, DriverScanReport};
use utilhelp_core::error::UtilError;
use utilhelp_core::events::{AppEvent, CliCommand};
use utilhelp_core::model::ItemKind;
use utilhelp_core::service::AppService;
use utilhelp_core::util::now_iso;
use utilhelp_core::version;

/// Интервал фоновой проверки обновлений — 2 часа.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(2 * 60 * 60);

static CHECK_RUNNING: AtomicBool = AtomicBool::new(false);

struct RunningGuard;

impl Drop for RunningGuard {
    fn drop(&mut self) {
        CHECK_RUNNING.store(false, Ordering::SeqCst);
    }
}

/// Первая фоновая проверка после запуска (затем каждые 2 часа).
const INITIAL_DELAY: Duration = Duration::from_secs(60);

/// Запускает периодическую фоновую проверку обновлений.
pub fn spawn_scheduler(app: AppHandle, service: Arc<AppService>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(INITIAL_DELAY).await;
        loop {
            let enabled = service.settings.read().background_update_check;
            // Во время пакетной установки драйверов плановую проверку не запускаем.
            if enabled && !service.is_driver_job_running() {
                let _ = run_update_check(app.clone(), service.clone(), false).await;
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

#[derive(Default, Serialize, Deserialize)]
struct NotifiedStore {
    #[serde(default)]
    notified: BTreeMap<String, String>,
}

impl NotifiedStore {
    fn load(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<NotifiedStore>(text.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &std::path::Path) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = utilhelp_core::util::atomic_write(path, &json);
        }
    }
}

struct FoundUpdate {
    key: String,
    title: String,
    body: String,
    command: CliCommand,
}

/// Максимум отдельных toast за один проход; остальные показываются одним сводным.
const MAX_INDIVIDUAL_TOASTS: usize = 5;

/// Итог прохода проверки обновлений.
pub struct UpdateCheckOutcome {
    /// Сколько обновлений найдено всего (совпадает с «Найдено обновлений: N»).
    pub found: usize,
    /// Сколько нативных уведомлений показано (для диагностики в логе).
    #[allow(dead_code)]
    pub notified: usize,
    /// `"done"` — проверка выполнена; `"busy"` — проверка уже шла и повторно не запускалась.
    pub status: &'static str,
}

fn more_updates_label(rest: usize, en: bool) -> String {
    if en {
        return format!("and {rest} more {}", if rest == 1 { "update" } else { "updates" });
    }
    let mod10 = rest % 10;
    let mod100 = rest % 100;
    let word = if mod10 == 1 && mod100 != 11 {
        "обновление"
    } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
        "обновления"
    } else {
        "обновлений"
    };
    format!("И ещё {rest} {word}")
}

/// Полная фоновая проверка: каталог и версии, установленные программы, драйверы
/// (Windows Update + каталог), обновление самой утилиты.
pub async fn run_update_check(app: AppHandle, service: Arc<AppService>, manual: bool) -> UpdateCheckOutcome {
    if CHECK_RUNNING.swap(true, Ordering::SeqCst) {
        if manual {
            let en = service.settings.read().language == "en";
            service.bus.emit(AppEvent::Notice {
                title: if en { "Update check".into() } else { "Проверка обновлений".into() },
                message: if en { "An update check is already running".into() } else { "Проверка уже выполняется".into() },
            });
        }
        return UpdateCheckOutcome { found: 0, notified: 0, status: "busy" };
    }
    let _guard = RunningGuard;

    let settings = service.settings.read().clone();
    let lang = settings.language.clone();

    // Каталог: подтягиваем изменения с сервера и разрешаем протухшие версии.
    if settings.auto_catalog_refresh || manual {
        let changed = service.reload_remote_catalog(true).await;
        if !changed.is_empty() {
            // Если ручное обновление каталога шло параллельно, повторяем разрешение изменённых id.
            if service.refresh_catalog(true, Some(changed.clone())).await.is_err() {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let _ = service.refresh_catalog(true, Some(changed)).await;
            }
        }
    }
    let _ = service.refresh_catalog(manual, None).await;

    // Свежий срез установленных программ и драйверов + WUA + каталожные драйверы.
    // При занятости (ручной скан/установка) ждём с нарастающей паузой; при неудаче
    // не используем устаревший кэш для уведомлений о драйверах.
    let mut driver_report: Option<DriverScanReport> = None;
    let driver_job_active = service.is_driver_job_running();
    if !driver_job_active {
        for attempt in 0..4u64 {
            match service.scan_driver_updates().await {
                Ok(report) => {
                    driver_report = Some(report);
                    break;
                }
                Err(UtilError::Busy(_)) if attempt < 3 => {
                    tokio::time::sleep(Duration::from_secs(2 * (attempt + 1))).await;
                }
                Err(_) => break,
            }
        }
    }
    let scan_fresh = if driver_report.is_some() {
        true
    } else if !driver_job_active {
        service.scan_system().await.is_ok()
    } else {
        false
    };
    let partial_driver_check = driver_report.is_none();

    let app_info = if settings.auto_check_updates || manual {
        Some(service.check_app_update().await)
    } else {
        None
    };

    let mut found = Vec::new();

    if let Some(info) = app_info
        && info.available && !info.latest_version.is_empty() {
            let (title, body) = if lang == "en" {
                (
                    format!("UTILHELP {} is available", info.latest_version),
                    "Click to download and install the update.".to_string(),
                )
            } else {
                (
                    format!("Доступно обновление UTILHELP {}", info.latest_version),
                    "Нажмите, чтобы скачать и установить обновление.".to_string(),
                )
            };
            found.push(FoundUpdate {
                key: format!("app:{}", info.latest_version),
                title,
                body,
                command: CliCommand::SelfUpdate,
            });
        }

    // Программы: установленные позиции каталога с доступным обновлением.
    if scan_fresh {
        for view in service.catalog_views(Some(ItemKind::Program)) {
            if !view.update_available {
                continue;
            }
            let Some(version) = view.resolved.as_ref().and_then(|r| r.version.clone()) else {
                continue;
            };
            let name = item_display_name(&view.item, &lang);
            let (title, body) = if lang == "en" {
                (
                    "Program update available".to_string(),
                    format!("{name} — new version {version}"),
                )
            } else {
                (
                    "Доступно обновление программы".to_string(),
                    format!("{name} — новая версия {version}"),
                )
            };
            found.push(FoundUpdate {
                key: format!("program:{}:{version}", view.item.id),
                title,
                body,
                command: CliCommand::OpenItem {
                    kind: "program".to_string(),
                    id: view.item.id.clone(),
                },
            });
        }
    }

    // Драйверы: и Windows Update, и обновления каталога UTILHELP.
    if let Some(report) = &driver_report {
        for item in &report.items {
            let Some(version) = item.version.clone() else {
                continue;
            };
            let (title, body) = if lang == "en" {
                (
                    "Driver update available".to_string(),
                    format!("{} — new version {version}", item.name),
                )
            } else {
                (
                    "Доступно обновление драйвера".to_string(),
                    format!("{} — новая версия {version}", item.name),
                )
            };
            let command = if item.source == SOURCE_CATALOG {
                CliCommand::OpenItem {
                    kind: "driver".to_string(),
                    id: item.source_id.clone(),
                }
            } else {
                CliCommand::OpenDriverUpdater
            };
            // Ключ по нормализованному названию и версии: один и тот же драйвер
            // из Windows Update и каталога не должен уведомляться дважды.
            let name_key = item.name.trim().to_ascii_lowercase();
            let version_key = version::normalize_version(&version);
            found.push(FoundUpdate {
                key: format!("driver:{name_key}:{version_key}"),
                title,
                body,
                command,
            });
        }
    }

    let store_path = service.paths.notified_updates_file();
    let mut store = NotifiedStore::load(&store_path);
    let mut changed = false;
    let mut notified = 0;

    if settings.notifications_enabled {
        // Ключи для уведомления, которых ещё не было в истории.
        let mut pending_updates: Vec<&FoundUpdate> = Vec::new();
        let mut seen_now = std::collections::BTreeSet::new();
        for update in &found {
            if !store.notified.contains_key(&update.key) && seen_now.insert(update.key.as_str()) {
                pending_updates.push(update);
            }
        }

        // Помечаем ВСЕ новые ключи сразу: иначе непоказанный хвост (>5) придёт повторными
        // toast через 2 часа. Индивидуальных toast — не более 5, остальное — одним сводным.
        let stamp = now_iso();
        for update in &pending_updates {
            store.notified.insert(update.key.clone(), stamp.clone());
        }
        if !pending_updates.is_empty() {
            changed = true;
        }

        if !pending_updates.is_empty() {
            // notify() ждёт результат показа toast до 3 с на каждый — выполняем в spawn_blocking,
            // чтобы не занимать рабочий поток async-рантайма.
            let app_bg = app.clone();
            let service_bg = service.clone();
            let sound = settings.notification_sounds;
            let lang_bg = lang.clone();
            let to_send: Vec<(String, String, CliCommand)> = pending_updates
                .iter()
                .take(MAX_INDIVIDUAL_TOASTS)
                .map(|u| (u.title.clone(), u.body.clone(), u.command.clone()))
                .collect();
            let rest = pending_updates.len().saturating_sub(MAX_INDIVIDUAL_TOASTS);
            notified = tauri::async_runtime::spawn_blocking(move || {
                let mut count = 0;
                for (title, body, command) in to_send {
                    if notify(&app_bg, &service_bg, &title, &body, sound, command) {
                        count += 1;
                    }
                }
                if rest > 0 {
                    let title = if lang_bg == "en" { "More updates available" } else { "Ещё обновления" };
                    let body = more_updates_label(rest, lang_bg == "en");
                    if notify(&app_bg, &service_bg, title, &body, sound, CliCommand::Show) {
                        count += 1;
                    }
                }
                count
            })
            .await
            .unwrap_or(0);
        }
    }

    // Ограничиваем историю уведомлений: удаляем самые старые записи.
    // Время сравниваем как возраст (RFC3339 с разными часовыми поясами не сортируется строкой).
    const MAX_HISTORY: usize = 300;
    if store.notified.len() > MAX_HISTORY {
        let mut entries: Vec<(String, String)> = store
            .notified
            .iter()
            .map(|(key, at)| (key.clone(), at.clone()))
            .collect();
        entries.sort_by(|a, b| {
            let age = |value: &str| utilhelp_core::util::parse_iso_age_hours(value).unwrap_or(f64::INFINITY);
            age(&b.1).partial_cmp(&age(&a.1)).unwrap_or(std::cmp::Ordering::Equal)
        });
        let drop_count = entries.len() - MAX_HISTORY;
        for (key, _) in entries.into_iter().take(drop_count) {
            store.notified.remove(&key);
        }
        changed = true;
    }
    if changed {
        store.save(&store_path);
    }
    if manual {
        utilhelp_core::paths::append_log(
            &service.paths,
            &format!("background update check (manual): found={}, notified={notified}", found.len()),
        );
        // Ручная проверка из трея всегда даёт видимый итог, даже если уведомления выключены.
        let (title, message) = if lang == "en" {
            (
                "Update check".to_string(),
                if partial_driver_check {
                    if found.is_empty() {
                        "Check completed partially: drivers were not checked (busy)".to_string()
                    } else {
                        format!("Updates found: {}. Drivers were not checked (busy)", found.len())
                    }
                } else if found.is_empty() {
                    "No updates found".to_string()
                } else {
                    format!("Updates found: {}", found.len())
                },
            )
        } else {
            (
                "Проверка обновлений".to_string(),
                if partial_driver_check {
                    if found.is_empty() {
                        "Проверка выполнена частично: драйверы не проверены (занято)".to_string()
                    } else {
                        format!("Найдено обновлений: {}. Драйверы не проверены (занято)", found.len())
                    }
                } else if found.is_empty() {
                    "Обновлений не найдено".to_string()
                } else {
                    format!("Найдено обновлений: {}", found.len())
                },
            )
        };
        service.bus.emit(AppEvent::Notice { title: title.clone(), message: message.clone() });
        // Если окно скрыто в трее, in-app тост не виден — показываем нативное уведомление.
        let window_visible = app
            .get_webview_window("main")
            .map(|window| window.is_visible().unwrap_or(false))
            .unwrap_or(false);
        if !window_visible {
            notify_plain(&app, &service, &title, &message, settings.notification_sounds);
        }
    }
    UpdateCheckOutcome { found: found.len(), notified, status: "done" }
}

/// Нативное уведомление без привязки к продукту: клик просто показывает главное окно.
#[cfg(windows)]
fn notify_plain(app: &AppHandle, service: &Arc<AppService>, title: &str, body: &str, sound: bool) {
    use tauri_winrt_notification::{Duration, Sound, Toast};
    let app = app.clone();
    let title = title.to_string();
    let body = body.to_string();
    let service_owned = service.clone();
    let spawn = std::thread::Builder::new()
        .name("utilhelp-toast".to_string())
        .spawn(move || {
            let click_app = app.clone();
            let toast = Toast::new(&toast_app_id())
                .title(&title)
                .text1(&body)
                .duration(Duration::Long)
                .sound(if sound { Some(Sound::Default) } else { None })
                .on_activated(move |_| {
                    crate::tray::show_main_window(&click_app);
                    Ok(())
                });
            if let Err(err) = toast.show() {
                utilhelp_core::paths::append_log(&service_owned.paths, &format!("toast show failed: {err}"));
            }
        });
    if let Err(err) = spawn {
        utilhelp_core::paths::append_log(&service.paths, &format!("toast thread failed: {err}"));
    }
}

#[cfg(not(windows))]
fn notify_plain(_app: &AppHandle, _service: &Arc<AppService>, _title: &str, _body: &str, _sound: bool) {}

fn notify(app: &AppHandle, service: &Arc<AppService>, title: &str, body: &str, sound: bool, command: CliCommand) -> bool {
    #[cfg(windows)]
    {
        use tauri_winrt_notification::{Duration, Sound, Toast};
        let app = app.clone();
        let title = title.to_string();
        let body = body.to_string();
        let service_owned = service.clone();
        let (result_tx, result_rx) = std::sync::mpsc::channel::<bool>();
        let spawn = std::thread::Builder::new()
            .name("utilhelp-toast".to_string())
            .spawn(move || {
                let click_service = service_owned.clone();
                let click_command = command.clone();
                let toast = Toast::new(&toast_app_id())
                    .title(&title)
                    .text1(&body)
                    .duration(Duration::Long)
                    .sound(if sound { Some(Sound::Default) } else { None })
                    .on_activated(move |_| {
                        // Клик по уведомлению: окно из трея на передний план + команда фронтенду.
                        crate::tray::show_main_window(&app);
                        crate::deliver_cli_command(&app, &click_service, click_command.clone());
                        Ok(())
                    });
                let shown = match toast.show() {
                    Ok(()) => true,
                    Err(err) => {
                        utilhelp_core::paths::append_log(&service_owned.paths, &format!("toast show failed: {err}"));
                        false
                    }
                };
                let _ = result_tx.send(shown);
            });
        match spawn {
            Ok(_) => result_rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or(false),
            Err(err) => {
                utilhelp_core::paths::append_log(&service.paths, &format!("toast thread failed: {err}"));
                false
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (app, service, title, body, sound, command);
        false
    }
}

/// AppUserModelID установленного приложения. В dev-сборке (target\debug|release)
/// ярлыка с AUMID нет — используем системный идентификатор PowerShell.
#[cfg(windows)]
fn toast_app_id() -> String {
    if utilhelp_core::autostart::is_dev_executable() {
        tauri_winrt_notification::Toast::POWERSHELL_APP_ID.to_string()
    } else {
        "com.al1ster13.utilhelp".to_string()
    }
}

/// Стартовые и периодические задачи, вынесенные из `.setup()` в `lib.rs`:
/// все циклы независимы и не блокируют запуск окна.
pub fn spawn_startup_tasks(app: &tauri::AppHandle, service: Arc<AppService>) {
    let _ = app;

    tauri::async_runtime::spawn({
        let startup_scan = service.clone();
        async move {
            let settings = startup_scan.settings.read().clone();
            let _ = startup_scan.refresh_tools().await;

            if settings.auto_scan && !startup_scan.is_driver_job_running() {
                let need_scan = {
                    let scan = startup_scan.scan.read();
                    if scan.scanned_at.is_empty() {
                        true
                    } else {
                        utilhelp_core::util::parse_iso_age_hours(&scan.scanned_at)
                            .map(|hours| hours * 60.0 >= settings.scan_interval_minutes as f64)
                            .unwrap_or(true)
                    }
                };
                if need_scan {
                    let _ = startup_scan.scan_system().await;
                }
            }
        }
    });

    tauri::async_runtime::spawn({
        let startup_catalog = service.clone();
        async move {
            let settings = startup_catalog.settings.read().clone();
            if settings.auto_catalog_refresh {
                // Перечитываем каталог (ETag/кэш) и один раз разрешаем
                // новые/изменившиеся/протухшие карточки; свежие снимки не трогаем.
                let _ = startup_catalog.refresh_catalog(false, None).await;
            }
        }
    });

    tauri::async_runtime::spawn({
        let startup_news = service.clone();
        async move {
            let _ = startup_news.fetch_news(false).await;
        }
    });

    tauri::async_runtime::spawn({
        let startup_update = service.clone();
        async move {
            if startup_update.settings.read().auto_check_updates && !startup_update.is_driver_job_running() {
                let _ = startup_update.check_app_update().await;
            }
        }
    });

    // Периодический автоскан во время работы приложения (раз в минуту сверяем настройки).
    tauri::async_runtime::spawn({
        let periodic = service.clone();
        async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let settings = periodic.settings.read().clone();
                if !settings.auto_scan || periodic.is_driver_job_running() {
                    continue;
                }
                let due = {
                    let scan = periodic.scan.read();
                    if scan.scanned_at.is_empty() {
                        true
                    } else {
                        utilhelp_core::util::parse_iso_age_hours(&scan.scanned_at)
                            .map(|hours| hours * 60.0 >= settings.scan_interval_minutes as f64)
                            .unwrap_or(true)
                    }
                };
                if due {
                    let _ = periodic.scan_system().await;
                }
            }
        }
    });

    // Фоновый опрос сервера: проверка карточек раз в 15 минут и полный каталог по TTL.
    tauri::async_runtime::spawn({
        let catalog_periodic = service.clone();
        async move {
            const TICK: Duration = Duration::from_secs(60);
            const POLL_INTERVAL: Duration = Duration::from_secs(15 * 60);
            let mut last_poll = Instant::now();
            let mut last_full = Instant::now();
            let mut pending_changed: Vec<String> = Vec::new();
            loop {
                tokio::time::sleep(TICK).await;
                let settings = catalog_periodic.settings.read().clone();
                if !settings.auto_catalog_refresh {
                    continue;
                }
                if catalog_periodic.is_refreshing() {
                    continue;
                }
                if !pending_changed.is_empty()
                    && catalog_periodic
                        .refresh_catalog(true, Some(pending_changed.clone()))
                        .await
                        .is_ok()
                {
                    pending_changed.clear();
                }
                if last_poll.elapsed() >= POLL_INTERVAL {
                    let changed = catalog_periodic.reload_remote_catalog(true).await;
                    if !changed.is_empty()
                        && catalog_periodic.refresh_catalog(true, Some(changed.clone())).await.is_err()
                    {
                        for id in changed {
                            if !pending_changed.contains(&id) {
                                pending_changed.push(id);
                            }
                        }
                    }
                    last_poll = Instant::now();
                }
                let full_interval = Duration::from_secs((settings.catalog_ttl_hours as u64).max(1) * 3600);
                if last_full.elapsed() >= full_interval
                    && catalog_periodic.refresh_catalog(false, None).await.is_ok() {
                        last_full = Instant::now();
                    }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notified_store_roundtrip() {
        let root = std::env::temp_dir().join(format!("uh-notified-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("notified_updates.json");
        let mut store = NotifiedStore::load(&path);
        assert!(store.notified.is_empty());
        store.notified.insert("program:chrome:130".into(), now_iso());
        store.save(&path);
        let loaded = NotifiedStore::load(&path);
        assert!(loaded.notified.contains_key("program:chrome:130"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn more_updates_label_pluralizes_ru_and_en() {
        assert_eq!(more_updates_label(1, false), "И ещё 1 обновление");
        assert_eq!(more_updates_label(2, false), "И ещё 2 обновления");
        assert_eq!(more_updates_label(5, false), "И ещё 5 обновлений");
        assert_eq!(more_updates_label(21, false), "И ещё 21 обновление");
        assert_eq!(more_updates_label(11, false), "И ещё 11 обновлений");
        assert_eq!(more_updates_label(1, true), "and 1 more update");
        assert_eq!(more_updates_label(3, true), "and 3 more updates");
    }
}
