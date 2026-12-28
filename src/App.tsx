import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Loader2, X } from 'lucide-react';
import { api, errorText, onAppEvent } from './lib/api';
import { downloadsStore, useDownloadSummary } from './lib/downloadsStore';
import {
  actionableDriverUpdateCount,
  isItemChecked,
  isScanStale,
  jobStats,
} from './lib/driverUpdater';
import { humanizeError } from './lib/errors';
import { localizeBackendToast, isAppUpdateCancelState } from './lib/backendI18n';
import { localized, t } from './lib/i18n';
import { applyCatalogItemProgress } from './lib/itemProgress';
import { isUpdateDownloadCancelled } from './lib/settingsHelpers';
import { manualDownloadUrl } from './lib/manualDownload';
import { createSettingsQueue, type SettingsQueue } from './lib/settingsQueue';
import { playChime } from './lib/sound';
import { applyThemeToDocument, resolveBackdrop, resolveTheme } from './lib/themes';
import type {
  AppEvent,
  AppSettings,
  AppUpdateInfo,
  Bootstrap,
  CatalogMeta,
  CatalogProgress,
  CategoryDef,
  CliCommand,
  DownloadJobView,
  DriverUpdaterState,
  ItemView,
  Lang,
  LibraryFile,
  LibraryListing,
  NewsFeed,
  PageId,
  PathsInfo,
  ScanReport,
  SettingsSection,
  TagDef,
  ToastItem,
  ToastLevel,
  ToolsStatus,
  ViewMode,
} from './lib/types';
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

const EMPTY_SCAN: ScanReport = {
  scanned_at: '',
  installed_programs: [],
  installed_drivers: [],
  hardware: {
    hostname: '',
    user_name: '',
    os: { name: 'Windows', display_version: null, build: null, arch: 'x64' },
    cpu: { name: '', vendor: 'unknown', threads: 0 },
    memory: { total_mb: 0, available_mb: 0 },
    gpus: [],
    disks: [],
    gpu_vendor: 'unknown',
    cpu_vendor: 'unknown',
  },
  programs: {},
  drivers: {},
};

const EMPTY_TOOLS: ToolsStatus = {
  rustyfiles_path: null,
  rustyfiles_found: false,
  hyperdownload_path: null,
  hyperdownload_found: false,
  hyperdownload_running: false,
  rarchive_bundled: true,
  external_tool_registered: false,
  downloads_dir: '',
};

const EMPTY_LIBRARY: LibraryListing = { dir: '', files: [], stats: { files: 0, total_bytes: 0 } };
const EMPTY_NEWS: NewsFeed = { items: [], source: 'builtin', fetched_at: '', offline: true };
const EMPTY_PATHS: PathsInfo = { data_dir: '', downloads_dir: '', log_file: '', catalog_local: '' };
const EMPTY_CATALOG_META: CatalogMeta = {
  source: 'builtin',
  generated_at: null,
  fetched_at: null,
  remote_loaded: false,
  local_loaded: false,
  error: null,
};

const EMPTY_DRIVER_UPDATER: DriverUpdaterState = {
  report: { scanned_at: '', installed_count: 0, items: [], warnings: [] },
  job: null,
  scanning: false,
};

const PAGES: PageId[] = ['overview', 'programs', 'drivers', 'library', 'news', 'settings'];

