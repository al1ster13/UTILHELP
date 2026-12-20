import { useEffect, useRef } from 'react';

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(',');

// Стек открытых диалогов: Escape и Tab обрабатывает только верхний.
const dialogStack: symbol[] = [];

export interface DialogFocusOptions {
  /** Куда поставить фокус при открытии. По умолчанию — первый доступный контрол. */
  initialFocus?: () => HTMLElement | null;
  /** Обработчик Escape для верхнего диалога. */
  onEscape?: () => void;
  /** Замыкать Tab внутри диалога (для модальных поверхностей). */
  trap?: boolean;
  /** Делать остальные слои приложения inert (для модальных поверхностей). */
  inertBackground?: boolean;
  /** Поставить фокус на сам контейнер диалога, чтобы скринридер объявил его название. */
  focusContainer?: boolean;
}

/**
 * Управление фокусом для диалогов, drawer, модалок и панели загрузок:
 * начальный фокус, focus trap, inert фона и возврат фокуса на триггер.
 */
export function useDialogFocus<T extends HTMLElement>(active: boolean, options: DialogFocusOptions = {}) {
  const ref = useRef<T>(null);
  const optionsRef = useRef(options);
  optionsRef.current = options;

  const trap = options.trap !== false;
  const inertBackground = options.inertBackground !== false;
  const focusContainer = options.focusContainer === true;

  useEffect(() => {
    if (!active) return;
    const dialog = ref.current;
    if (!dialog) return;

    const id = Symbol('dialog');
    dialogStack.push(id);
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;

    // Все соседние слои внутри .app-shell (шапка, страницы, другие оверлеи) делаем inert.
    // Тосты не трогаем: они должны продолжать озвучиваться.
    const shell = dialog.closest('.app-shell');
    const siblings: HTMLElement[] = [];
    if (shell) {
      for (const child of Array.from(shell.children)) {
        if (!(child instanceof HTMLElement)) continue;
        if (child === dialog || child.contains(dialog)) continue;
        if (child.classList.contains('toasts')) continue;
        siblings.push(child);
      }
    }
    const previousInert = siblings.map((el) => el.inert);
    if (inertBackground) {
      for (const el of siblings) el.inert = true;
    }

    const getFocusable = () =>
      Array.from(dialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter((el) => {
        if (el.hasAttribute('disabled') || el.getAttribute('aria-hidden') === 'true') return false;
        if (el.closest('[inert]')) return false;
        const style = window.getComputedStyle(el);
        return style.visibility !== 'hidden' && style.display !== 'none' && el.getClientRects().length > 0;
      });

    const requested = focusContainer ? dialog : optionsRef.current.initialFocus?.() ?? null;
    const target = requested ?? getFocusable()[0] ?? dialog;
    target.focus({ preventScroll: true });

    const onKeyDown = (event: KeyboardEvent) => {
      if (dialogStack[dialogStack.length - 1] !== id) return;

      if (event.key === 'Escape') {
        const handler = optionsRef.current.onEscape;
        if (handler) {
          event.preventDefault();
          event.stopPropagation();
          handler();
        }
        return;
      }

      if (event.key !== 'Tab' || !trap) return;
      const items = getFocusable();
      if (items.length === 0) {
        event.preventDefault();
        dialog.focus({ preventScroll: true });
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const current = document.activeElement;
      const inside = current instanceof Node && dialog.contains(current);

      if (event.shiftKey) {
        if (!inside || current === first || current === dialog) {
          event.preventDefault();
          last.focus({ preventScroll: true });
        }
      } else if (!inside || current === last) {
        event.preventDefault();
        first.focus({ preventScroll: true });
      }
    };

    document.addEventListener('keydown', onKeyDown, true);

    return () => {
      document.removeEventListener('keydown', onKeyDown, true);
      const stackIndex = dialogStack.indexOf(id);
      if (stackIndex !== -1) dialogStack.splice(stackIndex, 1);
      siblings.forEach((el, index) => {
        el.inert = previousInert[index];
      });
      if (previous && previous.isConnected && !previous.matches(':disabled') && !previous.closest('[inert]')) {
        previous.focus({ preventScroll: true });
      } else {
        // Триггер исчез или стал недоступен (например, кнопка «Скачать» на время загрузки) — возвращаем фокус в страницу.
        const fallback = shell?.querySelector<HTMLElement>('.page-scroll');
        fallback?.focus({ preventScroll: true });
      }
    };
  }, [active, trap, inertBackground, focusContainer]);

  return ref;
}
