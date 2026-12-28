use crate::discovery::cache::build_download_client;
use crate::error::{Result, UtilError};
use crate::model::AppUpdateInfo;
use crate::news::sanitize_news_html;
use crate::util::{normalize_sha256, unique_path, validate_https_download_url};
use tokio_util::sync::CancellationToken;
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

/// Выбор установщика обновления (только `.exe` под x64, строго HTTPS/loopback):
/// 1) x64/x86_64/amd64 + setup; 2) setup без arm; 3) x64/x86_64/amd64 без arm; 4) любой exe без arm.
pub fn select_update_asset(candidates: &[AssetCandidate]) -> Option<&AssetCandidate> {
    let valid: Vec<&AssetCandidate> = candidates
        .iter()
        .filter(|c| {
            let lower = c.name.to_ascii_lowercase();
            lower.ends_with(".exe") && validate_https_download_url(&c.url).is_ok()
        })
        .collect();
    let is_arm = |lower: &str| lower.contains("arm64") || lower.contains("aarch64");
    let is_x64 = |lower: &str| {
        (lower.contains("x64") || lower.contains("x86_64") || lower.contains("amd64")) && !is_arm(lower)
    };
    valid
        .iter()
        .find(|c| {
            let lower = c.name.to_ascii_lowercase();
            is_x64(&lower) && lower.contains("setup")
        })
        .copied()
        .or_else(|| {
            valid
                .iter()
                .find(|c| {
                    let lower = c.name.to_ascii_lowercase();
                    !is_arm(&lower) && lower.contains("setup")
                })
                .copied()
        })
        .or_else(|| valid.iter().find(|c| is_x64(&c.name.to_ascii_lowercase())).copied())
        .or_else(|| {
            valid
                .iter()
                .find(|c| {
                    let lower = c.name.to_ascii_lowercase();
                    lower.contains("setup") && !is_arm(&lower)
                })
                .copied()
        })
        .or_else(|| {
            valid
                .iter()
                .find(|c| !is_arm(&c.name.to_ascii_lowercase()))
                .copied()
        })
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

/// Таймаут ожидания очередного чанка при скачивании обновления (не общий лимит на файл).
const UPDATE_CHUNK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);

/// Скачать установщик обновления в `dest_dir` с прогрессом и проверкой SHA-256 (если есть).
/// Общий таймаут не используется, но каждый чанк ждётся не дольше 45 с.
/// Временный файл удаляется при ошибке или отмене.
pub async fn download_update(
    info: &AppUpdateInfo,
    dest_dir: &Path,
    progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync>,
) -> Result<PathBuf> {
    let cancel = CancellationToken::new();
    download_update_cancellable(info, dest_dir, progress, &cancel).await
}

pub async fn download_update_cancellable(
    info: &AppUpdateInfo,
    dest_dir: &Path,
    progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync>,
    cancel: &CancellationToken,
) -> Result<PathBuf> {
    let url = info
        .asset_url
        .as_deref()
        .ok_or_else(|| UtilError::NotFound("в релизе нет установщика".into()))?;
    validate_https_download_url(url)?;
    let raw_name = info.asset_name.as_deref().unwrap_or("UTILHELP-Setup.exe");
    let filename = crate::util::sanitize_filename(raw_name, "UTILHELP-Setup.exe");
    if !filename.to_ascii_lowercase().ends_with(".exe") {
        return Err(UtilError::other("установщик обновления должен быть файлом .exe"));
    }
    std::fs::create_dir_all(dest_dir)?;
    let final_path = unique_path(dest_dir, &filename);
    let tmp_path = final_path.with_extension("download.tmp");

    let result = download_update_file(info, url, &final_path, &tmp_path, progress, cancel).await;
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
    cancel: &CancellationToken,
) -> Result<PathBuf> {
    let client = build_download_client();
    let response = tokio::select! {
        resp = client.get(url).send() => {
            resp.map_err(|e| UtilError::other(format!("не удалось скачать обновление: {e}")))?
        }
        _ = cancel.cancelled() => {
            return Err(UtilError::other("загрузка обновления отменена"));
        }
    };
    if validate_https_download_url(response.url().as_str()).is_err() {
        return Err(UtilError::other("редирект обновления ведёт на незащищённый HTTP-адрес"));
    }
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
    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                return Err(UtilError::other("загрузка обновления отменена"));
            }
            chunk = tokio::time::timeout(UPDATE_CHUNK_TIMEOUT, stream.next()) => chunk,
        };
        let next = next.map_err(|_| {
            UtilError::other("превышено время ожидания данных при скачивании обновления")
        })?;
        let Some(chunk) = next else { break };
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
    if cancel.is_cancelled() {
        return Err(UtilError::other("загрузка обновления отменена"));
    }
    file.flush().await?;
    drop(file);
    let actual_hash = hex::encode(hasher.finalize());
    if let Some(expected) = &info.asset_sha256
        && expected.to_ascii_lowercase() != actual_hash {
            return Err(UtilError::other("SHA-256 установщика обновления не совпадает"));
        }
    if cancel.is_cancelled() {
        return Err(UtilError::other("загрузка обновления отменена"));
    }
    if final_path.exists() {
        let _ = std::fs::remove_file(final_path);
    }
    std::fs::rename(tmp_path, final_path)?;
    progress(received, total);
    Ok(final_path.to_path_buf())
}

