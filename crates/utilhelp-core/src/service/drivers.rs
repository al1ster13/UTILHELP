use super::*;
use crate::library;

impl AppService {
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
