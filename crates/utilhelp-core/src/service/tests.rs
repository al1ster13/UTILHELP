use super::*;
use crate::library;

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
