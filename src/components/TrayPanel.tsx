import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { flushSync } from 'react-dom';
import { listen } from '@tauri-apps/api/event';
import { AppWindow, Power, RefreshCw, ShieldCheck, Zap } from 'lucide-react';
import iconUrl from '../assets/icon.svg';
import { api, errorText, onAppEvent } from '../lib/api';
import {
  TRAY_PANEL_OPEN_EVENT,
  TRAY_PANEL_SETTINGS_EVENT,
  trayPanelTexts,
  trayStatusText,
} from '../lib/trayPanel';
import { applyThemeToDocument, resolveTheme } from '../lib/themes';
import type { AppSettings, AppUpdateInfo, Lang } from '../lib/types';

/** Мини-панель системного трея: живёт постоянно в скрытом окне `tray-panel` и показывается по правому клику. */
export default function TrayPanel() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [updateInfo, setUpdateInfo] = useState<AppUpdateInfo | null>(null);
  const [appVersion, setAppVersion] = useState('');
  const [checking, setChecking] = useState(false);
  const [busyNotice, setBusyNotice] = useState(false);
  const [foundCount, setFoundCount] = useState<number | null>(null);
  const [autostartBusy, setAutostartBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const cardRef = useRef<HTMLDivElement>(null);
  const syncSeq = useRef(0);
  const disposedRef = useRef(false);
  const checkSeq = useRef(0);

  const applyWindowTheme = useCallback((s: AppSettings) => {
    const resolved = resolveTheme(s, window.matchMedia('(prefers-color-scheme: dark)').matches);
    applyThemeToDocument(resolved, s.reduce_motion, s.language);
    void api.setWindowTheme(resolved.appearance, false, 'none').catch(() => {});
  }, []);

  const syncFromCore = useCallback(async () => {
    const seq = ++syncSeq.current;
    const b = await api.bootstrap();
    // Применяет состояние только последний запущенный syncFromCore.
    if (disposedRef.current || seq !== syncSeq.current) return;
    flushSync(() => {
      setSettings(b.settings);
      setUpdateInfo(b.app_update);
      setAppVersion(b.app_version);
      setFoundCount(null);
      setBusyNotice(false);
      setActionError(null);
    });
    applyWindowTheme(b.settings);
  }, [applyWindowTheme]);

  useEffect(() => {
    disposedRef.current = false;
    let disposed = false;
    let unlistenOpen: (() => void) | undefined;
    let unlistenSettings: (() => void) | undefined;
    let unlistenApp: (() => void) | undefined;

    const focusOpenButton = () => {
      cardRef.current?.querySelector<HTMLButtonElement>('.tray-panel-open-btn')?.focus();
    };

    // Первичная синхронизация: present() сам решит через consume_pending(), показывать ли окно.
    void (async () => {
      try {
        await syncFromCore();
      } catch {
        // Окно всё равно показываем — тема уже задана в main.tsx.
      }
      if (disposed) return;
      await api.trayPanelPresent().catch(() => {});
      if (!disposed) focusOpenButton();
    })();

    void listen(TRAY_PANEL_OPEN_EVENT, () => {
      // React смонтирован постоянно: каждый правый клик присылает OPEN_EVENT.
      setFoundCount(null);
      setBusyNotice(false);
      setActionError(null);
      void (async () => {
        try {
          await syncFromCore();
        } catch {
          // Показываем панель с последним известным состоянием, старый счётчик уже сброшен.
          setFoundCount(null);
        }
        if (disposed) return;
        await api.trayPanelPresent().catch(() => {});
        if (!disposed) focusOpenButton();
      })();
    }).then((fn) => {
      if (disposed) fn();
      else unlistenOpen = fn;
    });

    void listen<AppSettings>(TRAY_PANEL_SETTINGS_EVENT, (event) => {
      flushSync(() => setSettings(event.payload));
      applyWindowTheme(event.payload);
    }).then((fn) => {
      if (disposed) fn();
      else unlistenSettings = fn;
    });

    void onAppEvent((event) => {
      if (event.type === 'app_update') {
        setUpdateInfo(event.info);
        return;
      }
      // Каталог/скан/загрузки/обновления драйверов меняют картину обновлений — ручной счётчик устаревает.
      if (
        event.type === 'catalog_reloaded' ||
        event.type === 'catalog_finished' ||
        event.type === 'scan_finished' ||
        event.type === 'driver_scan_finished' ||
        event.type === 'driver_update_state' ||
        event.type === 'download_state'
      ) {
        setFoundCount(null);
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlistenApp = fn;
    });

    return () => {
      disposed = true;
      disposedRef.current = true;
      unlistenOpen?.();
      unlistenSettings?.();
      unlistenApp?.();
    };
  }, [applyWindowTheme, syncFromCore]);

  const lang: Lang = settings?.language ?? 'ru';
  const t = trayPanelTexts(lang);
  const autostart = settings?.autostart ?? false;

  const statusTone =
    actionError || (updateInfo?.error && !checking && !busyNotice)
      ? 'error'
      : busyNotice && !checking
        ? 'busy'
        : !checking && (updateInfo?.available || (foundCount ?? 0) > 0)
          ? 'available'
          : 'default';
  const statusText =
    actionError ?? trayStatusText(lang, updateInfo, checking, appVersion, foundCount, busyNotice);

  const onKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      void api.trayPanelClose();
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const root = cardRef.current;
    if (!root) return;
    const buttons = Array.from(root.querySelectorAll<HTMLButtonElement>('button:not(:disabled)'));
    if (buttons.length === 0) return;
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const delta = e.key === 'ArrowDown' ? 1 : -1;
    const next = current === -1 ? 0 : (current + delta + buttons.length) % buttons.length;
    buttons[next]?.focus();
    e.preventDefault();
  };

  const checkUpdates = async () => {
    if (checking) return;
    const seq = ++checkSeq.current;
    setChecking(true);
    setFoundCount(null);
    setBusyNotice(false);
    setActionError(null);
    try {
      const result = await api.trayCheckUpdates();
      if (disposedRef.current || seq !== checkSeq.current) return;
      if (result.status === 'busy') {
        // Фоновая проверка уже идёт — результаты придут событием app_update.
        setBusyNotice(true);
        return;
      }
      const b = await api.bootstrap();
      if (disposedRef.current || seq !== checkSeq.current) return;
      setUpdateInfo(b.app_update);
      setFoundCount(result.found);
    } catch (err) {
      if (!disposedRef.current && seq === checkSeq.current) setActionError(errorText(err));
    } finally {
      if (seq === checkSeq.current) setChecking(false);
    }
  };

  const quitApp = async () => {
    try {
      await api.trayPanelQuit();
    } catch (err) {
      setActionError(errorText(err));
    }
  };

  const toggleAutostart = async () => {
    if (!settings || autostartBusy) return;
    setAutostartBusy(true);
    setActionError(null);
    try {
      const saved = await api.setAutostart(!settings.autostart);
      flushSync(() => setSettings(saved));
    } catch (err) {
      setActionError(errorText(err));
    } finally {
      setAutostartBusy(false);
    }
  };

  return (
    <div className="tray-panel-shell">
      <div
        ref={cardRef}
        className="tray-panel-card"
        role="dialog"
        aria-label={t.dialog}
        onKeyDown={onKeyDown}
      >
        <header className="tray-panel-head">
          <img className="tray-panel-logo" src={iconUrl} alt="" width={28} height={28} />
          <div className="tray-panel-head-text">
            <div className="tray-panel-title-row">
              <span className="tray-panel-name">UTILHELP</span>
              {appVersion && <span className="tray-panel-version">v{appVersion}</span>}
            </div>
            <p
              className={`tray-panel-status${statusTone === 'default' ? '' : ` tray-panel-status--${statusTone}`}`}
              role="status"
              title={statusText}
            >
              {statusText}
            </p>
          </div>
        </header>

        <div className="tray-panel-section tray-panel-section--primary">
          <button
            type="button"
            className="tray-panel-open-btn"
            onClick={() => void api.trayPanelOpenMain()}
          >
            <AppWindow size={16} strokeWidth={1.9} />
            <span>{t.open}</span>
          </button>
        </div>

        <div className="tray-panel-section">
          <button
            type="button"
            className="tray-panel-row"
            onClick={() => void checkUpdates()}
            disabled={checking}
            aria-busy={checking}
          >
            <span className="tray-panel-row-icon">
              <RefreshCw size={16} strokeWidth={1.8} className={checking ? 'tray-panel-spin' : undefined} />
            </span>
            <span>{t.checkUpdates}</span>
          </button>
          <button
            type="button"
            className="tray-panel-row"
            onClick={() => void api.trayPanelOpenDrivers()}
          >
            <span className="tray-panel-row-icon">
              <ShieldCheck size={16} strokeWidth={1.8} />
            </span>
            <span>{t.drivers}</span>
          </button>
        </div>

        <div className="tray-panel-section">
          <button
            type="button"
            role="switch"
            aria-checked={autostart}
            className="tray-panel-row tray-panel-autostart"
            onClick={() => void toggleAutostart()}
            disabled={!settings || autostartBusy}
          >
            <span className="tray-panel-row-icon">
              <Zap size={16} strokeWidth={1.8} />
            </span>
            <span>{t.autostart}</span>
            <span className="tray-panel-switch" aria-hidden="true">
              <span className="tray-panel-switch-thumb" />
            </span>
          </button>
        </div>

        <div className="tray-panel-section tray-panel-section--quit">
          <button
            type="button"
            className="tray-panel-row tray-panel-quit"
            onClick={() => void quitApp()}
          >
            <span className="tray-panel-row-icon">
              <Power size={16} strokeWidth={1.8} />
            </span>
            <span>{t.quit}</span>
          </button>
        </div>
      </div>
    </div>
  );
}