/// Аргументы NSIS для режима обновления: `/D=...` строго последним, отдельно для `raw_arg`
/// (NSIS парсит `/D=` из сырой командной строки без кавычек вокруг всего аргумента).
fn nsis_update_args(install_dir: Option<&Path>) -> (Vec<&'static str>, Option<String>) {
    let tail = install_dir.map(|dir| format!("/D={}", dir.display()));
    (vec!["/UPDATE", "/P", "/R"], tail)
}

#[cfg(test)]
fn build_update_command(path: &Path) -> std::process::Command {
    build_update_command_for(path, None)
}

fn build_update_command_for(path: &Path, install_dir: Option<&Path>) -> std::process::Command {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "msi" {
        let mut cmd = std::process::Command::new("msiexec.exe");
        cmd.arg("/i").arg(path).arg("/passive").arg("/norestart");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd
    } else {
        let mut cmd = std::process::Command::new(path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let (args, tail) = nsis_update_args(install_dir);
            cmd.args(args);
            if let Some(tail) = tail.filter(|t| !t.contains('"') && !t.contains(['\r', '\n'])) {
                cmd.raw_arg(tail);
            }
        }
        #[cfg(not(windows))]
        {
            let (args, tail) = nsis_update_args(install_dir);
            cmd.args(args);
            if let Some(tail) = tail {
                cmd.arg(tail);
            }
        }
        cmd
    }
}

/// Запуск скачанного установщика обновления. Приложение после вызова закрывается
/// (командой `install_app_update`), а установщик ставит новую версию и запускает её снова.
pub fn launch_update_installer(path: &Path) -> Result<()> {
    launch_update_installer_for(path, None)
}

/// Как [`launch_update_installer`], но для NSIS дополнительно передаёт `/D=<install_dir>`.
pub fn launch_update_installer_for(path: &Path, install_dir: Option<&Path>) -> Result<()> {
    if !path.is_file() {
        return Err(UtilError::NotFound(format!("установщик не найден: {}", path.display())));
    }
    let label = if path.extension().and_then(|e| e.to_str()).unwrap_or("").eq_ignore_ascii_case("msi") {
        "msiexec"
    } else {
        "запуск установщика"
    };
    let mut cmd = build_update_command_for(path, install_dir);
    match cmd.spawn() {
        Ok(_) => Ok(()),
        Err(err) if needs_elevation(&err) => launch_elevated(path, install_dir)
            .map_err(|e| UtilError::other(format!("{label} (повышение прав): {e}"))),
        Err(err) => Err(UtilError::other(format!("{label}: {err}"))),
    }
}

fn needs_elevation(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(740)
}

/// Строка параметров для ShellExecuteW (`runas`), без `/D=` (он передаётся последним вручную).
#[cfg(any(windows, test))]
fn elevated_parameters(path: &Path, install_dir: Option<&Path>) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "msi" {
        let p = path.to_string_lossy().replace('"', "");
        return format!("/i \"{p}\" /passive /norestart");
    }
    let (args, tail) = nsis_update_args(install_dir);
    let mut s = args.join(" ");
    if let Some(tail) = tail.filter(|t| !t.contains('"')) {
        s.push(' ');
        s.push_str(&tail);
    }
    s
}

#[cfg(windows)]
fn launch_elevated(path: &Path, install_dir: Option<&Path>) -> std::result::Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let verb: Vec<u16> = std::ffi::OsStr::new("runas").encode_wide().chain(Some(0)).collect();
    let file: Vec<u16> = if ext == "msi" {
        std::ffi::OsStr::new("msiexec.exe").encode_wide().chain(Some(0)).collect()
    } else {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    };
    let params_text = elevated_parameters(path, install_dir);
    let params: Vec<u16> = std::ffi::OsStr::new(&params_text).encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    } as isize;
    if ok > 32 { Ok(()) } else { Err(format!("ShellExecuteW вернул код {ok}")) }
}

