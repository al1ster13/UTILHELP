use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State, WebviewWindow};
use utilhelp_core::discovery::ResolveOutcome;
use utilhelp_core::driver_updates::{DriverScanReport, DriverUpdateJob};
use utilhelp_core::events::{AppEvent, DownloadJobView};
use utilhelp_core::model::*;
use utilhelp_core::service::{AppService, Bootstrap, CatalogRefreshResult, DownloadStartResult};
use utilhelp_core::settings::AppSettings;
use utilhelp_core::CliCommand;

type Svc<'a> = State<'a, Arc<AppService>>;

fn to_err<E: std::fmt::Display>(err: E) -> String {
    err.to_string()
}

fn is_en(service: &AppService) -> bool {
    service.settings.read().language == "en"
}

fn ensure_main_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("Команда доступна только из главного окна".to_string())
    }
}

fn ensure_panel_window_label(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == crate::tray_panel::TRAY_PANEL_LABEL {
        Ok(())
    } else {
        Err("Команда доступна только из панели трея".to_string())
    }
}

fn ensure_panel_or_main_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == "main" || window.label() == crate::tray_panel::TRAY_PANEL_LABEL {
        Ok(())
    } else {
        Err("Команда недоступна для этого окна".to_string())
    }
}

pub(crate) fn apply_backdrop(window: &WebviewWindow, theme: &str, backdrop: &str, mica: bool) {
    #[cfg(target_os = "windows")]
    {
        let mode = match backdrop {
            "hyperglass" => "glass",
            "none" | "mica" | "mica-alt" | "glass" => backdrop,
            _ if mica => "mica",
            _ => "none",
        };
        let dark = match theme {
            "light" => Some(false),
            "dark" => Some(true),
            _ => None,
        };
        // Полный сброс прошлого материала: window-vibrancy хранит Mica и Acrylic в одном
        // атрибуте DWMWA_SYSTEMBACKDROP_TYPE, а apply_acrylic 0.8 ставит DWMSBT_TRANSIENTWINDOW
        // (фон всплывающих меню, почти без прозрачности на главном окне). Поэтому сбрасываем
        // и SWCA-blur, и SYSTEMBACKDROP_TYPE, а Стекло ставим через настоящий Acrylic (SWCA).
        let _ = window_vibrancy::clear_blur(window);
        let _ = window_vibrancy::clear_mica(window);
        let _ = window_vibrancy::clear_acrylic(window);
        match mode {
            "mica" => {
                let _ = window_vibrancy::apply_mica(window, dark);
            }
            "mica-alt" => {
                if window_vibrancy::apply_tabbed(window, dark).is_err() {
                    let _ = window_vibrancy::apply_mica(window, dark);
                }
            }
            "glass" if apply_true_acrylic(window, dark.unwrap_or(true)).is_ok() => {}
            "glass" => {
                let _ = window_vibrancy::apply_blur(window, None);
            }
            _ => {}
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, theme, backdrop, mica);
    }
}

/// Настоящий Acrylic (ACCENT_ENABLE_ACRYLICBLURBEHIND) через SetWindowCompositionAttribute.
/// Перед включением выставляет DWMSBT_NONE и расширяет стекло DWM на всё клиентское окно.
#[cfg(target_os = "windows")]
fn apply_true_acrylic(window: &WebviewWindow, dark: bool) -> Result<(), ()> {
    use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DWMWA_USE_IMMERSIVE_DARK_MODE};
    use windows_sys::Win32::UI::Controls::MARGINS;

    let raw = window.hwnd().map_err(|_| ())?;
    let hwnd = raw.0 as windows_sys::Win32::Foundation::HWND;

    unsafe {
        let dark_mode: i32 = i32::from(dark);
        let _ = windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark_mode as *const i32).cast(),
            4,
        );
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }

    // GradientColor в SWCA имеет порядок ABGR. Умеренный тон фона, чтобы видеть и размытие, и оттенок темы.
    let gradient_color: u32 = if dark {
        (0x7Au32 << 24) | (0x16u32 << 16) | (0x12u32 << 8) | 0x12
    } else {
        (0x9Eu32 << 24) | (0xF8u32 << 16) | (0xF4u32 << 8) | 0xF2
    };
    set_accent_policy(hwnd, ACCENT_ENABLE_ACRYLICBLURBEHIND, gradient_color)
}

