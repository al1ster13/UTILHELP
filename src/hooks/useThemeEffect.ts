import { useEffect } from 'react';
import { api } from '../lib/api';
import { applyThemeToDocument, resolveBackdrop, resolveTheme } from '../lib/themes';
import type { AppSettings } from '../lib/types';

export function useThemeEffect(settings: AppSettings | null) {
  // ===== Тема, палитра из каталога тем, фон окна (Mica / Mica Alt / Стекло), язык =====
  useEffect(() => {
    if (!settings) return;
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    let lastWindowState = '';
    const apply = () => {
      const resolved = resolveTheme(settings, media.matches);
      const backdrop = resolveBackdrop(settings);
      applyThemeToDocument(resolved, settings.reduce_motion, settings.language);
      document.documentElement.dataset.mica = String(backdrop !== 'none');
      document.documentElement.dataset.backdrop = backdrop;
      const state = `${resolved.appearance}:${backdrop}`;
      if (state !== lastWindowState) {
        lastWindowState = state;
        void api.setWindowTheme(resolved.appearance, backdrop !== 'none', backdrop).catch((err) => {
          console.warn('set_window_theme failed', err);
        });
      }
    };
    apply();
    media.addEventListener('change', apply);
    return () => media.removeEventListener('change', apply);
  }, [settings?.theme, settings?.palette, settings?.mica, settings?.backdrop, settings?.reduce_motion, settings?.language]);
}
