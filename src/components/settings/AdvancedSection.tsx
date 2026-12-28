import { useEffect, useRef, useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import {
  Archive,
  CheckCircle2,
  ChevronDown,
  Copy,
  Download,
  FolderOpen,
  Globe,
  Loader2,
  Plug,
  RefreshCw,
  Wrench,
  XCircle,
} from 'lucide-react';
import { api, errorText } from '../../lib/api';
import { humanizeError } from '../../lib/errors';
import { resolveProbeUrl } from '../../lib/settingsHelpers';
import { t } from '../../lib/i18n';
import type { AppSettings, Lang, ServerProbe, ToolsStatus } from '../../lib/types';
import { NumberInput, TextSetting } from './controls';

interface AdvancedSectionContentProps {
  lang: Lang;
  settings: AppSettings;
  tools: ToolsStatus;
  appVersion: string;
  advancedOpen: boolean;
  setAdvancedOpen: Dispatch<SetStateAction<boolean>>;
  onUpdate: (patch: Partial<AppSettings>) => void;
  onPickExe: (kind: 'rustyfiles' | 'hyperdownload') => void;
  onDetectTools: () => void;
  onRegisterTool: () => void;
  onUnregisterTool: () => void;
  onCopy: (text: string, label?: string) => void;
}

/** Содержимое <section class="settings-section advanced-section"> (сам section и ref остаются в SettingsPage). */
export function AdvancedSectionContent({
  lang,
  settings,
  tools,
  appVersion,
  advancedOpen,
  setAdvancedOpen,
  onUpdate,
  onPickExe,
  onDetectTools,
  onRegisterTool,
  onUnregisterTool,
  onCopy,
}: AdvancedSectionContentProps) {
  const [quickCommand, setQuickCommand] = useState('');
  const [probeBusy, setProbeBusy] = useState(false);
  const [probe, setProbe] = useState<ServerProbe | null>(null);
  const serverUrlDraftRef = useRef(settings.server_url);

  useEffect(() => {
    api.quickCommandJson().then(setQuickCommand).catch(() => setQuickCommand(''));
  }, [tools.rustyfiles_found, appVersion]);

  useEffect(() => {
    serverUrlDraftRef.current = settings.server_url;
  }, [settings.server_url]);

  const runProbe = async () => {
    const url = resolveProbeUrl(serverUrlDraftRef.current, settings.server_url);
    setProbeBusy(true);
    setProbe(null);
    try {
      setProbe(await api.probeServer(url));
    } catch (err) {
      setProbe({ ok: false, items: null, error: errorText(err) });
    } finally {
      setProbeBusy(false);
    }
  };

  const probeError = probe && !probe.ok ? humanizeError(lang, probe.error ?? '') : null;

  return (
    <details className="advanced-details" open={advancedOpen} onToggle={(e) => setAdvancedOpen(e.currentTarget.open)}>
      <summary className="settings-section-head advanced-summary">
        <span className="sec-icon" aria-hidden="true"><Wrench size={16} /></span>
        <span className="grow advanced-summary-text">
          <span className="settings-section-title">{t(lang, 'settings.section.advanced')}</span>
          <span className="settings-section-desc">{t(lang, 'settings.advancedHint')}</span>
        </span>
        <ChevronDown size={16} className="advanced-chevron" aria-hidden="true" />
      </summary>
      <div className="advanced-body">
        <h3 className="advanced-group-title">{t(lang, 'settings.group.engine')}</h3>
        <div className="setting-row">
          <div className="setting-info">
            <div className="setting-label">{t(lang, 'settings.engine')}</div>
            <div className="setting-hint">{t(lang, 'settings.engineHint')}</div>
          </div>
          <div className="setting-control">
            <div className="segmented" role="group" aria-label={t(lang, 'settings.engine')}>
              <button type="button" className={settings.download_engine === 'builtin' ? 'active' : ''} onClick={() => onUpdate({ download_engine: 'builtin' })} aria-pressed={settings.download_engine === 'builtin'}><Download size={13} aria-hidden="true" />{t(lang, 'settings.engineBuiltin')}</button>
              <button type="button" className={settings.download_engine === 'hyperdownload' ? 'active' : ''} disabled={!tools.hyperdownload_found} title={!tools.hyperdownload_found ? t(lang, 'settings.notFound') : undefined} onClick={() => onUpdate({ download_engine: 'hyperdownload' })} aria-pressed={settings.download_engine === 'hyperdownload'}><Plug size={13} aria-hidden="true" />{t(lang, 'settings.engineHyper')}</button>
            </div>
          </div>
        </div>

        <div className="setting-row">
          <div className="setting-info">
            <div className="setting-label">{t(lang, 'settings.maxConcurrent')}</div>
            <div className="setting-hint">{t(lang, 'settings.maxConcurrentHint')}</div>
          </div>
          <div className="setting-control">
            <div className="segmented" role="group" aria-label={t(lang, 'settings.maxConcurrent')}>
              {[1, 2, 3, 4].map((n) => (
                <button type="button" key={n} className={settings.max_concurrent_downloads === n ? 'active' : ''} onClick={() => onUpdate({ max_concurrent_downloads: n })} aria-pressed={settings.max_concurrent_downloads === n}>{n}</button>
              ))}
            </div>
          </div>
        </div>

        <h3 className="advanced-group-title">{t(lang, 'settings.group.network')}</h3>
        <div className="setting-row">
          <div className="setting-info">
            <div className="setting-label">{t(lang, 'settings.scanInterval')}</div>
            <div className="setting-hint">{t(lang, 'settings.scanIntervalHint')}</div>
          </div>
          <div className="setting-control">
            <NumberInput value={settings.scan_interval_minutes} min={5} max={1440} onCommit={(v) => onUpdate({ scan_interval_minutes: v })} label={t(lang, 'settings.scanInterval')} />
          </div>
        </div>

        <div className="setting-row">
          <div className="setting-info">
            <div className="setting-label">{t(lang, 'settings.ttl')}</div>
            <div className="setting-hint">{t(lang, 'settings.ttlHint')}</div>
          </div>
          <div className="setting-control">
            <NumberInput value={settings.catalog_ttl_hours} min={1} max={168} onCommit={(v) => onUpdate({ catalog_ttl_hours: v })} label={t(lang, 'settings.ttl')} />
          </div>
        </div>

        <div className="setting-row stack">
          <div className="setting-info">
            <div className="setting-label">{t(lang, 'settings.serverUrl')}</div>
            <div className="setting-hint">{t(lang, 'settings.serverUrlHint')}</div>
          </div>
          <div className="path-row">
            <TextSetting
              value={settings.server_url}
              onDraftChange={(v) => { if (v) serverUrlDraftRef.current = v; }}
              onCommit={(v) => { serverUrlDraftRef.current = v; setProbe(null); onUpdate({ server_url: v }); }}
              placeholder="https://utilhelp.ru"
              label={t(lang, 'settings.serverUrl')}
            />
            <button type="button" className="btn btn-secondary btn-sm" onClick={() => void runProbe()} disabled={probeBusy}>
              {probeBusy ? <Loader2 size={14} className="spin" /> : <Globe size={14} />}{t(lang, 'settings.probe')}
            </button>
          </div>
          {probe && (
            <div className={`probe-result ${probe.ok ? 'ok' : 'err'}`} role="status">
              {probe.ok ? <CheckCircle2 size={14} aria-hidden="true" /> : <XCircle size={14} aria-hidden="true" />}
              <div className="grow">
                <span>
                  {probe.ok
                    ? probe.items != null
                      ? t(lang, 'settings.probeOk', { count: probe.items })
                      : t(lang, 'settings.probeReachable')
                    : t(lang, 'settings.probeError', { error: probeError?.message ?? '' })}
                </span>
                {probeError?.details && (
                  <details className="error-details">
                    <summary>{t(lang, 'common.details')}</summary>
                    <span className="mono">{probeError.details}</span>
                  </details>
                )}
              </div>
            </div>
          )}
        </div>

        <div className="advanced-group-head">
          <h3 className="advanced-group-title">{t(lang, 'settings.group.integrations')}</h3>
          <button type="button" className="btn btn-ghost btn-xs" onClick={onDetectTools}><RefreshCw size={12} />{t(lang, 'settings.refreshTools')}</button>
        </div>
        <div className="integration-grid">
          <div className="integration-card">
            <div className="integration-head">
              <span className="integration-icon" aria-hidden="true"><FolderOpen size={16} /></span>
              <div className="grow">
                <div className="integration-name">rustyfiles</div>
                <div className="dim" style={{ fontSize: 12 }}>{t(lang, 'settings.rustyfiles')}</div>
              </div>
              <span className={`status-pill ${tools.rustyfiles_found ? 'ok' : 'miss'}`}>{tools.rustyfiles_found ? t(lang, 'settings.found') : t(lang, 'settings.notFound')}</span>
            </div>
            <div className="integration-desc">{t(lang, 'settings.rustyfilesHint')}</div>
            <div className="integration-meta mono dim truncate" title={tools.rustyfiles_path || settings.rustyfiles_path}>{tools.rustyfiles_path || settings.rustyfiles_path || '—'}</div>
            <div className="integration-actions">
              <button type="button" className="btn btn-secondary btn-xs" onClick={() => onPickExe('rustyfiles')}><FolderOpen size={12} />{t(lang, 'settings.chooseExe')}</button>
              {settings.rustyfiles_path && <button type="button" className="btn btn-ghost btn-xs" onClick={() => onUpdate({ rustyfiles_path: '' })}>{t(lang, 'settings.resetDefault')}</button>}
            </div>
          </div>

          <div className="integration-card">
            <div className="integration-head">
              <span className="integration-icon" aria-hidden="true"><Download size={16} /></span>
              <div className="grow">
                <div className="integration-name">HyperDownload</div>
                <div className="dim" style={{ fontSize: 12 }}>{t(lang, 'settings.hyperdownload')}</div>
              </div>
              <span className={`status-pill ${tools.hyperdownload_found ? 'ok' : 'miss'}`}>
                {tools.hyperdownload_found ? `${t(lang, 'settings.found')}${tools.hyperdownload_running ? ` · ${t(lang, 'settings.running')}` : ''}` : t(lang, 'settings.notFound')}
              </span>
            </div>
            <div className="integration-desc">{t(lang, 'settings.hyperdownloadHint')}</div>
            <div className="integration-meta mono dim truncate" title={tools.hyperdownload_path || settings.hyperdownload_path}>{tools.hyperdownload_path || settings.hyperdownload_path || '—'}</div>
            <div className="integration-actions">
              <button type="button" className="btn btn-secondary btn-xs" onClick={() => onPickExe('hyperdownload')}><FolderOpen size={12} />{t(lang, 'settings.chooseExe')}</button>
              {settings.hyperdownload_path && <button type="button" className="btn btn-ghost btn-xs" onClick={() => onUpdate({ hyperdownload_path: '' })}>{t(lang, 'settings.resetDefault')}</button>}
            </div>
          </div>

          <div className="integration-card">
            <div className="integration-head">
              <span className="integration-icon" aria-hidden="true"><Archive size={16} /></span>
              <div className="grow">
                <div className="integration-name">rarchive</div>
                <div className="dim" style={{ fontSize: 12 }}>ZIP · 7z · RAR</div>
              </div>
              <span className={`status-pill ${tools.rarchive_bundled ? 'ok' : 'miss'}`}>{tools.rarchive_bundled ? t(lang, 'settings.bundled') : t(lang, 'settings.notFound')}</span>
            </div>
            <div className="integration-desc">{t(lang, 'settings.rarchiveHint')}</div>
            <div className="integration-meta dim">{t(lang, 'settings.rarchiveMeta')}</div>
            <div className="integration-actions">
              <span className="integration-note">{t(lang, 'settings.rarchiveNote')}</span>
            </div>
          </div>

          <div className="integration-card">
            <div className="integration-head">
              <span className="integration-icon" aria-hidden="true"><Wrench size={16} /></span>
              <div className="grow">
                <div className="integration-name">{t(lang, 'settings.externalTool')}</div>
                <div className="dim" style={{ fontSize: 12 }}>utilhelp.exe</div>
              </div>
              <span className={`status-pill ${tools.external_tool_registered ? 'ok' : 'miss'}`}>{tools.external_tool_registered ? t(lang, 'settings.registered') : t(lang, 'settings.notRegistered')}</span>
            </div>
            <div className="integration-desc">{t(lang, 'settings.externalToolHint')}</div>
            <div className="integration-meta dim">{t(lang, 'settings.externalToolMeta')}</div>
            <div className="integration-actions">
              {tools.external_tool_registered ? (
                <button type="button" className="btn btn-secondary btn-xs" onClick={onUnregisterTool}><XCircle size={12} />{t(lang, 'settings.unregisterTool')}</button>
              ) : (
                <button type="button" className="btn btn-primary btn-xs" onClick={onRegisterTool}><CheckCircle2 size={12} />{t(lang, 'settings.registerTool')}</button>
              )}
            </div>
          </div>
        </div>

        <div className="setting-row stack" style={{ marginTop: 12 }}>
          <div className="setting-info">
            <div className="setting-label">{t(lang, 'settings.quickCommand')}</div>
            <div className="setting-hint">{t(lang, 'settings.quickCommandHint')}</div>
          </div>
          <div className="code-block">{quickCommand || '{ }'}</div>
          <div className="row" style={{ flexWrap: 'wrap' }}>
            <button type="button" className="btn btn-secondary btn-sm" onClick={() => onCopy(quickCommand, 'Quick Command')}><Copy size={14} />{t(lang, 'settings.copyQuickCommand')}</button>
            <span className="dim" style={{ fontSize: 12 }}>utilhelp .</span>
          </div>
        </div>
      </div>
    </details>
  );
}
