import { describe, expect, it } from 'vitest';
import { humanizeError } from './errors';
import {
  DRIVER_ACTIVE_STATES,
  DRIVER_SUCCESS_STATES,
  DRIVER_TERMINAL_STATES,
  actionableDriverUpdateCount,
  actionableWuaItems,
  driverClassGroup,
  driverClassLabel,
  failedSelection,
  formatDriverWarning,
  isAllSelected,
  isItemChecked,
  isItemSelectable,
  isScanStale,
  jobStats,
  mergeItemWithJob,
  pruneSelection,
  reportCounts,
  selectableItems,
  successfulCatalogItemIds,
  toggleSelectAll,
  toggleSelected,
} from './driverUpdater';
import type {
  DriverScanReport,
  DriverUpdateItem,
  DriverUpdateJob,
  DriverUpdaterState,
  ItemView,
} from './types';

function makeItem(partial: Partial<DriverUpdateItem> & { id: string; source: string }): DriverUpdateItem {
  return {
    source_id: partial.id.replace(/^(wua|catalog):/, ''),
    name: `Item ${partial.id}`,
    provider: 'Test Provider',
    class: 'Display',
    version: '1.0.0',
    installed_version: null,
    date: '2026-12-01',
    size_bytes: 1024,
    kind: 'missing',
    description: null,
    requires_reboot: false,
    state: 'available',
    progress: 0,
    error: null,
    ...partial,
  };
}

function makeReport(
  items: DriverUpdateItem[] = [],
  scanned_at = '2026-12-20T10:00:00.000Z',
  warnings: string[] = [],
): DriverScanReport {
  return { scanned_at, installed_count: 12, items, warnings };
}

function makeJob(
  items: DriverUpdateItem[],
  options: { running?: boolean; id?: string; error?: string | null } = {},
): DriverUpdateJob {
  return {
    id: options.id ?? 'job-1',
    running: options.running ?? false,
    started_at: '2026-12-20T10:05:00.000Z',
    finished_at: options.running ? null : '2026-12-20T10:06:00.000Z',
    items,
    error: options.error ?? null,
  };
}

function makeState(
  report: DriverScanReport,
  job: DriverUpdateJob | null = null,
  scanning = false,
): DriverUpdaterState {
  return { report, job, scanning };
}

function makeCatalogView(id: string, update_available: boolean): ItemView {
  return {
    id,
    kind: 'driver',
    name: { ru: `Каталог ${id}`, en: `Catalog ${id}` },
    category: 'gpu_drivers',
    tags: [],
    publisher: null,
    homepage: null,
    description: { ru: '', en: '' },
    summary: null,
    license: null,
    icon: null,
    match: { names: [], exe: [] },
    sources: [],
    fallback: null,
    recommended_for: [],
    featured: false,
    keywords: [],
    hidden: false,
    updated_at: null,
    resolved: null,
    installed: { installed: true, version: '1.0.0' },
    update_available,
    favorite: false,
    recommended: false,
    resolving: false,
    discovery_error: null,
  };
}

describe('константы состояний', () => {
  it('относят успешные, активные и финальные состояния к правильным группам', () => {
    for (const state of ['installed', 'reboot_required', 'launched']) {
      expect(DRIVER_SUCCESS_STATES.has(state)).toBe(true);
      expect(DRIVER_TERMINAL_STATES.has(state)).toBe(true);
      expect(DRIVER_ACTIVE_STATES.has(state)).toBe(false);
    }
    for (const state of ['queued', 'downloading', 'downloaded', 'installing']) {
      expect(DRIVER_ACTIVE_STATES.has(state)).toBe(true);
      expect(DRIVER_SUCCESS_STATES.has(state)).toBe(false);
      expect(DRIVER_TERMINAL_STATES.has(state)).toBe(false);
    }
    expect(DRIVER_TERMINAL_STATES.has('error')).toBe(true);
    expect(DRIVER_SUCCESS_STATES.has('error')).toBe(false);
    expect(DRIVER_ACTIVE_STATES.has('available')).toBe(false);
    expect(DRIVER_TERMINAL_STATES.has('available')).toBe(false);
  });
});

