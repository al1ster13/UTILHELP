use crate::error::{Result, UtilError};
use crate::model::{LibraryFile, LibraryListing, LibraryStats};
use crate::util::{atomic_write, now_iso, path_within, sanitize_filename};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

/// Сериализует read-modify-write `downloads.json` между потоками и задачами.
static METADATA_LOCK: Mutex<()> = Mutex::new(());

fn lock_metadata() -> MutexGuard<'static, ()> {
    METADATA_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Запись метаданных downloads.json в каталоге загрузок.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibraryMeta {
    pub filename: String,
    #[serde(default)]
    pub item_id: Option<String>,
    #[serde(default)]
    pub item_name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub downloaded_at: String,
    #[serde(default)]
    pub size: u64,
}

pub const METADATA_FILE: &str = "downloads.json";

/// Список файлов библиотеки: реальные файлы + метаданные. Служебные файлы скрыты.
/// Каталог не создаётся: если его нет, возвращается пустой список.
pub fn list_library(dir: &Path) -> LibraryListing {
    let meta = load_metadata(dir);
    let mut files = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()) else { continue };
            if !is_visible_library_file(&name) {
                continue;
            }
            let Ok(stat) = entry.metadata() else { continue };
            if !stat.is_file() {
                continue;
            }
            let size = stat.len();
            let modified = stat.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let modified_at = chrono::DateTime::<chrono::Local>::from(modified)
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            let info = meta.get(&name.to_ascii_lowercase());
            let kind = classify_file(&name).to_string();
            let extractable = is_extractable(&name);
            files.push(LibraryFile {
                filename: name.clone(),
                path: path.to_string_lossy().to_string(),
                size,
                modified_at,
                kind,
                item_id: info.and_then(|m| m.item_id.clone()),
                item_name: info.and_then(|m| m.item_name.clone()),
                version: info.and_then(|m| m.version.clone()),
                source: info.and_then(|m| m.source.clone()),
                sha256: info.and_then(|m| m.sha256.clone()),
                downloaded_at: info.map(|m| m.downloaded_at.clone()).filter(|s| !s.is_empty()),
                extractable,
            });
        }
    }
    files.sort_by(|a, b| b.modified_at.cmp(&a.modified_at).then(a.filename.to_lowercase().cmp(&b.filename.to_lowercase())));
    let total_bytes = files.iter().map(|f| f.size).sum();
    LibraryListing {
        dir: dir.to_string_lossy().to_string(),
        stats: LibraryStats { files: files.len(), total_bytes },
        files,
    }
}

fn is_visible_library_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower == METADATA_FILE || lower.ends_with(".uhpart") || lower.ends_with(".uhpart.meta") || lower.ends_with(".tmp") {
        return false;
    }
    if lower.starts_with('.') {
        return false;
    }
    true
}

pub fn classify_file(name: &str) -> &'static str {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "exe" | "msi" | "msix" | "appx" | "msp" | "bat" | "cmd" => "installer",
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "tgz" | "txz" | "tbz2" | "zst" | "iso" => "archive",
        "txt" | "md" | "pdf" | "doc" | "docx" | "rtf" | "json" | "xml" => "document",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" => "image",
        _ => "other",
    }
}

pub fn is_extractable(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".zip") || lower.ends_with(".7z") || lower.ends_with(".rar")
}

pub fn is_installer_filename(name: &str) -> bool {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "exe" | "msi" | "msix" | "appx" | "msp")
}

/// Авто-запуск в пакетном обновлении драйверов разрешён только для `.exe`/`.msi`.
pub fn is_batch_installer_filename(name: &str) -> bool {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "exe" | "msi")
}

