import { beforeEach, describe, expect, it } from 'vitest';
import { downloadsStore } from './downloadsStore';
import type { DownloadJobView } from './types';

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
  beforeEach(() => downloadsStore.replace([]));

  it('не меняет объект сводки при обновлении только прогресса', () => {
    downloadsStore.replace([job({ id: 'j1', received: 10 })]);
    const first = downloadsStore.getSummary();
    expect(first).toEqual({ activeCount: 1, itemStates: { app: 'downloading' } });

    downloadsStore.upsert(job({ id: 'j1', received: 50, speed_bps: 1000 }));
    expect(downloadsStore.getSummary()).toBe(first);
    expect(downloadsStore.getJobs()[0].received).toBe(50);
  });

  it('обновляет сводку при смене состояния загрузки', () => {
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

  it('не учитывает в сводке завершённые и отменённые загрузки без item_id', () => {
    downloadsStore.replace([
      job({ id: 'url', item_id: null, state: 'downloading' }),
      job({ id: 'done', item_id: 'other', state: 'completed' }),
    ]);
    expect(downloadsStore.getSummary()).toEqual({ activeCount: 1, itemStates: {} });
  });
});