describe('mergeItemWithJob', () => {
  const base = makeItem({ id: 'wua:1', source: 'windows_update' });

  it('возвращает исходный пункт, если задания нет или в нём нет совпадения по id', () => {
    expect(mergeItemWithJob(base, null)).toBe(base);
    const job = makeJob([makeItem({ id: 'wua:2', source: 'windows_update', state: 'installed', progress: 100 })]);
    expect(mergeItemWithJob(base, job)).toBe(base);
  });

  it('накладывает состояние, прогресс и ошибку пункта задания', () => {
    const jobItem = makeItem({
      id: 'wua:1',
      source: 'windows_update',
      state: 'error',
      progress: 45,
      error: 'Не удалось установить драйвер',
    });
    const merged = mergeItemWithJob(base, makeJob([jobItem]));
    expect(merged.state).toBe('error');
    expect(merged.progress).toBe(45);
    expect(merged.error).toBe('Не удалось установить драйвер');
    expect(merged.name).toBe(base.name);
    expect(base.state).toBe('available');
  });
});

describe('выбор пунктов', () => {
  const available = makeItem({ id: 'wua:a', source: 'windows_update', state: 'available' });
  const missing = makeItem({ id: 'wua:b', source: 'windows_update', state: 'available', kind: 'missing' });
  const installed = makeItem({ id: 'wua:c', source: 'windows_update', state: 'installed', progress: 100 });
  const launched = makeItem({ id: 'catalog:d', source: 'catalog', state: 'launched', progress: 100 });
  const errored = makeItem({ id: 'wua:e', source: 'windows_update', state: 'error', progress: 100, error: 'boom' });
  const active = makeItem({ id: 'wua:f', source: 'windows_update', state: 'downloading', progress: 30 });
  const report = makeReport([available, missing]);
  const finishedJob = makeJob([available, installed, launched, errored]);

  it('isItemSelectable разрешает только available/error при незапущенном задании', () => {
    expect(isItemSelectable(available, null)).toBe(true);
    expect(isItemSelectable(errored, finishedJob)).toBe(true);
    expect(isItemSelectable(installed, finishedJob)).toBe(false);
    expect(isItemSelectable(launched, finishedJob)).toBe(false);
    expect(isItemSelectable(active, finishedJob)).toBe(false);
    expect(isItemSelectable(available, makeJob([active], { running: true }))).toBe(false);
    expect(isItemSelectable(available, finishedJob)).toBe(true);
  });

  it('selectableItems оставляет только доступные для выбора пункты отчёта', () => {
    const reportWithInstalled = makeReport([available, missing, installed, errored]);
    expect(selectableItems(reportWithInstalled, finishedJob).map((i) => i.id)).toEqual(['wua:a', 'wua:b', 'wua:e']);
  });

  it('toggleSelected переключает доступный id и игнорирует недоступный или неизвестный', () => {
    const start = new Set<string>(['wua:a']);
    const added = toggleSelected(start, 'wua:b', report, null);
    expect([...added].sort()).toEqual(['wua:a', 'wua:b']);
    const removed = toggleSelected(added, 'wua:a', report, null);
    expect([...removed]).toEqual(['wua:b']);
    expect(start.has('wua:b')).toBe(false);

    expect([...toggleSelected(start, 'unknown', report, null)]).toEqual(['wua:a']);
    expect([...toggleSelected(start, 'wua:c', report, finishedJob)]).toEqual(['wua:a']);
    expect([...toggleSelected(start, 'wua:a', report, makeJob([available], { running: true }))]).toEqual(['wua:a']);
    const erroredReport = makeReport([errored]);
    expect([...toggleSelected(new Set(), 'wua:e', erroredReport, finishedJob)]).toEqual(['wua:e']);
  });

  it('isAllSelected и toggleSelectAll работают только с доступными пунктами', () => {
    expect(isAllSelected(new Set(), report, null)).toBe(false);
    expect(isAllSelected(new Set(['wua:a']), report, null)).toBe(false);
    expect(isAllSelected(new Set(['wua:a', 'wua:b']), report, null)).toBe(true);

    const all = toggleSelectAll(new Set(['wua:c']), report, null);
    expect([...all].sort()).toEqual(['wua:a', 'wua:b']);

    const none = toggleSelectAll(all, report, null);
    expect([...none]).toEqual([]);

    // При неполном выборе кнопка «Выбрать все» добирает только доступные пункты.
    const partial = toggleSelectAll(new Set(['wua:b', 'wua:c', 'wua:e']), report, finishedJob);
    expect([...partial].sort()).toEqual(['wua:a', 'wua:b']);
    expect(partial.has('wua:c')).toBe(false);
    expect(partial.has('wua:e')).toBe(false);

    // Если доступных пунктов нет, выбор остаётся пустым.
    const blockedReport = makeReport([installed]);
    expect(isAllSelected(new Set(), blockedReport, finishedJob)).toBe(false);
    expect([...toggleSelectAll(new Set(['wua:c']), blockedReport, finishedJob)]).toEqual([]);
  });

  it('pruneSelection удаляет недоступные и отсутствующие в отчёте id', () => {
    const selected = new Set(['wua:a', 'wua:b', 'wua:c', 'wua:e', 'ghost', 'catalog:d']);
    const pruned = pruneSelection(selected, report, finishedJob);
    // errored есть только в job, но не в отчёте — он не может быть выбран.
    expect([...pruned].sort()).toEqual(['wua:a', 'wua:b']);

    const reportWithError = makeReport([available, missing, errored]);
    expect([...pruneSelection(selected, reportWithError, finishedJob)].sort()).toEqual(['wua:a', 'wua:b', 'wua:e']);

    const same = new Set(['wua:a']);
    expect(pruneSelection(same, report, null)).toBe(same);
  });

  it('failedSelection возвращает id пунктов с ошибкой', () => {
    expect([...failedSelection(null)]).toEqual([]);
    expect([...failedSelection(makeJob([available]))].sort()).toEqual([]);
    expect([...failedSelection(finishedJob)].sort()).toEqual(['wua:e']);
  });
});

