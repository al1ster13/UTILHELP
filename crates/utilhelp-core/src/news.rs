use crate::discovery::cache::{build_client, HttpCache};
use crate::error::{Result, UtilError};
use crate::model::{LocalizedText, NewsFeed, NewsItem};
use crate::util::{atomic_write, now_iso};
use pulldown_cmark::{html, Options, Parser};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Встроенные новости: показываются, если сеть и кэш недоступны.
/// Старый формат (`news`), используется также сервером для начального наполнения.
pub const BUILTIN_NEWS: &str = r#"{
  "news": [
    {
      "id": 100,
      "title": "UTILHELP 2.0 — новая версия на Rust",
      "title_en": "UTILHELP 2.0 — rebuilt in Rust",
      "content": "<p><strong>UTILHELP полностью переписан на Rust и Tauri.</strong></p><p>Программа запускается быстрее, сканирует систему без PowerShell и сама находит актуальные версии программ и драйверов.</p><p>Добавлены тёмная и светлая темы, Mica, менеджер загрузок с докачкой и интеграция с rustyfiles.</p>",
      "content_en": "<p><strong>UTILHELP is fully rebuilt in Rust and Tauri.</strong></p><p>It starts faster, scans Windows without PowerShell and finds current versions of programs and drivers automatically.</p><p>New dark and light themes, Mica, a resumable download manager and rustyfiles integration are included.</p>",
      "date": "18.12.2026",
      "time": "18:00",
      "datetime_sort": "2026-12-18T18:00:00"
    },
    {
      "id": 56,
      "title": "Обновление UTILHELP 1.1",
      "title_en": "UTILHELP 1.1 Update",
      "content": "<h3>Главные новинки</h3><p><strong>Светлая тема</strong> и полная английская локализация.</p><p>Горячие клавиши, режимы карточек и списка, уведомления и улучшенная безопасность загрузок.</p>",
      "content_en": "<h3>Highlights</h3><p><strong>Light theme</strong> and full English localization.</p><p>Hotkeys, card and list views, notifications and improved download security.</p>",
      "date": "11.04.2026",
      "time": "01:00",
      "datetime_sort": "2026-04-11T01:00:00"
    },
    {
      "id": 54,
      "title": "UTILHELP 1.0 — полная перезагрузка",
      "title_en": "UTILHELP 1.0 — complete reboot",
      "content": "<p><strong>Переход с PHP на Python и PyQt6.</strong></p><p>Автоматическое сканирование установленных программ, избранное, библиотека загрузок и тёмная тема.</p>",
      "content_en": "<p><strong>Moved from PHP to Python and PyQt6.</strong></p><p>Automatic installed software scanning, favorites, download library and a dark theme.</p>",
      "date": "30.01.2026",
      "time": "19:00",
      "datetime_sort": "2026-01-30T19:00:00"
    }
  ]
}"#;

/// Получить новости: удалённый фид → кэш для URL → встроенный список.
/// Фид и кэш хранят оба языка; выбор языка делает UI через `LocalizedText::get`.
pub async fn fetch_news(
    url: &str,
    cache_dir: &Path,
    parsed_cache_file: &Path,
    force: bool,
) -> NewsFeed {
    if url.trim().is_empty() {
        return builtin_feed("ru");
    }
    let client = build_client();
    let cache = HttpCache::new(cache_dir.join("news_http"), 1.0);
    let key = format!("news-feed:{url}");
    match cache.get_text(&client, &key, url, force).await {
        Ok(text) => match parse_news_json(&text.body) {
            Ok(items) => {
                // Валидный пустой фид (items: []) — это тоже ответ сервера:
                // показываем пустую ленту, а не старый кэш или встроенные новости.
                let feed = NewsFeed {
                    items,
                    source: "remote".to_string(),
                    fetched_at: text.fetched_at.clone(),
                    offline: text.stale,
                };
                if let Ok(json) = serde_json::to_vec(&feed) {
                    let _ = atomic_write(parsed_cache_file, &json);
                }
                feed
            }
            Err(_) => {
                // Битый ответ не оставляем в HTTP-кэше до истечения TTL.
                if !text.from_cache {
                    cache.remove(&key);
                }
                cached_or_builtin(parsed_cache_file)
            }
        },
        Err(_) => cached_or_builtin(parsed_cache_file),
    }
}

