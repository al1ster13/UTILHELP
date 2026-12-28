//! Auto-Discovery: находит актуальные релизы и прямые ссылки по описанию источника.
//! Сеть → свежий кэш → следующие источники (протухший кэш — кандидат) → снимок → fallback каталога.

pub mod cache;
pub mod direct;
pub mod github;
pub mod html;
pub mod json_api;
pub mod scoop;
pub mod winget;

use crate::error::UtilError;
use crate::model::{CatalogItem, FallbackRelease, ResolvedRelease, SourceSpec};
use crate::util::{now_iso, parse_iso_age_hours, sanitize_filename, validate_https_download_url};
use cache::{build_client, CachedText, HttpCache};
use futures_util::stream::{self, StreamExt};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ResolveOutcome {
    pub release: Option<ResolvedRelease>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct Discovery {
    pub(crate) client: reqwest::Client,
    pub(crate) cache: HttpCache,
    pub(crate) ttl_hours: f64,
    pub(crate) resolved_file: PathBuf,
    snapshot: Arc<Mutex<HashMap<String, ResolvedRelease>>>,
    /// Сигнал фоновому писателю снимка (ёмкость 1: несколько изменений схлопываются в одну запись).
    snapshot_tx: Option<SyncSender<()>>,
}

impl Discovery {
    pub fn new(cache_dir: PathBuf, resolved_file: PathBuf, ttl_hours: f64) -> Self {
        let ttl = ttl_hours.clamp(1.0, 168.0);
        let snapshot = Arc::new(Mutex::new(load_snapshot(&resolved_file)));
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        let writer_snapshot = Arc::clone(&snapshot);
        let writer_path = resolved_file.clone();
        let snapshot_tx = match std::thread::Builder::new()
            .name("utilhelp-snapshot-writer".into())
            .spawn(move || snapshot_writer_loop(rx, writer_snapshot, writer_path))
        {
            Ok(_) => Some(tx),
            Err(_) => None,
        };
        Self {
            client: build_client(),
            cache: HttpCache::new(cache_dir.join("http"), ttl),
            ttl_hours: ttl,
            resolved_file,
            snapshot,
            snapshot_tx,
        }
    }

    /// Меняет TTL без пересоздания Discovery: снимок и фоновый писатель остаются теми же.
    pub fn set_ttl_hours(&mut self, ttl_hours: f64) {
        let ttl = ttl_hours.clamp(1.0, 168.0);
        self.ttl_hours = ttl;
        self.cache.set_ttl_hours(ttl);
    }

    pub fn snapshot_for(&self, item_id: &str) -> Option<ResolvedRelease> {
        self.snapshot.lock().get(item_id).cloned()
    }

    pub fn all_snapshots(&self) -> HashMap<String, ResolvedRelease> {
        self.snapshot.lock().clone()
    }

    fn remember(&self, release: &ResolvedRelease) {
        // Под блокировкой только обновляем карту в памяти. Запись на диск — отложенная,
        // в фоновом потоке, вне блокировки и с дебаунсом (см. snapshot_writer_loop).
        self.snapshot
            .lock()
            .insert(release.item_id.clone(), release.clone());
        if let Some(tx) = &self.snapshot_tx {
            let _ = tx.try_send(());
        } else {
            // Фолбэк, если фоновый поток не создался: пишем сразу, но уже вне блокировки.
            write_snapshot_file(&self.snapshot, &self.resolved_file);
        }
    }

    /// Разрешить один элемент. `force = false` использует свежий снимок resolved.json.
    pub async fn resolve(&self, item: &CatalogItem, force: bool) -> ResolveOutcome {
        if !force
            && let Some(entry) = self.snapshot.lock().get(&item.id).cloned() {
                // Протухшие и резервные (fallback) ссылки не считаем свежими:
                // иначе одна сетевая ошибка закрепляла бы старую ссылку на весь TTL.
                if !entry.stale
                    && entry.source != "fallback"
                    && validate_https_download_url(&entry.url).is_ok()
                    && parse_iso_age_hours(&entry.resolved_at).map(|age| age < self.ttl_hours).unwrap_or(false)
                {
                    return ResolveOutcome { release: Some(entry), error: None };
                }
            }

        let mut errors: Vec<String> = Vec::new();
        // Протухший кэш источника не прерывает перебор: сохраняем его как запасной вариант
        // и продолжаем искать свежий ответ в следующих источниках.
        let mut stale_candidate: Option<ResolvedRelease> = None;
        for (index, source) in item.sources.iter().enumerate() {
            let result = match source {
                SourceSpec::Github { repo, asset, tag, prerelease } => {
                    github::resolve(self, item, repo, asset, tag.as_deref(), *prerelease, index, force).await
                }
                SourceSpec::Winget { id, arch, installer_type } => {
                    winget::resolve(self, item, id, arch, installer_type.as_deref(), index, force).await
                }
                SourceSpec::Scoop { bucket, manifest, arch, installer } => {
                    scoop::resolve(self, item, bucket, manifest, arch, installer.as_deref(), index, force).await
                }
                SourceSpec::JsonApi { url, version_path, url_path, sha256_path, filename_path } => {
                    json_api::resolve(
                        self,
                        item,
                        url,
                        version_path,
                        url_path,
                        sha256_path.as_deref(),
                        filename_path.as_deref(),
                        index,
                        force,
                    )
                    .await
                }
                SourceSpec::Html { url, regex, version_group, url_group, filename } => {
                    html::resolve(self, item, url, regex, *version_group, *url_group, filename.as_deref(), index, force).await
                }
                SourceSpec::HttpLatest { url, filename, version_regex } => {
                    direct::resolve_http_latest(self, item, url, filename.as_deref(), version_regex.as_deref(), index, force).await
                }
                SourceSpec::Static { url, version, filename, sha256 } => {
                    direct::resolve_static(item, url, version.as_deref(), filename.as_deref(), sha256.as_deref())
                }
            };

            match result {
                Ok(mut release) => {
                    release.item_id = item.id.clone();
                    release.resolved_at = now_iso();
                    if validate_https_download_url(&release.url).is_err() {
                        errors.push(format!("источник {} вернул недопустимый URL", release.source));
                        continue;
                    }
                    if release.stale {
                        if stale_candidate.is_none() {
                            stale_candidate = Some(release);
                        }
                        continue;
                    }
                    self.remember(&release);
                    return ResolveOutcome { release: Some(release), error: None };
                }
                Err(err) => errors.push(err.to_string()),
            }
        }

        // Свежих источников нет: отдаём протухший кэш источника, затем последний снимок.
        if let Some(release) = stale_candidate {
            self.remember(&release);
            return ResolveOutcome {
                release: Some(release),
                error: Some("сеть недоступна: использован сохранённый кэш".to_string()),
            };
        }

        // Последний успешный снимок, даже протухший.
        if let Some(mut entry) = self.snapshot.lock().get(&item.id).cloned()
            && validate_https_download_url(&entry.url).is_ok() {
                entry.stale = true;
                return ResolveOutcome {
                    release: Some(entry),
                    error: Some(format!("использован старый кэш: {}", errors.join("; "))),
                };
            }

        // Fallback из каталога.
        if let Some(fallback) = &item.fallback {
            match fallback_release(item, fallback) {
                Ok(release) => {
                    self.remember(&release);
                    return ResolveOutcome { release: Some(release), error: None };
                }
                Err(err) => errors.push(format!("fallback: {err}")),
            }
        }

        let message = if errors.is_empty() {
            "нет источников и fallback не сработал".to_string()
        } else {
            errors.join("; ")
        };
        ResolveOutcome { release: None, error: Some(message) }
    }

    /// Параллельный резолв (не более `concurrency` одновременно).
    pub async fn resolve_all(&self, items: Vec<CatalogItem>, force: bool, concurrency: usize) -> Vec<(String, ResolveOutcome)> {
        let limit = concurrency.clamp(1, 12);
        let this = self.clone();
        let mut stream = stream::iter(items.into_iter().map(move |item| {
            let this = this.clone();
            async move {
                let id = item.id.clone();
                let outcome = this.resolve(&item, force).await;
                (id, outcome)
            }
        }))
        .buffer_unordered(limit);
        let mut results = Vec::new();
        while let Some(pair) = stream.next().await {
            results.push(pair);
        }
        results
    }
}

pub(crate) fn fallback_release(item: &CatalogItem, fallback: &FallbackRelease) -> Result<ResolvedRelease, UtilError> {
    validate_https_download_url(&fallback.url)?;
    let default_name = format!("{}-setup.exe", item.id);
    let filename = fallback
        .filename
        .clone()
        .or_else(|| filename_from_url(&fallback.url))
        .unwrap_or(default_name);
    Ok(ResolvedRelease {
        item_id: item.id.clone(),
        version: fallback.version.clone(),
        url: fallback.url.clone(),
        filename: Some(sanitize_filename(&filename, "installer.exe")),
        size: None,
        sha256: fallback.sha256.as_deref().and_then(crate::util::normalize_sha256),
        source: "fallback".to_string(),
        resolved_at: now_iso(),
        stale: false,
        note: Some("резервная ссылка из каталога".to_string()),
    })
}

pub(crate) fn make_release(
    item: &CatalogItem,
    source: &str,
    version: Option<String>,
    url: String,
    filename: Option<String>,
    size: Option<u64>,
    sha256: Option<String>,
    stale: bool,
    note: Option<String>,
) -> Result<ResolvedRelease, UtilError> {
    validate_https_download_url(&url)?;
    let fallback_name = format!("{}-setup.exe", item.id);
    let name = filename
        .filter(|s| !s.trim().is_empty())
        .or_else(|| filename_from_url(&url))
        .unwrap_or(fallback_name);
    Ok(ResolvedRelease {
        item_id: item.id.clone(),
        version: version.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()),
        url,
        filename: Some(sanitize_filename(&name, "installer.exe")),
        size,
        sha256: sha256.as_deref().and_then(crate::util::normalize_sha256),
        source: source.to_string(),
        resolved_at: now_iso(),
        stale,
        note,
    })
}

