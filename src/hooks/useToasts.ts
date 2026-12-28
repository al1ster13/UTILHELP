import { useCallback, useRef, useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { errorText } from '../lib/api';
import { humanizeError } from '../lib/errors';
import { t } from '../lib/i18n';
import type { AppSettings, Lang, ToastItem, ToastLevel } from '../lib/types';

export function useToasts(settingsRef: { current: AppSettings | null }) {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const toastSeq = useRef(1);

  const pushToast = (level: ToastLevel, title: string, message = '', details?: string, force = false) => {
    const current = settingsRef.current;
    if (current && !current.notifications_enabled && level !== 'error' && !force) return;
    const id = toastSeq.current++;
    setToasts((prev) => [...prev.slice(-4), { id, level, title, message, details }]);
  };

  // Ошибки ядра показываем человеческим текстом; сырой техтекст — только в «Подробностях».
  const pushError = (l: Lang, err: unknown, titleKey = 'toast.error', level: ToastLevel = 'error') => {
    const human = humanizeError(l, errorText(err));
    pushToast(level, t(l, titleKey), human.message, human.details);
  };

  const dismissToast = useCallback((id: number) => setToasts((prev) => prev.filter((toast) => toast.id !== id)), []);

  return { toasts, setToasts: setToasts as Dispatch<SetStateAction<ToastItem[]>>, pushToast, pushError, dismissToast };
}
