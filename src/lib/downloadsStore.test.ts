import { beforeEach, describe, expect, it, vi } from 'vitest';
import { api } from './api';
import { downloadsStore } from './downloadsStore';
import type { DownloadJobView } from './types';

vi.mock('./api', () => ({
  api: {
    pauseDownload: vi.fn(),
    resumeDownload: vi.fn(),
    cancelDownload: vi.fn(),
  },
}));

function job(overrides: Partial<DownloadJobView> & { id: string }): DownloadJobView {
  const { id, ...rest } = overrides;
  return {
    id,
    item_id: 'app',
    name: 'App',
    filename: 'app.exe',
    state: 'downloading',
    received: 0,
    total: 100,
    speed_bps: 0,
    ...rest,
  };
}

describe('downloadsStore', () => {
  beforeEach(() => {
    vi.resetAllMocks();
    downloadsStore.replace([]);
  });

  it('сохраняет сводку при обновлении прогресса и пересчитывает её только при смене состояния', () => {
    downloadsStore.replace([job({ id: 'j1', received: 10 })]);
    const first = downloadsStore.getSummary();
    expect(first).toEqual({ activeCount: 1, itemStates: { app: 'downloading' } });

    downloadsStore.upsert(job({ id: 'j1', received: 50, speed_bps: 1000 }));
    expect(downloadsStore.getSummary()).toBe(first);
    expect(downloadsStore.getJobs()[0].received).toBe(50);
  });

  it('пересчитывает сводку при смене состояния загрузки', () => {
    downloadsStore.replace([job({ id: 'j1', state: 'downloading' })]);
    const first = downloadsStore.getSummary();

    downloadsStore.upsert(job({ id: 'j1', state: 'paused' }));
    const paused = downloadsStore.getSummary();
    expect(paused).not.toBe(first);
    expect(paused.itemStates).toEqual({ app: 'paused' });
    expect(paused.activeCount).toBe(1);

    downloadsStore.upsert(job({ id: 'j1', state: 'completed' }));
    expect(downloadsStore.getSummary()).toEqual({ activeCount: 0, itemStates: {} });
  });

  it('не учитывает в сводке неактивные и не связанные с каталогом задания по item_id', () => {
    downloadsStore.replace([
      job({ id: 'url', item_id: null, state: 'downloading' }),
      job({ id: 'done', item_id: 'other', state: 'completed' }),
    ]);
    expect(downloadsStore.getSummary()).toEqual({ activeCount: 1, itemStates: {} });
  });

  it('completed не откатывается на downloading через upsert', () => {
    downloadsStore.replace([job({ id: 'j1', state: 'completed', received: 100 })]);
    downloadsStore.upsert(job({ id: 'j1', state: 'downloading', received: 40 }));
    expect(downloadsStore.getJobs()[0].state).toBe('completed');
    expect(downloadsStore.getJobs()[0].received).toBe(100);
  });

  it('cancelled не откатывается на downloading ни через upsert, ни через ответ cancelJob', async () => {
    downloadsStore.replace([job({ id: 'j1', state: 'downloading', received: 30 })]);
    // Ответ cancelDownload приходит позже и несёт старый state.
    vi.mocked(api.cancelDownload).mockResolvedValue(job({ id: 'j1', state: 'downloading', received: 30 }));

    const pending = downloadsStore.cancelJob('j1');
    // Пока ждём ответ — пришло событие cancelled от ядра.
    downloadsStore.upsert(job({ id: 'j1', state: 'cancelled', received: 35 }));
    await pending;

    expect(downloadsStore.getJobs()[0].state).toBe('cancelled');
    downloadsStore.upsert(job({ id: 'j1', state: 'queued', received: 35 }));
    expect(downloadsStore.getJobs()[0].state).toBe('cancelled');
  });

  it('pauseJob не перетирает уже пришедшее событие completed/cancelled', async () => {
    downloadsStore.replace([job({ id: 'j1', state: 'downloading' })]);
    vi.mocked(api.pauseDownload).mockResolvedValue(job({ id: 'j1', state: 'paused' }));
    const pending = downloadsStore.pauseJob('j1');
    downloadsStore.upsert(job({ id: 'j1', state: 'cancelled' }));
    await pending;
    expect(downloadsStore.getJobs()[0].state).toBe('cancelled');
  });

  it('resumeJob из error/cancelled переводит задание в queued, а обычный upsert — нет', async () => {
    downloadsStore.replace([job({ id: 'j1', state: 'error' })]);
    downloadsStore.upsert(job({ id: 'j1', state: 'queued' }));
    expect(downloadsStore.getJobs()[0].state).toBe('error');

    vi.mocked(api.resumeDownload).mockResolvedValue(job({ id: 'j1', state: 'queued' }));
    await downloadsStore.resumeJob('j1');
    expect(downloadsStore.getJobs()[0].state).toBe('queued');

    downloadsStore.upsert(job({ id: 'j1', state: 'cancelled' }));
    vi.mocked(api.resumeDownload).mockResolvedValue(job({ id: 'j1', state: 'queued' }));
    await downloadsStore.resumeJob('j1');
    expect(downloadsStore.getJobs()[0].state).toBe('queued');
  });

  it('старое событие прогресса с downloading не снимает паузу при том же received', () => {
    downloadsStore.replace([job({ id: 'j1', state: 'paused', received: 50 })]);
    downloadsStore.upsert(job({ id: 'j1', state: 'downloading', received: 50 }));
    expect(downloadsStore.getJobs()[0].state).toBe('paused');
    downloadsStore.upsert(job({ id: 'j1', state: 'downloading', received: 60 }));
    expect(downloadsStore.getJobs()[0].state).toBe('downloading');
  });
});
