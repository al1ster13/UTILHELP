// CLI-аргументы UTILHELP. Используются как при первом запуске, так и во втором экземпляре.
use std::path::PathBuf;
use utilhelp_core::CliCommand;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliAction {
    /// Открыть GUI; при необходимости сразу выполнить команду.
    Gui { initial: Option<CliCommand> },
    /// Открыть путь в rustyfiles без окна.
    Open(CliCommand),
    RegisterIntegration,
    UnregisterIntegration,
    Help,
    Version,
    Invalid(String),
}

/// Разбор аргументов без имени exe.
pub fn parse_args(args: &[String]) -> CliAction {
    if args.is_empty() {
        return CliAction::Gui { initial: None };
    }
    let first = args[0].trim();
    match first {
        "--help" | "-h" => CliAction::Help,
        "--version" | "-V" => CliAction::Version,
        "--register-integration" => CliAction::RegisterIntegration,
        "--unregister-integration" => CliAction::UnregisterIntegration,
        "--open" => match args.get(1) {
            Some(path) => CliAction::Open(CliCommand::Open { path: absolute_path(path) }),
            None => CliAction::Invalid("--open требует путь".to_string()),
        },
        "--folder" => match args.get(1) {
            Some(path) => CliAction::Gui { initial: Some(CliCommand::Folder { path: absolute_path(path) }) },
            None => CliAction::Invalid("--folder требует путь".to_string()),
        },
        "--download" => match args.get(1) {
            Some(url) => CliAction::Gui { initial: Some(CliCommand::Download { url: url.clone() }) },
            None => CliAction::Invalid("--download требует URL".to_string()),
        },
        other if other.starts_with('-') => CliAction::Invalid(format!("неизвестный аргумент: {other}")),
        path => CliAction::Gui { initial: Some(CliCommand::Folder { path: absolute_path(path) }) },
    }
}

/// Привести путь к абсолютному относительно текущего каталога (важно для `utilhelp .`).
pub fn absolute_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let path = PathBuf::from(trimmed);
    let absolute = if path.is_absolute() {
        path
    } else {
        std::env::current_dir().map(|cwd| cwd.join(&path)).unwrap_or(path)
    };
    // Убираем `.` и `..` без требования существования файла.
    normalize_path(&absolute).to_string_lossy().to_string()
}

fn normalize_path(path: &std::path::Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_args_opens_gui() {
        assert_eq!(parse_args(&[]), CliAction::Gui { initial: None });
    }

    #[test]
    fn parses_folder_download_open() {
        let parsed = parse_args(&args(&["--folder", r"C:\Downloads\UHDOWNLOAD"]));
        assert_eq!(
            parsed,
            CliAction::Gui { initial: Some(CliCommand::Folder { path: r"C:\Downloads\UHDOWNLOAD".into() }) }
        );
        let parsed = parse_args(&args(&["--download", "https://example.com/a.exe"]));
        assert_eq!(
            parsed,
            CliAction::Gui { initial: Some(CliCommand::Download { url: "https://example.com/a.exe".into() }) }
        );
        let parsed = parse_args(&args(&["--open", r"C:\Windows"]));
        assert_eq!(parsed, CliAction::Open(CliCommand::Open { path: r"C:\Windows".into() }));
    }

    #[test]
    fn parses_positional_folder_and_integration_flags() {
        let parsed = parse_args(&args(&[r"D:\Games"]));
        assert_eq!(parsed, CliAction::Gui { initial: Some(CliCommand::Folder { path: r"D:\Games".into() }) });
        assert_eq!(parse_args(&args(&["--register-integration"])), CliAction::RegisterIntegration);
        assert_eq!(parse_args(&args(&["--unregister-integration"])), CliAction::UnregisterIntegration);
        assert_eq!(parse_args(&args(&["--help"])), CliAction::Help);
        assert!(matches!(parse_args(&args(&["--bogus"])), CliAction::Invalid(_)));
        assert!(matches!(parse_args(&args(&["--folder"])), CliAction::Invalid(_)));
    }

    #[test]
    fn relative_dot_becomes_absolute() {
        let p = absolute_path(".");
        assert!(PathBuf::from(&p).is_absolute());
        assert!(!p.ends_with('.'));
    }
}
