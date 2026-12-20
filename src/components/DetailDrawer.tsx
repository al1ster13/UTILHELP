import { useRef } from 'react';
import { ArrowUpCircle, CheckCircle2, Download, ExternalLink, FolderOpen, Loader2, Pause, Play, RefreshCw, Search, Sparkles, TriangleAlert, X } from 'lucide-react';
import { formatBytes, formatDate, versionLabel } from '../lib/format';
import { humanizeError } from '../lib/errors';
import { localized, sourceLabel, t } from '../lib/i18n';
import { manualDownloadUrl } from '../lib/manualDownload';
import { useDialogFocus } from '../lib/useDialogFocus';
import { categoryName } from '../lib/catalogFilter';
import type { CatalogMeta, CategoryDef, ItemView, Lang, TagDef } from '../lib/types';
import { BrandIcon } from './BrandIcon';
import { TagChips } from './CatalogCard';

interface DetailDrawerProps {
  item: ItemView;
  lang: Lang;
  busy: boolean;
  paused?: boolean;
  canPause?: boolean;
  categories: CategoryDef[];
  tags: TagDef[];
  catalogMeta?: CatalogMeta | null;
  hyperAvailable?: boolean;
  onClose: () => void;
  onDownload: (item: ItemView) => void;
  onPause: (item: ItemView) => void;
  onResume: (item: ItemView) => void;
  onWebsite: (item: ItemView) => void;
  onResolve: (item: ItemView) => void;
  onOpenInstallDir: (item: ItemView) => void;
  onHyper: (item: ItemView) => void;
}

