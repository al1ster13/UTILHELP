import { useSyncExternalStore } from 'react';
import { api } from './api';
import type { DownloadJobView } from './types';

const ACTIVE_STATES = new Set(['queued', 'downloading', 'paused']);
const FINAL_STATES = new Set(['completed', 'cancelled', 'error']);

export interface DownloadSummary {
  /** Число активных/приостановленных загрузок (для бейджа в шапке). */
  activeCount: number;
  /** Состояние загрузки по id элемента каталога: queued | downloading | paused. */
  itemStates: Record<string, string>;
}

let jobsSnapshot: DownloadJobView[] = [];
let summarySnapshot: DownloadSummary = { activeCount: 0, itemStates: {} };
const listeners = new Set<() => void>();

function sameItemStates(a: Record<string, string>, b: Record<string, string>): boolean {
  const aKeys = Object.keys(a);
  const bKeys = Object.keys(b);
  if (aKeys.length !== bKeys.length) return false;
  for (const key of aKeys) {
    if (a[key] !== b[key]) return false;
  }
  return true;
}

function publish(nextJobs: DownloadJobView[]) {
  jobsSnapshot = nextJobs;
  let activeCount = 0;
  const itemStates: Record<string, string> = {};
  for (const job of nextJobs) {
    if (!ACTIVE_STATES.has(job.state)) continue;
    activeCount += 1;
    if (job.item_id) itemStates[job.item_id] = job.state;
  }
  // Сводка меняется только при смене состояния/состава загрузок, но не на каждом прогрессе.
  if (activeCount !== summarySnapshot.activeCount || !sameItemStates(itemStates, summarySnapshot.itemStates)) {
    summarySnapshot = { activeCount, itemStates };
  }
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

const getJobs = () => jobsSnapshot;
const getSummary = () => summarySnapshot;

/**
 * Можно ли принять входящий `job` поверх текущего `prev`.
 * Защищает от гонки поздних ответов pause/resume/cancel и событий прогресса со старым state:
 * completed и cancelled не откатываются на активные состояния (кроме явного resumeJob).
 */
export function shouldAcceptJobUpdate(
  prev: DownloadJobView,
  incoming: DownloadJobView,
  allowRestart = false,
): boolean {
  if (FINAL_STATES.has(prev.state) && ACTIVE_STATES.has(incoming.state)) {
    // completed не перезапускается никогда; cancelled/error — только при явном resumeJob.
    if (!allowRestart || prev.state === 'completed') return false;
  }
  // Событие прогресса, отправленное до паузы, не должно снимать паузу с тем же объёмом данных.
  if (prev.state === 'paused' && incoming.state === 'downloading' && incoming.received <= prev.received) {
    return false;
  }
  return true;
}

function upsertInto(current: DownloadJobView[], job: DownloadJobView, allowRestart: boolean): DownloadJobView[] | null {
  const index = current.findIndex((item) => item.id === job.id);
  const next = current.slice();
  if (index === -1) {
    next.push(job);
    return next;
  }
  if (!shouldAcceptJobUpdate(current[index], job, allowRestart)) return null;
  next[index] = job;
  return next;
}

/**
 * Внешнее хранилище загрузок: прогресс обновляет только подписчиков useJobs (трей),
 * а App и каталог подписаны на сводку useDownloadSummary и не перерисовываются на каждом байте.
 */
export const downloadsStore = {
  subscribe,
  getJobs,
  getSummary,
  replace(next: DownloadJobView[]) {
    publish(next.slice());
  },
  upsert(job: DownloadJobView) {
    const next = upsertInto(jobsSnapshot, job, false);
    if (next) publish(next);
  },
  /** Явное продолжение пользователем: разрешает переход из error/cancelled/paused в очередь/загрузку. */
  async resumeJob(id: string): Promise<void> {
    const job = await api.resumeDownload(id);
    if (job) {
      const next = upsertInto(jobsSnapshot, job, true);
      if (next) publish(next);
    }
  },
  async pauseJob(id: string): Promise<void> {
    const job = await api.pauseDownload(id);
    if (job) {
      // Ответ pause не должен перетирать уже пришедшую отмену или завершение.
      const next = upsertInto(jobsSnapshot, job, false);
      if (next) publish(next);
    }
  },
  async cancelJob(id: string): Promise<void> {
    const job = await api.cancelDownload(id);
    // Ядро возвращает view, собранный до срабатывания токена отмены (state="downloading"):
    // если событие cancelled уже пришло — upsert проигнорирует старый активный статус.
    if (job) {
      const next = upsertInto(jobsSnapshot, job, false);
      if (next) publish(next);
    }
  },
};

export function useJobs(): DownloadJobView[] {
  return useSyncExternalStore(subscribe, getJobs, getJobs);
}

export function useDownloadSummary(): DownloadSummary {
  return useSyncExternalStore(subscribe, getSummary, getSummary);
}