export default function App() {
  const [booted, setBooted] = useState(false);
  const [fatal, setFatal] = useState<string | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [programs, setPrograms] = useState<ItemView[]>([]);
  const [drivers, setDrivers] = useState<ItemView[]>([]);
  const [scan, setScan] = useState<ScanReport>(EMPTY_SCAN);
  const [library, setLibrary] = useState<LibraryListing>(EMPTY_LIBRARY);
  const [news, setNews] = useState<NewsFeed>(EMPTY_NEWS);
  const [tools, setTools] = useState<ToolsStatus>(EMPTY_TOOLS);
  const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null);
  const [appVersion, setAppVersion] = useState('2.1.0');
  const [paths, setPaths] = useState<PathsInfo>(EMPTY_PATHS);
  const [settingsTarget, setSettingsTarget] = useState<{ section: SettingsSection; nonce: number }>({
    section: 'interface',
    nonce: 0,
  });
  const [newsTargetId, setNewsTargetId] = useState<string | null>(null);
  const [catalogPreset, setCatalogPreset] = useState<{ kind: 'program' | 'driver'; status: 'update'; nonce: number } | null>(null);
  const [catalogProgress, setCatalogProgress] = useState<CatalogProgress>({ running: false, done: 0, total: 0 });
  const [catalogMeta, setCatalogMeta] = useState<CatalogMeta>(EMPTY_CATALOG_META);
  const [catalogCategories, setCatalogCategories] = useState<CategoryDef[]>([]);
  const [catalogTags, setCatalogTags] = useState<TagDef[]>([]);
  const [driverUpdater, setDriverUpdater] = useState<DriverUpdaterState>(EMPTY_DRIVER_UPDATER);
  const [driverScanStage, setDriverScanStage] = useState('devices');
  const [driverScanError, setDriverScanError] = useState<string | null>(null);
  const [driverView, setDriverView] = useState<'updater' | 'catalog'>('updater');
  const [libraryOverride, setLibraryOverride] = useState<string | null>(null);
  const [page, setPage] = useState<PageId>('overview');
  const [drawerId, setDrawerId] = useState<{ kind: 'program' | 'driver'; id: string } | null>(null);
  const [trayOpen, setTrayOpen] = useState(false);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [scanning, setScanning] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [newsRefreshing, setNewsRefreshing] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateBusy, setUpdateBusy] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<{ received: number; total: number | null; state: string }>({ received: 0, total: null, state: '' });
  const [updatePath, setUpdatePath] = useState<string | null>(null);
  const [updateModalOpen, setUpdateModalOpen] = useState(false);
  const [hyperHandoff, setHyperHandoff] = useState<{ gid: string; name: string } | null>(null);
  const [extracting, setExtracting] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<{ type: 'deleteFile'; file: LibraryFile } | { type: 'deleteAll' } | null>(null);
  const [startingIds, setStartingIds] = useState<Set<string>>(new Set());
  const startingIdsRef = useRef<Set<string>>(new Set());
  // Сводка загрузок меняется только при смене состояния/состава, а не на каждом прогрессе.
  const { activeCount: activeDownloads, itemStates } = useDownloadSummary();

  const settingsRef = useRef<AppSettings | null>(null);
  const toastSeq = useRef(1);
  const promptedUpdates = useRef<Set<string>>(new Set());
  const eventRef = useRef<(event: AppEvent) => void>(() => {});
  const singleResolveRef = useRef(false);
  const settingsSeq = useRef(0);
  const driverUpdaterRef = useRef<DriverUpdaterState>(EMPTY_DRIVER_UPDATER);
  const driverStateSeq = useRef(0);
  const driverAutoScanRequested = useRef(false);
  const driverJobWasRunning = useRef(false);
  const updatePathVersionRef = useRef<string | null>(null);
  const selfUpdateRef = useRef<() => void>(() => {});
  const selfUpdateRunningRef = useRef(false);
  const cliSeenRef = useRef<Map<string, number>>(new Map());
  const bootedRef = useRef(false);
  const favoritesSeq = useRef(0);
  const newsSeq = useRef(0);
  const autostartSeq = useRef(0);
  const confirmedAutostartRef = useRef<boolean | null>(null);
  const autostartChainRef = useRef<Promise<unknown>>(Promise.resolve());
  const pushErrorRef = useRef<(l: Lang, err: unknown) => void>(() => {});
  const settingsQueueRef = useRef<SettingsQueue | null>(null);
  if (!settingsQueueRef.current) {
    settingsQueueRef.current = createSettingsQueue({
      save: (s) => api.saveSettings(s),
      onUpdate: (next) => {
        settingsRef.current = next;
        setSettings(next);
      },
      mergeSaved: (saved) => ({
        ...saved,
        favorites: settingsRef.current ? settingsRef.current.favorites : saved.favorites,
      }),
      onError: (err) => {
        const l = settingsRef.current?.language ?? 'ru';
        pushErrorRef.current(l, err);
      },
    });
  }
  const settingsQueue = settingsQueueRef.current;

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

  const lang: Lang = settings?.language ?? 'ru';
  // Язык экранов загрузки и фатальной ошибки до применения настроек — по локали системы.
  const bootLang: Lang = settings?.language ?? (typeof navigator !== 'undefined' && navigator.language.toLowerCase().startsWith('ru') ? 'ru' : 'en');

  const pushToast = (level: ToastLevel, title: string, message = '', details?: string, force = false) => {
    const current = settingsRef.current;
    if (current && !current.notifications_enabled && level !== 'error' && !force) return;
    const id = toastSeq.current++;
    setToasts((prev) => [...prev.slice(-4), { id, level, title, message, details }]);
  };

  // Ошибки ядра показываем человеческим текстом; сырой техтекст — только в «Подробностях».
  const pushError = (l: Lang, err: unknown, titleKey = 'toast.error', level: ToastLevel = 'error') => {
    const human = humanizeError(l, errorText(err));
    pushToast(level, t(l, titleKey), human.message, human.details);
  };
  pushErrorRef.current = (l, err) => pushError(l, err);

  const dismissToast = useCallback((id: number) => setToasts((prev) => prev.filter((toast) => toast.id !== id)), []);

  const applyBootstrap = (
    b: Bootstrap,
    driverSeqAtRequest?: number,
    settingsSeqAtRequest?: number,
    favoritesSeqAtRequest?: number,
    newsSeqAtRequest?: number,
  ) => {
    confirmedAutostartRef.current = b.settings.autostart;
    // Обновляем базис очереди; несохранённые локальные поля setBase не затирает.
    settingsQueue.setBase(b.settings);
    // Если настройки успели измениться (трей / сохранение) после запроса bootstrap,
    // не откатываем их устаревшим ответом.
    // Если есть незавершённые правки в очереди — UI берём из очереди (там b.settings + локальные патчи),
    // чтобы bootstrap, ушедший до завершения save, не вернул старую палитру в state на долю секунды.
    if (settingsQueue.hasPending && settingsQueue.current) {
      const queued = settingsRef.current
        ? { ...settingsQueue.current, favorites: settingsRef.current.favorites }
        : settingsQueue.current;
      settingsRef.current = queued;
      setSettings(queued);
    } else if (settingsSeqAtRequest === undefined || settingsSeq.current === settingsSeqAtRequest) {
      const nextSettings = favoritesSeqAtRequest !== undefined
        && favoritesSeqAtRequest !== favoritesSeq.current
        && settingsRef.current
        ? { ...b.settings, favorites: settingsRef.current.favorites }
        : b.settings;
      settingsRef.current = nextSettings;
      setSettings(nextSettings);
    }
    setPrograms(b.programs);
    setDrivers(b.drivers);
    setScan(b.scan);
    setLibrary(b.library);
    if (newsSeqAtRequest === undefined || newsSeq.current === newsSeqAtRequest) {
      setNews(b.news);
    }
    downloadsStore.replace(b.downloads);
    setTools(b.tools);
    setAppUpdate(b.app_update);
    setCatalogProgress(b.catalog_progress);
    setCatalogMeta(b.catalog_meta);
    setCatalogCategories(b.catalog_categories ?? []);
    setCatalogTags(b.catalog_tags ?? []);
    // Ответ bootstrap мог прийти после более свежих событий драйверов — не откатываем их.
    if (driverSeqAtRequest === undefined || driverStateSeq.current === driverSeqAtRequest) {
      const nextDriverUpdater = b.driver_updater ?? EMPTY_DRIVER_UPDATER;
      driverStateSeq.current += 1;
      driverUpdaterRef.current = nextDriverUpdater;
      driverJobWasRunning.current = !!nextDriverUpdater.job?.running;
      setDriverUpdater(nextDriverUpdater);
    }
    setLibraryOverride(b.library_override ?? null);
    setAppVersion(b.app_version);
    setPaths(b.paths);
    bootedRef.current = true;
    setBooted(true);
  };

  const reloadBootstrap = async () => {
    const seq = driverStateSeq.current;
    const settingsSeqAtRequest = settingsSeq.current;
    const favoritesSeqAtRequest = favoritesSeq.current;
    const newsSeqAtRequest = newsSeq.current;
    try {
      const b = await api.bootstrap();
      applyBootstrap(b, seq, settingsSeqAtRequest, favoritesSeqAtRequest, newsSeqAtRequest);
      return b;
    } catch (err) {
      pushError(settingsRef.current?.language ?? 'ru', err);
      return null;
    }
  };

  const handleCli = async (command: CliCommand, fromBootstrap = false) => {
    const l = settingsRef.current?.language ?? 'ru';
    // Одна и та же команда может прийти и событием до окончания bootstrap, и через
    // pending_cli bootstrap. Дублируем только этот случай: повторные CLI-команды
    // после запуска должны выполняться заново.
    if (command.action !== 'show') {
      const key = JSON.stringify(command);
      if (fromBootstrap) {
        if (cliSeenRef.current.has(key)) return;
      } else if (!bootedRef.current) {
        if (cliSeenRef.current.has(key)) return;
        cliSeenRef.current.set(key, Date.now());
      }
    }
    const cliKey = command.action !== 'show' ? JSON.stringify(command) : '';
    try {
      if (command.action === 'open_item') {
        await api.handleCliCommand(command);
        setCatalogPreset(null);
        setUpdateModalOpen(false);
        if (command.kind === 'driver') {
          setDriverView('catalog');
          setPage('drivers');
          setDrawerId({ kind: 'driver', id: command.id });
        } else {
          setPage('programs');
          setDrawerId({ kind: 'program', id: command.id });
        }
      } else if (command.action === 'open_driver_updater') {
        await api.handleCliCommand(command);
        setCatalogPreset(null);
        setUpdateModalOpen(false);
        setDrawerId(null);
        setDriverView('updater');
        setPage('drivers');
      } else if (command.action === 'self_update') {
        await api.handleCliCommand(command);
        selfUpdateRef.current();
      } else if (command.action === 'folder') {
        const listing = await api.handleCliCommand(command);
        setLibrary(listing);
        setLibraryOverride(command.path);
        setPage('library');
      } else if (command.action === 'download') {
        await api.handleCliCommand(command);
        setPage('library');
        setTrayOpen(true);
      }
    } catch (err) {
      if (cliKey) cliSeenRef.current.delete(cliKey);
      pushError(l, err);
    }
  };

  // Сохранение настроек идёт строго последовательно через SettingsQueue:
  // старый запрос не запишется поверх нового, а сбой откатывает только свои поля.
  // Новости на язык интерфейса не зависят (двуязычный JSON, выбор локали на фронте) — fetchNews не дёргаем.
  const updateSettings = (patch: Partial<AppSettings>) => {
    if (!settingsRef.current) return;
    settingsSeq.current += 1;
    const { autostart, ...rest } = patch;
    if (Object.keys(rest).length > 0) {
      settingsQueue.apply(rest);
    }
    if (autostart !== undefined) {
      // Автозапуск меняется отдельной командой set_autostart (реестр + откат реестра при сбое).
      // Цепочка промисов сериализует быстрые клики по переключателю.
      const prevAutostart = confirmedAutostartRef.current ?? settingsRef.current.autostart;
      const seq = ++autostartSeq.current;
      const optimistic = { ...settingsRef.current, autostart };
      settingsRef.current = optimistic;
      setSettings(optimistic);
      settingsQueue.syncExternal({ autostart });
      const run = autostartChainRef.current.then(async () => {
        try {
          const saved = await api.setAutostart(autostart);
          confirmedAutostartRef.current = saved.autostart;
          // Если уже нажали переключатель ещё раз — не затираем более свежее оптимистичное значение.
          if (autostartSeq.current === seq && settingsRef.current) {
            const next = { ...settingsRef.current, autostart: saved.autostart };
            settingsRef.current = next;
            setSettings(next);
            settingsQueue.syncExternal({ autostart: saved.autostart });
          }
        } catch (err) {
          confirmedAutostartRef.current = prevAutostart;
          if (autostartSeq.current === seq && settingsRef.current) {
            const next = { ...settingsRef.current, autostart: prevAutostart };
            settingsRef.current = next;
            setSettings(next);
            settingsQueue.syncExternal({ autostart: prevAutostart });
          }
          pushError(settingsRef.current?.language ?? 'ru', err);
        }
      });
      autostartChainRef.current = run.catch(() => {});
    }
  };

  const scanSystem = async () => {
    if (scanning) return;
    setScanning(true);
    try {
      await api.scanSystem();
    } catch (err) {
      pushError(settingsRef.current?.language ?? 'ru', err);
      setScanning(false);
    }
  };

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

  const refreshCatalog = async (force: boolean) => {
    if (refreshing || catalogProgress.running) return;
    const l = settingsRef.current?.language ?? 'ru';
    setRefreshing(true);
    setCatalogProgress((p) => ({ running: true, done: p.done, total: p.total || programs.length + drivers.length }));
    setPrograms((prev) => prev.map((p) => ({ ...p, resolving: true })));
    setDrivers((prev) => prev.map((d) => ({ ...d, resolving: true })));
    try {
      const result = await api.refreshCatalog(force);
      if (result.total === 0) {
        setRefreshing(false);
        setCatalogProgress({ running: false, done: 0, total: 0 });
        setPrograms((prev) => prev.map((p) => ({ ...p, resolving: false })));
        setDrivers((prev) => prev.map((d) => ({ ...d, resolving: false })));
      }
    } catch (err) {
      setRefreshing(false);
      setCatalogProgress({ running: false, done: 0, total: 0 });
      pushError(l, err);
      await reloadBootstrap();
    }
  };

  const toggleFavorite = async (item: ItemView) => {
    favoritesSeq.current += 1;
    try {
      const favorites = await api.toggleFavorite(item.id);
      const base = settingsRef.current;
      if (base) {
        const next = { ...base, favorites };
        settingsRef.current = next;
        setSettings(next);
        settingsQueue.syncExternal({ favorites });
      }
      const patch = (list: ItemView[]) => list.map((i) => (i.id === item.id ? { ...i, favorite: favorites.includes(i.id) } : i));
      if (item.kind === 'program') setPrograms(patch);
      else setDrivers(patch);
    } catch (err) {
      pushError(settingsRef.current?.language ?? 'ru', err);
    }
  };

  const handleDownload = async (item: ItemView) => {
    const l = settingsRef.current?.language ?? 'ru';
    // AMD Adrenalin/Ryzen Master нельзя скачать программно: открываем официальную страницу AMD.
    const manualUrl = manualDownloadUrl(item);
    if (manualUrl) {
      try {
        await api.openUrl(manualUrl);
      } catch (err) {
        pushError(l, err);
      }
      return;
    }
    if (startingIdsRef.current.has(item.id)) return;
    startingIdsRef.current.add(item.id);
    setStartingIds((prev) => new Set(prev).add(item.id));
    const existing = downloadsStore.getJobs().find((job) => job.item_id === item.id && ['queued', 'downloading', 'paused'].includes(job.state));
    try {
      const res = await api.downloadItem(item.id);
      if (res.mode === 'hyperdownload' && res.gid) {
        setHyperHandoff({ gid: res.gid, name: localized(item.name, l) });
        setTrayOpen(true);
      } else if (res.job) {
        const job = res.job as DownloadJobView;
        downloadsStore.upsert(job);
        setTrayOpen(true);
        // Ядро возвращает существующую задачу для уже идущей/приостановленной загрузки — не пишем «добавлено в очередь».
        const alreadyKnown = existing?.id === job.id || job.state === 'paused';
        if (!alreadyKnown) {
          pushToast('info', t(l, 'toast.downloadStarted'), t(l, 'toast.downloadStartedMsg', { name: localized(item.name, l) }));
        }
      }
    } catch (err) {
      pushError(l, err);
    } finally {
      startingIdsRef.current.delete(item.id);
      setStartingIds((prev) => {
        const next = new Set(prev);
        next.delete(item.id);
        return next;
      });
    }
  };

  const handleResolve = async (item: ItemView) => {
    const l = settingsRef.current?.language ?? 'ru';
    setDrawerId({ kind: item.kind, id: item.id });
    singleResolveRef.current = true;
    try {
      const outcome = await api.resolveItem(item.id);
      await reloadBootstrap();
      if (!outcome.release) {
        const human = humanizeError(l, outcome.error ?? '');
        pushToast('error', t(l, 'catalog.errorResolve'), human.message, human.details);
      }
    } catch (err) {
      pushError(l, err);
    } finally {
      singleResolveRef.current = false;
    }
  };

  const handleOpenInstallDir = async (item: ItemView) => {
    const l = settingsRef.current?.language ?? 'ru';
    try {
      await api.openInstallDir(item.id);
    } catch (err) {
      pushError(l, err, 'catalog.notFoundDir', 'warning');
    }
  };

  const sendToHyper = async (item: ItemView) => {
    const l = settingsRef.current?.language ?? 'ru';
    const manualUrl = manualDownloadUrl(item);
    if (manualUrl) {
      try {
        await api.openUrl(manualUrl);
      } catch (err) {
        pushError(l, err);
      }
      return;
    }
    try {
      const gid = await api.sendToHyperdownload(item.id);
      setHyperHandoff({ gid, name: localized(item.name, l) });
      setTrayOpen(true);
    } catch (err) {
      pushError(l, err);
    }
  };

  const openUrl = async (url: string) => {
    try {
      await api.openUrl(url);
    } catch (err) {
      pushError(settingsRef.current?.language ?? 'ru', err);
    }
  };

  const openPath = async (path: string) => {
    try {
      await api.openPath(path);
    } catch (err) {
      pushError(settingsRef.current?.language ?? 'ru', err);
    }
  };

  const copyText = async (text: string, label?: string) => {
    const l = settingsRef.current?.language ?? 'ru';
    try {
      await navigator.clipboard.writeText(text);
      pushToast('success', t(l, 'toast.copied'), label ?? '');
    } catch {
      try {
        const ta = document.createElement('textarea');
        ta.value = text;
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        document.body.removeChild(ta);
        pushToast('success', t(l, 'toast.copied'), label ?? '');
      } catch (err) {
        pushError(l, err);
      }
    }
  };

  // ===== Обработка событий ядра =====
  const handleEvent = (event: AppEvent) => {
    const l = settingsRef.current?.language ?? 'ru';
    switch (event.type) {
      case 'scan_started':
        setScanning(true);
        break;
      case 'scan_finished': {
        setScanning(false);
        setScan(event.report);
        const pc = Object.values(event.report.programs).filter((m) => m.installed).length;
        const dc = Object.values(event.report.drivers).filter((m) => m.installed).length;
        pushToast('success', t(l, 'toast.scanDone'), t(l, 'toast.scanDoneMsg', { programs: pc, drivers: dc }));
        void reloadBootstrap();
        break;
      }
      case 'driver_scan_progress':
        // Не клонируем объект, если scanning уже true — React пропускает ререндер.
        applyDriverUpdater((prev) => (prev.scanning ? prev : { ...prev, scanning: true }));
        setDriverScanStage(event.stage);
        break;
      case 'driver_scan_finished':
        applyDriverUpdater((prev) => ({ ...prev, report: event.report, job: null, scanning: false }));
        setDriverScanStage('devices');
        setDriverScanError(null);
        void reloadBootstrap();
        break;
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
          void reloadBootstrap();
        }
        break;
      }
      case 'catalog_progress': {
        if (!singleResolveRef.current) {
          setRefreshing(true);
          setCatalogProgress((prev) => ({ running: event.total > 1 ? true : prev.running, done: event.done, total: event.total }));
        }
        if (event.item_id) {
          // Хелпер возвращает тот же массив, если поля элемента не изменились — React пропустит ререндер.
          setPrograms((prev) => applyCatalogItemProgress(prev, event));
          setDrivers((prev) => applyCatalogItemProgress(prev, event));
        }
        if (!singleResolveRef.current && event.total <= 1 && event.done >= event.total) {
          setCatalogProgress({ running: false, done: event.done, total: event.total });
        }
        break;
      }
      case 'catalog_finished':
        if (singleResolveRef.current && event.total <= 1) {
          void reloadBootstrap();
          break;
        }
        setRefreshing(false);
        setCatalogProgress({ running: false, done: event.total, total: event.total });
        if (event.total > 0) {
          if (event.failed === 0) {
            pushToast('success', t(l, 'toast.catalogDone'), t(l, 'toast.catalogDoneMsg', { resolved: event.resolved, total: event.total }));
          } else if (event.resolved > 0) {
            pushToast('warning', t(l, 'toast.catalogFailed'), t(l, 'toast.catalogFailedMsg', { failed: event.failed }));
          } else {
            pushToast('error', t(l, 'toast.catalogFailed'), t(l, 'toast.catalogFailedMsg', { failed: event.failed }));
          }
        }
        void reloadBootstrap();
        break;
      case 'catalog_reloaded':
        void reloadBootstrap();
        break;
      case 'download_progress':
        downloadsStore.upsert(event.job);
        break;
      case 'download_state': {
        downloadsStore.upsert(event.job);
        const job = event.job;
        if (job.state === 'completed') {
          pushToast('success', t(l, 'downloads.completed'), job.name);
          if (settingsRef.current?.notification_sounds !== false) playChime(true);
        } else if (job.state === 'error') {
          const human = humanizeError(l, job.error || job.name);
          pushToast('error', t(l, 'downloads.error'), human.message, human.details);
        }
        break;
      }
      case 'library_changed':
        setLibrary(event.listing);
        break;
      case 'news_updated':
        void reloadBootstrap();
        break;
      case 'tools_changed':
        setTools(event.tools);
        break;
      case 'app_update':
        setAppUpdate(event.info);
        if (event.info.available && !promptedUpdates.current.has(event.info.latest_version)) {
          promptedUpdates.current.add(event.info.latest_version);
          setUpdateModalOpen(true);
        }
        break;
      case 'app_update_progress':
        if (isAppUpdateCancelState(event.state)) {
          // Отмена пользователем — штатное завершение: снимаем busy, state оставляем с текстом отмены,
          // чтобы SettingsPage (isUpdateDownloadCancelled) показал нейтральный статус вместо ошибки.
          setUpdateProgress({ received: 0, total: event.total ?? null, state: event.state });
          setUpdateBusy(false);
          pushToast('info', t(l, 'update.title'), t(l, 'settings.updateCancelled'));
          break;
        }
        setUpdateProgress({ received: event.received, total: event.total ?? null, state: event.state });
        if (event.state === 'ready') {
          // Блокировку снимает сам обработчик скачивания только после завершения загрузки;
          // при самообновлении busy остаётся до запуска установщика.
          pushToast('success', t(l, 'toast.updateDownloaded'), t(l, 'toast.updateDownloadedMsg'));
        } else if (event.state.startsWith('error')) {
          // Текст ошибки уже показан из downloadUpdate; здесь только снимаем блокировку.
          setUpdateBusy(false);
        }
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
        void scanSystem();
      } else if (e.key === 'F5' && !inField) {
        e.preventDefault();
        void refreshCatalog(true);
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
  const scanSystemRef = useRef(scanSystem);
  scanSystemRef.current = scanSystem;
  const refreshCatalogRef = useRef(refreshCatalog);
  refreshCatalogRef.current = refreshCatalog;
  const updateSettingsRef = useRef(updateSettings);
  updateSettingsRef.current = updateSettings;
  const stableScan = useCallback(() => { void scanSystemRef.current(); }, []);
  const stableToggleTray = useCallback(() => { setTrayOpen((v) => !v); }, []);
  const stableRefreshCatalog = useCallback(() => { void refreshCatalogRef.current(true); }, []);
  const stableSetProgramsView = useCallback((mode: ViewMode) => { void updateSettingsRef.current({ view_programs: mode }); }, []);
  const stableSetDriversView = useCallback((mode: ViewMode) => { void updateSettingsRef.current({ view_drivers: mode }); }, []);

  // ===== Обработчики библиотеки =====
  const refreshLibrary = async () => {
    try { setLibrary(await api.libraryList()); } catch (err) { pushError(lang, err); }
  };
  const openLibraryFolder = async () => {
    try { await api.openFolderInRustyfiles(library.dir || null); } catch (err) { pushError(lang, err); }
  };
  const runLibraryFile = async (file: LibraryFile) => {
    try { await api.libraryOpen(file.filename); } catch (err) { pushError(lang, err); }
  };
  const revealLibraryFile = async (file: LibraryFile) => {
    try { await api.libraryReveal(file.filename); } catch (err) { pushError(lang, err); }
  };
  const extractLibraryFile = async (file: LibraryFile) => {
    setExtracting(file.filename);
    try {
      const path = await api.libraryExtract(file.filename);
      pushToast('success', t(lang, 'toast.libExtracted'), t(lang, 'library.extracted', { path }));
      await refreshLibrary();
    } catch (err) {
      pushError(lang, err);
    } finally {
      setExtracting(null);
    }
  };
  const resetLibraryDir = async () => {
    try {
      const listing = await api.librarySetDir(null);
      setLibrary(listing);
      setLibraryOverride(null);
    } catch (err) {
      pushError(lang, err);
    }
  };
  const confirmModal = async () => {
    if (!confirm) return;
    // Защита в глубину: массовое удаление во внешней папке запрещено даже при прямом вызове.
    if (confirm.type === 'deleteAll' && libraryOverride) {
      pushToast('warning', t(lang, 'library.deleteAll'), t(lang, 'library.deleteAllDisabledHint'));
      setConfirm(null);
      return;
    }
    try {
      if (confirm.type === 'deleteFile') {
        setLibrary(await api.libraryDelete(confirm.file.filename));
        pushToast('success', t(lang, 'toast.libDeleted'), confirm.file.filename);
      } else {
        setLibrary(await api.libraryDeleteAll());
        pushToast('success', t(lang, 'toast.libDeletedAll'));
      }
    } catch (err) {
      pushError(lang, err);
    } finally {
      setConfirm(null);
    }
  };

  // ===== Обработчики загрузок =====
  const pauseJob = (id: string) => {
    void downloadsStore.pauseJob(id).catch((err) => pushError(lang, err));
  };
  const resumeJob = (id: string) => {
    void downloadsStore.resumeJob(id).catch((err) => pushError(lang, err));
  };
  const cancelJob = (id: string) => {
    void downloadsStore.cancelJob(id).catch((err) => pushError(lang, err));
  };
  const pauseItem = (item: ItemView) => {
    const job = downloadsStore.getJobs().find((j) => j.item_id === item.id && ['queued', 'downloading'].includes(j.state));
    if (job) pauseJob(job.id);
  };
  const resumeItem = (item: ItemView) => {
    const job = downloadsStore.getJobs().find((j) => j.item_id === item.id && j.state === 'paused');
    if (job) resumeJob(job.id);
    else void handleDownload(item);
  };
  const openJob = async (job: DownloadJobView) => {
    try {
      if (job.file_path && !job.filename.toLowerCase().endsWith('.msi')) await api.openPath(job.file_path);
      else await api.libraryOpen(job.filename);
    } catch (err) {
      pushError(lang, err);
    }
  };
  const revealJob = async (job: DownloadJobView) => {
    try { await api.libraryReveal(job.filename); } catch (err) { pushError(lang, err); }
  };
  const retryJob = (job: DownloadJobView) => {
    if (!job.item_id) return;
    const item = [...programs, ...drivers].find((i) => i.id === job.item_id);
    if (item) void handleDownload(item);
  };
  const followHyper = async (gid: string) => {
    try { await api.followHyperdownload(gid); } catch (err) { pushError(lang, err); }
  };

  // ===== Обработчики новостей и обновлений =====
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
  const checkUpdate = async () => {
    setCheckingUpdate(true);
    try {
      const info = await api.checkAppUpdate();
      setAppUpdate(info);
      if (info.available) {
        promptedUpdates.current.add(info.latest_version);
        setUpdateModalOpen(true);
      }
    } catch (err) {
      pushError(lang, err);
    } finally {
      setCheckingUpdate(false);
    }
  };
  const downloadUpdate = async () => {
    if (updateBusy) return;
    setUpdateBusy(true);
    setUpdatePath(null);
    updatePathVersionRef.current = null;
    setUpdateProgress({ received: 0, total: appUpdate?.asset_size ?? null, state: 'downloading' });
    try {
      const path = await api.downloadAppUpdate();
      updatePathVersionRef.current = appUpdate?.latest_version ?? null;
      setUpdatePath(path);
    } catch (err) {
      setUpdateBusy(false);
      // Отмену пользователем показываем нейтральным тостом, без красной ошибки.
      if (isUpdateDownloadCancelled(errorText(err)) || isAppUpdateCancelState(`error: ${errorText(err)}`)) {
        pushToast('info', t(lang, 'update.title'), t(lang, 'settings.updateCancelled'));
      } else {
        pushError(lang, err);
      }
    } finally {
      setUpdateBusy(false);
    }
  };
  const installUpdate = async () => {
    if (!updatePath || updateBusy) return;
    setUpdateBusy(true);
    try {
      // При успешном запуске установщика приложение завершится само.
      await api.installAppUpdate(updatePath);
    } catch (err) {
      setUpdateBusy(false);
      pushError(lang, err);
    }
  };
  // Клик по системному уведомлению о новой версии UTILHELP: скачать и сразу установить.
  const runSelfUpdate = async () => {
    if (selfUpdateRunningRef.current) return;
    selfUpdateRunningRef.current = true;
    const l = settingsRef.current?.language ?? 'ru';
    try {
      let info = appUpdate;
      if (!info || !info.available) {
        info = await api.checkAppUpdate();
        setAppUpdate(info);
      }
      if (!info.available) {
        setUpdateModalOpen(false);
        if (info.error) pushError(l, info.error);
        return;
      }
      setUpdateModalOpen(true);
      setUpdateBusy(true);
      let pathToInstall: string;
      if (updatePath && updatePathVersionRef.current === info.latest_version) {
        // Уже скачанный установщик именно этой версии — сразу запускаем установку.
        pathToInstall = updatePath;
      } else {
        setUpdatePath(null);
        updatePathVersionRef.current = null;
        setUpdateProgress({ received: 0, total: info.asset_size ?? null, state: 'downloading' });
        pathToInstall = await api.downloadAppUpdate();
        updatePathVersionRef.current = info.latest_version;
        setUpdatePath(pathToInstall);
      }
      setUpdateBusy(true);
      await api.installAppUpdate(pathToInstall);
    } catch (err) {
      setUpdateBusy(false);
      setUpdateModalOpen(false);
      if (isUpdateDownloadCancelled(errorText(err)) || isAppUpdateCancelState(`error: ${errorText(err)}`)) {
        pushToast('info', t(l, 'update.title'), t(l, 'settings.updateCancelled'));
      } else {
        pushError(l, err);
      }
    } finally {
      selfUpdateRunningRef.current = false;
    }
  };
  selfUpdateRef.current = () => { void runSelfUpdate(); };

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
                onCheckUpdate={() => void checkUpdate()}
                onShowUpdate={() => setUpdateModalOpen(true)}
                onDownloadUpdate={() => void downloadUpdate()}
                onInstallUpdate={() => void installUpdate()}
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
          onDownload={() => void downloadUpdate()}
          onInstall={() => void installUpdate()}
          onOpenRelease={() => void openUrl(appUpdate.release_url)}
          onLater={() => setUpdateModalOpen(false)}
        />
      )}
    </div>
  );
}
