import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  ArrowUpCircle,
  CheckCircle2,
  Download,
  Loader2,
  RefreshCw,
  TriangleAlert,
  XCircle,
} from 'lucide-react';
import { humanizeError } from '../../lib/errors';
import { formatBytes, formatPercent } from '../../lib/format';
import { isUpdateDownloadCancelled } from '../../lib/settingsHelpers';
import { t } from '../../lib/i18n';
import type { AppSettings, AppUpdateInfo, Lang } from '../../lib/types';
import { Toggle } from './controls';

/** Прямой вызов отмены скачивания обновления приложения в ядре. */
async function requestCancelAppUpdateDownload(): Promise<void> {
  await invoke<void>('cancel_app_update_download');
}

interface UpdatesSectionContentProps {
  lang: Lang;
  settings: AppSettings;
  appVersion: string;
  appUpdate: AppUpdateInfo | null;
  updateBusy: boolean;
  updateProgress: { received: number; total?: number | null; state: string };
  updatePath: string | null;
  checkingUpdate: boolean;
  onUpdate: (patch: Partial<AppSettings>) => void;
  onCheckUpdate: () => void;
  onShowUpdate: () => void;
  onDownloadUpdate: () => void;
  onInstallUpdate: () => void;
}

/** Содержимое <section> «Обновления» (сам section и ref остаются в SettingsPage). */
export function UpdatesSectionContent({
  lang,
  settings,
  appVersion,
  appUpdate,
  updateBusy,
  updateProgress,
  updatePath,
  checkingUpdate,
  onUpdate,
  onCheckUpdate,
  onShowUpdate,
  onDownloadUpdate,
  onInstallUpdate,
}: UpdatesSectionContentProps) {
  const [updateCancelBusy, setUpdateCancelBusy] = useState(false);

  const cancelAppDownload = async () => {
    if (updateCancelBusy) return;
    setUpdateCancelBusy(true);
    try {
      await requestCancelAppUpdateDownload();
    } catch {
      // Если команда вернула ошибку — снимаем ожидание, отмену подтвердит событие прогресса или завершение задачи.
      setUpdateCancelBusy(false);
    }
  };

  useEffect(() => {
    if (!updateBusy) setUpdateCancelBusy(false);
  }, [updateBusy]);

  const update = appUpdate;
  const percent = formatPercent(updateProgress.received, updateProgress.total ?? update?.asset_size ?? null);
  // Отмена скачивания пользователем — нейтральный исход, а не сбой проверки обновлений.
  const downloadCancelled = isUpdateDownloadCancelled(update?.error) || isUpdateDownloadCancelled(updateProgress.state);
  const updateError = update?.error && !downloadCancelled ? humanizeError(lang, update.error) : null;
  const updateBoxState = update?.available ? 'new' : updateError ? 'err' : 'ok';

  return (
    <>
      <div className="settings-section-head">
        <span className="sec-icon" aria-hidden="true"><RefreshCw size={16} /></span>
        <h2 className="settings-section-title">{t(lang, 'settings.section.updates')}</h2>
      </div>
      <p className="settings-section-desc">{t(lang, 'settings.updatesDesc')}</p>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.autoUpdate')}</div>
          <div className="setting-hint">{t(lang, 'settings.autoUpdateHint')}</div>
        </div>
        <div className="setting-control"><Toggle on={settings.auto_check_updates} onChange={(v) => onUpdate({ auto_check_updates: v })} label={t(lang, 'settings.autoUpdate')} /></div>
      </div>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.backgroundUpdateCheck')}</div>
          <div className="setting-hint">{t(lang, 'settings.backgroundUpdateCheckHint')}</div>
        </div>
        <div className="setting-control"><Toggle on={settings.background_update_check} onChange={(v) => onUpdate({ background_update_check: v })} label={t(lang, 'settings.backgroundUpdateCheck')} /></div>
      </div>

      <div className="update-box" style={{ marginTop: 8 }}>
        <span className={`update-box-icon ${updateBoxState}`} aria-hidden="true">
          {updateBoxState === 'new' ? <ArrowUpCircle size={18} /> : updateBoxState === 'err' ? <TriangleAlert size={18} /> : <CheckCircle2 size={18} />}
        </span>
        <div className="grow">
          <div style={{ fontWeight: 650, fontSize: 14 }} role="status" aria-live="polite">
            {checkingUpdate
              ? t(lang, 'settings.checking')
              : downloadCancelled
                ? t(lang, 'settings.updateCancelled')
              : updateError
                ? t(lang, 'settings.updateError', { error: updateError.message })
                : update?.available
                  ? t(lang, 'settings.updateAvailable', { version: update.latest_version })
                  : t(lang, 'settings.upToDate', { version: appVersion })}
          </div>
          <div className="dim" style={{ fontSize: 12 }}>
            {t(lang, 'settings.currentVersion')}: v{appVersion}{update?.release_name && update.available ? ` · ${update.release_name}` : ''}
          </div>
          {updateError?.details && (
            <details className="error-details">
              <summary>{t(lang, 'common.details')}</summary>
              <span className="mono">{updateError.details}</span>
            </details>
          )}
          {(updateBusy || updatePath) && (
            <div style={{ marginTop: 8 }}>
              <div
                className="progress"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(updatePath ? 100 : percent)}
                aria-label={t(lang, 'update.title')}
              >
                <div className="progress-bar" style={{ width: `${updatePath ? 100 : percent}%` }} />
              </div>
              <div className="job-meta" style={{ marginTop: 4 }}>
                <span>{updatePath ? t(lang, 'toast.updateDownloaded') : t(lang, 'update.downloading', { percent: Math.round(percent) })}</span>
                <span>{formatBytes(updateProgress.received, 1, lang)}{updateProgress.total ? ` / ${formatBytes(updateProgress.total, 1, lang)}` : ''}</span>
              </div>
            </div>
          )}
        </div>
        <div className="row" style={{ flexWrap: 'wrap' }}>
          <button type="button" className="btn btn-secondary btn-sm" onClick={onCheckUpdate} disabled={checkingUpdate || updateBusy}>
            {checkingUpdate ? <Loader2 size={14} className="spin" /> : <RefreshCw size={14} />}
            {updateError ? t(lang, 'common.retry') : t(lang, 'settings.checkUpdate')}
          </button>
          {updateBusy && !updatePath && (
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              onClick={() => void cancelAppDownload()}
              disabled={updateCancelBusy}
            >
              {updateCancelBusy ? <Loader2 size={14} className="spin" /> : <XCircle size={14} />}{t(lang, 'settings.updateCancelDownload')}
            </button>
          )}
          {update?.available && !updatePath && (
            <>
              <button type="button" className="btn btn-ghost btn-sm" onClick={onShowUpdate}>{t(lang, 'catalog.details')}</button>
              <button type="button" className="btn btn-primary btn-sm" onClick={onDownloadUpdate} disabled={updateBusy}>
                {updateBusy ? <Loader2 size={14} className="spin" /> : <Download size={14} />}{t(lang, 'settings.downloadUpdate')}
              </button>
            </>
          )}
          {updatePath && (
            <button type="button" className="btn btn-primary btn-sm" onClick={onInstallUpdate} disabled={updateBusy}>
              {updateBusy ? <Loader2 size={14} className="spin" /> : <Download size={14} />}{t(lang, 'settings.installUpdate')}
            </button>
          )}
        </div>
      </div>
    </>
  );
}
