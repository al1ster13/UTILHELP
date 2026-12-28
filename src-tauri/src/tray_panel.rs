//! Всплывающая панель трея UTILHELP: окно `tray-panel`, позиционирование и защита фокуса.

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Rect, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use utilhelp_core::service::AppService;

pub const TRAY_PANEL_LABEL: &str = "tray-panel";
/// Событие для уже смонтированного React-компонента панели: обновить данные и показать окно.
pub const OPEN_EVENT: &str = "utilhelp://tray-panel-open";
/// Событие синхронизации настроек (язык, тема, автозапуск) из главного окна в панель.
pub const SETTINGS_EVENT: &str = "utilhelp://tray-panel-settings";

pub const PANEL_WIDTH: f64 = 276.0;
// Ровно под естественную высоту секций карточки (~286px внутри + рамка + 8px поле под тень),
// чтобы секция «Выход» не отодвигалась вниз лишним пустым зазором.
pub const PANEL_HEIGHT: f64 = 304.0;
/// Короткое окно на внутренний переключение фокуса сразу после `show()`/`set_focus()`.
const BLUR_GRACE: Duration = Duration::from_millis(150);
/// Если окно показано, но фокус так и не дошёл (Windows отказал в активации) —
/// через это время скрываем его, чтобы панель не висела поверх чужих окон.
const FOCUS_TIMEOUT: Duration = Duration::from_millis(600);

/// Параметры позиции панели и иконки трея в физических пикселях.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelAnchor {
    pub icon_x: i32,
    pub icon_y: i32,
    pub icon_w: i32,
    pub icon_h: i32,
    pub area_x: i32,
    pub area_y: i32,
    pub area_w: i32,
    pub area_h: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub gap: i32,
    pub margin: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NearestEdge {
    Top,
    Bottom,
    Left,
    Right,
}

/// Ближайший край рабочей области к иконке трея (сюда обычно прижата панель задач).
fn nearest_edge(a: &PanelAnchor) -> NearestEdge {
    let cx = a.icon_x + a.icon_w / 2;
    let cy = a.icon_y + a.icon_h / 2;
    let d_bottom = (a.area_y + a.area_h) - cy;
    let mut best = NearestEdge::Bottom;
    let mut best_d = d_bottom;
    for (edge, d) in [
        (NearestEdge::Top, cy - a.area_y),
        (NearestEdge::Left, cx - a.area_x),
        (NearestEdge::Right, (a.area_x + a.area_w) - cx),
    ] {
        if d < best_d {
            best = edge;
            best_d = d;
        }
    }
    best
}

fn clamp_in(value: i32, min: i32, max: i32, fallback: i32) -> i32 {
    if max < min {
        fallback
    } else {
        value.clamp(min, max)
    }
}

/// Считает позицию панели рядом с иконкой трея без перекрытия иконки и с ограничением рабочей областью.
pub fn compute_panel_position(a: &PanelAnchor) -> (i32, i32) {
    let min_x = a.area_x + a.margin;
    let max_x = a.area_x + a.area_w - a.margin - a.win_w;
    let min_y = a.area_y + a.margin;
    // Снизу рабочей области панель уже отделена от иконки зазором gap — второй margin не нужен.
    let max_y = a.area_y + a.area_h - a.win_h;
    let cx = a.icon_x + a.icon_w / 2;
    let cy = a.icon_y + a.icon_h / 2;
    let above_y = a.icon_y - a.win_h - a.gap;
    let below_y = a.icon_y + a.icon_h + a.gap;
    let fits_y = |y: i32| y >= min_y && y <= max_y;

    let (x, y) = match nearest_edge(a) {
        NearestEdge::Bottom => {
            let y = if fits_y(above_y) {
                above_y
            } else if fits_y(below_y) {
                below_y
            } else {
                above_y
            };
            (cx - a.win_w / 2, y)
        }
        NearestEdge::Top => {
            let y = if fits_y(below_y) {
                below_y
            } else if fits_y(above_y) {
                above_y
            } else {
                below_y
            };
            (cx - a.win_w / 2, y)
        }
        NearestEdge::Left => {
            let x_right = a.icon_x + a.icon_w + a.gap;
            let x_left = a.icon_x - a.win_w - a.gap;
            let x = if x_right <= max_x {
                x_right
            } else if x_left >= min_x {
                x_left
            } else {
                x_right
            };
            (x, cy - a.win_h / 2)
        }
        NearestEdge::Right => {
            let x_left = a.icon_x - a.win_w - a.gap;
            let x_right = a.icon_x + a.icon_w + a.gap;
            let x = if x_left >= min_x {
                x_left
            } else if x_right <= max_x {
                x_right
            } else {
                x_left
            };
            (x, cy - a.win_h / 2)
        }
    };
    (
        clamp_in(x, min_x, max_x, a.area_x),
        clamp_in(y, min_y, max_y, a.area_y),
    )
}

