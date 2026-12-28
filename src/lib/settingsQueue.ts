import type { AppSettings } from './types';

type SettingsKey = keyof AppSettings;

export interface SettingsQueueOptions {
  /** Сохраняет снимок настроек на сервере и возвращает подтверждённое состояние. */
  save: (settings: AppSettings) => Promise<AppSettings>;
  /** Вызывается при каждом изменении оптимистичного состояния (синхронно из apply и после ответа/отката). */
  onUpdate?: (current: AppSettings) => void;
  /** Вызывается после успешного подтверждения сервером очередного пакета. */
  onConfirmed?: (confirmed: AppSettings) => void;
  /** Вызывается при ошибке сохранения пакета; failedPatch — поля упавшего пакета. */
  onError?: (err: unknown, failedPatch: Partial<AppSettings>) => void;
  /**
   * Подмешивает внешние поля (например, favorites, меняемое через toggle_favorite)
   * в ответ сервера перед обновлением confirmed/current.
   */
  mergeSaved?: (saved: AppSettings) => AppSettings;
}

export class SettingsQueue {
  private readonly opts: SettingsQueueOptions;
  private pendingPatch: Partial<AppSettings> = {};
  private inFlightPatch: Partial<AppSettings> | null = null;
  private running = false;
  private confirmedState: AppSettings | null = null;
  private currentState: AppSettings | null = null;

  constructor(opts: SettingsQueueOptions) {
    this.opts = opts;
  }

  get confirmed(): AppSettings | null {
    return this.confirmedState;
  }

  get current(): AppSettings | null {
    return this.currentState;
  }

  /** Есть ли незавершённые локальные изменения (в очереди или в полёте). */
  get hasPending(): boolean {
    return this.running || this.inFlightPatch !== null || Object.keys(this.pendingPatch).length > 0;
  }

  /**
   * Задаёт базовый снимок с сервера (bootstrap).
   * Если есть несохранённые локальные правки — обновляет только поля, которые пользователь не трогал.
   */
  setBase(settings: AppSettings): void {
    const dirtyKeys = new Set<SettingsKey>([
      ...(Object.keys(this.pendingPatch) as SettingsKey[]),
      ...(this.inFlightPatch ? (Object.keys(this.inFlightPatch) as SettingsKey[]) : []),
    ]);

    if (dirtyKeys.size === 0 && !this.running) {
      this.confirmedState = settings;
      this.currentState = settings;
      return;
    }

    const prevCurrent = this.currentState;
    if (this.confirmedState) {
      const nextConfirmed: AppSettings = { ...settings };
      for (const key of dirtyKeys) {
        if (key in this.confirmedState) {
          nextConfirmed[key] = this.confirmedState[key] as never;
        } else {
          delete nextConfirmed[key as keyof AppSettings];
        }
      }
      this.confirmedState = nextConfirmed;
    }
    if (prevCurrent) {
      const nextCurrent: AppSettings = { ...settings };
      for (const key of dirtyKeys) {
        if (key in prevCurrent) {
          nextCurrent[key] = prevCurrent[key] as never;
        }
      }
      this.currentState = nextCurrent;
    } else {
      this.currentState = settings;
    }
  }

  /**
   * Внешняя синхронизация полей (например, autostart из трея): меняет current без постановки в очередь.
   */
  syncExternal(patch: Partial<AppSettings>): void {
    if (!this.currentState) return;
    this.currentState = { ...this.currentState, ...patch };
  }

  /**
   * Оптимистично применяет патч синхронно и ставит его в последовательную очередь сохранения.
   * Повторные правки одного и того же поля схлопываются, пока предыдущий пакет в полёте.
   */
  apply(patch: Partial<AppSettings>): AppSettings {
    if (!this.currentState) {
      throw new Error('SettingsQueue.apply вызван до setBase');
    }
    Object.assign(this.pendingPatch, patch);
    this.currentState = { ...this.currentState, ...patch };
    this.opts.onUpdate?.(this.currentState);
    this.startFlush();
    return this.currentState;
  }

  private startFlush(): void {
    if (this.running) return;
    this.running = true;
    void this.flushLoop();
  }

  private async flushLoop(): Promise<void> {
    while (Object.keys(this.pendingPatch).length > 0) {
      const batchPatch = this.pendingPatch;
      this.pendingPatch = {};
      this.inFlightPatch = batchPatch;
      // Отправляем ровно confirmed + batchPatch: следующие накопленные правки уйдут следующей итерацией.
      const base = this.confirmedState ?? this.currentState!;
      const snapshot: AppSettings = { ...base, ...batchPatch };

      try {
        const savedRaw = await this.opts.save(snapshot);
        const saved = this.opts.mergeSaved ? this.opts.mergeSaved(savedRaw) : savedRaw;
        this.confirmedState = saved;
        // Поверх подтверждённого накладываем только то, что пользователь успел накопить за время полёта.
        this.currentState = { ...saved, ...this.pendingPatch };
        this.inFlightPatch = null;
        this.opts.onConfirmed?.(saved);
        this.opts.onUpdate?.(this.currentState);
      } catch (err) {
        const confirmed = this.confirmedState;
        const rolledBack: AppSettings = { ...this.currentState! };
        for (const key of Object.keys(batchPatch) as SettingsKey[]) {
          // Откатываем поле, только если за время полёта оно не изменилось снова и не стоит в очереди.
          if (!(key in this.pendingPatch) && Object.is(rolledBack[key], batchPatch[key])) {
            if (confirmed && key in confirmed) {
              rolledBack[key] = confirmed[key] as never;
            }
          }
        }
        this.currentState = rolledBack;
        this.inFlightPatch = null;
        this.opts.onUpdate?.(this.currentState);
        this.opts.onError?.(err, batchPatch);
      }
    }
    this.running = false;
    // Страховка: если apply вызвали синхронно из коллбека последней итерации после проверки цикла.
    if (Object.keys(this.pendingPatch).length > 0) {
      this.startFlush();
    }
  }
}

export function createSettingsQueue(opts: SettingsQueueOptions): SettingsQueue {
  return new SettingsQueue(opts);
}