export function DetailDrawer({
  item,
  lang,
  busy,
  paused = false,
  canPause = false,
  categories,
  tags,
  catalogMeta,
  hyperAvailable,
  onClose,
  onDownload,
  onPause,
  onResume,
  onWebsite,
  onResolve,
  onOpenInstallDir,
  onHyper,
}: DetailDrawerProps) {
  const name = localized(item.name, lang);
  const summary = localized(item.summary, lang);
  const desc = localized(item.description, lang);
  const category = categoryName(item.category, lang, categories);
  const resolved = item.resolved;
  const latest = versionLabel(resolved?.version);
  const installed = versionLabel(item.installed.version);
  const manualUrl = manualDownloadUrl(item);
  const manual = !!manualUrl;
  const primaryDisabled = manual ? false : item.resolving || (busy && !canPause);
  const metaSource = catalogMeta ? t(lang, `meta.source.${catalogMeta.source}`) : '';
  const metaTime = catalogMeta?.generated_at ?? catalogMeta?.fetched_at ?? null;
  const closeRef = useRef<HTMLButtonElement>(null);
  const dialogRef = useDialogFocus<HTMLElement>(true, {
    initialFocus: () => closeRef.current,
    onEscape: onClose,
  });
  const discoveryError = item.discovery_error && !item.resolving ? humanizeError(lang, item.discovery_error) : null;
  const secondaryAction = !manual && item.installed.installed && !item.update_available && !!resolved && !paused && !canPause;

  return (
    <div className="overlay" onClick={onClose} role="presentation">
      <aside
        ref={dialogRef}
        className="drawer"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label={name}
        tabIndex={-1}
      >
        <div className="drawer-head">
          <BrandIcon icon={item.icon} name={name} size={50} />
          <div className="grow">
            <div className="drawer-title">{name}</div>
            <div className="drawer-sub">{item.publisher || category}</div>
          </div>
          <button ref={closeRef} type="button" className="icon-btn" onClick={onClose} aria-label={t(lang, 'common.close')}><X size={17} /></button>
        </div>
        <div className="drawer-body">
          <div className="row" style={{ flexWrap: 'wrap', gap: 6 }}>
            <span className="badge badge-source">{category}</span>
            {paused && <span className="badge badge-warn"><Pause size={11} />{t(lang, 'downloads.paused')}</span>}
            {item.installed.installed && <span className="badge badge-installed"><CheckCircle2 size={11} />{t(lang, 'common.installed')}{installed ? ` · ${installed}` : ''}</span>}
            {!item.installed.installed && <span className="badge badge-muted">{t(lang, 'common.notInstalled')}</span>}
            {item.update_available && latest && <span className="badge badge-update"><ArrowUpCircle size={11} />{t(lang, 'catalog.updateAvailable')} · {latest}</span>}
            {item.recommended && <span className="badge badge-rec"><Sparkles size={11} />{t(lang, 'catalog.recommended')}</span>}
            {resolved?.stale && <span className="badge badge-stale"><TriangleAlert size={11} />{t(lang, 'catalog.stale')}</span>}
            {item.favorite && <span className="badge badge-muted">★ {t(lang, 'catalog.favorites')}</span>}
          </div>

          {manual && (
            <div className="up-to-date" style={{ background: 'var(--info-soft)', color: 'var(--info)' }} role="status">
              <ExternalLink size={17} aria-hidden="true" />
              <div>
                <div className="up-to-date-title">{t(lang, 'catalog.openVendorPage')}</div>
                <div className="up-to-date-text">{t(lang, 'catalog.manualDownloadHint')}</div>
              </div>
            </div>
          )}

          {summary && (
            <div className="drawer-section">
              <div className="section-title">{t(lang, 'catalog.summary')}</div>
              <p className="drawer-text drawer-summary">{summary}</p>
            </div>
          )}

          {desc && (
            <div className="drawer-section">
              <div className="section-title">{t(lang, 'catalog.description')}</div>
              <p className="drawer-text">{desc}</p>
            </div>
          )}

          {item.tags.length > 0 && (
            <div className="drawer-section">
              <div className="section-title">{t(lang, 'catalog.tags')}</div>
              <TagChips ids={item.tags} lang={lang} tags={tags} />
            </div>
          )}

          {item.resolving && (
            <div className="up-to-date" style={{ background: 'var(--info-soft)', color: 'var(--info)' }} role="status">
              <Loader2 size={17} className="spin" />
              <div>
                <div className="up-to-date-title">{t(lang, 'catalog.resolving')}</div>
                <div className="up-to-date-text">{t(lang, 'catalog.resolvingSources')}</div>
              </div>
            </div>
          )}

          {discoveryError && (
            <div className="drawer-section">
              <div className="up-to-date" style={{ background: 'var(--warning-soft)', color: 'var(--warning)' }} role="status">
                <TriangleAlert size={17} />
                <div>
                  <div className="up-to-date-title">{t(lang, 'catalog.errorResolve')}</div>
                  <div className="up-to-date-text">{discoveryError.message}</div>
                  {discoveryError.details && (
                    <details className="error-details">
                      <summary>{t(lang, 'common.details')}</summary>
                      <span className="mono">{discoveryError.details}</span>
                    </details>
                  )}
                </div>
              </div>
            </div>
          )}

          {resolved && (
            <div className="drawer-section">
              <div className="section-title">{t(lang, 'catalog.resolvedTitle')}</div>
              <div className="kv">
                <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.latestVersion')}</span><span className="kv-val">{latest || '—'}</span></div>
                <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.source')}</span><span className="kv-val"><span className="badge badge-source">{sourceLabel(lang, resolved.source)}</span></span></div>
                <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.checked')}</span><span className="kv-val">{formatDate(resolved.resolved_at, lang)}</span></div>
                {resolved.filename && !manual && <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.filename')}</span><span className="kv-val mono">{resolved.filename}</span></div>}
                {resolved.size ? <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.size')}</span><span className="kv-val">{formatBytes(resolved.size, 1, lang)}</span></div> : null}
                {resolved.sha256 && !manual && <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.sha256')}</span><span className="kv-val mono" title={resolved.sha256}>{resolved.sha256.slice(0, 16)}…{resolved.sha256.slice(-8)}</span></div>}
                <div className="kv-row"><span className="kv-key">URL</span><span className="kv-val mono" title={manual ? manualUrl : resolved.url}>{(manual ? manualUrl : resolved.url) && ((manual ? manualUrl : resolved.url)!.length > 64 ? `${(manual ? manualUrl : resolved.url)!.slice(0, 60)}…` : (manual ? manualUrl : resolved.url))}</span></div>
              </div>
            </div>
          )}

          <div className="drawer-section">
            <div className="section-title">{t(lang, 'catalog.details')}</div>
            <div className="kv">
              <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.category')}</span><span className="kv-val">{category}</span></div>
              {item.publisher && <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.publisher')}</span><span className="kv-val">{item.publisher}</span></div>}
              {item.license && <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.license')}</span><span className="kv-val">{item.license}</span></div>}
              {item.updated_at && <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.updatedAt')}</span><span className="kv-val">{formatDate(item.updated_at, lang)}</span></div>}
              {item.installed.installed && (
                <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.installedVersion')}</span><span className="kv-val">{installed || '—'}{item.installed.name ? ` · ${item.installed.name}` : ''}</span></div>
              )}
              {item.installed.location && <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.installPath')}</span><span className="kv-val mono">{item.installed.location}</span></div>}
              {item.keywords.length > 0 && <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.keywords')}</span><span className="kv-val">{item.keywords.slice(0, 6).join(', ')}</span></div>}
            </div>
          </div>

          {catalogMeta && (
            <div className="drawer-section">
              <div className="section-title">{t(lang, 'meta.source')}</div>
              <div className="kv">
                <div className="kv-row"><span className="kv-key">{t(lang, 'catalog.source')}</span><span className="kv-val">{metaSource}</span></div>
                {metaTime && <div className="kv-row"><span className="kv-key">{catalogMeta.generated_at ? t(lang, 'catalog.updatedAt') : t(lang, 'catalog.checked')}</span><span className="kv-val">{formatDate(metaTime, lang)}</span></div>}
              </div>
            </div>
          )}
        </div>

        <div className="drawer-actions drawer-footer">
          <button
            type="button"
            className={`btn ${secondaryAction ? 'btn-secondary' : 'btn-primary'}`}
            disabled={primaryDisabled}
            onClick={() => (manual ? onWebsite(item) : canPause ? onPause(item) : paused ? onResume(item) : resolved ? onDownload(item) : onResolve(item))}
          >
            {manual ? <ExternalLink size={14} /> : canPause ? <Pause size={14} /> : busy || item.resolving ? <Loader2 size={14} className="spin" /> : paused ? <Play size={14} /> : resolved ? (item.update_available ? <ArrowUpCircle size={14} /> : <Download size={14} />) : <Search size={14} />}
            {manual
              ? t(lang, 'catalog.openVendorPage')
              : canPause
              ? t(lang, 'downloads.pause')
              : busy
                ? t(lang, 'catalog.downloading')
                : paused
                  ? t(lang, 'downloads.resume')
                  : item.resolving
                    ? t(lang, 'catalog.resolving')
                    : resolved
                      ? (item.update_available ? t(lang, 'common.update') : item.installed.installed ? t(lang, 'catalog.downloadAgain') : t(lang, 'common.download'))
                      : item.discovery_error
                        ? t(lang, 'catalog.retryResolve')
                        : t(lang, 'catalog.findLink')}
          </button>
          {resolved && (
            <button type="button" className="btn btn-secondary" onClick={() => onResolve(item)} disabled={item.resolving}>
              <RefreshCw size={14} className={item.resolving ? 'spin' : ''} />{t(lang, 'catalog.retryResolve')}
            </button>
          )}
          {resolved && hyperAvailable && !manual && (
            <button type="button" className="btn btn-secondary" onClick={() => onHyper(item)} title={t(lang, 'catalog.hyper')}>
              <Download size={14} />HyperDownload
            </button>
          )}
          {item.homepage && !manual && (
            <button type="button" className="btn btn-secondary" onClick={() => onWebsite(item)}>
              <ExternalLink size={14} />{t(lang, 'common.website')}
            </button>
          )}
          {item.installed.installed && item.installed.location && (
            <button type="button" className="btn btn-secondary" onClick={() => onOpenInstallDir(item)}>
              <FolderOpen size={14} />{t(lang, 'catalog.openInRusty')}
            </button>
          )}
        </div>
      </aside>
    </div>
  );
}
