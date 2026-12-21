//! Системный трей: иконка, контекстное меню, скрытие окна в трей и возврат на передний план.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use utilhelp_core::events::AppEvent;
use utilhelp_core::paths::append_log;
use utilhelp_core::service::AppService;
use utilhelp_core::settings::AppSettings;

/// Состояние трея: пункты меню для смены языка/чекбокса и флаг настоящего выхода.
pub struct TrayState {
    pub open: MenuItem<tauri::Wry>,
    pub check_now: MenuItem<tauri::Wry>,
    pub autostart: CheckMenuItem<tauri::Wry>,
    pub quit: MenuItem<tauri::Wry>,
    pub exiting: AtomicBool,
}

fn texts(lang: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    if lang == "en" {
        ("Open main window", "Check for updates now", "Start with Windows", "Quit")
    } else {
        ("Открыть главное окно", "Проверить обновления сейчас", "Запускать вместе с Windows", "Выход")
    }
}

/// Создаёт иконку трея и контекстное меню.
pub fn setup(app: &tauri::App, service: &Arc<AppService>) -> tauri::Result<()> {
    let settings = service.settings.read().clone();
    let (t_open, t_check, t_auto, t_quit) = texts(&settings.language);

    let open = MenuItem::with_id(app, "open", t_open, true, None::<&str>)?;
    let check_now = MenuItem::with_id(app, "check_now", t_check, true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(app, "autostart", t_auto, true, settings.autostart, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", t_quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &check_now, &autostart, &quit])?;

    app.manage(TrayState {
        open,
        check_now,
        autostart,
        quit,
        exiting: AtomicBool::new(false),
    });

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("UTILHELP")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main_window(app),
            "check_now" => {
                if let Some(service) = app.try_state::<Arc<AppService>>() {
                    let service = service.inner().clone();
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        crate::background::run_update_check(handle, service, true).await;
                    });
                }
            }
            "autostart" => toggle_autostart(app),
            "quit" => {
                if let Some(state) = app.try_state::<TrayState>() {
                    state.exiting.store(true, Ordering::SeqCst);
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn toggle_autostart(app: &AppHandle) {
    let Some(service) = app.try_state::<Arc<AppService>>() else {
        return;
    };
    let service = service.inner().clone();
    let enabled = !service.settings.read().autostart;
    match service.set_autostart(enabled) {
        Ok(saved) => {
            if let Some(state) = app.try_state::<TrayState>() {
                let _ = state.autostart.set_checked(saved.autostart);
            }
        }
        Err(err) => {
            append_log(&service.paths, &format!("autostart toggle failed: {err}"));
            if let Some(state) = app.try_state::<TrayState>() {
                let _ = state.autostart.set_checked(service.settings.read().autostart);
            }
            let _ = app.emit(
                "utilhelp://event",
                AppEvent::Toast {
                    level: "error".to_string(),
                    title: if service.settings.read().language == "en" { "Autostart".to_string() } else { "Автозапуск".to_string() },
                    message: err.to_string(),
                },
            );
        }
    }
}

/// Обновляет подписи меню трея после смены языка и состояние чекбокса автозапуска.
pub fn sync_menu(app: &AppHandle, settings: &AppSettings) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let (t_open, t_check, t_auto, t_quit) = texts(&settings.language);
    let _ = state.open.set_text(t_open);
    let _ = state.check_now.set_text(t_check);
    let _ = state.autostart.set_text(t_auto);
    let _ = state.quit.set_text(t_quit);
    let _ = state.autostart.set_checked(settings.autostart);
}

/// Показывает главное окно, разворачивает его из свёрнутого состояния и фокусирует.
pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        // Сначала показываем, затем разворачиваем: если окно было скрыто в свёрнутом
        // состоянии, один только unminimize не возвращает его на экран.
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Перехватывает закрытие окна: при включённой настройке окно скрывается в трей.
/// Сворачивание (кнопка «Свернуть», Win+Down, панель задач) оставляет окно на панели задач.
pub fn setup_window_events(app: &AppHandle, service: Arc<AppService>) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let win = window.clone();
    let svc = service;
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            let exiting = win
                .app_handle()
                .try_state::<TrayState>()
                .map(|state| state.exiting.load(Ordering::SeqCst))
                .unwrap_or(false);
            if exiting {
                return;
            }
            if svc.settings.read().close_to_tray {
                api.prevent_close();
                let _ = win.hide();
            }
        }
        _ => {}
    });
}
