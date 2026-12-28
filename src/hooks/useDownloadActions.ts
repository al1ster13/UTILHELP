import { useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { api } from '../lib/api';
import { downloadsStore } from '../lib/downloadsStore';
import { humanizeError } from '../lib/errors';
import { t } from '../lib/i18n';
import { playChime } from '../lib/sound';
import type { AppEvent, AppSettings, DownloadJobView, ItemView, Lang, ToastLevel } from '../lib/types';

interface DownloadActionsDeps {
  lang: Lang;
  programs: ItemView[];
  drivers: ItemView[];
  settingsRef: { current: AppSettings | null };
  onDownloadItem: (item: ItemView) => Promise<void>;
  pushToast: (level: ToastLevel, title: string, message?: string, details?: string, force?: boolean) => void;
  pushError: (l: Lang, err: unknown, titleKey?: string, level?: ToastLevel) => void;
}

export function useDownloadActions({
  lang,
  programs,
  drivers,
  settingsRef,
  onDownloadItem,
  pushToast,
  pushError,
}: DownloadActionsDeps) {
  const [hyperHandoff, setHyperHandoff] = useState<{ gid: string; name: string } | null>(null);
  const [trayOpen, setTrayOpen] = useState(false);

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
    else void onDownloadItem(item);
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
    if (item) void onDownloadItem(item);
  };
  const followHyper = async (gid: string) => {
    try { await api.followHyperdownload(gid); } catch (err) { pushError(lang, err); }
  };

  const handleDownloadEvent = (event: AppEvent): boolean => {
    const l = settingsRef.current?.language ?? 'ru';
    switch (event.type) {
      case 'download_progress':
        downloadsStore.upsert(event.job);
        return true;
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
        return true;
      }
      default:
        return false;
    }
  };

  return {
    hyperHandoff,
    setHyperHandoff: setHyperHandoff as Dispatch<SetStateAction<{ gid: string; name: string } | null>>,
    trayOpen,
    setTrayOpen: setTrayOpen as Dispatch<SetStateAction<boolean>>,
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
  };
}
