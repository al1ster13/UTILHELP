import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Loader2, X } from 'lucide-react';
import { api, errorText, onAppEvent } from './lib/api';
import { downloadsStore, useDownloadSummary } from './lib/downloadsStore';
import { actionableDriverUpdateCount, isScanStale } from './lib/driverUpdater';
import { humanizeError } from './lib/errors';
import { localizeBackendToast } from './lib/backendI18n';
import { t } from './lib/i18n';
import type {
  AppEvent,
  ItemView,
  Lang,
  LibraryListing,
  NewsFeed,
  PageId,
  PathsInfo,
  SettingsSection,
  ViewMode,
} from './lib/types';
import {
  EMPTY_LIBRARY,
  EMPTY_NEWS,
  EMPTY_PATHS,
} from './lib/appDefaults';
import { useToasts } from './hooks/useToasts';
import { useSettingsSync } from './hooks/useSettingsSync';
import { useAppUpdateFlow } from './hooks/useAppUpdateFlow';
import { useDriverUpdaterFlow } from './hooks/useDriverUpdaterFlow';
import { useCatalogActions } from './hooks/useCatalogActions';
import { useDownloadActions } from './hooks/useDownloadActions';
import { useLibraryActions } from './hooks/useLibraryActions';
import { useCliBridge } from './hooks/useCliBridge';
import { useSystemScan } from './hooks/useSystemScan';
import { useBootstrap } from './hooks/useBootstrap';
import { useThemeEffect } from './hooks/useThemeEffect';
import { useGlobalHotkeys } from './hooks/useGlobalHotkeys';
import { TitleBar } from './components/TitleBar';
import { Sidebar } from './components/Sidebar';
import { DownloadTray } from './components/DownloadTray';
import { Toasts } from './components/Toasts';
import { DetailDrawer } from './components/DetailDrawer';
import { ConfirmModal, UpdateModal } from './components/Modals';
import { BrandMark } from './components/BrandIcon';
import type { CatalogActions } from './components/CatalogCard';
import { OverviewPage } from './pages/OverviewPage';
import { CatalogPage } from './pages/CatalogPage';
import { DriverUpdaterPage } from './pages/DriverUpdaterPage';
import { DriversSubtabs } from './components/DriversSubtabs';
import { LibraryPage } from './pages/LibraryPage';
import { NewsPage } from './pages/NewsPage';
import { SettingsPage } from './pages/SettingsPage';

