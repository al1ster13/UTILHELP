import type { Dispatch, SetStateAction } from 'react';
import { api } from '../lib/api';
import { downloadsStore } from '../lib/downloadsStore';
import type { SettingsQueue } from '../lib/settingsQueue';
import type {
  AppSettings,
  Bootstrap,
  CatalogMeta,
  CatalogProgress,
  CategoryDef,
  DriverUpdaterState,
  ItemView,
  Lang,
  LibraryListing,
  NewsFeed,
  PathsInfo,
  ScanReport,
  TagDef,
  ToolsStatus,
} from '../lib/types';
import { EMPTY_DRIVER_UPDATER } from '../lib/appDefaults';

interface BootstrapDeps {
  settingsRef: { current: AppSettings | null };
  setSettings: Dispatch<SetStateAction<AppSettings | null>>;
  settingsQueue: SettingsQueue;
  settingsSeq: { current: number };
  confirmedAutostartRef: { current: boolean | null };
  favoritesSeq: { current: number };
  newsSeq: { current: number };
  driverUpdaterRef: { current: DriverUpdaterState };
  driverStateSeq: { current: number };
  driverJobWasRunning: { current: boolean };
  setDriverUpdater: Dispatch<SetStateAction<DriverUpdaterState>>;
  setPrograms: Dispatch<SetStateAction<ItemView[]>>;
  setDrivers: Dispatch<SetStateAction<ItemView[]>>;
  setScan: Dispatch<SetStateAction<ScanReport>>;
  setLibrary: Dispatch<SetStateAction<LibraryListing>>;
  setLibraryOverride: Dispatch<SetStateAction<string | null>>;
  setNews: Dispatch<SetStateAction<NewsFeed>>;
  setTools: Dispatch<SetStateAction<ToolsStatus>>;
  setAppUpdate: Dispatch<SetStateAction<import('../lib/types').AppUpdateInfo | null>>;
  setCatalogProgress: Dispatch<SetStateAction<CatalogProgress>>;
  setCatalogMeta: Dispatch<SetStateAction<CatalogMeta>>;
  setCatalogCategories: Dispatch<SetStateAction<CategoryDef[]>>;
  setCatalogTags: Dispatch<SetStateAction<TagDef[]>>;
  setBooted: Dispatch<SetStateAction<boolean>>;
  setAppVersion: Dispatch<SetStateAction<string>>;
  setPaths: Dispatch<SetStateAction<PathsInfo>>;
  bootedRef: { current: boolean };
  pushError: (l: Lang, err: unknown) => void;
}

export function useBootstrap(deps: BootstrapDeps) {
  const {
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
  } = deps;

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

  const reloadBootstrap = async (
    seq?: number,
    settingsSeqAtRequest?: number,
    favoritesSeqAtRequest?: number,
    newsSeqAtRequest?: number,
  ) => {
    const driverSeq = seq ?? driverStateSeq.current;
    const sSeq = settingsSeqAtRequest ?? settingsSeq.current;
    const fSeq = favoritesSeqAtRequest ?? favoritesSeq.current;
    const nSeq = newsSeqAtRequest ?? newsSeq.current;
    try {
      const b = await api.bootstrap();
      applyBootstrap(b, driverSeq, sSeq, fSeq, nSeq);
      return b;
    } catch (err) {
      pushError(settingsRef.current?.language ?? 'ru', err);
      return null;
    }
  };

  return { bootedRef, applyBootstrap, reloadBootstrap };
}
