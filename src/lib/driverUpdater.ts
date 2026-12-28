import { categoryLabel, t } from './i18n';
import { isManualDownload } from './manualDownload';
import type {
  DriverScanReport,
  DriverUpdateItem,
  DriverUpdateJob,
  DriverUpdaterState,
  ItemView,
  Lang,
} from './types';

/** Подтверждённые успешные состояния: только они скрывают драйвер из счётчиков до нового скана. */
export const DRIVER_SUCCESS_STATES: ReadonlySet<string> = new Set(['installed', 'reboot_required']);

/** Активные состояния пункта: задание ещё работает с этим пунктом. */
export const DRIVER_ACTIVE_STATES: ReadonlySet<string> = new Set(['queued', 'downloading', 'downloaded', 'installing']);

/** Терминальные состояния пункта: с ним больше ничего не произойдёт в текущем задании. */
export const DRIVER_TERMINAL_STATES: ReadonlySet<string> = new Set([
  'installed',
  'reboot_required',
  'launched',
  'manual_required',
  'cancelled',
  'error',
]);

const SELECTABLE_STATES: ReadonlySet<string> = new Set(['available', 'error']);
const DEFAULT_SCAN_MAX_AGE_MS = 30 * 60 * 1000;
const WUA_SOURCE = 'windows_update';
const CATALOG_SOURCE = 'catalog';
const CATALOG_ID_PREFIX = 'catalog:';

/** Группы классов драйверов для иконок и подписей. */
export type DriverClassGroup =
  | 'ports'
  | 'audio'
  | 'display'
  | 'network'
  | 'bluetooth'
  | 'usb'
  | 'storage'
  | 'printer'
  | 'camera'
  | 'firmware'
  | 'input'
  | 'system'
  | 'other';

/** Объединяет пункт отчёта с его копией из задания по id. */
export function mergeItemWithJob(item: DriverUpdateItem, job: DriverUpdateJob | null | undefined): DriverUpdateItem {
  if (!job) return item;
  const jobItem = job.items.find((candidate) => candidate.id === item.id);
  return jobItem ?? item;
}

/** Можно ли менять выбор пункта: задание не выполняется, а состояние — available или error. */
export function isItemSelectable(item: DriverUpdateItem, job: DriverUpdateJob | null | undefined): boolean {
  if (job?.running) return false;
  const merged = mergeItemWithJob(item, job);
  return SELECTABLE_STATES.has(merged.state);
}

/** Пункты отчёта, доступные для выбора с учётом текущего задания. */
export function selectableItems(report: DriverScanReport, job: DriverUpdateJob | null | undefined): DriverUpdateItem[] {
  return report.items.filter((item) => isItemSelectable(item, job));
}

/** Выбраны ли все доступные для выбора пункты (пустой выбор не считается «все»). */
export function isAllSelected(
  selected: ReadonlySet<string>,
  report: DriverScanReport,
  job: DriverUpdateJob | null | undefined,
): boolean {
  const selectable = selectableItems(report, job);
  return selectable.length > 0 && selectable.every((item) => selected.has(item.id));
}

/** Переключает один пункт; недоступный или неизвестный id игнорируется. */
export function toggleSelected(
  selected: ReadonlySet<string>,
  id: string,
  report: DriverScanReport,
  job: DriverUpdateJob | null | undefined,
): Set<string> {
  const item = report.items.find((candidate) => candidate.id === id);
  if (!item || !isItemSelectable(item, job)) return new Set(selected);
  const next = new Set(selected);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  return next;
}

/** «Выбрать все / снять выделение»: выбирает только доступные пункты. */
export function toggleSelectAll(
  selected: ReadonlySet<string>,
  report: DriverScanReport,
  job: DriverUpdateJob | null | undefined,
): Set<string> {
  const selectable = selectableItems(report, job);
  // Если хоть одна доступная галочка уже снята, добираем все доступные.
  // Если выбраны все доступные — очищаем выбор целиком, чтобы не оставалось старых галочек.
  if (selectable.length > 0 && selectable.every((item) => selected.has(item.id))) return new Set();
  if (selectable.length === 0) return new Set();
  return new Set(selectable.map((item) => item.id));
}

