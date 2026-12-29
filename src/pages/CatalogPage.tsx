import { memo, useDeferredValue, useEffect, useMemo, useState, type ReactNode } from 'react';
import { ArrowUpCircle, CheckCircle2, ChevronDown, ChevronUp, CircleDashed, FolderOpen, Heart, LayoutGrid, List, Loader2, Package, RefreshCw, ScanSearch, Search, Tag, TriangleAlert, X } from 'lucide-react';
import { humanizeError } from '../lib/errors';
import { t } from '../lib/i18n';
import {
  DEFAULT_FILTERS,
  categoryName,
  clearFilters,
  filterCatalog,
  loadFilters,
  saveFilters,
  tagName,
  type CatalogFilterState,
  type FilterKind,
} from '../lib/catalogFilter';
import type { CatalogMeta, CatalogProgress, CategoryDef, ItemView, Lang, TagDef, ViewMode } from '../lib/types';
import { CatalogCard, CatalogRow, type CatalogActions } from '../components/CatalogCard';

interface CatalogPageProps {
  kind: 'program' | 'driver';
  items: ItemView[];
  lang: Lang;
  view: ViewMode;
  categories: CategoryDef[];
  tags: TagDef[];
  catalogMeta?: CatalogMeta | null;
  scanning: boolean;
  refreshing: boolean;
  progress: CatalogProgress;
  busyIds: Set<string>;
  pausedIds: Set<string>;
  pausableIds: Set<string>;
  /** Начальный фильтр статуса при переходе «Все обновления» с обзора. */
  initialStatus?: CatalogFilterState['status'];
  actions: CatalogActions;
  onScan: () => void;
  onRefresh: () => void;
  onSetView: (mode: ViewMode) => void;
  /** Слот подвкладок раздела «Драйверы»; для программ не передаётся. */
  subTabs?: ReactNode;
}

function emptyFilters(): CatalogFilterState {
  return { ...DEFAULT_FILTERS, categories: [], tags: [] };
}

function statusLabelKey(status: CatalogFilterState['status']): string {
  if (status === 'installed') return 'catalog.filter.installed';
  if (status === 'update') return 'catalog.status.updates';
  if (status === 'not_installed') return 'catalog.status.notInstalled';
  return 'catalog.filter.all';
}

function isDefaultFilters(filters: CatalogFilterState): boolean {
  return (
    filters.query === '' &&
    filters.categories.length === 0 &&
    filters.tags.length === 0 &&
    (filters.tags.length === 0 || filters.tagMode === 'any') &&
    filters.status === 'all' &&
    !filters.favoritesOnly &&
    filters.sort === 'default'
  );
}

