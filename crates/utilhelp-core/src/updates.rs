use crate::discovery::cache::build_download_client;
use crate::error::{Result, UtilError};
use crate::model::AppUpdateInfo;
use crate::news::sanitize_news_html;
use crate::util::{normalize_sha256, unique_path, validate_http_url};
use futures_util::StreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

pub const RELEASES_API: &str = "https://api.github.com/repos/al1ster13/UTILHELP/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/al1ster13/UTILHELP/releases";
/// Максимальный допустимый размер установщика обновления — 512 МБ.
pub const MAX_UPDATE_BYTES: u64 = 512 * 1024 * 1024;

/// Проверка обновления приложения через GitHub Releases API.
pub async fn check_app_update(current_version: &str) -> AppUpdateInfo {
    let client = crate::discovery::cache::build_client();
    let response = match client
        .get(RELEASES_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(err) => return AppUpdateInfo::none(current_version, Some(format!("сеть недоступна: {err}"))),
    };
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        // Релизов ещё нет — это не ошибка.
        return AppUpdateInfo::none(current_version, None);
    }
    if !response.status().is_success() {
        return AppUpdateInfo::none(current_version, Some(format!("GitHub API: HTTP {}", response.status())));
    }
    let value: Value = match response.json().await {
        Ok(v) => v,
        Err(err) => return AppUpdateInfo::none(current_version, Some(format!("GitHub API вернул не JSON: {err}"))),
    };
    parse_update_info(&value, current_version)
}

pub fn parse_update_info(release: &Value, current_version: &str) -> AppUpdateInfo {
    let tag = release.get("tag_name").and_then(Value::as_str).unwrap_or("");
    let latest = parse_release_version(tag);
    let name = release.get("name").and_then(Value::as_str).unwrap_or(tag).to_string();
    let body = release.get("body").and_then(Value::as_str).unwrap_or("");
    let notes = sanitize_news_html(body);
    let release_url = release
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    let published_at = release.get("published_at").and_then(Value::as_str).map(|s| s.to_string());

    let mut info = AppUpdateInfo::none(current_version, None);
    info.latest_version = latest.clone();
    info.release_name = name;
    info.notes = notes;
    info.release_url = release_url;
    info.published_at = published_at;
    info.available = crate::version::compare(&latest, current_version) == Some(std::cmp::Ordering::Greater);

    if let Some(assets) = release.get("assets").and_then(Value::as_array) {
        let candidates: Vec<AssetCandidate> = assets
            .iter()
            .filter_map(|a| {
                Some(AssetCandidate {
                    name: a.get("name").and_then(Value::as_str)?.to_string(),
                    url: a.get("browser_download_url").and_then(Value::as_str)?.to_string(),
                    size: a.get("size").and_then(Value::as_u64),
                    sha256: a.get("digest").and_then(Value::as_str).and_then(normalize_sha256),
                })
            })
            .collect();
        if let Some(asset) = select_update_asset(&candidates) {
            info.asset_name = Some(asset.name.clone());
            info.asset_url = Some(asset.url.clone());
            info.asset_size = asset.size;
            info.asset_sha256 = asset.sha256.clone();
        }
    }
    info
}

#[derive(Clone, Debug)]
pub struct AssetCandidate {
    pub name: String,
    pub url: String,
    pub size: Option<u64>,
    pub sha256: Option<String>,
}

/// Выбор установщика обновления: Setup exe/msi → x64 exe/msi → любой exe/msi.
pub fn select_update_asset(candidates: &[AssetCandidate]) -> Option<&AssetCandidate> {
    let valid: Vec<&AssetCandidate> = candidates
        .iter()
        .filter(|c| {
            let lower = c.name.to_ascii_lowercase();
            (lower.ends_with(".exe") || lower.ends_with(".msi")) && validate_http_url(&c.url).is_ok()
        })
        .collect();
    valid
        .iter()
        .find(|c| {
            let lower = c.name.to_ascii_lowercase();
            lower.contains("setup") && !lower.contains("portable")
        })
        .copied()
        .or_else(|| valid.iter().find(|c| c.name.to_ascii_lowercase().contains("x64")).copied())
        .or_else(|| valid.first().copied())
}

