import { describe, expect, it } from 'vitest';
import { humanizeError } from './errors';

describe('humanizeError', () => {
  it('переводит известные русские ошибки ядра в EN и прячет сырой текст в details', () => {
    const result = humanizeError('en', 'сеть недоступна: error sending request');
    expect(result.message).toBe('No connection to the server. Check your internet connection.');
    expect(result.details).toContain('сеть недоступна');
  });

  it('не показывает непереведённый русский техтекст в основной строке EN', () => {
    const result = humanizeError('en', 'неизвестная внутренняя ошибка ядра');
    expect(result.message).toBe('The operation failed. See details below.');
    expect(result.details).toBe('неизвестная внутренняя ошибка ядра');
  });

  it('в RU возвращает незнакомую ошибку как есть, а известную — с человеческим текстом', () => {
    expect(humanizeError('ru', 'неизвестная внутренняя ошибка ядра')).toEqual({ message: 'неизвестная внутренняя ошибка ядра' });
    const known = humanizeError('ru', 'SHA-256 установщика обновления не совпадает');
    expect(known.message).toBe('Файл повреждён: контрольная сумма не совпадает.');
    expect(known.details).toContain('SHA-256');
  });
});
