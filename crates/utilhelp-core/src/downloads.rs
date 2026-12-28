use crate::discovery::cache::build_download_client;
use crate::error::{Result, UtilError};
use crate::events::{AppEvent, DownloadJobView, EventBus};
use crate::library::{self, is_installer_filename, list_library, meta_for_download};
use crate::util::{normalize_sha256, sanitize_filename, unique_path, validate_https_download_url};
use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::{Notify, Semaphore};
use tokio_util::sync::CancellationToken;

const EMIT_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Clone, Debug)]
pub struct DownloadRequest {
    pub item_id: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub url: String,
    pub filename: String,
    pub sha256: Option<String>,
    pub source: Option<String>,
    pub auto_install: bool,
    pub target_dir: PathBuf,
}

impl DownloadRequest {
    pub fn for_item(
        item_id: &str,
        name: &str,
        version: Option<&str>,
        url: &str,
        filename: &str,
        sha256: Option<&str>,
        source: Option<&str>,
        auto_install: bool,
        target_dir: &Path,
    ) -> Self {
        Self {
            item_id: Some(item_id.to_string()),
            name: name.to_string(),
            version: version.map(|s| s.to_string()),
            url: url.to_string(),
            filename: filename.to_string(),
            sha256: sha256.map(|s| s.to_string()),
            source: source.map(|s| s.to_string()),
            auto_install,
            target_dir: target_dir.to_path_buf(),
        }
    }
}

struct Job {
    view: Mutex<DownloadJobView>,
    paused: AtomicBool,
    resume: Notify,
    cancel: CancellationToken,
    started: AtomicBool,
    running: AtomicBool,
    request: DownloadRequest,
    final_path: Mutex<PathBuf>,
    partial_path: Mutex<PathBuf>,
}

/// Метаданные частичной загрузки (sidecar рядом с `.uhpart`) для безопасной докачки.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct PartialMeta {
    url: String,
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    last_modified: Option<String>,
    #[serde(default)]
    total: Option<u64>,
}

fn partial_meta_path(partial: &Path) -> PathBuf {
    let name = partial
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download.uhpart");
    partial.with_file_name(format!("{name}.meta"))
}