/** Удаляет из выбора недоступные и отсутствующие в отчёте id. */
export function pruneSelection(
  selected: Set<string>,
  report: DriverScanReport,
  job: DriverUpdateJob | null | undefined,
): Set<string> {
  const available = new Set(selectableItems(report, job).map((item) => item.id));
  let changed = false;
  for (const id of selected) {
    if (!available.has(id)) {
      changed = true;
      break;
    }
  }
  if (!changed) return selected;
  const next = new Set<string>();
  for (const id of selected) {
    if (available.has(id)) next.add(id);
  }
  return next;
}

/**
 * Отображается ли пункт отмеченным: единый источник правды — множество `selected`,
 * отфильтрованное по доступности. Установленные, запущенные вручную и отменённые
 * пункты галочку не показывают.
 */
export function isItemChecked(
  item: DriverUpdateItem,
  job: DriverUpdateJob | null | undefined,
  selected: ReadonlySet<string>,
): boolean {
  return selected.has(item.id) && isItemSelectable(item, job);
}

/**
 * Выбор после смены задания/отчёта:
 * — старт нового job отмечает только его доступные пункты;
 * — завершение job оставляет отмеченными только упавшие с ошибкой пункты для повтора;
 * — «Снять выделение» вручную сбрасывает и галочки активного job.
 */
export function nextSelectionAfterJob(
  current: ReadonlySet<string>,
  prevJob: { id: string; running: boolean } | null,
  job: DriverUpdateJob | null | undefined,
  report: DriverScanReport,
  reportChanged: boolean,
  deselectRequested = false,
): Set<string> {
  if (deselectRequested) return new Set();
  if (reportChanged && !(job && !job.running)) return new Set(current);
  if (job) {
    if (job.running) {
      const startedNew = !prevJob || prevJob.id !== job.id;
      if (startedNew) return new Set(job.items.map((item) => item.id));
      return new Set(current);
    }
    const justFinished = !!prevJob && prevJob.id === job.id && prevJob.running && !job.running;
    const newJob = !prevJob || prevJob.id !== job.id;
    if (justFinished || newJob || reportChanged) {
      // После завершения предлагаем повторить только упавшие пункты.
      const reportIds = new Set(report.items.map((item) => item.id));
      const next = new Set<string>();
      for (const item of job.items) {
        if (item.state === 'error' && (reportIds.size === 0 || reportIds.has(item.id))) next.add(item.id);
      }
      return next;
    }
  }
  return pruneSelection(new Set(current), report, job);
}

/** Состояние верхней сводной карточки центра драйверов. */
export type DriverSummaryState =
  | 'scanning'
  | 'error'
  | 'idle'
  | 'partial'
  | 'items_with_warnings'
  | 'found'
  | 'up_to_date';

export function driverSummaryState(options: {
  report: Pick<DriverScanReport, 'scanned_at' | 'items' | 'warnings'>;
  scanning: boolean;
  scanError?: string | null;
}): DriverSummaryState {
  const { report, scanning, scanError } = options;
  if (scanning) return 'scanning';
  const hasReport = report.scanned_at.trim().length > 0;
  const warnings = report.warnings ?? [];
  if (!!scanError || (!hasReport && warnings.length > 0)) return 'error';
  if (!hasReport) return 'idle';
  const hasWarnings = warnings.length > 0;
  const hasItems = report.items.length > 0;
  if (!hasItems && hasWarnings) return 'partial';
  if (hasItems && hasWarnings) return 'items_with_warnings';
  return hasItems ? 'found' : 'up_to_date';
}