/// Сохранённая лента новостей для мгновенного показа на старте (без сети).
pub fn load_cached_feed(parsed_cache_file: &Path) -> Option<NewsFeed> {
    let text = std::fs::read_to_string(parsed_cache_file).ok()?;
    let mut feed = serde_json::from_str::<NewsFeed>(&text).ok()?;
    feed.offline = true;
    feed.source = "cache".to_string();
    Some(feed)
}

fn cached_or_builtin(parsed_cache_file: &Path) -> NewsFeed {
    if let Ok(text) = std::fs::read_to_string(parsed_cache_file) {
        if let Ok(mut feed) = serde_json::from_str::<NewsFeed>(&text) {
            feed.offline = true;
            feed.source = "cache".to_string();
            return feed;
        }
    }
    builtin_feed("ru")
}

/// Разбор news.json: v2 (`{"version":2,"items":[...]}`) или старый формат (`{"news":[...]}`).
pub fn parse_news_json(text: &str) -> Result<Vec<NewsItem>> {
    let value: Value = serde_json::from_str(text)?;
    let is_v2 = value.get("version").and_then(|v| v.as_u64()) == Some(2) || value.get("items").is_some();
    if is_v2 {
        parse_v2_items(&value)
    } else {
        parse_legacy_items(&value)
    }
}

fn parse_v2_items(value: &Value) -> Result<Vec<NewsItem>> {
    let arr = value
        .get("items")
        .and_then(|n| n.as_array())
        .ok_or_else(|| UtilError::Data("в news.json нет массива items".into()))?;
    let mut items = Vec::new();
    for entry in arr {
        let id = match entry.get("id") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        let title = json_localized(entry.get("title"));
        let raw_summary = json_localized(entry.get("summary"));
        let summary = if raw_summary.ru.is_empty() && raw_summary.en.is_empty() {
            None
        } else {
            Some(raw_summary)
        };
        let content_html = localized_html(entry.get("content_html"));
        if title.ru.is_empty()
            && title.en.is_empty()
            && !html_has_text(&content_html.ru)
            && !html_has_text(&content_html.en)
        {
            continue;
        }
        let published_at = entry
            .get("published_at")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(normalize_utc_rfc3339);
        let date = entry.get("date").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let time = entry.get("time").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let sort_key = entry
            .get("sort_key")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| published_at.clone())
            .unwrap_or_else(|| format!("{date} {time}").trim().to_string());
        let tags: Vec<String> = entry
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|t| t.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let pinned = entry.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false);
        items.push(NewsItem {
            id,
            title,
            summary,
            content_html,
            published_at,
            date,
            time,
            sort_key,
            tags,
            pinned,
        });
    }
    sort_news(&mut items);
    Ok(items)
}

/// Разбор старого news.json (массив `news`) с очисткой HTML и заполнением обоих языков.
fn parse_legacy_items(value: &Value) -> Result<Vec<NewsItem>> {
    let arr = value
        .get("news")
        .and_then(|n| n.as_array())
        .ok_or_else(|| UtilError::Data("в news.json нет массива news".into()))?;
    let mut items = Vec::new();
    for (idx, entry) in arr.iter().enumerate() {
        let status = entry.get("status").and_then(|s| s.as_str()).unwrap_or("published").to_ascii_lowercase();
        if status == "draft" || status == "hidden" {
            continue;
        }
        let title_ru = entry.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let title_en = entry.get("title_en").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let content_ru = entry.get("content").and_then(|v| v.as_str()).unwrap_or("");
        let content_en = entry.get("content_en").and_then(|v| v.as_str()).unwrap_or("");
        let content_html = LocalizedText::new(sanitize_news_html(content_ru), sanitize_news_html(content_en));
        if title_ru.is_empty()
            && title_en.is_empty()
            && !html_has_text(&content_html.ru)
            && !html_has_text(&content_html.en)
        {
            continue;
        }
        let id = match entry.get("id") {
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::String(s)) => s.clone(),
            _ => format!("news-{idx}"),
        };
        let date = entry.get("date").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let time = entry.get("time").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let sort_key = entry
            .get("datetime_sort")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("{date} {time}"));
        items.push(NewsItem {
            id,
            title: LocalizedText::new(title_ru, title_en),
            summary: None,
            content_html,
            published_at: None,
            date,
            time,
            sort_key,
            tags: Vec::new(),
            pinned: false,
        });
    }
    sort_news(&mut items);
    Ok(items)
}

/// Закреплённые выше, затем по `sort_key` по убыванию.
fn sort_news(items: &mut [NewsItem]) {
    items.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.sort_key.cmp(&a.sort_key)));
}

