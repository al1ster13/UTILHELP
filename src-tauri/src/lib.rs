mod background;
mod cli;
mod commands;
mod tray;

use cli::CliAction;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use utilhelp_core::events::AppEvent;
use utilhelp_core::integrations::{register, rustyfiles};
use utilhelp_core::service::AppService;
use utilhelp_core::settings::AppSettings;
use utilhelp_core::{AppPaths, CliCommand};

/// Точка входа. Разбирает CLI до запуска GUI; тяжёлые headless-режимы не создают окно.
pub fn run() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    // Флаг тихого старта (используется автозапуском и установщиком): окно остаётся скрытым в трее.
    let start_minimized = raw_args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--minimized" | "--background"));
    let args: Vec<String> = raw_args
        .into_iter()
        .filter(|arg| !matches!(arg.as_str(), "--minimized" | "--background"))
        .collect();
    match cli::parse_args(&args) {
        CliAction::Help => {
            print_help();
        }
        CliAction::Version => {
            println!("UTILHELP {}", env!("CARGO_PKG_VERSION"));
        }
        CliAction::RegisterIntegration => {
            let exe = match std::env::current_exe() {
                Ok(exe) => exe,
                Err(err) => {
                    eprintln!("Не удалось определить путь exe: {err}");
                    return;
                }
            };
            match register::register_external_tool(&exe) {
                Ok(()) => println!("UTILHELP зарегистрирован как внешний инструмент: {}", exe.display()),
                Err(err) => eprintln!("Ошибка регистрации: {err}"),
            }
        }
        CliAction::UnregisterIntegration => match register::unregister_external_tool() {
            Ok(()) => println!("Регистрация UTILHELP как внешнего инструмента удалена"),
            Err(err) => eprintln!("Ошибка: {err}"),
        },
        CliAction::Open(command) => {
            if let Err(err) = open_headless(&command) {
                eprintln!("{err}");
            }
        }
        CliAction::Invalid(message) => {
            eprintln!("UTILHELP: {message}. Используйте --help.");
        }
        CliAction::Gui { initial } => {
            run_gui(initial, start_minimized);
        }
    }
}

fn print_help() {
    println!(
        "UTILHELP {version} — помощник Windows\n\n\
         Использование:\n  \
         utilhelp                       открыть окно\n  \
         utilhelp <папка>               открыть папку в библиотеке\n  \
         utilhelp --folder <папка>      открыть папку в библиотеке\n  \
         utilhelp --download <url>      скачать файл в UHDOWNLOAD\n  \
         utilhelp --open <путь>         открыть папку/файл в rustyfiles\n  \
         utilhelp --register-integration   зарегистрировать инструмент в HKCU\n  \
         utilhelp --unregister-integration удалить регистрацию\n  \
         utilhelp --minimized           запустить скрыто в системном трее\n  \
         utilhelp --version | --help\n",
        version = env!("CARGO_PKG_VERSION")
    );
}

/// Открыть путь без GUI (CLI `--open`).
fn open_headless(command: &CliCommand) -> Result<(), String> {
    let CliCommand::Open { path } = command else {
        return Ok(());
    };
    let p = PathBuf::from(path);
    if !p.exists() {
        return Err(format!("Путь не найден: {path}"));
    }
    let settings = AppSettings::load(&AppPaths::discover());
    let exe = rustyfiles::detect_rustyfiles(&settings);
    if p.is_dir() {
        rustyfiles::open_folder_preferred(exe.as_deref(), &p).map_err(|e| e.to_string())?;
    } else if let Some(exe) = exe {
        rustyfiles::select_file_in_rustyfiles(&exe, &p).map_err(|e| e.to_string())?;
    } else {
        open::that_detached(&p).map_err(|e| format!("Не удалось открыть путь: {e}"))?;
    }
    Ok(())
}

/// Команда CLI для второго экземпляра: `--open` тоже сохраняется как CliCommand::Open.
fn command_from_args(args: &[String]) -> CliCommand {
    let filtered: Vec<String> = args
        .iter()
        .filter(|arg| !matches!(arg.as_str(), "--minimized" | "--background"))
        .cloned()
        .collect();
    match cli::parse_args(&filtered) {
        CliAction::Gui { initial: Some(cmd) } => cmd,
        CliAction::Open(cmd) => cmd,
        _ => CliCommand::Show,
    }
}

