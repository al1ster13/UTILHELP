import type { ItemView } from './types';

/**
 * Драйверы, которые вендор запрещает скачивать сторонним программам.
 * AMD вместо установщика отдаёт страницу Download-Incomplete.html, поэтому
 * приложение открывает официальную страницу AMD для ручной загрузки.
 */
const MANUAL_PAGES: Record<string, string> = {
  'amd-adrenalin': 'https://www.amd.com/en/support/download/drivers.html',
  'amd-ryzen-master': 'https://www.amd.com/en/products/software/ryzen-master.html',
};

export function manualDownloadUrl(item: Pick<ItemView, 'id' | 'homepage'>): string | null {
  const fallback = MANUAL_PAGES[item.id];
  if (!fallback) return null;
  const homepage = item.homepage?.trim();
  return homepage && /^https?:\/\//i.test(homepage) ? homepage : fallback;
}

export function isManualDownload(item: Pick<ItemView, 'id' | 'homepage'>): boolean {
  return manualDownloadUrl(item) !== null;
}
