import { describe, expect, it } from 'vitest';
import type { AppUpdateInfo } from './types';
import { trayPanelTexts, trayStatusText } from './trayPanel';

function info(partial: Partial<AppUpdateInfo>): AppUpdateInfo {
  return {
    current_version: '2.1.0',
    latest_version: '2.1.0',
    available: false,
    release_name: 'UTILHELP 2.1.0',
    notes: '',
    release_url: 'https://github.com/al1ster13/UTILHELP/releases',
    ...partial,
  };
}

describe('trayPanelTexts', () => {
  it('returns Russian labels', () => {
    const t = trayPanelTexts('ru');
    expect(t.open).toBe('Открыть UTILHELP');
    expect(t.checkUpdates).toBe('Проверить обновления');
    expect(t.drivers).toBe('Центр драйверов');
    expect(t.autostart).toBe('Автозапуск с Windows');
    expect(t.quit).toBe('Выход');
  });

  it('returns English labels', () => {
    const t = trayPanelTexts('en');
    expect(t.open).toBe('Open UTILHELP');
    expect(t.checkUpdates).toBe('Check for updates');
    expect(t.drivers).toBe('Driver center');
    expect(t.autostart).toBe('Start with Windows');
    expect(t.quit).toBe('Quit');
  });
});

describe('trayStatusText', () => {
  it('shows checking state first', () => {
    expect(trayStatusText('ru', info({ available: true, latest_version: '2.2.0' }), true, '2.1.0')).toBe(
      'Проверяем обновления…',
    );
    expect(trayStatusText('en', null, true, '2.1.0')).toBe('Checking for updates…');
  });

  it('shows available version when update exists', () => {
    expect(
      trayStatusText('ru', info({ available: true, latest_version: '2.2.0' }), false, '2.1.0'),
    ).toBe('Доступна версия 2.2.0');
    expect(
      trayStatusText('en', info({ available: true, latest_version: '2.2.0' }), false, '2.1.0'),
    ).toBe('Version 2.2.0 available');
  });

  it('shows up to date only after a successful check', () => {
    expect(trayStatusText('ru', info({}), false, '2.1.0')).toBe('Обновлений не найдено');
    expect(trayStatusText('en', info({}), false, '2.1.0')).toBe('No updates found');
  });

  it('shows check failure instead of up to date on error', () => {
    expect(trayStatusText('ru', info({ error: 'сеть недоступна' }), false, '2.1.0')).toBe(
      'Не удалось проверить обновления',
    );
    expect(trayStatusText('en', info({ error: 'network' }), false, '2.1.0')).toBe('Update check failed');
  });

  it('never claims no updates before first check', () => {
    expect(trayStatusText('ru', null, false, '2.1.0')).toBe('Версия 2.1.0');
    expect(trayStatusText('en', null, false, '2.1.0')).toBe('Version 2.1.0');
  });

  it('reports found program updates when UTILHELP itself has none', () => {
    expect(trayStatusText('ru', info({}), false, '2.1.0', 3)).toBe('Найдено обновлений: 3');
    expect(trayStatusText('en', info({}), false, '2.1.0', 3)).toBe('Updates found: 3');
  });

  it('prefers concrete UTILHELP version when found updates include the app', () => {
    const u = info({ available: true, latest_version: '2.2.0' });
    expect(trayStatusText('ru', u, false, '2.1.0', 2)).toBe('Доступна версия 2.2.0');
  });

  it('falls back to up to date when found count is zero', () => {
    expect(trayStatusText('ru', info({}), false, '2.1.0', 0)).toBe('Обновлений не найдено');
    expect(trayStatusText('en', info({}), false, '2.1.0', 0)).toBe('No updates found');
  });

  it('never renders a bare version label when fallback version is empty', () => {
    expect(trayStatusText('ru', null, false, '')).toBe('Готов к работе');
    expect(trayStatusText('en', null, false, '')).toBe('Ready');
    expect(trayStatusText('ru', null, false, '   ')).toBe('Готов к работе');
    expect(trayStatusText('en', null, false, '')).not.toContain('Version ');
  });

  it('shows busy notice when a background check is already running', () => {
    expect(trayStatusText('ru', info({}), false, '2.1.0', null, true)).toBe(
      'Проверка уже выполняется',
    );
    expect(trayStatusText('en', info({}), false, '2.1.0', null, true)).toBe('Check already running');
    // busy важнее старого счётчика и старого «Обновлений не найдено», но ниже активного checking
    expect(trayStatusText('ru', info({}), false, '2.1.0', 0, true)).toBe('Проверка уже выполняется');
    expect(trayStatusText('ru', info({}), true, '2.1.0', null, true)).toBe('Проверяем обновления…');
  });
});