/// Защита от мгновенного закрытия панели на внутреннем переключении фокуса при показе.
/// Если фокус уже получали (`received_focus`), потеря фокуса никогда не игнорируется.
/// Если фокус ещё не приходил — игнорируем только `grace` миллисекунд после показа.
pub fn should_ignore_blur(
    received_focus: bool,
    last_present: Option<Instant>,
    now: Instant,
    grace: Duration,
) -> bool {
    if received_focus {
        return false;
    }
    match last_present {
        Some(t) => now.saturating_duration_since(t) < grace,
        None => false,
    }
}

/// Состояние окна панели: запрос показа, якорь и признак полученного фокуса.
#[derive(Default)]
pub struct TrayPanelState {
    pending: AtomicBool,
    received_focus: AtomicBool,
    present_seq: AtomicU64,
    anchor: Mutex<Option<PanelAnchor>>,
    last_present_at: Mutex<Option<Instant>>,
}

impl TrayPanelState {
    pub fn mark_open_requested(&self) {
        self.pending.store(true, Ordering::SeqCst);
    }

    pub fn consume_pending(&self) -> bool {
        self.pending.swap(false, Ordering::SeqCst)
    }

    pub fn cancel_pending(&self) {
        self.pending.store(false, Ordering::SeqCst);
    }

    fn set_anchor(&self, anchor: PanelAnchor) {
        if let Ok(mut slot) = self.anchor.lock() {
            *slot = Some(anchor);
        }
    }

    fn take_anchor(&self) -> Option<PanelAnchor> {
        self.anchor.lock().ok().and_then(|mut slot| slot.take())
    }

    fn record_present(&self, now: Instant) -> u64 {
        self.received_focus.store(false, Ordering::SeqCst);
        if let Ok(mut slot) = self.last_present_at.lock() {
            *slot = Some(now);
        }
        self.present_seq.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn last_present(&self) -> Option<Instant> {
        self.last_present_at.lock().ok().and_then(|slot| *slot)
    }
}

pub fn setup_state(app: &mut tauri::App) {
    app.manage(TrayPanelState::default());
}

fn log_panel(app: &AppHandle, message: &str) {
    if let Some(service) = app.try_state::<Arc<AppService>>() {
        utilhelp_core::paths::append_log(&service.paths, &format!("tray-panel: {message}"));
    }
}

/// Создаёт скрытое окно панели заранее в `.setup()` (до входа в event loop):
/// вызывать `WebviewWindowBuilder::build()` по клику в трее на главном потоке нельзя —
/// WebView2 на Windows приводит это к документированному дедлоку.
pub fn init(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(TRAY_PANEL_LABEL).is_some() {
        return Ok(());
    }
    let win = WebviewWindowBuilder::new(
        app,
        TRAY_PANEL_LABEL,
        WebviewUrl::App("index.html#tray".into()),
    )
    .title("UTILHELP")
    .inner_size(PANEL_WIDTH, PANEL_HEIGHT)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .visible(false)
    .focused(false)
    .focusable(true)
    .build()?;

    let handle = app.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::Focused(true) => {
            if let Some(state) = handle.try_state::<TrayPanelState>() {
                state.received_focus.store(true, Ordering::SeqCst);
            }
        }
        WindowEvent::Focused(false) => {
            let Some(state) = handle.try_state::<TrayPanelState>() else {
                return;
            };
            let received = state.received_focus.load(Ordering::SeqCst);
            if should_ignore_blur(received, state.last_present(), Instant::now(), BLUR_GRACE) {
                return;
            }
            hide_panel(&handle);
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide_panel(&handle);
        }
        _ => {}
    });
    Ok(())
}

