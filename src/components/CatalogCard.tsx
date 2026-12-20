import { memo } from 'react';
import { ArrowUpCircle, CheckCircle2, Download, ExternalLink, FolderOpen, Heart, Info, Loader2, Pause, Play, Search, Sparkles, Star, TriangleAlert } from 'lucide-react';
import { humanizeError } from '../lib/errors';
import { localized, t } from '../lib/i18n';
import { manualDownloadUrl } from '../lib/manualDownload';
import { formatBytes, versionLabel } from '../lib/format';
import { categoryName, tagName } from '../lib/catalogFilter';
import type { CategoryDef, ItemView, Lang, TagDef } from '../lib/types';
import { BrandIcon } from './BrandIcon';

export interface CatalogActions {
  onOpen: (item: ItemView) => void;
  onDownload: (item: ItemView) => void;
  onPause: (item: ItemView) => void;
  onResume: (item: ItemView) => void;
  onWebsite: (item: ItemView) => void;
  onToggleFav: (item: ItemView) => void;
  onResolve: (item: ItemView) => void;
  onOpenInstallDir: (item: ItemView) => void;
}

// Чипы тегов с цветом из справочника; max ограничивает число и добавляет «+N».
export function TagChips({ ids, lang, tags, max }: { ids: string[]; lang: Lang; tags: TagDef[]; max?: number }) {
  if (ids.length === 0) return null;
  const shown = max ? ids.slice(0, max) : ids;
  const rest = ids.length - shown.length;
  return (
    <div className="item-tags">
      {shown.map((id) => {
        const color = tags.find((tag) => tag.id === id)?.color ?? null;
        const style = color ? { borderColor: color, color, background: `${color}1f` } : undefined;
        return (
          <span key={id} className="tag-chip" style={style}>
            {tagName(id, lang, tags)}
          </span>
        );
      })}
      {rest > 0 && <span className="tag-chip tag-chip-more">+{rest}</span>}
    </div>
  );
}

function primaryLabel(lang: Lang, item: ItemView, busy: boolean, paused: boolean, canPause: boolean): string {
  if (manualDownloadUrl(item)) return t(lang, 'catalog.openVendorPage');
  if (canPause) return t(lang, 'downloads.pause');
  if (busy) return t(lang, 'catalog.downloading');
  if (paused) return t(lang, 'downloads.resume');
  if (item.resolving) return t(lang, 'catalog.resolving');
  if (!item.resolved) return item.discovery_error ? t(lang, 'catalog.retryResolve') : t(lang, 'catalog.findLink');
  if (item.installed.installed) return item.update_available ? t(lang, 'common.update') : t(lang, 'catalog.downloadAgain');
  return t(lang, 'common.download');
}

function primaryIcon(item: ItemView, busy: boolean, paused: boolean, canPause: boolean, size: number) {
  if (manualDownloadUrl(item)) return <ExternalLink size={size} />;
  if (canPause) return <Pause size={size} />;
  if (busy || item.resolving) return <Loader2 size={size} className="spin" />;
  if (paused) return <Play size={size} />;
  if (!item.resolved) return <Search size={size} />;
  if (item.update_available) return <ArrowUpCircle size={size} />;
  return <Download size={size} />;
}

