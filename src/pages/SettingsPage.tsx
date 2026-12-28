import { useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  Archive,
  ArrowUpCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Copy,
  Database,
  Download,
  FileText,
  FolderDown,
  FolderOpen,
  Globe,
  Info,
  Keyboard,
  Languages,
  Loader2,
  Mail,
  Monitor,
  Moon,
  Palette,
  Plug,
  RefreshCw,
  ScanSearch,
  Send,
  ShieldCheck,
  Sun,
  TriangleAlert,
  Wrench,
  XCircle,
} from 'lucide-react';
import { api, errorText } from '../lib/api';
import { humanizeError } from '../lib/errors';
import { formatBytes, formatDate, formatPercent } from '../lib/format';
import { isUpdateDownloadCancelled, resolveProbeUrl } from '../lib/settingsHelpers';
import { localized, t } from '../lib/i18n';
import { getPalette, resolveBackdrop, resolveTheme, THEME_PALETTES, type ThemeAppearance } from '../lib/themes';
import type { AppSettings, AppUpdateInfo, CatalogMeta, Lang, PathsInfo, ServerProbe, SettingsSection, Theme, ToolsStatus, WindowBackdrop } from '../lib/types';
import { BrandMark } from '../components/BrandIcon';

interface SettingsPageProps {
  lang: Lang;
  settings: AppSettings;
  tools: ToolsStatus;
  paths: PathsInfo;
  catalogMeta: CatalogMeta;
  appVersion: string;
  appUpdate: AppUpdateInfo | null;
  updateBusy: boolean;
  updateProgress: { received: number; total?: number | null; state: string };
  updatePath: string | null;
  checkingUpdate: boolean;
  initialSection?: SettingsSection;
  onUpdate: (patch: Partial<AppSettings>) => void;
  onChooseFolder: () => void;
  onPickExe: (kind: 'rustyfiles' | 'hyperdownload') => void;
  onDetectTools: () => void;
  onRegisterTool: () => void;
  onUnregisterTool: () => void;
  onCopy: (text: string, label?: string) => void;
  onCheckUpdate: () => void;
  onShowUpdate: () => void;
  onDownloadUpdate: () => void;
  onInstallUpdate: () => void;
  onOpenUrl: (url: string) => void;
  onOpenPath: (path: string) => void;
}

const SECTIONS: Array<{ id: SettingsSection; icon: typeof Languages; key: string }> = [
  { id: 'interface', icon: Palette, key: 'settings.section.interface' },
  { id: 'downloads', icon: FolderDown, key: 'settings.section.downloads' },
  { id: 'scan', icon: ScanSearch, key: 'settings.section.scan' },
  { id: 'updates', icon: RefreshCw, key: 'settings.section.updates' },
  { id: 'hotkeys', icon: Keyboard, key: 'settings.section.hotkeys' },
  { id: 'advanced', icon: Wrench, key: 'settings.section.advanced' },
  { id: 'about', icon: Info, key: 'settings.section.about' },
];

const HOTKEYS: Array<{ keys: string[]; labelKey: string }> = [
  { keys: ['Ctrl', 'F'], labelKey: 'hotkeys.search' },
  { keys: ['Ctrl', 'S'], labelKey: 'hotkeys.scan' },
  { keys: ['F5'], labelKey: 'hotkeys.refresh' },
  { keys: ['Ctrl', 'D'], labelKey: 'hotkeys.downloads' },
  { keys: ['Ctrl', '1…6'], labelKey: 'hotkeys.pages' },
];

function Toggle({ on, onChange, label }: { on: boolean; onChange: (value: boolean) => void; label: string }) {
  return (
    <button type="button" className={`toggle ${on ? 'on' : ''}`} role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)}>
      <span className="knob" />
    </button>
  );
}

function NumberInput({ value, min, max, onCommit, label }: { value: number; min: number; max: number; onCommit: (value: number) => void; label: string }) {
  const [draft, setDraft] = useState(String(value));
  useEffect(() => setDraft(String(value)), [value]);
  const commit = () => {
    const n = Number(draft);
    if (Number.isFinite(n)) {
      const clamped = Math.max(min, Math.min(max, Math.round(n)));
      setDraft(String(clamped));
      if (clamped !== value) onCommit(clamped);
    } else {
      setDraft(String(value));
    }
  };
  return (
    <input
      className="input input-sm"
      style={{ width: 96 }}
      type="number"
      min={min}
      max={max}
      value={draft}
      aria-label={label}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); }}
    />
  );
}

