import { describe, expect, it } from 'vitest';
import { localized, sourceLabel, t, translationKeys, translationPair } from './i18n';

describe('localized', () => {
  it('falls back from empty Russian to English', () => {
    expect(localized({ ru: '', en: 'English only' }, 'ru')).toBe('English only');
    expect(localized({ ru: '   ', en: 'English only' }, 'ru')).toBe('English only');
  });

  it('falls back from empty English to Russian', () => {
    expect(localized({ ru: 'Только русский', en: '' }, 'en')).toBe('Только русский');
    expect(localized({ ru: 'Только русский', en: '  ' }, 'en')).toBe('Только русский');
  });

  it('prefers the requested language and returns empty when both are blank', () => {
    expect(localized({ ru: 'Рус', en: 'Eng' }, 'ru')).toBe('Рус');
    expect(localized({ ru: 'Рус', en: 'Eng' }, 'en')).toBe('Eng');
    expect(localized(null, 'ru')).toBe('');
    expect(localized({ ru: ' ', en: ' ' }, 'ru')).toBe('');
    expect(localized({ ru: '', en: '' }, 'en')).toBe('');
  });
});

describe('sourceLabel', () => {
  it('возвращает человеческие названия источников и не показывает сырой ключ', () => {
    expect(sourceLabel('ru', 'github')).toBe('Страница загрузок на GitHub');
    expect(sourceLabel('en', 'json_api')).toBe('Vendor API');
    expect(sourceLabel('ru', 'unknown-source')).toBe('Другой источник');
    expect(sourceLabel('en', 'unknown-source')).toBe('Other source');
  });
});

describe('i18n parity', () => {
  it('у каждого ключа есть непустые русская и английская строки', () => {
    for (const key of translationKeys()) {
      const pair = translationPair(key);
      expect(pair, key).toBeDefined();
      expect(pair?.[0].trim(), `${key} (ru)`).not.toBe('');
      expect(pair?.[1].trim(), `${key} (en)`).not.toBe('');
    }
  });

  it('ключи центра драйверов присутствуют и локализуются в обеих локалях', () => {
    const required = [
      'drivers.tabUpdates',
      'drivers.tabCatalog',
      'drivers.selectAll',
      'drivers.deselectAll',
      'drivers.installSelected',
      'drivers.state.downloading',
      'drivers.state.installed',
      'drivers.errorTitle',
      'drivers.updateErrorTitle',
      'drivers.openCenter',
    ];
    for (const key of required) {
      expect(t('ru', key), `${key} ru`).not.toBe(key);
      expect(t('en', key), `${key} en`).not.toBe(key);
      expect(t('ru', key)).not.toBe(t('en', key));
    }
  });
});
