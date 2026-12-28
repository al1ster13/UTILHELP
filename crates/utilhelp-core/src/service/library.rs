use super::*;

impl AppService {
    pub fn library_list(&self) -> LibraryListing {
        list_library(&self.library_dir())
    }

    /// Задать каталог библиотеки (override). Разрешена только существующая папка.
    pub fn library_set_dir(&self, dir: Option<String>) -> Result<LibraryListing> {
        let new_override = match dir {
            Some(d) => {
                let trimmed = d.trim().trim_matches('"').trim().to_string();
                if trimmed.is_empty() {
                    None
                } else {
                    let path = PathBuf::from(trimmed);
                    if !path.is_dir() {
                        return Err(UtilError::NotFound(format!("папка не найдена: {}", path.display())));
                    }
                    Some(path)
                }
            }
            None => None,
        };
        *self.library_override.write() = new_override;
        Ok(self.library_list())
    }

    pub fn library_delete(&self, filename: &str) -> Result<LibraryListing> {
        let dir = self.library_dir();
        crate::library::delete_library_file(&dir, filename)?;
        let listing = list_library(&dir);
        self.bus.emit(AppEvent::LibraryChanged { listing: listing.clone() });
        Ok(listing)
    }

    /// Удалить все файлы, скачанные UTILHELP, в стандартном UHDOWNLOAD.
    /// Для папки, открытой через CLI (library_override), и нестандартного каталога загрузок запрещено.
    pub fn library_delete_all(&self) -> Result<LibraryListing> {
        if self.library_override.read().is_some() {
            return Err(UtilError::other(
                "удаление всех файлов недоступно для папки, открытой через CLI",
            ));
        }
        let dir = self.library_dir();
        if !same_dir(&dir, &self.paths.default_downloads_dir) {
            return Err(UtilError::other(
                "удаление всех файлов доступно только в стандартном UHDOWNLOAD",
            ));
        }
        crate::library::delete_all_library_files(&dir)?;
        let listing = list_library(&dir);
        self.bus.emit(AppEvent::LibraryChanged { listing: listing.clone() });
        Ok(listing)
    }

    pub fn library_open(&self, filename: &str) -> Result<()> {
        let path = self.library_file_path(filename)?;
        crate::library::launch_file(&path)
    }

    fn library_file_path(&self, filename: &str) -> Result<PathBuf> {
        let safe = crate::library::safe_library_name(filename)
            .map_err(|_| UtilError::other("недопустимое имя файла"))?;
        let dir = self.library_dir();
        let path = dir.join(&safe);
        if !path_within(&dir, &path) {
            return Err(UtilError::other("недопустимый путь файла"));
        }
        if !path.is_file() {
            return Err(UtilError::NotFound(format!("файл не найден в библиотеке: {filename}")));
        }
        Ok(path)
    }

    pub fn library_reveal(&self, filename: &str) -> Result<bool> {
        let path = self.library_file_path(filename)?;
        let exe = rustyfiles::detect_rustyfiles(&self.settings.read());
        rustyfiles::reveal_file_preferred(exe.as_deref(), &path)
    }

    pub fn library_extract(&self, filename: &str) -> Result<PathBuf> {
        if self
            .extract_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(UtilError::Busy("распаковка архива".to_string()));
        }
        let _running_guard = scopeguard(&self.extract_running);
        let path = self.library_file_path(filename)?;
        let dest_root = self.library_dir().join("Extracted");
        let cancel = Arc::new(AtomicBool::new(false));
        *self.extract_cancel.lock() = Some(cancel.clone());
        struct ExtractSlotGuard<'a>(&'a Mutex<Option<Arc<AtomicBool>>>);
        impl Drop for ExtractSlotGuard<'_> {
            fn drop(&mut self) {
                *self.0.lock() = None;
            }
        }
        let _slot_guard = ExtractSlotGuard(&self.extract_cancel);
        // Уведомление показывает фронтенд после успешного ответа команды.
        rarchive_extract::extract_archive_cancellable(&path, &dest_root, cancel.as_ref())
    }

    /// Запросить отмену текущей распаковки архива. Возвращает true, если распаковка шла.
    pub fn cancel_library_extract(&self) -> bool {
        if let Some(flag) = self.extract_cancel.lock().clone() {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}