function TextSetting({
  value,
  onCommit,
  onDraftChange,
  placeholder,
  label,
}: {
  value: string;
  onCommit: (value: string) => void;
  onDraftChange?: (value: string) => void;
  placeholder?: string;
  label: string;
}) {
  const [draft, setDraft] = useState(value);
  const inputRef = useRef<HTMLInputElement>(null);
  // Не перезаписываем текст, пока пользователь печатает: поздний ответ saveSettings не должен стирать ввод.
  useEffect(() => {
    if (document.activeElement !== inputRef.current) setDraft(value);
    onDraftChange?.(document.activeElement === inputRef.current ? '' : value);
    // onDraftChange намеренно не в зависимостях: родитель может передать новую ссылку коллбека на каждом рендере.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);
  return (
    <input
      ref={inputRef}
      className="input input-sm"
      value={draft}
      placeholder={placeholder}
      aria-label={label}
      spellCheck={false}
      onChange={(e) => {
        setDraft(e.target.value);
        onDraftChange?.(e.target.value);
      }}
      onBlur={() => {
        if (draft.trim() !== value.trim()) onCommit(draft.trim());
        onDraftChange?.(draft);
      }}
      onKeyDown={(e) => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); }}
    />
  );
}

/** Прямой вызов отмены скачивания обновления приложения в ядре. */
async function requestCancelAppUpdateDownload(): Promise<void> {
  await invoke<void>('cancel_app_update_download');
}

