import { memo } from 'react';
import {
  Bluetooth,
  Cable,
  Camera,
  Check,
  CheckCircle2,
  Cpu,
  FolderOpen,
  HardDrive,
  Info,
  Keyboard,
  Loader2,
  Monitor,
  Package,
  Printer,
  Settings2,
  TriangleAlert,
  Usb,
  Volume2,
  Wifi,
  type LucideIcon,
} from 'lucide-react';
import { driverClassGroup, driverClassLabel, type DriverClassGroup } from '../lib/driverUpdater';
import { humanizeError } from '../lib/errors';
import { formatBytes, formatShortDate, versionLabel } from '../lib/format';
import { t } from '../lib/i18n';
import type { DriverUpdateItem, Lang } from '../lib/types';

export interface DriverUpdateItemRowProps {
  lang: Lang;
  /** Пункт отчёта, уже объединённый с состоянием задания. */
  item: DriverUpdateItem;
  selected: boolean;
  selectable: boolean;
  disabled: boolean;
  onToggle: (id: string) => void;
}

const GROUP_ICONS: Record<DriverClassGroup, LucideIcon> = {
  ports: Cable,
  audio: Volume2,
  display: Monitor,
  network: Wifi,
  bluetooth: Bluetooth,
  usb: Usb,
  storage: HardDrive,
  printer: Printer,
  camera: Camera,
  firmware: Cpu,
  input: Keyboard,
  system: Settings2,
  other: Package,
};

function stateTone(state: string): string {
  if (state === 'error') return 'error';
  if (state === 'installed') return 'is-success';
  if (state === 'reboot_required') return 'is-reboot';
  // manual_required и launched используют спокойный синий тон «скачано / открыто», cancelled — нейтральный.
  if (state === 'launched' || state === 'manual_required') return 'is-launched';
  return 'is-active';
}

function StateIcon({ state }: { state: string }) {
  if (state === 'queued' || state === 'downloading' || state === 'installing') {
    return <Loader2 size={14} className="spin" aria-hidden="true" />;
  }
  if (state === 'downloaded') return <Check size={14} aria-hidden="true" />;
  if (state === 'installed') return <CheckCircle2 size={14} aria-hidden="true" />;
  if (state === 'manual_required') return <FolderOpen size={14} aria-hidden="true" />;
  if (state === 'reboot_required' || state === 'error') return <TriangleAlert size={14} aria-hidden="true" />;
  return <Info size={14} aria-hidden="true" />;
}

