import { describe, expect, it } from 'vitest';
import { isUpdateDownloadCancelled, resolveProbeUrl } from './settingsHelpers';

describe('resolveProbeUrl', () => {
  it('берёт введённый черновик вместо сохранённого URL', () => {
    expect(resolveProbeUrl(' https://draft.example.com ', 'https://utilhelp.ru')).toBe('https://draft.example.com');
  });

  it('при пустом или отсутствующем черновике использует сохранённый URL', () => {
    expect(resolveProbeUrl('   ', 'https://utilhelp.ru')).toBe('https://utilhelp.ru');
    expect(resolveProbeUrl(null, 'https://utilhelp.ru')).toBe('https://utilhelp.ru');
    expect(resolveProbeUrl(undefined, 'https://utilhelp.ru')).toBe('https://utilhelp.ru');
  });
});

describe('isUpdateDownloadCancelled', () => {
  it('распознаёт отмену скачивания на RU и EN в разных форматах', () => {
    expect(isUpdateDownloadCancelled('error: скачивание обновления отменено')).toBe(true);
    expect(isUpdateDownloadCancelled('Загрузка обновления отменена пользователем')).toBe(true);
    expect(isUpdateDownloadCancelled('Download cancelled')).toBe(true);
    expect(isUpdateDownloadCancelled('app update download was canceled')).toBe(true);
  });

  it('не принимает настоящие сетевые ошибки за отмену', () => {
    expect(isUpdateDownloadCancelled('Ошибка сети: connection timed out')).toBe(false);
    expect(isUpdateDownloadCancelled('')).toBe(false);
    expect(isUpdateDownloadCancelled(null)).toBe(false);
    // Отмена через UAC — не отмена скачивания обновления.
    expect(isUpdateDownloadCancelled('Запуск отменён пользователем')).toBe(false);
  });
});
