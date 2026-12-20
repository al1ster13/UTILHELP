import type { NewsItem, TagDef } from './types';

/** Нормализация текста новостей: нижний регистр и ё → е. */
export function normalizeNewsText(text: string): string {
  return text.toLowerCase().replace(/ё/g, 'е');
}

function stripHtml(html: string): string {
  return html.replace(/<[^>]*>/g, ' ');
}

/**
 * Строка поиска по новости: заголовок, краткое описание и содержимое на обоих языках,
 * а также id тегов и их локализованные названия.
 */
export function newsHaystack(item: NewsItem, tags: TagDef[] = []): string {
  const parts: string[] = [
    item.title.ru,
    item.title.en,
    item.summary?.ru ?? '',
    item.summary?.en ?? '',
    stripHtml(item.content_html.ru),
    stripHtml(item.content_html.en),
  ];
  for (const tagId of item.tags) {
    parts.push(tagId);
    const def = tags.find((tag) => tag.id === tagId);
    if (def) {
      parts.push(def.name.ru, def.name.en);
    }
  }
  return normalizeNewsText(parts.join(' '));
}
