use crate::error::{Result, UtilError};
use crate::util::{atomic_write, hex_sha256, now_iso, parse_iso_age_hours, validate_http_url};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

/// Ответ HTTP, полученный через кэш. `stale` означает, что сеть не ответила
/// и использована старая копия.
#[derive(Clone, Debug)]
pub struct CachedText {
    pub body: String,
    pub final_url: String,
    pub stale: bool,
    pub from_cache: bool,
    /// Время фактического получения тела ответа (RFC3339 UTC).
    pub fetched_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CacheFile {
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    last_modified: Option<String>,
    fetched_at: String,
    #[serde(default)]
    final_url: String,
    body: String,
}

/// Дисковый кэш GET-запросов с TTL и условными запросами (ETag/If-Modified-Since).
#[derive(Clone, Debug)]
pub struct HttpCache {
    dir: PathBuf,
    ttl_hours: f64,
}

impl HttpCache {
    pub fn new(dir: PathBuf, ttl_hours: f64) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Self { dir, ttl_hours }
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// Обновляет TTL кэша без пересоздания объекта (и без потери состояния Discovery).
    pub fn set_ttl_hours(&mut self, ttl_hours: f64) {
        self.ttl_hours = ttl_hours.max(0.0);
    }

    fn entry_path(&self, key: &str) -> PathBuf {
        let hash = hex_sha256(key.as_bytes());
        self.dir.join(format!("{}.json", &hash[..32]))
    }

    pub fn remove(&self, key: &str) {
        let _ = std::fs::remove_file(self.entry_path(key));
    }

    fn load(&self, key: &str) -> Option<CacheFile> {
        let text = std::fs::read_to_string(self.entry_path(key)).ok()?;
        serde_json::from_str::<CacheFile>(&text).ok()
    }

    fn store(&self, key: &str, entry: &CacheFile) {
        if let Ok(json) = serde_json::to_vec(entry) {
            let _ = atomic_write(&self.entry_path(key), &json);
        }
    }

    fn is_fresh(&self, entry: &CacheFile) -> bool {
        parse_iso_age_hours(&entry.fetched_at)
            .map(|age| age < self.ttl_hours && age >= -0.1)
            .unwrap_or(false)
    }

    /// GET текста. Логика: свежий кэш → сеть (с ETag) → при ошибке сети старый кэш.
    pub async fn get_text(
        &self,
        client: &reqwest::Client,
        key: &str,
        url: &str,
        force: bool,
    ) -> Result<CachedText> {
        let url = validate_http_url(url)?;
        let existing = self.load(key);
        if let Some(entry) = &existing
            && !force && self.is_fresh(entry) && !entry.body.is_empty() {
                return Ok(CachedText {
                    body: entry.body.clone(),
                    final_url: entry.final_url.clone(),
                    stale: false,
                    from_cache: true,
                    fetched_at: entry.fetched_at.clone(),
                });
            }

        let mut request = client.get(url.clone());
        if let Some(entry) = &existing {
            if let Some(etag) = &entry.etag {
                request = request.header(reqwest::header::IF_NONE_MATCH, etag);
            }
            if let Some(modified) = &entry.last_modified {
                request = request.header(reqwest::header::IF_MODIFIED_SINCE, modified);
            }
        }

        let response = match request.send().await {
            Ok(resp) => resp,
            Err(err) => {
                if let Some(entry) = existing {
                    return Ok(CachedText {
                        body: entry.body,
                        final_url: entry.final_url,
                        stale: true,
                        from_cache: true,
                        fetched_at: entry.fetched_at,
                    });
                }
                return Err(UtilError::other(format!("сеть недоступна: {err}")));
            }
        };

        let status = response.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            if let Some(mut entry) = existing {
                entry.fetched_at = now_iso();
                let final_url = if response.url().as_str().is_empty() {
                    entry.final_url.clone()
                } else {
                    response.url().to_string()
                };
                entry.final_url = final_url.clone();
                self.store(key, &entry);
                return Ok(CachedText {
                    body: entry.body,
                    final_url,
                    stale: false,
                    from_cache: true,
                    fetched_at: entry.fetched_at,
                });
            }
            return Err(UtilError::other("HTTP 304 без локальной копии"));
        }

        if !status.is_success() {
            // Протухший кэш отдаём только при временных сбоях (5xx, 429).
            // На 4xx (404, 403 и т. п.) источник считается недоступным, кэш не маскирует ошибку.
            let retryable = status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS;
            if retryable
                && let Some(entry) = existing {
                    return Ok(CachedText {
                        body: entry.body,
                        final_url: entry.final_url,
                        stale: true,
                        from_cache: true,
                        fetched_at: entry.fetched_at,
                    });
                }
            return Err(UtilError::other(format!("HTTP {status} для {url}")));
        }