/// Имя файла из URL без query/fragment; percent-decoding.
pub fn filename_from_url(raw: &str) -> Option<String> {
    let parsed = url::Url::parse(raw).ok()?;
    let segment = parsed.path_segments()?.next_back()?;
    if segment.is_empty() {
        return None;
    }
    let decoded = percent_encoding::percent_decode_str(segment).decode_utf8_lossy().to_string();
    Some(decoded)
}

/// Полезный ключ для кэша: id элемента + индекс + тип источника.
pub(crate) fn source_key(item: &CatalogItem, index: usize, extra: &str) -> String {
    format!("{}:{}:{}:{}", item.id, index, extra, item.sources.get(index).map(|s| format!("{s:?}")).unwrap_or_default())
}

/// Хелпер: текст из кэша с проверкой на пустоту.
pub(crate) async fn get_cached(discovery: &Discovery, key: &str, url: &str, force: bool) -> Result<CachedText, UtilError> {
    let text = discovery.cache.get_text(&discovery.client, key, url, force).await?;
    if text.body.trim().is_empty() {
        return Err(UtilError::Data(format!("пустой ответ от {url}")));
    }
    Ok(text)
}

/// Фоновый писатель снимка `resolved.json`: копит изменения (дебаунс) и пишет файл вне блокировки.
fn snapshot_writer_loop(
    rx: mpsc::Receiver<()>,
    snapshot: Arc<Mutex<HashMap<String, ResolvedRelease>>>,
    path: PathBuf,
) {
    const DEBOUNCE: Duration = Duration::from_millis(250);
    // Максимальная задержка записи при непрерывном потоке изменений.
    const MAX_DELAY: Duration = Duration::from_secs(1);
    loop {
        if rx.recv().is_err() {
            break;
        }
        let deadline = Instant::now() + MAX_DELAY;
        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let wait = DEBOUNCE.min(deadline - now);
            match rx.recv_timeout(wait) {
                Ok(()) => continue,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    // Все Discovery уничтожены: перед выходом сохраняем последнее состояние.
                    write_snapshot_file(&snapshot, &path);
                    return;
                }
            }
        }
        write_snapshot_file(&snapshot, &path);
    }
}

