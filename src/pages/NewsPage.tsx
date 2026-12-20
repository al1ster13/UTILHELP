import { useDeferredValue, useEffect, useMemo, useRef, useState } from 'react';
import { ChevronDown, ChevronUp, CloudOff, Globe, Loader2, Newspaper, Pin, RefreshCw, Search, X } from 'lucide-react';
import { localized, t } from '../lib/i18n';
import { formatNewsDate, formatNewsTime } from '../lib/format';
import { tagName } from '../lib/catalogFilter';
import { newsHaystack, normalizeNewsText } from '../lib/newsFilter';
import type { Lang, NewsFeed, TagDef } from '../lib/types';
import { TagChips } from '../components/CatalogCard';

const PAGE_SIZE = 10;

interface NewsPageProps {
  lang: Lang;
  feed: NewsFeed;
  tags: TagDef[];
  refreshing: boolean;
  targetId?: string | null;
  onRefresh: () => void;
}

export function NewsPage({ lang, feed, tags, refreshing, targetId, onRefresh }: NewsPageProps) {
  const initialExpanded = targetId && feed.items.some((item) => item.id === targetId) ? targetId : (feed.items[0]?.id ?? null);
  const [expanded, setExpanded] = useState<string | null>(initialExpanded);
  const [query, setQuery] = useState('');
  const deferredQuery = useDeferredValue(query);
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [visibleCount, setVisibleCount] = useState(PAGE_SIZE);
  const articleRefs = useRef<Record<string, HTMLElement | null>>({});

  useEffect(() => {
    setExpanded((prev) => (prev && feed.items.some((i) => i.id === prev) ? prev : feed.items[0]?.id ?? null));
  }, [feed]);

  useEffect(() => {
    setVisibleCount(PAGE_SIZE);
  }, [query, selectedTags, feed]);

  // Переход из обзора к конкретной новости: раскрываем её, сбрасываем фильтры, показываем нужную страницу и прокручиваем к карточке.
  useEffect(() => {
    if (!targetId) return;
    const index = feed.items.findIndex((item) => item.id === targetId);
    if (index === -1) return;
    setQuery('');
    setSelectedTags([]);
    setExpanded(targetId);
    setVisibleCount(Math.max(PAGE_SIZE, index + 1));
    const reduceMotion = document.documentElement.dataset.reduceMotion === 'true'
      || window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    const timer = window.setTimeout(() => {
      articleRefs.current[targetId]?.scrollIntoView({ behavior: reduceMotion ? 'auto' : 'smooth', block: 'start' });
    }, 80);
    return () => window.clearTimeout(timer);
  }, [targetId, feed.items]);

  const toggleTag = (id: string) => {
    setSelectedTags((prev) => (prev.includes(id) ? prev.filter((tag) => tag !== id) : [...prev, id]));
  };

  // Чипы тегов — только те, что встречаются в текущей ленте.
  const tagChips = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of feed.items) {
      for (const id of item.tags) counts.set(id, (counts.get(id) ?? 0) + 1);
    }
    const defs = new Map(tags.map((tag) => [tag.id, tag]));
    return Array.from(counts.entries())
      .map(([id, count]) => {
        const def = defs.get(id);
        return {
          id,
          count,
          name: tagName(id, lang, tags),
          color: def?.color ?? null,
          order: def?.sort_order ?? Number.MAX_SAFE_INTEGER,
        };
      })
      .sort((a, b) => a.order - b.order || a.name.localeCompare(b.name, lang));
  }, [feed.items, tags, lang]);

  const filtered = useMemo(() => {
    const q = normalizeNewsText(deferredQuery.trim());
    return feed.items.filter((item) => {
      if (selectedTags.length > 0 && !selectedTags.some((id) => item.tags.includes(id))) return false;
      if (q && !newsHaystack(item, tags).includes(q)) return false;
      return true;
    });
  }, [feed.items, deferredQuery, selectedTags, tags]);
  const searchPending = query !== deferredQuery;

  const visible = filtered.slice(0, visibleCount);
  const hasFilters = query.trim().length > 0 || selectedTags.length > 0;
  const resetFilters = () => {
    setQuery('');
    setSelectedTags([]);
  };

  return (
    <div className="page">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t(lang, 'nav.news')}</h1>
          <p className="page-subtitle">{t(lang, 'news.subtitle')}</p>
        </div>
        <div className="page-actions">
          <span className="badge badge-muted">
            {feed.offline ? <CloudOff size={11} aria-hidden="true" /> : <Globe size={11} aria-hidden="true" />}
            {t(lang, `news.source.${feed.source === 'remote' ? 'remote' : feed.source === 'cache' ? 'cache' : 'builtin'}`)}
            {feed.offline ? ` · ${t(lang, 'news.offline')}` : ''}
          </span>
          <button type="button" className="btn btn-secondary" onClick={onRefresh} disabled={refreshing}>
            {refreshing ? <Loader2 size={15} className="spin" /> : <RefreshCw size={15} />}
            {t(lang, 'news.refresh')}
          </button>
        </div>
      </div>

      {feed.offline && feed.items.length > 0 && (
        <div className="override-banner" role="status">
          <CloudOff size={15} aria-hidden="true" />
          <span>{t(lang, 'news.offlineHint')}</span>
        </div>
      )}

      {feed.items.length === 0 ? (
        <div className="card empty">
          <span className="empty-icon" aria-hidden="true"><Newspaper size={25} /></span>
          <div className="empty-title">{t(lang, 'news.empty')}</div>
          <button type="button" className="btn btn-secondary btn-sm" style={{ marginTop: 8 }} onClick={onRefresh} disabled={refreshing}>
            {refreshing ? <Loader2 size={14} className="spin" /> : <RefreshCw size={14} />}
            {t(lang, 'news.refresh')}
          </button>
        </div>
      ) : (
        <>
          <div className="news-toolbar">
            <div className="search-box">
              <span className="search-icon" aria-hidden="true"><Search size={15} /></span>
              <input
                className="input"
                data-search-input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={t(lang, 'news.search')}
                aria-label={t(lang, 'common.search')}
                spellCheck={false}
              />
              {query && (
                <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label={t(lang, 'common.reset')}>
                  <X size={13} />
                </button>
              )}
            </div>
            {hasFilters && (
              <button type="button" className="btn btn-secondary btn-sm" onClick={resetFilters}>
                {t(lang, 'catalog.resetFilters')}
              </button>
            )}
          </div>

          {tagChips.length > 0 && (
            <div className="chips tag-chips news-tags-row" role="group" aria-label={t(lang, 'news.tags')}>
              <button
                type="button"
                className={`chip tag-filter-chip ${selectedTags.length === 0 ? 'active' : ''}`}
                onClick={() => setSelectedTags([])}
                aria-pressed={selectedTags.length === 0}
              >
                {t(lang, 'common.all')}<span className="chip-count">{feed.items.length}</span>
              </button>
              {tagChips.map((tag) => {
                const active = selectedTags.includes(tag.id);
                const style = tag.color
                  ? { borderColor: tag.color, color: active ? 'var(--text)' : tag.color, background: active ? `${tag.color}2e` : undefined }
                  : undefined;
                return (
                  <button
                    type="button"
                    key={tag.id}
                    className={`chip tag-filter-chip ${active ? 'active' : ''}`}
                    style={style}
                    onClick={() => toggleTag(tag.id)}
                    aria-pressed={active}
                  >
                    <span className="tag-dot" style={tag.color ? { background: tag.color } : undefined} aria-hidden="true" />
                    {tag.name}<span className="chip-count">{tag.count}</span>
                  </button>
                );
              })}
            </div>
          )}

          <div className="filter-summary">
            <span className="filter-count" role="status" aria-live="polite">
              {t(lang, 'catalog.showing', { shown: filtered.length, total: feed.items.length })}
            </span>
          </div>

          {filtered.length === 0 ? (
            <div className="card empty">
              <span className="empty-icon" aria-hidden="true"><Search size={24} /></span>
              <div className="empty-title">{t(lang, 'common.noResults')}</div>
              <button type="button" className="btn btn-secondary btn-sm" style={{ marginTop: 8 }} onClick={resetFilters}>
                {t(lang, 'catalog.resetFilters')}
              </button>
            </div>
          ) : (
            <>
              <div className={`news-list ${searchPending ? 'is-pending' : ''}`} aria-busy={searchPending}>
                {visible.map((item, index) => {
                  const open = expanded === item.id;
                  const summary = localized(item.summary, lang).trim();
                  const bodyId = `news-body-${item.id}`;
                  return (
                    <article
                      key={item.id}
                      ref={(el) => { articleRefs.current[item.id] = el; }}
                      className={`news-card ${item.pinned ? 'pinned' : ''}`}
                      style={{ animationDelay: `${Math.min(index, 8) * 35}ms` }}
                    >
                      <div className="news-head">
                        <span className="news-date">{formatNewsDate(item, lang)}</span>
                        <div className="news-head-main">
                          <div className="news-title-row">
                            <h2 className="news-title">{localized(item.title, lang)}</h2>
                            {item.pinned && (
                              <span className="badge badge-pinned"><Pin size={10} aria-hidden="true" />{t(lang, 'news.pinned')}</span>
                            )}
                          </div>
                          {item.published_at && (
                            <div className="news-meta">
                              {t(lang, 'news.publishedTime', { time: formatNewsTime(item, lang) })}
                            </div>
                          )}
                        </div>
                      </div>
                      {summary && <p className="news-summary">{summary}</p>}
                      <TagChips ids={item.tags} lang={lang} tags={tags} />
                      <div className="news-body" id={bodyId} hidden={!open}>
                        {open && <div className="news-html" dangerouslySetInnerHTML={{ __html: localized(item.content_html, lang) }} />}
                      </div>
                      <div className="news-actions">
                        <button
                          type="button"
                          className="btn btn-ghost btn-xs"
                          onClick={() => setExpanded(open ? null : item.id)}
                          aria-expanded={open}
                          aria-controls={bodyId}
                        >
                          {open ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                          {open ? t(lang, 'news.collapse') : t(lang, 'news.readMore')}
                        </button>
                      </div>
                    </article>
                  );
                })}
              </div>
              {filtered.length > visibleCount && (
                <div className="news-more">
                  <button type="button" className="btn btn-secondary" onClick={() => setVisibleCount((v) => v + PAGE_SIZE)}>
                    {t(lang, 'news.showMore')} ({filtered.length - visibleCount})
                  </button>
                </div>
              )}
            </>
          )}
        </>
      )}
    </div>
  );
}
