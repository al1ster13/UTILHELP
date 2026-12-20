import { describe, expect, it } from 'vitest';
import { newsHaystack } from './newsFilter';
import type { NewsItem, TagDef } from './types';

const TAGS: TagDef[] = [
  { id: 'release', name: { ru: 'Релиз', en: 'Release' }, color: '#ff6a1a', sort_order: 10 },
];

const ITEM: NewsItem = {
  id: '2026-12-19-rust-2',
  title: { ru: 'Новости UTILHELP', en: 'UTILHELP news' },
  summary: { ru: 'Кратко', en: 'Short' },
  content_html: { ru: '<p>Текст <strong>новости</strong></p>', en: '<p>News body</p>' },
  published_at: '2026-12-19T10:00:00Z',
  date: '',
  time: '',
  sort_key: '2026-12-19T10:00:00Z',
  tags: ['release'],
  pinned: false,
};

describe('newsHaystack', () => {
  it('includes tag ids and localized tag names for search', () => {
    const haystack = newsHaystack(ITEM, TAGS);
    expect(haystack).toContain('release');
    expect(haystack).toContain('релиз');
  });

  it('finds a news item by tag id even without tag definitions', () => {
    expect(newsHaystack(ITEM, [])).toContain('release');
    expect(newsHaystack(ITEM, [])).not.toContain('релиз');
  });

  it('keeps title, summary and content search on both languages', () => {
    const haystack = newsHaystack(ITEM, TAGS);
    expect(haystack).toContain('utilhelp');
    expect(haystack).toContain('кратко');
    expect(haystack).toContain('short');
    expect(haystack).toContain('новости');
    expect(haystack).toContain('news body');
  });
});
