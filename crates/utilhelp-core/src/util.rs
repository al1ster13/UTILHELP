use crate::error::{Result, UtilError};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

/// Атомарная запись: сначала во временный файл рядом, затем rename.
/// Имя временного файла уникально для каждого вызова, чтобы параллельные записи
/// не перетирали друг друга; на Windows используется атомарная замена MoveFileExW.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp = path.with_file_name(format!(
        ".{file_name}.{}.{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&tmp, bytes)?;
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let from: Vec<u16> = tmp
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let to: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let flags = windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING
            | windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH;
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), flags)
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        match std::fs::rename(&tmp, path) {
            Ok(()) => Ok(()),
            Err(err) => {
                let _ = std::fs::remove_file(&tmp);
                Err(err)
            }
        }
    }
}

pub fn now_iso() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn parse_iso_age_hours(value: &str) -> Option<f64> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|dt| {
            let now = chrono::Utc::now();
            (now - dt.with_timezone(&chrono::Utc)).num_seconds() as f64 / 3600.0
        })
}

/// Проверка, что URL можно использовать для сети: только http/https и есть хост.
pub fn validate_http_url(raw: &str) -> Result<url::Url> {
    let parsed = url::Url::parse(raw.trim()).map_err(|_| UtilError::InvalidUrl(raw.to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(UtilError::InvalidUrl(raw.to_string()));
    }
    if parsed.host_str().is_none() {
        return Err(UtilError::InvalidUrl(raw.to_string()));
    }
    Ok(parsed)
}

/// Проверка URL скачиваемого файла: HTTPS для любых хостов, HTTP — только loopback
/// (127.0.0.0/8, ::1, localhost — для локальных тестовых серверов).
pub fn validate_https_download_url(raw: &str) -> Result<url::Url> {
    let parsed = validate_http_url(raw)?;
    let allowed = match parsed.scheme() {
        "https" => true,
        "http" => match parsed.host() {
            Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        },
        _ => false,
    };
    if allowed {
        Ok(parsed)
    } else {
        Err(UtilError::InvalidUrl(raw.trim().to_string()))
    }
}

pub fn hex_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Размер в человекочитаемом виде (как в старом UTILHELP, но с корректным округлением).
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
    let mut value = bytes as f64;
    let mut idx = 0usize;
    while value >= 1024.0 && idx < UNITS.len() - 1 {
        value /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{} {}", bytes, UNITS[0])
    } else {
        format!("{value:.1} {}", UNITS[idx])
    }
}

pub fn clean_quoted(value: &str) -> String {
    value.trim().trim_matches('"').trim().to_string()
}

pub fn normalize_sha256(value: &str) -> Option<String> {
    let lower = value.trim().to_ascii_lowercase();
    let without_prefix = lower.strip_prefix("sha256:").unwrap_or(lower.as_str()).trim();
    if without_prefix.len() == 64 && without_prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(without_prefix.to_string())
    } else {
        None
    }
}

/// Безопасное имя файла: без путей, управляющих символов и зарезервированных имён Windows.
pub fn sanitize_filename(input: &str, fallback: &str) -> String {
    let base = input.rsplit(['/', '\\']).next().unwrap_or("");
    let mut out: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\' | '#'))
        .collect();
    out = out.trim().trim_matches('.').trim().to_string();
    if out.is_empty() || out == "." || out == ".." {
        out = fallback.to_string();
    }
    // Зарезервированные имена устройств Windows.
    let stem_upper = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem_upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    );
    if reserved {
        out = format!("_{out}");
    }
    // Ограничение длины с сохранением расширения (расширение не длиннее 21 символа с точкой).
    if out.chars().count() > 150 {
        let ext_raw = Path::new(&out).extension().and_then(|e| e.to_str()).unwrap_or("");
        let ext: String = if ext_raw.is_empty() {
            String::new()
        } else {
            let head: String = ext_raw.chars().take(20).collect();
            format!(".{head}")
        };
        let budget = 150usize.saturating_sub(ext.chars().count());
        let raw_stem = Path::new(&out)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("file");
        let stem: String = raw_stem.chars().take(budget).collect();
        let mut combined = format!("{stem}{ext}");
        combined = combined.trim_end_matches(' ').to_string();
        if combined.ends_with('.') {
            combined.pop();
        }
        out = if combined.is_empty() { "file".to_string() } else { combined };
    }
    if !out.contains('.') {
        // Если расширение не определено, оставляем как есть; резолверы обычно дают .exe/.msi.
    }
    out
}

/// Подобрать свободное имя в каталоге: file.exe → file (2).exe.
pub fn unique_path(dir: &Path, filename: &str) -> std::path::PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    for index in 2..10_000 {
        let candidate = dir.join(format!("{stem} ({index}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem} (new){ext}"))
}

