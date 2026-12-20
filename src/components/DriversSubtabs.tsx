import type { KeyboardEvent } from 'react';
import { Package, RefreshCw } from 'lucide-react';
import { t } from '../lib/i18n';
import type { Lang } from '../lib/types';

interface DriversSubtabsProps {
  lang: Lang;
  tab: 'updater' | 'catalog';
  onChange: (tab: 'updater' | 'catalog') => void;
  updatesCount: number;
  catalogCount: number;
}

/** Переключатель подвкладок раздела «Драйверы»: центр обновлений и каталог. */
export function DriversSubtabs({ lang, tab, onChange, updatesCount, catalogCount }: DriversSubtabsProps) {
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const next: 'updater' | 'catalog' =
      event.key === 'Home'
        ? 'updater'
        : event.key === 'End'
          ? 'catalog'
          : tab === 'updater'
            ? 'catalog'
            : 'updater';
    onChange(next);
    // Подвкладки живут в условно заменяемых страницах, поэтому фокусируем новую
    // активную вкладку после коммита React, а не в старом DOM.
    window.requestAnimationFrame(() => {
      document
        .querySelector<HTMLButtonElement>(`.drivers-subtabs [data-tab="${next}"]`)
        ?.focus();
    });
  };

  return (
    <div
      className="drivers-subtabs segmented"
      role="tablist"
      aria-label={t(lang, 'drivers.title')}
      onKeyDown={onKeyDown}
    >
      <button
        type="button"
        role="tab"
        data-tab="updater"
        aria-selected={tab === 'updater'}
        tabIndex={tab === 'updater' ? 0 : -1}
        className={tab === 'updater' ? 'active' : ''}
        onClick={() => onChange('updater')}
      >
        <RefreshCw size={14} aria-hidden="true" />
        {t(lang, 'drivers.tabUpdates')}
        <span className="chip-count">{updatesCount}</span>
      </button>
      <button
        type="button"
        role="tab"
        data-tab="catalog"
        aria-selected={tab === 'catalog'}
        tabIndex={tab === 'catalog' ? 0 : -1}
        className={tab === 'catalog' ? 'active' : ''}
        onClick={() => onChange('catalog')}
      >
        <Package size={14} aria-hidden="true" />
        {t(lang, 'drivers.tabCatalog')}
        <span className="chip-count">{catalogCount}</span>
      </button>
    </div>
  );
}
