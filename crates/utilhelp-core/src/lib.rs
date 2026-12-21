//! Ядро UTILHELP: каталог, Auto-Discovery, системный сканер, загрузки,
//! библиотека, новости, обновления и интеграции с rustyfiles.
//! Не зависит от Tauri и может тестироваться отдельно.

pub mod autostart;
pub mod catalog;
pub mod discovery;
pub mod downloads;
pub mod driver_updates;
pub mod error;
pub mod events;
#[cfg(windows)]
pub mod integrations;
pub mod library;
pub mod model;
pub mod news;
pub mod paths;
#[cfg(windows)]
pub mod scan;
#[cfg(windows)]
pub mod service;
pub mod settings;
pub mod updates;
pub mod util;
pub mod version;

pub use error::{Result, UtilError};
pub use events::{AppEvent, CliCommand, EventBus};
pub use model::*;
pub use paths::AppPaths;
pub use settings::AppSettings;
