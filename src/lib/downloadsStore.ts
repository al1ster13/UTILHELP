import { useSyncExternalStore } from 'react';
import type { DownloadJobView } from './types';

const ACTIVE_STATES = new Set(['queued', 'downloading', 'paused']);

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
    const index = jobsSnapshot.findIndex((item) => item.id === job.id);
    const next = jobsSnapshot.slice();
    if (index === -1) next.push(job);
    else next[index] = job;
    publish(next);
  },
};

export function useJobs(): DownloadJobView[] {
  return useSyncExternalStore(subscribe, getJobs, getJobs);
}

export function useDownloadSummary(): DownloadSummary {
  return useSyncExternalStore(subscribe, getSummary, getSummary);
}
