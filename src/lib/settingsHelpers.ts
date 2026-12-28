/** Чистые помощники для страницы настроек (проверка сервера и отмена скачивания обновления). */

/** URL для кнопки «Проверить»: введённый черновик имеет приоритет над сохранённым значением. */
export function resolveProbeUrl(draft: string | null | undefined, savedUrl: string): string {
  const candidate = (draft ?? '').trim();
  return candidate || savedUrl.trim();
}

/** Распознаёт отмену скачивания обновления пользователем, чтобы не рисовать её как красную ошибку. */
export function isUpdateDownloadCancelled(raw: string | null | undefined): boolean {
  const text = (raw ?? '').trim().replace(/^error:\s*/i, '').toLowerCase();
  if (!text) return false;
  const hasCancel = /отмен[её]н|отмена\b|cancel/.test(text);
  const hasDownload = /скачив|загрузк|обновлен|download|update/.test(text);
  return hasCancel && hasDownload;
}
