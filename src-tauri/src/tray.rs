//! Системный трей: иконка, собственная панель по правому клику, открытие главного окна по левому.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use utilhelp_core::events::AppEvent;
use utilhelp_core::service::AppService;
use utilhelp_core::settings::AppSettings;

/// Состояние трея: флаг настоящего выхода (для окна, самообновления и пункта «Выход» панели).
pub struct TrayState {
    pub exiting: AtomicBool,
}

/// Создаёт иконку трея. Нативное меню не привязываем: по правому клику показываем свою панель.
pub fn setup(app: &tauri::App, _service: &Arc<AppService>) -> tauri::Result<()> {
    app.manage(TrayState {
        exiting: AtomicBool::new(false),
    });

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("UTILHELP")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                position,
                rect,
                button,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                match button {
                    MouseButton::Left => show_main_window(tray.app_handle()),
                    MouseButton::Right => {
                        crate::tray_panel::toggle_from_tray(tray.app_handle(), position, rect)
                    }
                    _ => {}
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Сообщает панели трея об изменении настроек (язык, тема, автозапуск).
pub fn notify_settings(app: &AppHandle, settings: &AppSettings) {
    let _ = app.emit(crate::tray_panel::SETTINGS_EVENT, settings.clone());
}

/// Немедленный выход без перехвата закрытия окна в трей.
pub fn quit_app(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayState>() {
        state.exiting.store(true, Ordering::SeqCst);
    }
    app.exit(0);
}

/// Показывает главное окно, разворачивает его из свёрнутого состояния и фокусирует.
pub fn show_main_window(app: &AppHandle) {
    crate::tray_panel::hide_panel(app);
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
    window.on_window_event(move |event| if let WindowEvent::CloseRequested { api, .. } = event {
        let exiting = win
            .app_handle()
            .try_state::<TrayState>()
            .map(|state| state.exiting.load(Ordering::SeqCst))
            .unwrap_or(false);
        if exiting {
            return;
        }
        // Во время пакетной установки драйверов не сворачиваем окно в трей и не закрываем его.
        if svc.is_driver_job_running() {
            api.prevent_close();
            let en = svc.settings.read().language == "en";
            svc.bus.emit(AppEvent::Notice {
                title: if en { "Driver update running".into() } else { "Установка драйверов".into() },
                message: if en {
                    "Wait for driver updates to finish before closing or hiding the window.".into()
                } else {
                    "Дождитесь завершения установки драйверов перед закрытием или скрытием окна.".into()
                },
            });
            return;
        }
        if svc.settings.read().close_to_tray {
            api.prevent_close();
            let _ = win.hide();
        }
        // Без «закрывать в трей» закрытие главного окна завершает приложение.
        // Окно панели трея не уничтожаем: ленивое создание запрещено (дедлок WebView2).
    });
}