fn build_anchor(app: &AppHandle, cursor: PhysicalPosition<f64>, rect: Rect, outer: PhysicalSize<u32>) -> PanelAnchor {
    let monitor = app
        .monitor_from_point(cursor.x, cursor.y)
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten());
    let scale = monitor.as_ref().map(|m| m.scale_factor()).unwrap_or(1.0);
    let (area_x, area_y, area_w, area_h) = monitor
        .as_ref()
        .map(|m| {
            let wa = m.work_area();
            (
                wa.position.x,
                wa.position.y,
                wa.size.width as i32,
                wa.size.height as i32,
            )
        })
        .unwrap_or((0, 0, 1920, 1040));

    let icon_pos: PhysicalPosition<i32> = rect.position.to_physical(scale);
    let icon_size: PhysicalSize<u32> = rect.size.to_physical(scale);
    PanelAnchor {
        icon_x: icon_pos.x,
        icon_y: icon_pos.y,
        icon_w: icon_size.width as i32,
        icon_h: icon_size.height as i32,
        area_x,
        area_y,
        area_w,
        area_h,
        win_w: outer.width as i32,
        win_h: outer.height as i32,
        gap: (6.0 * scale).round().max(1.0) as i32,
        margin: (8.0 * scale).round().max(1.0) as i32,
    }
}

/// Окно уже создано в `init`; никакого ленивого `.build()` здесь быть не должно.
fn ensure_panel_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window(TRAY_PANEL_LABEL)
        .ok_or_else(|| "окно tray-panel не инициализировано (init не был вызван)".to_string())
}

/// Показ позиционированного окна из команды фронтенда — только по свежему запросу открытия.
pub fn present(app: &AppHandle) {
    let Some(state) = app.try_state::<TrayPanelState>() else {
        return;
    };
    if !state.consume_pending() {
        return;
    }
    let win = match ensure_panel_window(app) {
        Ok(win) => win,
        Err(err) => {
            state.cancel_pending();
            log_panel(app, &format!("present failed: {err}"));
            return;
        }
    };
    if let Some(anchor) = state.take_anchor() {
        let (x, y) = compute_panel_position(&anchor);
        let _ = win.set_position(PhysicalPosition::new(x, y));
    }
    let seq = state.record_present(Instant::now());
    if let Err(err) = win.show() {
        log_panel(app, &format!("show failed: {err}"));
        state.cancel_pending();
        return;
    }
    let _ = win.set_focus();

    // Страховка: если активация не произошла (панель осталась видимой без фокуса),
    // скрываем её сами — иначе always_on_top окно зависнет поверх чужого приложения.
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FOCUS_TIMEOUT).await;
        let focused = handle
            .try_state::<TrayPanelState>()
            .map(|state| {
                state.present_seq.load(Ordering::SeqCst) != seq
                    || state.received_focus.load(Ordering::SeqCst)
            })
            .unwrap_or(true);
        if focused {
            return;
        }
        let still_visible = handle
            .get_webview_window(TRAY_PANEL_LABEL)
            .map(|win| win.is_visible().unwrap_or(false))
            .unwrap_or(false);
        if still_visible {
            log_panel(&handle, "focus was not received after show; hiding panel");
            hide_panel(&handle);
        }
    });
}

/// Скрыть панель без уничтожения окна и отменить ещё не показанный запрос открытия.
pub fn hide_panel(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayPanelState>() {
        state.cancel_pending();
        state.received_focus.store(false, Ordering::SeqCst);
    }
    if let Some(win) = app.get_webview_window(TRAY_PANEL_LABEL) {
        let _ = win.hide();
    }
}