/// Копирует карту под короткой блокировкой, сериализует и пишет атомарно уже без неё.
fn write_snapshot_file(snapshot: &Mutex<HashMap<String, ResolvedRelease>>, path: &std::path::Path) {
    let copy = snapshot.lock().clone();
    if let Ok(json) = serde_json::to_vec_pretty(&copy) {
        let _ = crate::util::atomic_write(path, &json);
    }
}

fn load_snapshot(path: &std::path::Path) -> HashMap<String, ResolvedRelease> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<HashMap<String, ResolvedRelease>>(&text).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::model::SourceSpec;
    use crate::paths::AppPaths;

    fn test_item(sources: Vec<SourceSpec>, fallback: Option<FallbackRelease>) -> CatalogItem {
        CatalogItem {
            id: "test-item".into(),
            kind: crate::model::ItemKind::Program,
            name: crate::model::LocalizedText::new("Test", "Test"),
            category: "system".into(),
            tags: vec![],
            publisher: None,
            homepage: None,
            description: crate::model::LocalizedText::new("Тест", "Test"),
            summary: None,
            license: None,
            icon: None,
            match_rules: Default::default(),
            sources,
            fallback,
            recommended_for: vec![],
            featured: false,
            keywords: vec![],
            hidden: false,
            updated_at: None,
        }
    }

    #[test]
    fn filename_is_extracted_from_url() {
        assert_eq!(filename_from_url("https://example.com/a/My%20App.exe?x=1").as_deref(), Some("My App.exe"));
        assert_eq!(filename_from_url("https://example.com/").as_deref(), None);
    }

    #[test]
    fn fallback_builds_safe_release() {
        let item = test_item(
            vec![],
            Some(FallbackRelease {
                url: "https://example.com/files/App%20Setup.exe".into(),
                version: Some("1.2.3".into()),
                filename: None,
                sha256: Some("A".repeat(64)),
            }),
        );
        let release = fallback_release(&item, item.fallback.as_ref().unwrap()).unwrap();
        assert_eq!(release.source, "fallback");
        assert_eq!(release.version.as_deref(), Some("1.2.3"));
        assert_eq!(release.filename.as_deref(), Some("App Setup.exe"));
        assert_eq!(release.sha256.as_deref(), Some("a".repeat(64).as_str()));
        assert!(!release.stale);
    }

    #[tokio::test]
    async fn stale_source_does_not_short_circuit_next_fresh_source() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let fail = std::sync::Arc::new(AtomicBool::new(false));
        let fail_server = fail.clone();
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let resp = if fail_server.load(Ordering::SeqCst) {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else {
                    let body = r#"<a href="https://example.com/old.exe">x</a>"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        let root = std::env::temp_dir().join(format!("uh-disc-stale-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        let discovery = Discovery::new(paths.discovery_dir(), paths.resolved_file(), 12.0);
        let html_source = SourceSpec::Html {
            url: format!("http://{addr}/page"),
            regex: r"https://example\.com/old\.exe".into(),
            version_group: None,
            url_group: 0,
            filename: None,
        };
        let fresh_source = SourceSpec::Static {
            url: "https://example.com/fresh.exe".into(),
            version: Some("2.0".into()),
            filename: None,
            sha256: None,
        };
        let item = test_item(vec![html_source.clone(), fresh_source.clone()], None);

        // Первый проход наполняет HTTP-кэш первого источника.
        let first = discovery.resolve(&item, true).await;
        assert_eq!(first.release.unwrap().source, "html");

        // Сервер первого источника отвечает 500 → кэш протух, но перебор идёт дальше.
        fail.store(true, Ordering::SeqCst);
        let second = discovery.resolve(&item, true).await;
        let release = second.release.expect("должен сработать второй свежий источник");
        assert_eq!(release.source, "static");
        assert_eq!(release.url, "https://example.com/fresh.exe");
        assert!(second.error.is_none());

        // Если свежих источников нет, протухший кэш источника всё равно возвращается.
        let only_html = test_item(vec![html_source], None);
        let _ = discovery.resolve(&only_html, true).await;
        let stale = discovery.resolve(&only_html, true).await;
        let release = stale.release.expect("протухший кэш должен вернуться как запасной вариант");
        assert!(release.stale);
        assert!(stale.error.unwrap_or_default().contains("сохранённый кэш"));

        server.abort();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn snapshot_is_persisted_in_background_batch() {
        let root = std::env::temp_dir().join(format!("uh-disc-snapshot-writer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        let discovery = Discovery::new(paths.discovery_dir(), paths.resolved_file(), 12.0);
        let item_a = CatalogItem {
            id: "batch-a".into(),
            ..test_item(
                vec![SourceSpec::Static {
                    url: "https://example.com/a.exe".into(),
                    version: Some("1.0".into()),
                    filename: None,
                    sha256: None,
                }],
                None,
            )
        };
        let item_b = CatalogItem {
            id: "batch-b".into(),
            ..test_item(
                vec![SourceSpec::Static {
                    url: "https://example.com/b.exe".into(),
                    version: Some("1.0".into()),
                    filename: None,
                    sha256: None,
                }],
                None,
            )
        };
        // Сразу после resolve снимок уже в памяти, а файл дописывается фоновым потоком.
        assert!(discovery.resolve(&item_a, true).await.release.is_some());
        assert!(discovery.resolve(&item_b, true).await.release.is_some());
        assert!(discovery.snapshot_for("batch-a").is_some());
        assert!(discovery.snapshot_for("batch-b").is_some());

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut persisted = false;
        while std::time::Instant::now() < deadline {
            if let Ok(text) = std::fs::read_to_string(paths.resolved_file())
                && let Ok(map) = serde_json::from_str::<HashMap<String, ResolvedRelease>>(&text)
                    && map.contains_key("batch-a") && map.contains_key("batch-b") {
                        persisted = true;
                        break;
                    }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(persisted, "фоновый писатель должен сохранить оба элемента снимка");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn fallback_used_when_all_sources_invalid() {
        let root = std::env::temp_dir().join(format!("uh-disc-fallback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        let discovery = Discovery::new(paths.discovery_dir(), paths.resolved_file(), 12.0);
        let item = test_item(
            vec![SourceSpec::Static { url: "file:///C:/evil.exe".into(), version: None, filename: None, sha256: None }],
            Some(FallbackRelease { url: "https://example.com/setup.exe".into(), version: None, filename: Some("setup.exe".into()), sha256: None }),
        );
        let outcome = discovery.resolve(&item, true).await;
        assert_eq!(outcome.release.unwrap().source, "fallback");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn catalog_source_specs_deserialize() {
        let catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        assert!(catalog.items.iter().any(|i| matches!(i.sources.first(), Some(SourceSpec::Github { .. }))));
        assert!(catalog.items.iter().any(|i| matches!(i.sources.first(), Some(SourceSpec::Winget { .. }))));
        assert!(catalog.items.iter().any(|i| matches!(i.sources.first(), Some(SourceSpec::Scoop { .. }))));
        assert!(catalog.items.iter().any(|i| matches!(i.sources.first(), Some(SourceSpec::Html { .. }))));
        assert!(catalog.items.iter().any(|i| matches!(i.sources.first(), Some(SourceSpec::JsonApi { .. }))));
    }

    #[tokio::test]
    #[ignore]
    async fn discovery_item_live() {
        let id = std::env::var("UH_ITEM").unwrap_or_else(|_| "amd-adrenalin".into());
        let root = std::env::temp_dir().join("utilhelp-discovery-single");
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        let discovery = Discovery::new(paths.discovery_dir(), paths.resolved_file(), 12.0);
        let catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        let item = catalog.get(&id).unwrap();
        let outcome = discovery.resolve(item, true).await;
        println!("{id}: release={:?}\nerror={:?}", outcome.release, outcome.error);
    }

    /// Живой прогон Discovery по всему каталогу. Запуск:
    /// cargo test -p utilhelp-core discovery_live -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn discovery_live() {
        let root = std::env::temp_dir().join("utilhelp-discovery-live");
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths::for_root(&root);
        let discovery = Discovery::new(paths.discovery_dir(), paths.resolved_file(), 12.0);
        let catalog = Catalog::from_json_str(crate::catalog::BUILTIN_CATALOG).unwrap();
        let results = discovery.resolve_all(catalog.items.clone(), true, 6).await;
        let mut ok = 0usize;
        let mut failed = Vec::new();
        for item in &catalog.items {
            let Some((_, outcome)) = results.iter().find(|(id, _)| id == &item.id) else { continue };
            match &outcome.release {
                Some(r) => {
                    ok += 1;
                    println!("OK   {:<22} {:<28} {:<12} {} [{}]", item.id, r.version.clone().unwrap_or_else(|| "-".into()), r.source, r.url.chars().take(100).collect::<String>(), if r.stale { "stale" } else { "fresh" });
                }
                None => {
                    failed.push(item.id.clone());
                    println!("FAIL {:<22} {}", item.id, outcome.error.clone().unwrap_or_default());
                }
            }
        }
        println!("TOTAL {ok}/{} resolved; failed: {:?}", catalog.items.len(), failed);
        assert!(ok >= 44, "resolved only {ok}/{}", catalog.items.len());
    }
}