/// Двуязычный текст из JSON: объект `{ru, en}` или простая строка (для устойчивости к старым данным).
fn json_localized(v: Option<&Value>) -> LocalizedText {
    match v {
        Some(Value::String(s)) => LocalizedText::new(s.trim(), ""),
        Some(obj @ Value::Object(_)) => {
            let ru = obj.get("ru").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            let en = obj.get("en").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            LocalizedText::new(ru, en)
        }
        _ => LocalizedText::new("", ""),
    }
}

/// Двуязычный HTML с очисткой обоих языков.
fn localized_html(v: Option<&Value>) -> LocalizedText {
    let raw = json_localized(v);
    LocalizedText::new(sanitize_news_html(&raw.ru), sanitize_news_html(&raw.en))
}

/// Есть ли в HTML видимый текст (теги не считаются содержимым).
fn html_has_text(html: &str) -> bool {
    let mut text = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    !text.trim().is_empty()
}

/// Приводит RFC3339 ко времени UTC; нераспознанное значение оставляет как есть.
fn normalize_utc_rfc3339(raw: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(raw) {
        Ok(dt) => dt
            .with_timezone(&chrono::Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        Err(_) => raw.to_string(),
    }
}

/// Рендер markdown в безопасный HTML новостей.
pub fn markdown_to_safe_html(md: &str) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TABLES);
    let parser = Parser::new_ext(md, options);
    let mut rendered = String::new();
    html::push_html(&mut rendered, parser);
    sanitize_news_html(&rendered)
}

/// Очистка HTML новостей: только безопасные теги, без атрибутов, ссылок и скриптов.
pub fn sanitize_news_html(html: &str) -> String {
    let tags: HashSet<&str> = [
        "p", "br", "strong", "b", "em", "i", "h1", "h2", "h3", "h4", "ul", "ol", "li", "code", "blockquote", "del",
        "table", "thead", "tbody", "tr", "th", "td",
    ]
    .into_iter()
    .collect();
    let clean = ammonia::Builder::default()
        .tags(tags)
        .generic_attributes(HashSet::new())
        .tag_attributes(std::collections::HashMap::new())
        .url_schemes(HashSet::new())
        .link_rel(None)
        .clean(html)
        .to_string();
    clean.trim().to_string()
}

/// Встроенные новости с обоими языками (язык-нейтральны).
pub fn builtin_feed(_lang: &str) -> NewsFeed {
    let items = parse_news_json(BUILTIN_NEWS).unwrap_or_default();
    NewsFeed {
        items,
        source: "builtin".to_string(),
        fetched_at: now_iso(),
        offline: true,
    }
}

