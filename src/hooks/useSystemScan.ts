import { useRef, useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { api } from '../lib/api';
import { t } from '../lib/i18n';
import { EMPTY_SCAN, EMPTY_TOOLS } from '../lib/appDefaults';
import type { AppEvent, AppSettings, Lang, ScanReport, ToolsStatus, ToastLevel } from '../lib/types';

interface SystemScanDeps {
  settingsRef: { current: AppSettings | null };
  onReloadBootstrap: () => void;
  pushToast: (level: ToastLevel, title: string, message?: string, details?: string, force?: boolean) => void;
  pushError: (l: Lang, err: unknown, titleKey?: string, level?: ToastLevel) => void;
}

export function useSystemScan({ settingsRef, onReloadBootstrap, pushToast, pushError }: SystemScanDeps) {
  const [scan, setScan] = useState<ScanReport>(EMPTY_SCAN);
  const [tools, setTools] = useState<ToolsStatus>(EMPTY_TOOLS);
  const [scanning, setScanning] = useState(false);

  const scanSystem = async () => {
    if (scanning) return;
    setScanning(true);
    try {
      await api.scanSystem();
    } catch (err) {
      pushError(settingsRef.current?.language ?? 'ru', err);
      setScanning(false);
    }
  };
  const scanSystemRef = useRef(scanSystem);
  scanSystemRef.current = scanSystem;

  const handleScanEvent = (event: AppEvent): boolean => {
    const l = settingsRef.current?.language ?? 'ru';
    switch (event.type) {
      case 'scan_started':
        setScanning(true);
        return true;
      case 'scan_finished': {
        setScanning(false);
        setScan(event.report);
        const pc = Object.values(event.report.programs).filter((m) => m.installed).length;
        const dc = Object.values(event.report.drivers).filter((m) => m.installed).length;
        pushToast('success', t(l, 'toast.scanDone'), t(l, 'toast.scanDoneMsg', { programs: pc, drivers: dc }));
        onReloadBootstrap();
        return true;
      }
      case 'tools_changed':
        setTools(event.tools);
        return true;
      default:
        return false;
    }
  };

  return {
    scan,
    setScan: setScan as Dispatch<SetStateAction<ScanReport>>,
    tools,
    setTools: setTools as Dispatch<SetStateAction<ToolsStatus>>,
    scanning,
    setScanning: setScanning as Dispatch<SetStateAction<boolean>>,
    scanSystem,
    scanSystemRef,
    handleScanEvent,
  };
}
