use crate::error::{Result, UtilError};
use rarchive::{Archive, Entry, Sink};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Максимальное число элементов архива (защита от архивов с миллионами файлов).
pub const MAX_ARCHIVE_ENTRIES: usize = 10_000;
/// Максимальный суммарный распакованный размер — 2 ГиБ.
pub const MAX_ARCHIVE_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Максимальный размер одного файла — 1 ГиБ.
pub const MAX_ARCHIVE_FILE_BYTES: u64 = 1024 * 1024 * 1024;
/// Допустимый коэффициент сжатия (распакованный размер / сжатый).
pub const MAX_ARCHIVE_COMPRESSION_RATIO: f64 = 200.0;

#[derive(Clone, Copy, Debug)]
struct ExtractLimits {
    max_entries: usize,
    max_total_bytes: u64,
    max_file_bytes: u64,
    max_compression_ratio: f64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_ARCHIVE_ENTRIES,
            max_total_bytes: MAX_ARCHIVE_TOTAL_BYTES,
            max_file_bytes: MAX_ARCHIVE_FILE_BYTES,
            max_compression_ratio: MAX_ARCHIVE_COMPRESSION_RATIO,
        }
    }
}

/// Распаковать ZIP/7z/RAR через rarchive в новый подкаталог `<dest_root>/<stem>`.
/// Защита от path traversal: компоненты `..`, абсолютные пути и ссылки отклоняются.
pub fn extract_archive(archive_path: &Path, dest_root: &Path) -> Result<PathBuf> {
    let cancel = AtomicBool::new(false);
    extract_archive_cancellable(archive_path, dest_root, &cancel)
}

/// То же, что `extract_archive`, но с внешним флагом отмены: при `cancel = true`
/// распаковка прерывается, частично распакованный каталог удаляется.
pub fn extract_archive_cancellable(
    archive_path: &Path,
    dest_root: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    extract_with_limits(archive_path, dest_root, cancel, ExtractLimits::default())
}

fn extract_with_limits(
    archive_path: &Path,
    dest_root: &Path,
    cancel: &AtomicBool,
    limits: ExtractLimits,
) -> Result<PathBuf> {
    if cancel.load(Ordering::Relaxed) {
        return Err(UtilError::other("распаковка отменена"));
    }
    if !archive_path.is_file() {
        return Err(UtilError::NotFound(format!("архив не найден: {}", archive_path.display())));
    }
    let password = std::env::var("RARCHIVE_PASSWORD").ok().filter(|s| !s.is_empty());
    let archive = Archive::open_with_password(archive_path, password.as_deref())
        .map_err(|e| UtilError::other(format!("rarchive: не удалось открыть архив: {e}")))?;
    if let Some((entry, err)) = archive.unsupported() {
        return Err(UtilError::other(format!(
            "rarchive: элемент «{}» не поддерживается: {err}",
            entry.name
        )));
    }
    if archive.needs_password() && password.is_none() {
        return Err(UtilError::other(
            "архив защищён паролем. Задайте переменную окружения RARCHIVE_PASSWORD и повторите.",
        ));
    }
    if password.is_some() {
        archive
            .verify_password()
            .map_err(|e| UtilError::other(format!("rarchive: неверный пароль: {e}")))?;
    }

    std::fs::create_dir_all(dest_root)?;
    let stem = archive_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| crate::util::sanitize_filename(s, "archive"))
        .unwrap_or_else(|| "archive".to_string());
    let dest = create_unique_dir(dest_root, &stem)?;
    let archive_size = std::fs::metadata(archive_path).map(|m| m.len()).unwrap_or(0);

    let mut sink = FsSink {
        root: dest.clone(),
        current: None,
        limits,
        entries_seen: 0,
        total_declared: 0,
        total_written: 0,
        current_written: 0,
        archive_size,
        cancel,
    };
    let result = archive
        .extract(&mut sink)
        .map_err(|e| UtilError::other(format!("rarchive: ошибка распаковки: {e}")));
    drop(sink);
    if let Err(err) = result {
        // Новый каталог создан нами — убираем частично распакованное.
        let _ = std::fs::remove_dir_all(&dest);
        if cancel.load(Ordering::Relaxed) {
            return Err(UtilError::other("распаковка отменена"));
        }
        return Err(err);
    }
    Ok(dest)
}

