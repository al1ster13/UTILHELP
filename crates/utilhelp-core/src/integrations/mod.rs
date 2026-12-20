//! Интеграции с rustyfiles, HyperDownload, rarchive и внешним инструментом UTILHELP.

pub mod hyperdownload;
pub mod rarchive_extract;
pub mod register;
pub mod rustyfiles;

use crate::error::{Result, UtilError};
use crate::util::validate_http_url;

/// Открыть URL в браузере по умолчанию (только http/https).
pub fn open_url(url: &str) -> Result<()> {
    validate_http_url(url)?;
    open::that_detached(url).map_err(|e| UtilError::other(format!("не удалось открыть ссылку: {e}")))
}
