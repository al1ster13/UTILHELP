import type { AppUpdateInfo, Lang } from './types';

/** Должны совпадать с константами в src-tauri/src/tray_panel.rs. */
export const TRAY_PANEL_OPEN_EVENT = 'utilhelp://tray-panel-open';
export const TRAY_PANEL_SETTINGS_EVENT = 'utilhelp://tray-panel-settings';

export interface TrayPanelLabels {
  dialog: string;
  open: string;
  checkUpdates: string;
  drivers: string;
  autostart: string;
  quit: string;
}

export function trayPanelTexts(lang: Lang): TrayPanelLabels {
  if (lang === 'en') {
    return {
      dialog: 'UTILHELP menu',
      open: 'Open UTILHELP',
      checkUpdates: 'Check for updates',
      drivers: 'Driver center',
      autostart: 'Start with Windows',
      quit: 'Quit',
    };
  }
  return {
    dialog: 'Меню UTILHELP',
    open: 'Открыть UTILHELP',
    checkUpdates: 'Проверить обновления',
    drivers: 'Центр драйверов',
    autostart: 'Автозапуск с Windows',
    quit: 'Выход',
  };
}

/** Честная строка статуса: не пишет «обновлений не найдено», пока проверка не выполнялась успешно. */
export function trayStatusText(
  lang: Lang,
  update: AppUpdateInfo | null,
  checking: boolean,
  fallbackVersion: string,
  foundCount: number | null = null,
  busyAlready = false,
): string {
  const en = lang === 'en';
  if (checking) return en ? 'Checking for updates…' : 'Проверяем обновления…';
  if (busyAlready) return en ? 'Check already running' : 'Проверка уже выполняется';
  if (update?.error) return en ? 'Update check failed' : 'Не удалось проверить обновления';
  if (update?.available) {
    const version = update.latest_version || fallbackVersion.trim();
    if (version) return en ? `Version ${version} available` : `Доступна версия ${version}`;
    return en ? 'Update available' : 'Доступно обновление';
  }
  if (foundCount !== null && foundCount > 0) {
    return en ? `Updates found: ${foundCount}` : `Найдено обновлений: ${foundCount}`;
  }
  if (update || foundCount === 0) {
    return en ? 'No updates found' : 'Обновлений не найдено';
  }
  const version = fallbackVersion.trim();
  if (!version) return en ? 'Ready' : 'Готов к работе';
  return en ? `Version ${version}` : `Версия ${version}`;
}
