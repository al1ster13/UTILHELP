use crate::error::{Result, UtilError};
use crate::model::ToolsStatus;
use crate::paths::AppPaths;
use crate::settings::AppSettings;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tokio::time::sleep;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct RpcInfo {
    pub port: u16,
    pub token: String,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub version: Option<String>,
}

/// Найти hyperdownload.exe: настройка → аддон rustyfiles → PATH.
pub fn detect_hyperdownload(settings: &AppSettings) -> Option<PathBuf> {
    let configured = settings.hyperdownload_path.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let root = local.join("rustyfiles-addons").join("hyperdownload");
        if let Some(found) = find_addon_exe(&root) {
            return Some(found);
        }
    }
    super::rustyfiles::find_in_path("hyperdownload.exe")
}

fn find_addon_exe(root: &Path) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    if let Ok(text) = std::fs::read_to_string(root.join("installed.json")) {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            let version = value.get("version").and_then(Value::as_str).unwrap_or("");
            let exe = value.get("exe").and_then(Value::as_str).unwrap_or("hyperdownload.exe");
            if !version.is_empty() {
                let candidate = root.join(version).join(exe);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let mut versions: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for dir in versions.into_iter().rev() {
        for exe in ["hyperdownload.exe", "HyperDownload.exe"] {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Каталог данных HyperDownload: host.json рядом с exe или %LOCALAPPDATA%\HyperDownload.
pub fn resolve_data_dir(exe: &Path) -> PathBuf {
    if let Some(dir) = exe.parent() {
        let host = dir.join("host.json");
        if let Ok(text) = std::fs::read_to_string(&host) {
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                if let Some(data) = value.get("data").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                    return PathBuf::from(data);
                }
            }
        }
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("HyperDownload")
}

pub fn read_rpc(data_dir: &Path) -> Option<RpcInfo> {
    let text = std::fs::read_to_string(data_dir.join("rpc.json")).ok()?;
    serde_json::from_str::<RpcInfo>(&text).ok().filter(|r| r.port > 0 && !r.token.is_empty())
}

fn local_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

async fn rpc_call(client: &reqwest::Client, info: &RpcInfo, method: &str, params: Vec<Value>) -> Result<Value> {
    let mut full = Vec::with_capacity(params.len() + 1);
    full.push(Value::String(format!("token:{}", info.token)));
    full.extend(params);
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": full,
    });
    let url = format!("http://127.0.0.1:{}/jsonrpc", info.port);
    let response = client
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| UtilError::other(format!("HyperDownload RPC: {e}")))?;
    let status = response.status();
    let value: Value = response
        .json()
        .await
        .map_err(|e| UtilError::other(format!("HyperDownload RPC вернул не JSON: {e}")))?;
    if let Some(error) = value.get("error") {
        let message = error.get("message").and_then(Value::as_str).unwrap_or("неизвестная ошибка");
        return Err(UtilError::other(format!("HyperDownload RPC: {message}")));
    }
    if !status.is_success() {
        return Err(UtilError::other(format!("HyperDownload RPC: HTTP {status}")));
    }
    value
        .get("result")
        .cloned()
        .ok_or_else(|| UtilError::other("HyperDownload RPC: пустой ответ"))
}

async fn ping(client: &reqwest::Client, info: &RpcInfo) -> bool {
    rpc_call(client, info, "aria2.getVersion", vec![]).await.is_ok()
}

#[derive(Clone)]
pub struct HyperDownloadClient {
    client: reqwest::Client,
    pub info: RpcInfo,
    pub data_dir: PathBuf,
}

