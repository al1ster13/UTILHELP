import { describe, expect, it } from 'vitest';
import { DEFAULT_FILTERS, categoryName, filterCatalog, tagName } from './catalogFilter';
import type { CategoryDef, ItemView, TagDef } from './types';

function makeItem(overrides: Partial<ItemView> & { id: string; name: ItemView['name'] }): ItemView {
  const base: ItemView = {
    id: overrides.id,
    kind: 'program',
    name: overrides.name,
    category: 'browsers',
    tags: [],
    publisher: null,
    homepage: null,
    description: { ru: '', en: '' },
    summary: null,
    license: null,
    icon: null,
    match: { names: [], exe: [] },
    sources: [],
    fallback: null,
    recommended_for: [],
    featured: false,
    keywords: [],
    hidden: false,
    updated_at: null,
    resolved: null,
    installed: { installed: false },
    update_available: false,
    favorite: false,
    recommended: false,
    resolving: false,
  };
  return { ...base, ...overrides };
}

const TAGS: TagDef[] = [
  { id: 'open-source', name: { ru: 'Открытый код', en: 'Open source' }, color: '#2ecc71', sort_order: 1 },
];

const CATEGORIES: CategoryDef[] = [
  { id: 'browsers', name: { ru: 'Браузеры', en: 'Browsers' }, sort_order: 1 },
  { id: 'office', name: { ru: 'Офис', en: 'Office' }, sort_order: 2 },
];

describe('filterCatalog', () => {
  it('finds items by tag id, tag localized name, and non-active language', () => {
    const items = [
      makeItem({
        id: 'browser-a',
        name: { ru: 'Браузер', en: 'Fast Browser' },
        tags: ['open-source'],
        summary: { ru: 'Быстрый обзор', en: 'Quick browsing' },
      }),
    ];
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'open-source' }, 'ru', [], TAGS).length).toBe(1);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'Fast' }, 'ru', [], []).length).toBe(1);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'Открытый' }, 'ru', [], TAGS).length).toBe(1);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'quick browsing' }, 'ru', [], TAGS).length).toBe(1);
  });

  it('normalizes ё to е and searches category name, publisher, keywords and installed name', () => {
    const items = [
      makeItem({
        id: 'office-a',
        name: { ru: 'Ёжик', en: 'Hedgehog' },
        category: 'office',
        publisher: 'Acme Corp',
        keywords: ['таблицы'],
        installed: { installed: true, name: 'MyInstalledApp' },
      }),
    ];
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'ежик' }, 'ru', CATEGORIES, TAGS).length).toBe(1);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'офис' }, 'ru', CATEGORIES, TAGS).length).toBe(1);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'acme' }, 'ru', CATEGORIES, TAGS).length).toBe(1);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'таблицы' }, 'ru', CATEGORIES, TAGS).length).toBe(1);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'myinstalledapp' }, 'ru', CATEGORIES, TAGS).length).toBe(1);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, query: 'missing' }, 'ru', CATEGORIES, TAGS).length).toBe(0);
  });

  it('combines categories with tags in any/all mode and status/favorites filters', () => {
    const items = [
      makeItem({
        id: 'a',
        name: { ru: 'A', en: 'A' },
        category: 'browsers',
        tags: ['open-source', 'fast'],
        installed: { installed: true },
        update_available: true,
        favorite: true,
      }),
      makeItem({
        id: 'b',
        name: { ru: 'B', en: 'B' },
        category: 'office',
        tags: ['open-source'],
        installed: { installed: true },
        favorite: false,
      }),
      makeItem({
        id: 'c',
        name: { ru: 'C', en: 'C' },
        category: 'browsers',
        tags: ['fast'],
        installed: { installed: false },
        favorite: true,
      }),
    ];
    const anyTags = { ...DEFAULT_FILTERS, tags: ['open-source', 'fast'], tagMode: 'any' as const };
    expect(filterCatalog(items, anyTags, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['a', 'b', 'c']);

    const allTags = { ...DEFAULT_FILTERS, tags: ['open-source', 'fast'], tagMode: 'all' as const };
    expect(filterCatalog(items, allTags, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['a']);

    const catAndTag = { ...DEFAULT_FILTERS, categories: ['browsers'], tags: ['open-source'], tagMode: 'any' as const };
    expect(filterCatalog(items, catAndTag, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['a']);

    const multiCat = { ...DEFAULT_FILTERS, categories: ['browsers', 'office'], tags: ['open-source'] };
    expect(filterCatalog(items, multiCat, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['a', 'b']);

    expect(filterCatalog(items, { ...DEFAULT_FILTERS, status: 'installed' }, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['a', 'b']);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, status: 'update' }, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['a']);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, status: 'not_installed' }, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['c']);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, favoritesOnly: true }, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['a', 'c']);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, status: 'not_installed', favoritesOnly: true }, 'ru', CATEGORIES, TAGS).map((i) => i.id)).toEqual(['c']);
  });

  it('sorts by name and updated_at', () => {
    const items = [
      makeItem({ id: 'old', name: { ru: 'Яблоко', en: 'Zebra' }, updated_at: '2025-01-01T00:00:00Z' }),
      makeItem({ id: 'none', name: { ru: 'Арбуз', en: 'Apple' }, updated_at: null }),
      makeItem({ id: 'new', name: { ru: 'Банан', en: 'Mango' }, updated_at: '2026-01-01T00:00:00Z' }),
    ];
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, sort: 'default' }, 'ru', [], []).map((i) => i.id)).toEqual(['old', 'none', 'new']);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, sort: 'name' }, 'ru', [], []).map((i) => i.id)).toEqual(['none', 'new', 'old']);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, sort: 'name' }, 'en', [], []).map((i) => i.id)).toEqual(['none', 'new', 'old']);
    expect(filterCatalog(items, { ...DEFAULT_FILTERS, sort: 'updated' }, 'ru', [], []).map((i) => i.id)).toEqual(['new', 'old', 'none']);
  });
});

describe('categoryName and tagName', () => {
  it('uses localized dictionary names with fallbacks', () => {
    expect(categoryName('browsers', 'ru', CATEGORIES)).toBe('Браузеры');
    expect(categoryName('browsers', 'en', CATEGORIES)).toBe('Browsers');
    expect(categoryName('office', 'ru', [])).toBe('Офис');
    expect(categoryName('unknown-cat', 'ru', CATEGORIES)).toBe('unknown-cat');
    expect(tagName('open-source', 'ru', TAGS)).toBe('Открытый код');
    expect(tagName('open-source', 'en', TAGS)).toBe('Open source');
    expect(tagName('missing-tag', 'ru', TAGS)).toBe('missing-tag');
  });
});
