//! Windows-прослойка к Windows Update Agent через встроенный PowerShell helper.
//! `Search` запускается без прав администратора, `Apply` — elevated через UAC.

use super::{HelperStateFile, RawWuaUpdate, SearchFile, is_valid_wua_guid};
use crate::util::atomic_write;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::io::Write as IoWrite;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::process::Command;
use tokio::sync::oneshot;

/// Не показывать окно консоли PowerShell.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SCRIPT_SOURCE: &str = include_str!("wua_helper.ps1");
const SEARCH_TIMEOUT: Duration = Duration::from_secs(120);
/// Ожидание подключения клиента к pipe после старта скрипта (UAC + старт PS + первый статус).
const PIPE_CONNECT_TIMEOUT: Duration = Duration::from_secs(300);
const APPLY_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// Лимит одной строки JSON в pipe (защита от бесконечного потока мусора).
const MAX_PIPE_LINE_BYTES: usize = 64 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(200);
/// Код выхода elevated-обёртки при отказе UAC или ошибке запуска.
const EXIT_UAC_DENIED: i32 = 2;

/// Уникальный суффикс для временных файлов (процесс + время + счётчик).
fn unique_suffix() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!(
        "{}-{}-{}",
        std::process::id(),
        millis,
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

/// Записать встроенный helper в `data_dir/driver_updates/wua_helper.ps1` (UTF-8 с BOM,
/// чтобы PowerShell 5.1 правильно читал русские строки).
fn ensure_helper_script(data_dir: &Path) -> Result<PathBuf, String> {
    let dir = data_dir.join("driver_updates");
    let path = dir.join("wua_helper.ps1");
    let script = SCRIPT_SOURCE.trim_start_matches('\u{feff}');
    let mut bytes = Vec::with_capacity(script.len() + 3);
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(script.as_bytes());
    atomic_write(&path, &bytes)
        .map_err(|e| format!("Не удалось записать WUA helper: {e}"))?;
    Ok(path)
}

/// Прочитать текстовый файл без BOM. `None`, если файла нет или он ещё не дописан.
fn read_text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|text| text.trim_start_matches('\u{feff}').to_string())
}

/// Экранирование строки для одинарных кавычек PowerShell.
fn ps_single_quote(value: &str) -> String {
    value.replace('\'', "''")
}

/// Текст helper-скрипта без блока `param(...)`: параметры задаются переменными
/// встроенного prelude, чтобы elevated-процесс не исполнял файл из user-writable каталога.
fn script_body_without_params(source: &str) -> &str {
    const BODY_MARKER: &str = "# UTILHELP_HELPER_BODY";
    let normalized = source.trim_start_matches('\u{feff}');
    if let Some(idx) = normalized.find(BODY_MARKER) {
        return normalized[idx + BODY_MARKER.len()..].trim_start_matches(['\r', '\n']);
    }
    let Some(start) = normalized.find("param(") else {
        return normalized;
    };
    let mut offset = 0usize;
    let mut param_end = None;
    for line in normalized.split_inclusive('\n') {
        offset += line.len();
        if offset > start && line.trim_end_matches(['\r', '\n']).trim() == ")" {
            param_end = Some(offset);
            break;
        }
    }
    match param_end {
        Some(end) => normalized[end..].trim_start_matches(['\r', '\n']),
        None => normalized,
    }
}

/// gzip + Base64: inline-скрипт для elevated `-EncodedCommand` умещается в лимит командной строки.
fn gzip_base64(text: &str) -> Result<String, String> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(text.as_bytes())
        .map_err(|e| format!("Не удалось упаковать WUA helper: {e}"))?;
    let bytes = encoder
        .finish()
        .map_err(|e| format!("Не удалось упаковать WUA helper: {e}"))?;
    Ok(base64_encode(&bytes))
}

