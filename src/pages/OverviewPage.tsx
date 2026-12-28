import { memo, useMemo } from 'react';
import {
  ArrowUpCircle,
  CheckCircle2,
  CircuitBoard,
  Cpu,
  Download,
  ExternalLink,
  FolderDown,
  HardDrive,
  MonitorCog,
  Newspaper,
  Package,
  Pause,
  Play,
  RefreshCw,
  ScanSearch,
  Settings2,
  Sparkles,
  TriangleAlert,
} from 'lucide-react';
import { formatBytes, formatDate, formatNewsDate, timeAgo, versionLabel } from '../lib/format';
import { actionableCatalogDriverUpdates, actionableWuaItems } from '../lib/driverUpdater';
import { humanizeError } from '../lib/errors';
import { localized, t } from '../lib/i18n';
import { manualDownloadUrl } from '../lib/manualDownload';
import type { AppUpdateInfo, CatalogMeta, DriverUpdaterState, HardwareInfo, ItemView, Lang, LibraryListing, NewsFeed, PageId, ScanReport, SettingsSection, ToolsStatus } from '../lib/types';
import { BrandIcon } from '../components/BrandIcon';

interface OverviewProps {
  lang: Lang;
  appVersion: string;
  scan: ScanReport;
  hardware: HardwareInfo;
  programs: ItemView[];
  drivers: ItemView[];
  driverUpdater: DriverUpdaterState;
  library: LibraryListing;
  news: NewsFeed;
  tools: ToolsStatus;
  appUpdate: AppUpdateInfo | null;
  catalogMeta: CatalogMeta;
  busyIds: Set<string>;
  pausedIds: Set<string>;
  pausableIds: Set<string>;
  scanning: boolean;
  refreshing: boolean;
  onScan: () => void;
  onOpenDownloads: () => void;
  onRefreshCatalog: () => void;
  onNavigate: (page: PageId, settingsSection?: SettingsSection) => void;
  onOpenItem: (item: ItemView) => void;
  onUpdateItem: (item: ItemView) => void;
  onPauseItem: (item: ItemView) => void;
  onResumeItem: (item: ItemView) => void;
  onOpenNews: (id: string) => void;
  onShowAllUpdates: () => void;
  onOpenDriverUpdater: () => void;
  onShowUpdate: () => void;
}

