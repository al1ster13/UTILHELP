import { useRef, useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { api, errorText } from '../lib/api';
import { isAppUpdateCancelState } from '../lib/backendI18n';
import { t } from '../lib/i18n';
import { isUpdateDownloadCancelled } from '../lib/settingsHelpers';
import type { AppEvent, AppSettings, AppUpdateInfo, Lang, ToastLevel } from '../lib/types';

interface AppUpdateFlowDeps {
  settingsRef: { current: AppSettings | null };
  pushToast: (level: ToastLevel, title: string, message?: string, details?: string, force?: boolean) => void;
  pushError: (l: Lang, err: unknown, titleKey?: string, level?: ToastLevel) => void;
}

export function useAppUpdateFlow({ settingsRef, pushToast, pushError }: AppUpdateFlowDeps) {
  const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateBusy, setUpdateBusy] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<{ received: number; total: number | null; state: string }>({ received: 0, total: null, state: '' });
  const [updatePath, setUpdatePath] = useState<string | null>(null);
  const [updateModalOpen, setUpdateModalOpen] = useState(false);
  const promptedUpdates = useRef<Set<string>>(new Set());
  const updatePathVersionRef = useRef<string | null>(null);
  const selfUpdateRef = useRef<() => void>(() => {});
  const selfUpdateRunningRef = useRef(false);

  // Обработчик событий app_update / app_update_progress из единой подписки onAppEvent в App.
  const handleAppUpdateEvent = (event: AppEvent): boolean => {
    const l = settingsRef.current?.language ?? 'ru';
    switch (event.type) {
      case 'app_update':
        setAppUpdate(event.info);
        if (event.info.available && !promptedUpdates.current.has(event.info.latest_version)) {
          promptedUpdates.current.add(event.info.latest_version);
          setUpdateModalOpen(true);
        }
        return true;
      case 'app_update_progress':
        if (isAppUpdateCancelState(event.state)) {
          // Отмена пользователем — штатное завершение: снимаем busy, state оставляем с текстом отмены,
          // чтобы SettingsPage (isUpdateDownloadCancelled) показал нейтральный статус вместо ошибки.
          setUpdateProgress({ received: 0, total: event.total ?? null, state: event.state });
          setUpdateBusy(false);
          pushToast('info', t(l, 'update.title'), t(l, 'settings.updateCancelled'));
          return true;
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
        return true;
      default:
        return false;
    }
  };

  const checkUpdate = async (uiLang: Lang) => {
    setCheckingUpdate(true);
    try {
      const info = await api.checkAppUpdate();
      setAppUpdate(info);
      if (info.available) {
        promptedUpdates.current.add(info.latest_version);
        setUpdateModalOpen(true);
      }
    } catch (err) {
      pushError(uiLang, err);
    } finally {
      setCheckingUpdate(false);
    }
  };
  const downloadUpdate = async (uiLang: Lang) => {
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
        pushToast('info', t(uiLang, 'update.title'), t(uiLang, 'settings.updateCancelled'));
      } else {
        pushError(uiLang, err);
      }
    } finally {
      setUpdateBusy(false);
    }
  };
  const installUpdate = async (uiLang: Lang) => {
    if (!updatePath || updateBusy) return;
    setUpdateBusy(true);
    try {
      // При успешном запуске установщика приложение завершится само.
      await api.installAppUpdate(updatePath);
    } catch (err) {
      setUpdateBusy(false);
      pushError(uiLang, err);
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

  return {
    appUpdate,
    setAppUpdate: setAppUpdate as Dispatch<SetStateAction<AppUpdateInfo | null>>,
    checkingUpdate,
    updateBusy,
    updateProgress,
    updatePath,
    updateModalOpen,
    setUpdateModalOpen: setUpdateModalOpen as Dispatch<SetStateAction<boolean>>,
    selfUpdateRef,
    handleAppUpdateEvent,
    checkUpdate,
    downloadUpdate,
    installUpdate,
    runSelfUpdate,
  };
}
