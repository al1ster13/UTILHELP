import { useEffect, useRef, useState } from 'react';
import {
  Database,
  FileText,
  FolderDown,
  FolderOpen,
  Globe,
  Info,
  Keyboard,
  Languages,
  Mail,
  Palette,
  RefreshCw,
  ScanSearch,
  Send,
  ShieldCheck,
  Wrench,
} from 'lucide-react';
import { api } from '../lib/api';
import { formatDate } from '../lib/format';
import { t } from '../lib/i18n';
import type { AppSettings, AppUpdateInfo, CatalogMeta, Lang, PathsInfo, SettingsSection, ToolsStatus } from '../lib/types';
import { BrandMark } from '../components/BrandIcon';
import { TextSetting, Toggle } from '../components/settings/controls';
import { InterfaceSectionContent } from '../components/settings/InterfaceSection';
import { UpdatesSectionContent } from '../components/settings/UpdatesSection';
import { AdvancedSectionContent } from '../components/settings/AdvancedSection';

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
  const scrollTimerRef = useRef<number | null>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const sectionRefs = useRef<Record<string, HTMLElement | null>>({});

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

  const reg = (id: SettingsSection) => (el: HTMLElement | null) => { sectionRefs.current[id] = el; };
  const catalogMetaTime = catalogMeta.generated_at ?? catalogMeta.fetched_at ?? null;
  const catalogMetaTimeLabel = catalogMetaTime
    ? catalogMeta.generated_at
      ? t(lang, 'meta.generatedAt', { time: formatDate(catalogMetaTime, lang) })
      : t(lang, 'meta.fetchedAt', { time: formatDate(catalogMetaTime, lang) })
    : '';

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
            <InterfaceSectionContent lang={lang} settings={settings} onUpdate={onUpdate} />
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
            <UpdatesSectionContent
              lang={lang}
              settings={settings}
              appVersion={appVersion}
              appUpdate={appUpdate}
              updateBusy={updateBusy}
              updateProgress={updateProgress}
              updatePath={updatePath}
              checkingUpdate={checkingUpdate}
              onUpdate={onUpdate}
              onCheckUpdate={onCheckUpdate}
              onShowUpdate={onShowUpdate}
              onDownloadUpdate={onDownloadUpdate}
              onInstallUpdate={onInstallUpdate}
            />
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
            <AdvancedSectionContent
              lang={lang}
              settings={settings}
              tools={tools}
              appVersion={appVersion}
              advancedOpen={advancedOpen}
              setAdvancedOpen={setAdvancedOpen}
              onUpdate={onUpdate}
              onPickExe={onPickExe}
              onDetectTools={onDetectTools}
              onRegisterTool={onRegisterTool}
              onUnregisterTool={onUnregisterTool}
              onCopy={onCopy}
            />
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