pub fn load_metadata(dir: &Path) -> HashMap<String, LibraryMeta> {
    let mut out = HashMap::new();
    let path = dir.join(METADATA_FILE);
    let Ok(text) = std::fs::read_to_string(path) else { return out };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return out };
    let Some(arr) = value.as_array() else { return out };
    for entry in arr {
        // Старый формат downloads.json: original_name, file_type, download_date, file_size строкой.
        if entry.get("original_name").is_some() && entry.get("item_name").is_none() {
            let Some(filename) = entry.get("filename").and_then(|v| v.as_str()) else { continue };
            let meta = LibraryMeta {
                filename: filename.to_string(),
                item_id: None,
                item_name: entry.get("original_name").and_then(|v| v.as_str()).map(|s| s.to_string()),
                version: None,
                source: entry.get("file_type").and_then(|v| v.as_str()).map(|s| s.to_string()),
                sha256: None,
                downloaded_at: entry.get("download_date").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                size: 0,
            };
            out.insert(filename.to_ascii_lowercase(), meta);
            continue;
        }
        // Новый формат.
        if let Ok(meta) = serde_json::from_value::<LibraryMeta>(entry.clone())
            && !meta.filename.is_empty() {
                out.insert(meta.filename.to_ascii_lowercase(), meta);
            }
    }
    out
}

pub fn save_metadata(dir: &Path, map: &HashMap<String, LibraryMeta>) -> Result<()> {
    let _guard = lock_metadata();
    save_metadata_locked(dir, map)
}

fn save_metadata_locked(dir: &Path, map: &HashMap<String, LibraryMeta>) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut list: Vec<&LibraryMeta> = map.values().collect();
    list.sort_by_key(|a| a.filename.to_lowercase());
    let json = serde_json::to_vec_pretty(&list)?;
    atomic_write(&dir.join(METADATA_FILE), &json)?;
    Ok(())
}

/// Добавить или обновить запись о скачанном файле.
pub fn record_download(dir: &Path, meta: &LibraryMeta) -> Result<()> {
    let _guard = lock_metadata();
    std::fs::create_dir_all(dir)?;
    let mut map = load_metadata(dir);
    map.insert(meta.filename.to_ascii_lowercase(), meta.clone());
    save_metadata_locked(dir, &map)
}

/// Удалить один файл из библиотеки. Имя проверяется от path traversal.
pub fn delete_library_file(dir: &Path, filename: &str) -> Result<()> {
    let _guard = lock_metadata();
    let safe = safe_library_name(filename)?;
    let path = dir.join(&safe);
    if !path_within(dir, &path) {
        return Err(UtilError::other("путь выходит за пределы каталога загрузок"));
    }
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    let mut map = load_metadata(dir);
    map.remove(&safe.to_ascii_lowercase());
    save_metadata_locked(dir, &map)?;
    Ok(())
}

/// Удалить файлы библиотеки, записанные UTILHELP в `downloads.json`.
/// Чужие файлы в каталоге и служебные `.uhpart` не трогаются. Записи, чьи файлы
/// удалить не удалось, сохраняются в метаданных.
pub fn delete_all_library_files(dir: &Path) -> Result<usize> {
    let _guard = lock_metadata();
    if !dir.is_dir() {
        return Ok(0);
    }
    let mut deleted = 0usize;
    let mut remaining = HashMap::new();
    for (key, meta) in load_metadata(dir) {
        let Ok(safe) = safe_library_name(&meta.filename) else {
            remaining.insert(key, meta);
            continue;
        };
        let path = dir.join(&safe);
        if !path_within(dir, &path) {
            remaining.insert(key, meta);
            continue;
        }
        if path.exists() {
            match std::fs::remove_file(&path) {
                Ok(()) => deleted += 1,
                Err(_) => {
                    remaining.insert(key, meta);
                    continue;
                }
            }
        }
        // Файл удалён или уже отсутствует — запись о нём больше не нужна.
    }
    save_metadata_locked(dir, &remaining)?;
    Ok(deleted)
}

