import { memo, useCallback, useRef, useState } from 'react';
import { CheckCircle2, Download, ExternalLink, FolderOpen, Pause, Play, RotateCw, X, AlertTriangle } from 'lucide-react';
import { formatBytes, formatEta, formatPercent, formatSpeed } from '../lib/format';
import { useJobs } from '../lib/downloadsStore';
import { humanizeError } from '../lib/errors';
import { t } from '../lib/i18n';
import { useDialogFocus } from '../lib/useDialogFocus';
import type { DownloadJobView, Lang } from '../lib/types';

interface TrayProps {
  lang: Lang;
  hyperHandoff: { gid: string; name: string } | null;
  onClose: () => void;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onCancel: (id: string) => void;
  onOpenJob: (job: DownloadJobView) => void;
  onRevealJob: (job: DownloadJobView) => void;
  onRetryJob?: (job: DownloadJobView) => void;
  onFollowHyper: (gid: string) => void;
  onDismissHyper: () => void;
}

function isActive(job: DownloadJobView): boolean {
  return ['queued', 'downloading', 'paused'].includes(job.state);
}

function stateLabel(lang: Lang, state: string): string {
  const map: Record<string, string> = {
    queued: 'downloads.queued',
    downloading: 'downloads.downloading',
    paused: 'downloads.paused',
    completed: 'downloads.completed',
    error: 'downloads.error',
    cancelled: 'downloads.cancelled',
  };
  return t(lang, map[state] ?? 'downloads.queued');
}

const JobRow = memo(function JobRow({ lang, job, onPause, onResume, onCancel, onOpenJob, onRevealJob, onRetryJob }: { lang: Lang; job: DownloadJobView } & Pick<TrayProps, 'onPause' | 'onResume' | 'onCancel' | 'onOpenJob' | 'onRevealJob' | 'onRetryJob'>) {
  const percent = formatPercent(job.received, job.total);
  const active = isActive(job);
  const paused = job.state === 'paused';
  const failed = job.state === 'error';
  const canRetry = failed && !!onRetryJob && !!job.item_id;
  const stateText = stateLabel(lang, job.state);
  const error = failed && job.error ? humanizeError(lang, job.error) : null;
  return (
    <div className="job">
      <div className="job-head">
        <div className="grow">
          <div className="job-name truncate" title={job.name}>{job.name}</div>
          <div className="job-file">{job.filename}{job.version ? ` · v${job.version}` : ''}</div>
        </div>
        <span className={`job-state ${job.state}`} aria-live="polite">{stateText}</span>
      </div>
      {(active || failed) && (
        <div
          className="progress"
          role="progressbar"
          aria-label={`${job.name}: ${stateText}`}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(percent)}
        >
          <div
            className={`progress-bar ${!job.total && job.state === 'downloading' ? 'indeterminate' : ''}`}
            style={{ width: `${job.total ? percent : 100}%` }}
          />
        </div>
      )}
      <div className="job-meta">
        <span>
          {job.total
            ? t(lang, 'downloads.of', { received: formatBytes(job.received, 1, lang), total: formatBytes(job.total, 1, lang) })
            : t(lang, 'downloads.received', { received: formatBytes(job.received, 1, lang) })}
        </span>
        {job.state === 'downloading' && (
          <span>
            {formatSpeed(job.speed_bps, lang)}{job.eta_sec != null ? ` · ${t(lang, 'downloads.eta', { eta: formatEta(job.eta_sec, lang) })}` : ''}
          </span>
        )}
      </div>
      {error && (
        <div className="job-error">
          {error.message}
          {error.details && (
            <details className="error-details">
              <summary>{t(lang, 'common.details')}</summary>
              <span className="mono">{error.details}</span>
            </details>
          )}
        </div>
      )}
      <div className="job-actions">
        {(job.state === 'downloading' || job.state === 'queued') && (
          <button type="button" className="btn btn-secondary btn-xs" onClick={() => onPause(job.id)}><Pause size={12} />{t(lang, 'downloads.pause')}</button>
        )}
        {paused && (
          <button type="button" className="btn btn-primary btn-xs" onClick={() => onResume(job.id)}><Play size={12} />{t(lang, 'downloads.resume')}</button>
        )}
        {active && (
          <button type="button" className="btn btn-ghost btn-xs" onClick={() => onCancel(job.id)}><X size={12} />{t(lang, 'downloads.cancel')}</button>
        )}
        {job.state === 'completed' && (
          <>
            <button type="button" className="btn btn-primary btn-xs" onClick={() => onOpenJob(job)}><ExternalLink size={12} />{t(lang, 'downloads.openFile')}</button>
            <button type="button" className="btn btn-secondary btn-xs" onClick={() => onRevealJob(job)}><FolderOpen size={12} />{t(lang, 'downloads.show')}</button>
          </>
        )}
        {canRetry && (
          <button type="button" className="btn btn-primary btn-xs" onClick={() => onRetryJob?.(job)}><RotateCw size={12} />{t(lang, 'downloads.retry')}</button>
        )}
        {failed && (
          <span className="badge badge-danger"><AlertTriangle size={11} />{t(lang, 'downloads.error')}</span>
        )}
      </div>
    </div>
  );
});

