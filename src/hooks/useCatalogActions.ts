import { useRef, useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { api } from '../lib/api';
import { downloadsStore } from '../lib/downloadsStore';
import { humanizeError } from '../lib/errors';
import { localized, t } from '../lib/i18n';
import { applyCatalogItemProgress } from '../lib/itemProgress';
import { manualDownloadUrl } from '../lib/manualDownload';
import type { SettingsQueue } from '../lib/settingsQueue';
import type {
  AppEvent,
  AppSettings,
  Bootstrap,
  CatalogMeta,
  CatalogProgress,
  CategoryDef,
  ItemView,
  Lang,
  TagDef,
  ToastLevel,
} from '../lib/types';
import { EMPTY_CATALOG_META } from '../lib/appDefaults';

interface CatalogActionsDeps {
  programs: ItemView[];
  drivers: ItemView[];
  setPrograms: Dispatch<SetStateAction<ItemView[]>>;
  setDrivers: Dispatch<SetStateAction<ItemView[]>>;
  refreshing: boolean;
  setRefreshing: Dispatch<SetStateAction<boolean>>;
  settingsRef: { current: AppSettings | null };
  setSettings: Dispatch<SetStateAction<AppSettings | null>>;
  settingsQueue: SettingsQueue;
  onReloadBootstrap: (seq?: number, sSeq?: number, fSeq?: number, nSeq?: number) => Promise<Bootstrap | null>;
  pushToast: (level: ToastLevel, title: string, message?: string, details?: string, force?: boolean) => void;
  pushError: (l: Lang, err: unknown, titleKey?: string, level?: ToastLevel) => void;
  setDrawerId: Dispatch<SetStateAction<{ kind: 'program' | 'driver'; id: string } | null>>;
  setTrayOpen: Dispatch<SetStateAction<boolean>>;
  setHyperHandoff: Dispatch<SetStateAction<{ gid: string; name: string } | null>>;
}

export function useCatalogActions({
  programs,
  drivers,
  setPrograms,
  setDrivers,
  refreshing,
  setRefreshing,
  settingsRef,
  setSettings,
  settingsQueue,
  onReloadBootstrap,
  pushToast,
  pushError,
  setDrawerId,
  setTrayOpen,
  setHyperHandoff,
}: CatalogActionsDeps) {
  const [catalogProgress, setCatalogProgress] = useState<CatalogProgress>({ running: false, done: 0, total: 0 });
  const [catalogMeta, setCatalogMeta] = useState<CatalogMeta>(EMPTY_CATALOG_META);
  const [catalogCategories, setCatalogCategories] = useState<CategoryDef[]>([]);
  const [catalogTags, setCatalogTags] = useState<TagDef[]>([]);
  const [startingIds, setStartingIds] = useState<Set<string>>(new Set());
  const startingIdsRef = useRef<Set<string>>(new Set());
  const singleResolveRef = useRef(false);
  const favoritesSeq = useRef(0);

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
      await onReloadBootstrap();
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
        const job = res.job;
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
      await onReloadBootstrap();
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

  const handleCatalogEvent = (event: AppEvent): boolean => {
    const l = settingsRef.current?.language ?? 'ru';
    switch (event.type) {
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
        return true;
      }
      case 'catalog_finished':
        if (singleResolveRef.current && event.total <= 1) {
          void onReloadBootstrap();
          return true;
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
        void onReloadBootstrap();
        return true;
      case 'catalog_reloaded':
        void onReloadBootstrap();
        return true;
      default:
        return false;
    }
  };

  return {
    catalogProgress,
    setCatalogProgress: setCatalogProgress as Dispatch<SetStateAction<CatalogProgress>>,
    catalogMeta,
    setCatalogMeta: setCatalogMeta as Dispatch<SetStateAction<CatalogMeta>>,
    catalogCategories,
    setCatalogCategories: setCatalogCategories as Dispatch<SetStateAction<CategoryDef[]>>,
    catalogTags,
    setCatalogTags: setCatalogTags as Dispatch<SetStateAction<TagDef[]>>,
    startingIds,
    favoritesSeq,
    singleResolveRef,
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
  };
}