pub(crate) fn safe_library_name(filename: &str) -> Result<String> {
    let trimmed = filename.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
    {
        return Err(UtilError::other(format!("недопустимое имя файла: {filename}")));
    }
    let safe = sanitize_filename(trimmed, "file.bin");
    if safe != trimmed {
        return Err(UtilError::other(format!("недопустимое имя файла: {filename}")));
    }
    Ok(safe)
}

/// Запуск установщика или открытие файла. MSI запускается через msiexec.
pub fn launch_file(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(UtilError::NotFound(format!("файл не найден: {}", path.display())));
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
        cmd.spawn().map_err(|e| UtilError::other(format!("не удалось запустить msiexec: {e}")))?;
        return Ok(());
    }
    open::that_detached(path).map_err(|e| UtilError::other(format!("не удалось открыть файл: {e}")))
}

/// Запуск `.exe`/`.msi` с ожиданием завершения процесса (до `timeout`).
/// Возвращает код выхода установщика (`0` — успех, `3010` — успех с перезагрузкой).
/// Процесс при таймауте не убивается принудительно, чтобы не повредить установку драйвера.
pub async fn install_file_and_wait(path: &Path, timeout: std::time::Duration) -> Result<u32> {
    if !path.is_file() {
        return Err(UtilError::NotFound(format!("файл не найден: {}", path.display())));
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut command = match ext.as_str() {
        "msi" => {
            let mut cmd = tokio::process::Command::new("msiexec.exe");
            cmd.arg("/i").arg(path);
            cmd
        }
        "exe" => tokio::process::Command::new(path),
        _ => {
            return Err(UtilError::other(format!(
                "автоматический запуск не поддерживается для расширения .{ext}"
            )))
        }
    };
    #[cfg(windows)]
    if ext == "msi" {
        // Скрываем только консоль msiexec — окно прогресса MSI остаётся видимым.
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| UtilError::other(format!("не удалось запустить установщик: {e}")))?;
    match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(status)) => Ok(status.code().map(|c| c as u32).unwrap_or(u32::MAX)),
        Ok(Err(err)) => Err(UtilError::other(format!("ошибка ожидания установщика: {err}"))),
        Err(_) => Err(UtilError::other("превышено время ожидания завершения установщика")),
    }
}

