import { useRef } from 'react';
import { AlertTriangle, ArrowUpCircle, Download, ExternalLink, Loader2, Trash2, X } from 'lucide-react';
import { formatBytes, formatPercent } from '../lib/format';
import { t } from '../lib/i18n';
import { useDialogFocus } from '../lib/useDialogFocus';
import type { AppUpdateInfo, Lang } from '../lib/types';

interface ConfirmModalProps {
  lang: Lang;
  title: string;
  text: string;
  confirmLabel: string;
  cancelLabel?: string;
  danger?: boolean;
  closeLabel?: string;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmModal({ lang, title, text, confirmLabel, cancelLabel, danger, closeLabel, onConfirm, onCancel }: ConfirmModalProps) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  // В опасном подтверждении фокус по умолчанию — на «Отмене», а не на удалении.
  const dialogRef = useDialogFocus<HTMLDivElement>(true, {
    initialFocus: () => cancelRef.current,
    onEscape: onCancel,
  });

  return (
    <div className="overlay center" onClick={onCancel} role="presentation">
      <div
        ref={dialogRef}
        className="modal"
        onClick={(e) => e.stopPropagation()}
        role="alertdialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
      >
        <div className="modal-head">
          <span className={`modal-icon ${danger ? 'danger' : 'accent'}`} aria-hidden="true">{danger ? <Trash2 size={18} /> : <AlertTriangle size={18} />}</span>
          <div className="modal-title grow">{title}</div>
          <button type="button" className="icon-btn" onClick={onCancel} aria-label={closeLabel ?? t(lang, 'common.close')}><X size={16} /></button>
        </div>
        <div className="modal-text">{text}</div>
        <div className="modal-actions">
          <button ref={cancelRef} type="button" className="btn btn-secondary" onClick={onCancel}>{cancelLabel ?? t(lang, 'common.cancel')}</button>
          <button type="button" className={`btn ${danger ? 'btn-danger' : 'btn-primary'}`} onClick={onConfirm}>{confirmLabel}</button>
        </div>
      </div>
    </div>
  );
}

interface UpdateModalProps {
  info: AppUpdateInfo;
  lang: Lang;
  progress: { received: number; total?: number | null; state: string };
  downloadedPath: string | null;
  busy: boolean;
  onDownload: () => void;
  onInstall: () => void;
  onOpenRelease: () => void;
  onLater: () => void;
}

export function UpdateModal({ info, lang, progress, downloadedPath, busy, onDownload, onInstall, onOpenRelease, onLater }: UpdateModalProps) {
  const percent = formatPercent(progress.received, progress.total ?? info.asset_size);
  const downloading = busy && progress.state === 'downloading';
  const closeRef = useRef<HTMLButtonElement>(null);

  // Пока идёт загрузка обновления, случайно закрыть окно нельзя: прогресс остаётся на виду.
  const requestClose = () => {
    if (!busy) onLater();
  };

  const dialogRef = useDialogFocus<HTMLDivElement>(true, {
    // Во время busy кнопка закрытия disabled — фокус уходит на сам контейнер диалога (он tabIndex={-1}).
    initialFocus: () => (busy ? null : closeRef.current),
    onEscape: requestClose,
  });

  return (
    <div className="overlay center" onClick={requestClose} role="presentation">
      <div
        ref={dialogRef}
        className="modal"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label={t(lang, 'update.title')}
        tabIndex={-1}
      >
        <div className="modal-head">
          <span className="modal-icon accent" aria-hidden="true"><ArrowUpCircle size={19} /></span>
          <div className="grow">
            <div className="modal-title">{t(lang, 'update.title')}</div>
          </div>
          <button
            ref={closeRef}
            type="button"
            className="icon-btn"
            onClick={requestClose}
            disabled={busy}
            aria-label={t(lang, 'common.close')}
          >
            <X size={16} />
          </button>
        </div>
        <div className="modal-text">{t(lang, 'update.body', { latest: info.latest_version, current: info.current_version })}</div>
        {info.notes && <div className="modal-notes news-html" dangerouslySetInnerHTML={{ __html: info.notes }} />}
        {(downloading || downloadedPath) && (
          <div className="modal-progress">
            <div
              className="progress"
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(downloadedPath ? 100 : percent)}
              aria-label={t(lang, 'update.title')}
            >
              <div className="progress-bar" style={{ width: `${downloadedPath ? 100 : percent}%` }} />
            </div>
            <div className="job-meta" style={{ marginTop: 6 }}>
              <span>{downloadedPath ? t(lang, 'toast.updateDownloaded') : t(lang, 'update.downloading', { percent: Math.round(percent) })}</span>
              <span>{formatBytes(progress.received, 1, lang)}{progress.total ? ` / ${formatBytes(progress.total, 1, lang)}` : ''}</span>
            </div>
          </div>
        )}
        <div className="modal-actions">
          <button type="button" className="btn btn-ghost" onClick={onOpenRelease}><ExternalLink size={14} />{t(lang, 'settings.openRelease')}</button>
          <span className="grow" />
          <button type="button" className="btn btn-secondary" onClick={requestClose} disabled={busy}>{t(lang, 'update.later')}</button>
          {downloadedPath ? (
            <button type="button" className="btn btn-primary" onClick={onInstall} disabled={busy}>{busy ? <Loader2 size={14} className="spin" /> : <Download size={14} />}{t(lang, 'settings.installUpdate')}</button>
          ) : (
            <button type="button" className="btn btn-primary" onClick={onDownload} disabled={busy || !info.asset_url}>
              {busy ? <Loader2 size={14} className="spin" /> : <Download size={14} />}
              {busy ? t(lang, 'update.downloadingButton') : t(lang, 'update.download')}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
