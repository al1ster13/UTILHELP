use super::{filename_from_url, make_release, Discovery};
use crate::error::{Result, UtilError};
use crate::model::{CatalogItem, ResolvedRelease};
use crate::util::{clean_quoted, validate_https_download_url};
use regex::Regex;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

static HTTP_LATEST_CACHE: LazyLock<Mutex<HashMap<String, (Instant, ResolvedRelease)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
const HTTP_LATEST_TTL: Duration = Duration::from_secs(15 * 60);

/// Прямая «вечнозелёная» ссылка: HEAD (с fallback на GET с Range: 0-0), имя из Content-Disposition
/// или URL. Результат кэшируется в памяти на 15 минут при `force == false`.
pub async fn resolve_http_latest(
    discovery: &Discovery,
    item: &CatalogItem,
    url: &str,
    filename: Option<&str>,
    version_regex: Option<&str>,
    index: usize,
    force: bool,
) -> Result<ResolvedRelease> {
    let parsed = validate_https_download_url(url)?;
    let cache_key = format!("{}\n{}\n{:?}\n{}", item.id, parsed.as_str(), filename, version_regex.unwrap_or(""));
    if !force
        && let Some((at, release)) = HTTP_LATEST_CACHE.lock().ok().and_then(|map| map.get(&cache_key).cloned())
            && at.elapsed() < HTTP_LATEST_TTL {
                return Ok(release);
            }

    // Сначала HEAD: не скачиваем тело и не передаём лишний Range.
    let head = discovery.client.head(parsed.clone()).send().await.ok();
    let head_ok = head.as_ref().map(|r| r.status().is_success()).unwrap_or(false);
    let response = match head {
        Some(r) if head_ok => r,
        _ => {
            discovery
                .client
                .get(parsed.clone())
                .header(reqwest::header::RANGE, "bytes=0-0")
                .send()
                .await
                .map_err(|e| UtilError::other(format!("HTTP latest {url}: {e}")))?
        }
    };
    let status = response.status();
    if !status.is_success() {
        return Err(UtilError::other(format!("HTTP latest {url}: HTTP {status}")));
    }
    let final_url = response.url().to_string();
    validate_https_download_url(&final_url)?;
    let headers = response.headers().clone();
    drop(response);
    let _ = index;

    let disposition_name = headers
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_disposition_filename);

    let name = filename
        .map(|s| s.to_string())
        .or_else(|| disposition_name.clone())
        .or_else(|| filename_from_url(&final_url))
        .or_else(|| filename_from_url(url))
        .unwrap_or_else(|| format!("{}-setup.exe", item.id));

    let size = headers
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_range_total)
        .or_else(|| {
            if status == reqwest::StatusCode::OK {
                headers
                    .get(reqwest::header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|s| *s > 0)
            } else {
                None
            }
        });

    let version = version_regex
        .and_then(|pattern| Regex::new(pattern).ok())
        .and_then(|re| {
            re.captures(&final_url)
                .or_else(|| re.captures(&name))
                .and_then(|caps| caps.get(1).or_else(|| caps.get(0)).map(|m| m.as_str().to_string()))
        });

    let release = make_release(
        item,
        "http_latest",
        version,
        final_url,
        Some(name),
        size,
        None,
        false,
        Some("HTTP latest".to_string()),
    )?;
    if let Ok(mut map) = HTTP_LATEST_CACHE.lock() {
        map.insert(cache_key, (Instant::now(), release.clone()));
    }
    Ok(release)
}

/// Статическая ссылка из каталога (без сетевой проверки).
pub fn resolve_static(
    item: &CatalogItem,
    url: &str,
    version: Option<&str>,
    filename: Option<&str>,
    sha256: Option<&str>,
) -> Result<ResolvedRelease> {
    validate_https_download_url(url)?;
    let name = filename
        .map(|s| s.to_string())
        .or_else(|| filename_from_url(url))
        .unwrap_or_else(|| format!("{}-setup.exe", item.id));
    make_release(
        item,
        "static",
        version.map(|s| s.to_string()),
        url.to_string(),
        Some(name),
        None,
        sha256.map(|s| s.to_string()),
        false,
        Some("статическая ссылка".to_string()),
    )
}

/// Разбор Content-Disposition: filename*=UTF-8''... и filename="...".
pub fn parse_content_disposition_filename(header: &str) -> Option<String> {
    // Сначала RFC 5987 filename*.
    for part in header.split(';').skip(1) {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix("filename*=") {
            let rest = rest.trim().trim_matches('"');
            if let Some(pos) = rest.find("''") {
                let encoded = &rest[pos + 2..];
                let decoded = percent_encoding::percent_decode_str(encoded).decode_utf8_lossy().to_string();
                if !decoded.trim().is_empty() {
                    return Some(decoded);
                }
            }
        }
    }
    for part in header.split(';').skip(1) {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix("filename=") {
            let value = clean_quoted(rest);
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

/// Content-Range: `bytes 0-0/12345` → 12345; `bytes 0-0/*` → None.
pub fn parse_content_range_total(header: &str) -> Option<u64> {
    let total = header.rsplit('/').next()?.trim();
    if total == "*" {
        return None;
    }
    total.parse::<u64>().ok().filter(|n| *n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_disposition() {
        assert_eq!(
            parse_content_disposition_filename("attachment; filename=\"setup.exe\"").as_deref(),
            Some("setup.exe")
        );
        assert_eq!(
            parse_content_disposition_filename("attachment; filename=utorrent_installer.exe").as_deref(),
            Some("utorrent_installer.exe")
        );
        assert_eq!(
            parse_content_disposition_filename("attachment; filename*=UTF-8''%D0%A3%D1%81%D1%82%D0%B0%D0%BD%D0%BE%D0%B2%D1%89%D0%B8%D0%BA.exe").as_deref(),
            Some("Установщик.exe")
        );
        assert_eq!(parse_content_disposition_filename("inline"), None);
    }

    #[test]
    fn parses_content_range() {
        assert_eq!(parse_content_range_total("bytes 0-0/12345"), Some(12345));
        assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
        assert_eq!(parse_content_range_total("garbage"), None);
    }
}