export const CatalogCard = memo(function CatalogCard({
  item,
  lang,
  index,
  busy,
  paused = false,
  canPause = false,
  actions,
  categories,
  tags,
}: {
  item: ItemView;
  lang: Lang;
  index: number;
  busy: boolean;
  paused?: boolean;
  canPause?: boolean;
  actions: CatalogActions;
  categories: CategoryDef[];
  tags: TagDef[];
}) {
  const name = localized(item.name, lang);
  const summary = localized(item.summary, lang);
  const desc = localized(item.description, lang);
  const text = summary || desc;
  const latest = item.resolved?.version ? versionLabel(item.resolved.version) : '';
  const installed = item.installed.installed ? versionLabel(item.installed.version) : '';
  const manual = !!manualDownloadUrl(item);
  const disabled = !manual && (item.resolving || (busy && !canPause));
  const secondaryAction = !manual && item.installed.installed && !item.update_available && !!item.resolved && !paused && !canPause;
  const error = item.discovery_error && !item.resolving ? humanizeError(lang, item.discovery_error) : null;
  return (
    <article className="item-card" style={{ animationDelay: `${Math.min(index, 12) * 22}ms` }}>
      {/* Отдельная overlay-кнопка открывает детали; остальные кнопки лежат выше по z-index и не вложены в неё. */}
      <button
        type="button"
        className="item-card-open"
        onClick={() => actions.onOpen(item)}
        aria-label={`${name} — ${t(lang, 'catalog.details')}`}
      />
      <div className="item-card-top">
        <BrandIcon icon={item.icon} name={name} size={44} />
        <div className="item-main">
          <div className="item-name">{name}</div>
          {item.publisher && <div className="item-publisher">{item.publisher}</div>}
        </div>
        <button
          type="button"
          className={`fav-btn ${item.favorite ? 'active' : ''}`}
          onClick={() => actions.onToggleFav(item)}
          title={t(lang, item.favorite ? 'common.unfavorite' : 'common.favorite')}
          aria-label={t(lang, item.favorite ? 'common.unfavorite' : 'common.favorite')}
          aria-pressed={item.favorite}
        >
          <Heart size={15} />
        </button>
      </div>
      <p className="item-desc">{text}</p>
      <TagChips ids={item.tags} lang={lang} tags={tags} max={3} />
      <div className="item-meta">
        <span className="badge badge-source">{categoryName(item.category, lang, categories)}</span>
        {paused && (
          <span className="badge badge-warn"><Pause size={11} />{t(lang, 'downloads.paused')}</span>
        )}
        {item.installed.installed && (
          <span className="badge badge-installed"><CheckCircle2 size={11} />{t(lang, 'common.installed')}{installed ? ` · ${installed}` : ''}</span>
        )}
        {item.update_available && latest && (
          <span className="badge badge-update"><ArrowUpCircle size={11} />{t(lang, 'catalog.updateAvailable')} · {latest}</span>
        )}
        {!item.installed.installed && (
          <span className="item-version">
            {t(lang, 'common.notInstalled')}{latest ? ` · ${t(lang, 'catalog.versionAvailable', { version: latest })}` : ''}
          </span>
        )}
        {item.recommended && (
          <span className="badge badge-rec"><Sparkles size={11} />{t(lang, 'catalog.recommended')}</span>
        )}
        {item.resolved?.stale && (
          <span className="badge badge-stale"><TriangleAlert size={11} />{t(lang, 'catalog.stale')}</span>
        )}
        {item.resolved?.size && !item.installed.installed && (
          <span className="item-version">{formatBytes(item.resolved.size, 1, lang)}</span>
        )}
        {item.favorite && !item.installed.installed && !item.recommended && (
          <span className="badge badge-muted"><Star size={10} />{t(lang, 'catalog.favorites')}</span>
        )}
      </div>
      {error && (
        <div className="item-error" title={error.details ?? error.message}>
          {t(lang, 'catalog.errorResolve')}: {error.message}
        </div>
      )}
      <div className="item-footer">
        <button
          type="button"
          className={`btn ${secondaryAction ? 'btn-secondary' : 'btn-primary'} btn-sm`}
          disabled={disabled}
          onClick={() => {
            if (manual) actions.onWebsite(item);
            else if (canPause) actions.onPause(item);
            else if (paused) actions.onResume(item);
            else if (item.resolved) actions.onDownload(item);
            else actions.onResolve(item);
          }}
        >
          {primaryIcon(item, busy, paused, canPause, 14)}
          <span className="truncate">{primaryLabel(lang, item, busy, paused, canPause)}</span>
        </button>
        {item.installed.installed && item.installed.location && (
          <button type="button" className="btn btn-secondary btn-sm btn-icon" title={t(lang, 'catalog.openFolder')} aria-label={t(lang, 'catalog.openFolder')} onClick={() => actions.onOpenInstallDir(item)}>
            <FolderOpen size={14} />
          </button>
        )}
        {item.homepage && !manual && (
          <button type="button" className="btn btn-secondary btn-sm btn-icon" title={t(lang, 'common.website')} aria-label={t(lang, 'common.website')} onClick={() => actions.onWebsite(item)}>
            <ExternalLink size={14} />
          </button>
        )}
      </div>
    </article>
  );
});

