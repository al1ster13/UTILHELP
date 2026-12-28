import { describe, expect, it } from 'vitest';
import type { AppEvent, ItemView } from './types';
import { applyCatalogItemProgress } from './itemProgress';

type ProgressEvent = Extract<AppEvent, { type: 'catalog_progress' }>;

function item(id: string): ItemView {
  return {
    id,
    kind: 'program',
    name: { ru: id, en: id },
    category: 'other',
    tags: [],
    description: { ru: '', en: '' },
    match: { names: [], exe: [] },
    sources: [],
    recommended_for: [],
    featured: false,
    keywords: [],
    hidden: false,
    resolved: { item_id: id, version: '1.0', url: 'https://x', resolved_at: '', source: 'x', stale: false },
    installed: { installed: false },
    update_available: false,
    favorite: false,
    recommended: false,
    resolving: true,
  };
}

const ev = (overrides: Partial<ProgressEvent>): ProgressEvent => ({
  type: 'catalog_progress',
  done: 0,
  total: 2,
  item_id: '',
  name: '',
  ...overrides,
});

describe('applyCatalogItemProgress', () => {
  it('при пустом item_id возвращает исходный массив по ссылке', () => {
    const list = [item('a')];
    expect(applyCatalogItemProgress(list, ev({ item_id: '', done: 1, version: '2.0' }))).toBe(list);
  });

  it('при неизвестном id и при отсутствии изменений возвращает ту же ссылку', () => {
    const list = [item('a')];
    expect(applyCatalogItemProgress(list, ev({ item_id: 'missing' }))).toBe(list);
    // Уже resolving=true, error нет, itemFinished=false — ничего не меняется.
    expect(applyCatalogItemProgress(list, ev({ item_id: 'a' }))).toBe(list);
  });

  it('при изменении полей создаёт новый массив, сохраняя остальные элементы по ссылке', () => {
    const a = item('a');
    const b = item('b');
    const list = [a, b];
    const next = applyCatalogItemProgress(list, ev({ item_id: 'a', done: 1, version: '2.0' }));
    expect(next).not.toBe(list);
    expect(next[1]).toBe(b);
    expect(next[0].resolving).toBe(false);
    expect(next[0].resolved?.version).toBe('2.0');
    // Повтор того же события больше не меняет массив.
    expect(applyCatalogItemProgress(next, ev({ item_id: 'a', done: 1, version: '2.0' }))).toBe(next);
  });
});
