import { describe, expect, it, vi } from 'vitest';
import type { AppSettings } from './types';
import { createSettingsQueue } from './settingsQueue';

function makeSettings(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    version: 1,
    language: 'ru',
    theme: 'dark',
    palette: 'obsidian',
    mica: false,
    backdrop: 'none',
    reduce_motion: false,
    downloads_dir: 'C:/Downloads',
    view_programs: 'grid',
    view_drivers: 'grid',
    view_library: 'grid',
    favorites: [],
    auto_scan: true,
    scan_interval_minutes: 60,
    auto_catalog_refresh: true,
    catalog_ttl_hours: 24,
    auto_check_updates: true,
    auto_install_after_download: false,
    notifications_enabled: true,
    notification_sounds: true,
    close_to_tray: true,
    autostart: false,
    background_update_check: true,
    download_engine: 'builtin',
    max_concurrent_downloads: 3,
    rustyfiles_path: '',
    hyperdownload_path: '',
    server_url: 'https://utilhelp.ru',
    ...overrides,
  };
}

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const flush = async () => {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
};

describe('SettingsQueue', () => {
  it('схлопывает быстрые правки одного поля и отправляет save строго по очереди', async () => {
    const calls: AppSettings[] = [];
    const pending: Array<Deferred<AppSettings>> = [];
    const save = vi.fn((s: AppSettings) => {
      calls.push(s);
      const d = deferred<AppSettings>();
      pending.push(d);
      return d.promise;
    });
    const updates: AppSettings[] = [];
    const q = createSettingsQueue({ save, onUpdate: (s) => updates.push(s) });
    q.setBase(makeSettings({ palette: 'obsidian' }));

    q.apply({ palette: 'nord' });
    q.apply({ palette: 'dracula' });

    // Первый save стартовал синхронно снимком confirmed + batchPatch ('nord'), второй ещё НЕ стартовал.
    expect(save).toHaveBeenCalledTimes(1);
    expect(calls[0].palette).toBe('nord');
    expect(q.current?.palette).toBe('dracula');

    pending[0].resolve(makeSettings({ palette: 'nord' }));
    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(2));
    expect(calls[1].palette).toBe('dracula');

    pending[1].resolve(makeSettings({ palette: 'dracula' }));
    await vi.waitFor(() => expect(q.hasPending).toBe(false));
    expect(save).toHaveBeenCalledTimes(2);
    expect(q.current?.palette).toBe('dracula');
    expect(q.confirmed?.palette).toBe('dracula');
    expect(updates.at(-1)?.palette).toBe('dracula');
  });

  it('не даёт старому запросу перезаписать новое значение на сервере (порядок записи = порядку кликов)', async () => {
    const disk: string[] = [];
    let releaseFirst!: () => void;
    const firstGate = new Promise<void>((res) => { releaseFirst = res; });
    const save = vi.fn(async (s: AppSettings) => {
      if (disk.length === 0) await firstGate;
      disk.push(s.palette);
      return makeSettings({ palette: s.palette });
    });
    const q = createSettingsQueue({ save });
    q.setBase(makeSettings({ palette: 'obsidian' }));

    q.apply({ palette: 'nord' });
    q.apply({ palette: 'dracula' });
    expect(save).toHaveBeenCalledTimes(1);

    // Медленный первый ответ разрешаем ПОСЛЕ второго клика.
    releaseFirst();
    await vi.waitFor(() => expect(q.hasPending).toBe(false));
    expect(disk).toEqual(['nord', 'dracula']);
    expect(q.current?.palette).toBe('dracula');
  });

  it('при ошибке пакета A откатывает только поля A, а параллельный патч B другого поля не трогает', async () => {
    const calls: AppSettings[] = [];
    const pending: Array<Deferred<AppSettings>> = [];
    const onError = vi.fn();
    const save = vi.fn((s: AppSettings) => {
      calls.push(s);
      const d = deferred<AppSettings>();
      pending.push(d);
      return d.promise;
    });
    const q = createSettingsQueue({ save, onError });
    q.setBase(makeSettings({ palette: 'obsidian', language: 'ru' }));

    q.apply({ palette: 'nord' });
    q.apply({ language: 'en' });
    expect(q.current).toMatchObject({ palette: 'nord', language: 'en' });

    pending[0].reject(new Error('disk full'));
    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(2));

    expect(q.current?.palette).toBe('obsidian');
    expect(q.current?.language).toBe('en');
    expect(calls[1].palette).toBe('obsidian');
    expect(calls[1].language).toBe('en');
    expect(onError).toHaveBeenCalledTimes(1);

    pending[1].resolve(makeSettings({ palette: 'obsidian', language: 'en' }));
    await vi.waitFor(() => expect(q.hasPending).toBe(false));
    expect(q.current).toMatchObject({ palette: 'obsidian', language: 'en' });
    expect(q.confirmed).toMatchObject({ palette: 'obsidian', language: 'en' });
  });

  it('при ошибке пакета A не откатывает повторно изменённое пользователем поле (значение B уходит на сервер)', async () => {
    const calls: AppSettings[] = [];
    const pending: Array<Deferred<AppSettings>> = [];
    const save = vi.fn((s: AppSettings) => {
      calls.push(s);
      const d = deferred<AppSettings>();
      pending.push(d);
      return d.promise;
    });
    const q = createSettingsQueue({ save });
    q.setBase(makeSettings({ palette: 'obsidian' }));

    q.apply({ palette: 'a' });
    q.apply({ palette: 'b' });
    pending[0].reject(new Error('fail'));

    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(2));
    expect(q.current?.palette).toBe('b');
    expect(calls[1].palette).toBe('b');

    pending[1].resolve(makeSettings({ palette: 'b' }));
    await vi.waitFor(() => expect(q.hasPending).toBe(false));
    expect(q.current?.palette).toBe('b');
    expect(q.confirmed?.palette).toBe('b');
  });

  it('setBase (приход bootstrap во время полёта) не затирает локальные несохранённые правки', async () => {
    const d = deferred<AppSettings>();
    const save = vi.fn(() => d.promise);
    const q = createSettingsQueue({ save });
    q.setBase(makeSettings({ palette: 'obsidian', language: 'ru', reduce_motion: false }));

    q.apply({ palette: 'nord' });
    q.apply({ reduce_motion: true }); // лежит в pendingPatch

    q.setBase(makeSettings({ palette: 'server-stale', language: 'en', reduce_motion: false, downloads_dir: 'D:/New' }));
    expect(q.current?.palette).toBe('nord');
    expect(q.current?.reduce_motion).toBe(true);
    // Нетронутые сервером поля обновляются из свежего снапшота.
    expect(q.current?.language).toBe('en');
    expect(q.current?.downloads_dir).toBe('D:/New');

    d.resolve(makeSettings({ palette: 'nord', language: 'en', reduce_motion: false, downloads_dir: 'D:/New' }));
    await flush();
    q.setBase(makeSettings({ palette: 'after-all', reduce_motion: false }));
    expect(q.current?.palette).toBe('after-all');
  });

  it('mergeSaved сохраняет внешнее избранное при ответах сервера', async () => {
    let currentFavs = ['a'];
    const save = vi.fn(async (s: AppSettings) => ({ ...s }));
    const q = createSettingsQueue({
      save,
      mergeSaved: (saved) => ({ ...saved, favorites: currentFavs }),
    });
    q.setBase(makeSettings({ favorites: ['a'] }));
    currentFavs = ['a', 'b'];
    q.apply({ language: 'en' });
    await vi.waitFor(() => expect(q.hasPending).toBe(false));
    expect(q.current?.favorites).toEqual(['a', 'b']);
    expect(q.confirmed?.favorites).toEqual(['a', 'b']);
  });
});