export const CatalogPage = memo(function CatalogPage({ kind, items, lang, view, categories, tags, catalogMeta, scanning, refreshing, progress, busyIds, pausedIds, pausableIds, initialStatus, actions, onScan, onRefresh, onSetView, subTabs }: CatalogPageProps) {
  const isPrograms = kind === 'program';
  const filterKind: FilterKind = isPrograms ? 'program' : 'driver';
  const [filters, setFilters] = useState<CatalogFilterState>(() => {
    const loaded = loadFilters(filterKind);
    return initialStatus ? { ...loaded, status: initialStatus } : loaded;
  });
  const deferredQuery = useDeferredValue(filters.query);
  const [showAllTags, setShowAllTags] = useState(false);
  const [showAllCategories, setShowAllCategories] = useState(false);
  const TAG_LIMIT = 12;
  const CATEGORY_LIMIT = 10;
  const busy = refreshing || progress.running;
  const catalogError = catalogMeta?.error ? humanizeError(lang, catalogMeta.error) : null;

  // Переход «Все обновления» с обзора: применяем статус один раз при изменении пресета.
  useEffect(() => {
    if (!initialStatus) return;
    setFilters((prev) => (prev.status === initialStatus ? prev : { ...prev, status: initialStatus }));
  }, [initialStatus]);

  // Восстановленные фильтры сохраняются при каждом изменении; пустой набор очищает ключ.
  useEffect(() => {
    if (isDefaultFilters(filters)) clearFilters(filterKind);
    else saveFilters(filterKind, filters);
  }, [filterKind, filters]);

  const update = (patch: Partial<CatalogFilterState>) => setFilters((prev) => ({ ...prev, ...patch }));
  const resetAll = () => setFilters(emptyFilters());

  const toggleCategory = (id: string) => {
    update({
      categories: filters.categories.includes(id)
        ? filters.categories.filter((c) => c !== id)
        : [...filters.categories, id],
    });
  };

  const toggleTag = (id: string) => {
    const next = filters.tags.includes(id) ? filters.tags.filter((tag) => tag !== id) : [...filters.tags, id];
    // Без выбранных тегов режим «все теги» не имеет смысла — возвращаем «любой тег».
    update(next.length === 0 ? { tags: next, tagMode: 'any' } : { tags: next });
  };

  // Счётчики категорий — по всем items данного kind, чтобы не прыгали при фильтрации.
  const categoryChips = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of items) counts.set(item.category, (counts.get(item.category) ?? 0) + 1);
    const order = new Map(categories.map((c) => [c.id, c.sort_order]));
    return Array.from(counts.entries())
      .map(([id, count]) => ({
        id,
        count,
        name: categoryName(id, lang, categories),
        order: order.get(id) ?? Number.MAX_SAFE_INTEGER,
      }))
      .sort((a, b) => a.order - b.order || a.name.localeCompare(b.name, lang));
  }, [items, categories, lang]);

  const tagChips = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of items) {
      for (const tag of item.tags) counts.set(tag, (counts.get(tag) ?? 0) + 1);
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
  }, [items, tags, lang]);

  // Отложенный запрос: пока пользователь печатает, тяжёлая фильтрация не перезапускается на каждый символ.
  const deferredFilters = useMemo<CatalogFilterState>(() => ({
    query: deferredQuery,
    categories: filters.categories,
    tags: filters.tags,
    tagMode: filters.tagMode,
    status: filters.status,
    favoritesOnly: filters.favoritesOnly,
    sort: filters.sort,
  }), [deferredQuery, filters.categories, filters.tags, filters.tagMode, filters.status, filters.favoritesOnly, filters.sort]);
  const filtered = useMemo(
    () => filterCatalog(items, deferredFilters, lang, categories, tags),
    [items, deferredFilters, lang, categories, tags],
  );
  const searchPending = filters.query !== deferredQuery;

  const activeChips: { key: string; label: string; onRemove: () => void }[] = [];
  if (filters.query.trim()) {
    activeChips.push({
      key: 'query',
      label: t(lang, 'catalog.searchFilter', { query: filters.query.trim() }),
      onRemove: () => update({ query: '' }),
    });
  }
  for (const id of filters.categories) {
    activeChips.push({ key: `cat:${id}`, label: categoryName(id, lang, categories), onRemove: () => toggleCategory(id) });
  }
  for (const id of filters.tags) {
    activeChips.push({ key: `tag:${id}`, label: tagName(id, lang, tags), onRemove: () => toggleTag(id) });
  }
  if (filters.tags.length > 0 && filters.tagMode === 'all') {
    activeChips.push({
      key: 'tagMode',
      label: t(lang, 'catalog.tags.matchAll'),
      onRemove: () => update({ tagMode: 'any' }),
    });
  }
  if (filters.status !== 'all') {
    activeChips.push({
      key: 'status',
      label: t(lang, statusLabelKey(filters.status)),
      onRemove: () => update({ status: 'all' }),
    });
  }
  if (filters.favoritesOnly) {
    activeChips.push({
      key: 'favorites',
      label: t(lang, 'catalog.filter.favorites'),
      onRemove: () => update({ favoritesOnly: false }),
    });
  }

  const favoritesCount = items.filter((i) => i.favorite).length;
  const statusCounts = useMemo(() => ({
    all: items.length,
    update: items.filter((i) => i.update_available).length,
    installed: items.filter((i) => i.installed.installed).length,
    not_installed: items.filter((i) => !i.installed.installed).length,
  }), [items]);
  const statusOptions: { value: CatalogFilterState['status']; label: string; count: number; icon: ReactNode; extraClass?: string }[] = [
    { value: 'all', label: t(lang, 'catalog.filter.all'), count: statusCounts.all, icon: <Package size={14} aria-hidden="true" /> },
    {
      value: 'update',
      label: t(lang, 'catalog.status.updates'),
      count: statusCounts.update,
      icon: <ArrowUpCircle size={14} aria-hidden="true" />,
      extraClass: 'status-chip-update',
    },
    { value: 'installed', label: t(lang, 'catalog.filter.installed'), count: statusCounts.installed, icon: <CheckCircle2 size={14} aria-hidden="true" /> },
    { value: 'not_installed', label: t(lang, 'catalog.status.notInstalled'), count: statusCounts.not_installed, icon: <CircleDashed size={14} aria-hidden="true" /> },
  ];
  const title = isPrograms ? t(lang, 'nav.programs') : t(lang, 'nav.drivers');
  const subtitle = isPrograms
    ? t(lang, 'catalog.programsSubtitle', { count: items.length })
    : t(lang, 'catalog.driversSubtitle', { count: items.length });
  const progressPercent = progress.total > 0 ? Math.min(100, Math.max(0, (progress.done / progress.total) * 100)) : 0;

  return (
    <div className="page">
      {subTabs}
      <div
        id={kind === 'driver' && subTabs ? 'drivers-panel-catalog' : undefined}
        role={kind === 'driver' && subTabs ? 'tabpanel' : undefined}
        aria-labelledby={kind === 'driver' && subTabs ? 'drivers-tab-catalog' : undefined}
      >
      <div className="page-header">
        <div>
          <h1 className="page-title">{title}</h1>
          <p className="page-subtitle">{subtitle}</p>
        </div>
        <div className="page-actions">
          <button type="button" className="btn btn-secondary" onClick={onScan} disabled={scanning}>
            {scanning ? <Loader2 size={15} className="spin" /> : <ScanSearch size={15} />}
            {scanning ? t(lang, 'catalog.scanning') : t(lang, 'catalog.scan')}
          </button>
          <button type="button" className="btn btn-primary" onClick={onRefresh} disabled={busy}>
            {busy ? <Loader2 size={15} className="spin" /> : <RefreshCw size={15} />}
            {busy ? t(lang, 'catalog.refreshing') : t(lang, 'catalog.refresh')}
          </button>
        </div>
      </div>

      {catalogError && (
        <div className="card server-error-banner" role="status">
          <TriangleAlert size={16} style={{ color: 'var(--warning)', flex: '0 0 auto' }} aria-hidden="true" />
          <span className="muted grow" style={{ fontSize: 13 }} title={catalogError.details}>
            {catalogError.message}
          </span>
          <button type="button" className="btn btn-secondary btn-sm" onClick={onRefresh} disabled={busy}>{t(lang, 'catalog.refresh')}</button>
        </div>
      )}

      {busy && (
        <div className="card catalog-progress" role="status" aria-live="polite">
          <Loader2 size={15} className="spin" style={{ color: 'var(--accent)', flex: '0 0 auto' }} aria-hidden="true" />
          {progress.total > 0 ? (
            <>
              <span className="muted" style={{ fontSize: 13 }}>{t(lang, 'catalog.progress', { done: progress.done, total: progress.total })}</span>
              <div
                className="progress grow"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(progressPercent)}
                aria-label={t(lang, 'catalog.progress', { done: progress.done, total: progress.total })}
              >
                <div className="progress-bar" style={{ width: `${progressPercent}%` }} />
              </div>
            </>
          ) : (
            <span className="muted" style={{ fontSize: 13 }}>{t(lang, 'catalog.loadingVersions')}</span>
          )}
        </div>
      )}

      {items.length === 0 ? (
        <div className="card empty">
          <span className="empty-icon" aria-hidden="true"><Package size={24} /></span>
          <div className="empty-title">{t(lang, isPrograms ? 'catalog.emptyPrograms' : 'catalog.emptyDrivers')}</div>
          <div className="empty-text">{t(lang, 'catalog.emptyCatalogHint')}</div>
          <button type="button" className="btn btn-secondary btn-sm" style={{ marginTop: 8 }} onClick={onRefresh} disabled={busy}>
            {t(lang, 'catalog.refresh')}
          </button>
        </div>
      ) : (
        <>
          <div className="toolbar">
            <div className="search-box">
              <span className="search-icon" aria-hidden="true"><Search size={15} /></span>
              <input
                className="input"
                data-search-input
                value={filters.query}
                onChange={(e) => update({ query: e.target.value })}
                placeholder={t(lang, isPrograms ? 'catalog.searchPrograms' : 'catalog.searchDrivers')}
                aria-label={t(lang, 'common.search')}
                spellCheck={false}
              />
              {filters.query && (
                <button type="button" className="search-clear" onClick={() => update({ query: '' })} aria-label={t(lang, 'common.reset')}><X size={13} /></button>
              )}
            </div>
            <div className="toolbar-right">
              <select
                className="select"
                value={filters.sort}
                onChange={(e) => update({ sort: e.target.value as CatalogFilterState['sort'] })}
                aria-label={t(lang, 'catalog.sort')}
                title={t(lang, 'catalog.sort')}
              >
                <option value="default">{t(lang, 'catalog.sort.default')}</option>
                <option value="name">{t(lang, 'catalog.sort.name')}</option>
                <option value="updated">{t(lang, 'catalog.sort.updated')}</option>
              </select>
              <div className="segmented" role="group" aria-label={t(lang, 'catalog.view')}>
                <button type="button" className={view === 'grid' ? 'active' : ''} onClick={() => onSetView('grid')} title={t(lang, 'catalog.grid')} aria-pressed={view === 'grid'}>
                  <LayoutGrid size={14} />{t(lang, 'catalog.grid')}
                </button>
                <button type="button" className={view === 'list' ? 'active' : ''} onClick={() => onSetView('list')} title={t(lang, 'catalog.list')} aria-pressed={view === 'list'}>
                  <List size={14} />{t(lang, 'catalog.list')}
                </button>
              </div>
            </div>
          </div>

          <section className="filter-section" aria-label={t(lang, 'catalog.status')}>
            <div className="status-bar">
              <div className="status-chips" role="group" aria-label={t(lang, 'catalog.status')}>
                {statusOptions.map((option) => {
                  const active = filters.status === option.value;
                  return (
                    <button
                      type="button"
                      key={option.value}
                      className={`status-chip ${option.extraClass ?? ''} ${active ? 'active' : ''}`}
                      onClick={() => update({ status: option.value })}
                      aria-pressed={active}
                    >
                      {option.icon}
                      <span>{option.label}</span>
                      <span className="chip-count">{option.count}</span>
                    </button>
                  );
                })}
              </div>
              <button
                type="button"
                className={`status-chip favorites-chip ${filters.favoritesOnly ? 'active' : ''}`}
                onClick={() => update({ favoritesOnly: !filters.favoritesOnly })}
                aria-pressed={filters.favoritesOnly}
              >
                <Heart size={14} aria-hidden="true" />
                <span>{t(lang, 'catalog.favorites')}</span>
                <span className="chip-count">{favoritesCount}</span>
              </button>
            </div>

            <div className="filter-group">
              <div className="filter-group-head">
                <h2 className="filter-group-title">
                  <FolderOpen size={14} aria-hidden="true" />
                  {t(lang, 'catalog.category')}
                </h2>
                {filters.categories.length > 0 && (
                  <button type="button" className="filter-group-clear" onClick={() => update({ categories: [] })}>
                    {t(lang, 'common.reset')} ({filters.categories.length})
                  </button>
                )}
              </div>
              <div className="chips filter-chips" role="group" aria-label={t(lang, 'catalog.category')}>
                <button
                  type="button"
                  className={`chip ${filters.categories.length === 0 ? 'active' : ''}`}
                  onClick={() => update({ categories: [] })}
                  aria-pressed={filters.categories.length === 0}
                >
                  {t(lang, 'common.all')}<span className="chip-count">{items.length}</span>
                </button>
                {(showAllCategories || categoryChips.length <= CATEGORY_LIMIT
                  ? categoryChips
                  : categoryChips.filter((cat, index) => index < CATEGORY_LIMIT || filters.categories.includes(cat.id))
                ).map((cat) => (
                  <button
                    type="button"
                    key={cat.id}
                    className={`chip ${filters.categories.includes(cat.id) ? 'active' : ''}`}
                    onClick={() => toggleCategory(cat.id)}
                    aria-pressed={filters.categories.includes(cat.id)}
                  >
                    {cat.name}<span className="chip-count">{cat.count}</span>
                  </button>
                ))}
                {categoryChips.length > CATEGORY_LIMIT && (
                  <button
                    type="button"
                    className="chip category-toggle-chip"
                    onClick={() => setShowAllCategories((value) => !value)}
                    aria-expanded={showAllCategories}
                  >
                    {showAllCategories ? <ChevronUp size={13} aria-hidden="true" /> : <ChevronDown size={13} aria-hidden="true" />}
                    {showAllCategories
                      ? t(lang, 'catalog.collapse')
                      : t(lang, 'catalog.showAllCount', { count: categoryChips.length })}
                  </button>
                )}
              </div>
            </div>

            {tagChips.length > 0 && (
              <div className="filter-group filter-group-tags">
                <div className="filter-group-head">
                  <h2 className="filter-group-title">
                    <Tag size={14} aria-hidden="true" />
                    {t(lang, 'catalog.tags')}
                  </h2>
                  <div className="segmented tag-mode-switch" role="group" aria-label={t(lang, 'catalog.tags.mode')}>
                    <button
                      type="button"
                      className={filters.tagMode === 'any' ? 'active' : ''}
                      onClick={() => update({ tagMode: 'any' })}
                      aria-pressed={filters.tagMode === 'any'}
                      title={t(lang, 'catalog.tags.any')}
                    >
                      {t(lang, 'catalog.tags.anyTag')}
                    </button>
                    <button
                      type="button"
                      className={filters.tagMode === 'all' ? 'active' : ''}
                      onClick={() => update({ tagMode: 'all' })}
                      aria-pressed={filters.tagMode === 'all'}
                      title={t(lang, 'catalog.tags.matchAll')}
                    >
                      {t(lang, 'catalog.tags.all')}
                    </button>
                  </div>
                </div>
                <div className="chips filter-chips tag-chips" role="group" aria-label={t(lang, 'catalog.tags')}>
                  {(showAllTags || tagChips.length <= TAG_LIMIT
                    ? tagChips
                    : tagChips.filter((tag, index) => index < TAG_LIMIT || filters.tags.includes(tag.id))
                  ).map((tag) => {
                    const active = filters.tags.includes(tag.id);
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
                        title={tag.color ? undefined : tag.name}
                      >
                        <span className="tag-dot" style={tag.color ? { background: tag.color } : undefined} aria-hidden="true" />
                        {tag.name}<span className="chip-count">{tag.count}</span>
                      </button>
                    );
                  })}
                  {tagChips.length > TAG_LIMIT && (
                    <button
                      type="button"
                      className="chip tag-filter-chip tag-toggle-chip"
                      onClick={() => setShowAllTags((value) => !value)}
                      aria-expanded={showAllTags}
                    >
                      {showAllTags ? <ChevronUp size={13} aria-hidden="true" /> : <ChevronDown size={13} aria-hidden="true" />}
                      {showAllTags ? t(lang, 'catalog.collapse') : t(lang, 'catalog.tags.showAll', { count: tagChips.length })}
                    </button>
                  )}
                </div>
              </div>
            )}
          </section>

          <div className="filter-summary">
            <span className="filter-count" role="status" aria-live="polite">{t(lang, 'catalog.showing', { shown: filtered.length, total: items.length })}</span>
            {activeChips.length > 0 && (
              <div className="active-filters" aria-label={t(lang, 'catalog.activeFilters')}>
                {activeChips.map((chip) => (
                  <button
                    type="button"
                    key={chip.key}
                    className="chip chip-removable active"
                    onClick={chip.onRemove}
                    title={t(lang, 'catalog.removeFilter')}
                    aria-label={`${t(lang, 'catalog.removeFilter')}: ${chip.label}`}
                  >
                    {chip.label}<X size={12} />
                  </button>
                ))}
                <button type="button" className="btn btn-secondary btn-sm" onClick={resetAll}>
                  {t(lang, 'catalog.resetFilters')}
                </button>
              </div>
            )}
          </div>

          {filtered.length === 0 ? (
            <div className="card empty">
              <span className="empty-icon" aria-hidden="true"><Search size={24} /></span>
              <div className="empty-title">{t(lang, 'catalog.noItems')}</div>
              <div className="empty-text">{t(lang, 'catalog.noItemsHint')}</div>
              <button type="button" className="btn btn-secondary btn-sm" style={{ marginTop: 8 }} onClick={resetAll}>
                {t(lang, 'catalog.resetFilters')}
              </button>
            </div>
          ) : view === 'grid' ? (
            <div className={`catalog-grid ${searchPending ? 'is-pending' : ''}`} aria-busy={searchPending}>
              {filtered.map((item, index) => (
                <CatalogCard
                  key={item.id}
                  item={item}
                  lang={lang}
                  index={index}
                  busy={busyIds.has(item.id)}
                  paused={pausedIds.has(item.id)}
                  canPause={pausableIds.has(item.id)}
                  actions={actions}
                  categories={categories}
                  tags={tags}
                />
              ))}
            </div>
          ) : (
            <div className={`catalog-list ${searchPending ? 'is-pending' : ''}`} aria-busy={searchPending}>
              <div className="list-head">
                <span>{t(lang, 'library.colName')}</span>
                <span>{t(lang, 'catalog.publisher')}</span>
                <span>{t(lang, 'catalog.status')}</span>
                <span style={{ textAlign: 'right' }}>{t(lang, 'library.colActions')}</span>
              </div>
              {filtered.map((item, index) => (
                <CatalogRow
                  key={item.id}
                  item={item}
                  lang={lang}
                  index={index}
                  busy={busyIds.has(item.id)}
                  paused={pausedIds.has(item.id)}
                  canPause={pausableIds.has(item.id)}
                  actions={actions}
                  categories={categories}
                />
              ))}
            </div>
          )}
        </>
      )}
      </div>
    </div>
  );
});
