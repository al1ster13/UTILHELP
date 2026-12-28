import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  ArrowUpCircle,
  Check,
  CheckCircle2,
  Download,
  Info,
  Loader2,
  Package,
  RefreshCw,
  ScanSearch,
  Square,
  TriangleAlert,
} from 'lucide-react';
import { DriverUpdateItemRow } from '../components/DriverUpdateItemRow';
import {
  driverSummaryState,
  formatDriverWarning,
  isAllSelected,
  isItemChecked,
  isItemSelectable,
  jobStats,
  mergeItemWithJob,
  type DriverJobStats,
  nextSelectionAfterJob,
  reportCounts,
  selectableItems,
  toggleSelectAll,
  toggleSelected,
} from '../lib/driverUpdater';
import { humanizeError } from '../lib/errors';
import { formatDate } from '../lib/format';
import { t } from '../lib/i18n';
import type { DriverScanReport, DriverUpdateJob, Lang } from '../lib/types';

interface DriverUpdaterPageProps {
  lang: Lang;
  report: DriverScanReport;
  job?: DriverUpdateJob | null;
  scanning: boolean;
  /** Текущий этап скана: devices | windows_update | catalog. */
  scanStage: string;
  /** Текст ошибки последнего запуска скана (пусто, если ошибки нет). */
  scanError?: string | null;
  installedDriversCount: number;
  onScan: () => void;
  onInstall: (ids: string[]) => void;
  onOpenCatalog: () => void;
  /** Переход в «Библиотеку» для скачанных без автозапуска файлов (опционально). */
  onOpenLibrary?: () => void;
  subTabs: ReactNode;
}

/** Прямой вызов команды ядра без зависимости от порядка обновления api.ts. */
async function requestCancelDriverJob(): Promise<boolean> {
  return invoke<boolean>('cancel_driver_update');
}

/** Итог пакета без пустых нулевых категорий: показываем только те группы, которые встретились. */
function jobSummaryText(lang: Lang, stats: DriverJobStats): string {
  const parts: string[] = [t(lang, 'drivers.summaryInstalledPart', { count: stats.installed })];
  if (stats.launched > 0) parts.push(t(lang, 'drivers.summaryLaunchedPart', { count: stats.launched }));
  if (stats.manual > 0) parts.push(t(lang, 'drivers.summaryManualPart', { count: stats.manual }));
  if (stats.cancelled > 0) parts.push(t(lang, 'drivers.summaryCancelledPart', { count: stats.cancelled }));
  parts.push(t(lang, 'drivers.summaryErrorsPart', { count: stats.errors }));
  return parts.join(' · ');
}

const SCAN_STEPS = ['devices', 'windows_update', 'catalog'] as const;

function WarningsList({ lang, warnings }: { lang: Lang; warnings: string[] }) {
  return (
    <>
      {warnings.map((warning, index) => {
        const formatted = formatDriverWarning(lang, warning);
        return (
          <div className="driver-warning" key={`${index}-${warning.slice(0, 32)}`}>
            <span>{formatted.message}</span>
            {formatted.details && (
              <details className="driver-warning-details">
                <summary>{t(lang, 'common.details')}</summary>
                <div>{formatted.details}</div>
              </details>
            )}
          </div>
        );
      })}
    </>
  );
}

