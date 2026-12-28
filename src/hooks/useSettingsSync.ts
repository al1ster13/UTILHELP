import { useRef, useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { api } from '../lib/api';
import { createSettingsQueue, type SettingsQueue } from '../lib/settingsQueue';
import type { AppSettings, Lang } from '../lib/types';

export function useSettingsSync(pushErrorRef: { current: (l: Lang, err: unknown) => void }) {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const settingsRef = useRef<AppSettings | null>(null);
  const settingsSeq = useRef(0);
  const autostartSeq = useRef(0);
  const confirmedAutostartRef = useRef<boolean | null>(null);
  const autostartChainRef = useRef<Promise<unknown>>(Promise.resolve());
  const settingsQueueRef = useRef<SettingsQueue | null>(null);
  if (!settingsQueueRef.current) {
    settingsQueueRef.current = createSettingsQueue({
      save: (s) => api.saveSettings(s),
      onUpdate: (next) => {
        settingsRef.current = next;
        setSettings(next);
      },
      mergeSaved: (saved) => ({
        ...saved,
        favorites: settingsRef.current ? settingsRef.current.favorites : saved.favorites,
      }),
      onError: (err) => {
        const l = settingsRef.current?.language ?? 'ru';
        pushErrorRef.current(l, err);
      },
    });
  }
  const settingsQueue = settingsQueueRef.current;

  // Сохранение настроек идёт строго последовательно через SettingsQueue:
  // старый запрос не запишется поверх нового, а сбой откатывает только свои поля.
  // Новости на язык интерфейса не зависят (двуязычный JSON, выбор локали на фронте) — fetchNews не дёргаем.
  const updateSettings = (patch: Partial<AppSettings>) => {
    if (!settingsRef.current) return;
    settingsSeq.current += 1;
    const { autostart, ...rest } = patch;
    if (Object.keys(rest).length > 0) {
      settingsQueue.apply(rest);
    }
    if (autostart !== undefined) {
      // Автозапуск меняется отдельной командой set_autostart (реестр + откат реестра при сбое).
      // Цепочка промисов сериализует быстрые клики по переключателю.
      const prevAutostart = confirmedAutostartRef.current ?? settingsRef.current.autostart;
      const seq = ++autostartSeq.current;
      const optimistic = { ...settingsRef.current, autostart };
      settingsRef.current = optimistic;
      setSettings(optimistic);
      settingsQueue.syncExternal({ autostart });
      const run = autostartChainRef.current.then(async () => {
        try {
          const saved = await api.setAutostart(autostart);
          confirmedAutostartRef.current = saved.autostart;
          // Если уже нажали переключатель ещё раз — не затираем более свежее оптимистичное значение.
          if (autostartSeq.current === seq && settingsRef.current) {
            const next = { ...settingsRef.current, autostart: saved.autostart };
            settingsRef.current = next;
            setSettings(next);
            settingsQueue.syncExternal({ autostart: saved.autostart });
          }
        } catch (err) {
          confirmedAutostartRef.current = prevAutostart;
          if (autostartSeq.current === seq && settingsRef.current) {
            const next = { ...settingsRef.current, autostart: prevAutostart };
            settingsRef.current = next;
            setSettings(next);
            settingsQueue.syncExternal({ autostart: prevAutostart });
          }
          pushErrorRef.current(settingsRef.current?.language ?? 'ru', err);
        }
      });
      autostartChainRef.current = run.catch(() => {});
    }
  };

  return {
    settings,
    setSettings: setSettings as Dispatch<SetStateAction<AppSettings | null>>,
    settingsRef,
    settingsQueue,
    settingsSeq,
    confirmedAutostartRef,
    updateSettings,
  };
}
