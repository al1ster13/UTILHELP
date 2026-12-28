import { useMemo, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronUp,
  Languages,
  Monitor,
  Moon,
  Palette,
  Sun,
} from 'lucide-react';
import { t, localized } from '../../lib/i18n';
import { getPalette, resolveBackdrop, resolveTheme, THEME_PALETTES, type ThemeAppearance } from '../../lib/themes';
import type { AppSettings, Lang, Theme, WindowBackdrop } from '../../lib/types';
import { Toggle } from './controls';

interface InterfaceSectionContentProps {
  lang: Lang;
  settings: AppSettings;
  onUpdate: (patch: Partial<AppSettings>) => void;
}

/** Содержимое <section class="settings-section"> блока «Интерфейс» (сам section остаётся в SettingsPage для ref/scroll-spy). */
export function InterfaceSectionContent({ lang, settings, onUpdate }: InterfaceSectionContentProps) {
  const [themeFilter, setThemeFilter] = useState<'all' | ThemeAppearance>('all');
  const [themesExpanded, setThemesExpanded] = useState(false);

  const systemDark = typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: dark)').matches;
  const resolvedTheme = resolveTheme(settings, systemDark);
  const selectedPalette = getPalette(settings.palette);
  // Режим для верхнего переключателя: system — только когда палитра не выбрана явно.
  const themeMode = settings.theme === 'system' && !selectedPalette ? 'system' : resolvedTheme.appearance;
  const activePaletteId = resolvedTheme.palette.id;
  const filteredThemes = useMemo(
    () => THEME_PALETTES.filter((p) => themeFilter === 'all' || p.appearance === themeFilter),
    [themeFilter],
  );
  const darkCount = THEME_PALETTES.filter((p) => p.appearance === 'dark').length;
  const lightCount = THEME_PALETTES.filter((p) => p.appearance === 'light').length;
  // В свёрнутом виде всегда показываем не больше 6 палитр, остальные открываются кнопкой.
  const COLLAPSED_THEME_COUNT = 6;
  const visibleThemes = themesExpanded ? filteredThemes : filteredThemes.slice(0, COLLAPSED_THEME_COUNT);
  const hiddenThemesCount = filteredThemes.length - visibleThemes.length;

  const changeThemeFilter = (filter: 'all' | ThemeAppearance) => {
    setThemeFilter(filter);
    setThemesExpanded(false);
  };

  return (
    <>
      <div className="settings-section-head">
        <span className="sec-icon" aria-hidden="true"><Palette size={16} /></span>
        <h2 className="settings-section-title">{t(lang, 'settings.section.interface')}</h2>
      </div>
      <p className="settings-section-desc">{t(lang, 'settings.interfaceDesc')}</p>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.language')}</div>
          <div className="setting-hint">{t(lang, 'settings.languageHint')}</div>
        </div>
        <div className="setting-control">
          <div className="segmented" role="group" aria-label={t(lang, 'settings.language')}>
            <button type="button" className={settings.language === 'ru' ? 'active' : ''} onClick={() => onUpdate({ language: 'ru' })} aria-pressed={settings.language === 'ru'}><Languages size={13} aria-hidden="true" />RU</button>
            <button type="button" className={settings.language === 'en' ? 'active' : ''} onClick={() => onUpdate({ language: 'en' })} aria-pressed={settings.language === 'en'}><Languages size={13} aria-hidden="true" />EN</button>
          </div>
        </div>
      </div>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.theme')}</div>
          <div className="setting-hint">{t(lang, 'settings.themeHint')}</div>
        </div>
        <div className="setting-control">
          <div className="segmented" role="group" aria-label={t(lang, 'settings.theme')}>
            {(['dark', 'light', 'system'] as Theme[]).map((theme) => (
              <button
                type="button"
                key={theme}
                className={themeMode === theme ? 'active' : ''}
                onClick={() => onUpdate({ theme, palette: '' })}
                aria-pressed={themeMode === theme}
              >
                {theme === 'dark' ? <Moon size={13} aria-hidden="true" /> : theme === 'light' ? <Sun size={13} aria-hidden="true" /> : <Monitor size={13} aria-hidden="true" />}
                {t(lang, theme === 'dark' ? 'settings.themeDark' : theme === 'light' ? 'settings.themeLight' : 'settings.themeSystem')}
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className="setting-row stack theme-catalog-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.themeCatalog')}</div>
          <div className="setting-hint">{t(lang, 'settings.themeCatalogHint')}</div>
        </div>
        <div className="chips" style={{ marginBottom: 0 }} role="group" aria-label={t(lang, 'settings.themeCatalog')}>
          <button type="button" className={`chip ${themeFilter === 'all' ? 'active' : ''}`} onClick={() => changeThemeFilter('all')} aria-pressed={themeFilter === 'all'}>
            {t(lang, 'common.all')}<span className="chip-count">{THEME_PALETTES.length}</span>
          </button>
          <button type="button" className={`chip ${themeFilter === 'dark' ? 'active' : ''}`} onClick={() => changeThemeFilter('dark')} aria-pressed={themeFilter === 'dark'}>
            <Moon size={12} aria-hidden="true" />{t(lang, 'settings.themeDark')}<span className="chip-count">{darkCount}</span>
          </button>
          <button type="button" className={`chip ${themeFilter === 'light' ? 'active' : ''}`} onClick={() => changeThemeFilter('light')} aria-pressed={themeFilter === 'light'}>
            <Sun size={12} aria-hidden="true" />{t(lang, 'settings.themeLight')}<span className="chip-count">{lightCount}</span>
          </button>
        </div>
        <div className="theme-grid" id="settings-theme-grid" role="group" aria-label={t(lang, 'settings.themeCatalog')}>
          {visibleThemes.map((palette) => {
            const active = activePaletteId === palette.id;
            const modeLabel = t(lang, palette.appearance === 'dark' ? 'settings.themeDark' : 'settings.themeLight');
            return (
              <button
                key={palette.id}
                type="button"
                aria-pressed={active}
                className={`theme-card ${active ? 'active' : ''}`}
                onClick={() => onUpdate({ palette: palette.id, theme: palette.appearance })}
                title={localized(palette.description, lang)}
              >
                <div className="theme-preview" style={{ background: palette.preview.bg }}>
                  <div className="theme-preview-side" style={{ background: palette.preview.panel }}>
                    <span style={{ background: palette.preview.accent }} />
                    <span style={{ background: palette.preview.muted }} />
                    <span style={{ background: palette.preview.muted }} />
                  </div>
                  <div className="theme-preview-main">
                    <div className="theme-preview-top">
                      <span style={{ background: palette.preview.text }} />
                      <span style={{ background: palette.preview.muted }} />
                    </div>
                    <div className="theme-preview-card" style={{ background: palette.preview.card }}>
                      <span className="theme-preview-dot" style={{ background: palette.preview.accent }} />
                      <span className="theme-preview-line" style={{ background: palette.preview.muted }} />
                      <span className="theme-preview-btn" style={{ background: palette.preview.accent }} />
                    </div>
                    <div className="theme-preview-swatches">
                      <span style={{ background: palette.preview.bg }} />
                      <span style={{ background: palette.preview.panel }} />
                      <span style={{ background: palette.preview.card }} />
                      <span style={{ background: palette.preview.accent }} />
                      <span style={{ background: palette.preview.text }} />
                    </div>
                  </div>
                  {active && <span className="theme-check" aria-hidden="true"><Check size={12} /></span>}
                </div>
                <div className="theme-card-name">
                  <span className="truncate">{localized(palette.name, lang)}</span>
                  <span className="theme-mode">{modeLabel}</span>
                </div>
                <div className="theme-card-desc">{localized(palette.description, lang)}</div>
              </button>
            );
          })}
        </div>
        {filteredThemes.length > COLLAPSED_THEME_COUNT && (
          <div className="theme-catalog-toggle-row">
            <button
              type="button"
              className="btn btn-ghost btn-sm theme-catalog-toggle"
              onClick={() => setThemesExpanded((prev) => !prev)}
              aria-expanded={themesExpanded}
              aria-controls="settings-theme-grid"
            >
              {themesExpanded ? <ChevronUp size={14} aria-hidden="true" /> : <ChevronDown size={14} aria-hidden="true" />}
              {themesExpanded
                ? t(lang, 'settings.themesHide')
                : t(lang, 'settings.themesShowMore', { count: hiddenThemesCount })}
            </button>
          </div>
        )}
      </div>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.mica')}</div>
          <div className="setting-hint">{t(lang, 'settings.micaHint')}</div>
        </div>
        <div className="setting-control">
          <div className="segmented" role="group" aria-label={t(lang, 'settings.mica')}>
            {(['none', 'mica', 'mica-alt', 'glass'] as WindowBackdrop[]).map((mode) => {
              const active = resolveBackdrop(settings) === mode;
              return (
                <button
                  key={mode}
                  type="button"
                  className={active ? 'active' : ''}
                  onClick={() => onUpdate({ backdrop: mode, mica: mode !== 'none' })}
                  aria-pressed={active}
                >
                  {t(lang, `settings.backdrop.${mode}`)}
                </button>
              );
            })}
          </div>
        </div>
      </div>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.reduceMotion')}</div>
          <div className="setting-hint">{t(lang, 'settings.reduceMotionHint')}</div>
        </div>
        <div className="setting-control"><Toggle on={settings.reduce_motion} onChange={(v) => onUpdate({ reduce_motion: v })} label={t(lang, 'settings.reduceMotion')} /></div>
      </div>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.notifications')}</div>
          <div className="setting-hint">{t(lang, 'settings.notificationsHint')}</div>
        </div>
        <div className="setting-control"><Toggle on={settings.notifications_enabled} onChange={(v) => onUpdate({ notifications_enabled: v })} label={t(lang, 'settings.notifications')} /></div>
      </div>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.sounds')}</div>
          <div className="setting-hint">{t(lang, 'settings.soundsHint')}</div>
        </div>
        <div className="setting-control"><Toggle on={settings.notification_sounds} onChange={(v) => onUpdate({ notification_sounds: v })} label={t(lang, 'settings.sounds')} /></div>
      </div>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.closeToTray')}</div>
          <div className="setting-hint">{t(lang, 'settings.closeToTrayHint')}</div>
        </div>
        <div className="setting-control"><Toggle on={settings.close_to_tray} onChange={(v) => onUpdate({ close_to_tray: v })} label={t(lang, 'settings.closeToTray')} /></div>
      </div>

      <div className="setting-row">
        <div className="setting-info">
          <div className="setting-label">{t(lang, 'settings.autostart')}</div>
          <div className="setting-hint">{t(lang, 'settings.autostartHint')}</div>
        </div>
        <div className="setting-control"><Toggle on={settings.autostart} onChange={(v) => onUpdate({ autostart: v })} label={t(lang, 'settings.autostart')} /></div>
      </div>
    </>
  );
}