/** Центр проверки и пакетного обновления драйверов. Автоскан запускает родитель. */
export function DriverUpdaterPage({
  lang,
  report,
  job,
  scanning,
  scanStage,
  scanError,
  installedDriversCount,
  onScan,
  onInstall,
  onOpenCatalog,
  onOpenLibrary,
  subTabs,
}: DriverUpdaterPageProps) {
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [cancelling, setCancelling] = useState(false);
  const prevScannedAt = useRef(report.scanned_at);
  const prevJob = useRef<{ id: string; running: boolean } | null>(null);

  // Синхронизация выбора: старт нового job оставляет его пункты; после завершения
  // отмеченными остаются только ошибки (их можно повторить). Во время работы job
  // выбор пользователя не перезаписывается.
  useEffect(() => {
    const reportChanged = prevScannedAt.current !== report.scanned_at;
    prevScannedAt.current = report.scanned_at;
    const currentJob = job ? { id: job.id, running: job.running } : null;
    const prev = prevJob.current;
    prevJob.current = currentJob;

    setSelected((current) => nextSelectionAfterJob(current, prev, job, report, reportChanged));
  }, [job, report]);

  useEffect(() => {
    if (!job?.running) setCancelling(false);
  }, [job?.running]);

  const mergedItems = useMemo(
    () => report.items.map((item) => mergeItemWithJob(item, job)),
    [report.items, job],
  );
  const selectable = useMemo(() => selectableItems(report, job), [report, job]);
  const selectedIds = useMemo(
    () => selectable.filter((item) => selected.has(item.id)).map((item) => item.id),
    [selectable, selected],
  );
  // «Выбрано» в шапке, тулбаре и кнопке «Установить выбранные» — одно и то же число.
  const selectedCount = selectedIds.length;
  const allSelected = useMemo(() => isAllSelected(selected, report, job), [selected, report, job]);
  const stats = useMemo(() => jobStats(job), [job]);
  const counts = useMemo(() => reportCounts(report), [report]);

  const jobRunning = !!job?.running;
  const jobFinished = !!job && !job.running;
  const hasReport = report.scanned_at.trim().length > 0;
  const warnings = report.warnings ?? [];
  const summaryState = driverSummaryState({ report, scanning, scanError });
  const scanFailed = summaryState === 'error';
  const staleScanError = !scanning && !!scanError;
  const humanScanError = scanError ? humanizeError(lang, scanError) : null;
  const canSelect = !scanning && !jobRunning && selectable.length > 0;
  const scanDisabled = scanning || jobRunning;

  const toggleItem = useCallback(
    (id: string) => {
      setSelected((current) => toggleSelected(current, id, report, job));
    },
    [report, job],
  );

  const toggleAll = useCallback(() => {
    setSelected((current) => toggleSelectAll(current, report, job));
  }, [report, job]);

  const cancelJob = useCallback(() => {
    if (cancelling || !jobRunning) return;
    setCancelling(true);
    void requestCancelDriverJob().catch(() => setCancelling(false));
  }, [cancelling, jobRunning]);

  const installSelected = useCallback(() => {
    if (scanning || jobRunning || selectedIds.length === 0) return;
    onInstall(selectedIds);
  }, [scanning, jobRunning, selectedIds, onInstall]);

  const stageIndex = Math.max(0, SCAN_STEPS.indexOf(scanStage as (typeof SCAN_STEPS)[number]));

  let statusCard: ReactNode;
  if (scanning) {
    statusCard = (
      <section className="driver-status-card is-scanning" aria-live="polite">
        <span className="driver-status-icon" aria-hidden="true">
          <Loader2 size={22} className="spin" />
        </span>
        <div className="driver-status-body">
          <h2 className="driver-status-title">{t(lang, 'drivers.scanningTitle')}</h2>
          <p className="driver-status-text">{t(lang, 'drivers.scanningHint')}</p>
          <ol className="driver-steps">
            {SCAN_STEPS.map((step, index) => {
              const stepState = index < stageIndex ? 'done' : index === stageIndex ? 'active' : '';
              return (
                <li
                  key={step}
                  className={`driver-step ${stepState}`.trim()}
                  aria-current={index === stageIndex ? 'step' : undefined}
                >
                  <span className="driver-step-marker" aria-hidden="true">
                    {index < stageIndex ? <Check size={13} strokeWidth={3} /> : index + 1}
                  </span>
                  <span className="driver-step-label">{t(lang, `drivers.step.${step}`)}</span>
                </li>
              );
            })}
          </ol>
          <div className="progress driver-scan-progress" role="progressbar" aria-label={t(lang, 'drivers.scanning')}>
            <div className="progress-bar indeterminate" />
          </div>
        </div>
      </section>
    );
  } else if (scanFailed) {
    statusCard = (
      <section className="driver-status-card is-error" aria-live="polite">
        <span className="driver-status-icon" aria-hidden="true">
          <TriangleAlert size={22} />
        </span>
        <div className="driver-status-body">
          <h2 className="driver-status-title">{t(lang, 'drivers.errorTitle')}</h2>
          {humanScanError && (
            <>
              <p className="driver-status-text">{humanScanError.message}</p>
              {humanScanError.details && (
                <details className="driver-error-details">
                  <summary>{t(lang, 'common.details')}</summary>
                  <div>{humanScanError.details}</div>
                </details>
              )}
            </>
          )}
          {warnings.length > 0 && (
            <div className="driver-warnings" role="status" aria-live="polite">
              <WarningsList lang={lang} warnings={warnings} />
            </div>
          )}
        </div>
        <div className="driver-status-actions">
          <button type="button" className="btn btn-primary" onClick={onScan} disabled={scanDisabled}>
            <ScanSearch size={15} aria-hidden="true" />
            {t(lang, 'drivers.rescan')}
          </button>
        </div>
      </section>
    );
  } else if (!hasReport) {
    statusCard = (
      <section className="driver-status-card is-idle" aria-live="polite">
        <span className="driver-status-icon" aria-hidden="true">
          <ScanSearch size={22} />
        </span>
        <div className="driver-status-body">
          <h2 className="driver-status-title">{t(lang, 'drivers.idleTitle')}</h2>
          <p className="driver-status-text">{t(lang, 'drivers.idleText')}</p>
          <div className="driver-facts">
            <span className="driver-fact">{t(lang, 'drivers.idleFactInstalled', { count: installedDriversCount })}</span>
            <span className="driver-fact">{t(lang, 'drivers.idleFactSource')}</span>
          </div>
        </div>
        <div className="driver-status-actions">
          <button type="button" className="btn btn-primary" onClick={onScan}>
            <ScanSearch size={15} aria-hidden="true" />
            {t(lang, 'drivers.scan')}
          </button>
        </div>
      </section>
    );
  } else if (summaryState === 'partial') {
    statusCard = (
      <section
        className="driver-status-card is-found"
        style={{ borderColor: 'color-mix(in srgb, var(--warning) 32%, transparent)' }}
        role="status"
        aria-live="polite"
      >
        <span
          className="driver-status-icon"
          style={{ background: 'var(--warning-soft)', color: 'var(--warning)' }}
          aria-hidden="true"
        >
          <TriangleAlert size={22} />
        </span>
        <div className="driver-status-body">
          <h2 className="driver-status-title">{t(lang, 'drivers.partialTitle')}</h2>
          <p className="driver-status-text">{t(lang, 'drivers.partialText')}</p>
          <div className="driver-facts">
            <span className="driver-fact">{t(lang, 'drivers.idleFactInstalled', { count: installedDriversCount })}</span>
            <span className="driver-fact">{t(lang, 'drivers.lastScan', { time: formatDate(report.scanned_at, lang) })}</span>
          </div>
          <div className="driver-warnings" role="status">
            <div className="driver-warnings-title">
              <TriangleAlert size={14} aria-hidden="true" />
              {t(lang, 'drivers.warningsTitle')}
            </div>
            <WarningsList lang={lang} warnings={warnings} />
          </div>
        </div>
        <div className="driver-status-actions">
          <button type="button" className="btn btn-secondary" onClick={onScan} disabled={scanDisabled}>
            <ScanSearch size={15} aria-hidden="true" />
            {t(lang, 'drivers.rescan')}
          </button>
          <button type="button" className="btn btn-ghost btn-sm" onClick={onOpenCatalog}>
            <Package size={15} aria-hidden="true" />
            {t(lang, 'drivers.openCatalog')}
          </button>
        </div>
      </section>
    );
  } else if (summaryState === 'found' || summaryState === 'items_with_warnings') {
    statusCard = (
      <section className="driver-status-card is-found" aria-live="polite">
        <span className="driver-status-icon" aria-hidden="true">
          <ArrowUpCircle size={22} />
        </span>
        <div className="driver-status-body">
          <h2 className="driver-status-title">{t(lang, 'drivers.foundTitle', { count: counts.total })}</h2>
          <p className="driver-status-text">
            {summaryState === 'items_with_warnings' ? t(lang, 'drivers.partialText') : t(lang, 'drivers.foundText')}
          </p>
          <div className="driver-facts">
            {(() => {
              const wuaCount = report.items.filter((item) => item.source === 'windows_update').length;
              const catalogCount = report.items.length - wuaCount;
              return (
                <>
                  {catalogCount > 0 && (
                    <span className="driver-fact">{t(lang, 'drivers.catalogUpdatesCount', { count: catalogCount })}</span>
                  )}
                  {wuaCount > 0 && (
                    <span className="driver-fact">{t(lang, 'drivers.wuUpdatesCount', { count: wuaCount })}</span>
                  )}
                </>
              );
            })()}
            <span className="driver-fact">{t(lang, 'drivers.idleFactInstalled', { count: installedDriversCount })}</span>
            <span className="driver-fact">{t(lang, 'drivers.lastScan', { time: formatDate(report.scanned_at, lang) })}</span>
          </div>
          {warnings.length > 0 && (
            <div className="driver-warnings" role="status">
              <div className="driver-warnings-title">
                <TriangleAlert size={14} aria-hidden="true" />
                {t(lang, 'drivers.warningsTitle')}
              </div>
              <WarningsList lang={lang} warnings={warnings} />
            </div>
          )}
        </div>
      </section>
    );
  } else {
    statusCard = (
      <section className="driver-status-card is-ok" aria-live="polite">
        <span className="driver-status-icon" aria-hidden="true">
          <CheckCircle2 size={22} />
        </span>
        <div className="driver-status-body">
          <h2 className="driver-status-title">{t(lang, 'drivers.upToDateTitle')}</h2>
          <p className="driver-status-text">{t(lang, 'drivers.upToDateText')}</p>
          <div className="driver-facts">
            <span className="driver-fact">{t(lang, 'drivers.idleFactInstalled', { count: installedDriversCount })}</span>
            <span className="driver-fact">{t(lang, 'drivers.lastScan', { time: formatDate(report.scanned_at, lang) })}</span>
          </div>
        </div>
        <div className="driver-status-actions">
          <button type="button" className="btn btn-secondary" onClick={onOpenCatalog}>
            <Package size={15} aria-hidden="true" />
            {t(lang, 'drivers.openCatalog')}
          </button>
        </div>
      </section>
    );
  }

  const showList = mergedItems.length > 0 && !staleScanError;
  const showActionBar = (mergedItems.length > 0 || !!job) && !staleScanError;
  const progressLabel = t(lang, 'drivers.actionBarProgress', { done: stats.done, total: stats.total });

  return (
    <div className="page drivers-page">
      {subTabs}

      <div id="drivers-panel-updater" role="tabpanel" aria-labelledby="drivers-tab-updater">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t(lang, 'drivers.title')}</h1>
          <p className="page-subtitle">{t(lang, 'drivers.updaterSubtitle')}</p>
        </div>
        <div className="page-actions">
          <button type="button" className="btn btn-secondary" onClick={onScan} disabled={scanDisabled}>
            {scanning ? (
              <Loader2 size={15} className="spin" aria-hidden="true" />
            ) : (
              <ScanSearch size={15} aria-hidden="true" />
            )}
            {scanning ? t(lang, 'drivers.scanning') : hasReport ? t(lang, 'drivers.rescan') : t(lang, 'drivers.scan')}
          </button>
        </div>
      </div>

      {statusCard}

      {showList && (
        <section className="driver-list-section" aria-labelledby="driver-list-title">
          <div className="driver-list-head">
            <div className="driver-list-heading">
              <h2 className="driver-list-title" id="driver-list-title">
                {t(lang, 'drivers.listTitle')}
              </h2>
              <span className="chip-count">{mergedItems.length}</span>
            </div>
            <div className="driver-list-tools">
              <span className="driver-selected-count" role="status" aria-live="polite">
                {t(lang, 'drivers.selectedCount', { selected: selectedCount, total: mergedItems.length })}
              </span>
              <button type="button" className="btn btn-secondary btn-sm" onClick={toggleAll} disabled={!canSelect}>
                {allSelected ? t(lang, 'drivers.deselectAll') : t(lang, 'drivers.selectAll')}
              </button>
            </div>
          </div>

          <div className="driver-items">
            {mergedItems.map((item) => (
              <DriverUpdateItemRow
                key={item.id}
                lang={lang}
                item={item}
                selected={isItemChecked(item, job, selected)}
                selectable={isItemSelectable(item, job)}
                disabled={scanning || jobRunning}
                onToggle={toggleItem}
              />
            ))}
          </div>
        </section>
      )}

      {showActionBar && (
        <div
          className={`driver-action-bar ${jobRunning ? 'is-running' : jobFinished ? 'is-finished' : 'is-idle'}`}
        >
          {jobRunning ? (
            <div className="driver-action-main">
              <div className="driver-action-summary" role="status" aria-live="polite">
                <Loader2 size={15} className="spin" aria-hidden="true" />
                <span>{progressLabel}</span>
              </div>
              <div className="driver-action-progress">
                <div
                  className="progress"
                  role="progressbar"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={stats.percent}
                  aria-label={progressLabel}
                >
                  <div className="progress-bar" style={{ width: `${stats.percent}%` }} />
                </div>
                <span className="driver-action-percent">{stats.percent}%</span>
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={cancelJob}
                  disabled={cancelling}
                  title={t(lang, 'drivers.cancelJobHint')}
                >
                  {cancelling ? <Loader2 size={14} className="spin" aria-hidden="true" /> : <Square size={13} aria-hidden="true" />}
                  {cancelling ? t(lang, 'drivers.cancelling') : t(lang, 'drivers.cancelJob')}
                </button>
              </div>
              <div className="driver-action-warning">
                <TriangleAlert size={14} aria-hidden="true" />
                <span>{cancelling ? t(lang, 'drivers.cancelJobHint') : t(lang, 'drivers.actionBarWarning')}</span>
              </div>
            </div>
          ) : jobFinished && job ? (
            <>
              <div className="driver-action-main">
                <div className="driver-action-summary is-done" role="status" aria-live="polite">
                  {stats.errors > 0 ? (
                    <TriangleAlert size={15} aria-hidden="true" />
                  ) : stats.installed > 0 ? (
                    <CheckCircle2 size={15} aria-hidden="true" />
                  ) : (
                    <Info size={15} aria-hidden="true" />
                  )}
                  <span>{jobSummaryText(lang, stats)}</span>
                </div>
                {stats.needsReboot > 0 && (
                  <div className="driver-action-warning is-reboot" role="status">
                    <TriangleAlert size={14} aria-hidden="true" />
                    <span>{t(lang, 'drivers.rebootNeeded')}</span>
                  </div>
                )}
                {job.error && (
                  <div className="driver-action-error" role="alert">
                    <TriangleAlert size={14} aria-hidden="true" />
                    <span>{t(lang, 'drivers.jobError', { error: humanizeError(lang, job.error).message })}</span>
                  </div>
                )}
                {selectedCount > 0 && <div className="driver-action-hint">{t(lang, 'drivers.adminHint')}</div>}
              </div>
              <div className="driver-action-buttons">
                {stats.manual > 0 && onOpenLibrary && (
                  <button type="button" className="btn btn-secondary" onClick={onOpenLibrary}>
                    <Package size={15} aria-hidden="true" />
                    {t(lang, 'drivers.openLibrary')}
                  </button>
                )}
                {selectedCount > 0 && (
                  <button type="button" className="btn btn-primary" onClick={installSelected} disabled={scanDisabled}>
                    <Download size={15} aria-hidden="true" />
                    {t(lang, 'drivers.installSelected', { count: selectedCount })}
                  </button>
                )}
                <button
                  type="button"
                  className={`btn ${selectedCount > 0 ? 'btn-secondary' : 'btn-primary'}`}
                  onClick={onScan}
                  disabled={scanDisabled}
                >
                  {scanning ? (
                    <Loader2 size={15} className="spin" aria-hidden="true" />
                  ) : (
                    <RefreshCw size={15} aria-hidden="true" />
                  )}
                  {scanning ? t(lang, 'drivers.scanning') : t(lang, 'drivers.rescan')}
                </button>
              </div>
            </>
          ) : (
            <>
              <div className="driver-action-main">
                <div className="driver-action-summary" role="status" aria-live="polite">
                  {selectedCount > 0
                    ? t(lang, 'drivers.selectedCount', { selected: selectedCount, total: mergedItems.length })
                    : t(lang, 'drivers.actionBarIdle')}
                </div>
                <div className="driver-action-hint">{t(lang, 'drivers.adminHint')}</div>
              </div>
              <div className="driver-action-buttons">
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={installSelected}
                  disabled={scanDisabled || selectedCount === 0}
                >
                  <Download size={15} aria-hidden="true" />
                  {selectedCount > 0
                    ? t(lang, 'drivers.installSelected', { count: selectedCount })
                    : t(lang, 'drivers.installSelectedNone')}
                </button>
              </div>
            </>
          )}
        </div>
      )}
      </div>
    </div>
  );
}
