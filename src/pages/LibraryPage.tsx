import { useDeferredValue, useMemo, useState } from 'react';
import {
  Archive,
  ArchiveRestore,
  File,
  FileImage,
  FileText,
  FolderDown,
  FolderOpen,
  Loader2,
  Package,
  Play,
  RefreshCw,
  Search,
  Trash2,
  TriangleAlert,
  X,
} from 'lucide-react';
import { formatBytes, formatDate } from '../lib/format';
import { kindLabel, t } from '../lib/i18n';
import type { Lang, LibraryFile, LibraryListing } from '../lib/types';

interface LibraryPageProps {
  lang: Lang;
  listing: LibraryListing;
  override: string | null;
  extracting: string | null;
  onOpenRusty: () => void;
  onResetDir: () => void;
  onRefresh: () => void;
  onRun: (file: LibraryFile) => void;
  onReveal: (file: LibraryFile) => void;
  onExtract: (file: LibraryFile) => void;
  onDelete: (file: LibraryFile) => void;
  onDeleteAll: () => void;
}

function KindIcon({ kind }: { kind: string }) {
  if (kind === 'installer') return <Package size={17} aria-hidden="true" />;
  if (kind === 'archive') return <Archive size={17} aria-hidden="true" />;
  if (kind === 'document') return <FileText size={17} aria-hidden="true" />;
  if (kind === 'image') return <FileImage size={17} aria-hidden="true" />;
  return <File size={17} aria-hidden="true" />;
}

