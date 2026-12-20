import { localized, t } from './i18n';
import type { CategoryDef, ItemView, Lang, TagDef } from './types';

export type FilterKind = 'program' | 'driver';

export interface CatalogFilterState {
  query: string;
  categories: string[];
  tags: string[];
  tagMode: 'any' | 'all';
  status: 'all' | 'installed' | 'update' | 'not_installed';
  favoritesOnly: boolean;
  sort: 'default' | 'name' | 'updated';
}

export const DEFAULT_FILTERS: CatalogFilterState = {
  query: '',
  categories: [],
  tags: [],
  tagMode: 'any',
  status: 'all',
  favoritesOnly: false,
  sort: 'default',
};

function emptyFilters(): CatalogFilterState {
  return { ...DEFAULT_FILTERS, categories: [], tags: [] };
}

export function filtersStorageKey(kind: FilterKind): string {
  return kind === 'program' ? 'utilhelp.filters.programs' : 'utilhelp.filters.drivers';
}

function asStringArray(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string') : [];
}

export function loadFilters(kind: FilterKind): CatalogFilterState {
  try {
    const raw = localStorage.getItem(filtersStorageKey(kind));
    if (!raw) return emptyFilters();
    const parsed = JSON.parse(raw) as Partial<CatalogFilterState> | null;
    if (!parsed || typeof parsed !== 'object') return emptyFilters();
    const tagMode = parsed.tagMode === 'all' ? 'all' : 'any';
    const status =
      parsed.status === 'installed' || parsed.status === 'update' || parsed.status === 'not_installed'
        ? parsed.status
        : 'all';
    const sort = parsed.sort === 'name' || parsed.sort === 'updated' ? parsed.sort : 'default';
    return {
      query: typeof parsed.query === 'string' ? parsed.query : '',
      categories: asStringArray(parsed.categories),
      tags: asStringArray(parsed.tags),
      tagMode,
      status,
      favoritesOnly: parsed.favoritesOnly === true,
      sort,
    };
  } catch {
    return emptyFilters();
  }
}

export function saveFilters(kind: FilterKind, state: CatalogFilterState): void {
  try {
    localStorage.setItem(filtersStorageKey(kind), JSON.stringify(state));
  } catch {
    /* хранилище может быть недоступно */
  }
}

export function clearFilters(kind: FilterKind): void {
  try {
    localStorage.removeItem(filtersStorageKey(kind));
  } catch {
    /* хранилище может быть недоступно */
  }
}

function normalize(text: string): string {
  return text.toLowerCase().replace(/ё/g, 'е');
}

export function categoryName(id: string, lang: Lang, categories: CategoryDef[]): string {
  const def = categories.find((c) => c.id === id);
  if (def) {
    const name = localized(def.name, lang).trim();
    if (name) return name;
  }
  const fallback = t(lang, `cat.${id}`);
  return fallback === `cat.${id}` ? id : fallback;
}

export function tagName(id: string, lang: Lang, tags: TagDef[]): string {
  const def = tags.find((tag) => tag.id === id);
  if (def) {
    const name = localized(def.name, lang).trim();
    if (name) return name;
  }
  return id;
}

interface HaystackCacheEntry {
  lang: Lang;
  categories: CategoryDef[];
  tags: TagDef[];
  value: string;
}

// Кеш нормализованной строки поиска по объекту элемента и ссылкам на справочники.
const haystackCache = new WeakMap<ItemView, HaystackCacheEntry>();

function haystack(item: ItemView, lang: Lang, categories: CategoryDef[], tags: TagDef[]): string {
  const cached = haystackCache.get(item);
  if (cached && cached.lang === lang && cached.categories === categories && cached.tags === tags) {
    return cached.value;
  }
  const categoryDef = categories.find((c) => c.id === item.category);
  const parts: string[] = [
    item.name.ru,
    item.name.en,
    item.summary?.ru ?? '',
    item.summary?.en ?? '',
    item.description.ru,
    item.description.en,
    item.publisher ?? '',
    item.keywords.join(' '),
    item.id,
    item.installed.name ?? '',
    item.category,
    categoryDef?.name.ru ?? '',
    categoryDef?.name.en ?? '',
    categoryName(item.category, lang, categories),
  ];
  for (const tagId of item.tags) {
    const def = tags.find((tag) => tag.id === tagId);
    parts.push(tagId);
    if (def) {
      parts.push(def.name.ru, def.name.en);
    }
    parts.push(tagName(tagId, lang, tags));
  }
  const value = normalize(parts.join(' '));
  haystackCache.set(item, { lang, categories, tags, value });
  return value;
}

export function filterCatalog(
  items: ItemView[],
  filters: CatalogFilterState,
  lang: Lang,
  categories: CategoryDef[],
  tags: TagDef[],
): ItemView[] {
  const q = normalize(filters.query.trim());
  const selectedCats = new Set(filters.categories);
  const selectedTags = new Set(filters.tags);

  const filtered = items.filter((item) => {
    if (filters.favoritesOnly && !item.favorite) return false;
    if (selectedCats.size > 0 && !selectedCats.has(item.category)) return false;
    if (selectedTags.size > 0) {
      if (filters.tagMode === 'all') {
        for (const tagId of selectedTags) {
          if (!item.tags.includes(tagId)) return false;
        }
      } else if (!item.tags.some((tagId) => selectedTags.has(tagId))) {
        return false;
      }
    }
    if (filters.status === 'installed' && !item.installed.installed) return false;
    if (filters.status === 'update' && !item.update_available) return false;
    if (filters.status === 'not_installed' && item.installed.installed) return false;
    if (q && !haystack(item, lang, categories, tags).includes(q)) return false;
    return true;
  });

  if (filters.sort === 'default') return filtered;

  const byName = (a: ItemView, b: ItemView) => localized(a.name, lang).localeCompare(localized(b.name, lang), lang);
  const sorted = filtered.slice();
  if (filters.sort === 'name') {
    sorted.sort(byName);
  } else {
    sorted.sort((a, b) => {
      const ua = a.updated_at ?? '';
      const ub = b.updated_at ?? '';
      if (ua && ub) {
        const cmp = ub.localeCompare(ua);
        return cmp !== 0 ? cmp : byName(a, b);
      }
      if (ua) return -1;
      if (ub) return 1;
      return byName(a, b);
    });
  }
  return sorted;
}