describe('reportCounts', () => {
  it('считает общее число, отсутствующие и устаревшие пункты', () => {
    const report = makeReport([
      makeItem({ id: 'wua:1', source: 'windows_update', kind: 'missing' }),
      makeItem({ id: 'wua:2', source: 'windows_update', kind: 'missing' }),
      makeItem({ id: 'catalog:3', source: 'catalog', kind: 'outdated' }),
    ]);
    expect(reportCounts(report)).toEqual({ total: 3, missing: 2, outdated: 1 });
    expect(reportCounts(makeReport())).toEqual({ total: 0, missing: 0, outdated: 0 });
  });
});

describe('jobStats', () => {
  it('возвращает нули для пустого или отсутствующего задания', () => {
    const empty = { total: 0, done: 0, installed: 0, launched: 0, needsReboot: 0, errors: 0, active: 0, percent: 0 };
    expect(jobStats(null)).toEqual(empty);
    expect(jobStats(makeJob([]))).toEqual(empty);
  });

  it('считает смешанные состояния, перезагрузку и средний прогресс', () => {
    const job = makeJob(
      [
        makeItem({ id: 'wua:1', source: 'windows_update', state: 'queued', progress: 0 }),
        makeItem({ id: 'wua:2', source: 'windows_update', state: 'downloading', progress: 40 }),
        makeItem({ id: 'wua:3', source: 'windows_update', state: 'downloaded', progress: 55 }),
        makeItem({ id: 'wua:4', source: 'windows_update', state: 'installing', progress: 70 }),
        makeItem({ id: 'wua:5', source: 'windows_update', state: 'installed', progress: 100 }),
        makeItem({ id: 'wua:6', source: 'windows_update', state: 'reboot_required', progress: 100 }),
        makeItem({ id: 'wua:7', source: 'windows_update', state: 'launched', progress: 100 }),
        makeItem({ id: 'wua:8', source: 'windows_update', state: 'error', progress: 30 }),
      ],
      { running: true },
    );
    expect(jobStats(job)).toEqual({
      total: 8,
      done: 4,
      installed: 2,
      launched: 1,
      needsReboot: 1,
      errors: 1,
      active: 4,
      percent: 62,
    });
  });

  it('округляет процент и ограничивает его диапазоном 0–100', () => {
    const halfway = makeJob([
      makeItem({ id: 'wua:1', source: 'windows_update', state: 'downloading', progress: 33 }),
      makeItem({ id: 'wua:2', source: 'windows_update', state: 'downloading', progress: 34 }),
      makeItem({ id: 'wua:3', source: 'windows_update', state: 'downloading', progress: 34 }),
    ]);
    expect(jobStats(halfway).percent).toBe(34);

    const allDone = makeJob([makeItem({ id: 'wua:1', source: 'windows_update', state: 'installed', progress: 100 })]);
    expect(jobStats(allDone).percent).toBe(100);

    const over = makeJob([makeItem({ id: 'wua:1', source: 'windows_update', state: 'installing', progress: 255 })]);
    expect(jobStats(over).percent).toBe(100);
  });
});

