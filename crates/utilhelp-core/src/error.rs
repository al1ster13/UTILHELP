use std::fmt;

/// Общий тип ошибок ядра. Tauri-команды преобразуют его в строку.
#[derive(Debug, thiserror::Error)]
pub enum UtilError {
    #[error("Ошибка ввода-вывода: {0}")]
    Io(#[from] std::io::Error),
    #[error("Ошибка JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Ошибка сети: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Некорректный URL: {0}")]
    InvalidUrl(String),
    #[error("Не найдено: {0}")]
    NotFound(String),
    #[error("Ошибка данных: {0}")]
    Data(String),
    /// Операция уже выполняется другим заданием (обновление каталога и т. п.).
    #[error("{0} уже выполняется")]
    Busy(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, UtilError>;

impl UtilError {
    pub fn other(message: impl fmt::Display) -> Self {
        Self::Other(message.to_string())
    }
}