/// Путь к кэшу новостей (для AppService).
pub fn news_http_cache_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join("news_http")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizer_strips_scripts_handlers_and_links() {
        let dirty = r#"<h2 onclick="evil()">Заголовок</h2><script>alert(1)</script><p>Текст <a href="javascript:alert(1)">ссылка</a> <strong>жирный</strong></p><img src=x onerror=alert(1)>"#;
        let clean = sanitize_news_html(dirty);
        assert!(!clean.contains("script"));
        assert!(!clean.contains("onclick"));
        assert!(!clean.contains("onerror"));
        assert!(!clean.contains("javascript:"));
        assert!(!clean.contains("<img"));
        assert!(!clean.contains("<a "));
        assert!(clean.contains("<h2>Заголовок</h2>"));
        assert!(clean.contains("<strong>жирный</strong>"));
    }

    #[test]
    fn parses_localizes_and_sorts_news() {
        let json = r#"{"news":[
            {"id":1,"title":"Старая","title_en":"Old","content":"<p>a</p>","date":"01.01.2026","datetime_sort":"2026-01-01T10:00:00"},
            {"id":2,"title":"Новая","title_en":"New","content":"<p>b</p>","content_en":"<p>B</p>","date":"02.02.2026","datetime_sort":"2026-02-02T10:00:00"},
            {"id":3,"title":"Черновик","content":"<p>c</p>","status":"draft","date":"03.03.2026","datetime_sort":"2026-03-03T10:00:00"}
        ]}"#;
        let items = parse_news_json(json).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "2");
        assert_eq!(items[0].title.get("ru"), "Новая");
        assert_eq!(items[0].title.get("en"), "New");
        assert_eq!(items[0].content_html.get("en"), "<p>B</p>");
        assert_eq!(items[1].title.get("en"), "Old");
        // Английский перевод отсутствует — берётся русский вариант.
        assert_eq!(items[1].content_html.get("en"), "<p>a</p>");
        assert_eq!(items[1].published_at, None);
        assert_eq!(items[1].date, "01.01.2026");
        assert_eq!(items[1].time, "");
        assert_eq!(items[1].sort_key, "2026-01-01T10:00:00");
        assert!(items[1].tags.is_empty());
        assert!(!items[1].pinned);
    }

    #[test]
    fn builtin_feed_is_localized_and_safe() {
        let feed = builtin_feed("ru");
        assert!(feed.offline);
        assert_eq!(feed.source, "builtin");
        assert!(feed.items.len() >= 3);
        assert!(feed.items[0].title.get("ru").contains("Rust"));
        assert!(feed.items[0].title.get("en").contains("Rust"));
        assert!(feed
            .items
            .iter()
            .all(|i| !i.content_html.ru.contains("<script") && !i.content_html.en.contains("<script")));
    }

    #[test]
    fn missing_array_is_error() {
        assert!(parse_news_json("{}").is_err());
        assert!(parse_news_json("not json").is_err());
    }

    #[test]
    fn parses_v2_news_with_both_languages_and_tags() {
        let json = r#"{"version":2,"items":[{"id":"n1","title":{"ru":"Привет","en":"Hello"},"summary":{"ru":"","en":"Sum"},"content_html":{"ru":"<p>ru</p>","en":"<p>en</p>"},"published_at":"2026-12-19T10:00:00Z","sort_key":"2026-12-19T10:00:00Z","tags":["release"],"pinned":true}]}"#;
        let items = parse_news_json(json).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title.get("ru"), "Привет");
        assert_eq!(items[0].title.get("en"), "Hello");
        assert_eq!(items[0].summary.as_ref().unwrap().get("ru"), "Sum");
        assert!(items[0].pinned);
        assert_eq!(items[0].tags, vec!["release"]);
    }

    #[test]
    fn markdown_to_safe_html_renders_and_strips_scripts() {
        let html = markdown_to_safe_html("# Title\n\n**bold** <script>alert(1)</script>\n\n[link](javascript:alert(1))");
        assert!(html.contains("<h1>Title</h1>"));
        assert!(html.contains("<strong>bold</strong>"));
        assert!(!html.contains("script"));
        assert!(!html.contains("javascript:"));
    }

    #[test]
    fn v2_sorts_pinned_first_then_sort_key_desc_and_fills_defaults() {
        let json = r#"{"version":2,"items":[
            {"id":"old","title":{"ru":"Старая"},"content_html":{"ru":"<p>old</p>"},"published_at":"2026-12-18T10:00:00Z","sort_key":"2026-12-18T10:00:00Z"},
            {"id":"new","title":{"en":"New"},"content_html":{"en":"<p>new</p>"},"published_at":"2026-12-19T10:00:00Z"},
            {"id":"pin","title":{"ru":"Закреп"},"content_html":{"ru":"<p>pin</p>"},"published_at":"2026-01-01T10:00:00Z","sort_key":"2026-01-01T10:00:00Z","pinned":true}
        ]}"#;
        let items = parse_news_json(json).unwrap();
        assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), vec!["pin", "new", "old"]);
        let new = &items[1];
        assert_eq!(new.title.get("ru"), "New");
        assert_eq!(new.title.get("en"), "New");
        assert_eq!(new.content_html.get("ru"), "<p>new</p>");
        // sort_key не передан — берётся published_at.
        assert_eq!(new.sort_key, "2026-12-19T10:00:00Z");
        assert_eq!(new.published_at.as_deref(), Some("2026-12-19T10:00:00Z"));
        assert!(new.summary.is_none());
        assert!(new.tags.is_empty());
        assert!(!new.pinned);
    }

    #[test]
    fn v2_skips_empty_items_and_sanitizes_both_languages() {
        let json = r#"{"version":2,"items":[
            {"id":"empty","title":{"ru":"","en":""},"content_html":{"ru":"<p></p>","en":""},"sort_key":"3"},
            {"id":"no-title","title":{"ru":" "},"content_html":{"ru":"<p>Текст</p>"},"sort_key":"2026-01-01T00:00:00Z"},
            {"id":"ok","title":{"ru":"Т","en":"T"},"content_html":{"ru":"<p>ru<script>alert(1)</script></p>","en":"<p>en</p><img src=x onerror=alert(1)>"},"published_at":"2026-12-19T13:00:00+03:00"}
        ]}"#;
        let items = parse_news_json(json).unwrap();
        assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), vec!["ok", "no-title"]);
        let ok = &items[0];
        assert!(!ok.content_html.ru.contains("script"));
        assert!(!ok.content_html.en.contains("onerror"));
        assert!(!ok.content_html.en.contains("<img"));
        assert_eq!(ok.content_html.en, "<p>en</p>");
        // Время приводится к UTC RFC3339.
        assert_eq!(ok.published_at.as_deref(), Some("2026-12-19T10:00:00Z"));
        assert_eq!(ok.sort_key, "2026-12-19T10:00:00Z");
    }

    #[tokio::test]
    async fn fetch_news_falls_back_to_url_cache_then_builtin() {
        let root = std::env::temp_dir().join(format!("uh-news-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache_dir = root.join("cache");
        let parsed = root.join("news-url.json");

        // Пустой URL — всегда встроенные новости.
        let empty = fetch_news("", &cache_dir, &parsed, false).await;
        assert_eq!(empty.source, "builtin");
        assert!(empty.offline);

        // Недоступный сервер без кэша — встроенные новости.
        let unreachable = "http://127.0.0.1:1/api/v1/news";
        let no_cache = fetch_news(unreachable, &cache_dir, &parsed, true).await;
        assert_eq!(no_cache.source, "builtin");
        assert!(no_cache.offline);

        // Есть разобранный кэш для этого URL — возвращаем его с offline = true.
        let json = r#"{"version":2,"items":[{"id":"cached","title":{"ru":"Из кэша","en":"Cached"},"content_html":{"ru":"<p>ru</p>","en":"<p>en</p>"},"published_at":"2026-12-19T10:00:00Z","sort_key":"2026-12-19T10:00:00Z","tags":["cache"],"pinned":false}]}"#;
        let feed = NewsFeed {
            items: parse_news_json(json).unwrap(),
            source: "remote".into(),
            fetched_at: now_iso(),
            offline: false,
        };
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&parsed, serde_json::to_vec(&feed).unwrap()).unwrap();
        let from_cache = fetch_news(unreachable, &cache_dir, &parsed, true).await;
        assert_eq!(from_cache.source, "cache");
        assert!(from_cache.offline);
        assert_eq!(from_cache.items[0].id, "cached");
        assert_eq!(from_cache.items[0].title.get("en"), "Cached");

        // Старый формат кэша не десериализуется в новую модель — берём встроенные новости.
        let legacy_cache = r#"{"items":[{"id":"1","title":"Старая","content_html":"<p>a</p>","date":"01.01.2026","sort_key":"2026-01-01"}],"source":"remote","fetched_at":"2026-01-01T00:00:00Z","offline":false}"#;
        std::fs::write(&parsed, legacy_cache).unwrap();
        let legacy = fetch_news(unreachable, &cache_dir, &parsed, true).await;
        assert_eq!(legacy.source, "builtin");
        assert!(legacy.offline);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn fetch_news_accepts_valid_empty_remote_feed() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let body = r#"{"version":2,"items":[]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        });

        let root = std::env::temp_dir().join(format!("uh-news-empty-feed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache_dir = root.join("cache");
        let parsed = root.join("news-url.json");
        std::fs::create_dir_all(&root).unwrap();
        // Старый кэш не должен подменять валидный пустой ответ сервера.
        let stale_feed = NewsFeed {
            items: parse_news_json(
                r#"{"version":2,"items":[{"id":"old","title":{"ru":"Старая","en":"Old"},"content_html":{"ru":"<p>old</p>"},"published_at":"2026-12-18T10:00:00Z"}]}"#,
            )
            .unwrap(),
            source: "remote".into(),
            fetched_at: now_iso(),
            offline: false,
        };
        std::fs::write(&parsed, serde_json::to_vec(&stale_feed).unwrap()).unwrap();

        let url = format!("http://{addr}/api/v1/news");
        let feed = fetch_news(&url, &cache_dir, &parsed, true).await;
        server.await.unwrap();
        assert_eq!(feed.source, "remote");
        assert!(!feed.offline);
        assert!(feed.items.is_empty(), "ожидалась пустая лента, получено: {:?}", feed.items);

        let _ = std::fs::remove_dir_all(&root);
    }
}