/// Loader для elevated Apply: распаковывает встроенный helper вместе с inline job JSON.
/// Скрипт, задание и канал статуса передаются в командной строке; elevated-процесс
/// не читает и не пишет файлы в user-writable каталогах.
fn build_apply_loader(job_json: &str, pipe_name: &str) -> Result<String, String> {
    let body = script_body_without_params(SCRIPT_SOURCE);
    let job_b64 = base64_encode(job_json.as_bytes());
    let prelude = format!(
        "$ErrorActionPreference = 'Stop'\n$Mode = 'Apply'\n$OutputFile = ''\n$JobFile = ''\n$JobJson = [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{job_b64}'))\n$StateFile = ''\n$PipeName = '{}'\n",
        ps_single_quote(pipe_name),
    );
    let payload = format!("{prelude}{body}");
    let packed = gzip_base64(&payload)?;
    Ok(format!(
        "$ErrorActionPreference='Stop'; try {{ $raw=[Convert]::FromBase64String('{packed}'); $ms=New-Object System.IO.MemoryStream(,$raw); $gz=New-Object System.IO.Compression.GZipStream($ms,[System.IO.Compression.CompressionMode]::Decompress); $sr=New-Object System.IO.StreamReader($gz,[System.Text.Encoding]::UTF8); $code=$sr.ReadToEnd(); Invoke-Expression $code }} catch {{ exit 1 }}"
    ))
}

/// Elevated-обёртка: `Start-Process -Verb RunAs` с inline loader через `-EncodedCommand`.
/// Base64 состоит только из безопасных символов и передаётся в одинарных кавычках.
fn build_elevated_wrapper(loader_encoded: &str) -> String {
    format!(
        "try {{ $ps = Join-Path $env:SystemRoot 'System32\\WindowsPowerShell\\v1.0\\powershell.exe'; $p = Start-Process -FilePath $ps -Verb RunAs -ArgumentList @('-NoProfile','-NonInteractive','-WindowStyle','Hidden','-EncodedCommand','{loader_encoded}') -PassThru -Wait -WindowStyle Hidden; exit $p.ExitCode }} catch {{ exit 2 }}"
    )
}

/// Кодирование в Base64 (без внешних зависимостей).
fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Кодирование строки в UTF-16LE Base64 для `-EncodedCommand`.
fn encode_utf16le_base64(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    base64_encode(&bytes)
}

/// Поиск доступных драйверных обновлений Windows Update (без прав администратора).
pub async fn search_driver_updates(
    data_dir: &Path,
    cache_dir: &Path,
) -> Result<Vec<RawWuaUpdate>, String> {
    let script = ensure_helper_script(data_dir)?;
    let out_dir = cache_dir.join("driver_updates");
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Не удалось создать каталог кэша WUA: {e}"))?;
    let out_file = out_dir.join(format!("search-{}.json", unique_suffix()));
    let _ = std::fs::remove_file(&out_file);

    let mut command = Command::new("powershell.exe");
    command
        .arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-WindowStyle")
        .arg("Hidden")
        .arg("-File")
        .arg(&script)
        .arg("-Mode")
        .arg("Search")
        .arg("-OutputFile")
        .arg(&out_file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Поиск непривилегированный: при отмене/закрытии приложения процесс не должен висеть.
        .kill_on_drop(true)
        .creation_flags(CREATE_NO_WINDOW);

    let mut child = command
        .spawn()
        .map_err(|e| format!("Не удалось запустить PowerShell для поиска обновлений: {e}"))?;

    let status = match tokio::time::timeout(SEARCH_TIMEOUT, child.wait()).await {
        Ok(result) => result.map_err(|e| format!("Ошибка ожидания WUA helper: {e}"))?,
        Err(_) => {
            let _ = child.kill().await;
            let _ = std::fs::remove_file(&out_file);
            return Err("Поиск обновлений Windows Update превысил таймаут 120 с".to_string());
        }
    };

    let text = match read_text(&out_file) {
        Some(text) => text,
        None => {
            let _ = std::fs::remove_file(&out_file);
            let code = status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "неизвестен".to_string());
            return Err(format!(
                "WUA helper не создал файл результата поиска (код выхода {code})"
            ));
        }
    };
    let _ = std::fs::remove_file(&out_file);

    let file: SearchFile = serde_json::from_str(&text)
        .map_err(|e| format!("Некорректный JSON от WUA helper: {e}"))?;
    if !file.ok {
        let message = file
            .error
            .filter(|e| !e.trim().is_empty())
            .unwrap_or_else(|| "Windows Update вернул ошибку поиска".to_string());
        return Err(message);
    }
    Ok(file.updates)
}