fn run_gui(initial: Option<CliCommand>, start_minimized: bool) {
    let initial_for_setup = initial.clone();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // Второй экземпляр: показываем окно и передаём команду первому.
            let args: Vec<String> = argv.into_iter().skip(1).collect();
            let start_minimized = args
                .iter()
                .any(|arg| matches!(arg.as_str(), "--minimized" | "--background"));
            let command = command_from_args(&args);
            // Сохраняем команду в pending_cli: если фронтенд ещё не подписан на события,
            // он заберёт её при bootstrap. Обработанная команда снимается из очереди в handle_cli.
            if let Some(state) = app.try_state::<Arc<AppService>>() {
                let service = state.inner().clone();
                if !matches!(command, CliCommand::Show) {
                    service.set_pending_cli(command.clone());
                }
                if matches!(command, CliCommand::Open { .. }) {
                    // --open фронтенд не обрабатывает: открываем путь сразу в ядре.
                    let open_command = command.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = service.handle_cli(open_command).await;
                    });
                }
            }
            let _ = app.emit("utilhelp://event", AppEvent::CliCommand { command: command.clone() });
            // Повторный тихий запуск (например, автозапуск) не должен выдёргивать окно из трея.
            if start_minimized && matches!(command, CliCommand::Show) {
                return;
            }
            tray::show_main_window(app);
        }))
        .setup(move |app| {
            let handle = app.handle().clone();
            // Инициализация синхронная и без сетевых пингов: окно показывается сразу.
            let service = AppService::new(env!("CARGO_PKG_VERSION"));
            app.manage(service.clone());

            // Системный трей, перехват закрытия в трей и фоновая проверка обновлений.
            tray::setup(app, &service)?;
            tray::setup_window_events(&handle, service.clone());
            background::spawn_scheduler(handle.clone(), service.clone());

            // Пересылка событий ядра во фронтенд.
            let mut rx = service.bus.subscribe();
            let emit_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(event) => {
                            let _ = emit_handle.emit("utilhelp://event", &event);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            // Часть событий потеряна из-за переполнения канала. Просим фронтенд
                            // перечитать bootstrap через уже обрабатываемое событие CatalogReloaded.
                            let _ = emit_handle.emit(
                                "utilhelp://event",
                                AppEvent::CatalogReloaded { generated_at: None },
                            );
                        }
                        Err(_) => break,
                    }
                }
            });

            if let Some(cmd) = initial_for_setup.clone() {
                service.set_pending_cli(cmd);
            }

            // Окно: Mica (или плотный фон), затем показать.
            if let Some(window) = app.get_webview_window("main") {
                let (theme, mica, backdrop) = {
                    let s = service.settings.read();
                    (s.theme.clone(), s.mica, s.backdrop.clone())
                };
                commands::apply_backdrop(&window, &theme, &backdrop, mica);
                // Явно задаём иконку окна из нового PNG: панель задач не должна
                // подхватывать старую иконку из кэша проводника.
                if let Ok(icon) = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png")) {
                    let _ = window.set_icon(icon);
                }
                if !start_minimized {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }

            // Фоновые стартовые задачи запускаются независимо друг от друга:
            // новости и проверка обновлений не ждут сканирования и Auto-Discovery.
            let periodic = service.clone();
            let catalog_periodic = service.clone();
            let startup_scan = service.clone();
            tauri::async_runtime::spawn(async move {
                let settings = startup_scan.settings.read().clone();
                let _ = startup_scan.refresh_tools().await;

                if settings.auto_scan {
                    let need_scan = {
                        let scan = startup_scan.scan.read();
                        if scan.scanned_at.is_empty() {
                            true
                        } else {
                            utilhelp_core::util::parse_iso_age_hours(&scan.scanned_at)
                                .map(|hours| hours * 60.0 >= settings.scan_interval_minutes as f64)
                                .unwrap_or(true)
                        }
                    };
                    if need_scan {
                        let _ = startup_scan.scan_system().await;
                    }
                }
            });

            let startup_catalog = service.clone();
            tauri::async_runtime::spawn(async move {
                let settings = startup_catalog.settings.read().clone();
                if settings.auto_catalog_refresh {
                    // Перечитываем каталог (ETag/кэш) и один раз разрешаем
                    // новые/изменившиеся/протухшие карточки; свежие снимки не трогаем.
                    let _ = startup_catalog.refresh_catalog(false, None).await;
                }
            });

            let startup_news = service.clone();
            tauri::async_runtime::spawn(async move {
                let _ = startup_news.fetch_news(false).await;
            });

            let startup_update = service.clone();
            tauri::async_runtime::spawn(async move {
                if startup_update.settings.read().auto_check_updates {
                    let _ = startup_update.check_app_update().await;
                }
            });

            // Периодический автоскан во время работы приложения.
            // Проверяем раз в минуту, чтобы изменения настроек (интервал, вкл/выкл) применялись без перезапуска.
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    let settings = periodic.settings.read().clone();
                    if !settings.auto_scan {
                        continue;
                    }
                    let due = {
                        let scan = periodic.scan.read();
                        if scan.scanned_at.is_empty() {
                            true
                        } else {
                            utilhelp_core::util::parse_iso_age_hours(&scan.scanned_at)
                                .map(|hours| hours * 60.0 >= settings.scan_interval_minutes as f64)
                                .unwrap_or(true)
                        }
                    };
                    if due {
                        let _ = periodic.scan_system().await;
                    }
                }
            });

            // Фоновый опрос сервера: проверка новых/изменившихся карточек раз в 15 минут
            // (по ETag) и полная проверка каталога раз в catalog_ttl_hours часов.
            // Первую проверку выполняет стартовая задача выше, поэтому таймеры стартуют с now.
            tauri::async_runtime::spawn(async move {
                const TICK: Duration = Duration::from_secs(60);
                const POLL_INTERVAL: Duration = Duration::from_secs(15 * 60);
                let mut last_poll = Instant::now();
                let mut last_full = Instant::now();
                // Изменившиеся id, не разрешённые из-за busy при гонке с ручным обновлением.
                let mut pending_changed: Vec<String> = Vec::new();
                loop {
                    tokio::time::sleep(TICK).await;
                    let settings = catalog_periodic.settings.read().clone();
                    if !settings.auto_catalog_refresh {
                        continue;
                    }
                    // Если обновление уже идёт (стартовая задача, ручной запуск), пропускаем тик целиком:
                    // иначе reload применит каталог, а resolve получит ошибку busy и изменившиеся id потеряются.
                    if catalog_periodic.is_refreshing() {
                        continue;
                    }
                    if !pending_changed.is_empty()
                        && catalog_periodic
                            .refresh_catalog(true, Some(pending_changed.clone()))
                            .await
                            .is_ok()
                    {
                        pending_changed.clear();
                    }
                    if last_poll.elapsed() >= POLL_INTERVAL {
                        let changed = catalog_periodic.reload_remote_catalog(true).await;
                        if !changed.is_empty()
                            && catalog_periodic.refresh_catalog(true, Some(changed.clone())).await.is_err()
                        {
                            // Ошибка busy: сохраняем id и повторим resolve на следующем тике.
                            for id in changed {
                                if !pending_changed.contains(&id) {
                                    pending_changed.push(id);
                                }
                            }
                        }
                        last_poll = Instant::now();
                    }
                    let full_interval = Duration::from_secs(settings.catalog_ttl_hours as u64 * 3600);
                    if last_full.elapsed() >= full_interval {
                        // При гонке с ручным обновлением busy-ошибка не сдвигает last_full: повторим на следующем тике.
                        if catalog_periodic.refresh_catalog(false, None).await.is_ok() {
                            last_full = Instant::now();
                        }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::refresh_catalog,
            commands::resolve_item,
            commands::scan_system,
            commands::scan_driver_updates,
            commands::start_driver_update,
            commands::download_item,
            commands::download_url,
            commands::pause_download,
            commands::resume_download,
            commands::cancel_download,
            commands::library_list,
            commands::library_delete,
            commands::library_delete_all,
            commands::library_open,
            commands::library_reveal,
            commands::library_extract,
            commands::library_set_dir,
            commands::save_settings,
            commands::set_autostart,
            commands::toggle_favorite,
            commands::pick_folder,
            commands::pick_file,
            commands::detect_tools,
            commands::open_folder_in_rustyfiles,
            commands::open_install_dir,
            commands::send_to_hyperdownload,
            commands::follow_hyperdownload,
            commands::probe_server,
            commands::fetch_news,
            commands::check_app_update,
            commands::download_app_update,
            commands::install_app_update,
            commands::register_external_tool,
            commands::unregister_external_tool,
            commands::quick_command_json,
            commands::open_url,
            commands::open_path,
            commands::handle_cli_command,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_close,
            commands::set_window_theme,
        ]);

    if let Err(err) = builder.run(tauri::generate_context!()) {
        eprintln!("Ошибка запуска UTILHELP: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn second_instance_command_keeps_open_and_folder_download() {
        assert_eq!(command_from_args(&[]), CliCommand::Show);
        assert!(matches!(command_from_args(&args(&["--bogus"])), CliCommand::Show));
        assert!(matches!(
            command_from_args(&args(&[r"--open", r"C:\Windows"])),
            CliCommand::Open { .. }
        ));
        assert!(matches!(
            command_from_args(&args(&[r"--folder", r"D:\Games"])),
            CliCommand::Folder { .. }
        ));
        assert!(matches!(
            command_from_args(&args(&["--download", "https://example.com/a.exe"])),
            CliCommand::Download { .. }
        ));
        assert!(matches!(
            command_from_args(&args(&[r"D:\Games"])),
            CliCommand::Folder { .. }
        ));
        assert_eq!(command_from_args(&args(&["--minimized"])), CliCommand::Show);
        assert_eq!(command_from_args(&args(&["--background"])), CliCommand::Show);
    }
}
