import type { AppEvent, ItemView } from './types';

type CatalogProgressEvent = Extract<AppEvent, { type: 'catalog_progress' }>;

/**
 * Точечно применяет прогресс обнаружения к элементу списка.
 * Возвращает ТОТ ЖЕ массив по ссылке, если элемент не найден или ни одно поле не изменилось —
 * это позволяет React useState bail-out пропускать ререндер страниц каталога/обзора.
 */
export function applyCatalogItemProgress(list: ItemView[], event: CatalogProgressEvent): ItemView[] {
  if (!event.item_id) return list;
  const idx = list.findIndex((item) => item.id === event.item_id);
  if (idx === -1) return list;

  const item = list[idx];
  const itemFinished = event.done > 0 || !!event.error || !!event.version;
  const resolving = itemFinished ? false : item.resolving;
  const discoveryError = itemFinished ? (event.error ?? null) : item.discovery_error;
  const hasNewVersion = !!(item.resolved && event.version && item.resolved.version !== event.version);
  const resolved = hasNewVersion ? { ...item.resolved!, version: event.version! } : item.resolved;

  if (
    resolving === item.resolving &&
    (discoveryError ?? null) === (item.discovery_error ?? null) &&
    resolved === item.resolved
  ) {
    return list;
  }

  const next = list.slice();
  next[idx] = {
    ...item,
    resolving,
    discovery_error: discoveryError,
    resolved,
  };
  return next;
}