export function SettingsPage({
  lang,
  settings,
  tools,
  paths,
  catalogMeta,
  appVersion,
  appUpdate,
  updateBusy,
  updateProgress,
  updatePath,
  checkingUpdate,
  initialSection = 'interface',
  onUpdate,
  onChooseFolder,
  onPickExe,
  onDetectTools,
  onRegisterTool,
  onUnregisterTool,
  onCopy,
  onCheckUpdate,
  onShowUpdate,
  onDownloadUpdate,
  onInstallUpdate,
  onOpenUrl,
  onOpenPath,
}: SettingsPageProps) {
  const [section, setSection] = useState<SettingsSection>(initialSection);
  const [advancedOpen, setAdvancedOpen] = useState(initialSection === 'advanced');
  const [themeFilter, setThemeFilter] = useState<'all' | ThemeAppearance>('all');
  const [themesExpanded, setThemesExpanded] = useState(false);
  const [quickCommand, setQuickCommand] = useState('');
  const [probeBusy, setProbeBusy] = useState(false);
  const [probe, setProbe] = useState<ServerProbe | null>(null);
  const [updateCancelBusy, setUpdateCancelBusy] = useState(false);
  const serverUrlDraftRef = useRef(settings.server_url);
  const scrollTimerRef = useRef<number | null>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const sectionRefs = useRef<Record<string, HTMLElement | null>>({});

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

  useEffect(() => {
    api.quickCommandJson().then(setQuickCommand).catch(() => setQuickCommand(''));
  }, [tools.rustyfiles_found, appVersion]);

  useEffect(() => {
    serverUrlDraftRef.current = settings.server_url;
  }, [settings.server_url]);

  // Очищаем таймеры прокрутки при размонтировании или повторном переходе.
  useEffect(
    () => () => {
      if (scrollTimerRef.current !== null) window.clearTimeout(scrollTimerRef.current);
    },
    [],
  );

  const go = (id: SettingsSection) => {
    setSection(id);
    if (id === 'advanced') setAdvancedOpen(true);
    if (scrollTimerRef.current !== null) window.clearTimeout(scrollTimerRef.current);
    // Ждём кадр, чтобы раскрытый блок «Для опытных пользователей» успел появиться в DOM.
    scrollTimerRef.current = window.setTimeout(() => {
      scrollTimerRef.current = null;
      sectionRefs.current[id]?.scrollIntoView({ behavior: settings.reduce_motion ? 'auto' : 'smooth', block: 'start' });
    }, 0);
  };

  // Deep-link из обзора: открываем нужную секцию и прокручиваем к ней после монтирования.
  useEffect(() => {
    if (initialSection === 'advanced') setAdvancedOpen(true);
    setSection(initialSection);
    if (initialSection === 'interface') return;
    const timer = window.setTimeout(() => {
      sectionRefs.current[initialSection]?.scrollIntoView({ behavior: 'auto', block: 'start' });
    }, 60);
    return () => window.clearTimeout(timer);
  }, [initialSection]);

  // Scroll-spy слушает реальный скролл-контейнер .page-scroll, а не .settings-content.
  useEffect(() => {
    const root = contentRef.current?.closest<HTMLElement>('.page-scroll');
    if (!root) return;
    const onScroll = () => {
      const top = root.getBoundingClientRect().top + 96;
      let current: SettingsSection = 'interface';
      for (const s of SECTIONS) {
        const el = sectionRefs.current[s.id];
        if (el && el.getBoundingClientRect().top <= top) current = s.id;
      }
      setSection((prev) => (prev === current ? prev : current));
    };
    root.addEventListener('scroll', onScroll, { passive: true });
    return () => root.removeEventListener('scroll', onScroll);
  }, [advancedOpen]);

  const runProbe = async () => {
    const url = resolveProbeUrl(serverUrlDraftRef.current, settings.server_url);
    setProbeBusy(true);
    setProbe(null);
    try {
      setProbe(await api.probeServer(url));
    } catch (err) {
      setProbe({ ok: false, items: null, error: errorText(err) });
    } finally {
      setProbeBusy(false);
    }
  };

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

  const reg = (id: SettingsSection) => (el: HTMLElement | null) => { sectionRefs.current[id] = el; };
  const update = appUpdate;
  const percent = formatPercent(updateProgress.received, updateProgress.total ?? update?.asset_size ?? null);
  const catalogMetaTime = catalogMeta.generated_at ?? catalogMeta.fetched_at ?? null;
  const catalogMetaTimeLabel = catalogMetaTime
    ? catalogMeta.generated_at
      ? t(lang, 'meta.generatedAt', { time: formatDate(catalogMetaTime, lang) })
      : t(lang, 'meta.fetchedAt', { time: formatDate(catalogMetaTime, lang) })
    : '';
  // Отмена скачивания пользователем — нейтральный исход, а не сбой проверки обновлений.
  const downloadCancelled = isUpdateDownloadCancelled(update?.error) || isUpdateDownloadCancelled(updateProgress.state);
  const updateError = update?.error && !downloadCancelled ? humanizeError(lang, update.error) : null;
  const probeError = probe && !probe.ok ? humanizeError(lang, probe.error ?? '') : null;
  const updateBoxState = update?.available ? 'new' : updateError ? 'err' : 'ok';

  return (
    <div className="page">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t(lang, 'nav.settings')}</h1>
          <p className="page-subtitle">{t(lang, 'settings.subtitle')}</p>
        </div>
      </div>

      <div className="settings-layout">
        <nav className="settings-nav" aria-label={t(lang, 'nav.settings')}>
          {SECTIONS.map((s) => {
            const Icon = s.icon;
            return (
              <button
                type="button"
                key={s.id}
                className={section === s.id ? 'active' : ''}
                onClick={() => go(s.id)}
                aria-current={section === s.id ? 'true' : undefined}
              >
                <Icon size={15} aria-hidden="true" />{t(lang, s.key)}
              </button>
            );
          })}
        </nav>

        <div className="settings-content" ref={contentRef}>
          {/* ===== Интерфейс ===== */}
          <section className="settings-section" ref={reg('interface')}>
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
          </section>

          {/* ===== Загрузки ===== */}
          <section className="settings-section" ref={reg('downloads')}>
            <div className="settings-section-head">
              <span className="sec-icon" aria-hidden="true"><FolderDown size={16} /></span>
              <h2 className="settings-section-title">{t(lang, 'settings.section.downloads')}</h2>
            </div>
            <p className="settings-section-desc">{t(lang, 'settings.downloadsDesc')}</p>

            <div className="setting-row stack">
              <div className="setting-info">
                <div className="setting-label">{t(lang, 'settings.downloadsDir')}</div>
                <div className="setting-hint">{t(lang, 'settings.downloadsDirHint')}</div>
              </div>
              <div className="path-row">
                <TextSetting value={settings.downloads_dir} onCommit={(v) => onUpdate({ downloads_dir: v })} placeholder={paths.downloads_dir} label={t(lang, 'settings.downloadsDir')} />
                <button type="button" className="btn btn-secondary btn-sm" onClick={onChooseFolder}><FolderOpen size={14} />{t(lang, 'settings.chooseFolder')}</button>
                <button type="button" className="btn btn-ghost btn-sm" onClick={() => onUpdate({ downloads_dir: '' })}>{t(lang, 'settings.resetDefault')}</button>
              </div>
            </div>

            <div className="setting-row">
              <div className="setting-info">
                <div className="setting-label">{t(lang, 'settings.autoInstall')}</div>
                <div className="setting-hint">{t(lang, 'settings.autoInstallHint')}</div>
              </div>
              <div className="setting-control"><Toggle on={settings.auto_install_after_download} onChange={(v) => onUpdate({ auto_install_after_download: v })} label={t(lang, 'settings.autoInstall')} /></div>
            </div>
          </section>

          {/* ===== Сканирование и каталог ===== */}
          <section className="settings-section" ref={reg('scan')}>
            <div className="settings-section-head">
              <span className="sec-icon" aria-hidden="true"><ScanSearch size={16} /></span>
              <h2 className="settings-section-title">{t(lang, 'settings.section.scan')}</h2>
            </div>
            <p className="settings-section-desc">{t(lang, 'settings.scanDesc')}</p>

            <div className="setting-row">
              <div className="setting-info">
                <div className="setting-label">{t(lang, 'settings.autoScan')}</div>
                <div className="setting-hint">{t(lang, 'settings.autoScanHint')}</div>
              </div>
              <div className="setting-control"><Toggle on={settings.auto_scan} onChange={(v) => onUpdate({ auto_scan: v })} label={t(lang, 'settings.autoScan')} /></div>
            </div>

            <div className="setting-row">
              <div className="setting-info">
                <div className="setting-label">{t(lang, 'settings.autoCatalog')}</div>
                <div className="setting-hint">{t(lang, 'settings.autoCatalogHint')}</div>
              </div>
              <div className="setting-control"><Toggle on={settings.auto_catalog_refresh} onChange={(v) => onUpdate({ auto_catalog_refresh: v })} label={t(lang, 'settings.autoCatalog')} /></div>
            </div>

            <div className="setting-row">
              <div className="setting-info">
                <div className="setting-label">{t(lang, 'meta.source')}</div>
                <div className="setting-hint">
                  {t(lang, `meta.source.${catalogMeta.source}`)}
                  {catalogMetaTimeLabel ? ` · ${catalogMetaTimeLabel}` : ''}
                </div>
              </div>
            </div>
          </section>

          {/* ===== Обновления ===== */}
          <section className="settings-section" ref={reg('updates')}>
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
          </section>

          {/* ===== Горячие клавиши ===== */}
          <section className="settings-section" ref={reg('hotkeys')}>
            <div className="settings-section-head">
              <span className="sec-icon" aria-hidden="true"><Keyboard size={16} /></span>
              <h2 className="settings-section-title">{t(lang, 'settings.section.hotkeys')}</h2>
            </div>
            <p className="settings-section-desc">{t(lang, 'settings.hotkeysDesc')}</p>
            <div className="hotkeys-grid">
              {HOTKEYS.map((hotkey) => (
                <div className="hotkey-row" key={hotkey.labelKey}>
                  <span className="hotkey-keys">
                    {hotkey.keys.map((key, index) => (
                      <span key={key} className="hotkey-part">
                        {index > 0 && <span className="hotkey-plus" aria-hidden="true">+</span>}
                        <kbd>{key}</kbd>
                      </span>
                    ))}
                  </span>
                  <span className="hotkey-label">{t(lang, hotkey.labelKey)}</span>
                </div>
              ))}
            </div>
          </section>

          {/* ===== Для опытных пользователей ===== */}
          <section className="settings-section advanced-section" ref={reg('advanced')}>
            <details className="advanced-details" open={advancedOpen} onToggle={(e) => setAdvancedOpen(e.currentTarget.open)}>
              <summary className="settings-section-head advanced-summary">
                <span className="sec-icon" aria-hidden="true"><Wrench size={16} /></span>
                <span className="grow advanced-summary-text">
                  <span className="settings-section-title">{t(lang, 'settings.section.advanced')}</span>
                  <span className="settings-section-desc">{t(lang, 'settings.advancedHint')}</span>
                </span>
                <ChevronDown size={16} className="advanced-chevron" aria-hidden="true" />
              </summary>
              <div className="advanced-body">
                <h3 className="advanced-group-title">{t(lang, 'settings.group.engine')}</h3>
                <div className="setting-row">
                  <div className="setting-info">
                    <div className="setting-label">{t(lang, 'settings.engine')}</div>
                    <div className="setting-hint">{t(lang, 'settings.engineHint')}</div>
                  </div>
                  <div className="setting-control">
                    <div className="segmented" role="group" aria-label={t(lang, 'settings.engine')}>
                      <button type="button" className={settings.download_engine === 'builtin' ? 'active' : ''} onClick={() => onUpdate({ download_engine: 'builtin' })} aria-pressed={settings.download_engine === 'builtin'}><Download size={13} aria-hidden="true" />{t(lang, 'settings.engineBuiltin')}</button>
                      <button type="button" className={settings.download_engine === 'hyperdownload' ? 'active' : ''} disabled={!tools.hyperdownload_found} title={!tools.hyperdownload_found ? t(lang, 'settings.notFound') : undefined} onClick={() => onUpdate({ download_engine: 'hyperdownload' })} aria-pressed={settings.download_engine === 'hyperdownload'}><Plug size={13} aria-hidden="true" />{t(lang, 'settings.engineHyper')}</button>
                    </div>
                  </div>
                </div>

                <div className="setting-row">
                  <div className="setting-info">
                    <div className="setting-label">{t(lang, 'settings.maxConcurrent')}</div>
                    <div className="setting-hint">{t(lang, 'settings.maxConcurrentHint')}</div>
                  </div>
                  <div className="setting-control">
                    <div className="segmented" role="group" aria-label={t(lang, 'settings.maxConcurrent')}>
                      {[1, 2, 3, 4].map((n) => (
                        <button type="button" key={n} className={settings.max_concurrent_downloads === n ? 'active' : ''} onClick={() => onUpdate({ max_concurrent_downloads: n })} aria-pressed={settings.max_concurrent_downloads === n}>{n}</button>
                      ))}
                    </div>
                  </div>
                </div>

                <h3 className="advanced-group-title">{t(lang, 'settings.group.network')}</h3>
                <div className="setting-row">
                  <div className="setting-info">
                    <div className="setting-label">{t(lang, 'settings.scanInterval')}</div>
                    <div className="setting-hint">{t(lang, 'settings.scanIntervalHint')}</div>
                  </div>
                  <div className="setting-control">
                    <NumberInput value={settings.scan_interval_minutes} min={5} max={1440} onCommit={(v) => onUpdate({ scan_interval_minutes: v })} label={t(lang, 'settings.scanInterval')} />
                  </div>
                </div>

                <div className="setting-row">
                  <div className="setting-info">
                    <div className="setting-label">{t(lang, 'settings.ttl')}</div>
                    <div className="setting-hint">{t(lang, 'settings.ttlHint')}</div>
                  </div>
                  <div className="setting-control">
                    <NumberInput value={settings.catalog_ttl_hours} min={1} max={168} onCommit={(v) => onUpdate({ catalog_ttl_hours: v })} label={t(lang, 'settings.ttl')} />
                  </div>
                </div>

                <div className="setting-row stack">
                  <div className="setting-info">
                    <div className="setting-label">{t(lang, 'settings.serverUrl')}</div>
                    <div className="setting-hint">{t(lang, 'settings.serverUrlHint')}</div>
                  </div>
                  <div className="path-row">
                    <TextSetting
                      value={settings.server_url}
                      onDraftChange={(v) => { if (v) serverUrlDraftRef.current = v; }}
                      onCommit={(v) => { serverUrlDraftRef.current = v; setProbe(null); onUpdate({ server_url: v }); }}
                      placeholder="https://utilhelp.ru"
                      label={t(lang, 'settings.serverUrl')}
                    />
                    <button type="button" className="btn btn-secondary btn-sm" onClick={() => void runProbe()} disabled={probeBusy}>
                      {probeBusy ? <Loader2 size={14} className="spin" /> : <Globe size={14} />}{t(lang, 'settings.probe')}
                    </button>
                  </div>
                  {probe && (
                    <div className={`probe-result ${probe.ok ? 'ok' : 'err'}`} role="status">
                      {probe.ok ? <CheckCircle2 size={14} aria-hidden="true" /> : <XCircle size={14} aria-hidden="true" />}
                      <div className="grow">
                        <span>
                          {probe.ok
                            ? probe.items != null
                              ? t(lang, 'settings.probeOk', { count: probe.items })
                              : t(lang, 'settings.probeReachable')
                            : t(lang, 'settings.probeError', { error: probeError?.message ?? '' })}
                        </span>
                        {probeError?.details && (
                          <details className="error-details">
                            <summary>{t(lang, 'common.details')}</summary>
                            <span className="mono">{probeError.details}</span>
                          </details>
                        )}
                      </div>
                    </div>
                  )}
                </div>

                <div className="advanced-group-head">
                  <h3 className="advanced-group-title">{t(lang, 'settings.group.integrations')}</h3>
                  <button type="button" className="btn btn-ghost btn-xs" onClick={onDetectTools}><RefreshCw size={12} />{t(lang, 'settings.refreshTools')}</button>
                </div>
                <div className="integration-grid">
                  <div className="integration-card">
                    <div className="integration-head">
                      <span className="integration-icon" aria-hidden="true"><FolderOpen size={16} /></span>
                      <div className="grow">
                        <div className="integration-name">rustyfiles</div>
                        <div className="dim" style={{ fontSize: 12 }}>{t(lang, 'settings.rustyfiles')}</div>
                      </div>
                      <span className={`status-pill ${tools.rustyfiles_found ? 'ok' : 'miss'}`}>{tools.rustyfiles_found ? t(lang, 'settings.found') : t(lang, 'settings.notFound')}</span>
                    </div>
                    <div className="integration-desc">{t(lang, 'settings.rustyfilesHint')}</div>
                    <div className="integration-meta mono dim truncate" title={tools.rustyfiles_path || settings.rustyfiles_path}>{tools.rustyfiles_path || settings.rustyfiles_path || '—'}</div>
                    <div className="integration-actions">
                      <button type="button" className="btn btn-secondary btn-xs" onClick={() => onPickExe('rustyfiles')}><FolderOpen size={12} />{t(lang, 'settings.chooseExe')}</button>
                      {settings.rustyfiles_path && <button type="button" className="btn btn-ghost btn-xs" onClick={() => onUpdate({ rustyfiles_path: '' })}>{t(lang, 'settings.resetDefault')}</button>}
                    </div>
                  </div>

                  <div className="integration-card">
                    <div className="integration-head">
                      <span className="integration-icon" aria-hidden="true"><Download size={16} /></span>
                      <div className="grow">
                        <div className="integration-name">HyperDownload</div>
                        <div className="dim" style={{ fontSize: 12 }}>{t(lang, 'settings.hyperdownload')}</div>
                      </div>
                      <span className={`status-pill ${tools.hyperdownload_found ? 'ok' : 'miss'}`}>
                        {tools.hyperdownload_found ? `${t(lang, 'settings.found')}${tools.hyperdownload_running ? ` · ${t(lang, 'settings.running')}` : ''}` : t(lang, 'settings.notFound')}
                      </span>
                    </div>
                    <div className="integration-desc">{t(lang, 'settings.hyperdownloadHint')}</div>
                    <div className="integration-meta mono dim truncate" title={tools.hyperdownload_path || settings.hyperdownload_path}>{tools.hyperdownload_path || settings.hyperdownload_path || '—'}</div>
                    <div className="integration-actions">
                      <button type="button" className="btn btn-secondary btn-xs" onClick={() => onPickExe('hyperdownload')}><FolderOpen size={12} />{t(lang, 'settings.chooseExe')}</button>
                      {settings.hyperdownload_path && <button type="button" className="btn btn-ghost btn-xs" onClick={() => onUpdate({ hyperdownload_path: '' })}>{t(lang, 'settings.resetDefault')}</button>}
                    </div>
                  </div>

                  <div className="integration-card">
                    <div className="integration-head">
                      <span className="integration-icon" aria-hidden="true"><Archive size={16} /></span>
                      <div className="grow">
                        <div className="integration-name">rarchive</div>
                        <div className="dim" style={{ fontSize: 12 }}>ZIP · 7z · RAR</div>
                      </div>
                      <span className={`status-pill ${tools.rarchive_bundled ? 'ok' : 'miss'}`}>{tools.rarchive_bundled ? t(lang, 'settings.bundled') : t(lang, 'settings.notFound')}</span>
                    </div>
                    <div className="integration-desc">{t(lang, 'settings.rarchiveHint')}</div>
                    <div className="integration-meta dim">{t(lang, 'settings.rarchiveMeta')}</div>
                    <div className="integration-actions">
                      <span className="integration-note">{t(lang, 'settings.rarchiveNote')}</span>
                    </div>
                  </div>

                  <div className="integration-card">
                    <div className="integration-head">
                      <span className="integration-icon" aria-hidden="true"><Wrench size={16} /></span>
                      <div className="grow">
                        <div className="integration-name">{t(lang, 'settings.externalTool')}</div>
                        <div className="dim" style={{ fontSize: 12 }}>utilhelp.exe</div>
                      </div>
                      <span className={`status-pill ${tools.external_tool_registered ? 'ok' : 'miss'}`}>{tools.external_tool_registered ? t(lang, 'settings.registered') : t(lang, 'settings.notRegistered')}</span>
                    </div>
                    <div className="integration-desc">{t(lang, 'settings.externalToolHint')}</div>
                    <div className="integration-meta dim">{t(lang, 'settings.externalToolMeta')}</div>
                    <div className="integration-actions">
                      {tools.external_tool_registered ? (
                        <button type="button" className="btn btn-secondary btn-xs" onClick={onUnregisterTool}><XCircle size={12} />{t(lang, 'settings.unregisterTool')}</button>
                      ) : (
                        <button type="button" className="btn btn-primary btn-xs" onClick={onRegisterTool}><CheckCircle2 size={12} />{t(lang, 'settings.registerTool')}</button>
                      )}
                    </div>
                  </div>
                </div>

                <div className="setting-row stack" style={{ marginTop: 12 }}>
                  <div className="setting-info">
                    <div className="setting-label">{t(lang, 'settings.quickCommand')}</div>
                    <div className="setting-hint">{t(lang, 'settings.quickCommandHint')}</div>
                  </div>
                  <div className="code-block">{quickCommand || '{ }'}</div>
                  <div className="row" style={{ flexWrap: 'wrap' }}>
                    <button type="button" className="btn btn-secondary btn-sm" onClick={() => onCopy(quickCommand, 'Quick Command')}><Copy size={14} />{t(lang, 'settings.copyQuickCommand')}</button>
                    <span className="dim" style={{ fontSize: 12 }}>utilhelp .</span>
                  </div>
                </div>
              </div>
            </details>
          </section>

          {/* ===== О программе ===== */}
          <section className="settings-section" ref={reg('about')}>
            <div className="settings-section-head">
              <span className="sec-icon" aria-hidden="true"><Info size={16} /></span>
              <h2 className="settings-section-title">{t(lang, 'settings.section.about')}</h2>
            </div>
            <div className="about-card" style={{ marginTop: 10 }}>
              <span className="about-logo-plain"><BrandMark size={56} /></span>
              <div className="grow">
                <div className="about-name">UTILHELP <span className="dim" style={{ fontWeight: 500, fontSize: 13 }}>v{appVersion}</span></div>
                <div className="about-text">{t(lang, 'settings.aboutText')}</div>
              </div>
            </div>

            <div className="kv">
              <div className="kv-row"><span className="kv-key">{t(lang, 'settings.license')}</span><span className="kv-val"><span className="badge badge-muted"><ShieldCheck size={11} aria-hidden="true" />MIT</span></span></div>
              <div className="kv-row"><span className="kv-key">{t(lang, 'settings.dataDir')}</span><span className="kv-val mono">{paths.data_dir}</span></div>
              <div className="kv-row"><span className="kv-key">{t(lang, 'settings.logFile')}</span><span className="kv-val mono">{paths.log_file}</span></div>
              <div className="kv-row"><span className="kv-key">{t(lang, 'settings.catalogLocal')}</span><span className="kv-val mono">{paths.catalog_local}</span></div>
            </div>

            <div className="row" style={{ flexWrap: 'wrap', marginTop: 11 }}>
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => onOpenPath(paths.data_dir)}><Database size={14} />{t(lang, 'settings.openDataFolder')}</button>
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => onOpenPath(paths.log_file)}><FileText size={14} />{t(lang, 'settings.logFile')}</button>
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => onOpenUrl('https://github.com/al1ster13/UTILHELP')}><Globe size={14} />{t(lang, 'settings.github')}</button>
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => onOpenUrl('https://t.me/UTILHELP')}><Send size={14} />{t(lang, 'settings.telegram')}</button>
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => onCopy('utilhelp@yandex.com', 'Email')}><Mail size={14} />utilhelp@yandex.com</button>
            </div>
            <div className="footer-note" style={{ marginTop: 12 }}>{t(lang, 'settings.footer')}</div>
          </section>
        </div>
      </div>
    </div>
  );
}