/// `utilhelp-1.1` → `1.1`; `v2.0.0` → `2.0.0`.
pub fn parse_release_version(tag: &str) -> String {
    let trimmed = tag.trim();
    let lower = trimmed.to_ascii_lowercase();
    let stripped = if lower.starts_with("utilhelp-") {
        &trimmed["utilhelp-".len()..]
    } else {
        trimmed
    };
    stripped.trim_start_matches(['v', 'V']).trim().to_string()
}

/// Скачать установщик обновления в `dest_dir` с прогрессом и проверкой SHA-256 (если есть).
/// Общий таймаут не используется (только connect timeout), временный файл удаляется при ошибке.
pub async fn download_update(
    info: &AppUpdateInfo,
    dest_dir: &Path,
    progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync>,
) -> Result<PathBuf> {
    let url = info
        .asset_url
        .as_deref()
        .ok_or_else(|| UtilError::NotFound("в релизе нет установщика".into()))?;
    validate_http_url(url)?;
    let raw_name = info.asset_name.as_deref().unwrap_or("UTILHELP-Setup.exe");
    let filename = crate::util::sanitize_filename(raw_name, "UTILHELP-Setup.exe");
    std::fs::create_dir_all(dest_dir)?;
    let final_path = unique_path(dest_dir, &filename);
    let tmp_path = final_path.with_extension("download.tmp");

    let result = download_update_file(info, url, &final_path, &tmp_path, progress).await;
    if result.is_err() {
        // Файл уже закрыт (вышел из области видимости), поэтому удаление на Windows сработает.
        let _ = tokio::fs::remove_file(&tmp_path).await;
    }
    result
}

async fn download_update_file(
    info: &AppUpdateInfo,
    url: &str,
    final_path: &Path,
    tmp_path: &Path,
    progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync>,
) -> Result<PathBuf> {
    let client = build_download_client();
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| UtilError::other(format!("не удалось скачать обновление: {e}")))?;
    if !response.status().is_success() {
        return Err(UtilError::other(format!("HTTP {} при загрузке обновления", response.status())));
    }
    let total = response.content_length().or(info.asset_size);
    if total.map(|size| size > MAX_UPDATE_BYTES).unwrap_or(false) {
        return Err(UtilError::other(format!(
            "установщик обновления больше допустимого размера ({} МБ)",
            MAX_UPDATE_BYTES / 1024 / 1024
        )));
    }
    let mut file = tokio::fs::File::create(tmp_path).await?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    let mut last_emit = std::time::Instant::now();
    progress(0, total);
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| UtilError::other(format!("обрыв загрузки обновления: {e}")))?;
        received = received.saturating_add(chunk.len() as u64);
        if received > MAX_UPDATE_BYTES {
            return Err(UtilError::other(format!(
                "установщик обновления превысил допустимый размер ({} МБ)",
                MAX_UPDATE_BYTES / 1024 / 1024
            )));
        }
        file.write_all(&chunk).await?;
        hasher.update(&chunk);
        if last_emit.elapsed().as_millis() >= 150 {
            progress(received, total);
            last_emit = std::time::Instant::now();
        }
    }
    file.flush().await?;
    drop(file);
    let actual_hash = hex::encode(hasher.finalize());
    if let Some(expected) = &info.asset_sha256 {
        if expected.to_ascii_lowercase() != actual_hash {
            return Err(UtilError::other("SHA-256 установщика обновления не совпадает"));
        }
    }
    if final_path.exists() {
        let _ = std::fs::remove_file(final_path);
    }
    std::fs::rename(tmp_path, final_path)?;
    progress(received, total);
    Ok(final_path.to_path_buf())
}