export const OverviewPage = memo(function OverviewPage({
  lang,
  appVersion,
  scan,
  hardware,
  programs,
  drivers,
  driverUpdater,
  library,
  news,
  tools,
  appUpdate,
  catalogMeta,
  busyIds,
  pausedIds,
  pausableIds,
  scanning,
  refreshing,
  onScan,
  onOpenDownloads,
  onRefreshCatalog,
  onNavigate,
  onOpenItem,
  onUpdateItem,
  onPauseItem,
  onResumeItem,
  onOpenNews,
  onShowAllUpdates,
  onOpenDriverUpdater,
  onShowUpdate,
}: OverviewProps) {
  const installedPrograms = useMemo(() => programs.filter((p) => p.installed.installed).length, [programs]);
  const installedDrivers = useMemo(() => drivers.filter((d) => d.installed.installed).length, [drivers]);
  // Общий с бейджем и центром драйверов набор каталожных обновлений: без ручных загрузок AMD и уже установленных.
  const driverUpdates = useMemo(
    () => actionableCatalogDriverUpdates(drivers, driverUpdater),
    [drivers, driverUpdater],
  );
  const programUpdates = useMemo(() => programs.filter((p) => p.update_available), [programs]);
  const wuaUpdates = useMemo(() => actionableWuaItems(driverUpdater), [driverUpdater]);
  const displayRows = useMemo(
    () => [
      ...[...programUpdates, ...driverUpdates].map((item) => ({ key: `catalog:${item.id}`, kind: 'catalog' as const, item })),
      ...wuaUpdates.map((item) => ({ key: item.id, kind: 'wua' as const, item })),
    ],
    [programUpdates, driverUpdates, wuaUpdates],
  );
  const totalUpdates = displayRows.length;
  const recommendedItems = useMemo(
    () => [...drivers.filter((d) => d.recommended), ...programs.filter((p) => p.featured && !p.installed.installed)].slice(0, 4),
    [drivers, programs],
  );
  const scanned = !!scan.scanned_at || !!driverUpdater.report.scanned_at;
  // Имя пользователя Windows (USERNAME), а не ник из имени компьютера.
  const name = hardware.user_name.trim() || (lang === 'en' ? 'there' : 'друг');
  const ramUsed = hardware.memory.total_mb - hardware.memory.available_mb;
  const ramPercent = hardware.memory.total_mb > 0 ? Math.round((ramUsed / hardware.memory.total_mb) * 100) : 0;
  const catalogMetaTime = catalogMeta.generated_at ?? catalogMeta.fetched_at ?? null;
  const catalogMetaTimeLabel = catalogMetaTime
    ? catalogMeta.generated_at
      ? t(lang, 'meta.generatedAt', { time: formatDate(catalogMetaTime, lang) })
      : t(lang, 'meta.fetchedAt', { time: formatDate(catalogMetaTime, lang) })
    : '';
  const catalogError = catalogMeta.error ? humanizeError(lang, catalogMeta.error) : null;
  const showQuickStart = scanned && installedPrograms === 0 && programs.length > 0;

  return (
    <div className="page">
      <section className="hero">
        <div className="hero-content">
          <div className="hero-eyebrow"><Sparkles size={13} aria-hidden="true" />UTILHELP {appVersion} · Auto-Discovery</div>
          <h1 className="hero-title">{t(lang, 'overview.hello', { name: name || (lang === 'en' ? 'there' : 'друг') })}</h1>
          <p className="hero-sub">{t(lang, 'overview.subtitle')}</p>
          <div className="hero-eyebrow" style={{ marginTop: 10, opacity: 0.9 }}>
            {t(lang, 'meta.source')}: {t(lang, `meta.source.${catalogMeta.source}`)}
            {catalogMetaTimeLabel ? ` · ${catalogMetaTimeLabel}` : ''}
          </div>
          {catalogError && (
            <div className="overview-error" role="status" title={catalogError.details}>
              <TriangleAlert size={13} aria-hidden="true" />
              <span className="grow">{catalogError.message}</span>
              <button type="button" className="btn btn-ghost btn-xs" onClick={onRefreshCatalog} disabled={refreshing}>{t(lang, 'common.retry')}</button>
            </div>
          )}
          <div className="hero-actions">
            <button type="button" className="btn btn-primary" onClick={onScan} disabled={scanning}>
              {scanning ? <RefreshCw size={15} className="spin" /> : <ScanSearch size={15} />}
              {t(lang, 'overview.heroScan')}
            </button>
            <button type="button" className="btn btn-secondary" onClick={onOpenDownloads}>
              <FolderDown size={15} />{t(lang, 'overview.heroOpenDownloads')}
            </button>
            <button type="button" className="btn btn-ghost" onClick={() => onNavigate('settings', 'advanced')} style={{ color: 'var(--text-2)' }}>
              <Settings2 size={15} />{t(lang, 'overview.quickIntegration')}
            </button>
          </div>
        </div>
        <div className="hero-art" aria-hidden="true">
          <span className="hero-ring r1" />
          <span className="hero-ring r2" />
          <span className="hero-dot" style={{ top: 18, right: 38 }} />
          <span className="hero-dot" style={{ bottom: 24, left: 30, opacity: 0.6 }} />
          <span className="hero-core"><Package size={28} /></span>
        </div>
      </section>

      {showQuickStart && (
        <div className="card quickstart-banner">
          <Sparkles size={18} style={{ color: 'var(--info)', flex: '0 0 auto' }} aria-hidden="true" />
          <div className="grow">
            <div style={{ fontWeight: 650, fontSize: 14 }}>{t(lang, 'overview.quickStartTitle')}</div>
            <div className="dim" style={{ fontSize: 13 }}>{t(lang, 'overview.quickStartText')}</div>
          </div>
          <div className="quickstart-actions">
            <button type="button" className="btn btn-secondary btn-sm" onClick={() => onNavigate('programs')}>{t(lang, 'overview.quickStartAction')}</button>
            <button type="button" className="btn btn-secondary btn-sm" onClick={onOpenDownloads}>
              <FolderDown size={14} />{t(lang, 'overview.openDownloadsFolder')}
            </button>
          </div>
        </div>
      )}

      {appUpdate?.available && (
        <div className="card quickstart-banner" style={{ borderColor: 'var(--accent-border)', background: 'var(--accent-soft)' }}>
          <ArrowUpCircle size={18} style={{ color: 'var(--accent)' }} aria-hidden="true" />
          <div className="grow">
            <div style={{ fontWeight: 650, fontSize: 14 }}>{t(lang, 'settings.updateAvailable', { version: appUpdate.latest_version })}</div>
            <div className="dim" style={{ fontSize: 12 }}>{appUpdate.release_name}</div>
          </div>
          <button type="button" className="btn btn-secondary btn-sm" onClick={onShowUpdate}><Download size={13} />{t(lang, 'common.update')}</button>
        </div>
      )}

      <div className="stats-grid">
        <div className="card stat-card">
          <span className="stat-icon neutral" aria-hidden="true"><Package size={19} /></span>
          <div>
            <div className="stat-value">{scanned ? installedPrograms : '—'}</div>
            <div className="stat-label">{t(lang, 'overview.statPrograms')}</div>
            <div className="stat-sub">{scanned ? t(lang, 'overview.ofCatalog', { count: programs.length }) : t(lang, 'overview.noScan')}</div>
          </div>
        </div>
        <div className="card stat-card">
          <span className="stat-icon green" aria-hidden="true"><CircuitBoard size={19} /></span>
          <div>
            <div className="stat-value">{scanned ? installedDrivers : '—'}</div>
            <div className="stat-label">{t(lang, 'overview.statDrivers')}</div>
            <div className="stat-sub">{scanned ? t(lang, 'overview.ofCatalog', { count: drivers.length }) : t(lang, 'overview.noScan')}</div>
          </div>
        </div>
        <div className="card stat-card">
          <span className="stat-icon blue" aria-hidden="true"><FolderDown size={19} /></span>
          <div>
            <div className="stat-value">{library.stats.files}</div>
            <div className="stat-label">{t(lang, 'overview.statLibrary')}</div>
            <div className="stat-sub">{t(lang, 'overview.librarySize', { size: formatBytes(library.stats.total_bytes, 1, lang) })}</div>
          </div>
        </div>
        <div className="card stat-card">
          <span className="stat-icon yellow" aria-hidden="true"><ArrowUpCircle size={19} /></span>
          <div>
            <div className="stat-value">{scanned ? totalUpdates : '—'}</div>
            <div className="stat-label">{t(lang, 'overview.statUpdates')}</div>
            <div className="stat-sub">{scan.scanned_at ? t(lang, 'overview.lastScan', { time: timeAgo(scan.scanned_at, lang) }) : t(lang, 'overview.noScan')}</div>
          </div>
        </div>
      </div>

      <div className="two-col">
        <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <section className="card panel">
            <div className="panel-head">
              <div className="panel-title"><ArrowUpCircle size={17} aria-hidden="true" />{t(lang, 'overview.updatesTitle')}</div>
              <div className="panel-head-actions">
                {totalUpdates > 0 && <span className="badge badge-update">{totalUpdates}</span>}
                {totalUpdates > 5 && (
                  <button type="button" className="btn btn-ghost btn-xs" onClick={onShowAllUpdates}>{t(lang, 'overview.allUpdates')}</button>
                )}
              </div>
            </div>
            {!scanned ? (
              <div className="up-to-date neutral">
                <ScanSearch size={22} aria-hidden="true" />
                <div className="grow">
                  <div className="up-to-date-title">{t(lang, 'overview.updatesNoScan')}</div>
                  <div className="up-to-date-text">{t(lang, 'overview.updatesNoScanHint')}</div>
                </div>
              </div>
            ) : totalUpdates === 0 ? (
              <div className="up-to-date">
                <CheckCircle2 size={22} aria-hidden="true" />
                <div>
                  <div className="up-to-date-title">{t(lang, 'overview.updatesEmpty')}</div>
                  <div className="up-to-date-text">{t(lang, 'overview.updatesEmptyHint')}</div>
                </div>
              </div>
            ) : (
              <div className="updates-list">
                {displayRows.slice(0, 5).map((row) => {                  if (row.kind === 'wua') {
                    const item = row.item;
                    const versionText = item.installed_version
                      ? `${versionLabel(item.installed_version)} → ${versionLabel(item.version) || '—'}`
                      : item.version
                        ? t(lang, 'drivers.availableVersion', { version: versionLabel(item.version) })
                        : '';
                    return (
                      <div key={row.key} className="update-row">
                        <span className="file-icon installer" aria-hidden="true"><CircuitBoard size={16} /></span>
                        <div className="grow">
                          <div className="name truncate" title={item.name}>{item.name}</div>
                          <div className="versions truncate">
                            {item.installed_version
                              ? `${t(lang, 'drivers.kindOutdated')}${versionText ? ' · ' : ''}`
                              : ''}
                            {versionText || t(lang, 'drivers.sourceWindowsUpdate')}
                          </div>
                        </div>
                        <span className="badge badge-update" title={t(lang, 'drivers.wuUpdateBadge')}>
                          {t(lang, 'drivers.wuBadge')}
                        </span>
                        <button type="button" className="btn btn-secondary btn-xs" onClick={onOpenDriverUpdater}>
                          <ExternalLink size={12} />{t(lang, 'drivers.openCenter')}
                        </button>
                      </div>
                    );
                  }
                  const item = row.item;
                  const itemBusy = busyIds.has(item.id);
                  const paused = pausedIds.has(item.id);
                  const canPause = pausableIds.has(item.id);
                  const manual = !!manualDownloadUrl(item);
                  return (
                    <div key={row.key} className="update-row">
                      <BrandIcon icon={item.icon} name={localized(item.name, lang)} size={34} />
                      <div className="grow">
                        <div className="name truncate">{localized(item.name, lang)}</div>
                        <div className="versions">
                          {versionLabel(item.installed.version) || '—'} → <b>{versionLabel(item.resolved?.version) || '—'}</b>
                          {paused ? ` · ${t(lang, 'downloads.paused')}` : ''}
                        </div>
                      </div>
                      <button type="button" className="btn btn-secondary btn-xs" onClick={() => onOpenItem(item)}>{t(lang, 'catalog.details')}</button>
                      <button
                        type="button"
                        className="btn btn-secondary btn-xs"
                        disabled={!manual && itemBusy && !canPause}
                        onClick={() => (manual ? onUpdateItem(item) : canPause ? onPauseItem(item) : paused ? onResumeItem(item) : onUpdateItem(item))}
                      >
                        {manual ? <ExternalLink size={12} /> : canPause ? <Pause size={12} /> : itemBusy ? <RefreshCw size={12} className="spin" /> : paused ? <Play size={12} /> : <Download size={12} />}
                        {manual ? t(lang, 'catalog.openVendorPage') : canPause ? t(lang, 'downloads.pause') : paused ? t(lang, 'downloads.resume') : t(lang, 'common.update')}
                      </button>
                    </div>
                  );
                })}
              </div>
            )}
          </section>

          <section className="card panel">
            <div className="panel-head">
              <div className="panel-title"><MonitorCog size={17} aria-hidden="true" />{t(lang, 'overview.hardwareTitle')}</div>
              <button type="button" className="btn btn-ghost btn-xs" onClick={onScan} disabled={scanning}>
                <RefreshCw size={12} className={scanning ? 'spin' : ''} />{t(lang, 'overview.refreshHardware')}
              </button>
            </div>
            {!scanned ? (
              <div className="up-to-date neutral">
                <ScanSearch size={22} aria-hidden="true" />
                <div className="grow">
                  <div className="up-to-date-title">{t(lang, 'overview.hwNoScan')}</div>
                  <div className="up-to-date-text">{t(lang, 'overview.hwNoScanHint')}</div>
                </div>
              </div>
            ) : (
              <div className="hw-block">
                <div className="hw-row">
                  <span className="hw-label">{t(lang, 'overview.os')}</span>
                  <span className="hw-value">{hardware.os.name} {hardware.os.display_version || ''} <small>· build {hardware.os.build || '—'} · {hardware.os.arch}</small></span>
                </div>
                <div className="hw-row">
                  <span className="hw-label">{t(lang, 'overview.cpu')}</span>
                  <span className="hw-value">{hardware.cpu.name || '—'} <small>· {t(lang, 'overview.threads', { count: hardware.cpu.threads })} · {hardware.cpu.vendor}</small></span>
                </div>
                <div className="hw-row">
                  <span className="hw-label">{t(lang, 'overview.gpu')}</span>
                  <span className="hw-value">
                    {hardware.gpus.length > 0 ? hardware.gpus.map((g, i) => (
                      <span key={i}>{i > 0 ? ' · ' : ''}{g.name}{g.memory_mb ? ` (${formatBytes(g.memory_mb * 1024 * 1024, 0, lang)})` : ''}</span>
                    )) : '—'}
                  </span>
                </div>
                <div className="hw-row">
                  <span className="hw-label">{t(lang, 'overview.ram')}</span>
                  <span className="hw-value" style={{ flex: 1 }}>
                    {formatBytes(hardware.memory.total_mb * 1024 * 1024, 1, lang)} <small>· {t(lang, 'overview.ramUsed', { percent: ramPercent })}</small>
                    <div className="disk-bar"><i style={{ width: `${ramPercent}%` }} /></div>
                  </span>
                </div>
                {hardware.disks.map((disk) => {
                  const used = disk.total_bytes - disk.free_bytes;
                  const pct = disk.total_bytes > 0 ? (used / disk.total_bytes) * 100 : 0;
                  return (
                    <div key={disk.mount} className="disk-row">
                      <span className="row" style={{ gap: 5, fontWeight: 650 }}><HardDrive size={13} aria-hidden="true" />{disk.mount}</span>
                      <div className="disk-info">
                        <div className="disk-bar"><i style={{ width: `${pct}%` }} /></div>
                        <div className="dim" style={{ fontSize: 12, marginTop: 3 }}>{disk.label || t(lang, 'overview.disks')}</div>
                      </div>
                      <span className="dim" style={{ fontSize: 12 }}>{formatBytes(disk.free_bytes, 1, lang)} / {formatBytes(disk.total_bytes, 1, lang)}</span>
                    </div>
                  );
                })}
              </div>
            )}
          </section>

          {news.items.length > 0 && (
            <section className="card panel">
              <div className="panel-head">
                <div className="panel-title"><Newspaper size={17} aria-hidden="true" />{t(lang, 'overview.newsTitle')}</div>
                <button type="button" className="btn btn-ghost btn-xs" onClick={() => onNavigate('news')}>{t(lang, 'overview.allNews')}<ExternalLink size={12} /></button>
              </div>
              <div className="news-mini">
                {news.items.slice(0, 3).map((n) => (
                  <button type="button" key={n.id} className="news-mini-item" onClick={() => onOpenNews(n.id)}>
                    <span className="news-mini-date">{formatNewsDate(n, lang)}</span>
                    <span className="news-mini-title truncate">{localized(n.title, lang)}</span>
                    <ExternalLink size={13} style={{ color: 'var(--text-3)' }} aria-hidden="true" />
                  </button>
                ))}
              </div>
            </section>
          )}
        </div>

        <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <section className="card panel">
            <div className="panel-head">
              <div className="panel-title"><Sparkles size={17} aria-hidden="true" />{t(lang, 'overview.quickTitle')}</div>
            </div>
            <div className="quick-grid">
              <button type="button" className="quick-card" onClick={onOpenDownloads}>
                <span className="quick-icon" aria-hidden="true"><FolderDown size={15} /></span>
                <span><span className="quick-title">{t(lang, 'overview.quickRusty')}</span><span className="quick-desc" style={{ display: 'block' }}>{t(lang, 'overview.quickRustyDesc')}</span></span>
              </button>
              <button type="button" className="quick-card" onClick={onRefreshCatalog} disabled={refreshing}>
                <span className="quick-icon" aria-hidden="true">{refreshing ? <RefreshCw size={15} className="spin" /> : <ArrowUpCircle size={15} />}</span>
                <span><span className="quick-title">{t(lang, 'overview.quickCatalog')}</span><span className="quick-desc" style={{ display: 'block' }}>{t(lang, 'overview.quickCatalogDesc')}</span></span>
              </button>
              <button type="button" className="quick-card" onClick={() => onNavigate('settings', 'advanced')}>
                <span className="quick-icon" aria-hidden="true"><Download size={15} /></span>
                <span><span className="quick-title">{t(lang, 'overview.quickHyper')}</span><span className="quick-desc" style={{ display: 'block' }}>{tools.hyperdownload_found ? (tools.hyperdownload_running ? t(lang, 'settings.running') : t(lang, 'settings.found')) : t(lang, 'settings.notFound')}</span></span>
              </button>
              <button type="button" className="quick-card" onClick={() => onNavigate('settings', 'advanced')}>
                <span className="quick-icon" aria-hidden="true"><Settings2 size={15} /></span>
                <span><span className="quick-title">{t(lang, 'overview.quickIntegration')}</span><span className="quick-desc" style={{ display: 'block' }}>rustyfiles · rarchive · HyperDownload</span></span>
              </button>
            </div>
          </section>

          {recommendedItems.length > 0 && (
            <section className="card panel">
              <div className="panel-head">
                <div className="panel-title"><Cpu size={17} aria-hidden="true" />{t(lang, 'overview.recommended')}</div>
              </div>
              <p className="panel-hint">{t(lang, 'overview.recommendedHint')}</p>
              <div className="updates-list">
                {recommendedItems.map((item) => (
                  <button type="button" key={item.id} className="update-row" style={{ textAlign: 'left', width: '100%' }} onClick={() => onOpenItem(item)}>
                    <BrandIcon icon={item.icon} name={localized(item.name, lang)} size={32} />
                    <div className="grow">
                      <div className="name truncate">{localized(item.name, lang)}</div>
                      <div className="versions truncate">
                        {item.recommended ? t(lang, 'catalog.recommended') : item.featured ? t(lang, 'catalog.featured') : (item.publisher || '')}
                      </div>
                    </div>
                    {item.installed.installed ? <CheckCircle2 size={15} style={{ color: 'var(--success)' }} /> : <span className="badge badge-muted">{versionLabel(item.resolved?.version) || '—'}</span>}
                  </button>
                ))}
              </div>
            </section>
          )}
        </div>
      </div>
      <div className="footer-note" style={{ marginTop: 14 }}>{t(lang, 'settings.footer')}</div>
    </div>
  );
});