/** Строка пункта обновления: чекбокс, класс, версии, состояние и прогресс. */
export const DriverUpdateItemRow = memo(function DriverUpdateItemRow({
  lang,
  item,
  selected,
  selectable,
  disabled,
  onToggle,
}: DriverUpdateItemRowProps) {
  const state = item.state || 'available';
  const hasJobState = state !== 'available';
  const group = driverClassGroup(item);
  const Icon = GROUP_ICONS[group] ?? Package;
  const isWua = item.source === 'windows_update';
  const kindKey = item.kind === 'missing' ? 'drivers.kindMissing' : 'drivers.kindOutdated';
  const badgeLabel = isWua ? t(lang, 'drivers.wuBadge') : t(lang, kindKey);
  const badgeClass = isWua ? 'badge-update' : item.kind === 'missing' ? 'badge-warn' : 'badge-update';
  const sourceKey = isWua ? 'drivers.sourceWindowsUpdate' : 'drivers.sourceCatalog';

  const installedVersion = versionLabel(item.installed_version);
  const availableVersion = versionLabel(item.version);
  let versionText = '';
  if ((item.kind === 'outdated' || isWua) && installedVersion && availableVersion) {
    versionText = `${t(lang, 'drivers.installedVersion', { version: installedVersion })} → ${t(lang, 'drivers.availableVersion', { version: availableVersion })}`;
  } else if (availableVersion) {
    versionText = t(lang, 'drivers.availableVersion', { version: availableVersion });
  } else if (installedVersion) {
    versionText = t(lang, 'drivers.installedVersion', { version: installedVersion });
  }

  const metaParts = [
    item.provider?.trim() ?? '',
    driverClassLabel(lang, item),
    item.date ? formatShortDate(item.date, lang) : '',
    item.size_bytes ? formatBytes(item.size_bytes, 1, lang) : '',
  ].filter((part) => part.length > 0);

  const progress = Number.isFinite(Number(item.progress))
    ? Math.min(100, Math.max(0, Math.round(Number(item.progress))))
    : 0;
  const stateKey = `drivers.state.${state}`;
  const stateLabelRaw = t(lang, stateKey);
  const stateLabel =
    state === 'manual_required'
      ? t(lang, 'drivers.manualRequired')
      : state === 'cancelled'
        ? t(lang, 'drivers.itemCancelled')
        : stateLabelRaw === stateKey
          ? state
          : stateLabelRaw;
  const humanError = hasJobState && state === 'error' ? humanizeError(lang, item.error) : null;

  return (
    <article
      className={`driver-item ${selected ? 'is-selected' : ''} ${disabled || !selectable ? 'is-disabled' : ''}`.trim()}
    >
      <label className="driver-check">
        <input
          type="checkbox"
          checked={selected}
          disabled={disabled || !selectable}
          onChange={() => onToggle(item.id)}
          aria-label={t(lang, 'drivers.selectItem', { name: item.name })}
        />
        <span className="driver-check-box" aria-hidden="true">
          <Check size={13} strokeWidth={3} />
        </span>
      </label>

      <span className="driver-item-icon" aria-hidden="true">
        <Icon size={19} />
      </span>

      <div className="driver-item-body">
        <div className="driver-item-top">
          <div className="driver-item-title">{item.name}</div>
          <div className="driver-item-badges">
            <span className={`badge ${badgeClass}`}>
              {badgeLabel}
            </span>
            <span className="badge badge-source">{t(lang, sourceKey)}</span>
          </div>
        </div>

        {metaParts.length > 0 && (
          <div className="driver-item-meta">
            {metaParts.map((part, index) => (
              <span key={`${index}-${part}`}>{part}</span>
            ))}
          </div>
        )}

        {versionText && <div className="driver-item-versions">{versionText}</div>}

        {hasJobState && (
          <div
            className={`driver-state ${stateTone(state)}`}
            role={state === 'error' ? 'alert' : undefined}
          >
            <div className="driver-state-head">
              <span className="driver-state-label">
                <StateIcon state={state} />
                {stateLabel}
              </span>
              {state !== 'error' && <span className="driver-state-percent">{progress}%</span>}
            </div>

            {state !== 'error' && state !== 'cancelled' && (
              <div
                className="progress driver-state-progress"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={progress}
                aria-label={`${stateLabel}: ${progress}%`}
              >
                <div className="progress-bar" style={{ width: `${progress}%` }} />
              </div>
            )}

            {state === 'launched' && <div className="driver-state-hint">{t(lang, 'drivers.launchedHint')}</div>}

            {state === 'manual_required' && (
              <>
                <div className="driver-state-hint">{t(lang, 'drivers.manualRequiredHint')}</div>
                {item.error && (
                  <details className="driver-error-details">
                    <summary>{t(lang, 'common.details')}</summary>
                    <div>{item.error}</div>
                  </details>
                )}
              </>
            )}

            {state === 'error' && humanError && (
              <>
                <div className="driver-state-error">{humanError.message}</div>
                <div className="driver-state-hint">{t(lang, 'drivers.retryHint')}</div>
                {humanError.details && (
                  <details className="driver-error-details">
                    <summary>{t(lang, 'common.details')}</summary>
                    <div>{humanError.details}</div>
                  </details>
                )}
              </>
            )}
          </div>
        )}
      </div>
    </article>
  );
});