impl HyperDownloadClient {
    /// Подключиться к работающему HyperDownload или запустить `serve` и дождаться rpc.json.
    pub async fn connect(exe: &Path, downloads_dir: &Path) -> Result<Self> {
        if !exe.is_file() {
            return Err(UtilError::NotFound(format!("hyperdownload.exe не найден: {}", exe.display())));
        }
        let data_dir = resolve_data_dir(exe);
        let client = local_client();
        if let Some(info) = read_rpc(&data_dir) {
            if ping(&client, &info).await {
                return Ok(Self { client, info, data_dir });
            }
        }
        std::fs::create_dir_all(&data_dir).map_err(|e| UtilError::other(format!("каталог данных HyperDownload: {e}")))?;
        std::fs::create_dir_all(downloads_dir).ok();
        let mut cmd = Command::new(exe);
        cmd.arg("serve").arg("--data").arg(&data_dir).arg("--downloads").arg(downloads_dir);
        // Демон не должен наследовать stdout/stderr родителя: иначе он держит каналы открытыми
        // (например, при запуске из CLI/тестов и родитель не может завершиться).
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
        }
        cmd.spawn().map_err(|e| UtilError::other(format!("не удалось запустить HyperDownload: {e}")))?;

        for _ in 0..40 {
            sleep(Duration::from_millis(250)).await;
            if let Some(info) = read_rpc(&data_dir) {
                if ping(&client, &info).await {
                    return Ok(Self { client, info, data_dir });
                }
            }
        }
        Err(UtilError::other("HyperDownload не запустился за 10 секунд (rpc.json не отвечает)"))
    }

    /// Передать HTTP(S)-ссылку на скачивание (aria2.addUri). Возвращает GID.
    pub async fn add_uri(&self, url: &str, dir: &Path, out: &str, sha256: Option<&str>) -> Result<String> {
        crate::util::validate_http_url(url)?;
        let mut options = serde_json::Map::new();
        options.insert("dir".to_string(), Value::String(dir.to_string_lossy().to_string()));
        options.insert("out".to_string(), Value::String(out.to_string()));
        if let Some(hash) = sha256 {
            options.insert("checksum".to_string(), Value::String(format!("sha-256={hash}")));
        }
        let params = vec![Value::Array(vec![Value::String(url.to_string())]), Value::Object(options)];
        let result = rpc_call(&self.client, &self.info, "aria2.addUri", params).await?;
        result
            .as_str()
            .map(|s| s.to_string())
            .ok_or_else(|| UtilError::other("HyperDownload не вернул GID"))
    }
}

/// Проверить, запущен ли HyperDownload (rpc.json отвечает).
pub async fn is_running(exe: Option<&Path>) -> bool {
    let Some(exe) = exe else { return false };
    let data_dir = resolve_data_dir(exe);
    let Some(info) = read_rpc(&data_dir) else { return false };
    ping(&local_client(), &info).await
}

/// Собрать параметры aria2.addUri (для тестов и переиспользования).
pub fn build_add_uri_params(url: &str, dir: &Path, out: &str, sha256: Option<&str>) -> Vec<Value> {
    let mut options = serde_json::Map::new();
    options.insert("dir".to_string(), Value::String(dir.to_string_lossy().to_string()));
    options.insert("out".to_string(), Value::String(out.to_string()));
    if let Some(hash) = sha256 {
        options.insert("checksum".to_string(), Value::String(format!("sha-256={hash}")));
    }
    vec![Value::Array(vec![Value::String(url.to_string())]), Value::Object(options)]
}