describe('isScanStale', () => {
  const now = Date.parse('2026-12-20T12:00:00.000Z');

  it('считает пустой или невалидный scanned_at устаревшим', () => {
    expect(isScanStale(makeReport([], ''), now)).toBe(true);
    expect(isScanStale(makeReport([], '   '), now)).toBe(true);
    expect(isScanStale(makeReport([], 'not-a-date'), now)).toBe(true);
    expect(isScanStale(null, now)).toBe(true);
  });

  it('сравнивает возраст с 30 минутами по умолчанию и с заданным лимитом', () => {
    expect(isScanStale(makeReport([], '2026-12-20T11:50:00.000Z'), now)).toBe(false);
    expect(isScanStale(makeReport([], '2026-12-20T11:30:00.000Z'), now)).toBe(false);
    expect(isScanStale(makeReport([], '2026-12-20T11:29:59.000Z'), now)).toBe(true);
    expect(isScanStale(makeReport([], '2026-12-20T11:50:00.000Z'), now, 5 * 60 * 1000)).toBe(true);
    expect(isScanStale(makeReport([], '2026-12-20T11:50:00.000Z'), now, 15 * 60 * 1000)).toBe(false);
  });
});

describe('действительные обновления для счётчиков', () => {
  const wuaAvailable = makeItem({ id: 'wua:available', source: 'windows_update', source_id: 'available' });
  const wuaDuplicate = makeItem({ id: 'wua:available', source: 'windows_update', source_id: 'available' });
  const wuaInstalled = makeItem({ id: 'wua:installed', source: 'windows_update', source_id: 'installed' });
  const wuaLaunched = makeItem({ id: 'wua:launched', source: 'windows_update', source_id: 'launched' });
  const wuaError = makeItem({ id: 'wua:error', source: 'windows_update', source_id: 'error', state: 'available' });
  const reportCatalog = makeItem({ id: 'catalog:cat1', source: 'catalog', source_id: 'cat1', kind: 'outdated' });

  const report = makeReport([
    wuaAvailable,
    wuaDuplicate,
    wuaInstalled,
    wuaLaunched,
    wuaError,
    reportCatalog,
  ]);

  const job = makeJob([
    makeItem({ id: 'wua:installed', source: 'windows_update', source_id: 'installed', state: 'installed', progress: 100 }),
    makeItem({ id: 'wua:launched', source: 'windows_update', source_id: 'launched', state: 'launched', progress: 100 }),
    makeItem({ id: 'wua:error', source: 'windows_update', source_id: 'error', state: 'error', progress: 100, error: 'boom' }),
    makeItem({ id: 'catalog:cat1', source: 'catalog', source_id: 'cat1', state: 'launched', progress: 100 }),
    makeItem({ id: 'catalog:cat2', source: 'catalog', source_id: 'cat2', state: 'installed', progress: 100 }),
    makeItem({ id: 'catalog:cat3', source: 'catalog', source_id: 'cat3', state: 'reboot_required', progress: 100 }),
    makeItem({ id: 'catalog:cat4', source: 'catalog', source_id: 'cat4', state: 'error', progress: 100, error: 'boom' }),
  ]);

  const updater = makeState(report, job);

  it('successfulCatalogItemIds возвращает id каталога без префикса только для успешных/launched', () => {
    expect([...successfulCatalogItemIds(job)].sort()).toEqual(['cat1', 'cat2', 'cat3']);
    expect([...successfulCatalogItemIds(null)]).toEqual([]);
    const plain = makeJob([
      makeItem({ id: 'plain-cat', source: 'catalog', source_id: 'plain-cat', state: 'installed', progress: 100 }),
      makeItem({ id: 'wua:installed', source: 'windows_update', source_id: 'installed', state: 'installed', progress: 100 }),
    ]);
    expect([...successfulCatalogItemIds(plain)]).toEqual(['plain-cat']);
  });

  it('actionableWuaItems берёт только WUA-пункты отчёта, мержит job и исключает успешные/launched', () => {
    const items = actionableWuaItems(updater);
    expect(items.map((i) => i.id).sort()).toEqual(['wua:available', 'wua:error']);
    const error = items.find((i) => i.id === 'wua:error');
    expect(error?.state).toBe('error');
    expect(error?.error).toBe('boom');
    expect(actionableWuaItems(makeState(makeReport(), null))).toEqual([]);
  });

  it('actionableDriverUpdateCount складывает уникальные WUA и каталожные обновления', () => {
    const drivers = [
      makeCatalogView('cat1', true), // launched в job → не считается
      makeCatalogView('cat2', true), // installed в job → не считается
      makeCatalogView('cat3', true), // reboot_required в job → не считается
      makeCatalogView('cat4', true), // error в job → считается
      makeCatalogView('cat5', true),
      makeCatalogView('cat5', true), // дубликат в списке → не удваивает
      makeCatalogView('cat6', false),
    ];
    // WUA: wua:available + wua:error = 2; каталог: cat4 + cat5 = 2.
    expect(actionableDriverUpdateCount(drivers, updater)).toBe(4);

    // WUA и каталог с одинаковым source_id — разные пункты и не подавляют друг друга.
    const sameIdReport = makeReport([
      makeItem({ id: 'wua:shared', source: 'windows_update', source_id: 'shared' }),
    ]);
    const sameUpdater = makeState(sameIdReport, null);
    expect(actionableDriverUpdateCount([makeCatalogView('shared', true)], sameUpdater)).toBe(2);

    // Без задания и без отчёта.
    expect(actionableDriverUpdateCount([], makeState(makeReport(), null))).toBe(0);
    expect(actionableDriverUpdateCount([makeCatalogView('only', true)], makeState(makeReport(), null))).toBe(1);

    // AMD Adrenalin/Ryzen Master скачиваются только вручную с сайта AMD — в пакетный счётчик не входят.
    expect(
      actionableDriverUpdateCount(
        [makeCatalogView('amd-adrenalin', true), makeCatalogView('amd-ryzen-master', true)],
        makeState(makeReport(), null),
      ),
    ).toBe(0);
  });
});