/** Пункты задания с ошибкой — их предлагается повторить после завершения. */
export function failedSelection(job: DriverUpdateJob | null | undefined): Set<string> {
  const failed = new Set<string>();
  if (!job) return failed;
  for (const item of job.items) {
    if (item.state === 'error') failed.add(item.id);
  }
  return failed;
}

/** Количество найденных пунктов по видам. */
export function reportCounts(report: DriverScanReport): { total: number; missing: number; outdated: number } {
  let missing = 0;
  let outdated = 0;
  for (const item of report.items) {
    if (item.kind === 'missing') missing += 1;
    else if (item.kind === 'outdated') outdated += 1;
  }
  return { total: report.items.length, missing, outdated };
}

export interface DriverJobStats {
  total: number;
  done: number;
  installed: number;
  launched: number;
  manual: number;
  cancelled: number;
  needsReboot: number;
  errors: number;
  active: number;
  percent: number;
}

/** Сводка по заданию: счётчики состояний и средний прогресс по пунктам. */
export function jobStats(job: DriverUpdateJob | null | undefined): DriverJobStats {
  const items = job?.items ?? [];
  let done = 0;
  let installed = 0;
  let launched = 0;
  let manual = 0;
  let cancelled = 0;
  let needsReboot = 0;
  let errors = 0;
  let active = 0;
  let progressSum = 0;
  for (const item of items) {
    if (DRIVER_TERMINAL_STATES.has(item.state)) done += 1;
    if (item.state === 'installed' || item.state === 'reboot_required') installed += 1;
    if (item.state === 'launched') launched += 1;
    if (item.state === 'manual_required') manual += 1;
    if (item.state === 'cancelled') cancelled += 1;
    if (item.state === 'reboot_required') needsReboot += 1;
    if (item.state === 'error') errors += 1;
    if (DRIVER_ACTIVE_STATES.has(item.state)) active += 1;
    const progress = Number(item.progress);
    progressSum += Number.isFinite(progress) ? Math.min(100, Math.max(0, progress)) : 0;
  }
  const total = items.length;
  const percent = total > 0 ? Math.round(progressSum / total) : 0;
  return { total, done, installed, launched, manual, cancelled, needsReboot, errors, active, percent };
}

/** Устарел ли отчёт: пустой/невалидный scanned_at или возраст больше лимита (по умолчанию 30 минут). */
export function isScanStale(
  report: Pick<DriverScanReport, 'scanned_at'> | null | undefined,
  nowMs: number = Date.now(),
  maxAgeMs: number = DEFAULT_SCAN_MAX_AGE_MS,
): boolean {
  const raw = report?.scanned_at?.trim() ?? '';
  if (!raw) return true;
  const scannedMs = Date.parse(raw);
  if (!Number.isFinite(scannedMs)) return true;
  return nowMs - scannedMs > maxAgeMs;
}

/** id каталожных пунктов без префикса `catalog:` только для подтверждённо установленных пунктов задания. */
export function successfulCatalogItemIds(job: DriverUpdateJob | null | undefined): Set<string> {
  const ids = new Set<string>();
  if (!job) return ids;
  for (const item of job.items) {
    if (!DRIVER_SUCCESS_STATES.has(item.state)) continue;
    if (item.id.startsWith(CATALOG_ID_PREFIX)) {
      ids.add(item.id.slice(CATALOG_ID_PREFIX.length));
    } else if (item.source === CATALOG_SOURCE) {
      ids.add(item.source_id || item.id);
    }
  }
  return ids;
}

/** WUA-пункты отчёта, смерженные с заданием; установленные исключены, ошибки и launched/manual остаются. */
export function actionableWuaItems(updater: DriverUpdaterState): DriverUpdateItem[] {
  const result: DriverUpdateItem[] = [];
  const seen = new Set<string>();
  for (const base of updater.report.items) {
    if (base.source !== WUA_SOURCE) continue;
    if (seen.has(base.id)) continue;
    const merged = mergeItemWithJob(base, updater.job);
    if (DRIVER_SUCCESS_STATES.has(merged.state)) continue;
    seen.add(merged.id);
    result.push(merged);
  }
  return result;
}

