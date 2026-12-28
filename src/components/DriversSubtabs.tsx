import type { KeyboardEvent } from 'react';
import { Package, RefreshCw } from 'lucide-react';
import { t } from '../lib/i18n';
import type { Lang } from '../lib/types';

type DriverSubtab = 'updater' | 'catalog';

interface DriversSubtabsProps {
  lang: Lang;
  tab: DriverSubtab;
  onChange: (tab: DriverSubtab) => void;
  updatesCount: number;
  catalogCount: number;
}

const TAB_IDS: Record<DriverSubtab, string> = {
  updater: 'drivers-tab-updater',
  catalog: 'drivers-tab-catalog',
};

const PANEL_IDS: Record<DriverSubtab, string> = {
  updater: 'drivers-panel-updater',
  catalog: 'drivers-panel-catalog',
};

/**
 * Подвкладки живут в условно размонтируемых страницах, поэтому ищем новую кнопку
 * в document уже после коммита React, а не через ref старого дерева.
 */
function focusDriverTab(tab: DriverSubtab): void {
  window.requestAnimationFrame(() => {
    document.getElementById(TAB_IDS[tab])?.focus();
  });
}

/** Переключатель подвкладок раздела «Драйверы»: центр обновлений и каталог. */
export function DriversSubtabs({ lang, tab, onChange, updatesCount, catalogCount }: DriversSubtabsProps) {
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const next: DriverSubtab =
      event.key === 'Home'
        ? 'updater'
        : event.key === 'End'
          ? 'catalog'
          : tab === 'updater'
            ? 'catalog'
            : 'updater';
    onChange(next);
    focusDriverTab(next);
  };

  // Нативная <button role="tab"> вызывает onClick и для Enter, и для Space, и для мыши.
  const handleClick = (next: DriverSubtab) => {
    onChange(next);
    focusDriverTab(next);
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
        id={TAB_IDS.updater}
        aria-controls={PANEL_IDS.updater}
        data-tab="updater"
        aria-selected={tab === 'updater'}
        tabIndex={tab === 'updater' ? 0 : -1}
        className={tab === 'updater' ? 'active' : ''}
        onClick={() => handleClick('updater')}
      >
        <RefreshCw size={14} aria-hidden="true" />
        {t(lang, 'drivers.tabUpdates')}
        <span className="chip-count">{updatesCount}</span>
      </button>
      <button
        type="button"
        role="tab"
        id={TAB_IDS.catalog}
        aria-controls={PANEL_IDS.catalog}
        data-tab="catalog"
        aria-selected={tab === 'catalog'}
        tabIndex={tab === 'catalog' ? 0 : -1}
        className={tab === 'catalog' ? 'active' : ''}
        onClick={() => handleClick('catalog')}
      >
        <Package size={14} aria-hidden="true" />
        {t(lang, 'drivers.tabCatalog')}
        <span className="chip-count">{catalogCount}</span>
      </button>
    </div>
  );
}