describe('formatDriverWarning', () => {
  it('локализует префикс wua_unavailable и прячет остаток в details', () => {
    const ru = formatDriverWarning('ru', 'wua_unavailable: 0x8024402c — не удалось связаться');
    expect(ru.message).toBe('Windows Update недоступен. Показаны результаты проверки каталога UTILHELP.');
    expect(ru.details).toBe('0x8024402c — не удалось связаться');

    const en = formatDriverWarning('en', '  wua_unavailable:  Access denied  ');
    expect(en.message).toBe('Windows Update is unavailable. Showing results from the UTILHELP catalog.');
    expect(en.details).toBe('Access denied');
  });

  it('не добавляет details без остатка после префикса и не трогает обычные предупреждения', () => {
    const onlyPrefix = formatDriverWarning('ru', 'wua_unavailable:');
    expect(onlyPrefix.message).toBe('Windows Update недоступен. Показаны результаты проверки каталога UTILHELP.');
    expect(onlyPrefix.details).toBeUndefined();

    const plain = formatDriverWarning('ru', 'Каталог недоступен');
    expect(plain).toEqual({ message: 'Каталог недоступен' });
  });
});

describe('классы драйверов', () => {
  it('нормализует классы WUA в группы', () => {
    const cases: Array<[string, string]> = [
      ['Ports', 'ports'],
      ['AudioProcessingObject', 'audio'],
      ['MEDIA', 'audio'],
      ['Звук', 'audio'],
      ['Display', 'display'],
      ['Net', 'network'],
      ['Network', 'network'],
      ['Bluetooth', 'bluetooth'],
      ['USB', 'usb'],
      ['HDC', 'storage'],
      ['Диск', 'storage'],
      ['Printer', 'printer'],
      ['Camera', 'camera'],
      ['Firmware', 'firmware'],
      ['HIDClass', 'input'],
      ['Keyboard', 'input'],
      ['Mouse', 'input'],
      ['System', 'system'],
      ['WeirdClass', 'other'],
      ['', 'other'],
    ];
    for (const [cls, group] of cases) {
      const item = makeItem({ id: 'wua:x', source: 'windows_update', class: cls });
      expect(driverClassGroup(item), cls).toBe(group);
    }
  });

  it('определяет группу по категории каталога и неизвестную категорию относит к other', () => {
    expect(driverClassGroup(makeItem({ id: 'catalog:x', source: 'catalog', class: 'gpu_drivers' }))).toBe('display');
    expect(driverClassGroup(makeItem({ id: 'catalog:x', source: 'catalog', class: 'audio_drivers' }))).toBe('audio');
    expect(driverClassGroup(makeItem({ id: 'catalog:x', source: 'catalog', class: 'network_drivers' }))).toBe('network');
    expect(driverClassGroup(makeItem({ id: 'catalog:x', source: 'catalog', class: 'chipset' }))).toBe('system');
    expect(driverClassGroup(makeItem({ id: 'catalog:x', source: 'catalog', class: 'system_libraries' }))).toBe('system');
    expect(driverClassGroup(makeItem({ id: 'catalog:x', source: 'catalog', class: 'unknown_category' }))).toBe('other');
  });

  it('driverClassLabel локализует WUA-группу и каталожную категорию', () => {
    const wua = makeItem({ id: 'wua:x', source: 'windows_update', class: 'Display' });
    expect(driverClassLabel('ru', wua)).toBe('Дисплей');
    expect(driverClassLabel('en', wua)).toBe('Display');

    const unknownWua = makeItem({ id: 'wua:x', source: 'windows_update', class: 'WeirdClass' });
    expect(driverClassLabel('ru', unknownWua)).toBe('Другое');
    expect(driverClassLabel('en', unknownWua)).toBe('Other');

    const catalog = makeItem({ id: 'catalog:x', source: 'catalog', class: 'gpu_drivers' });
    expect(driverClassLabel('ru', catalog)).toBe('GPU-драйверы');
    expect(driverClassLabel('en', catalog)).toBe('GPU drivers');

    const driversCategory = makeItem({ id: 'catalog:nvidia-app', source: 'catalog', class: 'drivers' });
    expect(driverClassLabel('ru', driversCategory)).toBe('Драйверы');
    expect(driverClassLabel('en', driversCategory)).toBe('Drivers');
  });
});