export function DownloadTray({ lang, hyperHandoff, onClose, onPause, onResume, onCancel, onOpenJob, onRevealJob, onRetryJob, onFollowHyper, onDismissHyper }: TrayProps) {
  const [showFinished, setShowFinished] = useState(true);
  // Подписываемся на полный список задач только внутри трея: прогресс не перерисовывает остальное приложение.
  const jobs = useJobs();
  // Трей немодальный: не запираем фокус и не блокируем страницу, но объявляем панель и возвращаем фокус при закрытии.
  const trayRef = useDialogFocus<HTMLElement>(true, {
    trap: false,
    inertBackground: false,
    focusContainer: true,
    onEscape: onClose,
  });
  const active = jobs.filter(isActive);
  const finished = jobs.filter((j) => !isActive(j) && j.state !== 'cancelled');
  const shownFinished = showFinished ? finished : [];
  const isEmpty = active.length === 0 && shownFinished.length === 0 && !hyperHandoff;

  // Стабильные обёртки над коллбеками родителя: memo(JobRow) работает, даже если App передаёт новые функции.
  const callbacksRef = useRef({ onPause, onResume, onCancel, onOpenJob, onRevealJob, onRetryJob });
  callbacksRef.current = { onPause, onResume, onCancel, onOpenJob, onRevealJob, onRetryJob };
  const handlePause = useCallback((id: string) => callbacksRef.current.onPause(id), []);
  const handleResume = useCallback((id: string) => callbacksRef.current.onResume(id), []);
  const handleCancel = useCallback((id: string) => callbacksRef.current.onCancel(id), []);
  const handleOpenJob = useCallback((job: DownloadJobView) => callbacksRef.current.onOpenJob(job), []);
  const handleRevealJob = useCallback((job: DownloadJobView) => callbacksRef.current.onRevealJob(job), []);
  const handleRetryJob = useCallback((job: DownloadJobView) => callbacksRef.current.onRetryJob?.(job), []);

  return (
    <aside ref={trayRef} className="tray" role="dialog" aria-modal="false" aria-label={t(lang, 'downloads.title')} tabIndex={-1}>
      <div className="tray-head">
        <Download size={16} style={{ color: 'var(--accent)' }} aria-hidden="true" />
        <span className="tray-title">{t(lang, 'downloads.title')}</span>
        {active.length > 0 && <span className="badge badge-update">{active.length}</span>}
        {finished.length > 0 && (
          <button
            type="button"
            className="btn btn-ghost btn-xs tray-toggle"
            onClick={() => setShowFinished((value) => !value)}
          >
            {showFinished ? t(lang, 'downloads.clearDone') : t(lang, 'downloads.showDone')}
          </button>
        )}
        <button type="button" className="icon-btn" onClick={onClose} aria-label={t(lang, 'common.close')}><X size={15} /></button>
      </div>
      <div className="tray-list">
        {hyperHandoff && (
          <div className="job-hyper">
            <Download size={15} aria-hidden="true" />
            <div className="grow">
              <div className="truncate"><strong>{hyperHandoff.name}</strong></div>
              <div className="dim" style={{ fontSize: 12 }}>{t(lang, 'downloads.hyperTransferred', { gid: hyperHandoff.gid })}</div>
            </div>
            <button type="button" className="btn btn-secondary btn-xs" onClick={() => onFollowHyper(hyperHandoff.gid)}><ExternalLink size={12} />{t(lang, 'downloads.followHyper')}</button>
            <button type="button" className="icon-btn tray-dismiss" onClick={onDismissHyper} aria-label={t(lang, 'common.dismiss')}><X size={12} /></button>
          </div>
        )}
        {active.length > 0 && <div className="tray-section-label">{t(lang, 'downloads.active')}</div>}
        {active.map((job) => (
          <JobRow key={job.id} lang={lang} job={job} onPause={handlePause} onResume={handleResume} onCancel={handleCancel} onOpenJob={handleOpenJob} onRevealJob={handleRevealJob} onRetryJob={onRetryJob ? handleRetryJob : undefined} />
        ))}
        {shownFinished.length > 0 && <div className="tray-section-label">{t(lang, 'downloads.done')}</div>}
        {shownFinished.map((job) => (
          <JobRow key={job.id} lang={lang} job={job} onPause={handlePause} onResume={handleResume} onCancel={handleCancel} onOpenJob={handleOpenJob} onRevealJob={handleRevealJob} onRetryJob={onRetryJob ? handleRetryJob : undefined} />
        ))}
        {isEmpty && (
          <div className="empty" style={{ padding: '28px 10px' }}>
            <div className="empty-icon" style={{ width: 44, height: 44, borderRadius: 16 }}><CheckCircle2 size={20} /></div>
            <div className="empty-text">{t(lang, 'downloads.empty')}</div>
          </div>
        )}
      </div>
    </aside>
  );
}
