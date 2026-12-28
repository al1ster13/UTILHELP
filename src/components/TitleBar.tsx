import { memo, useEffect, useState } from 'react';
import { Copy, Download, Minus, RefreshCw, Square, X } from 'lucide-react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from '../lib/api';
import { t } from '../lib/i18n';
import type { Lang } from '../lib/types';
import { BrandMark } from './BrandIcon';

interface TitleBarProps {
  lang: Lang;
  version: string;
  refreshing: boolean;
  activeDownloads: number;
  trayOpen: boolean;
  onRefresh: () => void;
  onToggleTray: () => void;
}

export const TitleBar = memo(function TitleBar({ lang, version, refreshing, activeDownloads, trayOpen, onRefresh, onToggleTray }: TitleBarProps) {
  const [maximized, setMaximized] = useState(false);

  // Синхронизируем иконку «Развернуть/Восстановить» с реальным состоянием окна,
  // в том числе после двойного клика по заголовку или Win+↑.
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    try {
      const win = getCurrentWindow();
      void win.isMaximized().then((value) => { if (!cancelled) setMaximized(value); }).catch(() => {});
      void win.onResized(() => {
        void win.isMaximized().then((value) => { if (!cancelled) setMaximized(value); }).catch(() => {});
      }).then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      }).catch(() => {});
    } catch {
      /* вне Tauri (например, в браузере) просто используем состояние после клика */
    }
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const toggleMaximize = async () => {
    try {
      const next = await api.windowToggleMaximize();
      setMaximized(next);
    } catch {
      /* ошибка окна не критична для интерфейса */
    }
  };

  return (
    <header className="titlebar" data-tauri-drag-region>
      <div className="titlebar-brand" data-tauri-drag-region>
        <BrandMark />
        <span data-tauri-drag-region>UTILHELP</span>
        <span className="ver">v{version}</span>
      </div>
      <div className="titlebar-drag" data-tauri-drag-region />
      <div className="titlebar-actions">
        <button type="button" className="icon-btn" onClick={onRefresh} title={t(lang, 'titlebar.refresh')} aria-label={t(lang, 'titlebar.refresh')} disabled={refreshing}>
          <RefreshCw size={15} className={refreshing ? 'spin' : ''} />
        </button>
        <button
          type="button"
          className={`icon-btn ${trayOpen ? 'active' : ''}`}
          onClick={onToggleTray}
          title={t(lang, 'downloads.title')}
          aria-label={t(lang, 'downloads.title')}
          aria-expanded={trayOpen}
        >
          <Download size={16} />
          {activeDownloads > 0 && <span className="badge-count">{activeDownloads}</span>}
        </button>
        <div className="win-controls">
          <button type="button" onClick={() => void api.windowMinimize()} title={t(lang, 'titlebar.minimize')} aria-label={t(lang, 'titlebar.minimize')}>
            <Minus size={15} />
          </button>
          <button
            type="button"
            onClick={() => void toggleMaximize()}
            title={t(lang, maximized ? 'titlebar.restore' : 'titlebar.maximize')}
            aria-label={t(lang, maximized ? 'titlebar.restore' : 'titlebar.maximize')}
          >
            {maximized ? <Copy size={13} /> : <Square size={12} />}
          </button>
          <button type="button" className="close" onClick={() => void api.windowClose()} title={t(lang, 'titlebar.close')} aria-label={t(lang, 'titlebar.close')}>
            <X size={16} />
          </button>
        </div>
      </div>
    </header>
  );
});
