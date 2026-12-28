import { memo } from 'react';
import { Cpu, FolderDown, LayoutDashboard, Loader2, Newspaper, Package, ScanSearch, Settings, CircuitBoard } from 'lucide-react';
import { t } from '../lib/i18n';
import type { HardwareInfo, Lang, PageId } from '../lib/types';

interface SidebarProps {
  lang: Lang;
  page: PageId;
  onNavigate: (page: PageId) => void;
  hardware: HardwareInfo | null;
  scanning: boolean;
  onScan: () => void;
  programUpdates: number;
  driverUpdates: number;
  libraryCount: number;
  catalogRunning: boolean;
}

const NAV: Array<{ id: PageId; icon: typeof LayoutDashboard; key: string }> = [
  { id: 'overview', icon: LayoutDashboard, key: 'nav.overview' },
  { id: 'programs', icon: Package, key: 'nav.programs' },
  { id: 'drivers', icon: CircuitBoard, key: 'nav.drivers' },
  { id: 'library', icon: FolderDown, key: 'nav.library' },
  { id: 'news', icon: Newspaper, key: 'nav.news' },
  { id: 'settings', icon: Settings, key: 'nav.settings' },
];

export const Sidebar = memo(function Sidebar({ lang, page, onNavigate, hardware, scanning, onScan, programUpdates, driverUpdates, libraryCount, catalogRunning }: SidebarProps) {
  const cpu = hardware?.cpu.name.replace(/\s+\d+-Core Processor.*/i, '').replace(/\(R\)|\(TM\)/g, '').trim() || 'Windows';
  const gpu = hardware?.gpus?.[0]?.name.replace(/NVIDIA\s+/i, '').replace(/AMD\s+/i, '').trim() || hardware?.os.name || t(lang, 'nav.system');
  return (
    <aside className="sidebar">
      <nav className="nav" aria-label={t(lang, 'nav.sections')}>
        {NAV.map((item) => {
          const Icon = item.icon;
          const active = page === item.id;
          const updates = item.id === 'programs' ? programUpdates : item.id === 'drivers' ? driverUpdates : 0;
          const label = t(lang, item.key);
          const accessibleLabel =
            updates > 0
              ? `${label} — ${updates}`
              : item.id === 'library' && libraryCount > 0
                ? `${label} — ${libraryCount}`
                : label;
          const badge =
            updates > 0 ? (
              <span className="nav-badge accent" aria-hidden="true">{updates}</span>
            ) : item.id === 'library' && libraryCount > 0 ? (
              <span className="nav-badge neutral" aria-hidden="true">{libraryCount}</span>
            ) : null;
          return (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${active ? 'active' : ''}`}
              onClick={() => onNavigate(item.id)}
              aria-current={active ? 'page' : undefined}
              aria-label={accessibleLabel}
              title={label}
            >
              <span className="nav-icon"><Icon size={17} strokeWidth={1.9} /></span>
              <span className="nav-label">{label}</span>
              {badge}
            </button>
          );
        })}
      </nav>
      <div className="sidebar-spacer" />
      <div className="sidebar-footer">
        <div className={`scan-line ${scanning || catalogRunning ? 'scanning' : ''}`} role="status" aria-live="polite">
          <span className="dot" aria-hidden="true" />
          <span className="truncate scan-line-text">
            {scanning ? t(lang, 'nav.scanning') : catalogRunning ? t(lang, 'catalog.refreshing') : hardware?.hostname || t(lang, 'nav.system')}
          </span>
        </div>
        <div className="system-chip">
          <span className="system-chip-icon" aria-hidden="true"><Cpu size={16} /></span>
          <div className="system-chip-text">
            <div className="system-chip-title" title={hardware?.cpu.name}>{cpu}</div>
            <div className="system-chip-sub" title={hardware?.gpus?.[0]?.name}>{gpu}</div>
          </div>
          <button type="button" className="icon-btn sidebar-scan-btn" onClick={onScan} disabled={scanning} title={t(lang, 'catalog.scan')} aria-label={t(lang, 'catalog.scan')}>
            {scanning ? <Loader2 size={14} className="spin" /> : <ScanSearch size={14} />}
          </button>
        </div>
      </div>
    </aside>
  );
});