pub fn meta_for_download(
    filename: &str,
    item_id: Option<&str>,
    item_name: &str,
    version: Option<&str>,
    source: Option<&str>,
    sha256: Option<&str>,
    size: u64,
) -> LibraryMeta {
    LibraryMeta {
        filename: filename.to_string(),
        item_id: item_id.map(|s| s.to_string()),
        item_name: Some(item_name.to_string()),
        version: version.map(|s| s.to_string()),
        source: source.map(|s| s.to_string()),
        sha256: sha256.map(|s| s.to_string()),
        downloaded_at: now_iso(),
        size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("uh-library-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_only_real_files_and_merges_metadata() {
        let dir = temp_dir("list");
        std::fs::write(dir.join("ChromeSetup.exe"), b"12345").unwrap();
        std::fs::write(dir.join("app.zip"), b"123").unwrap();
        std::fs::write(dir.join("ChromeSetup.exe.uhpart"), b"partial").unwrap();
        std::fs::write(dir.join("notes.txt"), b"hello").unwrap();
        record_download(
            &dir,
            &meta_for_download("ChromeSetup.exe", Some("chrome"), "Google Chrome", Some("159.0"), Some("winget"), Some(&"a".repeat(64)), 5),
        )
        .unwrap();
        let listing = list_library(&dir);
        assert_eq!(listing.stats.files, 3);
        assert_eq!(listing.stats.total_bytes, 5 + 3 + 5);
        assert!(!listing.files.iter().any(|f| f.filename.ends_with(".uhpart")));
        assert!(!listing.files.iter().any(|f| f.filename == METADATA_FILE));
        let chrome = listing.files.iter().find(|f| f.filename == "ChromeSetup.exe").unwrap();
        assert_eq!(chrome.item_id.as_deref(), Some("chrome"));
        assert_eq!(chrome.kind, "installer");
        assert_eq!(chrome.version.as_deref(), Some("159.0"));
        let zip = listing.files.iter().find(|f| f.filename == "app.zip").unwrap();
        assert!(zip.extractable);
        assert_eq!(zip.kind, "archive");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn parses_legacy_downloads_json() {
        let dir = temp_dir("legacy");
        std::fs::write(dir.join("old.exe"), b"x").unwrap();
        std::fs::write(
            dir.join(METADATA_FILE),
            r#"[{"filename":"old.exe","original_name":"Old App","file_type":"program","download_date":"2026-01-01 10:00:00","file_size":"1.0 МБ"}]"#,
        )
        .unwrap();
        let listing = list_library(&dir);
        let f = listing.files.iter().find(|f| f.filename == "old.exe").unwrap();
        assert_eq!(f.item_name.as_deref(), Some("Old App"));
        assert_eq!(f.downloaded_at.as_deref(), Some("2026-01-01 10:00:00"));
        assert_eq!(f.source.as_deref(), Some("program"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn delete_rejects_traversal_and_removes_metadata() {
        let dir = temp_dir("delete");
        std::fs::write(dir.join("a.exe"), b"x").unwrap();
        record_download(&dir, &meta_for_download("a.exe", None, "A", None, None, None, 1)).unwrap();
        assert!(delete_library_file(&dir, "../outside.exe").is_err());
        assert!(delete_library_file(&dir, "sub\\a.exe").is_err());
        assert!(delete_library_file(&dir, "C:\\Windows\\a.exe").is_err());
        delete_library_file(&dir, "a.exe").unwrap();
        assert!(!dir.join("a.exe").exists());
        assert!(load_metadata(&dir).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn delete_all_removes_only_metadata_owned_files_and_keeps_foreign_files() {
        let dir = temp_dir("deleteall");
        std::fs::write(dir.join("a.exe"), b"x").unwrap();
        std::fs::write(dir.join("b.zip"), b"y").unwrap();
        std::fs::write(dir.join("c.uhpart"), b"z").unwrap();
        std::fs::write(dir.join("foreign.txt"), b"keep").unwrap();
        record_download(&dir, &meta_for_download("a.exe", None, "A", None, None, None, 1)).unwrap();
        record_download(&dir, &meta_for_download("b.zip", None, "B", None, None, None, 1)).unwrap();
        let deleted = delete_all_library_files(&dir).unwrap();
        assert_eq!(deleted, 2);
        assert!(!dir.join("a.exe").exists());
        assert!(!dir.join("b.zip").exists());
        assert!(dir.join("foreign.txt").exists(), "файл вне downloads.json удалять нельзя");
        assert!(dir.join("c.uhpart").exists());
        assert!(dir.join(METADATA_FILE).exists());
        assert!(load_metadata(&dir).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn list_library_does_not_create_missing_directory() {
        let root = std::env::temp_dir().join(format!("uh-library-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let missing = root.join("nope");
        let listing = list_library(&missing);
        assert!(listing.files.is_empty());
        assert!(!missing.exists(), "листинг не должен создавать каталог");
    }

    #[test]
    fn concurrent_record_download_does_not_lose_entries() {
        let dir = temp_dir("concurrent-meta");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(12));
        let mut threads = Vec::new();
        for i in 0..12 {
            let dir = dir.clone();
            let barrier = barrier.clone();
            threads.push(std::thread::spawn(move || {
                barrier.wait();
                let name = format!("app-{i}.exe");
                record_download(&dir, &meta_for_download(&name, None, &name, None, None, None, 1)).unwrap();
            }));
        }
        for thread in threads {
            thread.join().unwrap();
        }
        let map = load_metadata(&dir);
        assert_eq!(map.len(), 12, "параллельные записи не должны терять метаданные: {:?}", map.keys().collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(dir);
    }
}