/// Проверка, что путь находится внутри каталога (защита от path traversal).
pub fn path_within(root: &Path, candidate: &Path) -> bool {
    let Ok(root_canon) = root.canonicalize() else { return false };
    // Для ещё не существующего файла канонизируем ближайшего существующего родителя.
    let mut probe = candidate.to_path_buf();
    let mut tail = Vec::new();
    while !probe.exists() {
        let Some(name) = probe.file_name().map(|n| n.to_os_string()) else { return false };
        tail.push(name);
        let Some(parent) = probe.parent() else { return false };
        probe = parent.to_path_buf();
    }
    let Ok(mut canon) = probe.canonicalize() else { return false };
    for part in tail.into_iter().rev() {
        canon.push(part);
    }
    canon.starts_with(&root_canon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_dangerous_names() {
        assert_eq!(sanitize_filename("../../evil.exe", "fallback.exe"), "evil.exe");
        assert_eq!(sanitize_filename("C:\\Windows\\System32\\cmd.exe", "fallback.exe"), "cmd.exe");
        assert_eq!(sanitize_filename("..", "fallback.exe"), "fallback.exe");
        assert_eq!(sanitize_filename("CON.exe", "fallback.exe"), "_CON.exe");
        assert_eq!(sanitize_filename("nul", "fallback.exe"), "_nul");
        assert_eq!(sanitize_filename("a<b>c:d\"e|f?g*h.exe", "fallback.exe"), "abcdefgh.exe");
        assert_eq!(sanitize_filename("file.exe?token=1#frag", "fallback.exe"), "file.exetoken=1frag");
        assert_eq!(sanitize_filename("file.exe", "fallback.exe"), "file.exe");
        assert!(sanitize_filename(&"x".repeat(300), "fallback.exe").chars().count() <= 150);
    }

    #[test]
    fn sanitize_long_extension_and_unicode_do_not_panic() {
        let long_ext = format!("a.{}", "x".repeat(300));
        let out = sanitize_filename(&long_ext, "fallback.exe");
        assert!(out.chars().count() <= 150, "len = {}", out.chars().count());
        assert!(out.starts_with("a.x"), "сохраняется начало расширения: {out}");
        assert!(!out.ends_with(' ') && !out.ends_with('.'));

        let emoji = format!("{}.exe", "🚀".repeat(300));
        let out = sanitize_filename(&emoji, "fallback.exe");
        assert!(out.chars().count() <= 150);
        assert!(out.ends_with(".exe"));

        assert_eq!(sanitize_filename("CON.exe", "fallback.exe"), "_CON.exe");
        let mixed_case_hash = format!("Sha256:{}", "B".repeat(64));
        assert_eq!(normalize_sha256(&mixed_case_hash), Some("b".repeat(64)));
    }

    #[test]
    fn https_download_url_allows_only_https_or_loopback_http() {
        assert!(validate_https_download_url("https://example.com/a.exe").is_ok());
        assert!(validate_https_download_url("http://127.0.0.1:8080/a.exe").is_ok());
        assert!(validate_https_download_url("http://localhost:8080/a.exe").is_ok());
        assert!(validate_https_download_url("http://[::1]:8080/a.exe").is_ok());
        assert!(validate_https_download_url("http://example.com/a.exe").is_err());
        assert!(validate_https_download_url("http://192.168.1.10/a.exe").is_err());
        assert!(validate_https_download_url("file:///C:/a.exe").is_err());
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(512), "512 Б");
        assert_eq!(format_size(1536), "1.5 КБ");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 МБ");
    }

    #[test]
    fn validates_urls() {
        assert!(validate_http_url("https://example.com/a.exe").is_ok());
        assert!(validate_http_url("http://example.com/a.exe").is_ok());
        assert!(validate_http_url("file:///C:/a.exe").is_err());
        assert!(validate_http_url("javascript:alert(1)").is_err());
        assert!(validate_http_url("not a url").is_err());
    }

    #[test]
    fn normalizes_hashes() {
        let h = "A".repeat(64);
        assert_eq!(normalize_sha256(&format!("sha256:{}", h.to_lowercase())), Some("a".repeat(64)));
        assert_eq!(normalize_sha256("abc"), None);
    }

    #[test]
    fn checks_path_within() {
        let root = std::env::temp_dir().join(format!("uh-path-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        assert!(path_within(&root, &root.join("sub").join("new.txt")));
        assert!(!path_within(&root, &root.join("..").join("outside.txt")));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn picks_unique_path() {
        let root = std::env::temp_dir().join(format!("uh-unique-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.exe"), b"x").unwrap();
        assert_eq!(unique_path(&root, "a.exe").file_name().unwrap(), "a (2).exe");
        let _ = std::fs::remove_dir_all(root);
    }
}
