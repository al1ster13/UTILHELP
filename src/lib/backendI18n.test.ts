import { describe, expect, it } from 'vitest';
import { isAppUpdateCancelState, localizeBackendToast } from './backendI18n';

describe('localizeBackendToast', () => {
  it('при lang="ru" возвращает текст без изменений', () => {
    const out = localizeBackendToast('ru', 'Драйверы', 'Установка драйверов отменена');
    expect(out).toEqual({ title: 'Драйверы', message: 'Установка драйверов отменена' });
  });

  it('переводит типовые заголовки и фразы ядра на английский', () => {
    expect(localizeBackendToast('en', 'Драйверы', 'Установка драйверов отменена')).toEqual({
      title: 'Drivers',
      message: 'Driver update cancelled',
    });
    expect(localizeBackendToast('en', 'Обновление драйверов', 'Обновление драйверов уже выполняется')).toEqual({
      title: 'Driver update',
      message: 'Driver update is already running',
    });
    const started = localizeBackendToast('en', 'Загрузка', 'Начата загрузка: 7-Zip');
    expect(started.title).toBe('Download');
    expect(started.message).toBe('Download started: 7-Zip');
  });

  it('распознаёт штатную отмену скачивания обновления приложения', () => {
    expect(isAppUpdateCancelState('error: загрузка обновления отменена пользователем')).toBe(true);
    expect(isAppUpdateCancelState('error: Download cancelled')).toBe(true);
    expect(isAppUpdateCancelState('error: timeout')).toBe(false);
    expect(isAppUpdateCancelState('downloading')).toBe(false);
  });
});
