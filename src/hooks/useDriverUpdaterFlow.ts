import { useCallback, useRef, useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { api, errorText } from '../lib/api';
import { jobStats } from '../lib/driverUpdater';
import { t } from '../lib/i18n';
import { playChime } from '../lib/sound';
import { EMPTY_DRIVER_UPDATER } from '../lib/appDefaults';
import type {
  AppEvent,
  AppSettings,
  DriverUpdaterState,
  Lang,
  ToastLevel,
} from '../lib/types';

interface DriverUpdaterFlowDeps {
  settingsRef: { current: AppSettings | null };
  onReloadBootstrap: () => void;
  pushToast: (level: ToastLevel, title: string, message?: string, details?: string, force?: boolean) => void;
  pushError: (l: Lang, err: unknown, titleKey?: string, level?: ToastLevel) => void;
}

export function useDriverUpdaterFlow({
  settingsRef,
  onReloadBootstrap,
  pushToast,
  pushError,
}: DriverUpdaterFlowDeps) {
  const [driverUpdater, setDriverUpdater] = useState<DriverUpdaterState>(EMPTY_DRIVER_UPDATER);
  const [driverScanStage, setDriverScanStage] = useState('devices');
  const [driverScanError, setDriverScanError] = useState<string | null>(null);
  const driverUpdaterRef = useRef<DriverUpdaterState>(EMPTY_DRIVER_UPDATER);
  const driverStateSeq = useRef(0);
  const driverAutoScanRequested = useRef(false);
  const driverJobWasRunning = useRef(false);

  // Синхронно обновляем state и ref, чтобы события/повторные клики видели актуальный статус.
  // Счётчик поколений не даёт устаревшим ответам invoke/bootstrap перезаписать более новые события.
  const applyDriverUpdater = useCallback((next: DriverUpdaterState | ((prev: DriverUpdaterState) => DriverUpdaterState)) => {
    const prev = driverUpdaterRef.current;
    const resolved = typeof next === 'function' ? next(prev) : next;
    if (Object.is(resolved, prev)) return; // Без изменений — без лишнего рендера и смены поколения.
    driverStateSeq.current += 1;
    driverUpdaterRef.current = resolved;
    setDriverUpdater(resolved);
  }, []);

  const scanDriverUpdates = async () => {
    if (driverUpdaterRef.current.scanning) return;
    const l = settingsRef.current?.language ?? 'ru';
    applyDriverUpdater((prev) => ({ ...prev, scanning: true }));
    setDriverScanStage('devices');
    setDriverScanError(null);
    const seqAtRequest = driverStateSeq.current;
    try {
      const report = await api.scanDriverUpdates();
      // Событие driver_scan_finished могло прийти раньше ответа invoke — не откатываем его.
      if (driverStateSeq.current === seqAtRequest) {
        applyDriverUpdater((prev) => ({ ...prev, report, job: null, scanning: false }));
      }
      setDriverScanStage('devices');
      setDriverScanError(null);
    } catch (err) {
      if (driverStateSeq.current === seqAtRequest) {
        applyDriverUpdater((prev) => ({ ...prev, scanning: false }));
      }
      setDriverScanError(errorText(err));
      pushError(l, err, 'drivers.errorTitle');
    }
  };
  const scanDriverUpdatesRef = useRef(scanDriverUpdates);
  scanDriverUpdatesRef.current = scanDriverUpdates;

  const startDriverUpdate = async (ids: string[]) => {
    const l = settingsRef.current?.language ?? 'ru';
    const current = driverUpdaterRef.current;
    if (ids.length === 0 || current.scanning || current.job?.running) return;
    setDriverScanError(null);
    const seqAtRequest = driverStateSeq.current;
    try {
      const job = await api.startDriverUpdate(ids);
      // События driver_update_state могли прийти раньше ответа invoke — не откатываем их.
      if (driverStateSeq.current === seqAtRequest) {
        driverJobWasRunning.current = job.running;
        applyDriverUpdater((prev) => ({ ...prev, job }));
      }
    } catch (err) {
      pushError(l, err, 'drivers.updateErrorTitle');
    }
  };

  const handleDriverEvent = (event: AppEvent): boolean => {
    const l = settingsRef.current?.language ?? 'ru';
    switch (event.type) {
      case 'driver_scan_progress':
        // Не клонируем объект, если scanning уже true — React пропускает ререндер.
        applyDriverUpdater((prev) => (prev.scanning ? prev : { ...prev, scanning: true }));
        setDriverScanStage(event.stage);
        return true;
      case 'driver_scan_finished':
        applyDriverUpdater((prev) => ({ ...prev, report: event.report, job: null, scanning: false }));
        setDriverScanStage('devices');
        setDriverScanError(null);
        onReloadBootstrap();
        return true;
      case 'driver_update_state': {
        const wasRunning = driverJobWasRunning.current;
        if (event.job.running) driverJobWasRunning.current = true;
        applyDriverUpdater((prev) => ({ ...prev, job: event.job }));
        if (!event.job.running && wasRunning) {
          driverJobWasRunning.current = false;
          const st = jobStats(event.job);
          const manualCount = st.manual;
          const cancelledCount = st.cancelled;
          const title = t(l, 'drivers.toastDoneTitle');
          if (st.errors > 0 || event.job.error) {
            // Статус установщика, запущенного отдельно, ещё не известен — не выдаём его за установленный.
            const msg = st.launched > 0
              ? t(l, 'drivers.toastPartialMsg', { installed: st.installed, launched: st.launched, errors: st.errors })
              : t(l, 'drivers.toastDoneMsg', { installed: st.installed, errors: st.errors });
            pushToast('warning', title, msg);
          } else if (manualCount > 0) {
            pushToast('info', title, t(l, 'drivers.toastManualMsg', { manual: manualCount, installed: st.installed }));
          } else if (st.launched > 0) {
            // Установщики только запущены — успешным звуком установки не отмечаем.
            pushToast('info', title, t(l, 'drivers.toastLaunchedOnlyMsg', { launched: st.launched }));
          } else if (st.needsReboot > 0) {
            pushToast('warning', title, t(l, 'drivers.toastRebootMsg', { installed: st.installed }));
          } else if (
            st.installed === 0 &&
            st.launched === 0 &&
            manualCount === 0 &&
            (cancelledCount > 0 || event.job.items.some((i) => i.state === 'cancelled'))
          ) {
            pushToast('info', title, t(l, 'drivers.toastCancelled'));
          } else {
            pushToast('success', title, t(l, 'drivers.toastDoneMsg', { installed: st.installed, errors: 0 }));
            if (settingsRef.current?.notification_sounds !== false) playChime(true);
          }
          onReloadBootstrap();
        }
        return true;
      }
      default:
        return false;
    }
  };

  return {
    driverUpdater,
    setDriverUpdater: setDriverUpdater as Dispatch<SetStateAction<DriverUpdaterState>>,
    driverScanStage,
    driverScanError,
    driverUpdaterRef,
    driverStateSeq,
    driverJobWasRunning,
    driverAutoScanRequested,
    scanDriverUpdatesRef,
    applyDriverUpdater,
    scanDriverUpdates,
    startDriverUpdate,
    handleDriverEvent,
  };
}