fn load_partial_meta(partial: &Path) -> Option<PartialMeta> {
    let text = std::fs::read_to_string(partial_meta_path(partial)).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_partial_meta(partial: &Path, meta: &PartialMeta) {
    if let Ok(json) = serde_json::to_vec(meta) {
        let _ = crate::util::atomic_write(&partial_meta_path(partial), &json);
    }
}

fn remove_partial_files(partial: &Path) {
    let _ = std::fs::remove_file(partial);
    let _ = std::fs::remove_file(partial_meta_path(partial));
}

fn header_text(headers: &reqwest::header::HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Разбирает `Content-Range: bytes <start>-<end>/<total|*>` → (start, total).
fn parse_content_range(header: &str) -> Option<(u64, Option<u64>)> {
    let rest = header.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (start, _end) = range.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let total = match total.trim() {
        "*" => None,
        value => Some(value.parse::<u64>().ok()?),
    };
    Some((start, total))
}

/// Автоустановка разрешена только для установщика с проверенным SHA-256.
fn should_auto_install(request: &DownloadRequest, filename: &str) -> bool {
    request.auto_install && request.sha256.is_some() && is_installer_filename(filename)
}

#[derive(Debug)]
enum JobError {
    Cancelled,
    Failed(String),
}

struct CompletedDownload {
    size: u64,
    actual_sha256: String,
    final_path: PathBuf,
}

/// Менеджер загрузок: очередь через семафор, пауза/докачка, SHA-256, события.
#[derive(Clone)]
pub struct DownloadManager {
    client: reqwest::Client,
    bus: EventBus,
    jobs: Arc<Mutex<HashMap<String, Arc<Job>>>>,
    order: Arc<Mutex<Vec<String>>>,
    semaphore: Arc<Semaphore>,
    permit_state: Arc<Mutex<PermitState>>,
    counter: Arc<AtomicU64>,
}

#[derive(Debug)]
struct PermitState {
    limit: usize,
    /// Число пермитов, которые нужно ещё забрать (если при уменьшении лимита они были заняты).
    debt: usize,
}

/// Пермит семафора, который при освобождении дополнительно списывает накопленный долг.
struct ManagedPermit {
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
    state: Arc<Mutex<PermitState>>,
}

impl Drop for ManagedPermit {
    fn drop(&mut self) {
        if let Some(permit) = self.permit.take() {
            let mut state = self.state.lock();
            if state.debt > 0 {
                // Погашаем долг этим пермитом без возврата его в общий пул (без окна гонки).
                permit.forget();
                state.debt -= 1;
            } else {
                drop(permit);
            }
        }
    }
}

fn drain_permit_debt(semaphore: &Semaphore, state: &Mutex<PermitState>) {
    let mut state = state.lock();
    if state.debt > 0 {
        let removed = semaphore.forget_permits(state.debt);
        state.debt -= removed;
    }
}

impl DownloadManager {
    pub fn new(bus: EventBus, max_concurrent: usize) -> Self {
        let limit = max_concurrent.clamp(1, 4);
        Self {
            client: build_download_client(),
            bus,
            jobs: Arc::new(Mutex::new(HashMap::new())),
            order: Arc::new(Mutex::new(Vec::new())),
            semaphore: Arc::new(Semaphore::new(limit)),
            permit_state: Arc::new(Mutex::new(PermitState { limit, debt: 0 })),
            counter: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Меняет лимит одновременных загрузок на лету (1..=4).
    pub fn set_max_concurrent(&self, max_concurrent: usize) {
        let new_limit = max_concurrent.clamp(1, 4);
        // drain_permit_debt берёт тот же мьютекс — вызываем ДО основной блокировки, иначе дедлок.
        drain_permit_debt(&self.semaphore, &self.permit_state);
        let mut state = self.permit_state.lock();
        if new_limit > state.limit {
            let diff = new_limit - state.limit;
            let cancel_debt = diff.min(state.debt);
            state.debt -= cancel_debt;
            let to_add = diff - cancel_debt;
            if to_add > 0 {
                self.semaphore.add_permits(to_add);
            }
        } else if new_limit < state.limit {
            let diff = state.limit - new_limit;
            let removed = self.semaphore.forget_permits(diff);
            state.debt += diff - removed;
        }
        state.limit = new_limit;
    }

    pub fn list(&self) -> Vec<DownloadJobView> {
        let jobs = self.jobs.lock();
        self.order
            .lock()
            .iter()
            .filter_map(|id| jobs.get(id).map(|j| j.view.lock().clone()))
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<DownloadJobView> {
        self.jobs.lock().get(id).map(|j| j.view.lock().clone())
    }

    /// Активное задание для этого элемента каталога (защита от повторного запуска).
    pub fn active_for_item(&self, item_id: &str) -> Option<DownloadJobView> {
        let jobs = self.jobs.lock();
        for id in self.order.lock().iter() {
            if let Some(job) = jobs.get(id) {
                let view = job.view.lock().clone();
                if view.item_id.as_deref() == Some(item_id)
                    && matches!(view.state.as_str(), "queued" | "downloading" | "paused")
                {
                    return Some(view);
                }
            }
        }
        None
    }

    /// Запустить загрузку. Задание становится в очередь и сразу возвращает представление для UI.
    pub fn start(&self, mut request: DownloadRequest) -> Result<DownloadJobView> {
        validate_https_download_url(&request.url)?;
        // Хеш нормализуем сразу: он же служит разрешением на автоустановку.
        if let Some(raw) = request.sha256.clone() {
            request.sha256 = Some(
                normalize_sha256(&raw)
                    .ok_or_else(|| UtilError::Data("некорректный SHA-256 загрузки".to_string()))?,
            );
        }
        if request.target_dir.as_os_str().is_empty() {
            return Err(UtilError::other("не задан каталог загрузок"));
        }
        std::fs::create_dir_all(&request.target_dir)?;

        let fallback_name = format!("{}-setup.exe", request.item_id.as_deref().unwrap_or("download"));
        let safe_name = sanitize_filename(&request.filename, &fallback_name);
        let id = format!(
            "dl-{}-{}",
            chrono::Utc::now().timestamp_millis(),
            self.counter.fetch_add(1, Ordering::SeqCst)
        );
        // Резервируем пути и добавляем задание под одной блокировкой jobs: два параллельных
        // start с одинаковым именем не выберут один и тот же .uhpart.
        let view = {
            let mut jobs = self.jobs.lock();
            // Частичные файлы активных заданий не должны пересекаться: иначе два одновременных
            // запуска одного имени перезапишут .uhpart и один из них упадёт на rename.
            let active_partials: std::collections::HashSet<PathBuf> = jobs
                .values()
                .filter_map(|job| {
                    let state = job.view.lock().state.clone();
                    if matches!(state.as_str(), "completed" | "error" | "cancelled") {
                        None
                    } else {
                        Some(job.partial_path.lock().clone())
                    }
                })
                .collect();
            let (final_path, final_name, partial_path) =
                choose_job_paths(&request.target_dir, &safe_name, &active_partials);
            let view = DownloadJobView {
                id: id.clone(),
                item_id: request.item_id.clone(),
                name: request.name.clone(),
                version: request.version.clone(),
                filename: final_name,
                state: "queued".to_string(),
                received: 0,
                total: None,
                speed_bps: 0,
                eta_sec: None,
                file_path: None,
                error: None,
                source: request.source.clone(),
            };
            let job = Arc::new(Job {
                view: Mutex::new(view.clone()),
                paused: AtomicBool::new(false),
                resume: Notify::new(),
                cancel: CancellationToken::new(),
                started: AtomicBool::new(false),
                running: AtomicBool::new(false),
                request,
                final_path: Mutex::new(final_path),
                partial_path: Mutex::new(partial_path),
            });
            jobs.insert(id, job);
            self.order.lock().push(view.id.clone());
            view
        };
        self.bus.emit(AppEvent::DownloadState { job: view.clone() });

        let manager = self.clone();
        let job_id = view.id.clone();
        tokio::spawn(async move {
            manager.run_job(job_id).await;
        });
        Ok(view)
    }

    pub fn pause(&self, id: &str) -> Option<DownloadJobView> {
        let job = self.jobs.lock().get(id).cloned()?;
        let view = {
            let mut v = job.view.lock();
            if matches!(v.state.as_str(), "completed" | "error" | "cancelled") {
                return Some(v.clone());
            }
            job.paused.store(true, Ordering::SeqCst);
            v.state = "paused".to_string();
            v.speed_bps = 0;
            v.eta_sec = None;
            v.clone()
        };
        self.bus.emit(AppEvent::DownloadState { job: view.clone() });
        Some(view)
    }

    pub fn resume(&self, id: &str) -> Option<DownloadJobView> {
        let job = self.jobs.lock().get(id).cloned()?;
        let mut restart_failed = false;
        let view = {
            let mut v = job.view.lock();
            if matches!(v.state.as_str(), "completed" | "cancelled") {
                return Some(v.clone());
            }
            job.paused.store(false, Ordering::SeqCst);
            if v.state == "error" {
                // Ошибка (обрыв, неполный файл) — перезапускаем задачу с докачкой по .uhpart.
                // Если старый run_job ещё не сбросил running, новый запуск просто пропустится guard'ом.
                if job.running.load(Ordering::SeqCst) {
                    return Some(v.clone());
                }
                job.started.store(false, Ordering::SeqCst);
                v.state = "queued".to_string();
                v.speed_bps = 0;
                v.eta_sec = None;
                v.error = None;
                restart_failed = true;
            } else {
                v.state = if job.started.load(Ordering::SeqCst) { "downloading".to_string() } else { "queued".to_string() };
            }
            v.clone()
        };
        if restart_failed {
            let manager = self.clone();
            let job_id = id.to_string();
            tokio::spawn(async move {
                manager.run_job(job_id).await;
            });
        } else {
            job.resume.notify_one();
        }
        self.bus.emit(AppEvent::DownloadState { job: view.clone() });
        Some(view)
    }

    pub fn cancel(&self, id: &str) -> Option<DownloadJobView> {
        let job = self.jobs.lock().get(id).cloned()?;
        {
            let v = job.view.lock();
            if matches!(v.state.as_str(), "completed" | "cancelled") {
                return Some(v.clone());
            }
        }
        job.cancel.cancel();
        job.resume.notify_one();
        // Для уже упавшего задания run_job больше не завершится: переводим в cancelled сами.
        let view = {
            let mut v = job.view.lock();
            if v.state == "error" {
                v.state = "cancelled".to_string();
                v.error = None;
                v.speed_bps = 0;
                v.eta_sec = None;
            }
            v.clone()
        };
        self.bus.emit(AppEvent::DownloadState { job: view.clone() });
        Some(view)
    }

    fn job(&self, id: &str) -> Option<Arc<Job>> {
        self.jobs.lock().get(id).cloned()
    }

    fn set_view<F: FnOnce(&mut DownloadJobView)>(&self, job: &Job, event: bool, mutate: F) -> DownloadJobView {
        let view = {
            let mut v = job.view.lock();
            mutate(&mut v);
            v.clone()
        };
        if event {
            self.bus.emit(AppEvent::DownloadState { job: view.clone() });
        }
        view
    }

    async fn run_job(&self, id: String) {
        let Some(job) = self.job(&id) else { return };
        if !job
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            return;
        }
        struct RunningGuard(Arc<Job>);
        impl Drop for RunningGuard {
            fn drop(&mut self) {
                self.0.running.store(false, Ordering::SeqCst);
            }
        }
        let running_guard = RunningGuard(job.clone());
        let cancel = job.cancel.clone();
        let permit = tokio::select! {
            permit = self.semaphore.clone().acquire_owned() => match permit {
                Ok(p) => ManagedPermit {
                    permit: Some(p),
                    state: self.permit_state.clone(),
                },
                Err(_) => return,
            },
            _ = cancel.cancelled() => {
                drop(running_guard);
                self.finish_cancelled(&job);
                return;
            }
        };

        // Если задание поставили на паузу до старта, ждём снятия паузы.
        if !self.wait_if_paused(&job).await {
            drop(permit);
            drop(running_guard);
            self.finish_cancelled(&job);
            return;
        }
        job.started.store(true, Ordering::SeqCst);
        self.set_view(&job, true, |v| {
            if v.state != "paused" {
                v.state = "downloading".to_string();
            }
        });

        let result = self.download_loop(&job).await;
        drop(permit);
        // Освобождаем флаг выполнения до фиксации терминального состояния:
        // finish_* синхронные (без .await), гонки с resume нет.
        drop(running_guard);
        match result {
            Ok(done) => self.finish_success(&job, done).await,
            Err(JobError::Cancelled) => self.finish_cancelled(&job),
            Err(JobError::Failed(message)) => self.finish_error(&job, message),
        }
    }

    async fn wait_if_paused(&self, job: &Job) -> bool {
        loop {
            let notified = job.resume.notified();
            if job.cancel.is_cancelled() {
                return false;
            }
            if !job.paused.load(Ordering::SeqCst) {
                return true;
            }
            tokio::select! {
                _ = notified => {}
                _ = job.cancel.cancelled() => return false,
            }
        }
    }

    async fn download_loop(&self, job: &Job) -> std::result::Result<CompletedDownload, JobError> {
        let request = &job.request;
        let partial = job.partial_path.lock().clone();
        let existing_len = std::fs::metadata(&partial).map(|m| m.len()).unwrap_or(0);
        // Докачка разрешена только при наличии sidecar-метаданных от этого же URL.
        let stored_meta = if existing_len > 0 { load_partial_meta(&partial) } else { None };
        let can_resume = existing_len > 0
            && stored_meta
                .as_ref()
                .map(|meta| meta.url == request.url)
                .unwrap_or(false);

        // До двух попыток: при 416 или несовпадении диапазона/файла начинаем заново без Range.
        let mut attempt = 0;
        let (response, offset, append, total, response_meta) = loop {
            attempt += 1;
            let resume = attempt == 1 && can_resume;
            let mut req = self.client.get(&request.url);
            if resume {
                req = req.header(reqwest::header::RANGE, format!("bytes={existing_len}-"));
                // If-Range заставляет сервер отдать 200 целиком, если файл изменился.
                if let Some(meta) = &stored_meta {
                    if let Some(etag) = &meta.etag {
                        req = req.header(reqwest::header::IF_RANGE, etag);
                    } else if let Some(modified) = &meta.last_modified {
                        req = req.header(reqwest::header::IF_RANGE, modified);
                    }
                }
            }
            let response = req
                .send()
                .await
                .map_err(|e| JobError::Failed(format!("ошибка сети: {e}")))?;
            if validate_https_download_url(response.url().as_str()).is_err() {
                return Err(JobError::Failed(
                    "редирект ведёт на незащищённый HTTP-адрес (разрешён только HTTPS или loopback)".to_string(),
                ));
            }
            let status = response.status();
            if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && resume {
                remove_partial_files(&partial);
                if attempt < 2 {
                    continue;
                }
                return Err(JobError::Failed(format!("сервер вернул HTTP {status}")));
            }
            if !status.is_success() {
                return Err(JobError::Failed(format!("сервер вернул HTTP {status}")));
            }
            let headers = response.headers().clone();
            let final_url = response.url().as_str().to_ascii_lowercase();
            let content_type = header_text(&headers, reqwest::header::CONTENT_TYPE)
                .unwrap_or_default()
                .to_ascii_lowercase();
            // Защита от вендоров, которые вместо установщика отдают веб-страницу
            // (например, AMD перенаправляет на Download-Incomplete.html).
            if is_installer_filename(&request.filename)
                && (content_type.starts_with("text/html") || final_url.contains("download-incomplete"))
            {
                return Err(JobError::Failed(
                    "сервер вернул веб-страницу вместо установщика. Скачайте файл вручную с официального сайта.".to_string(),
                ));
            }
            let etag = header_text(&headers, reqwest::header::ETAG);
            let last_modified = header_text(&headers, reqwest::header::LAST_MODIFIED);

            if status == reqwest::StatusCode::PARTIAL_CONTENT && !resume {
                return Err(JobError::Failed("сервер вернул 206 без запроса диапазона".to_string()));
            }

            if resume && status == reqwest::StatusCode::PARTIAL_CONTENT {
                let Some((range_start, range_total)) = headers
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_content_range)
                else {
                    // 206 без корректного Content-Range: перекачиваем с нуля.
                    remove_partial_files(&partial);
                    if attempt < 2 {
                        continue;
                    }
                    return Err(JobError::Failed("сервер вернул 206 без Content-Range".to_string()));
                };
                let stored_total = stored_meta.as_ref().and_then(|meta| meta.total);
                let total_matches = match (stored_total, range_total) {
                    (Some(old), Some(new)) => old == new,
                    _ => true,
                };
                if range_start != existing_len || !total_matches {
                    // Сервер отдал другой диапазон или другой файл — начинаем заново.
                    remove_partial_files(&partial);
                    if attempt < 2 {
                        continue;
                    }
                    return Err(JobError::Failed("несовпадение диапазона докачки".to_string()));
                }
                let total = range_total
                    .or(stored_total)
                    .or_else(|| response.content_length().map(|len| existing_len + len))
                    .filter(|t| *t > 0);
                let meta = PartialMeta {
                    url: request.url.clone(),
                    etag,
                    last_modified,
                    total,
                };
                break (response, existing_len, true, total, meta);
            }

            // 200 OK: сервер игнорирует Range или файл изменился — пишем с начала.
            let total = response.content_length().filter(|t| *t > 0);
            let meta = PartialMeta {
                url: request.url.clone(),
                etag,
                last_modified,
                total,
            };
            break (response, 0, false, total, meta);
        };

        // Хеш уже скачанной части при докачке.
        let mut hasher = Sha256::new();
        if append && offset > 0 {
            let partial_clone = partial.clone();
            hasher = tokio::task::spawn_blocking(move || -> std::io::Result<Sha256> {
                use std::io::Read;
                let mut file = std::fs::File::open(&partial_clone)?;
                let mut hasher = Sha256::new();
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = file.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                }
                Ok(hasher)
            })
            .await
            .map_err(|e| JobError::Failed(format!("ошибка подготовки докачки: {e}")))?
            .map_err(|e| JobError::Failed(format!("не удалось прочитать частичный файл: {e}")))?;
        }

        let mut file = if append {
            tokio::fs::OpenOptions::new()
                .append(true)
                .open(&partial)
                .await
                .map_err(|e| JobError::Failed(format!("не удалось открыть частичный файл: {e}")))?
        } else {
            tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&partial)
                .await
                .map_err(|e| JobError::Failed(format!("не удалось создать файл: {e}")))?
        };
        // Метаданные сохраняем после открытия файла: ими проверяется следующая докачка.
        save_partial_meta(&partial, &response_meta);

        let mut received = offset;
        self.set_view(job, true, |v| {
            v.received = received;
            v.total = total;
            v.error = None;
        });

        let mut stream = response.bytes_stream();
        let mut last_emit = Instant::now();
        let mut last_received = received;
        let mut speed = 0f64;

        loop {
            let next = tokio::select! {
                chunk = stream.next() => chunk,
                _ = job.cancel.cancelled() => return Err(JobError::Cancelled),
            };
            let Some(chunk) = next else { break };
            let chunk = chunk.map_err(|e| JobError::Failed(format!("обрыв загрузки: {e}")))?;
            if !self.wait_if_paused(job).await {
                return Err(JobError::Cancelled);
            }
            file.write_all(&chunk)
                .await
                .map_err(|e| JobError::Failed(format!("ошибка записи файла: {e}")))?;
            hasher.update(&chunk);
            received += chunk.len() as u64;

            let now = Instant::now();
            let elapsed = now.duration_since(last_emit);
            if elapsed >= EMIT_INTERVAL {
                let dt = elapsed.as_secs_f64().max(0.001);
                let instant_speed = (received.saturating_sub(last_received)) as f64 / dt;
                speed = if speed <= 0.0 { instant_speed } else { speed * 0.65 + instant_speed * 0.35 };
                last_received = received;
                last_emit = now;
                let speed_bps = speed.max(0.0) as u64;
                let eta = total.filter(|t| *t > received).map(|t| ((t - received) as f64 / speed.max(1.0)) as u64);
                let view = {
                    let mut v = job.view.lock();
                    v.received = received;
                    v.total = total;
                    v.speed_bps = speed_bps;
                    v.eta_sec = eta;
                    v.clone()
                };
                self.bus.emit(AppEvent::DownloadProgress { job: view });
            }
        }

        file.flush()
            .await
            .map_err(|e| JobError::Failed(format!("ошибка записи файла: {e}")))?;
        drop(file);

        if let Some(expected_total) = total
            && received != expected_total {
                return Err(JobError::Failed(format!(
                    "загрузка прервана: получено {received} из {expected_total} байт. Нажмите «Продолжить» для докачки."
                )));
            }
        if received == 0 {
            return Err(JobError::Failed("сервер вернул пустой файл".to_string()));
        }

        let actual_sha256 = hex::encode(hasher.finalize());
        if let Some(expected) = &request.sha256
            && !expected.eq_ignore_ascii_case(&actual_sha256) {
                remove_partial_files(&partial);
                return Err(JobError::Failed(
                    "SHA-256 скачанного файла не совпадает с манифестом. Файл удалён, установка отменена.".to_string(),
                ));
            }

        // Отмена, пришедшая на последнем чанке или во время проверки хэша, не должна
        // оставлять файл в библиотеке как успешно скачанный.
        if job.cancel.is_cancelled() {
            remove_partial_files(&partial);
            return Err(JobError::Cancelled);
        }

        // Если за время загрузки имя заняли — подбираем свободное.
        let mut final_path = job.final_path.lock().clone();
        if final_path.exists() {
            let name = final_path.file_name().and_then(|n| n.to_str()).unwrap_or("installer.exe").to_string();
            let dir = final_path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| request.target_dir.clone());
            final_path = unique_path(&dir, &name);
        }
        if final_path.exists() {
            let _ = std::fs::remove_file(&final_path);
        }
        std::fs::rename(&partial, &final_path)
            .map_err(|e| JobError::Failed(format!("не удалось переместить файл в UHDOWNLOAD: {e}")))?;
        let _ = std::fs::remove_file(partial_meta_path(&partial));

        Ok(CompletedDownload { size: received, actual_sha256, final_path })
    }

    async fn finish_success(&self, job: &Job, done: CompletedDownload) {
        let filename = done
            .final_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download")
            .to_string();
        let path_string = done.final_path.to_string_lossy().to_string();

        // Mark of the Web и запись метаданных в downloads.json выполняем ДО публикации
        // состояния "completed", чтобы UI и вызывающие задачи видели уже записанную библиотеку.
        let request = job.request.clone();
        let final_path = done.final_path.clone();
        let actual_sha256 = done.actual_sha256.clone();
        let size = done.size;
        let bus = self.bus.clone();
        let meta_filename = filename.clone();
        let blocking = tokio::task::spawn_blocking(move || {
            mark_of_the_web(&final_path);
            let meta = meta_for_download(
                &meta_filename,
                request.item_id.as_deref(),
                &request.name,
                request.version.as_deref(),
                request.source.as_deref(),
                Some(&actual_sha256),
                size,
            );
            let meta_result = library::record_download(&request.target_dir, &meta);
            let listing = list_library(&request.target_dir);
            (meta_result, listing)
        })
        .await;

        match blocking {
            Ok((meta_result, listing)) => {
                if let Err(err) = meta_result {
                    bus.emit(AppEvent::Toast {
                        level: "warning".to_string(),
                        title: "Библиотека".to_string(),
                        message: format!("Файл скачан, но метаданные не сохранены: {err}"),
                    });
                }
                bus.emit(AppEvent::LibraryChanged { listing });
            }
            Err(err) => {
                bus.emit(AppEvent::Toast {
                    level: "error".to_string(),
                    title: "Библиотека".to_string(),
                    message: format!("Не удалось завершить обработку загрузки: {err}"),
                });
            }
        }

        let view = self.set_view(job, false, |v| {
            v.state = "completed".to_string();
            v.received = done.size;
            v.total = Some(done.size);
            v.speed_bps = 0;
            v.eta_sec = None;
            v.file_path = Some(path_string.clone());
            v.error = None;
            v.filename = filename.clone();
        });
        self.bus.emit(AppEvent::DownloadState { job: view });

        // Автоустановка — только если задание не отменено на момент самого запуска.
        let auto_install = !job.cancel.is_cancelled() && should_auto_install(&job.request, &filename);
        if auto_install {
            let final_path = done.final_path.clone();
            let launch_result = tokio::task::spawn_blocking(move || library::launch_file(&final_path)).await;
            match launch_result {
                Ok(Ok(())) => {}
                Ok(Err(err)) => bus.emit(AppEvent::Toast {
                    level: "error".to_string(),
                    title: "Установка".to_string(),
                    message: format!("Не удалось запустить установщик: {err}"),
                }),
                Err(err) => bus.emit(AppEvent::Toast {
                    level: "error".to_string(),
                    title: "Установка".to_string(),
                    message: format!("Ошибка задачи запуска установщика: {err}"),
                }),
            }
        }
    }

    fn finish_error(&self, job: &Job, message: String) {
        // Если отмену уже нажали (и view переведён в cancelled) — не затираем ошибкой.
        if job.cancel.is_cancelled() {
            self.finish_cancelled(job);
            return;
        }
        let view = self.set_view(job, false, |v| {
            v.state = "error".to_string();
            v.speed_bps = 0;
            v.eta_sec = None;
            v.error = Some(message.clone());
        });
        self.bus.emit(AppEvent::DownloadState { job: view });
    }

    fn finish_cancelled(&self, job: &Job) {
        let partial = job.partial_path.lock().clone();
        remove_partial_files(&partial);
        let view = self.set_view(job, false, |v| {
            v.state = "cancelled".to_string();
            v.speed_bps = 0;
            v.eta_sec = None;
            v.error = None;
        });
        self.bus.emit(AppEvent::DownloadState { job: view });
    }
}