#[cfg(not(windows))]
fn launch_elevated(_path: &Path, _install_dir: Option<&Path>) -> std::result::Result<(), String> {
    Err("повышение прав поддерживается только в Windows".to_string())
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
            AssetCandidate { name: "UTILHELP-x64.zip".into(), url: "https://example.com/p.zip".into(), size: None, sha256: None },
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
    fn select_update_asset_prefers_x64_exe_and_https_over_arm_msi_http() {
        let arm = AssetCandidate { name: "UTILHELP_arm64-setup.exe".into(), url: "https://example.com/arm64-setup.exe".into(), size: None, sha256: None };
        let msi = AssetCandidate { name: "foo.msi".into(), url: "https://example.com/foo.msi".into(), size: None, sha256: None };
        let x64 = AssetCandidate { name: "UTILHELP_x64-setup.exe".into(), url: "https://example.com/x64-setup.exe".into(), size: None, sha256: None };
        assert_eq!(select_update_asset(&[arm.clone(), msi.clone(), x64.clone()]).unwrap().name, x64.name);
        assert_eq!(select_update_asset(&[msi.clone(), x64.clone()]).unwrap().name, x64.name);
        assert!(select_update_asset(&[arm]).is_none());
        let insecure = AssetCandidate { name: "setup.exe".into(), url: "http://example.com/setup.exe".into(), size: None, sha256: None };
        assert!(select_update_asset(&[insecure]).is_none());
        let local = AssetCandidate { name: "setup.exe".into(), url: "http://127.0.0.1:8080/setup.exe".into(), size: None, sha256: None };
        assert_eq!(select_update_asset(&[local]).unwrap().name, "setup.exe");
    }

    #[test]
    fn nsis_dir_argument_is_last_and_without_quotes() {
        let dir = Path::new(r"C:\Program Files\UTILHELP");
        let (args, tail) = nsis_update_args(Some(dir));
        assert_eq!(args, vec!["/UPDATE", "/P", "/R"]);
        assert_eq!(tail.as_deref(), Some(r"/D=C:\Program Files\UTILHELP"));
        let params = elevated_parameters(Path::new(r"C:\a\b.exe"), Some(dir));
        assert!(params.ends_with(r"/D=C:\Program Files\UTILHELP"));
        assert!(!params.contains("\"/D="));
    }

    #[tokio::test]
    async fn download_update_supports_cancel_token() {
        let dir = std::env::temp_dir().join(format!("uh-update-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Сервер отдаёт заголовок и ничего не шлёт дальше — отмена должна сработать сразу.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n").await;
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        });
        let info = update_info(format!("http://127.0.0.1:{port}/UTILHELP_Setup.exe"));
        let progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync> = Arc::new(|_, _| {});
        let token = CancellationToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            t2.cancel();
        });
        let err = download_update_cancellable(&info, &dir, progress, &token).await.unwrap_err();
        assert!(err.to_string().contains("отменена"), "{err}");
        server.abort();
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none(), "временные файлы должны быть удалены");
        let _ = std::fs::remove_dir_all(&dir);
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

    fn command_args(cmd: &std::process::Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect()
    }

    #[test]
    fn nsis_update_command_runs_setup_with_update_passive_restart_args() {
        let setup = Path::new(r"C:\Users\Example\Downloads\UHDOWNLOAD\UTILHELP_2.2.0_x64-setup.exe");
        let cmd = build_update_command(setup);
        assert_eq!(cmd.get_program(), setup.as_os_str());
        assert_eq!(command_args(&cmd), vec!["/UPDATE", "/P", "/R"]);
    }

    #[test]
    fn nsis_update_command_preserves_path_with_spaces_and_uppercase_ext() {
        let setup = Path::new(r"C:\Temp\My Downloads\UTILHELP Setup.EXE");
        let cmd = build_update_command(setup);
        assert_eq!(cmd.get_program(), setup.as_os_str());
        assert_eq!(command_args(&cmd), vec!["/UPDATE", "/P", "/R"]);
    }

    #[test]
    fn msi_update_command_runs_passive_norestart() {
        let msi = Path::new(r"C:\Temp\UHDOWNLOAD\UTILHELP 2.2.0.msi");
        let cmd = build_update_command(msi);
        assert_eq!(cmd.get_program(), "msiexec.exe");
        assert_eq!(
            command_args(&cmd),
            vec!["/i", msi.to_str().unwrap(), "/passive", "/norestart"]
        );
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