        if validate_http_url(response.url().as_str()).is_err() {
            return Err(UtilError::other("редирект привёл на недопустимый URL"));
        }
        let etag = header_string(response.headers(), reqwest::header::ETAG);
        let last_modified = header_string(response.headers(), reqwest::header::LAST_MODIFIED);
        let final_url = response.url().to_string();
        // Чтение тела с потолком 10 МБ: огромный ответ не должен выедать память процесса.
        const MAX_TEXT_BYTES: usize = 10 * 1024 * 1024;
        let body_result: std::result::Result<String, String> = async {
            if let Some(len) = response.content_length()
                && len > MAX_TEXT_BYTES as u64 {
                    return Err(format!("ответ источника слишком большой ({} байт)", len));
                }
            use futures_util::StreamExt;
            let mut stream = response.bytes_stream();
            let mut buf = Vec::new();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| e.to_string())?;
                if buf.len().saturating_add(chunk.len()) > MAX_TEXT_BYTES {
                    return Err("ответ источника превышает лимит 10 МБ".to_string());
                }
                buf.extend_from_slice(&chunk);
            }
            String::from_utf8(buf).map_err(|e| format!("ответ источника не UTF-8: {e}"))
        }
        .await;
        let body = match body_result {
            Ok(body) => body,
            Err(err) => {
                if let Some(entry) = existing {
                    return Ok(CachedText {
                        body: entry.body,
                        final_url: entry.final_url,
                        stale: true,
                        from_cache: true,
                        fetched_at: entry.fetched_at,
                    });
                }
                return Err(UtilError::other(format!("не удалось прочитать ответ: {err}")));
            }
        };

        let entry = CacheFile {
            etag,
            last_modified,
            fetched_at: now_iso(),
            final_url: final_url.clone(),
            body: body.clone(),
        };
        self.store(key, &entry);
        Ok(CachedText {
            body,
            final_url,
            stale: false,
            from_cache: false,
            fetched_at: entry.fetched_at.clone(),
        })
    }
}

fn header_string(headers: &reqwest::header::HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// DNS-резолвер, который сначала предлагает IPv4-адреса. На машинах со сломанным
/// IPv6 (VPN, туннели) иначе часть сайтов висит до таймаута.
#[derive(Debug)]
struct Ipv4FirstResolver;

impl reqwest::dns::Resolve for Ipv4FirstResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let resolved: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let mut v4: Vec<std::net::SocketAddr> = resolved.iter().copied().filter(|a| a.is_ipv4()).collect();
            if v4.is_empty() {
                v4 = resolved;
            }
            Ok(Box::new(v4.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 UTILHELP/2.0";

/// Политика редиректов: до 10 переходов, без перехода с HTTPS на незащищённый HTTP
/// (редирект на loopback разрешён для локальных тестов).
fn safe_download_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("слишком много редиректов");
        }
        let url = attempt.url();
        let ok = match url.scheme() {
            "https" => true,
            "http" => match url.host() {
                Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            },
            _ => false,
        };
        if ok { attempt.follow() } else { attempt.stop() }
    })
}

/// Клиент для длительных загрузок: без общего таймаута, только connect timeout
/// и таймаут одного чтения (на случай зависшего соединения без данных).
pub fn build_download_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(BROWSER_USER_AGENT)
        .dns_resolver(std::sync::Arc::new(Ipv4FirstResolver))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .tcp_keepalive(Duration::from_secs(30))
        .redirect(safe_download_redirect_policy())
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

/// Общий HTTP-клиент для Discovery, новостей и проверки обновлений.
pub fn build_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(BROWSER_USER_AGENT)
        .dns_resolver(std::sync::Arc::new(Ipv4FirstResolver))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_is_stable_and_isolated() {
        let root = std::env::temp_dir().join(format!("uh-httpcache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache = HttpCache::new(root.clone(), 12.0);
        let p1 = cache.entry_path("a");
        let p2 = cache.entry_path("b");
        assert_ne!(p1, p2);
        assert_eq!(p1, cache.entry_path("a"));
        let entry = CacheFile {
            etag: Some("\"abc\"".into()),
            last_modified: None,
            fetched_at: now_iso(),
            final_url: "https://example.com".into(),
            body: "hello".into(),
        };
        cache.store("a", &entry);
        let loaded = cache.load("a").unwrap();
        assert_eq!(loaded.body, "hello");
        assert!(cache.is_fresh(&loaded));
        let _ = std::fs::remove_dir_all(root);
    }

    async fn spawn_status_server(status_line: &'static str, count: usize) -> (u16, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            for _ in 0..count {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let resp = format!("HTTP/1.1 {status_line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        (port, handle)
    }

    #[tokio::test]
    async fn http_4xx_does_not_serve_stale_cache_but_5xx_does() {
        let root = std::env::temp_dir().join(format!("uh-httpcache-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache = HttpCache::new(root.clone(), 12.0);
        let entry = CacheFile {
            etag: None,
            last_modified: None,
            fetched_at: "2020-01-01T00:00:00Z".into(),
            final_url: String::new(),
            body: "old".into(),
        };
        cache.store("k", &entry);

        let (port, server) = spawn_status_server("404 Not Found", 1).await;
        let client = build_client();
        let url = format!("http://127.0.0.1:{port}/feed");
        let err = cache.get_text(&client, "k", &url, true).await.unwrap_err();
        assert!(err.to_string().contains("404"), "{err}");
        server.await.unwrap();

        let (port, server) = spawn_status_server("500 Internal Server Error", 1).await;
        let url = format!("http://127.0.0.1:{port}/feed");
        let stale = cache.get_text(&client, "k", &url, true).await.unwrap();
        assert!(stale.stale);
        assert_eq!(stale.body, "old");
        server.await.unwrap();

        let (port, server) = spawn_status_server("429 Too Many Requests", 1).await;
        let url = format!("http://127.0.0.1:{port}/feed");
        let stale = cache.get_text(&client, "k", &url, true).await.unwrap();
        assert!(stale.stale);
        server.await.unwrap();
        let _ = std::fs::remove_dir_all(root);
    }
}