/// Запуск скачанного установщика обновления. Приложение после вызова закрывается.
pub fn launch_update_installer(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(UtilError::NotFound(format!("установщик не найден: {}", path.display())));
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "msi" {
        let mut cmd = std::process::Command::new("msiexec.exe");
        cmd.arg("/i").arg(path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.spawn().map_err(|e| UtilError::other(format!("msiexec: {e}")))?;
    } else {
        open::that_detached(path).map_err(|e| UtilError::other(format!("запуск установщика: {e}")))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_release_versions() {
        assert_eq!(parse_release_version("utilhelp-1.1"), "1.1");
        assert_eq!(parse_release_version("utilhelp-v2.0.0"), "2.0.0");
        assert_eq!(parse_release_version("v2.1.0"), "2.1.0");
    }

    #[test]
    fn selects_setup_asset_first() {
        let c = vec![
            AssetCandidate { name: "UTILHELP-portable-x64.zip".into(), url: "https://example.com/p.zip".into(), size: None, sha256: None },
            AssetCandidate { name: "UTILHELP_x64.exe".into(), url: "https://example.com/x64.exe".into(), size: None, sha256: None },
            AssetCandidate { name: "UTILHELP_Setup_v2.0.exe".into(), url: "https://example.com/setup.exe".into(), size: Some(10), sha256: None },
        ];
        assert_eq!(select_update_asset(&c).unwrap().name, "UTILHELP_Setup_v2.0.exe");
        let c2 = vec![c[0].clone(), c[1].clone()];
        assert_eq!(select_update_asset(&c2).unwrap().name, "UTILHELP_x64.exe");
        let bad = vec![AssetCandidate { name: "evil.exe".into(), url: "file:///C:/evil.exe".into(), size: None, sha256: None }];
        assert!(select_update_asset(&bad).is_none());
    }

    #[test]
    fn parses_release_json_and_detects_update() {
        let release = json!({
            "tag_name": "utilhelp-2.0.0",
            "name": "UTILHELP 2.0",
            "body": "<p>Новости</p><script>alert(1)</script>",
            "html_url": "https://github.com/al1ster13/UTILHELP/releases/tag/utilhelp-2.0.0",
            "published_at": "2026-12-18T10:00:00Z",
            "assets": [
                {"name": "UTILHELP_Setup_v2.0.0.exe", "browser_download_url": "https://example.com/UTILHELP_Setup_v2.0.0.exe", "size": 123, "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}
            ]
        });
        let info = parse_update_info(&release, "1.1");
        assert!(info.available);
        assert_eq!(info.latest_version, "2.0.0");
        assert_eq!(info.asset_name.as_deref(), Some("UTILHELP_Setup_v2.0.0.exe"));
        assert_eq!(info.asset_sha256.as_deref(), Some("a".repeat(64).as_str()));
        assert!(!info.notes.contains("script"));
        let same = parse_update_info(&release, "2.0.0");
        assert!(!same.available);
        let older = parse_update_info(&release, "3.0.0");
        assert!(!older.available);
    }

    async fn spawn_once_http(response: String) -> (u16, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
        });
        (port, handle)
    }

    fn update_info(url: String) -> AppUpdateInfo {
        let mut info = AppUpdateInfo::none("2.1.0", None);
        info.asset_name = Some("UTILHELP_Setup_2.2.0.exe".into());
        info.asset_url = Some(url);
        info
    }

    #[tokio::test]
    async fn download_update_rejects_oversize_by_content_length() {
        let dir = std::env::temp_dir().join(format!("uh-update-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let body = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", MAX_UPDATE_BYTES + 1);
        let (port, server) = spawn_once_http(body).await;
        let info = update_info(format!("http://127.0.0.1:{port}/UTILHELP_Setup.exe"));
        let progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync> = Arc::new(|_, _| {});
        let err = download_update(&info, &dir, progress).await.unwrap_err();
        assert!(err.to_string().contains("больше допустимого"), "{err}");
        server.await.unwrap();
        assert!(!dir.join("UTILHELP_Setup_2.2.0.download.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_update_removes_tmp_after_stream_error() {
        let dir = std::env::temp_dir().join(format!("uh-update-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Сервер обещает 100 байт, но отправляет 10 и закрывает соединение.
        let body = "HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n0123456789".to_string();
        let (port, server) = spawn_once_http(body).await;
        let info = update_info(format!("http://127.0.0.1:{port}/UTILHELP_Setup.exe"));
        let progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync> = Arc::new(|_, _| {});
        let err = download_update(&info, &dir, progress).await.unwrap_err();
        assert!(err.to_string().contains("обрыв") || err.to_string().contains("не удалось"), "{err}");
        server.await.unwrap();
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(leftovers.is_empty(), "временные файлы должны быть удалены: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Живая проверка: cargo test -p utilhelp-core update_live -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn update_live() {
        let info = check_app_update("1.1").await;
        println!("{}", serde_json::to_string_pretty(&info).unwrap());
        // На момент проверки последний релиз — 1.1; ошибок сети быть не должно.
        assert!(info.error.is_none(), "update check error: {:?}", info.error);
    }
}
