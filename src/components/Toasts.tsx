import { useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from 'lucide-react';
import { t } from '../lib/i18n';
import type { Lang, ToastItem, ToastLevel } from '../lib/types';

const ICONS: Record<ToastLevel, typeof Info> = {
  success: CheckCircle2,
  error: XCircle,
  warning: AlertTriangle,
  info: Info,
};

const AUTO_DISMISS_MS = 4800;

function ToastRow({ toast, lang, onDismiss }: { toast: ToastItem; lang: Lang; onDismiss: (id: number) => void }) {
  const [paused, setPaused] = useState(false);
  const Icon = ICONS[toast.level] ?? Info;
  const isError = toast.level === 'error';

  // Ошибки не исчезают сами; остальные тосты ждут, пока пользователь наводит мышь или держит фокус.
  useEffect(() => {
    if (isError || paused) return;
    const timer = window.setTimeout(() => onDismiss(toast.id), AUTO_DISMISS_MS);
    return () => window.clearTimeout(timer);
  }, [isError, paused, onDismiss, toast.id]);

  return (
    <div
      className={`toast ${toast.level}`}
      role={isError ? 'alert' : 'status'}
      onMouseEnter={() => setPaused(true)}
      onMouseLeave={() => setPaused(false)}
      onFocus={() => setPaused(true)}
      onBlur={() => setPaused(false)}
    >
      <span className="toast-icon" aria-hidden="true"><Icon size={16} /></span>
      <div className="toast-body">
        <div className="toast-title">{toast.title}</div>
        {toast.message && <div className="toast-msg">{toast.message}</div>}
        {toast.details && (
          <details className="toast-details">
            <summary>{t(lang, 'common.details')}</summary>
            <div className="toast-msg mono">{toast.details}</div>
          </details>
        )}
      </div>
      <button type="button" className="toast-close" onClick={() => onDismiss(toast.id)} aria-label={t(lang, 'common.close')}>
        <X size={13} />
      </button>
    </div>
  );
}

export function Toasts({ toasts, lang, onDismiss }: { toasts: ToastItem[]; lang: Lang; onDismiss: (id: number) => void }) {
  return (
    <div className="toasts" aria-live="polite">
      {toasts.map((toast) => (
        <ToastRow key={toast.id} toast={toast} lang={lang} onDismiss={onDismiss} />
      ))}
    </div>
  );
}