export const CatalogRow = memo(function CatalogRow({
  item,
  lang,
  index,
  busy,
  paused = false,
  canPause = false,
  actions,
  categories,
}: {
  item: ItemView;
  lang: Lang;
  index: number;
  busy: boolean;
  paused?: boolean;
  canPause?: boolean;
  actions: CatalogActions;
  categories: CategoryDef[];
}) {
  const name = localized(item.name, lang);
  const summary = localized(item.summary, lang);
  const desc = localized(item.description, lang);
  const latest = item.resolved?.version ? versionLabel(item.resolved.version) : '';
  const installed = item.installed.installed ? versionLabel(item.installed.version) : '';
  const manual = !!manualDownloadUrl(item);
  const disabled = !manual && (item.resolving || (busy && !canPause));
  const secondaryAction = !manual && item.installed.installed && !item.update_available && !!item.resolved && !paused && !canPause;
  const sub = [item.publisher, categoryName(item.category, lang, categories), summary || desc].filter(Boolean).join(' · ');
  return (
    <div className="list-row" style={{ animationDelay: `${Math.min(index, 14) * 16}ms` }}>
      <button
        type="button"
        className="list-row-open"
        onClick={() => actions.onOpen(item)}
        aria-label={`${name} — ${t(lang, 'catalog.details')}`}
      />
      <div className="list-name">
        <BrandIcon icon={item.icon} name={name} size={36} />
        <div className="list-name-text">
          <div className="list-name-title truncate">{name}</div>
          <div className="list-name-sub truncate">{sub || '—'}</div>
        </div>
      </div>
      <div className="list-cat truncate">{item.publisher || '—'}</div>
      <div className="list-status">
        {paused && <span className="badge badge-warn"><Pause size={11} />{t(lang, 'downloads.paused')}</span>}
        {item.installed.installed ? (
          <span className="badge badge-installed"><CheckCircle2 size={11} />{installed || t(lang, 'common.installed')}</span>
        ) : (
          <span className="badge badge-muted">
            {t(lang, 'common.notInstalled')}{latest ? ` · ${t(lang, 'catalog.versionAvailable', { version: latest })}` : ''}
          </span>
        )}
        {item.update_available && latest && <span className="badge badge-update"><ArrowUpCircle size={11} />{latest}</span>}
        {item.recommended && <span className="badge badge-rec"><Sparkles size={11} />{t(lang, 'catalog.recommended')}</span>}
      </div>
      <div className="list-actions">
        <button
          type="button"
          className={`btn ${secondaryAction ? 'btn-secondary' : 'btn-primary'} btn-sm`}
          disabled={disabled}
          onClick={() => {
            if (manual) actions.onWebsite(item);
            else if (canPause) actions.onPause(item);
            else if (paused) actions.onResume(item);
            else if (item.resolved) actions.onDownload(item);
            else actions.onResolve(item);
          }}
          title={primaryLabel(lang, item, busy, paused, canPause)}
        >
          {primaryIcon(item, busy, paused, canPause, 13)}
          <span>{primaryLabel(lang, item, busy, paused, canPause)}</span>
        </button>
        <button
          type="button"
          className={`fav-btn ${item.favorite ? 'active' : ''}`}
          onClick={() => actions.onToggleFav(item)}
          title={t(lang, item.favorite ? 'common.unfavorite' : 'common.favorite')}
          aria-label={t(lang, item.favorite ? 'common.unfavorite' : 'common.favorite')}
          aria-pressed={item.favorite}
        >
          <Heart size={15} />
        </button>
        <button type="button" className="icon-btn" onClick={() => actions.onOpen(item)} aria-label={t(lang, 'catalog.details')}>
          <Info size={14} />
        </button>
      </div>
    </div>
  );
});