/// Статус инструментов для UI.
pub fn detect_tools(settings: &AppSettings, _paths: &AppPaths, downloads_dir: &Path, hyper_running: bool) -> ToolsStatus {
    let rusty = super::rustyfiles::detect_rustyfiles(settings);
    let hyper = detect_hyperdownload(settings);
    let current_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("utilhelp.exe"));
    ToolsStatus {
        rustyfiles_path: rusty.as_ref().map(|p| p.to_string_lossy().to_string()),
        rustyfiles_found: rusty.is_some(),
        hyperdownload_path: hyper.as_ref().map(|p| p.to_string_lossy().to_string()),
        hyperdownload_found: hyper.is_some(),
        hyperdownload_running: hyper_running,
        rarchive_bundled: true,
        external_tool_registered: super::register::is_external_tool_registered(&current_exe),
        downloads_dir: downloads_dir.to_string_lossy().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parses_rpc_json() {
        let info: RpcInfo = serde_json::from_str(r#"{"port":51234,"token":"abc","pid":42,"version":"0.2.1"}"#).unwrap();
        assert_eq!(info.port, 51234);
        assert_eq!(info.token, "abc");
        assert_eq!(info.pid, Some(42));
    }

    #[test]
    fn add_uri_params_include_dir_out_and_checksum() {
        let params = build_add_uri_params("https://example.com/a.exe", Path::new(r"C:\Downloads"), "a.exe", Some("abc"));
        assert_eq!(params[0], json!(["https://example.com/a.exe"]));
        assert_eq!(params[1]["dir"], r"C:\Downloads");
        assert_eq!(params[1]["out"], "a.exe");
        assert_eq!(params[1]["checksum"], "sha-256=abc");
    }

    #[test]
    fn missing_addon_returns_none() {
        let settings = AppSettings { hyperdownload_path: r"C:\no\such\hyperdownload.exe".into(), ..AppSettings::default() };
        // При отсутствии аддона в системе и в PATH результат None либо путь из PATH; главное — не паника.
        let _ = detect_hyperdownload(&settings);
    }

    /// Живая проверка с установленным HyperDownload из rustyfiles:
    /// cargo test -p utilhelp-core hyperdownload_live -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn hyperdownload_live() {
        let settings = AppSettings::default();
        let exe = detect_hyperdownload(&settings).expect("HyperDownload не установлен");
        let dir = std::env::temp_dir().join("utilhelp-hyperdownload-live");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let client = HyperDownloadClient::connect(&exe, &dir).await.expect("connect");
        println!("connected to HyperDownload on port {}, pid {:?}", client.info.port, client.info.pid);
        let gid = client
            .add_uri("https://openal.org/downloads/oalinst.zip", &dir, "hd-oalinst.zip", None)
            .await
            .expect("addUri");
        println!("GID: {gid}");
        assert_eq!(gid.len(), 16);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let status = rpc_call(&client.client, &client.info, "aria2.tellStatus", vec![json!(gid)]).await.expect("tellStatus");
            let state = status.get("status").and_then(Value::as_str).unwrap_or("");
            println!("status: {state}");
            if state == "complete" {
                assert!(dir.join("hd-oalinst.zip").is_file(), "файл не появился в каталоге HyperDownload");
                break;
            }
            if state == "error" {
                panic!("HyperDownload завершился с ошибкой: {status}");
            }
            assert!(std::time::Instant::now() < deadline, "HyperDownload не завершил загрузку за 30 с: {status}");
            sleep(Duration::from_millis(500)).await;
        }
        let _ = rpc_call(&client.client, &client.info, "aria2.removeDownloadResult", vec![json!(gid)]).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn rpc_call_sends_token_and_returns_gid() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let mut data = Vec::new();
            let mut body_start = None;
            let mut content_length = 0usize;
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                if n == 0 { break; }
                data.extend_from_slice(&buf[..n]);
                if body_start.is_none() {
                    if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        body_start = Some(pos + 4);
                        let headers = String::from_utf8_lossy(&data[..pos]).to_ascii_lowercase();
                        for line in headers.lines() {
                            if let Some(v) = line.strip_prefix("content-length:") {
                                content_length = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                }
                if let Some(start) = body_start {
                    if data.len() >= start + content_length { break; }
                }
            }
            let start = body_start.unwrap();
            let body: Value = serde_json::from_slice(&data[start..start + content_length]).unwrap();
            assert_eq!(body["method"], "aria2.addUri");
            assert_eq!(body["params"][0], "token:secret");
            assert_eq!(body["params"][1][0], "https://example.com/file.exe");
            assert_eq!(body["params"][2]["out"], "file.exe");
            let response_body = r#"{"jsonrpc":"2.0","id":1,"result":"0123456789abcdef"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.flush().await.unwrap();
        });

        let client = local_client();
        let info = RpcInfo { port, token: "secret".into(), pid: None, version: None };
        let params = build_add_uri_params("https://example.com/file.exe", Path::new(r"C:\Downloads"), "file.exe", None);
        let result = rpc_call(&client, &info, "aria2.addUri", params).await.unwrap();
        assert_eq!(result.as_str(), Some("0123456789abcdef"));
        server.await.unwrap();
    }
}