#[cfg(target_os = "windows")]
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

#[cfg(target_os = "windows")]
#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut core::ffi::c_void,
    cb_data: usize,
}

#[cfg(target_os = "windows")]
fn set_accent_policy(
    hwnd: windows_sys::Win32::Foundation::HWND,
    state: u32,
    gradient_color: u32,
) -> Result<(), ()> {
    type SetWindowCompositionAttributeFn =
        unsafe extern "system" fn(windows_sys::Win32::Foundation::HWND, *mut WindowCompositionAttribData) -> i32;

    unsafe {
        let module = windows_sys::Win32::System::LibraryLoader::LoadLibraryA(c"user32.dll".as_ptr() as *const u8);
        if module.is_null() {
            return Err(());
        }
        let proc = windows_sys::Win32::System::LibraryLoader::GetProcAddress(
            module,
            c"SetWindowCompositionAttribute".as_ptr() as *const u8,
        );
        let Some(proc) = proc else { return Err(()) };
        let func: SetWindowCompositionAttributeFn = std::mem::transmute(proc);
        let mut policy = AccentPolicy {
            accent_state: state,
            accent_flags: 0,
            gradient_color,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: 0x13, // WCA_ACCENT_POLICY
            pv_data: (&mut policy as *mut AccentPolicy).cast(),
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        if func(hwnd, &mut data) != 0 { Ok(()) } else { Err(()) }
    }
}

#[tauri::command]
pub async fn get_bootstrap(service: Svc<'_>) -> Result<Bootstrap, String> {
    let service = service.inner().clone();
    // Сборка bootstrap читает диск (библиотека, кэши) — уводим с главного потока.
    tauri::async_runtime::spawn_blocking(move || service.bootstrap())
        .await
        .map_err(to_err)
}

#[tauri::command]
pub async fn refresh_catalog(
    service: Svc<'_>,
    force: bool,
    only_ids: Option<Vec<String>>,
) -> Result<CatalogRefreshResult, String> {
    let service = service.inner().clone();
    service.refresh_catalog(force, only_ids).await.map_err(to_err)
}

#[tauri::command]
pub async fn resolve_item(service: Svc<'_>, id: String) -> Result<ResolveOutcome, String> {
    let service = service.inner().clone();
    service.resolve_item(&id).await.map_err(to_err)
}

#[tauri::command]
pub async fn scan_system(service: Svc<'_>) -> Result<ScanReport, String> {
    let service = service.inner().clone();
    service.scan_system().await.map_err(to_err)
}

#[tauri::command]
pub async fn scan_driver_updates(service: Svc<'_>) -> Result<DriverScanReport, String> {
    let service = service.inner().clone();
    service.scan_driver_updates().await.map_err(to_err)
}

#[tauri::command]
pub fn cancel_driver_update(window: tauri::WebviewWindow, service: Svc<'_>) -> Result<bool, String> {
    ensure_panel_or_main_window(&window)?;
    Ok(service.cancel_driver_update_job())
}

#[tauri::command]
pub async fn start_driver_update(service: Svc<'_>, ids: Vec<String>) -> Result<DriverUpdateJob, String> {
    let service = service.inner().clone();
    service.start_driver_update(ids).await.map_err(to_err)
}

#[tauri::command]
pub async fn download_item(service: Svc<'_>, id: String) -> Result<DownloadStartResult, String> {
    let service = service.inner().clone();
    service.download_item(&id).await.map_err(to_err)
}

#[tauri::command]
pub async fn download_url(service: Svc<'_>, url: String) -> Result<DownloadJobView, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.download_url(&url, None))
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub fn pause_download(service: Svc<'_>, id: String) -> Option<DownloadJobView> {
    service.pause_download(&id)
}

#[tauri::command]
pub fn resume_download(service: Svc<'_>, id: String) -> Option<DownloadJobView> {
    service.resume_download(&id)
}

#[tauri::command]
pub fn cancel_download(service: Svc<'_>, id: String) -> Option<DownloadJobView> {
    service.cancel_download(&id)
}

#[tauri::command]
pub async fn library_list(service: Svc<'_>) -> Result<LibraryListing, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.library_list())
        .await
        .map_err(to_err)
}

#[tauri::command]
pub async fn library_delete(
    window: WebviewWindow,
    service: Svc<'_>,
    filename: String,
) -> Result<LibraryListing, String> {
    ensure_main_window(&window)?;
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.library_delete(&filename))
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn library_delete_all(
    window: WebviewWindow,
    service: Svc<'_>,
) -> Result<LibraryListing, String> {
    ensure_main_window(&window)?;
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.library_delete_all())
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn library_open(
    window: WebviewWindow,
    service: Svc<'_>,
    filename: String,
) -> Result<(), String> {
    ensure_main_window(&window)?;
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.library_open(&filename))
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn library_reveal(service: Svc<'_>, filename: String) -> Result<bool, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.library_reveal(&filename))
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn library_extract(
    window: WebviewWindow,
    service: Svc<'_>,
    filename: String,
) -> Result<String, String> {
    ensure_main_window(&window)?;
    let service = service.inner().clone();
    // Распаковка архива — тяжёлая операция: не блокируем главный поток окна.
    tauri::async_runtime::spawn_blocking(move || service.library_extract(&filename))
        .await
        .map_err(to_err)?
        .map(|p| p.to_string_lossy().to_string())
        .map_err(to_err)
}

#[tauri::command]
pub async fn library_set_dir(service: Svc<'_>, dir: Option<String>) -> Result<LibraryListing, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.library_set_dir(dir))
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, service: Svc<'_>, settings: AppSettings) -> Result<AppSettings, String> {
    let service = service.inner().clone();
    let requested_server_url = settings.server_url.trim().to_string();
    // Чтение старых настроек и сохранение идут под одним мьютексом сервиса.
    let (saved, changed_urls) = service
        .save_settings_with_url_check(settings)
        .map_err(to_err)?;
    if !requested_server_url.is_empty() && saved.server_url.is_empty() {
        service.bus.emit(AppEvent::Toast {
            level: "error".to_string(),
            title: "Сервер UTILHELP".to_string(),
            message: format!(
                "Некорректный или небезопасный адрес сервера «{requested_server_url}»: используется встроенный каталог. Для удалённого сервера нужен HTTPS."
            ),
        });
    }
    if changed_urls {
        // Не блокируем сохранение настроек ожиданием сети: перезагрузка каталога
        // и новостей идёт в фоне, ошибки показываются тостом из reload_for_url_change.
        let svc = service.clone();
        tauri::async_runtime::spawn(async move {
            let _ = svc.reload_for_url_change().await;
        });
    }
    crate::tray::notify_settings(&app, &saved);
    Ok(saved)
}

#[tauri::command]
pub async fn set_autostart(app: AppHandle, service: Svc<'_>, enabled: bool) -> Result<AppSettings, String> {
    if enabled && utilhelp_core::autostart::is_dev_executable() {
        return Err(if is_en(&service) {
            "Autostart cannot be enabled from a development build: it would overwrite the installed copy's startup entry. Use the installed UTILHELP.".into()
        } else {
            "Нельзя включить автозапуск из сборки в папке target: это перезапишет автозагрузку установленной копии UTILHELP.".into()
        });
    }
    let service = service.inner().clone();
    let saved = tauri::async_runtime::spawn_blocking(move || service.set_autostart(enabled))
        .await
        .map_err(to_err)?
        .map_err(to_err)?;
    crate::tray::notify_settings(&app, &saved);
    Ok(saved)
}

// ===== Панель трея =====

#[tauri::command]
pub fn tray_panel_present(window: WebviewWindow, app: AppHandle) -> Result<(), String> {
    ensure_panel_window_label(&window)?;
    crate::tray_panel::present(&app);
    Ok(())
}

#[tauri::command]
pub fn tray_panel_close(window: WebviewWindow, app: AppHandle) -> Result<(), String> {
    ensure_panel_window_label(&window)?;
    crate::tray_panel::hide_panel(&app);
    Ok(())
}

#[tauri::command]
pub fn tray_panel_open_main(window: WebviewWindow, app: AppHandle) -> Result<(), String> {
    ensure_panel_or_main_window(&window)?;
    crate::tray::show_main_window(&app);
    Ok(())
}

#[tauri::command]
pub fn tray_panel_open_drivers(
    window: WebviewWindow,
    app: AppHandle,
    service: Svc<'_>,
) -> Result<(), String> {
    ensure_panel_or_main_window(&window)?;
    crate::tray::show_main_window(&app);
    crate::deliver_cli_command(&app, &service.inner().clone(), CliCommand::OpenDriverUpdater);
    Ok(())
}

#[tauri::command]
pub fn tray_panel_quit(window: WebviewWindow, app: AppHandle, service: Svc<'_>) -> Result<(), String> {
    ensure_panel_or_main_window(&window)?;
    if service.is_driver_job_running() {
        return Err(if is_en(&service) {
            "Driver updates are still running. Please wait for them to finish before quitting.".to_string()
        } else {
            "Обновление драйверов ещё выполняется. Дождитесь завершения перед выходом.".to_string()
        });
    }
    crate::tray_panel::hide_panel(&app);
    crate::tray::quit_app(&app);
    Ok(())
}

/// Результат ручной проверки обновлений из панели трея.
#[derive(serde::Serialize)]
pub struct TrayCheckResult {
    pub found: usize,
    pub status: String,
}

#[tauri::command]
pub async fn tray_check_updates(
    window: WebviewWindow,
    app: AppHandle,
    service: Svc<'_>,
) -> Result<TrayCheckResult, String> {
    ensure_panel_or_main_window(&window)?;
    let outcome = crate::background::run_update_check(app, service.inner().clone(), true).await;
    Ok(TrayCheckResult {
        found: outcome.found,
        status: outcome.status.to_string(),
    })
}

#[tauri::command]
pub fn toggle_favorite(service: Svc<'_>, id: String) -> Result<Vec<String>, String> {
    service.toggle_favorite(&id).map_err(to_err)
}

#[tauri::command]
pub async fn pick_folder(start: Option<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title("Выберите папку");
        if let Some(dir) = start {
            let path = PathBuf::from(dir);
            if path.is_dir() {
                dialog = dialog.set_directory(path);
            }
        }
        dialog.pick_folder().map(|p| p.to_string_lossy().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
pub async fn pick_file(start: Option<String>, filter_name: Option<String>, extensions: Vec<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title("Выберите файл");
        if let Some(dir) = start {
            let path = PathBuf::from(dir);
            let dir = if path.is_dir() { Some(path) } else { path.parent().map(|p| p.to_path_buf()) };
            if let Some(dir) = dir
                && dir.is_dir() {
                    dialog = dialog.set_directory(dir);
                }
        }
        if !extensions.is_empty() {
            let name = filter_name.unwrap_or_else(|| "Программа".to_string());
            let refs: Vec<&str> = extensions.iter().map(|s| s.as_str()).collect();
            dialog = dialog.add_filter(name, &refs);
        }
        dialog.pick_file().map(|p| p.to_string_lossy().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
pub async fn detect_tools(service: Svc<'_>) -> Result<ToolsStatus, String> {
    let service = service.inner().clone();
    Ok(service.refresh_tools().await)
}

#[tauri::command]
pub async fn open_folder_in_rustyfiles(service: Svc<'_>, path: Option<String>) -> Result<bool, String> {
    let service = service.inner().clone();
    service.open_folder_in_rustyfiles(path).await.map_err(to_err)
}

#[tauri::command]
pub async fn open_install_dir(service: Svc<'_>, id: String) -> Result<bool, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.open_install_dir(&id))
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn send_to_hyperdownload(service: Svc<'_>, id: String) -> Result<String, String> {
    let service = service.inner().clone();
    service.send_to_hyperdownload(&id).await.map_err(to_err)
}

#[tauri::command]
pub async fn follow_hyperdownload(service: Svc<'_>, gid: String) -> Result<(), String> {
    let service = service.inner().clone();
    service.follow_hyperdownload(&gid).await.map_err(to_err)
}

#[tauri::command]
pub async fn probe_server(service: Svc<'_>, url: String) -> Result<ServerProbe, String> {
    let service = service.inner().clone();
    Ok(service.probe_server(&url).await)
}

#[tauri::command]
pub async fn fetch_news(service: Svc<'_>, force: bool) -> Result<NewsFeed, String> {
    let service = service.inner().clone();
    Ok(service.fetch_news(force).await)
}

#[tauri::command]
pub async fn check_app_update(service: Svc<'_>) -> Result<AppUpdateInfo, String> {
    let service = service.inner().clone();
    Ok(service.check_app_update().await)
}

#[tauri::command]
pub fn cancel_app_update_download(window: WebviewWindow, service: Svc<'_>) -> Result<(), String> {
    ensure_main_window(&window)?;
    service.cancel_app_update_download();
    Ok(())
}

#[tauri::command]
pub async fn download_app_update(window: WebviewWindow, service: Svc<'_>) -> Result<String, String> {
    ensure_main_window(&window)?;
    let service = service.inner().clone();
    service.download_app_update().await.map(|p| p.to_string_lossy().to_string()).map_err(to_err)
}

#[tauri::command]
pub async fn install_app_update(
    window: WebviewWindow,
    service: Svc<'_>,
    app: AppHandle,
    path: String,
) -> Result<(), String> {
    ensure_main_window(&window)?;
    if service.is_driver_job_running() {
        return Err(if is_en(&service) {
            "Driver updates are still running. Please wait for them to finish before updating UTILHELP.".to_string()
        } else {
            "Дождитесь завершения установки драйверов перед обновлением UTILHELP".to_string()
        });
    }
    let service = service.inner().clone();
    // Проверка SHA-256 читает установщик с диска — выполняем вне главного потока.
    tauri::async_runtime::spawn_blocking(move || service.install_app_update(&path))
        .await
        .map_err(to_err)?
        .map_err(to_err)?;
    // Не перехватываем закрытие окна в трей при самообновлении.
    crate::tray::quit_app(&app);
    Ok(())
}

#[tauri::command]
pub async fn register_external_tool(service: Svc<'_>) -> Result<ToolsStatus, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.register_external_tool())
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn unregister_external_tool(service: Svc<'_>) -> Result<ToolsStatus, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.unregister_external_tool())
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub fn quick_command_json(service: Svc<'_>) -> String {
    service.quick_command_json()
}

#[tauri::command]
pub async fn open_url(service: Svc<'_>, url: String) -> Result<(), String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.open_url(&url))
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn open_path(service: Svc<'_>, path: String) -> Result<(), String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.open_path(&path))
        .await
        .map_err(to_err)?
        .map_err(to_err)
}

#[tauri::command]
pub async fn handle_cli_command(service: Svc<'_>, command: CliCommand) -> Result<LibraryListing, String> {
    let service = service.inner().clone();
    service.handle_cli(command).await.map_err(to_err)?;
    let service_for_list = service.clone();
    tauri::async_runtime::spawn_blocking(move || service_for_list.library_list())
        .await
        .map_err(to_err)
}

#[tauri::command]
pub fn window_minimize(window: WebviewWindow) -> Result<(), String> {
    // Кнопка «Свернуть» оставляет окно на панели задач; в трей уходит только по «Закрыть».
    window.minimize().map_err(to_err)
}

#[tauri::command]
pub fn window_toggle_maximize(window: WebviewWindow) -> Result<bool, String> {
    let maximized = window.is_maximized().map_err(to_err)?;
    if maximized {
        window.unmaximize().map_err(to_err)?;
    } else {
        window.maximize().map_err(to_err)?;
    }
    Ok(!maximized)
}

#[tauri::command]
pub fn window_close(window: WebviewWindow) -> Result<(), String> {
    window.close().map_err(to_err)
}

#[tauri::command]
pub fn set_window_theme(window: WebviewWindow, theme: String, mica: bool, backdrop: Option<String>) -> Result<(), String> {
    let mode = backdrop.unwrap_or_default();
    apply_backdrop(&window, &theme, &mode, mica);
    let target = match theme.as_str() {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    };
    let _ = window.set_theme(target);
    Ok(())
}