export function LibraryPage({ lang, listing, override, extracting, onOpenRusty, onResetDir, onRefresh, onRun, onReveal, onExtract, onDelete, onDeleteAll }: LibraryPageProps) {
  const [query, setQuery] = useState('');
  const deferredQuery = useDeferredValue(query);
  const filtered = useMemo(() => {
    const q = deferredQuery.trim().toLowerCase();
    if (!q) return listing.files;
    return listing.files.filter((f) =>
      [f.filename, f.item_name ?? '', f.version ?? '', f.source ?? ''].join(' ').toLowerCase().includes(q),
    );
  }, [listing.files, deferredQuery]);

  return (
    <div className="page">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t(lang, 'nav.library')}</h1>
          <p className="page-subtitle">{t(lang, 'library.subtitle')}</p>
        </div>
        <div className="page-actions">
          <button className="btn btn-secondary" onClick={onRefresh}><RefreshCw size={15} />{t(lang, 'common.refresh')}</button>
          <button className="btn btn-primary" onClick={onOpenRusty}><FolderOpen size={15} />{t(lang, 'library.openRusty')}</button>
        </div>
      </div>

      <div className="lib-stats">
        <div className="lib-stat">
          <div className="lib-stat-value">{listing.stats.files}</div>
          <div className="lib-stat-label">{t(lang, 'library.files')}</div>
        </div>
        <div className="lib-stat">
          <div className="lib-stat-value">{formatBytes(listing.stats.total_bytes, 1, lang)}</div>
          <div className="lib-stat-label">{t(lang, 'library.totalSize')}</div>
        </div>
      </div>

      {override && (
        <div className="override-banner" role="status">
          <TriangleAlert size={16} aria-hidden="true" />
          <span className="grow">{t(lang, 'library.overrideHint')} <span className="mono">{listing.dir}</span></span>
          <button type="button" className="btn btn-secondary btn-xs" onClick={onResetDir}>{t(lang, 'library.resetDir')}</button>
        </div>
      )}

      <div className="toolbar">
        <div className="search-box">
          <span className="search-icon" aria-hidden="true"><Search size={15} aria-hidden="true" /></span>
          <input className="input" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t(lang, 'library.search')} aria-label={t(lang, 'common.search')} data-search-input />
          {query && <button className="search-clear" onClick={() => setQuery('')} aria-label={t(lang, 'common.reset')}><X size={13} /></button>}
        </div>
        <div className="toolbar-right">
          <span className="dim mono truncate" style={{ maxWidth: 360 }} title={listing.dir}>{listing.dir}</span>
          {/* Во внешней папке массовое удаление запрещено: можно удалять только файлы по одному. */}
          <button
            type="button"
            className="btn btn-danger btn-sm"
            onClick={onDeleteAll}
            disabled={listing.stats.files === 0 || !!override}
            title={override ? t(lang, 'library.deleteAllDisabledHint') : undefined}
          >
            <Trash2 size={14} />{t(lang, 'library.deleteAll')}
          </button>
        </div>
      </div>

      {listing.files.length === 0 ? (
        <div className="card empty">
          <span className="empty-icon" aria-hidden="true"><FolderDown size={26} /></span>
          <div className="empty-title">{t(lang, 'library.empty')}</div>
          <div className="empty-text">{t(lang, 'library.emptyHint')}</div>
          <div className="row" style={{ marginTop: 10 }}>
            <button className="btn btn-secondary btn-sm" onClick={onOpenRusty}><FolderOpen size={14} />{t(lang, 'library.openRusty')}</button>
          </div>
        </div>
      ) : filtered.length === 0 ? (
        <div className="card empty">
          <span className="empty-icon" aria-hidden="true"><Search size={24} /></span>
          <div className="empty-title">{t(lang, 'common.noResults')}</div>
          <button className="btn btn-secondary btn-sm" style={{ marginTop: 8 }} onClick={() => setQuery('')}>{t(lang, 'common.reset')}</button>
        </div>
      ) : (
        <div className="lib-table">
          <div className="lib-row lib-head">
            <span>{t(lang, 'library.colName')}</span>
            <span>{t(lang, 'library.colType')}</span>
            <span>{t(lang, 'library.colSize')}</span>
            <span>{t(lang, 'library.colDate')}</span>
            <span style={{ textAlign: 'right' }}>{t(lang, 'library.colActions')}</span>
          </div>
          {filtered.map((file) => {
            const busy = extracting === file.filename;
            return (
              <div key={file.filename} className="lib-row">
                <div className="lib-file">
                  <span className={`file-icon ${file.kind}`}><KindIcon kind={file.kind} /></span>
                  <div className="grow">
                    <div className="lib-file-name">{file.filename}</div>
                    <div className="lib-file-sub truncate">
                      {file.item_name || file.filename}
                      {file.version ? ` · v${file.version}` : ''}
                      {file.source ? ` · ${file.source}` : ''}
                    </div>
                  </div>
                </div>
                <div className="lib-cell type"><span className="badge badge-muted">{kindLabel(lang, file.kind)}</span></div>
                <div className="lib-cell size">{formatBytes(file.size, 1, lang)}</div>
                <div className="lib-cell date" title={file.downloaded_at || file.modified_at}>{formatDate(file.modified_at, lang)}</div>
                <div className="lib-actions">
                  <button className="btn btn-primary btn-xs" onClick={() => onRun(file)}><Play size={12} />{t(lang, file.kind === 'installer' ? 'library.run' : 'common.open')}</button>
                  <button className="btn btn-secondary btn-xs" onClick={() => onReveal(file)} title={t(lang, 'library.reveal')}><FolderOpen size={12} />{t(lang, 'library.reveal')}</button>
                  {file.extractable && (
                    <button className="btn btn-secondary btn-xs" onClick={() => onExtract(file)} disabled={busy} title={t(lang, 'library.extract')}>
                      {busy ? <Loader2 size={12} className="spin" /> : <ArchiveRestore size={12} />}{busy ? t(lang, 'library.extracting') : t(lang, 'library.extract')}
                    </button>
                  )}
                  <button className="btn btn-danger btn-xs" onClick={() => onDelete(file)} title={t(lang, 'library.delete')} aria-label={t(lang, 'library.delete')}><Trash2 size={12} /></button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