/**
/**
 * Каталожные позиции, которые реально входят в счётчик автообновлений:
 * `update_available`, без ручной загрузки (AMD) и без подтверждённой установки в текущем job.
 */
export function actionableCatalogDriverUpdates(
  drivers: ItemView[],
  updater: DriverUpdaterState,
): ItemView[] {
  const successfulCatalog = successfulCatalogItemIds(updater.job);
  const seen = new Set<string>();
  const result: ItemView[] = [];
  for (const driver of drivers) {
    if (!driver.update_available) continue;
    // AMD Adrenalin/Ryzen Master нельзя скачать программно — они не входят в пакетный центр.
    if (isManualDownload(driver)) continue;
    if (successfulCatalog.has(driver.id)) continue;
    if (seen.has(driver.id)) continue;
    seen.add(driver.id);
    result.push(driver);
  }
  return result;
}

/**
 * Число доступных обновлений для бейджа и обзора:
 * WUA-пункты (кроме подтверждённо установленных) + каталожные `update_available` (кроме успешных в job).
 * Уникальность — в пределах своего источника; WUA и каталог считаются отдельно.
 */
export function actionableDriverUpdateCount(drivers: ItemView[], updater: DriverUpdaterState): number {
  return actionableWuaItems(updater).length + actionableCatalogDriverUpdates(drivers, updater).length;
}

/** Локализует предупреждение отчёта; детали WUA-предупреждения прячет в details. */
export function formatDriverWarning(lang: Lang, warning: string): { message: string; details?: string } {
  const trimmed = warning.trim();
  const prefix = 'wua_unavailable:';
  if (trimmed.startsWith(prefix)) {
    const rest = trimmed.slice(prefix.length).trim();
    const message = t(lang, 'drivers.warningWua');
    return rest ? { message, details: rest } : { message };
  }
  return { message: trimmed };
}

/** Нормализует класс WUA или категорию каталога в группу для иконки и подписи. */
export function driverClassGroup(item: Pick<DriverUpdateItem, 'class'>): DriverClassGroup {
  const raw = (item.class ?? '').trim().toLowerCase();
  if (!raw) return 'other';
  if (/bluetooth/.test(raw)) return 'bluetooth';
  if (/display|video|monitor|gpu|graphics|видео/.test(raw)) return 'display';
  if (/audio|media|sound|звук|voice/.test(raw)) return 'audio';
  if (/network|(^|[^a-z])net([^a-z]|$)|netclass|wifi|wi-fi|wireless|ethernet|lan|modem/.test(raw)) return 'network';
  if (/usb/.test(raw)) return 'usb';
  if (/ports?|serial|(^|[^a-z])com([^a-z]|$)/.test(raw)) return 'ports';
  if (/hdc|storage|disk|scsi|nvme|volume|raid|ahci|ssd|диск|накопител/.test(raw)) return 'storage';
  if (/print|принтер/.test(raw)) return 'printer';
  if (/camera|imaging|webcam|камер/.test(raw)) return 'camera';
  if (/firmware|bios|uefi|прошивк/.test(raw)) return 'firmware';
  if (/input|hid|keyboard|mouse|touchpad|клавиатур|мыш/.test(raw)) return 'input';
  if (/system|extension|softwarecomponent|computer|processor|cpu|chipset|motherboard|smbus|acpi|battery|систем|чипсет/.test(raw)) {
    return 'system';
  }
  return 'other';
}

/** Подпись класса: каталожные пункты используют категорию каталога, WUA — группу класса. */
export function driverClassLabel(lang: Lang, item: Pick<DriverUpdateItem, 'source' | 'class'>): string {
  if (item.source === CATALOG_SOURCE) return categoryLabel(lang, item.class);
  return t(lang, `drivers.class.${driverClassGroup(item)}`);
}