/// Выбрать итоговое имя и .uhpart. Базовое имя переиспользует осиротевший .uhpart
/// (докачка после перезапуска), а при занятом базовом имени или активном .uhpart
/// подбирается следующий свободный индекс.
fn choose_job_paths(dir: &Path, safe_name: &str, active_partials: &std::collections::HashSet<PathBuf>) -> (PathBuf, String, PathBuf) {
    let base = dir.join(safe_name);
    let base_partial = dir.join(format!("{safe_name}.uhpart"));
    if !base.exists() && !active_partials.contains(&base_partial) {
        return (base, safe_name.to_string(), base_partial);
    }
    let path = Path::new(safe_name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    for index in 2..10_000 {
        let name = format!("{stem} ({index}){ext}");
        let candidate = dir.join(&name);
        let partial = dir.join(format!("{name}.uhpart"));
        if !candidate.exists() && !partial.exists() && !active_partials.contains(&partial) {
            return (candidate, name, partial);
        }
    }
    let name = format!("{stem} (new){ext}");
    let candidate = dir.join(&name);
    let partial = dir.join(format!("{name}.uhpart"));
    (candidate, name, partial)
}

/// Mark of the Web (Zone.Identifier, ZoneId=3) — как у браузеров. Ошибки игнорируются.
pub fn mark_of_the_web(path: &Path) {
    let stream = format!("{}:Zone.Identifier", path.display());
    let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

/// Проверка, что файл является частичной загрузкой UTILHELP.
pub fn is_partial_file(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".uhpart")
}

/// Время изменения файла в ISO (для отладки/тестов).
pub fn file_modified_iso(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(chrono::DateTime::<chrono::Local>::from(modified).to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("uh-downloads-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn start_rejects_invalid_urls() {
        let dir = temp_dir("badurl");
        let manager = DownloadManager::new(EventBus::new(), 2);
        let req = DownloadRequest::for_item("x", "X", None, "file:///C:/evil.exe", "evil.exe", None, None, false, &dir);
        assert!(manager.start(req).is_err());
        let req = DownloadRequest::for_item("x", "X", None, "javascript:alert(1)", "evil.exe", None, None, false, &dir);
        assert!(manager.start(req).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn auto_install_requires_verified_sha256() {
        let dir = Path::new("C:\\Downloads");
        let with_hash = DownloadRequest::for_item(
            "app", "App", None, "https://example.com/a.exe", "a.exe", Some(&"a".repeat(64)), None, true, dir,
        );
        assert!(should_auto_install(&with_hash, "a.exe"));
        let no_hash = DownloadRequest::for_item(
            "app", "App", None, "https://example.com/a.exe", "a.exe", None, None, true, dir,
        );
        assert!(!should_auto_install(&no_hash, "a.exe"), "без SHA-256 автоустановка запрещена");
        let disabled = DownloadRequest::for_item(
            "app", "App", None, "https://example.com/a.exe", "a.exe", Some(&"a".repeat(64)), None, false, dir,
        );
        assert!(!should_auto_install(&disabled, "a.exe"));
        assert!(!should_auto_install(&with_hash, "readme.txt"));
    }

    #[test]
    fn start_rejects_invalid_sha256() {
        let dir = temp_dir("badsha");
        let manager = DownloadManager::new(EventBus::new(), 2);
        let req = DownloadRequest::for_item(
            "x", "X", None, "https://example.com/a.exe", "a.exe", Some("not-a-hash"), None, false, &dir,
        );
        assert!(manager.start(req).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn rejects_html_page_instead_of_installer() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let body = "<!DOCTYPE html><html><body>Download Incomplete</body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let dir = temp_dir("html-installer");
        let manager = DownloadManager::new(EventBus::new(), 2);
        let url = format!("http://127.0.0.1:{port}/amd-software-adrenalin.exe");
        let req = DownloadRequest::for_item(
            "amd-adrenalin",
            "AMD Software",
            Some("26.12.1"),
            &url,
            "amd-software-adrenalin.exe",
            None,
            Some("html"),
            false,
            &dir,
        );
        let job = manager.start(req).unwrap();
        let done = wait_job(&manager, &job.id, &["completed", "error"], 5000).await;
        assert_eq!(done.state, "error");
        assert!(done.error.unwrap_or_default().contains("веб-страницу"));
        assert!(!dir.join("amd-software-adrenalin.exe").exists(), "HTML-страница не должна сохраняться как установщик");
        assert!(!dir.join("amd-software-adrenalin.exe.uhpart").exists());
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn partial_file_detection() {
        assert!(is_partial_file("ChromeSetup.exe.uhpart"));
        assert!(!is_partial_file("ChromeSetup.exe"));
    }

    #[test]
    fn job_paths_avoid_active_partials_but_resume_orphans() {
        let dir = temp_dir("paths");
        let active = std::collections::HashSet::new();
        // Осиротевший .uhpart переиспользуется для докачки.
        std::fs::write(dir.join("a.exe.uhpart"), b"part").unwrap();
        let (path, name, partial) = choose_job_paths(&dir, "a.exe", &active);
        assert_eq!(name, "a.exe");
        assert_eq!(path, dir.join("a.exe"));
        assert_eq!(partial, dir.join("a.exe.uhpart"));
        // Если .uhpart занят активным заданием — берём следующий индекс, не трогая чужой файл.
        let mut busy = std::collections::HashSet::new();
        busy.insert(dir.join("a.exe.uhpart"));
        let (path2, name2, partial2) = choose_job_paths(&dir, "a.exe", &busy);
        assert_eq!(name2, "a (2).exe");
        assert_eq!(path2, dir.join("a (2).exe"));
        assert_eq!(partial2, dir.join("a (2).exe.uhpart"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn manager_list_keeps_order() {
        let manager = DownloadManager::new(EventBus::new(), 2);
        assert!(manager.list().is_empty());
        assert!(manager.pause("missing").is_none());
        assert!(manager.resume("missing").is_none());
        assert!(manager.cancel("missing").is_none());
    }

    #[test]
    fn set_max_concurrent_adjusts_slots() {
        let manager = DownloadManager::new(EventBus::new(), 2);
        assert_eq!(manager.semaphore.available_permits(), 2);
        manager.set_max_concurrent(4);
        assert_eq!(manager.semaphore.available_permits(), 4);
        manager.set_max_concurrent(1);
        assert_eq!(manager.semaphore.available_permits(), 1);
        // Ограничения диапазона 1..=4.
        manager.set_max_concurrent(99);
        assert_eq!(manager.semaphore.available_permits(), 4);
        manager.set_max_concurrent(0);
        assert_eq!(manager.semaphore.available_permits(), 1);
    }

    #[tokio::test]
    async fn set_max_concurrent_decrease_while_slots_busy_applies_after_release() {
        let manager = DownloadManager::new(EventBus::new(), 2);
        let p1 = manager.semaphore.clone().acquire_owned().await.unwrap();
        let p2 = manager.semaphore.clone().acquire_owned().await.unwrap();
        manager.set_max_concurrent(1);
        // Занятые пермиты освобождаются обычным путём, но один из них списывается в долг.
        let managed = ManagedPermit {
            permit: Some(p2),
            state: manager.permit_state.clone(),
        };
        drop(managed);
        drop(p1);
        assert_eq!(manager.semaphore.available_permits(), 1);
        // Повышение обратно до 2 возвращает слот.
        manager.set_max_concurrent(2);
        assert_eq!(manager.semaphore.available_permits(), 2);
    }

    #[test]
    fn start_rejects_plain_http_for_remote_hosts() {
        let dir = temp_dir("plain-http");
        let manager = DownloadManager::new(EventBus::new(), 2);
        let req = DownloadRequest::for_item(
            "x", "X", None, "http://example.com/a.exe", "a.exe", None, None, false, &dir,
        );
        assert!(manager.start(req).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    // ===== Интеграционные тесты с локальным HTTP-сервером =====

    async fn spawn_payload_server(payload: Vec<u8>, honor_range: bool) -> (u16, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let payload = payload.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 1024];
                    loop {
                        let Ok(n) = socket.read(&mut tmp).await else { return };
                        if n == 0 { return; }
                        buf.extend_from_slice(&tmp[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") { break; }
                    }
                    let text = String::from_utf8_lossy(&buf).to_ascii_lowercase();
                    let start = if honor_range {
                        text.lines().find_map(|line| {
                            let value = line.strip_prefix("range:")?.trim();
                            let value = value.strip_prefix("bytes=")?;
                            value.split('-').next()?.parse::<usize>().ok()
                        }).unwrap_or(0).min(payload.len())
                    } else { 0 };
                    let partial = honor_range && start > 0;
                    let status = if partial { "206 Partial Content" } else { "200 OK" };
                    let mut headers = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n",
                        payload.len() - start
                    );
                    if partial {
                        headers.push_str(&format!("Content-Range: bytes {}-{}/{}\r\n", start, payload.len() - 1, payload.len()));
                    }
                    headers.push_str("\r\n");
                    if socket.write_all(headers.as_bytes()).await.is_err() { return; }
                    for chunk in payload[start..].chunks(16 * 1024) {
                        if socket.write_all(chunk).await.is_err() { return; }
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    let _ = socket.shutdown().await;
                });
            }
        });
        (port, handle)
    }

    async fn wait_job(manager: &DownloadManager, id: &str, want: &[&str], timeout_ms: u64) -> DownloadJobView {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            if let Some(job) = manager.get(id)
                && want.contains(&job.state.as_str()) {
                    return job;
                }
            if Instant::now() >= deadline {
                panic!("job {id} did not reach {want:?}; last = {:?}", manager.get(id));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    fn payload(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[tokio::test]
    async fn resumes_existing_partial_with_range_and_verifies_sha() {
        let dir = temp_dir("resume");
        let data = payload(300_000);
        let hash = crate::util::hex_sha256(&data);
        let partial = dir.join("AppSetup.exe.uhpart");
        std::fs::write(&partial, &data[..120_000]).unwrap();
        let (port, server) = spawn_payload_server(data.clone(), true).await;
        let url = format!("http://127.0.0.1:{port}/AppSetup.exe");
        save_partial_meta(&partial, &PartialMeta {
            url: url.clone(),
            etag: None,
            last_modified: None,
            total: Some(data.len() as u64),
        });
        let manager = DownloadManager::new(EventBus::new(), 2);
        let req = DownloadRequest::for_item(
            "app", "App", Some("1.0"), &url, "AppSetup.exe", Some(&hash), Some("test"), false, &dir,
        );
        let job = manager.start(req).unwrap();
        let done = wait_job(&manager, &job.id, &["completed", "error"], 8000).await;
        assert_eq!(done.state, "completed", "error: {:?}", done.error);
        assert_eq!(done.received, data.len() as u64);
        assert_eq!(std::fs::read(dir.join("AppSetup.exe")).unwrap(), data);
        assert!(!partial.exists());
        assert!(!partial_meta_path(&partial).exists(), "sidecar-метаданные должны удаляться после успеха");
        let meta = library::load_metadata(&dir);
        let entry = meta.get("appsetup.exe").unwrap();
        assert_eq!(entry.sha256.as_deref(), Some(hash.as_str()));
        assert_eq!(entry.version.as_deref(), Some("1.0"));
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn restarts_when_server_ignores_range() {
        let dir = temp_dir("norange");
        let data = payload(150_000);
        let hash = crate::util::hex_sha256(&data);
        // Осиротевший .uhpart с мусором: сервер не поддерживает Range и отдаёт файл целиком.
        std::fs::write(dir.join("Tool.bin.uhpart"), b"garbage-prefix").unwrap();
        let (port, server) = spawn_payload_server(data.clone(), false).await;
        let manager = DownloadManager::new(EventBus::new(), 2);
        let req = DownloadRequest::for_item(
            "tool", "Tool", None, &format!("http://127.0.0.1:{port}/Tool.bin"), "Tool.bin", Some(&hash), None, false, &dir,
        );
        let job = manager.start(req).unwrap();
        let done = wait_job(&manager, &job.id, &["completed", "error"], 8000).await;
        assert_eq!(done.state, "completed", "error: {:?}", done.error);
        assert_eq!(std::fs::read(dir.join("Tool.bin")).unwrap(), data);
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }

    async fn spawn_conditional_etag_server(payload: Vec<u8>, etag: &'static str) -> (u16, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let payload = payload.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 1024];
                    loop {
                        let Ok(n) = socket.read(&mut tmp).await else { return };
                        if n == 0 { return; }
                        buf.extend_from_slice(&tmp[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") { break; }
                    }
                    let text = String::from_utf8_lossy(&buf).to_ascii_lowercase();
                    let range_start = text.lines().find_map(|line| {
                        let value = line.strip_prefix("range:")?.trim();
                        let value = value.strip_prefix("bytes=")?;
                        value.split('-').next()?.parse::<usize>().ok()
                    });
                    let if_range = text.lines().find_map(|line| line.strip_prefix("if-range:")).map(str::trim);
                    let range_allowed = range_start.is_some() && if_range.map(|v| v == etag).unwrap_or(true);
                    let start = if range_allowed { range_start.unwrap_or(0).min(payload.len()) } else { 0 };
                    let partial = range_allowed && start > 0;
                    let status = if partial { "206 Partial Content" } else { "200 OK" };
                    let mut headers = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nETag: {etag}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n",
                        payload.len() - start
                    );
                    if partial {
                        headers.push_str(&format!("Content-Range: bytes {}-{}/{}\r\n", start, payload.len() - 1, payload.len()));
                    }
                    headers.push_str("\r\n");
                    if socket.write_all(headers.as_bytes()).await.is_err() { return; }
                    let _ = socket.write_all(&payload[start..]).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (port, handle)
    }

    /// Первая попытка отдаёт только половину файла и обрывает соединение; вторая — докачивает по Range.
    async fn spawn_truncating_then_range_server(payload: Vec<u8>) -> (u16, tokio::task::JoinHandle<()>) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let payload = payload.clone();
                let calls = calls.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 1024];
                    loop {
                        let Ok(n) = socket.read(&mut tmp).await else { return };
                        if n == 0 { return; }
                        buf.extend_from_slice(&tmp[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") { break; }
                    }
                    let text = String::from_utf8_lossy(&buf).to_ascii_lowercase();
                    if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        let headers = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nETag: \"v1\"\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            payload.len()
                        );
                        let _ = socket.write_all(headers.as_bytes()).await;
                        let _ = socket.write_all(&payload[..payload.len() / 2]).await;
                        let _ = socket.shutdown().await;
                        return;
                    }
                    let start = text.lines().find_map(|line| {
                        let value = line.strip_prefix("range:")?.trim();
                        let value = value.strip_prefix("bytes=")?;
                        value.split('-').next()?.parse::<usize>().ok()
                    }).unwrap_or(0).min(payload.len());
                    let partial = start > 0;
                    let status = if partial { "206 Partial Content" } else { "200 OK" };
                    let mut headers = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nETag: \"v1\"\r\nAccept-Ranges: bytes\r\nConnection: close\r\n",
                        payload.len() - start
                    );
                    if partial {
                        headers.push_str(&format!("Content-Range: bytes {}-{}/{}\r\n", start, payload.len() - 1, payload.len()));
                    }
                    headers.push_str("\r\n");
                    let _ = socket.write_all(headers.as_bytes()).await;
                    let _ = socket.write_all(&payload[start..]).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (port, handle)
    }

    #[tokio::test]
    async fn resume_restarts_when_etag_changed() {
        let dir = temp_dir("etag");
        let new_data = payload(120_000);
        let hash = crate::util::hex_sha256(&new_data);
        let partial = dir.join("AppSetup.exe.uhpart");
        std::fs::write(&partial, b"stale-prefix-from-old-version").unwrap();
        let (port, server) = spawn_conditional_etag_server(new_data.clone(), "\"new\"").await;
        let url = format!("http://127.0.0.1:{port}/AppSetup.exe");
        save_partial_meta(&partial, &PartialMeta {
            url: url.clone(),
            etag: Some("\"old\"".into()),
            last_modified: None,
            total: Some(999_999),
        });
        let manager = DownloadManager::new(EventBus::new(), 2);
        let req = DownloadRequest::for_item(
            "app", "App", None, &url, "AppSetup.exe", Some(&hash), None, false, &dir,
        );
        let job = manager.start(req).unwrap();
        let done = wait_job(&manager, &job.id, &["completed", "error"], 8000).await;
        assert_eq!(done.state, "completed", "error: {:?}", done.error);
        assert_eq!(std::fs::read(dir.join("AppSetup.exe")).unwrap(), new_data);
        assert!(!partial.exists());
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn orphan_partial_without_matching_meta_is_not_appended() {
        let dir = temp_dir("nometa");
        let data = payload(90_000);
        let hash = crate::util::hex_sha256(&data);
        let partial = dir.join("Tool.bin.uhpart");
        std::fs::write(&partial, b"foreign-garbage").unwrap();
        let (port, server) = spawn_payload_server(data.clone(), true).await;
        let url = format!("http://127.0.0.1:{port}/Tool.bin");
        // Метаданные от другого URL: Range не отправляется, загрузка начинается заново.
        save_partial_meta(&partial, &PartialMeta {
            url: "https://other.example/Tool.bin".into(),
            etag: Some("\"other\"".into()),
            last_modified: None,
            total: None,
        });
        let manager = DownloadManager::new(EventBus::new(), 2);
        let req = DownloadRequest::for_item("tool", "Tool", None, &url, "Tool.bin", Some(&hash), None, false, &dir);
        let job = manager.start(req).unwrap();
        let done = wait_job(&manager, &job.id, &["completed", "error"], 8000).await;
        assert_eq!(done.state, "completed", "error: {:?}", done.error);
        assert_eq!(std::fs::read(dir.join("Tool.bin")).unwrap(), data);
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn resume_from_error_continues_partial_download() {
        let dir = temp_dir("resume-error");
        let data = payload(200_000);
        let hash = crate::util::hex_sha256(&data);
        let (port, server) = spawn_truncating_then_range_server(data.clone()).await;
        let manager = DownloadManager::new(EventBus::new(), 2);
        let req = DownloadRequest::for_item(
            "app", "App", None, &format!("http://127.0.0.1:{port}/App.exe"), "App.exe", Some(&hash), None, false, &dir,
        );
        let job = manager.start(req).unwrap();
        let failed = wait_job(&manager, &job.id, &["error", "completed"], 8000).await;
        assert_eq!(failed.state, "error", "первая попытка должна оборваться: {:?}", failed);
        let partial = dir.join("App.exe.uhpart");
        assert!(partial.exists(), "частичный файл должен остаться для докачки");
        let resumed = manager.resume(&job.id).expect("задание существует");
        assert_eq!(resumed.state, "queued");
        let done = wait_job(&manager, &job.id, &["completed", "error"], 8000).await;
        assert_eq!(done.state, "completed", "error: {:?}", done.error);
        assert_eq!(std::fs::read(dir.join("App.exe")).unwrap(), data);
        assert!(!partial.exists());
        assert!(!partial_meta_path(&partial).exists());
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_start_reserves_unique_paths() {
        let dir = temp_dir("reserve");
        let manager = DownloadManager::new(EventBus::new(), 4);
        let req = DownloadRequest::for_item(
            "same", "Same", None, "http://127.0.0.1:1/File.exe", "File.exe", None, None, false, &dir,
        );
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let handle = tokio::runtime::Handle::current();
        let mut threads = Vec::new();
        for _ in 0..8 {
            let manager = manager.clone();
            let req = req.clone();
            let barrier = barrier.clone();
            let handle = handle.clone();
            threads.push(std::thread::spawn(move || {
                barrier.wait();
                let _enter = handle.enter();
                let job = manager.start(req).unwrap();
                (job.id, job.filename)
            }));
        }
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for thread in threads {
            let (id, filename) = thread.join().unwrap();
            assert!(ids.insert(id));
            assert!(names.insert(filename), "имена загрузок должны быть уникальны");
        }
        assert_eq!(names.len(), 8);
        for job in manager.list() {
            manager.cancel(&job.id);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn sha_mismatch_fails_and_removes_file() {
        let dir = temp_dir("badhash");
        let data = payload(60_000);
        let (port, server) = spawn_payload_server(data, false).await;
        let manager = DownloadManager::new(EventBus::new(), 2);
        let wrong = "0".repeat(64);
        let req = DownloadRequest::for_item(
            "bad", "Bad", None, &format!("http://127.0.0.1:{port}/Bad.exe"), "Bad.exe", Some(&wrong), None, false, &dir,
        );
        let job = manager.start(req).unwrap();
        let done = wait_job(&manager, &job.id, &["completed", "error"], 8000).await;
        assert_eq!(done.state, "error");
        assert!(done.error.as_deref().unwrap_or("").contains("SHA-256"));
        assert!(!dir.join("Bad.exe").exists());
        assert!(!dir.join("Bad.exe.uhpart").exists());
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn pause_and_resume_queued_job_keeps_it_waiting() {
        let dir = temp_dir("pause");
        let data = payload(80_000);
        let (port, server) = spawn_payload_server(data.clone(), true).await;
        // Один слот: первое задание занимает его, второе стоит в очереди.
        let manager = DownloadManager::new(EventBus::new(), 1);
        let url = format!("http://127.0.0.1:{port}/File.exe");
        let job1 = manager.start(DownloadRequest::for_item("one", "One", None, &url, "One.exe", None, None, false, &dir)).unwrap();
        let job2 = manager.start(DownloadRequest::for_item("two", "Two", None, &url, "Two.exe", None, None, false, &dir)).unwrap();
        let paused = manager.pause(&job2.id).unwrap();
        assert_eq!(paused.state, "paused");
        // Отменяем первое, чтобы второе получило слот, но осталось на паузе.
        manager.cancel(&job1.id);
        wait_job(&manager, &job1.id, &["cancelled"], 5000).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(manager.get(&job2.id).unwrap().state, "paused");
        manager.resume(&job2.id);
        let done = wait_job(&manager, &job2.id, &["completed", "error"], 8000).await;
        assert_eq!(done.state, "completed", "error: {:?}", done.error);
        assert_eq!(std::fs::read(dir.join("Two.exe")).unwrap(), data);
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }
}
