import { useEffect } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { PAGES } from '../lib/appDefaults';
import type { PageId } from '../lib/types';

interface GlobalHotkeysDeps {
  confirm: unknown;
  setConfirm: Dispatch<SetStateAction<{ type: 'deleteFile'; file: import('../lib/types').LibraryFile } | { type: 'deleteAll' } | null>>;
  updateModalOpen: boolean;
  setUpdateModalOpen: Dispatch<SetStateAction<boolean>>;
  updateBusy: boolean;
  drawerId: unknown;
  setDrawerId: Dispatch<SetStateAction<{ kind: 'program' | 'driver'; id: string } | null>>;
  trayOpen: boolean;
  setTrayOpen: Dispatch<SetStateAction<boolean>>;
  setPage: Dispatch<SetStateAction<PageId>>;
  setNewsTargetId: Dispatch<SetStateAction<string | null>>;
  onScan: () => Promise<void>;
  onRefreshCatalog: () => Promise<void>;
}

export function useGlobalHotkeys({
  confirm,
  setConfirm,
  updateModalOpen,
  setUpdateModalOpen,
  updateBusy,
  drawerId,
  setDrawerId,
  trayOpen,
  setTrayOpen,
  setPage,
  setNewsTargetId,
  onScan,
  onRefreshCatalog,
}: GlobalHotkeysDeps) {
  // ===== Горячие клавиши =====
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      const target = e.target as HTMLElement | null;
      const inField = !!target?.closest('input, textarea, select, [contenteditable="true"]');
      const modalOpen = !!confirm || updateModalOpen || !!drawerId;
      // Пока открыт модальный диалог/drawer, глобальные сочетания не должны менять страницу под ним.
      if (modalOpen && e.key !== 'Escape') return;
      if (mod && key === 'f') {
        e.preventDefault();
        const focusSearch = () => {
          const el = document.querySelector<HTMLInputElement>('[data-search-input]');
          if (el) { el.focus(); el.select(); }
        };
        // Сначала ищем поле поиска на текущей странице (каталог, новости, библиотека).
        if (document.querySelector('[data-search-input]')) focusSearch();
        else {
          setPage('programs');
          setDrawerId(null);
          window.setTimeout(focusSearch, 140);
        }
      } else if (mod && key === 's' && !inField) {
        e.preventDefault();
        void onScan();
      } else if (e.key === 'F5' && !inField) {
        e.preventDefault();
        void onRefreshCatalog();
      } else if (mod && key === 'd' && !inField) {
        e.preventDefault();
        setTrayOpen((v) => !v);
      } else if (mod && ['1', '2', '3', '4', '5', '6'].includes(e.key)) {
        e.preventDefault();
        const next = PAGES[Number(e.key) - 1];
        setPage(next);
        setDrawerId(null);
        if (next === 'news') setNewsTargetId(null);
      } else if (e.key === 'Escape') {
        if (confirm) setConfirm(null);
        else if (updateModalOpen && !updateBusy) setUpdateModalOpen(false);
        else if (drawerId) setDrawerId(null);
        else if (trayOpen) setTrayOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
}