/// Атомарно резервирует новый каталог `<root>/<stem>`, `<root>/<stem> (2)` и т. д.
fn create_unique_dir(root: &Path, stem: &str) -> std::io::Result<PathBuf> {
    for i in 0..10_000u32 {
        let name = if i == 0 {
            stem.to_string()
        } else {
            format!("{stem} ({})", i + 1)
        };
        let candidate = root.join(name);
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "не удалось подобрать свободное имя каталога",
    ))
}

/// Безопасный относительный путь элемента архива. None — элемент нужно пропустить/отклонить.
pub fn safe_relative_path(name: &str) -> Option<PathBuf> {
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        // Двоеточие в первом компоненте — буква диска или ADS.
        if part.contains(':') || part.contains('\0') {
            return None;
        }
        let mut comps = Path::new(part).components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(seg)), None) => out.push(seg),
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() { None } else { Some(out) }
}

fn limit_error(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn cancelled_error() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "распаковка отменена")
}

struct FsSink<'a> {
    root: PathBuf,
    current: Option<File>,
    limits: ExtractLimits,
    entries_seen: usize,
    total_declared: u64,
    total_written: u64,
    current_written: u64,
    archive_size: u64,
    cancel: &'a AtomicBool,
}

impl Sink for FsSink<'_> {
    fn begin(&mut self, entry: &Entry) -> io::Result<bool> {
        self.current = None;
        if self.cancel.load(Ordering::Relaxed) {
            return Err(cancelled_error());
        }
        self.entries_seen += 1;
        if self.entries_seen > self.limits.max_entries {
            return Err(limit_error("слишком много файлов в архиве"));
        }
        // Ссылки пропускаем: они могут указывать за пределы каталога распаковки.
        if entry.is_link {
            return Ok(false);
        }
        let Some(rel) = safe_relative_path(&entry.name) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("недопустимый путь в архиве: {}", entry.name),
            ));
        };
        let target = self.root.join(rel);
        if entry.is_dir {
            std::fs::create_dir_all(&target)?;
            return Ok(false);
        }
        if entry.size > self.limits.max_file_bytes {
            return Err(limit_error("файл в архиве слишком большой"));
        }
        self.total_declared = self
            .total_declared
            .checked_add(entry.size)
            .ok_or_else(|| limit_error("размер архива переполнен"))?;
        if self.total_declared > self.limits.max_total_bytes {
            return Err(limit_error("суммарный размер архива превышает лимит"));
        }
        // Коэффициент сжатия: защита от zip bomb. Для solid-архивов packed_size может
        // повторять размер общего блока, поэтому дополнительно проверяем по размеру файла архива.
        if entry.size > 0 && entry.packed_size > 0 {
            let ratio = entry.size as f64 / entry.packed_size as f64;
            if ratio > self.limits.max_compression_ratio {
                return Err(limit_error("подозрительный коэффициент сжатия"));
            }
        }
        if self.archive_size > 0 && self.total_declared > 1024 * 1024 {
            let ratio = self.total_declared as f64 / self.archive_size as f64;
            if ratio > self.limits.max_compression_ratio {
                return Err(limit_error("подозрительный коэффициент сжатия архива"));
            }
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = File::create(&target)?;
        self.current = Some(file);
        self.current_written = 0;
        Ok(true)
    }

    fn data(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(cancelled_error());
        }
        if let Some(file) = &mut self.current {
            let add = bytes.len() as u64;
            self.current_written = self
                .current_written
                .checked_add(add)
                .ok_or_else(|| limit_error("размер файла переполнен"))?;
            self.total_written = self
                .total_written
                .checked_add(add)
                .ok_or_else(|| limit_error("суммарный размер переполнен"))?;
            if self.current_written > self.limits.max_file_bytes {
                return Err(limit_error("файл в архиве превысил лимит размера"));
            }
            if self.total_written > self.limits.max_total_bytes {
                return Err(limit_error("суммарный размер архива превысил лимит"));
            }
            file.write_all(bytes)?;
        }
        Ok(())
    }

    fn end(&mut self, _entry: &Entry) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(cancelled_error());
        }
        self.current = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("uh-rarchive-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write_zip(path: &Path, files: &[(&str, &[u8])], compression: zip::CompressionMethod) {
        let file = File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default().compression_method(compression);
        for (name, data) in files {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        assert_eq!(safe_relative_path("folder/file.txt"), Some(PathBuf::from("folder").join("file.txt")));
        assert_eq!(safe_relative_path("folder\\file.txt"), Some(PathBuf::from("folder").join("file.txt")));
        assert_eq!(safe_relative_path("./a/b.txt"), Some(PathBuf::from("a").join("b.txt")));
        assert_eq!(safe_relative_path("../evil.txt"), None);
        assert_eq!(safe_relative_path("a/../../evil.txt"), None);
        assert_eq!(safe_relative_path("C:\\Windows\\evil.txt"), None);
        assert_eq!(safe_relative_path("/etc/passwd"), None);
        assert_eq!(safe_relative_path("a/b:c.txt"), None);
        assert_eq!(safe_relative_path(""), None);
    }

    #[test]
    fn non_archive_returns_error() {
        let root = temp_root("bad");
        let fake = root.join("not-an-archive.zip");
        std::fs::write(&fake, b"this is not an archive").unwrap();
        let err = extract_archive(&fake, &root.join("out")).unwrap_err();
        assert!(err.to_string().contains("rarchive"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn extracts_zip_archive() {
        let root = temp_root("zip");
        let zip_path = root.join("sample.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            writer.add_directory("docs/", options).unwrap();
            writer.start_file("docs/hello.txt", options).unwrap();
            writer.write_all(b"hello utilhelp").unwrap();
            writer.start_file("../evil.txt", options).unwrap();
            writer.write_all(b"evil").unwrap();
            writer.finish().unwrap();
        }
        // Архив с "../evil.txt" должен быть отклонён целиком, без выхода за пределы каталога.
        let result = extract_archive(&zip_path, &root.join("out"));
        assert!(result.is_err(), "архив с path traversal должен отклоняться");
        assert!(!root.join("evil.txt").exists());

        // Безопасный архив распаковывается.
        let safe_zip = root.join("safe.zip");
        {
            let file = File::create(&safe_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            writer.add_directory("docs/", options).unwrap();
            writer.start_file("docs/hello.txt", options).unwrap();
            writer.write_all(b"hello utilhelp").unwrap();
            writer.finish().unwrap();
        }
        let dest = extract_archive(&safe_zip, &root.join("out")).unwrap();
        assert_eq!(std::fs::read_to_string(dest.join("docs").join("hello.txt")).unwrap(), "hello utilhelp");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_too_many_entries_and_oversized_files() {
        let root = temp_root("limits");
        let many = root.join("many.zip");
        write_zip(
            &many,
            &[("a.txt", b"a"), ("b.txt", b"b"), ("c.txt", b"c")],
            zip::CompressionMethod::Stored,
        );
        let out = root.join("out");
        let cancel = AtomicBool::new(false);
        let limits = ExtractLimits { max_entries: 2, ..ExtractLimits::default() };
        let err = extract_with_limits(&many, &out, &cancel, limits).unwrap_err();
        assert!(err.to_string().contains("много файлов"), "{err}");
        assert!(!out.join("many").exists(), "частично распакованное должно удаляться");

        let big = root.join("big.zip");
        write_zip(&big, &[("big.bin", &[0u8; 100])], zip::CompressionMethod::Stored);
        let limits = ExtractLimits { max_file_bytes: 50, ..ExtractLimits::default() };
        let err = extract_with_limits(&big, &out, &cancel, limits).unwrap_err();
        assert!(err.to_string().contains("слишком большой"), "{err}");

        let limits = ExtractLimits { max_total_bytes: 50, max_file_bytes: 1000, ..ExtractLimits::default() };
        let err = extract_with_limits(&big, &out, &cancel, limits).unwrap_err();
        assert!(err.to_string().contains("суммарный размер"), "{err}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_suspicious_compression_ratio() {
        let root = temp_root("ratio");
        let bomb = root.join("zeros.zip");
        let zeros = vec![0u8; 256 * 1024];
        write_zip(&bomb, &[("zeros.bin", &zeros)], zip::CompressionMethod::Deflated);
        let out = root.join("out");
        let err = extract_archive(&bomb, &out).unwrap_err();
        assert!(err.to_string().contains("коэффициент сжатия"), "{err}");
        assert!(!out.join("zeros").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cancellation_aborts_and_cleans_destination() {
        let root = temp_root("cancel");
        let zip_path = root.join("safe.zip");
        write_zip(&zip_path, &[("a.txt", b"hello")], zip::CompressionMethod::Stored);
        let out = root.join("out");
        let cancel = AtomicBool::new(true);
        let err = extract_archive_cancellable(&zip_path, &out, &cancel).unwrap_err();
        assert!(err.to_string().contains("отменена"), "{err}");
        assert!(!out.join("safe").exists());
        let _ = std::fs::remove_dir_all(root);
    }
}