/// Пакетное скачивание и установка обновлений WUA через elevated helper (UAC).
/// `targets` — пары `(id пункта, GUID обновления WUA)`.
/// `on_state` вызывается при каждом изменении state-файла helper.
pub async fn apply_driver_updates<F: FnMut(&HelperStateFile) + Send>(
    data_dir: &Path,
    cache_dir: &Path,
    job_id: &str,
    targets: &[(String, String)],
    mut on_state: F,
) -> Result<(), String> {
    let _ = (data_dir, cache_dir);
    for (_, guid) in targets {
        if !is_valid_wua_guid(guid.trim()) {
            return Err(format!(
                "Некорректный идентификатор обновления Windows Update: {guid}"
            ));
        }
    }
    if targets.is_empty() {
        return Ok(());
    }

    let safe_job: String = job_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let request_items: Vec<serde_json::Value> = targets
        .iter()
        .map(|(id, guid)| {
            serde_json::json!({
                "id": id,
                "update_id": guid.trim().to_ascii_lowercase(),
            })
        })
        .collect();
    let job_json = serde_json::to_string(&serde_json::json!({ "items": request_items }))
        .map_err(|e| format!("Не удалось сформировать задание WUA: {e}"))?;

    // Скрипт и список GUID встраиваются в elevated-команду, а статус идёт в локальный
    // named pipe, который слушает Rust. Elevated-процесс не исполняет и не пишет файлы
    // в user-writable каталогах (нет TOCTOU с подменой скрипта/задания/junction).
    let pipe_short = format!("utilhelp-wua-{safe_job}-{}", unique_suffix());
    let pipe_full = format!(r"\\.\pipe\{pipe_short}");
    let server = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&pipe_full)
        .map_err(|e| format!("Не удалось создать канал статуса WUA: {e}"))?;
    let loader = build_apply_loader(&job_json, &pipe_short)?;
    let loader_encoded = encode_utf16le_base64(&loader);
    if loader_encoded.len() > 30_000 {
        return Err(
            "Слишком много выбранных обновлений Windows Update за один раз. Сократите выбор и повторите."
                .to_string(),
        );
    }
    let wrapper = build_elevated_wrapper(&loader_encoded);

    let mut command = Command::new("powershell.exe");
    command
        .arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-Command")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

    let mut child = command
        .spawn()
        .map_err(|e| format!("Не удалось запустить WUA helper с правами администратора: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let mut bytes = wrapper.into_bytes();
        bytes.push(b'\n');
        if let Err(e) = stdin.write_all(&bytes).await {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(format!("Не удалось передать WUA helper: {e}"));
        }
        let _ = stdin.shutdown().await;
    }

    let (tx, mut rx) = oneshot::channel();
    let connect_task = tokio::spawn(async move {
        let result = tokio::time::timeout(PIPE_CONNECT_TIMEOUT, server.connect()).await;
        let mapped = match result {
            Ok(inner) => inner,
            Err(_) => Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "таймаут 5 минут ожидания подключения к каналу статуса WUA",
            )),
        };
        let _ = tx.send((mapped, server));
    });

    let mut connected_server = None;
    let mut exit_status: Option<std::process::ExitStatus> = None;
    loop {
        tokio::select! {
            biased;
            msg = &mut rx => {
                match msg {
                    Ok((Ok(()), srv)) => {
                        connected_server = Some(srv);
                        break;
                    }
                    Ok((Err(e), _)) => {
                        connect_task.abort();
                        // До подключения pipe elevated-установка ещё не началась: снимаем локальный wrapper.
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        return Err(format!("Ошибка подключения канала статуса WUA: {e}"));
                    }
                    Err(_) => {
                        connect_task.abort();
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        return Err("Задача канала статуса WUA завершилась".to_string());
                    }
                }
            }
            _ = tokio::time::sleep(POLL_INTERVAL) => {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        exit_status = Some(status);
                        break;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        connect_task.abort();
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        return Err(format!("Ошибка ожидания WUA helper: {e}"));
                    }
                }
            }
        }
    }
    if connected_server.is_none() {
        connect_task.abort();
    }

    let mut final_state: Option<HelperStateFile> = None;
    if let Some(srv) = connected_server {
        // Общий 20-минутный лимит установки отсчитывается с момента установки pipe-соединения.
        let started = Instant::now();
        let mut reader = BufReader::new(srv);
        // read_until НЕ cancel-safe при очистке буфера между вызовами: копим байты в одном Vec
        // и вырезаем из него только целиком полученные строки с '\n'.
        let mut pending: Vec<u8> = Vec::with_capacity(8192);
        let mut chunk = [0u8; 8192];
        loop {
            let read_result = tokio::select! {
                biased;
                res = tokio::io::AsyncReadExt::read(&mut reader, &mut chunk) => Some(res),
                _ = tokio::time::sleep(POLL_INTERVAL) => None,
            };
            if let Some(res) = read_result {
                match res {
                    Ok(0) => {
                        // Pipe закрылся: дочитываем возможную последнюю строку без '\n'.
                        let tail = String::from_utf8_lossy(&pending);
                        let trimmed = tail.trim();
                        if !trimmed.is_empty()
                            && let Ok(state) = serde_json::from_str::<HelperStateFile>(trimmed) {
                                final_state = Some(state.clone());
                                on_state(&state);
                            }
                        break;
                    }
                    Ok(n) => {
                        pending.extend_from_slice(&chunk[..n]);
                        if pending.len() > MAX_PIPE_LINE_BYTES
                            && !pending[..MAX_PIPE_LINE_BYTES].contains(&b'\n')
                        {
                            return Err("Строка статуса WUA helper превышает допустимый размер (64 КБ)".to_string());
                        }
                        while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                            let line_bytes: Vec<u8> = pending.drain(..=pos).collect();
                            let text = String::from_utf8_lossy(&line_bytes);
                            let trimmed = text.trim();
                            if let Ok(state) = serde_json::from_str::<HelperStateFile>(trimmed) {
                                final_state = Some(state.clone());
                                on_state(&state);
                            }
                        }
                    }
                    Err(e) => {
                        return Err(format!("Ошибка чтения канала статуса WUA: {e}"));
                    }
                }
            }
            if exit_status.is_none() {
                match child.try_wait() {
                    Ok(Some(status)) => exit_status = Some(status),
                    Ok(None) => {}
                    Err(e) => return Err(format!("Ошибка ожидания WUA helper: {e}")),
                }
            }
            if started.elapsed() >= APPLY_TIMEOUT {
                // Helper не убиваем: прерывать начатую установку Windows Update нельзя.
                return Err("Установка обновлений Windows Update превысила таймаут 20 минут".to_string());
            }
        }
        if exit_status.is_none() {
            match tokio::time::timeout(Duration::from_secs(15), child.wait()).await {
                Ok(Ok(status)) => exit_status = Some(status),
                Ok(Err(e)) => return Err(format!("Ошибка ожидания WUA helper: {e}")),
                Err(_) => {}
            }
        }
    }

    match exit_status.and_then(|s| s.code()) {
        Some(EXIT_UAC_DENIED) => Err(
            "Не удалось получить права администратора: запрос UAC отклонён или доступ запрещён"
                .to_string(),
        ),
        Some(0) => match final_state {
            Some(state) if state.finished => {
                if let Some(error) = state.error.filter(|e| !e.trim().is_empty()) {
                    Err(error)
                } else {
                    Ok(())
                }
            }
            Some(_) => Err("WUA helper завершился до окончания установки обновлений".to_string()),
            None => Err("WUA helper завершился, но не передал статус".to_string()),
        },
        Some(other) => {
            if let Some(error) = final_state
                .as_ref()
                .and_then(|s| s.error.as_ref())
                .filter(|e| !e.trim().is_empty())
            {
                Err(error.clone())
            } else {
                Err(format!(
                    "WUA helper завершился с ошибкой (код выхода {other})"
                ))
            }
        }
        None => Err("WUA helper завершился аварийно без кода выхода".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppPaths;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(encode_utf16le_base64("A"), "QQA=");
    }

    fn decode_base64(input: &str) -> Vec<u8> {
        const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let mut buffer = 0u32;
        let mut bits = 0u32;
        for byte in input.bytes() {
            if byte == b'=' {
                break;
            }
            let Some(value) = TABLE.iter().position(|&c| c == byte) else {
                continue;
            };
            buffer = (buffer << 6) | value as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buffer >> bits) as u8);
                buffer &= (1 << bits) - 1;
            }
        }
        out
    }

    fn loader_payload(loader: &str) -> String {
        use flate2::read::GzDecoder;
        use std::io::Read as IoRead;
        let packed = loader
            .split("FromBase64String('")
            .nth(1)
            .and_then(|rest| rest.split("')").next())
            .expect("base64 в loader");
        let packed_bytes = decode_base64(packed);
        let mut decoder = GzDecoder::new(&packed_bytes[..]);
        let mut text = String::new();
        decoder.read_to_string(&mut text).expect("gzip loader");
        text
    }

    #[test]
    fn apply_loader_embeds_script_and_job_in_command_line() {
        let job_json = r#"{"items":[{"id":"wua:11111111-1111-1111-1111-111111111111","update_id":"11111111-1111-1111-1111-111111111111"}]}"#;
        let pipe_name = "utilhelp-wua-test-pipe";
        let loader = build_apply_loader(job_json, pipe_name).unwrap();
        let payload = loader_payload(&loader);
        assert!(payload.contains("$Mode = 'Apply'"));
        assert!(payload.contains("Invoke-Apply"));
        assert!(payload.contains("$StateFile = ''"));
        assert!(payload.contains("$PipeName = 'utilhelp-wua-test-pipe'"));
        assert!(payload.contains("FromBase64String('"));
        assert!(payload.contains(&base64_encode(job_json.as_bytes())));
        assert!(!payload.trim_start().starts_with("param("));
        assert!(payload.trim_start().starts_with("$ErrorActionPreference = 'Stop'"));
        assert!(!payload.contains("request.json"));
        assert!(!payload.contains("status.json"));
        assert!(!loader.contains("wua_helper.ps1"));
        // Никаких записей в файловую систему elevated-процесс не делает: только pipe.
        assert!(payload.contains("NamedPipeClientStream"));

        let loader_encoded = encode_utf16le_base64(&loader);
        let wrapper = build_elevated_wrapper(&loader_encoded);
        assert!(wrapper.contains("-Verb RunAs"));
        assert!(wrapper.contains("-PassThru -Wait -WindowStyle Hidden"));
        assert!(wrapper.contains("-EncodedCommand','"));
        assert!(wrapper.contains("catch { exit 2 }"));
        assert!(wrapper.contains("exit $p.ExitCode"));
        // Длина командной строки elevated PowerShell: loader_encoded в лимите Windows.
        assert!(loader_encoded.len() < 30_000, "loader_encoded len={}", loader_encoded.len());
    }

    /// Live-проверка inline-loader + named pipe без UAC: пустой список безопасен.
    /// cargo test -p utilhelp-core wua_inline_loader_empty_live -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn wua_inline_loader_empty_live() {
        use tokio::io::AsyncBufReadExt;
        let pipe_short = format!("utilhelp-wua-loader-{}", unique_suffix());
        let pipe_full = format!(r"\\.\pipe\{pipe_short}");
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&pipe_full)
            .expect("named pipe server");
        let loader = build_apply_loader(r#"{"items":[]}"#, &pipe_short).expect("loader");
        let mut command = Command::new("powershell.exe");
        command
            .arg("-NoProfile")
            .arg("-NonInteractive")
            .arg("-Command")
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn().expect("запуск loader");
        if let Some(mut stdin) = child.stdin.take() {
            let mut bytes = loader.into_bytes();
            bytes.push(b'\n');
            stdin.write_all(&bytes).await.unwrap();
            let _ = stdin.shutdown().await;
        }
        tokio::time::timeout(Duration::from_secs(60), server.connect())
            .await
            .expect("подключение loader к pipe не зависло")
            .expect("loader подключился к pipe");
        let mut lines = BufReader::new(server).lines();
        let mut final_state: Option<HelperStateFile> = None;
        while let Ok(Some(line)) = lines.next_line().await {
            if let Ok(state) = serde_json::from_str::<HelperStateFile>(&line) {
                final_state = Some(state);
            }
        }
        let status = child.wait().await.unwrap();
        assert!(status.success(), "loader завершился с кодом {:?}", status.code());
        let state = final_state.expect("loader передал статус через pipe");
        assert!(state.finished);
        assert!(state.error.is_none());
        assert!(state.items.is_empty());
    }

    /// Безопасный live-тест Apply с пустым списком (без UAC и без установки):
    /// cargo test -p utilhelp-core wua_apply_empty_live -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn wua_apply_empty_live() {
        let root = std::env::temp_dir().join(format!("utilhelp-wua-empty-{}", unique_suffix()));
        let paths = AppPaths::for_root(&root);
        let script = ensure_helper_script(&paths.data_dir).expect("helper script");
        let job_dir = paths.data_dir.join("driver_updates").join("jobs").join("empty");
        std::fs::create_dir_all(&job_dir).unwrap();
        let job_file = job_dir.join("request.json");
        let state_file = job_dir.join("status.json");
        std::fs::write(&job_file, r#"{"items":[]}"#).unwrap();
        let _ = std::fs::remove_file(&state_file);

        let status = Command::new("powershell.exe")
            .arg("-NoProfile")
            .arg("-NonInteractive")
            .arg("-ExecutionPolicy")
            .arg("Bypass")
            .arg("-WindowStyle")
            .arg("Hidden")
            .arg("-File")
            .arg(&script)
            .arg("-Mode")
            .arg("Apply")
            .arg("-JobFile")
            .arg(&job_file)
            .arg("-StateFile")
            .arg(&state_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .await
            .expect("запуск helper Apply с пустым списком");
        assert!(status.success(), "helper завершился с кодом {:?}", status.code());
        let text = read_text(&state_file).expect("state-файл helper");
        let state: HelperStateFile = serde_json::from_str(&text).expect("JSON state-файла");
        assert!(state.finished);
        assert!(state.error.is_none());
        assert!(state.items.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    #[ignore]
    async fn wua_search_live() {
        let root = std::env::temp_dir().join(format!("utilhelp-wua-live-{}", unique_suffix()));
        let paths = AppPaths::for_root(&root);
        let result = search_driver_updates(&paths.data_dir, &paths.cache_dir).await;
        let _ = std::fs::remove_dir_all(&root);
        let updates = result.expect("WUA Search должен завершиться без ошибки");
        println!("WUA live: найдено обновлений: {}", updates.len());
        for update in &updates {
            let parsed = super::super::parse_wua_title(&update.title);
            let normalized = super::super::normalize_wua_update(update, &[]);
            println!(
                "  - {} | provider={:?} | driver_class={:?} | model={:?} | size={:?} | parsed={:?} | kind={:?}",
                update.title,
                update.provider,
                update.driver_class,
                update.model,
                update.size_bytes,
                parsed,
                normalized.as_ref().map(|i| i.kind.as_str()),
            );
        }
    }
}