export default function App() {
  const [booted, setBooted] = useState(false);
  const [fatal, setFatal] = useState<string | null>(null);
  const [programs, setPrograms] = useState<ItemView[]>([]);
  const [drivers, setDrivers] = useState<ItemView[]>([]);
  const [library, setLibrary] = useState<LibraryListing>(EMPTY_LIBRARY);
  const [libraryOverride, setLibraryOverride] = useState<string | null>(null);
  const [news, setNews] = useState<NewsFeed>(EMPTY_NEWS);
  const [appVersion, setAppVersion] = useState('2.1.0');
  const [paths, setPaths] = useState<PathsInfo>(EMPTY_PATHS);
  const [settingsTarget, setSettingsTarget] = useState<{ section: SettingsSection; nonce: number }>({
    section: 'interface',
    nonce: 0,
  });
  const [newsTargetId, setNewsTargetId] = useState<string | null>(null);
  const [catalogPreset, setCatalogPreset] = useState<{ kind: 'program' | 'driver'; status: 'update'; nonce: number } | null>(null);
  const [driverView, setDriverView] = useState<'updater' | 'catalog'>('updater');
  const [page, setPage] = useState<PageId>('overview');
  const [drawerId, setDrawerId] = useState<{ kind: 'program' | 'driver'; id: string } | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [newsRefreshing, setNewsRefreshing] = useState(false);

  const eventRef = useRef<(event: AppEvent) => void>(() => {});
  const newsSeq = useRef(0);
  const bootedRef = useRef(false);
  const pushErrorRef = useRef<(l: Lang, err: unknown) => void>(() => {});
  const handleDownloadRef = useRef<(item: ItemView) => Promise<void>>(async () => {});
  // Сводка загрузок меняется только при смене состояния/состава, а не на каждом прогрессе.
  const { activeCount: activeDownloads, itemStates } = useDownloadSummary();

  const {
    settings,
    setSettings,
    settingsRef,
    settingsQueue,
    settingsSeq,
    confirmedAutostartRef,
    updateSettings,
  } = useSettingsSync(pushErrorRef);

  const { toasts, pushToast, pushError, dismissToast } = useToasts(settingsRef);
  pushErrorRef.current = (l, err) => pushError(l, err);

  const {
    scan,
    setScan,
    tools,
    setTools,
    scanning,
    scanSystem,
    scanSystemRef,
    handleScanEvent,
  } = useSystemScan({
    settingsRef,
    onReloadBootstrap: () => { void reloadBootstrap(); },
    pushToast,
    pushError,
  });

  const {
    appUpdate,
    setAppUpdate,
    checkingUpdate,
    updateBusy,
    updateProgress,
    updatePath,
    updateModalOpen,
    setUpdateModalOpen,
    selfUpdateRef,
    handleAppUpdateEvent,
    checkUpdate,
    downloadUpdate,
    installUpdate,
  } = useAppUpdateFlow({ settingsRef, pushToast, pushError });

  const {
    hyperHandoff,
    setHyperHandoff,
    trayOpen,
    setTrayOpen,
    pauseJob,
    resumeJob,
    cancelJob,
    pauseItem,
    resumeItem,
    openJob,
    revealJob,
    retryJob,
    followHyper,
    handleDownloadEvent,
  } = useDownloadActions({
    lang: settings?.language ?? 'ru',
    programs,
    drivers,
    settingsRef,
    onDownloadItem: (item) => handleDownloadRef.current(item),
    pushToast,
    pushError,
  });

  const {
    catalogProgress,
    setCatalogProgress,
    catalogMeta,
    setCatalogMeta,
    catalogCategories,
    setCatalogCategories,
    catalogTags,
    setCatalogTags,
    startingIds,
    favoritesSeq,
    refreshCatalog,
    toggleFavorite,
    handleDownload,
    handleResolve,
    handleOpenInstallDir,
    sendToHyper,
    openUrl,
    openPath,
    copyText,
    handleCatalogEvent,
  } = useCatalogActions({
    programs,
    drivers,
    setPrograms,
    setDrivers,
    refreshing,
    setRefreshing,
    settingsRef,
    setSettings,
    settingsQueue,
    onReloadBootstrap: (...args) => reloadBootstrap(...args),
    pushToast,
    pushError,
    setDrawerId,
    setTrayOpen,
    setHyperHandoff,
  });
  handleDownloadRef.current = handleDownload;

  const {
    extracting,
    confirm,
    setConfirm,
    refreshLibrary,
    openLibraryFolder,
    runLibraryFile,
    revealLibraryFile,
    extractLibraryFile,
    resetLibraryDir,
    confirmModal,
  } = useLibraryActions({
    lang: settings?.language ?? 'ru',
    library,
    libraryOverride,
    setLibrary,
    setLibraryOverride,
    settingsRef,
    pushToast,
    pushError,
  });

  const {
    driverUpdater,
    setDriverUpdater,
    driverScanStage,
    driverScanError,
    driverUpdaterRef,
    driverStateSeq,
    driverJobWasRunning,
    driverAutoScanRequested,
    scanDriverUpdatesRef,
    scanDriverUpdates,
    startDriverUpdate,
    handleDriverEvent,
  } = useDriverUpdaterFlow({
    settingsRef,
    onReloadBootstrap: () => { void reloadBootstrap(); },
    pushToast,
    pushError,
  });

  const lang: Lang = settings?.language ?? 'ru';
  // Язык экранов загрузки и фатальной ошибки до применения настроек — по локали системы.
  const bootLang: Lang = settings?.language ?? (typeof navigator !== 'undefined' && navigator.language.toLowerCase().startsWith('ru') ? 'ru' : 'en');

  const { applyBootstrap, reloadBootstrap } = useBootstrap({
    settingsRef,
    setSettings,
    settingsQueue,
    settingsSeq,
    confirmedAutostartRef,
    favoritesSeq,
    newsSeq,
    driverUpdaterRef,
    driverStateSeq,
    driverJobWasRunning,
    setDriverUpdater,
    setPrograms,
    setDrivers,
    setScan,
    setLibrary,
    setLibraryOverride,
    setNews,
    setTools,
    setAppUpdate,
    setCatalogProgress,
    setCatalogMeta,
    setCatalogCategories,
    setCatalogTags,
    setBooted,
    setAppVersion,
    setPaths,
    bootedRef,
    pushError,
  });

  const { handleCli } = useCliBridge({
    settingsRef,
    bootedRef,
    selfUpdateRef,
    setLibrary,
    setLibraryOverride,
    setPage,
    setDriverView,
    setDrawerId,
    setCatalogPreset,
    setUpdateModalOpen,
    setTrayOpen,
    pushError,
  });

  // ===== Обработка событий ядра =====
  const handleEvent = (event: AppEvent) => {
    if (handleScanEvent(event)) return;
    if (handleDriverEvent(event)) return;
    if (handleCatalogEvent(event)) return;
    if (handleDownloadEvent(event)) return;
    if (handleAppUpdateEvent(event)) return;
    const l = settingsRef.current?.language ?? 'ru';
    switch (event.type) {
      case 'library_changed':
        setLibrary(event.listing);
        break;
      case 'news_updated':
        void reloadBootstrap();
        break;
      case 'toast': {
        const localizedToast = localizeBackendToast(l, event.title, event.message);
        if (event.level === 'error') {
          const human = humanizeError(l, localizedToast.message);
          pushToast('error', localizedToast.title, human.message, human.details);
        } else {
          pushToast(event.level, localizedToast.title, localizedToast.message);
        }
        break;
      }
      case 'notice': {
        // Ручной итог проверки обновлений показываем независимо от настройки уведомлений.
        const localizedNotice = localizeBackendToast(l, event.title, event.message);
        pushToast('info', localizedNotice.title, localizedNotice.message, undefined, true);
        break;
      }
      case 'cli_command':
        void handleCli(event.command);
        break;
      case 'settings_changed': {
        // Настройки изменены из трея (автозапуск). Берём из события только autostart,
        // чтобы не перетереть оптимистичные изменения остальных полей в UI.
        confirmedAutostartRef.current = event.settings.autostart;
        settingsQueue.syncExternal({ autostart: event.settings.autostart });
        const base = settingsRef.current;
        const nextSettings = base ? { ...base, autostart: event.settings.autostart } : event.settings;
        settingsRef.current = nextSettings;
        setSettings(nextSettings);
        break;
      }
      default:
        break;
    }
  };
  eventRef.current = handleEvent;

  // ===== Первичная загрузка и подписка =====
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        unlisten = await onAppEvent((event) => eventRef.current(event));
        if (cancelled) {
          // StrictMode в dev запускает эффект дважды: снимаем «поздний» слушатель,
          // иначе одно событие обрабатывается дважды.
          unlisten();
          return;
        }
        const seq = driverStateSeq.current;
        const settingsSeqAtRequest = settingsSeq.current;
        const favoritesSeqAtRequest = favoritesSeq.current;
        const newsSeqAtRequest = newsSeq.current;
        const b = await api.bootstrap();
        if (cancelled) return;
        applyBootstrap(b, seq, settingsSeqAtRequest, favoritesSeqAtRequest, newsSeqAtRequest);
        if (b.pending_cli) void handleCli(b.pending_cli, true);
      } catch (err) {
        if (!cancelled) setFatal(errorText(err));
      }
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Сброс guard автоскана при уходе с подвкладки: при повторном открытии устаревший
  // отчёт должен снова проверяться автоматически. Не делаем это в cleanup, чтобы
  // StrictMode не запускал двойной скан при первом открытии.
  useEffect(() => {
    if (page !== 'drivers' || driverView !== 'updater') {
      driverAutoScanRequested.current = false;
    }
  }, [page, driverView]);

  // Автопроверка драйверов при первом открытии центра (если отчёт устарел).
  // Ref-guard не даёт StrictMode запустить скан дважды.
  useEffect(() => {
    if (page !== 'drivers' || driverView !== 'updater') return;
    if (driverAutoScanRequested.current) return;
    const current = driverUpdaterRef.current;
    if (current.scanning || current.job?.running) return;
    driverAutoScanRequested.current = true;
    if (isScanStale(current.report)) void scanDriverUpdatesRef.current();
  }, [page, driverView, driverUpdater.scanning, driverUpdater.job?.running, driverUpdater.report.scanned_at]);

  useThemeEffect(settings);

  useGlobalHotkeys({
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
    onScan: scanSystem,
    onRefreshCatalog: () => refreshCatalog(true),
  });

  // ===== Производные данные =====
  const busyIds = useMemo(() => {
    const set = new Set<string>(startingIds);
    for (const [itemId, state] of Object.entries(itemStates)) {
      // Паузнутые загрузки не блокируют карточку: пользователь может продолжить их из трея.
      if (state === 'queued' || state === 'downloading') set.add(itemId);
    }
    return set;
  }, [itemStates, startingIds]);

  const pausedIds = useMemo(() => {
    const set = new Set<string>();
    for (const [itemId, state] of Object.entries(itemStates)) {
      if (state === 'paused') set.add(itemId);
    }
    return set;
  }, [itemStates]);

  // Элементы с идущей загрузкой: на карточке вместо disabled «Загрузка…» показываем кнопку «Пауза».
  const pausableIds = useMemo(() => {
    const set = new Set<string>();
    for (const [itemId, state] of Object.entries(itemStates)) {
      if (state === 'queued' || state === 'downloading') set.add(itemId);
    }
    return set;
  }, [itemStates]);

  const programUpdates = programs.filter((p) => p.update_available).length;
  const driverUpdateBadgeCount = useMemo(
    () => actionableDriverUpdateCount(drivers, driverUpdater),
    [drivers, driverUpdater],
  );
  const drawerItem = drawerId ? (drawerId.kind === 'program' ? programs : drivers).find((i) => i.id === drawerId.id) ?? null : null;

  // Стабильные колбэки для memo(CatalogPage)/memo(CatalogCard): читают актуальные обработчики через ref.
  const catalogActionsRef = useRef<CatalogActions | null>(null);
  const stableCatalogActions = useMemo<CatalogActions>(() => ({
    onOpen: (item) => catalogActionsRef.current?.onOpen(item),
    onDownload: (item) => catalogActionsRef.current?.onDownload(item),
    onPause: (item) => catalogActionsRef.current?.onPause(item),
    onResume: (item) => catalogActionsRef.current?.onResume(item),
    onWebsite: (item) => catalogActionsRef.current?.onWebsite(item),
    onToggleFav: (item) => catalogActionsRef.current?.onToggleFav(item),
    onResolve: (item) => catalogActionsRef.current?.onResolve(item),
    onOpenInstallDir: (item) => catalogActionsRef.current?.onOpenInstallDir(item),
  }), []);
  const refreshCatalogRef = useRef(refreshCatalog);
  refreshCatalogRef.current = refreshCatalog;
  const updateSettingsRef = useRef(updateSettings);
  updateSettingsRef.current = updateSettings;
  const stableScan = useCallback(() => { void scanSystemRef.current(); }, []);
  const stableToggleTray = useCallback(() => { setTrayOpen((v) => !v); }, []);
  const stableRefreshCatalog = useCallback(() => { void refreshCatalogRef.current(true); }, []);
  const stableSetProgramsView = useCallback((mode: ViewMode) => { void updateSettingsRef.current({ view_programs: mode }); }, []);
  const stableSetDriversView = useCallback((mode: ViewMode) => { void updateSettingsRef.current({ view_drivers: mode }); }, []);

  // ===== Обработчики новостей =====
  const refreshNews = async () => {
    const mySeq = ++newsSeq.current;
    setNewsRefreshing(true);
    try {
      const feed = await api.fetchNews(true);
      // Если за время ручного запроса стартовало более новое ручное обновление — устаревший ответ игнорируем.
      if (newsSeq.current === mySeq) {
        setNews(feed);
        pushToast('success', t(lang, 'toast.newsUpdated'));
      }
    } catch (err) {
      if (newsSeq.current === mySeq) pushError(lang, err);
    } finally {
      if (newsSeq.current === mySeq) setNewsRefreshing(false);
    }
  };

  // ===== Обработчики настроек =====
  const chooseDownloadsFolder = async () => {
    try {
      const picked = await api.pickFolder(settings?.downloads_dir || paths.downloads_dir);
      if (picked) await updateSettings({ downloads_dir: picked });
    } catch (err) {
      pushError(lang, err);
    }
  };
  const pickExe = async (kind: 'rustyfiles' | 'hyperdownload') => {
    try {
      const current = kind === 'rustyfiles' ? (tools.rustyfiles_path || settings?.rustyfiles_path) : (tools.hyperdownload_path || settings?.hyperdownload_path);
      const picked = await api.pickFile(current ?? null, `${kind}.exe`, ['exe']);
      if (picked) {
        await updateSettings(kind === 'rustyfiles' ? { rustyfiles_path: picked } : { hyperdownload_path: picked });
        setTools(await api.detectTools());
      }
    } catch (err) {
      pushError(lang, err);
    }
  };
  const detectTools = async () => {
    try {
      const status = await api.detectTools();
      setTools(status);
      pushToast('info', t(lang, 'toast.toolsUpdated'));
    } catch (err) {
      pushError(lang, err);
    }
  };
  const registerTool = async () => {
    try {
      setTools(await api.registerExternalTool());
      pushToast('success', t(lang, 'settings.externalTool'), t(lang, 'settings.registered'));
    } catch (err) {
      pushError(lang, err);
    }
  };
  const unregisterTool = async () => {
    try {
      setTools(await api.unregisterExternalTool());
      pushToast('success', t(lang, 'settings.externalTool'), t(lang, 'settings.unregistered'));
    } catch (err) {
      pushError(lang, err);
    }
  };

  // Актуальные обработчики для стабильных колбэков каталога.
  catalogActionsRef.current = {
    onOpen: (item) => setDrawerId({ kind: item.kind, id: item.id }),
    onDownload: handleDownload,
    onPause: pauseItem,
    onResume: resumeItem,
    onWebsite: (item) => { if (item.homepage) void openUrl(item.homepage); },
    onToggleFav: toggleFavorite,
    onResolve: handleResolve,
    onOpenInstallDir: handleOpenInstallDir,
  };

  // Стабильные колбэки навигации/шапки/сайдбара (setState-функции стабильны во всех рендерах).
  const navigateStable = useCallback((next: PageId, section?: SettingsSection) => {
    setPage(next);
    setDrawerId(null);
    setCatalogPreset(null);
    if (next === 'settings' && section) setSettingsTarget({ section, nonce: Date.now() });
    if (next === 'news') setNewsTargetId(null);
  }, []);
  // ===== Рендер =====
  if (fatal) {
    const fatalHuman = humanizeError(bootLang, fatal);
    return (
      <div className="app-shell">
        <div className="empty" style={{ height: '100vh' }}>
          <span className="empty-icon" aria-hidden="true"><X size={26} /></span>
          <div className="empty-title">{t(bootLang, 'toast.error')}</div>
          <div className="empty-text">{fatalHuman.message}</div>
          {fatalHuman.details && (
            <details className="error-details">
              <summary>{t(bootLang, 'common.details')}</summary>
              <div className="empty-text mono">{fatalHuman.details}</div>
            </details>
          )}
          <button type="button" className="btn btn-primary btn-sm" style={{ marginTop: 10 }} onClick={() => window.location.reload()}>{t(bootLang, 'common.retry')}</button>
        </div>
      </div>
    );
  }

  if (!booted || !settings) {
    return (
      <div className="app-shell">
        <div className="empty" style={{ height: '100vh' }}>
          <BrandMark size={54} />
          <div className="empty-title" style={{ marginTop: 10 }}>UTILHELP</div>
          <div className="row" role="status" aria-live="polite" style={{ color: 'var(--text-2)', marginTop: 4 }}><Loader2 size={15} className="spin" aria-hidden="true" />{t(bootLang, 'common.loading')}</div>
        </div>
      </div>
    );
  }

  const navigate = navigateStable;
  const openNews = (id: string) => {
    setNewsTargetId(id);
    setPage('news');
    setDrawerId(null);
  };
  // Переход «Все обновления» с обзора: программы важнее, затем центр драйверов, иначе каталог.
  const openUpdates = () => {
    if (programUpdates > 0) {
      setCatalogPreset({ kind: 'program', status: 'update', nonce: Date.now() });
      setPage('programs');
      setDrawerId(null);
      return;
    }
    if (driverUpdateBadgeCount > 0) {
      setDriverView('updater');
      setCatalogPreset(null);
      setPage('drivers');
      setDrawerId(null);
      return;
    }
    setDriverView('catalog');
    setCatalogPreset({ kind: 'driver', status: 'update', nonce: Date.now() });
    setPage('drivers');
    setDrawerId(null);
  };

  return (
    <div className="app-shell">
      <TitleBar
        lang={lang}
        version={appVersion}
        refreshing={refreshing || catalogProgress.running}
        activeDownloads={activeDownloads}
        trayOpen={trayOpen}
        onRefresh={stableRefreshCatalog}
        onToggleTray={stableToggleTray}
      />
      <div className="app-body">
        <Sidebar
          lang={lang}
          page={page}
          onNavigate={navigateStable}
          hardware={scan.hardware}
          scanning={scanning}
          onScan={stableScan}
          programUpdates={programUpdates}
          driverUpdates={driverUpdateBadgeCount}
          libraryCount={library.stats.files}
          catalogRunning={refreshing || catalogProgress.running}
        />
        <main className="main">
          <div className="page-scroll" tabIndex={-1}>
            {page === 'overview' && (
              <OverviewPage
                lang={lang}
                appVersion={appVersion}
                scan={scan}
                hardware={scan.hardware}
                programs={programs}
                drivers={drivers}
                driverUpdater={driverUpdater}
                library={library}
                news={news}
                tools={tools}
                appUpdate={appUpdate}
                catalogMeta={catalogMeta}
                busyIds={busyIds}
                pausedIds={pausedIds}
                pausableIds={pausableIds}
                scanning={scanning}
                refreshing={refreshing || catalogProgress.running}
                onScan={() => void scanSystem()}
                onOpenDownloads={() => void openLibraryFolder()}
                onRefreshCatalog={() => void refreshCatalog(true)}
                onNavigate={navigate}
                onOpenItem={(item) => setDrawerId({ kind: item.kind, id: item.id })}
                onUpdateItem={(item) => void handleDownload(item)}
                onPauseItem={pauseItem}
                onResumeItem={resumeItem}
                onOpenNews={openNews}
                onShowAllUpdates={openUpdates}
                onOpenDriverUpdater={() => {
                  setDriverView('updater');
                  setPage('drivers');
                  setDrawerId(null);
                }}
                onShowUpdate={() => setUpdateModalOpen(true)}
              />
            )}
            {page === 'programs' && (
              <CatalogPage
                kind="program"
                items={programs}
                lang={lang}
                view={settings.view_programs}
                categories={catalogCategories}
                tags={catalogTags}
                catalogMeta={catalogMeta}
                scanning={scanning}
                refreshing={refreshing || catalogProgress.running}
                progress={catalogProgress}
                busyIds={busyIds}
                pausedIds={pausedIds}
                pausableIds={pausableIds}
                initialStatus={catalogPreset?.kind === 'program' ? catalogPreset.status : undefined}
                actions={stableCatalogActions}
                onScan={stableScan}
                onRefresh={stableRefreshCatalog}
                onSetView={stableSetProgramsView}
              />
            )}
            {page === 'drivers' && driverView === 'updater' && (
              <DriverUpdaterPage
                lang={lang}
                report={driverUpdater.report}
                job={driverUpdater.job}
                scanning={driverUpdater.scanning}
                scanStage={driverScanStage}
                scanError={driverScanError}
                installedDriversCount={scan.installed_drivers.length || driverUpdater.report.installed_count}
                onScan={() => void scanDriverUpdates()}
                onInstall={(ids) => void startDriverUpdate(ids)}
                onOpenCatalog={() => setDriverView('catalog')}
                onOpenLibrary={() => setPage('library')}
                subTabs={
                  <DriversSubtabs
                    lang={lang}
                    tab="updater"
                    onChange={setDriverView}
                    updatesCount={driverUpdateBadgeCount}
                    catalogCount={drivers.length}
                  />
                }
              />
            )}
            {page === 'drivers' && driverView === 'catalog' && (
              <CatalogPage
                kind="driver"
                items={drivers}
                lang={lang}
                view={settings.view_drivers}
                categories={catalogCategories}
                tags={catalogTags}
                catalogMeta={catalogMeta}
                scanning={scanning}
                refreshing={refreshing || catalogProgress.running}
                progress={catalogProgress}
                busyIds={busyIds}
                pausedIds={pausedIds}
                pausableIds={pausableIds}
                initialStatus={catalogPreset?.kind === 'driver' ? catalogPreset.status : undefined}
                actions={stableCatalogActions}
                onScan={stableScan}
                onRefresh={stableRefreshCatalog}
                onSetView={stableSetDriversView}
                subTabs={
                  <DriversSubtabs
                    lang={lang}
                    tab="catalog"
                    onChange={setDriverView}
                    updatesCount={driverUpdateBadgeCount}
                    catalogCount={drivers.length}
                  />
                }
              />
            )}
            {page === 'library' && (
              <LibraryPage
                lang={lang}
                listing={library}
                override={libraryOverride}
                extracting={extracting}
                onOpenRusty={() => void openLibraryFolder()}
                onResetDir={() => void resetLibraryDir()}
                onRefresh={() => void refreshLibrary()}
                onRun={(file) => void runLibraryFile(file)}
                onReveal={(file) => void revealLibraryFile(file)}
                onExtract={(file) => void extractLibraryFile(file)}
                onDelete={(file) => setConfirm({ type: 'deleteFile', file })}
                onDeleteAll={() => setConfirm({ type: 'deleteAll' })}
              />
            )}
            {page === 'news' && (
              <NewsPage lang={lang} feed={news} tags={catalogTags} refreshing={newsRefreshing} targetId={newsTargetId} onRefresh={() => void refreshNews()} />
            )}
            {page === 'settings' && (
              <SettingsPage
                key={settingsTarget.nonce}
                lang={lang}
                settings={settings}
                tools={tools}
                paths={paths}
                catalogMeta={catalogMeta}
                appVersion={appVersion}
                appUpdate={appUpdate}
                updateBusy={updateBusy}
                updateProgress={updateProgress}
                updatePath={updatePath}
                checkingUpdate={checkingUpdate}
                initialSection={settingsTarget.section}
                onUpdate={(patch) => void updateSettings(patch)}
                onChooseFolder={() => void chooseDownloadsFolder()}
                onPickExe={(kind) => void pickExe(kind)}
                onDetectTools={() => void detectTools()}
                onRegisterTool={() => void registerTool()}
                onUnregisterTool={() => void unregisterTool()}
                onCopy={(text, label) => void copyText(text, label)}
                onCheckUpdate={() => void checkUpdate(lang)}
                onShowUpdate={() => setUpdateModalOpen(true)}
                onDownloadUpdate={() => void downloadUpdate(lang)}
                onInstallUpdate={() => void installUpdate(lang)}
                onOpenUrl={(url) => void openUrl(url)}
                onOpenPath={(path) => void openPath(path)}
              />
            )}
          </div>
        </main>
      </div>

      {drawerItem && (
        <DetailDrawer
          item={drawerItem}
          lang={lang}
          busy={busyIds.has(drawerItem.id)}
          paused={pausedIds.has(drawerItem.id)}
          canPause={pausableIds.has(drawerItem.id)}
          categories={catalogCategories}
          tags={catalogTags}
          catalogMeta={catalogMeta}
          hyperAvailable={tools.hyperdownload_found}
          onClose={() => setDrawerId(null)}
          onDownload={(item) => void handleDownload(item)}
          onPause={pauseItem}
          onResume={resumeItem}
          onWebsite={(item) => { if (item.homepage) void openUrl(item.homepage); }}
          onResolve={(item) => void handleResolve(item)}
          onOpenInstallDir={(item) => void handleOpenInstallDir(item)}
          onHyper={(item) => void sendToHyper(item)}
        />
      )}

      {trayOpen && (
        <DownloadTray
          lang={lang}
          hyperHandoff={hyperHandoff}
          onClose={() => setTrayOpen(false)}
          onPause={pauseJob}
          onResume={resumeJob}
          onCancel={cancelJob}
          onOpenJob={(job) => void openJob(job)}
          onRevealJob={(job) => void revealJob(job)}
          onRetryJob={retryJob}
          onFollowHyper={(gid) => void followHyper(gid)}
          onDismissHyper={() => setHyperHandoff(null)}
        />
      )}

      <Toasts toasts={toasts} lang={lang} onDismiss={dismissToast} />

      {confirm && (
        <ConfirmModal
          lang={lang}
          title={confirm.type === 'deleteFile' ? t(lang, 'library.deleteConfirmTitle') : t(lang, 'library.deleteAllTitle')}
          text={
            confirm.type === 'deleteFile'
              ? t(lang, libraryOverride ? 'library.deleteConfirmExternal' : 'library.deleteConfirm', { name: confirm.file.filename })
              : t(lang, 'library.deleteAllConfirm', { count: library.stats.files, dir: library.dir })
          }
          confirmLabel={t(lang, 'common.delete')}
          cancelLabel={t(lang, 'common.cancel')}
          closeLabel={t(lang, 'common.close')}
          danger
          onConfirm={() => void confirmModal()}
          onCancel={() => setConfirm(null)}
        />
      )}

      {updateModalOpen && appUpdate && (
        <UpdateModal
          info={appUpdate}
          lang={lang}
          progress={updateProgress}
          downloadedPath={updatePath}
          busy={updateBusy}
          onDownload={() => void downloadUpdate(lang)}
          onInstall={() => void installUpdate(lang)}
          onOpenRelease={() => void openUrl(appUpdate.release_url)}
          onLater={() => setUpdateModalOpen(false)}
        />
      )}
    </div>
  );
}