describe('isItemChecked', () => {
  const available = makeItem({ id: 'wua:a', source: 'windows_update' });

  it('без job отражает только пользовательский выбор', () => {
    expect(isItemChecked(available, null, new Set())).toBe(false);
    expect(isItemChecked(available, null, new Set(['wua:a']))).toBe(true);
  });

  it('во время job оставляет отмеченными все пункты задания независимо от выбора', () => {
    const queued = { ...available, state: 'queued' };
    const job = makeJob([queued], { running: true });
    expect(isItemChecked(available, job, new Set())).toBe(true);
    expect(isItemChecked(available, job, new Set(['wua:a']))).toBe(true);
  });

  it('после завершения отмечает успешные и выбранные ошибочные пункты, но не снятые ошибки', () => {
    const installed = makeItem({ id: 'wua:ok', source: 'windows_update' });
    const failed = makeItem({ id: 'wua:bad', source: 'windows_update' });
    const job = makeJob(
      [
        { ...installed, state: 'installed', progress: 100 },
        { ...failed, state: 'error', progress: 100, error: 'boom' },
      ],
      { running: false },
    );
    expect(isItemChecked(installed, job, new Set())).toBe(true);
    expect(isItemChecked(failed, job, new Set(['wua:bad']))).toBe(true);
    expect(isItemChecked(failed, job, new Set())).toBe(false);

    const reboot = makeJob([{ ...installed, state: 'reboot_required', progress: 100 }], { running: false });
    expect(isItemChecked(installed, reboot, new Set())).toBe(true);
    const launched = makeJob([{ ...installed, state: 'launched', progress: 100 }], { running: false });
    expect(isItemChecked(installed, launched, new Set())).toBe(true);
  });
});

describe('humanizeError: правила драйверов', () => {
  it('распознаёт отказ UAC и нехватку прав администратора', () => {
    const ru = humanizeError('ru', 'Запуск с правами администратора отменён пользователем');
    expect(ru.message).toBe('Для установки драйверов нужны права администратора. Подтвердите запрос Windows (UAC).');
    expect(ru.details).toContain('отменён пользователем');

    const en = humanizeError('en', 'Access is denied');
    expect(en.message).toBe('Administrator rights are required to install drivers. Confirm the Windows prompt (UAC).');
    expect(en.details).toBe('Access is denied');

    expect(humanizeError('ru', 'UAC: elevated helper exited with code 2').message).toBe(ru.message);
  });

  it('распознаёт общую ошибку установки драйвера', () => {
    const ru = humanizeError('ru', 'Не удалось установить драйвер: код 10');
    expect(ru.message).toBe('Не удалось установить драйвер. Попробуйте ещё раз.');
    expect(ru.details).toBe('Не удалось установить драйвер: код 10');

    const en = humanizeError('en', 'Driver installation failed: 0x8007000e');
    expect(en.message).toBe('Could not install the driver. Please try again.');
    expect(en.details).toBe('Driver installation failed: 0x8007000e');
  });
});