/// Правый клик по иконке трея: видимая или уже открывающаяся (`pending`) панель
/// закрывается, скрытая — готовится к показу.
pub fn toggle_from_tray(app: &AppHandle, cursor: PhysicalPosition<f64>, rect: Rect) {
    let win = match ensure_panel_window(app) {
        Ok(win) => win,
        Err(err) => {
            log_panel(app, &format!("toggle failed: {err}"));
            return;
        }
    };
    let pending = app
        .try_state::<TrayPanelState>()
        .map(|state| state.pending.load(Ordering::SeqCst))
        .unwrap_or(false);
    if win.is_visible().unwrap_or(false) || pending {
        hide_panel(app);
        return;
    }
    let outer = win
        .outer_size()
        .unwrap_or_else(|_| PhysicalSize::new(PANEL_WIDTH as u32, PANEL_HEIGHT as u32));
    if let Some(state) = app.try_state::<TrayPanelState>() {
        state.set_anchor(build_anchor(app, cursor, rect, outer));
        state.mark_open_requested();
    }
    let _ = app.emit(OPEN_EVENT, ());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn anchor_for(icon: (i32, i32, i32, i32), area: (i32, i32, i32, i32), win: (i32, i32)) -> PanelAnchor {
        PanelAnchor {
            icon_x: icon.0,
            icon_y: icon.1,
            icon_w: icon.2,
            icon_h: icon.3,
            area_x: area.0,
            area_y: area.1,
            area_w: area.2,
            area_h: area.3,
            win_w: win.0,
            win_h: win.1,
            gap: 6,
            margin: 8,
        }
    }

    fn overlaps_icon(a: &PanelAnchor, pos: (i32, i32)) -> bool {
        let left = pos.0.max(a.icon_x);
        let right = (pos.0 + a.win_w).min(a.icon_x + a.icon_w);
        let top = pos.1.max(a.icon_y);
        let bottom = (pos.1 + a.win_h).min(a.icon_y + a.icon_h);
        left < right && top < bottom
    }

    #[test]
    fn bottom_right_taskbar_places_panel_above_icon_and_clamped_to_right_edge() {
        let a = anchor_for((2440, 1400, 32, 40), (0, 0, 2560, 1400), (PANEL_WIDTH as i32, PANEL_HEIGHT as i32));
        let pos = compute_panel_position(&a);
        assert_eq!(pos.1, a.icon_y - a.win_h - a.gap);
        assert_eq!(pos.0, a.area_x + a.area_w - a.margin - a.win_w);
        assert!(!overlaps_icon(&a, pos));
    }

    #[test]
    fn top_taskbar_places_panel_below_icon() {
        let a = anchor_for((1200, 0, 32, 40), (0, 0, 2560, 1400), (PANEL_WIDTH as i32, PANEL_HEIGHT as i32));
        let pos = compute_panel_position(&a);
        assert_eq!(pos.1, a.icon_y + a.icon_h + a.gap);
        assert!(!overlaps_icon(&a, pos));
    }

    #[test]
    fn left_vertical_taskbar_places_panel_to_the_right_without_overlap() {
        let a = anchor_for((0, 680, 48, 32), (0, 0, 2560, 1440), (PANEL_WIDTH as i32, PANEL_HEIGHT as i32));
        let pos = compute_panel_position(&a);
        assert_eq!(pos.0, a.icon_x + a.icon_w + a.gap);
        assert!(!overlaps_icon(&a, pos));
    }

    #[test]
    fn right_vertical_taskbar_places_panel_to_the_left_without_overlap() {
        let a = anchor_for((2512, 680, 48, 32), (0, 0, 2560, 1440), (PANEL_WIDTH as i32, PANEL_HEIGHT as i32));
        let pos = compute_panel_position(&a);
        assert_eq!(pos.0, a.icon_x - a.win_w - a.gap);
        assert!(!overlaps_icon(&a, pos));
    }

    #[test]
    fn negative_monitor_coordinates_stay_inside_work_area() {
        let a = anchor_for((-60, 1420, 32, 40), (-2560, 0, 2560, 1460), (PANEL_WIDTH as i32, PANEL_HEIGHT as i32));
        let pos = compute_panel_position(&a);
        assert!(pos.0 >= a.area_x + a.margin);
        assert!(pos.0 + a.win_w <= a.area_x + a.area_w - a.margin);
        assert!(!overlaps_icon(&a, pos));
    }

    #[test]
    fn tiny_work_area_does_not_panic_and_stays_at_left_top_clamp() {
        let a = anchor_for((10, 10, 24, 24), (0, 0, 200, 200), (PANEL_WIDTH as i32, PANEL_HEIGHT as i32));
        let pos = compute_panel_position(&a);
        assert_eq!(pos.0, a.area_x);
        assert_eq!(pos.1, a.area_y);
    }

    #[test]
    fn blur_guard_ignores_only_short_grace_before_first_focus() {
        let now = Instant::now();
        let grace = Duration::from_millis(150);
        // Фокус уже получали — потеря фокуса всегда скрывает панель, даже сразу после показа.
        assert!(!should_ignore_blur(true, Some(now), now, grace));
        assert!(!should_ignore_blur(true, Some(now - Duration::from_millis(10)), now, grace));
        // Фокус ещё не дошёл: игнорируем только короткий внутренний переключ фокуса.
        assert!(!should_ignore_blur(false, None, now, grace));
        assert!(should_ignore_blur(false, Some(now - Duration::from_millis(50)), now, grace));
        assert!(should_ignore_blur(false, Some(now), now, grace));
        assert!(!should_ignore_blur(false, Some(now - Duration::from_millis(200)), now, grace));
    }

    #[test]
    fn pending_present_consumes_once_and_cancel_blocks_stale_present() {
        let state = TrayPanelState::default();
        state.mark_open_requested();
        assert!(state.consume_pending());
        assert!(!state.consume_pending());

        state.mark_open_requested();
        assert!(state.pending.load(Ordering::SeqCst));
        state.cancel_pending();
        assert!(!state.pending.load(Ordering::SeqCst));
        assert!(!state.consume_pending());
    }
}
